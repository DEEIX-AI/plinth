//! 行内 `$…$` 公式编辑态下的实时同步浮动预览。

use plinth_preview::markdown::math::active_inline_math;
use plinth_render::{Frame, Rect, Stroke, rounded_outline};
use plinth_typeset::Item;

use super::*;
use crate::ui::{PopoverOptions, place_below_or_above};

/// 若当前焦点位于可编辑 Markdown 正文的行内公式 `$…$` 内且没有框选或补全弹窗，
/// 在公式正下方（或正上方）绘制轻量实时渲染预览气泡。
pub(super) fn draw_inline_math_preview(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    (left, origin_y, base): (f32, f32, f32),
) {
    if !app.markdown_live()
        || app.markdown_hide_syntax()
        || app.focus != Focus::Editor
        || app.hits.suggest_card.is_some()
        || app.overlays.context_menu.is_some()
        || !app.live_leaf().is_some_and(|l| l.prose)
    {
        return;
    }
    let Some(laid) = app.preview.markdown.session.layout.as_ref() else {
        return;
    };
    let Some(doc) = app.editor.active() else {
        return;
    };
    if !doc.selection.is_empty() || !doc.extra_selections().is_empty() {
        return;
    }
    let Some(rope) = doc.text().rope() else {
        return;
    };
    let head = doc.selection.head.min(rope.len_chars());
    let line_idx = rope.char_to_line(head);
    let line_start_char = rope.line_to_char(line_idx);
    let line_start_byte = rope.line_to_byte(line_idx);
    let line_text = plinth_richtext::line_text(rope, line_idx);
    let col_bytes = line_text
        .char_indices()
        .nth(head - line_start_char)
        .map_or(line_text.len(), |(b, _)| b);
    let Some((span, tex)) = active_inline_math(&line_text, col_bytes) else {
        return;
    };
    let Some((cx, cy, ch)) = laid.caret_point(line_start_byte + span.start) else {
        return;
    };
    let p = &{ app.palette };
    let math = plinth_typeset::layout_inline_math(frame, p.dark, &tex, base, p.text);
    if math.w <= 0.0 || math.asc + math.desc <= 0.0 {
        return;
    }
    let pad_x = 10.0_f32;
    let pad_y = 6.0_f32;
    let max_w = (area.w - 16.0).max(40.0);
    let pill_w = (math.w + pad_x * 2.0).min(max_w);
    let pill_h = (math.asc + math.desc + pad_y * 2.0).ceil();
    let anchor = Rect::new(left + cx, origin_y + cy, 1.0, ch);
    let placed = place_below_or_above(
        anchor,
        area,
        (pill_w, pill_h),
        PopoverOptions {
            margin: 6.0,
            gap: 6.0,
            offset_x: 0.0,
            prefer_larger_side: true,
            min_height: None,
        },
    );
    frame.within(area, |frame| {
        frame.shadow(placed, 6.0, 8.0, 2.0, p.shadow, None);
    });
    frame.rect_clipped(placed, p.popup_bg, 6.0, area);
    frame.stroke(
        &rounded_outline(placed.x, placed.y, placed.w, placed.h, 6.0),
        1.0,
        p.border,
        area,
    );
    let inner = placed.inset(2.0, 2.0).intersect(area);
    draw_math_items(
        frame,
        &math.items,
        placed.x + pad_x,
        placed.y + pad_y + math.asc,
        inner,
    );
}

/// 在给定基准点 `(ox, baseline)` 绘制 `plinth_typeset` 产出的行内公式图元。
pub(super) fn draw_math_items(
    frame: &mut Frame<'_>,
    items: &[Item],
    ox: f32,
    baseline: f32,
    clip: Rect,
) {
    for item in items {
        match item {
            Item::Fill {
                rect,
                color,
                radius,
            } => frame.rect_clipped(
                Rect::new(ox + rect.x, baseline + rect.y, rect.w, rect.h),
                *color,
                *radius,
                clip,
            ),
            Item::Text {
                x,
                baseline: rel_base,
                text,
                font,
                faux,
                size,
                color,
                ..
            } => {
                let _ = frame.text_faux(
                    *font,
                    *faux,
                    *size,
                    ox + x,
                    baseline + rel_base,
                    text,
                    *color,
                    clip,
                );
            }
            Item::Path {
                strokes,
                width,
                color,
                ..
            } => {
                let moved: Vec<Stroke> = strokes
                    .iter()
                    .map(|&s| plinth_typeset::shift(s, ox, baseline))
                    .collect();
                frame.stroke(&moved, *width, *color, clip);
            }
            Item::Polygon { points, color, .. } => {
                let moved: Vec<(f32, f32)> = points
                    .iter()
                    .map(|&(x, y)| (ox + x, baseline + y))
                    .collect();
                frame.polygon(&moved, *color, clip);
            }
            _ => {}
        }
    }
}
