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
    Plugin(usize),
}

impl Tool {
    pub(super) const BUILTIN: [Self; 5] = [
        Self::Outline,
        Self::Links,
        Self::Tags,
        Self::Properties,
        Self::History,
    ];

    pub(crate) fn title(self) -> &'static str {
        use plinth_i18n::t;
        match self {
            Self::Outline => t!("workspace-outline-title"),
            Self::Links => t!("sidebar-tools-links"),
            Self::Tags => t!("sidebar-tools-tags"),
            Self::Properties => t!("sidebar-tools-properties"),
            Self::History => t!("sidebar-tools-history"),
            Self::Plugin(_) => t!("sidebar-tools-plugins"),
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

pub(crate) fn sidebar_property_cells(
    row: plinth_render::Rect,
) -> (plinth_render::Rect, plinth_render::Rect) {
    let key_x = row.x + 29.;
    let right = row.right() - 8.;
    let value_x = key_x + ((right - key_x) * 0.43).min(128.);
    let h = (row.h - 2.).max(20.);
    let y = row.y + 1.;
    let key_rect =
        plinth_render::Rect::new(key_x - 4., y, (value_x - 4. - (key_x - 4.)).max(36.), h);
    let value_rect =
        plinth_render::Rect::new(value_x - 4., y, (right + 4. - (value_x - 4.)).max(48.), h);
    (key_rect, value_rect)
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
    pub badge: String,
    pub link_incoming: Option<bool>,
    pub depth: u8,
    pub property_kind: Option<properties::Kind>,
    pub action: Action,
}

impl Row {
    fn new(name: impl Into<String>, detail: impl Into<String>, action: Action) -> Self {
        Self {
            name: name.into(),
            detail: detail.into(),
            badge: String::new(),
            link_incoming: None,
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
    drill: Option<String>,
    origin: Option<DrillOrigin>,
    pub selected: Option<usize>,
    pub active_heading: Option<usize>,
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

    pub(in crate::app) fn invalidate(&mut self) {
        self.source = None;
        self.active_heading = None;
        self.rows.clear();
        self.visible.clear();
        self.folded.clear();
        self.selected = None;
    }
}

impl App {
    pub(crate) fn sidebar_tool_title(&self, tool: Tool) -> &str {
        if let Tool::Plugin(i) = tool
            && let Some(panel) = self.plugin_panels().get(i)
        {
            return &panel.title;
        }
        tool.title()
    }

    pub(in crate::app) fn activate_sidebar_tool(&mut self, tool: Tool) {
        if !(self.right_sidebar_open() || self.panels.right_sidebar.peek)
            || self.settings.open
            || !self.ime.preedit.is_empty()
            || !self.ime.field_preedit.is_empty()
        {
            return;
        }
        let panel = match tool {
            Tool::Plugin(index) => {
                let Some(p) = self.plugin_panels().get(index) else {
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
            Some(RightPanel::Plugin {
                plugin_id,
                panel_id,
            }) => self
                .plugin_panels()
                .iter()
                .position(|p| &p.plugin_id == plugin_id && &p.id == panel_id)
                .map(Tool::Plugin)
                .unwrap_or_else(|| self.configured_tools()[0]),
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
            .filter(|d| !d.is_pending() && !matches!(tool, Tool::Tags))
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
            editable: tool == Tool::Properties && self.can_edit_note_properties(),
            links_filter: tools.links_filter,
            drill: tools.drill.clone(),
            tree: tools.tree,
            alphabetical: tools.alphabetical,
        }
    }

    fn current_tools(&self, source: &Source) -> bool {
        let tools = &self.panels.right_sidebar.tools;
        let uses_index = matches!(source.tool, Tool::Links | Tool::Tags);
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
                Tool::Plugin(index) => self.plugin_panels().get(index).map(RightPanel::from),
                _ => Some(RightPanel::Tool(tool)),
            };
        }
        if matches!(tool, Tool::Plugin(_)) {
            return;
        }
        if tool == Tool::Outline {
            self.sync_outline(web_time::Instant::now());
            // Repaint alone must not pull a manually scrolled outline back to the editor.
            let active = self.outline_current();
            let panel = &mut self.panels.right_sidebar;
            if panel.tools.active_heading != active {
                panel.tools.active_heading = active;
                panel.plugin.reveal = true;
            }
        }
        let uses_index = matches!(tool, Tool::Tags | Tool::Links);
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
                            badge: String::new(),
                            link_incoming: None,
                            depth: outline.depths.get(i).copied().unwrap_or(0),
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
                                let mut row = Row::new(name, detail, Action::Follow(target));
                                row.link_incoming = Some(false);
                                outgoing.push(row);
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
                                let mut row = Row::new(&link.label, detail, Action::Follow(target));
                                row.link_incoming = Some(false);
                                outgoing.push(row);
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
                    let mut row = Row::new(entry.title, entry.folder, Action::Open(entry.path));
                    row.badge = entry.count.to_string();
                    row.link_incoming = Some(true);
                    rows.push(row);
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
                            entries.sort_by(|(a, _), (b, _)| {
                                cmp_tag_paths(a, b, counts, alphabetical)
                            });
                        } else if !alphabetical {
                            entries.sort_by(|(a, ca), (b, cb)| cb.cmp(ca).then_with(|| a.cmp(b)));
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
            Tool::Plugin(_) => return,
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
        }) {
            panel.plugin.scroll = 0.;
            panel.plugin.reveal |= tool == Tool::Outline;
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
        if let PanelHit::LinksFilter(filter) = hit {
            let tools = &mut self.panels.right_sidebar.tools;
            if tools.links_filter == filter {
                return;
            }
            let from = tools.links_filter;
            tools.links_filter = filter;
            tools.invalidate();
            self.fade_segment(
                crate::app::animation::SegmentGroup::LinksFilter,
                from as usize,
                filter as usize,
            );
            self.hits.panel.clear();
            self.focus_right_panel();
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
            Action::Edit(field_idx) => {
                self.release_right_panel();
                let (key_rect, value_rect) = sidebar_property_cells(rect);
                if self.pointer.modality != crate::ui::InputModality::Keyboard
                    && self.pointer.mouse.0 < value_rect.x
                {
                    self.open_sidebar_property_value(field_idx, key_rect, PropertyInput::Name);
                } else {
                    self.open_sidebar_property_value(field_idx, value_rect, PropertyInput::Value);
                }
                return;
            }
            Action::Add => {
                self.panels.right_sidebar.add_anchor = Some(rect);
                self.release_right_panel();
                self.open_property_menu(None, (rect.x, rect.bottom() + 4.0));
                return;
            }
            Action::Open(path)
                if !self.panels.right_sidebar.peek
                    && self.pointer.modality == crate::ui::InputModality::Keyboard =>
            {
                self.open_path(&path);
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
            Action::OpenHistory(path) => self.open_local_history_at(Some(&path)),
            Action::Edit(_)
            | Action::Add
            | Action::Drill(_)
            | Action::SectionHeading
            | Action::ReadOnly => {}
        }
    }
}

/// Compare slash-delimited tag paths level-by-level so siblings sort by count descending by default.
fn cmp_tag_paths(
    a: &str,
    b: &str,
    counts: &std::collections::BTreeMap<String, usize>,
    alphabetical: bool,
) -> std::cmp::Ordering {
    let mut a_rest = a;
    let mut b_rest = b;
    let mut a_end = 0usize;
    let mut b_end = 0usize;
    loop {
        let (seg_a, next_a) = match a_rest.find('/') {
            Some(pos) => (&a_rest[..pos], Some((&a_rest[pos + 1..], a_end + pos))),
            None => (a_rest, None),
        };
        let (seg_b, next_b) = match b_rest.find('/') {
            Some(pos) => (&b_rest[..pos], Some((&b_rest[pos + 1..], b_end + pos))),
            None => (b_rest, None),
        };
        let pref_a = &a[..next_a.map_or(a.len(), |(_, end)| end)];
        let pref_b = &b[..next_b.map_or(b.len(), |(_, end)| end)];
        if seg_a != seg_b {
            if !alphabetical {
                let ca = counts.get(pref_a).copied().unwrap_or(0);
                let cb = counts.get(pref_b).copied().unwrap_or(0);
                let by_count = cb.cmp(&ca);
                if by_count != std::cmp::Ordering::Equal {
                    return by_count;
                }
            }
            return seg_a.cmp(seg_b);
        }
        match (next_a, next_b) {
            (Some((ra, ea)), Some((rb, eb))) => {
                a_rest = ra;
                b_rest = rb;
                a_end = ea + 1;
                b_end = eb + 1;
            }
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (None, None) => return std::cmp::Ordering::Equal,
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
