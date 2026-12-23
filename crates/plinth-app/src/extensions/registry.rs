//! 扩展目录扫描、状态持久化（`extensions-state.json`）与 L0 能力汇入。

#![allow(
    clippy::disallowed_methods,
    reason = "extensions live in the local application configuration directory"
)]

use std::collections::BTreeMap;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;

use plinth_ext::ExtensionsState;
pub(crate) use plinth_ext::Tier;
#[cfg(not(target_arch = "wasm32"))]
mod contributions;
#[cfg(not(target_arch = "wasm32"))]
mod scan;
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

#[cfg(not(target_arch = "wasm32"))]
impl ExtensionEntry {
    pub(crate) fn is_valid(&self) -> bool {
        self.errors.is_empty()
    }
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
    #[allow(dead_code)]
    pub(crate) partial: bool,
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

/// 已校验且当前宿主支持的手动命令。未启用的条目只供授权页查看。
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LocalCommand {
    pub operation: plinth_plugin::tools::Operation,
    pub id: String,
    pub dir: PathBuf,
    pub hash: String,
    pub command: plinth_config::plugin::Command,
    pub schema: std::rc::Rc<plinth_plugin::fields::Schema>,
    pub target_file: Option<PathBuf>,
}

/// Winc 的单色工具栏 SVG 常以全黑描边。扫描时生成明暗两份图标，保留彩色图像的原色。
#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct ToolbarIcon {
    light: plinth_preview::image::Pixels,
    dark: Option<plinth_preview::image::Pixels>,
}
#[cfg(not(target_arch = "wasm32"))]
impl ToolbarIcon {
    fn new(mut light: plinth_preview::image::Pixels) -> Self {
        let mut visible = light.rgba.as_chunks::<4>().0.iter().filter(|px| px[3] != 0);
        let monochrome = visible.next().is_some_and(|first| {
            (first[..3] == [0, 0, 0] || first[..3] == [255, 255, 255])
                && visible.all(|px| px[..3] == first[..3])
        });
        let dark = monochrome.then(|| {
            let mut dark = light.clone();
            for px in light.rgba.as_chunks_mut::<4>().0 {
                px[..3].fill(80)
            }
            for px in dark.rgba.as_chunks_mut::<4>().0 {
                px[..3].fill(208)
            }
            dark
        });
        Self { light, dark }
    }
    pub(crate) fn pixels(&self, dark: bool) -> &plinth_preview::image::Pixels {
        if dark {
            self.dark.as_ref().unwrap_or(&self.light)
        } else {
            &self.light
        }
    }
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
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn supports_process(&self, id: &str) -> bool {
        self.commands.iter().any(|x| x.id == id)
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn effective_dir(&self) -> Option<PathBuf> {
        plinth_config::files::extensions_dir()
    }

    fn clear_assets(&mut self) {
        self.entries.clear();
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.commands.clear();
            self.items.clear();
            self.button_icons.clear();
            self.backups.clear();
        }
        self.toolbar.clear();
        self.themes.clear();
        #[cfg(not(target_arch = "wasm32"))]
        self.theme_sources.clear();
        self.style_overlays.clear();
        #[cfg(not(target_arch = "wasm32"))]
        self.icon_packs.clear();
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

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn ensure_watcher(&mut self, proxy: Option<&crate::plinth::WindowProxy>) {
        if self._watcher.is_some() {
            return;
        }
        let Some(proxy) = proxy else {
            return;
        };
        let Some(root) = self.effective_dir() else {
            return;
        };
        if std::fs::create_dir_all(&root).is_err() {
            return;
        }
        self._watcher = watch(root, proxy.clone());
    }

    /// 从磁盘读取 `extensions-state.json`。
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn saved_state() -> ExtensionsState {
        plinth_config::files::extensions_state_path()
            .and_then(|path| plinth_plugin::commands::read_state(&path).ok())
            .unwrap_or_default()
    }

    /// 仅用当前窗口实际读过的快照提交更改，不能用旧窗口覆盖新配置。
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn update_state(
        &mut self,
        path: &Path,
        edit: impl FnOnce(&mut ExtensionsState),
    ) -> bool {
        let mut next = self.state.clone();
        edit(&mut next);
        if !matches!(
            plinth_plugin::commands::save_state(path, &self.state, &next),
            Ok(true)
        ) {
            return false;
        }
        self.state = next;
        true
    }

    /// 先读取资源，再选定宿主语言，最后解析清单标题并注册命令。每次刷新只扫描一次目录。
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn reload(&mut self, choice: plinth_i18n::LocaleChoice) -> Result<(), String> {
        self.state = Self::saved_state();
        let pending = if let Some(root) = self.effective_dir() {
            self.scan_assets(&root)
        } else {
            self.clear_assets();
            Vec::new()
        };
        self.match_system_language(choice);
        let result = self.apply_language();
        self.register_plugins(pending);
        result
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn reload(&mut self, _: plinth_i18n::LocaleChoice) -> Result<(), String> {
        self.deactivate();
        Ok(())
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn apply_language(&self) -> Result<(), String> {
        if let Some((_, loc)) = self.active_localization() {
            let refs = loc
                .sources
                .iter()
                .map(|(name, text)| (name.as_str(), text.as_str()))
                .collect::<Vec<_>>();
            if let Err(error) = plinth_i18n::set_external_locale(&loc.locale, &refs) {
                plinth_i18n::clear_external_locale();
                return Err(error);
            }
        } else {
            plinth_i18n::clear_external_locale();
        }
        Ok(())
    }

    #[cfg(all(test, unix, feature = "experimental-modules"))]
    pub(crate) fn scan_dir(&mut self, root: &Path) {
        let pending = self.scan_assets(root);
        self.register_plugins(pending);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn enabled_resource(&self, id: &str) -> bool {
        if super::RESOURCES_ONLY {
            self.state.enabled.get(id) == Some(&true)
        } else {
            self.state.is_l0_enabled(id)
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn collect_language(&mut self, id: &str, loc: plinth_ext::LoadedLocalization, partial: bool) {
        self.localizations.push(LoadedLocalizationEntry {
            partial,
            key: format!("{id}:{}", loc.locale),
            locale: loc.locale,
            name: loc.name,
            sources: loc.sources,
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn match_system_language(&mut self, choice: plinth_i18n::LocaleChoice) {
        self.automatic_locale = if choice == plinth_i18n::LocaleChoice::Auto
            && self.state.active_locale.is_none()
            && !self.localizations.is_empty()
        {
            let tags = self
                .localizations
                .iter()
                .map(|l| l.locale.as_str())
                .collect::<Vec<_>>();
            plinth_i18n::Locale::system_pack(&tags)
        } else {
            None
        };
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

#[cfg(not(target_arch = "wasm32"))]
fn affects_extensions(root: &Path, path: &Path) -> bool {
    // A preview, Git clone or archived version lives in a hidden directory. Only
    // publishing a visible package or changing grants should interrupt other windows.
    path == root.with_file_name("extensions-state.json")
        || path.strip_prefix(root).is_ok_and(|relative| {
            relative
                .components()
                .next()
                .is_none_or(|component| !component.as_os_str().as_encoded_bytes().starts_with(b"."))
        })
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn reload_for_published_packages_and_grants_only() {
    let root = Path::new("config/extensions");
    let reload = |path| affects_extensions(root, Path::new(path));
    assert!(reload("config/extensions"));
    assert!(reload("config/extensions/example.paper/plugin.json"));
    assert!(reload("config/extensions-state.json"));
    assert!(!reload(
        "config/extensions/.install-7-0/repository/plugin.json"
    ));
    assert!(!reload("config/extensions/.removed-7-1/example.paper"));
    assert!(!reload("config/extensions.packages.lock"));
}

#[cfg(not(target_arch = "wasm32"))]
fn watch(root: PathBuf, proxy: crate::plinth::WindowProxy) -> Option<notify::RecommendedWatcher> {
    use notify::{Event, RecursiveMode, Watcher};
    use std::{sync::mpsc, time::Duration};

    let (send, receive) = mpsc::sync_channel(1);
    // 启停状态在 extensions/ 外原子替换。其它窗口也必须重新加载，父目录
    // 的其余事件（例如保存 config.json）则不应触发扩展扫描。
    let watched = root.clone();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
        if event.is_err()
            || event.is_ok_and(|event| {
                !event.kind.is_access()
                    && event
                        .paths
                        .iter()
                        .any(|path| affects_extensions(&watched, path))
            })
        {
            let _ = send.try_send(());
        }
    })
    .ok()?;
    watcher.watch(&root, RecursiveMode::Recursive).ok()?;
    if let Some(parent) = root.parent() {
        let _ = watcher.watch(parent, RecursiveMode::NonRecursive);
    }
    std::thread::Builder::new()
        .name("plinth-extensions".to_owned())
        .spawn(move || {
            while receive.recv().is_ok() {
                while receive.recv_timeout(Duration::from_millis(150)).is_ok() {}
                if proxy
                    .send_event(crate::app::UserEvent::ExtensionFilesChanged)
                    .is_err()
                {
                    break;
                }
            }
        })
        .ok()?;
    Some(watcher)
}

#[cfg(not(target_arch = "wasm32"))]
struct PendingPlugin {
    dir: PathBuf,
    folder: String,
    scanned: Result<plinth_plugin::ScannedPackage, String>,
}
