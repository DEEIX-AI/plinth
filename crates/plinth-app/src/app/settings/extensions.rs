//! 实验性扩展与插件设置页状态、L0 能力同步与操作处理。

#![allow(
    clippy::disallowed_methods,
    reason = "extensions live in the local application configuration directory"
)]

use std::collections::BTreeMap;

use plinth_ext::Tier;
use plinth_i18n::t;

use super::*;
use crate::keymap::{self, Custom, Preset};

impl App {
    /// 是否启用实验性扩展与插件体系（Beta），默认关闭。
    pub(crate) fn extensions_enabled(&self) -> bool {
        cfg!(feature = "experimental-modules") && self.config.experimental_extensions == Some(true)
    }

    /// 按当前开关与 `extensions-state.json` 同步扩展目录及全部 L0 能力。
    pub(crate) fn sync_extensions(&mut self) {
        if !self.extensions_enabled() {
            self.extensions.deactivate();
            self.themes.set_extension_themes(Vec::new());
            self.apply_theme(self.theme_choice);
            plinth_i18n::clear_external_locale();
            self.reinstall_keymap();
            plinth_preview::markdown::math::set_macros(BTreeMap::new());
            self.preview.markdown.invalidate_math_caches();
            let _ = self.apply_fonts();
            self.request_redraw();
            return;
        }

        #[cfg(not(target_arch = "wasm32"))]
        self.extensions.ensure_watcher(self.link.proxy.as_ref());
        self.extensions.reload();

        self.themes
            .set_extension_themes(self.extensions.themes.clone());
        self.apply_theme(self.theme_choice);

        let locale_applied = if let Some((_, loc)) = self.extensions.active_localization() {
            let refs: Vec<(&str, &str)> = loc
                .sources
                .iter()
                .map(|(name, text)| (name.as_str(), text.as_str()))
                .collect();
            plinth_i18n::set_external_locale(&loc.locale, &refs).is_ok()
        } else {
            false
        };
        if !locale_applied {
            plinth_i18n::clear_external_locale();
        }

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

    /// 切换第 `index` 个扩展的启用状态（E1 仅支持启停无错误的 L0 扩展）。
    pub(in crate::app) fn toggle_extension(&mut self, index: usize) {
        let Some(entry) = self.extensions.entries.get(index) else {
            return;
        };
        if entry.tier != Tier::L0 || !entry.is_valid() || !entry.platform_supported {
            return;
        }
        let id = entry.id.clone();
        let next = !entry.enabled;
        self.extensions.state.set_enabled(&id, next);
        self.extensions.save_state();
        self.sync_extensions();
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
        let refs: Vec<(&str, &str)> = loc
            .sources
            .iter()
            .map(|(name, text)| (name.as_str(), text.as_str()))
            .collect();
        match plinth_i18n::set_external_locale(&loc.locale, &refs) {
            Ok(()) => {
                self.extensions.state.active_locale = Some(loc.key);
                self.extensions.save_state();
                let _ = self.apply_fonts();
                self.settings_search_changed();
                self.request_redraw();
            }
            Err(error) => {
                self.notify(NoticeKind::Error, error);
            }
        }
    }

    /// 激活第 `index` 个扩展自定义键位方案。
    pub(in crate::app) fn set_extension_keymap(&mut self, index: usize) {
        let Some(km) = self.extensions.keymaps.get(index).cloned() else {
            return;
        };
        self.extensions.state.active_keymap = Some(km.key);
        self.extensions.save_state();
        self.reinstall_keymap();
    }

    /// 解析当前激活的扩展键位覆盖层（若开启且有效）。
    pub(in crate::app) fn active_extension_keymap_layer(&self) -> Option<(Preset, Custom, String)> {
        if !self.extensions_enabled() {
            return None;
        }
        let (_, km) = self.extensions.active_keymap()?;
        let base = km
            .base
            .as_deref()
            .and_then(Preset::from_key)
            .unwrap_or_else(|| {
                self.config
                    .keymap
                    .as_deref()
                    .and_then(Preset::from_key)
                    .unwrap_or_default()
            });
        let (layer, _) = keymap::Custom::from_config(&km.shortcuts);
        Some((base, layer, km.title.clone()))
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

    /// 切换 `experimental.extensions` 开关并处理停用回退与全量能力同步。
    pub(in crate::app) fn set_experimental_extensions(&mut self, on: bool) {
        self.config.experimental_extensions = Some(on);
        if !on
            && self.settings.open
            && self.settings.selected.page() == Some(crate::layout::SettingsPage::Extensions)
        {
            self.settings_show_page(crate::layout::SettingsPage::General);
        }
        self.sync_extensions();
    }
}
