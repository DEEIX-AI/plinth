//! 文档右上角浮动操作按钮（`⋮`）与下拉菜单状态。

use plinth_i18n::t;

use super::*;
use crate::keymap::Action;

/// 右上角单个操作按钮的宽度（逻辑像素）。
pub(crate) const DOC_ACTIONS_W: f32 = 28.0;
/// 右上角浮动操作按钮的高度（逻辑像素）。
pub(crate) const DOC_ACTIONS_H: f32 = 28.0;
/// 写作工作区编辑区上方二级导航条高度（逻辑像素，`.view-header`）。
pub(crate) const VIEW_HEADER_H: f32 = 36.0;

/// 右上角浮动操作栏中的按钮。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocActionButton {
    /// 打开更多操作菜单（`⋮`）。
    More,
}

impl App {
    /// 一键应用界面布局预设，重置单项覆盖并立即重新排布界面。
    pub(crate) fn apply_layout_preset(&mut self, preset: plinth_config::LayoutPreset) {
        use plinth_config::LayoutPreset;
        self.config.ui_layout_preset = Some(preset);
        self.config.ui_tab_bar_mode = None;
        self.config.status_bar = None;
        match preset {
            LayoutPreset::Minimal => {
                self.set_sidebar(false);
                self.set_right_sidebar(false);
            }
            LayoutPreset::Document | LayoutPreset::Workbench => self.set_sidebar(true),
        }
        self.save_config();
        self.relayout();
        self.request_redraw();
    }

    /// 右上角操作按钮（`⋮`）的命中矩形。
    pub(crate) fn doc_action_rects(&self) -> Vec<(Rect, DocActionButton)> {
        self.doc_action_positions().collect()
    }

    /// 动画期间每个控件都要判断高亮，按需查找位置，避免反复分配列表。
    pub(in crate::app) fn doc_action_positions(
        &self,
    ) -> impl Iterator<Item = (Rect, DocActionButton)> + '_ {
        let area = self.layout.doc_actions;
        let more = if area.w < DOC_ACTIONS_W || area.h <= 0.0 {
            Rect::default()
        } else {
            Rect::new(area.right() - DOC_ACTIONS_W, area.y, DOC_ACTIONS_W, area.h)
        };
        std::iter::once((more, DocActionButton::More))
    }

    /// 处理点击右上角操作按钮。
    pub(in crate::app) fn click_doc_action(&mut self, button: DocActionButton) {
        match button {
            DocActionButton::More => self.open_doc_more_menu(),
        }
    }

    /// 打开右上角「⋮」更多操作下拉菜单。
    pub(in crate::app) fn open_doc_more_menu(&mut self) {
        use crate::app::input::context_menu::{MenuButton, MenuTarget};
        let more_rect = self.doc_action_rects()[0].0;
        if more_rect.w <= 0.0 {
            return;
        }
        self.open_button_menu(
            MenuButton::DocMore,
            MenuTarget::DocumentMore,
            (more_rect.right(), more_rect.bottom() + 4.0),
        );
    }

    /// 构造右上角「⋮」更多操作下拉菜单。
    ///
    /// 仅保留当前文档的阅读版式、查找/结构/分栏与交付/路径操作；布局预设、窗口置顶与状态栏
    /// 归入主菜单「视图」。侧栏底部设置入口不可见时动态追加「设置…」。
    pub(in crate::app) fn doc_more_menu_entries(
        &self,
    ) -> Vec<crate::app::input::context_menu::MenuEntry> {
        use crate::app::input::context_menu::{MenuCommand, MenuEntry};

        let doc = self.editor.active();
        let has_doc = doc.is_some();
        let is_markdown =
            doc.is_some_and(|d| d.preview_kind() == Some(plinth_editor::PreviewKind::Markdown));
        let has_path = doc.and_then(|d| d.path.as_deref()).is_some();
        let editable = doc.is_some_and(|d| d.readonly_reason().is_none());
        let can_export = self.desktop_menu_state(Action::ExportPdf).enabled;
        let can_export_image = self.desktop_menu_state(Action::ExportImage).enabled;
        let can_export_last = self.desktop_menu_state(Action::ExportLastSettings).enabled;
        let export = vec![
            MenuEntry::Item(
                MenuCommand::DesktopAction(Action::ExportMarkdown),
                can_export,
            ),
            MenuEntry::Item(MenuCommand::DesktopAction(Action::ExportHtml), can_export),
            MenuEntry::Item(MenuCommand::DesktopAction(Action::ExportPdf), can_export),
            MenuEntry::Item(
                MenuCommand::DesktopAction(Action::ExportImage),
                can_export_image,
            ),
            MenuEntry::Separator,
            MenuEntry::Item(
                MenuCommand::DesktopAction(Action::ExportLastSettings),
                can_export_last,
            ),
            MenuEntry::Item(MenuCommand::DesktopAction(Action::OpenExportSettings), true),
        ];
        let mut items = Vec::new();
        if self.layout.app_menu_button.w <= 0.0
            && !self.sidebar_footer_present()
            && let Some(update) = self.window_update()
        {
            items.push(MenuEntry::Item(
                MenuCommand::ApplyUpdate(update),
                update.enabled(),
            ));
            items.push(MenuEntry::Separator);
        }
        items.extend([
            MenuEntry::TextWidth(is_markdown),
            MenuEntry::Submenu(
                t!("menu-edit-mode-group").to_owned(),
                Some(crate::app::desktop_menu::spec::MenuAnchorIcon::Code),
                vec![
                    MenuEntry::Item(
                        MenuCommand::DesktopAction(Action::MarkdownLivePreview),
                        self.desktop_menu_state(Action::MarkdownLivePreview).enabled,
                    ),
                    MenuEntry::Item(
                        MenuCommand::DesktopAction(Action::MarkdownSourceView),
                        self.desktop_menu_state(Action::MarkdownSourceView).enabled,
                    ),
                    MenuEntry::Item(
                        MenuCommand::DesktopAction(Action::MarkdownSplitPreview),
                        self.desktop_menu_state(Action::MarkdownSplitPreview)
                            .enabled,
                    ),
                ],
            ),
            MenuEntry::Item(
                MenuCommand::DesktopAction(Action::ToggleHideMarkdownSyntax),
                doc.is_some_and(|d| {
                    d.preview_kind() == Some(plinth_editor::PreviewKind::Markdown)
                        && d.preview_mode() != plinth_editor::PreviewMode::Source
                }),
            ),
            MenuEntry::Item(
                MenuCommand::DesktopAction(Action::MarkdownFocusMode),
                self.desktop_menu_state(Action::MarkdownFocusMode).enabled,
            ),
            MenuEntry::Item(
                MenuCommand::DesktopAction(Action::MarkdownTypewriterMode),
                self.desktop_menu_state(Action::MarkdownTypewriterMode)
                    .enabled,
            ),
            MenuEntry::Separator,
            MenuEntry::Item(
                MenuCommand::DesktopAction(Action::Find),
                self.desktop_menu_state(Action::Find).enabled,
            ),
            MenuEntry::Item(
                MenuCommand::DesktopAction(Action::ShowOutline),
                has_doc && self.outline_view_available(),
            ),
        ]);
        if self.note_properties_available() {
            let mut prop_entries = self.property_menu(None);
            prop_entries.push(MenuEntry::Separator);
            prop_entries.push(MenuEntry::Item(MenuCommand::PropertyImportYaml, editable));
            items.push(MenuEntry::Submenu(
                t!("properties-add").to_owned(),
                None,
                prop_entries,
            ));
        }
        if self.editor.panes.is_split() {
            items.push(MenuEntry::Item(
                MenuCommand::DesktopAction(Action::Unsplit),
                true,
            ));
        } else {
            items.push(MenuEntry::Item(
                MenuCommand::DesktopAction(Action::SplitRight),
                has_doc,
            ));
        }
        items.push(MenuEntry::Item(
            MenuCommand::DesktopAction(Action::ToggleReadOnlyAll),
            self.desktop_menu_state(Action::ToggleReadOnlyAll).enabled,
        ));
        if !self.window.standalone_doc {
            items.push(MenuEntry::Item(
                MenuCommand::OpenInStandaloneWindow,
                has_path,
            ));
        }
        items.extend([
            MenuEntry::Separator,
            MenuEntry::Submenu(
                t!("menu-export-group").to_owned(),
                Some(crate::app::desktop_menu::spec::MenuAnchorIcon::Export),
                export,
            ),
            MenuEntry::Item(
                MenuCommand::DesktopAction(Action::MarkdownCopy),
                self.desktop_menu_state(Action::MarkdownCopy).enabled,
            ),
            MenuEntry::Item(MenuCommand::CopyPath, has_path),
        ]);
        if !self.sidebar_footer_present() {
            items.push(MenuEntry::Separator);
            items.push(MenuEntry::Item(
                MenuCommand::DesktopAction(Action::Settings),
                true,
            ));
        }
        items
    }
}
