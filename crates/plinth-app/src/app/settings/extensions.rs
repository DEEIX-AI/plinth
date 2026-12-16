//! 实验性扩展与插件设置页状态、L0 能力同步与操作处理。

#![allow(
    clippy::disallowed_methods,
    reason = "extensions live in the local application configuration directory"
)]

use std::collections::BTreeMap;

#[cfg(not(target_arch = "wasm32"))]
use plinth_i18n::t;

use super::*;
#[cfg(not(target_arch = "wasm32"))]
use crate::extensions::Tier;
use crate::keymap::{self, Custom};

impl App {
    /// 是否启用本地扩展与插件体系（`v0.1.0` 默认构建未开启 `experimental-modules` 时一律关闭）。
    pub(crate) fn extensions_enabled(&self) -> bool {
        cfg!(feature = "experimental-modules") && self.config.experimental_extensions == Some(true)
    }

    /// 按当前开关与 `extensions-state.json` 同步扩展目录及全部 L0 能力。
    pub(crate) fn sync_extensions(&mut self) {
        self.settings.cache = None;
        #[cfg(not(target_arch = "wasm32"))]
        self.reset_plugin_runs();
        if !self.extensions_enabled() {
            #[cfg(not(target_arch = "wasm32"))]
            self.reset_catalog();
            self.extensions.deactivate();
            #[cfg(not(target_arch = "wasm32"))]
            self.close_revoked_plugin_tabs();
            self.themes.set_extension_themes(Vec::new());
            self.apply_theme(self.theme_choice);
            plinth_i18n::clear_external_locale();
            crate::refresh_cjk_language();
            self.reinstall_keymap();
            plinth_preview::markdown::math::set_macros(BTreeMap::new());
            self.preview.markdown.invalidate_math_caches();
            let _ = self.apply_fonts();
            self.request_redraw();
            return;
        }

        #[cfg(not(target_arch = "wasm32"))]
        self.extensions.ensure_watcher(self.link.proxy.as_ref());
        let previous = plinth_i18n::external_locale();
        self.extensions.reload();
        self.extensions
            .match_system_language(self.config.language.unwrap_or_default());
        let mut applied = false;
        if let Some((_, loc)) = self.extensions.active_localization() {
            let refs = loc
                .sources
                .iter()
                .map(|(name, text)| (name.as_str(), text.as_str()))
                .collect::<Vec<_>>();
            match plinth_i18n::set_external_locale(&loc.locale, &refs) {
                Ok(()) => applied = true,
                Err(error) => self.notify(NoticeKind::Error, error),
            }
        }
        if !applied {
            plinth_i18n::clear_external_locale();
        }
        crate::refresh_cjk_language();
        // JSON 插件自己的标题和命令名也要按新语言重新解析。
        if plinth_i18n::external_locale() != previous {
            self.extensions.reload();
            self.extensions
                .match_system_language(self.config.language.unwrap_or_default());
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.close_revoked_plugin_tabs();

        self.themes
            .set_extension_themes(self.extensions.themes.clone());
        self.apply_theme(self.theme_choice);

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
        #[cfg(target_arch = "wasm32")]
        edit(&mut self.extensions.state);
        #[cfg(not(target_arch = "wasm32"))]
        if !self
            .extensions
            .state_path()
            .is_some_and(|path| self.extensions.update_state(&path, edit))
        {
            self.sync_extensions();
            self.flash(t!("plugin-state-save-failed"));
            return false;
        }
        true
    }

    /// 切换第 `index` 个扩展的启用状态，带命令的插件单独审阅。
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn toggle_extension(&mut self, index: usize) {
        let Some(entry) = self.extensions.entries.get(index) else {
            return;
        };
        if !self.extensions_enabled() || !entry.is_valid() || !entry.platform_supported {
            return;
        }
        if entry.tier == Tier::L1 {
            #[cfg(not(target_arch = "wasm32"))]
            self.review_plugin(&entry.id.clone(), !entry.enabled);
            return;
        }
        let id = entry.id.clone();
        let next = !entry.enabled;
        if self.edit_extension_state(|state| state.set_enabled(&id, next)) {
            self.sync_extensions();
        }
    }

    /// 在系统文件管理器中打开本地扩展目录（不存在时先创建）。
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn open_extensions_dir(&mut self) {
        let Some(dir) = self.extensions.effective_dir() else {
            self.flash(t!(
                "settings-link-open-failed",
                error = "missing config directory"
            ));
            return;
        };
        let result =
            std::fs::create_dir_all(&dir).and_then(|()| crate::system::open_with_default_app(&dir));
        if let Err(error) = result {
            self.flash(t!("settings-link-open-failed", error = error.to_string()));
        }
    }

    /// 激活第 `index` 个扩展界面语言包。
    pub(in crate::app) fn set_external_locale(&mut self, index: usize) {
        let Some(loc) = self.extensions.localizations.get(index).cloned() else {
            return;
        };
        if !self.extensions_enabled() {
            return;
        }
        let refs = loc
            .sources
            .iter()
            .map(|(name, text)| (name.as_str(), text.as_str()))
            .collect::<Vec<_>>();
        if let Err(error) = plinth_i18n::check_language_pack(&loc.locale, &refs) {
            self.notify(NoticeKind::Error, error);
            return;
        }
        if self.edit_extension_state(|state| state.active_locale = Some(loc.key)) {
            self.sync_extensions();
        }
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
        self.config.experimental_extensions = Some(on);
        self.sync_extensions();
    }
}
