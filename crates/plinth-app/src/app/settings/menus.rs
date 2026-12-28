//! 设置页弹出菜单标签、开关状态查询与项目上下文同步。

use std::borrow::Cow;

use super::*;
use crate::layout::{
    file_tree_sort_order_label, icon_style_label, layout_preset_label, tab_bar_mode_label,
    tab_style_label, tree_menu_style_label, update_channel_label,
};

impl App {
    /// 返回 `setting` 当前在界面上正弹出其关联菜单。
    pub(crate) fn settings_menu_open(&self, setting: Setting) -> bool {
        let Some(menu) = &self.overlays.context_menu else {
            return false;
        };
        let target = &menu.target;
        match setting {
            Setting::LightTheme => *target == MenuTarget::LightTheme,
            Setting::DarkTheme => *target == MenuTarget::DarkTheme,
            Setting::ThemeOption(kind) => {
                matches!(target, MenuTarget::ThemeOption(k, _) if *k == kind)
            }
            Setting::ThemeGroup {
                index,
                toggle: false,
            } => {
                matches!(target, MenuTarget::ThemeGroup(i, _) if *i == index)
            }
            Setting::Language => *target == MenuTarget::SettingsLanguage,
            Setting::OpenFolder => *target == MenuTarget::OpenFolderMode,
            Setting::DropFolder => *target == MenuTarget::DropFolder,
            Setting::ExternalFileOpen => *target == MenuTarget::ExternalFileOpen,
            Setting::UiFont | Setting::BodyFont | Setting::HeadingFont | Setting::CodeFont => {
                *target == MenuTarget::Font(setting)
            }
            Setting::WordCountUnit => *target == MenuTarget::WordCountUnit,
            Setting::QuickFont(_) | Setting::EditorFont | Setting::TerminalFont => {
                *target == MenuTarget::Font(setting)
            }
            Setting::MarkdownFontSize => *target == MenuTarget::MarkdownFontSize,
            Setting::LineHeight => *target == MenuTarget::LineHeight,
            Setting::LetterSpacing => *target == MenuTarget::LetterSpacing,
            Setting::ContentWidth => *target == MenuTarget::ContentWidth,
            Setting::ParagraphSpacing => *target == MenuTarget::ParagraphSpacing,
            Setting::FirstLineIndent => *target == MenuTarget::FirstLineIndent,
            Setting::FileIconThemes => *target == MenuTarget::FileIconThemes,
            Setting::FileTreeSortOrder => *target == MenuTarget::FileTreeSortOrder,
            Setting::StartupBehavior => *target == MenuTarget::StartupBehavior,
            Setting::DefaultFileLocation => *target == MenuTarget::DefaultFileLocation,
            Setting::ImageHost(_) => *target == MenuTarget::ImageHosts,
            Setting::MarkdownDropFileAction => *target == MenuTarget::MarkdownDropFileAction,
            Setting::ExportPreset => *target == MenuTarget::ExportPreset,
            Setting::ExportSubpagePreset => *target == MenuTarget::ExportSubpagePreset,
            Setting::TerminalOptionAsMeta => *target == MenuTarget::OptionAsMeta,
            Setting::TerminalShell => *target == MenuTarget::DefaultShell,
            Setting::NetworkProxy => *target == MenuTarget::NetworkProxy,
            _ => false,
        }
    }

    pub(crate) fn set_settings_project(&mut self, project: (Option<PathBuf>, Option<PathBuf>)) {
        // This window can be reused by a different editor. Never commit a draft to its workspace.
        if self.settings.project != project {
            self.cancel_image_picker();
        }
        if self.settings.project.0 != project.0
            && matches!(
                self.settings.editing,
                Some((Setting::ImageFolder | Setting::ImageName, _))
            )
        {
            self.settings_cancel_field();
        }
        if self.settings.project.0 != project.0 {
            self.settings.image_draft = None;
            if self.settings.selected == Setting::ImageWorkspaceOverride {
                self.settings.selected = self.image_location_row();
            }
        }
        self.settings.project = project;
        self.refresh_project_markdown();
        if (matches!(
            self.settings.selected,
            Setting::ImageFolder | Setting::ImageBrowse
        ) && !self.show_image_folder())
            || (self.settings.selected == Setting::ImageScope
                && self.workspace_config_root().is_none())
        {
            self.settings.selected = self.image_location_row();
        }
        self.request_redraw();
    }

    pub(crate) fn settings_workspace_config(&self) -> Option<PathBuf> {
        let root = self
            .settings
            .project
            .0
            .as_deref()
            .or_else(|| self.editor.root())?;
        Some(plinth_config::WorkspaceLayout::new(root).config_path())
    }

    pub(super) fn open_settings_workspace_config(&mut self) {
        let Some(path) = self.settings_workspace_config() else {
            return;
        };
        if !self.may_be_file(&path) {
            self.notify(
                NoticeKind::Warning,
                t!(
                    "settings-workspace-config-missing",
                    path = path.display().to_string()
                ),
            );
        } else if self.settings.standalone {
            self.link
                .shared
                .request(crate::plinth::Request::SettingsOpenFile(path));
        } else {
            self.close_settings();
            self.open_path(&path);
        }
    }

    /// 设置菜单触发器当前显示的值，布局和绘制使用同一段文字。
    pub(crate) fn settings_popup_label(&self, setting: Setting) -> Cow<'_, str> {
        use crate::layout::{
            content_width_label, default_eol_label, drop_folder_label, external_file_open_label,
            first_line_indent_label, font_size_label, front_matter_export_label, language_label,
            letter_spacing_label, line_height_label, open_folder_label, option_as_meta_label,
            paragraph_spacing_label, pdf_page_size_label, startup_behavior_label,
            sync_conflict_policy_label, word_count_unit_label,
        };

        let label = match setting {
            Setting::LightTheme => return Cow::Owned(self.theme_dropdown_label(false)),
            Setting::DarkTheme => return Cow::Owned(self.theme_dropdown_label(true)),
            Setting::ThemeOption(kind) => {
                self.theme_option_name(kind, self.theme_option_index(kind))
            }
            Setting::ThemeGroup {
                index,
                toggle: false,
            } => self.theme_group_choice_name(index, self.theme_group_choice_index(index)),
            Setting::Language => {
                if self.extensions_enabled()
                    && self.extensions.state.active_locale.is_some()
                    && let Some((_, loc)) = self.extensions.active_localization()
                {
                    return Cow::Borrowed(&loc.name);
                }
                language_label(self.config.language.unwrap_or_default())
            }
            Setting::OpenFolder => open_folder_label(self.config.open_folder_in_new_window),
            Setting::DropFolder => drop_folder_label(self.config.drop_folder.unwrap_or_default()),
            Setting::ExternalFileOpen => {
                external_file_open_label(self.config.external_file_open.unwrap_or_default())
            }
            Setting::QuickFont(slot) => return Cow::Owned(self.quick_font_label(slot)),
            Setting::UiFont | Setting::BodyFont | Setting::HeadingFont | Setting::CodeFont => {
                let list = plinth_config::font_list(self.font_value(setting).as_deref());
                return match list.as_slice() {
                    [] => Cow::Borrowed(t!("settings-font-follow-theme")),
                    [first] => Cow::Owned((*first).to_owned()),
                    [first, second] => Cow::Owned(format!("{first} → {second}")),
                    [first, second, rest @ ..] => {
                        Cow::Owned(format!("{first} → {second} +{}", rest.len()))
                    }
                };
            }
            Setting::WordCountUnit => word_count_unit_label(self.word_count_unit()),
            Setting::MarkdownFontSize => {
                let effective = (self.config.markdown_custom_font_size != Some(false))
                    .then_some(self.config.markdown_font_size)
                    .flatten();
                return Cow::Owned(font_size_label(effective));
            }
            Setting::LineHeight => {
                return Cow::Owned(line_height_label(self.config.markdown_line_height));
            }
            Setting::LetterSpacing => {
                return Cow::Owned(letter_spacing_label(self.config.markdown_letter_spacing));
            }
            Setting::ContentWidth => {
                return Cow::Owned(content_width_label(
                    self.config.markdown_content_width,
                    self.config.markdown_text_width,
                ));
            }
            Setting::ParagraphSpacing => {
                return Cow::Owned(paragraph_spacing_label(
                    self.config.markdown_paragraph_spacing,
                ));
            }
            Setting::FirstLineIndent => {
                return Cow::Owned(first_line_indent_label(self.markdown_first_line_indent()));
            }
            Setting::DefaultLineEnding => {
                default_eol_label(self.config.default_line_ending.unwrap_or_default())
            }
            Setting::FileTreeSortOrder => file_tree_sort_order_label(self.file_tree_sort_order()),
            Setting::LayoutPreset => layout_preset_label(self.effective_layout_preset()),
            Setting::TabBarMode => tab_bar_mode_label(self.effective_tab_bar_mode()),
            Setting::EditorSurface | Setting::SidebarSurface => setting
                .segmented_labels()
                .and_then(|labels| labels.get(self.segmented_index(setting)))
                .map_or("", |label| label()),
            Setting::TabStyle => tab_style_label(self.effective_tab_style()),
            Setting::IconStyle => icon_style_label(self.effective_icon_style()),
            Setting::FileIconThemes => {
                return Cow::Borrowed(self.file_icon_label(self.file_icon_choice()));
            }
            Setting::FileIcons => match self.effective_file_icons() {
                plinth_config::FileIcons::Plinth => t!("settings-file-icons-plinth"),
                plinth_config::FileIcons::System => t!("settings-file-icons-system"),
            },
            Setting::TreeMenuStyle => tree_menu_style_label(self.effective_tree_menu_style()),
            Setting::StartupBehavior => {
                startup_behavior_label(self.config.effective_startup_behavior())
            }
            Setting::StatusBarSettings => {
                let idx = plinth_config::StatusBarMode::ALL
                    .iter()
                    .position(|&m| m == self.status_bar_mode())
                    .unwrap_or(0);
                Setting::StatusBarMode
                    .segmented_labels()
                    .and_then(|labels| labels.get(idx))
                    .map_or("", |label| label())
            }
            Setting::MotionSettings => {
                let master = self.switch_on(Setting::UiAnimations);
                if !master {
                    t!("settings-motion-summary-off")
                } else if plinth_config::Motion::ALL
                    .into_iter()
                    .all(|m| self.config.ui_motion.enabled(m))
                {
                    t!("settings-motion-summary-on")
                } else {
                    t!("settings-motion-summary-custom")
                }
            }
            Setting::AdvancedSettings => "",
            Setting::SourceDiffSettings => {
                return Cow::Owned(format!(
                    "{:.0} px",
                    self.config.editor_size.unwrap_or(CODE_FONT)
                ));
            }
            Setting::TemplateSettings => self
                .config
                .templates_folder
                .as_deref()
                .unwrap_or("templates"),
            #[cfg(not(target_arch = "wasm32"))]
            Setting::Desktop(
                crate::layout::DesktopSetting::RecoveryCopies
                | crate::layout::DesktopSetting::ThemeFiles,
            ) => "",
            Setting::ImageLocation => {
                let label = Setting::ImageBase(self.image_location()).label();
                let path = self.image_folder_input();
                if self.image_location().has_path() && !path.is_empty() {
                    return Cow::Owned(format!("{label} · {path}"));
                }
                label
            }
            Setting::ImageUploads => {
                if self.config.markdown_image_upload != Some(true) {
                    t!("host-disabled")
                } else {
                    let mode = if self.host_summary().2 {
                        t!("host-automatic")
                    } else {
                        t!("host-manual")
                    };
                    let name = self.host_value(crate::app::image_hosts::Field::Profile);
                    return Cow::Owned(format!("{name} · {mode}"));
                }
            }
            Setting::ImageDetails => {
                let syntax = if self.config.markdown_image_html == Some(true) {
                    "HTML"
                } else {
                    "Markdown"
                };
                let path = match self.effective_image_path_style() {
                    plinth_config::ImagePathStyle::Relative => t!("settings-image-path-relative"),
                    plinth_config::ImagePathStyle::DotSlash => t!("settings-image-path-dot-slash"),
                    plinth_config::ImagePathStyle::Absolute => t!("settings-image-path-absolute"),
                };
                return Cow::Owned(format!("{syntax} · {path}"));
            }
            Setting::DefaultFileLocation => {
                if let Some(path) = self
                    .config
                    .default_file_location
                    .as_deref()
                    .filter(|p| !p.trim().is_empty())
                {
                    return Cow::Owned(
                        plinth_editor::display_name(std::path::Path::new(path)).into_owned(),
                    );
                }
                t!("settings-default-file-location-none")
            }
            Setting::ImageHost(field) => return Cow::Owned(self.host_value(field)),
            Setting::MarkdownDropFileAction => {
                crate::layout::drop_file_action_label(self.effective_drop_file_action())
            }
            Setting::ExportPreset => {
                let idx = self
                    .registries
                    .export_presets
                    .presets
                    .iter()
                    .position(|p| p.id == self.registries.export_presets.active_id)
                    .unwrap_or(0);
                return self.export_preset_label(idx);
            }
            Setting::ExportSubpagePreset => {
                return self.export_preset_label(self.export_subpage_selected_index());
            }
            Setting::ExportPdfPageSize => {
                pdf_page_size_label(self.config.export_pdf_page_size.unwrap_or_default())
            }
            Setting::ExportMarkdownFrontMatter => front_matter_export_label(
                self.config.export_markdown_front_matter.unwrap_or_default(),
            ),
            Setting::SyncConflictPolicy => {
                sync_conflict_policy_label(self.config.sync_conflict_policy.unwrap_or_default())
            }
            Setting::TerminalPosition if self.terminal_right() => {
                t!("settings-terminal-position-right")
            }
            Setting::TerminalPosition => t!("settings-terminal-position-bottom"),
            Setting::TerminalTabPosition if self.config.terminal_vertical_tabs == Some(true) => {
                t!("settings-terminal-tab-position-right")
            }
            Setting::TerminalTabPosition => t!("settings-terminal-tab-position-top"),
            Setting::TerminalOptionAsMeta => option_as_meta_label(
                self.config
                    .option_as_meta
                    .unwrap_or(plinth_config::OptionAsMeta::Left),
            ),
            Setting::TerminalShell => match self.configured_shell() {
                Some(shell) => return Cow::Owned(shell.name),
                None => t!("settings-terminal-shell-default"),
            },
            Setting::NetworkProxy => match plinth_editor::proxy::mode_from_config(
                self.config.system_proxy,
                self.config.network_proxy.as_deref(),
            ) {
                plinth_editor::proxy::ProxyMode::System => t!("settings-network-proxy-system"),
                plinth_editor::proxy::ProxyMode::Direct => t!("settings-network-proxy-direct"),
                plinth_editor::proxy::ProxyMode::Custom(url) => return Cow::Owned(url),
            },
            Setting::UpdateChannel => update_channel_label(self.effective_update_channel()),
            _ => "",
        };
        Cow::Borrowed(label)
    }
}
