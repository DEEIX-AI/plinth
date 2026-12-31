//! Extension browser with independent list and detail clips.
use super::{widgets, *};
use crate::layout::settings::extensions::{ExtActionButton, ExtButtonKind, compute};
use crate::layout::{SettingsPage, settings_thumb};

use plinth_i18n::t;
use plinth_render::{Frame, Rect};

pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    body: Rect,
    search: Option<Rect>,
) -> Option<Rect> {
    let layout = compute(app, body, search, &mut |font, size, text| {
        frame.measure(font, size, text)
    });
    let max_scroll = layout.max_scroll();
    let list_clip = layout.scroll_body;
    let mut cpui_hits = plinth_cpui::HitMap::new();
    let p = &app.palette;

    let detail = layout.detail.unwrap_or(list_clip);
    if layout.detail.is_some() {
        let divider = if detail.x > list_clip.x {
            Rect::new(detail.x, detail.y, 1., detail.h)
        } else {
            Rect::new(detail.x, detail.y, detail.w, 1.)
        };
        frame.rect_clipped(divider, widgets::row_divider(p), 0., body);
    }
    if let Some((rect, on)) = layout.enable {
        cpui_hits.merge(widgets::switch(
            app,
            frame,
            rect,
            widgets::SwitchState {
                setting: Some(Setting::ExperimentalExtensions),
                part: Some(SettingsPart::Switch(Setting::ExperimentalExtensions)),
                on,
                enabled: !layout.busy,
            },
            list_clip,
        ));
    }
    if let Some(rule) = layout.rule {
        frame.rect_clipped(rule, widgets::row_divider(p), 0., detail);
    }
    for (i, (r, text, primary)) in layout.lines.iter().enumerate() {
        let clip = detail.intersect(*r);
        if clip.h <= 0. {
            continue;
        }
        if layout.detail.is_some() && r.h == 24. {
            widgets::label_bold(
                frame,
                app,
                app.fonts.ui_small + 5.,
                (r.x, *r),
                text,
                p.text,
                clip,
            );
        } else if *primary {
            ui_text(
                frame,
                app,
                r.x,
                *r,
                text,
                if i > 0
                    && layout
                        .items
                        .get(layout.selected)
                        .is_some_and(|row| row.error)
                {
                    p.error
                } else {
                    p.text
                },
                clip,
            );
        } else {
            ui_text_small(frame, app, r.x, *r, text, p.text_muted, clip);
        }
    }
    for (i, row) in layout.items.iter().enumerate() {
        let rect = row.rect;
        let clip = rect.intersect(list_clip);
        if clip.h <= 0. {
            continue;
        }
        if i == layout.selected {
            frame.rect_clipped(rect, p.selected_inactive, RADIUS_ROW, list_clip);
        } else if !layout.busy && widgets::hovered_rect(app, rect, list_clip, None) {
            frame.rect_clipped(
                rect,
                p.tint_neutral(TintTier::Subtle),
                RADIUS_ROW,
                list_clip,
            );
        }
        let mut title = Rect::new(rect.x + 10., rect.y + 6., rect.w - 20., 21.);
        if let Some((part, on)) = row.toggle {
            let track = row.switch_rect();
            title.w = track.x - title.x - 6.;
            cpui_hits.merge(widgets::switch(
                app,
                frame,
                track,
                widgets::SwitchState {
                    setting: None,
                    part: Some(part),
                    on,
                    enabled: !layout.busy,
                },
                list_clip,
            ));
        } else if row.preview {
            let w = frame.measure(FontKind::Ui, app.fonts.ui_small, &row.meta);
            if w < title.w * 0.4 {
                ui_text_small(
                    frame,
                    app,
                    title.right() - w,
                    title,
                    &row.meta,
                    p.text_dim,
                    clip,
                );
                title.w -= w + 8.;
            }
        }
        let label = ellipsize(frame, &row.title, app.fonts.ui, title.w);
        ui_text(
            frame,
            app,
            title.x,
            title,
            &label,
            p.text,
            clip.intersect(title),
        );
        let mut line = Rect::new(title.x, title.bottom(), rect.w - 20., 17.);
        let subtitle = if row.preview {
            row.description.lines().next().unwrap_or_default()
        } else {
            &row.meta
        };
        let text = ellipsize(frame, subtitle, app.fonts.ui_small, line.w);
        ui_text_small(frame, app, line.x, line, &text, p.text_muted, clip);
        if row.preview {
            line.y += 17.;
            let text = ellipsize(frame, &row.source, app.fonts.ui_small, line.w);
            ui_text_small(frame, app, line.x, line, &text, p.text_dim, clip);
        }
    }
    let (toolbar, actions) = layout.buttons.split_at(layout.toolbar_buttons);
    draw_actions(app, frame, toolbar, body, &mut cpui_hits);
    draw_actions(app, frame, actions, detail, &mut cpui_hits);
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

    if layout.detail.is_some() {
        let scroll = app.settings.extension_detail_scroll.min(layout.detail_max);
        let thumb = settings_thumb(detail, scroll, layout.detail_max);
        let look = app.scrollbar_look(
            ScrollArea::ExtensionDetail,
            layout.selected as u64,
            scroll,
            thumb.map(|_| detail),
        );
        if let Some(thumb) = thumb {
            frame.rounded(
                thumb,
                look.color(app.palette.scrollbar, app.palette.scrollbar_active),
                2.,
            );
        }
    }
    // Full-width subtle hairline separating the sticky toolbar from scrolled list content.
    if !layout.filters.is_empty() {
        frame.rect_clipped(
            Rect::new(body.x, list_clip.y, body.w, 1.),
            widgets::row_divider(&app.palette),
            0.,
            body,
        );
    }

    // Sticky toolbar (search + grooved primary view tabs).
    for (filters, clip) in layout
        .filters
        .iter()
        .map(|tabs| (tabs, body))
        .chain(layout.detail_tabs.iter().map(|tabs| (tabs, detail)))
    {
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
            clip,
        );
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

    for (i, &(rect, part)) in layout.parts.iter().enumerate().rev() {
        let clip = if i < layout.pinned_parts_len {
            if rect.y < body.y {
                layout.search.unwrap_or(body)
            } else {
                body
            }
        } else if i >= layout.detail_start {
            detail
        } else {
            list_clip
        };
        let clipped = rect.intersect(clip);
        if clipped.w > 0. && clipped.h > 0. {
            app.hits.extensions_parts.push(clipped, part);
        }
    }
    app.hits.extensions_parts.merge(cpui_hits);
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
            ExtButtonKind::Category => {
                let hover = btn.enabled && widgets::hovered_rect(app, rect, clip, None);
                frame.rect_clipped(
                    rect,
                    widgets::pill_bg(&app.palette, hover),
                    app.palette.control_radius,
                    clip,
                );
                let label = ellipsize(frame, btn.label, app.fonts.ui_small, rect.w - 30.);
                ui_text_small(
                    frame,
                    app,
                    rect.x + 10.,
                    rect,
                    &label,
                    app.palette.text,
                    clip,
                );
                icons::chevron(
                    frame,
                    (rect.right() - 12., rect.y + rect.h * 0.5),
                    7.,
                    icons::Direction::Down,
                    app.palette.text_muted,
                    clip,
                );
            }
            ExtButtonKind::Refresh | ExtButtonKind::Ellipsis => {
                let hovered = btn.enabled && widgets::hovered_rect(app, rect, clip, None);
                if hovered {
                    frame.rect_clipped(
                        rect,
                        widgets::pill_bg(&app.palette, true),
                        app.palette.control_radius,
                        clip,
                    );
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
                if btn.kind == ExtButtonKind::Refresh {
                    icons::refresh(
                        frame,
                        (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5),
                        color,
                        clip,
                    );
                    continue;
                }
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
