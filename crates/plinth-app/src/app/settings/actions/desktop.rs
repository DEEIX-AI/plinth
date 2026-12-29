//! Desktop-only settings button specifications and action handlers.

use super::{App, SettingsButtonSpec};
use crate::app::{DesktopPick, Pick};
use crate::layout::{DesktopSetting, Setting};
use crate::ui::widgets::ButtonKind;
use plinth_i18n::t;

impl App {
    pub(super) fn desktop_settings_button_spec(
        &self,
        setting: Setting,
    ) -> Option<SettingsButtonSpec> {
        let normal = |label, enabled| {
            Some(SettingsButtonSpec {
                label,
                enabled,
                role: ButtonKind::Normal,
            })
        };
        match setting {
            Setting::ImageHost(field) => {
                use crate::app::image_hosts::Field;
                let saved = self.host_summary().1;
                match field {
                    Field::Edit => normal(
                        if self.settings.host_expanded {
                            t!("host-collapse")
                        } else {
                            t!("host-edit")
                        },
                        true,
                    ),
                    Field::Secret => normal(
                        if saved {
                            t!("host-saved")
                        } else {
                            t!("host-paste")
                        },
                        !saved,
                    ),
                    Field::Forget => normal(t!("host-forget-btn"), saved),
                    Field::Remove => Some(SettingsButtonSpec {
                        label: t!("host-remove-btn"),
                        enabled: !saved,
                        role: ButtonKind::Destructive,
                    }),
                    _ => None,
                }
            }
            Setting::Desktop(DesktopSetting::TestImageUpload) => normal(
                t!("settings-image-upload-test-btn"),
                self.config.markdown_image_upload == Some(true)
                    && self.tasks.uploads.pending.is_none(),
            ),
            Setting::Desktop(DesktopSetting::ThemesDirectory) => {
                normal(t!("settings-themes-open"), true)
            }
            Setting::Desktop(DesktopSetting::ThemeBuilder) => Some(SettingsButtonSpec {
                label: t!("settings-theme-builder-btn"),
                enabled: true,
                role: ButtonKind::Primary,
            }),
            Setting::Desktop(DesktopSetting::ExportTheme) => {
                normal(t!("settings-theme-export-btn"), true)
            }
            Setting::Desktop(DesktopSetting::ResetTheme) => {
                normal(t!("settings-theme-defaults-btn"), self.can_reset_theme())
            }
            Setting::Desktop(DesktopSetting::InstallTheme) => {
                normal(t!("settings-install-theme"), true)
            }
            Setting::ExtensionsDirectory => normal(t!("settings-extensions-open-dir"), true),
            Setting::Desktop(DesktopSetting::ShellCommand) => {
                let (label, enabled) = match self.settings.shell_command_status {
                    crate::app::settings::ShellCommandStatus::Installed => {
                        (t!("settings-uninstall-cli"), true)
                    }
                    crate::app::settings::ShellCommandStatus::NotInstalled => {
                        (t!("settings-install-cli"), true)
                    }
                    crate::app::settings::ShellCommandStatus::Unavailable
                        if cfg!(target_os = "macos") =>
                    {
                        (t!("settings-install-cli"), false)
                    }
                    crate::app::settings::ShellCommandStatus::Unavailable => {
                        (t!("settings-cli-installed"), false)
                    }
                };
                normal(label, enabled)
            }
            Setting::Desktop(DesktopSetting::WorkspaceNewManaged) => {
                normal(t!("settings-workspace-new-managed-btn"), true)
            }
            Setting::Desktop(DesktopSetting::SyncAddICloudFolder) => {
                normal(t!("settings-sync-add-icloud-btn"), true)
            }
            Setting::Desktop(DesktopSetting::SyncAddFolder) => {
                normal(t!("settings-sync-add-folder-btn"), true)
            }
            #[cfg(feature = "experimental-modules")]
            Setting::Desktop(DesktopSetting::SyncNow) => normal(t!("settings-sync-now-btn"), true),
            #[cfg(feature = "experimental-modules")]
            Setting::Desktop(DesktopSetting::SyncProfilesFile) => {
                normal(t!("settings-sync-profiles-file-btn"), true)
            }
            Setting::Desktop(DesktopSetting::DiscardedDraftsFolder) => {
                normal(t!("settings-discarded-drafts-folder-btn"), true)
            }
            Setting::Desktop(
                DesktopSetting::FileRecoveryFolder | DesktopSetting::SyncRecoveryFolder,
            ) => normal(t!("settings-open-recovery"), true),
            Setting::Desktop(DesktopSetting::CleanRecoveryCopies) => {
                normal(t!("settings-review-recovery"), !self.recovery_busy())
            }
            Setting::Desktop(DesktopSetting::ExportPresetsFile) => {
                normal(t!("settings-export-presets-file-btn"), true)
            }
            Setting::OpenLogsDirectory => normal(
                t!("settings-open-logs-dir-btn"),
                plinth_config::files::logs_dir().is_some(),
            ),
            _ => None,
        }
    }

    pub(super) fn desktop_settings_open_menu(&mut self, setting: Setting) -> bool {
        match setting {
            Setting::ImageHost(field)
                if setting.control() == crate::layout::SettingControl::Button =>
            {
                self.host_action(field)
            }
            Setting::Desktop(DesktopSetting::TestImageUpload) => {
                self.settings.selected = setting;
                self.test_image_upload();
            }
            Setting::Desktop(DesktopSetting::ThemesDirectory) => {
                self.settings.selected = setting;
                let result = self
                    .theme
                    .registry
                    .ensure_directory()
                    .and_then(|path| crate::system::open_with_default_app(&path));
                if let Err(error) = result {
                    self.flash(t!("settings-link-open-failed", error = error.to_string()));
                }
            }
            Setting::Desktop(DesktopSetting::InstallTheme) => {
                self.settings.selected = setting;
                self.pick(Pick::Desktop(DesktopPick::InstallTheme));
            }
            Setting::Desktop(DesktopSetting::ThemeBuilder) => {
                self.settings.selected = setting;
                match self.theme_builder_url() {
                    Some(url) => {
                        if let Err(error) = crate::system::open_url(&url) {
                            self.flash(t!("settings-link-open-failed", error = error.to_string()));
                        }
                    }
                    None => self.notify(
                        crate::app::NoticeKind::Error,
                        t!("settings-theme-builder-large").to_owned(),
                    ),
                }
            }
            Setting::Desktop(DesktopSetting::ExportTheme) => {
                self.settings.selected = setting;
                self.export_active_theme();
            }
            Setting::Desktop(DesktopSetting::ResetTheme) => {
                self.settings.selected = setting;
                self.reset_default_theme();
            }
            Setting::OpenLogsDirectory => {
                self.settings.selected = setting;
                match plinth_config::files::ensure_logs_dir() {
                    Ok(Some(dir)) => {
                        #[cfg(not(test))]
                        if let Err(error) = crate::system::open_with_default_app(&dir) {
                            self.flash(t!("settings-link-open-failed", error = error.to_string()));
                        }
                        #[cfg(test)]
                        let _ = dir;
                    }
                    Ok(None) => self.flash(t!("settings-logs-dir-unavailable")),
                    Err(error) => {
                        self.flash(t!("settings-link-open-failed", error = error.to_string()));
                    }
                }
            }
            Setting::Desktop(DesktopSetting::WorkspaceNewManaged) => {
                self.settings.selected = setting;
                self.create_managed_workspace();
            }
            Setting::Desktop(DesktopSetting::SyncAddICloudFolder) => {
                self.settings.selected = setting;
                self.add_icloud_sync_folder();
            }
            Setting::Desktop(DesktopSetting::SyncAddFolder) => {
                self.settings.selected = setting;
                self.pick(Pick::Desktop(DesktopPick::AddSyncFolder));
            }
            #[cfg(feature = "experimental-modules")]
            Setting::Desktop(DesktopSetting::SyncNow) => {
                self.settings.selected = setting;
                self.sync_active_workspace();
            }
            #[cfg(feature = "experimental-modules")]
            Setting::Desktop(DesktopSetting::SyncProfilesFile) => {
                self.settings.selected = setting;
                self.open_sync_profiles_file();
            }
            Setting::Desktop(DesktopSetting::DiscardedDraftsFolder) => {
                self.settings.selected = setting;
                self.open_discarded_drafts_dir();
            }
            Setting::Desktop(DesktopSetting::RecoveryCopies | DesktopSetting::ThemeFiles) => {
                self.open_detail_subpage(setting);
            }
            Setting::Desktop(
                desktop @ (DesktopSetting::FileRecoveryFolder
                | DesktopSetting::SyncRecoveryFolder
                | DesktopSetting::CleanRecoveryCopies),
            ) => {
                self.settings.selected = setting;
                match desktop {
                    DesktopSetting::FileRecoveryFolder => {
                        self.open_recovery_folder(plinth_config::files::FILE_RECOVERY)
                    }
                    DesktopSetting::SyncRecoveryFolder => {
                        self.open_recovery_folder(plinth_config::files::SYNC_RECOVERY)
                    }
                    _ => self.scan_recovery(),
                }
            }
            Setting::Desktop(DesktopSetting::ExportPresetsFile) => {
                self.settings.selected = setting;
                self.open_export_presets_file();
            }
            Setting::Desktop(DesktopSetting::ShellCommand) => {
                self.settings.selected = setting;
                if let Some(placement) = crate::shell_command::placement() {
                    if crate::shell_command::is_installed(&placement) {
                        self.uninstall_shell_command();
                    } else {
                        self.install_shell_command();
                    }
                }
            }
            _ => return false,
        }
        true
    }
}
