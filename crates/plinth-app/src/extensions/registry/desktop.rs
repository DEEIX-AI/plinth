//! 桌面端资源扩展注册、目录监听、语言包加载与状态持久化。

mod contributions;
mod scan;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use super::{ExtensionEntry, ExtensionRegistry, LoadedLocalizationEntry, PluginTemplate};

pub(super) struct PendingPlugin {
    pub(super) dir: PathBuf,
    pub(super) folder: String,
    pub(super) scanned: Result<plinth_plugin::ScannedPackage, String>,
}

impl ExtensionEntry {
    pub(crate) fn can_update_to(&self, release: &plinth_plugin::catalog::Release) -> bool {
        self.managed
            && self.id == release.id
            && release.compatible()
            && release.is_update_for(&self.version, self.legacy_language)
    }

    /// A broken package may lose activation, but cannot gain it.
    pub(crate) fn toggle_value(&self, state: &plinth_ext::ExtensionsState) -> Option<bool> {
        let enabled = state.is_enabled(&self.id);
        (enabled || (self.is_valid() && self.platform_supported)).then_some(enabled)
    }

    pub(crate) fn is_valid(&self) -> bool {
        self.errors.is_empty()
    }
}

impl ExtensionRegistry {
    /// Another window can disable or replace the package before the watcher fires.
    pub(crate) fn template_content(
        &self,
        command: &PluginTemplate,
        panel_action: Option<(&str, usize)>,
    ) -> Result<String, String> {
        let stale = || plinth_i18n::t!("plugin-template-stale").to_owned();
        let state = Self::read_state()
            .map_err(|_| plinth_i18n::t!("plugin-state-read-failed").to_owned())?;
        if !state.is_enabled(&command.plugin_id) || !self.templates.contains(command) {
            return Err(stale());
        }
        let root = self
            .effective_dir()
            .ok_or_else(stale)?
            .join(&command.plugin_id);
        let package = plinth_plugin::scan(&root).map_err(|_| stale())?;
        package.check_resources()?;
        let manifest = package.resolve_current().manifest;
        if manifest.id != command.plugin_id
            || manifest.version != command.version
            || panel_action.is_some_and(|(id, row)| {
                !manifest.panels.iter().any(|p| {
                    p.id == id
                        && p.effective_actions().get(row).copied() == Some(command.id.as_str())
                })
            })
            || !manifest.templates.iter().any(|item| {
                item.id == command.id && item.path == command.path && item.title == command.title
            })
        {
            return Err(stale());
        }
        plinth_plugin::read_template(&root, &command.path)
    }

    pub(crate) fn effective_dir(&self) -> Option<PathBuf> {
        plinth_config::files::extensions_dir()
    }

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

    fn read_state() -> std::io::Result<plinth_ext::ExtensionsState> {
        let Some(path) = plinth_config::files::extensions_state_path() else {
            return Ok(Default::default());
        };
        plinth_plugin::state::read_state(&path)
    }

    /// 语言包安装只需当前选择的快照，保存时仍会复核原文件。
    pub(crate) fn saved_state() -> plinth_ext::ExtensionsState {
        Self::read_state().unwrap_or_default()
    }

    /// 仅用当前窗口实际读过的快照提交更改，不能用旧窗口覆盖新配置。
    pub(crate) fn update_state(
        &mut self,
        path: &Path,
        edit: impl FnOnce(&mut plinth_ext::ExtensionsState),
    ) -> bool {
        let mut next = self.state.clone();
        edit(&mut next);
        if !matches!(
            plinth_plugin::state::save_state(path, &self.state, &next),
            Ok(true)
        ) {
            return false;
        }
        self.state = next;
        true
    }

    /// 先读取资源，再选定宿主语言，最后解析清单标题并注册资源。每次刷新只扫描一次目录。
    pub(crate) fn reload(&mut self, choice: plinth_i18n::LocaleChoice) -> Result<(), String> {
        // 读取失败时仍列出已安装的扩展，但不能沿用上一次加载的启用状态。
        let state = Self::read_state();
        let unreadable = state.is_err();
        self.state = state.unwrap_or_default();
        let pending = if let Some(root) = self.effective_dir() {
            self.scan_assets(&root)
        } else {
            self.clear_assets();
            Vec::new()
        };
        self.match_system_language(choice);
        let result = self.apply_language();
        self.register_plugins(pending);
        if unreadable {
            return Err(plinth_i18n::t!("plugin-state-read-failed").to_owned());
        }
        result
    }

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

    #[cfg(test)]
    pub(crate) fn scan_dir(&mut self, root: &Path) {
        let pending = self.scan_assets(root);
        self.register_plugins(pending);
    }

    pub(super) fn collect_language(&mut self, id: &str, loc: plinth_ext::LoadedLocalization) {
        self.localizations.push(LoadedLocalizationEntry {
            key: format!("{id}:{}", loc.locale),
            locale: loc.locale,
            name: loc.name,
            sources: loc.sources,
        });
    }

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
}

fn affects_extensions(root: &Path, path: &Path) -> bool {
    path == root.with_file_name("extensions-state.json")
        || path.strip_prefix(root).is_ok_and(|relative| {
            relative
                .components()
                .next()
                .is_none_or(|component| !component.as_os_str().as_encoded_bytes().starts_with(b"."))
        })
}

fn subscribe(root: &Path) -> Option<(notify::RecommendedWatcher, std::sync::mpsc::Receiver<()>)> {
    use notify::{Event, RecursiveMode, Watcher};
    use std::sync::mpsc;

    let (send, receive) = mpsc::sync_channel(1);
    // Resolve the root once. Renames and removals may arrive after the event path has gone.
    let root = plinth_config::files::canonicalize(root).ok()?;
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
        watcher.watch(parent, RecursiveMode::NonRecursive).ok()?;
    }
    Some((watcher, receive))
}

fn watch(root: PathBuf, proxy: crate::plinth::WindowProxy) -> Option<notify::RecommendedWatcher> {
    use std::time::Duration;
    let (watcher, receive) = subscribe(&root)?;
    std::thread::Builder::new()
        .name("plinth-extensions".to_owned())
        .spawn(move || {
            while receive.recv().is_ok() {
                while receive.recv_timeout(Duration::from_millis(150)).is_ok() {}
                if proxy
                    .send_event(crate::app::PluginEvent::FilesChanged.into())
                    .is_err()
                {
                    break;
                }
            }
        })
        .ok()?;
    Some(watcher)
}

#[cfg(all(test, unix))]
#[test]
fn watcher_matches_real_paths_for_an_aliased_config_directory() {
    let folder = tempfile::tempdir().unwrap();
    let real = folder.path().canonicalize().unwrap().join("real");
    std::fs::create_dir_all(real.join("extensions")).unwrap();
    let alias = folder.path().join("alias");
    std::os::unix::fs::symlink(&real, &alias).unwrap();
    for dir in [&real, &alias] {
        let (_watcher, changes) = subscribe(&dir.join("extensions")).unwrap();
        let wait = || {
            changes
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap()
        };
        let path = real.join("extensions-state.json");
        let before = plinth_plugin::state::read_state(&path).unwrap();
        let mut next = before.clone();
        next.set_enabled("author.notes", !before.is_enabled("author.notes"));
        assert!(plinth_plugin::state::save_state(&path, &before, &next).unwrap());
        wait();
        let (_watcher, changes) = subscribe(&dir.join("extensions")).unwrap();
        let staging = real.join("extensions/.stage");
        std::fs::create_dir(&staging).unwrap();
        std::fs::rename(staging, real.join("extensions/author.notes")).unwrap();
        changes
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        std::fs::remove_dir(real.join("extensions/author.notes")).unwrap();
    }
}

#[cfg(test)]
#[test]
fn reload_for_published_packages_and_changes_only() {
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
