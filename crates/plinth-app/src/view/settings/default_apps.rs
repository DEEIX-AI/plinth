//! 「通用」设置页「默认应用」分组卡片与 `(i)` 详情浮层的绘制。

use plinth_render::{FillRule, FontKind, Frame, Path, Rect};

use super::*;
use crate::app::settings::default_apps::CategorySummary;
use crate::layout::{SettingsLayout, scrollbar_thumb};
use plinth_i18n::t;

/// 在设置正文中绘制「默认应用」分组卡片。
pub(super) fn draw_card(app: &App, frame: &mut Frame<'_>, layout: &SettingsLayout) {
    let da = &layout.default_apps;
    let clip = layout.body;
    if da.card.w <= 0.0
        || da.card.h <= 0.0
        || da.card.bottom() < clip.y
        || da.card.y > clip.bottom()
    {
        return;
    }

    let p = &app.palette;
    let state = &app.settings.default_apps;
    let occluder = da.popover.as_ref().map(|pop| pop.card);

    widgets::card_surface(frame, p, da.card, clip);
    let divider = widgets::row_divider(p);
    for &sep in &da.separators {
        frame.rect_clipped(sep, divider, 0.0, clip);
    }

    for row in &da.rows {
        if row.row.bottom() < clip.y || row.row.y > clip.bottom() {
            continue;
        }
        let label = row.category.label();
        let max_title_w = row
            .info_btn
            .map_or(row.status.x - (row.row.x + SETTINGS_INSET) - 8.0, |b| {
                b.x - (row.row.x + SETTINGS_INSET) - 4.0
            })
            .max(0.0);
        let title = widgets::truncate_medium_end(frame, label, app.fonts.ui, max_title_w);
        widgets::ui_text_medium(
            frame,
            app,
            row.row.x + SETTINGS_INSET,
            row.row,
            &title,
            widgets::title_color(p),
            clip,
        );

        if let Some(info_btn) = row.info_btn {
            let active = da
                .popover
                .as_ref()
                .is_some_and(|pop| pop.category == row.category);
            let hovered = widgets::hovered_rect(app, info_btn, clip, occluder);
            if active || hovered {
                let tint = if active {
                    p.accent.alpha(0.14)
                } else {
                    p.hover_fill()
                };
                frame.rect_clipped(info_btn, tint, info_btn.h / 2.0, clip);
            }
            let icon_color = if active || hovered {
                p.accent
            } else {
                p.text_muted
            };
            icons::info(frame, center(info_btn), icon_color, clip);
        }

        let summary = state.category_summary(row.category);
        if summary == CategorySummary::AllPlinth {
            let text = "Plinth";
            let text_w = frame.measure(FontKind::Ui, app.fonts.ui, text);
            let tx = (row.status.right() - text_w).max(row.status.x);
            ui_text(frame, app, tx, row.status, text, p.text_muted, clip);
            let check_x = tx - 10.0;
            if check_x >= row.status.x + 4.0 {
                icons::check(
                    frame,
                    (check_x, center(row.status).1),
                    9.0,
                    p.git_added,
                    clip,
                );
            }
        } else {
            let text = state.summary_text(row.category);
            let shown = ellipsize(frame, &text, app.fonts.ui, row.status.w);
            let text_w = frame.measure(FontKind::Ui, app.fonts.ui, &shown);
            let tx = (row.status.right() - text_w).max(row.status.x);
            ui_text(frame, app, tx, row.status, &shown, p.text_muted, clip);
        }

        if let Some(btn) = row.action_btn {
            draw_button_with_occluder(
                app,
                frame,
                btn,
                t!("settings-default-app-use-plinth"),
                app.fonts.ui,
                state.available,
                clip,
                occluder,
            );
        }
    }

    if da.footer_row.bottom() >= clip.y && da.footer_row.y <= clip.bottom() {
        if !state.available {
            let hint_room =
                (da.apply_all_btn.x - (da.footer_row.x + SETTINGS_INSET) - 12.0).max(0.0);
            let hint = ellipsize(
                frame,
                t!("settings-default-markdown-app-missing"),
                app.fonts.ui_small,
                hint_room,
            );
            ui_text_small(
                frame,
                app,
                da.footer_row.x + SETTINGS_INSET,
                da.footer_row,
                &hint,
                widgets::desc_color(p),
                clip,
            );
        }
        draw_button_with_occluder(
            app,
            frame,
            da.apply_all_btn,
            t!("settings-default-app-use-all"),
            app.fonts.ui,
            state.available && state.any_not_plinth(),
            clip,
            occluder,
        );
    }
}

/// 在设置正文之上绘制分类 `(i)` 详情浮层（仅受 `layout.card` 裁剪，可跨越正文边界）。
pub(super) fn draw_popover(app: &App, frame: &mut Frame<'_>, layout: &SettingsLayout) {
    let Some(pop) = &layout.default_apps.popover else {
        return;
    };
    let p = &app.palette;
    let state = &app.settings.default_apps;
    let clip = layout.card;

    super::super::draw_card_frame(frame, p, pop.card, 12.0);
    frame.rounded(pop.card, p.popup_bg, 12.0);

    // 指向触发 `(i)` 按钮的气泡尖角。
    if pop.card.y >= pop.anchor.bottom() || pop.card.bottom() <= pop.anchor.y {
        let ax = center(pop.anchor)
            .0
            .max(pop.card.x + 18.0)
            .min(pop.card.right() - 18.0);
        let (ay, dir) = if pop.card.y >= pop.anchor.bottom() {
            (pop.card.y, -1.0)
        } else {
            (pop.card.bottom(), 1.0)
        };
        let mut tip = Path::new();
        tip.move_to(ax - 7.0, ay - dir)
            .line_to(ax, ay + dir * 6.5)
            .line_to(ax + 7.0, ay - dir)
            .close();
        frame.fill_path(&tip, FillRule::NonZero, p.popup_bg, clip);
        for side in [-1.0, 1.0] {
            frame.line(
                (ax + side * 6.5, ay + dir * 0.5),
                (ax, ay + dir * 7.0),
                1.0,
                p.popup_border,
                clip,
            );
        }
    }

    let items = state.category_items(pop.category);
    let btn_label = t!("settings-default-app-use-plinth");
    frame.within(pop.list, |frame| {
        for pop_row in &pop.rows {
            if pop_row.row.bottom() < pop.list.y || pop_row.row.y > pop.list.bottom() {
                continue;
            }
            let Some(item) = items.get(pop_row.ext_index) else {
                continue;
            };
            let cy = center(pop_row.row).1;
            if item.is_plinth {
                icons::check(
                    frame,
                    (pop_row.row.x + 12.0, cy),
                    9.0,
                    p.git_added,
                    pop.list,
                );
            }
            let ext_text = format!(".{}", item.ext);
            let ext_x = pop_row.row.x + 26.0;
            let ext_end = ui_text(frame, app, ext_x, pop_row.row, &ext_text, p.text, pop.list);

            if item.is_plinth {
                let text = "Plinth";
                let w = frame.measure(FontKind::Ui, app.fonts.ui_small, text);
                ui_text_small(
                    frame,
                    app,
                    (pop_row.row.right() - 6.0 - w).max(ext_end + 8.0),
                    pop_row.row,
                    text,
                    p.text_muted,
                    pop.list,
                );
            } else if let Some(btn) = pop_row.action_btn {
                let name = item
                    .app_name
                    .as_deref()
                    .unwrap_or_else(|| t!("settings-default-app-none"));
                let name_right = btn.x - 8.0;
                let name_room = (name_right - (ext_end + 8.0)).max(0.0);
                if name_room > 16.0 {
                    let shown = ellipsize(frame, name, app.fonts.ui_small, name_room);
                    let w = frame.measure(FontKind::Ui, app.fonts.ui_small, &shown);
                    ui_text_small(
                        frame,
                        app,
                        (name_right - w).max(ext_end + 8.0),
                        pop_row.row,
                        &shown,
                        p.text_muted,
                        pop.list,
                    );
                }
                widgets::button_sized(
                    app,
                    frame,
                    btn,
                    btn_label,
                    app.fonts.ui_small,
                    ButtonRole::Normal,
                    state.available,
                    pop.list,
                );
            }
        }
    });

    if pop.max_scroll > 0.0 {
        let track = Rect::new(pop.card.right() - 6.0, pop.list.y, 4.0, pop.list.h);
        if let Some(thumb) = scrollbar_thumb(track, pop.scroll, pop.max_scroll + track.h) {
            frame.rounded(thumb, p.scrollbar.alpha(0.75), 2.0);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_button_with_occluder(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    label: &str,
    font_size: f32,
    enabled: bool,
    clip: Rect,
    occluder: Option<Rect>,
) {
    let clipped = rect.intersect(clip);
    if clipped.w <= 0.0 || clipped.h <= 0.0 {
        return;
    }
    let hovered = enabled && widgets::hovered_rect(app, rect, clip, occluder);
    let p = &app.palette;
    let bg = if enabled {
        widgets::pill_bg(p, hovered)
    } else {
        widgets::pill_bg(p, false).alpha(0.6)
    };
    frame.rect_clipped(rect, bg, RADIUS_ROW, clip);
    let fg = if enabled { p.text } else { p.text_dim };
    let shown = ellipsize(frame, label, font_size, (rect.w - 12.0).max(0.0));
    let text_w = frame.measure(FontKind::Ui, font_size, &shown);
    let tx = rect.x + (rect.w - text_w) / 2.0;
    let baseline = ui_baseline(app, rect, font_size);
    frame.text(FontKind::Ui, font_size, tx, baseline, &shown, fg, clip);
}
