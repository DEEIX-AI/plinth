//! 外观设置页「主题」顶栏按钮（随机主题 / 保存 / 还原）绘制。

use plinth_i18n::t;
use plinth_render::{FontKind, Frame, Rect};

use super::*;
use crate::layout::{SettingsLayout, SettingsPage, SettingsPart};

pub(super) fn draw(app: &App, frame: &mut Frame<'_>, layout: &SettingsLayout) {
    if layout.page != SettingsPage::Appearance || layout.searching {
        return;
    }
    let clip = layout.body;
    let bar = &layout.theme_bar;
    if bar.shuffle.w <= 0.0 || bar.preview.bottom() < clip.y || bar.shuffle.y > clip.bottom() {
        return;
    }

    if bar.shuffle.bottom() >= clip.y {
        super::widgets::button(
            app,
            frame,
            bar.shuffle,
            t!("settings-theme-mix-shuffle"),
            ButtonRole::Normal,
            true,
            app.settings.hover == Some(SettingsPart::ThemeMixShuffle),
            clip,
        );
        if let Some(save) = bar.save {
            super::widgets::button(
                app,
                frame,
                save,
                t!("settings-theme-mix-save"),
                ButtonRole::Primary,
                true,
                app.settings.hover == Some(SettingsPart::ThemeMixSave),
                clip,
            );
        }
        if let Some(reset) = bar.reset {
            super::widgets::button(
                app,
                frame,
                reset,
                t!("settings-theme-mix-reset"),
                ButtonRole::Normal,
                true,
                app.settings.hover == Some(SettingsPart::ThemeMixReset),
                clip,
            );
        }
    }

    let p = &app.palette;
    if bar.swatch_label.bottom() >= clip.y && bar.swatch_label.y <= clip.bottom() {
        ui_text_small(
            frame,
            app,
            bar.swatch_label.x,
            bar.swatch_label,
            t!("settings-theme-swatches-label"),
            super::widgets::desc_color(p),
            clip,
        );
    }

    for (i, &(dark, idx, rect)) in bar.swatches.iter().enumerate() {
        if rect.bottom() < clip.y || rect.y > clip.bottom() {
            continue;
        }
        let entries = if dark {
            &plinth_theme::DARK_THEMES[..]
        } else {
            &plinth_theme::LIGHT_THEMES[..]
        };
        let Some(entry) = entries.get(idx) else {
            continue;
        };
        let sp = entry.palette;
        frame.rect_clipped(rect, sp.editor_bg, 5.0, clip);
        let accent_dot = Rect::new(rect.right() - 8.0, rect.y + 4.0, 4.0, rect.h - 8.0);
        frame.rect_clipped(accent_dot, sp.accent, 2.0, clip);
        let active =
            app.active_theme.meta.id == entry.id || app.active_theme.meta.id == entry.canonical_id;
        let hovered = app.settings.hover == Some(SettingsPart::ThemeSwatch(i));
        let (border, thickness) = if active {
            (p.accent, 1.5)
        } else if hovered {
            (p.text_muted, 1.2)
        } else {
            (super::widgets::card_border(p), 1.0)
        };
        let outline = icons::rounded_outline(rect.x, rect.y, rect.w, rect.h, 5.0);
        frame.stroke(&outline, thickness, border, clip);
    }

    if bar.preview.w > 0.0 && bar.preview.bottom() >= clip.y && bar.preview.y <= clip.bottom() {
        super::widgets::card_surface(frame, p, bar.preview, clip);
        let caption_row = Rect::new(
            bar.preview.x + SETTINGS_INSET,
            bar.preview.y + 6.0,
            (bar.preview.w - SETTINGS_INSET * 2.0).max(0.0),
            16.0,
        );
        ui_text_small(
            frame,
            app,
            caption_row.x,
            caption_row,
            t!("settings-typography-preview"),
            p.accent,
            clip,
        );
        let sample_row = Rect::new(
            bar.preview.x + SETTINGS_INSET,
            bar.preview.y + 24.0,
            (bar.preview.w - SETTINGS_INSET * 2.0).max(0.0),
            24.0,
        );
        let sample_size = app
            .config
            .markdown_font_size
            .unwrap_or(app.fonts.ui)
            .clamp(11.0, 20.0);
        let sample = truncate_end(
            frame,
            t!("settings-typography-preview-sample"),
            sample_size,
            sample_row.w,
        );
        let baseline = ui_baseline(app, sample_row, sample_size);
        frame.text(
            FontKind::Body,
            sample_size,
            sample_row.x,
            baseline,
            &sample,
            p.text,
            clip,
        );
    }
}
