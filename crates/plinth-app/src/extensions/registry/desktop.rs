//! 桌面端扩展注册、目录监听、语言包加载与状态持久化。

mod contributions;
mod scan;

use std::path::{Path, PathBuf};

use super::{ExtensionEntry, ExtensionRegistry, LoadedLocalizationEntry};

/// 已校验且当前宿主支持的手动命令。未启用的条目只供授权页查看。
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
pub(crate) struct ToolbarIcon {
    light: plinth_preview::image::Pixels,
    dark: Option<plinth_preview::image::Pixels>,
}

impl ToolbarIcon {
    pub(super) fn new(mut light: plinth_preview::image::Pixels) -> Self {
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

pub(super) struct PendingPlugin {
    pub(super) dir: PathBuf,
    pub(super) folder: String,
    pub(super) scanned: Result<plinth_plugin::ScannedPackage, String>,
}

impl ExtensionEntry {
    pub(crate) fn is_valid(&self) -> bool {
        self.errors.is_empty()
    }
}

impl ExtensionRegistry {
    pub(crate) fn supports_process(&self, id: &str) -> bool {
        self.commands.iter().any(|x| x.id == id)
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

    /// 从磁盘读取 `extensions-state.json`。
    pub(crate) fn saved_state() -> plinth_ext::ExtensionsState {
        plinth_config::files::extensions_state_path()
            .and_then(|path| plinth_plugin::commands::read_state(&path).ok())
            .unwrap_or_default()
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
            plinth_plugin::commands::save_state(path, &self.state, &next),
            Ok(true)
        ) {
            return false;
        }
        self.state = next;
        true
    }

    /// 先读取资源，再选定宿主语言，最后解析清单标题并注册命令。每次刷新只扫描一次目录。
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

    pub(super) fn enabled_resource(&self, id: &str) -> bool {
        if crate::extensions::RESOURCES_ONLY {
            self.state.enabled.get(id) == Some(&true)
        } else {
            self.state.is_l0_enabled(id)
        }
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

#[cfg(test)]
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
