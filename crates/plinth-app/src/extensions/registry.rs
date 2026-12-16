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
use plinth_ext::{LoadedExtension, Manifest, TargetOs};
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
    pub(crate) locale: String,
    pub(crate) name: String,
    pub(crate) sources: Vec<(String, String)>,
    pub(crate) partial: bool,
}

/// 来自已启用 L0 扩展的 Markdown 文档模板。
#[derive(Debug, Clone)]
pub(crate) struct LoadedTemplateEntry {
    pub(crate) extension_id: String,
    pub(crate) title: String,
    pub(crate) content: String,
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
    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub(crate) test_root: Option<PathBuf>,
    pub(crate) themes: Vec<Arc<Theme>>,
    pub(crate) localizations: Vec<LoadedLocalizationEntry>,
    automatic_locale: Option<usize>,
    pub(crate) templates: Vec<LoadedTemplateEntry>,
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
        #[cfg(test)]
        if let Some(root) = &self.test_root {
            return Some(root.clone());
        }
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
        self.icon_packs.clear();
        self.localizations.clear();
        self.automatic_locale = None;
        self.templates.clear();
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

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn state_path(&self) -> Option<PathBuf> {
        #[cfg(test)]
        if let Some(root) = &self.test_root {
            return Some(root.parent()?.join("extensions-state.json"));
        }
        plinth_config::files::extensions_state_path()
    }

    /// 从磁盘读取 `extensions-state.json`。
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn load_state(&mut self) {
        let Some(path) = self.state_path() else {
            self.state = ExtensionsState::default();
            return;
        };
        self.state = plinth_plugin::commands::read_state(&path).unwrap_or_default();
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

    /// 扫描扩展目录并加载所有已启用 L0 扩展的能力。
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn reload(&mut self) {
        self.load_state();
        if let Some(root) = self.effective_dir() {
            self.scan_dir(&root);
        } else {
            self.clear_assets();
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn reload(&mut self) {
        self.deactivate();
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn scan_dir(&mut self, root: &Path) {
        self.clear_assets();
        use std::fs;

        let Ok(read_dir) = fs::read_dir(root) else {
            return;
        };
        let mut dirs = Vec::new();
        for entry in read_dir.flatten() {
            let path = entry.path();
            if let Ok(meta) = fs::symlink_metadata(&path)
                && meta.is_dir()
                && !meta.file_type().is_symlink()
            {
                dirs.push(path);
            }
        }
        dirs.sort();
        self.backups = plinth_plugin::backups(root);

        for dir in dirs {
            let folder_id = dir
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_owned();
            if folder_id.starts_with('.') {
                continue;
            }
            if fs::symlink_metadata(dir.join("plugin.json")).is_ok() {
                self.collect_plugin(dir, folder_id);
                continue;
            }
            let (summary, diag) = plinth_ext::scan_manifest_only(&dir);
            let Some(summary) = summary else {
                let raw_manifest = try_read_raw_header(&dir);
                let (id, name, version, author, description) = match raw_manifest {
                    Some(m) => (m.id, m.name, m.version, m.author, m.description),
                    None => (
                        folder_id.clone(),
                        folder_id,
                        String::new(),
                        String::new(),
                        String::new(),
                    ),
                };
                self.entries.push(ExtensionEntry {
                    managed: false,
                    permissions: Vec::new(),
                    id,
                    name,
                    version,
                    author,
                    description,
                    tier: Tier::L0,
                    enabled: false,
                    platform_supported: true,
                    errors: if diag.errors.is_empty() {
                        vec!["invalid extension manifest".to_owned()]
                    } else {
                        diag.errors
                    },
                    dir,
                });
                continue;
            };

            let id = summary.manifest.id.clone();
            let platform_supported = TargetOs::matches_current(summary.manifest.os.as_deref());
            let mut enabled = match summary.tier {
                Tier::L0 => self.state.is_l0_enabled(&id),
                // L1 运行时将在后续 E2 阶段启用；E1 保持停用并标注提示。
                Tier::L1 => false,
            };
            if !platform_supported {
                enabled = false;
            }

            if summary.tier == Tier::L0 && enabled {
                let (loaded, load_diag) = plinth_ext::load_dir(&dir);
                let Some(loaded) = loaded else {
                    self.entries.push(ExtensionEntry {
                        managed: false,
                        permissions: Vec::new(),
                        id,
                        name: summary.manifest.name,
                        version: summary.manifest.version,
                        author: summary.manifest.author,
                        description: summary.manifest.description,
                        tier: summary.tier,
                        enabled: false,
                        platform_supported,
                        errors: load_diag.errors,
                        dir,
                    });
                    continue;
                };
                let theme_errors = self.collect_l0_assets(loaded);
                self.entries.push(ExtensionEntry {
                    managed: false,
                    permissions: Vec::new(),
                    id,
                    name: summary.manifest.name,
                    version: summary.manifest.version,
                    author: summary.manifest.author,
                    description: summary.manifest.description,
                    tier: summary.tier,
                    enabled: theme_errors.is_empty(),
                    platform_supported,
                    errors: theme_errors,
                    dir,
                });
            } else {
                self.entries.push(ExtensionEntry {
                    managed: false,
                    permissions: Vec::new(),
                    id,
                    name: summary.manifest.name,
                    version: summary.manifest.version,
                    author: summary.manifest.author,
                    description: summary.manifest.description,
                    tier: summary.tier,
                    enabled,
                    platform_supported,
                    errors: Vec::new(),
                    dir,
                });
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn collect_l0_assets(&mut self, loaded: LoadedExtension) -> Vec<String> {
        let ext_id = loaded.manifest.id.clone();
        let mut errors = Vec::new();

        let mut staged_themes = Vec::new();
        for theme_dir in &loaded.theme_dirs {
            let (theme, diag) = plinth_theme::load_dir(theme_dir);
            if let Some(theme) = theme {
                staged_themes.push(Arc::new(theme));
            } else if let Some(err) = diag.errors.first() {
                errors.push(format!("{}: {err}", theme_dir.display()));
            }
        }
        if !errors.is_empty() {
            return errors;
        }
        self.themes.extend(staged_themes);

        for loc in loaded.localizations {
            self.collect_language(&ext_id, loc, false);
        }

        for tpl in loaded.templates {
            self.templates.push(LoadedTemplateEntry {
                extension_id: ext_id.clone(),
                title: tpl.title,
                content: tpl.content,
            });
        }

        for snip in loaded.snippets {
            self.snippets.push(LoadedSnippetEntry {
                extension_id: ext_id.clone(),
                id: snip.id,
                title: snip.title,
                keywords: snip.keywords,
                body: snip.body,
                inline: snip.inline,
                scope: None,
            });
        }

        for km in loaded.keymaps {
            let key = format!("{ext_id}:{}", km.id);
            self.keymaps.push(LoadedKeymapEntry {
                key,
                shortcuts: km.file.shortcuts,
            });
        }

        for (macro_name, expansion) in loaded.manifest.contributes.tex_macros {
            self.tex_macros.insert(macro_name, expansion);
        }

        errors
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

    pub(crate) fn match_system_language(&mut self, choice: plinth_i18n::LocaleChoice) {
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
fn try_read_raw_header(dir: &Path) -> Option<Manifest> {
    let text = std::fs::read_to_string(dir.join("plinth-extension.toml")).ok()?;
    plinth_ext::parse_manifest(&text).ok()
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
impl ExtensionRegistry {
    fn collect_plugin(&mut self, dir: PathBuf, folder: String) {
        let mut entry = ExtensionEntry {
            managed: true,
            permissions: Vec::new(),
            name: folder.clone(),
            id: folder,
            version: String::new(),
            author: String::new(),
            description: String::new(),
            tier: Tier::L0,
            enabled: false,
            platform_supported: true,
            errors: Vec::new(),
            dir,
        };
        match plinth_plugin::inspect(&entry.dir) {
            Err(reason) => entry.errors.push(reason),
            Ok(package) => {
                entry.tier = package.tier();
                entry.permissions = package
                    .manifest
                    .permissions
                    .iter()
                    .map(|p| p.label())
                    .collect();
                entry.platform_supported = package.supported();
                let has_assets = package.has_assets();
                if package.manifest.id == entry.id
                    && let Some(hash) = &package.grant
                {
                    use plinth_config::plugin::ButtonIcon;
                    use plinth_plugin::interface::Place;
                    let schema =
                        std::rc::Rc::new(plinth_plugin::fields::Schema::new(&package.manifest));
                    if package.enabled(&self.state) {
                        for item in package.interface(self.commands.len(), &schema) {
                            if let Place::Button(_, Some(ButtonIcon::File(path))) = &item.place
                                && self.button_icons.len() < 128
                                && let Some(path) = path.to_str()
                                && let Ok(icon) = plinth_plugin::read_icon(&entry.dir, path)
                            {
                                self.button_icons
                                    .insert(self.items.len(), ToolbarIcon::new(icon));
                            }
                            self.items.push(item);
                        }
                    }
                    self.commands
                        .extend(package.actions().map(|(operation, c)| LocalCommand {
                            operation,
                            id: entry.id.clone(),
                            dir: entry.dir.clone(),
                            hash: hash.clone(),
                            command: c.clone(),
                            schema: schema.clone(),
                            target_file: None,
                        }));
                }
                let enabled = package.enabled(&self.state);
                let manifest = &package.manifest;
                entry.name = manifest.name.clone();
                entry.description = manifest.description.clone();
                if entry.description.is_empty() && has_assets {
                    let mut resources = Vec::new();
                    if !package.icons.is_empty() {
                        resources.push(plinth_i18n::t!("plugin-asset-icons"));
                    }
                    if !package.themes.is_empty() {
                        resources.push(plinth_i18n::t!("plugin-asset-themes"));
                    }
                    if !package.snippets.is_empty() {
                        resources.push(plinth_i18n::t!("plugin-asset-snippets"));
                    }
                    entry.description = resources.join(" · ");
                }
                for (loc, coverage) in &package.localizations {
                    if !entry.description.is_empty() {
                        entry.description.push_str(" · ");
                    }
                    if entry.name != loc.name {
                        entry.description.push_str(&loc.name);
                        entry.description.push_str(" · ");
                    }
                    entry.description.push_str(&plinth_i18n::t!(
                        "catalog-language-coverage",
                        translated = coverage.translated,
                        total = coverage.total
                    ));
                }
                entry.version = manifest.version.clone();
                if manifest.id != entry.id {
                    entry.errors.push(plinth_i18n::t!(
                        "plugin-directory-mismatch",
                        id = manifest.id.as_str()
                    ));
                } else if !manifest.compatible {
                    entry.errors.push(plinth_i18n::t!(
                        "plugin-incompatible",
                        range = manifest.winc.as_str()
                    ));
                } else if entry.tier == Tier::L0 && !has_assets {
                    entry
                        .errors
                        .push(plinth_i18n::t!("plugin-no-supported-assets").to_owned());
                } else if enabled {
                    self.items
                        .extend(package.snippet_items(self.snippets.len()));
                    self.themes.extend(package.themes.into_iter().map(Arc::new));
                    self.icon_packs.extend(package.icons);
                    for (loc, coverage) in package.localizations {
                        self.collect_language(&entry.id, loc, coverage.translated < coverage.total);
                    }
                    self.snippets
                        .extend(package.snippets.into_iter().map(|spec| LoadedSnippetEntry {
                            extension_id: entry.id.clone(),
                            id: spec.name.clone(),
                            title: spec.name,
                            keywords: spec.prefixes,
                            body: spec.body,
                            inline: false,
                            scope: Some(spec.scope),
                        }));
                    entry.enabled = true;
                }
            }
        }
        self.entries.push(entry);
    }
}
