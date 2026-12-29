//! 设置页「常用文件夹与同步」列表的数据组装、置顶、移除与打开操作。

use super::*;
use crate::layout::{SyncFolderItem, SyncFolderList};
use plinth_i18n::t;

/// 仅保存当前设置窗口的列表。写入注册表和更新运行状态时主动清除。
#[derive(Debug)]
pub(super) struct FolderCache {
    locale: u64,
    editor_root: Option<PathBuf>,
    registry_len: usize,
    list: SyncFolderList,
}

impl App {
    /// 返回当前实际激活的工作区根目录：主窗口取打开目录，独立设置窗口回退到工作区注册表的活跃项。
    pub(crate) fn effective_active_workspace_root(&self) -> Option<&Path> {
        self.editor.root().or_else(|| {
            self.registries
                .workspaces
                .active
                .as_deref()
                .and_then(|id| {
                    self.registries
                        .workspaces
                        .workspaces
                        .iter()
                        .find(|w| w.id == id)
                })
                .or_else(|| self.registries.workspaces.workspaces.first())
                .map(|w| w.path.as_path())
        })
    }

    /// 置顶目录优先，活跃项和注册表中重复的路径只保留第一项。
    pub(super) fn sync_folder_paths(&self) -> impl Iterator<Item = &Path> {
        let mut seen = std::collections::HashSet::new();
        self.state
            .pinned_folders
            .iter()
            .map(PathBuf::as_path)
            .chain(self.effective_active_workspace_root())
            .chain(
                self.registries
                    .workspaces
                    .workspaces
                    .iter()
                    .map(|w| w.path.as_path()),
            )
            .chain(self.state.notebook_workspaces.iter().map(PathBuf::as_path))
            .filter(move |&path| seen.insert(path))
    }

    pub(in crate::app) fn invalidate_sync_folders(&self) {
        self.settings.folder_cache.take();
    }

    pub(super) fn cached_sync_folders(&self) -> Option<SyncFolderList> {
        let cache = self.settings.folder_cache.borrow();
        let cached = cache.as_ref()?;
        (cached.locale == plinth_i18n::locale_rev()
            && cached.editor_root.as_deref() == self.editor.root()
            && cached.registry_len == self.registries.workspaces.workspaces.len())
        .then(|| cached.list.clone())
    }

    pub(crate) fn sync_folder_items(&self) -> std::sync::Arc<[SyncFolderItem]> {
        self.sync_folder_list().items
    }

    pub(super) fn sync_folder_list(&self) -> SyncFolderList {
        if let Some(list) = self.cached_sync_folders() {
            return list;
        }
        #[cfg(test)]
        self.settings
            .folder_lists
            .set(self.settings.folder_lists.get() + 1);
        let mut items = Vec::new();
        let active_root = self.effective_active_workspace_root();
        // 注册表中的路径已经规范化。只为其他来源的别名解析路径，避免逐行扫描注册表。
        let registered = self.workspace_index();
        let pinned: std::collections::HashSet<_> = self
            .state
            .pinned_folders
            .iter()
            .map(PathBuf::as_path)
            .collect();
        for path in self.sync_folder_paths() {
            let provider = crate::system::detect_sync_provider(path);
            let entry = registered.get(path).or_else(|| {
                let canonical = plinth_config::files::canonicalize(path).ok()?;
                registered.get(canonical.as_path())
            });
            let managed = entry.is_some_and(|w| w.kind == plinth_config::WorkspaceKind::Managed);
            let name = entry
                .map(|w| w.name.clone())
                .unwrap_or_else(|| plinth_editor::display_name(path).into_owned());
            let provider_label = if managed && !provider.is_system_managed() {
                t!("settings-workspace-kind-managed")
            } else {
                provider.label()
            };
            items.push(SyncFolderItem {
                path: path.to_path_buf(),
                name,
                display_path: crate::system::abbreviate_home(path),
                provider_label,
                managed,
                system_managed: provider.is_system_managed(),
                pinned: pinned.contains(path),
                active: active_root.is_some_and(|root| root == path),
            });
        }
        let list = SyncFolderList {
            has_managed: items.iter().any(|item| item.managed),
            items: items.into(),
        };
        self.settings.folder_cache.replace(Some(FolderCache {
            locale: plinth_i18n::locale_rev(),
            editor_root: self.editor.root().map(Path::to_owned),
            registry_len: self.registries.workspaces.workspaces.len(),
            list: list.clone(),
        }));
        list
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn add_icloud_sync_folder(&mut self) {
        let Some(path) = crate::system::default_icloud_folder() else {
            self.notify(NoticeKind::Warning, t!("settings-sync-icloud-unavailable"));
            return;
        };
        if let Err(error) = plinth_backend::fs::create_dir_all(&path) {
            self.notify(
                NoticeKind::Error,
                t!("settings-sync-icloud-failed", error = error.to_string()),
            );
            return;
        }
        self.add_sync_folder(&path);
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn add_sync_folder(&mut self, path: &Path) {
        let canonical = plinth_config::files::canonicalize(path);
        let path = canonical.as_deref().unwrap_or(path);
        self.update_state(|state| state.remember_sync_folder(path));
        let name = plinth_editor::display_name(path);
        let provider = crate::system::detect_sync_provider(path).label();
        self.flash(t!(
            "settings-sync-folder-added",
            name = name.as_ref(),
            provider = provider
        ));
        if self.editor.root().is_none() && !self.settings.standalone {
            self.switch_folder(path);
        }
        self.request_redraw();
    }

    /// 在当前所属工作区窗口打开第 `index` 个常用文件夹。
    pub(crate) fn open_sync_folder(&mut self, index: usize) {
        let Some(item) = self.sync_folder_items().get(index).cloned() else {
            return;
        };
        if self.settings.standalone {
            self.link
                .shared
                .request(crate::plinth::Request::SettingsOpenFile(item.path));
        } else {
            self.close_settings();
            self.switch_folder(&item.path);
        }
    }

    /// 在新窗口中打开第 `index` 个常用文件夹。
    pub(crate) fn open_sync_folder_in_new_window(&mut self, index: usize) {
        let Some(item) = self.sync_folder_items().get(index).cloned() else {
            return;
        };
        if !self.settings.standalone {
            self.close_settings();
        }
        self.new_window(Some(item.path));
    }

    pub(in crate::app) fn toggle_pin_sync_folder(&mut self, index: usize) {
        let Some(item) = self.sync_folder_items().get(index).cloned() else {
            return;
        };
        let path = item.path;
        self.update_state(|state| {
            state.toggle_pinned_folder(&path);
        });
        self.request_redraw();
    }

    pub(in crate::app) fn remove_sync_folder(&mut self, index: usize) {
        let Some(item) = self.sync_folder_items().get(index).cloned() else {
            return;
        };
        if item.active {
            return;
        }
        let path = item.path;
        let name = item.name;
        self.registries.workspaces.remove_by_path(&path);
        self.save_workspaces();
        self.update_state(|state| {
            state.remove_sync_folder(&path);
            state.notebook_workspaces.retain(|p| p != &path);
        });
        self.flash(t!("settings-sync-folder-removed", name = name.as_str()));
        self.request_redraw();
    }

    pub(in crate::app) fn start_rename_workspace(&mut self, index: usize) {
        let Some(item) = self.sync_folder_items().get(index).cloned() else {
            return;
        };
        if !item.managed {
            return;
        }
        let mut field = crate::app::TextField::default();
        field.set_text(&item.name);
        let kind = crate::app::dialog::FormKind::RenameWorkspace { path: item.path };
        self.show_form_dialog(kind, field, crate::layout::DialogPart::Branch);
    }

    pub(in crate::app) fn rename_workspace(&mut self, path: &Path, name: &str) {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return;
        }
        if self.registries.workspaces.rename_by_path(path, trimmed) {
            self.save_workspaces();
            self.flash(t!("settings-workspace-renamed", name = trimmed));
        }
        self.request_redraw();
    }
}
