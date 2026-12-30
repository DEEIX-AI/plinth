//! Desktop-only settings metadata labels, descriptions, controls, and parent-page links.

use super::super::DesktopSetting;
use super::{Setting, SettingControl};
use plinth_i18n::t;

pub(super) fn label(setting: DesktopSetting) -> &'static str {
    match setting {
        DesktopSetting::WorkspaceNewManaged => t!("settings-workspace-new-managed"),
        DesktopSetting::SyncAddICloudFolder => t!("settings-sync-add-icloud"),
        DesktopSetting::SyncAddFolder => t!("settings-sync-add-folder"),
        DesktopSetting::SyncNow => t!("settings-sync-now"),
        DesktopSetting::SyncProfilesFile => t!("settings-sync-profiles-file"),
        DesktopSetting::DiscardedDraftsFolder => t!("settings-discarded-drafts-folder"),
        DesktopSetting::RecoveryCopies => t!("settings-recovery-copies"),
        DesktopSetting::FileRecoveryFolder => t!("settings-file-recovery-folder"),
        DesktopSetting::SyncRecoveryFolder => t!("settings-sync-recovery-folder"),
        DesktopSetting::CleanRecoveryCopies => t!("settings-clean-recovery"),
        DesktopSetting::ExportPresetsFile => t!("settings-export-presets-file"),
        DesktopSetting::ImageUpload => t!("settings-image-upload"),
        DesktopSetting::ImageUploadKeepLocal => t!("settings-image-upload-keep-local"),
        DesktopSetting::ImageUploadPort => t!("settings-image-upload-port"),
        DesktopSetting::TestImageUpload => t!("settings-image-upload-test"),
        DesktopSetting::ExportPandocPath => t!("settings-export-pandoc-path"),
        DesktopSetting::ThemesDirectory => t!("settings-themes-directory"),
        DesktopSetting::ThemeFiles => t!("settings-theme-files-entry"),
        DesktopSetting::ThemeBuilder => t!("settings-theme-builder"),
        DesktopSetting::ExportTheme => t!("settings-theme-export"),
        DesktopSetting::ResetTheme => t!("settings-theme-defaults"),
        DesktopSetting::InstallTheme => t!("settings-theme-package"),
        DesktopSetting::ShellCommand => t!("settings-shell-command"),
    }
}

pub(super) fn description(setting: DesktopSetting) -> Option<&'static str> {
    match setting {
        DesktopSetting::WorkspaceNewManaged => Some(t!("settings-workspace-new-managed-desc")),
        DesktopSetting::SyncAddICloudFolder => Some(t!("settings-sync-add-icloud-desc")),
        DesktopSetting::SyncAddFolder => Some(t!("settings-sync-add-folder-desc")),
        DesktopSetting::SyncNow => Some(t!("settings-sync-now-desc")),
        DesktopSetting::SyncProfilesFile => Some(t!("settings-sync-profiles-file-desc")),
        DesktopSetting::ExportPresetsFile => Some(t!("settings-export-presets-file-desc")),
        DesktopSetting::ImageUpload => Some(t!("settings-image-upload-desc")),
        DesktopSetting::ImageUploadKeepLocal => Some(t!("settings-image-upload-keep-local-desc")),
        DesktopSetting::ImageUploadPort => Some(t!("settings-image-upload-port-desc")),
        DesktopSetting::TestImageUpload => Some(t!("settings-image-upload-test-desc")),
        DesktopSetting::ExportPandocPath => Some(t!("settings-export-pandoc-path-desc")),
        DesktopSetting::DiscardedDraftsFolder => Some(t!("settings-discarded-drafts-folder-desc")),
        DesktopSetting::RecoveryCopies => Some(t!("settings-recovery-copies-desc")),
        DesktopSetting::FileRecoveryFolder => Some(t!("settings-file-recovery-folder-desc")),
        DesktopSetting::SyncRecoveryFolder => Some(t!("settings-sync-recovery-folder-desc")),
        DesktopSetting::CleanRecoveryCopies => Some(t!("settings-clean-recovery-desc")),
        DesktopSetting::ShellCommand => Some(t!("settings-shell-command-desc")),
        DesktopSetting::ThemeBuilder => Some(t!("settings-theme-builder-desc")),
        DesktopSetting::ExportTheme => Some(t!("settings-theme-export-desc")),
        DesktopSetting::InstallTheme => Some(t!("settings-theme-import-desc")),
        DesktopSetting::ResetTheme => Some(t!("settings-theme-defaults-desc")),
        DesktopSetting::ThemeFiles => Some(t!("settings-theme-files-entry-desc")),
        DesktopSetting::ThemesDirectory => None,
    }
}

pub(super) fn control(setting: DesktopSetting) -> SettingControl {
    match setting {
        DesktopSetting::ImageUpload | DesktopSetting::ImageUploadKeepLocal => {
            SettingControl::Switch
        }
        DesktopSetting::RecoveryCopies | DesktopSetting::ThemeFiles => SettingControl::Choice,
        DesktopSetting::ImageUploadPort => SettingControl::Text,
        DesktopSetting::TestImageUpload => SettingControl::Button,
        DesktopSetting::ExportPandocPath => SettingControl::Text,
        DesktopSetting::ThemesDirectory
        | DesktopSetting::ThemeBuilder
        | DesktopSetting::ExportTheme
        | DesktopSetting::ResetTheme
        | DesktopSetting::InstallTheme
        | DesktopSetting::WorkspaceNewManaged
        | DesktopSetting::SyncAddICloudFolder
        | DesktopSetting::SyncAddFolder
        | DesktopSetting::SyncNow
        | DesktopSetting::SyncProfilesFile
        | DesktopSetting::DiscardedDraftsFolder
        | DesktopSetting::FileRecoveryFolder
        | DesktopSetting::SyncRecoveryFolder
        | DesktopSetting::CleanRecoveryCopies
        | DesktopSetting::ExportPresetsFile
        | DesktopSetting::ShellCommand => SettingControl::Button,
    }
}

pub(super) fn detail_parent(setting: Setting) -> Option<Setting> {
    match setting {
        Setting::TerminalModule
        | Setting::DeveloperMode
        | Setting::MarkdownLayoutGuides
        | Setting::MarkdownInputTrace
        | Setting::OpenLogsDirectory => Some(Setting::AdvancedSettings),
        Setting::Desktop(
            DesktopSetting::FileRecoveryFolder
            | DesktopSetting::SyncRecoveryFolder
            | DesktopSetting::CleanRecoveryCopies,
        ) => Some(Setting::Desktop(DesktopSetting::RecoveryCopies)),
        Setting::Desktop(
            DesktopSetting::ThemeBuilder
            | DesktopSetting::InstallTheme
            | DesktopSetting::ExportTheme
            | DesktopSetting::ThemesDirectory
            | DesktopSetting::ResetTheme,
        ) => Some(Setting::Desktop(DesktopSetting::ThemeFiles)),
        _ => None,
    }
}
