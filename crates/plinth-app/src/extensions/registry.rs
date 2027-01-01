//! 扩展目录扫描、状态持久化（`extensions-state.json`）与资源汇入。

#![allow(
    clippy::disallowed_methods,
    reason = "extensions live in the local application configuration directory"
)]

#[cfg(not(target_arch = "wasm32"))]
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use plinth_ext::ExtensionsState;
#[cfg(not(target_arch = "wasm32"))]
mod desktop;
use plinth_theme::Theme;

/// An installed command descriptor. Template text is read only when invoked.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PluginTemplate {
    pub(crate) plugin_id: String,
    pub(crate) plugin_name: String,
    pub(crate) id: String,
    pub(crate) title: String,
    qualified_title: Option<String>,
    version: String,
    path: PathBuf,
}

impl PluginTemplate {
    /// Both surfaces share the display label. Revalidation compares the original title.
    pub(crate) fn label(&self) -> &str {
        self.qualified_title.as_deref().unwrap_or(&self.title)
    }
}

/// 面板内的一个具名模板动作分组（`range` 指向 `PluginPanel::actions` 中的连续切片）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PluginPanelGroup {
    pub(crate) title: String,
    pub(crate) icon: Option<crate::icons::UiIcon>,
    pub(crate) range: std::ops::Range<usize>,
}

/// A native panel lists only templates owned by the same extension.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PluginPanel {
    pub(crate) tool_id: String,
    pub(crate) plugin_id: String,
    pub(crate) plugin_name: String,
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) description: String,
    pub(crate) ungrouped_len: usize,
    pub(crate) groups: Vec<PluginPanelGroup>,
    pub(crate) actions: Vec<PluginTemplate>,
}

/// 扩展目录中扫描出的一条资源扩展条目（含有效与损坏诊断）。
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
    pub(crate) legacy_language: bool,
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) version: String,
    pub(crate) author: String,
    pub(crate) description: String,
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
    /// Installed filters also include disabled packages that register no live commands.
    pub(crate) has_templates: bool,
}

/// 来自已启用扩展的界面语言包。
#[derive(Debug, Clone)]
pub(crate) struct LoadedLocalizationEntry {
    pub(crate) key: String,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) locale: String,
    pub(crate) name: String,
    #[cfg(not(target_arch = "wasm32"))]
    sources: Vec<(String, String)>,
}

/// 应用级资源扩展注册表与状态管理器。
#[derive(Default)]
pub(crate) struct ExtensionRegistry {
    pub(crate) entries: Vec<ExtensionEntry>,
    pub(crate) templates: Vec<PluginTemplate>,
    pub(crate) panels: Vec<PluginPanel>,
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
    #[cfg(not(target_arch = "wasm32"))]
    _watcher: Option<notify::RecommendedWatcher>,
}

impl ExtensionRegistry {
    fn clear_assets(&mut self) {
        self.entries.clear();
        self.templates.clear();
        self.panels.clear();
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.backups.clear();
            self.theme_sources.clear();
            self.icon_packs.clear();
        }
        self.themes.clear();
        self.style_overlays.clear();
        self.localizations.clear();
        self.automatic_locale = None;
    }

    /// 停用并清空已汇入的所有活跃扩展资源。
    pub(crate) fn deactivate(&mut self) {
        self.clear_assets();
        #[cfg(not(target_arch = "wasm32"))]
        {
            self._watcher = None;
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn template_content(
        &self,
        _: &PluginTemplate,
        _: Option<(&str, usize)>,
    ) -> Result<String, String> {
        Err(plinth_i18n::t!("plugin-template-unavailable").to_owned())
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

    pub(crate) fn active_localization_index(&self) -> Option<usize> {
        self.state.active_locale.as_ref()?;
        self.active_localization().map(|(i, _)| i)
    }
}
