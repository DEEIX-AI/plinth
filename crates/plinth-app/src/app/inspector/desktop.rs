//! Desktop implementation of the document and workspace history inspector.
#[path = "archive.rs"]
mod archive;
#[path = "load.rs"]
mod load;
#[path = "preview.rs"]
mod preview;

use crate::app::dialog::FormKind;
use crate::app::workspace::local_history::format_timestamp;
use crate::app::{App, Focus, NoticeKind};
use crate::layout::DialogPart;
use crate::theme::{BUTTON, SCROLLBAR_HIT, TAB_GAP};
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
use web_time::Instant;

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
    pub button: Rect,
    pub overlay: bool,
    pub hits: Vec<(Rect, Action)>,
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
    pub max_scroll: f32,
    pub git: bool,
    git_head: Option<String>,
    pub more: bool,
    pub words: Option<usize>,
    pub error: Option<String>,
    pub preview: Option<DocumentId>,
    preview_source: Option<(DocumentId, PathBuf)>,
    pub store: Option<ReviewStore>,
    pub refresh: bool,
    limit: usize,
    binding: Option<Binding>,
    job: Option<load::Job>,
}

#[derive(Default)]
pub(crate) struct Inspector {
    pub panel: Panel,
    pub(super) archives: archive::Writing,
}

pub(crate) fn is_save(source: &Source) -> bool {
    matches!(
        source,
        Source::Local(RevisionKind::Save | RevisionKind::Imported, _) | Source::Legacy(_)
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
        Source::Legacy(_) => kind_label(RevisionKind::Imported),
        Source::Git(..) => "Git",
    }
}

impl Panel {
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
    pub fn hit(&self, x: f32, y: f32) -> Option<Action> {
        self.hits
            .iter()
            .find(|(r, _)| r.contains(x, y))
            .map(|(_, a)| *a)
    }
    pub fn wheel(&mut self, (x, y): (f32, f32), dy: f32) -> bool {
        if !self.open || !self.area.contains(x, y) {
            return false;
        }
        self.scroll = (self.scroll - dy).clamp(0., self.max_scroll);
        true
    }

    fn rebuild(&mut self) {
        self.rows.clear();
        self.hits.clear();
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
                        Filter::Archives => !save && !git,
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
    pub(in crate::app) fn place_history_panel(&mut self) {
        let p = &mut self.history.inspector.panel;
        let l = &mut self.layout;
        p.area = Rect::default();
        p.overlay = false;
        if !p.open || l.editor.w < 1.0 {
            return;
        }
        let width = (l.editor.w * 0.31).clamp(310., 372.).min(l.editor.w);
        p.overlay = l.editor.w - width
            < if self.editor.panes.is_split() {
                540.
            } else {
                320.
            };
        p.area = Rect::new(l.editor.right() - width, l.editor.y, width, l.editor.h);
        if !p.overlay {
            l.editor.w -= width;
            l.text.w = (l.editor.right() - l.text.x).max(0.);
            if l.search.h > 0. {
                l.search.w = l.search.w.min((l.editor.w - 48.).max(0.));
                l.search.x = l.editor.right() - SCROLLBAR_HIT - 8. - l.search.w;
            }
        }
    }

    pub(in crate::app) fn place_history_button(&mut self) {
        let panel = &mut self.history.inspector.panel;
        let l = &mut self.layout;
        panel.button = Rect::default();
        if l.tabs.w < BUTTON * 2.
            || (!panel.open
                && self.editor.root().is_none()
                && self.editor.active().and_then(|d| d.path.as_ref()).is_none())
        {
            return;
        }
        panel.button = Rect::new(
            l.tabs.right() - BUTTON,
            l.tabs.y + (l.tabs.h - BUTTON) * 0.5,
            BUTTON,
            BUTTON,
        );
        l.tabs.w = (l.tabs.w - BUTTON - TAB_GAP).max(0.);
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

    pub(in crate::app) fn press_history(&mut self, action: Action) {
        if action != Action::Toggle
            && self.history.inspector.panel.binding.as_ref() != Some(&self.inspector_binding())
        {
            self.sync_history_panel();
            return;
        }
        let panel = &mut self.history.inspector.panel;
        if action != Action::Toggle && !panel.open {
            return;
        }
        match action {
            Action::Toggle => {
                let open = !panel.open;
                // On narrow screens closing the inspector is how the user reads
                // the full preview. Keep its relationship to the source tab.
                if panel.preview.is_some() && self.editor.active().map(|d| d.id) == panel.preview {
                    if panel.job.take().is_some() {
                        panel.selected = None;
                        panel.refresh = true;
                    }
                    panel.open = open;
                    panel.hits.clear();
                } else {
                    *panel = Panel {
                        open,
                        preview: panel.preview,
                        preview_source: panel.preview_source.take(),
                        limit: 40,
                        ..Default::default()
                    };
                }
                if open {
                    self.sync_history_panel();
                }
                self.relayout();
            }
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
                if panel.job.take().is_some() {
                    panel.selected = None;
                }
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
            Action::Search | Action::Add => {
                let mut input = crate::app::TextField::default();
                let kind = if action == Action::Search {
                    input.set_text(&panel.query);
                    FormKind::Desktop(crate::app::dialog::DesktopForm::HistorySearch)
                } else {
                    let Some(root) = panel.root() else { return };
                    FormKind::Desktop(crate::app::dialog::DesktopForm::Archive(root.to_path_buf()))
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
        if let Some(words) = out.words {
            p.words = Some(words);
        }
        p.hits = out.hits;
        p.scroll = out.scroll;
        p.max_scroll = out.max_scroll;
    }
}
