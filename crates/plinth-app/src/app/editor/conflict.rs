//! 磁盘冲突：文档有未保存的修改，磁盘上的文件又被其他程序（另一个编辑器、AI 工具、`git`）改了。
//!
//! 文件不加锁，两边都可以继续编辑；没有未保存修改的文档直接重新读取。两边都改了时不能自动覆盖
//! 任何一边：当前文档冲突时，编辑区右上角一直显示冲突卡片，等待用户选择「比较」「使用磁盘版本」
//! （算一次修改，`⌘Z` 可撤回）或「保留当前修改」；自动保存跳过冲突的文档，`⌘S` 保存时先确认。

use crate::app::workspace::watch::DiskBack;
use plinth_editor::DiskTaken;
use plinth_editor::diff_view::{DiffSide, DiffView};
use plinth_i18n::t;

use super::*;

/// 冲突卡片上的按钮。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictAction {
    /// 打开一个只读标签，列出磁盘版本与未保存的修改之间的差异。
    Compare,
    /// 换成磁盘上的内容。
    TakeDisk,
    /// 保留未保存的修改，保存时覆盖磁盘上的内容。
    KeepMine,
    /// 将未保存的修改另存为冲突副本，再把当前标签换成磁盘上的版本。
    KeepBoth,
}

impl ConflictAction {
    /// 冲突卡片上从左到右的按钮。
    pub const ALL: [ConflictAction; 4] = [
        ConflictAction::Compare,
        ConflictAction::TakeDisk,
        ConflictAction::KeepMine,
        ConflictAction::KeepBoth,
    ];

    /// 按钮上的文字。
    pub fn label(self) -> &'static str {
        match self {
            ConflictAction::Compare => t!("editor-disk-conflict-compare"),
            ConflictAction::TakeDisk => t!("editor-disk-conflict-take-disk"),
            ConflictAction::KeepMine => t!("editor-disk-conflict-keep-mine"),
            ConflictAction::KeepBoth => t!("editor-disk-conflict-keep-both"),
        }
    }
}

/// 磁盘已删除文件提醒卡片上的按钮。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeletedAction {
    /// 按当前缓冲内容重新在磁盘创建文件（必要时一并创建父目录）。
    Recreate,
    /// 关闭该标签。
    Close,
}

impl DeletedAction {
    /// 删除提示卡片上从左到右的按钮。
    pub const ALL: [DeletedAction; 2] = [DeletedAction::Recreate, DeletedAction::Close];

    /// 按钮上的文字。
    pub fn label(self) -> &'static str {
        match self {
            DeletedAction::Recreate => t!("workspace-deleted-recreate"),
            DeletedAction::Close => t!("workspace-deleted-close"),
        }
    }
}

/// `⌘S` 保存冲突的文档时，提示框上的选择。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverwriteChoice {
    /// 先比较两边的差异，不保存。
    Compare,
    /// 用未保存的内容覆盖磁盘上的文件。
    Overwrite,
    /// 不保存。
    Cancel,
}

impl App {
    /// 当前文档处于冲突中时返回它的名字，冲突卡片据此显示。
    pub(crate) fn active_conflict(&self) -> Option<String> {
        self.editor
            .active()
            .filter(|doc| doc.in_conflict())
            .map(|doc| doc.name().into_owned())
    }

    /// 当前文档已在磁盘被外部删除（且未处于冲突中）时返回它的名字，删除提示卡片据此显示。
    pub(crate) fn active_deleted(&self) -> Option<String> {
        self.editor
            .active()
            .filter(|doc| !doc.in_conflict() && doc.is_deleted_on_disk())
            .map(|doc| doc.name().into_owned())
    }

    /// 对当前已从磁盘删除的文档执行提示卡片上的操作 `action`。
    pub(in crate::app) fn resolve_deleted(&mut self, action: DeletedAction) {
        let Some(doc) = self.editor.active() else {
            return;
        };
        let id = doc.id;
        let dirty = doc.is_dirty();
        match action {
            DeletedAction::Recreate => {
                self.save_by_id(id);
            }
            DeletedAction::Close => {
                if dirty {
                    self.request_close(crate::app::CloseRequest::Tabs(vec![id]));
                } else {
                    let reopen_home = self.writing_workspace()
                        && self.library_root().is_some()
                        && self
                            .editor
                            .document(id)
                            .is_some_and(|d| d.reading != Some(plinth_editor::Reading::Library));
                    self.close_documents(&[id]);
                    if reopen_home && self.editor.documents.is_empty() {
                        self.ensure_default_home_tab();
                        self.relayout();
                    }
                }
            }
        }
        self.set_hover(Hover::None);
        self.request_redraw();
    }

    /// 手动保存已在磁盘被删除的文档前确认是否重新创建文件（及已删除的父目录）。
    pub(in crate::app) fn confirm_recreate_deleted(&mut self, id: DocumentId) -> bool {
        let Some(doc) = self.editor.document_mut(id) else {
            return false;
        };
        if !doc.deleted_on_disk() {
            return false;
        }
        doc.set_disk_deleted(true);
        let name = doc.name().into_owned();
        let missing_parent = doc
            .path
            .as_deref()
            .and_then(Path::parent)
            .is_some_and(|parent| !plinth_backend::fs::is_dir(parent));
        self.request_redraw();

        if self.window.handle.is_some() {
            self.show_confirm(
                &t!("workspace-deleted-recreate-title", name = name.as_str()),
                t!("workspace-deleted-recreate-detail"),
                t!("workspace-deleted-recreate-confirm"),
                move |yes| yes.then_some(UserEvent::RecreateDeleted(id)),
            );
            return true;
        }

        if missing_parent {
            self.notify(
                NoticeKind::Warning,
                t!("workspace-deleted-recreate-title", name = name.as_str()),
            );
            return true;
        }
        false
    }

    fn keep_reviewed_version(&mut self, id: DocumentId) -> bool {
        let Some(doc) = self.editor.document_mut(id) else {
            return false;
        };
        if !doc.keep_mine() {
            self.notify(NoticeKind::Warning, t!("editor-disk-conflict-review-again"));
            return false;
        }
        self.auto_save_watch.tried.retain(|(d, _)| *d != id);
        true
    }

    /// 对当前文档执行冲突卡片上的操作 `action`。
    pub(in crate::app) fn resolve_conflict(&mut self, action: ConflictAction) {
        let Some(id) = self.editor.active().map(|d| d.id) else {
            return;
        };
        match action {
            ConflictAction::Compare => self.compare_with_disk(id),
            ConflictAction::TakeDisk => self.take_disk_version(id),
            ConflictAction::KeepMine => {
                if self.keep_reviewed_version(id) {
                    self.flash(t!("editor-disk-conflict-kept-mine"));
                }
            }
            ConflictAction::KeepBoth => self.keep_both_conflict(id),
        }
        self.set_hover(Hover::None);
        self.request_redraw();
    }

    /// 把未保存的内容另存为同目录下的时间戳冲突副本，再重新载入磁盘上的版本。
    fn keep_both_conflict(&mut self, id: DocumentId) {
        let Some(doc) = self.editor.document(id) else {
            return;
        };
        let Some(path) = doc.path.clone() else {
            return;
        };
        let copy_path = conflict_copy_path(&path, crate::system::local_time());
        if let Err(error) = doc.write_copy(&copy_path) {
            let error = error.to_string();
            self.notify(
                NoticeKind::Error,
                t!("editor-disk-conflict-keep-both-failed", error = error),
            );
            return;
        }
        let copy_name = plinth_editor::display_name(&copy_path).into_owned();
        self.files_created(vec![copy_path]);
        if self.library_shown() {
            self.refresh_library();
        }
        self.take_disk_version_with(id, Some(copy_name));
    }

    /// 打开（或刷新）一个并排差异的标签：左边是磁盘上的版本，右边是未保存的内容。
    ///
    /// 两边内容相同时（例如别的程序写入的正是这些内容）不打开标签，直接解除冲突。
    fn compare_with_disk(&mut self, id: DocumentId) {
        let Some(doc) = self.editor.document_mut(id) else {
            return;
        };
        let name = doc.name().into_owned();
        let disk = match doc.compare_disk_text() {
            Ok(text) => text,
            Err(e) => {
                let error = e.to_string();
                self.notify(
                    NoticeKind::Error,
                    t!("editor-read-file-failed", name = &name, error = error),
                );
                return;
            }
        };
        let mine = doc.text_range(0, usize::MAX).unwrap_or_default();
        let language = doc.highlighter.language();
        let path = doc.path.clone();
        let view = DiffView::new(
            DiffSide::new(
                t!("editor-disk-conflict-side-disk"),
                &disk,
                path.clone(),
                language,
            ),
            DiffSide::new(
                t!("editor-disk-conflict-side-unsaved"),
                &mine,
                None,
                language,
            ),
        );
        if view.is_identical() {
            self.take_disk_version(id);
            self.flash(t!("editor-disk-conflict-identical", name = name.as_str()));
            return;
        }

        self.editor
            .show_diff(&t!("editor-disk-conflict-compare-title", name = name), view);
        self.focus = Focus::Editor;
        self.relayout();
        self.clamp_scroll();
    }

    pub(in crate::app) fn reload_all(&mut self) {
        let files: Vec<_> = self
            .editor
            .documents
            .iter()
            .filter(|doc| doc.path.is_some() && doc.holds_file_text() && !doc.is_pending())
            .map(|doc| (doc.id, doc.revision))
            .collect();
        let dirty = files
            .iter()
            .filter(|&&(id, _)| self.editor.document(id).is_some_and(|doc| doc.is_dirty()))
            .count();
        if dirty > 0 {
            if self.window.handle.is_some() {
                self.show_confirm(
                    t!("cmd-reload-all"),
                    &t!("workspace-reload-all-detail", count = dirty),
                    t!("workspace-reload-all-discard"),
                    move |yes| yes.then(|| UserEvent::ReloadFiles(files.clone())),
                );
            } else {
                self.flash(t!("workspace-reopen-dirty"));
            }
            return;
        }
        self.reload_files(files);
    }

    pub(in crate::app) fn reload_files(&mut self, files: Vec<(DocumentId, u64)>) {
        self.invalidate_file_dates();
        for (id, revision) in files {
            if self
                .editor
                .document(id)
                .is_some_and(|doc| doc.revision == revision)
                && !self.saving(id)
            {
                self.take_disk_version(id);
            }
        }
    }

    /// 把文档 `id` 换成磁盘上的内容，放弃未保存的修改（`⌘Z` 可以撤回）。
    ///
    /// 读取和比较在后台进行（大文件需要重新建索引，普通文件需要逐行比较），完成后由
    /// [`App::finish_take_disk_version`] 换上。
    fn take_disk_version(&mut self, id: DocumentId) {
        self.take_disk_version_with(id, None);
    }

    fn take_disk_version_with(&mut self, id: DocumentId, kept_copy: Option<String>) {
        let Some(take) = self
            .editor
            .document(id)
            .and_then(|d| d.begin_take_disk_version())
        else {
            return;
        };
        let ticket = self.disk.rereads.reencodes.issue(id);
        let sender = self.disk.rereads.results.0.clone();
        self.spawn_then(UserEvent::Reread, move || {
            let _ = sender.send((id, ticket, DiskBack::Taken(take.read(), kept_copy)));
        });
    }

    /// 换上后台读好的磁盘版本 `read`；读取期间文档被编辑过时不换，冲突仍然保留。
    pub(in crate::app) fn finish_take_disk_version(
        &mut self,
        id: DocumentId,
        read: DiskTaken,
        kept_copy: Option<String>,
    ) {
        let Some(doc) = self.editor.document_mut(id) else {
            return;
        };
        let name = doc.name().into_owned();
        match doc.finish_take_disk_version(read) {
            Ok(None) => {}
            Ok(Some(undoable)) => {
                if let Some(copy_name) = kept_copy {
                    self.flash(t!(
                        "editor-disk-conflict-kept-both",
                        name = copy_name.as_str()
                    ));
                } else {
                    let undo = crate::keymap::shortcut(crate::keymap::Action::Undo);
                    self.flash(match undo {
                        Some(key) if undoable => {
                            t!(
                                "editor-disk-conflict-took-disk-key",
                                name = name.as_str(),
                                key = key
                            )
                        }
                        None if undoable => {
                            t!("editor-disk-conflict-took-disk", name = name.as_str())
                        }
                        _ => t!("editor-disk-conflict-reloaded", name = name.as_str()),
                    });
                }
                self.preview.markdown.reset_doc_transients(id);
                self.caches.sticky_cache = None;
                self.load_document_attribution(id);
                self.advance_markdown();
                self.relayout();
                self.ensure_caret_visible();
                self.request_redraw();
            }
            Err(e) => {
                let error = e.to_string();
                self.notify(
                    NoticeKind::Error,
                    t!("editor-read-file-failed", name = name, error = error),
                );
            }
        }
    }

    /// 是否需要先确认才能保存文档 `id`：保存会覆盖其他程序对磁盘文件所做的修改时，弹出提示框
    /// 询问，返回 `true`，由回答决定是否继续保存。
    pub(in crate::app) fn confirm_overwrite(&mut self, id: DocumentId) -> bool {
        let Some(doc) = self.editor.document_mut(id) else {
            return false;
        };
        if !doc.check_overwrite() {
            return false;
        }
        let name = doc.name().into_owned();
        self.request_redraw();

        if self.window.handle.is_some() {
            use crate::app::AlertButton;

            let buttons = vec![
                AlertButton::new(t!("editor-disk-conflict-compare")),
                AlertButton::cancel(t!("common-cancel")),
                AlertButton {
                    destructive: true,
                    ..AlertButton::new(t!("editor-disk-conflict-overwrite"))
                },
            ];
            let message = t!("editor-disk-conflict-modified", name = name.as_str());
            let detail = t!("editor-disk-conflict-modified-detail");
            // 没有弹出时不保存，并说明原因。
            self.show_alert(&message, detail, buttons, None, move |index, _| {
                let choice = match index {
                    0 => OverwriteChoice::Compare,
                    2 => OverwriteChoice::Overwrite,
                    _ => OverwriteChoice::Cancel,
                };
                Some(UserEvent::Overwrite(id, choice))
            });
            return true;
        }

        // 没有窗口（测试中）时不保存：冲突卡片上可以选择保留哪一边，之后再保存。
        self.notify(
            NoticeKind::Warning,
            t!("editor-disk-conflict-choose-first", name = name),
        );
        true
    }

    /// 处理保存冲突文档时提示框上的选择。
    pub(in crate::app) fn answer_overwrite(&mut self, id: DocumentId, choice: OverwriteChoice) {
        match choice {
            OverwriteChoice::Compare => {
                if let Some(index) = self.editor.index_of(id) {
                    self.editor.active = Some(index);
                }
                self.compare_with_disk(id);
            }
            OverwriteChoice::Overwrite => {
                if self.keep_reviewed_version(id) {
                    self.save_by_id(id);
                }
            }
            OverwriteChoice::Cancel => {}
        }
        self.request_redraw();
    }
}

/// 生成同目录下的非破坏性冲突副本路径：`<stem>.conflict-YYYYMMDD-HHMMSS.<ext>`；重名时追加序号。
fn conflict_copy_path(path: &Path, (y, mo, d, h, m, s): (i32, i32, i32, i32, i32, i32)) -> PathBuf {
    let parent = path.parent().unwrap_or_else(|| Path::new(""));
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("conflict");
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .filter(|e| !e.is_empty());
    let stamp = format!("{y:04}{mo:02}{d:02}-{h:02}{m:02}{s:02}");
    let mut n = 1usize;
    loop {
        let suffix = if n == 1 {
            format!("{stem}.conflict-{stamp}")
        } else {
            format!("{stem}.conflict-{stamp}-{n}")
        };
        let filename = match ext {
            Some(ext) => format!("{suffix}.{ext}"),
            None => suffix,
        };
        let candidate = parent.join(filename);
        if !plinth_backend::fs::exists(&candidate) {
            return candidate;
        }
        n += 1;
    }
}
