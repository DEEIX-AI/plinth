//! Desktop-only settings events routed through [`UserEvent`].

use crate::app::{App, UserEvent};

/// Events produced by desktop settings watchers and language installs.
#[derive(Debug)]
pub enum SettingsEvent {
    /// Global user configuration file (`config.json`) changed on disk.
    ConfigFileChanged,
    /// Offline language pack selected from the language menu finished installing.
    LanguageInstalled(Result<super::LanguageInstall, String>),
}

impl From<SettingsEvent> for UserEvent {
    fn from(event: SettingsEvent) -> Self {
        Self::Settings(event)
    }
}

impl App {
    pub(in crate::app) fn handle_settings_event(&mut self, event: SettingsEvent) {
        match event {
            SettingsEvent::ConfigFileChanged => self.reload_external_config(),
            SettingsEvent::LanguageInstalled(result) => self.finish_language_install(result),
        }
    }
}
