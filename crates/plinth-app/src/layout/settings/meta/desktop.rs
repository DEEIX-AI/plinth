//! Desktop-only settings metadata descriptions and parent-page links.

use super::Setting;
use plinth_i18n::t;

pub(super) fn description(setting: Setting) -> Option<&'static str> {
    match setting {
        Setting::WorkspaceNewManaged => Some(t!("settings-workspace-new-managed-desc")),
        Setting::SyncAddICloudFolder => Some(t!("settings-sync-add-icloud-desc")),
        Setting::SyncAddFolder => Some(t!("settings-sync-add-folder-desc")),
        Setting::SyncNow => Some(t!("settings-sync-now-desc")),
        Setting::SyncProfilesFile => Some(t!("settings-sync-profiles-file-desc")),
        Setting::ExportPresetsFile => Some(t!("settings-export-presets-file-desc")),
        Setting::ExportPandocPath => Some(t!("settings-export-pandoc-path-desc")),
        Setting::DiscardedDraftsFolder => Some(t!("settings-discarded-drafts-folder-desc")),
        Setting::FileRecoveryFolder => Some(t!("settings-file-recovery-folder-desc")),
        Setting::SyncRecoveryFolder => Some(t!("settings-sync-recovery-folder-desc")),
        Setting::CleanRecoveryCopies => Some(t!("settings-clean-recovery-desc")),
        Setting::ShellCommand => Some(t!("settings-shell-command-desc")),
        _ => None,
    }
}

pub(super) fn detail_parent(setting: Setting) -> Option<Setting> {
    match setting {
        Setting::TerminalModule
        | Setting::DeveloperMode
        | Setting::MarkdownLayoutGuides
        | Setting::OpenLogsDirectory => Some(Setting::AdvancedSettings),
        _ => None,
    }
}
