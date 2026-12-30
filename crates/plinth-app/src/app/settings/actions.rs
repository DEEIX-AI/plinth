//! 设置页按钮规格、动作分发（复制/安装/打开面板/弹出菜单）与脱敏诊断信息生成。

use super::*;
use crate::ui::widgets::ButtonKind;

#[cfg(not(target_arch = "wasm32"))]
mod desktop;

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
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(spec) = self.desktop_settings_button_spec(setting) {
            return Some(spec);
        }
        match setting {
            Setting::ThemeStudio if self.theme_tools_enabled() => {
                normal(t!("settings-theme-studio-btn"), true)
            }
            Setting::Updates => {
                if !self.updates_supported() {
                    return None;
                }
                let update = self.settings_update_action();
                let enabled = update.is_some() || self.can_check_updates();
                let label = update.unwrap_or_else(|| t!("settings-check-now"));
                normal(label, enabled)
            }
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
            Setting::QuickLook => normal(t!("settings-quick-look-manage"), true),
            Setting::FinderService => normal(t!("settings-finder-service-btn"), true),
            Setting::ImageScope => normal(
                self.image_scope_label(),
                self.workspace_config_root().is_some(),
            ),
            Setting::ImageBrowse => normal(setting.label(), self.can_pick_image_folder()),
            Setting::ImageWorkspaceOverride => normal(
                t!("settings-image-apply-scope"),
                self.settings.image_draft.is_some(),
            ),
            Setting::ClearRecentFiles => normal(
                t!("settings-clear-recent-btn"),
                !self.state.recent.is_empty() || !self.state.recent_files.is_empty(),
            ),
            Setting::OpenTemplatesFolder => normal(
                t!("settings-open-templates-folder-btn"),
                self.sidebar_root().or_else(|| self.editor.root()).is_some(),
            ),
            Setting::TelemetryPreview => normal(t!("settings-telemetry-view"), true),
            Setting::CopyDiagnostics => normal(t!("settings-copy"), true),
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
            #[cfg(feature = "experimental-modules")]
            Setting::SyncProfileForm => normal(t!("settings-sync-profile-form-btn"), true),
            #[cfg(feature = "experimental-modules")]
            Setting::SyncFormSave => {
                normal(t!("settings-sync-form-save-btn"), self.sync_form_can_edit())
            }
            #[cfg(feature = "experimental-modules")]
            Setting::SyncFormRemove => Some(SettingsButtonSpec {
                label: t!("settings-sync-form-remove-btn"),
                enabled: self.sync_form_can_edit() && self.sync_form_has_saved_profile(),
                role: ButtonKind::Destructive,
            }),
            _ => None,
        }
    }

    /// 在 `setting` 所在行的下方弹出该设置项的菜单，或执行按钮/复制/二级页面入口动作。
    pub(in crate::app) fn settings_open_menu(&mut self, setting: Setting) {
        if self.workspace_controls_attachment(setting) {
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.desktop_settings_open_menu(setting) {
            return;
        }
        match setting {
            Setting::ThemeStudio => {
                if self.theme_tools_enabled() {
                    self.settings.selected = setting;
                    self.open_theme_studio();
                }
                return;
            }
            Setting::TelemetryPreview => {
                #[cfg(not(target_arch = "wasm32"))]
                self.show_alert(
                    t!("settings-telemetry-preview"),
                    &crate::usage::preview(),
                    vec![AlertButton::cancel(t!("common-close"))],
                    None,
                    |_, _| None,
                );
                return;
            }
            Setting::CopyDiagnostics => {
                let summary = self.diagnostics_summary();
                self.settings.selected = setting;
                self.set_clipboard(summary, false);
                self.flash_done(t!("settings-diagnostics-copied"));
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
            Setting::ImageWorkspaceOverride => return self.apply_image_scope(),
            s if s.opens_image_subpage() => {
                return self.open_image_subpage(setting);
            }
            Setting::ImageBase(location) => return self.choose_image_location(location),
            Setting::ImageScope => return self.change_image_scope(),
            Setting::ImageBrowse => {
                #[cfg(not(target_arch = "wasm32"))]
                self.pick_image_folder();
                return;
            }
            Setting::ClearRecentFiles => {
                self.settings.selected = setting;
                self.clear_recent();
                return;
            }
            Setting::OpenTemplatesFolder => {
                self.settings.selected = setting;
                self.open_templates_folder();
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
            #[cfg(feature = "experimental-modules")]
            Setting::SyncProfileForm => {
                self.open_sync_subpage();
                return;
            }
            #[cfg(feature = "experimental-modules")]
            Setting::SyncFormSave => {
                self.sync_form_save();
                return;
            }
            #[cfg(feature = "experimental-modules")]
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
                self.config.markdown_drop_file_action = None;
                self.config.confirm_delete = None;
                self.config.terminal_confirm_close = None;
                self.save_config();
                self.flash_done(t!("settings-reset-warnings-toast"));
                self.request_redraw();
                return;
            }
            Setting::QuickLook => {
                self.settings.selected = setting;
                #[cfg(target_os = "macos")]
                self.inspect_quick_look();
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
            if self.window.handle.is_some() {
                self.settings.selected = setting;
                let (_, y) = menu_below(row.control);
                self.open_context_menu(MenuTarget::Font(setting), (row.control.right(), y));
                return;
            }
            self.open_font_subpage(setting);
            return;
        }
        if setting.opens_detail_subpage() {
            self.open_detail_subpage(setting);
            return;
        }
        let target = match setting {
            Setting::LightTheme => MenuTarget::LightTheme,
            Setting::DarkTheme => MenuTarget::DarkTheme,
            Setting::ThemePalette { dark } => {
                self.step_colorway(dark, super::colors::ColorwayStep::Next);
                return;
            }
            Setting::ThemeOption(kind) => MenuTarget::ThemeOption(kind, self.theme.rev),
            Setting::ThemeGroup {
                index,
                toggle: false,
            } => MenuTarget::ThemeGroup(index, self.theme.rev),
            Setting::Language => MenuTarget::SettingsLanguage,
            Setting::OpenFolder => MenuTarget::OpenFolderMode,
            Setting::DropFolder => MenuTarget::DropFolder,
            Setting::ExternalFileOpen => MenuTarget::ExternalFileOpen,
            Setting::WordCountUnit => MenuTarget::WordCountUnit,
            Setting::FileIconThemes => MenuTarget::FileIconThemes,
            Setting::FileTreeSortOrder => MenuTarget::FileTreeSortOrder,
            Setting::StartupBehavior => MenuTarget::StartupBehavior,
            Setting::DefaultFileLocation => self.default_file_location_menu(),
            Setting::ImageHost(_) => MenuTarget::ImageHosts,
            Setting::MarkdownDropFileAction => MenuTarget::MarkdownDropFileAction,
            Setting::ExportPreset => MenuTarget::ExportPreset,
            Setting::ExportSubpagePreset => MenuTarget::ExportSubpagePreset,
            Setting::TerminalOptionAsMeta => MenuTarget::OptionAsMeta,
            Setting::QuickFont(_) | Setting::EditorFont | Setting::TerminalFont => {
                MenuTarget::Font(setting)
            }
            Setting::TerminalShell => MenuTarget::DefaultShell,
            Setting::NetworkProxy => MenuTarget::NetworkProxy,
            Setting::Updates => return self.settings_check_updates(),
            _ => return,
        };
        self.settings.selected = setting;
        let y = if Self::menu_is_popup_select(&target) {
            row.control.y + row.control.h * 0.5
        } else {
            menu_below(row.control).1
        };
        self.open_context_menu(target, (row.control.right(), y));
    }

    /// 生成用于问题排查的脱敏诊断摘要（不含本地路径、文档名或凭据）。
    pub(crate) fn diagnostics_summary(&self) -> String {
        let locale = plinth_i18n::external_locale()
            .unwrap_or_else(|| plinth_i18n::locale().tag().to_owned());
        let mode = match self.theme.choice {
            ThemeChoice::Auto => "auto",
            ThemeChoice::Light => "light",
            ThemeChoice::Dark => "dark",
        };
        let on_off = |on: bool| if on { "on" } else { "off" };
        let modules = if crate::extensions::AVAILABLE {
            format!(
                "terminal={}, extensions={} ({})",
                on_off(self.terminal_enabled()),
                on_off(self.extensions_enabled()),
                self.extensions.entries.len(),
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
            self.theme.active.meta.id,
            mode,
            modules,
            on_off(self.animations_on()),
        )
    }
}
