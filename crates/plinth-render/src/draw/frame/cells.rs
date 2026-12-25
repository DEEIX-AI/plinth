//! 等宽网格单元格文字绘制上下文：把行级共享裁剪、基线、物理字号提取到热循环外，
//! 并在非连线超宽字符越格时压窄或缩字号以保持列对齐。

use std::sync::Arc;

use super::{Frame, full_width};
use crate::CanvasColor;
use crate::draw::canvas::IRect;
use crate::text::glyphs::{CellGlyph, GlyphFormat, GlyphKey, MAX_SQUEEZE, squeeze_for};
use crate::{Color, FontKind, Rect};

/// 等宽格宽按整数物理像素取整引入的最大误差（物理像素）。
///
/// `Metrics::on_pixel_grid(scale)` 把单格宽对齐到整数物理像素时，双格全角字符可能比字体的
/// 1.0 em 步宽略窄最多约 1 物理像素（含浮点舍入放宽至 1.5）。忽略这段取整误差，避免普通汉字
/// 被误判为超宽字符而在伪斜体下逐字触发降字号重绘；真正明显超宽的后备字形仍照常缩放。
const SLOT_ROUNDING_PX: f32 = 1.5;

/// 单行等宽网格文字的批量绘制上下文（由 [`Frame::cell_painter`] 创建）。
///
/// 复用本行共享的物理像素裁剪框、基线纵坐标、物理字号与最近一次的颜色打包值，
/// 避免逐字符重复进行浮点缩放、裁剪相交与颜色转换。
pub struct CellPainter<'f, 'a> {
    pub(super) frame: &'f mut Frame<'a>,
    pub(super) size: f32,
    pub(super) size_px: f32,
    pub(super) size_q: u32,
    pub(super) baseline: f32,
    pub(super) baseline_px: i32,
    pub(super) cell: f32,
    pub(super) clip: Rect,
    pub(super) clip_px: IRect,
    pub(super) last_color: Option<(Color, u32)>,
}

impl CellPainter<'_, '_> {
    #[inline]
    fn color_argb(&mut self, color: Color) -> u32 {
        if let Some((last, argb)) = self.last_color
            && last == color
        {
            return argb;
        }
        let argb = self.frame.faded(color).argb();
        self.last_color = Some((color, argb));
        argb
    }

    /// 在等宽网格上绘制单个字符 `c`（占 `cells` 格，常规字重）。
    #[inline]
    pub fn draw_char(&mut self, kind: FontKind, x: f32, cells: usize, c: char, color: Color) {
        self.draw_char_styled(kind, false, x, cells, c, color);
    }

    /// 在等宽网格上绘制单个字符 `c`（占 `cells` 格，支持语法主题粗体覆盖）。
    #[inline]
    pub fn draw_char_styled(
        &mut self,
        kind: FontKind,
        bold: bool,
        x: f32,
        cells: usize,
        c: char,
        color: Color,
    ) {
        if self.clip_px.is_empty() || c.is_whitespace() || c.is_control() {
            return;
        }
        let argb = self.color_argb(color);
        let alpha = argb >> 24;
        if alpha == 0 {
            return;
        }

        let info = self
            .frame
            .glyphs
            .lookup_cell_styled(kind, bold, self.size, c);
        let width = self.cell * cells as f32;
        if info.advance > width
            && (info.advance - width) * self.frame.scale > SLOT_ROUNDING_PX
            && !joins_neighbors(c)
        {
            self.draw_wide_cell_char(x, width, c, info, argb, alpha);
            return;
        }
        let draw_x = x + ((width - info.advance) / 2.0).max(0.0);
        let s = self.frame.scale;
        let (snapped, subpixel) = if full_width(c) || info.emoji {
            ((draw_x * s).round() as i32, 0u8)
        } else {
            let quarters = (draw_x * s * 4.0).round();
            let snapped = (quarters / 4.0).floor();
            (snapped as i32, (quarters - snapped * 4.0) as u8)
        };

        let (raster, hinted) = self.frame.glyphs.raster_for(
            info.slot,
            self.size_px,
            self.frame.antialias,
            self.frame.opaque,
        );
        let key = GlyphKey {
            slot: info.slot,
            glyph: info.glyph,
            size: self.size_q,
            optical: 0,
            subpixel,
            oblique: info.oblique,
            bold: info.faux_bold,
            dark: self.frame.dark,
            squeeze: 0,
            raster,
            hinted,
        };
        let Some(glyph) = self.frame.glyphs.get(key, self.size_px, self.frame.gamma) else {
            return;
        };

        let area = IRect::new(
            snapped + glyph.left as i32,
            self.baseline_px - glyph.top as i32,
            glyph.width as i32,
            glyph.height as i32,
        );
        let (data, format) = (Arc::clone(&glyph.data), glyph.format);
        let packed = if format == GlyphFormat::Color {
            alpha
        } else {
            argb
        };
        self.frame
            .push_glyph(area, self.clip_px, data, format, packed);
    }

    /// 把前进宽度超出其格宽的字符压窄或按四分之一像素步进缩字号后放进 `x..x + width`，
    /// 保证字符不溢入相邻格子；英数字母保留基线，标点符号保持墨迹纵向居中。
    #[cold]
    #[inline(never)]
    fn draw_wide_cell_char(
        &mut self,
        x: f32,
        width: f32,
        c: char,
        info: CellGlyph,
        argb: u32,
        alpha: u32,
    ) {
        let s = self.frame.scale;
        let cell_x0 = (x * s).round() as i32;
        let room = ((x + width) * s).round() as i32 - cell_x0;
        if room <= 0 {
            return;
        }
        let orig_q = (self.size * 4.0).round().max(1.0) as u32;
        let (raster, hinted) = self.frame.glyphs.raster_for(
            info.slot,
            self.size_px,
            self.frame.antialias,
            self.frame.opaque,
        );
        let mut key = GlyphKey {
            slot: info.slot,
            glyph: info.glyph,
            size: self.size_q,
            optical: 0,
            subpixel: 0,
            oblique: info.oblique,
            bold: info.faux_bold,
            dark: self.frame.dark,
            squeeze: 0,
            raster,
            hinted,
        };
        let mut draw_size_px = self.size_px;
        let Some(measured) = self.frame.glyphs.get(key, draw_size_px, self.frame.gamma) else {
            return;
        };
        let (mut left, mut width_px) = (i32::from(measured.left), i32::from(measured.width));
        let (mut top, mut height_px) = (i32::from(measured.top), i32::from(measured.height));
        let orig_center = f32::from(measured.top) - f32::from(measured.height) / 2.0;
        let ink_x0 = (x * s).floor() as i32 + left;
        let ink_x1 = (x * s).ceil() as i32 + left + width_px;

        let (pen_x_px, draw_baseline_px, data, format) = if ink_x0 >= cell_x0
            && ink_x1 <= cell_x0 + room
        {
            (
                (x * s).round() as i32,
                self.baseline_px,
                Arc::clone(&measured.data),
                measured.format,
            )
        } else {
            let mut draw_baseline_px = self.baseline_px;
            if width_px > room && narrowable(c) {
                key.squeeze = squeeze_for(room, width_px);
                loop {
                    let Some(narrowed) = self.frame.glyphs.get(key, draw_size_px, self.frame.gamma)
                    else {
                        return;
                    };
                    left = i32::from(narrowed.left);
                    width_px = i32::from(narrowed.width);
                    top = i32::from(narrowed.top);
                    height_px = i32::from(narrowed.height);
                    if width_px <= room || key.squeeze == MAX_SQUEEZE {
                        break;
                    }
                    key.squeeze += 1;
                }
            }
            if width_px > room {
                let mut scaled_center = orig_center;
                let logical = orig_q as f32 / 4.0;
                let fit_q = (logical * room as f32 / width_px.max(1) as f32 * 4.0)
                    .round()
                    .max(1.0) as u32;
                let mut q = fit_q.min(orig_q.saturating_sub(1)).max(1);
                for step in 0..3 {
                    let draw_size = q as f32 / 4.0;
                    draw_size_px = draw_size * s;
                    key.size = (draw_size_px * 4.0) as u32;
                    let (raster, hinted) = self.frame.glyphs.raster_for(
                        info.slot,
                        draw_size_px,
                        self.frame.antialias,
                        self.frame.opaque,
                    );
                    key.raster = raster;
                    key.hinted = hinted;
                    let Some(scaled) = self.frame.glyphs.get(key, draw_size_px, self.frame.gamma)
                    else {
                        return;
                    };
                    left = i32::from(scaled.left);
                    width_px = i32::from(scaled.width);
                    top = i32::from(scaled.top);
                    height_px = i32::from(scaled.height);
                    scaled_center = f32::from(scaled.top) - f32::from(scaled.height) / 2.0;
                    if width_px <= room || q == 1 || step == 2 {
                        break;
                    }
                    q -= 1;
                }
                if !c.is_alphanumeric() {
                    let shift = (scaled_center - orig_center).round() as i32;
                    draw_baseline_px = self.baseline_px + shift;
                }
            }
            let Some(final_glyph) = self.frame.glyphs.get(key, draw_size_px, self.frame.gamma)
            else {
                return;
            };
            let target = cell_x0 + (room - width_px) / 2;
            (
                target - left,
                draw_baseline_px,
                Arc::clone(&final_glyph.data),
                final_glyph.format,
            )
        };

        let area = IRect::new(pen_x_px + left, draw_baseline_px - top, width_px, height_px);
        let draw_clip = self.clip_px.intersect(IRect {
            x0: cell_x0,
            x1: cell_x0 + room,
            ..self.clip_px
        });
        let packed = if format == GlyphFormat::Color {
            alpha
        } else {
            argb
        };
        self.frame.push_glyph(area, draw_clip, data, format, packed);
    }

    /// Shapes and draws an ASCII monospaced programming ligature run (`calt`/`liga`/`clig`)
    /// spanning `text.len()` grid cells starting at `x`.
    ///
    /// Returns `true` if a ligature or contextual substitution was shaped and rendered (or
    /// skipped because the clip/color is empty), or `false` when the caller should fall back
    /// to per-character [`Self::draw_char_styled`] rendering.
    pub fn draw_ligature_run(
        &mut self,
        kind: FontKind,
        bold: bool,
        x: f32,
        text: &str,
        color: Color,
    ) -> bool {
        if self.clip_px.is_empty() || text.len() < 2 {
            return false;
        }
        let Some((slot, faux_bold, oblique, run)) =
            self.frame.glyphs.shape_mono_ligatures(kind, bold, text)
        else {
            return false;
        };
        let argb = self.color_argb(color);
        let alpha = argb >> 24;
        if alpha == 0 {
            return true;
        }
        let room = self.cell * text.len() as f32;
        let shaped_w = run.total_advance_em * self.size;
        let (draw_size, mut pen) = if shaped_w > room + 0.5 && shaped_w > 0.0 {
            (self.size * (room / shaped_w), x)
        } else {
            (self.size, x + ((room - shaped_w) * 0.5).max(0.0))
        };
        let s = self.frame.scale;
        let draw_size_px = draw_size * s;
        let size_q = (draw_size_px * 4.0) as u32;
        let (raster, hinted) = self.frame.glyphs.raster_for(
            slot,
            draw_size_px,
            self.frame.antialias,
            self.frame.opaque,
        );
        for &(gid, dx_em, dy_em, adv_em) in &run.glyphs {
            let gx = pen + dx_em * draw_size;
            let gy = self.baseline - dy_em * draw_size;
            pen += adv_em * draw_size;
            if gid == 0 {
                continue;
            }
            let quarters = (gx * s * 4.0).round();
            let snapped = (quarters / 4.0).floor();
            let subpixel = (quarters - snapped * 4.0) as u8;
            let key = GlyphKey {
                slot,
                glyph: gid,
                size: size_q,
                optical: 0,
                subpixel,
                oblique,
                bold: faux_bold,
                dark: self.frame.dark,
                squeeze: 0,
                raster,
                hinted,
            };
            let Some(glyph) = self.frame.glyphs.get(key, draw_size_px, self.frame.gamma) else {
                continue;
            };
            if glyph.width == 0 || glyph.height == 0 {
                continue;
            }
            let baseline_px = if dy_em == 0.0 {
                self.baseline_px
            } else {
                (gy * s).round() as i32
            };
            let area = IRect::new(
                snapped as i32 + glyph.left as i32,
                baseline_px - glyph.top as i32,
                glyph.width as i32,
                glyph.height as i32,
            );
            let (data, format) = (Arc::clone(&glyph.data), glyph.format);
            let packed = if format == GlyphFormat::Color {
                alpha
            } else {
                argb
            };
            self.frame
                .push_glyph(area, self.clip_px, data, format, packed);
        }
        true
    }

    /// 在等宽网格上绘制 emoji 序列 `unit`（占 `cells` 格）；返回是否已合成绘制。
    #[inline]
    pub fn draw_sequence(
        &mut self,
        kind: FontKind,
        x: f32,
        cells: usize,
        unit: &str,
        color: Color,
    ) -> bool {
        if self.clip_px.is_empty() {
            return true;
        }
        self.frame.cell_sequence(
            kind,
            self.size,
            x,
            self.baseline,
            self.cell,
            cells,
            unit,
            color,
            self.clip,
        )
    }
}

/// 需要与相邻格相连的制表符、方块与 Powerline 符号，不缩小尺寸以保证连续接缝。
fn joins_neighbors(c: char) -> bool {
    matches!(
        c,
        '\u{2500}'..='\u{257f}'
            | '\u{2580}'..='\u{259f}'
            | '\u{e0a0}'..='\u{e0d7}'
            | '\u{1fb00}'..='\u{1fbff}'
    )
}

/// 可先按比例压窄的字母与数字；东亚全角及带圈符号压窄会变成椭圆，直接整体缩放。
fn narrowable(c: char) -> bool {
    c.is_alphanumeric()
        && !full_width(c)
        && !matches!(
            c,
            '\u{2460}'..='\u{24ff}' | '\u{2776}'..='\u{2793}' | '\u{1f100}'..='\u{1f1ff}'
        )
}

#[cfg(test)]
mod tests {
    use crate::{CanvasColor, Color, FontKind, Rect, Renderer};

    fn ink_bbox(img: &crate::Image, bg_px: u32, x0: usize, x1: usize) -> (usize, usize, usize) {
        let w = img.width as usize;
        let h = img.height as usize;
        let (mut min_y, mut max_y, mut min_x, mut max_x) = (h, 0usize, x1, x0);
        for y in 0..h {
            for x in x0..x1.min(w) {
                if img.pixels[y * w + x] != bg_px {
                    min_y = min_y.min(y);
                    max_y = max_y.max(y);
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                }
            }
        }
        assert!(min_y <= max_y, "expected non-empty glyph ink in {x0}..{x1}");
        (min_y, max_y - min_y + 1, max_x - min_x + 1)
    }

    #[test]
    fn italic_cjk_cell_height_is_invariant_under_pixel_grid_rounding() {
        let bg = Color::hex(0xffffff);
        let bg_px = bg.argb();
        let fg = Color::hex(0x111111);
        let clip = Rect::new(0.0, 0.0, 160.0, 64.0);
        let sample = ['春', '风', '又', '岸'];
        let mut checked_cases = 0usize;

        for scale in [1.0f32, 1.25, 1.5] {
            for size in [13.0f32, 14.0, 15.0, 16.0] {
                let mut probe = Renderer::offscreen(160.0, 64.0, scale, bg, None, None).unwrap();
                let mut adv = 0.0f32;
                probe.draw(|frame| {
                    adv = frame
                        .glyphs
                        .lookup_cell_styled(FontKind::MonoItalic, false, size, '春')
                        .advance;
                });
                // Simulate 2:1 CJK font whose cell width rounded down by <= 1 physical pixel.
                let rounded_cell = ((adv * 0.5) * scale).floor() / scale;
                let exact_cell = adv * 0.5;
                let excess_px = (adv - rounded_cell * 2.0) * scale;
                if excess_px <= 0.01 || excess_px > super::SLOT_ROUNDING_PX {
                    continue;
                }
                checked_cases += 1;

                for &ch in &sample {
                    let mut ref_r =
                        Renderer::offscreen(160.0, 64.0, scale, bg, None, None).unwrap();
                    ref_r.draw(|frame| {
                        let mut p = frame.cell_painter(size, 40.0, exact_cell, clip);
                        p.draw_char(FontKind::MonoItalic, 20.0, 2, ch, fg);
                    });
                    let ref_box =
                        ink_bbox(ref_r.image().unwrap(), bg_px, 0, (160.0 * scale) as usize);

                    for lead_spaces in 0..4 {
                        let x = 20.0 + lead_spaces as f32 * rounded_cell;
                        let mut r =
                            Renderer::offscreen(160.0, 64.0, scale, bg, None, None).unwrap();
                        r.draw(|frame| {
                            let mut p = frame.cell_painter(size, 40.0, rounded_cell, clip);
                            p.draw_char(FontKind::MonoItalic, x, 2, ch, fg);
                        });
                        let got_box =
                            ink_bbox(r.image().unwrap(), bg_px, 0, (160.0 * scale) as usize);
                        assert_eq!(
                            got_box.1, ref_box.1,
                            "scale={scale} size={size} ch={ch:?} lead={lead_spaces}: height shrunk {got_box:?} vs {ref_box:?}"
                        );
                        assert_eq!(
                            got_box.0, ref_box.0,
                            "scale={scale} size={size} ch={ch:?} lead={lead_spaces}: baseline shifted {got_box:?} vs {ref_box:?}"
                        );
                    }
                }
            }
        }
        assert!(
            checked_cases > 0,
            "expected at least one rounded (scale, size) case within SLOT_ROUNDING_PX"
        );
    }

    #[test]
    fn genuinely_oversized_cell_glyph_still_scales_inside_room() {
        let bg = Color::hex(0xffffff);
        let bg_px = bg.argb();
        let fg = Color::hex(0x111111);
        let clip = Rect::new(0.0, 0.0, 120.0, 48.0);
        let narrow_cell = 4.0;
        let x = 20.0;
        let mut r = Renderer::offscreen(120.0, 48.0, 1.0, bg, None, None).unwrap();
        r.draw(|frame| {
            let mut p = frame.cell_painter(16.0, 30.0, narrow_cell, clip);
            p.draw_char(FontKind::MonoItalic, x, 2, '春', fg);
        });
        let img = r.image().unwrap();
        let w = img.width as usize;
        for row in 0..img.height as usize {
            for col in 0..20 {
                assert_eq!(
                    img.pixels[row * w + col],
                    bg_px,
                    "left overflow ({col},{row})"
                );
            }
            for col in 28..w {
                assert_eq!(
                    img.pixels[row * w + col],
                    bg_px,
                    "right overflow ({col},{row})"
                );
            }
        }
    }
}
