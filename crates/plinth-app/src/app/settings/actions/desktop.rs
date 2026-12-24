//! Desktop-only settings button specifications and action handlers.

use super::{App, SettingsButtonSpec};
use crate::app::{DesktopPick, Pick};
use crate::layout::Setting;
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
            Setting::ThemesDirectory => normal(t!("settings-themes-open"), true),
            Setting::InstallTheme => normal(t!("settings-install-theme"), true),
            Setting::ExtensionsDirectory => normal(t!("settings-extensions-open-dir"), true),
            Setting::ShellCommand => {
                let (label, enabled) = match crate::shell_command::placement() {
                    Some(placement) => {
                        if crate::shell_command::is_installed(&placement) {
                            (t!("settings-uninstall-cli"), true)
                        } else {
                            (t!("settings-install-cli"), true)
                        }
                    }
                    None if cfg!(target_os = "macos") => (t!("settings-install-cli"), false),
                    None => (t!("settings-cli-installed"), false),
                };
                normal(label, enabled)
            }
            Setting::WorkspaceNewManaged => normal(t!("settings-workspace-new-managed-btn"), true),
            Setting::SyncAddICloudFolder => normal(t!("settings-sync-add-icloud-btn"), true),
            Setting::SyncAddFolder => normal(t!("settings-sync-add-folder-btn"), true),
            Setting::SyncNow => normal(t!("settings-sync-now-btn"), true),
            Setting::SyncProfilesFile => normal(t!("settings-sync-profiles-file-btn"), true),
            Setting::DiscardedDraftsFolder => {
                normal(t!("settings-discarded-drafts-folder-btn"), true)
            }
            Setting::FileRecoveryFolder | Setting::SyncRecoveryFolder => {
                normal(t!("settings-open-recovery"), true)
            }
            Setting::CleanRecoveryCopies => normal(
                t!("settings-review-recovery"),
                !self.tasks.cleaning_recovery && !self.tasks.syncing,
            ),
            Setting::ExportPresetsFile => normal(t!("settings-export-presets-file-btn"), true),
            Setting::OpenLogsDirectory => normal(
                t!("settings-open-logs-dir-btn"),
                plinth_config::files::logs_dir().is_some(),
            ),
            _ => None,
        }
    }

    pub(super) fn desktop_settings_open_menu(&mut self, setting: Setting) -> bool {
        match setting {
            Setting::ThemesDirectory => {
                self.settings.selected = setting;
                let result = self
                    .themes
                    .ensure_directory()
                    .and_then(|path| crate::system::open_with_default_app(&path));
                if let Err(error) = result {
                    self.flash(t!("settings-link-open-failed", error = error.to_string()));
                }
            }
            Setting::InstallTheme => {
                self.settings.selected = setting;
                if self.extensions_enabled() {
                    use crate::app::{AlertButton, ThemeEvent, ThemeInstallSource};
                    self.show_alert(
                        t!("settings-install-theme"),
                        t!("catalog-source"),
                        vec![
                            AlertButton::new(t!("catalog-more-themes")),
                            AlertButton::new(t!("settings-install-theme")),
                            AlertButton::cancel(t!("common-cancel")),
                        ],
                        None,
                        |i, _| match i {
                            0 => Some(ThemeEvent::Source(ThemeInstallSource::Catalog).into()),
                            1 => Some(ThemeEvent::Source(ThemeInstallSource::LocalFile).into()),
                            _ => None,
                        },
                    );
                } else {
                    self.pick(Pick::Desktop(DesktopPick::InstallTheme));
                }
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
            Setting::WorkspaceNewManaged => {
                self.settings.selected = setting;
                self.create_managed_workspace();
            }
            Setting::SyncAddICloudFolder => {
                self.settings.selected = setting;
                self.add_icloud_sync_folder();
            }
            Setting::SyncAddFolder => {
                self.settings.selected = setting;
                self.pick(Pick::Desktop(DesktopPick::AddSyncFolder));
            }
            Setting::SyncNow => {
                self.settings.selected = setting;
                self.sync_active_workspace();
            }
            Setting::SyncProfilesFile => {
                self.settings.selected = setting;
                self.open_sync_profiles_file();
            }
            Setting::DiscardedDraftsFolder => {
                self.settings.selected = setting;
                self.open_discarded_drafts_dir();
            }
            Setting::FileRecoveryFolder
            | Setting::SyncRecoveryFolder
            | Setting::CleanRecoveryCopies => {
                self.settings.selected = setting;
                match setting {
                    Setting::FileRecoveryFolder => {
                        self.open_recovery_folder(plinth_config::files::FILE_RECOVERY)
                    }
                    Setting::SyncRecoveryFolder => {
                        self.open_recovery_folder(plinth_config::files::SYNC_RECOVERY)
                    }
                    _ => self.scan_recovery(),
                }
            }
            Setting::ExportPresetsFile => {
                self.settings.selected = setting;
                self.open_export_presets_file();
            }
            Setting::ShellCommand => {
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
