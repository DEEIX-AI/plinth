//! 基于 `zeno` 的通用二维矢量路径、独立四角圆角、描边样式与复用光栅化缓冲。

use std::f32::consts::{FRAC_PI_2, TAU};

use zeno::{self, Origin, Point, Transform, Vector, Verb};

use crate::Rect;
use crate::draw::canvas::{Canvas, IRect, Ink};
use crate::draw::gradient::Fine;

/// 单次路径描边允许的最大虚线周期数，防止超长虚线路径耗尽帧时间。
const MAX_DASHES: f32 = 100_000.0;

/// 物理像素坐标上限：超出该范围时定点数光栅化器可能溢出，直接跳过绘制。
const MAX_COORDINATE: f32 = 8_000_000.0;

/// 退化为点（按线帽绘制圆点/方点）的最大 subpath 跨度（物理像素）。
const DOT: f32 = 0.05;

/// 矩形四个角的圆角半径（逻辑像素），按左上、右上、右下、左下顺时针排列。
///
/// 单个 `f32` 与 `[f32; 4]` 均可直接通过 `From` 转换为 [`Corners`]。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Corners {
    /// 左上角半径。
    pub top_left: f32,
    /// 右上角半径。
    pub top_right: f32,
    /// 右下角半径。
    pub bottom_right: f32,
    /// 左下角半径。
    pub bottom_left: f32,
}

impl Corners {
    /// 四角使用统一半径 `radius`。
    pub const fn all(radius: f32) -> Corners {
        Corners {
            top_left: radius,
            top_right: radius,
            bottom_right: radius,
            bottom_left: radius,
        }
    }

    /// 返回四个角中最大的半径。
    pub fn max(self) -> f32 {
        self.to_array().into_iter().fold(0.0, f32::max)
    }

    /// 对每个角半径应用变换函数 `f`。
    pub fn map(self, f: impl Fn(f32) -> f32) -> Corners {
        self.to_array().map(f).into()
    }

    /// 按左上、右上、右下、左下顺时针返回四个半径。
    pub const fn to_array(self) -> [f32; 4] {
        [
            self.top_left,
            self.top_right,
            self.bottom_right,
            self.bottom_left,
        ]
    }
}

impl From<f32> for Corners {
    fn from(radius: f32) -> Corners {
        Corners::all(radius)
    }
}

impl From<[f32; 4]> for Corners {
    fn from([top_left, top_right, bottom_right, bottom_left]: [f32; 4]) -> Corners {
        Corners {
            top_left,
            top_right,
            bottom_right,
            bottom_left,
        }
    }
}

/// 矢量路径填充的重叠判定规则。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum FillRule {
    /// 非零环绕数规则。
    #[default]
    NonZero,
    /// 奇偶规则。
    EvenOdd,
}

impl FillRule {
    pub(crate) fn to_zeno(self) -> zeno::Fill {
        match self {
            FillRule::NonZero => zeno::Fill::NonZero,
            FillRule::EvenOdd => zeno::Fill::EvenOdd,
        }
    }
}

/// 开放路径端点的线帽形状。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum LineCap {
    /// 平头端点，与路径终点齐平。
    #[default]
    Butt,
    /// 半径为线宽一半的半圆端点。
    Round,
    /// 向外延伸半个线宽的方形端点。
    Square,
}

impl LineCap {
    pub(crate) fn to_zeno(self) -> zeno::Cap {
        match self {
            LineCap::Butt => zeno::Cap::Butt,
            LineCap::Round => zeno::Cap::Round,
            LineCap::Square => zeno::Cap::Square,
        }
    }
}

/// 路径拐角处的连接样式。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum LineJoin {
    /// 尖角连接，超出尖角限制时回退为斜接。
    #[default]
    Miter,
    /// 圆弧连接。
    Round,
    /// 平直斜角连接。
    Bevel,
}

impl LineJoin {
    pub(crate) fn to_zeno(self) -> zeno::Join {
        match self {
            LineJoin::Miter => zeno::Join::Miter,
            LineJoin::Round => zeno::Join::Round,
            LineJoin::Bevel => zeno::Join::Bevel,
        }
    }
}

/// 矢量路径的描边样式参数：线宽、线帽、连接角、尖角限制以及虚线模式（均使用逻辑像素）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StrokeStyle<'a> {
    width: f32,
    cap: LineCap,
    join: LineJoin,
    miter_limit: f32,
    dashes: &'a [f32],
    dash_offset: f32,
}

impl Default for StrokeStyle<'static> {
    fn default() -> Self {
        Self::new(1.0)
    }
}

impl<'a> StrokeStyle<'a> {
    /// 创建线宽为 `width` 逻辑像素、平头线帽和尖角连接的实线描边样式。
    #[must_use]
    pub const fn new(width: f32) -> StrokeStyle<'static> {
        StrokeStyle {
            width,
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            miter_limit: 4.0,
            dashes: &[],
            dash_offset: 0.0,
        }
    }

    /// 设置开放路径两端的线帽样式。
    #[must_use]
    pub const fn cap(mut self, cap: LineCap) -> Self {
        self.cap = cap;
        self
    }

    /// 设置拐角连接样式。
    #[must_use]
    pub const fn join(mut self, join: LineJoin) -> Self {
        self.join = join;
        self
    }

    /// 设置尖角连接允许的最大斜接长度与半线宽比值。
    #[must_use]
    pub const fn miter_limit(mut self, limit: f32) -> Self {
        self.miter_limit = limit;
        self
    }

    /// 设置虚线交替段长数组 `dashes` 与起始偏移 `offset`（逻辑像素）。
    #[must_use]
    pub const fn dash<'b>(self, dashes: &'b [f32], offset: f32) -> StrokeStyle<'b> {
        StrokeStyle {
            width: self.width,
            cap: self.cap,
            join: self.join,
            miter_limit: self.miter_limit,
            dashes,
            dash_offset: offset,
        }
    }

    /// 返回描边线宽（逻辑像素）。
    pub const fn width(&self) -> f32 {
        self.width
    }

    pub(crate) fn to_zeno<'b>(
        self,
        scale: f32,
        scaled_dashes: &'b mut Vec<f32>,
        points: &[Point],
    ) -> zeno::Stroke<'b> {
        let mut stroke = zeno::Stroke::new(self.width * scale);
        stroke.scale(false);
        stroke.cap(self.cap.to_zeno());
        stroke.join(self.join.to_zeno());
        stroke.miter_limit(self.miter_limit);
        let period: f32 = self.dashes.iter().sum();
        let length: f32 = points
            .windows(2)
            .map(|p| (p[1].x - p[0].x).hypot(p[1].y - p[0].y))
            .sum();
        if !self.dashes.is_empty() && period > 0.0 && length / period <= MAX_DASHES {
            scaled_dashes.clear();
            scaled_dashes.extend(self.dashes.iter().map(|&d| d * scale));
            stroke.dash(scaled_dashes.as_slice(), self.dash_offset * scale);
        }
        stroke
    }
}

/// 逻辑像素下的通用二维矢量路径，支持直线段、二次/三次贝塞尔曲线、圆弧与圆角矩形子路径。
///
/// [`Path::clear`] 会保留已分配的顶点与指令缓冲，便于在动画或高频重绘时零分配重建。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Path {
    verbs: Vec<Verb>,
    points: Vec<Point>,
    open: bool,
}

impl Path {
    /// 创建空路径。
    #[must_use]
    pub const fn new() -> Path {
        Path {
            verbs: Vec::new(),
            points: Vec::new(),
            open: false,
        }
    }

    /// 清空路径内容并保留容量。
    pub fn clear(&mut self) {
        self.verbs.clear();
        self.points.clear();
        self.open = false;
    }

    /// 当前路径是否不包含任何指令。
    pub fn is_empty(&self) -> bool {
        self.verbs.is_empty()
    }

    /// 将当前笔位置移动到 `(x, y)`，开启新的子路径。
    pub fn move_to(&mut self, x: f32, y: f32) -> &mut Self {
        self.verbs.push(Verb::MoveTo);
        self.points.push(Point::new(x, y));
        self.open = true;
        self
    }

    /// 从当前点绘制直线到 `(x, y)`；若尚无开启子路径则等价于 [`Self::move_to`]。
    pub fn line_to(&mut self, x: f32, y: f32) -> &mut Self {
        if !self.open {
            return self.move_to(x, y);
        }
        self.verbs.push(Verb::LineTo);
        self.points.push(Point::new(x, y));
        self
    }

    /// 添加二次贝塞尔曲线，控制点为 `(cx, cy)`，终点为 `(x, y)`。
    pub fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) -> &mut Self {
        if !self.open {
            self.move_to(cx, cy);
        }
        self.verbs.push(Verb::QuadTo);
        self.points.extend([Point::new(cx, cy), Point::new(x, y)]);
        self
    }

    /// 添加三次贝塞尔曲线，控制点为 `(c1x, c1y)`、`(c2x, c2y)`，终点为 `(x, y)`。
    pub fn cubic_to(
        &mut self,
        c1x: f32,
        c1y: f32,
        c2x: f32,
        c2y: f32,
        x: f32,
        y: f32,
    ) -> &mut Self {
        if !self.open {
            self.move_to(c1x, c1y);
        }
        self.verbs.push(Verb::CurveTo);
        let (c1, c2) = (Point::new(c1x, c1y), Point::new(c2x, c2y));
        self.points.extend([c1, c2, Point::new(x, y)]);
        self
    }

    /// 以 `center` 为圆心、`radius` 为半径从弧度 `from` 扫掠到 `to`（0 朝右，角度增加按屏幕坐标
    /// 顺时针旋转）追加一段圆弧。若已有开启子路径则先用直线连接到圆弧起点。
    pub fn arc(&mut self, center: (f32, f32), radius: f32, from: f32, to: f32) -> &mut Self {
        let len = self.verbs.len();
        push_arc(
            &mut self.verbs,
            &mut self.points,
            center,
            radius,
            from,
            to,
            self.open,
            false,
        );
        self.open |= self.verbs.len() > len;
        self
    }

    /// 闭合当前开启的子路径。
    pub fn close(&mut self) -> &mut Self {
        if self.open {
            self.verbs.push(Verb::Close);
            self.open = false;
        }
        self
    }

    /// 向路径中追加一个带独立四角圆角 `radius` 的闭合圆角矩形子路径。
    pub fn rounded_rect(&mut self, rect: Rect, radius: impl Into<Corners>) -> &mut Self {
        push_rounded_rect(rect, radius.into(), &mut self.verbs, &mut self.points);
        self.open = false;
        self
    }

    pub(crate) fn data(&self) -> (&[Point], &[Verb]) {
        (&self.points, &self.verbs)
    }
}

/// 路径的绘制样式（填充或描边）。
#[derive(Clone, Copy)]
pub(crate) enum Paint<'a> {
    Fill(FillRule),
    Stroke(StrokeStyle<'a>),
}

impl Paint<'_> {
    pub(crate) fn to_zeno<'b>(
        self,
        scale: f32,
        dashes: &'b mut Vec<f32>,
        points: &[Point],
    ) -> zeno::Style<'b> {
        match self {
            Paint::Fill(rule) => zeno::Style::Fill(rule.to_zeno()),
            Paint::Stroke(style) => zeno::Style::Stroke(style.to_zeno(scale, dashes, points)),
        }
    }
}

/// 由 [`Renderer`](crate::Renderer) 持有的矢量光栅化复用缓冲，保持稳态零堆分配。
#[derive(Default)]
pub(crate) struct VectorScratch {
    pub(crate) zeno: zeno::Scratch,
    pub(crate) mask: Vec<u8>,
    pub(crate) verbs: Vec<Verb>,
    pub(crate) points: Vec<Point>,
    pub(crate) dashes: Vec<f32>,
    pub(crate) ramp: Vec<Fine>,
}

impl VectorScratch {
    /// 释放闲置或遮挡期间不再需要的矢量光栅化峰值缓冲（超过阈值直接释放底层内存）。
    pub(crate) fn trim(&mut self) {
        const IDLE_MASK_CAP: usize = 64 * 1024;
        if self.mask.capacity() > IDLE_MASK_CAP {
            self.mask = Vec::new();
        } else {
            self.mask.clear();
        }
        self.verbs.clear();
        self.points.clear();
        self.dashes.clear();
        self.ramp.clear();
    }
}

/// 用最多 4 段每段不超过 90° 的三次贝塞尔曲线逼近一段圆弧。
#[allow(
    clippy::too_many_arguments,
    reason = "legacy signature with many parameters; group semantically or convert to a method later"
)]
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "legacy multi-bool signature; replace when refactoring this module"
)]
fn push_arc(
    verbs: &mut Vec<Verb>,
    points: &mut Vec<Point>,
    (cx, cy): (f32, f32),
    radius: f32,
    from: f32,
    to: f32,
    connect: bool,
    close_full: bool,
) {
    if !radius.is_finite() || radius < 0.0 || !from.is_finite() || !to.is_finite() {
        return;
    }
    if radius == 0.0 {
        let p = Point::new(cx, cy);
        if connect {
            verbs.push(Verb::LineTo);
            points.push(p);
        } else {
            verbs.push(Verb::MoveTo);
            points.push(p);
            verbs.push(Verb::LineTo);
            points.push(p);
        }
        return;
    }
    let mut span = to - from;
    let from = from.rem_euclid(TAU) % TAU;
    let full = span.abs() >= TAU - 1e-4;
    if full {
        span = if span >= 0.0 { TAU } else { -TAU };
    }
    let (s0, c0) = from.sin_cos();
    let start = Point::new(cx + radius * c0, cy + radius * s0);
    verbs.push(if connect { Verb::LineTo } else { Verb::MoveTo });
    points.push(start);

    if span == 0.0 {
        if !connect {
            verbs.push(Verb::LineTo);
            points.push(start);
        }
        return;
    }

    let segments = (span.abs() / FRAC_PI_2 - 1e-4).ceil().max(1.0) as usize;
    let step = span / segments as f32;
    let k = (4.0 / 3.0) * (step / 4.0).tan();

    let (mut sin0, mut cos0) = (s0, c0);
    let mut p0 = start;
    for i in 0..segments {
        let last = i + 1 == segments;
        let a1 = from + (i + 1) as f32 * step;
        let (sin1, cos1) = if full && last { (s0, c0) } else { a1.sin_cos() };
        let p3 = if full && last {
            start
        } else {
            Point::new(cx + radius * cos1, cy + radius * sin1)
        };
        let cp1 = Point::new(p0.x - k * radius * sin0, p0.y + k * radius * cos0);
        let cp2 = Point::new(p3.x + k * radius * sin1, p3.y - k * radius * cos1);
        verbs.push(Verb::CurveTo);
        points.push(cp1);
        points.push(cp2);
        points.push(p3);
        (sin0, cos0, p0) = (sin1, cos1, p3);
    }
    if full && close_full {
        verbs.push(Verb::Close);
    }
}

fn near(a: Point, b: Point, reach: f32) -> bool {
    (a.x - b.x).abs() <= reach && (a.y - b.y).abs() <= reach
}

fn push_dot(verbs: &mut Vec<Verb>, points: &mut Vec<Point>, at: Point) {
    verbs.extend([Verb::MoveTo, Verb::Close]);
    points.push(at);
}

fn subpaths<'a>(
    mut points: &'a [Point],
    mut verbs: &'a [Verb],
) -> impl Iterator<Item = (&'a [Point], &'a [Verb])> {
    std::iter::from_fn(move || {
        let next = verbs
            .iter()
            .skip(1)
            .position(|&v| matches!(v, Verb::MoveTo));
        let (own, rest) = verbs.split_at(next.map_or(verbs.len(), |n| n + 1));
        let count: usize = own
            .iter()
            .map(|v| match v {
                Verb::MoveTo | Verb::LineTo => 1,
                Verb::QuadTo => 2,
                Verb::CurveTo => 3,
                Verb::Close => 0,
            })
            .sum();
        let (at, after) = points.split_at(count.min(points.len()));
        (verbs, points) = (rest, after);
        (!own.is_empty()).then_some((at, own))
    })
}

fn is_dot((points, verbs): (&[Point], &[Verb]), reach: f32) -> bool {
    let small = |&start: &Point| points.iter().all(|&p| near(p, start, reach));
    verbs.len() > 1 && points.first().is_some_and(small)
}

/// 若路径中存在退化为零长度的子路径，改写为 `MoveTo + Close` 供线帽光栅化为点。
pub(crate) fn with_dots(
    (points_in, verbs_in): (&[Point], &[Verb]),
    scale: f32,
    verbs: &mut Vec<Verb>,
    points: &mut Vec<Point>,
) -> bool {
    let reach = DOT / scale;
    if !subpaths(points_in, verbs_in).any(|sub| is_dot(sub, reach)) {
        return false;
    }
    verbs.clear();
    points.clear();
    for sub in subpaths(points_in, verbs_in) {
        if is_dot(sub, reach) {
            push_dot(verbs, points, sub.0[0]);
        } else {
            points.extend_from_slice(sub.0);
            verbs.extend_from_slice(sub.1);
        }
    }
    true
}

/// 将带有独立四角圆角 `radius` 的矩形写为闭合矢量轮廓。
pub(crate) fn push_rounded_rect(
    rect: Rect,
    radius: Corners,
    verbs: &mut Vec<Verb>,
    points: &mut Vec<Point>,
) {
    let limit = (rect.w.min(rect.h) / 2.0).max(0.0);
    let [tl, tr, br, bl] = radius.to_array().map(|r| r.clamp(0.0, limit));
    let (x0, y0, x1, y1) = (rect.x, rect.y, rect.right(), rect.bottom());
    let quarter = FRAC_PI_2;
    verbs.push(Verb::MoveTo);
    points.push(Point::new(x0 + tl, y0));
    for (r, (cx, cy), from, (x, y)) in [
        (tr, (x1 - tr, y0 + tr), -quarter, (x1 - tr, y0)),
        (br, (x1 - br, y1 - br), 0.0, (x1, y1 - br)),
        (bl, (x0 + bl, y1 - bl), quarter, (x0 + bl, y1)),
        (tl, (x0 + tl, y0 + tl), 2.0 * quarter, (x0, y0 + tl)),
    ] {
        verbs.push(Verb::LineTo);
        points.push(Point::new(x, y));
        if r > 0.0 {
            push_arc(
                verbs,
                points,
                (cx, cy),
                r,
                from,
                from + quarter,
                true,
                false,
            );
        }
    }
    verbs.push(Verb::Close);
}

/// 计算矢量路径在物理像素坐标下的紧凑包围盒。
pub(crate) fn raster_bounds(
    path: (&[Point], &[Verb]),
    style: zeno::Style<'_>,
    transform: Transform,
    scratch: &mut zeno::Scratch,
) -> Option<IRect> {
    if path.1.is_empty() {
        return None;
    }
    let b = scratch.bounds(path, style, Some(transform));
    let near = [b.min.x, b.min.y, b.max.x, b.max.y]
        .iter()
        .all(|v| v.is_finite() && v.abs() <= MAX_COORDINATE);
    if !near {
        return None;
    }
    let area = IRect {
        x0: b.min.x.floor() as i32,
        y0: b.min.y.floor() as i32,
        x1: b.max.x.ceil() as i32,
        y1: b.max.y.ceil() as i32,
    };
    (!area.is_empty()).then_some(area)
}

/// 将矢量路径按 `area` 光栅化到复用蒙版缓冲 `mask` 并合成进 `canvas`。
#[allow(
    clippy::too_many_arguments,
    reason = "legacy signature with many parameters; group semantically or convert to a method later"
)]
pub(crate) fn rasterize_to_canvas(
    canvas: &mut Canvas<'_>,
    path: (&[Point], &[Verb]),
    style: zeno::Style<'_>,
    transform: Transform,
    ink: Ink<'_>,
    area: IRect,
    zeno: &mut zeno::Scratch,
    mask: &mut Vec<u8>,
) {
    let (w, h) = (area.width(), area.height());
    let len = w * h;
    if len == 0 {
        return;
    }
    if mask.len() < len {
        mask.resize(len, 0);
    }
    mask[..len].fill(0);
    zeno::Mask::with_scratch(path, zeno)
        .style(style)
        .transform(Some(transform))
        .origin(Origin::TopLeft)
        .size(w as u32, h as u32)
        .offset(Vector::new(-area.x0 as f32, -area.y0 as f32))
        .render_into(&mut mask[..len], Some(w));
    match ink {
        Ink::Color(color) => canvas.coverage(area, &mask[..len], color, area),
        Ink::Shade(shade) => canvas.shade_coverage(area, &mask[..len], shade, area),
    }
}
