//! 在后台保存文档（见 plinth-editor 的 `Document::begin_save`）。
//!
//! [`App::write_document_with`] 传入 `background` 时走后台，`⌘S` 和自动保存不会阻塞界面。关闭标签、
//! 关闭窗口、退出、提交和合并之前的保存需要立即知道结果，仍在界面线程上完成，开始之前先等该文档在
//! 后台的那次保存完成（[`App::wait_for_save`]），两次写入不会颠倒。后台保存期间不同步磁盘，否则
//! 自己写出的文件会被当成其他程序的修改而报冲突，此时文档仍算未保存。

use std::collections::{HashMap, HashSet};
use std::sync::mpsc;

use plinth_config::WorkspaceLock;
use plinth_editor::{SaveConfirmation, SaveJob, Saved};

use super::files::SaveReport;
use super::*;

enum Done {
    Write(WriteDone),
    #[cfg_attr(
        target_arch = "wasm32",
        allow(dead_code, reason = "desktop-only; unused on wasm32")
    )]
    Checkpoint(DocumentId, std::io::Result<()>),
}

struct WriteDone {
    id: DocumentId,
    report: SaveReport,
    saved: Box<Saved>,
}

/// 在后台保存的文档。
pub(crate) struct BackgroundSaves {
    /// 正在后台保存的文档：同一个文档同一时刻只保存一次。
    pub(in crate::app) running: HashSet<DocumentId>,
    /// 自动保存仅适用于排队时的稿件、目标和编码。None 为显式保存。
    pub(in crate::app) again: HashMap<DocumentId, Option<SaveConfirmation>>,
    results: (mpsc::Sender<Done>, mpsc::Receiver<Done>),
}

impl Default for BackgroundSaves {
    fn default() -> Self {
        Self {
            running: HashSet::new(),
            again: HashMap::new(),
            results: mpsc::channel(),
        }
    }
}

impl BackgroundSaves {
    pub(in crate::app) fn queue(&mut self, id: DocumentId, draft: Option<SaveConfirmation>) {
        // An automatic request must never supersede a manual one.
        if !matches!(self.again.get(&id), Some(None)) {
            self.again.insert(id, draft);
        }
    }
}

impl App {
    /// 文档 `id` 是否正在后台保存。
    pub(crate) fn saving(&self, id: DocumentId) -> bool {
        self.disk.saves.running.contains(&id)
    }

    /// 在后台写出 `job`（文档 `id` 的保存），完成后由 [`App::poll_saves`] 收取。
    pub(super) fn save_in_background(
        &mut self,
        id: DocumentId,
        job: SaveJob,
        report: SaveReport,
        lock: Option<WorkspaceLock>,
        history: Option<super::local_history::HistoryTarget>,
    ) {
        self.disk.saves.running.insert(id);
        let sender = self.disk.saves.results.0.clone();
        let record_checkpoint =
            history.is_some() && self.take_save_checkpoint_budget(id, report.quiet);
        let save = move || {
            let checkpoint =
                history.and_then(|target| job.large_review_hashes().map(|hashes| (target, hashes)));
            let saved = job.run();
            drop(lock);
            if saved.published()
                && let Some((target, (prior, expected))) = checkpoint
            {
                target.record_whole_with_checkpoint(Some(&prior), &expected, record_checkpoint);
            }
            let _ = sender.send(Done::Write(WriteDone {
                id,
                report,
                saved: Box::new(saved),
            }));
        };
        self.spawn_then(BackgroundJob::Saved, save);
    }

    /// 收取后台保存完成的文档。
    pub(in crate::app) fn poll_saves(&mut self) {
        while let Ok(done) = self.disk.saves.results.1.try_recv() {
            self.saved_in_background(done);
        }
        self.advance_save_all();
    }

    /// 等文档 `id` 在后台的那次保存完成（没有正在保存时立即返回）；等待期间完成的其他文档一并收取。
    pub(in crate::app) fn wait_for_save(&mut self, id: DocumentId) {
        while self.saving(id) {
            let Ok(done) = self.disk.saves.results.1.recv() else {
                return;
            };
            self.saved_in_background(done);
        }
    }

    /// 等待所有后台保存完成：关闭、退出之前未保存的状态必须准确。
    pub(in crate::app) fn wait_for_saves(&mut self) {
        while !self.disk.saves.running.is_empty() {
            let Ok(done) = self.disk.saves.results.1.recv() else {
                return;
            };
            self.saved_in_background(done);
        }
    }

    // Reuse the save queue so rapid edits, closing a tab and quitting cannot
    // overtake a checkpoint. The workspace writer lock is not held while waiting.
    #[cfg_attr(
        target_arch = "wasm32",
        allow(dead_code, reason = "desktop-only; unused on wasm32")
    )]
    pub(super) fn checkpoint_in_background(
        &mut self,
        id: DocumentId,
        checkpoint: impl FnOnce() -> std::io::Result<()> + Send + 'static,
    ) {
        self.disk.saves.running.insert(id);
        let sender = self.disk.saves.results.0.clone();
        let proxy = self.link.proxy.clone();
        plinth_editor::background::spawn(move || {
            let _ = sender.send(Done::Checkpoint(id, checkpoint()));
            if let Some(proxy) = proxy {
                let _ = proxy.send_event(UserEvent::Background(BackgroundJob::Saved));
            }
        });
    }

    fn saved_in_background(&mut self, done: Done) {
        let (id, ok) = match done {
            Done::Write(WriteDone { id, report, saved }) => {
                self.disk.saves.running.remove(&id);
                let Some(doc) = self.editor.document_mut(id) else {
                    return;
                };
                let name = doc.name().into_owned();
                let ok = match doc.finish_save(*saved) {
                    Ok(()) => {
                        self.document_saved(id, &name, report);
                        self.request_redraw();
                        true
                    }
                    Err(e) => {
                        self.save_failed(id, &name, &e);
                        false
                    }
                };
                (id, ok)
            }
            Done::Checkpoint(id, result) => {
                self.history_saved(id);
                self.disk.saves.running.remove(&id);
                if let Err(error) = result {
                    self.notify(
                        NoticeKind::Warning,
                        plinth_i18n::t!("workspace-review-error", error = error.to_string()),
                    );
                }
                // A watcher scan can finish before the projection is committed.
                if self.link.proxy.is_some()
                    && self.editor.document(id).is_some()
                    && let Some(root) = self.editor.root()
                    && self.review_enabled_for(root)
                {
                    self.queue_review(root.to_owned(), Some(&plinth_editor::Changes::default()));
                }
                (id, true)
            }
        };
        let path = self.editor.document(id).and_then(|d| d.path.clone());
        // 后台保存期间没有同步磁盘：现在补一次，期间其他程序确实修改过就报冲突。
        if let Some(path) = path {
            self.sync_documents(Some(std::slice::from_ref(&path)));
        }
        self.resume_queued_save(id, ok);
    }

    pub(in crate::app) fn resume_queued_save(&mut self, id: DocumentId, ok: bool) {
        if let Some(request) = self.disk.saves.again.remove(&id)
            && ok
            && self.editor.document(id).is_some_and(|d| d.is_dirty())
        {
            if let Some(draft) = request {
                // A later edit gets its own idle interval, even if the previous write was slow.
                if self
                    .editor
                    .document(id)
                    .is_some_and(|doc| draft.matches(doc))
                {
                    self.auto_save(&[id]);
                }
            } else if !self.save_target_missing(id) {
                self.save_by_id(id);
            }
        }
    }

    /// 保存文档 `id`（名为 `name`）失败，原因为 `error`：在提示条中说明原因。
    pub(in crate::app) fn save_failed(
        &mut self,
        id: DocumentId,
        name: &str,
        error: &std::io::Error,
    ) {
        self.report_save_error(id, name, error, true);
    }

    pub(super) fn report_save_error(
        &mut self,
        id: DocumentId,
        name: &str,
        error: &std::io::Error,
        offer_save_as: bool,
    ) {
        let mut message = plinth_i18n::t!(
            "workspace-save-failed",
            name = name,
            error = error.to_string()
        );
        if let Some(reason) = self.back_up_after_save_error(id) {
            message.push(' ');
            message.push_str(&reason);
        }
        use std::io::ErrorKind;
        let can_save_as = offer_save_as
            && self.editor.document(id).is_some_and(|doc| {
                let remote_failure = doc.path.as_deref().is_some_and(plinth_backend::is_remote)
                    && matches!(
                        error.kind(),
                        ErrorKind::Unsupported | ErrorKind::BrokenPipe | ErrorKind::NotConnected
                    );
                (error.kind() == ErrorKind::PermissionDenied || remote_failure)
                    && doc.unwritable_reason().is_none()
            });
        if can_save_as {
            self.notify_with(NoticeKind::Error, message, NoticeAction::SaveAs(id));
        } else {
            self.notify(NoticeKind::Error, message);
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn io_policy_queued_format_change_is_written_before_close() {
        use crate::app::snapshot::blank_app;
        use plinth_editor::Encoding;
        use std::fs;
        let dir = tempfile::tempdir().unwrap();
        let note = dir.path().join("large.txt");
        let original = b"line of text\n".repeat(1_350_000);
        fs::write(&note, &original).unwrap();
        let mut app = blank_app(false);
        app.open_path(&note);
        let id = app.editor.active().unwrap().id;
        assert!(app.editor.active().unwrap().is_large());
        // 测试的事件循环会立即收取结果，手动延迟同一份回执到连续请求排队后。
        let job = app
            .editor
            .active_mut()
            .unwrap()
            .begin_save()
            .unwrap()
            .unwrap();
        app.disk.saves.running.insert(id);
        for encoding in [Encoding::Utf8Bom, Encoding::Utf8, Encoding::Utf8Bom] {
            assert!(app.editor.active_mut().unwrap().set_save_encoding(encoding));
            app.save_by_id(id);
        }
        assert!(app.disk.saves.again.contains_key(&id));
        app.saved_in_background(Done::Write(WriteDone {
            id,
            report: SaveReport {
                quiet: false,
                edited: false,
            },
            saved: Box::new(job.run()),
        }));
        app.wait_for_saves();
        let bytes = fs::read(&note).unwrap();
        assert!(bytes.starts_with(b"\xef\xbb\xbf"));
        assert!(bytes[3..] == original);
        assert!(!app.editor.active().unwrap().is_dirty());
        assert_eq!(
            plinth_editor::Document::open(id, note).unwrap().encoding,
            Encoding::Utf8Bom
        );
    }

    #[test]
    fn checkpoint_waits_for_the_history_lock_without_blocking_the_editor() {
        use plinth_config::review::ReviewStore;
        use std::fs;
        use std::time::Duration;
        let base = std::env::temp_dir().join(format!("plinth-save-worker-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (one, two, data) = (base.join("one"), base.join("two"), base.join("history"));
        fs::create_dir_all(&one).unwrap();
        fs::create_dir_all(&two).unwrap();
        let guard = ReviewStore::open_at(&data, &one).unwrap();
        let store = ReviewStore::open_at(&data, &two).unwrap();
        let path = store.workspace().join("note.md");
        fs::write(&path, "old").unwrap();
        store.reconcile(None).unwrap();
        fs::write(&path, "saved").unwrap();
        guard.reconcile(None).unwrap();
        let mut app = crate::app::snapshot::blank_app(false);
        app.open_path(&path);
        let id = app.editor.active().unwrap().id;
        let (held, ready) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let holder = std::thread::spawn(move || {
            guard
                .with_restore_guard(&[], || {
                    held.send(()).unwrap();
                    wait.recv_timeout(Duration::from_secs(5))
                        .expect("editor blocked on history");
                    Ok(())
                })
                .unwrap();
        });
        ready.recv().unwrap();
        let worker = store.clone();
        let file = path.clone();
        app.checkpoint_in_background(id, move || worker.saved(&file, Some("old"), "saved"));
        assert!(app.saving(id));
        // The editor remains usable while another workspace holds the lock.
        app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(2);
        release.send(()).unwrap();
        holder.join().unwrap();
        app.wait_for_save(id);
        assert!(!app.saving(id));
        assert!(store.reconcile(None).unwrap().changes.is_empty());
        assert!(
            store
                .revisions(&path)
                .unwrap()
                .iter()
                .any(|r| r.kind == plinth_config::review::RevisionKind::Save)
        );
        let _ = fs::remove_dir_all(base);
    }
}
