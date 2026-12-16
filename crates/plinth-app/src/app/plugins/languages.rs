//! 预览包可离线安装。启用、更新和移除仍走普通插件流程。
use super::*;

pub(in crate::app) struct Language {
    id: &'static str,
    tag: &'static str,
    pub(in crate::app) name: &'static str,
    manifest: &'static str,
    messages: &'static str,
}

#[cfg(feature = "experimental-modules")]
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

#[cfg(feature = "experimental-modules")]
pub(in crate::app) const AVAILABLE: &[Language] = &[
    bundled!("ja-JP", "plinth.locale-ja-jp", "日本語"),
    bundled!("ko-KR", "plinth.locale-ko-kr", "한국어"),
    bundled!("de-DE", "plinth.locale-de-de", "Deutsch"),
    bundled!("fr-FR", "plinth.locale-fr-fr", "Français"),
];
#[cfg(not(feature = "experimental-modules"))]
pub(in crate::app) const AVAILABLE: &[Language] = &[];

impl App {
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

    pub(in crate::app) fn install_language(&mut self, i: usize) {
        if !self.language_available(i) {
            return;
        }
        let Some(root) = self.extensions.effective_dir() else {
            return;
        };
        let lang = &AVAILABLE[i];
        self.plugin_worker(move || {
            let result = plinth_plugin::install_language(
                &root,
                lang.id,
                lang.tag,
                lang.manifest,
                lang.messages,
            )
            .map(|()| (lang.id.to_owned(), format!("{}:{}", lang.id, lang.tag)));
            UserEvent::LanguageInstalled(result)
        });
    }

    pub(in crate::app) fn finish_language_install(
        &mut self,
        result: Result<(String, String), String>,
    ) {
        self.plugin_runs.transferring = false;
        self.request_redraw();
        if !self.extensions_enabled() {
            return;
        }
        match result {
            Ok((id, key)) => {
                if self.edit_extension_state(|state| {
                    state.set_enabled(&id, true);
                    state.active_locale = Some(key);
                }) {
                    self.sync_extensions();
                }
            }
            Err(e) => {
                self.sync_extensions();
                self.package_error(&e);
            }
        }
    }
}
