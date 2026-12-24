//! Floating Filter and Properties configuration popovers for `.base` views.

use plinth_i18n::t;
use plinth_render::Stroke;

use super::super::draw_floating_bar;
use super::{TOOLBAR_H, draw_checkbox};
use crate::app::preview::base::{BasePopover, Target, filter_op_label};
use crate::app::{App, Focus, Hover};
use crate::theme::RADIUS_ROW;
use crate::view::fields::draw_bar_field;
use crate::view::{
    FieldBoxState, FontKind, Frame, Rect, center, ellipsize, field_box, ui_text_small,
};

pub(super) fn draw_active_popover(app: &mut App, frame: &mut Frame<'_>, area: Rect) {
    let pop_state = std::mem::take(&mut app.preview.base.popover);
    match pop_state {
        BasePopover::None => {}
        BasePopover::Filter(mut state) => {
            draw_filter_popover(app, frame, area, &mut state);
            app.preview.base.popover = BasePopover::Filter(state);
        }
        BasePopover::Properties(state) => {
            draw_properties_popover(app, frame, area, &state);
            app.preview.base.popover = BasePopover::Properties(state);
        }
    }
}

fn draw_filter_popover(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    state: &mut crate::app::preview::base::FilterPopoverState,
) {
    let p = &app.palette.clone();
    let size = app.fonts.ui_small;
    let anchor = app.preview.base.layout.filter_btn_rect;
    let pop_w = (area.w - 24.0).clamp(260.0, 448.0);
    let row_h = 34.0;
    let header_h = 34.0;
    let footer_h = 34.0;
    let max_body_h = (area.h - 140.0).max(row_h);
    let rows_h = if state.rows.is_empty() {
        32.0
    } else {
        (state.rows.len() as f32 * row_h).min(max_body_h)
    };
    let pop_h = header_h + rows_h + footer_h + 12.0;

    let right_x = if anchor.w > 0.0 {
        anchor.right()
    } else {
        area.right() - 14.0
    };
    let top_y = if anchor.h > 0.0 {
        anchor.bottom() + 6.0
    } else {
        area.y + TOOLBAR_H + 6.0
    };
    let pop_x = (right_x - pop_w)
        .max(area.x + 8.0)
        .min((area.right() - pop_w - 8.0).max(area.x + 8.0));
    let pop_y = top_y.min((area.bottom() - pop_h - 8.0).max(area.y + 8.0));
    let pop = Rect::new(pop_x, pop_y, pop_w, pop_h);

    draw_floating_bar(frame, p, pop, area);
    app.preview.base.layout.popover_rect = pop;

    let hover = app.pointer.hover;
    let pad = 12.0;

    // Header: Match [All/Any] ... [Clear]
    let header = Rect::new(pop.x + pad, pop.y + 6.0, pop.w - pad * 2.0, header_h);
    let match_lbl = t!("base-filter-match");
    let mw = frame.measure(FontKind::Ui, size, match_lbl);
    ui_text_small(frame, app, header.x, header, match_lbl, p.text_muted, pop);

    let comb_lbl = match state.combinator {
        plinth_preview::base::FilterCombinator::All => t!("base-filter-all"),
        plinth_preview::base::FilterCombinator::Any => t!("base-filter-any"),
    };
    let comb_w = frame.measure(FontKind::Ui, size, comb_lbl) + 16.0;
    let comb_rect = Rect::new(
        header.x + mw + 8.0,
        header.y + (header.h - 24.0) / 2.0,
        comb_w,
        24.0,
    );
    let comb_hover = matches!(hover, Hover::Base(Target::FilterCombinator));
    let comb_colors = p
        .popup_ui
        .controls
        .secondary
        .resolve(true, comb_hover, false);
    frame.rect_clipped(comb_rect, comb_colors.background, RADIUS_ROW, pop);
    ui_text_small(
        frame,
        app,
        comb_rect.x + 8.0,
        comb_rect,
        comb_lbl,
        comb_colors.foreground,
        pop,
    );
    app.preview
        .base
        .layout
        .popover_hits
        .push((comb_rect, Target::FilterCombinator));

    if !state.rows.is_empty() {
        let clear_lbl = t!("base-filter-clear");
        let cw = frame.measure(FontKind::Ui, size, clear_lbl) + 12.0;
        let clear_rect = Rect::new(header.right() - cw, comb_rect.y, cw, 24.0);
        if matches!(hover, Hover::Base(Target::FilterClearAll)) {
            frame.rect_clipped(clear_rect, p.hover_fill(), RADIUS_ROW, pop);
        }
        ui_text_small(
            frame,
            app,
            clear_rect.x + 6.0,
            clear_rect,
            clear_lbl,
            p.text_muted,
            pop,
        );
        app.preview
            .base
            .layout
            .popover_hits
            .push((clear_rect, Target::FilterClearAll));
    }

    frame.rect_clipped(
        Rect::new(pop.x + 8.0, header.bottom(), pop.w - 16.0, 1.0),
        p.separator,
        0.0,
        pop,
    );

    // Filter rule rows.
    let mut ry = header.bottom() + 4.0;
    if state.rows.is_empty() {
        let empty_rect = Rect::new(pop.x + pad, ry, pop.w - pad * 2.0, 28.0);
        ui_text_small(
            frame,
            app,
            empty_rect.x,
            empty_rect,
            t!("base-filter-empty"),
            p.text_dim,
            pop,
        );
        ry += 32.0;
    } else {
        let max_rows = (max_body_h / row_h).floor().max(1.0) as usize;
        let placeholder = t!("base-filter-value-placeholder");
        for (idx, row) in state.rows.iter_mut().take(max_rows).enumerate() {
            let line = Rect::new(pop.x + pad, ry, pop.w - pad * 2.0, row_h);
            let rm_sz = 22.0;
            let rm_rect = Rect::new(
                line.right() - rm_sz,
                line.y + (line.h - rm_sz) / 2.0,
                rm_sz,
                rm_sz,
            );
            let field_h = 24.0;
            let fy = line.y + (line.h - field_h) / 2.0;

            if row.is_raw {
                let val_w = (rm_rect.x - 6.0 - line.x).max(60.0);
                let val_rect = Rect::new(line.x, fy, val_w, field_h);
                let focused = app.focus == Focus::BaseFilterValue && state.editing_row == Some(idx);
                field_box(
                    app,
                    frame,
                    val_rect,
                    p.editor_bg,
                    FieldBoxState::focused(focused),
                );
                let caret = draw_bar_field(
                    app,
                    frame,
                    val_rect.inset(6.0, 2.0),
                    &mut row.field,
                    placeholder,
                    focused,
                );
                if focused {
                    app.ime.cursor = caret;
                }
                app.preview
                    .base
                    .layout
                    .popover_hits
                    .push((val_rect, Target::FilterValue(idx)));
            } else {
                let avail_w = (rm_rect.x - 6.0 - line.x).max(160.0);
                let prop_w = (avail_w * 0.34).clamp(76.0, 128.0);
                let op_w = (avail_w * 0.28).clamp(64.0, 108.0);
                let prop_rect = Rect::new(line.x, fy, prop_w, field_h);
                let op_rect = Rect::new(prop_rect.right() + 6.0, fy, op_w, field_h);

                let prop_hover = matches!(hover, Hover::Base(Target::FilterProp(r)) if r == idx);
                let prop_colors = p
                    .popup_ui
                    .controls
                    .secondary
                    .resolve(true, prop_hover, false);
                frame.rect_clipped(prop_rect, prop_colors.background, RADIUS_ROW, pop);
                let prop_lbl = ellipsize(frame, &row.property, size, prop_rect.w - 14.0);
                ui_text_small(
                    frame,
                    app,
                    prop_rect.x + 7.0,
                    prop_rect,
                    &prop_lbl,
                    prop_colors.foreground,
                    pop,
                );
                app.preview
                    .base
                    .layout
                    .popover_hits
                    .push((prop_rect, Target::FilterProp(idx)));

                let op_hover = matches!(hover, Hover::Base(Target::FilterOp(r)) if r == idx);
                let op_colors = p.popup_ui.controls.secondary.resolve(true, op_hover, false);
                frame.rect_clipped(op_rect, op_colors.background, RADIUS_ROW, pop);
                let op_lbl = ellipsize(frame, filter_op_label(row.op), size, op_rect.w - 14.0);
                ui_text_small(
                    frame,
                    app,
                    op_rect.x + 7.0,
                    op_rect,
                    &op_lbl,
                    op_colors.foreground,
                    pop,
                );
                app.preview
                    .base
                    .layout
                    .popover_hits
                    .push((op_rect, Target::FilterOp(idx)));

                if row.op.needs_value() {
                    let vx = op_rect.right() + 6.0;
                    let vw = (rm_rect.x - 6.0 - vx).max(40.0);
                    let val_rect = Rect::new(vx, fy, vw, field_h);
                    let focused =
                        app.focus == Focus::BaseFilterValue && state.editing_row == Some(idx);
                    field_box(
                        app,
                        frame,
                        val_rect,
                        p.editor_bg,
                        FieldBoxState::focused(focused),
                    );
                    let caret = draw_bar_field(
                        app,
                        frame,
                        val_rect.inset(6.0, 2.0),
                        &mut row.field,
                        placeholder,
                        focused,
                    );
                    if focused {
                        app.ime.cursor = caret;
                    }
                    app.preview
                        .base
                        .layout
                        .popover_hits
                        .push((val_rect, Target::FilterValue(idx)));
                }
            }

            let rm_hover = matches!(hover, Hover::Base(Target::FilterRemove(r)) if r == idx);
            if rm_hover {
                frame.rect_clipped(rm_rect, p.hover_fill(), RADIUS_ROW, pop);
            }
            let (rx, rcy) = center(rm_rect);
            frame.stroke(
                &[
                    Stroke::Line(rx - 3.5, rcy - 3.5, rx + 3.5, rcy + 3.5),
                    Stroke::Line(rx - 3.5, rcy + 3.5, rx + 3.5, rcy - 3.5),
                ],
                1.2,
                if rm_hover { p.text } else { p.text_dim },
                pop,
            );
            app.preview
                .base
                .layout
                .popover_hits
                .push((rm_rect, Target::FilterRemove(idx)));

            ry += row_h;
        }
    }

    // Footer: + Add filter button
    let add_lbl = t!("base-filter-add");
    let add_w = frame.measure(FontKind::Ui, size, add_lbl) + 16.0;
    let add_rect = Rect::new(pop.x + pad, ry + 4.0, add_w, 26.0);
    let add_hover = matches!(hover, Hover::Base(Target::FilterAdd));
    let add_colors = p
        .popup_ui
        .controls
        .secondary
        .resolve(true, add_hover, false);
    frame.rect_clipped(add_rect, add_colors.background, RADIUS_ROW, pop);
    ui_text_small(
        frame,
        app,
        add_rect.x + 8.0,
        add_rect,
        add_lbl,
        add_colors.foreground,
        pop,
    );
    app.preview
        .base
        .layout
        .popover_hits
        .push((add_rect, Target::FilterAdd));
}

fn draw_properties_popover(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    state: &crate::app::preview::base::PropertiesPopoverState,
) {
    let p = &app.palette.clone();
    let size = app.fonts.ui_small;
    let anchor = app.preview.base.layout.props_btn_rect;
    let pop_w = (area.w - 24.0).clamp(210.0, 268.0);
    let row_h = 28.0;
    let header_h = 30.0;
    let max_rows = ((area.h - 110.0).max(row_h) / row_h).floor() as usize;
    let shown = state.items.len().min(max_rows.max(1));
    let pop_h = header_h + shown as f32 * row_h + 10.0;

    let right_x = if anchor.w > 0.0 {
        anchor.right()
    } else {
        area.right() - 14.0
    };
    let top_y = if anchor.h > 0.0 {
        anchor.bottom() + 6.0
    } else {
        area.y + TOOLBAR_H + 6.0
    };
    let pop_x = (right_x - pop_w)
        .max(area.x + 8.0)
        .min((area.right() - pop_w - 8.0).max(area.x + 8.0));
    let pop_y = top_y.min((area.bottom() - pop_h - 8.0).max(area.y + 8.0));
    let pop = Rect::new(pop_x, pop_y, pop_w, pop_h);

    draw_floating_bar(frame, p, pop, area);
    app.preview.base.layout.popover_rect = pop;

    let hover = app.pointer.hover;
    let hdr = Rect::new(pop.x + 12.0, pop.y + 4.0, pop.w - 24.0, header_h - 4.0);
    ui_text_small(
        frame,
        app,
        hdr.x,
        hdr,
        t!("base-properties"),
        p.text_dim,
        pop,
    );
    frame.rect_clipped(
        Rect::new(pop.x + 8.0, hdr.bottom(), pop.w - 16.0, 1.0),
        p.separator,
        0.0,
        pop,
    );

    let visible_count = state.items.iter().filter(|i| i.visible).count();
    let mut ry = hdr.bottom() + 4.0;
    for (idx, item) in state.items.iter().take(shown).enumerate() {
        let row = Rect::new(pop.x + 6.0, ry, pop.w - 12.0, row_h);
        let hovered = matches!(
            hover,
            Hover::Base(Target::PropertyToggle(i) | Target::PropertyMoveUp(i) | Target::PropertyMoveDown(i)) if i == idx
        );
        if hovered {
            frame.rect_clipped(row, p.hover_fill(), RADIUS_ROW, pop);
        }
        let chk = Rect::new(row.x + 6.0, row.y, 18.0, row.h);
        draw_checkbox(frame, p, chk, item.visible, pop);

        let arrows_w = if item.visible { 44.0 } else { 0.0 };
        let text_room = (row.w - 34.0 - arrows_w).max(20.0);
        let lbl = ellipsize(frame, &item.label, size, text_room);
        ui_text_small(
            frame,
            app,
            chk.right() + 6.0,
            row,
            &lbl,
            if item.visible { p.text } else { p.text_muted },
            pop,
        );
        app.preview
            .base
            .layout
            .popover_hits
            .push((row, Target::PropertyToggle(idx)));

        if item.visible {
            let can_up = idx > 0;
            let can_down = idx + 1 < visible_count;
            let up_rect = Rect::new(row.right() - 42.0, row.y + 3.0, 18.0, row.h - 6.0);
            let dn_rect = Rect::new(row.right() - 22.0, row.y + 3.0, 18.0, row.h - 6.0);
            if can_up {
                let uh = matches!(hover, Hover::Base(Target::PropertyMoveUp(i)) if i == idx);
                if uh {
                    frame.rect_clipped(up_rect, p.current_line, 4.0, pop);
                }
                let (cx, cy) = center(up_rect);
                frame.stroke(
                    &[
                        Stroke::Line(cx, cy + 3.0, cx, cy - 3.0),
                        Stroke::Line(cx - 2.6, cy - 0.4, cx, cy - 3.0),
                        Stroke::Line(cx + 2.6, cy - 0.4, cx, cy - 3.0),
                    ],
                    1.2,
                    if uh { p.text } else { p.text_dim },
                    pop,
                );
                app.preview
                    .base
                    .layout
                    .popover_hits
                    .push((up_rect, Target::PropertyMoveUp(idx)));
            }
            if can_down {
                let dh = matches!(hover, Hover::Base(Target::PropertyMoveDown(i)) if i == idx);
                if dh {
                    frame.rect_clipped(dn_rect, p.current_line, 4.0, pop);
                }
                let (cx, cy) = center(dn_rect);
                frame.stroke(
                    &[
                        Stroke::Line(cx, cy - 3.0, cx, cy + 3.0),
                        Stroke::Line(cx - 2.6, cy + 0.4, cx, cy + 3.0),
                        Stroke::Line(cx + 2.6, cy + 0.4, cx, cy + 3.0),
                    ],
                    1.2,
                    if dh { p.text } else { p.text_dim },
                    pop,
                );
                app.preview
                    .base
                    .layout
                    .popover_hits
                    .push((dn_rect, Target::PropertyMoveDown(idx)));
            }
        }
        ry += row_h;
    }
}
