//! Desktop implementation of external-change review.
#[path = "decisions.rs"]
mod decisions;
#[path = "inline.rs"]
pub(crate) mod inline;
#[path = "layout.rs"]
mod layout;
#[path = "preview.rs"]
mod preview;

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

use plinth_config::review::{ChangeKind, ExternalChange, ReviewReport, ReviewStore};
use plinth_editor::DocumentId;
use plinth_editor::git::revisions::FileDiff;
use plinth_i18n::t;
use plinth_render::Rect;

use super::{Action, ReviewScroll};
use crate::app::{App, NoticeKind};

pub use decisions::Ticket;
pub(crate) use layout::Style;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Stats {
    pub added: usize,
    pub deleted: usize,
    pub files: usize,
    pub partial: bool,
    restore_blocked: bool,
}

impl Stats {
    fn include(&mut self, other: Self) {
        self.added += other.added;
        self.deleted += other.deleted;
        self.files += other.files;
        self.partial |= other.partial;
        self.restore_blocked |= other.restore_blocked;
    }
}

#[derive(Default)]
struct Folder {
    dirs: BTreeMap<String, Folder>,
    files: Vec<(usize, Stats)>,
    stats: Stats,
}

impl Folder {
    fn flatten(self, parent: &str, depth: usize, rows: &mut Vec<Row>) {
        for (name, dir) in self.dirs {
            let path = format!("{parent}{name}/");
            rows.push(Row {
                depth,
                key: RowKey::Directory(path.clone()),
                label: name,
                stats: dir.stats,
            });
            dir.flatten(&path, depth + 1, rows);
        }
        for (index, stats) in self.files {
            rows.push(Row {
                depth,
                key: RowKey::File(index),
                label: String::new(),
                stats,
            });
        }
    }
}

enum RowKey {
    Directory(String),
    File(usize),
}

struct Row {
    depth: usize,
    key: RowKey,
    label: String,
    stats: Stats,
}

#[derive(Default)]
pub(crate) struct Snapshot {
    pub(in crate::app) store: Option<ReviewStore>,
    pub root: PathBuf,
    head: Option<String>,
    comparison_head: Option<String>,
    endings_only: BTreeSet<String>,
    pub report: ReviewReport,
    rows: Vec<Row>,
    totals: Stats,
}

/// Immutable object pairs survive unrelated watcher events. Keep only the
/// pairs still in the current report and share counts for identical files.
pub(in crate::app) type LineCounts = BTreeMap<(Option<String>, Option<String>), Stats>;

impl Snapshot {
    /// Build line counts and directory aggregates off the event thread.
    pub(crate) fn scan(store: &ReviewStore, paths: Option<&[PathBuf]>) -> io::Result<Self> {
        Self::scan_cached(store, paths, &mut LineCounts::new())
    }

    pub(in crate::app) fn scan_cached(
        store: &ReviewStore,
        paths: Option<&[PathBuf]>,
        cache: &mut LineCounts,
    ) -> io::Result<Self> {
        let previous = std::mem::take(cache);
        let head = plinth_editor::git::revisions::head_fingerprint(store.workspace());
        let report = store.reconcile_paths(head.clone(), paths)?;
        let mut tree = Folder::default();
        let mut endings_only = BTreeSet::new();
        for (i, change) in report.changes.iter().enumerate() {
            let mut stats = Stats {
                files: 1,
                partial: change.whole_file,
                ..Stats::default()
            };
            if !change.whole_file && change.before != change.after {
                let key = (change.before.clone(), change.after.clone());
                if let Some(old) = previous.get(&key).or_else(|| cache.get(&key)) {
                    stats = *old;
                } else {
                    for hunk in FileDiff::external(store, change)?.hunks {
                        stats.added += hunk.new.len();
                        stats.deleted += hunk.old.len();
                    }
                }
                if stats.added == 0
                    && stats.deleted == 0
                    && change.before.is_some()
                    && change.after.is_some()
                {
                    endings_only.insert(change.path.clone());
                }
                cache.insert(key, stats);
            }
            stats.restore_blocked = change.metadata_only || change.protected;
            let mut folder = &mut tree;
            folder.stats.include(stats);
            if let Some((path, _)) = change.path.rsplit_once('/') {
                for component in path.split('/') {
                    folder = folder.dirs.entry(component.to_owned()).or_default();
                    folder.stats.include(stats);
                }
            }
            folder.files.push((i, stats));
        }
        let totals = tree.stats;
        let mut rows = Vec::new();
        tree.flatten("", 0, &mut rows);
        Ok(Self {
            store: Some(store.clone()),
            root: store.workspace().to_owned(),
            head,
            comparison_head: plinth_editor::git::revisions::comparison_head(store.workspace()),
            endings_only,
            report,
            rows,
            totals,
        })
    }

    fn find(&self, path: &str) -> Option<&ExternalChange> {
        let changes = &self.report.changes;
        changes
            .binary_search_by(|c| c.path.as_str().cmp(path))
            .ok()
            .map(|i| &changes[i])
    }
}

#[derive(Default)]
pub(crate) struct ReviewState {
    pub inline: inline::Inline,
    // A held shortcut can outlive both the last hunk and its document.
    pub(in crate::app) held_review_key: Option<winit::keyboard::NamedKey>,
    pub snapshot: Snapshot,
    folded: BTreeSet<String>,
    scope: Option<String>,
    scope_stats: Stats,
    // When the selected path disappears, never silently widen to the workspace.
    needs_scope: bool,
    dismissed: Option<DocumentId>,
    refreshing: bool,
    collapsed: bool,
    visible: Vec<usize>,
    offset: f32,
    viewport: Rect,
    pub panel: Rect,
    pub bar: Rect,
    pub sidebar: Vec<layout::Control>,
    pub buttons: Vec<layout::Control>,
    preview: Option<preview::Preview>,
    loading: Option<preview::Loading>,
    pub(crate) undo: BTreeMap<PathBuf, ExternalChange>,
}

impl ReviewState {
    fn rebuild(&mut self) {
        self.update_scope();
        self.visible.clear();
        let mut hidden = usize::MAX;
        for (i, row) in self.snapshot.rows.iter().enumerate() {
            if row.depth > hidden {
                continue;
            }
            self.visible.push(i);
            hidden = match &row.key {
                RowKey::Directory(p) if self.folded.contains(p) => row.depth,
                _ => usize::MAX,
            };
        }
    }

    fn readonly(&self, active: Option<DocumentId>) -> bool {
        self.preview
            .as_ref()
            .is_some_and(|p| Some(p.id) == active && p.head)
    }

    fn current(&self, doc: &plinth_editor::Document) -> Option<&ExternalChange> {
        if let Some(p) = self.preview.as_ref().filter(|p| p.id == doc.id) {
            return self
                .snapshot
                .find(&p.change.path)
                .filter(|c| **c == p.change);
        }
        let rel = doc
            .path
            .as_ref()?
            .strip_prefix(&self.snapshot.root)
            .ok()?
            .to_str()?;
        self.snapshot
            .find(&rel.replace(std::path::MAIN_SEPARATOR, "/"))
    }

    fn update_scope(&mut self) {
        self.scope_stats = if let Some(scope) = self.scope.as_deref() {
            self.snapshot
                .rows
                .iter()
                .find(|row| match &row.key {
                    RowKey::Directory(p) => p == scope,
                    RowKey::File(i) => self.snapshot.report.changes[*i].path == scope,
                })
                .map(|row| row.stats)
                .unwrap_or_default()
        } else {
            self.snapshot.totals
        };
    }

    fn select(&mut self, action: Action) {
        match action {
            Action::Collapse => self.collapsed = !self.collapsed,
            Action::ScopeAll => {
                self.scope = None;
                self.needs_scope = false;
            }
            Action::Fold(i) | Action::Select(i) => {
                if let Some(Row {
                    key: RowKey::Directory(path),
                    ..
                }) = self.snapshot.rows.get(i)
                {
                    if action == Action::Fold(i) {
                        if !self.folded.remove(path) {
                            self.folded.insert(path.clone());
                        }
                        self.rebuild();
                    } else if self.scope.as_ref() == Some(path) {
                        self.scope = None;
                        self.needs_scope = false;
                    } else {
                        self.scope = Some(path.clone());
                        self.needs_scope = false;
                    }
                }
            }
            _ => {}
        }
    }
}

impl App {
    pub(in crate::app) fn reset_review_for_root(&mut self, root: Option<&Path>) {
        if root != Some(self.history.changes.snapshot.root.as_path()) {
            self.finish_history_session(false);
            self.history.review = Default::default();
            self.history.changes = Default::default();
        }
    }

    pub(in crate::app) fn poll_review(&mut self) {
        let result = self
            .history
            .review
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .report
            .take();
        if let Some(result) = result {
            self.history.changes.refreshing = false;
            match result {
                Ok(s) if self.editor.root() == Some(&s.root) => self.install_review(s),
                Ok(_) => {}
                Err(err) => {
                    self.relayout();
                    self.notify(
                        NoticeKind::Warning,
                        t!("workspace-review-error", error = err.to_string()),
                    );
                }
            }
        }
        self.poll_comparison();
        self.poll_inline();
    }

    pub(in crate::app) fn install_review(&mut self, snapshot: Snapshot) {
        let state = &mut self.history.changes;
        let stale = state.preview.as_ref().is_some_and(|p| {
            snapshot.find(&p.change.path) != Some(&p.change)
                || (p.head && snapshot.comparison_head != state.snapshot.comparison_head)
        });
        state.refreshing = false;
        if state.scope.is_some() && !snapshot.report.changes.iter().any(|c| state.in_scope(c)) {
            state.scope = None;
            state.needs_scope = true;
        }
        if snapshot.report.changes.is_empty() {
            state.offset = 0.0;
            state.needs_scope = false;
            state.dismissed = None;
        }
        if state.snapshot.comparison_head != snapshot.comparison_head
            || state.snapshot.report.changes.len() != snapshot.report.changes.len()
            || state.snapshot.store.is_none()
        {
            self.history.inspector.panel.refresh = true;
        }
        state.snapshot = snapshot;
        state.rebuild();
        if stale {
            let active = self.editor.active().map(|doc| doc.id);
            self.close_review_preview();
            if self.editor.active().map(|doc| doc.id) != active {
                self.history.changes.dismissed = self.editor.active().map(|d| d.id);
            }
        }
        self.relayout();
        self.request_redraw();
    }

    pub(in crate::app) fn press_review(&mut self, action: Action) {
        let state = &mut self.history.changes;
        match action {
            Action::PrevHunk | Action::NextHunk | Action::Locate(_) | Action::ToggleInline => {
                self.navigate_hunk(action)
            }
            Action::KeepHunk | Action::RestoreHunk => {
                if self.visible_hunk().is_none() {
                    return;
                }
                if self
                    .editor
                    .active()
                    .and_then(|d| self.history.changes.current(d))
                    .is_some_and(|c| c.kind == ChangeKind::Added)
                {
                    self.request_decision(if action == Action::KeepHunk {
                        Action::Keep
                    } else {
                        Action::Restore
                    });
                } else {
                    self.request_decision(action);
                }
            }
            Action::Open(i) => {
                let Some(c) = state.snapshot.report.changes.get(i).cloned() else {
                    return;
                };
                state.loading = None;
                state.scope = Some(c.path.clone());
                state.update_scope();
                state.needs_scope = false;
                state.dismissed = None;
                self.relayout();
                if c.kind == ChangeKind::Deleted {
                    self.compare_review(c, false);
                } else {
                    let file = self.history.changes.snapshot.root.join(c.path);
                    self.open_path(&file);
                }
            }
            Action::Head | Action::External | Action::Compare | Action::Article => {
                let Some(c) = self.editor.active().and_then(|d| state.current(d)).cloned() else {
                    return;
                };
                if action == Action::Article {
                    let path = state.snapshot.root.join(c.path);
                    state.loading = None;
                    self.open_path(&path);
                } else {
                    self.compare_review(c, action == Action::Head);
                }
            }
            Action::Keep
            | Action::Restore
            | Action::KeepScope
            | Action::RestoreScope
            | Action::Reset => {
                self.request_decision(action);
            }
            _ => {
                state.select(action);
                state.update_scope();
                self.relayout();
                self.request_redraw();
            }
        }
    }
}
