//! 设置页「常用文件夹与同步」列表的数据组装、置顶、移除与打开操作。

use super::*;
use plinth_i18n::t;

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

    /// 「工作区」列表的数据。
    pub(crate) fn sync_folder_items(&self) -> Vec<crate::layout::SyncFolderItem> {
        let mut items = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let active_root = self.effective_active_workspace_root();
        for path in self
            .state
            .pinned_folders
            .iter()
            .map(PathBuf::as_path)
            .chain(active_root)
            .chain(
                self.registries
                    .workspaces
                    .workspaces
                    .iter()
                    .map(|w| w.path.as_path()),
            )
            .chain(self.state.notebook_workspaces.iter().map(PathBuf::as_path))
        {
            if !seen.insert(path.to_path_buf()) {
                continue;
            }
            #[cfg(test)]
            FOLDER_VISITS.with(|n| n.set(n.get() + 1));
            let provider = crate::system::detect_sync_provider(path);
            let entry = self.registries.workspaces.find_by_path(path);
            let managed = entry.is_some_and(|w| w.kind == plinth_config::WorkspaceKind::Managed);
            let name = entry
                .map(|w| w.name.clone())
                .unwrap_or_else(|| plinth_editor::display_name(path).into_owned());
            let provider_label = if managed && !provider.is_system_managed() {
                t!("settings-workspace-kind-managed")
            } else {
                provider.label()
            };
            items.push(crate::layout::SyncFolderItem {
                path: path.to_path_buf(),
                name,
                display_path: crate::system::abbreviate_home(path),
                provider_label,
                managed,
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
        let Some(item) = self.sync_folder_items().into_iter().nth(index) else {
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

#[cfg(test)]
thread_local! {
    static FOLDER_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn only_visible_workspace_cards_visit_folders_during_layout() {
    let mut app = crate::app::snapshot::blank_app(false);
    let path = plinth_config::files::canonicalize(std::env::temp_dir()).unwrap();
    app.registries.workspaces.ensure_mounted(&path);
    app.state.notebook_workspaces.push(path);
    app.open_settings_page(Some(SettingsPage::General));
    FOLDER_VISITS.set(0);
    app.settings_scroll_by(-30.);
    crate::app::snapshot::paint_once(&mut app);
    assert_eq!(FOLDER_VISITS.get(), 0);

    app.settings_show_page(SettingsPage::Workspaces);
    app.settings.search.set_text("字号");
    FOLDER_VISITS.set(0);
    assert!(app.settings_layout().sync_folders.rows.is_empty());
    assert_eq!(FOLDER_VISITS.get(), 0);

    app.settings.search.set_text("  ");
    assert_eq!(app.settings_layout().sync_folders.rows.len(), 1);
    assert_eq!(FOLDER_VISITS.get(), 1);
}
