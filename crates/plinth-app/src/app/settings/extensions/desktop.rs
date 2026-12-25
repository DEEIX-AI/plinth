//! Desktop-only resource extension management, watcher sync, and state persistence.

use plinth_i18n::t;

use super::App;

impl App {
    pub(super) fn desktop_deactivate_extensions(&mut self) {
        self.reset_catalog();
    }

    pub(super) fn desktop_after_reload(&mut self) {
        self.extensions.ensure_watcher(self.link.proxy.as_ref());
    }

    pub(super) fn desktop_edit_extension_state(
        &mut self,
        edit: impl FnOnce(&mut plinth_ext::ExtensionsState),
    ) -> bool {
        if !plinth_config::files::extensions_state_path()
            .is_some_and(|path| self.extensions.update_state(&path, edit))
        {
            self.sync_extensions();
            self.flash(t!("plugin-state-save-failed"));
            return false;
        }
        true
    }

    /// 切换第 `index` 个资源扩展的启用状态。
    pub(in crate::app) fn toggle_extension(&mut self, index: usize) {
        let Some(entry) = self.extensions.entries.get(index) else {
            return;
        };
        if !self.extensions_enabled() || !entry.is_valid() || !entry.platform_supported {
            return;
        }
        let id = entry.id.clone();
        let next = !entry.enabled;
        if self.edit_extension_state(|state| state.set_enabled(&id, next)) {
            self.sync_extensions();
        }
    }

    /// 在系统文件管理器中打开本地扩展目录（不存在时先创建）。
    pub(in crate::app) fn open_extensions_dir(&mut self) {
        let Some(dir) = self.extensions.effective_dir() else {
            self.flash(t!(
                "settings-link-open-failed",
                error = "missing config directory"
            ));
            return;
        };
        let result =
            std::fs::create_dir_all(&dir).and_then(|()| crate::system::open_with_default_app(&dir));
        if let Err(error) = result {
            self.flash(t!("settings-link-open-failed", error = error.to_string()));
        }
    }
}
