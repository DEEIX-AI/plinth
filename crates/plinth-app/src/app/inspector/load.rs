use super::*;
use crate::app::workspace::local_history::{existing_history_store, snapshot_files};
use plinth_editor::git::{find_root, revisions::timeline_for};

pub(super) struct Job {
    cancel: Cancel,
    result: mpsc::Receiver<Result<Response, String>>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

pub(super) enum Response {
    File(
        Option<ReviewStore>,
        Vec<RevisionEntry>,
        bool,
        bool,
        Option<String>,
    ),
    Archives(Option<ReviewStore>, Vec<ArchiveSummary>, bool),
    Files(ReviewStore, Vec<(String, String)>),
    Read(preview::Read),
}

pub(super) fn git() -> Option<Git> {
    Git::find(&plinth_editor::shell::Shell::with_vars(
        std::env::vars_os().collect(),
    ))
    .ok()
}

impl App {
    pub(super) fn inspector_binding(&self) -> Binding {
        let p = &self.history.inspector.panel;
        let current = self.editor.active().and_then(|doc| {
            if Some(doc.id) == p.preview {
                let (id, path) = p.preview_source.as_ref()?;
                return self
                    .editor
                    .document(*id)
                    .filter(|d| d.path.as_ref() == Some(path));
            }
            Some(doc)
        });
        let doc = current.and_then(|d| {
            d.path
                .as_ref()
                .filter(|f| !plinth_backend::is_remote(f))
                .map(|f| (d.id, f.clone()))
        });
        let root = self
            .editor
            .root()
            .filter(|p| !plinth_backend::is_remote(p))
            .map(Path::to_owned);
        Binding { doc, root }
    }

    pub(in crate::app) fn sync_history_panel(&mut self) {
        if !self.history.inspector.panel.open {
            return;
        }
        let binding = self.inspector_binding();
        let p = &mut self.history.inspector.panel;
        if p.binding.as_ref() != Some(&binding) {
            if let Some((id, path)) = &binding.doc
                && self
                    .history
                    .inspector
                    .temporary
                    .get(id)
                    .is_some_and(|(old, _)| old != path)
            {
                self.history.inspector.temporary.remove(id);
            }
            p.scope = if binding.doc.is_some() {
                Scope::File
            } else {
                Scope::Workspace
            };
            p.binding = Some(binding);
            p.refresh = false;
            p.filter = Filter::All;
            p.query.clear();
            p.limit = 40;
            self.refresh_inspector_links();
            self.load_history();
            return;
        }
        // A click on the original editor tab has the same effect as Current.
        // The binding itself stays unchanged when leaving its preview.
        if p.job.is_none()
            && p.selected.is_some()
            && p.preview != self.editor.active().map(|d| d.id)
        {
            p.selected = None;
            p.anchor = None;
            p.preview_target = None;
        }
        if p.refresh
            && p.job.is_none()
            && p.selected.is_none()
            && p.anchor.is_none()
            && !matches!(p.scope, Scope::Links(_))
        {
            self.load_history();
        }
    }

    pub(super) fn history_job(
        &mut self,
        work: impl FnOnce(&Cancel) -> Result<Response, String> + Send + 'static,
    ) {
        let cancel = Cancel::default();
        let (tx, result) = mpsc::channel();
        self.history.inspector.panel.job = Some(Job {
            cancel: cancel.clone(),
            result,
        });
        self.spawn_blocking_then(crate::app::BackgroundJob::InspectorReady, move || {
            let _ = tx.send(work(&cancel));
        });
    }

    pub(super) fn load_history(&mut self) {
        let p = &mut self.history.inspector.panel;
        p.job = None;
        // A save changes local checkpoints, not the repository log. Reuse
        // immutable commit entries only for a refresh of this same document.
        let previous_head = p
            .git_head
            .take()
            .filter(|_| p.refresh && p.git && p.error.is_none());
        let cached = if previous_head.is_some() {
            p.entries
                .drain(..)
                .filter(|e| matches!(e.source, Source::Git(..)))
                .collect()
        } else {
            Vec::new()
        };
        p.refresh = false;
        p.rows.clear();
        p.entries.clear();
        p.archives.clear();
        p.can_cleanup = false;
        p.files.clear();
        p.links.clear();
        p.scroll = 0.;
        p.error = None;
        p.selected = None;
        p.anchor = None;
        p.preview_target = None;
        p.expanded.clear();
        p.git = false;
        p.more = false;
        p.store = None;
        let scope = p.scope;
        let file = p.file().map(Path::to_owned);
        let root = p.root().map(Path::to_owned);
        let query = p.query.clone();
        let limit = p.limit;
        let data = self.history.local_history_root.clone();
        let local = self.local_history_root();
        let owner = file.as_deref().and_then(|f| self.workspace_folder_of(f));
        self.history_job(move |cancel| {
            let err = |e: std::io::Error| e.to_string();
            match scope {
                Scope::File => {
                    let path = file.ok_or(t!("history-no-file"))?;
                    let workspace = owner
                        .as_deref()
                        .or_else(|| path.parent())
                        .ok_or(t!("history-no-file"))?;
                    let store = existing_history_store(data.as_deref(), workspace, owner.is_none())
                        .map_err(err)?;
                    let timeline = |git, count| {
                        timeline_for(workspace, store.as_ref(), &path, git, count, cancel)
                    };
                    let repository = path.parent().and_then(find_root).is_some();
                    let head = path
                        .parent()
                        .and_then(plinth_editor::git::revisions::comparison_head);
                    let reuse = head.is_some() && head == previous_head && repository;
                    let git = (repository && !reuse).then(git).flatten();
                    let mut warning = repository && !reuse && git.is_none();
                    let mut items = match timeline(git.as_ref(), limit) {
                        Ok(items) => items,
                        Err(_) if git.is_some() && !cancel.is_cancelled() => {
                            warning = true;
                            timeline(None, 0)?
                        }
                        Err(e) => return Err(e),
                    };
                    if reuse {
                        items.extend(cached);
                    }
                    if let Some(local) = local {
                        // Older releases imported some saves and left the originals in place.
                        let imported: BTreeSet<_> = items
                            .iter()
                            .filter(|e| {
                                matches!(e.source, Source::Local(RevisionKind::Imported, _))
                            })
                            .map(|e| e.timestamp_ms)
                            .collect();
                        items.extend(
                            snapshot_files(&local, &path)
                                .into_iter()
                                .take_while(|_| !cancel.is_cancelled())
                                .filter(|(ts, _)| !imported.contains(ts))
                                .filter_map(|(ts, path)| RevisionEntry::snapshot(ts, path)),
                        );
                    }
                    items.sort_by_key(|e| std::cmp::Reverse(e.timestamp_ms));
                    Ok(Response::File(store, items, repository, warning, head))
                }
                Scope::Workspace | Scope::Files(_) => {
                    let root = root.ok_or(t!("history-no-file"))?;
                    let store =
                        existing_history_store(data.as_deref(), &root, false).map_err(err)?;
                    if let Scope::Files(ts) = scope {
                        let store = store.ok_or(t!("history-unavailable"))?;
                        let files = store.archive_files(ts).map_err(err)?;
                        Ok(Response::Files(store, files))
                    } else {
                        let archives = store
                            .as_ref()
                            .map(|s| s.archives(&query))
                            .transpose()
                            .map_err(err)?
                            .unwrap_or_default();
                        let can_cleanup = store.as_ref().is_some_and(ReviewStore::can_cleanup);
                        Ok(Response::Archives(store, archives, can_cleanup))
                    }
                }
                Scope::Links(_) => unreachable!(),
            }
        });
    }

    pub(in crate::app) fn poll_inspector(&mut self) {
        self.poll_archive(false);
        let p = &mut self.history.inspector.panel;
        let Some(job) = p.job.as_ref() else { return };
        let result = match job.result.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => Err(t!("history-unavailable").to_owned()),
        };
        p.job = None;
        if self.history.inspector.panel.binding.as_ref() != Some(&self.inspector_binding()) {
            self.sync_history_panel();
            return;
        }
        let p = &mut self.history.inspector.panel;
        match result {
            Ok(Response::File(store, items, repository, warning, head)) => {
                p.git_head = head;
                p.store = store;
                p.entries = items;
                if let Some((id, path)) = p.binding.as_ref().and_then(|b| b.doc.as_ref())
                    && let Some((original, entry)) = self.history.inspector.temporary.get(id)
                    && path == original
                {
                    p.entries.insert(0, entry.clone());
                }
                p.git = repository;
                p.more = repository
                    && p.entries
                        .iter()
                        .filter(|e| matches!(e.source, Source::Git(..)))
                        .count()
                        >= p.limit;
                if warning {
                    p.error = Some(t!("history-git-unavailable").to_owned());
                }
                p.rebuild();
            }
            Ok(Response::Archives(store, items, can_cleanup)) => {
                p.can_cleanup = can_cleanup;
                p.store = store;
                p.archives = items;
                p.rebuild();
            }
            Ok(Response::Files(store, items)) => {
                p.store = Some(store);
                p.files = items;
                p.rebuild();
            }
            Ok(Response::Read(r)) => self.finish_history_read(r),
            Err(e) => {
                p.selected = None;
                p.error = Some(e.clone());
                self.notify(NoticeKind::Warning, t!("workspace-review-error", error = e));
            }
        }
        self.request_redraw();
    }
}
