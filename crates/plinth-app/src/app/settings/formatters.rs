//! 设置页弹出菜单的分发与项目上下文同步。

use std::borrow::Cow;

use super::*;
use crate::layout::{
    file_tree_sort_order_label, layout_preset_label, tab_bar_mode_label, tree_menu_style_label,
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
            Setting::ExportPresetsFile => normal(t!("settings-export-presets-file-btn"), true),
            Setting::CleanUnusedImages => {
                let has_scope = self.editor.root().is_some()
                    || self.editor.active().and_then(|d| d.path.as_ref()).is_some();
                normal(t!("settings-clean-unused-images-btn"), has_scope)
            }
            Setting::AgentInstallSkill
            | Setting::AgentSetupPrompt
            | Setting::AgentCliExamples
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

    /// 返回 `setting` 当前在界面上正弹出其关联菜单。
    pub(crate) fn settings_menu_open(&self, setting: Setting) -> bool {
        let Some(menu) = &self.overlays.context_menu else {
            return false;
        };
        let target = &menu.target;
        match setting {
            Setting::LightTheme => *target == MenuTarget::LightTheme,
            Setting::DarkTheme => *target == MenuTarget::DarkTheme,
            Setting::AccentColor => *target == MenuTarget::AccentColor,
            Setting::Language => *target == MenuTarget::SettingsLanguage,
            Setting::OpenFolder => *target == MenuTarget::OpenFolderMode,
            Setting::ExternalFileOpen => *target == MenuTarget::ExternalFileOpen,
            Setting::UiFont | Setting::BodyFont | Setting::HeadingFont | Setting::CodeFont => false,
            Setting::WordCountUnit => *target == MenuTarget::WordCountUnit,
            Setting::EditorFont | Setting::TerminalFont => *target == MenuTarget::Font(setting),
            Setting::MarkdownFontSize => *target == MenuTarget::MarkdownFontSize,
            Setting::LineHeight => *target == MenuTarget::LineHeight,
            Setting::LetterSpacing => *target == MenuTarget::LetterSpacing,
            Setting::ContentWidth => *target == MenuTarget::ContentWidth,
            Setting::ParagraphSpacing => *target == MenuTarget::ParagraphSpacing,
            Setting::FilesVisibility => *target == MenuTarget::FilesVisibility,
            Setting::FileTreeSortOrder => *target == MenuTarget::FileTreeSortOrder,
            Setting::StartupBehavior => *target == MenuTarget::StartupBehavior,
            Setting::DefaultFileLocation => *target == MenuTarget::DefaultFileLocation,
            Setting::DropFolder => *target == MenuTarget::DropFolder,
            Setting::MarkdownDropFileAction => *target == MenuTarget::MarkdownDropFileAction,
            Setting::SyncConflictPolicy => *target == MenuTarget::SyncConflictPolicy,
            Setting::ExportPreset => *target == MenuTarget::ExportPreset,
            Setting::ExportSubpagePreset => *target == MenuTarget::ExportSubpagePreset,
            Setting::TerminalOptionAsMeta => *target == MenuTarget::OptionAsMeta,
            Setting::TerminalShell => *target == MenuTarget::DefaultShell,
            Setting::NetworkProxy => *target == MenuTarget::NetworkProxy,
            _ => false,
        }
    }

    /// 返回分段控件 `setting` 当前选中段的下标（从 0 起）。
    pub(crate) fn segmented_index(&self, setting: Setting) -> usize {
        match setting {
            Setting::Theme => THEME_CHOICES
                .iter()
                .position(|(c, _)| *c == self.theme_choice)
                .unwrap_or(0),
            Setting::LayoutPreset => match self.effective_layout_preset() {
                plinth_config::LayoutPreset::Minimal => 0,
                plinth_config::LayoutPreset::Document => 1,
                plinth_config::LayoutPreset::Workbench => 2,
            },
            Setting::TabBarMode => match self.effective_tab_bar_mode() {
                plinth_config::TabBarMode::MultiOnly => 0,
                plinth_config::TabBarMode::Always => 1,
            },
            Setting::TreeMenuStyle => match self.effective_tree_menu_style() {
                plinth_config::TreeMenuStyle::NoteFirst => 0,
                plinth_config::TreeMenuStyle::FileExplorer => 1,
            },
            Setting::AutoSave => plinth_config::AutoSave::ALL
                .iter()
                .position(|&m| m == self.effective_auto_save())
                .unwrap_or(2),
            Setting::TrashDestination => plinth_config::TrashDestination::ALL
                .iter()
                .position(|&d| d == self.trash_destination())
                .unwrap_or(0),
            Setting::DefaultFileExtension => plinth_config::DefaultNoteExt::ALL
                .iter()
                .position(|&ext| ext == self.default_file_extension())
                .unwrap_or(0),
            Setting::AutoUpdateLinksOnRename => plinth_config::LinkUpdatePolicy::ALL
                .iter()
                .position(|&p| p == self.auto_update_links_policy())
                .unwrap_or(0),
            Setting::DefaultLineEnding => match self.config.default_line_ending.unwrap_or_default()
            {
                plinth_config::DefaultEol::Lf => 0,
                plinth_config::DefaultEol::CrLf => 1,
            },
            Setting::MarkdownFocus => match self.config.markdown_focus_mode() {
                plinth_config::FocusMode::Off => 0,
                plinth_config::FocusMode::Sentence => 1,
                plinth_config::FocusMode::Paragraph => 2,
            },
            Setting::MarkdownLinkClick => {
                match self.config.markdown_link_click.unwrap_or_default() {
                    plinth_config::LinkClickBehavior::Edit => 0,
                    plinth_config::LinkClickBehavior::Open => 1,
                }
            }
            Setting::MarkdownFrontMatterView => match self.markdown_front_matter_view() {
                plinth_config::FrontMatterView::Properties => 0,
                plinth_config::FrontMatterView::Source => 1,
                plinth_config::FrontMatterView::Hidden => 2,
            },
            Setting::MarkdownBulletMarker => match self.markdown_bullet_marker() {
                plinth_config::BulletMarker::Dash => 0,
                plinth_config::BulletMarker::Asterisk => 1,
                plinth_config::BulletMarker::Plus => 2,
            },
            Setting::MarkdownMathAlign => match self.markdown_math_align() {
                plinth_config::MathAlign::Center => 0,
                plinth_config::MathAlign::Left => 1,
            },
            Setting::ImageInsertAction => plinth_config::ImageInsertAction::ALL
                .iter()
                .position(|&a| a == self.image_insert_action())
                .unwrap_or(0),
            Setting::ImageRelativePath => plinth_config::ImagePathStyle::ALL
                .iter()
                .position(|&s| s == self.image_path_style())
                .unwrap_or(0),
            Setting::ExportPdfPageSize => {
                match self.config.export_pdf_page_size.unwrap_or_default() {
                    plinth_config::PdfPageSize::A4 => 0,
                    plinth_config::PdfPageSize::Letter => 1,
                    plinth_config::PdfPageSize::A5 => 2,
                }
            }
            Setting::ExportSubpagePdfPageSize => match self.export_subpage_preset().pdf_page_size {
                plinth_config::PdfPageSize::A4 => 0,
                plinth_config::PdfPageSize::Letter => 1,
                plinth_config::PdfPageSize::A5 => 2,
            },
            Setting::ExportImageScale => plinth_config::ExportImageScale::ALL
                .iter()
                .position(|&s| s == self.export_image_scale())
                .unwrap_or(1),
            Setting::ExportSubpageImageScale => plinth_config::ExportImageScale::ALL
                .iter()
                .position(|&s| {
                    s == plinth_config::ExportImageScale::from_f32(
                        self.export_subpage_preset().image_scale,
                    )
                })
                .unwrap_or(1),
            Setting::ExportAfterAction => plinth_config::ExportAfterAction::ALL
                .iter()
                .position(|&a| a == self.export_after_action())
                .unwrap_or(0),
            Setting::ExportMarkdownFrontMatter => {
                match self.config.export_markdown_front_matter.unwrap_or_default() {
                    plinth_config::FrontMatterExport::Keep => 0,
                    plinth_config::FrontMatterExport::Strip => 1,
                }
            }
            Setting::ExportSubpageMarkdownFrontMatter => {
                match self.export_subpage_preset().markdown_front_matter {
                    plinth_config::FrontMatterExport::Keep => 0,
                    plinth_config::FrontMatterExport::Strip => 1,
                }
            }
            Setting::SyncConflictPolicy => plinth_config::SyncConflictPolicy::ALL
                .iter()
                .position(|&p| p == self.sync_conflict_policy())
                .unwrap_or(0),
            Setting::SyncFormChannel => self
                .settings
                .sync_subpage
                .as_ref()
                .and_then(|sub| {
                    plinth_config::sync::SyncChannelKind::ALL
                        .iter()
                        .position(|&c| c == sub.draft.channel)
                })
                .unwrap_or(0),
            Setting::TerminalPosition => usize::from(self.terminal_right()),
            Setting::TerminalTabPosition => {
                usize::from(self.config.terminal_vertical_tabs == Some(true))
            }
            _ => 0,
        }
    }

    /// 切换分段控件 `setting` 到第 `index` 段，并播放滑块过渡动画。
    pub(in crate::app) fn set_segmented_choice(&mut self, setting: Setting, index: usize) {
        let prev = self.segmented_index(setting);
        if setting == Setting::Theme {
            if let Some(&(choice, _)) = THEME_CHOICES.get(index) {
                self.set_theme_choice(choice);
            }
            return;
        }
        if index != prev {
            self.settings.segment_slide = self
                .clock(crate::app::animation::VIEW_SLIDE)
                .map(|clock| (setting, prev, clock));
        }
        match setting {
            Setting::LayoutPreset => {
                let presets = [
                    plinth_config::LayoutPreset::Minimal,
                    plinth_config::LayoutPreset::Document,
                    plinth_config::LayoutPreset::Workbench,
                ];
                if let Some(&preset) = presets.get(index) {
                    self.apply_layout_preset(preset);
                }
            }
            Setting::TabBarMode => {
                if let Some(&choice) = plinth_config::TabBarMode::ALL.get(index) {
                    self.set_tab_bar_mode(choice);
                }
            }
            Setting::TreeMenuStyle => {
                if let Some(&choice) = plinth_config::TreeMenuStyle::ALL.get(index) {
                    self.set_tree_menu_style(choice);
                }
            }
            Setting::AutoSave => {
                if let Some(&choice) = plinth_config::AutoSave::ALL.get(index) {
                    self.set_auto_save_mode(choice);
                }
            }
            Setting::TrashDestination => {
                if let Some(&choice) = plinth_config::TrashDestination::ALL.get(index) {
                    self.set_trash_destination(choice);
                }
            }
            Setting::DefaultFileExtension => {
                if let Some(&choice) = plinth_config::DefaultNoteExt::ALL.get(index) {
                    self.set_default_file_extension(choice);
                }
            }
            Setting::AutoUpdateLinksOnRename => {
                if let Some(&choice) = plinth_config::LinkUpdatePolicy::ALL.get(index) {
                    self.set_auto_update_links_policy(choice);
                }
            }
            Setting::DefaultLineEnding => {
                if let Some(&choice) = plinth_config::DefaultEol::ALL.get(index) {
                    self.set_default_line_ending(choice);
                }
            }
            Setting::MarkdownFocus => {
                if let Some(&choice) = plinth_config::FocusMode::ALL.get(index) {
                    self.set_markdown_focus_mode(choice);
                }
            }
            Setting::MarkdownLinkClick => {
                if let Some(&choice) = plinth_config::LinkClickBehavior::ALL.get(index) {
                    self.set_markdown_link_click(choice);
                }
            }
            Setting::MarkdownFrontMatterView => {
                if let Some(&choice) = plinth_config::FrontMatterView::ALL.get(index) {
                    self.set_markdown_front_matter_view(choice);
                }
            }
            Setting::MarkdownBulletMarker => {
                if let Some(&choice) = plinth_config::BulletMarker::ALL.get(index) {
                    self.set_markdown_bullet_marker(choice);
                }
            }
            Setting::MarkdownMathAlign => {
                if let Some(&choice) = plinth_config::MathAlign::ALL.get(index) {
                    self.set_markdown_math_align(choice);
                }
            }
            Setting::ImageInsertAction => {
                if let Some(&choice) = plinth_config::ImageInsertAction::ALL.get(index) {
                    self.set_image_insert_action(choice);
                }
            }
            Setting::ImageRelativePath => {
                if let Some(&choice) = plinth_config::ImagePathStyle::ALL.get(index) {
                    self.set_image_path_style(choice);
                }
            }
            Setting::ExportPdfPageSize => {
                if let Some(&choice) = plinth_config::PdfPageSize::ALL.get(index) {
                    self.set_export_pdf_page_size(choice);
                }
            }
            Setting::ExportSubpagePdfPageSize => {
                if let Some(&choice) = plinth_config::PdfPageSize::ALL.get(index) {
                    self.set_export_subpage_pdf_page_size(choice);
                }
            }
            Setting::ExportImageScale => {
                if let Some(&choice) = plinth_config::ExportImageScale::ALL.get(index) {
                    self.set_export_image_scale(choice);
                }
            }
            Setting::ExportSubpageImageScale => {
                if let Some(&choice) = plinth_config::ExportImageScale::ALL.get(index) {
                    self.set_export_subpage_image_scale(choice);
                }
            }
            Setting::ExportAfterAction => {
                if let Some(&choice) = plinth_config::ExportAfterAction::ALL.get(index) {
                    self.set_export_after_action(choice);
                }
            }
            Setting::ExportMarkdownFrontMatter => {
                if let Some(&choice) = plinth_config::FrontMatterExport::ALL.get(index) {
                    self.set_export_markdown_front_matter(choice);
                }
            }
            Setting::ExportSubpageMarkdownFrontMatter => {
                if let Some(&choice) = plinth_config::FrontMatterExport::ALL.get(index) {
                    self.set_export_subpage_markdown_front_matter(choice);
                }
            }
            Setting::SyncConflictPolicy => {
                if let Some(&choice) = plinth_config::SyncConflictPolicy::ALL.get(index) {
                    self.set_sync_conflict_policy(choice);
                }
            }
            Setting::SyncFormChannel => {
                if let Some(&choice) = plinth_config::sync::SyncChannelKind::ALL.get(index) {
                    self.set_sync_form_channel(choice);
                }
            }
            Setting::TerminalPosition => self.set_terminal_position(index == 1),
            Setting::TerminalTabPosition => self.set_terminal_tab_position(index == 1),
            _ => {}
        }
    }

    pub(in crate::app) fn set_settings_language(&mut self, choice: plinth_i18n::LocaleChoice) {
        let had_external = self.extensions.state.active_locale.is_some()
            || plinth_i18n::external_locale().is_some();
        if had_external {
            self.extensions.state.active_locale = None;
            self.extensions.save_state();
            plinth_i18n::clear_external_locale();
        }
        if !had_external && self.config.language.unwrap_or_default() == choice {
            return;
        }
        self.config.language = Some(choice);
        crate::set_locale(choice.resolve());
        let _ = self.apply_fonts();
        self.settings_search_changed();
        self.save_config();
    }

    pub(crate) fn set_settings_project(&mut self, project: (Option<PathBuf>, Option<PathBuf>)) {
        self.settings.project = project;
        self.refresh_project_attribution();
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

    fn open_settings_workspace_config(&mut self) {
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
            files_visibility_label, font_size_label, front_matter_export_label, language_label,
            letter_spacing_label, line_height_label, open_folder_label, option_as_meta_label,
            paragraph_spacing_label, pdf_page_size_label, startup_behavior_label,
            sync_conflict_policy_label, word_count_unit_label,
        };

        let label = match setting {
            Setting::LightTheme => return Cow::Owned(self.theme_dropdown_label(false)),
            Setting::DarkTheme => return Cow::Owned(self.theme_dropdown_label(true)),
            Setting::AccentColor => match self.configured_accent_color() {
                Some(color) => {
                    if let Some(&(id, _)) = crate::app::settings::themes::ACCENT_PRESETS
                        .iter()
                        .find(|&&(_, hex)| plinth_theme::parse_hex_rgb(hex) == Some(color))
                    {
                        crate::app::settings::themes::accent_preset_label(id)
                    } else {
                        return Cow::Owned(plinth_theme::format_hex_rgb(color));
                    }
                }
                None => t!("settings-follow-theme"),
            },
            Setting::Language => {
                if self.extensions_enabled()
                    && let Some((_, loc)) = self.extensions.active_localization()
                {
                    return Cow::Borrowed(&loc.name);
                }
                language_label(self.config.language.unwrap_or_default())
            }
            Setting::OpenFolder => open_folder_label(self.config.open_folder_in_new_window),
            Setting::ExternalFileOpen => {
                external_file_open_label(self.config.external_file_open.unwrap_or_default())
            }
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
            Setting::DefaultLineEnding => {
                default_eol_label(self.config.default_line_ending.unwrap_or_default())
            }
            Setting::FilesVisibility => {
                files_visibility_label(self.config.files_visibility.unwrap_or_default())
            }
            Setting::FileTreeSortOrder => file_tree_sort_order_label(self.file_tree_sort_order()),
            Setting::LayoutPreset => layout_preset_label(self.effective_layout_preset()),
            Setting::TabBarMode => tab_bar_mode_label(self.effective_tab_bar_mode()),
            Setting::TreeMenuStyle => tree_menu_style_label(self.effective_tree_menu_style()),
            Setting::StartupBehavior => {
                startup_behavior_label(self.config.effective_startup_behavior())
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
            Setting::DropFolder => drop_folder_label(self.config.drop_folder.unwrap_or_default()),
            Setting::MarkdownDropFileAction => crate::layout::drop_file_action_label(
                self.config.markdown_drop_file_action.unwrap_or_default(),
            ),
            Setting::ExportPreset => {
                let idx = self
                    .export_presets
                    .presets
                    .iter()
                    .position(|p| p.id == self.export_presets.active_id)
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
            _ => "",
        };
        Cow::Borrowed(label)
    }

    /// 在 `setting` 所在行的下方弹出该设置项的菜单，或执行「连接 Agent」页中的复制/安装动作。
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
                let result = crate::theme::registry::ensure_directory()
                    .and_then(|path| crate::system::open_with_default_app(&path));
                if let Err(error) = result {
                    self.flash(t!("settings-link-open-failed", error = error.to_string()));
                }
                return;
            }
            #[cfg(not(target_arch = "wasm32"))]
            Setting::InstallTheme => {
                self.settings.selected = setting;
                self.pick(Pick::InstallTheme);
                return;
            }
            Setting::AgentInstallSkill => {
                copy_and_mark(self, "npx skills add DEEIX-AI/plinth");
                return;
            }
            Setting::AgentSetupPrompt => {
                copy_and_mark(
                    self,
                    "Install the Plinth skill and CLI by following https://github.com/DEEIX-AI/plinth/blob/main/docs/AGENT_INSTALL.md",
                );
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
                copy_and_mark(
                    self,
                    "plinth-cli ls\nplinth-cli outline notes/draft.md\nplinth-cli read notes/draft.md --json\nplinth-cli guide",
                );
                return;
            }
            Setting::AgentHookCommand => {
                copy_and_mark(
                    self,
                    "plinth-cli attr hook --workspace . --harness claude --event post --json",
                );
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
            Setting::AccentColor => MenuTarget::AccentColor,
            Setting::Language => MenuTarget::SettingsLanguage,
            Setting::OpenFolder => MenuTarget::OpenFolderMode,
            Setting::ExternalFileOpen => MenuTarget::ExternalFileOpen,
            Setting::WordCountUnit => MenuTarget::WordCountUnit,
            Setting::MarkdownFontSize => MenuTarget::MarkdownFontSize,
            Setting::LineHeight => MenuTarget::LineHeight,
            Setting::LetterSpacing => MenuTarget::LetterSpacing,
            Setting::ContentWidth => MenuTarget::ContentWidth,
            Setting::ParagraphSpacing => MenuTarget::ParagraphSpacing,
            Setting::DefaultLineEnding => MenuTarget::DefaultLineEnding,
            Setting::FilesVisibility => MenuTarget::FilesVisibility,
            Setting::FileTreeSortOrder => MenuTarget::FileTreeSortOrder,
            Setting::LayoutPreset => MenuTarget::LayoutPreset,
            Setting::TabBarMode => MenuTarget::TabBarMode,
            Setting::TreeMenuStyle => MenuTarget::TreeMenuStyle,
            Setting::StartupBehavior => MenuTarget::StartupBehavior,
            Setting::DefaultFileLocation => MenuTarget::DefaultFileLocation,
            Setting::DropFolder => MenuTarget::DropFolder,
            Setting::MarkdownDropFileAction => MenuTarget::MarkdownDropFileAction,
            Setting::SyncConflictPolicy => MenuTarget::SyncConflictPolicy,
            Setting::ExportPreset => MenuTarget::ExportPreset,
            Setting::ExportSubpagePreset => MenuTarget::ExportSubpagePreset,
            Setting::ExportPdfPageSize => MenuTarget::ExportPdfPageSize,
            Setting::ExportMarkdownFrontMatter => MenuTarget::ExportMarkdownFrontMatter,
            Setting::TerminalPosition => MenuTarget::TerminalPosition,
            Setting::TerminalTabPosition => MenuTarget::TerminalTabPosition,
            Setting::TerminalOptionAsMeta => MenuTarget::OptionAsMeta,
            Setting::EditorFont | Setting::TerminalFont => MenuTarget::Font(setting),
            Setting::TerminalShell => {
                self.settings.selected = setting;
                return self.open_context_menu(MenuTarget::DefaultShell, menu_below(row.control));
            }
            Setting::NetworkProxy => {
                self.settings.selected = setting;
                return self.open_context_menu(MenuTarget::NetworkProxy, menu_below(row.control));
            }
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
        format!(
            "- App: {} {}\n- OS: {} ({})\n- Locale: {}\n- Theme: {} ({})\n- Modules: terminal={}, extensions={} ({}), attribution={}\n- UI: animations={}",
            crate::layout::PRODUCT_NAME,
            crate::layout::version_label(),
            std::env::consts::OS,
            std::env::consts::ARCH,
            locale,
            self.active_theme.meta.id,
            mode,
            on_off(self.terminal_enabled()),
            on_off(self.extensions_enabled()),
            self.extensions.entries.len(),
            on_off(self.attribution_enabled()),
            on_off(self.animations_on()),
        )
    }
}
