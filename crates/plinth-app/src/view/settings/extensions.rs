//! Extensions settings page renderer: unified toolbar, badges, clean cards and `…` menus.

use super::{widgets, *};
use crate::layout::settings::extensions::{ExtActionButton, ExtButtonKind, compute};
use crate::layout::{SettingsPage, settings_thumb};
use crate::theme::SETTINGS_DESC_LINE;
use plinth_i18n::t;
use plinth_render::{Frame, Rect};

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, body: Rect) -> Option<Rect> {
    let layout = compute(app, body, &mut |font, size, text| {
        frame.measure(font, size, text)
    });
    let max_scroll = layout.max_scroll();
    let list_clip = layout.scroll_body;
    let p = &app.palette;

    // Scrollable list area (clipped beneath the sticky toolbar & category filter strip).
    for group in &layout.groups {
        widgets::card_surface(frame, p, *group, list_clip);
    }

    if app.settings.keyboard
        && app.focus == Focus::Settings
        && let Some(rect) = layout.setting_rect(app.settings.selected)
    {
        frame.rect_clipped(
            rect.inset(-4.0, -3.0),
            p.selected_inactive,
            RADIUS_ROW,
            list_clip,
        );
    }

    for heading in &layout.headings {
        widgets::label_bold(
            frame,
            app,
            app.fonts.ui_small,
            (heading.rect.x, heading.rect),
            &heading.label,
            p.text_muted,
            list_clip.intersect(heading.rect),
        );
    }

    for (rect, text) in &layout.captions {
        ui_text_small(
            frame,
            app,
            rect.x,
            *rect,
            text,
            p.text_dim,
            list_clip.intersect(*rect),
        );
    }

    for row in &layout.items {
        let rect = row.rect;
        if rect.bottom() < list_clip.y || rect.y > list_clip.bottom() {
            continue;
        }
        if row.divider {
            frame.rect_clipped(
                Rect::new(rect.x + 1., rect.y, rect.w - 2., 1.),
                widgets::row_divider(&app.palette),
                0.,
                list_clip,
            );
        }

        let title = row.title_rect;
        let title_clip = list_clip.intersect(title);
        let text = crate::layout::fit_text(&row.title, title.w, false, |s| {
            frame.measure_faux(FontKind::Ui, widgets::BOLD, app.fonts.ui, s)
        });
        let mut cursor_x = widgets::label_bold(
            frame,
            app,
            app.fonts.ui,
            (title.x, title),
            &text,
            widgets::title_color(p),
            title_clip,
        );

        if !row.meta.is_empty() && title.right() > cursor_x + 8. {
            cursor_x += 7.;
            let meta = ellipsize(
                frame,
                &row.meta,
                app.fonts.ui_small,
                title.right() - cursor_x,
            );
            cursor_x = ui_text_small(frame, app, cursor_x, title, &meta, p.text_dim, title_clip);
        }

        // Compact type / active badges inline after version.
        for &(label, accent) in &row.badges {
            let bw = (frame.measure(FontKind::Ui, app.fonts.ui_small, label) + 12.).ceil();
            let bx = cursor_x + 6.;
            if bx + bw > title.right() {
                break;
            }
            let badge_rect = Rect::new(bx, title.y + (title.h - 18.) * 0.5, bw, 18.);
            let tone = if accent {
                widgets::BadgeTone::Accent
            } else {
                widgets::BadgeTone::Neutral
            };
            widgets::badge(app, frame, badge_rect, label, tone, title_clip);
            cursor_x = badge_rect.right();
        }

        if let Some((track, on)) = row.toggle {
            widgets::switch(app, frame, track, None, on, true, list_clip);
        }

        for (i, line) in row.lines.iter().enumerate() {
            let r = Rect::new(
                title.x,
                title.bottom() + i as f32 * SETTINGS_DESC_LINE,
                title.w,
                SETTINGS_DESC_LINE,
            );
            ui_text_small(
                frame,
                app,
                title.x,
                r,
                line,
                if row.error { p.error } else { p.text_muted },
                list_clip.intersect(r),
            );
        }

        if let Some(footer) = &row.footer {
            let fy = title.bottom() + row.lines.len() as f32 * SETTINGS_DESC_LINE + 2.;
            let fr = Rect::new(title.x, fy, title.w, SETTINGS_DESC_LINE);
            let ftext = ellipsize(frame, footer, app.fonts.ui_small, fr.w);
            ui_text_small(
                frame,
                app,
                fr.x,
                fr,
                &ftext,
                p.text_dim,
                list_clip.intersect(fr),
            );
        }
    }

    draw_actions(app, frame, &layout.buttons, false, list_clip);

    let thumb = settings_thumb(list_clip, app.settings.scroll, max_scroll);
    let look = app.scrollbar_look(
        ScrollArea::Settings,
        SettingsPage::Extensions as u64,
        app.settings.scroll,
        thumb.map(|_| list_clip),
    );
    if let Some(thumb) = thumb {
        frame.rounded(
            thumb,
            look.color(app.palette.scrollbar, app.palette.scrollbar_active),
            2.,
        );
    }

    // Subtle hairline separating the sticky toolbar from scrolled list content.
    if app.settings.scroll > 0.5 && list_clip.y > body.y + 4.0 {
        frame.rect_clipped(
            Rect::new(
                body.x + SETTINGS_PAD,
                list_clip.y,
                (body.w - SETTINGS_PAD * 2.).max(0.),
                1.,
            ),
            widgets::row_divider(&app.palette),
            0.,
            body,
        );
    }

    // Sticky toolbar & category filter strip (clipped to full body).
    for filters in &layout.filters {
        widgets::segmented_pills(
            app,
            frame,
            filters.track,
            &filters.segments,
            &filters.labels,
            filters.active.unwrap_or(filters.segments.len()),
            layout.busy.then_some(body),
            None,
            body,
        );
    }

    draw_actions(app, frame, &layout.buttons, true, body);

    let caret = layout.search.and_then(|rect| {
        let mut field = std::mem::take(&mut app.settings.extension_query);
        let caret = widgets::search_field(
            app,
            frame,
            &mut field,
            widgets::SearchField {
                palette: &app.palette,
                rect,
                placeholder: t!("catalog-search"),
                focused: app.focus == Focus::ExtensionSearch,
                clear: layout.clear,
                trailing_limit: rect.right() - 8.,
            },
        );
        app.settings.extension_query = field;
        caret
    });

    app.hits.extensions_parts = layout.parts;
    caret
}

fn draw_actions(
    app: &App,
    frame: &mut Frame<'_>,
    buttons: &[ExtActionButton],
    pinned: bool,
    clip: Rect,
) {
    for btn in buttons {
        if btn.pinned != pinned {
            continue;
        }
        let rect = btn.rect;
        match btn.kind {
            ExtButtonKind::Gear => {
                let hovered = btn.enabled && widgets::hovered_rect(app, rect, clip, None);
                if hovered {
                    frame.rect_clipped(rect, widgets::pill_bg(&app.palette, true), 6., clip);
                }
                let color = if btn.enabled {
                    app.palette.text_muted
                } else {
                    app.palette.text_dim
                };
                icons::gear(
                    frame,
                    (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5),
                    color,
                    clip,
                );
            }
            ExtButtonKind::Ellipsis => {
                let hovered = btn.enabled && widgets::hovered_rect(app, rect, clip, None);
                if hovered {
                    frame.rect_clipped(rect, widgets::pill_bg(&app.palette, true), 6., clip);
                }
                let color = if btn.enabled {
                    if hovered {
                        app.palette.text
                    } else {
                        app.palette.text_muted
                    }
                } else {
                    app.palette.text_dim
                };
                icons::ui(
                    frame,
                    icons::UiIcon::Ellipsis,
                    (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5),
                    14.0,
                    color,
                    clip,
                );
            }
            ExtButtonKind::Primary => {
                widgets::button_sized(
                    app,
                    frame,
                    rect,
                    btn.label,
                    app.fonts.ui_small,
                    ButtonRole::Primary,
                    btn.enabled,
                    clip,
                );
            }
            ExtButtonKind::Normal => {
                widgets::button_sized(
                    app,
                    frame,
                    rect,
                    btn.label,
                    app.fonts.ui_small,
                    ButtonRole::Normal,
                    btn.enabled,
                    clip,
                );
            }
        }
    }
}
