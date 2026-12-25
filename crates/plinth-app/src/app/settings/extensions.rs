//! 实验性扩展与插件设置页状态、L0 能力同步与操作处理。

#![allow(
    clippy::disallowed_methods,
    reason = "extensions live in the local application configuration directory"
)]

use std::collections::BTreeMap;

use super::*;
use crate::keymap::{self, Custom};

#[cfg(not(target_arch = "wasm32"))]
mod desktop;

impl App {
    /// 桌面版需同时开启构建能力与用户开关。
    pub(crate) fn extensions_enabled(&self) -> bool {
        crate::extensions::AVAILABLE && self.config.experimental_extensions == Some(true)
    }

    /// 按当前开关与 `extensions-state.json` 同步扩展目录及全部 L0 能力。
    pub(crate) fn sync_extensions(&mut self) {
        self.settings.snapshots.invalidate_motion();
        self.desktop_reset_before_sync();
        if !self.extensions_enabled() {
            if matches!(
                self.settings.selected,
                Setting::ExtensionsDirectory | Setting::ExtensionsReload
            ) {
                self.settings.selected = Setting::ExperimentalExtensions;
                self.settings.scroll = 0.0;
            }
            self.extensions.deactivate();
            self.desktop_deactivate_extensions();
            self.theme.registry.set_extension_themes(Vec::new());
            self.theme.registry.set_style_overlays(Vec::new());
            self.apply_theme(self.theme.choice);
            plinth_i18n::clear_external_locale();
            crate::refresh_cjk_language();
            #[cfg(target_os = "macos")]
            crate::macos::refresh_menu_titles();
            self.reinstall_keymap();
            plinth_preview::markdown::math::set_macros(BTreeMap::new());
            self.preview.markdown.invalidate_math_caches();
            let _ = self.apply_fonts();
            self.request_redraw();
            return;
        }

        self.desktop_after_reload();
        if let Err(error) = self
            .extensions
            .reload(self.config.language.unwrap_or_default())
        {
            self.notify(NoticeKind::Error, error);
        }
        #[cfg(target_os = "macos")]
        crate::macos::refresh_menu_titles();
        crate::refresh_cjk_language();
        self.desktop_close_revoked_plugin_tabs();

        self.theme
            .registry
            .set_extension_themes(self.extensions.themes.clone());
        self.theme
            .registry
            .set_style_overlays(self.extensions.style_overlays.clone());
        self.apply_theme(self.theme.choice);

        self.reinstall_keymap();
        plinth_preview::markdown::math::set_macros(self.extensions.tex_macros.clone());
        self.preview.markdown.invalidate_math_caches();
        let _ = self.apply_fonts();
        self.settings_search_changed();
        self.request_redraw();
    }

    /// 重新扫描扩展目录并刷新各扩展贡献的 L0 资源。
    pub(in crate::app) fn reload_extensions(&mut self) {
        if self.extensions_enabled() {
            self.sync_extensions();
        }
    }

    pub(in crate::app) fn edit_extension_state(
        &mut self,
        edit: impl FnOnce(&mut plinth_ext::ExtensionsState),
    ) -> bool {
        self.desktop_edit_extension_state(edit)
    }

    /// 解析当前激活的扩展键位覆盖层（若开启且有效）。
    pub(in crate::app) fn active_extension_keymap_layer(&self) -> Option<Custom> {
        if !self.extensions_enabled() {
            return None;
        }
        let (_, km) = self.extensions.active_keymap()?;
        let (layer, _) = keymap::Custom::from_config(&km.shortcuts);
        Some(layer)
    }

    /// 返回「扩展 (Beta)」页几何布局，供命中检测与滚动计算共用。
    pub(crate) fn extensions_layout(
        &self,
        body: plinth_render::Rect,
    ) -> crate::layout::settings::extensions::ExtensionsLayout {
        let renderer = self.frame.renderer.as_ref();
        crate::layout::settings::extensions::compute(self, body, &mut |font, size, text| {
            renderer.map_or(0.0, |r| r.measure(font, size, text))
        })
    }

    /// 切换 `experimental.extensions` 开关并同步全量扩展能力。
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
    fn desktop_reset_before_sync(&mut self) {}
    fn desktop_deactivate_extensions(&mut self) {}
    fn desktop_after_reload(&mut self) {}
    fn desktop_close_revoked_plugin_tabs(&mut self) {}

    fn desktop_edit_extension_state(
        &mut self,
        edit: impl FnOnce(&mut plinth_ext::ExtensionsState),
    ) -> bool {
        edit(&mut self.extensions.state);
        true
    }
}
