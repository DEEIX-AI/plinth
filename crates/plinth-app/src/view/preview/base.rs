//! Native rendering for Obsidian Bases (`.base`) views: toolbar, Table, Cards, List, and
//! inline cell editors.

use std::borrow::Cow;

use plinth_i18n::t;
use plinth_preview::base::{CellValue, EvaluatedColumn, EvaluatedView, PropRef, ViewKind};
use plinth_preview::markdown::properties::Kind;
use plinth_render::{Stroke, rounded_outline};

use super::draw_floating_bar;
use crate::app::PreviewHover;
use crate::app::preview::base::{BasePopover, Target};
use crate::app::{App, Focus, Hover};
use crate::layout::{SEGMENT_H, SEGMENT_SPACING};
use crate::theme::{Palette, RADIUS_POPUP, RADIUS_ROW};
use crate::view::controls::segment_track;
use crate::view::fields::draw_bar_field;
use crate::view::{
    FieldBoxState, FontKind, Frame, Rect, center, ellipsize, field_box, ui_baseline, ui_text,
    ui_text_small,
};

mod cards;
mod popovers;
mod table;

pub(super) const TOOLBAR_H: f32 = 42.0;
const PAD_X: f32 = 14.0;
const BTN_H: f32 = 26.0;
const BTN_PAD: f32 = 10.0;
const GAP: f32 = 8.0;
const LIST_ROW_H: f32 = 34.0;
const GROUP_H: f32 = 30.0;

pub(in crate::view) fn draw(app: &mut App, frame: &mut Frame<'_>, area: Rect) {
    super::background(app, frame, area);
    app.preview.base.layout.area = area;
    app.preview.base.layout.hits.clear();
    app.preview.base.layout.popover_hits.clear();
    app.preview.base.layout.view_tab_hits.clear();
    app.preview.base.layout.header_hits.clear();
    app.preview.base.layout.cell_rects.clear();
    app.preview.base.layout.filter_btn_rect = Rect::default();
    app.preview.base.layout.props_btn_rect = Rect::default();
    app.preview.base.layout.add_view_rect = Rect::default();
    app.preview.base.layout.popover_rect = Rect::default();

    if area.w < 40.0 || area.h < 40.0 {
        return;
    }

    let toolbar = Rect::new(area.x, area.y, area.w, TOOLBAR_H.min(area.h));
    app.preview.base.layout.toolbar = toolbar;
    draw_toolbar(app, frame, toolbar);

    let body = Rect::new(
        area.x,
        toolbar.bottom(),
        area.w,
        (area.h - toolbar.h).max(0.0),
    );
    app.preview.base.layout.body = body;
    if body.w <= 0.0 || body.h <= 0.0 {
        return;
    }

    if let Some(err) = app.preview.base.parse_error.clone() {
        draw_error_state(app, frame, body, &err);
        popovers::draw_active_popover(app, frame, area);
        return;
    }

    let Some(eval) = app.preview.base.evaluated.clone() else {
        popovers::draw_active_popover(app, frame, area);
        return;
    };
    if eval.total_rows == 0 {
        draw_empty_state(app, frame, body);
        popovers::draw_active_popover(app, frame, area);
        return;
    }

    let kind = app.preview.base.active_view_kind();
    match kind {
        ViewKind::Table => table::draw(app, frame, body, &eval),
        ViewKind::Cards => cards::draw(app, frame, body, &eval),
        ViewKind::List => draw_list(app, frame, body, &eval),
    }

    if let Some(mut edit) = app.preview.base.cell_edit.take() {
        let caret = draw_active_cell_edit(app, frame, body, &mut edit);
        if app.focus == Focus::BaseCell {
            app.ime.cursor = caret;
        }
        app.preview.base.cell_edit = Some(edit);
    }
    popovers::draw_active_popover(app, frame, area);
}

fn draw_toolbar(app: &mut App, frame: &mut Frame<'_>, bar: Rect) {
    let p = &app.palette.clone();
    let size = app.fonts.ui_small;
    frame.rect(bar, p.editor_bg);
    frame.rect(
        Rect::new(bar.x, bar.bottom() - 1.0, bar.w, 1.0),
        p.separator,
    );

    let active_idx = app.preview.base.active_view_index();
    let views: Vec<(String, ViewKind)> = app
        .preview
        .base
        .spec
        .as_ref()
        .map(|s| s.views.iter().map(|v| (v.name.clone(), v.kind)).collect())
        .unwrap_or_default();
    let active_filter_count = app
        .preview
        .base
        .spec
        .as_ref()
        .and_then(|s| s.views.get(active_idx))
        .and_then(|v| v.filters.as_ref())
        .map_or(0, |f| {
            plinth_preview::base::VisualFilters::from_node(Some(f))
                .items
                .len()
        });
    let count_text = app
        .preview
        .base
        .evaluated
        .as_ref()
        .map(|e| t!("base-item-count", count = e.total_rows));

    // Place right-side action buttons first so view tabs get layout priority over the search box.
    let new_label = t!("base-new-note");
    let new_w = frame.measure(FontKind::Ui, size, new_label) + BTN_PAD * 2.0;
    let group_label = t!("base-group-by");
    let group_w = frame.measure(FontKind::Ui, size, group_label) + BTN_PAD * 2.0;
    let props_label = t!("base-properties");
    let props_w = frame.measure(FontKind::Ui, size, props_label) + BTN_PAD * 2.0;
    let filter_label: Cow<'_, str> = if active_filter_count > 0 {
        Cow::Owned(format!("{} ({active_filter_count})", t!("base-filter")))
    } else {
        Cow::Borrowed(t!("base-filter"))
    };
    let filter_w = frame.measure(FontKind::Ui, size, &filter_label) + BTN_PAD * 2.0;

    let y = bar.y + (bar.h - BTN_H) / 2.0;
    let mut right_edge = bar.right() - PAD_X;

    let new_rect = Rect::new(right_edge - new_w, y, new_w, BTN_H);
    right_edge = new_rect.x - GAP;

    let group_rect = Rect::new(right_edge - group_w, y, group_w, BTN_H);
    right_edge = group_rect.x - GAP;

    let props_rect = Rect::new(right_edge - props_w, y, props_w, BTN_H);
    right_edge = props_rect.x - GAP;

    let filter_rect = Rect::new(right_edge - filter_w, y, filter_w, BTN_H);
    let buttons_left = filter_rect.x - GAP;

    let add_btn_w = 22.0_f32;
    let tabs_max_w = (buttons_left - (bar.x + PAD_X) - add_btn_w - 6.0).max(0.0);
    let mut total_track_w = |pad: f32| -> f32 {
        if views.is_empty() {
            return 0.0;
        }
        let sum: f32 = views
            .iter()
            .map(|(name, _)| (frame.measure(FontKind::Ui, size, name) + pad * 2.0).ceil())
            .sum();
        4.0 + sum + SEGMENT_SPACING * views.len().saturating_sub(1) as f32
    };
    let seg_pad = if total_track_w(10.0) > tabs_max_w {
        7.0
    } else {
        10.0
    };
    let mut tabs_total_w = 0.0_f32;
    let mut sx_probe = bar.x + PAD_X + 2.0;
    for (idx, (name, _)) in views.iter().enumerate() {
        let w = (frame.measure(FontKind::Ui, size, name) + seg_pad * 2.0).ceil();
        if sx_probe + w + 2.0 > buttons_left {
            break;
        }
        sx_probe += w + if idx + 1 < views.len() {
            SEGMENT_SPACING
        } else {
            0.0
        };
        tabs_total_w = sx_probe + 2.0 - (bar.x + PAD_X);
    }
    let add_reserved = if tabs_total_w > 0.0 {
        6.0 + add_btn_w
    } else {
        0.0
    };
    let count_w = count_text
        .as_ref()
        .map_or(0.0, |c| 10.0 + frame.measure(FontKind::Ui, size, c));
    let avail_with_count =
        buttons_left - (bar.x + PAD_X + tabs_total_w + add_reserved + count_w) - GAP;
    let avail_no_count = buttons_left - (bar.x + PAD_X + tabs_total_w + add_reserved) - GAP;
    let search_w = if avail_with_count >= 96.0 {
        avail_with_count.min(170.0)
    } else if avail_no_count >= 96.0 {
        avail_no_count.min(170.0)
    } else {
        0.0
    };

    right_edge = buttons_left;
    let search_rect = if search_w > 0.0 {
        let r = Rect::new(right_edge - search_w, y, search_w, BTN_H);
        right_edge = r.x - GAP;
        r
    } else {
        Rect::default()
    };

    // Segmented view tabs on the left (mirrors top-bar & sidebar segmented control).
    let hover = app.pointer.hover;
    let tabs_out = draw_toolbar_view_tabs(
        app,
        frame,
        bar,
        &ToolbarTabsSpec {
            right_edge,
            views: &views,
            active_idx,
            seg_pad,
            add_btn_w,
            count_text: count_text.as_deref(),
        },
    );
    app.preview.base.layout.hits.extend(tabs_out.hits);
    app.preview
        .base
        .layout
        .view_tab_hits
        .extend(tabs_out.view_tab_hits);
    if let Some(add_rect) = tabs_out.add_view_rect {
        app.preview.base.layout.add_view_rect = add_rect;
    }

    // Quick search box.
    app.preview.base.layout.search_rect = search_rect;
    if search_rect.w > 0.0 {
        let focused = app.focus == Focus::BaseSearch;
        frame.within(bar, |frame| {
            field_box(
                app,
                frame,
                search_rect,
                p.editor_bg,
                FieldBoxState::focused(focused),
            );
        });
        app.preview
            .base
            .layout
            .hits
            .push((search_rect, Target::Search));

        let mut has_query = false;
        if let Some(doc) = app.preview.base.doc {
            let view_idx = app.preview.base.active_view_index();
            let placeholder = t!("base-filter-placeholder");
            let mut field = {
                let state = app.preview.base.doc_states.entry(doc).or_default();
                state.view_ui_mut(view_idx).search.clone()
            };
            has_query = !field.text().is_empty();
            let clear_w = if has_query { 20.0 } else { 0.0 };
            let inner = Rect::new(
                search_rect.x + 8.0,
                search_rect.y,
                (search_rect.w - 16.0 - clear_w).max(12.0),
                search_rect.h,
            );
            let caret = draw_bar_field(app, frame, inner, &mut field, placeholder, focused);
            if focused {
                app.ime.cursor = caret;
            }
            if let Some(state) = app.preview.base.doc_states.get_mut(&doc) {
                state.view_ui_mut(view_idx).search = field;
            }
        }
        if has_query {
            let clear_rect = Rect::new(
                search_rect.right() - 22.0,
                search_rect.y,
                20.0,
                search_rect.h,
            );
            let (cx, cy) = center(clear_rect);
            let hovered = matches!(
                hover,
                Hover::Preview(PreviewHover::Base(Target::SearchClear))
            );
            let c = if hovered { p.text } else { p.text_dim };
            frame.stroke(
                &[
                    Stroke::Line(cx - 3.5, cy - 3.5, cx + 3.5, cy + 3.5),
                    Stroke::Line(cx - 3.5, cy + 3.5, cx + 3.5, cy - 3.5),
                ],
                1.2,
                c,
                bar,
            );
            app.preview
                .base
                .layout
                .hits
                .push((clear_rect, Target::SearchClear));
        }
    }

    app.preview.base.layout.filter_btn_rect = filter_rect;
    app.preview.base.layout.props_btn_rect = props_rect;
    let action_hits = draw_toolbar_action_buttons(
        app,
        frame,
        bar,
        &ToolbarButtonsSpec {
            filter_rect,
            filter_label: &filter_label,
            active_filter_count,
            props_rect,
            props_label,
            group_rect,
            group_label,
            new_rect,
            new_label,
        },
    );
    app.preview.base.layout.hits.extend(action_hits);
}

struct ToolbarTabsSpec<'a> {
    right_edge: f32,
    views: &'a [(String, ViewKind)],
    active_idx: usize,
    seg_pad: f32,
    add_btn_w: f32,
    count_text: Option<&'a str>,
}

struct ToolbarTabsOut {
    add_view_rect: Option<Rect>,
    hits: Vec<(Rect, Target)>,
    view_tab_hits: Vec<(Rect, usize)>,
}

fn draw_toolbar_view_tabs(
    app: &App,
    frame: &mut Frame<'_>,
    bar: Rect,
    spec: &ToolbarTabsSpec<'_>,
) -> ToolbarTabsOut {
    let p = &app.palette;
    let size = app.fonts.ui_small;
    let hover = app.pointer.hover;
    let mut out = ToolbarTabsOut {
        add_view_rect: None,
        hits: Vec::new(),
        view_tab_hits: Vec::new(),
    };
    let tabs_clip = Rect::new(bar.x, bar.y, (spec.right_edge - bar.x).max(0.0), bar.h);
    let track_y = bar.y + (bar.h - (SEGMENT_H + 4.0)) / 2.0;
    let seg_y = track_y + 2.0;
    let mut tab_rects: Vec<(usize, &str, Rect)> = Vec::new();
    let mut sx = bar.x + PAD_X + 2.0;
    for (idx, (name, _)) in spec.views.iter().enumerate() {
        let w = (frame.measure(FontKind::Ui, size, name) + spec.seg_pad * 2.0).ceil();
        if sx + w + 2.0 > spec.right_edge {
            break;
        }
        tab_rects.push((idx, name.as_str(), Rect::new(sx, seg_y, w, SEGMENT_H)));
        sx += w + SEGMENT_SPACING;
    }

    if let (Some((_, _, first)), Some((_, _, last))) = (tab_rects.first(), tab_rects.last()) {
        let track = Rect::new(
            first.x - 2.0,
            track_y,
            last.right() - first.x + 4.0,
            SEGMENT_H + 4.0,
        );
        let active_slot = tab_rects
            .iter()
            .find_map(|&(idx, _, rect)| (idx == spec.active_idx).then_some(rect));
        segment_track(frame, p, track, p.editor_bg, active_slot, tabs_clip);
        for &(idx, name, rect) in &tab_rects {
            let active = idx == spec.active_idx;
            let hovered =
                matches!(hover, Hover::Preview(PreviewHover::Base(Target::ViewTab(i))) if i == idx);
            if !active && hovered {
                frame.rect_clipped(
                    rect,
                    p.controls().secondary.hover.background,
                    RADIUS_ROW,
                    tabs_clip,
                );
            }
            let text_color = if active {
                p.text
            } else if hovered {
                p.controls().secondary.hover.foreground
            } else {
                p.text_muted
            };
            ui_text_small(
                frame,
                app,
                rect.x + spec.seg_pad,
                rect,
                name,
                text_color,
                tabs_clip,
            );
            out.hits.push((rect, Target::ViewTab(idx)));
            out.view_tab_hits.push((rect, idx));
        }
        let add_x = track.right() + 6.0;
        let mut after_tabs_x = track.right();
        if add_x + spec.add_btn_w <= spec.right_edge {
            let add_rect = Rect::new(
                add_x,
                bar.y + (bar.h - spec.add_btn_w) / 2.0,
                spec.add_btn_w,
                spec.add_btn_w,
            );
            let add_hover = matches!(hover, Hover::Preview(PreviewHover::Base(Target::AddView)));
            if add_hover {
                frame.rect_clipped(add_rect, p.hover_fill(), RADIUS_ROW, tabs_clip);
            }
            let (cx, cy) = center(add_rect);
            let col = if add_hover {
                p.controls().ghost.hover.foreground
            } else {
                p.text_muted
            };
            frame.stroke(
                &[
                    Stroke::Line(cx - 4.0, cy, cx + 4.0, cy),
                    Stroke::Line(cx, cy - 4.0, cx, cy + 4.0),
                ],
                1.3,
                col,
                tabs_clip,
            );
            out.add_view_rect = Some(add_rect);
            out.hits.push((add_rect, Target::AddView));
            after_tabs_x = add_rect.right();
        }
        if let Some(count) = spec.count_text {
            let cw = frame.measure(FontKind::Ui, size, count);
            let cx = after_tabs_x + 10.0;
            if cx + cw <= spec.right_edge {
                ui_text_small(frame, app, cx, bar, count, p.text_dim, tabs_clip);
            }
        }
    } else if let Some(count) = spec.count_text {
        let cw = frame.measure(FontKind::Ui, size, count);
        let cx = bar.x + PAD_X;
        if cx + cw <= spec.right_edge {
            ui_text_small(frame, app, cx, bar, count, p.text_dim, tabs_clip);
        }
    }
    out
}

struct ToolbarButtonsSpec<'a> {
    filter_rect: Rect,
    filter_label: &'a str,
    active_filter_count: usize,
    props_rect: Rect,
    props_label: &'a str,
    group_rect: Rect,
    group_label: &'a str,
    new_rect: Rect,
    new_label: &'a str,
}

fn draw_toolbar_action_buttons(
    app: &App,
    frame: &mut Frame<'_>,
    bar: Rect,
    spec: &ToolbarButtonsSpec<'_>,
) -> Vec<(Rect, Target)> {
    let p = &app.palette;
    let hover = app.pointer.hover;
    let mut hits = Vec::with_capacity(4);

    let filter_open = matches!(app.preview.base.popover, BasePopover::Filter(_));
    let filter_active = filter_open || spec.active_filter_count > 0;
    let filter_hover = matches!(
        hover,
        Hover::Preview(PreviewHover::Base(Target::FilterButton))
    );
    let filter_colors =
        p.controls()
            .filter_button(filter_active)
            .resolve(true, filter_hover, false);
    frame.rect_clipped(spec.filter_rect, filter_colors.background, RADIUS_ROW, bar);
    ui_text_small(
        frame,
        app,
        spec.filter_rect.x + BTN_PAD,
        spec.filter_rect,
        spec.filter_label,
        filter_colors.foreground,
        bar,
    );
    hits.push((spec.filter_rect, Target::FilterButton));

    let props_open = matches!(app.preview.base.popover, BasePopover::Properties(_));
    let props_hover = matches!(
        hover,
        Hover::Preview(PreviewHover::Base(Target::PropertiesButton))
    );
    let props_colors = p
        .controls()
        .filter_button(props_open)
        .resolve(true, props_hover, false);
    frame.rect_clipped(spec.props_rect, props_colors.background, RADIUS_ROW, bar);
    ui_text_small(
        frame,
        app,
        spec.props_rect.x + BTN_PAD,
        spec.props_rect,
        spec.props_label,
        props_colors.foreground,
        bar,
    );
    hits.push((spec.props_rect, Target::PropertiesButton));

    let grouped = app
        .preview
        .base
        .evaluated
        .as_ref()
        .is_some_and(|e| e.active_group.is_some());
    let group_hover = matches!(
        hover,
        Hover::Preview(PreviewHover::Base(Target::GroupButton))
    );
    let group_colors = p
        .controls()
        .filter_button(grouped)
        .resolve(true, group_hover, false);
    frame.rect_clipped(spec.group_rect, group_colors.background, RADIUS_ROW, bar);
    ui_text_small(
        frame,
        app,
        spec.group_rect.x + BTN_PAD,
        spec.group_rect,
        spec.group_label,
        group_colors.foreground,
        bar,
    );
    hits.push((spec.group_rect, Target::GroupButton));

    let new_hover = matches!(hover, Hover::Preview(PreviewHover::Base(Target::NewNote)));
    let new_colors = p.controls().primary.resolve(true, new_hover, false);
    frame.rect_clipped(spec.new_rect, new_colors.background, RADIUS_ROW, bar);
    ui_text_small(
        frame,
        app,
        spec.new_rect.x + BTN_PAD,
        spec.new_rect,
        spec.new_label,
        new_colors.foreground,
        bar,
    );
    hits.push((spec.new_rect, Target::NewNote));

    hits
}

fn draw_error_state(app: &App, frame: &mut Frame<'_>, body: Rect, error: &str) {
    let p = &app.palette;
    let size = app.fonts.ui;
    let small = app.fonts.ui_small;
    let card_w = (body.w - 48.0).clamp(240.0, 560.0);
    let card_h = 88.0;
    let card = Rect::new(
        body.x + (body.w - card_w) / 2.0,
        body.y + (body.h - card_h).max(24.0) / 3.0,
        card_w,
        card_h,
    );
    frame.rect_clipped(card, p.error.alpha(0.08), RADIUS_POPUP, body);
    frame.stroke(
        &rounded_outline(
            card.x + 0.5,
            card.y + 0.5,
            card.w - 1.0,
            card.h - 1.0,
            RADIUS_POPUP,
        ),
        1.0,
        p.error.alpha(0.35),
        body,
    );
    let title = t!("base-parse-error");
    let title_row = Rect::new(card.x + 16.0, card.y + 14.0, card.w - 32.0, 24.0);
    ui_text(frame, app, title_row.x, title_row, title, p.error, card);
    let msg_row = Rect::new(card.x + 16.0, card.y + 42.0, card.w - 32.0, 30.0);
    let msg = ellipsize(frame, error, small, msg_row.w);
    ui_text_small(frame, app, msg_row.x, msg_row, &msg, p.text_muted, card);
    let _ = size;
}

fn draw_empty_state(app: &App, frame: &mut Frame<'_>, body: Rect) {
    let msg = t!("base-empty");
    let size = app.fonts.ui;
    let w = frame.measure(FontKind::Ui, size, msg);
    let row = Rect::new(
        body.x + (body.w - w) / 2.0,
        body.y + body.h * 0.36,
        w + 8.0,
        24.0,
    );
    ui_text(frame, app, row.x, row, msg, app.palette.text_muted, body);
}

fn draw_list(app: &mut App, frame: &mut Frame<'_>, body: Rect, eval: &EvaluatedView) {
    let p = &app.palette.clone();
    let doc_id = app.preview.base.doc;
    let view_idx = eval.view_index;
    let scroll_y = app.preview.base.active_scroll().1 as f32;
    let collapsed = doc_id
        .and_then(|d| app.preview.base.doc_states.get(&d))
        .and_then(|s| s.view_ui(view_idx))
        .map(|v| v.collapsed_groups.clone())
        .unwrap_or_default();

    let mut total_h = 16.0_f32;
    for group in &eval.groups {
        if eval.active_group.is_some() {
            total_h += GROUP_H;
        }
        let key = group.key.clone().unwrap_or_default();
        if eval.active_group.is_some() && collapsed.contains(&key) {
            continue;
        }
        total_h += group.rows.len() as f32 * LIST_ROW_H;
    }
    total_h += 16.0;
    let max_y = f64::from((total_h - body.h).max(0.0));
    app.preview.base.layout.max_scroll = (0.0, max_y);
    app.preview.base.layout.table_body = body;
    let sy = scroll_y.clamp(0.0, max_y as f32);

    let mut y = body.y + 12.0 - sy;
    let hover = app.pointer.hover;
    let content_x = body.x + 20.0;
    let content_w = (body.w - 40.0).max(0.0);

    let mut layout = std::mem::take(&mut app.preview.base.layout);
    for (g_idx, group) in eval.groups.iter().enumerate() {
        let key = group.key.clone().unwrap_or_default();
        let is_collapsed = eval.active_group.is_some() && collapsed.contains(&key);
        if eval.active_group.is_some() {
            let row = Rect::new(content_x, y, content_w, GROUP_H);
            if row.bottom() > body.y && row.y < body.bottom() {
                draw_group_header(
                    app,
                    frame,
                    row,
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
            y += GROUP_H;
        }
        if is_collapsed {
            continue;
        }
        for row in &group.rows {
            let line = Rect::new(content_x, y, content_w, LIST_ROW_H);
            if line.bottom() > body.y && line.y < body.bottom() {
                let row_hover = matches!(
                    hover,
                    Hover::Preview(PreviewHover::Base(Target::NoteLink(r))) if r == row.record_index
                );
                if row_hover {
                    frame.rect_clipped(line, p.hover_fill(), RADIUS_ROW, body);
                }
                let (cx, cy) = (line.x + 10.0, line.y + line.h / 2.0);
                frame.rect_clipped(Rect::new(cx - 2.0, cy - 2.0, 4.0, 4.0), p.accent, 2.0, body);

                let title_w = frame
                    .measure(FontKind::Ui, app.fonts.ui, &row.name)
                    .min(content_w * 0.55);
                let title_rect = Rect::new(line.x + 22.0, line.y, title_w + 8.0, line.h);
                let title_txt = ellipsize(frame, &row.name, app.fonts.ui, title_w);
                ui_text(
                    frame,
                    app,
                    title_rect.x,
                    title_rect,
                    &title_txt,
                    p.text,
                    body,
                );
                app.preview
                    .base
                    .layout
                    .hits
                    .push((title_rect, Target::NoteLink(row.record_index)));

                let mut mx = title_rect.right() + 14.0;
                for (col_idx, (col, cell)) in eval.columns.iter().zip(&row.cells).enumerate() {
                    if matches!(
                        col.prop,
                        PropRef::File(plinth_preview::base::FileProp::Name)
                    ) {
                        continue;
                    }
                    if matches!(cell.value, CellValue::Null) && col.prop.note_key().is_none() {
                        continue;
                    }
                    if mx + 48.0 > line.right() {
                        break;
                    }
                    let editing_this = app.preview.base.cell_edit.as_ref().is_some_and(|e| {
                        e.record_index == row.record_index && e.col_index == col_idx
                    });
                    let is_checkbox = app.preview.base.prop_kind(&col.prop) == Some(Kind::Checkbox);
                    let natural_w = if is_checkbox || matches!(cell.value, CellValue::Bool(_)) {
                        28.0
                    } else {
                        match &cell.value {
                            CellValue::Date(_) | CellValue::Number(_) => {
                                (frame.measure(FontKind::Mono, app.fonts.ui_small, &cell.text)
                                    + 22.0)
                                    .clamp(44.0, 200.0)
                            }
                            CellValue::List(items) if !items.is_empty() => (items
                                .iter()
                                .map(|s| frame.measure(FontKind::Ui, app.fonts.ui_small, s) + 16.0)
                                .sum::<f32>()
                                + 12.0)
                                .clamp(48.0, 220.0),
                            _ => (frame.measure(FontKind::Ui, app.fonts.ui_small, &cell.text)
                                + 22.0)
                                .clamp(44.0, 200.0),
                        }
                    };
                    let cell_w = if editing_this {
                        natural_w.max(124.0)
                    } else {
                        natural_w
                    }
                    .min((line.right() - mx).max(0.0));
                    let crect = Rect::new(mx, line.y + 4.0, cell_w, line.h - 8.0);
                    draw_cell_content(
                        app,
                        frame,
                        crect,
                        body,
                        CellSpec {
                            col,
                            value: &cell.value,
                            text: &cell.text,
                            record_index: row.record_index,
                            col_index: col_idx,
                        },
                        &mut layout,
                    );
                    mx = crect.right() + 8.0;
                }
                frame.rect_clipped(
                    Rect::new(line.x, line.bottom() - 1.0, line.w, 1.0),
                    p.separator,
                    0.0,
                    body,
                );
            }
            y += LIST_ROW_H;
        }
    }
    app.preview.base.layout = layout;

    draw_vertical_scrollbar(app, frame, body, sy, max_y as f32);
}

pub(super) struct GroupHeader<'a> {
    pub(super) index: usize,
    pub(super) label: &'a str,
    pub(super) count: usize,
    pub(super) collapsed: bool,
}

pub(super) fn draw_group_header(
    app: &App,
    frame: &mut Frame<'_>,
    row: Rect,
    clip: Rect,
    group: GroupHeader<'_>,
    hits: &mut Vec<(Rect, Target)>,
) {
    let GroupHeader {
        index: group_idx,
        label,
        count,
        collapsed,
    } = group;
    let p = &app.palette;
    let hovered = matches!(
        app.pointer.hover,
        Hover::Preview(PreviewHover::Base(Target::GroupToggle(idx))) if idx == group_idx
    );
    if hovered {
        frame.rect_clipped(row, p.hover_fill(), RADIUS_ROW, clip);
    }
    let (cx, cy) = (row.x + 12.0, row.y + row.h / 2.0);
    let chevron = if collapsed {
        [
            Stroke::Line(cx - 2.0, cy - 4.0, cx + 2.5, cy),
            Stroke::Line(cx + 2.5, cy, cx - 2.0, cy + 4.0),
        ]
    } else {
        [
            Stroke::Line(cx - 4.0, cy - 2.0, cx, cy + 2.5),
            Stroke::Line(cx, cy + 2.5, cx + 4.0, cy - 2.0),
        ]
    };
    frame.stroke(&chevron, 1.3, p.text_muted, clip);

    let title: Cow<'_, str> = if label.is_empty() {
        Cow::Borrowed(t!("base-group-empty"))
    } else {
        Cow::Borrowed(label)
    };
    let title_color = if label.is_empty() { p.text_dim } else { p.text };
    let end_x = ui_text(frame, app, row.x + 24.0, row, &title, title_color, clip);
    let count_str = count.to_string();
    ui_text_small(frame, app, end_x + 8.0, row, &count_str, p.text_dim, clip);
    hits.push((row, Target::GroupToggle(group_idx)));
}

pub(super) struct CellSpec<'a> {
    pub col: &'a EvaluatedColumn,
    pub value: &'a CellValue,
    pub text: &'a str,
    pub record_index: usize,
    pub col_index: usize,
}

pub(super) fn draw_cell_content(
    app: &App,
    frame: &mut Frame<'_>,
    cell: Rect,
    clip: Rect,
    spec: CellSpec<'_>,
    layout: &mut crate::app::preview::base::BaseLayout,
) {
    let CellSpec {
        col,
        value,
        text,
        record_index,
        col_index,
    } = spec;
    let p = &app.palette;
    let is_note = col.prop.note_key().is_some();
    let kind = app.preview.base.prop_kind(&col.prop);
    let is_checkbox = kind == Some(Kind::Checkbox) || matches!(value, CellValue::Bool(_));
    let cell_clip = cell.intersect(clip);
    if cell_clip.w <= 0.0 || cell_clip.h <= 0.0 {
        return;
    }

    if is_note {
        layout.cell_rects.push((record_index, col_index, cell));
    }

    if matches!(
        col.prop,
        PropRef::File(plinth_preview::base::FileProp::Name)
    ) {
        let hovered = matches!(
            app.pointer.hover,
            Hover::Preview(PreviewHover::Base(Target::NoteLink(r))) if r == record_index
        );
        let color = if hovered { p.accent } else { p.text };
        let fitted = ellipsize(frame, text, app.fonts.ui, (cell.w - 20.0).max(0.0));
        ui_text(frame, app, cell.x + 10.0, cell, &fitted, color, cell_clip);
        layout.hits.push((cell, Target::NoteLink(record_index)));
        return;
    }

    if is_note && is_checkbox {
        let checked = matches!(value, CellValue::Bool(true));
        draw_checkbox(frame, p, cell, checked, cell_clip);
        layout
            .hits
            .push((cell, Target::CellCheckbox(record_index, col_index)));
        return;
    }

    if is_note {
        layout
            .hits
            .push((cell, Target::CellEdit(record_index, col_index)));
    }

    let hovered = is_note
        && matches!(
            app.pointer.hover,
            Hover::Preview(PreviewHover::Base(Target::CellEdit(r, c))) if r == record_index && c == col_index
        );
    if hovered {
        frame.rect_clipped(cell.inset(1.0, 1.0), p.hover_fill(), 4.0, cell_clip);
    }

    match value {
        CellValue::Null => {}
        CellValue::Number(_) => {
            let size = app.fonts.ui_small;
            let room = (cell.w - 20.0).max(0.0);
            let fitted = ellipsize(frame, text, size, room);
            let w = frame.measure(FontKind::Mono, size, &fitted);
            let baseline = ui_baseline(app, cell, size);
            let color = if is_note { p.text } else { p.text_muted };
            frame.text(
                FontKind::Mono,
                size,
                (cell.right() - 10.0 - w).max(cell.x + 10.0),
                baseline,
                &fitted,
                color,
                cell_clip,
            );
        }
        CellValue::List(items) if !items.is_empty() => {
            draw_pills(app, frame, cell, cell_clip, items);
        }
        CellValue::Link(target) => {
            let room = (cell.w - 20.0).max(0.0);
            let fitted = ellipsize(frame, target, app.fonts.ui_small, room);
            ui_text_small(
                frame,
                app,
                cell.x + 10.0,
                cell,
                &fitted,
                p.accent,
                cell_clip,
            );
        }
        CellValue::Date(d) => {
            let size = app.fonts.ui_small;
            let room = (cell.w - 20.0).max(0.0);
            let fitted = ellipsize(frame, d, size, room);
            let baseline = ui_baseline(app, cell, size);
            let color = if is_note { p.text } else { p.text_muted };
            frame.text(
                FontKind::Mono,
                size,
                cell.x + 10.0,
                baseline,
                &fitted,
                color,
                cell_clip,
            );
        }
        _ => {
            let room = (cell.w - 20.0).max(0.0);
            let fitted = ellipsize(frame, text, app.fonts.ui_small, room);
            let color = if is_note { p.text } else { p.text_muted };
            ui_text_small(frame, app, cell.x + 10.0, cell, &fitted, color, cell_clip);
        }
    }
}

pub(super) fn draw_checkbox(
    frame: &mut Frame<'_>,
    p: &Palette,
    cell: Rect,
    checked: bool,
    clip: Rect,
) {
    let box_sz = 14.0;
    let bx = cell.x + (cell.w - box_sz) / 2.0;
    let by = cell.y + (cell.h - box_sz) / 2.0;
    let rect = Rect::new(bx.round(), by.round(), box_sz, box_sz);
    if checked {
        frame.rect_clipped(rect, p.accent_fill, 3.5, clip);
        let cx = rect.x;
        let cy = rect.y;
        frame.stroke(
            &[
                Stroke::Line(cx + 3.2, cy + 7.2, cx + 6.0, cy + 10.2),
                Stroke::Line(cx + 6.0, cy + 10.2, cx + 11.0, cy + 4.2),
            ],
            1.6,
            p.text_on_accent,
            clip,
        );
    } else {
        frame.stroke(
            &rounded_outline(rect.x + 0.5, rect.y + 0.5, rect.w - 1.0, rect.h - 1.0, 3.5),
            1.2,
            p.text_dim,
            clip,
        );
    }
}

fn draw_pills(app: &App, frame: &mut Frame<'_>, cell: Rect, clip: Rect, items: &[String]) {
    let p = &app.palette;
    let size = app.fonts.ui_small;
    let pill_h = 20.0_f32.min((cell.h - 6.0).max(16.0));
    let py = cell.y + (cell.h - pill_h) / 2.0;
    let mut x = cell.x + 6.0;
    let max_x = cell.right() - 6.0;
    for item in items {
        let avail = max_x - x;
        if avail < 24.0 {
            break;
        }
        let text = ellipsize(frame, item, size, (avail - 12.0).max(0.0));
        let tw = frame.measure(FontKind::Ui, size, &text);
        let pw = (tw + 12.0).min(avail);
        let pill = Rect::new(x, py, pw, pill_h);
        frame.rect_clipped(
            pill,
            p.accent.alpha(if p.dark { 0.20 } else { 0.11 }),
            4.0,
            clip,
        );
        ui_text_small(frame, app, pill.x + 6.0, pill, &text, p.accent, clip);
        x = pill.right() + 4.0;
    }
}

fn draw_active_cell_edit(
    app: &App,
    frame: &mut Frame<'_>,
    body: Rect,
    edit: &mut crate::app::preview::base::CellEdit,
) -> Option<Rect> {
    let live_rect = app
        .preview
        .base
        .layout
        .cell_rects
        .iter()
        .find(|&&(r, c, _)| r == edit.record_index && c == edit.col_index)
        .map(|&(_, _, rect)| rect)?;
    edit.anchor = live_rect;
    let p = &app.palette;
    let focused = app.focus == Focus::BaseCell;
    let x = live_rect.x - 1.0;
    let max_w = (body.right() - 6.0 - x).max(48.0);
    let box_rect = Rect::new(
        x,
        live_rect.y + 1.0,
        (live_rect.w.max(120.0) + 2.0).min(max_w),
        (live_rect.h - 2.0).max(24.0),
    );
    let clip = box_rect.inset(-2.0, -2.0).intersect(body);
    frame.rect_clipped(box_rect.inset(-2.0, -1.0), p.editor_bg, 6.0, body);
    frame.rect_clipped(box_rect, p.editor_bg, 5.0, clip);
    frame.stroke(
        &rounded_outline(
            box_rect.x + 0.5,
            box_rect.y + 0.5,
            box_rect.w - 1.0,
            box_rect.h - 1.0,
            5.0,
        ),
        1.4,
        p.accent,
        clip,
    );
    let inner = box_rect.inset(7.0, 2.0);
    let caret = draw_bar_field(app, frame, inner, &mut edit.field, "", focused);

    edit.choice_hits.clear();
    edit.popover_rect = Rect::default();
    if !edit.options.is_empty() {
        let row_h = 26.0;
        let shown = edit.options.len().min(6);
        let pop_h = shown as f32 * row_h + 8.0;
        let pop_w = box_rect.w.clamp(160.0, 260.0);
        let y = if box_rect.bottom() + 4.0 + pop_h <= body.bottom() {
            box_rect.bottom() + 4.0
        } else {
            (box_rect.y - 4.0 - pop_h).max(body.y)
        };
        let x = box_rect.x.min((body.right() - pop_w - 6.0).max(body.x));
        let pop = Rect::new(x, y, pop_w, pop_h);
        draw_floating_bar(frame, p, pop, body);
        let mut ry = pop.y + 4.0;
        for (i, opt) in edit.options.iter().take(shown).enumerate() {
            let r = Rect::new(pop.x + 4.0, ry, pop.w - 8.0, row_h);
            let hovered = matches!(
                app.pointer.hover,
                Hover::Preview(PreviewHover::Base(Target::ChoiceOption(idx))) if idx == i
            );
            if hovered {
                frame.rect_clipped(r, p.hover_fill(), RADIUS_ROW, pop);
            }
            let text = ellipsize(frame, opt, app.fonts.ui_small, r.w - 16.0);
            ui_text_small(frame, app, r.x + 8.0, r, &text, p.text, pop);
            edit.choice_hits.push((r, i));
            ry += row_h;
        }
        edit.popover_rect = pop;
    }

    caret
}

pub(super) fn draw_vertical_scrollbar(
    app: &mut App,
    frame: &mut Frame<'_>,
    track: Rect,
    scroll_y: f32,
    max_y: f32,
) {
    if max_y <= 0.0 || track.h <= 0.0 {
        return;
    }
    let owner = app.preview.base.doc.map_or(0, |d| d.0);
    let area = crate::view::ScrollArea::Base;
    let vis = crate::layout::drawn_scroll(scroll_y);
    let content = track.h + max_y;
    let thumb = crate::layout::scrollbar_thumb(track, vis, content);
    let look = app.scrollbar_look(area, owner, scroll_y, thumb.map(|_| track));
    if let Some(thumb) = thumb {
        crate::view::draw_thumb(frame, &app.palette, thumb, look);
    }
}
