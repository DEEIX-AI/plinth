//! 扩展语言包仅通过在线扩展目录按需下载安装，启用、更新和移除走普通插件流程。
use super::*;
use crate::app::CatalogView;
use crate::app::settings::LanguageInstall;

use plinth_plugin::catalog::Release;
use std::cell::Ref;

/// 菜单项只能解析到生成它的目录快照。一次刷新可能只改变版本或在其他类别插入条目。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CatalogLanguage {
    index: usize,
    revision: u64,
}

fn official_language(release: &Release) -> bool {
    release.official && release.compatible() && CatalogView::Languages.includes(release)
}

impl App {
    pub(in crate::app) fn catalog_language(
        &self,
        choice: CatalogLanguage,
    ) -> Option<Ref<'_, Release>> {
        if !self.extensions_enabled() {
            return None;
        }
        Ref::filter_map(self.link.shared.extension_catalog.borrow(), |catalog| {
            if choice.revision != catalog.revision {
                return None;
            }
            catalog
                .releases
                .get(choice.index)
                .filter(|release| official_language(release))
        })
        .ok()
    }

    pub(in crate::app) fn catalog_language_update(
        &self,
        entry: &crate::extensions::registry::ExtensionEntry,
    ) -> Option<CatalogLanguage> {
        if !self.extensions_enabled() {
            return None;
        }
        let catalog = self.link.shared.extension_catalog.borrow();
        catalog
            .releases
            .iter()
            .position(|r| official_language(r) && entry.can_update_to(r))
            .map(|index| CatalogLanguage {
                index,
                revision: catalog.revision,
            })
    }

    pub(in crate::app) fn catalog_languages_not_installed(&self) -> Vec<CatalogLanguage> {
        if !self.extensions_enabled() {
            return Vec::new();
        }
        let catalog = self.link.shared.extension_catalog.borrow();
        catalog
            .releases
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                official_language(r) && !self.extensions.entries.iter().any(|e| e.id == r.id)
            })
            .map(|(index, _)| CatalogLanguage {
                index,
                revision: catalog.revision,
            })
            .collect()
    }

    pub(in crate::app) fn install_catalog_language(&mut self, choice: CatalogLanguage) {
        if self.plugin_transfer_active() {
            return;
        }
        let Some(release) = self.catalog_language(choice).map(|r| r.clone()) else {
            return;
        };
        let installed = self.extensions.entries.iter().find(|e| e.id == release.id);
        if installed.is_some_and(|e| !e.can_update_to(&release)) {
            return;
        }
        let previous = installed.map(|e| e.version.clone());
        let Some(root) = self.extensions.effective_dir() else {
            return;
        };
        let install = self.begin_catalog_language_install();
        self.plugin_worker(move || {
            let result = (|| {
                let url = release.url();
                let data = crate::web::fetch_public_https_bytes(
                    &url,
                    plinth_plugin::catalog::ZIP_LIMIT as u64,
                    std::time::Duration::from_secs(45),
                )
                .map_err(|err| super::catalog::network_message(&err))?;
                let change = release.stage(&root, &data, previous.as_deref())?;
                let copy = change.installation().ok_or("missing language package")?;
                change.apply()?;
                Ok((install, copy))
            })();
            crate::app::SettingsEvent::LanguageInstalled(result).into()
        });
    }

    pub(in crate::app) fn finish_language_install(
        &mut self,
        result: Result<(LanguageInstall, plinth_plugin::Installation), String>,
    ) {
        self.plugin_runs.transferring = false;
        self.request_redraw();
        if !self.extensions_enabled() {
            return;
        }
        match result {
            Ok((install, copy)) => {
                let Some(root) = self.extensions.effective_dir() else {
                    return;
                };
                let _guard = match copy.lock_current(&root) {
                    Ok(lock) => lock,
                    Err(error) => {
                        self.sync_extensions();
                        return self.package_error(&error);
                    }
                };
                self.enable_installed_language(install, &copy);
            }
            Err(e) => {
                self.sync_extensions();
                self.package_error(&e);
            }
        }
    }
}
