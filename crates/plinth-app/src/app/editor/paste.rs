//! 粘贴文件、文本和图片，以及在文件树中复制文件；剪贴板中的内容依次取文件、文本、图片。
//! 同时有文本和图片时取文本：从文档、表格中复制的内容常常同时带着一张图片。
//!
//! 编辑区：粘贴到 Markdown 文档时文件写成链接、图片写成 `![…](…)`，剪贴板中的图片先存到
//! 文档所在的目录；其他文档中文件写成路径。文件树：文件复制到选中的目录，文本和图片粘贴为
//! 新文件，先在文件树中给出建议的名字，按 `↩` 确认。

use plinth_editor::paste::{self, CopyError, Snippet};
use plinth_editor::{DocumentId, Workspace, display_name};
use plinth_i18n::t;

#[cfg(not(target_arch = "wasm32"))]
mod localize;

use super::*;
use crate::app::UserEvent;
use crate::app::preview::markdown::TableSelection;
use crate::app::workspace::copying::copy_outcome;
use crate::app::workspace::note_io;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use localize::PasteLocalizeResult;

/// Newly inserted image references from clipboard paste or file drop.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(in crate::app) struct InsertedImages<'a> {
    pub range: std::ops::Range<usize>,
    pub targets: &'a [PathBuf],
    pub created_copies: &'a [PathBuf],
    pub origin_version: u64,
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
        if self.popup().is_some_and(|p| p.filterable()) {
            if let Some(content) = self.clipboard_text()
                && let Some(popup) = self.popup_mut()
                && popup.query_field.insert(&content)
            {
                popup.sync_query();
                self.update_ime_area();
            }
            self.reset_blink();
            self.request_overlay_redraw();
            return;
        }
        if self.focus == Focus::Editor && self.start_page_shown() {
            self.open_picker();
        }
        self.clear_markdown_trigger();
        match self.focus {
            focus if focus.is_field() || self.has_seamless_popover() => {
                if let Some(content) = self.clipboard_text() {
                    self.edit_field(|field| field.insert(&content));
                }
            }
            Focus::Editor => {
                let start = self.paste_into_editor();
                self.maybe_schedule_remote_image_localization(start);
            }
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
            if let Some(doc) = self.editor.active()
                && let Some(rope) = doc.text().rope()
            {
                let from = rope.char_to_byte(doc.selection.from().min(rope.len_chars()));
                let start = rope.byte_to_char(from.saturating_sub(plan.replace_before));
                self.paste_markdown_range(start..doc.selection.to(), plan.text);
            }
        } else {
            self.run(Command::Paste(plan.text));
        }
    }

    pub(in crate::app) fn paste_text(&mut self, content: String) {
        self.prepare_markdown_command();
        if !content.is_empty() {
            self.prepare_body_input();
        }
        if self.focus == Focus::Editor && self.selected_rule().is_some() {
            self.run(Command::Paste(content));
            return;
        }
        if self.paste_fence_opener(&content) {
            return;
        }
        match self.markdown_paste_plan(&content) {
            Ok(Some(plan)) => return self.apply_paste_plan(plan),
            Err(message) => {
                self.flash(message);
                return;
            }
            Ok(None) => {}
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
        self.link.shared.cut_owners.borrow_mut().clear();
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
        *self.link.shared.cut_owners.borrow_mut() = paths
            .iter()
            .filter_map(|path| Some((path.clone(), self.workspace_folder_of(path)?)))
            .collect();
        self.flash(match paths {
            [path] => t!("editor-paste-cut-item", name = display_name(path)),
            many => t!("editor-paste-cut-items", count = many.len()),
        });
    }

    /// 粘贴到编辑区：依次尝试剪贴板中的文件、文本和图片。
    /// 需要本地化远程图片时返回实际插入起点。反向拖选表格时，原光标可能在右下角。
    fn paste_into_editor(&mut self) -> Option<(DocumentId, usize)> {
        self.prepare_markdown_command();
        let table_sel = self.active_table_selection();
        // A short row uses an overlay to locate its caret. Only actual grids
        // should trigger rectangle paste and leave a rectangle selected.
        let missing = self.selected_missing_cell().is_some();
        let files = self.clipboard_files();
        if !files.is_empty() {
            self.paste_files_at(&files, table_sel.filter(|_| !missing));
            return None;
        }
        let text = self.clipboard_text();
        if text.as_deref().is_some_and(|t| !t.is_empty()) {
            // 选区决定 URL 是否包住选中文字，在制作粘贴计划前先排除属性头。
            self.prepare_body_input();
        }
        if self.caret_in_source_drawer()
            && let Some(content) = text.as_ref().filter(|s| !s.is_empty())
        {
            self.run(Command::Paste(content.clone()));
            return None;
        }
        if let Some(code) = text.as_deref().and_then(|t| self.fenced_paste_text(t)) {
            self.run(Command::Paste(code));
            return None;
        }
        let raw_markdown = text.as_ref().is_some_and(|text| !text.is_empty())
            && self.clipboard.has_markdown_source();
        let html_table_tsv = (!raw_markdown)
            .then(|| self.clipboard.html())
            .flatten()
            .and_then(|html| plinth_preview::markdown::from_html::html_table_tsv(&html));
        if let Some(sel) = table_sel.as_ref()
            && !raw_markdown
            && let Some(tsv) = html_table_tsv.as_deref().or_else(|| {
                text.as_deref()
                    .filter(|t| !t.is_empty() && (!missing || t.contains('\t')))
            })
        {
            // 失败时也不应回落到普通光标粘贴。
            self.paste_into_table_selection(sel.clone(), tsv);
            return None;
        }
        let rectangle = table_sel.filter(|_| !missing);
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
            return None;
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
                self.markdown_html_paste_plan(text.as_deref().unwrap_or_default())
            });
        let doc_before = self.editor.active().map(|d| (d.id, d.selection.from()));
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
            if let Some(sel) = rectangle {
                return self.replace_table_selection(sel, &plan.text, None);
            }
            let before = adjusted_start(self, plan.replace_before);
            self.apply_paste_plan(plan);
            return before;
        } else if let Some(mut text) = text.filter(|text| !text.is_empty()) {
            if let Some(src) = copy_src.as_deref() {
                text = self.rewrite_cross_doc_paste(src, text);
            }
            if let Some(sel) = rectangle {
                return self.replace_table_selection(sel, &text, None);
            }
            let mut before = doc_before;
            if raw_markdown {
                if let Some(plan) = self.markdown_raw_list_paste_plan(&text) {
                    before = adjusted_start(self, plan.replace_before);
                    self.apply_paste_plan(plan);
                } else {
                    self.run(Command::Paste(text));
                }
                return before;
            } else if prefer_plain {
                self.run(Command::Paste(text));
            } else {
                self.paste_text(text);
            }
        } else if let Some(image) = self.clipboard.image() {
            let thumbnail = image.thumbnail();
            if let Some(png) = image.into_png() {
                self.paste_image_at(&png, rectangle, thumbnail);
            }
        }
        None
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
        self.paste_files_at(files, None);
    }

    fn paste_files_at(&mut self, files: &[PathBuf], rectangle: Option<TableSelection>) {
        if !self.can_paste_into_document() {
            return;
        }
        let Some(doc_dir) = self.markdown_dir() else {
            let paths: Vec<_> = files.iter().map(|p| p.to_string_lossy()).collect();
            self.run(Command::Paste(paths.join("\n")));
            return;
        };

        // 原地引用的附件不会经过复制。先验证整批路径，再复制图片或替换选区。
        if rectangle.is_some()
            && let Some(path) = files.iter().find(|path| {
                !plinth_backend::fs::metadata(path).is_ok_and(|meta| {
                    meta.is_file() || (meta.is_dir() && !paste::is_markdown_image(path))
                })
            })
        {
            self.notify(
                NoticeKind::Error,
                t!("editor-reading-failed", name = display_name(path)),
            );
            return;
        }
        let root = self.active_folder().map(Path::to_path_buf);
        let folder = self.markdown_image_folder();
        let policy = doc_dir
            .as_deref()
            .zip(folder.as_deref())
            .map(|(dir, into)| self.image_copy_policy(dir, into))
            .filter(|policy| {
                files
                    .iter()
                    .any(|p| paste::is_markdown_image(p) && policy.needs_copy(p))
            });
        let (targets, created_copies) = match policy {
            Some(policy) => {
                let folder = policy.into;
                let _lock = match self.lock_image_folder(folder) {
                    Ok(lock) => lock,
                    Err(error) => {
                        self.notify(NoticeKind::Warning, error);
                        return;
                    }
                };
                let name = self
                    .effective_image_name()
                    .filter(|n| !n.trim().is_empty())
                    .and_then(|n| {
                        let doc = self.editor.active()?.path.as_deref()?;
                        Some(paste::image_name(doc, Some(n), local_stamp))
                    });
                match policy.bring_named_files_tracked(files, name.as_deref()) {
                    Ok(entries) => {
                        let mut targets = Vec::with_capacity(entries.len());
                        let mut created_copies = Vec::new();
                        for (path, copied) in entries {
                            if copied {
                                created_copies.push(path.clone());
                            }
                            targets.push(path);
                        }
                        (targets, created_copies)
                    }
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
            _ => (files.to_vec(), Vec::new()),
        };
        let mut copied = created_copies.clone();
        // 图片目录可能是新建的，一并刷新。
        copied.extend(folder.filter(|f| !copied.is_empty() && doc_dir.as_ref() != Some(f)));
        if let Some(sel) = rectangle {
            self.insert_table_links(sel, doc_dir.as_deref(), &targets);
            self.files_created(copied);
            return;
        }
        let snippet = paste::inserted_links(
            doc_dir.as_deref(),
            root.as_deref(),
            &targets,
            self.image_link_options(),
        );
        self.insert_snippet(snippet, &targets, &created_copies);
        self.files_created(copied);
    }

    pub(in crate::app) fn image_link_options(&self) -> paste::ImageLinkOptions {
        paste::ImageLinkOptions {
            style: self.effective_image_path_style(),
            escape_url: self.effective_image_escape_url(),
            html: self.config.markdown_image_html == Some(true),
            empty_alt: self.config.markdown_image_empty_alt == Some(true),
        }
    }

    /// Hold clipboard pixels in memory until the user confirms the name.
    ///
    /// 其他文档、尚未保存的 Markdown 文档中不能粘贴图片，提示原因。
    pub(in crate::app) fn paste_image(&mut self, png: &[u8]) {
        self.paste_image_at(png, None, None);
    }

    fn paste_image_at(
        &mut self,
        png: &[u8],
        rectangle: Option<TableSelection>,
        thumbnail: Option<plinth_preview::image::Pixels>,
    ) {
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

        let Some(doc) = self.editor.active() else {
            return;
        };
        let Some(document) = doc.path.as_ref() else {
            return;
        };
        let Some(folder) = self.markdown_image_folder() else {
            return;
        };
        let name = paste::image_name(document, self.effective_image_name(), local_stamp);
        if self.config.markdown_ask_image_name == Some(true) {
            let mut field = TextField::default();
            field.set_text(name.strip_suffix(".png").unwrap_or(&name));
            field.select_all();
            self.open_prompt(
                PromptKind::ImageName {
                    png: png.into(),
                    doc_id: doc.id,
                    revision: doc.revision,
                    selection: doc.selection,
                    table_selection: rectangle.map(Box::new),
                    document: document.clone(),
                    folder,
                },
                field,
            );
            return;
        }
        self.insert_clipboard_image(dir, folder, &name, png, rectangle, thumbnail);
    }

    pub(super) fn confirm_image_name(&mut self, kind: PromptKind, mut field: TextField) {
        let PromptKind::ImageName {
            ref png,
            doc_id,
            revision,
            selection,
            ref table_selection,
            ref document,
            ref folder,
        } = kind
        else {
            return;
        };
        let input = field.text().trim();
        let stem = input
            .strip_suffix(".png")
            .or_else(|| input.strip_suffix(".PNG"))
            .unwrap_or(input)
            .trim();
        if stem.is_empty()
            || stem.ends_with('.')
            || stem.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
            || stem.contains(char::is_control)
        {
            self.flash(t!("editor-image-prompt-invalid"));
            field.select_all();
            self.open_prompt(kind, field);
            return;
        }
        if !self.editor.active().is_some_and(|doc| {
            doc.id == doc_id
                && doc.path.as_ref() == Some(document)
                && doc.revision == revision
                && doc.selection == selection
        }) || self.markdown_image_folder().as_ref() != Some(folder)
            || table_selection
                .as_deref()
                .is_some_and(|sel| self.active_table_selection().as_ref() != Some(sel))
        {
            self.flash(t!("editor-image-prompt-stale"));
            return;
        }
        if self.can_paste_into_document()
            && let Some(Some(dir)) = self.markdown_dir()
        {
            self.insert_clipboard_image(
                dir,
                folder.clone(),
                &format!("{stem}.png"),
                png,
                table_selection.as_deref().cloned(),
                None,
            );
        }
    }

    fn insert_clipboard_image(
        &mut self,
        dir: PathBuf,
        folder: PathBuf,
        name: &str,
        png: &[u8],
        rectangle: Option<TableSelection>,
        thumbnail: Option<plinth_preview::image::Pixels>,
    ) {
        let result = self.lock_image_folder(&folder).and_then(|_lock| {
            paste::save_image(&folder, name, png)
                .map_err(|e| t!("editor-paste-image-save-failed", error = e.to_string()))
        });
        match result {
            Ok(path) => {
                if self.markdown_shown_area().is_some() {
                    self.stage_paste(&path, png, thumbnail);
                }
                if let Some(sel) = rectangle {
                    self.insert_table_links(sel, Some(&dir), std::slice::from_ref(&path));
                    let mut created = vec![path];
                    created.extend((folder != dir).then_some(folder));
                    self.files_created(created);
                    return;
                }
                let snippet = paste::inserted_links(
                    Some(&dir),
                    self.active_folder(),
                    std::slice::from_ref(&path),
                    self.image_link_options(),
                );
                self.insert_snippet(
                    snippet,
                    std::slice::from_ref(&path),
                    std::slice::from_ref(&path),
                );
                let mut created = vec![path];
                created.extend((folder != dir).then_some(folder));
                self.files_created(created);
            }
            Err(message) => self.notify(NoticeKind::Error, message),
        }
    }

    /// 返回当前文档的图片目录（优先工作区 `.plinth/config.json`，其次全局 `markdown.imageFolder`）；
    /// 文档尚未保存时为 `None`。
    pub(in crate::app) fn markdown_image_folder(&self) -> Option<PathBuf> {
        let doc = self.editor.active()?.path.as_deref()?;
        let (location, path) = self.image_destination();
        Some(location.resolve(self.active_folder(), doc, &expand_folder_date(path)))
    }

    fn image_copy_policy<'a>(
        &'a self,
        dir: &'a Path,
        into: &'a Path,
    ) -> paste::ImageCopyPolicy<'a> {
        paste::ImageCopyPolicy {
            home: self.active_folder().unwrap_or(dir),
            into,
            action: self.effective_image_insert_action(),
        }
    }

    fn image_boundary(&self) -> Option<&Path> {
        if !self.image_workspace_override()
            && self.image_destination().0 == paste::ImageLocation::Custom
        {
            return None;
        }
        let dir = self.editor.active()?.path.as_deref()?.parent()?;
        self.active_folder()
            .filter(|root| self.image_workspace_override() || dir.starts_with(root))
            .or(Some(dir))
    }

    fn image_folder_allowed(&self, folder: &Path) -> bool {
        paste::image_folder_allowed(self.image_boundary(), folder)
    }

    pub(in crate::app) fn lock_image_folder(
        &self,
        folder: &Path,
    ) -> Result<Option<plinth_config::WorkspaceLock>, String> {
        if !self.image_folder_allowed(folder) {
            return Err(t!("editor-image-folder-unsafe").to_owned());
        }
        let owner = self.workspace_folder_of(folder);
        let lock = note_io::acquire_workspace_write_lock(owner.as_deref())?;
        if !self.image_folder_allowed(folder) || self.workspace_folder_of(folder) != owner {
            return Err(t!("editor-image-folder-unsafe").to_owned());
        }
        Ok(lock)
    }

    /// 表格选区按单元格范围替换，不能先删选区再从普通光标插入。
    fn insert_table_links(&mut self, sel: TableSelection, dir: Option<&Path>, targets: &[PathBuf]) {
        let snippet = paste::inserted_links(
            dir,
            self.active_folder(),
            targets,
            self.image_link_options(),
        );
        let _ = self.replace_table_selection(sel, &snippet.text, snippet.placeholder);
    }

    /// 在光标处插入 `snippet`，并选中其中的占位文字（有时）。
    fn insert_snippet(
        &mut self,
        snippet: Snippet,
        targets: &[PathBuf],
        created_copies: &[PathBuf],
    ) {
        let length = snippet.text.chars().count();
        let before = (self.config.markdown_image_upload == Some(true))
            .then(|| {
                self.editor
                    .active()
                    .map(|doc| (doc.id, doc.revision, snippet.text.clone()))
            })
            .flatten();
        self.run(Command::Paste(snippet.text));
        if let Some((id, revision, raw)) = before
            && let Some(doc) = self.editor.active()
            && doc.id == id
            && doc.revision != revision
            && doc.extra_selections().is_empty()
            && let Some(rope) = doc.text().rope()
            && let Some(start) = doc.selection.head.checked_sub(length)
            && rope
                .get_slice(start..doc.selection.head)
                .is_some_and(|s| s == raw.as_str())
        {
            let inserted = InsertedImages {
                range: rope.char_to_byte(start)..rope.char_to_byte(doc.selection.head),
                targets,
                created_copies,
                origin_version: doc.history.version(),
            };
            self.inserted_images(inserted);
        }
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
        let folder = self.markdown_image_folder();
        let policy = dst_doc
            .parent()
            .zip(folder.as_deref())
            .map(|(dir, into)| self.image_copy_policy(dir, into));
        // A paste containing only references must not need a writable attachment folder.
        let mut lock = None;
        let (rewritten, created) =
            paste::rewrite_cross_doc_markdown(&text, src, &dst_doc, policy, |folder| {
                lock.get_or_insert_with(|| self.lock_image_folder(folder))
                    .is_ok()
            });
        if let Some(Err(error)) = lock.take() {
            self.notify(NoticeKind::Warning, error);
        }
        if !created.is_empty() {
            self.files_created(created);
        }
        rewritten
    }

    #[cfg(any(test, target_arch = "wasm32"))]
    fn maybe_schedule_remote_image_localization(&mut self, _: Option<(DocumentId, usize)>) {}

    #[cfg(target_arch = "wasm32")]
    pub(in crate::app) fn poll_paste_localized(&mut self) {}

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
            let owners = self.link.shared.cut_owners.take();
            self.move_entries_from(&moving, &dir, &owners);
            return;
        }
        if !files.is_empty() {
            let Some(owner) = self.workspace_folder_of(&dir) else {
                return;
            };
            let queue_root = owner.clone();
            let copy = move |copying: &plinth_editor::Copying| {
                let _lock = match note_io::acquire_workspace_write_lock_wait(Some(&owner), copying)
                {
                    Ok(lock) => lock,
                    Err(_) if copying.is_cancelled() => return (Vec::new(), None),
                    Err(error) => return (Vec::new(), Some(error)),
                };
                let copied = paste::copy_into(&files, &dir, copying);
                copy_outcome(copied, copying, |path, error| {
                    t!(
                        "editor-paste-failed",
                        name = display_name(path),
                        error = error.to_string()
                    )
                })
            };
            let done = |(done, failure), copying| {
                UserEvent::WorkspaceTransfer(crate::app::WorkspaceTransferEvent::Pasted(
                    done, failure, copying,
                ))
            };
            if let Some((done, failure)) = self.spawn_copy_for(queue_root, copy, done) {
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

/// Folder names are stable for a calendar day, even across paste prompts.
pub(in crate::app) fn expand_folder_date(path: &str) -> std::borrow::Cow<'_, str> {
    if !path.contains("${date}") {
        return path.into();
    }
    let (year, month, day, ..) = crate::system::local_time();
    path.replace("${date}", &format!("{year:04}{month:02}{day:02}"))
        .into()
}

/// 返回当前本地时间，格式为 `20261119-153012`，用于图片名中的 `${date}`。
pub(in crate::app) fn local_stamp() -> String {
    let (y, mo, d, h, mi, sec) = crate::system::local_time();
    format!("{y:04}{mo:02}{d:02}-{h:02}{mi:02}{sec:02}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::snapshot::{blank_app, sample_folder};
    use plinth_config::ImageInsertAction;
    use std::fs;

    #[test]
    fn picked_images_keep_extensions_and_never_replace_previous_copies() {
        let root = sample_folder("picked-image-template");
        let doc = root.join("Trip.md");
        let src = root.join("source.jpg");
        fs::write(&doc, "").unwrap();
        fs::write(&src, b"original").unwrap();
        let mut app = blank_app(false);
        app.open_path(&doc);
        app.config.markdown_image_folder = Some("images/${filename}/${date}".into());
        app.config.markdown_image_name = Some("photo-${filename}".into());
        app.config.markdown_image_insert_action = Some(ImageInsertAction::CopyAlways);
        let folder = app.markdown_image_folder().unwrap();
        let date = folder.file_name().unwrap().to_str().unwrap();
        assert!(date.len() == 8 && date.bytes().all(|b| b.is_ascii_digit()));
        app.insert_picked_file(&src);
        fs::write(&src, b"second").unwrap();
        app.insert_picked_file(&src);
        assert_eq!(
            fs::read(folder.join("photo-Trip.jpg")).unwrap(),
            b"original"
        );
        assert_eq!(
            fs::read(folder.join("photo-Trip-1.jpg")).unwrap(),
            b"second"
        );
        assert_eq!(fs::read(src).unwrap(), b"second");
    }

    #[test]
    fn cross_note_copy_follows_policy_for_both_global_and_workspace_subfolders() {
        let root = sample_folder("cross-note-policy");
        let src = root.join("inbox/post.md");
        let dst = root.join("notes/Trip.md");
        fs::create_dir_all(src.parent().unwrap()).unwrap();
        fs::create_dir_all(dst.parent().unwrap()).unwrap();
        fs::write(&src, "").unwrap();
        fs::write(&dst, "").unwrap();
        let image = src.with_file_name("existing.png");
        fs::write(&image, b"original").unwrap();
        let mut app = blank_app(false);
        app.open_path(&root);
        app.open_path(&dst);
        let input = "![img](existing.png)";
        for name in ["assets", "${filename}.assets"] {
            for project in [false, true] {
                let loc = paste::ImageLocation::DocumentFolder;
                app.config.markdown_image_folder = loc.setting(name, false);
                app.panels.project_image_folder = project.then(|| loc.setting(name, true).unwrap());
                let folder = app.markdown_image_folder().unwrap();
                for action in [ImageInsertAction::CopyExternal, ImageInsertAction::KeepPath] {
                    app.config.markdown_image_insert_action = Some(action);
                    assert_eq!(
                        app.rewrite_cross_doc_paste(&src, input.into()),
                        "![img](../inbox/existing.png)"
                    );
                    assert!(!folder.join("existing.png").exists());
                }
                app.config.markdown_image_insert_action = Some(ImageInsertAction::CopyAlways);
                let rewritten = app.rewrite_cross_doc_paste(&src, input.into());
                assert_eq!(
                    rewritten,
                    format!(
                        "![img]({}/existing.png)",
                        name.replace("${filename}", "Trip")
                    )
                );
                let copy = folder.join("existing.png");
                assert_eq!(fs::read(&copy).unwrap(), b"original");
                fs::remove_file(copy).unwrap();
            }
        }
        assert_eq!(fs::read(image).unwrap(), b"original");
    }
}
