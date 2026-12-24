//! Table view rendering for Obsidian Bases: sticky header, collapsible group sections,
//! virtualized rows, bottom summary bar, and horizontal/vertical scrollbars.

use plinth_preview::base::{CellValue, EvaluatedView};
use plinth_preview::markdown::properties::Kind;
use plinth_render::Stroke;

use super::{GROUP_H, GroupHeader, draw_cell_content, draw_group_header, draw_vertical_scrollbar};
use crate::app::PreviewHover;
use crate::app::preview::base::Target;
use crate::app::{App, Hover};
use crate::layout::{drawn_scroll, hscrollbar_thumb};
use crate::view::{FontKind, Frame, Rect, ellipsize, ui_baseline, ui_text_small};

const HEADER_H: f32 = 32.0;
const ROW_H: f32 = 32.0;
const SUMMARY_H: f32 = 30.0;
const PAD_X: f32 = 10.0;
const MIN_COL_W: f32 = 88.0;
const MIN_NUM_W: f32 = 72.0;
const MIN_CHK_W: f32 = 54.0;
const MAX_COL_W: f32 = 280.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ColAlign {
    Left,
    Center,
    Right,
}

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, body: Rect, eval: &EvaluatedView) {
    let p = &app.palette.clone();
    let doc_id = app.preview.base.doc;
    let view_idx = eval.view_index;
    let has_summaries = eval.summary_ops.iter().any(Option::is_some);

    let header = Rect::new(body.x, body.y, body.w, HEADER_H.min(body.h));
    let summary_bar = if has_summaries && body.h > HEADER_H + SUMMARY_H {
        Rect::new(body.x, body.bottom() - SUMMARY_H, body.w, SUMMARY_H)
    } else {
        Rect::default()
    };
    let table_body = Rect::new(
        body.x,
        header.bottom(),
        body.w,
        (body.h - header.h - summary_bar.h).max(0.0),
    );
    app.preview.base.layout.header = header;
    app.preview.base.layout.summary_bar = summary_bar;
    app.preview.base.layout.table_body = table_body;

    let aligns = column_alignments(app, eval);
    let cache_key = (
        app.preview.base.eval_key,
        app.font_rev,
        app.fonts.ui.to_bits(),
        app.fonts.ui_small.to_bits(),
        body.w.to_bits(),
    );
    let widths = if app.preview.base.col_width_preview.is_none()
        && let Some((k, cached)) = &app.preview.base.layout.col_widths_cache
        && *k == cache_key
    {
        cached.clone()
    } else {
        let measured = measure_columns(app, frame, eval, &aligns, body.w);
        if app.preview.base.col_width_preview.is_none() {
            app.preview.base.layout.col_widths_cache = Some((cache_key, measured.clone()));
        }
        measured
    };
    let mut edges = Vec::with_capacity(widths.len() + 1);
    edges.push(0.0);
    for &w in &widths {
        edges.push(edges.last().copied().unwrap_or(0.0) + w);
    }
    let total_w = edges.last().copied().unwrap_or(0.0);
    app.preview.base.layout.col_widths = widths;
    app.preview.base.layout.col_edges = edges.clone();

    let collapsed = doc_id
        .and_then(|d| app.preview.base.doc_states.get(&d))
        .and_then(|s| s.view_ui(view_idx))
        .map(|v| v.collapsed_groups.clone())
        .unwrap_or_default();

    let mut total_h = 0.0_f32;
    for group in &eval.groups {
        if eval.active_group.is_some() {
            total_h += GROUP_H;
        }
        let key = group.key.clone().unwrap_or_default();
        if eval.active_group.is_some() && collapsed.contains(&key) {
            continue;
        }
        total_h += group.rows.len() as f32 * ROW_H;
    }

    let max_x = (total_w - table_body.w).max(0.0);
    let max_y = f64::from((total_h - table_body.h).max(0.0));
    app.preview.base.layout.max_scroll = (max_x, max_y);

    let raw_scroll = app.preview.base.active_scroll();
    let sx = raw_scroll.0.clamp(0.0, max_x);
    let sy = raw_scroll.1.clamp(0.0, max_y) as f32;
    let vis_sx = drawn_scroll(sx);
    let vis_sy = drawn_scroll(sy);

    // Sticky column header.
    let header_out = draw_table_header(
        app,
        frame,
        eval,
        &TableHeaderSpec {
            header,
            table_body,
            edges: &edges,
            aligns: &aligns,
            vis_sx,
        },
    );
    app.preview.base.layout.hits.extend(header_out.hits);
    app.preview
        .base
        .layout
        .header_hits
        .extend(header_out.header_hits);
    // Push resize seams after all column headers so `.rev().find(...)` prioritizes seams over
    // neighboring `ColumnHeader` cells.
    app.preview.base.layout.hits.extend(header_out.resize_seams);

    // Virtualized body rows & group headers.
    let mut y = table_body.y - vis_sy;
    let hover = app.pointer.hover;
    let visible_row_w = total_w.max(table_body.w);

    let mut layout = std::mem::take(&mut app.preview.base.layout);
    for (g_idx, group) in eval.groups.iter().enumerate() {
        let key = group.key.clone().unwrap_or_default();
        let is_collapsed = eval.active_group.is_some() && collapsed.contains(&key);
        if eval.active_group.is_some() {
            let grow = Rect::new(table_body.x, y, table_body.w, GROUP_H);
            if grow.bottom() > table_body.y && grow.y < table_body.bottom() {
                frame.rect_clipped(grow, p.group_bg, 0.0, table_body);
                draw_group_header(
                    app,
                    frame,
                    grow,
                    table_body,
                    GroupHeader {
                        index: g_idx,
                        label: &group.label,
                        count: group.rows.len(),
                        collapsed: is_collapsed,
                    },
                    &mut layout.hits,
                );
                frame.rect_clipped(
                    Rect::new(grow.x, grow.bottom() - 1.0, grow.w, 1.0),
                    p.separator,
                    0.0,
                    table_body,
                );
            }
            y += GROUP_H;
        }
        if is_collapsed {
            continue;
        }

        for row in &group.rows {
            let rrect = Rect::new(table_body.x, y, visible_row_w, ROW_H);
            if rrect.bottom() > table_body.y && rrect.y < table_body.bottom() {
                let row_hovered = matches!(
                    hover,
                    Hover::Preview(PreviewHover::Base(
                        Target::NoteLink(r) | Target::CellEdit(r, _) | Target::CellCheckbox(r, _)
                    )) if r == row.record_index
                );
                if row_hovered {
                    frame.rect_clipped(rrect, p.current_line, 0.0, table_body);
                }
                for (col_idx, (col, cell)) in eval.columns.iter().zip(&row.cells).enumerate() {
                    let x0 = table_body.x + edges[col_idx] - vis_sx;
                    let w = edges[col_idx + 1] - edges[col_idx];
                    let crect = Rect::new(x0, y, w, ROW_H);
                    if crect.right() < table_body.x || crect.x > table_body.right() {
                        continue;
                    }
                    draw_cell_content(
                        app,
                        frame,
                        crect,
                        table_body,
                        super::CellSpec {
                            col,
                            value: &cell.value,
                            text: &cell.text,
                            record_index: row.record_index,
                            col_index: col_idx,
                        },
                        &mut layout,
                    );
                    frame.rect_clipped(
                        Rect::new(crect.right() - 1.0, crect.y, 1.0, crect.h),
                        p.separator,
                        0.0,
                        table_body,
                    );
                }
                frame.rect_clipped(
                    Rect::new(table_body.x, rrect.bottom() - 1.0, table_body.w, 1.0),
                    p.separator,
                    0.0,
                    table_body,
                );
            }
            y += ROW_H;
        }
    }

    app.preview.base.layout = layout;
    // Sticky bottom summary bar.
    if summary_bar.h > 0.0 {
        draw_table_summary_bar(app, frame, eval, summary_bar, &edges, &aligns, vis_sx);
    }

    draw_vertical_scrollbar(app, frame, table_body, sy, max_y as f32);
    if max_x > 0.0 && table_body.w > 0.0 {
        let owner = app.preview.base.doc.map_or(0, |d| d.0);
        let area = crate::view::ScrollArea::BaseHorizontal;
        let content = table_body.w + max_x;
        let thumb = hscrollbar_thumb(table_body, vis_sx, content);
        let look = app.scrollbar_look(area, owner, sx, thumb.map(|_| table_body));
        if let Some(thumb) = thumb {
            crate::view::draw_thumb(frame, &app.palette, thumb, look);
        }
    }
}

struct TableHeaderSpec<'a> {
    header: Rect,
    table_body: Rect,
    edges: &'a [f32],
    aligns: &'a [ColAlign],
    vis_sx: f32,
}

struct TableHeaderOut {
    hits: Vec<(Rect, Target)>,
    header_hits: Vec<(Rect, usize)>,
    resize_seams: Vec<(Rect, Target)>,
}

fn draw_table_header(
    app: &App,
    frame: &mut Frame<'_>,
    eval: &EvaluatedView,
    spec: &TableHeaderSpec<'_>,
) -> TableHeaderOut {
    let p = &app.palette;
    let header = spec.header;
    let table_body = spec.table_body;
    frame.rect_clipped(header, p.group_bg, 0.0, header);
    let sort_rule = eval.active_sort.first();
    let mut out = TableHeaderOut {
        hits: Vec::with_capacity(eval.columns.len()),
        header_hits: Vec::with_capacity(eval.columns.len()),
        resize_seams: Vec::with_capacity(eval.columns.len()),
    };
    for (col_idx, col) in eval.columns.iter().enumerate() {
        let x0 = header.x + spec.edges[col_idx] - spec.vis_sx;
        let w = spec.edges[col_idx + 1] - spec.edges[col_idx];
        let cell = Rect::new(x0, header.y, w, header.h);
        if cell.right() < header.x || cell.x > header.right() {
            continue;
        }
        let hclip = cell.intersect(header);
        let hovered = matches!(
            app.pointer.hover,
            Hover::Preview(PreviewHover::Base(Target::ColumnHeader(c))) if c == col_idx
        );
        if hovered {
            frame.rect_clipped(cell, p.hover_fill(), 0.0, hclip);
        }
        let sorted = sort_rule.filter(|s| {
            plinth_preview::base::PropRef::parse(&s.property).canonical_key() == col.key
        });
        let arrow_w = if sorted.is_some() { 12.0 } else { 0.0 };
        let room = (w - PAD_X * 2.0 - arrow_w).max(0.0);
        let label = ellipsize(frame, &col.label, app.fonts.ui_small, room);
        let tw = frame.measure(FontKind::Ui, app.fonts.ui_small, &label);
        let label_x = match spec.aligns[col_idx] {
            ColAlign::Right => (cell.right() - PAD_X - arrow_w - tw).max(cell.x + PAD_X),
            ColAlign::Center => (cell.x + (cell.w - tw - arrow_w) / 2.0).max(cell.x + PAD_X),
            ColAlign::Left => cell.x + PAD_X,
        };
        let label_color = if sorted.is_some() {
            p.accent
        } else if hovered {
            p.text
        } else {
            p.text_muted
        };
        let end_x = ui_text_small(frame, app, label_x, cell, &label, label_color, hclip);
        if let Some(rule) = sorted {
            let cy = cell.y + cell.h / 2.0;
            let ax = if spec.aligns[col_idx] == ColAlign::Right {
                cell.right() - PAD_X - 3.0
            } else {
                (end_x + 6.0).min(cell.right() - 8.0)
            };
            let up = rule.direction == plinth_preview::base::SortDir::Asc;
            let strokes = if up {
                [
                    Stroke::Line(ax, cy + 3.5, ax, cy - 3.5),
                    Stroke::Line(ax - 2.8, cy - 0.7, ax, cy - 3.5),
                    Stroke::Line(ax + 2.8, cy - 0.7, ax, cy - 3.5),
                ]
            } else {
                [
                    Stroke::Line(ax, cy - 3.5, ax, cy + 3.5),
                    Stroke::Line(ax - 2.8, cy + 0.7, ax, cy + 3.5),
                    Stroke::Line(ax + 2.8, cy + 0.7, ax, cy + 3.5),
                ]
            };
            frame.stroke(&strokes, 1.2, p.accent, hclip);
        }
        let dragging_col = app
            .preview
            .base
            .col_width_preview
            .is_some_and(|(c, _)| c == col_idx);
        let resizing = dragging_col
            || matches!(
                app.pointer.hover,
                Hover::Preview(PreviewHover::Base(Target::ColumnResize(c))) if c == col_idx
            );
        let div_color = if resizing { p.accent } else { p.separator };
        frame.rect_clipped(
            Rect::new(cell.right() - 1.0, header.y + 5.0, 1.0, header.h - 10.0),
            div_color,
            0.0,
            header,
        );
        if dragging_col {
            frame.rect_clipped(
                Rect::new(cell.right() - 1.0, table_body.y, 1.0, table_body.h),
                p.accent.alpha(if p.dark { 0.45 } else { 0.35 }),
                0.0,
                table_body,
            );
        }
        out.hits.push((hclip, Target::ColumnHeader(col_idx)));
        out.header_hits.push((hclip, col_idx));
        let seam = Rect::new(cell.right() - 3.0, header.y, 6.0, header.h).intersect(header);
        if seam.w > 0.0 && cell.right() >= header.x + 16.0 {
            out.resize_seams.push((seam, Target::ColumnResize(col_idx)));
        }
    }
    frame.rect(
        Rect::new(header.x, header.bottom() - 1.0, header.w, 1.0),
        p.separator,
    );
    out
}

fn draw_table_summary_bar(
    app: &App,
    frame: &mut Frame<'_>,
    eval: &EvaluatedView,
    summary_bar: Rect,
    edges: &[f32],
    aligns: &[ColAlign],
    vis_sx: f32,
) {
    let p = &app.palette;
    frame.rect_clipped(summary_bar, p.group_bg, 0.0, summary_bar);
    frame.rect(
        Rect::new(summary_bar.x, summary_bar.y, summary_bar.w, 1.0),
        p.separator,
    );
    for (col_idx, (op, val)) in eval
        .summary_ops
        .iter()
        .zip(&eval.summary_values)
        .enumerate()
    {
        let Some(op) = op else { continue };
        let Some(val) = val else { continue };
        let x0 = summary_bar.x + edges[col_idx] - vis_sx;
        let w = edges[col_idx + 1] - edges[col_idx];
        let cell = Rect::new(x0, summary_bar.y, w, summary_bar.h);
        if cell.right() < summary_bar.x || cell.x > summary_bar.right() {
            continue;
        }
        let sclip = cell.intersect(summary_bar);
        let prefix = summary_short_label(*op);
        let size = app.fonts.ui_small;
        let prefix_label = format!("{prefix} ");
        let pw = frame.measure(FontKind::Ui, size, &prefix_label);
        let vw = frame.measure(FontKind::Mono, size, val);
        let baseline = ui_baseline(app, cell, size);
        let total_tw = pw + vw;
        let room = (w - PAD_X * 2.0).max(0.0);
        if total_tw <= room + 0.5 {
            let start_x = match aligns[col_idx] {
                ColAlign::Right => (cell.right() - PAD_X - total_tw).max(cell.x + PAD_X),
                ColAlign::Center => (cell.x + (cell.w - total_tw) / 2.0).max(cell.x + PAD_X),
                ColAlign::Left => cell.x + PAD_X,
            };
            frame.text(
                FontKind::Ui,
                size,
                start_x,
                baseline,
                &prefix_label,
                p.text_dim,
                sclip,
            );
            frame.text(
                FontKind::Mono,
                size,
                start_x + pw,
                baseline,
                val,
                p.text_muted,
                sclip,
            );
        } else {
            let txt = format!("{prefix} {val}");
            let fitted = ellipsize(frame, &txt, size, room);
            let fw = frame.measure(FontKind::Ui, size, &fitted);
            let x = match aligns[col_idx] {
                ColAlign::Right => (cell.right() - PAD_X - fw).max(cell.x + PAD_X),
                ColAlign::Center => (cell.x + (cell.w - fw) / 2.0).max(cell.x + PAD_X),
                ColAlign::Left => cell.x + PAD_X,
            };
            ui_text_small(frame, app, x, cell, &fitted, p.text_muted, sclip);
        }
    }
}

fn column_alignments(app: &App, eval: &EvaluatedView) -> Vec<ColAlign> {
    eval.columns
        .iter()
        .enumerate()
        .map(|(col_idx, col)| {
            match app.preview.base.prop_kind(&col.prop) {
                Some(Kind::Checkbox) => return ColAlign::Center,
                Some(Kind::Number) => return ColAlign::Right,
                _ => {}
            }
            for group in &eval.groups {
                for row in &group.rows {
                    match &row.cells[col_idx].value {
                        CellValue::Bool(_) => return ColAlign::Center,
                        CellValue::Number(_) => return ColAlign::Right,
                        CellValue::Null => {}
                        _ => return ColAlign::Left,
                    }
                }
            }
            ColAlign::Left
        })
        .collect()
}

fn measure_columns(
    app: &App,
    frame: &mut Frame<'_>,
    eval: &EvaluatedView,
    aligns: &[ColAlign],
    avail_w: f32,
) -> Vec<f32> {
    let size = app.fonts.ui;
    let small = app.fonts.ui_small;
    let col_sizes = app
        .preview
        .base
        .spec
        .as_ref()
        .and_then(|s| s.views.get(eval.view_index))
        .map(|v| &v.column_sizes);
    let preview_drag = app.preview.base.col_width_preview;
    let mut customized = Vec::with_capacity(eval.columns.len());
    let mut widths: Vec<f32> = eval
        .columns
        .iter()
        .enumerate()
        .map(|(col_idx, col)| {
            if let Some((dc, dw)) = preview_drag
                && dc == col_idx
            {
                customized.push(true);
                return dw.clamp(54.0, 480.0);
            }
            if let Some(&saved) = col_sizes.and_then(|m| m.get(&col.key)) {
                customized.push(true);
                return (saved as f32).clamp(54.0, 480.0);
            }
            customized.push(false);
            let align = aligns[col_idx];
            let arrow_extra = if eval.active_sort.first().is_some_and(|s| {
                plinth_preview::base::PropRef::parse(&s.property).canonical_key() == col.key
            }) {
                14.0
            } else {
                0.0
            };
            let mut w = frame.measure(FontKind::Ui, small, &col.label) + 24.0 + arrow_extra;
            if let (Some(op), Some(val)) = (
                eval.summary_ops.get(col_idx).copied().flatten(),
                eval.summary_values.get(col_idx).and_then(|v| v.as_deref()),
            ) {
                let prefix = summary_short_label(op);
                let sw = frame.measure(FontKind::Ui, small, &format!("{prefix} "))
                    + frame.measure(FontKind::Mono, small, val)
                    + 24.0;
                w = w.max(sw);
            }
            if align != ColAlign::Center {
                let mut sampled = 0usize;
                for group in &eval.groups {
                    for row in &group.rows {
                        if sampled >= 120 {
                            break;
                        }
                        let text = &row.cells[col_idx].text;
                        if !text.is_empty() {
                            let fk = match &row.cells[col_idx].value {
                                CellValue::Number(_) | CellValue::Date(_) => FontKind::Mono,
                                _ => FontKind::Ui,
                            };
                            let fs = match &row.cells[col_idx].value {
                                CellValue::Text(_)
                                    if matches!(
                                        col.prop,
                                        plinth_preview::base::PropRef::File(
                                            plinth_preview::base::FileProp::Name
                                        )
                                    ) =>
                                {
                                    size
                                }
                                _ => small,
                            };
                            w = w.max(frame.measure(fk, fs, text) + 24.0);
                        }
                        sampled += 1;
                    }
                }
            }
            let min_w = match align {
                ColAlign::Center => MIN_CHK_W,
                ColAlign::Right => MIN_NUM_W,
                ColAlign::Left => MIN_COL_W,
            };
            w.clamp(min_w, MAX_COL_W)
        })
        .collect();

    let total: f32 = widths.iter().sum();
    if total < avail_w && avail_w > 0.0 && !widths.is_empty() {
        let flex_indices: Vec<usize> = customized
            .iter()
            .enumerate()
            .filter_map(|(i, &is_custom)| (!is_custom).then_some(i))
            .collect();
        if !flex_indices.is_empty() && preview_drag.is_none() {
            let extra = (avail_w - total) / flex_indices.len() as f32;
            for i in flex_indices {
                widths[i] += extra;
            }
        }
    }
    widths
}

fn summary_short_label(op: plinth_preview::base::SummaryOp) -> &'static str {
    plinth_typeset::summary_short_label(op)
}
