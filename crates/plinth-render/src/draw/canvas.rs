//! 像素画布：所有绘制写入 32 位预乘透明度像素缓冲（不透明区域 alpha 为 `0xff`）。
//!
//! 像素为预乘的 `0xAARRGGBB`，[`Canvas`] 负责矩形、圆角矩形、阴影、
//! 描边、蒙版和位图的混合绘制，坐标和尺寸都是物理像素；[`Stroke`] 的形状坐标是逻辑像素。

use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::ops::Range;

use crate::text::glyphs::GlyphFormat;

mod layer;
mod rounded;
mod shade;
mod wide;

pub(crate) use rounded::{RawJoinedTab, RawShadow};
pub(crate) use shade::{Ink, Shade};

/// 相对直接覆盖像素的混合操作开销倍率，用于估算并行行带切分阈值。
pub(crate) const BLEND_COST: usize = 8;

/// 物理像素下的矩形，左闭右开：包含 `(x0, y0)`，不含 `(x1, y1)`。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct IRect {
    /// 左边界（含）。
    pub x0: i32,
    /// 上边界（含）。
    pub y0: i32,
    /// 右边界（不含）。
    pub x1: i32,
    /// 下边界（不含）。
    pub y1: i32,
}

impl IRect {
    /// 用左上角坐标 `(x, y)` 和宽高 `w`、`h` 创建矩形。
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self {
            x0: x,
            y0: y,
            x1: x + w,
            y1: y + h,
        }
    }

    /// 返回两个矩形的交集；不相交时结果为空矩形（[`IRect::is_empty`] 为真）。
    pub(crate) fn intersect(self, other: IRect) -> IRect {
        IRect {
            x0: self.x0.max(other.x0),
            y0: self.y0.max(other.y0),
            x1: self.x1.min(other.x1),
            y1: self.y1.min(other.y1),
        }
    }

    /// 返回包含两个矩形的最小外接矩形，忽略空矩形。
    pub(crate) fn union(self, other: IRect) -> IRect {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        IRect {
            x0: self.x0.min(other.x0),
            y0: self.y0.min(other.y0),
            x1: self.x1.max(other.x1),
            y1: self.y1.max(other.y1),
        }
    }

    /// 返回宽度（像素）；右边界不大于左边界时为 0。
    pub(crate) fn width(self) -> usize {
        (self.x1 - self.x0).max(0) as usize
    }

    /// 返回高度（像素）；下边界不大于上边界时为 0。
    pub(crate) fn height(self) -> usize {
        (self.y1 - self.y0).max(0) as usize
    }

    /// 返回矩形面积（像素）。
    pub(crate) fn pixels(self) -> usize {
        self.width().saturating_mul(self.height())
    }

    /// 是否宽度或高度为 0（或为负）。
    pub(crate) fn is_empty(self) -> bool {
        self.x1 <= self.x0 || self.y1 <= self.y0
    }
}

/// 一块可变像素缓冲。
pub(crate) struct Canvas<'a> {
    /// 像素数据，按行优先排列，每个像素为 `0xAARRGGBB`。
    pub px: &'a mut [u32],
    /// 可绘制区域的宽度（物理像素）。
    pub width: usize,
    /// 可绘制区域的高度（物理像素）。
    pub height: usize,
    /// 一行占用的像素数，可能因为行对齐而大于 `width`；多出的填充部分不会被绘制修改。
    pub stride: usize,
    /// 当前画布切片允许写入的区域（物理像素），覆盖整块画布或并行行带区间。
    pub region: IRect,
    /// `px` 首行在整帧画布中的纵坐标行号；整帧画布为 0，行带子画布大于等于 0。
    pub top: usize,
    /// 允许使用的最大线程数；1 表示禁用并行。
    pub threads: usize,
}

impl<'a> Canvas<'a> {
    /// 构建整块画布；默认单线程，可通过 [`Self::with_threads`] 启用并行。
    pub(crate) fn new(px: &'a mut [u32], width: usize, height: usize, stride: usize) -> Self {
        Self {
            px,
            width,
            height,
            stride,
            region: IRect::new(0, 0, width as i32, height as i32),
            top: 0,
            threads: 1,
        }
    }

    /// 设置并行线程数（1 表示禁用并行）。
    pub(crate) fn with_threads(mut self, threads: usize) -> Self {
        self.threads = threads.max(1);
        self
    }

    /// 创建写入范围收窄到 `region`（与当前区域求交）的子画布视图。
    pub(crate) fn limited(&mut self, region: IRect) -> Canvas<'_> {
        let region = region.intersect(self.region);
        Canvas {
            px: &mut *self.px,
            width: self.width,
            height: self.height,
            stride: self.stride,
            region,
            top: self.top,
            threads: self.threads,
        }
    }

    /// 返回构造行带子画布所需的几何参数 `(width, height, stride)`。
    pub(crate) fn shape(&self) -> (usize, usize, usize) {
        (self.width, self.height, self.stride)
    }

    /// 为从全画布第 `top` 行开始的行带切片创建子画布。
    pub(crate) fn band(
        px: &'a mut [u32],
        top: usize,
        (width, height, stride): (usize, usize, usize),
    ) -> Self {
        let rows = px.len().checked_div(stride).unwrap_or(0);
        let region = IRect::new(0, top as i32, width as i32, rows as i32);
        Self {
            px,
            width,
            height,
            stride,
            region,
            top,
            threads: 1,
        }
    }

    /// 返回第 `from..to` 行对应的像素切片。
    pub(crate) fn lines(&mut self, from: i32, to: i32) -> &mut [u32] {
        let start = (from as usize).saturating_sub(self.top) * self.stride;
        let end = ((to as usize).saturating_sub(self.top) * self.stride).min(self.px.len());
        &mut self.px[start.min(end)..end]
    }
}

/// 按权重 `a`（单位 1/256，取值 0–256）在两个预乘像素之间插值，用于快照缩放和淡入淡出。
///
/// 红蓝、透明度与绿分别打包为两个 16 位字段，每个字段最大 255 × 256，不会跨字段进位。
#[inline(always)]
fn lerp(d: u32, s: u32, a: u32) -> u32 {
    let da = 256 - a;
    let pair =
        |x: u32, y: u32| (((x & 0x00ff_00ff) * da + (y & 0x00ff_00ff) * a) >> 8) & 0x00ff_00ff;
    pair(d, s) | (pair(d >> 8, s >> 8) << 8)
}

/// 返回 `x / 255` 四舍五入后的整数，对 `0..=65025` 精确（见测试 `div255_exact`）。
#[inline(always)]
fn div255(x: u32) -> u32 {
    // The input bound guarantees these adds fit; spell it out so checked builds can vectorize.
    let rounded = x.wrapping_add(128);
    rounded.wrapping_add(rounded >> 8) >> 8
}

fn opaque_row(pixels: &[[u8; 4]]) -> bool {
    pixels.iter().fold(255, |alpha, p| alpha & p[3]) == 255
}

/// 返回按覆盖率 `cov`（0 至 255）把 `src` 按预乘 `source-over` 叠加到 `dst` 上得到的像素。
///
/// `src` 是非预乘的 `0xAARRGGBB`，`dst` 是预乘的 `0xAARRGGBB`（`dst` 不透明时结果仍为不透明）。
#[inline(always)]
fn blend(dst: u32, src: u32, cov: u32) -> u32 {
    let a = (src >> 24) & 0xff;

    if a == 0 || cov == 0 {
        return dst;
    }

    let sa = div255(a * cov);

    if sa >= 255 {
        return src | 0xff00_0000;
    }
    mix(dst, src, sa)
}

/// 返回按透明度 `sa`（0 至 255）把 `src` 的颜色按预乘 `source-over` 叠加到 `dst` 上得到的像素。
///
/// 忽略 `src` 自带的透明度，`dst` 为预乘的 `0xAARRGGBB`（`dst` 不透明时结果 alpha 仍为 `0xff`）。
/// 红与蓝、透明与绿各存放在同一个 32 位整数相隔 16 位的两个字段中，两次乘法同时计算四个通道；
/// 每个字段最大 255 × 255 = 65025，加上 [`div255`] 的进位也不超过 16 位，字段之间不会进位，
/// 结果与逐通道计算 [`div255`] 完全相同（见测试 `mix_matches_per_channel`），循环中也没有分支。
#[inline(always)]
fn mix_pre(dst: u32, src_rb: u32, src_g: u32, sa: u32) -> u32 {
    let da = 255 - sa;
    let rb = (src_rb * sa)
        .wrapping_add((dst & 0x00ff_00ff) * da)
        .wrapping_add(0x0080_0080);
    let rb = (rb.wrapping_add((rb >> 8) & 0x00ff_00ff) >> 8) & 0x00ff_00ff;
    let src_ag = 0x00ff_0000 | src_g;
    let ag = (src_ag * sa)
        .wrapping_add(((dst >> 8) & 0x00ff_00ff) * da)
        .wrapping_add(0x0080_0080);
    let ag = (ag.wrapping_add((ag >> 8) & 0x00ff_00ff) >> 8) & 0x00ff_00ff;
    (ag << 8) | rb
}

#[inline(always)]
fn mix(dst: u32, src: u32, sa: u32) -> u32 {
    mix_pre(dst, src & 0x00ff_00ff, (src >> 8) & 0xff, sa)
}

/// 把非预乘的 `0xAARRGGBB` 转为预乘透明度像素。
#[inline(always)]
pub(crate) fn premultiply_argb(argb: u32) -> u32 {
    let a = (argb >> 24) & 0xff;
    if a == 255 {
        return argb;
    }
    if a == 0 {
        return 0;
    }
    let r = div255(((argb >> 16) & 0xff) * a);
    let g = div255(((argb >> 8) & 0xff) * a);
    let b = div255((argb & 0xff) * a);
    (a << 24) | (r << 16) | (g << 8) | b
}

/// 按权重 `cov`（0 至 255）在两个预乘像素 `dst` 与 `src_premul` 之间线性插值（四通道同权）。
#[inline(always)]
pub(crate) fn mix_premul(dst: u32, src_premul: u32, cov: u32) -> u32 {
    let da = 255 - cov;
    let rb = ((src_premul & 0x00ff_00ff) * cov)
        .wrapping_add((dst & 0x00ff_00ff) * da)
        .wrapping_add(0x0080_0080);
    let rb = (rb.wrapping_add((rb >> 8) & 0x00ff_00ff) >> 8) & 0x00ff_00ff;
    let ag = (((src_premul >> 8) & 0x00ff_00ff) * cov)
        .wrapping_add(((dst >> 8) & 0x00ff_00ff) * da)
        .wrapping_add(0x0080_0080);
    let ag = (ag.wrapping_add((ag >> 8) & 0x00ff_00ff) >> 8) & 0x00ff_00ff;
    (ag << 8) | rb
}

/// 按红、绿、蓝三通道各自的覆盖率 `[ar, ag, ab]`（0–255）把 `src` 叠加到不透明目标 `dst`。
#[inline(always)]
fn mix_channels(dst: u32, src: u32, [ar, ag, ab]: [u32; 3]) -> u32 {
    let channel = |shift: u32, a: u32| {
        let (s, d) = ((src >> shift) & 0xff, (dst >> shift) & 0xff);
        div255(s * a + d * (255 - a)) << shift
    };
    0xff00_0000 | channel(16, ar) | channel(8, ag) | channel(0, ab)
}

/// 把同一位置分别绘制在黑底和白底上得到的两个像素，还原为透明底上的像素（已预乘透明度）。
///
/// 白底像素比黑底像素多出的亮度等于透出的底色，因此用两者绿色通道的差得到透明度；黑底上的颜色
/// 即为颜色乘以透明度。
pub(crate) fn unblend(on_black: u32, on_white: u32) -> u32 {
    let shown = ((on_white >> 8) & 0xff).saturating_sub((on_black >> 8) & 0xff);
    let alpha = 255 - shown;
    // 舍入可能使某个分量比透明度大 1，而预乘颜色的分量不能超过透明度。
    let channel = |shift: u32| ((on_black >> shift) & 0xff).min(alpha) << shift;
    (alpha << 24) | channel(16) | channel(8) | channel(0)
}

/// 返回所在象限对应的圆角半径；`radii` 依次是左上、右上、右下、左下。
#[inline(always)]
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "legacy multi-bool signature; replace when refactoring this module"
)]
fn corner_radius(radii: [f32; 4], left: bool, top: bool) -> f32 {
    match (left, top) {
        (true, true) => radii[0],
        (false, true) => radii[1],
        (false, false) => radii[2],
        (true, false) => radii[3],
    }
}

/// 返回点 `(px, py)` 到圆角矩形 `area` 边缘的有向距离（像素）：内部为负，外部为正。
///
/// `r` 是圆角半径。
#[inline(always)]
fn rounded_distance(area: IRect, r: f32, px: f32, py: f32) -> f32 {
    let half_w = (area.x1 - area.x0) as f32 / 2.0;
    let half_h = (area.y1 - area.y0) as f32 / 2.0;
    let qx = (px - (area.x0 as f32 + half_w)).abs() - (half_w - r);
    let qy = (py - (area.y0 as f32 + half_h)).abs() - (half_h - r);
    let outside = (qx.max(0.0) * qx.max(0.0) + qy.max(0.0) * qy.max(0.0)).sqrt();
    outside + qx.max(qy).min(0.0) - r
}

/// 描边的基本形状，坐标是逻辑像素。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stroke {
    /// 从 `(x0, y0)` 到 `(x1, y1)` 的线段，两端是圆头。
    Line(f32, f32, f32, f32),
    /// 圆心 `(x, y)`、半径 `r` 的圆周。
    Circle(f32, f32, f32),
    /// 圆心 `(x, y)`、半径 `r` 的一段圆弧，从角度 `from` 到 `to`（弧度，`from < to`）。
    ///
    /// 角度 0 指向右侧；屏幕坐标 y 向下，因此 -π 到 0 是上半圆。两端是圆头。
    Arc(f32, f32, f32, f32, f32),
}

impl Stroke {
    /// 返回外接矩形的（左，上，右，下）（逻辑像素），不含笔宽。
    fn bounds(self) -> (f32, f32, f32, f32) {
        match self {
            Stroke::Line(x0, y0, x1, y1) => (x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)),
            Stroke::Circle(cx, cy, r) | Stroke::Arc(cx, cy, r, ..) => {
                (cx - r, cy - r, cx + r, cy + r)
            }
        }
    }

    /// 返回用半笔宽 `half`（物理像素）描边该形状时可能有覆盖率的像素范围：外接矩形按 `scale`
    /// 换算成物理像素，再向外扩展半个笔宽和 1 像素的抗锯齿边。
    fn pixel_area(self, half: f32, scale: f32) -> IRect {
        let (left, top, right, bottom) = self.bounds();
        IRect {
            x0: (left * scale - half - 1.0).floor() as i32,
            y0: (top * scale - half - 1.0).floor() as i32,
            x1: (right * scale + half + 1.0).ceil() as i32,
            y1: (bottom * scale + half + 1.0).ceil() as i32,
        }
    }
}

/// 返回圆角矩形描边的八段笔画：四条边加四段圆角弧线。
///
/// 矩形左上角为 `(x, y)`，宽 `w`、高 `h`，圆角半径 `r`，单位均为逻辑像素；`r` 不超过
/// `w / 2` 与 `h / 2` 中的较小值。
pub fn rounded_outline(x: f32, y: f32, w: f32, h: f32, r: f32) -> [Stroke; 8] {
    let (right, bottom) = (x + w, y + h);
    [
        Stroke::Line(x + r, y, right - r, y),
        Stroke::Arc(right - r, y + r, r, -FRAC_PI_2, 0.0),
        Stroke::Line(right, y + r, right, bottom - r),
        Stroke::Arc(right - r, bottom - r, r, 0.0, FRAC_PI_2),
        Stroke::Line(right - r, bottom, x + r, bottom),
        Stroke::Arc(x + r, bottom - r, r, FRAC_PI_2, PI),
        Stroke::Line(x, bottom - r, x, y + r),
        Stroke::Arc(x + r, y + r, r, -PI, -FRAC_PI_2),
    ]
}

/// 返回用笔宽 `width`（逻辑像素）描边 `shapes` 时可能有覆盖率的像素范围（物理像素，按 `scale`
/// 换算）；`shapes` 为空时返回 `None`。
pub(crate) fn stroke_area(shapes: &[Stroke], width: f32, scale: f32) -> Option<IRect> {
    let half = width * scale / 2.0;
    shapes
        .iter()
        .map(|s| s.pixel_area(half, scale))
        .reduce(|a, b| IRect {
            x0: a.x0.min(b.x0),
            y0: a.y0.min(b.y0),
            x1: a.x1.max(b.x1),
            y1: a.y1.max(b.y1),
        })
}

/// 预处理后用于逐像素求距离的形状：预先计算圆弧两端相对圆心的位置，避免每个像素都计算三角函数。
struct Prepared {
    shape: Stroke,
    /// 圆弧起点、终点相对圆心的偏移（逻辑像素）；不是圆弧时不使用。
    ends: [(f32, f32); 2],
    /// 可能有覆盖率的像素范围，见 `Stroke::pixel_area`。
    ///
    /// 范围外的像素到形状的距离超过半个笔宽加 1 像素，覆盖率必为 0。
    area: IRect,
}

impl Prepared {
    fn new(shape: Stroke, half: f32, scale: f32) -> Self {
        let ends = match shape {
            Stroke::Arc(_, _, r, from, to) => [from, to].map(|a| (r * a.cos(), r * a.sin())),
            _ => [(0.0, 0.0); 2],
        };
        Prepared {
            shape,
            ends,
            area: shape.pixel_area(half, scale),
        }
    }

    /// 把第 `y` 行中可能有覆盖率的像素段（物理像素，左含右不含）追加到 `out`；`half` 为半个
    /// 笔宽（物理像素）。
    ///
    /// 只取到中心线的距离不超过半个笔宽加 1 像素的部分，矩形边框的内部、大圆的内部不再逐像素
    /// 求距离：线段取该行上下该距离内的部分，圆取圆环与该行相交的一段或两段，圆弧取外接矩形与
    /// 该行相交的一段。
    fn row_spans(&self, y: i32, half: f32, scale: f32, out: &mut Vec<(i32, i32)>) {
        let area = self.area;
        let reach = half + 1.0;
        let yc = y as f32 + 0.5;
        let mut push = |left: f32, right: f32| {
            let (a, b) = ((left - 0.5).floor() as i32, (right + 0.5).ceil() as i32);
            let (a, b) = (a.max(area.x0), b.min(area.x1));
            if a < b {
                out.push((a, b));
            }
        };
        match self.shape {
            Stroke::Line(x0, y0, x1, y1) => {
                let (ax, ay, bx, by) = (x0 * scale, y0 * scale, x1 * scale, y1 * scale);
                let dy = by - ay;
                let (lo, hi) = if dy.abs() < 1e-3 {
                    (0.0, 1.0)
                } else {
                    let (t0, t1) = ((yc - reach - ay) / dy, (yc + reach - ay) / dy);
                    (t0.min(t1).max(0.0), t0.max(t1).min(1.0))
                };
                if lo <= hi {
                    let (xa, xb) = (ax + (bx - ax) * lo, ax + (bx - ax) * hi);
                    push(xa.min(xb) - reach, xa.max(xb) + reach);
                }
            }
            Stroke::Circle(cx, cy, r) => {
                let (cx, r) = (cx * scale, r * scale);
                let dy = (yc - cy * scale).abs();
                let outer = r + reach;
                if dy > outer {
                    return;
                }
                let wide = (outer * outer - dy * dy).sqrt();
                let inner = r - reach;
                if inner > 0.0 && dy < inner {
                    let narrow = (inner * inner - dy * dy).sqrt();
                    push(cx - wide, cx - narrow);
                    push(cx + narrow, cx + wide);
                } else {
                    push(cx - wide, cx + wide);
                }
            }
            Stroke::Arc(..) => out.push((area.x0, area.x1)),
        }
    }

    /// 返回点 `(px, py)` 到该形状中心线的距离（逻辑像素）。
    fn distance(&self, px: f32, py: f32) -> f32 {
        match self.shape {
            Stroke::Line(x0, y0, x1, y1) => {
                let (dx, dy) = (x1 - x0, y1 - y0);
                let len2 = dx * dx + dy * dy;
                let t = if len2 > 0.0 {
                    (((px - x0) * dx + (py - y0) * dy) / len2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                (px - x0 - t * dx).hypot(py - y0 - t * dy)
            }
            Stroke::Circle(cx, cy, r) => ((px - cx).hypot(py - cy) - r).abs(),
            Stroke::Arc(cx, cy, r, from, to) => {
                let angle = (py - cy).atan2(px - cx);
                // `atan2` 的结果在 -π 到 π 之间，圆弧的角度范围可能超出该区间（如 0 到 1.75π），
                // 因此分别加减 2π 各检查一次。
                let on_arc = [angle - TAU, angle, angle + TAU]
                    .iter()
                    .any(|a| (from..=to).contains(a));

                if on_arc {
                    ((px - cx).hypot(py - cy) - r).abs()
                } else {
                    let end = |(ex, ey): (f32, f32)| (px - cx - ex).hypot(py - cy - ey);
                    end(self.ends[0]).min(end(self.ends[1]))
                }
            }
        }
    }
}

/// 一组描边形状的逐行覆盖率：[`Canvas::stroke`] 按它直接混合，描边缓存用它生成蒙版。
///
/// 每行先选出范围跨越该行的形状，只计算它们在该行上可能有覆盖率的像素段（见
/// `Prepared::row_spans`）；每个像素只对范围覆盖该像素的形状求距离。覆盖率只取决于最近的
/// 形状，未选中的形状距离更远，因此结果与对每个像素求全部形状的距离相同。
pub(crate) struct StrokeRaster {
    shapes: Vec<Prepared>,
    /// 当前行用到的形状在 `shapes` 中的下标，跨行复用以避免每行分配内存。
    active: Vec<usize>,
    /// 当前行需要计算的像素段（物理像素，左含右不含），跨行复用以避免每行分配内存。
    spans: Vec<(i32, i32)>,
    /// 半个笔宽（物理像素）。
    half: f32,
    /// 屏幕缩放系数。
    scale: f32,
    /// 全部形状可能有覆盖率的范围（物理像素），即 [`stroke_area`](Self::stroke_area)。
    pub area: IRect,
}

impl StrokeRaster {
    /// 准备用笔宽 `width`（逻辑像素）描边 `shapes`，按 `scale` 换算成物理像素；
    /// `shapes` 为空时返回 `None`。
    pub(crate) fn new(shapes: &[Stroke], width: f32, scale: f32) -> Option<Self> {
        let area = stroke_area(shapes, width, scale)?;
        let half = width * scale / 2.0;
        Some(StrokeRaster {
            shapes: shapes
                .iter()
                .map(|&s| Prepared::new(s, half, scale))
                .collect(),
            active: Vec::with_capacity(shapes.len()),
            spans: Vec::new(),
            half,
            scale,
            area,
        })
    }

    /// 计算第 `y` 行中 `x0..x1` 这一段像素的覆盖率（0 至 255）。
    ///
    /// 对覆盖率大于 0 的像素调用 `put(x, 覆盖率)`。
    fn row(&mut self, y: i32, (x0, x1): (i32, i32), mut put: impl FnMut(i32, u32)) {
        let StrokeRaster {
            shapes,
            active,
            spans,
            half,
            scale,
            ..
        } = self;
        let (half, scale) = (*half, *scale);
        active.clear();
        active.extend((0..shapes.len()).filter(|&i| {
            let a = shapes[i].area;
            a.y0 <= y && y < a.y1 && a.x0 < x1 && x0 < a.x1
        }));
        // 各形状的像素段裁剪到 `x0..x1`，排序后合并重叠或相接的段：段外的像素不计算，
        // 段内每个像素只计算一次。
        spans.clear();
        for &i in active.iter() {
            shapes[i].row_spans(y, half, scale, spans);
        }
        spans.retain_mut(|s| {
            *s = (s.0.max(x0), s.1.min(x1));
            s.0 < s.1
        });
        spans.sort_unstable();
        let mut merged = 0;
        for k in 0..spans.len() {
            if merged > 0 && spans[k].0 <= spans[merged - 1].1 {
                spans[merged - 1].1 = spans[merged - 1].1.max(spans[k].1);
            } else {
                spans[merged] = spans[k];
                merged += 1;
            }
        }
        spans.truncate(merged);
        let py = (y as f32 + 0.5) / scale;

        for &(lo, hi) in spans.iter() {
            for x in lo..hi {
                let px = (x as f32 + 0.5) / scale;
                let d = active
                    .iter()
                    .map(|&i| &shapes[i])
                    .filter(|s| s.area.x0 <= x && x < s.area.x1)
                    .map(|s| s.distance(px, py))
                    .fold(f32::MAX, f32::min);
                let cov = ((half + 0.5 - d * scale).clamp(0.0, 1.0) * 255.0) as u32;

                if cov > 0 {
                    put(x, cov);
                }
            }
        }
    }

    /// 返回整个 [`Self::area`] 的覆盖率蒙版：每像素 1 字节（0–255），按行排列。
    pub(crate) fn mask(mut self) -> Box<[u8]> {
        let area = self.area;
        let w = area.width();
        let mut data = vec![0u8; w * (area.y1 - area.y0) as usize];
        for (r, y) in (area.y0..area.y1).enumerate() {
            let row = &mut data[r * w..(r + 1) * w];
            self.row(y, (area.x0, area.x1), |x, cov| {
                row[(x - area.x0) as usize] = cov as u8;
            });
        }
        data.into_boxed_slice()
    }
}

impl Canvas<'_> {
    /// 用 `color` 填充整个画布；alpha 强制为不透明。
    pub fn fill(&mut self, color: u32) {
        let n = (self.stride * self.height).min(self.px.len());
        self.px[..n].fill(color | 0xff00_0000);
    }

    /// 与 [`Self::fill`] 相同，但跳过 `covered` 中的像素（这些像素随后会被不透明的内容覆盖）。
    pub fn fill_except(&mut self, color: u32, covered: Option<Covered>) {
        let Some(covered) = covered else {
            return self.fill(color);
        };
        let all = IRect {
            x0: 0,
            y0: 0,
            x1: self.width as i32,
            y1: self.height as i32,
        };
        for y in 0..self.height as i32 {
            for (a, b) in uncovered(all, Some(covered), y) {
                self.span(y, a, b).fill(color | 0xff00_0000);
            }
        }
    }

    /// 用 `background` 填充整个画布，并依次绘制 `rects` 中的矩形，后者覆盖前者；alpha 强制为
    /// 不透明。
    ///
    /// 结果与先 [`Self::fill`] 再逐个 [`Self::rect`] 相同，但缓冲按地址顺序只写一遍：矩形的
    /// 上下边将画布分为若干横带，带内各行相同，在 `row` 中生成一行后逐行复制。逐个填充时写入
    /// 地址不连续，实测（M4 Pro，2560 × 1640，三个矩形）耗时 0.95 ms，本方法 0.15 ms。
    pub fn fill_layered(&mut self, background: u32, rects: &[(IRect, u32)], row: &mut Vec<u32>) {
        if self.stride == 0 {
            return;
        }
        let (w, h) = (self.width as i32, self.height as i32);
        let n = (self.stride * self.height).min(self.px.len());
        row.clear();
        row.resize(self.stride, 0);

        let mut y = 0;
        while y < h {
            // 横带止于下一条矩形边界。
            let end = rects
                .iter()
                .flat_map(|(r, _)| [r.y0, r.y1])
                .filter(|&edge| edge > y)
                .fold(h, i32::min);
            row.fill(background | 0xff00_0000);
            for &(r, color) in rects {
                let (a, b) = (r.x0.clamp(0, w) as usize, r.x1.clamp(0, w) as usize);
                if r.y0 <= y && y < r.y1 && a < b {
                    row[a..b].fill(color | 0xff00_0000);
                }
            }
            let (from, to) = (y as usize * self.stride, end as usize * self.stride);
            for line in self.px[from.min(n)..to.min(n)].chunks_mut(self.stride) {
                line.copy_from_slice(&row[..line.len()]);
            }
            y = end;
        }
    }

    /// 直接把 `area` 中未被 `covered` 覆盖的像素写为预乘像素 `premul`（不与底色混合，保留 alpha）。
    pub(crate) fn replace_rect(
        &mut self,
        area: IRect,
        premul: u32,
        clip: IRect,
        covered: Option<Covered>,
    ) {
        let Some(v) = self.visible(area, clip) else {
            return;
        };
        for y in v.y0..v.y1 {
            for (a, b) in uncovered(v, covered, y) {
                self.span(y, a, b).fill(premul);
            }
        }
    }

    /// 将已有像素向预乘底色插值，连同透明度一起还原。
    pub(crate) fn fade_rect(&mut self, area: IRect, premul: u32, weight: u32, clip: IRect) {
        let Some(v) = self.visible(area, clip) else {
            return;
        };
        for y in v.y0..v.y1 {
            for pixel in self.row(y, v) {
                *pixel = mix_premul(*pixel, premul, weight);
            }
        }
    }

    /// 绘制实心矩形，跳过 `covered` 中的像素；`color` 不透明时直接覆盖，否则与底色混合。
    pub fn rect(&mut self, area: IRect, color: u32, clip: IRect, covered: Option<Covered>) {
        let Some(v) = self.visible(area, clip) else {
            return;
        };
        let opaque = color >> 24 == 0xff;

        for y in v.y0..v.y1 {
            for (a, b) in uncovered(v, covered, y) {
                let row = self.span(y, a, b);

                if opaque {
                    row.fill(color);
                } else {
                    wide::mix_span(row, color, color >> 24);
                }
            }
        }
    }

    /// 在 `area` 中绘制棋盘格：边长 `cell`（物理像素）的方格，左上角的方格为 `first`，
    /// 与其相邻的为 `second`。
    ///
    /// 两种颜色都必须不透明（alpha 为 `0xff`）。每行按方格切分为多段直接填色：逐格按矩形绘制时
    /// 每格都要单独裁剪和换算坐标，大图上可达上万格。
    pub fn checker(&mut self, area: IRect, cell: usize, (first, second): (u32, u32), clip: IRect) {
        let Some(v) = self.visible(area, clip) else {
            return;
        };
        let cell = cell.max(1);
        for y in v.y0..v.y1 {
            let parity = (y - area.y0) as usize / cell;
            let row = self.span(y, v.x0, v.x1);
            let mut x = v.x0;
            while x < v.x1 {
                let col = (x - area.x0) as usize / cell;
                let end = (area.x0 + ((col + 1) * cell) as i32).min(v.x1);
                let color = if (col + parity).is_multiple_of(2) {
                    first
                } else {
                    second
                };
                row[(x - v.x0) as usize..(end - v.x0) as usize].fill(color);
                x = end;
            }
        }
    }

    /// 绘制一组线段、圆周和圆弧。
    ///
    /// 形状坐标和笔宽 `width` 是逻辑像素，按 `scale` 换算为物理像素。
    ///
    /// 每个像素只取到最近一个形状的距离，因此交叉处只叠加一次颜色，半透明的图标不会在交点处变深。
    pub fn stroke(&mut self, shapes: &[Stroke], width: f32, scale: f32, color: u32, clip: IRect) {
        let Some(mut raster) = StrokeRaster::new(shapes, width, scale) else {
            return;
        };
        let Some(v) = self.visible(raster.area, clip) else {
            return;
        };

        for y in v.y0..v.y1 {
            let row = self.row(y, v);
            raster.row(y, (v.x0, v.x1), |x, cov| {
                let p = &mut row[(x - v.x0) as usize];
                *p = blend(*p, color, cov);
            });
        }
    }

    /// Rasterize one moving segment by touching only the pixels near it on each row.
    pub(crate) fn line(
        &mut self,
        (x0, y0): (f32, f32),
        (x1, y1): (f32, f32),
        width: f32,
        scale: f32,
        color: u32,
        clip: IRect,
    ) {
        let half = width * scale / 2.0;
        let stroke = Stroke::Line(x0, y0, x1, y1);
        let Some(v) = self.visible(stroke.pixel_area(half, scale), clip) else {
            return;
        };
        let (x0, y0, x1, y1) = (x0 * scale, y0 * scale, x1 * scale, y1 * scale);
        let (dx, dy) = (x1 - x0, y1 - y0);
        let len2 = dx * dx + dy * dy;
        let inverse = if len2 > 0.0 { 1.0 / len2 } else { 0.0 };
        let reach = half + 1.0;
        for row in v.y0..v.y1 {
            let y = row as f32 + 0.5 - y0;
            let (lo, hi) = if dy.abs() < 1e-3 {
                (0.0, 1.0)
            } else {
                let (t0, t1) = ((y - reach) / dy, (y + reach) / dy);
                (t0.min(t1).max(0.0), t0.max(t1).min(1.0))
            };
            if lo > hi {
                continue;
            }
            let (a, b) = (x0 + dx * lo, x0 + dx * hi);
            let start = ((a.min(b) - reach - 0.5).floor() as i32).max(v.x0);
            let end = ((a.max(b) + reach + 0.5).ceil() as i32).min(v.x1);
            if start >= end {
                continue;
            }
            for (i, pixel) in self.span(row, start, end).iter_mut().enumerate() {
                let x = (start + i as i32) as f32 + 0.5 - x0;
                let t = ((x * dx + y * dy) * inverse).clamp(0.0, 1.0);
                let (rx, ry) = (x - t * dx, y - t * dy);
                let coverage =
                    ((half + 0.5 - (rx * rx + ry * ry).sqrt()).clamp(0.0, 1.0) * 255.0) as u32;
                if coverage > 0 {
                    *pixel = blend(*pixel, color, coverage);
                }
            }
        }
    }

    /// 绘制 8 位覆盖率蒙版（单色字形），按 `color` 着色后叠加，覆盖率经 `gamma` 映射。
    ///
    /// `area` 的尺寸即为蒙版 `data` 的尺寸。
    ///
    /// # Panics
    ///
    /// `data` 的长度小于 `area` 宽高之积，且可见部分超出 `data` 时 panic。
    pub fn mask(&mut self, area: IRect, data: &[u8], color: u32, gamma: &[u8; 256], clip: IRect) {
        let Some(v) = self.visible(area, clip) else {
            return;
        };
        let (w, cols) = (area.width(), v.width());

        for y in v.y0..v.y1 {
            let src = (y - area.y0) as usize * w + (v.x0 - area.x0) as usize;

            for (p, &m) in self.row(y, v).iter_mut().zip(&data[src..src + cols]) {
                let cov = gamma[m as usize] as u32;

                if cov > 0 {
                    *p = blend(*p, color, cov);
                }
            }
        }
    }

    /// 绘制 8 位覆盖率蒙版（单色字形），按 `color` 着色后叠加；覆盖率已是最终值，不再映射。
    ///
    /// `area` 的尺寸即蒙版 `data` 的尺寸，结果与以恒等映射表调用 [`Canvas::mask`] 相同。
    /// 循环内无分支、无查表：在覆盖率随机的 12×20 像素蒙版上实测每像素约 0.64 ns，
    /// 逐像素查表并判断覆盖率时约 1.48 ns。字形混色是每帧绘制中开销最大的一项。
    ///
    /// # Panics
    ///
    /// `data` 的长度小于 `area` 宽高之积，且可见部分超出 `data` 时 panic。
    pub fn coverage(&mut self, area: IRect, data: &[u8], color: u32, clip: IRect) {
        let alpha = (color >> 24) & 0xff;
        let Some(v) = self.visible(area, clip).filter(|_| alpha > 0) else {
            return;
        };
        let (w, cols) = (area.width(), v.width());
        let rows = (v.y1 - v.y0) as usize;
        let dst_start = (v.y0 as usize - self.top) * self.stride + v.x0 as usize;
        let src_start = (v.y0 - area.y0) as usize * w + (v.x0 - area.x0) as usize;
        let dst = &mut self.px[dst_start..];
        let src = &data[src_start..];

        if alpha == 255 {
            wide::coverage_opaque(dst, src, (self.stride, w), (cols, rows), color);
        } else {
            wide::coverage_alpha(dst, src, (self.stride, w), (cols, rows), color, alpha);
        }
    }

    /// 按字形位图格式 `format` 将 `data` 绘制到 `area`：单色、三通道 LCD 亚像素按 `color` 着色，
    /// 彩色位图以 `color`（0–255）作为整体不透明度叠加。
    pub(crate) fn glyph(
        &mut self,
        format: GlyphFormat,
        area: IRect,
        data: &[u8],
        color: u32,
        clip: IRect,
    ) {
        match format {
            GlyphFormat::Coverage => self.coverage(area, data, color, clip),
            GlyphFormat::Subpixel => self.subpixel(area, data, color, clip),
            GlyphFormat::Color => self.rgba(area, data, color, clip),
        }
    }

    /// 绘制每像素 3 字节（R、G、B 独立覆盖率）的 LCD 亚像素字形位图，按各自通道覆盖率混合 `color`。
    ///
    /// # Panics
    ///
    /// 当 `data` 长度小于 `area` 面积的 3 倍且可见部分超出范围时 panic。
    pub(crate) fn subpixel(&mut self, area: IRect, data: &[u8], color: u32, clip: IRect) {
        let alpha = (color >> 24) & 0xff;
        let Some(v) = self.visible(area, clip).filter(|_| alpha > 0) else {
            return;
        };
        let (w, cols) = (area.width(), v.width());

        for y in v.y0..v.y1 {
            let src = ((y - area.y0) as usize * w + (v.x0 - area.x0) as usize) * 3;
            let coverage = data[src..src + cols * 3].as_chunks::<3>().0;
            for (p, &rgb) in self.row(y, v).iter_mut().zip(coverage) {
                let rgb = match alpha {
                    255 => rgb.map(u32::from),
                    _ => rgb.map(|m| div255(alpha * u32::from(m))),
                };
                match rgb {
                    [0, 0, 0] => {}
                    [r, g, b] if r == g && g == b => *p = mix(*p, color, r),
                    rgb => *p = mix_channels(*p, color, rgb),
                }
            }
        }
    }

    /// 绘制非预乘的 RGBA8 位图（彩色 emoji），整体乘以不透明度 `opacity`（0 至 255）。
    ///
    /// `area` 的尺寸即为位图 `data` 的尺寸。
    ///
    /// # Panics
    ///
    /// `data` 的长度小于 `area` 宽高之积的 4 倍，且可见部分超出 `data` 时 panic。
    pub fn rgba(&mut self, area: IRect, data: &[u8], opacity: u32, clip: IRect) {
        let Some(v) = self.visible(area, clip) else {
            return;
        };
        let (w, cols) = (area.width(), v.width());

        for y in v.y0..v.y1 {
            let src = ((y - area.y0) as usize * w + (v.x0 - area.x0) as usize) * 4;

            let line = data[src..src + cols * 4].as_chunks::<4>().0;
            let out = self.row(y, v);
            // 大幅截图大多不透明。按行判断，整行可直接转通道顺序，避免逐像素混合。
            if opacity == 255 && cols >= 64 && opaque_row(line) {
                for (p, &[r, g, b, _]) in out.iter_mut().zip(line) {
                    *p = u32::from_le_bytes([b, g, r, 255]);
                }
                continue;
            }
            for (p, rgba) in out.iter_mut().zip(line) {
                let [r, g, b, a] = rgba.map(u32::from);
                *p = blend(*p, (a << 24) | (r << 16) | (g << 8) | b, opacity);
            }
        }
    }

    /// 缩小 RGBA 位图时按透明度插值；放大时取最近的像素。
    ///
    /// # Panics
    ///
    /// `data` 的长度小于 `size` 宽高之积的 4 倍时 panic。
    pub fn rgba_scaled(
        &mut self,
        area: IRect,
        (width, height): (usize, usize),
        data: &[u8],
        opacity: u32,
        clip: IRect,
    ) {
        let Some(v) = self.visible(area, clip) else {
            return;
        };
        if width == 0 || height == 0 {
            return;
        }
        let (w, h) = (area.width(), (area.y1 - area.y0) as usize);
        if w <= width && h <= height && (w < width || h < height) {
            let axis = |at: i32, start: i32, src: usize, dst: usize| {
                let point = (((f64::from(at - start) + 0.5) * src as f64 / dst as f64) - 0.5)
                    .clamp(0.0, (src - 1) as f64);
                let first = point as usize;
                (
                    first,
                    (first + 1).min(src - 1),
                    (point - first as f64) as f32,
                )
            };
            let xs: Vec<_> = (v.x0..v.x1).map(|x| axis(x, area.x0, width, w)).collect();
            let pixels = data.as_chunks::<4>().0;
            let pixel = |x: usize, y: usize| &pixels[y * width + x];
            for y in v.y0..v.y1 {
                let (t, b, dy) = axis(y, area.y0, height, h);
                for (out, &(l, r, dx)) in self.row(y, v).iter_mut().zip(&xs) {
                    let (tl, tr, bl, br) = (pixel(l, t), pixel(r, t), pixel(l, b), pixel(r, b));
                    // 大片同色背景的四个采样点相同时，双线性插值仍是原色。
                    if opacity == 255 && tl[3] == 255 && tl == tr && tl == bl && tl == br {
                        *out = u32::from_le_bytes([tl[2], tl[1], tl[0], 255]);
                        continue;
                    }
                    let samples = [
                        (tl, (1.0 - dx) * (1.0 - dy)),
                        (tr, dx * (1.0 - dy)),
                        (bl, (1.0 - dx) * dy),
                        (br, dx * dy),
                    ];
                    let mut rgb = [0.0; 3];
                    let mut opacity_sum = 0.0;
                    for (sample, weight) in samples {
                        let alpha = weight * f32::from(sample[3]);
                        opacity_sum += alpha;
                        for (result, &channel) in rgb.iter_mut().zip(sample) {
                            *result += alpha * f32::from(channel);
                        }
                    }
                    if opacity_sum > 0.0 {
                        let [r, g, b] = rgb.map(|c| (c / opacity_sum).round() as u32);
                        let a = opacity_sum.round() as u32;
                        *out = blend(*out, (a << 24) | (r << 16) | (g << 8) | b, opacity);
                    }
                }
            }
            return;
        }
        // 横向按定点数步进，避免逐像素做除法。小数部分取 32 位：步进的舍入误差逐像素累积，
        // 16 位时放大到数万像素宽的位图在右端偏移可达一个源像素以上。步长向上取整：向下取整
        // 时，位于源像素边界上的目标像素会取到前一个源像素，与竖直方向的整数除法不一致。
        let step = ((width as u64) << 32).div_ceil(w as u64);
        let first = (v.x0 - area.x0) as u64 * step;
        // 只检查实际取样的列，避免放大横图时扫过整张原图的宽度。
        let left = ((first >> 32) as usize).min(width - 1);
        let right = (((first + (v.width() - 1) as u64 * step) >> 32) as usize).min(width - 1) + 1;
        let mut previous_opaque = None;
        for y in v.y0..v.y1 {
            let row = ((y - area.y0) as usize * height / h).min(height - 1);
            // 最近邻放大的连续目标行若来自同一不透明源行，直接复用已转换的像素。
            if previous_opaque == Some(row) {
                let to = (y as usize - self.top) * self.stride + v.x0 as usize;
                let from = to - self.stride;
                self.px.copy_within(from..from + v.width(), to);
                continue;
            }
            let line = &data[row * width * 4..(row + 1) * width * 4];
            let pixels = line.as_chunks::<4>().0;
            if opacity == 255 && v.width() >= 64 && opaque_row(&pixels[left..right]) {
                previous_opaque = Some(row);
                let mut at = first;
                for p in self.row(y, v) {
                    let [r, g, b, _] = pixels[((at >> 32) as usize).min(width - 1)];
                    *p = u32::from_le_bytes([b, g, r, 255]);
                    at += step;
                }
                continue;
            }
            let mut at = first;
            for p in self.row(y, v) {
                let x = ((at >> 32) as usize).min(width - 1) * 4;
                let [r, g, b, a] = [line[x], line[x + 1], line[x + 2], line[x + 3]].map(u32::from);
                *p = blend(*p, (a << 24) | (r << 16) | (g << 8) | b, opacity);
                at += step;
            }
        }
    }

    /// 填充凸多边形 `points`（物理像素，顺序不限方向）。
    ///
    /// 边缘按覆盖率抗锯齿：每行取四条扫描线，分别计算多边形在各扫描线上的左右端点，按横向
    /// 覆盖的长度累加。
    pub fn polygon(&mut self, points: &[(f32, f32)], color: u32, clip: IRect) {
        self.polygon_rows(points, clip, |_| color);
    }

    /// Fill a polygon with one color per physical row and coverage only at its edges.
    pub(crate) fn polygon_rows(
        &mut self,
        points: &[(f32, f32)],
        clip: IRect,
        color_at: impl Fn(i32) -> u32,
    ) {
        if points.len() < 3 {
            return;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for &(x, y) in points {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
        let area = IRect {
            x0: x0.floor() as i32,
            y0: y0.floor() as i32,
            x1: x1.ceil() as i32,
            y1: y1.ceil() as i32,
        };
        let Some(v) = self.visible(area, clip) else {
            return;
        };
        let count = (v.y1 - v.y0) as usize * 4;
        let mut intersections = vec![(f32::MAX, f32::MIN); count];
        let origin = v.y0 as f32;
        let first = |y: f32| (((y - origin) * 4.0 - 0.5).ceil() as usize).min(count);
        // Visit only the subpixel rows that each edge crosses. Long flat spans do not
        // repeatedly test all the short edges around the rounded corners.
        for (&(ax, ay), &(bx, by)) in points.iter().zip(points.iter().cycle().skip(1)) {
            let start = first(ay.min(by));
            let end = first(ay.max(by));
            for (i, (l, r)) in intersections[start..end].iter_mut().enumerate() {
                let sy = origin + 0.125 + (start + i) as f32 * 0.25;
                let x = ax + (sy - ay) / (by - ay) * (bx - ax);
                (*l, *r) = (l.min(x), r.max(x));
            }
        }
        for (offset, samples) in intersections.as_chunks::<4>().0.iter().enumerate() {
            let y = v.y0 + offset as i32;
            let color = color_at(y);
            let alpha = color >> 24;
            if alpha == 0 {
                continue;
            }
            let (mut min, mut max) = (v.x1, v.x0);
            let (mut solid_l, mut solid_r) = (v.x0, v.x1);
            for &(l, r) in samples {
                if l < r {
                    min = min.min((l.floor() as i32).max(v.x0));
                    max = max.max((r.ceil() as i32).min(v.x1));
                    solid_l = solid_l.max(l.ceil() as i32);
                    solid_r = solid_r.min(r.floor() as i32);
                } else {
                    solid_r = v.x0;
                }
            }
            if min >= max {
                continue;
            }
            // Pixels between the common edges of all four samples are fully covered.
            let left = solid_l.clamp(min, max);
            let right = solid_r.clamp(left, max);
            let fill = self.span(y, left, right);
            if alpha == 255 {
                fill.fill(color);
            } else {
                wide::mix_span(fill, color, alpha);
            }
            for (start, end) in [(min, left), (right, max)] {
                for (i, pixel) in self.span(y, start, end).iter_mut().enumerate() {
                    let x = (start + i as i32) as f32;
                    let coverage: f32 = samples
                        .iter()
                        .map(|&(l, r)| (r.min(x + 1.0) - l.max(x)).clamp(0.0, 1.0) * 0.25)
                        .sum();
                    *pixel = blend(*pixel, color, (coverage * 255.0).round() as u32);
                }
            }
        }
    }

    /// 返回 `area` 落在裁剪框和画布内的部分；为空时返回 `None`。
    fn visible(&self, area: IRect, clip: IRect) -> Option<IRect> {
        let v = area.intersect(clip).intersect(self.region);
        (!v.is_empty()).then_some(v)
    }

    fn row(&mut self, y: i32, v: IRect) -> &mut [u32] {
        self.span(y, v.x0, v.x1)
    }

    /// 返回第 `y` 行中 `x0..x1` 这一段像素。
    fn span(&mut self, y: i32, x0: i32, x1: i32) -> &mut [u32] {
        let start = (y as usize - self.top) * self.stride;
        &mut self.px[start + x0 as usize..start + x1 as usize]
    }
}

/// 不透明圆角矩形必然完全覆盖的像素范围。
///
/// 距上下边都不小于半径的行整行被覆盖，其余行去掉左右各一个半径，范围与 `Canvas::rounded_rect`
/// 绘制为实心的像素相同。先于该矩形绘制在其下方的阴影、边框和遮罩可以跳过这些像素，因为这些
/// 像素随后会被覆盖；大卡片上可以省去这部分像素的混合计算。
#[derive(Debug, Clone, Copy)]
pub struct Covered {
    /// 圆角矩形的范围（物理像素）。
    area: IRect,
    /// 圆角半径向上取整后的像素数，已夹取到短边的一半以内。
    r: i32,
}

impl Covered {
    /// 创建覆盖范围：`area` 是矩形，`radius` 是圆角半径（物理像素）。
    pub(crate) fn new(area: IRect, radius: f32) -> Self {
        let limit = ((area.x1 - area.x0).min(area.y1 - area.y0) as f32 / 2.0).max(0.0);
        Covered {
            area,
            r: radius.clamp(0.0, limit).ceil() as i32,
        }
    }

    /// 返回第 `y` 行被覆盖的列区间 `(x0, x1)`，左闭右开；没有时为空区间。
    fn span(self, y: i32) -> (i32, i32) {
        let a = self.area;
        if y < a.y0 || y >= a.y1 {
            (0, 0)
        } else if y >= a.y0 + self.r && y < a.y1 - self.r {
            (a.x0, a.x1)
        } else {
            (a.x0 + self.r, a.x1 - self.r)
        }
    }
}

/// 返回可见范围 `v` 的第 `y` 行中未被 `covered` 覆盖的部分：最多左右两段，空的段起止相同。
fn uncovered(v: IRect, covered: Option<Covered>, y: i32) -> [(i32, i32); 2] {
    let Some((c0, c1)) = covered.map(|c| c.span(y)).filter(|(c0, c1)| c0 < c1) else {
        return [(v.x0, v.x1), (v.x1, v.x1)];
    };
    let left_end = c0.clamp(v.x0, v.x1);
    let right_start = c1.clamp(left_end, v.x1);
    [(v.x0, left_end), (right_start, v.x1)]
}

#[cfg(test)]
mod tests;
