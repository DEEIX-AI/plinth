//! 上下文感知的文本切片测量与绘制：`measure_in` / `advances_in` / `text_in`。
//!
//! 当一句包含中文与西文混排的文本按样式拆分成多个切片绘制或测量时，通过传入整段 `text` 与
//! 字节区间 `range`，使边界处的不确定宽度标点（`“`、`”`、`‘`、`’`、`—`、`…` 等）仍能
//! 依据完整邻接上下文选择正确字体（`winc#839`），且三者的宽度计算完全一致。

use std::ops::Range;

use super::Frame;
use crate::text::complex::{needs_bidi, needs_shaping};
use crate::text::glyphs::indexed_units;
use crate::text::punctuation::PunctuationContext;
use crate::{Color, Faux, FontKind, Rect};
use plinth_emoji as sequence;

impl Frame<'_> {
    /// 按完整 `text` 的上下文测量 `text[range]` 在字体 `kind`、`faux` 样式与逻辑字号 `size`
    /// 下的前进宽度（逻辑像素）。
    pub fn measure_in(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        text: &str,
        range: Range<usize>,
    ) -> f32 {
        self.glyphs.measure_in(kind, faux, size, text, range)
    }

    /// 按完整 `text` 的上下文返回 `text[range]` 中各字符的前进宽度（逻辑像素），
    /// 每个字符一项（emoji 序列宽度记在首字符，其余字符为 0），其和与 [`Self::measure_in`] 一致。
    pub fn advances_in(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        text: &str,
        range: Range<usize>,
    ) -> Vec<f32> {
        self.glyphs.advances_in(kind, faux, size, text, range)
    }

    /// 按完整 `text` 的上下文绘制切片 `text[range]`，返回绘制结束时的横坐标 `x`（逻辑像素）。
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    pub fn text_in(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        (x, baseline): (f32, f32),
        text: &str,
        range: Range<usize>,
        color: Color,
        clip: Rect,
    ) -> f32 {
        let clip_px = self.text_clip_px(size, baseline, clip);
        if clip_px.is_empty() {
            return x + self.measure_in(kind, faux, size, text, range);
        }
        let margin_logical = size * 1.8 + 4.0 / self.scale;
        let clip_x0 = clip_px.x0 as f32 / self.scale;
        let clip_x1 = clip_px.x1 as f32 / self.scale;
        if x - margin_logical > clip_x1 {
            return x + self.measure_in(kind, faux, size, text, range);
        }
        let start = range.start;
        let slice = &text[range];
        if slice.chars().any(|c| needs_shaping(c) || needs_bidi(c)) {
            let mut pen = x;
            let clusters = self.glyphs.visual_clusters(kind, faux, size, slice);
            for cluster in clusters.iter() {
                if pen + cluster.width + margin_logical >= clip_x0
                    && pen - margin_logical <= clip_x1
                {
                    self.paint_cluster(kind, faux, size, (pen, baseline), cluster, color, clip);
                }
                pen += cluster.width;
            }
            return pen;
        }
        let mut pen = x;
        let mut context = PunctuationContext::new(text);
        for (rel, unit) in indexed_units(slice) {
            let visible_right = pen - margin_logical <= clip_x1;
            match unit {
                sequence::Unit::Char(c) => {
                    let resolved =
                        self.glyphs
                            .lookup_in(kind, faux, size, &mut context, start + rel, c);
                    if visible_right && pen + resolved.advance + margin_logical >= clip_x0 {
                        self.draw_glyph(
                            kind,
                            faux,
                            size,
                            (pen, baseline),
                            c,
                            resolved,
                            color,
                            clip,
                        );
                    }
                    pen += resolved.advance;
                }
                sequence::Unit::Sequence(unit) if visible_right => {
                    let adv = if pen + size * 2.5 + margin_logical >= clip_x0 {
                        self.draw_sequence_in(
                            kind,
                            faux,
                            size,
                            (pen, baseline),
                            &mut context,
                            start + rel,
                            unit,
                            color,
                            clip,
                        )
                    } else {
                        self.glyphs.sequence_advance_in(
                            kind,
                            faux,
                            size,
                            &mut context,
                            start + rel,
                            unit,
                        )
                    };
                    pen += adv;
                }
                sequence::Unit::Sequence(unit) => {
                    pen += self.glyphs.sequence_advance_in(
                        kind,
                        faux,
                        size,
                        &mut context,
                        start + rel,
                        unit,
                    );
                }
            }
        }
        pen
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    fn draw_sequence_in(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        (x, baseline): (f32, f32),
        context: &mut PunctuationContext<'_>,
        at: usize,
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
        for (i, c) in unit
            .char_indices()
            .filter(|&(_, c)| !sequence::ignorable(c))
        {
            let resolved = self.glyphs.lookup_in(kind, faux, size, context, at + i, c);
            self.draw_glyph(kind, faux, size, (pen, baseline), c, resolved, color, clip);
            pen += resolved.advance;
        }
        pen - x
    }
}
