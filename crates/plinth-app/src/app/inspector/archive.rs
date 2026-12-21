use super::*;
use plinth_config::review::{DEFAULT_QUOTA, TEXT_LIMIT, maintenance_due};
use plinth_core::text::Lines;
use plinth_editor::Content;
use web_time::Duration;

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

const PAUSE: Duration = Duration::from_secs(15 * 60);

#[derive(Default)]
pub(in crate::app) struct Writing {
    seen: Option<(DocumentId, u64)>,
    due: Option<Instant>,
    pending: Option<Pending>,
}

struct Pending {
    root: PathBuf,
    manual: bool,
    done: mpsc::Receiver<std::io::Result<bool>>,
}

impl App {
    pub(in crate::app) fn history_saved(&mut self, id: DocumentId) {
        let Some(doc) = self.editor.document(id) else {
            return;
        };
        let Some(path) = doc.path.as_ref() else {
            return;
        };
        let inspector = &mut self.history.inspector;
        if inspector.panel.file() == Some(path) {
            inspector.panel.refresh = true;
        }
        if self
            .editor
            .root()
            .is_some_and(|root| path.starts_with(root))
        {
            inspector.archives.seen = Some((doc.id, doc.revision));
            inspector.archives.due = Some(Instant::now() + PAUSE);
        }
    }

    pub(in crate::app) fn history_tick(&mut self, now: Instant) -> Option<Instant> {
        self.sync_history_panel();
        let writing = &mut self.history.inspector.archives;
        if let Some(doc) = self.editor.active()
            && doc.is_dirty()
            && !doc.in_conflict()
            && doc
                .path
                .as_ref()
                .zip(self.editor.root())
                .is_some_and(|(path, root)| path.starts_with(root))
            && writing.seen != Some((doc.id, doc.revision))
        {
            writing.seen = Some((doc.id, doc.revision));
            writing.due = Some(now + PAUSE);
        }
        let due = writing.due?;
        if due > now {
            return Some(due);
        }
        if writing.pending.is_some() || !self.disk.saves.running.is_empty() {
            return Some(now + Duration::from_secs(1));
        }
        writing.due = None;
        self.start_archive(RevisionKind::Idle, None);
        None
    }

    pub(in crate::app) fn add_archive(&mut self, root: &Path, note: String) {
        if self.editor.root() != Some(root)
            || self.history.inspector.archives.pending.is_some()
            || self.history.changes.snapshot.store.is_none()
        {
            self.notify(NoticeKind::Warning, t!("history-busy"));
            return;
        }
        let note = note.trim();
        self.start_archive(
            RevisionKind::Archive,
            (!note.is_empty()).then(|| note.to_owned()),
        );
    }

    fn start_archive(&mut self, kind: RevisionKind, note: Option<String>) {
        let Some(store) = self.history.changes.snapshot.store.clone() else {
            return;
        };
        let root = store.workspace().to_owned();
        let mut snapshots = Vec::new();
        for doc in &self.editor.documents {
            if !doc.is_dirty() || !doc.edits_text() {
                continue;
            }
            let Some(path) = doc.path.as_ref().filter(|p| p.starts_with(&root)) else {
                continue;
            };
            match capture(doc.text(), TEXT_LIMIT) {
                Ok(Some(text)) => snapshots.push((path.clone(), text)),
                Ok(None) => {}
                Err(e) => {
                    self.notify(
                        NoticeKind::Warning,
                        t!("workspace-review-error", error = e.to_string()),
                    );
                    return;
                }
            }
        }
        let (tx, done) = mpsc::channel();
        self.history.inspector.archives.pending = Some(Pending {
            root,
            manual: kind == RevisionKind::Archive,
            done,
        });
        self.spawn_then(crate::app::BackgroundJob::InspectorReady, move || {
            let drafts = snapshots
                .into_iter()
                .filter(|(path, _)| store.relative(path).is_some())
                .map(|(p, text)| {
                    Self::history_draft(&text)
                        .map(|body| (p, body))
                        .ok_or_else(|| std::io::Error::other(t!("history-unavailable")))
                })
                .collect::<std::io::Result<Vec<_>>>();
            let result = drafts.and_then(|drafts| store.archive_workspace(kind, note, &drafts));
            let _ = tx.send(result);
            if maintenance_due() {
                let _ = store.gc(DEFAULT_QUOTA);
            }
        });
    }

    pub(super) fn poll_archive(&mut self, wait: bool) {
        let Some(task) = self.history.inspector.archives.pending.take() else {
            return;
        };
        let result = if wait {
            task.done.recv().ok()
        } else {
            match task.done.try_recv() {
                Ok(r) => Some(r),
                Err(mpsc::TryRecvError::Empty) => {
                    self.history.inspector.archives.pending = Some(task);
                    return;
                }
                Err(_) => None,
            }
        };
        match result {
            Some(Ok(changed)) => {
                if changed && self.editor.root() == Some(task.root.as_path()) {
                    if task.manual {
                        self.flash(t!("history-added"));
                    }
                    let p = &mut self.history.inspector.panel;
                    if p.open && matches!(p.scope, Scope::File | Scope::Workspace) {
                        p.refresh = true;
                        if task.manual {
                            p.selected = None;
                            p.anchor = None;
                            p.query.clear();
                            p.filter = Filter::All;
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

    pub(in crate::app) fn finish_history_session(&mut self, exit: bool) {
        self.poll_archive(true);
        if self.history.changes.snapshot.store.is_some() {
            self.start_archive(RevisionKind::Closed, None);
            if exit {
                self.poll_archive(true);
            }
        }
        let writing = &mut self.history.inspector.archives;
        writing.due = None;
        writing.seen = None;
    }
}
