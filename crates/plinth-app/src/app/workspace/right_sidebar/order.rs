//! Visible tools share one order across the caption, overflow menu and arrow keys.
use super::tools::Tool;
use crate::app::{
    App,
    input::context_menu::{MenuCommand, MenuEntry},
};
use plinth_i18n::t;

// Keep the common toolbar on the stack, without limiting the number of installed panels.
type ToolOrder = smallvec::SmallVec<[Tool; 8]>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Edit {
    Left,
    Right,
    Toggle(Tool),
    Reset,
}

impl Tool {
    fn from_config_id(id: &str) -> Option<Self> {
        match id {
            "outline" => Some(Self::Outline),
            "links" | "incoming" | "outgoing" => Some(Self::Links),
            "tags" => Some(Self::Tags),
            "properties" | "keys" => Some(Self::Properties),
            "history" => Some(Self::History),
            _ => None,
        }
    }
}

fn can_toggle(order: &[Tool], tool: Tool) -> bool {
    matches!(tool, Tool::Plugin(_))
        || order
            .iter()
            .any(|&t| t != tool && !matches!(t, Tool::Plugin(_)))
}

impl App {
    pub(super) fn tool_id(&self, tool: Tool) -> &str {
        match tool {
            Tool::Outline => "outline",
            Tool::Links => "links",
            Tool::Tags => "tags",
            Tool::Properties => "properties",
            Tool::History => "history",
            Tool::Plugin(i) => &self.plugin_panels()[i].tool_id,
        }
    }

    fn available_tools(&self) -> impl Iterator<Item = Tool> {
        Tool::BUILTIN
            .into_iter()
            .chain((0..self.plugin_panels().len()).map(Tool::Plugin))
    }

    pub(in crate::app) fn configured_tools(&self) -> ToolOrder {
        let mut order = ToolOrder::new();
        let saved = &self.config.ui_right_sidebar_tools;
        for id in saved {
            // The original shared entry expands in place, in registry order.
            if id == "plugins" {
                for i in 0..self.plugin_panels().len() {
                    if !order.contains(&Tool::Plugin(i)) {
                        order.push(Tool::Plugin(i));
                    }
                }
            } else if let Some(tool) = Tool::from_config_id(id).or_else(|| {
                self.plugin_panels()
                    .iter()
                    .position(|p| &p.tool_id == id)
                    .map(Tool::Plugin)
            }) && !order.contains(&tool)
            {
                order.push(tool);
            }
        }
        if !order.iter().any(|t| !matches!(t, Tool::Plugin(_))) {
            order.clear();
            order.extend(self.available_tools().filter(|&t| t != Tool::History));
        }
        order
    }

    pub(crate) fn sidebar_tools(&self) -> ToolOrder {
        let mut order = self.configured_tools();
        // F1 may open a hidden panel without changing the saved toolbar.
        if self.active_right_panel().is_some() {
            let tool = self.sidebar_tool();
            if !order.contains(&tool) {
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
        for tool in self.available_tools() {
            menu.push(item(Edit::Toggle(tool), can_toggle(&order, tool)));
        }
        menu.push(MenuEntry::Separator);
        menu.push(item(
            Edit::Reset,
            !self.config.ui_right_sidebar_tools.is_empty(),
        ));
        menu
    }

    pub(in crate::app) fn edit_sidebar_tools(&mut self, target: Tool, edit: Edit) {
        let mut items = self.configured_tools();
        match edit {
            Edit::Toggle(tool) => {
                if !self.available_tools().any(|t| t == tool) || !can_toggle(&items, tool) {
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
        self.save_sidebar_tools(&items);
    }

    // Drag only saved buttons. A panel opened temporarily from F1 has no slot to move.
    pub(crate) fn sidebar_drop_indices(
        &self,
        source: Tool,
        target: Tool,
    ) -> Option<(usize, usize)> {
        let items = self.configured_tools();
        let index = |tool| items.iter().position(|&t| t == tool);
        (source != target).then_some((index(source)?, index(target)?))
    }

    pub(in crate::app) fn move_sidebar_tool(&mut self, source: Tool, target: Tool) {
        if let Some((from, to)) = self.sidebar_drop_indices(source, target) {
            let mut items = self.configured_tools();
            items.remove(from);
            items.insert(to, source);
            self.save_sidebar_tools(&items);
        }
    }

    fn save_sidebar_tools(&mut self, items: &[Tool]) {
        if !(self.right_sidebar_open() || self.panels.right_sidebar.peek)
            || self.settings.open
            || !self.ime.preedit.is_empty()
            || !self.ime.field_preedit.is_empty()
        {
            return;
        }
        let saved = &self.config.ui_right_sidebar_tools;
        let mut ids: Vec<_> = items
            .iter()
            .map(|&tool| self.tool_id(tool).to_owned())
            .collect();
        if !items.is_empty() {
            // Keep absent panels in their slots when editing from a different workspace.
            if saved.is_empty() && self.plugin_panels().is_empty() {
                ids.push("plugins".into());
            }
            for (i, id) in saved.iter().enumerate() {
                if (id == "plugins" && self.plugin_panels().is_empty())
                    || (id.starts_with("plugin:")
                        && !self.plugin_panels().iter().any(|p| p.tool_id == *id))
                {
                    ids.insert(i.min(ids.len()), id.clone());
                }
            }
        }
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
