//! 扩展目录扫描、状态持久化（`extensions-state.json`）与 L0 能力汇入。

#![allow(
    clippy::disallowed_methods,
    reason = "extensions live in the local application configuration directory"
)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use plinth_ext::ExtensionsState;
pub(crate) use plinth_ext::Tier;
#[cfg(not(target_arch = "wasm32"))]
mod contributions;
#[cfg(not(target_arch = "wasm32"))]
mod desktop;
#[cfg(not(target_arch = "wasm32"))]
mod scan;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use desktop::{LocalCommand, ToolbarIcon};
use plinth_theme::Theme;

/// 扩展目录中扫描出的一条扩展条目（含有效 L0/L1 与损坏诊断）。
#[derive(Debug, Clone)]
#[cfg_attr(
    target_arch = "wasm32",
    expect(
        dead_code,
        reason = "package details are shown only in the desktop manager"
    )
)]
pub(crate) struct ExtensionEntry {
    pub(crate) managed: bool,
    pub(crate) permissions: Vec<String>,
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) version: String,
    pub(crate) author: String,
    pub(crate) description: String,
    pub(crate) tier: Tier,
    pub(crate) enabled: bool,
    pub(crate) platform_supported: bool,
    pub(crate) errors: Vec<String>,
    pub(crate) dir: PathBuf,
    /// 插件主要样式或配置文件的包内相对路径（用于从设置页直接打开编辑）。
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) primary_resource: Option<String>,
    /// 该插件贡献的主题 ID 列表（`theme.meta.id`）。
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) contributed_themes: Vec<String>,
    /// 该插件贡献的图标主题键列表（`IconPack::key`）。
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) contributed_icons: Vec<String>,
}

/// 来自已启用 L0 扩展的界面语言包。
#[derive(Debug, Clone)]
pub(crate) struct LoadedLocalizationEntry {
    pub(crate) key: String,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) locale: String,
    pub(crate) name: String,
    #[cfg(not(target_arch = "wasm32"))]
    sources: Vec<(String, String)>,
}

/// 来自已启用扩展的片段。
#[derive(Debug, Clone)]
pub(crate) struct LoadedSnippetEntry {
    pub(crate) extension_id: String,
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) keywords: Vec<String>,
    pub(crate) body: String,
    pub(crate) inline: bool,
    /// TOML 片段沿用 Markdown 语法。Winc 片段用空列表表示任意语言。
    pub(crate) scope: Option<Vec<String>>,
}

impl LoadedSnippetEntry {
    pub(crate) fn applies_to(&self, language: &str) -> bool {
        match &self.scope {
            None => language == "markdown",
            Some(scope) => scope.is_empty() || scope.iter().any(|id| id == language),
        }
    }
}

/// 来自已启用 L0 扩展的自定义键位方案。
#[derive(Debug, Clone)]
pub(crate) struct LoadedKeymapEntry {
    pub(crate) key: String,
    pub(crate) shortcuts: BTreeMap<String, Vec<String>>,
}

/// 应用级扩展注册表与状态管理器。
#[derive(Default)]
pub(crate) struct ExtensionRegistry {
    pub(crate) entries: Vec<ExtensionEntry>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) commands: Vec<LocalCommand>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) items: Vec<plinth_plugin::interface::Item>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) button_icons: BTreeMap<usize, ToolbarIcon>,
    pub(crate) toolbar: Vec<usize>,
    pub(crate) state: ExtensionsState,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) icon_packs: Vec<plinth_plugin::IconPack>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) backups: Vec<plinth_plugin::Backup>,
    pub(crate) themes: Vec<Arc<Theme>>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) theme_sources: BTreeMap<String, PathBuf>,
    pub(crate) style_overlays: Vec<plinth_theme::StyleOverlay>,
    pub(crate) localizations: Vec<LoadedLocalizationEntry>,
    automatic_locale: Option<usize>,
    pub(crate) snippets: Vec<LoadedSnippetEntry>,
    pub(crate) keymaps: Vec<LoadedKeymapEntry>,
    pub(crate) tex_macros: BTreeMap<String, String>,
    #[cfg(not(target_arch = "wasm32"))]
    _watcher: Option<notify::RecommendedWatcher>,
}

impl ExtensionRegistry {
    fn clear_assets(&mut self) {
        self.entries.clear();
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.commands.clear();
            self.items.clear();
            self.button_icons.clear();
            self.backups.clear();
            self.theme_sources.clear();
            self.icon_packs.clear();
        }
        self.toolbar.clear();
        self.themes.clear();
        self.style_overlays.clear();
        self.localizations.clear();
        self.automatic_locale = None;
        self.snippets.clear();
        self.keymaps.clear();
        self.tex_macros.clear();
    }

    /// 停用并清空已汇入的所有活跃扩展资源（当 Beta 开关关闭或禁用时调用）。
    pub(crate) fn deactivate(&mut self) {
        self.clear_assets();
        #[cfg(not(target_arch = "wasm32"))]
        {
            self._watcher = None;
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn reload(&mut self, _: plinth_i18n::LocaleChoice) -> Result<(), String> {
        self.deactivate();
        Ok(())
    }

    pub(crate) fn active_localization(&self) -> Option<(usize, &LoadedLocalizationEntry)> {
        if let Some(i) = self.automatic_locale {
            return self.localizations.get(i).map(|l| (i, l));
        }
        let key = self.state.active_locale.as_deref()?;
        self.localizations
            .iter()
            .enumerate()
            .find(|(_, item)| item.key == key)
    }

    pub(crate) fn active_keymap(&self) -> Option<(usize, &LoadedKeymapEntry)> {
        let key = self.state.active_keymap.as_deref()?;
        self.keymaps
            .iter()
            .enumerate()
            .find(|(_, item)| item.key == key)
    }

    pub(crate) fn active_localization_index(&self) -> Option<usize> {
        self.state.active_locale.as_ref()?;
        self.active_localization().map(|(i, _)| i)
    }
}
