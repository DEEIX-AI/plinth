//! Freeze the exact reviewed set before confirmation. Validate all tokens
//! before starting the batch and each destination again at publication.
use super::*;
use plinth_editor::git::revisions::head_fingerprint;
use std::io::ErrorKind;

#[derive(Clone, Debug)]
pub struct Ticket {
    store: ReviewStore,
    root: PathBuf,
    head: Option<String>,
    action: Action,
    changes: Vec<ExternalChange>,
    source: Option<DocumentId>,
    hunk: Option<plinth_core::diff::LineHunk>,
}

fn ensure_parent(path: &Path) -> io::Result<()> {
    plinth_backend::fs::create_dir_all(path.parent().ok_or(ErrorKind::InvalidInput)?)
}

fn restore(
    store: &ReviewStore,
    c: &ExternalChange,
    trash: fn(&Path) -> io::Result<()>,
) -> io::Result<()> {
    let path = store.workspace().join(&c.path);
    store.verify(c)?;
    match &c.kind {
        ChangeKind::Added => trash(&path),
        ChangeKind::Renamed { from } => {
            let old = store.workspace().join(from);
            ensure_parent(&old)?;
            store.verify(c)?;
            plinth_backend::fs::rename_no_replace(&path, &old)
        }
        ChangeKind::Deleted | ChangeKind::Modified => {
            let text = store.text(c.before.as_deref().ok_or(ErrorKind::InvalidData)?)?;
            if c.kind == ChangeKind::Deleted {
                ensure_parent(&path)?;
                store.verify(c)?;
                return plinth_backend::fs::create_new(&path, text.as_bytes());
            }
            if !plinth_config::files::write_atomic_bytes_if(&path, text.as_bytes(), || {
                store.verify(c).is_ok()
            })? {
                return Err(ErrorKind::WouldBlock.into());
            }
            Ok(())
        }
    }
}

impl App {
    pub(in crate::app) fn review_ticket(&self, action: Action) -> Option<Ticket> {
        let state = &self.history.changes;
        let source = self.editor.active().map(|d| d.id);
        if state.readonly(source)
            || state.refreshing
            || (state.needs_scope && matches!(action, Action::KeepScope | Action::RestoreScope))
        {
            return None;
        }
        let changes = match action {
            Action::Restore | Action::Keep | Action::KeepHunk | Action::RestoreHunk => {
                vec![state.current(self.editor.active()?)?.clone()]
            }
            Action::RestoreScope | Action::KeepScope => state
                .snapshot
                .report
                .changes
                .iter()
                .filter(|c| state.in_scope(c))
                .cloned()
                .collect(),
            Action::Reset => state.snapshot.report.changes.clone(),
            _ => return None,
        };
        if changes.is_empty()
            || matches!(
                action,
                Action::Restore | Action::RestoreScope | Action::RestoreHunk
            ) && changes.iter().any(|c| c.metadata_only || c.protected)
        {
            return None;
        }
        Some(Ticket {
            hunk: if matches!(action, Action::KeepHunk | Action::RestoreHunk) {
                Some(self.visible_hunk()?)
            } else {
                None
            },
            store: state.snapshot.store.clone()?,
            root: state.snapshot.root.clone(),
            head: state.snapshot.head.clone(),
            source,
            action,
            changes,
        })
    }

    pub(super) fn request_decision(&mut self, action: Action) {
        let Some(ticket) = self.review_ticket(action) else {
            return;
        };
        let count = ticket.changes.len();
        let first = &ticket.changes[0];
        let restore = matches!(action, Action::Restore | Action::RestoreScope);
        let scope = if count == 1 {
            first.path.clone()
        } else {
            self.history
                .changes
                .scope
                .clone()
                .unwrap_or_else(|| t!("workspace-review-all").to_owned())
        };
        let (message, detail, button) = if action == Action::Reset {
            (
                t!("workspace-review-reset-title", count = count),
                t!("workspace-review-reset-detail"),
                t!("workspace-review-reset"),
            )
        } else if restore && count == 1 && first.kind == ChangeKind::Added {
            (
                t!("workspace-review-trash-title", path = first.path.as_str()),
                t!("workspace-review-trash-detail"),
                t!("workspace-review-trash"),
            )
        } else if restore && count == 1 && first.whole_file {
            (
                t!("workspace-review-whole-title", path = first.path.as_str()),
                t!("workspace-review-whole-detail"),
                layout::verbs(&first.kind).0,
            )
        } else if restore && count > 1 {
            let trash = ticket
                .changes
                .iter()
                .filter(|c| c.kind == ChangeKind::Added)
                .count();
            let message = if trash == 0 {
                t!("workspace-review-confirm", scope = scope, count = count)
            } else {
                t!(
                    "workspace-review-confirm-trash",
                    scope = scope,
                    count = count,
                    trash = trash
                )
            };
            (
                message,
                t!("workspace-review-confirm-detail"),
                t!("workspace-review-revert"),
            )
        } else {
            self.execute_decision(&ticket);
            return;
        };
        self.show_confirm(&message, detail, button, move |ok| {
            ok.then(|| crate::app::WorkspaceEvent::ReviewConfirm(Box::new(ticket.clone())).into())
        });
    }

    fn validate_decision(&self, ticket: &Ticket) -> io::Result<()> {
        let active = self.editor.active().map(|d| d.id);
        if self.editor.root() != Some(&ticket.root)
            || self.review_tracking_store(&ticket.root) != Some(&ticket.store)
            || active != ticket.source
            || self.history.changes.readonly(active)
            || head_fingerprint(&ticket.root) != ticket.head
        {
            return Err(ErrorKind::WouldBlock.into());
        }
        let mut paths = BTreeSet::new();
        for c in &ticket.changes {
            paths.insert(ticket.root.join(&c.path));
            if let ChangeKind::Renamed { from } = &c.kind {
                paths.insert(ticket.root.join(from));
            }
        }
        for doc in &self.editor.documents {
            if doc.path.as_ref().is_some_and(|p| paths.contains(p))
                && (doc.is_dirty() || doc.is_pending() || doc.in_conflict() || self.saving(doc.id))
            {
                return Err(ErrorKind::WouldBlock.into());
            }
        }
        Ok(())
    }

    fn apply_decision(&mut self, ticket: &Ticket, done: &mut usize) -> io::Result<()> {
        let _lock = plinth_config::WorkspaceLayout::new(&ticket.root)
            .try_acquire_lock()?
            .ok_or(ErrorKind::WouldBlock)?;
        self.validate_decision(ticket)?;
        let store = &ticket.store;
        let changes = &ticket.changes;
        if let Some(hunk) = &ticket.hunk {
            if self.visible_hunk().as_ref() != Some(hunk) {
                return Err(ErrorKind::WouldBlock.into());
            }
            let change = &changes[0];
            if ticket.action == Action::KeepHunk {
                store.keep_hunk(change, hunk)?;
            } else {
                store.restore_hunk(change, hunk)?;
                *done = 1;
                // A content decision never reverts an outstanding rename.
                // The active clean buffer still holds the exact reviewed text.
                if let Some(doc) = self.editor.active_mut() {
                    doc.history.seal();
                    if !matches!(doc.take_disk_version(), Ok(true)) {
                        self.notify(NoticeKind::Warning, t!("workspace-review-reload"));
                    }
                }
            }
            let inline = &mut self.history.changes.inline;
            inline.armed = false;
            inline.auto = false;
            inline.clear_frame();
            return Ok(());
        }
        match ticket.action {
            Action::Reset => store.reset_matching(ticket.head.clone(), Some(changes)),
            Action::Keep | Action::KeepScope => store.keep_many(changes),
            Action::Restore | Action::RestoreScope => {
                let result = store.with_restore_guard(changes, || {
                    for c in changes {
                        // A review scan can beat the document watcher's reread.
                        // Bring clean buffers up to the reviewed bytes first so
                        // undo returns to the exact version the user rejected.
                        if c.kind == ChangeKind::Modified
                            && let Some(doc) = self
                                .editor
                                .documents
                                .iter_mut()
                                .find(|d| d.path.as_deref() == Some(&ticket.root.join(&c.path)))
                            && let Some(loaded) = doc.loaded_text()
                            && c.after.as_deref()
                                != Some(&plinth_config::sha256_hex(loaded.as_bytes()))
                        {
                            doc.history.seal();
                            doc.take_disk_version().map_err(|_| ErrorKind::WouldBlock)?;
                        }
                        restore(store, c, self.trash)?;
                        *done += 1;
                    }
                    Ok(())
                });
                for c in &changes[..*done] {
                    self.finish_revert(&ticket.root, c, changes.len() == 1);
                }
                result
            }
            _ => Err(ErrorKind::InvalidInput.into()),
        }
    }

    pub(in crate::app) fn execute_decision(&mut self, ticket: &Ticket) {
        if self.editor.root() != Some(&ticket.root)
            || self.review_tracking_store(&ticket.root) != Some(&ticket.store)
        {
            return;
        }
        let mut done = 0;
        let result = self.apply_decision(ticket, &mut done);
        if let Err(err) = result {
            let message = if done > 0 {
                t!(
                    "workspace-review-partial",
                    count = done,
                    error = err.to_string()
                )
            } else if err.kind() == ErrorKind::WouldBlock {
                t!("workspace-review-stale").to_owned()
            } else {
                t!("workspace-review-error", error = err.to_string())
            };
            self.notify(NoticeKind::Warning, message);
        }
        let mut paths = Vec::new();
        if ticket.action == Action::Reset {
            // A rejected reset may have encountered previously unseen files.
            paths.push(ticket.root.clone());
        }
        for c in &ticket.changes {
            paths.push(ticket.root.join(&c.path));
            if let ChangeKind::Renamed { from } = &c.kind {
                paths.push(ticket.root.join(from));
            }
        }
        // Invalidate the old buttons immediately; a second click must not
        // apply the same coordinates to the next file in the list.
        self.history.changes.loading = None;
        self.history.changes.clear_panel();
        self.history.changes.buttons.clear();
        self.history.changes.bar = Rect::default();
        if self.link.proxy.is_some() {
            self.history.changes.refreshing = true;
            self.queue_review(
                ticket.root.clone(),
                Some(&plinth_editor::Changes {
                    paths,
                    rescan: false,
                }),
            );
        } else {
            let scan = Snapshot::scan(&ticket.store, Some(&paths));
            match scan {
                Ok(snapshot) => self.install_review(snapshot),
                Err(err) => self.notify(
                    NoticeKind::Warning,
                    t!("workspace-review-error", error = err.to_string()),
                ),
            }
        }
        self.request_redraw();
    }

    fn finish_revert(&mut self, root: &Path, c: &ExternalChange, single: bool) {
        let path = root.join(&c.path);
        let index = self
            .editor
            .documents
            .iter()
            .position(|d| d.path.as_ref() == Some(&path));
        match &c.kind {
            ChangeKind::Added => {
                if let Some(i) = index {
                    let active = self.editor.active == Some(i);
                    self.close_documents(&[self.editor.documents[i].id]);
                    self.ensure_default_home_tab();
                    if active {
                        self.history.changes.dismissed = self.editor.active().map(|d| d.id);
                    }
                }
            }
            ChangeKind::Renamed { from } => {
                let old = root.join(from);
                self.editor.moved(&path, &old);
                if let Some(ws) = self.editor.workspace.as_mut() {
                    ws.relocated(&path, &old);
                }
            }
            ChangeKind::Deleted => {
                if let Some(i) = index {
                    let _ = self.editor.documents[i].take_disk_version();
                }
                if single {
                    self.open_path(&path);
                }
            }
            ChangeKind::Modified => {
                if let Some(i) = index {
                    let doc = &mut self.editor.documents[i];
                    doc.history.seal();
                    match doc.take_disk_version() {
                        Ok(true) => {}
                        Ok(false) => {
                            self.history.changes.undo.insert(path.clone(), c.clone());
                            self.attach_review_undo(i);
                        }
                        Err(_) => self.notify(NoticeKind::Warning, t!("workspace-review-reload")),
                    }
                    if single {
                        self.activate_tab(i);
                    }
                } else {
                    // Batch restores must not open hundreds of tabs. Attach the
                    // undo record on first load only if disk still matches.
                    self.history.changes.undo.insert(path.clone(), c.clone());
                    if single {
                        self.open_path(&path);
                    }
                }
            }
        }
    }

    pub(in crate::app) fn attach_review_undo(&mut self, index: usize) {
        use plinth_core::{Change, EditKind, Selection, Transaction};
        if self.history.changes.undo.is_empty() {
            return;
        }
        let Some(path) = self.editor.documents[index].path.clone() else {
            return;
        };
        let Some(c) = self.history.changes.undo.remove(&path) else {
            return;
        };
        let Some(store) = &self.history.changes.snapshot.store else {
            return;
        };
        let (Some(before), Some(after)) = (c.before, c.after) else {
            return;
        };
        let (Ok(restored), Ok(external)) = (store.text(&before), store.text(&after)) else {
            return;
        };
        let doc = &mut self.editor.documents[index];
        let inserted = restored.strip_prefix('\u{feff}').unwrap_or(&restored);
        if !doc.text_editable() || doc.is_dirty() || doc.loaded_text() != Some(inserted) {
            return;
        }
        let change = Change {
            start: 0,
            removed: external
                .strip_prefix('\u{feff}')
                .unwrap_or(&external)
                .to_owned(),
            inserted: inserted.to_owned(),
        };
        doc.history.seal();
        doc.history.push(Transaction::new(
            vec![change],
            Selection::point(0),
            doc.selection,
            EditKind::Other,
        ));
        doc.history.mark_saved();
    }
}
