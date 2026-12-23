//! 预览包可离线安装。启用、更新和移除仍走普通插件流程。
use super::*;
use crate::app::CatalogView;
use crate::app::settings::LanguageInstall;

pub(in crate::app) struct Language {
    id: &'static str,
    tag: &'static str,
    pub(in crate::app) name: &'static str,
    manifest: &'static str,
    messages: &'static str,
}

#[cfg(feature = "resource-extensions")]
macro_rules! bundled {
    ($tag:literal, $id:literal, $name:literal) => {
        Language {
            tag: $tag,
            id: $id,
            name: $name,
            manifest: include_str!(concat!("../../../language-packs/", $tag, "/plugin.json")),
            messages: include_str!(concat!("../../../language-packs/", $tag, "/ui/main.ftl")),
        }
    };
}

#[cfg(feature = "resource-extensions")]
pub(in crate::app) const AVAILABLE: &[Language] = &[
    bundled!("ja-JP", "plinth.locale-ja-jp", "日本語"),
    bundled!("ko-KR", "plinth.locale-ko-kr", "한국어"),
    bundled!("de-DE", "plinth.locale-de-de", "Deutsch"),
    bundled!("fr-FR", "plinth.locale-fr-fr", "Français"),
];
#[cfg(not(feature = "resource-extensions"))]
pub(in crate::app) const AVAILABLE: &[Language] = &[];

impl App {
    // Only show samples from the application bundle, without activating a locale
    // or downloading an archive. Skip a sample if a label becomes a Fluent pattern.
    pub(crate) fn bundled_menu_sample(id: &str) -> Option<[&'static str; 4]> {
        let lang = AVAILABLE.iter().find(|lang| lang.id == id)?;
        let label = |key: &str| {
            lang.messages.lines().find_map(|line| {
                let value = line.strip_prefix(key)?.strip_prefix(" = ")?;
                (!value.is_empty() && !value.contains('{')).then_some(value)
            })
        };
        Some([
            label("menu-file")?,
            label("cmd-new-file")?,
            label("cmd-open-file")?,
            label("cmd-save")?,
        ])
    }

    pub(in crate::app) fn language_available(&self, i: usize) -> bool {
        self.extensions_enabled()
            && AVAILABLE.get(i).is_some_and(|lang| {
                !self.extensions.entries.iter().any(|e| e.id == lang.id)
                    && !self
                        .extensions
                        .localizations
                        .iter()
                        .any(|l| l.locale.eq_ignore_ascii_case(lang.tag))
            })
    }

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
                r.id == entry_id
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
                r.compatible()
                    && !r.needs_process()
                    && CatalogView::Languages.includes(r)
                    && !self.extensions.entries.iter().any(|e| e.id == r.id)
                    && !AVAILABLE.iter().any(|lang| lang.id == r.id)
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
                    return Err(t!("plugin-awaits-grant", id = release.id.as_str()).to_owned());
                }
                change.apply()?;
                Ok(install)
            })();
            UserEvent::LanguageInstalled(result)
        });
    }

    pub(in crate::app) fn install_language(&mut self, i: usize) {
        if self.plugin_transfer_active() || !self.language_available(i) {
            return;
        }
        let Some(root) = self.extensions.effective_dir() else {
            return;
        };
        let lang = &AVAILABLE[i];
        let install = self.begin_language_install(lang.id, lang.tag);
        self.plugin_worker(move || {
            let result = plinth_plugin::install_language(
                &root,
                lang.id,
                lang.tag,
                lang.manifest,
                lang.messages,
            )
            .map(|()| install);
            UserEvent::LanguageInstalled(result)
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
