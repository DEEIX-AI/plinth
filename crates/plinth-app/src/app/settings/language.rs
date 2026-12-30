//! 界面语言选择与在线语言包的自动切换。
use super::App;
#[cfg(not(target_arch = "wasm32"))]
use crate::extensions::ExtensionRegistry;
use plinth_i18n::LocaleChoice;

/// 在线语言包安装开始时的选择，随结果送回界面线程。
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
pub(crate) struct LanguageInstall {
    revision: u64,
    previous_locale: Option<String>,
}

impl App {
    /// 只跟踪选择和撤销，资源目录刷新不会取消待完成的切换。
    pub(super) fn advance_language_choice(&self) -> u64 {
        let revision = &self.link.shared.language_choice_revision;
        let next = revision.get().wrapping_add(1);
        revision.set(next);
        next
    }

    pub(in crate::app) fn set_settings_language(&mut self, choice: LocaleChoice) {
        // 重选当前语言也会撤销之前请求的自动切换。
        self.advance_language_choice();
        let had_external = self.extensions.state.active_locale.is_some()
            || plinth_i18n::external_locale().is_some();
        if had_external {
            if !self.edit_extension_state(|state| state.active_locale = None) {
                return;
            }
            plinth_i18n::clear_external_locale();
        }
        if !had_external && self.config.language.unwrap_or_default() == choice {
            return;
        }
        self.config.language = Some(choice);
        crate::set_locale(choice.resolve());
        let font_rev = self.font_rev;
        self.reload_extensions();
        #[cfg(target_os = "macos")]
        crate::macos::refresh_menu_titles();
        if self.font_rev == font_rev {
            let _ = self.apply_fonts();
        }
        self.settings_search_changed();
        self.save_config();
    }

    /// 激活已通过检查的扩展界面语言包。
    pub(in crate::app) fn set_external_locale(&mut self, index: usize) {
        if !self.extensions_enabled() {
            return;
        }
        let Some(loc) = self.extensions.localizations.get(index) else {
            return;
        };
        self.advance_language_choice();
        let key = loc.key.clone();
        if self.edit_extension_state(|state| state.active_locale = Some(key)) {
            self.sync_extensions();
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn begin_catalog_language_install(&self) -> LanguageInstall {
        LanguageInstall {
            revision: self.advance_language_choice(),
            previous_locale: ExtensionRegistry::saved_state().active_locale,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn enable_installed_language(
        &mut self,
        install: LanguageInstall,
        copy: &plinth_plugin::Installation,
    ) {
        // 其他窗口可能已写入选择，而目录监听事件还没送达。基于最新快照保存，
        // 写入期间若再次变化，仍由 edit_extension_state 拒绝覆盖。
        self.extensions.state = ExtensionRegistry::saved_state();
        let current = self.link.shared.language_choice_revision.get() == install.revision
            && self.extensions.state.active_locale == install.previous_locale;
        let id = copy.id();
        // Only a first install without an explicit choice may opt in.
        if !copy.is_update()
            && !self.extensions.state.enabled.contains_key(id)
            && !self.edit_extension_state(|state| {
                state.enable_on_install(id);
            })
        {
            return;
        }
        self.sync_extensions();
        if !current
            || !self.extensions.state.is_enabled(id)
            || self.extensions.state.active_locale != install.previous_locale
        {
            return;
        }
        let prefix = format!("{id}:");
        let Some(key) = self
            .extensions
            .localizations
            .iter()
            .find(|loc| loc.key.starts_with(&prefix))
            .map(|loc| loc.key.clone())
        else {
            return;
        };
        if self.edit_extension_state(|state| {
            state.active_locale = Some(key);
        }) {
            self.sync_extensions();
        }
    }
}
