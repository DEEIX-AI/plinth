//! 保持结果区位置不变的筛选菜单。搜索和底部工具固定，选项可换行与滚动。
use super::*;
use crate::app::settings::FontFacet;
use crate::layout::{FontPanel, SettingsPart};

pub(super) fn bar(app: &App, frame: &mut Frame<'_>, sub: &FontSubpageLayout) {
    let Some(state) = app.settings.font_subpage() else {
        return;
    };
    let p = &app.palette;
    let mut labels = vec![state.tab.label()];
    for facet in FontFacet::ALL {
        if let Some(f) = state.filters.selected(facet) {
            labels.push(f.label());
        }
    }
    for f in [FontFilter::Recommended, FontFilter::Complete] {
        if state.filters.active(f) {
            labels.push(f.label());
        }
    }
    let count = sub.catalog_rows.len();
    let qty = t!("settings-font-results", count = count.to_string());
    let width = frame.measure(FontKind::Ui, app.fonts.ui_small, &qty);
    let r = sub.count;
    let caption = labels.join(" · ");
    let caption = truncate_end(frame, &caption, app.fonts.ui, (r.w - width - 14.).max(0.));
    let end = ui_text(frame, app, r.x, r, &caption, p.text, sub.body);
    ui_text_small(frame, app, end + 10., r, &qty, p.text_muted, sub.body);
    if cfg!(not(target_arch = "wasm32")) {
        let hint = match state.tab {
            FontTab::Local => t!("settings-font-tags-hint"),
            FontTab::Online => t!("settings-font-online-summary"),
            FontTab::Downloaded => t!("settings-font-downloaded-summary"),
        };
        let x = r.right() - frame.measure(FontKind::Ui, app.fonts.ui_small, hint);
        if x > end + width + 30. {
            ui_text_small(frame, app, x, r, hint, widgets::desc_color(p), sub.body);
        }
    }
    let n = labels.len() - 1 + usize::from(state.tab != FontTab::Local);
    let mut label = t!("settings-font-filters").to_owned();
    if n > 0 {
        label.push_str(&format!("  {n}"));
    }
    draw_filter(
        app,
        frame,
        sub.filter_toggle,
        &label,
        state.show_filters || n > 0,
        Some(if state.show_filters {
            Direction::Up
        } else {
            Direction::Down
        }),
        sub.body,
    );
    if let (Some(rect), Some(msg)) = (
        sub.custom_error_rect,
        state
            .custom_error
            .as_deref()
            .or(state.import_note.as_deref()),
    ) {
        let shown = ellipsize(frame, msg, app.fonts.ui_small, rect.w);
        ui_text_small(
            frame,
            app,
            rect.x,
            rect,
            &shown,
            if state.custom_error.is_some() {
                p.error
            } else {
                p.text_muted
            },
            sub.body,
        );
    }
}

pub(super) fn draw(
    app: &App,
    frame: &mut Frame<'_>,
    sub: &FontSubpageLayout,
    panel: &FontPanel,
    hits: &mut plinth_cpui::HitMap<SettingsPart>,
) {
    let clip = sub.body;
    let r = panel.rect;
    let radius = app.palette.popup_radius;
    draw_shadow(frame, &app.palette, r, radius, ShadowLevel::Dialog, None);
    frame.rect_clipped(r, app.palette.editor_bg, radius, clip);
    widgets::card_surface(frame, &app.palette, r, clip);
    let body = panel.viewport;
    let Some(state) = app.settings.font_subpage() else {
        return;
    };
    frame.within(body, |frame| {
        for &(text, label) in &panel.labels {
            let shown = truncate_end(frame, text, app.fonts.ui_small, label.w);
            ui_text_small(
                frame,
                app,
                label.x,
                label,
                &shown,
                app.palette.text_muted,
                body,
            );
        }
        for &(part, rect) in &panel.chips {
            if rect.bottom() < body.y || rect.y > body.bottom() {
                continue;
            }
            let (text, active) = match part {
                SettingsPart::FontTab(tab) => (tab.label(), tab == state.tab),
                SettingsPart::FontFacet(f) => (
                    t!("settings-font-filter-any"),
                    state.filters.selected(f).is_none(),
                ),
                SettingsPart::FontCatalogFilter(f) => (f.label(), state.filters.active(f)),
                _ => continue,
            };
            draw_filter(app, frame, rect, text, active, None, body);
        }
    });
    if let Some(thumb) = settings_thumb(body, panel.offset, panel.max_scroll) {
        frame.rounded(thumb, app.palette.scrollbar, 2.);
    }
    let p = &app.palette;
    frame.rect_clipped(
        Rect::new(r.x + 1., body.bottom() + 1., r.w - 2., 1.),
        widgets::row_divider(p),
        0.,
        clip,
    );
    if !crate::font_library::PACKAGES.is_empty() {
        let busy = app.link.shared.font_library.borrow().importing;
        hits.merge(widgets::button_sized(
            app,
            frame,
            panel.import,
            widgets::ButtonStyle {
                label: if busy {
                    t!("settings-font-importing")
                } else {
                    t!("settings-font-import")
                },
                font_size: app.fonts.ui_small,
                role: ButtonRole::Normal,
                enabled: !busy,
                action: Some(SettingsPart::FontImport),
            },
            clip,
        ));
        let hover = widgets::hovered_rect(app, panel.refresh, clip, None);
        let colors = p.controls().ghost.resolve(true, hover, false);
        frame.rect_clipped(panel.refresh, colors.background, RADIUS_ROW, clip);
        icons::refresh(frame, center(panel.refresh), colors.foreground, clip);
    }
    hits.merge(widgets::button_sized(
        app,
        frame,
        panel.reset,
        widgets::ButtonStyle {
            label: t!("settings-font-reset-filters"),
            font_size: app.fonts.ui_small,
            role: ButtonRole::Normal,
            enabled: true,
            action: Some(SettingsPart::FontCatalogFilter(FontFilter::All)),
        },
        clip,
    ));
    let count = sub.catalog_rows.len();
    let done = t!("settings-font-see-results", count = count.to_string());
    hits.merge(widgets::button_sized(
        app,
        frame,
        panel.done,
        widgets::ButtonStyle {
            label: &done,
            font_size: app.fonts.ui_small,
            role: ButtonRole::Primary,
            enabled: true,
            action: Some(SettingsPart::FontFilters),
        },
        clip,
    ));
}
