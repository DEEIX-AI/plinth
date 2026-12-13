//! 外观设置页「主题」顶栏按钮（随机主题 / 保存 / 还原）绘制。

use plinth_i18n::t;
use plinth_render::Frame;

use super::*;
use crate::layout::{SettingsLayout, SettingsPage, SettingsPart};

pub(super) fn draw(app: &App, frame: &mut Frame<'_>, layout: &SettingsLayout) {
    if layout.page != SettingsPage::Appearance || layout.searching {
        return;
    }
    let clip = layout.body;
    let bar = &layout.theme_bar;
    if bar.shuffle.w <= 0.0 || bar.shuffle.bottom() < clip.y || bar.shuffle.y > clip.bottom() {
        return;
    }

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
    super::widgets::button(
        app,
        frame,
        bar.studio,
        t!("settings-theme-studio-btn"),
        ButtonRole::Normal,
        true,
        app.settings.hover == Some(SettingsPart::ThemeStudioOpen),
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
