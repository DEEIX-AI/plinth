//! 设置页分段控件的状态读取与切换分发。

use super::*;
use plinth_config::{SurfaceStyle, TabStyle};

const TAB_STYLES: [Option<TabStyle>; 3] = [None, Some(TabStyle::Pill), Some(TabStyle::Joined)];

fn surface_index(value: Option<SurfaceStyle>) -> usize {
    SurfaceStyle::ALL
        .iter()
        .position(|&style| style == value.unwrap_or_default())
        .unwrap_or(0)
}

impl App {
    fn set_surface(
        &mut self,
        index: usize,
        field: fn(&mut plinth_config::Config) -> &mut Option<SurfaceStyle>,
    ) {
        if let Some(&style) = SurfaceStyle::ALL.get(index) {
            self.set_workspace_appearance((style != SurfaceStyle::Theme).then_some(style), field);
        }
    }

    fn set_workspace_appearance<T: Copy>(
        &mut self,
        value: Option<T>,
        field: fn(&mut plinth_config::Config) -> &mut Option<T>,
    ) {
        let previous = std::mem::replace(field(&mut self.config), value);
        if !self.try_save_config() {
            *field(&mut self.config) = previous;
        }
        self.relayout();
        self.request_redraw();
    }

    /// 返回选中项下标。正文宽度滑杆和文档菜单共用同一档位。
    pub(crate) fn segmented_index(&self, setting: Setting) -> usize {
        match setting {
            Setting::Theme => THEME_CHOICES
                .iter()
                .position(|(c, _)| *c == self.theme.choice)
                .unwrap_or(0),
            Setting::FirstLineIndent => usize::from(self.markdown_first_line_indent() > 0),
            Setting::ContentWidth => match self
                .config
                .markdown_text_width
                .filter(|_| self.config.markdown_content_width.is_none())
            {
                Some(plinth_config::TextWidth::Narrow) => 0,
                Some(plinth_config::TextWidth::Standard) => 1,
                Some(plinth_config::TextWidth::Wide) => 2,
                Some(plinth_config::TextWidth::Full) => 3,
                None => {
                    let w = self.markdown_content_width();
                    if w < 660.0 {
                        0
                    } else if w <= 860.0 {
                        1
                    } else if w < 10_000.0 {
                        2
                    } else {
                        3
                    }
                }
            },
            Setting::LayoutPreset => match self.effective_layout_preset() {
                plinth_config::LayoutPreset::Minimal => 0,
                plinth_config::LayoutPreset::Document => 1,
                plinth_config::LayoutPreset::Workbench => 2,
            },
            Setting::SidebarSurface => surface_index(self.config.ui_sidebar_surface),
            Setting::EditorSurface => surface_index(self.config.ui_editor_surface),
            Setting::TabStyle => TAB_STYLES
                .iter()
                .position(|v| *v == self.config.ui_tab_style)
                .unwrap_or(0),
            Setting::TabBarMode => match self.effective_tab_bar_mode() {
                plinth_config::TabBarMode::MultiOnly => 0,
                plinth_config::TabBarMode::Always => 1,
            },
            Setting::FileIcons => plinth_config::FileIcons::ALL
                .iter()
                .position(|&choice| choice == self.effective_file_icons())
                .unwrap_or(0),
            Setting::IconStyle => plinth_config::IconStyle::ALL
                .iter()
                .position(|&s| s == self.effective_icon_style())
                .unwrap_or(0),
            Setting::FilesVisibility => plinth_config::FileTreeVisibility::ALL
                .iter()
                .position(|&mode| mode == self.config.files_visibility.unwrap_or_default())
                .unwrap_or_default(),
            Setting::FilesFilterMode => plinth_config::FileFilterMode::ALL
                .iter()
                .position(|&mode| mode == self.config.files_filter_mode.unwrap_or_default())
                .unwrap_or_default(),
            Setting::TreeMenuStyle => match self.effective_tree_menu_style() {
                plinth_config::TreeMenuStyle::NoteFirst => 0,
                plinth_config::TreeMenuStyle::FileExplorer => 1,
            },
            Setting::TreeDoubleClick => match self.effective_tree_double_click() {
                plinth_config::TreeDoubleClick::StandaloneWindow => 0,
                plinth_config::TreeDoubleClick::CurrentWindow => 1,
            },
            Setting::StatusBarMode => plinth_config::StatusBarMode::ALL
                .iter()
                .position(|&m| m == self.status_bar_mode())
                .unwrap_or(2),
            Setting::TextDirection => plinth_config::TextDirection::ALL
                .iter()
                .position(|&d| d == self.markdown_text_direction())
                .unwrap_or(0),
            Setting::TrashDestination => plinth_config::TrashDestination::ALL
                .iter()
                .position(|&d| d == self.trash_destination())
                .unwrap_or(0),
            Setting::DefaultFileExtension => plinth_config::DefaultNoteExt::ALL
                .iter()
                .position(|&ext| ext == self.default_file_extension())
                .unwrap_or(0),
            Setting::DefaultFileName => plinth_config::DefaultFileName::ALL
                .iter()
                .position(|&mode| mode == self.default_file_name())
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
            Setting::MarkdownDefaultView => match self.preferred_markdown_mode() {
                plinth_editor::PreviewMode::Source => 1,
                _ => 0,
            },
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
            Setting::MarkdownIndentSize => {
                match self.config.markdown_indent_size.unwrap_or_default() {
                    plinth_config::MarkdownIndentSize::Two => 0,
                    plinth_config::MarkdownIndentSize::Four => 1,
                }
            }
            Setting::MarkdownMathAlign => match self.markdown_math_align() {
                plinth_config::MathAlign::Center => 0,
                plinth_config::MathAlign::Left => 1,
            },
            Setting::LineNumbers => plinth_config::LineNumbers::ALL
                .iter()
                .position(|&m| m == self.line_numbers_mode())
                .unwrap_or(0),
            Setting::ImageSyntax => usize::from(self.config.markdown_image_html == Some(true)),
            Setting::ImageAlt => usize::from(self.config.markdown_image_empty_alt == Some(true)),
            Setting::ImageInsertAction => plinth_config::ImageInsertAction::ALL
                .iter()
                .position(|&a| a == self.effective_image_insert_action())
                .unwrap_or(0),
            Setting::ImageRelativePath => plinth_config::ImagePathStyle::ALL
                .iter()
                .position(|&s| s == self.effective_image_path_style())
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
            #[cfg(feature = "experimental-modules")]
            Setting::SyncFormChannel => self
                .settings
                .sync_subpage()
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
            Setting::UpdateChannel => match self.effective_update_channel() {
                plinth_config::UpdateChannel::Stable => 0,
                plinth_config::UpdateChannel::Beta => 1,
            },
            Setting::SidebarDensity => match self.config.ui_sidebar_density.unwrap_or_default() {
                plinth_config::UiDensity::Compact => 0,
                plinth_config::UiDensity::Comfortable => 1,
            },
            _ => 0,
        }
    }

    /// 切换分段控件 `setting` 到第 `index` 段，并播放滑块过渡动画。
    pub(in crate::app) fn set_segmented_choice(&mut self, setting: Setting, index: usize) {
        if self.workspace_controls_attachment(setting) {
            return;
        }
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
            Setting::FirstLineIndent => {
                self.config.markdown_first_line_indent = (index >= 1).then_some(2);
                self.save_config();
                self.request_redraw();
            }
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
            Setting::SidebarSurface => self.set_surface(index, |c| &mut c.ui_sidebar_surface),
            Setting::EditorSurface => self.set_surface(index, |c| &mut c.ui_editor_surface),
            Setting::TabStyle => {
                if let Some(&style) = TAB_STYLES.get(index) {
                    self.set_workspace_appearance(style, |c| &mut c.ui_tab_style);
                }
            }
            Setting::TabBarMode => {
                if let Some(&choice) = plinth_config::TabBarMode::ALL.get(index) {
                    self.set_tab_bar_mode(choice);
                }
            }
            Setting::FileIcons => self.choose_file_icons(index),
            Setting::IconStyle => {
                if let Some(&choice) = plinth_config::IconStyle::ALL.get(index) {
                    self.set_icon_style(choice);
                }
            }
            Setting::FilesVisibility => {
                if let Some(&mode) = plinth_config::FileTreeVisibility::ALL.get(index) {
                    self.set_files_visibility(mode);
                }
            }
            Setting::FilesFilterMode => {
                if let Some(&mode) = plinth_config::FileFilterMode::ALL.get(index) {
                    self.config.files_filter_mode = Some(mode);
                    self.apply_file_filters();
                    self.save_config();
                    self.request_redraw();
                }
            }
            Setting::TreeMenuStyle => {
                if let Some(&choice) = plinth_config::TreeMenuStyle::ALL.get(index) {
                    self.set_tree_menu_style(choice);
                }
            }
            Setting::TreeDoubleClick => {
                if let Some(&choice) = plinth_config::TreeDoubleClick::ALL.get(index) {
                    self.set_tree_double_click(choice);
                }
            }
            Setting::StatusBarMode => {
                if let Some(&mode) = plinth_config::StatusBarMode::ALL.get(index) {
                    self.set_status_bar_mode(mode);
                }
            }
            Setting::TextDirection => {
                if let Some(&dir) = plinth_config::TextDirection::ALL.get(index) {
                    self.set_markdown_text_direction(dir);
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
            Setting::DefaultFileName => {
                if let Some(&choice) = plinth_config::DefaultFileName::ALL.get(index) {
                    self.set_default_file_name(choice);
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
            Setting::MarkdownDefaultView => {
                if let Some(&choice) = plinth_config::MarkdownDefaultView::ALL.get(index) {
                    self.set_markdown_default_view(choice);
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
            Setting::MarkdownIndentSize => {
                if let Some(&choice) = plinth_config::MarkdownIndentSize::ALL.get(index) {
                    self.config.markdown_indent_size = Some(choice);
                    self.editor.set_markdown_indent(Some(choice.spaces()));
                    self.save_config();
                    self.relayout();
                    self.request_redraw();
                }
            }
            Setting::MarkdownMathAlign => {
                if let Some(&choice) = plinth_config::MathAlign::ALL.get(index) {
                    self.set_markdown_math_align(choice);
                }
            }
            Setting::ImageSyntax | Setting::ImageAlt => {
                if setting == Setting::ImageSyntax {
                    self.config.markdown_image_html = Some(index == 1);
                } else {
                    self.config.markdown_image_empty_alt = Some(index == 1);
                }
                self.save_config();
                self.request_redraw();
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
            #[cfg(feature = "experimental-modules")]
            Setting::SyncFormChannel => {
                if let Some(&choice) = plinth_config::sync::SyncChannelKind::ALL.get(index) {
                    self.set_sync_form_channel(choice);
                }
            }
            Setting::TerminalPosition => self.set_terminal_position(index == 1),
            Setting::TerminalTabPosition => self.set_terminal_tab_position(index == 1),
            Setting::UpdateChannel => {
                if let Some(&choice) = plinth_config::UpdateChannel::ALL.get(index) {
                    self.set_update_channel(choice);
                }
            }
            Setting::SidebarDensity => {
                let density = if index == 1 {
                    plinth_config::UiDensity::Comfortable
                } else {
                    plinth_config::UiDensity::Compact
                };
                self.config.ui_sidebar_density = Some(density);
                self.save_config();
                self.relayout();
                self.request_redraw();
            }
            Setting::LineNumbers => {
                if let Some(&mode) = plinth_config::LineNumbers::ALL.get(index) {
                    self.set_line_numbers_mode(mode);
                }
            }
            _ => {}
        }
    }
}
