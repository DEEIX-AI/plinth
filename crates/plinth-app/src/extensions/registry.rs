//! 扩展目录扫描、状态持久化（`extensions-state.json`）与 L0 能力汇入。

#![allow(
    clippy::disallowed_methods,
    reason = "extensions live in the local application configuration directory"
)]

use std::collections::BTreeMap;
#[cfg(all(feature = "experimental-modules", not(target_arch = "wasm32")))]
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;

#[cfg(feature = "experimental-modules")]
use plinth_ext::ExtensionsState;
#[cfg(feature = "experimental-modules")]
pub(crate) use plinth_ext::Tier;
#[cfg(all(feature = "experimental-modules", not(target_arch = "wasm32")))]
use plinth_ext::{LoadedExtension, Manifest, TargetOs};
use plinth_theme::Theme;

#[cfg(not(feature = "experimental-modules"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub(crate) enum Tier {
    L0,
    L1,
}

#[cfg(not(feature = "experimental-modules"))]
#[derive(Default)]
pub(crate) struct ExtensionsState {
    pub(crate) active_locale: Option<String>,
    pub(crate) active_keymap: Option<String>,
}

#[cfg(not(feature = "experimental-modules"))]
impl ExtensionsState {
    pub(crate) fn set_enabled(&mut self, _id: &str, _enabled: bool) {}
}

/// 扩展目录中扫描出的一条扩展条目（含有效 L0/L1 与损坏诊断）。
#[derive(Debug, Clone)]
pub(crate) struct ExtensionEntry {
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
}

/// 来自已启用 L0 扩展的 Markdown 文档模板。
#[derive(Debug, Clone)]
pub(crate) struct LoadedTemplateEntry {
    pub(crate) extension_id: String,
    pub(crate) title: String,
    pub(crate) content: String,
}

/// 来自已启用 L0 扩展的 `/` 斜杠片段。
#[derive(Debug, Clone)]
pub(crate) struct LoadedSnippetEntry {
    pub(crate) extension_id: String,
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) keywords: Vec<String>,
    pub(crate) body: String,
    pub(crate) inline: bool,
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
    pub(crate) state: ExtensionsState,
    pub(crate) themes: Vec<Arc<Theme>>,
    pub(crate) localizations: Vec<LoadedLocalizationEntry>,
    pub(crate) templates: Vec<LoadedTemplateEntry>,
    pub(crate) snippets: Vec<LoadedSnippetEntry>,
    pub(crate) keymaps: Vec<LoadedKeymapEntry>,
    pub(crate) tex_macros: BTreeMap<String, String>,
    #[cfg(all(feature = "experimental-modules", not(target_arch = "wasm32")))]
    _watcher: Option<notify::RecommendedWatcher>,
}

#[cfg(not(feature = "experimental-modules"))]
impl ExtensionRegistry {
    pub(crate) fn effective_dir(&self) -> Option<PathBuf> {
        plinth_config::files::extensions_dir()
    }

    /// 停用并清空已汇入的所有活跃扩展资源（当 Beta 开关关闭或禁用时调用）。
    pub(crate) fn deactivate(&mut self) {
        self.entries.clear();
        self.themes.clear();
        self.localizations.clear();
        self.templates.clear();
        self.snippets.clear();
        self.keymaps.clear();
        self.tex_macros.clear();
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn ensure_watcher(&mut self, _proxy: Option<&crate::plinth::WindowProxy>) {}

    /// 原子保存 `extensions-state.json`（未启用实验扩展模块时为无操作）。
    pub(crate) fn save_state(&self) {}

    /// 扫描扩展目录并加载所有已启用 L0 扩展的能力（未启用实验扩展模块时清空）。
    pub(crate) fn reload(&mut self) {
        self.deactivate();
    }

    pub(crate) fn active_localization(&self) -> Option<(usize, &LoadedLocalizationEntry)> {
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
        self.active_localization().map(|(i, _)| i)
    }
}

#[cfg(feature = "experimental-modules")]
impl ExtensionRegistry {
    pub(crate) fn effective_dir(&self) -> Option<PathBuf> {
        plinth_config::files::extensions_dir()
    }

    /// 停用并清空已汇入的所有活跃扩展资源（当 Beta 开关关闭或禁用时调用）。
    pub(crate) fn deactivate(&mut self) {
        self.entries.clear();
        self.themes.clear();
        self.localizations.clear();
        self.templates.clear();
        self.snippets.clear();
        self.keymaps.clear();
        self.tex_macros.clear();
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
    pub(crate) fn load_state(&mut self) {
        let Some(path) = plinth_config::files::extensions_state_path() else {
            self.state = ExtensionsState::default();
            return;
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => self.state = ExtensionsState::parse(&text),
            Err(_) => self.state = ExtensionsState::default(),
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn load_state(&mut self) {
        self.state = ExtensionsState::default();
    }

    /// 原子保存 `extensions-state.json`。
    pub(crate) fn save_state(&self) {
        let Some(path) = plinth_config::files::extensions_state_path() else {
            return;
        };
        if let Ok(json) = self.state.to_json_pretty() {
            let _ = plinth_config::files::write_atomic_bytes(&path, json.as_bytes());
        }
    }

    /// 扫描扩展目录并加载所有已启用 L0 扩展的能力。
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn reload(&mut self) {
        self.load_state();
        self.entries.clear();
        self.themes.clear();
        self.localizations.clear();
        self.templates.clear();
        self.snippets.clear();
        self.keymaps.clear();
        self.tex_macros.clear();

        let Some(root) = self.effective_dir() else {
            return;
        };
        self.scan_dir(&root);
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn reload(&mut self) {
        self.deactivate();
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn scan_dir(&mut self, root: &Path) {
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

        for dir in dirs {
            let folder_id = dir
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_owned();
            if folder_id.starts_with('.') {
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
            let key = format!("{ext_id}:{}", loc.locale);
            self.localizations.push(LoadedLocalizationEntry {
                key,
                locale: loc.locale,
                name: loc.name,
                sources: loc.sources,
            });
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

    pub(crate) fn active_localization(&self) -> Option<(usize, &LoadedLocalizationEntry)> {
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
        self.active_localization().map(|(i, _)| i)
    }
}

#[cfg(all(feature = "experimental-modules", not(target_arch = "wasm32")))]
fn try_read_raw_header(dir: &Path) -> Option<Manifest> {
    let text = std::fs::read_to_string(dir.join("plinth-extension.toml")).ok()?;
    plinth_ext::parse_manifest(&text).ok()
}

#[cfg(all(feature = "experimental-modules", not(target_arch = "wasm32")))]
fn watch(root: PathBuf, proxy: crate::plinth::WindowProxy) -> Option<notify::RecommendedWatcher> {
    use notify::{Event, RecursiveMode, Watcher};
    use std::{sync::mpsc, time::Duration};

    let (send, receive) = mpsc::sync_channel(1);
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
        if event.is_err() || event.is_ok_and(|event| !event.kind.is_access()) {
            let _ = send.try_send(());
        }
    })
    .ok()?;
    watcher.watch(&root, RecursiveMode::Recursive).ok()?;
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
