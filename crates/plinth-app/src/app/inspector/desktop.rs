//! Desktop implementation of the document and workspace history inspector.
#[path = "archive.rs"]
mod archive;
#[path = "load.rs"]
mod load;
#[path = "preview.rs"]
mod preview;

use crate::app::dialog::FormKind;
use crate::app::workspace::local_history::format_timestamp;
use crate::app::workspace::right_sidebar::RightPanelId;
use crate::app::{App, Focus, NoticeKind};
use crate::layout::DialogPart;
use plinth_config::review::{ArchiveSummary, ReviewStore, RevisionKind};
use plinth_editor::{
    DocumentId,
    git::{
        Git,
        revisions::{RevisionEntry, Source},
    },
    shell::Cancel,
};
use plinth_i18n::t;
use plinth_render::Rect;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use super::{Action, Filter, InspectorFrame, Row, Scope};

#[derive(Debug, Clone, PartialEq, Eq)]
struct Binding {
    root: Option<PathBuf>,
    doc: Option<(DocumentId, PathBuf)>,
}

#[derive(Default)]
pub(crate) struct Panel {
    pub open: bool,
    pub area: Rect,
    pub overlay: bool,
    pub scope: Scope,
    pub filter: Filter,
    pub query: String,
    pub rows: Vec<Row>,
    pub expanded: BTreeSet<usize>,
    pub selected: Option<usize>,
    pub anchor: Option<usize>,
    pub entries: Vec<RevisionEntry>,
    pub archives: Vec<ArchiveSummary>,
    pub files: Vec<(String, String)>,
    pub links: Vec<PathBuf>,
    pub counts: [Option<usize>; 2],
    pub scroll: f32,
    pub list_area: Rect,
    pub list_content_h: f32,
    pub git: bool,
    git_head: Option<String>,
    pub more: bool,
    pub error: Option<String>,
    pub preview: Option<DocumentId>,
    preview_target: Option<preview::Target>,
    preview_source: Option<(DocumentId, PathBuf)>,
    pub store: Option<ReviewStore>,
    pub refresh: bool,
    pub can_cleanup: bool,
    limit: usize,
    binding: Option<Binding>,
    job: Option<load::Job>,
}

#[derive(Default)]
pub(crate) struct Inspector {
    pub panel: Panel,
    pending_archive: Option<archive::Pending>,
    temporary: std::collections::HashMap<DocumentId, (PathBuf, RevisionEntry)>,
    temporary_preview: Option<(DocumentId, DocumentId)>,
}

pub(crate) fn is_save(source: &Source) -> bool {
    matches!(
        source,
        Source::Local(RevisionKind::Save | RevisionKind::Imported, _)
            | Source::Legacy(..)
            | Source::Snapshot(..)
    )
}

pub(crate) fn kind_label(kind: RevisionKind) -> &'static str {
    match kind {
        RevisionKind::Initial => t!("history-initial"),
        RevisionKind::Reviewed => t!("history-reviewed"),
        RevisionKind::Archive => t!("history-archive"),
        RevisionKind::BeforeRestore => t!("history-protected"),
        RevisionKind::Save => t!("history-save"),
        RevisionKind::Imported => t!("history-imported"),
        RevisionKind::Idle => t!("history-idle"),
        RevisionKind::Closed => t!("history-closed"),
    }
}

pub(crate) fn source_label(source: &Source) -> &'static str {
    match source {
        Source::Local(k, _) => kind_label(*k),
        Source::Legacy(..) => kind_label(RevisionKind::Imported),
        Source::Snapshot(..) => kind_label(RevisionKind::Save),
        Source::Git(..) => "Git",
        Source::Temporary(..) => t!("history-temporary"),
    }
}

impl Inspector {
    pub(in crate::app) fn forget_temporary(&mut self, id: DocumentId) {
        if self.temporary.remove(&id).is_some()
            && self
                .panel
                .binding
                .as_ref()
                .and_then(|b| b.doc.as_ref())
                .is_some_and(|(bound, _)| *bound == id)
        {
            self.panel.job = None;
            self.panel.entries.clear();
            self.panel.rows.clear();
            self.panel.anchor = None;
            self.panel.selected = None;
            self.panel.preview_target = None;
            self.panel.refresh = true;
        }
    }
}

impl Panel {
    pub fn temporary(&self) -> bool {
        self.entries
            .first()
            .is_some_and(|entry| matches!(entry.source, Source::Temporary(..)))
    }

    pub fn file(&self) -> Option<&Path> {
        self.binding
            .as_ref()?
            .doc
            .as_ref()
            .map(|(_, p)| p.as_path())
    }
    pub fn root(&self) -> Option<&Path> {
        self.binding.as_ref()?.root.as_deref()
    }
    pub fn loading(&self) -> bool {
        self.job.is_some()
    }
    pub fn can_restore(&self) -> bool {
        self.preview_target.is_some() && self.selected.is_some() && !self.loading()
    }

    fn rebuild(&mut self) {
        self.rows.clear();
        let q = self.query.trim().to_lowercase();
        match self.scope {
            Scope::File => {
                let path_match = q.is_empty()
                    || self.file().is_some_and(|p| {
                        p.strip_prefix(self.root().unwrap_or(Path::new("")))
                            .unwrap_or(p)
                            .to_string_lossy()
                            .to_lowercase()
                            .contains(&q)
                    });
                let mut i = 0;
                while i < self.entries.len() {
                    let item = &self.entries[i];
                    let save = is_save(&item.source);
                    let git = matches!(item.source, Source::Git(..));
                    let include = match self.filter {
                        Filter::All => true,
                        Filter::Archives => matches!(item.source, Source::Local(..)) && !save,
                        Filter::Saves => save,
                        Filter::Git => git,
                    };
                    if include
                        && (path_match
                            || [
                                item.note.as_deref(),
                                item.author.as_deref(),
                                Some(source_label(&item.source)),
                            ]
                            .into_iter()
                            .flatten()
                            .any(|v| v.to_lowercase().contains(&q)))
                    {
                        if self.filter == Filter::All && save && q.is_empty() {
                            // Do not move saves across a Git commit or a milestone.
                            let end = i + self.entries[i..]
                                .iter()
                                .take_while(|e| is_save(&e.source))
                                .count();
                            if end - i > 1 {
                                self.rows.push(Row::Group(i, end - i));
                                if self.expanded.contains(&i) {
                                    self.rows.extend((i..end).map(Row::Version));
                                }
                                i = end;
                                continue;
                            }
                        }
                        self.rows.push(Row::Version(i));
                    }
                    i += 1;
                }
            }
            Scope::Workspace => self.rows.extend((0..self.archives.len()).map(Row::Archive)),
            Scope::Files(_) => self.rows.extend(
                self.files
                    .iter()
                    .enumerate()
                    .filter(|(_, f)| q.is_empty() || f.0.to_lowercase().contains(&q))
                    .map(|(i, _)| Row::File(i)),
            ),
            Scope::Links(_) => self.rows.extend((0..self.links.len()).map(Row::Link)),
        }
    }
}

impl App {
    /// 将历史检查器挂载到右侧边栏内容区，并同步展开/收起与加载状态。
    pub(in crate::app) fn place_history_panel(&mut self) {
        self.sync_history_inspector_visibility();
        let active = self.right_sidebar_history_active();
        let body = self.layout.right_sidebar_body;
        let overlay = self.panels.right_sidebar.peek && !self.right_sidebar_open();
        let p = &mut self.history.inspector.panel;
        if active && body.w > 0.0 && body.h > 0.0 {
            p.area = body;
            p.overlay = overlay;
        } else {
            p.area = Rect::default();
            p.overlay = false;
            p.list_area = Rect::default();
            p.list_content_h = 0.0;
        }
    }

    /// 按右侧边栏的显隐与当前面板，同步历史检查器的 `open` 状态及数据加载。
    pub(in crate::app) fn sync_history_inspector_visibility(&mut self) {
        let should_open = self.right_sidebar_history_active();
        let was_open = self.history.inspector.panel.open;
        if should_open == was_open {
            if should_open {
                self.sync_history_panel();
            }
            return;
        }
        let active_doc = self.editor.active().map(|d| d.id);
        let panel = &mut self.history.inspector.panel;
        if panel.preview.is_some() && active_doc == panel.preview {
            if !should_open && panel.job.take().is_some() {
                panel.selected = None;
                panel.refresh = true;
            }
            panel.open = should_open;
            if !should_open {
                panel.list_area = Rect::default();
                panel.list_content_h = 0.0;
            }
        } else {
            *panel = Panel {
                open: should_open,
                preview: panel.preview,
                preview_source: panel.preview_source.take(),
                limit: 40,
                ..Default::default()
            };
        }
        if should_open {
            self.sync_history_panel();
        }
    }

    pub(in crate::app) fn refresh_inspector_links(&mut self) {
        let p = &self.history.inspector.panel;
        if !p.open {
            return;
        }
        let Some(path) = p.file() else { return };
        let counts =
            [false, true].map(|incoming| self.inspector_links(path, incoming).map(|v| v.len()));
        self.history.inspector.panel.counts = counts;
    }

    pub(in crate::app) fn forget_history_tab(&mut self, id: DocumentId) {
        self.history.inspector.forget_temporary(id);
        self.close_temporary_preview(id);
    }

    fn close_temporary_preview(&mut self, id: DocumentId) {
        let inspector = &mut self.history.inspector;
        let Some((source, preview)) = inspector.temporary_preview else {
            return;
        };
        if source != id && preview != id {
            return;
        }
        inspector.temporary_preview = None;
        let panel = &mut inspector.panel;
        if panel.preview != Some(preview) {
            return;
        }
        panel.preview = None;
        panel.preview_source = None;
        panel.preview_target = None;
        if id == source
            && self.editor.document(preview).is_some_and(|d| {
                d.path.is_none() && !d.is_dirty() && (d.readonly || d.diff.is_some())
            })
        {
            self.editor.close_everywhere(preview);
            self.disk.loads.text_scrolls.remove(&preview);
            self.preview.markdown.forget(preview);
            self.drop_empty_pane();
            self.forget_closed_panes();
        }
    }

    fn toggle_temporary(&mut self) {
        let p = &self.history.inspector.panel;
        let Some(doc) = self.editor.active() else {
            return;
        };
        let Some(path) = p
            .file()
            .filter(|path| plinth_preview::markdown::is_markdown(path))
        else {
            return;
        };
        if p.scope != Scope::File
            || p.selected.is_some()
            || p.loading()
            || doc.path.as_deref() != Some(path)
            || p.preview == Some(doc.id)
        {
            return;
        }
        let entry = if p.temporary() {
            self.history.inspector.temporary.remove(&doc.id);
            self.close_temporary_preview(doc.id);
            None
        } else {
            if doc.in_conflict() || doc.is_pending() || !doc.edits_text() || self.saving(doc.id) {
                self.notify(NoticeKind::Warning, t!("history-busy"));
                return;
            }
            let Some(rope) = doc
                .text()
                .rope()
                .filter(|r| r.len_bytes() <= plinth_config::review::INLINE_LIMIT)
            else {
                self.notify(NoticeKind::Warning, t!("history-temporary-limit"));
                return;
            };
            if self.history.inspector.temporary.len() >= 8 {
                self.notify(NoticeKind::Warning, t!("history-temporary-full"));
                return;
            }
            let entry = RevisionEntry {
                timestamp_ms: std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as u64,
                source: Source::Temporary(rope.to_string().into()),
                note: None,
                author: None,
            };
            self.history
                .inspector
                .temporary
                .insert(doc.id, (path.to_owned(), entry.clone()));
            Some(entry)
        };
        let p = &mut self.history.inspector.panel;
        if let Some(entry) = entry {
            p.entries.insert(0, entry);
        } else {
            p.entries.remove(0);
        }
        p.anchor = None;
        p.expanded.clear();
        p.scroll = 0.;
        p.filter = Filter::All;
        p.query.clear();
        p.rebuild();
    }

    pub(in crate::app) fn press_history(&mut self, action: Action) {
        if action == Action::Toggle {
            if self.right_sidebar_history_active() {
                if self.panels.right_sidebar.peek && !self.right_sidebar_open() {
                    self.close_right_sidebar_sheet();
                } else {
                    self.set_right_sidebar(false);
                }
            } else {
                self.select_right_panel(RightPanelId::History);
                if !self.right_sidebar_open() && !self.panels.right_sidebar.peek {
                    self.toggle_right_sidebar();
                } else {
                    self.relayout();
                }
            }
            self.request_redraw();
            return;
        }
        if self.history.inspector.panel.binding.as_ref() != Some(&self.inspector_binding()) {
            self.sync_history_panel();
            return;
        }
        let panel = &mut self.history.inspector.panel;
        if !panel.open {
            return;
        }
        match action {
            Action::Toggle => unreachable!(),
            Action::Filter(filter) => {
                if panel.selected.is_some() {
                    panel.job = None;
                }
                panel.filter = filter;
                panel.scroll = 0.;
                panel.selected = None;
                panel.rebuild();
            }
            Action::Switch => {
                panel.scope = match panel.scope {
                    Scope::File | Scope::Files(_) => Scope::Workspace,
                    _ => Scope::File,
                };
                panel.query.clear();
                self.load_history();
            }
            Action::Current => {
                if panel.selected.take().is_some() {
                    panel.job = None;
                }
                panel.anchor = None;
                panel.preview_target = None;
                self.history_return();
            }
            Action::Refresh => {
                if let Scope::Links(incoming) = panel.scope {
                    self.press_history(Action::Links(incoming));
                } else {
                    panel.refresh = false;
                    self.load_history();
                }
            }
            Action::Temporary => self.toggle_temporary(),
            Action::Cleanup => {
                if panel.scope == Scope::Workspace
                    && panel.can_cleanup
                    && !panel.loading()
                    && let Some(store) = panel.store.clone()
                {
                    self.request_review_cleanup(store);
                }
            }
            Action::Track => {
                if panel.scope == Scope::Workspace
                    && let Some(root) = panel.root().map(Path::to_owned)
                {
                    self.request_review_tracking(&root);
                }
            }
            Action::Search | Action::Add => {
                let mut input = crate::app::TextField::default();
                let kind = if action == Action::Search {
                    input.set_text(&panel.query);
                    FormKind::Desktop(crate::app::dialog::DesktopForm::HistorySearch)
                } else {
                    let Some(root) = panel.root().map(Path::to_owned) else {
                        return;
                    };
                    if panel.scope != Scope::Workspace
                        || !self.review_enabled_for(&root)
                        || self.review_tracking_pending()
                    {
                        return;
                    }
                    FormKind::Desktop(crate::app::dialog::DesktopForm::Archive(root))
                };
                self.show_form_dialog(kind, input, DialogPart::Branch);
            }
            Action::Clear => self.search_history(String::new()),
            Action::Links(incoming) => {
                let Some(path) = panel.file().map(Path::to_owned) else {
                    return;
                };
                let links = self.inspector_links(&path, incoming).unwrap_or_default();
                let panel = &mut self.history.inspector.panel;
                panel.job = None;
                panel.links = links;
                panel.scroll = 0.;
                panel.query.clear();
                panel.scope = Scope::Links(incoming);
                panel.anchor = None;
                panel.selected = None;
                panel.rebuild();
            }
            Action::Row(row) => match panel.rows.get(row).copied() {
                Some(Row::Group(i, _)) => {
                    if !panel.expanded.remove(&i) {
                        panel.expanded.insert(i);
                    }
                    panel.rebuild();
                }
                Some(Row::Archive(i)) => {
                    let a = &panel.archives[i];
                    panel.scope = Scope::Files(a.timestamp_ms);
                    if a.matching_path.is_none() {
                        panel.query.clear();
                    }
                    self.load_history();
                }
                Some(Row::Link(i)) => {
                    let path = panel.links[i].clone();
                    self.open_path(&path);
                }
                Some(Row::Version(i) | Row::File(i)) => {
                    panel.selected = Some(i);
                    self.history_read(preview::Intent::Preview);
                }
                None => return,
            },
            Action::Anchor => {
                panel.anchor = if panel.anchor.is_some() {
                    None
                } else {
                    panel.selected
                };
            }
            Action::Compare => self.history_read(preview::Intent::Compare),
            Action::Restore => self.history_read(preview::Intent::Restore),
            Action::More => {
                panel.refresh = false;
                panel.limit += 40;
                self.load_history();
            }
            Action::OpenFile => {
                let Some((name, _)) = panel.selected.and_then(|i| panel.files.get(i)) else {
                    return;
                };
                let Some(store) = panel.store.as_ref() else {
                    return;
                };
                let path = store.workspace().join(name);
                if store.relative(&path).as_ref() != Some(name)
                    || !plinth_backend::fs::is_file(&path)
                {
                    self.notify(NoticeKind::Warning, t!("history-missing"));
                    return;
                }
                panel.scope = Scope::File;
                panel.query.clear();
                panel.binding = None;
                self.open_path(&path);
                self.sync_history_panel();
            }
        }
        self.request_redraw();
    }

    pub(in crate::app) fn search_history(&mut self, query: String) {
        let p = &mut self.history.inspector.panel;
        p.query = query.trim().to_owned();
        p.scroll = 0.;
        p.selected = None;
        if matches!(p.scope, Scope::Workspace) {
            self.load_history()
        } else {
            p.rebuild();
        }
        self.request_redraw();
    }

    pub(crate) fn apply_inspector_frame(&mut self, out: InspectorFrame) {
        let p = &mut self.history.inspector.panel;
        p.scroll = out.scroll;
        p.list_area = out.list_area;
        p.list_content_h = out.list_content_h;
    }
}
