//! Window-local views over the document outline, library index and property editor.
use super::RightPanel;
use crate::app::preview::markdown::properties::popup::PropertyInput;
use crate::app::{App, hits::PanelHit, workspace::note_links::Index};
use plinth_editor::DocumentId;
use plinth_preview::{
    markdown::properties,
    note_links::{LinkSyntax, LinkTarget},
};
use std::{
    path::PathBuf,
    sync::{Arc, Weak},
};
use winit::keyboard::{Key, NamedKey};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tool {
    Outline,
    Incoming,
    Outgoing,
    Tags,
    Keys,
    Properties,
    Plugins,
}

impl Tool {
    pub(super) const ALL: [Self; 7] = [
        Self::Outline,
        Self::Incoming,
        Self::Outgoing,
        Self::Tags,
        Self::Keys,
        Self::Properties,
        Self::Plugins,
    ];

    pub(crate) fn title(self) -> &'static str {
        use plinth_i18n::t;
        match self {
            Self::Outline => t!("workspace-outline-title"),
            Self::Incoming => t!("sidebar-tools-incoming"),
            Self::Outgoing => t!("sidebar-tools-outgoing"),
            Self::Tags => t!("sidebar-tools-tags"),
            Self::Keys => t!("sidebar-tools-keys"),
            Self::Properties => t!("sidebar-tools-properties"),
            Self::Plugins => t!("sidebar-tools-plugins"),
        }
    }
}

#[derive(Clone)]
pub(crate) enum Action {
    Heading(usize),
    Open(PathBuf),
    Follow(LinkTarget),
    Search(String),
    Edit(usize),
    Add,
    ReadOnly,
}

pub(crate) struct Row {
    pub name: String,
    pub detail: String,
    pub depth: u8,
    pub action: Action,
}

impl Row {
    fn new(name: impl Into<String>, detail: impl Into<String>, action: Action) -> Self {
        Self {
            name: name.into(),
            detail: detail.into(),
            depth: 0,
            action,
        }
    }
}

#[derive(PartialEq)]
struct Source {
    tool: Tool,
    doc: Option<(DocumentId, u64, Option<PathBuf>)>,
    root: Option<PathBuf>,
    generation: u64,
    editable: bool,
    parsed: bool,
    locale: u64,
}

#[derive(Default)]
pub(crate) struct Tools {
    source: Option<Source>,
    index: Weak<Index>,
    pub rows: Vec<Row>,
    pub message: String,
    pub visible: Vec<usize>,
    pub folded: std::collections::BTreeSet<usize>,
    pub tree: bool,
    pub alphabetical: bool,
    pub selected: Option<usize>,
}

impl Tools {
    pub fn parent(&self, i: usize) -> bool {
        self.rows
            .get(i + 1)
            .is_some_and(|next| next.depth > self.rows[i].depth)
    }
    fn rebuild_visible(&mut self) {
        self.visible.clear();
        let mut hidden = None;
        for (i, row) in self.rows.iter().enumerate() {
            if hidden.is_some_and(|level| row.depth > level) {
                continue;
            }
            self.visible.push(i);
            hidden = self.folded.contains(&i).then_some(row.depth);
        }
        self.selected = None;
    }
    pub(super) fn invalidate(&mut self) {
        self.source = None;
        self.rows.clear();
        self.visible.clear();
        self.folded.clear();
        self.selected = None;
    }
}

impl App {
    pub(in crate::app) fn activate_sidebar_tool(&mut self, tool: Tool) {
        if !(self.right_sidebar_open() || self.panels.right_sidebar.peek)
            || self.settings.open
            || !self.ime.preedit.is_empty()
            || !self.ime.field_preedit.is_empty()
        {
            return;
        }
        let panel = match tool {
            Tool::Plugins => {
                let Some(p) = self.plugin_panels().first() else {
                    return;
                };
                RightPanel::from(p)
            }
            Tool::Outline => RightPanel::Outline,
            _ => RightPanel::Tool(tool),
        };
        if self.active_right_panel() != Some(&panel) {
            self.select_right_panel(panel);
        }
        self.focus_right_panel();
    }

    pub(crate) fn sidebar_tool(&self) -> Tool {
        match self.active_right_panel() {
            Some(RightPanel::Plugin { .. }) => Tool::Plugins,
            Some(RightPanel::Tool(t)) => *t,
            Some(RightPanel::Outline) => Tool::Outline,
            None => self.configured_tools()[0],
        }
    }

    pub(in crate::app) fn right_panel_scrollable(&self) -> bool {
        (self.right_sidebar_open() || self.panels.right_sidebar.peek)
            && (self.plugin_panel_interactive() || self.hits.panel.max_scroll > 0.)
    }

    fn tool_source(&self, tool: Tool) -> Source {
        let doc = self
            .editor
            .active()
            .filter(|d| !d.is_pending() && !matches!(tool, Tool::Tags | Tool::Keys))
            .map(|d| {
                (
                    d.id,
                    if matches!(tool, Tool::Properties | Tool::Outgoing) {
                        d.revision
                    } else {
                        0
                    },
                    d.path.clone(),
                )
            });
        Source {
            tool,
            doc,
            locale: plinth_i18n::locale_rev(),
            root: self.active_folder().map(PathBuf::from),
            generation: if tool == Tool::Outline {
                self.panels.outline.generation
            } else {
                0
            },
            parsed: tool == Tool::Outgoing
                && self.editor.active().is_some_and(|doc| {
                    self.preview.markdown.is_checked(doc)
                        && self.preview.markdown.session.parsed.is_some()
                }),
            editable: tool == Tool::Properties && self.note_properties_available(),
        }
    }

    fn current_tools(&self, source: &Source) -> bool {
        let tools = &self.panels.right_sidebar.tools;
        tools.source.as_ref() == Some(source)
            && (!matches!(
                source.tool,
                Tool::Incoming | Tool::Outgoing | Tool::Tags | Tool::Keys
            ) || match (tools.index.upgrade(), self.sidebar_index()) {
                (Some(a), Some(b)) => Arc::ptr_eq(&a, b),
                (None, None) => tools.index.ptr_eq(&Weak::new()),
                _ => false,
            })
    }

    pub(crate) fn prepare_sidebar_tools(&mut self) {
        if !self.right_sidebar_present() {
            return;
        }
        let tool = self.sidebar_tool();
        if self.active_right_panel().is_none() {
            self.panels.right_sidebar.active = match tool {
                Tool::Outline => Some(RightPanel::Outline),
                Tool::Plugins => self.plugin_panels().first().map(RightPanel::from),
                _ => Some(RightPanel::Tool(tool)),
            };
        }
        if tool == Tool::Plugins {
            return;
        }
        if tool == Tool::Outline {
            self.sync_outline(web_time::Instant::now());
        }
        if matches!(
            tool,
            Tool::Tags | Tool::Keys | Tool::Outgoing | Tool::Incoming
        ) && (tool != Tool::Outgoing || !self.tool_source(tool).parsed)
        {
            self.ensure_note_links();
        }
        let source = self.tool_source(tool);
        if self.current_tools(&source) {
            return;
        }
        let mut message = plinth_i18n::t!("sidebar-tools-empty").to_string();
        let mut rows = Vec::new();
        let tree = self.panels.right_sidebar.tools.tree;
        let alphabetical = self.panels.right_sidebar.tools.alphabetical;
        match tool {
            Tool::Outline => {
                let outline = &self.panels.outline;
                if self.markdown_outline_eligible()
                    && outline.shown.is_some()
                    && outline.shown == source.doc.as_ref().map(|d| d.0)
                {
                    for (i, item) in outline.items.iter().enumerate() {
                        rows.push(Row {
                            name: item.name.clone(),
                            detail: String::new(),
                            depth: item.heading.saturating_sub(outline.min_heading),
                            action: Action::Heading(i),
                        });
                    }
                }
            }
            Tool::Incoming => {
                for entry in self.active_backlinks().unwrap_or_default() {
                    rows.push(Row::new(
                        entry.title,
                        format!("{}  {}", entry.folder, entry.count),
                        Action::Open(entry.path),
                    ));
                }
            }
            Tool::Outgoing if source.parsed => {
                if let Some(parsed) = &self.preview.markdown.session.parsed {
                    for (_, target, text) in parsed.links_with_text() {
                        if matches!(target, LinkTarget::Footnote { .. }) {
                            continue;
                        }
                        let dest = target.display_label().into_owned();
                        let name = if text.is_empty() {
                            dest.clone()
                        } else {
                            text.to_owned()
                        };
                        let detail = if dest == name { String::new() } else { dest };
                        rows.push(Row::new(name, detail, Action::Follow(target)));
                    }
                }
            }
            Tool::Outgoing => {
                for link in self.saved_outlinks().unwrap_or_default() {
                    let target = match link.syntax {
                        LinkSyntax::Wiki => Some(LinkTarget::Wiki(link.target.clone())),
                        LinkSyntax::Markdown => LinkTarget::parse_markdown(&link.target),
                    };
                    if let Some(target) = target {
                        let detail = if link.label == link.target {
                            ""
                        } else {
                            &link.target
                        };
                        rows.push(Row::new(&link.label, detail, Action::Follow(target)));
                    }
                }
            }
            Tool::Tags | Tool::Keys => {
                if let Some(index) = self.sidebar_index() {
                    let counts = if tool == Tool::Tags && tree {
                        &index.tree_tags
                    } else if tool == Tool::Tags {
                        &index.tags
                    } else {
                        &index.keys
                    };
                    let mut entries: Vec<_> = counts.iter().collect();
                    if tool == Tool::Tags && tree {
                        // Group by complete path components, keeping descendants next to their parent.
                        entries.sort_by(|(a, _), (b, _)| a.split('/').cmp(b.split('/')));
                    } else if !alphabetical {
                        entries.sort_by_key(|(_, count)| std::cmp::Reverse(**count));
                    }
                    for (name, count) in entries {
                        let action = if tool == Tool::Tags {
                            Action::ReadOnly
                        } else {
                            Action::Search(format!("{name}:"))
                        };
                        let mut row = Row::new(name, count.to_string(), action);
                        if tool == Tool::Tags && tree {
                            row.depth = name.matches('/').count().min(5) as u8;
                            row.name = name.rsplit('/').next().unwrap_or(name).to_owned();
                        }
                        rows.push(row);
                    }
                }
            }
            Tool::Properties => {
                if self.active_is_markdown()
                    && let Some(prefix) = self.property_prefix()
                {
                    let header = properties::header(&prefix);
                    let supported = !matches!(header, properties::Header::Unsupported);
                    if let properties::Header::Valid { fields, .. } = header {
                        for (i, f) in fields.into_iter().enumerate() {
                            rows.push(Row::new(
                                f.name,
                                f.display,
                                if source.editable && f.editable {
                                    Action::Edit(i)
                                } else {
                                    Action::ReadOnly
                                },
                            ));
                        }
                    }
                    if supported && source.editable {
                        rows.push(Row::new(
                            plinth_i18n::t!("sidebar-tools-add"),
                            "",
                            Action::Add,
                        ));
                    }
                    if !supported {
                        message = plinth_i18n::t!("sidebar-tools-unsupported").to_string();
                    }
                }
            }
            Tool::Plugins => return,
        }
        if matches!(
            tool,
            Tool::Tags | Tool::Keys | Tool::Incoming | Tool::Outgoing
        ) && !source.parsed
            && self.sidebar_index().is_none()
        {
            message = if source.root.is_none() {
                plinth_i18n::t!("sidebar-tools-folder")
            } else {
                plinth_i18n::t!("sidebar-tools-loading")
            }
            .to_string();
        }
        let index = self.sidebar_index().map(Arc::downgrade).unwrap_or_default();
        let panel = &mut self.panels.right_sidebar;
        if panel.tools.source.as_ref().is_none_or(|prev| {
            prev.root != source.root
                || prev.doc.as_ref().map(|d| d.0) != source.doc.as_ref().map(|d| d.0)
        }) {
            panel.plugin.scroll = 0.;
        }
        let tools = &mut panel.tools;
        tools.source = Some(source);
        tools.index = index;
        tools.rows = rows;
        tools.message = message;
        tools.folded.clear();
        tools.rebuild_visible();
    }

    pub(super) fn sidebar_tool_key(&mut self, key: &Key, repeat: bool) -> bool {
        let Key::Named(key) = key else {
            return false;
        };
        let current = self.sidebar_tool();
        match key {
            NamedKey::ArrowLeft | NamedKey::ArrowRight => {
                let tabs = self.sidebar_tools();
                let n = tabs.len();
                let i = tabs.iter().position(|&t| t == current).unwrap_or_default();
                let step = if *key == NamedKey::ArrowLeft {
                    n - 1
                } else {
                    1
                };
                self.activate_sidebar_tool(tabs[(i + step) % n]);
            }
            NamedKey::ArrowDown | NamedKey::ArrowUp | NamedKey::Home | NamedKey::End => {
                let panel = &mut self.panels.right_sidebar;
                let tools = &mut panel.tools;
                let Some(last) = tools.visible.len().checked_sub(1) else {
                    return true;
                };
                tools.selected = Some(match key {
                    NamedKey::Home => 0,
                    NamedKey::End => last,
                    NamedKey::ArrowUp => tools.selected.map_or(last, |i| i.saturating_sub(1)),
                    _ => tools.selected.map_or(0, |i| (i + 1).min(last)),
                });
                panel.plugin.reveal = true;
                self.hits.panel.keyboard = None;
                self.request_redraw();
            }
            NamedKey::Enter | NamedKey::Space => {
                if !repeat
                    && let Some(hit @ (PanelHit::Item(_) | PanelHit::Fold(_))) =
                        self.hits.panel.keyboard
                {
                    self.click_sidebar_tool(hit);
                }
            }
            _ => return false,
        }
        true
    }

    pub(super) fn click_sidebar_tool(&mut self, hit: PanelHit) {
        if !(self.right_sidebar_open() || self.panels.right_sidebar.peek)
            || self.settings.open
            || !self.ime.preedit.is_empty()
            || !self.ime.field_preedit.is_empty()
        {
            return;
        }
        let Some(rect) = self.hits.panel.rows.rect_of(&hit) else {
            return;
        };
        if let PanelHit::Tool(tool) = hit {
            self.activate_sidebar_tool(tool);
            return;
        }
        if hit == PanelHit::More {
            use crate::app::input::context_menu::{MenuButton, MenuTarget, menu_below};
            self.open_button_menu(
                MenuButton::SidebarMore,
                MenuTarget::SidebarTools,
                menu_below(rect),
            );
            return;
        }
        if matches!(hit, PanelHit::Tree | PanelHit::Sort) {
            let tools = &mut self.panels.right_sidebar.tools;
            if hit == PanelHit::Tree {
                tools.tree = !tools.tree;
            } else {
                tools.alphabetical = !tools.alphabetical;
            }
            tools.invalidate();
            self.hits.panel.clear();
            self.request_redraw();
            return;
        }
        if let PanelHit::Fold(i) = hit {
            if self.current_tools(&self.tool_source(self.sidebar_tool())) {
                let tools = &mut self.panels.right_sidebar.tools;
                if !tools.folded.remove(&i) {
                    tools.folded.insert(i);
                }
                tools.rebuild_visible();
                self.hits.panel.clear();
                self.request_redraw();
            }
            return;
        }
        let PanelHit::Item(i) = hit else {
            return;
        };
        if !self.current_tools(&self.tool_source(self.sidebar_tool())) {
            self.request_redraw();
            return;
        }
        let Some(row) = self.panels.right_sidebar.tools.rows.get(i) else {
            return;
        };
        let action = row.action.clone();
        // A docked outline owns keyboard navigation until Escape or an editor click.
        // Do not let Enter after a heading click insert a newline in the document.
        if let Action::Heading(index) = action
            && !self.panels.right_sidebar.peek
        {
            self.jump_to_outline(index);
            self.focus_right_panel();
            return;
        }
        self.release_right_panel();
        self.close_right_sidebar_sheet();
        match action {
            Action::Heading(i) => self.jump_to_outline(i),
            Action::Open(path) => self.open_path(&path),
            Action::Follow(target) => self.open_markdown_link_target(&target),
            Action::Search(query) => {
                self.panels.global.regex = false;
                self.panels.global.file_names = false;
                let same = self.panels.global.query.text() == query;
                self.focus_global_search(false, Some(query));
                if same {
                    self.run_global_search();
                }
            }
            Action::Edit(i) => self.open_property_value(i, rect, PropertyInput::Value),
            Action::Add => self.open_property_menu(None, (rect.x, rect.bottom())),
            Action::ReadOnly => {}
        }
    }
}
