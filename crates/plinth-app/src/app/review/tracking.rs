//! Consent belongs to one device, directory identity and tracking period.
//! Never discover a store from the document being edited on the save path.
use super::*;
use crate::app::workspace::local_history::format_size;
use plinth_config::review::{CleanupPlan, Estimate, TrackingRequest};

enum Outcome {
    Estimate(TrackingRequest, Estimate),
    Set(Option<ReviewStore>),
    Cleanup(Option<CleanupPlan>),
    Cleaned,
}
use std::sync::mpsc;

#[derive(Default)]
pub(super) struct Tracking {
    root: Option<PathBuf>,
    store: Option<ReviewStore>,
    pending: Option<mpsc::Receiver<io::Result<Outcome>>>,
}

impl App {
    pub(in crate::app) fn review_tracking_store(&self, path: &Path) -> Option<&ReviewStore> {
        let store = self.history.changes.tracking.store.as_ref()?;
        (self.editor.root() == Some(store.workspace()) && path.starts_with(store.workspace()))
            .then_some(store)
    }

    pub(crate) fn review_tracking_pending(&self) -> bool {
        self.history.changes.tracking.pending.is_some()
    }

    pub(crate) fn review_enabled_for(&self, path: &Path) -> bool {
        self.review_tracking_store(path).is_some()
    }

    pub(in crate::app) fn reset_review_for_root(&mut self, root: Option<&Path>) {
        if self.history.changes.tracking.root.as_deref() == root {
            return;
        }
        self.finish_history_session();
        self.history.review = Default::default();
        self.history.changes = Default::default();
        let Some(root) = root else { return };
        let result = match &self.history.local_history_root {
            Some(dir) => ReviewStore::open_tracked_at(dir, root),
            None => ReviewStore::open_tracked(root),
        };
        let tracking = &mut self.history.changes.tracking;
        tracking.root = Some(root.to_owned());
        match result {
            Ok(store) => tracking.store = store,
            Err(err) => self.notify(
                NoticeKind::Warning,
                t!("workspace-review-error", error = err.to_string()),
            ),
        }
    }

    pub(in crate::app) fn request_review_tracking(&mut self, root: &Path) {
        if self.editor.root() != Some(root) || self.history.changes.tracking.pending.is_some() {
            return;
        }
        let Ok(request) = TrackingRequest::new(root) else {
            self.notify(NoticeKind::Warning, t!("history-unavailable"));
            return;
        };
        if self.review_enabled_for(root) {
            self.confirm_tracking(request, None);
        } else {
            self.tracking_job(move || {
                let estimate = request.estimate()?;
                Ok(Outcome::Estimate(request.with_estimate(estimate), estimate))
            });
        }
    }

    fn tracking_job(&mut self, work: impl FnOnce() -> io::Result<Outcome> + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.history.changes.tracking.pending = Some(rx);
        self.request_redraw();
        self.spawn_blocking_then(crate::app::BackgroundJob::ReviewReady, move || {
            let _ = tx.send(work());
        });
    }

    pub(in crate::app) fn request_review_cleanup(&mut self, store: ReviewStore) {
        if self.editor.root() == Some(store.workspace())
            && !self.review_enabled_for(store.workspace())
            && !self.review_tracking_pending()
        {
            self.tracking_job(move || store.cleanup_plan().map(Outcome::Cleanup));
        }
    }

    pub(in crate::app) fn clean_review_data(&mut self, plan: CleanupPlan) {
        if self.editor.root() == Some(plan.workspace())
            && !self.review_enabled_for(plan.workspace())
            && !self.review_tracking_pending()
        {
            self.tracking_job(move || plan.apply().map(|()| Outcome::Cleaned));
        }
    }

    fn confirm_tracking(&mut self, request: TrackingRequest, estimate: Option<Estimate>) {
        let path = request.workspace().display().to_string();
        let enable = estimate.is_some();
        let (title, detail, label) = if let Some(estimate) = estimate {
            (
                t!("history-track-title"),
                t!(
                    "history-track-detail",
                    path = path,
                    count = estimate.files.to_string(),
                    size = format_size(estimate.bytes)
                ),
                t!("history-track-confirm"),
            )
        } else {
            (
                t!("history-stop-title"),
                t!("history-stop-detail", path = path),
                t!("history-stop-confirm"),
            )
        };
        self.show_action_confirm(title, &detail, label, move |ok| {
            ok.then(|| {
                crate::app::WorkspaceEvent::ReviewTracking(Box::new(request.clone()), enable).into()
            })
        });
    }

    pub(in crate::app) fn set_review_tracking(&mut self, request: &TrackingRequest, enable: bool) {
        let root = request.workspace();
        let current = self.review_tracking_store(root).cloned();
        if self.editor.root() != Some(root)
            || current.is_some() == enable
            || self.history.changes.tracking.pending.is_some()
        {
            return;
        }
        let data = self.history.local_history_root.clone();
        let request = request.clone();
        self.tracking_job(move || {
            match current {
                Some(store) => store.stop_tracking().map(|()| None),
                None => {
                    let head = plinth_editor::git::revisions::head_fingerprint(request.workspace());
                    request.confirm(data.as_deref(), head).map(Some)
                }
            }
            .map(Outcome::Set)
        });
    }

    pub(super) fn poll_tracking(&mut self) {
        let tracking = &mut self.history.changes.tracking;
        let Some(rx) = &tracking.pending else { return };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err(io::ErrorKind::Interrupted.into()),
        };
        tracking.pending = None;
        let root = tracking.root.clone();
        if root.as_deref() != self.editor.root() {
            return;
        }
        self.request_redraw();
        let result = result.and_then(|outcome| {
            if let Outcome::Set(Some(active)) = &outcome
                && !active.is_authorized()?
            {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            Ok(outcome)
        });
        match result {
            Ok(Outcome::Estimate(request, estimate)) => {
                self.confirm_tracking(request, Some(estimate))
            }
            Ok(Outcome::Cleanup(Some(plan))) => {
                self.show_confirm(
                    t!("history-cleanup-title"),
                    &t!(
                        "history-cleanup-detail",
                        path = plan.workspace().display().to_string(),
                        size = format_size(plan.bytes())
                    ),
                    t!("history-cleanup-confirm"),
                    move |ok| {
                        ok.then(|| {
                            crate::app::WorkspaceEvent::ReviewCleanup(Box::new(plan.clone())).into()
                        })
                    },
                );
            }
            Ok(Outcome::Cleaned | Outcome::Cleanup(None)) => {
                self.history.inspector.panel.refresh = true;
                self.sync_history_panel();
                self.flash(t!("history-cleaned"));
            }
            Ok(Outcome::Set(store)) => {
                self.close_review_preview();
                self.history.review = Default::default();
                self.history.changes = Default::default();
                self.history.changes.tracking = Tracking {
                    root,
                    store,
                    pending: None,
                };
                self.history.inspector.panel.refresh = true;
                self.disk.watcher = None;
                self.watch_folder();
                self.sync_history_panel();
                self.relayout();
                self.request_redraw();
            }
            Err(err) => self.report_tracking_error(&err),
        }
    }

    pub(super) fn report_tracking_error(&mut self, err: &io::Error) {
        let message = match err.kind() {
            io::ErrorKind::FileTooLarge => t!("history-track-limit").to_owned(),
            io::ErrorKind::StorageFull => t!("history-storage-full").to_owned(),
            _ => t!("workspace-review-error", error = err.to_string()),
        };
        self.notify(NoticeKind::Warning, message);
    }

    #[cfg(test)]
    pub(in crate::app) fn enable_review_for_test(&mut self, root: &Path) {
        // Legacy fixtures build the initial report after populating files.
        let store = match &self.history.local_history_root {
            Some(dir) => ReviewStore::open_at(dir, root),
            None => ReviewStore::open(root),
        }
        .unwrap();
        self.history.changes.tracking = Tracking {
            root: Some(root.to_owned()),
            store: Some(store),
            pending: None,
        };
    }
}
