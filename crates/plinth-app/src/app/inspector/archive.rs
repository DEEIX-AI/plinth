use super::*;
use plinth_config::review::{DEFAULT_QUOTA, maintenance_due};
use plinth_core::text::Lines;
use plinth_editor::Content;

/// Capture the same immutable source used by background saves. Leave the
/// potentially large UTF-8 conversion and the actual disk reads to the worker.
pub(super) fn capture(text: &Content, limit: usize) -> std::io::Result<Option<Content>> {
    if text.byte_len(0, text.end_pos()) > limit as u64 {
        return Ok(None);
    }
    Ok(Some(match text {
        Content::Rope(r) => Content::Rope(r.clone()),
        Content::Large(l) => Content::Large(Box::new(l.try_clone()?)),
    }))
}

pub(super) struct Pending {
    root: PathBuf,
    done: mpsc::Receiver<std::io::Result<bool>>,
}

impl App {
    pub(in crate::app) fn history_saved(&mut self, id: DocumentId) {
        if let Some(path) = self.editor.document(id).and_then(|d| d.path.as_deref())
            && self.history.inspector.panel.file() == Some(path)
        {
            self.history.inspector.panel.refresh = true;
        }
    }

    pub(in crate::app) fn add_archive(&mut self, root: &Path, note: String) {
        // The form may outlive the workspace or tracking permission it was opened for.
        let Some(store) = self
            .review_tracking_store(root)
            .filter(|s| s.workspace() == root)
            .cloned()
        else {
            self.notify(NoticeKind::Warning, t!("history-busy"));
            return;
        };
        if self.editor.root() != Some(root)
            || self.review_tracking_pending()
            || self.history.inspector.pending_archive.is_some()
            || !self.disk.saves.running.is_empty()
        {
            self.notify(NoticeKind::Warning, t!("history-busy"));
            return;
        }
        let note = note.trim();
        let note = (!note.is_empty()).then(|| note.to_owned());
        let (tx, done) = mpsc::channel();
        self.history.inspector.pending_archive = Some(Pending {
            root: root.to_owned(),
            done,
        });
        self.spawn_then(crate::app::BackgroundJob::InspectorReady, move || {
            // Only include saved files. Open tabs can contain unrelated private drafts.
            let result = store.archive_workspace(RevisionKind::Archive, note, &[]);
            let _ = tx.send(result);
            if maintenance_due() {
                let _ = store.gc(DEFAULT_QUOTA);
            }
        });
    }

    pub(super) fn poll_archive(&mut self, wait: bool) {
        let Some(task) = self.history.inspector.pending_archive.take() else {
            return;
        };
        let result = if wait {
            task.done.recv().ok()
        } else {
            match task.done.try_recv() {
                Ok(r) => Some(r),
                Err(mpsc::TryRecvError::Empty) => {
                    self.history.inspector.pending_archive = Some(task);
                    return;
                }
                Err(_) => None,
            }
        };
        match result {
            Some(Ok(changed)) => {
                if changed && self.editor.root() == Some(task.root.as_path()) {
                    self.flash(t!("history-added"));
                    let p = &mut self.history.inspector.panel;
                    if p.open && matches!(p.scope, Scope::File | Scope::Workspace) {
                        p.refresh = true;
                        if p.scope == Scope::Workspace {
                            p.query.clear();
                        }
                        self.sync_history_panel();
                    }
                    self.request_redraw();
                }
            }
            Some(Err(e)) => self.notify(
                NoticeKind::Warning,
                t!("workspace-review-error", error = e.to_string()),
            ),
            None => self.notify(NoticeKind::Warning, t!("history-unavailable")),
        }
    }

    pub(in crate::app) fn finish_history_session(&mut self) {
        // Only finish an explicitly requested archive. Never begin one on exit.
        self.poll_archive(true);
    }
}
