//! 粘贴文件、文本和图片，以及在文件树中复制文件；剪贴板中的内容依次取文件、文本、图片。
//! 同时有文本和图片时取文本：从文档、表格中复制的内容常常同时带着一张图片。
//!
//! 编辑区：粘贴到 Markdown 文档时文件写成链接、图片写成 `![…](…)`，剪贴板中的图片先存到
//! 文档所在的目录；其他文档中文件写成路径。文件树：文件复制到选中的目录，文本和图片粘贴为
//! 新文件，先在文件树中给出建议的名字，按 `↩` 确认。

use std::sync::mpsc;

use plinth_core::{Change, EditKind, Selection, Transaction};
use plinth_editor::paste::{self, CopyError, Snippet};
use plinth_editor::{DocumentId, Workspace, display_name};
use plinth_i18n::t;

use super::*;
use crate::app::UserEvent;
use crate::app::workspace::copying::copy_outcome;

pub(crate) struct PasteLocalizeResult {
    doc_id: DocumentId,
    start: usize,
    original: String,
    rewritten: String,
    created: Vec<PathBuf>,
    folder: Option<PathBuf>,
}

impl App {
    /// 返回剪贴板中的文件（从系统文件管理器或文件树中复制的）；没有时为空。
    pub(in crate::app) fn clipboard_files(&mut self) -> Vec<PathBuf> {
        self.clipboard.files()
    }

    /// 粘贴剪贴板内容。
    ///
    /// 焦点在输入框时插入文本；在编辑区时粘贴文件、文本或图片，在文件树中粘贴文件或图片。
    pub(in crate::app) fn paste(&mut self) {
        self.clear_markdown_trigger();
        match self.focus {
            focus if focus.is_field() => {
                if let Some(content) = self.clipboard_text() {
                    self.edit_field(|field| field.insert(&content));
                }
            }
            Focus::Editor => self.paste_into_editor(),
            Focus::Tree => self.paste_into_tree(),
            Focus::Terminal => self.terminal_paste(),
            _ => {}
        }

        self.clear_markdown_trigger();
        self.request_redraw();
    }

    /// 在编辑区粘贴文本 `content`。
    ///
    /// 没有选区且 `content` 等于最近一次整行复制的内容时，插入到当前行上方；否则在光标处插入。
    /// Markdown 中网址、图片网址和表格单元格按 [`App::markdown_paste`] 改写。
    fn apply_paste_plan(&mut self, plan: plinth_richtext::clipboard::PastePlan) {
        if plan.replace_before > 0 {
            if let Some(doc) = self.editor.active_mut()
                && let Some(rope) = doc.text().rope()
            {
                let from_byte = rope.char_to_byte(doc.selection.from().min(rope.len_chars()));
                let start_char = rope.byte_to_char(from_byte.saturating_sub(plan.replace_before));
                let end_char = doc.selection.to();
                doc.collapse_selections();
                doc.selection = plinth_core::Selection::new(start_char, end_char);
            }
            self.run_source_edit(Command::Paste(plan.text));
        } else {
            self.run(Command::Paste(plan.text));
        }
    }

    fn paste_text(&mut self, content: String) {
        if let Some(plan) = self.markdown_paste_plan(&content) {
            self.apply_paste_plan(plan);
            return;
        }
        let empty_selection = self
            .editor
            .active()
            .is_some_and(|d| d.selections().0.iter().all(|s| s.is_empty()));
        let whole_line = empty_selection && self.clipboard.holds_line(&content);
        self.run(if whole_line {
            Command::InsertLinesAbove(content)
        } else {
            Command::Paste(content)
        });
    }

    /// 返回剪贴板中的图片，编码为 PNG；没有时返回 `None`。
    fn clipboard_png(&mut self) -> Option<Vec<u8>> {
        self.clipboard.png()
    }

    /// 剪贴板中是否有图片。
    fn clipboard_has_image(&mut self) -> bool {
        self.clipboard.has_image()
    }

    /// 剪贴板中是否有能粘贴到文件树中的内容（文件、文本或图片）。
    pub(in crate::app) fn can_paste_into_tree(&mut self) -> bool {
        self.clipboard_text().is_some_and(|text| !text.is_empty())
            || !self.clipboard.files().is_empty()
            || self.clipboard_has_image()
    }

    /// 把文件或目录 `path` 放到剪贴板中，可以粘贴到系统文件管理器、文件树或 Markdown 文档中。
    pub(in crate::app) fn copy_entry(&mut self, path: &Path) {
        self.copy_entries(&[path.to_path_buf()]);
    }

    /// 同 [`Self::copy_entry`]，一次放入 `paths` 里的各项（文件树里多选时）。
    ///
    /// 放进系统剪贴板的文件列表；写不进剪贴板时说明原因，不提示已复制；返回是否放进了剪贴板。
    pub(in crate::app) fn copy_entries(&mut self, paths: &[PathBuf]) -> bool {
        if paths.is_empty() {
            return false;
        }
        if !self.clipboard.set_files(paths) {
            self.notify(NoticeKind::Error, t!("editor-paste-clipboard-unavailable"));
            return false;
        }
        self.link.shared.copied_markdown_source.borrow_mut().take();
        self.link.shared.cut_files.borrow_mut().clear();
        self.flash(match paths {
            [path] => t!("editor-paste-copied-item", name = display_name(path)),
            many => t!("editor-paste-copied-items", count = many.len()),
        });
        true
    }

    /// 剪切文件树里的 `paths`：和复制一样放到剪贴板中，再记下这些路径；之后粘贴到文件树时把
    /// 它们移过去，而不是复制（粘贴到系统文件管理器、编辑区时仍是复制和插入）。没能放进剪贴板
    /// 时不记下。
    pub(in crate::app) fn cut_entries(&mut self, paths: &[PathBuf]) {
        if !self.copy_entries(paths) {
            return;
        }
        *self.link.shared.cut_files.borrow_mut() = paths.to_vec();
        self.flash(match paths {
            [path] => t!("editor-paste-cut-item", name = display_name(path)),
            many => t!("editor-paste-cut-items", count = many.len()),
        });
    }

    /// 粘贴到编辑区：依次尝试剪贴板中的文件、文本和图片。
    pub(super) fn paste_into_editor(&mut self) {
        let table_sel = self.active_table_selection();
        let files = self.clipboard_files();
        if !files.is_empty() {
            if let Some(sel) = table_sel {
                let _ = self.clear_table_selection(sel);
            }
            self.paste_files(&files);
            return;
        }
        let text = self.clipboard_text();
        let raw_markdown = text.as_ref().is_some_and(|text| !text.is_empty())
            && self.clipboard.has_markdown_source();
        let html_table_tsv = (!raw_markdown)
            .then(|| self.clipboard.html())
            .flatten()
            .and_then(|html| plinth_preview::markdown::from_html::html_table_tsv(&html));
        if let Some(sel) = table_sel {
            if !raw_markdown
                && let Some(tsv) = html_table_tsv
                    .as_deref()
                    .or_else(|| text.as_deref().filter(|t| !t.is_empty()))
                && self.paste_into_table_selection(sel.clone(), tsv)
            {
                return;
            }
            let _ = self.clear_table_selection(sel);
        }
        let prefer_plain = !self.markdown_live()
            && self.editor.active().is_some_and(|doc| {
                doc.preview_kind() == Some(plinth_editor::PreviewKind::Markdown)
            })
            && text.as_deref().is_some_and(|text| !text.is_empty());
        // In the editable preview, preserve link-over-selection and the structure of HTML.
        let url_paste = text
            .as_deref()
            .filter(|_| !raw_markdown && !prefer_plain)
            .and_then(|text| self.markdown_url_paste(text));
        if !raw_markdown
            && url_paste.is_none()
            && self.markdown_live()
            && (html_table_tsv
                .as_deref()
                .is_some_and(|grid| self.paste_grid_at_table_caret(grid))
                || text
                    .as_deref()
                    .filter(|t| t.contains('\t'))
                    .is_some_and(|tsv| self.paste_tsv_at_table_caret(tsv)))
        {
            return;
        }
        let has_copy_source = self.link.shared.copied_markdown_source.borrow().is_some();
        let html_snapshot = has_copy_source.then(|| self.clipboard.html()).flatten();
        let copy_src = self.markdown_copy_source_for(&[text.as_deref(), html_snapshot.as_deref()]);
        let markdown = url_paste
            .map(|text| plinth_richtext::clipboard::PastePlan {
                replace_before: 0,
                text,
            })
            .or_else(|| {
                if raw_markdown
                    || prefer_plain
                    || self.config.markdown_paste_html_as_markdown == Some(false)
                {
                    return None;
                }
                self.markdown_html_paste_plan(text.as_deref().is_some_and(|text| !text.is_empty()))
            });
        let doc_before = self.editor.active().map(|d| (d.id, d.selection.from()));
        let hint_meta = self.attribution_enabled().then(|| {
            (
                self.clipboard.source_bundle(),
                html_snapshot.or_else(|| self.clipboard.html()),
            )
        });
        let adjusted_start = |app: &App, replace_before: usize| {
            let (doc_id, before_start) = doc_before?;
            if replace_before == 0 {
                return Some((doc_id, before_start));
            }
            let start = app
                .editor
                .document(doc_id)
                .and_then(|d| d.text().rope())
                .map_or(before_start, |rope| {
                    let b = rope.char_to_byte(before_start.min(rope.len_chars()));
                    rope.byte_to_char(b.saturating_sub(replace_before))
                });
            Some((doc_id, start))
        };
        if let Some(mut plan) = markdown {
            if let Some(src) = copy_src.as_deref() {
                plan.text = self.rewrite_cross_doc_paste(src, plan.text);
            }
            let inserted = plan.text.clone();
            let before = adjusted_start(self, plan.replace_before);
            self.apply_paste_plan(plan);
            if self.effective_image_localize_remote() {
                self.maybe_schedule_remote_image_localization(before);
            }
            if let Some((doc_id, before_start)) = before {
                let (source_bundle, html) = hint_meta.unwrap_or((None, None));
                self.note_normal_paste(
                    doc_id,
                    before_start,
                    source_bundle.as_deref(),
                    html.as_deref(),
                    &inserted,
                );
            }
        } else if let Some(mut text) = text.filter(|text| !text.is_empty()) {
            if let Some(src) = copy_src.as_deref() {
                text = self.rewrite_cross_doc_paste(src, text);
            }
            let mut inserted = text.clone();
            let mut before = doc_before;
            if raw_markdown {
                if let Some(plan) = self.markdown_raw_list_paste_plan(&text) {
                    inserted = plan.text.clone();
                    before = adjusted_start(self, plan.replace_before);
                    self.apply_paste_plan(plan);
                } else {
                    self.run(Command::Paste(text.clone()));
                }
                if self.effective_image_localize_remote() {
                    self.maybe_schedule_remote_image_localization(before);
                }
            } else if prefer_plain {
                self.run(Command::Paste(text.clone()));
            } else {
                self.paste_text(text.clone());
            }
            if let Some((doc_id, before_start)) = before {
                let (source_bundle, html) = hint_meta.unwrap_or((None, None));
                self.note_normal_paste(
                    doc_id,
                    before_start,
                    source_bundle.as_deref(),
                    html.as_deref(),
                    &inserted,
                );
            }
        } else if let Some(png) = self.clipboard_png() {
            self.paste_image(&png);
        }
    }

    /// 当前文档能否粘贴：不显示文本或只读时返回 `false`，只读时提示原因。
    ///
    /// 粘贴文件和图片前先检查，避免文档改不了却已在磁盘上复制了文件。
    fn can_paste_into_document(&mut self) -> bool {
        let Some(doc) = self.editor.active() else {
            return false;
        };
        if !doc.edits_text() {
            return false;
        }
        if let Some(reason) = doc.edit_blocked(&Command::Paste(String::new())) {
            self.flash(reason);
            return false;
        }
        true
    }

    /// 当前文档是否为 Markdown；是时返回其所在的目录（文档尚未保存时为 `None`）。
    fn markdown_dir(&self) -> Option<Option<PathBuf>> {
        let doc = self.editor.active()?;
        (doc.highlighter.language().id == "markdown").then(|| {
            doc.path
                .as_deref()
                .and_then(Path::parent)
                .map(Path::to_path_buf)
        })
    }

    /// 从文件选择器选入单个文件 `path` 后，复用粘贴文件流程插入图片或附件链接。
    pub(in crate::app) fn insert_picked_file(&mut self, path: &Path) {
        self.paste_files(&[path.to_path_buf()]);
    }

    /// 把文件 `files` 粘贴到当前文档中。
    ///
    /// Markdown 文档中写成链接（图片写成 `![…](…)`），项目之外的图片先复制到图片目录；其他文档
    /// 中写成文件的绝对路径，每行一个。
    pub(in crate::app) fn paste_files(&mut self, files: &[PathBuf]) {
        if !self.can_paste_into_document() {
            return;
        }
        let Some(doc_dir) = self.markdown_dir() else {
            let paths: Vec<_> = files.iter().map(|p| p.to_string_lossy()).collect();
            self.run(Command::Paste(paths.join("\n")));
            return;
        };

        let root = self.editor.root().map(Path::to_path_buf);
        let folder = self.markdown_image_folder();
        let insert_action = self.effective_image_insert_action();
        let path_style = self.effective_image_path_style();
        let targets = match (&doc_dir, &folder) {
            (Some(dir), Some(folder)) => {
                match paste::bring_images_with_policy(
                    dir,
                    folder,
                    root.as_deref(),
                    files,
                    insert_action,
                ) {
                    Ok(targets) => targets,
                    Err(CopyError { path, error, done }) => {
                        self.notify(
                            NoticeKind::Error,
                            t!(
                                "editor-paste-copy-failed",
                                name = display_name(&path),
                                error = error.to_string()
                            ),
                        );
                        // 失败之前已复制的图片保留在磁盘上，同样刷新显示。
                        self.files_created(
                            done.into_iter().filter(|t| !files.contains(t)).collect(),
                        );
                        return;
                    }
                }
            }
            _ => files.to_vec(),
        };
        let mut copied: Vec<PathBuf> = targets
            .iter()
            .filter(|t| !files.contains(t))
            .cloned()
            .collect();
        // 图片目录可能是新建的，一并刷新。
        copied.extend(folder.filter(|f| !copied.is_empty() && doc_dir.as_ref() != Some(f)));
        let snippet = paste::markdown_links_with_style(
            doc_dir.as_deref(),
            root.as_deref(),
            &targets,
            path_style,
        );
        self.insert_snippet(snippet);
        self.files_created(copied);
    }

    /// 把剪贴板中的图片 `png` 存入图片目录，在当前文档中插入 `![主名](…)` 并选中替代文字。
    ///
    /// 其他文档、尚未保存的 Markdown 文档中不能粘贴图片，提示原因。
    pub(in crate::app) fn paste_image(&mut self, png: &[u8]) {
        let dir = match self.markdown_dir() {
            Some(Some(dir)) => dir,
            Some(None) => {
                self.flash(t!("editor-paste-image-save-first"));
                return;
            }
            None => {
                self.flash(t!("editor-paste-image-markdown-only"));
                return;
            }
        };
        if !self.can_paste_into_document() {
            return;
        }

        let Some(doc) = self.editor.active().and_then(|d| d.path.clone()) else {
            return;
        };
        let Some(folder) = self.markdown_image_folder() else {
            return;
        };
        let setting = self.effective_image_name();
        let name = paste::image_name(&doc, setting, local_stamp);
        match paste::save_image(&folder, &name, png) {
            Ok(path) => {
                let root = self.editor.root().map(Path::to_path_buf);
                let path_style = self.effective_image_path_style();
                let snippet = paste::markdown_links_with_style(
                    Some(&dir),
                    root.as_deref(),
                    std::slice::from_ref(&path),
                    path_style,
                );
                self.insert_snippet(snippet);
                let mut created = vec![path];
                created.extend((folder != dir).then_some(folder));
                self.files_created(created);
            }
            Err(e) => self.notify(
                NoticeKind::Error,
                t!("editor-paste-image-save-failed", error = e.to_string()),
            ),
        }
    }

    /// 返回当前生效的图片目录原始配置：工作区设置优先于全局设置。
    pub(crate) fn effective_image_folder_setting(&self) -> Option<&str> {
        self.panels
            .project_image_folder
            .as_deref()
            .or(self.config.markdown_image_folder.as_deref())
    }

    /// 返回当前文档的图片目录（优先工作区 `.plinth/config.json`，其次全局 `markdown.imageFolder`）；
    /// 文档尚未保存时为 `None`。
    pub(in crate::app) fn markdown_image_folder(&self) -> Option<PathBuf> {
        let doc = self.editor.active()?.path.as_deref()?;
        if let Some(folder) = self.panels.project_image_folder.as_deref() {
            return Some(paste::workspace_image_folder(
                self.editor.root(),
                doc,
                folder,
            ));
        }
        let setting = self.config.markdown_image_folder.as_deref();
        Some(paste::image_folder(doc, setting))
    }

    /// 在光标处插入 `snippet`，并选中其中的占位文字（有时）。
    fn insert_snippet(&mut self, snippet: Snippet) {
        let length = snippet.text.chars().count();
        self.run(Command::Paste(snippet.text));
        if let (Some(range), Some(doc)) = (snippet.placeholder, self.editor.active()) {
            let start = doc.selection.head.saturating_sub(length);
            self.select(start + range.start, start + range.end);
        }
    }

    /// 粘贴时在磁盘上新建了文件 `paths`：更新文件树和快速打开的文件表。
    pub(in crate::app) fn files_created(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        if let Some(ws) = self.editor.workspace.as_mut() {
            ws.refresh_paths(&paths);
        }
        self.picker_touched(paths);
        self.relayout();
    }

    fn rewrite_cross_doc_paste(&mut self, src: &Path, text: String) -> String {
        let Some(dst_doc) = self.editor.active().and_then(|doc| {
            (doc.preview_kind() == Some(plinth_editor::PreviewKind::Markdown))
                .then(|| doc.path.clone())
                .flatten()
        }) else {
            return text;
        };
        let setting = self.effective_image_folder_setting().unwrap_or("");
        let copy_images_to_folder = setting.contains("${filename}")
            || setting.starts_with("./")
            || setting.starts_with(".\\");
        let dst_image_folder = self.markdown_image_folder();
        let (rewritten, created) = paste::rewrite_cross_doc_markdown(
            &text,
            src,
            &dst_doc,
            dst_image_folder.as_deref(),
            copy_images_to_folder,
            self.editor.root(),
        );
        if !created.is_empty() {
            self.files_created(created);
        }
        rewritten
    }

    fn maybe_schedule_remote_image_localization(&mut self, before: Option<(DocumentId, usize)>) {
        #[cfg(any(target_arch = "wasm32", test))]
        {
            let _ = before;
        }
        #[cfg(all(not(target_arch = "wasm32"), not(test)))]
        {
            let Some((doc_id, start)) = before else {
                return;
            };
            let Some(Some(doc_dir)) = self.markdown_dir() else {
                return;
            };
            let Some(folder) = self.markdown_image_folder() else {
                return;
            };
            let Some(doc) = self.editor.active() else {
                return;
            };
            if doc.id != doc_id {
                return;
            }
            let end = doc.selection.from();
            if end <= start {
                return;
            }
            let original = doc.text().substring(start, end);
            if !original.contains("http://") && !original.contains("https://") {
                return;
            }
            let root = self.editor.root().map(Path::to_path_buf);
            let style = self.effective_image_path_style();
            let (tx, rx) = mpsc::channel();
            self.tasks.paste_localize_rxs.push(rx);
            self.spawn_blocking_then(UserEvent::PasteImagesLocalized, move || {
                let (rewritten, created) = localize_remote_markdown_with_fetcher(
                    &original,
                    &doc_dir,
                    root.as_deref(),
                    &folder,
                    style,
                    &crate::app::import::curl_fetch_image,
                );
                let extra_dir = (!created.is_empty() && folder != doc_dir).then_some(folder);
                let _ = tx.send(PasteLocalizeResult {
                    doc_id,
                    start,
                    original,
                    rewritten,
                    created,
                    folder: extra_dir,
                });
            });
        }
    }

    pub(in crate::app) fn poll_paste_localized(&mut self) {
        let mut finished = Vec::new();
        let mut remaining = Vec::new();
        for rx in self.tasks.paste_localize_rxs.drain(..) {
            match rx.try_recv() {
                Ok(res) => finished.push(res),
                Err(mpsc::TryRecvError::Empty) => remaining.push(rx),
                Err(mpsc::TryRecvError::Disconnected) => {}
            }
        }
        self.tasks.paste_localize_rxs = remaining;
        if finished.is_empty() {
            return;
        }
        let mut changed_any = false;
        for mut res in finished {
            if res.rewritten != res.original
                && let Some(doc) = self.editor.document_mut(res.doc_id)
                && doc.edits_text()
            {
                let end = res.start + res.original.chars().count();
                if end <= doc.text().end_pos()
                    && doc.text().substring(res.start, end) == res.original
                {
                    let inserted_chars = res.rewritten.chars().count();
                    let span = end - res.start;
                    let map = |pos: usize| {
                        if pos >= end {
                            pos + inserted_chars - span
                        } else if pos >= res.start {
                            res.start + inserted_chars
                        } else {
                            pos
                        }
                    };
                    let before_sel = doc.selection;
                    let after_sel = Selection::new(map(before_sel.anchor), map(before_sel.head));
                    doc.collapse_selections();
                    doc.apply(Transaction::new(
                        vec![Change {
                            start: res.start,
                            removed: res.original,
                            inserted: res.rewritten,
                        }],
                        before_sel,
                        after_sel,
                        EditKind::Other,
                    ));
                    changed_any = true;
                }
            }
            if !res.created.is_empty() {
                if let Some(dir) = res.folder {
                    res.created.push(dir);
                }
                self.files_created(res.created);
            }
        }
        if changed_any {
            self.request_redraw();
        }
    }

    /// 粘贴到文件树中选中的目录（选中文件时为其所在的目录，没有选中时为根目录）。
    ///
    /// 剪贴板中的文件复制过去，复制在后台进行，复制大目录时界面不会停住，完成后选中最后粘贴
    /// 的一项；是在文件树里剪切的（见 [`Self::cut_entries`]）时移过去，已在该目录中的不动。
    /// 文本、图片粘贴为新文件：在该目录中打开名字输入行，填好建议的名字（文本按内容猜扩展名，
    /// 图片为 `image.png`）并选中扩展名之前的部分，按 ↩ 新建并打开。
    pub(in crate::app) fn paste_into_tree(&mut self) {
        let Some(dir) = self.editor.workspace.as_ref().map(Workspace::target_dir) else {
            return;
        };

        let files = self.clipboard_files();
        // 剪贴板里还是剪切的那些文件：移过去，只移一次。
        if !files.is_empty() && files == *self.link.shared.cut_files.borrow() {
            self.link.shared.cut_files.borrow_mut().clear();
            let moving: Vec<PathBuf> = files
                .into_iter()
                .filter(|p| p.parent() != Some(dir.as_path()))
                .collect();
            self.move_entries(&moving, &dir);
            return;
        }
        if !files.is_empty() {
            let copy = move |copying: &plinth_editor::Copying| {
                let copied = paste::copy_into(&files, &dir, copying);
                copy_outcome(copied, copying, |path, error| {
                    t!(
                        "editor-paste-failed",
                        name = display_name(path),
                        error = error.to_string()
                    )
                })
            };
            let done = |(done, failure), copying| UserEvent::Pasted(done, failure, copying);
            if let Some((done, failure)) = self.spawn_copy(copy, done) {
                self.pasted_into_tree(done, failure);
            }
            return;
        }

        if let Some(text) = self.clipboard_text().filter(|text| !text.is_empty()) {
            let name = paste::text_file_name(&dir, &text);
            self.start_pasted_entry(name, text.into_bytes());
        } else if let Some(png) = self.clipboard_png() {
            let name = paste::image_file_name(&dir);
            self.start_pasted_entry(name, png);
        } else {
            self.flash(t!("editor-paste-clipboard-empty"));
        }
    }

    /// 粘贴到文件树完成：刷新文件树，选中最后粘贴的一项 `pasted`；失败时提示原因 `failure`
    /// （失败之前粘贴好的项保留，同样显示出来）。
    pub(in crate::app) fn pasted_into_tree(
        &mut self,
        pasted: Vec<PathBuf>,
        failure: Option<String>,
    ) {
        if let Some(message) = failure {
            self.notify(NoticeKind::Error, message);
        }
        let Some(ws) = self.editor.workspace.as_mut() else {
            return;
        };
        ws.refresh();
        if let Some(last) = pasted.last() {
            ws.reveal(last);
        }
        if let Some(index) = ws.selected {
            self.scroll_tree_to(index, false);
        }
        self.picker_touched(pasted);
        self.relayout();
        self.request_redraw();
    }
}

/// 返回当前本地时间，格式为 `20261119-153012`，用于图片名中的 `${date}`。
fn local_stamp() -> String {
    let (y, mo, d, h, mi, sec) = crate::system::local_time();
    format!("{y:04}{mo:02}{d:02}-{h:02}{mi:02}{sec:02}")
}

/// 将 Markdown 文本中引用的 `http(s)://` 网络图片拉取并保存到 `folder`，改写为符合 `style` 的本地图片链接。
///
/// 跳过代码块与行内代码；单个 URL 下载失败时保留原链接；同一 URL 在一次粘贴内复用同一本地副本。
pub(crate) fn localize_remote_markdown_with_fetcher(
    text: &str,
    doc_dir: &Path,
    root: Option<&Path>,
    folder: &Path,
    style: plinth_config::ImagePathStyle,
    fetch: &dyn Fn(&str) -> Result<Vec<u8>, String>,
) -> (String, Vec<PathBuf>) {
    let mut cached: std::collections::HashMap<String, PathBuf> = std::collections::HashMap::new();
    let mut created = Vec::new();
    let mut out = String::with_capacity(text.len());
    let mut fence: Option<(char, usize)> = None;

    for line in text.split_inclusive('\n') {
        let (body, ending) = if let Some(b) = line.strip_suffix("\r\n") {
            (b, "\r\n")
        } else if let Some(b) = line.strip_suffix('\n') {
            (b, "\n")
        } else {
            (line, "")
        };

        if let Some((fc, flen)) = fence {
            out.push_str(line);
            if is_closing_fence_line(body, fc, flen) {
                fence = None;
            }
            continue;
        }
        if let Some((fc, flen)) = opening_fence_line(body) {
            fence = Some((fc, flen));
            out.push_str(line);
            continue;
        }

        let rewritten = localize_line_outside_code(
            body,
            doc_dir,
            root,
            folder,
            style,
            fetch,
            &mut cached,
            &mut created,
        );
        out.push_str(&rewritten);
        out.push_str(ending);
    }

    (out, created)
}

fn opening_fence_line(line: &str) -> Option<(char, usize)> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return None;
    }
    let ch = trimmed.chars().next()?;
    if ch != '`' && ch != '~' {
        return None;
    }
    let count = trimmed.chars().take_while(|&c| c == ch).count();
    if count < 3 {
        return None;
    }
    let rest = &trimmed[count * ch.len_utf8()..];
    if ch == '`' && rest.contains('`') {
        return None;
    }
    Some((ch, count))
}

fn is_closing_fence_line(line: &str, ch: char, min_len: usize) -> bool {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return false;
    }
    let count = trimmed.chars().take_while(|&c| c == ch).count();
    count >= min_len && trimmed[count * ch.len_utf8()..].trim().is_empty()
}

#[allow(clippy::too_many_arguments)]
fn localize_line_outside_code(
    line: &str,
    doc_dir: &Path,
    root: Option<&Path>,
    folder: &Path,
    style: plinth_config::ImagePathStyle,
    fetch: &dyn Fn(&str) -> Result<Vec<u8>, String>,
    cached: &mut std::collections::HashMap<String, PathBuf>,
    created: &mut Vec<PathBuf>,
) -> String {
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0usize;
    let mut plain_start = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        if bytes[i] == b'`' {
            let tick_len = bytes[i..].iter().take_while(|&&b| b == b'`').count();
            let search_from = i + tick_len;
            if let Some(close_rel) = find_closing_ticks(&bytes[search_from..], tick_len) {
                out.push_str(&localize_plain_images(
                    &line[plain_start..i],
                    doc_dir,
                    root,
                    folder,
                    style,
                    fetch,
                    cached,
                    created,
                ));
                let code_end = search_from + close_rel + tick_len;
                out.push_str(&line[i..code_end]);
                i = code_end;
                plain_start = code_end;
                continue;
            }
            i += tick_len;
            continue;
        }
        i += 1;
    }

    if plain_start < line.len() {
        out.push_str(&localize_plain_images(
            &line[plain_start..],
            doc_dir,
            root,
            folder,
            style,
            fetch,
            cached,
            created,
        ));
    }

    out
}

fn find_closing_ticks(bytes: &[u8], tick_len: usize) -> Option<usize> {
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            let run = bytes[i..].iter().take_while(|&&b| b == b'`').count();
            if run == tick_len {
                return Some(i);
            }
            i += run;
        } else {
            i += 1;
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn localize_plain_images(
    text: &str,
    doc_dir: &Path,
    root: Option<&Path>,
    folder: &Path,
    style: plinth_config::ImagePathStyle,
    fetch: &dyn Fn(&str) -> Result<Vec<u8>, String>,
    cached: &mut std::collections::HashMap<String, PathBuf>,
    created: &mut Vec<PathBuf>,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    let bytes = text.as_bytes();

    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            let next_len = text[i + 1..].chars().next().map_or(1, char::len_utf8);
            out.push_str(&text[i..i + 1 + next_len]);
            i += 1 + next_len;
            continue;
        }
        if bytes[i..].starts_with(b"![")
            && let Some((alt_end, paren_end)) = parse_image_link(&text[i + 1..])
        {
            let full_end = i + 1 + paren_end;
            let alt = &text[i..=i + 1 + alt_end];
            let inside = &text[i + 1 + alt_end + 2..full_end];
            if let Some(updated_inside) = rewrite_remote_image_dest(
                inside, doc_dir, root, folder, style, fetch, cached, created,
            ) {
                out.push_str(alt);
                out.push('(');
                out.push_str(&updated_inside);
                out.push(')');
            } else {
                out.push_str(&text[i..=full_end]);
            }
            i = full_end + 1;
            continue;
        }
        let ch_len = text[i..].chars().next().map_or(1, char::len_utf8);
        out.push_str(&text[i..i + ch_len]);
        i += ch_len;
    }

    out
}

fn parse_image_link(s: &str) -> Option<(usize, usize)> {
    let bytes = s.as_bytes();
    if bytes.first().copied() != Some(b'[') {
        return None;
    }
    let mut i = 1usize;
    let mut bracket_depth = 1usize;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i += 2;
            continue;
        }
        match bytes[i] {
            b'[' => bracket_depth += 1,
            b']' => {
                bracket_depth -= 1;
                if bracket_depth == 0 {
                    break;
                }
            }
            _ => {}
        }
        i += 1;
    }
    if bracket_depth != 0 || i + 1 >= bytes.len() || bytes[i + 1] != b'(' {
        return None;
    }
    let alt_end = i;
    let mut j = i + 2;
    let mut paren_depth = 1usize;
    while j < bytes.len() {
        if bytes[j] == b'\\' {
            j += 2;
            continue;
        }
        match bytes[j] {
            b'(' => paren_depth += 1,
            b')' => {
                paren_depth -= 1;
                if paren_depth == 0 {
                    return Some((alt_end, j));
                }
            }
            _ => {}
        }
        j += 1;
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn rewrite_remote_image_dest(
    inside_paren: &str,
    doc_dir: &Path,
    root: Option<&Path>,
    folder: &Path,
    style: plinth_config::ImagePathStyle,
    fetch: &dyn Fn(&str) -> Result<Vec<u8>, String>,
    cached: &mut std::collections::HashMap<String, PathBuf>,
    created: &mut Vec<PathBuf>,
) -> Option<String> {
    let lead_ws_len = inside_paren.len() - inside_paren.trim_start().len();
    let trimmed = &inside_paren[lead_ws_len..];
    if trimmed.is_empty() {
        return None;
    }
    let lead_ws = &inside_paren[..lead_ws_len];

    let (raw_url, rest_suffix) = if let Some(after_lt) = trimmed.strip_prefix('<') {
        let end = after_lt.find('>')?;
        (&after_lt[..end], &after_lt[end + 1..])
    } else {
        let end = trimmed.find(char::is_whitespace).unwrap_or(trimmed.len());
        (&trimmed[..end], &trimmed[end..])
    };

    if !raw_url.starts_with("http://") && !raw_url.starts_with("https://") {
        return None;
    }

    let saved = if let Some(existing) = cached.get(raw_url) {
        existing.clone()
    } else {
        let bytes = fetch(raw_url).ok()?;
        let filename = inferred_remote_image_name(raw_url, &bytes);
        let path = paste::save_image(folder, &filename, &bytes).ok()?;
        cached.insert(raw_url.to_owned(), path.clone());
        created.push(path.clone());
        path
    };

    let target = paste::format_link_target(Some(doc_dir), root, &saved, style);
    Some(format!("{lead_ws}{target}{rest_suffix}"))
}

fn inferred_remote_image_name(url: &str, bytes: &[u8]) -> String {
    let no_frag = url.split('#').next().unwrap_or(url);
    let no_query = no_frag.split('?').next().unwrap_or(no_frag);
    let last_seg = no_query.rsplit('/').next().unwrap_or("");
    let raw_stem = Path::new(last_seg)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    let stem: String = raw_stem
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let stem = stem.trim_matches('-');
    let stem = if stem.is_empty() {
        "remote-image"
    } else {
        stem
    };

    let url_ext = Path::new(last_seg)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .filter(|ext| {
            matches!(
                ext.as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "avif"
            )
        });
    let ext = url_ext.unwrap_or_else(|| sniff_image_ext(bytes).to_owned());
    format!("{stem}.{ext}")
}

fn sniff_image_ext(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "png"
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        "jpg"
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        "gif"
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "webp"
    } else {
        let head = std::str::from_utf8(&bytes[..bytes.len().min(256)])
            .unwrap_or("")
            .to_ascii_lowercase();
        if head.contains("<svg") { "svg" } else { "png" }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn localize_remote_markdown_downloads_dedups_and_respects_path_style_and_code() {
        let dir =
            std::env::temp_dir().join(format!("plinth-localize-remote-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("ws");
        let docs = root.join("notes");
        let assets = docs.join("assets");
        std::fs::create_dir_all(&docs).unwrap();

        let calls = std::cell::Cell::new(0usize);
        let fetcher = |url: &str| -> Result<Vec<u8>, String> {
            calls.set(calls.get() + 1);
            if url.contains("missing") {
                return Err("404".to_owned());
            }
            if url.contains("photo") {
                return Ok(vec![0xff, 0xd8, 0xff, 0xe0]);
            }
            Ok(b"\x89PNG\r\n\x1a\npng-data".to_vec())
        };

        let input = concat!(
            "![图一](https://cdn.example.com/images/hero.png \"封面\")\n",
            "![图二](https://cdn.example.com/images/hero.png)\n",
            "![写真](https://cdn.example.com/photo?size=2x)\n",
            "![失效](https://cdn.example.com/missing.png)\n",
            "`![行内](https://cdn.example.com/ignored.png)`\n",
            "```markdown\n![代码](https://cdn.example.com/ignored.png)\n```\n",
        );

        let (rewritten, created) = localize_remote_markdown_with_fetcher(
            input,
            &docs,
            Some(&root),
            &assets,
            plinth_config::ImagePathStyle::DotSlash,
            &fetcher,
        );

        // missing 失败，hero 只请求一次，photo 探测为 jpg：共 2 个创建文件、3 次拉取
        assert_eq!(calls.get(), 3);
        assert_eq!(created.len(), 2);
        assert!(
            rewritten.contains("![图一](./assets/hero.png \"封面\")"),
            "{rewritten}"
        );
        assert!(
            rewritten.contains("![图二](./assets/hero.png)"),
            "{rewritten}"
        );
        assert!(
            rewritten.contains("![写真](./assets/photo.jpg)"),
            "{rewritten}"
        );
        assert!(
            rewritten.contains("![失效](https://cdn.example.com/missing.png)"),
            "{rewritten}"
        );
        assert!(rewritten.contains("`![行内](https://cdn.example.com/ignored.png)`"));
        assert!(
            rewritten.contains("```markdown\n![代码](https://cdn.example.com/ignored.png)\n```")
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
