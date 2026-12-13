//! 设置 › 外观 › 状态栏 分组开关芯片与标题栏「恢复默认」动作绘制。

use plinth_i18n::t;
use plinth_render::{FontKind, Frame, Rect};

use super::*;
use crate::layout::{SettingsLayout, SettingsPage, SettingsPart};

/// 绘制「状态栏」分组标题右侧的「恢复默认」链接与 4 组 13 个圆角开关芯片。
pub(super) fn draw(app: &App, frame: &mut Frame<'_>, layout: &SettingsLayout) {
    if layout.page != SettingsPage::Appearance || layout.searching {
        return;
    }
    let p = &app.palette;
    let clip = layout.body;

    if let Some(reset) = layout.status_bar_reset
        && reset.bottom() >= clip.y
        && reset.y <= clip.bottom()
    {
        let is_default = app.status_bar_is_default();
        let hovered = !is_default && app.settings.hover == Some(SettingsPart::StatusBarReset);
        if hovered {
            frame.rect_clipped(reset.inset(2.0, 2.0), p.accent.alpha(0.10), 6.0, clip);
        }
        let text = t!("settings-status-bar-reset");
        let w = frame.measure(FontKind::Ui, app.fonts.ui_small, text);
        let tx = reset.right() - 8.0 - w;
        let color = if is_default { p.text_dim } else { p.accent };
        ui_text_small(frame, app, tx, reset, text, color, clip);
    }

    let panel = &layout.status_bar_panel;
    if panel.groups.is_empty() {
        return;
    }

    for group in &panel.groups {
        if group.label.bottom() >= clip.y && group.label.y <= clip.bottom() {
            ui_text_small(
                frame,
                app,
                group.label.x,
                group.label,
                group.group.label(),
                super::widgets::section_heading_color(p),
                clip,
            );
        }
        for &(chip, rect) in &group.chips {
            if rect.bottom() < clip.y || rect.y > clip.bottom() {
                continue;
            }
            let active = app.status_bar_chip_on(chip);
            let hovered = app.settings.hover == Some(SettingsPart::StatusBarChip(chip));
            let dimmed = app.status_bar_mode() == plinth_config::StatusBarMode::Hidden;
            let radius = (rect.h / 2.0).min(12.0);
            let bg = if active {
                p.accent.alpha(if dimmed {
                    0.08
                } else if hovered {
                    0.22
                } else {
                    0.14
                })
            } else {
                super::widgets::pill_bg(p, hovered && !dimmed)
            };
            let border = if active {
                p.accent.alpha(if dimmed { 0.25 } else { 0.55 })
            } else {
                super::widgets::card_border(p)
            };
            frame.rect_clipped(rect, bg, radius, clip);
            let outline = icons::rounded_outline(rect.x, rect.y, rect.w, rect.h, radius);
            frame.stroke(&outline, 1.0, border, clip);

            let cy = rect.y + rect.h / 2.0;
            let fg = if dimmed {
                p.text_dim
            } else if active {
                p.accent
            } else if hovered {
                p.text
            } else {
                p.text_muted
            };
            if active {
                icons::check(frame, (rect.x + 11.5, cy), 3.8, fg, clip);
            } else {
                frame.rect_clipped(
                    Rect::new(rect.x + 10.0, cy - 1.5, 3.0, 3.0),
                    p.text_dim.alpha(if dimmed { 0.30 } else { 0.48 }),
                    1.5,
                    clip,
                );
            }
            let text_x = rect.x + 21.0;
            let avail_w = (rect.right() - text_x - 10.0).max(0.0);
            let label = truncate_end(frame, chip.label(), app.fonts.ui_small, avail_w);
            ui_text_small(frame, app, text_x, rect, &label, fg, clip);
        }
    }

    for (i, line) in panel.note_lines.iter().enumerate() {
        let row = Rect::new(
            panel.note_origin.0,
            panel.note_origin.1 + i as f32 * SETTINGS_DESC_LINE,
            panel.note_width,
            SETTINGS_DESC_LINE,
        );
        if row.bottom() < clip.y || row.y > clip.bottom() {
            continue;
        }
        let text = truncate_end(frame, line, app.fonts.ui_small, panel.note_width);
        ui_text_small(frame, app, row.x, row, &text, p.text_dim, clip);
    }
}
