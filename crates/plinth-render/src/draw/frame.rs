//! 一帧的绘制：矩形、圆角矩形、描边、文字、图片、阴影，以及裁剪和整体不透明度。
//!
//! [`Frame`] 持有本帧的画布与各个缓存，把逻辑像素坐标换算成物理像素后交给 [`Canvas`] 绘制。

use std::sync::Arc;

use super::*;
use crate::draw::canvas::BLEND_COST;
use crate::draw::vector::VectorScratch;
use crate::text::antialias::Raster;
use crate::text::complex::{Cluster, needs_shaping};
use plinth_emoji as sequence;

mod card;
mod cells;
mod text;
mod vector;

pub use card::{JoinedTab, ShadowLayer};
pub use cells::CellPainter;

/// 待合并字形队列达到该上限时立即冲刷，避免长时间积攒过大向量。
const PENDING_LIMIT: usize = 4096;

struct GlyphOp {
    data: Arc<[u8]>,
    area: IRect,
    clip: IRect,
    color: u32,
    format: GlyphFormat,
}

/// 延迟并发混合的字形队列；遇到重叠的非字形绘制或帧结束时统一按行带冲刷。
#[derive(Default)]
pub(crate) struct Pending {
    ops: Vec<GlyphOp>,
    bounds: Option<IRect>,
    pixels: usize,
}

impl Pending {
    /// 清空队列状态，保留已分配容量以实现稳态零分配。
    pub(crate) fn clear(&mut self) {
        self.ops.clear();
        self.bounds = None;
        self.pixels = 0;
    }
}

/// 一帧的绘制上下文：画布、字形缓存、覆盖率表和裁剪区域。
///
/// 绘制命令按调用顺序直接写入缓冲，后绘制的内容覆盖先绘制的内容；
/// 所有入口都受 `limit` 与 `opacity` 约束。
pub struct Frame<'a> {
    pub(crate) canvas: Canvas<'a>,
    /// 字形缓存，与 [`Renderer`] 共用。
    pub(crate) glyphs: &'a mut GlyphCache,
    /// 描边蒙版缓存，与 [`Renderer`] 共用。
    pub(crate) strokes: &'a mut StrokeCache,
    /// 覆盖率映射表，来自 [`Renderer`]。
    pub(crate) gamma: &'a [u8; 256],
    /// `gamma` 是否为深色背景的映射表，用作字形缓存键的一部分。
    pub(crate) dark: bool,
    /// 屏幕缩放系数（每个逻辑像素对应的物理像素数）。
    pub(crate) scale: f32,
    /// 本帧画布的范围（逻辑像素）。
    pub(crate) bounds: Rect,
    /// 裁剪上限：不论各个调用传入的裁剪框是什么，绘制都不会超出该范围。
    ///
    /// 由 [`Frame::within`] 临时缩小。
    pub(crate) limit: Rect,
    /// 整体不透明度（0–1），所有绘制的颜色都乘以它。
    ///
    /// 由 [`Frame::with_opacity`] 临时相乘。
    pub(crate) opacity: f32,
    /// 颜色混合的底色和原色保留的比例，见 [`Frame::with_fade`]。
    pub(crate) toward: Option<(Color, f32)>,
    /// 背景色，`0xAARRGGBB`。
    pub(crate) background: u32,
    /// 文字抗锯齿策略。
    pub(crate) antialias: TextAntialias,
    /// 画布是否不透明（透明离屏画布退回灰度文字抗锯齿）。
    pub(crate) opaque: bool,
    /// 已随背景色绘制的底色矩形（物理像素），见 [`Frame::base`]。
    pub(crate) based: &'a [(IRect, u32)],
    /// 待并发混合的字形队列；单线程或透明离屏帧为 `None`。
    pub(crate) pending: Option<&'a mut Pending>,
    /// 复用的矢量与渐变光栅化工作区。
    pub(crate) vector: &'a mut VectorScratch,
    /// macOS 窗口帧上的硬件光标列表；为 `None` 时走软件绘制。
    pub(crate) hardware_carets: Option<&'a mut Vec<CaretOverlay>>,
}

impl<'a> Frame<'a> {
    /// 把队列中尚未绘制的字形按行带并发混合到画布上。
    pub(crate) fn flush(&mut self) {
        let Some(pending) = self.pending.as_deref_mut() else {
            return;
        };
        let Some(bounds) = pending.bounds.take() else {
            return;
        };
        let (shape, stride, threads) =
            (self.canvas.shape(), self.canvas.stride, self.canvas.threads);
        let (ops, work) = (&pending.ops, pending.pixels * BLEND_COST);
        let lines = self.canvas.lines(bounds.y0, bounds.y1);
        crate::parallel::bands(lines, stride, threads, work, |first, band| {
            let mut band = Canvas::band(band, bounds.y0 as usize + first, shape);
            for op in ops {
                // 各行带共用同一份字形列表，只混合与当前行带相交的字形。
                if op.area.y1 <= band.region.y0 || op.area.y0 >= band.region.y1 {
                    continue;
                }
                band.glyph(op.format, op.area, &op.data, op.color, op.clip);
            }
        });
        pending.ops.clear();
        pending.pixels = 0;
    }

    /// 当待绘制字形与 `area` 重叠时立即冲刷队列，保证后续图形严格按调用顺序覆盖字形。
    fn settle(&mut self, area: IRect) {
        let overlaps = (self.pending.as_deref())
            .and_then(|p| p.bounds)
            .is_some_and(|bounds| !bounds.intersect(area).is_empty());
        if overlaps {
            self.flush();
        }
    }

    /// 把一条字形位图压入并发混合队列，或在禁用队列时直接混合到画布。
    fn push_glyph(
        &mut self,
        area: IRect,
        clip: IRect,
        data: Arc<[u8]>,
        format: GlyphFormat,
        packed_color: u32,
    ) {
        let visible = area.intersect(clip).intersect(self.canvas.region);
        let transparent = match format {
            GlyphFormat::Color => packed_color == 0,
            GlyphFormat::Coverage | GlyphFormat::Subpixel => (packed_color >> 24) == 0,
        };
        if visible.is_empty() || transparent {
            return;
        }
        let Some(pending) = self.pending.as_deref_mut() else {
            self.canvas.glyph(format, area, &data, packed_color, clip);
            return;
        };
        pending.bounds = Some(pending.bounds.map_or(visible, |b| b.union(visible)));
        pending.pixels += visible.pixels();
        pending.ops.push(GlyphOp {
            data,
            area,
            clip,
            color: packed_color,
            format,
        });
        if pending.ops.len() >= PENDING_LIMIT {
            self.flush();
        }
    }

    /// 返回本帧画布的范围（逻辑像素），原点在左上角。
    ///
    /// 窗口绘制时即整个窗口。
    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    /// 尝试登记一枚硬件光标层（仅 macOS 窗口渲染器可用）；成功登记返回 `true`，
    /// 调用方无需再向画布软件绘制光标。
    pub fn push_hardware_caret(&mut self, rect: Rect, color: Color, radius: f32) -> bool {
        let Some(list) = &mut self.hardware_carets else {
            return false;
        };
        let clipped = rect.intersect(self.limit);
        if clipped.w > 0.0 && clipped.h > 0.0 {
            list.push(CaretOverlay {
                rect: clipped,
                color,
                radius,
            });
        }
        true
    }

    /// 在 `clip` 之内执行 `paint`，结束后恢复调用前的裁剪区域，返回 `paint` 的结果。
    ///
    /// `paint` 中的所有绘制都不会超出 `clip`，不论各个调用传入的裁剪框是什么。滚动区域（设置页、
    /// 列表）以此兜底：区域内任一调用传入的裁剪框只覆盖其自身范围时，滚动到边缘后该调用会绘制到
    /// 区域之外。可以嵌套，内层的有效范围不会超出外层。
    pub fn within<R>(&mut self, clip: Rect, paint: impl FnOnce(&mut Self) -> R) -> R {
        let outer = self.limit;
        self.limit = outer.intersect(clip);
        let result = paint(self);
        self.limit = outer;
        result
    }

    /// 在 `area` 中按 `factor` 绘制，将同一块物理区域换算成缩放后的逻辑坐标交给调用方。
    /// 字形与矢量直接以目标分辨率栅格化，外层裁剪不变。
    pub fn within_scaled(&mut self, area: Rect, factor: f32, paint: impl FnOnce(&mut Self, Rect)) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let logical = |r: Rect| Rect::new(r.x / factor, r.y / factor, r.w / factor, r.h / factor);
        let (scale, bounds, limit) = (self.scale, self.bounds, self.limit);
        self.scale *= factor;
        self.bounds = logical(bounds);
        self.limit = logical(limit.intersect(area));
        paint(self, logical(area));
        (self.scale, self.bounds, self.limit) = (scale, bounds, limit);
    }

    /// 返回 `clip` 受当前裁剪框与绘制脏区约束后的物理像素裁剪范围；若基线明显落在脏区上下之外则
    /// 返回空矩形，便于整行直接跳过字形查找与整形。
    #[inline]
    fn text_clip_px(&self, size: f32, baseline: f32, clip: Rect) -> IRect {
        let clip_px = clip
            .intersect(self.limit)
            .to_pixels_outer(self.scale)
            .intersect(self.canvas.region);
        if clip_px.is_empty() {
            return clip_px;
        }
        let baseline_px = (baseline * self.scale).round() as i32;
        let margin = (size * self.scale * 1.8).ceil() as i32 + 4;
        if baseline_px + margin < clip_px.y0 || baseline_px - margin > clip_px.y1 {
            return IRect::new(0, 0, 0, 0);
        }
        clip_px
    }

    /// 仅当 `clip` 与当前帧脏区存在交集时才缩窄裁剪框并执行 `paint`。
    pub fn within_damage(&mut self, clip: Rect, paint: impl FnOnce(&mut Self)) {
        self.within(clip, |frame| {
            if !frame
                .limit
                .to_pixels_outer(frame.scale)
                .intersect(frame.canvas.region)
                .is_empty()
            {
                paint(frame);
            }
        });
    }

    /// 判断 `rect`（受当前裁剪限束）是否与当前绘制脏区相交。
    pub fn intersects_damage(&self, rect: Rect) -> bool {
        !rect
            .intersect(self.limit)
            .to_pixels_outer(self.scale)
            .intersect(self.canvas.region)
            .is_empty()
    }

    /// 返回当前绘制脏区（逻辑像素）。
    pub fn damage_rect(&self) -> Rect {
        let r = self.canvas.region;
        let s = self.scale;
        Rect::new(
            r.x0 as f32 / s,
            r.y0 as f32 / s,
            r.width() as f32 / s,
            r.height() as f32 / s,
        )
    }

    /// 以整体不透明度 `opacity`（0–1，与外层的相乘）执行 `paint`，用于浮层的淡入淡出。
    ///
    /// 其中绘制的矩形、描边、阴影、文字和图片都按比例变淡。各部分分别变淡后再叠加，重叠处会比
    /// 单独一层略深；淡入淡出只持续一百多毫秒，这种加深难以察觉。
    pub fn with_opacity<R>(&mut self, opacity: f32, paint: impl FnOnce(&mut Self) -> R) -> R {
        let outer = self.opacity;
        self.opacity = outer * opacity.clamp(0.0, 1.0);
        let result = paint(self);
        self.opacity = outer;
        result
    }

    /// 执行 `paint`，其中绘制的颜色按 `amount`（0–1）向纯色底 `backdrop` 混合。
    ///
    /// 不透明的颜色仍不透明，重叠处保持遮挡；图片按不透明度变淡。
    pub fn with_fade<R>(
        &mut self,
        backdrop: Color,
        amount: f32,
        paint: impl FnOnce(&mut Self) -> R,
    ) -> R {
        if amount >= 1.0 {
            return paint(self);
        }
        let outer = self.toward.replace((backdrop, amount.clamp(0.0, 1.0)));
        let result = paint(self);
        self.toward = outer;
        result
    }

    /// 临时将画布标记为非不透明执行 `paint`（用于半透明背景上的区域，使文字抗锯齿自动退回灰度，
    /// 避免在透明或毛玻璃底色上出现 LCD 亚像素彩边），结束后恢复原先的 `opaque` 状态。
    pub fn with_translucent<T>(&mut self, paint: impl FnOnce(&mut Self) -> T) -> T {
        let was = self.opaque;
        self.opaque = false;
        let result = paint(self);
        self.opaque = was;
        result
    }

    /// 保存画面上 `rect`（逻辑像素，先裁剪到画面之内）中当前的像素。
    ///
    /// 之后可用 [`Self::restore_tinted`] 写回该位置，或用 [`Self::blend_snapshot`] 作为图层叠加。
    /// 用于动画：动画开始时绘制并保存一次，动画过程中每帧直接复用，无需每帧重绘不变的内容。
    pub fn snapshot(&mut self, rect: Rect) -> Snapshot {
        self.flush();
        let (area, px) = self.canvas.copy(rect.to_pixels(self.scale));
        Snapshot {
            area,
            px,
            scale: self.scale,
        }
    }

    /// 与 [`Self::snapshot`] 相同，但保存到已有的 `snapshot` 并复用其像素缓冲。
    ///
    /// 用于每帧都要保存的场景。每帧新分配数 MB 的副本再释放时，macOS 的分配器会保留释放的大块
    /// 内存而不归还系统，打开 `⌘P` 面板时物理内存会多占用三十多 MB。
    pub fn snapshot_into(&mut self, rect: Rect, snapshot: &mut Snapshot) {
        self.flush();
        snapshot.area = self
            .canvas
            .copy_into(rect.to_pixels(self.scale), &mut snapshot.px);
        snapshot.scale = self.scale;
    }

    /// 把快照 `snapshot` 写回其保存时的位置，同时叠加一层颜色 `tint`（乘以整体不透明度）。
    ///
    /// 用于恢复下方的窗口内容并叠加遮罩，一次完成。`tint` 全透明时直接写回；缩放系数改变
    /// （切换显示器）时不写回。
    pub fn restore_tinted(&mut self, snapshot: &Snapshot, tint: Color) {
        if snapshot.scale == self.scale {
            self.settle(snapshot.area);
            let tint = self.faded(tint);
            self.canvas
                .paste_tinted(snapshot.area, &snapshot.px, tint.argb());
        }
    }

    /// 把快照 `snapshot` 作为圆角半径为 `radius`（逻辑像素）的卡片叠加到当前画面上。
    ///
    /// 以卡片中心缩放 `scale`，整体按 `opacity` 叠加，圆角之外保持不变。[`Self::with_opacity`]
    /// 逐个图形应用不透明度，本方法则使整张卡片一起淡入淡出、一起缩放。缩放系数改变时不绘制。
    pub fn blend_snapshot(&mut self, snapshot: &Snapshot, radius: f32, opacity: f32, scale: f32) {
        if snapshot.scale == self.scale {
            self.settle(snapshot.area);
            let radius = radius * self.scale;
            self.canvas
                .blend_layer(snapshot.area, &snapshot.px, opacity, scale, radius);
        }
    }

    /// 把快照 `snapshot` 绕画布逻辑坐标 `pivot` 缩放 `scale`、平移 `offset` 后，以圆角 `radius`
    /// （逻辑像素）和整体不透明度 `opacity`（0–1）叠加到 `clip` 区域内。
    ///
    /// 用于进入/退出文件夹等全区域平滑过渡；缩放系数改变时不绘制。
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    pub fn blend_snapshot_transformed(
        &mut self,
        snapshot: &Snapshot,
        pivot: (f32, f32),
        offset: (f32, f32),
        scale: f32,
        radius: f32,
        opacity: f32,
        clip: Rect,
    ) {
        if snapshot.scale != self.scale {
            return;
        }
        let s = self.scale;
        let clip = clip
            .intersect(self.limit)
            .to_pixels_outer(s)
            .intersect(self.canvas.region);
        if clip.is_empty() {
            return;
        }
        self.settle(clip);
        self.canvas.blend_layer_at(
            snapshot.area,
            &snapshot.px,
            (pivot.0 * s, pivot.1 * s),
            (offset.0 * s, offset.1 * s),
            scale,
            radius * s,
            opacity * self.opacity,
            clip,
        );
    }

    /// 返回乘以整体不透明度之后的颜色。
    fn faded(&self, color: Color) -> Color {
        let color = match self.toward {
            Some((b, k)) => Color {
                r: b.r + (color.r - b.r) * k,
                g: b.g + (color.g - b.g) * k,
                b: b.b + (color.b - b.b) * k,
                a: color.a,
            },
            None => color,
        };
        color.alpha(color.a * self.opacity)
    }

    /// 返回绘制图片时的整体不透明度（0–255）。
    fn pixel_opacity(&self) -> u32 {
        let fade = self.toward.map_or(1.0, |(_, k)| k);
        (self.opacity * fade * 255.0).round() as u32
    }

    /// 返回屏幕缩放系数（每个逻辑像素对应的物理像素数，Retina 屏幕上为 2）。
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// 绘制一张非预乘的 RGBA 图像，与屏幕像素一一对应，左上角在 `(x, y)`。
    ///
    /// `rgba` 含 `width` × `height` 个物理像素，`(x, y)` 是逻辑像素，四舍五入到物理像素。图像
    /// 不缩放，需要缩放时由调用方先处理。超出 `clip` 的部分不绘制；`rgba` 不足
    /// `width * height * 4` 字节时不绘制。
    pub fn pixels(&mut self, (x, y): (f32, f32), width: u32, height: u32, rgba: &[u8], clip: Rect) {
        let opacity = self.pixel_opacity();
        if opacity == 0 || rgba.len() < (width as usize) * (height as usize) * 4 {
            return;
        }
        let area = IRect::new(
            (x * self.scale).round() as i32,
            (y * self.scale).round() as i32,
            width as i32,
            height as i32,
        );
        let clip = clip.intersect(self.limit).to_pixels_outer(self.scale);
        self.settle(area.intersect(clip));
        self.canvas.rgba(area, rgba, opacity, clip);
    }

    /// 把一张非预乘的 RGBA 图像缩放到 `rect`（逻辑像素）绘制。缩小时按透明度插值，放大时取最近的像素。
    ///
    /// 用于暂时显示尺寸不符的图像（例如缩放过渡期间）。超出 `clip` 的部分不绘制；`rgba` 不足
    /// `width * height * 4` 字节时不绘制。
    pub fn pixels_scaled(&mut self, rect: Rect, width: u32, height: u32, rgba: &[u8], clip: Rect) {
        let opacity = self.pixel_opacity();
        let size = (width as usize, height as usize);
        if opacity == 0 || rgba.len() < size.0 * size.1 * 4 {
            return;
        }
        let area = rect.to_pixels(self.scale);
        let clip = clip.intersect(self.limit).to_pixels_outer(self.scale);
        self.settle(area.intersect(clip));
        self.canvas.rgba_scaled(area, size, rgba, opacity, clip);
    }

    /// 在 `rect` 中绘制棋盘格（透明图片的底色），超出 `clip` 的部分不绘制。
    ///
    /// 方格边长 `cell`（逻辑像素），左上角的方格为 `first`，与其相邻的为 `second`。两种颜色都
    /// 不透明时按行一次填色；有半透明（淡入淡出）时逐格绘制。两种情况都只处理 `clip` 内的
    /// 方格，耗时与 `rect` 超出 `clip` 的部分无关。
    pub fn checker(&mut self, rect: Rect, cell: f32, (first, second): (Color, Color), clip: Rect) {
        if self.opacity >= 1.0 && self.toward.is_none() && first.a >= 1.0 && second.a >= 1.0 {
            let area = rect.to_pixels(self.scale);
            let cell = (cell * self.scale).round().max(1.0) as usize;
            let clip = clip.intersect(self.limit).to_pixels_outer(self.scale);
            self.settle(area.intersect(clip));
            self.canvas
                .checker(area, cell, (first.argb(), second.argb()), clip);
            return;
        }
        let seen = rect.intersect(clip).intersect(self.limit);
        if seen.w <= 0.0 || seen.h <= 0.0 || cell <= 0.0 {
            return;
        }
        self.rect_clipped(rect, second, 0.0, clip);
        // 与 `seen` 相交的方格的行、列范围；行号与列号之和为偶数的方格为 `first`。
        let span = |from: f32, to: f32| {
            (
                (from / cell).floor().max(0.0) as usize,
                (to / cell).ceil() as usize,
            )
        };
        let (left, right) = span(seen.x - rect.x, seen.right() - rect.x);
        let (top, bottom) = span(seen.y - rect.y, seen.bottom() - rect.y);
        for row in top..bottom {
            for col in (left + (left + row) % 2..right).step_by(2) {
                let x = rect.x + col as f32 * cell;
                let square = Rect::new(x, rect.y + row as f32 * cell, cell, cell);
                self.rect_clipped(square.intersect(rect), first, 0.0, clip);
            }
        }
    }

    /// 绘制本帧的底色矩形 `rects`，后者覆盖前者；须为本帧的第一次绘制。
    ///
    /// `rects` 与 [`Renderer::base_next_frame`] 声明的一致时已由渲染器绘制，直接返回；未声明时
    /// 逐个绘制；不一致时重新填充背景色后绘制。三种情况的画面相同。
    pub fn base(&mut self, rects: &[(Rect, Color)]) {
        let scale = self.scale;
        let painted = self.based.len() == rects.len()
            && (self.based.iter().zip(rects)).all(|(&(area, argb), &(rect, color))| {
                area == rect.to_pixels(scale) && argb == color.argb()
            });
        if painted {
            return;
        }
        if !self.based.is_empty() {
            self.flush();
            let all = IRect::new(0, 0, self.canvas.width as i32, self.canvas.height as i32);
            let background = self.background | 0xff00_0000;
            self.canvas.rect(all, background, all, None);
        }
        for &(rect, color) in rects {
            self.rect(rect, color);
        }
    }

    /// 将矩形 `rect` 直接替换为预乘像素 `color`（不与当前画布底色混合，保留 alpha），
    /// 超出 [`Self::bounds`] 的部分被裁剪。
    pub fn clear_rect(&mut self, rect: Rect, color: Color) {
        self.clear_rect_clipped(rect, color, self.bounds);
    }

    /// 将矩形 `rect` 直接替换为预乘像素 `color`（不与当前画布底色混合，保留 alpha），
    /// 超出 `clip` 的部分不绘制。
    pub fn clear_rect_clipped(&mut self, rect: Rect, color: Color, clip: Rect) {
        let color = self.faded(color);
        if rect.w <= 0.0 || rect.h <= 0.0 {
            return;
        }
        let area = rect.to_pixels(self.scale);
        let clip = clip.intersect(self.limit).to_pixels_outer(self.scale);
        self.settle(area.intersect(clip));
        let premul = canvas::premultiply_argb(color.argb());
        self.canvas.replace_rect(area, premul, clip, None);
    }

    /// 将矩形内的内容逐渐淡回 `backdrop`，`amount` 为 1 时完全恢复底色及其透明度。
    /// 与叠加半透明色块不同，已经是该底色的像素保持不变。
    pub fn fade_rect_to(&mut self, rect: Rect, backdrop: Color, amount: f32) {
        let amount = amount.clamp(0.0, 1.0);
        if backdrop.a >= 1.0 {
            self.rect(rect, backdrop.alpha(amount));
            return;
        }
        let weight = (amount * self.opacity * 255.0).round() as u32;
        if weight == 0 || rect.w <= 0.0 || rect.h <= 0.0 {
            return;
        }
        let area = rect.to_pixels(self.scale);
        let clip = self.limit.to_pixels_outer(self.scale);
        self.settle(area.intersect(clip));
        let color = self.faded(backdrop).alpha(backdrop.a);
        self.canvas
            .fade_rect(area, canvas::premultiply_argb(color.argb()), weight, clip);
    }

    /// 绘制一个直角矩形，超出 [`Self::bounds`] 的部分被裁剪。
    pub fn rect(&mut self, rect: Rect, color: Color) {
        self.rect_clipped(rect, color, 0.0, self.bounds);
    }

    /// 绘制一个圆角矩形，四个角的半径都是 `radius`（逻辑像素）。
    pub fn rounded(&mut self, rect: Rect, color: Color, radius: f32) {
        self.rect_clipped(rect, color, radius, self.bounds);
    }

    /// 绘制矩形，`radius` 大于 0 时为圆角矩形，超出 `clip` 的部分不绘制。
    pub fn rect_clipped(&mut self, rect: Rect, color: Color, radius: f32, clip: Rect) {
        self.rect_corners(rect, color, [radius; 4], clip);
    }

    /// 绘制四个角半径各不相同的圆角矩形，`radii` 依次是左上、右上、右下、左下（逻辑像素）。
    pub fn rect_corners(&mut self, rect: Rect, color: Color, radii: [f32; 4], clip: Rect) {
        let color = self.faded(color);
        if rect.w <= 0.0 || rect.h <= 0.0 || color.a <= 0.0 {
            return;
        }

        let area = rect.to_pixels(self.scale);
        let clip = clip.intersect(self.limit).to_pixels_outer(self.scale);
        self.settle(area.intersect(clip));

        if radii.iter().any(|&r| r > 0.0) {
            let radii = radii.map(|r| r * self.scale);
            self.canvas
                .rounded_rect(area, radii, color.argb(), clip, None);
        } else {
            self.canvas.rect(area, color.argb(), clip, None);
        }
    }

    /// 返回不透明的圆角矩形 `rect`（圆角半径 `radius`，逻辑像素）必然覆盖的像素。
    ///
    /// 绘制位于该矩形下方的阴影、边框和遮罩时传入该值，可跳过这些随后会被覆盖的像素。
    pub fn covered(&self, rect: Rect, radius: f32) -> Covered {
        Covered::new(rect.to_pixels(self.scale), radius * self.scale)
    }

    /// 绘制圆角矩形并跳过 `covered` 中的像素；用于绘制不透明卡片下方的边框和遮罩。
    pub fn rect_except(&mut self, rect: Rect, color: Color, radius: f32, covered: Covered) {
        let color = self.faded(color);
        if rect.w <= 0.0 || rect.h <= 0.0 || color.a <= 0.0 {
            return;
        }
        let area = rect.to_pixels(self.scale);
        let clip = self.limit.to_pixels_outer(self.scale);
        self.settle(area.intersect(clip));
        let radii = [radius * self.scale; 4];
        self.canvas
            .rounded_rect(area, radii, color.argb(), clip, Some(covered));
    }

    /// 把矩形 `rect` 四角半径为 `radius`（逻辑像素）的圆弧外侧填充为 `color`，使其显示为圆角矩形。
    ///
    /// 先绘制 `rect` 内的内容，最后用外侧的底色修整四角。
    pub fn round_corners(&mut self, rect: Rect, radius: f32, color: Color) {
        let color = self.faded(color);
        if rect.w <= 0.0 || rect.h <= 0.0 || color.a <= 0.0 {
            return;
        }
        let area = rect.to_pixels(self.scale);
        let clip = self.limit.to_pixels_outer(self.scale);
        self.settle(area.intersect(clip));
        self.canvas
            .round_corners(area, radius * self.scale, color.argb(), clip);
    }

    /// 为整帧应用窗口外框效果：按 `radius`（逻辑像素）裁出透明圆角（`transparent_corners`
    /// 为真时），并沿窗口四边内侧绘制宽 `border_width`（逻辑像素，非零时至少 1 物理像素）的描边。
    pub fn window_frame(
        &mut self,
        radius: f32,
        border_width: f32,
        border: Color,
        transparent_corners: bool,
    ) {
        self.flush();
        let border_px = if border_width > 0.0 {
            (border_width * self.scale).max(1.0)
        } else {
            0.0
        };
        self.canvas.window_frame(
            radius * self.scale,
            border_px,
            border.argb(),
            transparent_corners,
        );
    }

    /// 用宽 `width`（逻辑像素）的笔绘制一组线段、圆周和圆弧，用于绘制图标。
    ///
    /// 图标大小的一组形状只在第一次绘制时逐像素计算覆盖率并存为蒙版，之后按颜色叠加（见
    /// `StrokeCache`），结果与直接描边相同。
    pub fn stroke(&mut self, shapes: &[Stroke], width: f32, color: Color, clip: Rect) {
        let color = self.faded(color);
        if color.a <= 0.0 {
            return;
        }

        let clip = clip
            .intersect(self.limit)
            .to_pixels_outer(self.scale)
            .intersect(self.canvas.region);
        if clip.is_empty() {
            return;
        }
        self.settle(clip);
        match self.strokes.get(shapes, width, self.scale) {
            // 描边的覆盖率已是线性值，不经过文字使用的覆盖率映射。
            Some((area, mask)) => {
                self.canvas
                    .mask(area, mask, color.argb(), &LINEAR_COVERAGE, clip)
            }
            None => self
                .canvas
                .stroke(shapes, width, self.scale, color.argb(), clip),
        }
    }

    /// 与 [`Self::stroke`] 相同，但先将非旋转的横竖直线和细小圆点对齐到物理像素网格以保持边缘锐利。
    pub fn stroke_snapped(&mut self, shapes: &[Stroke], width: f32, color: Color, clip: Rect) {
        thread_local! {
            static SNAPPED: std::cell::RefCell<Vec<Stroke>> = const { std::cell::RefCell::new(Vec::new()) };
        }
        SNAPPED.with(|scratch| {
            let mut snapped = scratch.borrow_mut();
            crate::draw::snap::snap_strokes(shapes, width, self.scale, &mut snapped);
            self.stroke(&snapped, width, color, clip);
        });
    }

    /// Draw a changing line segment without populating the icon mask cache.
    pub fn line(&mut self, from: (f32, f32), to: (f32, f32), width: f32, color: Color, clip: Rect) {
        let color = self.faded(color);
        if color.a > 0.0 {
            let clip = clip.intersect(self.limit).to_pixels_outer(self.scale);
            self.settle(clip);
            self.canvas
                .line(from, to, width, self.scale, color.argb(), clip);
        }
    }

    /// 填充凸多边形 `points`（逻辑像素），边缘抗锯齿。
    ///
    /// 用于 Markdown 预览中的图表（菱形、箭头）。
    pub fn polygon(&mut self, points: &[(f32, f32)], color: Color, clip: Rect) {
        let color = self.faded(color);
        if color.a <= 0.0 {
            return;
        }
        let s = self.scale;
        let scaled: Vec<(f32, f32)> = points.iter().map(|&(x, y)| (x * s, y * s)).collect();
        let clip = clip
            .intersect(self.limit)
            .to_pixels_outer(s)
            .intersect(self.canvas.region);
        if clip.is_empty() {
            return;
        }
        self.settle(clip);
        self.canvas.polygon(&scaled, color.argb(), clip);
    }

    /// Fill a polygon with a vertical gradient between two color stops, clamped outside the stops.
    pub fn polygon_gradient(
        &mut self,
        points: &[(f32, f32)],
        (top, from): (f32, Color),
        (bottom, to): (f32, Color),
        clip: Rect,
    ) {
        let (from, to) = (self.faded(from), self.faded(to));
        if from.a <= 0.0 && to.a <= 0.0 {
            return;
        }
        let s = self.scale;
        let scaled: Vec<_> = points.iter().map(|&(x, y)| (x * s, y * s)).collect();
        let clip = clip
            .intersect(self.limit)
            .to_pixels_outer(s)
            .intersect(self.canvas.region);
        if clip.is_empty() {
            return;
        }
        self.settle(clip);
        let start = top * s;
        let length = ((bottom - top) * s).max(f32::EPSILON);
        self.canvas.polygon_rows(&scaled, clip, |row| {
            let t = ((row as f32 + 0.5 - start) / length).clamp(0.0, 1.0);
            let lerp = |a, b| a + (b - a) * t;
            Color {
                r: lerp(from.r, to.r),
                g: lerp(from.g, to.g),
                b: lerp(from.b, to.b),
                a: lerp(from.a, to.a),
            }
            .argb()
        });
    }

    /// 在量字前按需加载标题或强调字体。
    pub fn prepare_font(&mut self, kind: FontKind) {
        self.glyphs.fonts.prepare(kind);
    }

    /// 返回字符 `c` 的墨迹在基线上方、下方的高度（逻辑像素，下方为正）。
    ///
    /// 空白等没有墨迹的字符返回 `None`。排版公式时据此确定根号、分数线、括号的高度。
    pub fn ink(&mut self, kind: FontKind, faux: Faux, size: f32, c: char) -> Option<(f32, f32)> {
        let Resolved {
            slot,
            glyph,
            faux_bold,
            ..
        } = self.glyphs.lookup_faux(kind, faux, size, c);
        let s = self.scale;
        let eff_size = size * self.glyphs.slot_scale(kind, slot);
        let (_, hinted) = self
            .glyphs
            .raster_for(slot, eff_size * s, self.antialias, self.opaque);
        let optical = self.glyphs.optical_for(slot, eff_size);
        let key = GlyphKey {
            slot,
            glyph,
            size: (eff_size * s * 4.0) as u32,
            optical,
            subpixel: 0,
            oblique: self.glyphs.fonts.needs_oblique(kind, slot, faux.italic),
            bold: faux_bold,
            dark: self.dark,
            squeeze: 0,
            raster: Raster::Grayscale,
            hinted,
        };
        let glyph = self.glyphs.get(key, eff_size * s, self.gamma)?;
        (glyph.height > 0).then(|| {
            let top = f32::from(glyph.top) / s;
            (top, f32::from(glyph.height) / s - top)
        })
    }

    /// 返回绑定当前帧字形缓存的轻量测量视图（[`FontMeasurer`]），供排版阶段量字而无需操作画布。
    pub fn measurer(&mut self) -> FontMeasurer<'_> {
        FontMeasurer::from_glyphs(self.glyphs)
    }

    /// 返回字符 `c` 在字体 `kind`、`faux` 下的 1 em 水平墨迹边界 `(ink_left_em, ink_right_em)`。
    pub fn glyph_ink_x_em(&mut self, kind: FontKind, faux: Faux, c: char) -> Option<(f32, f32)> {
        self.glyphs.glyph_ink_x_em(kind, faux, c)
    }

    /// 返回字符 `c` 在字体 `kind`、`faux` 下的 1 em 纵向墨迹边界 `(top_em, bottom_em)`。
    pub fn glyph_ink_y_em(&mut self, kind: FontKind, faux: Faux, c: char) -> Option<(f32, f32)> {
        self.glyphs.glyph_ink_y_em(kind, faux, c)
    }

    /// 返回字符 `c` 在字体 `kind`、`faux` 及逻辑字号 `size` 下的纵向墨迹边界 `(top, bottom)`。
    pub fn glyph_ink_y(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        c: char,
    ) -> Option<(f32, f32)> {
        self.glyphs.glyph_ink_y(kind, faux, size, c)
    }

    /// 绘制圆角矩形下方的柔和阴影，向下偏移 `offset`，向外扩散 `blur`（均为逻辑像素）。
    ///
    /// 调用方先绘制阴影，再绘制卡片。
    ///
    /// `covered` 是随后绘制在阴影上方的不透明卡片覆盖的像素（[`Frame::covered`]），这些像素不绘制。
    pub fn shadow(
        &mut self,
        rect: Rect,
        radius: f32,
        blur: f32,
        offset: f32,
        color: Color,
        covered: Option<Covered>,
    ) {
        let color = self.faded(color);
        if color.a <= 0.0 {
            return;
        }
        let area = Rect::new(rect.x, rect.y + offset, rect.w, rect.h).to_pixels(self.scale);
        let clip = self.limit.to_pixels_outer(self.scale);
        self.settle(clip);
        self.canvas.shadow(
            area,
            radius * self.scale,
            blur * self.scale,
            color.argb(),
            clip,
            covered,
        );
    }

    /// 绘制一段文字，返回文字末尾的横坐标（逻辑像素）。
    ///
    /// `x` 是起点横坐标，`baseline` 是基线的纵坐标，字号 `size` 也是逻辑像素。
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    pub fn text(
        &mut self,
        kind: FontKind,
        size: f32,
        x: f32,
        baseline: f32,
        text: &str,
        color: Color,
        clip: Rect,
    ) -> f32 {
        self.text_faux(kind, Faux::default(), size, x, baseline, text, color, clip)
    }

    /// 与 [`Self::text`] 相同，但优先按指定的字族名或字体路径 `family` 渲染；该字体缺失的字符自动
    /// 回退到当前界面字体链。
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    pub fn text_family(
        &mut self,
        family: &str,
        size: f32,
        x: f32,
        baseline: f32,
        text: &str,
        color: Color,
        clip: Rect,
    ) -> f32 {
        self.text_family_with_fallback(family, size, x, baseline, text, color, color, clip)
    }

    /// 按指定字族试排，用独立颜色标出实际由界面字体链补绘的字符。
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    pub fn text_family_with_fallback(
        &mut self,
        family: &str,
        size: f32,
        x: f32,
        baseline: f32,
        text: &str,
        color: Color,
        fallback_color: Color,
        clip: Rect,
    ) -> f32 {
        self.preview_family(
            family,
            FontKind::Ui,
            size,
            x,
            baseline,
            text,
            color,
            fallback_color,
            clip,
        )
    }

    /// 局部试用候选字族。缺字沿用指定场景已有的字体链，不修改当前字体设置。
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    pub fn preview_family(
        &mut self,
        family: &str,
        fallback: FontKind,
        size: f32,
        x: f32,
        baseline: f32,
        text: &str,
        color: Color,
        fallback_color: Color,
        clip: Rect,
    ) -> f32 {
        let faded = self.faded(color);
        let clip_px = clip
            .intersect(self.limit)
            .to_pixels_outer(self.scale)
            .intersect(self.canvas.region);
        if faded.a <= 0.0 || clip_px.is_empty() {
            return x + self.measure_family_for(family, size, text, fallback);
        }
        let mut pen = x;
        let s = self.scale;
        let baseline_px = (baseline * s).round() as i32;
        for c in text.chars() {
            if let Some((id, glyph_id, advance)) = self.glyphs.preview.lookup(family, size, c) {
                if !c.is_whitespace() && !c.is_control() {
                    let quarters = if full_width(c) {
                        (pen * s).round() * 4.0
                    } else {
                        (pen * s * 4.0).round()
                    };
                    let snapped = (quarters / 4.0).floor();
                    let subpixel = (quarters - snapped * 4.0) as u8;
                    let (raster, hinted) = self.glyphs.raster_for(
                        0,
                        size * s,
                        if self.antialias == TextAntialias::System {
                            TextAntialias::Grayscale
                        } else {
                            self.antialias
                        },
                        self.opaque,
                    );
                    if let Some(glyph) = self.glyphs.preview.rasterize(
                        hinted,
                        raster,
                        id,
                        family,
                        glyph_id,
                        size * s,
                        subpixel,
                        self.dark,
                        self.gamma,
                    ) {
                        let area = IRect::new(
                            snapped as i32 + glyph.left as i32,
                            baseline_px - glyph.top as i32,
                            glyph.width as i32,
                            glyph.height as i32,
                        );
                        let (data, format) = (Arc::clone(&glyph.data), glyph.format);
                        let packed = if format == GlyphFormat::Color {
                            (faded.a.clamp(0.0, 1.0) * 255.0) as u32
                        } else {
                            faded.argb()
                        };
                        self.push_glyph(area, clip_px, data, format, packed);
                    }
                }
                pen += advance;
            } else {
                let resolved = self.glyphs.lookup(fallback, size, c);
                self.draw_glyph(
                    fallback,
                    Faux::default(),
                    size,
                    (pen, baseline),
                    c,
                    resolved,
                    fallback_color,
                    clip,
                );
                pen += resolved.advance;
            }
        }
        pen
    }

    /// 测量 [`Self::text_family`] 渲染 `text` 后的前进宽度（逻辑像素）。
    pub fn measure_family(&mut self, family: &str, size: f32, text: &str) -> f32 {
        self.measure_family_for(family, size, text, FontKind::Ui)
    }

    fn measure_family_for(
        &mut self,
        family: &str,
        size: f32,
        text: &str,
        fallback: FontKind,
    ) -> f32 {
        let mut width = 0.0;
        for c in text.chars() {
            width += match self.glyphs.preview.lookup(family, size, c) {
                Some((_, _, advance)) => advance,
                None => self.glyphs.lookup(fallback, size, c).advance,
            };
        }
        width
    }

    /// 与 [`Self::text`] 相同，但按 `faux` 模拟粗体、斜体。
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    pub fn text_faux(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        x: f32,
        baseline: f32,
        text: &str,
        color: Color,
        clip: Rect,
    ) -> f32 {
        self.text_in(
            kind,
            faux,
            size,
            (x, baseline),
            text,
            0..text.len(),
            color,
            clip,
        )
    }

    /// 按排版阶段算好的逐字前进宽度 `advances` 与首字左移量 `lead_shift` 绘制一段文字，
    /// 使中西文混排间距、标点挤压、拉丁字偶调整后的屏幕字形与光标/选区几何完全一致。
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    pub fn text_faux_advances(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        x: f32,
        baseline: f32,
        text: &str,
        advances: &[f32],
        lead_shift: f32,
        color: Color,
        clip: Rect,
    ) -> f32 {
        let clip_px = self.text_clip_px(size, baseline, clip);
        if !advances.is_empty() {
            let chars = text.chars().count();
            if advances.len() >= chars {
                let total: f32 = advances[..chars].iter().sum();
                if clip_px.is_empty() {
                    return x + total;
                }
                let margin = (size * self.scale * 1.8).ceil() as i32 + 4;
                let left_px = ((x - lead_shift.max(0.0)) * self.scale).floor() as i32 - margin;
                let right_px = ((x + total) * self.scale).ceil() as i32 + margin;
                if left_px > clip_px.x1 || right_px < clip_px.x0 {
                    return x + total;
                }
            }
        }
        if text.chars().any(needs_shaping) {
            return self.directional_text(
                kind,
                faux,
                size,
                (x, baseline),
                text,
                advances,
                false,
                color,
                clip,
            );
        }
        let mut pen = x;
        let mut char_idx = 0usize;

        for unit in sequence::units(text) {
            let visible = pen <= clip.right().min(self.limit.right());
            match unit {
                sequence::Unit::Char(c) => {
                    let resolved = self.glyphs.lookup_faux(kind, faux, size, c);
                    let draw_x = if char_idx == 0 && lead_shift != 0.0 {
                        pen - lead_shift
                    } else {
                        pen
                    };
                    if visible {
                        self.draw_glyph(
                            kind,
                            faux,
                            size,
                            (draw_x, baseline),
                            c,
                            resolved,
                            color,
                            clip,
                        );
                    }
                    let adv = advances.get(char_idx).copied().unwrap_or(resolved.advance);
                    pen += adv;
                    char_idx += 1;
                }
                sequence::Unit::Sequence(unit) => {
                    let count = unit.chars().count();
                    let seq_adv = if visible {
                        self.draw_sequence(kind, faux, size, (pen, baseline), unit, color, clip)
                    } else {
                        self.glyphs.sequence_advance(kind, faux, size, unit)
                    };
                    let adv = advances
                        .get(char_idx..char_idx + count)
                        .map_or(seq_adv, |slice| slice.iter().sum());
                    pen += adv;
                    char_idx += count;
                }
            }
        }

        pen
    }

    /// 按源字符顺序返回整形后的前进宽度，用于折行和选区。
    pub fn shaped_advances(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        text: &str,
        rtl: bool,
    ) -> Vec<f32> {
        self.measurer().shaped_advances(kind, faux, size, text, rtl)
    }

    /// 画一个由段落确定方向的文字段，使用排版阶段为同一源字符区间计算的宽度。
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    pub fn directional_text(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        (x, baseline): (f32, f32),
        text: &str,
        advances: &[f32],
        rtl: bool,
        color: Color,
        clip: Rect,
    ) -> f32 {
        let clip_px = self.text_clip_px(size, baseline, clip);
        if !advances.is_empty() {
            let chars = text.chars().count();
            if advances.len() >= chars {
                let total: f32 = advances[..chars].iter().sum();
                if clip_px.is_empty() {
                    return x + total;
                }
                let margin = (size * self.scale * 1.8).ceil() as i32 + 4;
                let left_px = (x * self.scale).floor() as i32 - margin;
                let right_px = ((x + total) * self.scale).ceil() as i32 + margin;
                if left_px > clip_px.x1 || right_px < clip_px.x0 {
                    return x + total;
                }
            }
        }
        let mut clusters = self
            .glyphs
            .directional_clusters(kind, faux, size, text, rtl);
        if rtl {
            clusters.reverse();
        }
        let mut pen = x;
        for cluster in clusters {
            let width = advances
                .get(cluster.chars.clone())
                .map_or(cluster.width, |w| w.iter().sum());
            self.paint_cluster(kind, faux, size, (pen, baseline), &cluster, color, clip);
            pen += width;
        }
        pen
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    fn paint_cluster(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        (x, baseline): (f32, f32),
        cluster: &Cluster,
        color: Color,
        clip: Rect,
    ) {
        for glyph in &cluster.glyphs {
            self.draw_glyph(
                kind,
                faux,
                size,
                (x + glyph.x, baseline - glyph.y),
                glyph.character,
                glyph.resolved,
                color,
                clip,
            );
        }
    }

    /// 在笔位置 `(x, baseline)` 绘制 emoji 序列 `unit`，返回它的前进宽度（逻辑像素）。
    ///
    /// 序列由 emoji 字体合成；无法合成时逐个绘制其中的可见字符。
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    fn draw_sequence(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        (x, baseline): (f32, f32),
        unit: &str,
        color: Color,
        clip: Rect,
    ) -> f32 {
        if let Some(shaped) = self.glyphs.shaped(unit) {
            let base = unit.chars().next().unwrap_or(' ');
            self.draw_shaped(kind, size, (x, baseline), (&shaped, base), color, clip);
            return shaped.advance() * size;
        }
        let mut pen = x;
        for c in unit.chars().filter(|&c| !sequence::ignorable(c)) {
            let resolved = self.glyphs.lookup_faux(kind, faux, size, c);
            self.draw_glyph(kind, faux, size, (pen, baseline), c, resolved, color, clip);
            pen += resolved.advance;
        }
        pen - x
    }

    /// 在笔位置 `(x, baseline)` 绘制整形好的序列 `shaped`；`base` 是序列的第一个字符。
    fn draw_shaped(
        &mut self,
        kind: FontKind,
        size: f32,
        (x, baseline): (f32, f32),
        (shaped, base): (&Shaped, char),
        color: Color,
        clip: Rect,
    ) {
        let mut pen = x;
        for &(glyph, dx, dy, advance) in &shaped.glyphs {
            let resolved = Resolved {
                slot: shaped.slot,
                glyph,
                advance: advance * size,
                faux_bold: false,
            };
            let at = (pen + dx * size, baseline - dy * size);
            self.draw_glyph(kind, Faux::default(), size, at, base, resolved, color, clip);
            pen += advance * size;
        }
    }

    /// 在等宽网格上绘制 emoji 序列 `unit`，它占 `cells` 个格子（每格宽 `cell`，逻辑像素）；
    /// 返回是否已绘制。
    ///
    /// 序列由 emoji 字体合成：窄于所占的格子时在图形所需的几格内水平居中，
    /// 宽于格子时缩小到恰好容纳。按文字显示的序列或系统中没有 emoji 字体时返回假，
    /// 由调用方逐字符绘制。
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    pub fn cell_sequence(
        &mut self,
        kind: FontKind,
        size: f32,
        x: f32,
        baseline: f32,
        cell: f32,
        cells: usize,
        unit: &str,
        color: Color,
        clip: Rect,
    ) -> bool {
        let Some(shaped) = self.glyphs.shaped(unit) else {
            return false;
        };
        let room = cell * cells.max(1) as f32;
        let advance = shaped.advance() * size;
        let size = if advance > room {
            size * room / advance
        } else {
            size
        };
        let advance = advance.min(room);
        // 连接符序列占的格数可能多于图形的宽度：只在图形所需的几格内居中，其余的格留空。
        let used = (advance / cell).ceil().max(1.0) * cell;
        let at = (x + (used.min(room) - advance) / 2.0, baseline);
        let base = unit.chars().next().unwrap_or(' ');
        self.draw_shaped(kind, size, at, (&shaped, base), color, clip);
        true
    }

    /// 创建一行等宽网格文字的批量绘制上下文，把裁剪框、基线、物理字号与颜色换算提到逐字符循环外。
    pub fn cell_painter<'f>(
        &'f mut self,
        size: f32,
        baseline: f32,
        cell: f32,
        clip: Rect,
    ) -> CellPainter<'f, 'a> {
        let s = self.scale;
        let size_px = size * s;
        let baseline_px = (baseline * s).round() as i32;
        let mut clip_px = clip
            .intersect(self.limit)
            .to_pixels_outer(s)
            .intersect(self.canvas.region);
        let band_margin = (size_px * 1.6).ceil() as i32 + 2;
        if !clip_px.is_empty()
            && (baseline_px + band_margin < clip_px.y0 || baseline_px - band_margin > clip_px.y1)
        {
            clip_px = IRect::new(0, 0, 0, 0);
        }
        CellPainter {
            clip_px,
            baseline_px,
            size,
            size_px,
            size_q: (size_px * 4.0) as u32,
            baseline,
            cell,
            clip,
            last_color: None,
            frame: self,
        }
    }

    /// 在等宽网格上用等宽字体 `kind`（编辑区或终端的正体、斜体）绘制字符 `c`。
    ///
    /// 该字符占 `cells` 个格子（每格宽 `cell`，逻辑像素）。
    /// 字形比占用的格子窄时（如宽字符）水平居中。
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    pub fn cell_char(
        &mut self,
        kind: FontKind,
        size: f32,
        x: f32,
        baseline: f32,
        cell: f32,
        cells: usize,
        c: char,
        color: Color,
        clip: Rect,
    ) {
        let mut painter = self.cell_painter(size, baseline, cell, clip);
        painter.draw_char(kind, x, cells, c, color);
    }

    /// 返回一段文字的宽度（逻辑像素）。
    pub fn measure(&mut self, kind: FontKind, size: f32, text: &str) -> f32 {
        self.glyphs.measure(kind, Faux::default(), size, text)
    }

    /// 返回一段文字按 `faux` 绘制时的宽度（逻辑像素）。
    pub fn measure_faux(&mut self, kind: FontKind, faux: Faux, size: f32, text: &str) -> f32 {
        self.glyphs.measure(kind, faux, size, text)
    }

    /// 返回 `chars` 中各字符按 `faux` 绘制时的前进宽度（逻辑像素），每个字符一项。
    ///
    /// emoji 序列的宽度记在第一个字符上，其余字符为 0；各项之和与 [`Self::measure_faux`] 相同。
    pub fn advances_faux(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        chars: &[char],
    ) -> Vec<f32> {
        let mut out = Vec::with_capacity(chars.len());
        self.glyphs.advances(kind, faux, size, chars, &mut out);
        out
    }

    /// 返回字符 `c` 按 `faux` 绘制时的前进宽度（逻辑像素）。
    pub fn advance_faux(&mut self, kind: FontKind, faux: Faux, size: f32, c: char) -> f32 {
        self.glyphs.lookup_faux(kind, faux, size, c).advance
    }

    /// 按完整 `full_text` 的上下文整形比例文本切片 `full_text[range]`，返回逐字宽度、预整形字形
    /// 以及连写内部不可拆分的续接字符下标。
    pub fn shape_proportional_in(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        full_text: &str,
        range: std::ops::Range<usize>,
        ligatures: bool,
    ) -> ShapedText {
        self.glyphs
            .shape_proportional_in(kind, faux, size, full_text, range, ligatures)
    }

    /// 返回当前字形缓存版本号（与 [`ShapedSpan::revision`] 对照以防字体热切换后绘制过期字形）。
    #[inline]
    pub fn font_revision(&self) -> u64 {
        self.glyphs.revision()
    }

    /// 绘制排版阶段预整形的文字段（零整形、零字体解析、零上下文标点重算）。
    ///
    /// 若 `shaped` 的版本号已过期（字体或桌面渲染偏好发生变化），返回 `false` 供调用方回退重绘。
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    pub fn paint_shaped_span(
        &mut self,
        size: f32,
        (x, baseline): (f32, f32),
        advances: &[f32],
        lead_shift: f32,
        shaped: &ShapedSpan,
        color: Color,
        dimmed: &[(usize, usize, f32)],
        clip: Rect,
    ) -> bool {
        if shaped.revision != self.glyphs.revision() {
            return false;
        }
        let clip_px = self.text_clip_px(size, baseline, clip);
        if clip_px.is_empty() {
            return true;
        }
        if !advances.is_empty() {
            let total: f32 = advances.iter().sum();
            let margin = (size * self.scale * 1.8).ceil() as i32 + 4;
            let left_px = ((x - lead_shift.max(0.0)) * self.scale).floor() as i32 - margin;
            let right_px = ((x + total) * self.scale).ceil() as i32 + margin;
            if left_px > clip_px.x1 || right_px < clip_px.x0 {
                return true;
            }
        }
        let base_color = self.faded(color);
        if base_color.a <= 0.0 {
            return true;
        }
        let s = self.scale;
        let size_px = size * s;
        let size_q = (size_px * 4.0) as u32;
        let baseline_px = (baseline * s).round() as i32;
        let has_dim = !dimmed.is_empty();
        let base_argb = base_color.argb();
        for g in shaped.glyphs.iter() {
            if g.flags & SHAPED_SKIP_DRAW != 0 {
                continue;
            }
            let draw_color = if has_dim {
                let idx = g.char_index as usize;
                let mut factor = 1.0_f32;
                for &(ds, de, df) in dimmed {
                    if idx >= ds && idx < de {
                        factor = factor.min(df);
                    }
                }
                if factor < 1.0 {
                    base_color.alpha(base_color.a * factor)
                } else {
                    base_color
                }
            } else {
                base_color
            };
            if draw_color.a <= 0.0 {
                continue;
            }
            let gx = x + g.x;
            let quarters = if g.flags & SHAPED_SNAP_WHOLE != 0 {
                (gx * s).round() * 4.0
            } else {
                (gx * s * 4.0).round()
            };
            let snapped = (quarters / 4.0).floor();
            let subpixel = (quarters - snapped * 4.0) as u8;
            let (eff_size_px, eff_size_q) = if g.scale_q == SCALE_ONE {
                (size_px, size_q)
            } else {
                let px = size_px * (f32::from(g.scale_q) / 128.0);
                (px, (px * 4.0) as u32)
            };
            let (raster, hinted) =
                self.glyphs
                    .raster_for(g.slot, eff_size_px, self.antialias, self.opaque);
            let key = GlyphKey {
                slot: g.slot,
                glyph: g.glyph,
                size: eff_size_q,
                optical: g.optical,
                subpixel,
                oblique: g.flags & SHAPED_OBLIQUE != 0,
                bold: g.flags & SHAPED_FAUX_BOLD != 0,
                dark: self.dark,
                squeeze: 0,
                raster,
                hinted,
            };
            let Some(glyph) = self.glyphs.get(key, eff_size_px, self.gamma) else {
                continue;
            };
            let g_baseline_px = if g.y == 0.0 {
                baseline_px
            } else {
                ((baseline - g.y) * s).round() as i32
            };
            let area = IRect::new(
                snapped as i32 + glyph.left as i32,
                g_baseline_px - glyph.top as i32,
                glyph.width as i32,
                glyph.height as i32,
            );
            let (data, format) = (Arc::clone(&glyph.data), glyph.format);
            let packed = if format == GlyphFormat::Color {
                (draw_color.a.clamp(0.0, 1.0) * 255.0) as u32
            } else if has_dim {
                draw_color.argb()
            } else {
                base_argb
            };
            self.push_glyph(area, clip_px, data, format, packed);
        }
        true
    }

    /// 返回字体 `kind` 在字号 `size`（逻辑像素）下的度量，见 [`Renderer::metrics`]。
    pub fn metrics(&self, kind: FontKind, size: f32) -> Metrics {
        self.glyphs.metrics(kind, size)
    }

    /// 在笔位置 `(x, baseline)` 绘制已经解析好（[`GlyphCache::lookup`]）的字符 `c`。
    ///
    /// 空白、控制字符和完全透明的颜色不光栅化。
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    fn draw_glyph(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        (x, baseline): (f32, f32),
        c: char,
        Resolved {
            slot,
            glyph,
            faux_bold,
            ..
        }: Resolved,
        color: Color,
        clip: Rect,
    ) {
        let color = self.faded(color);
        if color.a <= 0.0 || c.is_whitespace() || c.is_control() {
            return;
        }

        let s = self.scale;
        // 先取整到 ¼ 像素，再拆成整像素和档位（0 至 3）；取整后小数部分达到 1 时，
        // 进位到下一个像素的第 0 档。中日韩文字按整像素定位，见 [`full_width`]；emoji 同样是
        // 方块形，彩色位图每像素 4 字节，按档位各存一份的占用是单色字形的 4 倍。
        let quarters = if full_width(c) || self.glyphs.is_emoji_slot(slot) {
            (x * s).round() * 4.0
        } else {
            (x * s * 4.0).round()
        };
        let snapped = (quarters / 4.0).floor();
        let subpixel = (quarters - snapped * 4.0) as u8;
        let baseline_px = (baseline * s).round() as i32;
        let clip = clip
            .intersect(self.limit)
            .to_pixels_outer(s)
            .intersect(self.canvas.region);
        if clip.is_empty() {
            return;
        }

        let eff_size = size * self.glyphs.slot_scale(kind, slot);
        let (raster, hinted) =
            self.glyphs
                .raster_for(slot, eff_size * s, self.antialias, self.opaque);
        let optical = self.glyphs.optical_for(slot, eff_size);
        let key = GlyphKey {
            slot,
            glyph,
            size: (eff_size * s * 4.0) as u32,
            optical,
            subpixel,
            // 需要斜体但实际使用的字体不是斜体：字体没有可用的斜体，或斜体中没有该字符
            // （例如注释中的中文使用后备字体）时均做斜切，使同一行注释中的文字倾斜一致。
            oblique: self.glyphs.fonts.needs_oblique(kind, slot, faux.italic),
            bold: faux_bold,
            dark: self.dark,
            squeeze: 0,
            raster,
            hinted,
        };
        let Some(glyph) = self.glyphs.get(key, eff_size * s, self.gamma) else {
            return;
        };

        let area = IRect::new(
            snapped as i32 + glyph.left as i32,
            baseline_px - glyph.top as i32,
            glyph.width as i32,
            glyph.height as i32,
        );
        let (data, format) = (Arc::clone(&glyph.data), glyph.format);
        let packed = if format == GlyphFormat::Color {
            (color.a.clamp(0.0, 1.0) * 255.0) as u32
        } else {
            color.argb()
        };
        self.push_glyph(area, clip, data, format, packed);
    }
}

/// 是否为中日韩文字或全角标点：按整像素定位，只用亚像素第 0 档。
///
/// 这些字形是方块形，横向不到半个物理像素的偏移看不出来；按档位分别光栅化时，常用汉字有数千个，
/// 每字最多四份位图，滚动中文时光栅化次数和字形缓存的占用都成倍增加。区间与 `plinth-core` 折行
/// 时的宽字符相同：谚文、CJK 符号与标点、假名、汉字、全角形式。
pub(crate) fn is_full_width(c: char) -> bool {
    full_width(c)
}

fn full_width(c: char) -> bool {
    matches!(c as u32,
        0x1100..=0x115F | 0x2E80..=0x303E | 0x3041..=0x33FF | 0x3400..=0x4DBF
        | 0x4E00..=0x9FFF | 0xA000..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF
        | 0xFE30..=0xFE4F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6 | 0x20000..=0x3FFFD)
}
