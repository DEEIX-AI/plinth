//! 资源扩展设置页状态与同步（默认开启；可通过 `experimental.extensions = false` 显式停用）。

#![allow(
    clippy::disallowed_methods,
    reason = "extensions live in the local application configuration directory"
)]

use super::*;
use crate::extensions::PluginTemplate;

#[cfg(not(target_arch = "wasm32"))]
mod desktop;

impl App {
    /// 桌面端默认开启资源扩展。
    pub(crate) fn extensions_enabled(&self) -> bool {
        crate::extensions::AVAILABLE && self.config.experimental_extensions != Some(false)
    }

    /// 按当前开关与 `extensions-state.json` 同步扩展目录及全部资源能力。
    pub(crate) fn sync_extensions(&mut self) {
        let prev_theme = std::sync::Arc::clone(&self.theme.active);
        let prev_font_rev = self.font_rev;
        self.settings.snapshots.invalidate_motion();
        let enabled = self.extensions_enabled();
        if enabled {
            self.desktop_after_reload();
            if let Err(error) = self
                .extensions
                .reload(self.config.language.unwrap_or_default())
            {
                self.notify(NoticeKind::Error, error);
            }
        } else {
            if matches!(
                self.settings.selected,
                Setting::ExtensionsDirectory | Setting::ExtensionsReload
            ) {
                self.settings.selected = Setting::ExperimentalExtensions;
                self.settings.scroll = 0.0;
            }
            self.extensions.deactivate();
            self.desktop_deactivate_extensions();
            plinth_i18n::clear_external_locale();
        }
        #[cfg(target_os = "macos")]
        crate::macos::refresh_menu_titles();
        crate::refresh_cjk_language();

        self.sync_plugin_panel();
        self.refresh_plugin_commands();
        self.theme
            .registry
            .set_extension_themes(self.extensions.themes.clone());
        self.theme
            .registry
            .set_style_overlays(self.extensions.style_overlays.clone());
        self.apply_theme(self.theme.choice);

        // 先确定汉字字形所用的语言，再决定是否重载本窗口的字体。
        // 应用主题时可能已经重载。纯图标和模板变更应保留正文排版。
        if self.font_rev == prev_font_rev
            && (self.theme.active.fonts != prev_theme.fonts
                || !self.theme.active.fonts.assets.is_empty()
                || self.font_external_locale != plinth_i18n::external_locale())
        {
            let _ = self.apply_fonts();
        }
        if enabled {
            self.settings_search_changed();
        }
        self.request_redraw();
    }

    pub(in crate::app) fn reload_extensions(&mut self) {
        if self.extensions_enabled() {
            self.sync_extensions();
        }
    }

    pub(crate) fn plugin_templates(&self) -> &[PluginTemplate] {
        if self.extensions_enabled() {
            &self.extensions.templates
        } else {
            &[]
        }
    }

    pub(in crate::app) fn run_plugin_template(&mut self, command: &PluginTemplate) {
        self.apply_plugin_template(command, None);
    }

    pub(in crate::app) fn apply_plugin_template(
        &mut self,
        command: &PluginTemplate,
        panel_action: Option<(&str, usize)>,
    ) {
        if !self.extensions_enabled() || !self.can_insert_plugin_template() {
            self.notify(
                NoticeKind::Error,
                plinth_i18n::t!("plugin-template-unavailable"),
            );
            return;
        }
        match self.extensions.template_content(command, panel_action) {
            Ok(content) => self.insert_plugin_template(&content),
            Err(error) => self.notify(NoticeKind::Error, error),
        }
    }

    pub(in crate::app) fn edit_extension_state(
        &mut self,
        edit: impl FnOnce(&mut plinth_ext::ExtensionsState),
    ) -> bool {
        self.desktop_edit_extension_state(edit)
    }

    /// 返回「扩展」页几何布局，供命中检测与滚动计算共用。
    pub(crate) fn extensions_layout_in(
        &self,
        layout: &SettingsLayout,
    ) -> crate::layout::settings::extensions::ExtensionsLayout {
        self.extension_geometry(layout.body, layout.ext_search)
    }
    #[cfg(test)]
    pub(crate) fn extensions_layout(
        &self,
        body: plinth_render::Rect,
    ) -> crate::layout::settings::extensions::ExtensionsLayout {
        let layout = self.settings_layout();
        self.extension_geometry(body, layout.ext_search.filter(|_| layout.body == body))
    }
    fn extension_geometry(
        &self,
        body: plinth_render::Rect,
        search: Option<plinth_render::Rect>,
    ) -> crate::layout::settings::extensions::ExtensionsLayout {
        let renderer = self.frame.renderer.as_ref();
        crate::layout::settings::extensions::compute(self, body, search, &mut |font, size, text| {
            renderer.map_or(0.0, |r| r.measure(font, size, text))
        })
    }

    /// 切换 `experimental.extensions` 开关并同步资源扩展。
    pub(in crate::app) fn set_experimental_extensions(&mut self, on: bool) {
        if !on {
            self.advance_language_choice();
        }
        self.config.experimental_extensions = Some(on);
        self.sync_extensions();
    }
}

#[cfg(target_arch = "wasm32")]
impl App {
    fn desktop_deactivate_extensions(&mut self) {}
    fn desktop_after_reload(&mut self) {}

    fn desktop_edit_extension_state(
        &mut self,
        edit: impl FnOnce(&mut plinth_ext::ExtensionsState),
    ) -> bool {
        edit(&mut self.extensions.state);
        true
    }
}
