//! Reuse one read-only comparison tab. Never let a late Git response change
//! the active document, or apply actions to a different scan.
use std::sync::mpsc;

use plinth_editor::diff_view::{DiffSide, DiffView, RIGHT};

use super::*;
use crate::app::{Focus, scroll::set_scroll_line};

pub(super) struct Preview {
    pub id: DocumentId,
    pub change: ExternalChange,
    pub head: bool,
}

pub(super) struct Loading {
    source: Option<DocumentId>,
    change: ExternalChange,
    head: bool,
    comparison_head: Option<String>,
    result: mpsc::Receiver<Result<FileDiff, String>>,
}

fn comparison(
    store: &ReviewStore,
    change: &ExternalChange,
    head: bool,
) -> Result<FileDiff, String> {
    let error = |e: io::Error| e.to_string();
    store.verify(change).map_err(error)?;
    let comparison = if head {
        let current = change
            .after
            .as_deref()
            .map(|hash| store.text(hash))
            .transpose()
            .map_err(error)?;
        FileDiff::local_head(&store.workspace().join(&change.path), current)?
    } else {
        FileDiff::external(store, change).map_err(error)?
    };
    store.verify(change).map_err(error)?;
    Ok(comparison)
}

impl App {
    pub(super) fn compare_review(&mut self, change: ExternalChange, head: bool) {
        if change.whole_file {
            self.notify(NoticeKind::Info, t!("workspace-review-whole"));
            return;
        }
        let Some(store) = self.history.changes.snapshot.store.clone() else {
            self.notify(NoticeKind::Warning, t!("workspace-review-stale"));
            return;
        };
        let (tx, result) = mpsc::channel();
        let comparison_head = self.history.changes.snapshot.comparison_head.clone();
        self.history.changes.loading = Some(Loading {
            source: self.editor.active().map(|d| d.id),
            change: change.clone(),
            head,
            comparison_head: comparison_head.clone(),
            result,
        });
        self.spawn_then(crate::app::BackgroundJob::ReviewReady, move || {
            let result = comparison(&store, &change, head);
            if head
                && plinth_editor::git::revisions::comparison_head(store.workspace())
                    != comparison_head
            {
                return;
            }
            let _ = tx.send(result);
        });
    }

    pub(super) fn poll_comparison(&mut self) {
        let state = &mut self.history.changes;
        let Some(loading) = state.loading.take() else {
            return;
        };
        let result = match loading.result.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => {
                state.loading = Some(loading);
                return;
            }
            Err(mpsc::TryRecvError::Disconnected) => return,
        };
        let Loading {
            change,
            head,
            source,
            comparison_head,
            ..
        } = loading;
        if self.editor.active().map(|d| d.id) != source
            || (head && state.snapshot.comparison_head != comparison_head)
            || state.snapshot.find(&change.path) != Some(&change)
        {
            return;
        }
        let diff = match result {
            Ok(diff) if !diff.whole_file => diff,
            Ok(_) => {
                self.notify(NoticeKind::Info, t!("workspace-review-whole"));
                return;
            }
            Err(err) => {
                self.notify(
                    NoticeKind::Warning,
                    t!("workspace-review-error", error = err),
                );
                return;
            }
        };
        let old_name = match &change.kind {
            ChangeKind::Renamed { from } if !head => from,
            _ => &change.path,
        };
        let language = plinth_syntax::detect(&change.path);
        let base = if head {
            t!("workspace-review-head")
        } else {
            t!("workspace-review-baseline")
        };
        let title = format!("{base} ↔ {}", change.path);
        let old = DiffSide::new(
            format!("{base} · {old_name}"),
            diff.before.as_deref().unwrap_or_default(),
            None,
            language,
        )
        .with_missing(diff.before.is_none());
        let new = DiffSide::new(
            format!("{} · {}", t!("workspace-review-disk"), change.path),
            diff.after.as_deref().unwrap_or_default(),
            None,
            language,
        )
        .with_missing(diff.after.is_none());
        let slot = state.preview.as_ref().map(|p| p.id);
        let index = self
            .editor
            .show_diff_in(slot, &title, DiffView::new(old, new));
        let doc = &mut self.editor.documents[index];
        state.preview = Some(Preview {
            id: doc.id,
            change,
            head,
        });
        if let Some(view) = doc.diff.as_deref_mut() {
            view.set_unified(false);
            if let Some(first) = view.hunk_rows[RIGHT].first() {
                let line = first.start.saturating_sub(3);
                set_scroll_line(doc, line as f64);
            }
        }
        self.focus = Focus::Editor;
        self.relayout();
        self.clamp_scroll();
        self.request_redraw();
    }

    pub(super) fn close_review_preview(&mut self) {
        if let Some(p) = self.history.changes.preview.take() {
            self.close_documents(&[p.id]);
        }
    }
}
