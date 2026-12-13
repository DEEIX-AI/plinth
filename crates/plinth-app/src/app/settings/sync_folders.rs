//! 设置页「常用文件夹与同步」列表的数据组装、置顶、移除与打开操作。

use super::*;
use plinth_i18n::t;

impl App {
    /// 「文件与同步」常用文件夹列表的数据。
    pub(crate) fn sync_folder_items(&self) -> Vec<crate::layout::SyncFolderItem> {
        let mut items = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let active_root = self.editor.root();
        for path in self
            .state
            .pinned_folders
            .iter()
            .map(PathBuf::as_path)
            .chain(active_root)
            .chain(self.workspaces.workspaces.iter().map(|w| w.path.as_path()))
            .chain(self.state.notebook_workspaces.iter().map(PathBuf::as_path))
        {
            if !seen.insert(path.to_path_buf()) {
                continue;
            }
            let provider = crate::system::detect_sync_provider(path);
            let managed = self.workspaces.is_managed(path);
            let provider_label = if managed && !provider.is_system_managed() {
                t!("settings-workspace-kind-managed")
            } else {
                provider.label()
            };
            items.push(crate::layout::SyncFolderItem {
                path: path.to_path_buf(),
                name: plinth_editor::display_name(path).into_owned(),
                display_path: crate::system::abbreviate_home(path),
                provider_label,
                system_managed: provider.is_system_managed(),
                pinned: self.state.is_folder_pinned(path),
                active: active_root.is_some_and(|root| root == path),
            });
        }
        items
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
        let Some(item) = self.sync_folder_items().into_iter().nth(index) else {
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
        let Some(item) = self.sync_folder_items().into_iter().nth(index) else {
            return;
        };
        if !self.settings.standalone {
            self.close_settings();
        }
        self.new_window(Some(item.path));
    }

    pub(in crate::app) fn toggle_pin_sync_folder(&mut self, index: usize) {
        let Some(item) = self.sync_folder_items().into_iter().nth(index) else {
            return;
        };
        let path = item.path;
        self.update_state(|state| {
            state.toggle_pinned_folder(&path);
        });
        self.request_redraw();
    }

    pub(in crate::app) fn remove_sync_folder(&mut self, index: usize) {
        let Some(item) = self.sync_folder_items().into_iter().nth(index) else {
            return;
        };
        let path = item.path;
        let name = item.name;
        self.workspaces.remove_by_path(&path);
        self.save_workspaces();
        self.update_state(|state| state.remove_sync_folder(&path));
        self.flash(t!("settings-sync-folder-removed", name = name.as_str()));
        self.request_redraw();
    }
}
