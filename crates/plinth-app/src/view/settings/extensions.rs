//! Settings groups with compact rows. Only the disclosure area expands a row.
use super::{widgets, *};
use crate::layout::settings::{agent::CARD_PAD_X, extensions::compute};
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
    for &(rect, label) in &layout.headings {
        widgets::label_bold(
            frame,
            app,
            app.fonts.ui_small,
            (rect.x, rect),
            label,
            widgets::section_heading_color(p),
            body,
        );
    }
    for row in &layout.items {
        let rect = row.rect;
        if rect.bottom() < body.y || rect.y > body.bottom() {
            continue;
        }
        if row.divider {
            frame.rect_clipped(
                Rect::new(rect.x + 1., rect.y, rect.w - 2., 1.),
                widgets::row_divider(p),
                0.,
                body,
            );
        }
        let left = rect.x + CARD_PAD_X;
        let title = Rect::new(left, rect.y + 10., (row.right - left).max(0.), 22.);
        let mut x = left;
        if let Some(expanded) = row.expanded {
            ui_text_small(
                frame,
                app,
                x,
                title,
                if expanded { "⌄" } else { "›" },
                p.text_dim,
                body,
            );
            x += 14.;
        }
        let text = ellipsize(frame, &row.title, app.fonts.ui, (row.right - x).max(0.));
        let title_end = widgets::label_bold(
            frame,
            app,
            app.fonts.ui,
            (x, title),
            &text,
            widgets::title_color(p),
            body,
        );
        let info = title_end + 8.;
        if !row.meta.is_empty() && row.right > info {
            let meta = ellipsize(frame, &row.meta, app.fonts.ui_small, row.right - info);
            ui_text_small(frame, app, info, title, &meta, p.text_dim, body);
        }
        if let Some((track, on)) = row.toggle {
            widgets::switch(app, frame, track, None, on, true, body);
        }
        for (i, line) in row.lines.iter().enumerate() {
            let r = Rect::new(
                left,
                title.bottom() + i as f32 * SETTINGS_DESC_LINE,
                title.w,
                SETTINGS_DESC_LINE,
            );
            ui_text_small(
                frame,
                app,
                left,
                r,
                line,
                if row.error {
                    p.error
                } else {
                    widgets::desc_color(p)
                },
                body,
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
fn draw_actions(
    app: &App,
    frame: &mut Frame<'_>,
    buttons: &[crate::layout::settings::extensions::ExtActionButton],
    clip: Rect,
) {
    for btn in buttons {
        let role = match btn.part {
            #[cfg(not(target_arch = "wasm32"))]
            SettingsPart::Plugin(PluginAction::Download(_)) => ButtonRole::Primary,
            #[cfg(not(target_arch = "wasm32"))]
            SettingsPart::Plugin(PluginAction::Browse(v)) if v == app.extension_browser().view => {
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
