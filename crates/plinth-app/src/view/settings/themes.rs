//! 外观设置页的「主题」卡片画廊与槽位切换绘制。

use plinth_i18n::t;
use plinth_render::{FontKind, Frame, Rect};

use super::*;
use crate::app::ThemeCardItem;
use crate::layout::settings::themes::{CARD_LABEL_H, CARD_PREVIEW_H, CARD_RADIUS};
use crate::layout::{SettingsLayout, SettingsPage, SettingsPart};

pub(super) fn draw(app: &App, frame: &mut Frame<'_>, layout: &SettingsLayout) {
    if layout.page != SettingsPage::Appearance || layout.searching {
        return;
    }
    let clip = layout.body;
    draw_slot_bar(app, frame, layout, clip);

    let items = app.theme_gallery_items();
    for (index, (&card, item)) in layout.theme_gallery.cards.iter().zip(&items).enumerate() {
        if card.bottom() < clip.y || card.y > clip.bottom() {
            continue;
        }
        draw_card(app, frame, card, item, index, clip);
    }
}

fn draw_slot_bar(app: &App, frame: &mut Frame<'_>, layout: &SettingsLayout, clip: Rect) {
    let Some(bar) = layout.theme_gallery.slot_bar else {
        return;
    };
    let Some(tabs) = layout.theme_gallery.slot_tabs else {
        return;
    };
    if bar.bottom() < clip.y || bar.y > clip.bottom() {
        return;
    }
    let p = &app.palette;
    let slot_dark = app.theme_gallery_dark();
    let active_tab = tabs[usize::from(slot_dark)];
    super::controls::segment_track(frame, p, bar, p.editor_bg, Some(active_tab), clip);

    let labels = [t!("settings-theme-light"), t!("settings-theme-dark")];
    for (i, (&tab, label)) in tabs.iter().zip(labels).enumerate() {
        let dark = i == 1;
        let selected = slot_dark == dark;
        let hovered = app.settings.hover == Some(SettingsPart::ThemeSlot(dark));
        if hovered && !selected {
            frame.rect_clipped(tab, p.hover, RADIUS_ROW, clip);
        }
        let color = if selected || hovered {
            p.text
        } else {
            p.text_muted
        };
        let w = frame.measure(FontKind::Ui, app.fonts.ui_small, label);
        let x = (tab.x + (tab.w - w) / 2.0).round();
        ui_text_small(frame, app, x, tab, label, color, clip);
    }

    if app.palette.dark != slot_dark {
        let hint = if slot_dark {
            t!("settings-theme-inactive-dark")
        } else {
            t!("settings-theme-inactive-light")
        };
        let hint_x = bar.right() + 10.0;
        let max_w = (clip.right() - SETTINGS_PAD - hint_x).max(0.0);
        if max_w > 24.0 {
            let text = truncate_end(frame, hint, app.fonts.ui_small, max_w);
            ui_text_small(frame, app, hint_x, bar, &text, p.text_dim, clip);
        }
    }
}

fn draw_card(
    app: &App,
    frame: &mut Frame<'_>,
    card: Rect,
    item: &ThemeCardItem,
    index: usize,
    clip: Rect,
) {
    let p = &app.palette;
    let Some(variant) = item.theme.variant(item.dark) else {
        return;
    };
    let tp = &variant.palette;
    let hovered = app.settings.hover == Some(SettingsPart::ThemeCard(index));

    frame.rect_clipped(card, p.group_bg, CARD_RADIUS, clip);

    let preview = Rect::new(card.x, card.y, card.w, CARD_PREVIEW_H);
    frame.rect_corners(
        preview,
        tp.frame_bg,
        [CARD_RADIUS, CARD_RADIUS, 0.0, 0.0],
        clip,
    );

    let sidebar_w = (preview.w * 0.25).clamp(22.0, 38.0);
    let sidebar = Rect::new(preview.x + 6.0, preview.y + 6.0, sidebar_w, preview.h - 11.0);
    frame.rect_clipped(sidebar, tp.sidebar_bg, 3.0, clip);
    for i in 0..3 {
        let dot = Rect::new(sidebar.x + 4.5 + i as f32 * 4.5, sidebar.y + 4.5, 2.5, 2.5);
        frame.rect_clipped(dot, tp.text_dim.alpha(0.65), 1.25, clip);
    }
    let active_row = Rect::new(sidebar.x + 3.5, sidebar.y + 13.0, sidebar.w - 7.0, 8.0);
    frame.rect_clipped(active_row, tp.selected, 2.0, clip);
    frame.rect_clipped(
        Rect::new(active_row.x + 2.5, active_row.y + 2.5, 2.0, 3.0),
        tp.accent,
        1.0,
        clip,
    );
    frame.rect_clipped(
        Rect::new(
            active_row.x + 6.5,
            active_row.y + 3.0,
            (active_row.w - 9.0).max(0.0),
            2.0,
        ),
        tp.text,
        1.0,
        clip,
    );
    for (row_idx, width_ratio) in [(0, 0.68), (1, 0.52)] {
        let y = sidebar.y + 25.0 + row_idx as f32 * 7.0;
        let w = ((sidebar.w - 8.0) * width_ratio).max(0.0);
        frame.rect_clipped(
            Rect::new(sidebar.x + 4.0, y, w, 2.0),
            tp.text_muted.alpha(0.55),
            1.0,
            clip,
        );
    }

    let paper_x = sidebar.right() + 4.0;
    let paper = Rect::new(
        paper_x,
        preview.y + 6.0,
        (preview.right() - 6.0 - paper_x).max(0.0),
        preview.h - 11.0,
    );
    frame.rect_clipped(paper, tp.editor_bg, 4.0, clip);
    let paper_border = icons::rounded_outline(paper.x, paper.y, paper.w, paper.h, 4.0);
    frame.stroke(&paper_border, 0.75, tp.border, clip);

    let content_x = paper.x + 7.0;
    let content_w = (paper.w - 14.0).max(0.0);
    frame.rect_clipped(
        Rect::new(content_x, paper.y + 8.0, content_w * 0.48, 3.5),
        tp.text,
        1.75,
        clip,
    );
    frame.rect_clipped(
        Rect::new(content_x, paper.y + 16.0, content_w * 0.80, 2.5),
        tp.text_muted.alpha(0.8),
        1.25,
        clip,
    );
    frame.rect_clipped(
        Rect::new(content_x, paper.y + 22.0, content_w * 0.62, 2.5),
        tp.text_muted.alpha(0.62),
        1.25,
        clip,
    );

    let quote = Rect::new(content_x, paper.y + 30.0, content_w * 0.74, 10.0);
    frame.rect_clipped(quote, tp.accent.alpha(0.09), 2.0, clip);
    frame.rect_clipped(
        Rect::new(quote.x, quote.y, 2.0, quote.h),
        tp.accent,
        1.0,
        clip,
    );
    frame.rect_clipped(
        Rect::new(
            quote.x + 5.0,
            quote.y + 4.0,
            (quote.w - 9.0).max(0.0),
            2.0,
        ),
        tp.text_muted.alpha(0.75),
        1.0,
        clip,
    );
    frame.rect_clipped(
        Rect::new(
            paper.right() - 21.0,
            paper.bottom() - 10.0,
            14.0,
            5.0,
        ),
        tp.accent_fill,
        2.5,
        clip,
    );

    frame.rect_clipped(
        Rect::new(card.x, preview.bottom() - 0.5, card.w, 1.0),
        p.separator,
        0.0,
        clip,
    );

    let footer = Rect::new(card.x, preview.bottom(), card.w, CARD_LABEL_H);
    let mut right_room = 9.0;
    if item.selected {
        icons::done(
            frame,
            (footer.right() - 14.0, footer.y + footer.h / 2.0),
            p.accent,
            clip,
        );
        right_room = 24.0;
    } else if item.custom {
        let badge = t!("settings-theme-custom-badge");
        let badge_w = frame.measure(FontKind::Ui, app.fonts.ui_small, badge);
        let badge_x = footer.right() - 9.0 - badge_w;
        if badge_x > footer.x + 48.0 {
            ui_text_small(frame, app, badge_x, footer, badge, p.text_dim, clip);
            right_room = badge_w + 15.0;
        }
    }
    let name_x = footer.x + 9.0;
    let max_name_w = (footer.right() - right_room - name_x).max(0.0);
    let title = truncate_end(frame, &item.name, app.fonts.ui_small, max_name_w);
    let name_color = if item.selected || hovered {
        p.text
    } else {
        p.text_muted
    };
    ui_text_small(frame, app, name_x, footer, &title, name_color, clip);

    if item.selected {
        let outline = icons::rounded_outline(
            card.x + 0.5,
            card.y + 0.5,
            card.w - 1.0,
            card.h - 1.0,
            CARD_RADIUS - 0.5,
        );
        frame.stroke(&outline, 1.75, p.accent, clip);
    } else {
        let outline = icons::rounded_outline(card.x, card.y, card.w, card.h, CARD_RADIUS);
        let border = if hovered {
            p.text_muted.alpha(0.55)
        } else {
            p.border
        };
        frame.stroke(&outline, 1.0, border, clip);
    }
}
