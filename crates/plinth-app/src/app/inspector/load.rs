use super::*;
use plinth_editor::git::{find_root, revisions::timeline};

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
    File(ReviewStore, Vec<RevisionEntry>, bool, bool, Option<String>),
    Archives(ReviewStore, Vec<ArchiveSummary>),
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
            p.scope = if binding.doc.is_some() {
                Scope::File
            } else {
                Scope::Workspace
            };
            p.binding = Some(binding);
            p.refresh = false;
            p.filter = Filter::All;
            p.words = None;
            p.query.clear();
            p.limit = 40;
            self.ensure_note_links();
            self.refresh_inspector_links();
            self.track_words();
            self.load_history();
        } else if p.refresh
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
        p.hits.clear();
        p.rows.clear();
        p.entries.clear();
        p.archives.clear();
        p.files.clear();
        p.links.clear();
        p.scroll = 0.;
        p.error = None;
        p.selected = None;
        p.anchor = None;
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
        let target = file.as_deref().and_then(|f| self.history_target(f));
        self.history_job(move |cancel| {
            let err = |e: std::io::Error| e.to_string();
            match scope {
                Scope::File => {
                    let path = file.ok_or(t!("history-no-file"))?;
                    let store = target.ok_or(t!("history-no-file"))?.open().map_err(err)?;
                    if let Some(legacy) = plinth_config::files::local_history_dir() {
                        store.import_legacy(&legacy, &path).map_err(err)?;
                    }
                    let repository = path.parent().and_then(find_root).is_some();
                    let head = path
                        .parent()
                        .and_then(plinth_editor::git::revisions::comparison_head);
                    if head.is_some() && head == previous_head && repository {
                        let mut items = timeline(&store, &path, None, 0, cancel)?;
                        items.extend(cached);
                        items.sort_by_key(|e| std::cmp::Reverse(e.timestamp_ms));
                        return Ok(Response::File(store, items, true, false, head));
                    }
                    let git = repository.then(git).flatten();
                    let mut warning = repository && git.is_none();
                    let items = match timeline(&store, &path, git.as_ref(), limit, cancel) {
                        Ok(items) => items,
                        Err(_) if git.is_some() && !cancel.is_cancelled() => {
                            warning = true;
                            timeline(&store, &path, None, 0, cancel)?
                        }
                        Err(e) => return Err(e),
                    };
                    Ok(Response::File(store, items, repository, warning, head))
                }
                Scope::Workspace | Scope::Files(_) => {
                    let root = root.ok_or(t!("history-no-file"))?;
                    let store = match data {
                        Some(data) => ReviewStore::open_at(&data, &root),
                        None => ReviewStore::open(&root),
                    }
                    .map_err(err)?;
                    if let Scope::Files(ts) = scope {
                        let files = store.archive_files(ts).map_err(err)?;
                        Ok(Response::Files(store, files))
                    } else {
                        let archives = store.archives(&query).map_err(err)?;
                        Ok(Response::Archives(store, archives))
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
                p.store = Some(store);
                p.entries = items;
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
            Ok(Response::Archives(store, items)) => {
                p.store = Some(store);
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
