//! 设置中的「扩展 (Beta)」页绘制：概览工具条、已安装扩展列表与启停开关。

use plinth_i18n::t;
use plinth_render::{Faux, FontKind, Frame, Rect};

use super::widgets::{self, BadgeTone};
use super::*;
use crate::layout::settings::agent::{CARD_PAD_X, CARD_PAD_Y, SNIPPET_RADIUS};
use crate::layout::settings::extensions::{ExtItemCard, compute};
use crate::layout::{SettingsPage, SettingsPart, settings_thumb};
use crate::theme::SETTINGS_DESC_LINE;

const BOLD: Faux = Faux {
    bold: true,
    italic: false,
    weight: None,
};

/// 绘制「扩展 (Beta)」卡片页，并记录当前帧全部可点击区域。
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, body: Rect) -> Option<Rect> {
    let layout = compute(app, body, &mut |font, size, text| {
        frame.measure(font, size, text)
    });
    let max_scroll = layout.max_scroll();
    app.settings.extensions_content_h = layout.content_h;

    draw_overview(app, frame, &layout.overview, body);
    if let Some((rect, lines, desc_top)) = &layout.empty_card {
        draw_empty_card(app, frame, *rect, lines, *desc_top, body);
    }
    for (idx, card) in layout.items.iter().enumerate() {
        draw_item_card(app, frame, idx, card, body);
    }

    let page = SettingsPage::Extensions as u64;
    let thumb = settings_thumb(body, app.settings.scroll, max_scroll);
    let look = app.scrollbar_look(
        ScrollArea::Settings,
        page,
        app.settings.scroll,
        thumb.map(|_| body),
    );
    if let Some(thumb) = thumb {
        let color = look.color(app.palette.scrollbar, app.palette.scrollbar_active);
        frame.rounded(thumb, color, 2.0);
    }

    app.hits.extensions_parts = layout.parts;
    None
}

fn draw_overview(
    app: &App,
    frame: &mut Frame<'_>,
    card: &crate::layout::settings::extensions::ExtOverviewCard,
    clip: Rect,
) {
    if card.rect.bottom() < clip.y || card.rect.y > clip.bottom() {
        return;
    }
    let p = &app.palette;
    widgets::card_surface(frame, p, card.rect, clip);

    let title_row = Rect::new(
        card.rect.x + CARD_PAD_X,
        card.rect.y + CARD_PAD_Y,
        card.rect.w,
        22.0,
    );
    let metrics = frame.metrics(FontKind::Ui, app.fonts.ui);
    let title_baseline = baseline_in(title_row, metrics.ascent, metrics.descent);
    frame.text_faux(
        FontKind::Ui,
        BOLD,
        app.fonts.ui,
        title_row.x,
        title_baseline,
        card.title,
        widgets::title_color(p),
        clip,
    );

    widgets::badge(
        app,
        frame,
        card.badge.1,
        card.badge.0,
        BadgeTone::Neutral,
        clip,
    );

    for btn in &card.buttons {
        let hovered = app.settings.hover == Some(btn.part);
        widgets::button_sized(
            app,
            frame,
            btn.rect,
            btn.label,
            app.fonts.ui_small,
            ButtonRole::Normal,
            true,
            hovered,
            clip,
        );
    }

    for (i, line) in card.desc_lines.iter().enumerate() {
        let row = Rect::new(
            card.rect.x + CARD_PAD_X,
            card.desc_top + i as f32 * SETTINGS_DESC_LINE,
            card.rect.w - CARD_PAD_X * 2.0,
            SETTINGS_DESC_LINE,
        );
        ui_text_small(frame, app, row.x, row, line, widgets::desc_color(p), clip);
    }

    widgets::inset_surface(frame, p, card.toggle_group, SNIPPET_RADIUS, clip);
    let toggle = &card.toggle;
    widgets::ui_text_medium(
        frame,
        app,
        toggle.row.x + crate::view::SETTINGS_INSET,
        toggle.row,
        toggle.label,
        widgets::title_color(p),
        clip,
    );
    let hovered = app.settings.hover == Some(SettingsPart::Switch(toggle.setting));
    widgets::switch(
        app,
        frame,
        toggle.track,
        Some(toggle.setting),
        app.switch_on(toggle.setting),
        hovered,
        true,
        clip,
    );
}

fn draw_empty_card(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    lines: &[String],
    desc_top: f32,
    clip: Rect,
) {
    if rect.bottom() < clip.y || rect.y > clip.bottom() {
        return;
    }
    let p = &app.palette;
    widgets::card_surface(frame, p, rect, clip);
    let title_row = Rect::new(rect.x + CARD_PAD_X, rect.y + CARD_PAD_Y, rect.w, 22.0);
    widgets::label_bold(
        frame,
        app,
        app.fonts.ui,
        (title_row.x, title_row),
        t!("settings-extensions-empty-title"),
        widgets::title_color(p),
        clip,
    );
    for (i, line) in lines.iter().enumerate() {
        let row = Rect::new(
            rect.x + CARD_PAD_X,
            desc_top + i as f32 * SETTINGS_DESC_LINE,
            rect.w - CARD_PAD_X * 2.0,
            SETTINGS_DESC_LINE,
        );
        ui_text_small(frame, app, row.x, row, line, widgets::desc_color(p), clip);
    }
}

fn draw_item_card(app: &App, frame: &mut Frame<'_>, idx: usize, card: &ExtItemCard, clip: Rect) {
    if card.rect.bottom() < clip.y || card.rect.y > clip.bottom() {
        return;
    }
    let p = &app.palette;
    widgets::card_surface(frame, p, card.rect, clip);

    let title_row = Rect::new(
        card.rect.x + CARD_PAD_X,
        card.rect.y + CARD_PAD_Y,
        card.rect.w,
        22.0,
    );
    let metrics = frame.metrics(FontKind::Ui, app.fonts.ui);
    let title_baseline = baseline_in(title_row, metrics.ascent, metrics.descent);
    frame.text_faux(
        FontKind::Ui,
        BOLD,
        app.fonts.ui,
        title_row.x,
        title_baseline,
        &card.title,
        widgets::title_color(p),
        clip,
    );

    widgets::badge(
        app,
        frame,
        card.tier_badge.1,
        card.tier_badge.0,
        BadgeTone::Neutral,
        clip,
    );

    if let Some((track, on)) = card.toggle {
        let hovered = app.settings.hover == Some(SettingsPart::ExtensionToggle(idx));
        widgets::switch(app, frame, track, None, on, hovered, true, clip);
    }

    let meta_row = Rect::new(
        card.rect.x + CARD_PAD_X,
        card.rect.y + CARD_PAD_Y + 24.0,
        card.rect.w - CARD_PAD_X * 2.0,
        18.0,
    );
    ui_text_small(
        frame, app, meta_row.x, meta_row, &card.meta, p.text_dim, clip,
    );

    let desc_color = if card.status_is_error {
        p.error
    } else {
        widgets::desc_color(p)
    };
    for (i, line) in card.desc_lines.iter().enumerate() {
        let color = if card.status_note.is_some() && i + 1 == card.desc_lines.len() {
            p.text_dim
        } else {
            desc_color
        };
        let row = Rect::new(
            card.rect.x + CARD_PAD_X,
            card.desc_top + i as f32 * SETTINGS_DESC_LINE,
            card.rect.w - CARD_PAD_X * 2.0,
            SETTINGS_DESC_LINE,
        );
        ui_text_small(frame, app, row.x, row, line, color, clip);
    }
}
