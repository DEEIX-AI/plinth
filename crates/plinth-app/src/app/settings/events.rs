//! Desktop-only settings events routed through [`UserEvent`].

use crate::app::{App, UserEvent};

/// Events produced by desktop settings watchers, probes, and language installs.
#[derive(Debug)]
pub enum SettingsEvent {
    /// Global user configuration file (`config.json`) changed on disk.
    ConfigFileChanged,
    /// A language pack installation requested from the language menu succeeded or failed.
    LanguageInstalled(Result<(super::LanguageInstall, plinth_plugin::Installation), String>),
    /// Background-opened preview faces ready to install into the preview cache.
    PreviewFacesLoaded {
        /// Cache generation captured when these faces were requested.
        generation: u64,
        /// Opened faces (or `None` entries for fonts that could not be loaded).
        faces: Vec<plinth_render::PreparedPreviewFace>,
    },
    /// Background refresh of the installed system font catalog finished.
    FontsRefreshed {
        /// Request id used to ignore stale completions.
        request: u64,
    },
    /// Background probe of OS integration statuses finished.
    SystemProbes {
        /// Request id used to ignore stale completions.
        request: u64,
        /// Default Markdown app status on macOS.
        default_markdown: crate::app::DefaultMarkdownStatus,
        /// Local CLI symlink installation status.
        shell_command: super::ShellCommandStatus,
    },
    /// Background validation of configured fonts on a settings page finished.
    BrokenFontChecked {
        /// Request id used to ignore stale completions.
        request: u64,
        /// Settings page that was probed.
        page: crate::layout::SettingsPage,
        /// First broken font found on the page, if any.
        error: Option<(crate::layout::Setting, String)>,
        /// Snapshot of the configured font values inspected by the probe.
        snapshot: Vec<(crate::layout::Setting, Option<String>)>,
    },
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
            SettingsEvent::PreviewFacesLoaded { generation, faces } => {
                self.finish_preview_faces(generation, faces);
            }
            SettingsEvent::FontsRefreshed { request } => self.finish_fonts_refreshed(request),
            SettingsEvent::SystemProbes {
                request,
                default_markdown,
                shell_command,
            } => self.finish_system_probes(request, default_markdown, shell_command),
            SettingsEvent::BrokenFontChecked {
                request,
                page,
                error,
                snapshot,
            } => self.finish_broken_font_checked(request, page, error, snapshot),
        }
    }
}
