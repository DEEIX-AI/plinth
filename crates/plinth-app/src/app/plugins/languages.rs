//! 扩展语言包仅通过在线扩展目录按需下载安装，启用、更新和移除走普通插件流程。
use super::*;
use crate::app::CatalogView;
use crate::app::settings::LanguageInstall;

impl App {
    pub(in crate::app) fn catalog_language_update(
        &self,
        entry_id: &str,
        installed_version: &str,
    ) -> Option<usize> {
        if !self.extensions_enabled() {
            return None;
        }
        self.extension_browser()
            .releases
            .iter()
            .enumerate()
            .find(|(_, r)| {
                r.official
                    && r.id == entry_id
                    && r.compatible()
                    && !r.needs_process()
                    && CatalogView::Languages.includes(r)
                    && r.newer_than(installed_version)
            })
            .map(|(i, _)| i)
    }

    pub(in crate::app) fn catalog_languages_not_installed(&self) -> Vec<usize> {
        if !self.extensions_enabled() {
            return Vec::new();
        }
        self.extension_browser()
            .releases
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                r.official
                    && r.compatible()
                    && !r.needs_process()
                    && CatalogView::Languages.includes(r)
                    && !self.extensions.entries.iter().any(|e| e.id == r.id)
            })
            .map(|(i, _)| i)
            .collect()
    }

    pub(in crate::app) fn install_catalog_language(&mut self, release_idx: usize) {
        if !self.extensions_enabled() || self.plugin_transfer_active() {
            return;
        }
        let Some(release) = self.extension_browser().releases.get(release_idx).cloned() else {
            return;
        };
        if !release.compatible()
            || release.needs_process()
            || !CatalogView::Languages.includes(&release)
        {
            return;
        }
        let installed = self.extensions.entries.iter().find(|e| e.id == release.id);
        if installed.is_some_and(|e| !e.managed || !release.newer_than(&e.version)) {
            return;
        }
        let previous = installed.map(|e| e.version.clone());
        let Some(root) = self.extensions.effective_dir() else {
            return;
        };
        let install = self.begin_catalog_language_install(release.id.clone());
        self.plugin_worker(move || {
            let result = (|| {
                let url = release.url();
                let data = crate::web::fetch_public_https_bytes(
                    &url,
                    plinth_plugin::catalog::ZIP_LIMIT as u64,
                    std::time::Duration::from_secs(45),
                )
                .map_err(|_| t!("catalog-network").to_owned())?;
                let change = release.stage(&root, &data, previous.as_deref())?;
                if !change.preview().permissions.is_empty() {
                    return Err(t!("plugin-awaits-grant", id = release.id.as_str()));
                }
                change.apply()?;
                Ok(install)
            })();
            crate::app::SettingsEvent::LanguageInstalled(result).into()
        });
    }

    pub(in crate::app) fn finish_language_install(
        &mut self,
        result: Result<LanguageInstall, String>,
    ) {
        self.plugin_runs.transferring = false;
        self.request_redraw();
        if !self.extensions_enabled() {
            return;
        }
        match result {
            Ok(install) => self.enable_installed_language(install),
            Err(e) => {
                self.sync_extensions();
                self.package_error(&e);
            }
        }
    }
}
