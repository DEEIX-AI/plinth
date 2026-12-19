//! Settings groups with compact rows. Only the disclosure area expands a row.
use super::{widgets, *};
use crate::layout::settings::extensions::{DISCLOSURE, compute};
#[cfg(not(target_arch = "wasm32"))]
use crate::layout::{PluginAction, SettingsPart};
use crate::layout::{SettingsPage, settings_thumb};
use crate::theme::SETTINGS_DESC_LINE;
use plinth_i18n::t;
use plinth_render::{Frame, Rect};

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, body: Rect) -> Option<Rect> {
    let layout = compute(app, body, &mut |font, size, text| {
        frame.measure(font, size, text)
    });
    let max_scroll = layout.max_scroll();
    let p = &app.palette;
    for group in &layout.groups {
        widgets::card_surface(frame, p, *group, body);
    }
    if app.settings.keyboard
        && app.focus == Focus::Settings
        && let Some(rect) = layout.setting_rect(app.settings.selected)
    {
        frame.rect_clipped(
            rect.inset(-4.0, -3.0),
            p.selected_inactive,
            RADIUS_ROW,
            body,
        );
    }
    for heading in &layout.headings {
        let rect = heading.rect;
        let mut x = rect.x;
        if let Some(expanded) = heading.expanded {
            disclosure(app, frame, rect, expanded, body);
            x += DISCLOSURE;
        }
        widgets::label_bold(
            frame,
            app,
            app.fonts.ui_small,
            (x, rect),
            &heading.label,
            p.text_muted,
            body.intersect(rect),
        );
    }
    for (rect, text) in &layout.captions {
        ui_text_small(
            frame,
            app,
            rect.x,
            *rect,
            text,
            p.text_muted,
            body.intersect(*rect),
        );
    }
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
    for row in &layout.items {
        let rect = row.rect;
        if rect.bottom() < body.y || rect.y > body.bottom() {
            continue;
        }
        if row.preview
            && !layout.busy
            && app.overlays.form_dialog.is_none()
            && widgets::hovered_rect(app, rect, body, None)
        {
            frame.rect_clipped(rect.inset(4., 2.), p.hover, 6., body);
        }
        if row.divider {
            frame.rect_clipped(
                Rect::new(rect.x + 1., rect.y, rect.w - 2., 1.),
                widgets::row_divider(p),
                0.,
                body,
            );
        }
        let title = row.title_rect;
        if let Some(expanded) = row.expanded {
            let mut arrow = title;
            arrow.x -= DISCLOSURE;
            disclosure(app, frame, arrow, expanded, body);
        }
        let text = crate::layout::fit_text(&row.title, title.w, false, |s| {
            frame.measure_faux(FontKind::Ui, widgets::BOLD, app.fonts.ui, s)
        });
        let title_end = widgets::label_bold(
            frame,
            app,
            app.fonts.ui,
            (title.x, title),
            &text,
            widgets::title_color(p),
            body.intersect(title),
        );
        let info = title_end + 8.;
        if !row.meta.is_empty() && title.right() > info {
            let meta = ellipsize(frame, &row.meta, app.fonts.ui_small, title.right() - info);
            ui_text_small(
                frame,
                app,
                info,
                title,
                &meta,
                p.text_muted,
                body.intersect(title),
            );
        }
        if let Some((track, on)) = row.toggle {
            widgets::switch(app, frame, track, None, on, true, body);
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
                body.intersect(r),
            );
        }
    }
    draw_actions(app, frame, &layout.buttons, body);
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
    let thumb = settings_thumb(body, app.settings.scroll, max_scroll);
    let look = app.scrollbar_look(
        ScrollArea::Settings,
        SettingsPage::Extensions as u64,
        app.settings.scroll,
        thumb.map(|_| body),
    );
    if let Some(thumb) = thumb {
        frame.rounded(
            thumb,
            look.color(app.palette.scrollbar, app.palette.scrollbar_active),
            2.,
        );
    }
    app.hits.extensions_parts = layout.parts;
    caret
}
fn disclosure(app: &App, frame: &mut Frame<'_>, rect: Rect, expanded: bool, clip: Rect) {
    icons::chevron(
        frame,
        (rect.x + 4., rect.y + rect.h * 0.5),
        8.,
        if expanded {
            Direction::Down
        } else {
            Direction::Right
        },
        app.palette.text_muted,
        clip,
    );
}

fn draw_actions(
    app: &App,
    frame: &mut Frame<'_>,
    buttons: &[crate::layout::settings::extensions::ExtActionButton],
    clip: Rect,
) {
    for btn in buttons {
        let role = match btn.part {
            #[cfg(not(target_arch = "wasm32"))]
            SettingsPart::Plugin(PluginAction::Options(_)) => {
                let rect = btn.rect;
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
                continue;
            }
            #[cfg(not(target_arch = "wasm32"))]
            SettingsPart::Plugin(PluginAction::Browse(crate::app::CatalogView::All)) => {
                ButtonRole::Primary
            }
            #[cfg(not(target_arch = "wasm32"))]
            SettingsPart::Plugin(PluginAction::Remove(_)) => ButtonRole::Destructive,
            _ => ButtonRole::Normal,
        };
        widgets::button_sized(
            app,
            frame,
            btn.rect,
            btn.label,
            app.fonts.ui_small,
            role,
            btn.enabled,
            clip,
        );
    }
}
