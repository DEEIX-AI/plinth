//! Extensions settings page renderer: sticky search & tabs, lightweight category chips,
//! staggered 3-tier cards, subtle title hover on previewable catalog items, and `…` menus.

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
    let mut cpui_hits = plinth_cpui::HitMap::new();
    let p = &app.palette;

    // Scrollable list area (clipped beneath the sticky toolbar & category chips).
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

        let preview_hovered = row.preview
            && !layout.busy
            && app.overlays.form_dialog.is_none()
            && widgets::hovered_rect(app, rect, list_clip, None);
        let title_color = if preview_hovered {
            p.accent
        } else {
            widgets::title_color(p)
        };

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
            title_color,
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

        if let Some((track, on, part)) = row.toggle {
            cpui_hits.merge(widgets::switch(
                app,
                frame,
                track,
                widgets::SwitchState {
                    setting: None,
                    part: Some(part),
                    on,
                    enabled: true,
                },
                list_clip,
            ));
        }

        for (i, line) in row.lines.iter().enumerate() {
            let r = Rect::new(
                title.x,
                row.desc_y + i as f32 * SETTINGS_DESC_LINE,
                row.desc_w,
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

        if let (Some(footer), Some(fr)) = (&row.footer, row.footer_rect) {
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

    draw_actions(app, frame, &layout.buttons, list_clip, &mut cpui_hits);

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

    // Full-width subtle hairline separating the sticky toolbar from scrolled list content.
    if app.settings.scroll > 0.5 && list_clip.y > body.y + 4.0 {
        frame.rect_clipped(
            Rect::new(body.x, list_clip.y, body.w, 1.),
            widgets::row_divider(&app.palette),
            0.,
            body,
        );
    }

    // Sticky toolbar (search + grooved primary view tabs).
    for filters in &layout.filters {
        let label_refs: Vec<&str> = filters.labels.iter().map(String::as_str).collect();
        widgets::segmented_pills(
            app,
            frame,
            filters.track,
            widgets::SegmentedPills {
                segs: &filters.segments,
                labels: &label_refs,
                active: filters.active.unwrap_or(filters.segments.len()),
                occluder: layout.busy.then_some(body),
                slot_override: None,
            },
            body,
        );
    }

    // Sticky lightweight category filter chips (distinct from the grooved tabs above).
    let p = &app.palette;
    for chip in &layout.chips {
        let hovered = !layout.busy && widgets::hovered_rect(app, chip.rect, body, None);
        if chip.active {
            let bg = p.accent.alpha(if p.dark { 0.20 } else { 0.12 });
            frame.rect_clipped(chip.rect, bg, 6., body);
        } else if hovered {
            frame.rect_clipped(chip.rect, p.text.alpha(0.05), 6., body);
        }
        let color = if chip.active {
            p.accent
        } else if hovered {
            p.text
        } else {
            p.text_muted
        };
        let tw = frame.measure(FontKind::Ui, app.fonts.ui_small, chip.label);
        let tx = chip.rect.x + ((chip.rect.w - tw) * 0.5).max(0.);
        ui_text_small(frame, app, tx, chip.rect, chip.label, color, body);
    }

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

    app.hits.extensions_parts.clear();
    for &(rect, part) in layout.parts[layout.pinned_parts_len..].iter().rev() {
        let clipped = rect.intersect(layout.scroll_body);
        if clipped.w > 0.0 && clipped.h > 0.0 {
            app.hits.extensions_parts.push(clipped, part);
        }
    }
    app.hits.extensions_parts.merge(cpui_hits);
    for &(rect, part) in layout.parts[..layout.pinned_parts_len].iter().rev() {
        let clipped = rect.intersect(layout.body);
        if clipped.w > 0.0 && clipped.h > 0.0 {
            app.hits.extensions_parts.push(clipped, part);
        }
    }
    caret
}

fn draw_actions(
    app: &App,
    frame: &mut Frame<'_>,
    buttons: &[ExtActionButton],
    clip: Rect,
    hits: &mut plinth_cpui::HitMap<SettingsPart>,
) {
    for btn in buttons {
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
                hits.merge(widgets::button_sized(
                    app,
                    frame,
                    rect,
                    widgets::ButtonStyle {
                        label: btn.label,
                        font_size: app.fonts.ui_small,
                        role: ButtonRole::Primary,
                        enabled: btn.enabled,
                        action: Some(btn.part),
                    },
                    clip,
                ));
            }
            ExtButtonKind::Normal => {
                hits.merge(widgets::button_sized(
                    app,
                    frame,
                    rect,
                    widgets::ButtonStyle {
                        label: btn.label,
                        font_size: app.fonts.ui_small,
                        role: ButtonRole::Normal,
                        enabled: btn.enabled,
                        action: Some(btn.part),
                    },
                    clip,
                ));
            }
        }
    }
}
