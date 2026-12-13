//! 文档右上角浮动操作按钮（`⋮`）与下拉菜单状态。

use plinth_i18n::t;

use super::*;
use crate::keymap::Action;

/// 右上角浮动操作按钮的总宽度（逻辑像素）。
pub(crate) const DOC_ACTIONS_W: f32 = 28.0;
/// 右上角浮动操作按钮的高度（逻辑像素）。
pub(crate) const DOC_ACTIONS_H: f32 = 28.0;
/// 写作工作区编辑区上方二级导航条高度（逻辑像素，`.view-header`）。
pub(crate) const VIEW_HEADER_H: f32 = 36.0;

/// 右上角浮动操作栏中的按钮。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocActionButton {
    /// 展开或切换页内文档目录（`≡`）。
    Outline,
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
            LayoutPreset::Minimal => self.set_sidebar(false),
            LayoutPreset::Document | LayoutPreset::Workbench => self.set_sidebar(true),
        }
        self.save_config();
        self.relayout();
        self.request_redraw();
    }

    /// 右上角操作按钮（`⋮`）的命中矩形。
    pub(crate) fn doc_action_rects(&self) -> [(Rect, DocActionButton); 1] {
        let capsule = self.layout.doc_actions;
        if capsule.w <= 0.0 || capsule.h <= 0.0 {
            return [(Rect::default(), DocActionButton::More)];
        }
        [(capsule, DocActionButton::More)]
    }

    /// 处理点击右上角操作按钮或页内目录开关的动作。
    pub(in crate::app) fn click_doc_action(&mut self, button: DocActionButton) {
        match button {
            DocActionButton::Outline => {
                self.panels.outline.mode = crate::app::OutlineMode::Outline;
                self.show_outline();
            }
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
        self.overlays.menu_button = Some(MenuButton::DocMore);
        self.open_context_menu(
            MenuTarget::DocumentMore,
            (more_rect.right(), more_rect.bottom() + 4.0),
        );
    }

    /// 构造右上角「⋮」更多操作下拉菜单。
    pub(in crate::app) fn doc_more_menu_entries(
        &self,
    ) -> Vec<crate::app::input::context_menu::MenuEntry> {
        use crate::app::input::context_menu::{MenuCommand, MenuEntry, content_width_preset_menu};
        use plinth_config::LayoutPreset;

        let doc = self.editor.active();
        let has_doc = doc.is_some();
        let has_path = doc.and_then(|d| d.path.as_deref()).is_some();
        let editable = doc.is_some_and(|d| d.readonly_reason().is_none());
        let can_export = self.desktop_menu_state(Action::ExportPdf).enabled;
        let presets = vec![
            MenuEntry::Item(MenuCommand::LayoutPreset(LayoutPreset::Minimal), true),
            MenuEntry::Item(MenuCommand::LayoutPreset(LayoutPreset::Document), true),
            MenuEntry::Item(MenuCommand::LayoutPreset(LayoutPreset::Workbench), true),
        ];
        let export = vec![
            MenuEntry::Item(
                MenuCommand::DesktopAction(Action::ExportMarkdown),
                can_export,
            ),
            MenuEntry::Item(MenuCommand::DesktopAction(Action::ExportHtml), can_export),
            MenuEntry::Item(MenuCommand::DesktopAction(Action::ExportPdf), can_export),
        ];
        let mut items = Vec::new();
        if !self.window.standalone_doc {
            items.push(MenuEntry::Submenu(
                t!("menu-layout-preset-group").to_owned(),
                None,
                presets,
            ));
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
            items.push(MenuEntry::Separator);
        }
        items.extend([
            MenuEntry::Submenu(
                t!("menu-text-width").to_owned(),
                None,
                content_width_preset_menu(),
            ),
            MenuEntry::Item(
                MenuCommand::DesktopAction(Action::MarkdownSourceMode),
                self.desktop_menu_state(Action::MarkdownSourceMode).enabled,
            ),
            MenuEntry::Item(
                MenuCommand::DesktopAction(Action::ToggleHideMarkdownSyntax),
                self.desktop_menu_state(Action::ToggleHideMarkdownSyntax)
                    .enabled,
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
            MenuEntry::Item(
                MenuCommand::DesktopAction(Action::AlwaysOnTop),
                self.desktop_menu_state(Action::AlwaysOnTop).enabled,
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
            MenuEntry::Item(MenuCommand::DesktopAction(Action::ToggleStatusBar), true),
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
        items.extend([
            MenuEntry::Item(
                MenuCommand::OpenInStandaloneWindow,
                !self.window.standalone_doc && has_path,
            ),
            MenuEntry::Item(
                MenuCommand::DesktopAction(Action::ToggleReadOnly),
                self.desktop_menu_state(Action::ToggleReadOnly).enabled,
            ),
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
            MenuEntry::Separator,
            MenuEntry::Item(MenuCommand::DesktopAction(Action::Settings), true),
        ]);
        if self.window.standalone_doc {
            items.retain(|e| !matches!(e, MenuEntry::Item(MenuCommand::OpenInStandaloneWindow, _)));
        }
        items
    }
}
