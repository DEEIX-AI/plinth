//! Visible tools share one order across the caption, overflow menu and arrow keys.
use super::tools::Tool;
use crate::app::{
    App,
    input::context_menu::{MenuCommand, MenuEntry},
};
use plinth_i18n::t;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Edit {
    Left,
    Right,
    Toggle(Tool),
    Reset,
}

impl Tool {
    fn id(self) -> &'static str {
        match self {
            Self::Outline => "outline",
            Self::Links => "links",
            Self::Tags => "tags",
            Self::Properties => "properties",
            Self::History => "history",
            Self::Plugins => "plugins",
        }
    }

    fn from_config_id(id: &str) -> Option<Self> {
        match id {
            "outline" => Some(Self::Outline),
            "links" | "incoming" | "outgoing" => Some(Self::Links),
            "tags" => Some(Self::Tags),
            "properties" | "keys" => Some(Self::Properties),
            "history" => Some(Self::History),
            "plugins" => Some(Self::Plugins),
            _ => None,
        }
    }
}

/// Small fixed buffer so an open dock does not allocate a list on every paint.
pub(crate) struct ToolOrder {
    items: [Tool; Tool::ALL.len()],
    len: usize,
}

impl std::ops::Deref for ToolOrder {
    type Target = [Tool];

    fn deref(&self) -> &Self::Target {
        &self.items[..self.len]
    }
}

impl ToolOrder {
    fn push(&mut self, tool: Tool) {
        if !self.contains(&tool) {
            self.items[self.len] = tool;
            self.len += 1;
        }
    }

    fn can_toggle(&self, tool: Tool) -> bool {
        tool == Tool::Plugins
            || !self.contains(&tool)
            || self.iter().any(|&t| t != tool && t != Tool::Plugins)
    }
}

impl App {
    fn available_tools(&self) -> &'static [Tool] {
        &Tool::ALL[..Tool::ALL.len() - usize::from(self.plugin_panels().is_empty())]
    }

    pub(in crate::app) fn configured_tools(&self) -> ToolOrder {
        let available = self.available_tools();
        let mut order = ToolOrder {
            items: Tool::ALL,
            len: 0,
        };
        for id in self.config.ui_right_sidebar_tools.iter() {
            if let Some(tool) = Tool::from_config_id(id)
                && available.contains(&tool)
            {
                order.push(tool);
            }
        }
        // Plugin removal and unknown IDs must never leave an empty strip.
        // Default visible strip keeps the 4 core tools (+ Plugins when installed); History is opt-in.
        if !order.iter().any(|&t| t != Tool::Plugins) {
            for &tool in available {
                if tool != Tool::History {
                    order.push(tool);
                }
            }
        }
        order
    }

    pub(crate) fn sidebar_tools(&self) -> ToolOrder {
        let mut order = self.configured_tools();
        // An explicit command can temporarily open a hidden outline or plugin.
        if self.active_right_panel().is_some() {
            let tool = self.sidebar_tool();
            if self.available_tools().contains(&tool) {
                order.push(tool);
            }
        }
        order
    }

    pub(in crate::app) fn sidebar_tool_menu(&self, target: Tool) -> Vec<MenuEntry> {
        let order = self.configured_tools();
        let at = order.iter().position(|&tool| tool == target);
        let item = |edit, enabled| MenuEntry::Item(MenuCommand::EditSidebar(edit), enabled);
        let mut menu = vec![
            item(Edit::Left, at.is_some_and(|i| i > 0)),
            item(Edit::Right, at.is_some_and(|i| i + 1 < order.len())),
            MenuEntry::Separator,
            MenuEntry::Heading(t!("sidebar-tools-visible").to_owned()),
        ];
        for &tool in self.available_tools() {
            menu.push(item(Edit::Toggle(tool), order.can_toggle(tool)));
        }
        menu.push(MenuEntry::Separator);
        menu.push(item(
            Edit::Reset,
            !self.config.ui_right_sidebar_tools.is_empty(),
        ));
        menu
    }

    pub(in crate::app) fn edit_sidebar_tools(&mut self, target: Tool, edit: Edit) {
        if !(self.right_sidebar_open() || self.panels.right_sidebar.peek)
            || !self.ime.preedit.is_empty()
            || !self.ime.field_preedit.is_empty()
        {
            return;
        }
        let order = self.configured_tools();
        let mut items = order.to_vec();
        match edit {
            Edit::Toggle(tool) => {
                if !self.available_tools().contains(&tool) || !order.can_toggle(tool) {
                    return;
                }
                if let Some(i) = items.iter().position(|&t| t == tool) {
                    items.remove(i);
                } else {
                    items.push(tool);
                }
            }
            Edit::Left | Edit::Right => {
                let Some(i) = items.iter().position(|&t| t == target) else {
                    return;
                };
                let delta = if edit == Edit::Left { -1 } else { 1 };
                let Some(j) = i.checked_add_signed(delta).filter(|&j| j < items.len()) else {
                    return;
                };
                items.swap(i, j);
            }
            Edit::Reset => items.clear(),
        }
        let saved = &self.config.ui_right_sidebar_tools;
        if edit != Edit::Reset && self.plugin_panels().is_empty() {
            // Keep the slot of an extension that isn't loaded in this workspace.
            if saved.is_empty() {
                items.push(Tool::Plugins);
            } else if let Some(i) = saved.iter().position(|id| id == Tool::Plugins.id()) {
                items.insert(i.min(items.len()), Tool::Plugins);
            }
        }
        let ids = items.into_iter().map(|t| t.id().to_owned()).collect();
        let previous = std::mem::replace(&mut self.config.ui_right_sidebar_tools, ids);
        if !self.try_save_config() {
            self.config.ui_right_sidebar_tools = previous;
            return;
        }
        let visible = self.configured_tools();
        if !visible.contains(&self.sidebar_tool()) {
            self.activate_sidebar_tool(visible[0]);
        }
        self.hits.panel.clear();
        self.request_redraw();
    }
}
