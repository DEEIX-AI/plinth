//! Cards gallery view rendering for Obsidian Bases (`type: cards`).

use plinth_preview::base::{CellValue, EvaluatedView, FileProp, PropRef};
use plinth_render::rounded_outline;

use super::{GROUP_H, GroupHeader, draw_cell_content, draw_group_header, draw_vertical_scrollbar};
use crate::app::PreviewHover;
use crate::app::preview::base::Target;
use crate::app::{App, Hover};
use crate::layout::drawn_scroll;
use crate::view::{FontKind, Frame, Rect, center, ellipsize, ui_text, ui_text_small};

const OUTER_PAD: f32 = 20.0;
const GRID_GAP: f32 = 16.0;
const PROP_ROW_H: f32 = 24.0;
const TITLE_H: f32 = 26.0;

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, body: Rect, eval: &EvaluatedView) {
    let p = &app.palette.clone();
    let doc_id = app.preview.base.doc;
    let view_idx = eval.view_index;
    let view_spec = app
        .preview
        .base
        .spec
        .as_ref()
        .and_then(|s| s.views.get(view_idx));
    let has_cover = view_spec.is_some_and(|v| v.image.is_some());
    let target_card_w = view_spec.and_then(|v| v.card_size).unwrap_or(220) as f32;

    let inner_w = (body.w - OUTER_PAD * 2.0).max(120.0);
    let cols = ((inner_w + GRID_GAP) / (target_card_w + GRID_GAP))
        .floor()
        .max(1.0) as usize;
    let card_w = ((inner_w - GRID_GAP * (cols.saturating_sub(1)) as f32) / cols as f32).max(120.0);
    let cover_h = if has_cover {
        (card_w * 0.56).round()
    } else {
        0.0
    };
    let prop_indices: Vec<usize> = eval
        .columns
        .iter()
        .enumerate()
        .filter(|(_, c)| !matches!(c.prop, PropRef::File(FileProp::Name)))
        .take(5)
        .map(|(i, _)| i)
        .collect();
    let card_h = cover_h + 12.0 + TITLE_H + prop_indices.len() as f32 * PROP_ROW_H + 10.0;

    let collapsed = doc_id
        .and_then(|d| app.preview.base.doc_states.get(&d))
        .and_then(|s| s.view_ui(view_idx))
        .map(|v| v.collapsed_groups.clone())
        .unwrap_or_default();

    let mut total_h = OUTER_PAD;
    for group in &eval.groups {
        if eval.active_group.is_some() {
            total_h += GROUP_H + 8.0;
        }
        let key = group.key.clone().unwrap_or_default();
        if eval.active_group.is_some() && collapsed.contains(&key) {
            continue;
        }
        let rows_in_grid = group.rows.len().div_ceil(cols);
        if rows_in_grid > 0 {
            total_h += rows_in_grid as f32 * card_h
                + rows_in_grid.saturating_sub(1) as f32 * GRID_GAP
                + 16.0;
        }
    }
    total_h += OUTER_PAD;

    let max_y = f64::from((total_h - body.h).max(0.0));
    app.preview.base.layout.max_scroll = (0.0, max_y);
    app.preview.base.layout.table_body = body;
    let raw_sy = app.preview.base.active_scroll().1.clamp(0.0, max_y) as f32;
    let sy = drawn_scroll(raw_sy);

    let max_prop_label_w = prop_indices
        .iter()
        .map(|&idx| frame.measure(FontKind::Ui, app.fonts.ui_small, &eval.columns[idx].label))
        .fold(0.0_f32, f32::max);

    let mut y = body.y + OUTER_PAD - sy;
    let start_x = body.x + OUTER_PAD;
    let mut layout = std::mem::take(&mut app.preview.base.layout);

    for (g_idx, group) in eval.groups.iter().enumerate() {
        let key = group.key.clone().unwrap_or_default();
        let is_collapsed = eval.active_group.is_some() && collapsed.contains(&key);
        if eval.active_group.is_some() {
            let grow = Rect::new(start_x, y, inner_w, GROUP_H);
            if grow.bottom() > body.y && grow.y < body.bottom() {
                draw_group_header(
                    app,
                    frame,
                    grow,
                    body,
                    GroupHeader {
                        index: g_idx,
                        label: &group.label,
                        count: group.rows.len(),
                        collapsed: is_collapsed,
                    },
                    &mut layout.hits,
                );
            }
            y += GROUP_H + 8.0;
        }
        if is_collapsed {
            continue;
        }

        for chunk in group.rows.chunks(cols) {
            if y + card_h > body.y && y < body.bottom() {
                for (c_idx, row) in chunk.iter().enumerate() {
                    let cx = start_x + c_idx as f32 * (card_w + GRID_GAP);
                    let card = Rect::new(cx, y, card_w, card_h);
                    let card_hovered = matches!(
                        app.pointer.hover,
                        Hover::Preview(PreviewHover::Base(Target::NoteLink(r))) if r == row.record_index
                    );
                    let card_bg = if p.dark { p.group_bg } else { p.editor_bg };
                    let card_radius = p.tab_radius;
                    frame.rect_clipped(card, card_bg, card_radius, body);

                    if cover_h > 0.0 {
                        let cover_rect = Rect::new(card.x, card.y, card.w, cover_h);
                        frame.rect_clipped(cover_rect, p.group_bg, card_radius, body);
                        let cover_clip = cover_rect.intersect(body);
                        if let Some(Some(pixels)) = row
                            .cover
                            .as_ref()
                            .and_then(|k| app.preview.base.covers.get(k))
                        {
                            let (pw, ph) = (pixels.width as f32, pixels.height as f32);
                            let fit = (cover_rect.w / pw).max(cover_rect.h / ph);
                            let (dw, dh) = (pw * fit, ph * fit);
                            let (mx, my) = center(cover_rect);
                            frame.pixels_scaled(
                                Rect::new(mx - dw / 2.0, my - dh / 2.0, dw, dh),
                                pixels.width,
                                pixels.height,
                                &pixels.rgba,
                                cover_clip,
                            );
                        }
                        let top_strip =
                            Rect::new(card.x, card.y, card.w, card_radius).intersect(body);
                        if top_strip.w > 0.0 && top_strip.h > 0.0 {
                            frame.within(top_strip, |frame| {
                                frame.round_corners(card, card_radius, p.editor_bg);
                            });
                        }
                        frame.rect_clipped(
                            Rect::new(card.x, cover_rect.bottom() - 1.0, card.w, 1.0),
                            p.separator,
                            0.0,
                            body,
                        );
                        app.preview
                            .base
                            .layout
                            .hits
                            .push((cover_rect, Target::NoteLink(row.record_index)));
                    }

                    frame.stroke(
                        &rounded_outline(
                            card.x + 0.5,
                            card.y + 0.5,
                            card.w - 1.0,
                            card.h - 1.0,
                            card_radius,
                        ),
                        1.0,
                        if card_hovered { p.accent } else { p.border },
                        body,
                    );

                    let title_rect = Rect::new(
                        card.x + 10.0,
                        card.y + cover_h + 10.0,
                        card.w - 20.0,
                        TITLE_H,
                    );
                    let title = ellipsize(frame, &row.name, app.fonts.ui, title_rect.w);
                    ui_text(
                        frame,
                        app,
                        title_rect.x,
                        title_rect,
                        &title,
                        if card_hovered { p.accent } else { p.text },
                        body,
                    );
                    app.preview
                        .base
                        .layout
                        .hits
                        .push((title_rect, Target::NoteLink(row.record_index)));

                    let mut py = title_rect.bottom() + 2.0;
                    for &col_idx in &prop_indices {
                        let col = &eval.columns[col_idx];
                        let cell = &row.cells[col_idx];
                        let row_rect = Rect::new(card.x + 10.0, py, card.w - 20.0, PROP_ROW_H);
                        let label_w =
                            (max_prop_label_w + 6.0).clamp(38.0, (row_rect.w * 0.42).min(92.0));
                        let key_rect = Rect::new(row_rect.x, row_rect.y, label_w, row_rect.h);
                        let key_txt =
                            ellipsize(frame, &col.label, app.fonts.ui_small, label_w - 4.0);
                        ui_text_small(
                            frame,
                            app,
                            key_rect.x,
                            key_rect,
                            &key_txt,
                            p.text_muted,
                            body,
                        );
                        let val_rect = Rect::new(
                            key_rect.right(),
                            row_rect.y,
                            (row_rect.right() - key_rect.right()).max(24.0),
                            row_rect.h,
                        );
                        if matches!(cell.value, CellValue::Null) && col.prop.note_key().is_none() {
                            py += PROP_ROW_H;
                            continue;
                        }
                        draw_cell_content(
                            app,
                            frame,
                            val_rect,
                            body,
                            super::CellSpec {
                                col,
                                value: &cell.value,
                                text: &cell.text,
                                record_index: row.record_index,
                                col_index: col_idx,
                            },
                            &mut layout,
                        );
                        py += PROP_ROW_H;
                    }
                }
            }
            y += card_h + GRID_GAP;
        }
        if !group.rows.is_empty() {
            y += 16.0 - GRID_GAP;
        }
    }

    app.preview.base.layout = layout;
    draw_vertical_scrollbar(app, frame, body, raw_sy, max_y as f32);
}
