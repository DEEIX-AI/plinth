//! 当前窗口的右栏内容和焦点。内置面板不依赖扩展开关。
use crate::app::{App, Focus};
use winit::keyboard::{Key, NamedKey};

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RightPanel {
    Outline,
    Tool(super::tools::Tool),
    Plugin { plugin_id: String, panel_id: String },
}

impl App {
    pub(crate) fn active_right_panel(&self) -> Option<&RightPanel> {
        self.panels.right_sidebar.active.as_ref()
    }

    pub(in crate::app) fn open_right_panel(&mut self, panel: RightPanel) {
        if !self.right_sidebar_button_shown() || self.settings.open {
            return;
        }
        if let RightPanel::Plugin {
            plugin_id,
            panel_id,
        } = &panel
            && !self
                .plugin_panels()
                .iter()
                .any(|p| p.plugin_id == *plugin_id && p.id == *panel_id)
        {
            self.refresh_plugin_commands();
            return;
        }
        if self.overlays.picker.open {
            self.close_picker();
        }
        // Reopening the outline should preserve folded headings and scroll position.
        if panel != RightPanel::Outline || self.active_right_panel() != Some(&panel) {
            self.select_right_panel(panel);
        }
        if self.right_sidebar_uses_sheet() {
            self.open_right_sidebar_sheet();
        } else {
            self.set_right_sidebar(true);
        }
        self.focus_right_panel();
    }

    pub(super) fn select_right_panel(&mut self, panel: RightPanel) {
        self.hits.panel.clear();
        self.panels.right_sidebar.plugin = Default::default();
        self.panels.right_sidebar.tools.clear_drill();
        self.panels.right_sidebar.tools.invalidate();
        let from = self.sidebar_tool();
        self.panels.right_sidebar.active = Some(panel);
        self.panels.right_sidebar.tab_fade = if from != self.sidebar_tool() {
            self.motion_clock(
                plinth_config::Motion::Sidebar,
                crate::app::animation::MOTION_BASE,
            )
            .map(|clock| (from, clock))
        } else {
            None
        };
        self.request_redraw();
    }

    /// 清除旧插件命中和待执行动作。内置面板保留选择和返回焦点。
    pub(in crate::app) fn sync_plugin_panel(&mut self) {
        self.panels.right_sidebar.tab_fade = None;
        // Toolbar hits and menus refer to the current registry by index.
        use crate::app::input::{ArmedPress, context_menu::MenuTarget};
        if matches!(
            self.pointer.armed_press,
            Some(ArmedPress::SidebarTab { .. } | ArmedPress::SidebarTool(_))
        ) {
            self.pointer.armed_press = None;
        }
        if matches!(
            self.overlays.context_menu.as_ref().map(|menu| &menu.target),
            Some(MenuTarget::SidebarToolOptions(_) | MenuTarget::SidebarTools)
        ) {
            self.overlays.context_menu = None;
            self.overlays.menu_button = None;
        }
        self.hits.panel.clear();
        self.panels.right_sidebar.plugin = Default::default();
        if matches!(
            self.active_right_panel(),
            Some(RightPanel::Outline | RightPanel::Tool(_))
        ) {
            return;
        }
        self.release_right_panel();
        self.panels.right_sidebar.active = self
            .active_plugin_panel()
            .or_else(|| {
                // A customized toolbar starts on its first visible tool, even if
                // an extension loads before the first frame.
                if self.config.ui_right_sidebar_tools.is_empty() {
                    self.plugin_panels().first()
                } else {
                    None
                }
            })
            .map(RightPanel::from);
    }

    pub(super) fn focus_right_panel(&mut self) {
        if self.focus.is_field()
            || !self.ime.preedit.is_empty()
            || !self.ime.field_preedit.is_empty()
        {
            return;
        }
        if self.focus != Focus::RightSidebar {
            self.panels.right_sidebar.previous_focus = Some(self.focus);
            self.focus = Focus::RightSidebar;
        }
        if self.plugin_panel_interactive() {
            self.panels.right_sidebar.plugin.reveal = true;
        }
        self.request_redraw();
    }

    pub(in crate::app) fn release_right_panel(&mut self) {
        let previous = self.panels.right_sidebar.previous_focus.take();
        if self.focus == Focus::RightSidebar {
            self.focus = match previous {
                Some(Focus::Terminal) if self.terminal.open => Focus::Terminal,
                Some(Focus::Tree) if self.panels.sidebar.visible => Focus::Tree,
                _ => Focus::Editor,
            };
            self.request_redraw();
        }
        if self.panels.right_sidebar.plugin.menu {
            self.set_panel_menu(false);
        }
    }

    pub(in crate::app) fn right_panel_key(&mut self, key: &Key, repeat: bool) -> bool {
        if (!self.plugin_panel_interactive()
            || matches!(key, Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowRight)))
            && self.sidebar_tool_key(key, repeat)
        {
            return true;
        }
        if self.plugin_panel_interactive() && self.plugin_panel_key(key, repeat) {
            return true;
        }
        if matches!(key, Key::Named(NamedKey::Escape)) {
            self.release_right_panel();
            self.close_right_sidebar_sheet();
            return true;
        }
        false
    }
}
