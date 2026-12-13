//! 「同步」设置页中「常用文件夹与同步」列表的绘制。

use plinth_render::{FontKind, Frame, Rect};

use super::*;
use crate::layout::{SettingsLayout, SettingsPage};
use plinth_i18n::t;

/// 绘制常用文件夹列表卡片；非「同步」页或处于搜索态时不绘制。
pub(super) fn draw(app: &App, frame: &mut Frame<'_>, layout: &SettingsLayout) {
    if layout.page != SettingsPage::Sync || layout.searching {
        return;
    }
    let sync = &layout.sync_folders;
    let clip = layout.body;
    if sync.card.w <= 0.0
        || sync.card.h <= 0.0
        || sync.card.bottom() < clip.y
        || sync.card.y > clip.bottom()
    {
        return;
    }

    let p = &app.palette;
    let items = app.sync_folder_items();

    frame.within(clip, |frame| {
        super::widgets::card_surface(frame, p, sync.card, clip);
        let divider = super::widgets::row_divider(p);
        for &sep in &sync.separators {
            frame.rect_clipped(sep, divider, 0.0, clip);
        }

        if items.is_empty() {
            let x = sync.card.x + SETTINGS_INSET;
            let room = (sync.card.w - SETTINGS_INSET * 2.0).max(0.0);
            let msg = truncate_end(
                frame,
                t!("settings-sync-folders-empty"),
                app.fonts.ui_small,
                room,
            );
            ui_text_small(
                frame,
                app,
                x,
                sync.card,
                &msg,
                super::widgets::desc_color(p),
                clip,
            );
            return;
        }

        for (row, item) in sync.rows.iter().zip(items.iter()) {
            if row.row.bottom() < clip.y || row.row.y > clip.bottom() {
                continue;
            }
            let row_hovered =
                super::widgets::pointer_in(app, clip, None).is_some_and(|(px, py)| {
                    row.row.contains(px, py)
                        && !row.pin.contains(px, py)
                        && !row.remove.contains(px, py)
                });
            if row_hovered {
                frame.rect_clipped(row.row, p.hover, RADIUS_ROW, clip);
            }

            let left_x = row.row.x + SETTINGS_INSET;
            let right_limit = (row.pin.x - 12.0).max(left_x);
            let top = Rect::new(left_x, row.row.y + 6.0, right_limit - left_x, 22.0);
            let bottom = Rect::new(left_x, top.bottom(), right_limit - left_x, 18.0);

            let icon_cy = top.y + top.h / 2.0;
            let icon_color = if item.active { p.accent } else { p.text_muted };
            icons::folder_small(frame, (left_x + 7.0, icon_cy), icon_color, clip);

            let badge = item.provider_label;
            let badge_text_w = frame.measure(FontKind::Ui, app.fonts.ui_small, badge);
            let badge_icon_w = if item.system_managed { 16.0 } else { 0.0 };
            let badge_w = badge_text_w + badge_icon_w + 14.0;
            let name_x = left_x + 22.0;
            let name_room = (right_limit - name_x - badge_w - 8.0).max(40.0);
            let name =
                super::widgets::truncate_medium_end(frame, &item.name, app.fonts.ui, name_room);
            let name_end = super::widgets::ui_text_medium(
                frame,
                app,
                name_x,
                top,
                &name,
                super::widgets::title_color(p),
                clip,
            );

            let badge_x = name_end + 8.0;
            if badge_x + badge_w <= right_limit {
                let badge_rect = Rect::new(badge_x, top.y + 2.0, badge_w, top.h - 4.0);
                if item.system_managed {
                    frame.rect_clipped(badge_rect, p.hover, RADIUS_ROW, clip);
                    let tx = badge_rect.x + 7.0;
                    icons::cloud_outline(
                        frame,
                        (tx + 5.0, badge_rect.y + badge_rect.h / 2.0),
                        p.text_muted,
                        clip,
                    );
                    ui_text_small(
                        frame,
                        app,
                        tx + badge_icon_w,
                        badge_rect,
                        badge,
                        p.text_muted,
                        clip,
                    );
                } else {
                    super::widgets::badge(
                        app,
                        frame,
                        badge_rect,
                        badge,
                        super::widgets::BadgeTone::Neutral,
                        clip,
                    );
                }
            }

            let path_text = ellipsize(
                frame,
                &item.display_path,
                app.fonts.ui_small,
                bottom.w.max(0.0),
            );
            ui_text_small(
                frame,
                app,
                left_x,
                bottom,
                &path_text,
                super::widgets::desc_color(p),
                clip,
            );

            let pin_label = if item.pinned {
                t!("settings-sync-unpin-label")
            } else {
                t!("settings-sync-pin-label")
            };
            super::widgets::button(
                app,
                frame,
                row.pin,
                pin_label,
                if item.pinned {
                    ButtonRole::Primary
                } else {
                    ButtonRole::Normal
                },
                true,
                clip,
            );
            super::widgets::button(
                app,
                frame,
                row.remove,
                t!("settings-sync-remove-label"),
                ButtonRole::Normal,
                true,
                clip,
            );
        }
    });
}
