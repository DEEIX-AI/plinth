//! Window-local views over the document outline, merged links, tag/property drill-down, and history.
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
    Links,
    Tags,
    Properties,
    History,
    Plugins,
}

impl Tool {
    pub(super) const ALL: [Self; 6] = [
        Self::Outline,
        Self::Links,
        Self::Tags,
        Self::Properties,
        Self::History,
        Self::Plugins,
    ];

    pub(crate) fn title(self) -> &'static str {
        use plinth_i18n::t;
        match self {
            Self::Outline => t!("workspace-outline-title"),
            Self::Links => t!("sidebar-tools-links"),
            Self::Tags => t!("sidebar-tools-tags"),
            Self::Properties => t!("sidebar-tools-properties"),
            Self::History => t!("sidebar-tools-history"),
            Self::Plugins => t!("sidebar-tools-plugins"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum LinksFilter {
    #[default]
    All,
    Incoming,
    Outgoing,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum PropsScope {
    #[default]
    Note,
    All,
}

#[derive(Clone)]
pub(crate) enum Action {
    Heading(usize),
    Open(PathBuf),
    Follow(LinkTarget),
    Drill(String),
    Edit(usize),
    Add,
    OpenHistory(PathBuf),
    SectionHeading,
    ReadOnly,
}

pub(crate) struct Row {
    pub name: String,
    pub detail: String,
    pub depth: u8,
    pub property_kind: Option<properties::Kind>,
    pub action: Action,
}

impl Row {
    fn new(name: impl Into<String>, detail: impl Into<String>, action: Action) -> Self {
        Self {
            name: name.into(),
            detail: detail.into(),
            depth: 0,
            property_kind: None,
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
    links_filter: LinksFilter,
    props_scope: PropsScope,
    drill: Option<String>,
    tree: bool,
    alphabetical: bool,
}

/// 下钻期间索引可能重排，返回时按完整标签名恢复折叠和键盘位置。
struct DrillOrigin {
    root: Option<PathBuf>,
    scroll: f32,
    folded: std::collections::HashSet<String>,
    selected: Option<String>,
}

#[derive(Default)]
pub(crate) struct Tools {
    source: Option<Source>,
    index: Weak<Index>,
    pub rows: Vec<Row>,
    pub message: String,
    pub visible: Vec<usize>,
    pub has_parents: bool,
    pub folded: std::collections::BTreeSet<usize>,
    pub tree: bool,
    pub alphabetical: bool,
    pub links_filter: LinksFilter,
    pub props_scope: PropsScope,
    drill: Option<String>,
    origin: Option<DrillOrigin>,
    pub selected: Option<usize>,
}

impl Tools {
    pub fn parent(&self, i: usize) -> bool {
        self.rows
            .get(i + 1)
            .is_some_and(|next| next.depth > self.rows[i].depth)
    }

    pub fn drill_label(&self) -> Option<&str> {
        self.drill.as_deref()
    }

    pub(super) fn clear_drill(&mut self) {
        self.drill = None;
        self.origin = None;
    }

    fn rebuild_visible(&mut self) {
        super::super::outline::collect_visible_rows(
            &mut self.visible,
            self.rows.iter().map(|row| row.depth),
            &self.folded,
        );
        self.selected = None;
    }

    pub(in crate::app::workspace) fn invalidate(&mut self) {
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
        let tools = &self.panels.right_sidebar.tools;
        let doc = self
            .editor
            .active()
            .filter(|d| {
                !d.is_pending()
                    && !matches!(tool, Tool::Tags)
                    && !(tool == Tool::Properties && tools.props_scope == PropsScope::All)
            })
            .map(|d| {
                (
                    d.id,
                    if matches!(tool, Tool::Properties | Tool::Links) {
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
            parsed: tool == Tool::Links
                && self.editor.active().is_some_and(|doc| {
                    self.preview.markdown.is_checked(doc)
                        && self.preview.markdown.session.parsed.is_some()
                }),
            editable: tool == Tool::Properties
                && tools.props_scope == PropsScope::Note
                && self.note_properties_available(),
            links_filter: tools.links_filter,
            props_scope: tools.props_scope,
            drill: tools.drill.clone(),
            tree: tools.tree,
            alphabetical: tools.alphabetical,
        }
    }

    fn current_tools(&self, source: &Source) -> bool {
        let tools = &self.panels.right_sidebar.tools;
        let uses_index = matches!(source.tool, Tool::Links | Tool::Tags)
            || (source.tool == Tool::Properties && source.props_scope == PropsScope::All);
        tools.source.as_ref() == Some(source)
            && (!uses_index
                || match (tools.index.upgrade(), self.sidebar_index()) {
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
        let uses_index = matches!(tool, Tool::Tags | Tool::Links)
            || (tool == Tool::Properties
                && self.panels.right_sidebar.tools.props_scope == PropsScope::All);
        if uses_index {
            self.ensure_note_links();
        }
        let mut source = self.tool_source(tool);
        if self
            .panels
            .right_sidebar
            .tools
            .origin
            .as_ref()
            .is_some_and(|origin| origin.root != source.root)
        {
            self.panels.right_sidebar.tools.clear_drill();
            source.drill = None;
        }
        if self.current_tools(&source) {
            return;
        }
        let mut message = plinth_i18n::t!("sidebar-tools-empty").to_string();
        let mut rows = Vec::new();
        let tree = source.tree;
        let alphabetical = source.alphabetical;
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
                            property_kind: None,
                            action: Action::Heading(i),
                        });
                    }
                }
            }
            Tool::Links => {
                let incoming = if source.links_filter != LinksFilter::Outgoing {
                    self.active_backlinks().unwrap_or_default()
                } else {
                    Vec::new()
                };
                let mut outgoing = Vec::new();
                if source.links_filter != LinksFilter::Incoming {
                    if source.parsed {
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
                                let detail = if dest == name {
                                    String::new()
                                } else {
                                    compact_link_detail(&dest)
                                };
                                outgoing.push(Row::new(name, detail, Action::Follow(target)));
                            }
                        }
                    } else {
                        for link in self.saved_outlinks().unwrap_or_default() {
                            let target = match link.syntax {
                                LinkSyntax::Wiki => Some(LinkTarget::Wiki(link.target.clone())),
                                LinkSyntax::Markdown => LinkTarget::parse_markdown(&link.target),
                            };
                            if let Some(target) = target {
                                let detail = if link.label == link.target {
                                    String::new()
                                } else {
                                    compact_link_detail(&link.target)
                                };
                                outgoing.push(Row::new(
                                    &link.label,
                                    detail,
                                    Action::Follow(target),
                                ));
                            }
                        }
                    }
                }
                let grouped = source.links_filter == LinksFilter::All;
                if grouped && !incoming.is_empty() {
                    rows.push(Row::new(
                        plinth_i18n::t!("sidebar-tools-incoming"),
                        incoming.len().to_string(),
                        Action::SectionHeading,
                    ));
                }
                for entry in incoming {
                    rows.push(Row::new(
                        entry.title,
                        format!("{}  {}", entry.folder, entry.count).trim(),
                        Action::Open(entry.path),
                    ));
                }
                if grouped && !outgoing.is_empty() {
                    rows.push(Row::new(
                        plinth_i18n::t!("sidebar-tools-outgoing"),
                        outgoing.len().to_string(),
                        Action::SectionHeading,
                    ));
                }
                rows.extend(outgoing);
            }
            Tool::Tags => {
                if let (Some(index), Some(root)) = (self.sidebar_index(), source.root.as_deref()) {
                    if let Some(tag) = source.drill.as_deref() {
                        for (path, folder) in index.notes_with_tag(root, tag, tree) {
                            let raw = plinth_editor::display_name(&path);
                            let name = self.note_display_name(&raw).to_owned();
                            rows.push(Row::new(name, folder, Action::Open(path)));
                        }
                    } else {
                        let counts = if tree { &index.tree_tags } else { &index.tags };
                        let mut entries: Vec<_> = counts.iter().collect();
                        if tree {
                            entries.sort_by(|(a, _), (b, _)| a.split('/').cmp(b.split('/')));
                        } else if !alphabetical {
                            entries.sort_by_key(|(_, count)| std::cmp::Reverse(**count));
                        }
                        for (full, count) in entries {
                            let mut row = Row::new(
                                full.clone(),
                                count.to_string(),
                                Action::Drill(full.clone()),
                            );
                            if tree {
                                row.depth = full.matches('/').count().min(5) as u8;
                                row.name = full.rsplit('/').next().unwrap_or(full).to_owned();
                            }
                            rows.push(row);
                        }
                    }
                }
            }
            Tool::Properties if source.props_scope == PropsScope::All => {
                if let (Some(index), Some(root)) = (self.sidebar_index(), source.root.as_deref()) {
                    if let Some(key) = source.drill.as_deref() {
                        for (path, folder) in index.notes_with_key(root, key) {
                            let raw = plinth_editor::display_name(&path);
                            let name = self.note_display_name(&raw).to_owned();
                            rows.push(Row::new(name, folder, Action::Open(path)));
                        }
                    } else {
                        let mut entries: Vec<_> = index.keys.iter().collect();
                        if !alphabetical {
                            entries.sort_by_key(|(_, count)| std::cmp::Reverse(**count));
                        }
                        for (name, count) in entries {
                            rows.push(Row::new(
                                name,
                                count.to_string(),
                                Action::Drill(name.clone()),
                            ));
                        }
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
                            let kind = if f.editable {
                                self.property_kind(&f)
                            } else {
                                f.kind
                            };
                            let mut row = Row::new(
                                f.name,
                                f.display,
                                if source.editable && f.editable {
                                    Action::Edit(i)
                                } else {
                                    Action::ReadOnly
                                },
                            );
                            row.property_kind = Some(kind);
                            rows.push(row);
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
            Tool::History => {
                let doc_path = source.doc.as_ref().and_then(|d| d.2.as_deref());
                if let (Some(hist_root), Some(path)) =
                    (self.local_history_root().as_deref(), doc_path)
                {
                    use super::super::local_history::{format_timestamp, snapshot_paths};
                    for (time, snapshot) in snapshot_paths(hist_root, path) {
                        rows.push(Row::new(
                            format_timestamp(time),
                            plinth_i18n::t!("workspace-history-author-human"),
                            Action::OpenHistory(snapshot),
                        ));
                    }
                    if rows.is_empty() {
                        message = plinth_i18n::t!("workspace-local-history-empty").to_string();
                    }
                } else {
                    message = plinth_i18n::t!("workspace-local-history-no-file").to_string();
                }
            }
            Tool::Plugins => return,
        }
        if uses_index && !source.parsed && self.sidebar_index().is_none() {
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
                || prev.drill != source.drill
                || prev.links_filter != source.links_filter
                || prev.props_scope != source.props_scope
        }) {
            panel.plugin.scroll = 0.;
        }
        let returning = if source.drill.is_none() {
            panel.tools.origin.take()
        } else {
            None
        };
        let tools = &mut panel.tools;
        tools.source = Some(source);
        tools.index = index;
        tools.has_parents = rows.windows(2).any(|pair| pair[1].depth > pair[0].depth);
        tools.rows = rows;
        tools.message = message;
        tools.folded.clear();
        if let Some(origin) = &returning {
            panel.plugin.scroll = origin.scroll;
            for (i, row) in tools.rows.iter().enumerate() {
                if let Action::Drill(label) = &row.action
                    && origin.folded.contains(label)
                {
                    tools.folded.insert(i);
                }
            }
        }
        tools.rebuild_visible();
        if let Some(label) = returning.and_then(|origin| origin.selected) {
            tools.selected = tools.visible.iter().position(
                |&i| matches!(&tools.rows[i].action, Action::Drill(name) if *name == label),
            );
        }
    }

    fn set_drill(&mut self, label: Option<String>) {
        let panel = &mut self.panels.right_sidebar;
        if label.is_some() {
            let tools = &panel.tools;
            let folded = tools
                .folded
                .iter()
                .filter_map(|&i| match &tools.rows.get(i)?.action {
                    Action::Drill(name) => Some(name.clone()),
                    _ => None,
                })
                .collect();
            panel.tools.origin = Some(DrillOrigin {
                root: tools.source.as_ref().and_then(|source| source.root.clone()),
                scroll: panel.plugin.scroll,
                folded,
                selected: tools.selected.and(label.clone()),
            });
        }
        panel.tools.drill = label;
        panel.tools.invalidate();
        self.hits.panel.clear();
        self.focus_right_panel();
        self.request_redraw();
    }

    pub(super) fn sidebar_tool_key(&mut self, key: &Key, repeat: bool) -> bool {
        let Key::Named(key) = key else {
            return false;
        };
        let current = self.sidebar_tool();
        match key {
            NamedKey::Escape | NamedKey::Backspace
                if self.panels.right_sidebar.tools.drill_label().is_some() =>
            {
                if !repeat {
                    self.set_drill(None);
                }
            }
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
                let mut actionable = tools.visible.iter().enumerate().filter_map(|(pos, &ri)| {
                    let enabled = !matches!(
                        tools.rows[ri].action,
                        Action::SectionHeading | Action::ReadOnly
                    ) || tools.parent(ri);
                    enabled.then_some(pos)
                });
                let Some(first) = actionable.clone().next() else {
                    return true;
                };
                let last = actionable.clone().next_back().unwrap_or(first);
                tools.selected = Some(match key {
                    NamedKey::Home => first,
                    NamedKey::End => last,
                    NamedKey::ArrowUp => tools
                        .selected
                        .map_or(last, |i| actionable.rfind(|&p| p < i).unwrap_or(first)),
                    _ => tools
                        .selected
                        .map_or(first, |i| actionable.find(|&p| p > i).unwrap_or(last)),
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
        if hit == PanelHit::Back {
            self.set_drill(None);
            return;
        }
        if matches!(hit, PanelHit::LinksFilter(_) | PanelHit::PropsScope(_)) {
            let tools = &mut self.panels.right_sidebar.tools;
            match hit {
                PanelHit::LinksFilter(filter) if tools.links_filter != filter => {
                    tools.links_filter = filter
                }
                PanelHit::PropsScope(scope) if tools.props_scope != scope => {
                    tools.props_scope = scope
                }
                _ => return,
            }
            tools.invalidate();
            self.hits.panel.clear();
            self.focus_right_panel();
            self.request_redraw();
            return;
        }
        if hit == PanelHit::FoldAll {
            let tools = &mut self.panels.right_sidebar.tools;
            if tools.folded.is_empty() {
                let parents: Vec<usize> =
                    (0..tools.rows.len()).filter(|&i| tools.parent(i)).collect();
                tools.folded.extend(parents);
            } else {
                tools.folded.clear();
            }
            tools.rebuild_visible();
            self.hits.panel.clear();
            self.request_redraw();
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
        match action {
            Action::Drill(label) => {
                self.set_drill(Some(label));
                return;
            }
            Action::Heading(index) if !self.panels.right_sidebar.peek => {
                self.jump_to_outline(index);
                self.focus_right_panel();
                return;
            }
            Action::SectionHeading | Action::ReadOnly => return,
            _ => {}
        }
        self.release_right_panel();
        self.close_right_sidebar_sheet();
        match action {
            Action::Heading(i) => self.jump_to_outline(i),
            Action::Open(path) => self.open_path(&path),
            Action::Follow(target) => self.open_markdown_link_target(&target),
            Action::Edit(i) => self.open_property_value(i, rect, PropertyInput::Value),
            Action::Add => self.open_property_menu(None, (rect.x, rect.bottom())),
            Action::OpenHistory(path) => self.open_local_history_at(Some(&path)),
            Action::Drill(_) | Action::SectionHeading | Action::ReadOnly => {}
        }
    }
}

fn compact_link_detail(raw: &str) -> String {
    let stripped = raw
        .strip_prefix("https://")
        .or_else(|| raw.strip_prefix("http://"))
        .unwrap_or(raw);
    let stripped = stripped.strip_prefix("www.").unwrap_or(stripped);
    stripped.trim_end_matches('/').to_owned()
}
