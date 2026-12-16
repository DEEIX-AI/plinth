//! 设置页按钮规格、动作分发（复制/安装/打开面板/弹出菜单）与脱敏诊断信息生成。

use super::*;
use crate::layout::settings::agent::{
    AGENT_PROMPT, CLI_EXAMPLES_TEXT, CONFIG_EXAMPLES_TEXT, HOOK_COMMAND, SKILL_COMMAND,
};
use crate::ui::widgets::ButtonKind;

/// 按钮类设置项的统一规格：显示文案、是否可用及按钮角色。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SettingsButtonSpec {
    pub label: &'static str,
    pub enabled: bool,
    pub role: ButtonKind,
}

impl App {
    /// 返回 `SettingControl::Button` 设置项当前帧的按钮规格，供布局测量、命中过滤与绘制共用。
    pub(crate) fn settings_button_spec(&self, setting: Setting) -> Option<SettingsButtonSpec> {
        let normal = |label, enabled| {
            Some(SettingsButtonSpec {
                label,
                enabled,
                role: ButtonKind::Normal,
            })
        };
        match setting {
            #[cfg(not(target_arch = "wasm32"))]
            Setting::ThemesDirectory => normal(t!("settings-themes-open"), true),
            #[cfg(not(target_arch = "wasm32"))]
            Setting::InstallTheme => normal(t!("settings-install-theme"), true),
            Setting::ThemeStudio => normal(t!("settings-theme-studio-btn"), true),
            Setting::Updates => {
                if !self.updates_supported() {
                    return None;
                }
                let update = self.settings_update_action();
                let enabled = update.is_some() || self.can_check_updates();
                let label = update.unwrap_or_else(|| t!("settings-check-now"));
                normal(label, enabled)
            }
            Setting::AgentInstallCli => {
                let installed = crate::shell_command::agent_cli_installed();
                let bundled = crate::shell_command::bundled_agent_cli().is_some();
                let label = if installed {
                    t!("settings-cli-installed")
                } else {
                    t!("settings-install-cli")
                };
                normal(label, !installed && bundled)
            }
            #[cfg(not(target_arch = "wasm32"))]
            Setting::ExtensionsDirectory => normal(t!("settings-extensions-open-dir"), true),
            Setting::ExtensionsReload => normal(t!("settings-extensions-reload"), true),
            Setting::WorkspaceConfig => normal(
                t!("settings-workspace-config-open"),
                self.settings_workspace_config().is_some(),
            ),
            Setting::DefaultMarkdownApp => {
                let status = self.settings.default_markdown_status;
                let label = if status == crate::app::DefaultMarkdownStatus::Default {
                    t!("settings-is-default")
                } else {
                    t!("settings-set-default")
                };
                normal(
                    label,
                    status == crate::app::DefaultMarkdownStatus::Available,
                )
            }
            Setting::ResetWarnings => normal(t!("settings-reset-warnings-btn"), true),
            #[cfg(not(target_arch = "wasm32"))]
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
            Setting::FinderService => normal(t!("settings-finder-service-btn"), true),
            #[cfg(not(target_arch = "wasm32"))]
            Setting::WorkspaceNewManaged => normal(t!("settings-workspace-new-managed-btn"), true),
            #[cfg(not(target_arch = "wasm32"))]
            Setting::SyncAddICloudFolder => normal(t!("settings-sync-add-icloud-btn"), true),
            #[cfg(not(target_arch = "wasm32"))]
            Setting::SyncAddFolder => normal(t!("settings-sync-add-folder-btn"), true),
            #[cfg(not(target_arch = "wasm32"))]
            Setting::SyncNow => normal(t!("settings-sync-now-btn"), true),
            #[cfg(not(target_arch = "wasm32"))]
            Setting::SyncProfilesFile => normal(t!("settings-sync-profiles-file-btn"), true),
            #[cfg(not(target_arch = "wasm32"))]
            Setting::DiscardedDraftsFolder => {
                normal(t!("settings-discarded-drafts-folder-btn"), true)
            }
            #[cfg(not(target_arch = "wasm32"))]
            Setting::TemplatesFolder => normal(
                t!("settings-templates-folder-btn"),
                self.editor.root().is_some(),
            ),
            #[cfg(not(target_arch = "wasm32"))]
            Setting::ExportPresetsFile => normal(t!("settings-export-presets-file-btn"), true),
            Setting::CleanUnusedImages => {
                let has_scope = self.editor.root().is_some()
                    || self.editor.active().and_then(|d| d.path.as_ref()).is_some();
                normal(t!("settings-clean-unused-images-btn"), has_scope)
            }
            Setting::ClearRecentFiles => normal(
                t!("settings-clear-recent-btn"),
                !self.state.recent.is_empty() || !self.state.recent_files.is_empty(),
            ),
            Setting::AgentInstallSkill
            | Setting::AgentSetupPrompt
            | Setting::AgentCliExamples
            | Setting::AgentConfigPrompt
            | Setting::AgentHookCommand
            | Setting::CopyDiagnostics => normal(t!("settings-copy"), true),
            Setting::ExportPresetsManager => {
                normal(t!("settings-export-presets-manager-btn"), true)
            }
            Setting::ExportSubpageApply => normal(t!("settings-export-subpage-apply-btn"), true),
            Setting::ExportSubpageDuplicate => {
                normal(t!("settings-export-subpage-duplicate-btn"), true)
            }
            Setting::ExportSubpageDelete => Some(SettingsButtonSpec {
                label: t!("settings-export-subpage-delete-btn"),
                enabled: self.export_subpage_can_delete(),
                role: ButtonKind::Destructive,
            }),
            Setting::SyncProfileForm => normal(t!("settings-sync-profile-form-btn"), true),
            Setting::SyncFormSave => {
                normal(t!("settings-sync-form-save-btn"), self.sync_form_can_edit())
            }
            Setting::SyncFormRemove => Some(SettingsButtonSpec {
                label: t!("settings-sync-form-remove-btn"),
                enabled: self.sync_form_can_edit() && self.sync_form_has_saved_profile(),
                role: ButtonKind::Destructive,
            }),
            Setting::AgentRescan => normal(t!("settings-agent-rescan-btn"), true),
            #[cfg(not(target_arch = "wasm32"))]
            Setting::OpenLogsDirectory => normal(
                t!("settings-open-logs-dir-btn"),
                plinth_config::files::logs_dir().is_some(),
            ),
            _ => None,
        }
    }

    /// 在 `setting` 所在行的下方弹出该设置项的菜单，或执行按钮/复制/二级页面入口动作。
    pub(in crate::app) fn settings_open_menu(&mut self, setting: Setting) {
        let copy_and_mark = |app: &mut App, text: &str| {
            app.settings.selected = setting;
            app.set_clipboard(text.to_owned(), false);
            app.settings.copied = Some((setting, Instant::now() + Duration::from_millis(1600)));
            app.flash_done(t!("settings-copied"));
        };
        match setting {
            #[cfg(not(target_arch = "wasm32"))]
            Setting::ThemesDirectory => {
                self.settings.selected = setting;
                let result = self
                    .themes
                    .ensure_directory()
                    .and_then(|path| crate::system::open_with_default_app(&path));
                if let Err(error) = result {
                    self.flash(t!("settings-link-open-failed", error = error.to_string()));
                }
                return;
            }
            #[cfg(not(target_arch = "wasm32"))]
            Setting::InstallTheme => {
                self.settings.selected = setting;
                if self.extensions_enabled() {
                    use crate::app::{AlertButton, UserEvent};
                    self.show_alert(
                        t!("settings-install-theme"),
                        t!("settings-extensions-beta-notice"),
                        vec![
                            AlertButton::new(t!("catalog-more-themes")),
                            AlertButton::new(t!("settings-install-theme")),
                            AlertButton::cancel(t!("common-cancel")),
                        ],
                        None,
                        |i, _| (i < 2).then_some(UserEvent::ThemeSource(i == 0)),
                    );
                } else {
                    self.pick(Pick::InstallTheme);
                }
                return;
            }
            Setting::ThemeStudio => {
                self.settings.selected = setting;
                self.open_theme_studio();
                return;
            }
            Setting::AgentInstallSkill => {
                copy_and_mark(self, SKILL_COMMAND);
                return;
            }
            Setting::AgentSetupPrompt => {
                copy_and_mark(self, AGENT_PROMPT);
                return;
            }
            Setting::AgentInstallCli => {
                self.settings.selected = setting;
                match crate::shell_command::install_agent_cli() {
                    Ok(_) => {
                        self.refresh_agent_probe();
                        self.flash_done(t!("settings-cli-installed-toast"));
                    }
                    Err(e) => self.notify(
                        NoticeKind::Error,
                        t!("settings-cli-install-failed", error = e.to_string()),
                    ),
                }
                self.request_redraw();
                return;
            }
            Setting::AgentCliExamples => {
                copy_and_mark(self, CLI_EXAMPLES_TEXT);
                return;
            }
            Setting::AgentConfigPrompt => {
                copy_and_mark(self, CONFIG_EXAMPLES_TEXT);
                return;
            }
            Setting::AgentHookCommand => {
                copy_and_mark(self, HOOK_COMMAND);
                return;
            }
            Setting::AgentRescan => {
                self.settings.selected = setting;
                self.refresh_agent_probe();
                self.flash_done(t!("settings-agent-rescan-done"));
                return;
            }
            Setting::CopyDiagnostics => {
                let summary = self.diagnostics_summary();
                self.settings.selected = setting;
                self.set_clipboard(summary, false);
                self.flash_done(t!("settings-diagnostics-copied"));
                return;
            }
            #[cfg(not(target_arch = "wasm32"))]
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
                return;
            }
            Setting::ExtensionsDirectory => {
                self.settings.selected = setting;
                #[cfg(not(target_arch = "wasm32"))]
                self.open_extensions_dir();
                return;
            }
            Setting::ExtensionsReload => {
                self.settings.selected = setting;
                self.reload_extensions();
                return;
            }
            Setting::WorkspaceConfig => return self.open_settings_workspace_config(),
            Setting::CleanUnusedImages => {
                self.settings.selected = setting;
                self.clean_unused_images();
                return;
            }
            Setting::ClearRecentFiles => {
                self.settings.selected = setting;
                self.clear_recent();
                return;
            }
            #[cfg(not(target_arch = "wasm32"))]
            Setting::WorkspaceNewManaged => {
                self.settings.selected = setting;
                self.create_managed_workspace();
                return;
            }
            #[cfg(not(target_arch = "wasm32"))]
            Setting::SyncAddICloudFolder => {
                self.settings.selected = setting;
                self.add_icloud_sync_folder();
                return;
            }
            #[cfg(not(target_arch = "wasm32"))]
            Setting::SyncAddFolder => {
                self.settings.selected = setting;
                self.pick(Pick::AddSyncFolder);
                return;
            }
            #[cfg(not(target_arch = "wasm32"))]
            Setting::SyncNow => {
                self.settings.selected = setting;
                self.sync_active_workspace();
                return;
            }
            #[cfg(not(target_arch = "wasm32"))]
            Setting::SyncProfilesFile => {
                self.settings.selected = setting;
                self.open_sync_profiles_file();
                return;
            }
            #[cfg(not(target_arch = "wasm32"))]
            Setting::DiscardedDraftsFolder => {
                self.settings.selected = setting;
                self.open_discarded_drafts_dir();
                return;
            }
            #[cfg(not(target_arch = "wasm32"))]
            Setting::TemplatesFolder => {
                self.settings.selected = setting;
                self.open_templates_dir();
                return;
            }
            #[cfg(not(target_arch = "wasm32"))]
            Setting::ExportPresetsFile => {
                self.settings.selected = setting;
                self.open_export_presets_file();
                return;
            }
            Setting::ExportPresetsManager => {
                self.open_export_subpage();
                return;
            }
            Setting::ExportSubpageApply => {
                self.export_subpage_apply_active();
                return;
            }
            Setting::ExportSubpageDuplicate => {
                self.export_subpage_duplicate();
                return;
            }
            Setting::ExportSubpageDelete => {
                self.export_subpage_delete();
                return;
            }
            Setting::SyncProfileForm => {
                self.open_sync_subpage();
                return;
            }
            Setting::SyncFormSave => {
                self.sync_form_save();
                return;
            }
            Setting::SyncFormRemove => {
                self.sync_form_remove();
                return;
            }
            Setting::DefaultMarkdownApp => {
                self.settings.selected = setting;
                #[cfg(all(target_os = "macos", not(test)))]
                match crate::macos::set_default_markdown_app() {
                    Ok(()) => {
                        self.settings.default_markdown_status =
                            crate::macos::default_markdown_status();
                        self.flash_done(t!("settings-default-markdown-app-toast"));
                    }
                    Err(e) => self.notify(
                        NoticeKind::Error,
                        t!("settings-default-markdown-app-failed", error = e),
                    ),
                }
                #[cfg(test)]
                if self.settings.default_markdown_status == DefaultMarkdownStatus::Available {
                    self.settings.default_markdown_status = DefaultMarkdownStatus::Default;
                    self.flash_done(t!("settings-default-markdown-app-toast"));
                }
                self.request_redraw();
                return;
            }
            Setting::ResetWarnings => {
                self.settings.selected = setting;
                self.config.open_folder_in_new_window = None;
                self.config.confirm_drag_and_drop = None;
                self.config.drop_folder = None;
                self.save_config();
                self.flash_done(t!("settings-reset-warnings-toast"));
                self.request_redraw();
                return;
            }
            #[cfg(not(target_arch = "wasm32"))]
            Setting::ShellCommand => {
                self.settings.selected = setting;
                if let Some(placement) = crate::shell_command::placement() {
                    if crate::shell_command::is_installed(&placement) {
                        self.uninstall_shell_command();
                    } else {
                        self.install_shell_command();
                    }
                }
                return;
            }
            Setting::FinderService => {
                self.settings.selected = setting;
                #[cfg(all(target_os = "macos", not(test)))]
                {
                    let url = "x-apple.systempreferences:com.apple.Keyboard-Settings.extension";
                    let res = crate::system::open_url(url).or_else(|_| {
                        crate::system::open_with_default_app(std::path::Path::new(
                            "/System/Applications/System Settings.app",
                        ))
                    });
                    if let Err(error) = res {
                        self.flash(t!("settings-link-open-failed", error = error.to_string()));
                    }
                }
                self.request_redraw();
                return;
            }
            _ => {}
        }

        let Some(row) = self.settings_layout().row(setting).copied() else {
            return;
        };
        if setting.opens_font_subpage() {
            self.open_font_subpage(setting);
            return;
        }
        let target = match setting {
            Setting::LightTheme => {
                if self.theme_choice == ThemeChoice::Dark {
                    return;
                }
                MenuTarget::LightTheme
            }
            Setting::DarkTheme => {
                if self.theme_choice == ThemeChoice::Light {
                    return;
                }
                MenuTarget::DarkTheme
            }
            Setting::ThemeOption(plinth_theme::ThemeOption::Colorway) => {
                self.open_theme_palette();
                return;
            }
            Setting::ThemeOption(kind) => MenuTarget::ThemeOption(kind, self.theme_rev),
            Setting::Language => MenuTarget::SettingsLanguage,
            Setting::OpenFolder => MenuTarget::OpenFolderMode,
            Setting::ExternalFileOpen => MenuTarget::ExternalFileOpen,
            Setting::WordCountUnit => MenuTarget::WordCountUnit,
            Setting::MarkdownFontSize => MenuTarget::MarkdownFontSize,
            Setting::LineHeight => MenuTarget::LineHeight,
            Setting::LetterSpacing => MenuTarget::LetterSpacing,
            Setting::ContentWidth => MenuTarget::ContentWidth,
            Setting::ParagraphSpacing => MenuTarget::ParagraphSpacing,
            Setting::FirstLineIndent => MenuTarget::FirstLineIndent,
            Setting::FileIconThemes => MenuTarget::FileIconThemes,
            Setting::FileTreeSortOrder => MenuTarget::FileTreeSortOrder,
            Setting::StartupBehavior => MenuTarget::StartupBehavior,
            Setting::DefaultFileLocation => MenuTarget::DefaultFileLocation,
            Setting::MarkdownDropFileAction => MenuTarget::MarkdownDropFileAction,
            Setting::ExportPreset => MenuTarget::ExportPreset,
            Setting::ExportSubpagePreset => MenuTarget::ExportSubpagePreset,
            Setting::TerminalOptionAsMeta => MenuTarget::OptionAsMeta,
            Setting::EditorFont | Setting::TerminalFont => MenuTarget::Font(setting),
            Setting::TerminalShell => MenuTarget::DefaultShell,
            Setting::NetworkProxy => MenuTarget::NetworkProxy,
            Setting::Updates => return self.settings_check_updates(),
            _ => return,
        };
        self.settings.selected = setting;
        let (_, y) = menu_below(row.control);
        self.open_context_menu(target, (row.control.right(), y));
    }

    /// 生成用于问题排查的脱敏诊断摘要（不含本地路径、文档名或凭据）。
    pub(crate) fn diagnostics_summary(&self) -> String {
        let locale = plinth_i18n::external_locale()
            .unwrap_or_else(|| plinth_i18n::locale().tag().to_owned());
        let mode = match self.theme_choice {
            ThemeChoice::Auto => "auto",
            ThemeChoice::Light => "light",
            ThemeChoice::Dark => "dark",
        };
        let on_off = |on: bool| if on { "on" } else { "off" };
        let modules = if cfg!(feature = "experimental-modules") {
            format!(
                "terminal={}, extensions={} ({}), attribution={}",
                on_off(self.terminal_enabled()),
                on_off(self.extensions_enabled()),
                self.extensions.entries.len(),
                on_off(self.attribution_enabled()),
            )
        } else {
            format!("terminal={}", on_off(self.terminal_enabled()))
        };
        format!(
            "- App: {} {}\n- OS: {} ({})\n- Locale: {}\n- Theme: {} ({})\n- Modules: {}\n- UI: animations={}",
            crate::layout::PRODUCT_NAME,
            crate::layout::version_label(),
            std::env::consts::OS,
            std::env::consts::ARCH,
            locale,
            self.active_theme.meta.id,
            mode,
            modules,
            on_off(self.animations_on()),
        )
    }
}
