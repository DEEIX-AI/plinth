//! Desktop-only, explicit uploads. No worker, directory or network probe at startup.
//! Each dispatch crosses the UI thread so the next file needs live authorization.
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

use plinth_i18n::t;

use super::{AlertButton, App, BackgroundJob, NoticeAction, NoticeKind, WorkspaceEvent};
use plan::{Plan, Scope};
use service::{Failure, Outcome};

use super::image_hosts::{Field, Provider};
use profiles::{Book, Profile};
mod plan;
mod profiles;
mod service;
mod settings;
#[cfg(test)]
mod tests;
mod vault;

/// Large payloads and potentially sensitive paths and URLs stay out of event diagnostics.
#[derive(Clone, PartialEq)]
pub struct Action(Command);

impl std::fmt::Debug for Action {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ImageUpload")
    }
}

#[derive(Clone, PartialEq)]
enum Command {
    Start(Arc<Plan>),
    Review(Arc<Plan>, usize),
    Test(u16, Arc<Profile>),
    Edit(Arc<Book>, Field),
    Copy(String),
}

#[derive(Default)]
pub(crate) struct State {
    pub(super) pending: Option<Pending>,
    book: std::cell::OnceCell<Book>,
    last: Option<Arc<Report>>,
    automatic: Option<SingleInsert>,
    failed_insert: Option<SingleInsert>,
}

const PROGRESS_DELAY: std::time::Duration = std::time::Duration::from_millis(500);

struct SingleInsert {
    doc: plinth_editor::DocumentId,
    revision: u64,
    range: Range<usize>,
    local: std::path::PathBuf,
    due: Option<web_time::Instant>,
}

pub(super) struct Pending {
    rx: mpsc::Receiver<Step>,
    cancelled: Arc<AtomicBool>,
    port: Option<u16>,
    excludes: Vec<String>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

enum Step {
    Scanned(Option<Plan>),
    Inserted(Option<Plan>),
    Review(Plan, usize),
    Sent(Batch),
    Tested(u16, Outcome),
}

impl Step {
    fn plan_mut(&mut self) -> Option<&mut Plan> {
        match self {
            Self::Scanned(plan) | Self::Inserted(plan) => plan.as_mut(),
            Self::Review(plan, _) => Some(plan),
            Self::Sent(batch) => Some(&mut batch.plan),
            Self::Tested(..) => None,
        }
    }
}

struct Batch {
    plan: Plan,
    results: Vec<Outcome>,
    references: usize,
}

#[derive(PartialEq)]
struct Report {
    summary: String,
    details: String,
    links: Vec<String>,
    retry: Option<Arc<Plan>>,
}

impl std::fmt::Debug for Report {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ImageUploadReport")
    }
}

use super::editor::paste::InsertedImages;

impl plan::Skipped {
    fn reason(&self) -> Option<&'static str> {
        match (
            self.outside,
            self.ignored,
            self.unavailable,
            self.unsupported,
            self.oversized,
        ) {
            (1.., 0, 0, 0, 0) => Some(t!("host-insert-outside")),
            (0, 1.., 0, 0, 0) => Some(t!("host-insert-ignored")),
            (0, 0, 1.., 0, 0) => Some(t!("host-insert-unavailable")),
            (0, 0, 0, 1.., 0) => Some(t!("host-insert-format")),
            (0, 0, 0, 0, 1..) => Some(t!("host-insert-size")),
            _ => None,
        }
    }

    fn summary(&self) -> String {
        if *self == Self::default() {
            return String::new();
        }
        t!(
            "upload-image-skipped",
            outside = self.outside,
            ignored = self.ignored,
            unavailable = self.unavailable,
            unsupported = self.unsupported,
            oversized = self.oversized
        )
    }
}

struct InsertedScan {
    profile: Profile,
    targets: Vec<std::path::PathBuf>,
    created_copies: std::collections::HashMap<std::path::PathBuf, plinth_backend::fs::Metadata>,
    origin_version: u64,
    keep_local: bool,
}

impl App {
    fn upload_port(&self) -> Option<u16> {
        (self.config.markdown_image_upload == Some(true))
            .then_some(self.config.markdown_image_upload_port.unwrap_or(36677))
            .filter(|port| *port != 0)
    }

    /// Only inspect the clicked token. Never take a downloaded preview cache as the source.
    pub(super) fn local_upload_target(&self) -> Option<Range<usize>> {
        let (start, end, _) = self.image_source(self.preview.markdown.menu_image?)?;
        let doc = self.editor.active()?;
        let path = doc.path.as_deref()?;
        if plinth_backend::is_remote(path) || end.checked_sub(start)? > 64 * 1024 {
            return None;
        }
        let rope = doc.text().rope()?;
        let block = rope.get_byte_slice(start..end)?.to_string();
        let span = plinth_preview::markdown::resize::image_span(&block)?;
        plan::local_image(&block[span.clone()], path).then_some(start..start + span.end)
    }

    pub(super) fn upload_clicked_image(&mut self) {
        if let Some(range) = self.local_upload_target() {
            self.scan_images(Some(range));
        } else {
            self.notify(NoticeKind::Warning, t!("upload-image-stale"));
        }
    }

    pub(super) fn upload_document_images(&mut self) {
        self.scan_images(None);
    }

    fn scan_images(&mut self, only: Option<Range<usize>>) {
        self.scan_image_sources(only, None);
    }

    // Only files explicitly inserted by the image clipboard / file-drop paths
    // qualify. Never infer consent from pasted Markdown, HTML or another note.
    pub(super) fn inserted_images(&mut self, inserted: InsertedImages<'_>) {
        if self.upload_port().is_none() || inserted.targets.is_empty() {
            return;
        }
        let Ok(book) = Book::load() else { return };
        if !book.current().auto {
            return;
        }
        if self.tasks.uploads.pending.is_some() {
            self.notify(NoticeKind::Info, t!("host-insert-busy"));
            return;
        }
        if inserted.targets.len() > plan::COUNT_LIMIT {
            self.notify(NoticeKind::Warning, t!("upload-image-limit"));
            return;
        }
        let keep_local = self.keep_uploaded_image_local();
        self.scan_image_sources(
            Some(inserted.range),
            Some(InsertedScan {
                profile: book.current().clone(),
                targets: inserted.targets.to_vec(),
                created_copies: inserted
                    .created_copies
                    .iter()
                    .filter_map(|path| {
                        let stamp = plinth_backend::fs::symlink_metadata(path).ok()?;
                        stamp
                            .is_file()
                            .then_some((plinth_preview::links::normalize_path(path)?, stamp))
                    })
                    .collect(),
                origin_version: inserted.origin_version,
                keep_local,
            }),
        );
    }

    fn scan_image_sources(&mut self, only: Option<Range<usize>>, inserted: Option<InsertedScan>) {
        if self.tasks.uploads.pending.is_some() {
            self.cancel_upload_notice();
            return;
        }
        let Some(port) = self.upload_port() else {
            self.open_settings_target(crate::plinth::SettingsTarget::Item(
                crate::layout::Setting::Desktop(crate::layout::DesktopSetting::ImageUpload),
            ));
            return;
        };
        let Some(mut scope) = Scope::capture(self) else {
            self.notify(NoticeKind::Warning, t!("upload-image-document"));
            return;
        };
        if let Some(ref ins) = inserted {
            scope.origin_version = Some(ins.origin_version);
            scope.keep_local = ins.keep_local;
        }
        let Some(rope) = self
            .editor
            .active()
            .and_then(|doc| doc.text().rope())
            .cloned()
        else {
            return;
        };
        if let (Some(ins), Some(range), Some(doc)) = (&inserted, &only, self.editor.active())
            && let [local] = ins.targets.as_slice()
        {
            self.tasks.uploads.automatic = Some(SingleInsert {
                doc: doc.id,
                revision: doc.revision,
                range: range.clone(),
                local: local.clone(),
                due: Some(web_time::Instant::now() + PROGRESS_DELAY),
            });
        }
        self.upload_worker(t!("upload-image-scan").to_owned(), move |_| {
            let mut plan = Plan::scan(scope, port, &rope.to_string(), only, inserted.as_ref());
            if let Some(ins) = inserted {
                if let Some(plan) = &mut plan {
                    plan.retain_inserted(&ins.profile, &ins.targets, &ins.created_copies);
                }
                Step::Inserted(plan)
            } else {
                Step::Scanned(plan)
            }
        });
    }

    pub(super) fn test_image_upload(&mut self) {
        if let Some(port) = self.upload_port() {
            let Ok(book) = Book::load() else {
                self.notify(NoticeKind::Error, Failure::Config.message());
                return;
            };
            self.upload_dialog(
                t!("upload-image-test-title"),
                &t!(
                    "upload-image-test-confirm",
                    destination = book.current().destination(port)
                ),
                Command::Test(port, Arc::new(book.current().clone())),
                None,
            );
        }
    }

    fn upload_dialog(&mut self, title: &str, detail: &str, run: Command, review: Option<Command>) {
        let mut buttons = vec![
            AlertButton::new(t!("upload-image-send")),
            AlertButton::cancel(t!("common-cancel")),
        ];
        if review.is_some() {
            buttons.push(AlertButton::new(t!("upload-image-select")));
        }
        self.show_alert(title, detail, buttons, None, move |button, _| {
            let action = match button {
                0 => run.clone(),
                2 => review.clone()?,
                _ => return None,
            };
            Some(WorkspaceEvent::ImageUpload(Action(action)).into())
        });
    }

    fn confirm_images(&mut self, mut plan: Plan) {
        plan.files.retain(plan::Image::referenced);
        let skipped = plan.skipped.summary();
        if plan.files.is_empty() {
            let message = plan
                .skipped
                .reason()
                .map(str::to_owned)
                .unwrap_or_else(|| t!("upload-image-none", skipped = skipped));
            self.notify(NoticeKind::Info, message);
            return;
        }
        let names = plan
            .files
            .iter()
            .take(5)
            .map(plan::Image::name)
            .collect::<Vec<_>>()
            .join(", ");
        let names = if plan.files.len() > 5 {
            format!("{names}…")
        } else {
            names
        };
        let title = t!(
            "upload-image-confirm",
            files = plan.files.len(),
            size = plan.size(),
            refs = plan.references()
        );
        let detail = t!(
            "upload-image-policy",
            names = names,
            destination = plan.scope.profile.destination(plan.port),
            skipped = skipped
        );
        let plan = Arc::new(plan);
        self.upload_dialog(
            &title,
            &detail,
            Command::Start(plan.clone()),
            (plan.files.len() > 1).then_some(Command::Review(plan, 0)),
        );
    }

    fn choose_upload_item(&mut self, plan: Plan, index: usize) {
        if plan.files.iter().any(|f| !f.referenced()) {
            self.notify(NoticeKind::Warning, t!("upload-image-stale"));
            return;
        }
        if index >= plan.files.len() {
            self.confirm_images(plan);
            return;
        }
        let file = &plan.files[index];
        let title = t!("upload-image-include", name = file.name());
        let path = file.path.to_string_lossy().into_owned();
        let buttons = vec![
            AlertButton::new(t!("upload-image-keep")),
            AlertButton::cancel(t!("upload-image-cancel-all")),
            AlertButton::new(t!("upload-image-skip")),
        ];
        self.show_alert(&title, &path, buttons, None, move |button, _| {
            let mut next = plan.clone();
            let at = match button {
                0 => index + 1,
                2 => {
                    next.files.remove(index);
                    index
                }
                _ => return None,
            };
            Some(WorkspaceEvent::ImageUpload(Action(Command::Review(Arc::new(next), at))).into())
        });
    }

    pub(super) fn handle_image_upload(&mut self, action: Action) {
        if let Command::Copy(text) = action.0 {
            if !self.set_clipboard(text, false) {
                self.notify(NoticeKind::Error, t!("upload-image-copy-failed"));
            }
            return;
        }
        if self.tasks.uploads.pending.is_some() {
            self.cancel_upload_notice();
            return;
        }
        match action.0 {
            Command::Copy(_) => unreachable!(),
            Command::Edit(book, field) => {
                if let Err(error) = self.apply_host_action(&book, field) {
                    self.notify(NoticeKind::Error, error.message());
                } else {
                    self.notify(NoticeKind::Done, t!("host-updated"));
                }
            }
            Command::Test(port, profile) if self.upload_port() == Some(port) => {
                self.upload_worker(t!("upload-image-testing").to_owned(), move |cancelled| {
                    let result =
                        plinth_editor::paste::encode_png(16, 16, &[46, 124, 165, 255].repeat(256))
                            .ok_or(Failure::Source)
                            .and_then(|bytes| {
                                service::upload(&profile, port, &bytes, "png", cancelled)
                            });
                    Step::Tested(port, result)
                });
            }
            Command::Test(..) => self.notify(NoticeKind::Warning, t!("upload-image-stale")),
            Command::Start(plan) => {
                let references = plan.references();
                self.advance_upload(
                    Batch {
                        plan: Arc::unwrap_or_clone(plan),
                        references,
                        results: Vec::new(),
                    },
                    false,
                );
            }
            Command::Review(plan, index) => {
                self.continue_upload(Step::Review(Arc::unwrap_or_clone(plan), index), false)
            }
        }
    }

    fn upload_worker(
        &mut self,
        message: String,
        work: impl FnOnce(&AtomicBool) -> Step + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        self.tasks.uploads.pending = Some(Pending {
            rx,
            cancelled: cancelled.clone(),
            port: self.upload_port(),
            excludes: self.config.files_exclude.clone(),
        });
        if self.tasks.uploads.automatic.is_none() {
            self.notify_pinned(message, NoticeAction::CancelImageUpload);
        }
        self.spawn_blocking_then(BackgroundJob::ImageUpload, move || {
            let _ = tx.send(work(&cancelled));
        });
    }

    pub(super) fn retry_insert_upload(&mut self) {
        let Some(plan) = self
            .tasks
            .uploads
            .last
            .as_ref()
            .and_then(|r| r.retry.clone())
        else {
            return;
        };
        if self.tasks.uploads.pending.is_none() {
            self.tasks.uploads.automatic =
                self.tasks.uploads.failed_insert.take().map(|mut insert| {
                    insert.due = Some(web_time::Instant::now() + PROGRESS_DELAY);
                    insert
                });
        }
        self.handle_image_upload(Action(Command::Start(plan)));
        // A stale retry can stop before it dispatches a worker.
        if self.tasks.uploads.pending.is_none() {
            self.tasks.uploads.automatic = None;
        }
    }

    pub(super) fn upload_tick(&mut self, now: web_time::Instant) -> Option<web_time::Instant> {
        let insert = self.tasks.uploads.automatic.as_mut()?;
        let due = insert.due?;
        if now < due {
            return Some(due);
        }
        insert.due = None;
        self.notify_pinned(t!("upload-image-progress"), NoticeAction::CancelImageUpload);
        None
    }

    pub(crate) fn upload_notice_rect(&self) -> Option<plinth_render::Rect> {
        let insert = match self.notice.action.as_ref()? {
            NoticeAction::CancelImageUpload => self.tasks.uploads.automatic.as_ref()?,
            NoticeAction::ImageUploadDetails | NoticeAction::RetryImageUpload => {
                self.tasks.uploads.failed_insert.as_ref()?
            }
            _ => return None,
        };
        let doc = self.editor.active()?;
        if doc.id != insert.doc || doc.revision != insert.revision {
            return None;
        }
        self.hits.markdown_images.iter().find_map(|image| {
            let (offset, _, _) = self.image_source(*image)?;
            insert.range.contains(&offset).then_some(image.rect)
        })
    }

    fn cancel_upload_notice(&mut self) {
        if let Some(insert) = &mut self.tasks.uploads.automatic {
            insert.due = None;
        }
        self.notify_pinned(t!("upload-image-busy"), NoticeAction::CancelImageUpload);
    }

    /// Local edits and configuration changes from another window or disk
    /// invalidate the worker's token permanently, even across an off/on cycle.
    pub(super) fn check_image_upload_permission(&mut self) {
        if let Some(pending) = &self.tasks.uploads.pending
            && (pending.port != self.upload_port() || pending.excludes != self.config.files_exclude)
        {
            self.cancel_image_upload();
        }
    }

    pub(super) fn cancel_image_upload(&mut self) {
        if let Some(pending) = &mut self.tasks.uploads.pending {
            pending.cancelled.store(true, Ordering::Release);
            if let Some(insert) = &mut self.tasks.uploads.automatic {
                insert.due = None;
            }
            self.notify(NoticeKind::Warning, t!("upload-image-cancelled"));
        }
    }

    pub(super) fn poll_image_upload(&mut self) {
        let Some(pending) = self.tasks.uploads.pending.take() else {
            return;
        };
        let automatic = self.tasks.uploads.automatic.is_some();
        if !automatic && self.notice.action == Some(NoticeAction::CancelImageUpload) {
            self.dismiss_notice();
        }
        if let Ok(step) = pending.rx.try_recv() {
            self.continue_upload(step, pending.cancelled.load(Ordering::Acquire));
        } else {
            self.notify(NoticeKind::Error, Failure::Unknown.message());
        }
        if automatic && self.tasks.uploads.pending.is_none() {
            self.tasks.uploads.automatic = None;
            if self.notice.action == Some(NoticeAction::CancelImageUpload) {
                self.dismiss_notice();
            }
        }
    }

    fn continue_upload(&mut self, mut step: Step, cancelled: bool) {
        if cancelled {
            if let Step::Sent(batch) = step {
                self.finish_image_upload(batch, false);
            }
            return;
        }
        if let Some(plan) = step.plan_mut() {
            match plan.check(self) {
                Err(_) => {
                    if let Step::Sent(batch) = step {
                        self.finish_image_upload(batch, false);
                    } else {
                        self.notify(NoticeKind::Warning, t!("upload-image-stale"));
                    }
                    return;
                }
                Ok(Some(refresh)) => {
                    self.upload_worker(t!("upload-image-scan").to_owned(), move |cancelled| {
                        if !cancelled.load(Ordering::Acquire)
                            && let Some(plan) = step.plan_mut()
                        {
                            plan.refresh(refresh);
                        }
                        step
                    });
                    return;
                }
                Ok(None) => {}
            }
        }
        match step {
            Step::Sent(batch) => self.send_next_image(batch),
            Step::Review(plan, index) => self.choose_upload_item(plan, index),
            Step::Inserted(Some(plan)) if plan.references() > 0 => {
                self.send_next_image(Batch {
                    references: plan.references(),
                    plan,
                    results: vec![],
                });
            }
            Step::Inserted(Some(plan)) => self.notify(
                NoticeKind::Info,
                plan.skipped.reason().map(str::to_owned).unwrap_or_else(|| {
                    let summary = plan.skipped.summary();
                    if summary.is_empty() {
                        t!("host-insert-kept").to_owned()
                    } else {
                        summary
                    }
                }),
            ),
            Step::Scanned(Some(plan)) => self.confirm_images(plan),
            Step::Inserted(None) | Step::Scanned(None) => {
                self.notify(NoticeKind::Warning, t!("upload-image-limit"))
            }
            Step::Tested(port, result) if self.upload_port() == Some(port) => match result {
                Ok(url) => {
                    let domain = url
                        .trim_start_matches("https://")
                        .split(['/', '?', '#'])
                        .next()
                        .unwrap_or_default();
                    let summary = t!("upload-image-tested", host = domain);
                    self.show_upload_report(&Report {
                        summary,
                        details: t!("upload-image-not-verified").into(),
                        links: vec![url],
                        retry: None,
                    });
                }
                Err(e) => self.notify(NoticeKind::Error, e.message()),
            },
            Step::Tested(..) => self.notify(NoticeKind::Warning, t!("upload-image-stale")),
        }
    }

    fn advance_upload(&mut self, batch: Batch, cancelled: bool) {
        self.continue_upload(Step::Sent(batch), cancelled);
    }

    fn send_next_image(&mut self, mut batch: Batch) {
        let total = batch.plan.files.len();
        if batch.results.len() < total {
            let index = batch.results.len();
            let message = t!(
                "upload-image-sending",
                index = index + 1,
                total = total,
                name = batch.plan.files[index].name()
            );
            self.upload_worker(message, move |cancelled| {
                let file = &batch.plan.files[index];
                let result = file.read().and_then(|(bytes, ext)| {
                    service::upload(
                        &batch.plan.scope.profile,
                        batch.plan.port,
                        &bytes,
                        ext,
                        cancelled,
                    )
                });
                if matches!(
                    result,
                    Err(Failure::Unavailable
                        | Failure::Credential
                        | Failure::Config
                        | Failure::Transport
                        | Failure::Changed)
                ) {
                    // The same local endpoint handles the whole queue.
                    batch.results.resize(total, result);
                } else {
                    batch.results.push(result);
                }
                if batch.results.len() == total {
                    plan::mark_referenced_in_closed_notes(&mut batch.plan, &batch.results);
                }
                Step::Sent(batch)
            });
            return;
        }
        self.finish_image_upload(batch, true);
    }

    fn finish_image_upload(&mut self, batch: Batch, valid: bool) {
        let Batch {
            mut plan,
            results,
            references,
        } = batch;
        let mut changes = vec![];
        let mut links = vec![];
        let mut details = vec![];
        let mut retry = vec![];
        let mut sent = 0;
        let mut cleanup_candidates = vec![];
        let mut single_error = None;
        let total = plan.files.len();
        for (file, result) in std::mem::take(&mut plan.files).into_iter().zip(results) {
            match result {
                Ok(url) => {
                    sent += 1;
                    let applied = if valid && let Some(doc) = self.editor.active() {
                        file.replacements(doc, &url, &mut changes)
                    } else {
                        0
                    };
                    if applied == 0 {
                        details.push(format!("{} — {}", file.name(), t!("upload-image-stale")));
                    } else if valid
                        && file.ephemeral
                        && applied == file.occurrence_count()
                        && !file.referenced_elsewhere
                    {
                        cleanup_candidates.push(file);
                    } else if valid && file.ephemeral && file.referenced_elsewhere {
                        details.push(format!(
                            "{} — {}",
                            file.name(),
                            t!("upload-image-cleanup-kept")
                        ));
                    }
                    links.push(url);
                }
                Err(error) => {
                    if valid && self.tasks.uploads.automatic.is_some() {
                        single_error = Some(error);
                    }
                    details.push(format!("{} — {}", file.name(), error.message()));
                    if valid && file.referenced() && error.retry_summary().is_some() {
                        retry.push(file);
                    }
                }
            }
        }
        let allow_cleanup = valid
            && !self.keep_uploaded_image_local()
            && !plan.scope.keep_local
            && !cleanup_candidates.is_empty();
        let count = changes.len();
        let mut history_amended = false;
        if let Some(doc) = self.editor.active_mut()
            && count != 0
        {
            if allow_cleanup && let Some(origin_version) = plan.scope.origin_version {
                history_amended = plan::commit_amending(doc, changes, origin_version);
            } else {
                plan::commit(doc, changes);
            }
            if self.config.remote_images_enabled()
                && let Some(insert) = &self.tasks.uploads.automatic
                && let [url] = links.as_slice()
            {
                self.preview
                    .markdown
                    .images
                    .preview_upload(&insert.local, url);
            }
            self.request_redraw();
        }
        if allow_cleanup && history_amended {
            let mut removed = Vec::new();
            let candidate_paths: std::collections::HashSet<std::path::PathBuf> =
                cleanup_candidates.iter().map(|f| f.path.clone()).collect();
            let still_open = self.open_documents_reference(&candidate_paths, &plan.scope);
            for file in cleanup_candidates {
                if still_open.contains(&file.path) {
                    details.push(format!(
                        "{} — {}",
                        file.name(),
                        t!("upload-image-cleanup-kept")
                    ));
                    continue;
                }
                let Some(parent) = file.path.parent() else {
                    continue;
                };
                let lock = self.lock_image_folder(parent);
                if lock.is_err() || !file.allowed_to_remove() {
                    details.push(format!(
                        "{} — {}",
                        file.name(),
                        t!("upload-image-cleanup-kept")
                    ));
                    continue;
                }
                match plinth_backend::fs::remove_file(&file.path) {
                    Ok(()) => removed.push(file.path),
                    Err(error) => {
                        details.push(format!(
                            "{} — {}",
                            file.name(),
                            t!("upload-image-cleanup-failed", error = error.to_string())
                        ));
                    }
                }
            }
            if !removed.is_empty() {
                if let Some(ws) = self.editor.workspace.as_mut() {
                    ws.refresh_paths(&removed);
                }
                self.picker_touched(removed);
                self.files_changed_under_results();
                self.relayout();
            }
        } else if allow_cleanup && !history_amended && count != 0 {
            for file in cleanup_candidates {
                details.push(format!(
                    "{} — {}",
                    file.name(),
                    t!("upload-image-cleanup-kept")
                ));
            }
        }
        let mut summary = t!(
            "upload-image-summary",
            sent = sent,
            total = total,
            count = count,
            refs = references
        );
        if !valid {
            summary.push(' ');
            summary.push_str(t!("upload-image-stopped"));
        }
        if count != 0 && !self.config.remote_images_enabled() {
            summary.push(' ');
            summary.push_str(t!("upload-image-preview-off"));
        }
        let partial_insert =
            plan.scope.origin_version.is_some() && plan.skipped != plan::Skipped::default();
        if partial_insert {
            details.push(plan.skipped.summary());
        }
        plan.files = retry;
        let retry = (!plan.files.is_empty()).then(|| Arc::new(plan));
        let complete = valid && count == references && !partial_insert;
        if !complete && let Some(first) = details.first() {
            summary.push_str(&format!(" {first}"));
        }
        let report = Arc::new(Report {
            summary: summary.clone(),
            details: details.join("\n"),
            links,
            retry,
        });
        // Notices can be dismissed or replaced. Retain one result in this window only.
        let single = self.tasks.uploads.automatic.take();
        if single.is_some()
            && complete
            && report.details.is_empty()
            && self.config.remote_images_enabled()
        {
            // Keep an actionable earlier failure paired with its own report.
            if !matches!(
                self.notice.action,
                Some(NoticeAction::ImageUploadDetails | NoticeAction::RetryImageUpload)
            ) {
                self.tasks.uploads.last = Some(report);
            }
            return;
        }
        self.tasks.uploads.failed_insert = single;
        let mut action = NoticeAction::ImageUploadDetails;
        if let Some(error) = single_error {
            summary = error.message().into();
            if report.retry.is_some()
                && let Some(reason) = error.retry_summary()
            {
                summary = reason.into();
                action = NoticeAction::RetryImageUpload;
            }
        }
        self.tasks.uploads.last = Some(report);
        self.notify_with(
            if complete {
                NoticeKind::Done
            } else {
                NoticeKind::Warning
            },
            summary,
            action,
        );
        if !complete {
            // A delayed response may be the only remaining copy of the returned link.
            self.notice.until = None;
        }
    }

    fn open_documents_reference(
        &self,
        targets: &std::collections::HashSet<std::path::PathBuf>,
        scope: &Scope,
    ) -> std::collections::HashSet<std::path::PathBuf> {
        let mut kept = std::collections::HashSet::new();
        let Some(boundary) = scope
            .boundary()
            .and_then(|b| plinth_config::files::canonicalize(b).ok())
        else {
            return targets.clone();
        };
        for target in targets {
            let single = std::iter::once(target.clone()).collect();
            for doc in &self.editor.documents {
                let Some(rope) = doc.text().rope() else {
                    kept.insert(target.clone());
                    break;
                };
                if plan::text_references_any(
                    &rope.to_string(),
                    doc.path.as_deref(),
                    &boundary,
                    &single,
                ) {
                    kept.insert(target.clone());
                    break;
                }
            }
        }
        kept
    }

    pub(super) fn has_image_upload_result(&self) -> bool {
        self.tasks.uploads.last.is_some()
    }

    pub(super) fn show_last_image_upload(&mut self) {
        if let Some(report) = self.tasks.uploads.last.clone() {
            self.show_upload_report(&report);
        }
    }

    fn show_upload_report(&mut self, report: &Report) {
        let mut buttons = Vec::new();
        let retry = report.retry.clone();
        let retry_index = retry.is_some().then(|| {
            let idx = buttons.len();
            buttons.push(AlertButton::new(t!("upload-image-retry")));
            idx
        });
        let links = report.links.join("\n");
        let copy_index = (!links.is_empty()).then(|| {
            let idx = buttons.len();
            buttons.push(AlertButton::new(t!("upload-image-copy")));
            idx
        });
        buttons.push(AlertButton::cancel(t!("common-close")));
        self.show_alert(
            &report.summary,
            &report.details,
            buttons,
            None,
            move |index, _| {
                let command = if Some(index) == copy_index && !links.is_empty() {
                    Command::Copy(links.clone())
                } else if Some(index) == retry_index {
                    Command::Start(retry.clone()?)
                } else {
                    return None;
                };
                Some(WorkspaceEvent::ImageUpload(Action(command)).into())
            },
        );
    }
}
