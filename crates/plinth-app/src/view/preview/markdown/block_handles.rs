//! 实时 Markdown 左侧块级手柄、临时块选区高亮、拖拽重排落点线及边缘框选绘制。

use plinth_preview::markdown::Block;
use plinth_preview::markdown::blocks::{BlockUnit, BlockUnitKind, scan_block_units};
use plinth_render::{Color, Frame, Rect, Stroke};
use plinth_typeset::Item;

use super::line_numbers::number_room;
use crate::app::preview::markdown::block_ops::BlockHit;
use crate::app::{App, Focus};

const HANDLE_W: f32 = 14.0;
const HANDLE_H: f32 = 18.0;
const HANDLE_GAP: f32 = 6.0;
const BADGE_W: f32 = 22.0;
const BADGE_GAP: f32 = 8.0;

#[allow(clippy::too_many_arguments)]
pub(super) fn sync_and_draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    left: f32,
    origin_y: f32,
    live_caret: Option<usize>,
    live_selection: Option<(usize, usize)>,
) {
    if !app.markdown_live() {
        app.preview.markdown.blocks.hits.clear();
        app.preview.markdown.blocks.body_x = None;
        return;
    }

    let (Some(doc), Some(parsed), Some(laid)) = (
        app.editor.active(),
        app.preview.markdown.session.parsed.as_ref(),
        app.preview.markdown.session.layout.as_ref(),
    ) else {
        app.preview.markdown.blocks.hits.clear();
        app.preview.markdown.blocks.body_x = None;
        return;
    };
    let Some(rope) = doc.text().rope() else {
        return;
    };
    if !app.preview.markdown.is_checked(doc.revision) || parsed.len != rope.len_bytes() {
        // 解析与原文版本追平前先保持已有命中框或等待下一帧，防止偏移错乱。
        return;
    }

    let body_w = laid.key.width;
    let body_left = left;
    let reserved = if app.markdown_line_numbers_on() {
        number_room(app, frame)
    } else {
        0.0
    };
    let default_handle_x = (body_left - HANDLE_W - HANDLE_GAP - reserved).round();
    let badge_x = (body_left - BADGE_W - BADGE_GAP - reserved).round();
    let heading_active = |b: usize| -> bool {
        if app.focus != Focus::Editor || !matches!(parsed.blocks.get(b), Some(Block::Heading(..))) {
            return false;
        }
        let Some(range) = parsed.ranges.get(b) else {
            return false;
        };
        match (live_selection, live_caret) {
            (Some((sel_a, sel_b)), _) => sel_a < range.end && sel_b > range.start,
            (None, Some(caret)) => {
                range.start <= caret && caret <= range.end && laid.blank_point(caret).is_none()
            }
            (None, None) => false,
        }
    };

    let mut hits = Vec::new();
    let first_vis = laid.first_visible_block(origin_y, area.y).saturating_sub(2);
    let max_bottom = area.bottom() + 180.0;
    let skip_first = parsed.properties.is_some();
    let fallback_offset = app.markdown_base_size() * 0.7;

    for b in first_vis..laid.block_count().min(parsed.blocks.len()) {
        if skip_first && b == 0 {
            continue;
        }
        let Some(block_range) = parsed.ranges.get(b) else {
            continue;
        };
        if block_range.is_empty() || block_range.end > rope.len_bytes() {
            continue;
        }
        let motion_offset = app
            .preview
            .markdown
            .motion
            .as_ref()
            .map_or(0.0, |m| m.offset(b));
        let block_top = origin_y + laid.top(b) + motion_offset;
        if block_top > max_bottom {
            break;
        }
        let Some(lb) = laid.block_at(b) else {
            continue;
        };
        let block_h = lb.height.max(app.markdown_base_size() * 1.4);

        let line_idx = rope.byte_to_line(block_range.start);
        let slice_base = rope.line_to_byte(line_idx);
        let slice_end = rope.byte_to_char(block_range.end);
        let slice_end_byte = rope.char_to_byte(slice_end);
        let slice = rope.byte_slice(slice_base..slice_end_byte).to_string();

        let units = scan_block_units(&slice, slice_base, b, &parsed.blocks[b], block_range);
        let badge_on = heading_active(b);
        let hx = if badge_on && badge_x >= area.x + 2.0 {
            (badge_x - HANDLE_W - 4.0).round()
        } else {
            default_handle_x
        };

        for unit in units {
            let (rect, first_center_y) = compute_unit_box(
                &unit,
                block_range.start,
                lb.items(),
                (body_left, body_w, block_top, block_h, fallback_offset),
            );
            if rect.bottom() < area.y - 60.0 || rect.y > max_bottom {
                continue;
            }
            let handle = Rect::new(
                hx,
                (first_center_y - HANDLE_H * 0.5).round(),
                HANDLE_W,
                HANDLE_H,
            );
            hits.push(BlockHit { unit, rect, handle });
        }
    }

    app.preview.markdown.blocks.body_x = Some((body_left, body_left + body_w));
    app.preview.markdown.blocks.hits = hits;

    draw_overlays(app, frame, area, body_left, body_w);
}

fn compute_unit_box(
    unit: &BlockUnit,
    block_start: usize,
    items: &[Item],
    (body_left, body_w, block_top, block_h, fallback_offset): (f32, f32, f32, f32, f32),
) -> (Rect, f32) {
    let first_top_center = || -> f32 {
        items
            .iter()
            .find_map(|item| match item {
                Item::Text { baseline, size, .. } => Some(block_top + baseline - size * 0.36),
                Item::Check { rect, .. } => Some(block_top + rect.y + rect.h * 0.5),
                _ => None,
            })
            .unwrap_or(block_top + fallback_offset)
    };

    if matches!(unit.kind, BlockUnitKind::TopBlock) {
        return (
            Rect::new(body_left, block_top, body_w, block_h),
            first_top_center(),
        );
    }

    let rel_start = unit.range.start.saturating_sub(block_start);
    let rel_end = unit.range.end.saturating_sub(block_start);
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut first_center = None;

    for item in items {
        let (src, top, bottom, center) = match item {
            Item::Text {
                baseline,
                size,
                span: Some(span),
                ..
            } => {
                let Some(s) = span.source else {
                    continue;
                };
                let t = block_top + baseline - size * 0.85;
                let b = block_top + baseline + size * 0.28;
                let c = block_top + baseline - size * 0.36;
                (s as usize, t, b, c)
            }
            Item::Check { rect, source, .. } => (
                *source as usize,
                block_top + rect.y - 2.0,
                block_top + rect.bottom() + 2.0,
                block_top + rect.y + rect.h * 0.5,
            ),
            Item::Spot {
                rect,
                at: (_, source),
            } => (
                *source as usize,
                block_top + rect.y,
                block_top + rect.bottom(),
                block_top + rect.y + rect.h * 0.5,
            ),
            Item::Image {
                rect,
                at: Some((_, source)),
                ..
            } => (
                *source as usize,
                block_top + rect.y,
                block_top + rect.bottom(),
                block_top + rect.y + rect.h * 0.5,
            ),
            _ => continue,
        };
        if src >= rel_start && src < rel_end.max(rel_start + 1) {
            min_y = min_y.min(top);
            max_y = max_y.max(bottom);
            if first_center.is_none() {
                first_center = Some(center);
            }
        }
    }

    if min_y.is_finite() && max_y > min_y {
        let indent_x = (unit.list_depth as f32 * 16.0).min(body_w * 0.35);
        (
            Rect::new(
                body_left + indent_x,
                min_y,
                (body_w - indent_x).max(20.0),
                max_y - min_y,
            ),
            first_center.unwrap_or(min_y + fallback_offset * 0.6),
        )
    } else {
        (
            Rect::new(body_left, block_top, body_w, block_h),
            first_top_center(),
        )
    }
}

fn draw_overlays(app: &App, frame: &mut Frame<'_>, area: Rect, body_left: f32, body_w: f32) {
    let p = &app.palette;
    let state = &app.preview.markdown.blocks;
    let sel = app.active_block_selection();

    let dragging_now = state.drag.as_ref().is_some_and(|d| d.dragging);

    // 1. 临时块选区底色与左侧强调竖线（拖拽进行中时隐藏静态蓝条以免与幽灵占位重叠）。
    if let Some(sel) = &sel {
        let tint = p.accent.alpha(if p.dark { 0.14 } else { 0.08 });
        let bar_color = p.accent.alpha(0.75);
        for hit in &state.hits {
            if sel.contains(&hit.unit.range)
                && !(dragging_now
                    && state
                        .drag
                        .as_ref()
                        .is_some_and(|d| d.ranges.contains(&hit.unit.range)))
            {
                let r = hit.rect.inset(-4.0, -2.0);
                frame.rect_clipped(r, tint, 5.0, area);
                frame.rect_clipped(
                    Rect::new(r.x, r.y + 2.0, 2.5, (r.h - 4.0).max(4.0)),
                    bar_color,
                    1.25,
                    area,
                );
            }
        }
    }

    // 2. 正在拖拽块时的柔和源位占位框与目标落点线（放回原位时仅显示源位占位，不显示落点线）。
    if let Some(drag) = &state.drag
        && drag.dragging
    {
        let drag_tint = p.text.alpha(if p.dark { 0.055 } else { 0.04 });
        let ghost_border = p.text_muted.alpha(0.28);
        for hit in &state.hits {
            if drag.ranges.contains(&hit.unit.range) {
                let r = hit.rect.inset(-4.0, -1.0);
                frame.rect_clipped(r, drag_tint, 6.0, area);
                frame.stroke(
                    &plinth_render::rounded_outline(r.x, r.y, r.w, r.h, 6.0),
                    1.0,
                    ghost_border,
                    area,
                );
            }
        }
        if let Some(slot) = &drag.drop {
            let x0 = (body_left + slot.indent_depth as f32 * 18.0).min(body_left + body_w * 0.45);
            let w = (body_left + body_w - x0).max(20.0);
            let bar = Rect::new(x0, slot.line_y - 1.0, w, 2.0);
            frame.rect_clipped(bar, p.accent, 1.0, area);
            frame.rect_clipped(
                Rect::new(x0 - 3.0, slot.line_y - 3.0, 6.0, 6.0),
                p.accent,
                3.0,
                area,
            );
        }
    }

    // 3. 悬停或正在拖动的左侧极简双列六点手柄。
    let hovered_range = state.hover_unit.as_ref();
    for hit in &state.hits {
        let is_dragged = state
            .drag
            .as_ref()
            .is_some_and(|d| d.dragging && d.ranges.contains(&hit.unit.range));
        let is_hovered = hovered_range == Some(&hit.unit.range);
        let is_selected = sel.as_ref().is_some_and(|s| s.contains(&hit.unit.range));
        if !(is_hovered || is_dragged || is_selected) {
            continue;
        }
        if hit.handle.x < area.x + 2.0
            || hit.handle.bottom() < area.y
            || hit.handle.y > area.bottom()
        {
            continue;
        }
        let active = is_dragged || (is_hovered && state.hover_on_handle);
        if active {
            frame.rect_clipped(hit.handle, p.hover, 4.0, area);
        }
        let dot_color = if is_dragged {
            p.accent
        } else if active || is_selected {
            p.text_muted
        } else {
            p.text_muted.alpha(0.58)
        };
        draw_grip_dots(frame, hit.handle, dot_color, area);
    }

    // 4. 空白边距拖选矩形框。
    if let Some(marquee) = &state.marquee
        && marquee.active
    {
        let rect = marquee.rect();
        let fill = p.accent.alpha(if p.dark { 0.14 } else { 0.08 });
        let border = p.accent.alpha(0.45);
        frame.rect_clipped(rect, fill, 3.0, area);
        frame.stroke(
            &[
                Stroke::Line(rect.x, rect.y, rect.right(), rect.y),
                Stroke::Line(rect.right(), rect.y, rect.right(), rect.bottom()),
                Stroke::Line(rect.right(), rect.bottom(), rect.x, rect.bottom()),
                Stroke::Line(rect.x, rect.bottom(), rect.x, rect.y),
            ],
            1.0,
            border,
            area,
        );
    }
}

fn draw_grip_dots(frame: &mut Frame<'_>, rect: Rect, color: Color, clip: Rect) {
    let cx = rect.x + rect.w * 0.5;
    let cy = rect.y + rect.h * 0.5;
    for dx in [-2.2_f32, 2.2] {
        for dy in [-4.0_f32, 0.0, 4.0] {
            let r = Rect::new(cx + dx - 1.0, cy + dy - 1.0, 2.0, 2.0);
            frame.rect_clipped(r, color, 1.0, clip);
        }
    }
}
