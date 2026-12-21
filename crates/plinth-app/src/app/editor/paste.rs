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

#[cfg(not(target_arch = "wasm32"))]
mod localize;

use super::*;
use crate::app::UserEvent;
use crate::app::workspace::copying::copy_outcome;
use crate::app::workspace::note_io;
#[cfg(all(not(target_arch = "wasm32"), not(test)))]
use localize::localize_remote_markdown_with_options;

pub(crate) struct PasteLocalizeResult {
    doc_id: DocumentId,
    revision: u64,
    document: PathBuf,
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

    pub(in crate::app) fn paste_text(&mut self, content: String) {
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
    pub(super) fn paste_into_editor(&mut self) {
        let table_sel = self.active_table_selection();
        // A short row uses an overlay to locate its caret. Only actual grids
        // should trigger rectangle paste and leave a rectangle selected.
        let missing = self.selected_missing_cell().is_some();
        let files = self.clipboard_files();
        if !files.is_empty() {
            if let Some(sel) = table_sel.filter(|_| !missing) {
                let _ = self.clear_table_selection(sel);
            }
            self.paste_files(&files);
            return;
        }
        let text = self.clipboard_text();
        if self.caret_in_source_drawer()
            && let Some(content) = text.as_ref().filter(|s| !s.is_empty())
        {
            self.run(Command::Paste(content.clone()));
            return;
        }
        let raw_markdown = text.as_ref().is_some_and(|text| !text.is_empty())
            && self.clipboard.has_markdown_source();
        let html_table_tsv = (!raw_markdown)
            .then(|| self.clipboard.html())
            .flatten()
            .and_then(|html| plinth_preview::markdown::from_html::html_table_tsv(&html));
        if let Some(sel) = table_sel {
            if !raw_markdown
                && let Some(tsv) = html_table_tsv.as_deref().or_else(|| {
                    text.as_deref()
                        .filter(|t| !t.is_empty() && (!missing || t.contains('\t')))
                })
                && self.paste_into_table_selection(sel.clone(), tsv)
            {
                return;
            }
            if !missing {
                let _ = self.clear_table_selection(sel);
            }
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
            let before = adjusted_start(self, plan.replace_before);
            self.apply_paste_plan(plan);
            if self.effective_image_localize_remote() {
                self.maybe_schedule_remote_image_localization(before);
            }
        } else if let Some(mut text) = text.filter(|text| !text.is_empty()) {
            if let Some(src) = copy_src.as_deref() {
                text = self.rewrite_cross_doc_paste(src, text);
            }
            let mut before = doc_before;
            if raw_markdown {
                if let Some(plan) = self.markdown_raw_list_paste_plan(&text) {
                    before = adjusted_start(self, plan.replace_before);
                    self.apply_paste_plan(plan);
                } else {
                    self.run(Command::Paste(text));
                }
                if self.effective_image_localize_remote() {
                    self.maybe_schedule_remote_image_localization(before);
                }
            } else if prefer_plain {
                self.run(Command::Paste(text));
            } else {
                self.paste_text(text);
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

        let root = self.active_folder().map(Path::to_path_buf);
        let folder = self.markdown_image_folder();
        let insert_action = self.effective_image_insert_action();
        let targets = match (&doc_dir, &folder) {
            (Some(dir), Some(folder)) => {
                let copying = insert_action != plinth_config::ImageInsertAction::KeepPath
                    && files.iter().any(|p| paste::is_markdown_image(p));
                if copying && !self.image_folder_allowed(folder) {
                    self.notify(
                        NoticeKind::Warning,
                        t!("editor-image-folder-unsafe").to_owned(),
                    );
                    return;
                }
                let owner = self.workspace_folder_of(folder).filter(|_| copying);
                let _lock = match note_io::acquire_workspace_write_lock(owner.as_deref()) {
                    Ok(lock) => lock,
                    Err(error) => {
                        self.notify(NoticeKind::Warning, error);
                        return;
                    }
                };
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
        let snippet = paste::inserted_links(
            doc_dir.as_deref(),
            root.as_deref(),
            &targets,
            self.image_link_options(),
        );
        self.insert_snippet(snippet);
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
                    document: document.clone(),
                    folder,
                },
                field,
            );
            return;
        }
        self.insert_clipboard_image(dir, folder, &name, png);
    }

    pub(super) fn confirm_image_name(&mut self, kind: PromptKind, mut field: TextField) {
        let PromptKind::ImageName {
            ref png,
            doc_id,
            revision,
            selection,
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
        {
            self.flash(t!("editor-image-prompt-stale"));
            return;
        }
        if self.can_paste_into_document()
            && let Some(Some(dir)) = self.markdown_dir()
        {
            self.insert_clipboard_image(dir, folder.clone(), &format!("{stem}.png"), png);
        }
    }

    fn insert_clipboard_image(&mut self, dir: PathBuf, folder: PathBuf, name: &str, png: &[u8]) {
        if !self.image_folder_allowed(&folder) {
            self.notify(
                NoticeKind::Warning,
                t!("editor-image-folder-unsafe").to_owned(),
            );
            return;
        }
        let owner = self.workspace_folder_of(&folder);
        match note_io::with_write_locks(owner.as_deref(), || paste::save_image(&folder, name, png))
        {
            Ok(path) => {
                let snippet = paste::inserted_links(
                    Some(&dir),
                    self.active_folder(),
                    std::slice::from_ref(&path),
                    self.image_link_options(),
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
        let (location, path) = self.image_destination();
        Some(location.resolve(self.active_folder(), doc, path))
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
        self.image_boundary()
            .is_none_or(|root| image_folder_inside(root, folder))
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
        let copy_images_to_folder = self.effective_image_insert_action()
            == plinth_config::ImageInsertAction::CopyAlways
            || setting.contains("${filename}")
            || setting.starts_with("./")
            || setting.starts_with(".\\");
        let dst_image_folder = self
            .markdown_image_folder()
            .filter(|_| {
                self.effective_image_insert_action() != plinth_config::ImageInsertAction::KeepPath
            })
            .filter(|path| self.image_folder_allowed(path));
        let owner = dst_image_folder
            .as_deref()
            .and_then(|folder| self.workspace_folder_of(folder));
        let lock = note_io::acquire_workspace_write_lock(owner.as_deref());
        if let Err(error) = &lock {
            self.notify(NoticeKind::Warning, error.clone());
        }
        let (rewritten, created) = paste::rewrite_cross_doc_markdown(
            &text,
            src,
            &dst_doc,
            dst_image_folder.as_deref().filter(|_| lock.is_ok()),
            copy_images_to_folder,
            self.active_folder(),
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
            if !original
                .as_bytes()
                .windows(7)
                .any(|w| w.eq_ignore_ascii_case(b"http://"))
                && !original
                    .as_bytes()
                    .windows(8)
                    .any(|w| w.eq_ignore_ascii_case(b"https://"))
            {
                return;
            }
            let Some(document) = doc.path.clone() else {
                return;
            };
            let revision = doc.revision;
            if !self.image_folder_allowed(&folder) {
                self.notify(
                    NoticeKind::Warning,
                    t!("editor-image-folder-unsafe").to_owned(),
                );
                return;
            }
            let boundary = self.image_boundary().map(Path::to_path_buf);
            let name = self
                .effective_image_name()
                .filter(|n| !n.trim().is_empty())
                .map(|template| paste::image_name(&document, Some(template), local_stamp));
            let root = self.active_folder().map(Path::to_path_buf);
            let style = self.effective_image_path_style();
            let escape_url = self.effective_image_escape_url();
            let (tx, rx) = mpsc::channel();
            let owner = self.workspace_folder_of(&folder);
            self.tasks.paste_localize_rxs.push(rx);
            self.spawn_blocking_then(UserEvent::PasteImagesLocalized, move || {
                let (rewritten, created) = localize_remote_markdown_with_options(
                    &original,
                    &doc_dir,
                    root.as_deref(),
                    localize::Destination {
                        folder: &folder,
                        owner: owner.as_deref(),
                        boundary: boundary.as_deref(),
                        name: name.as_deref().and_then(|s| s.strip_suffix(".png")),
                    },
                    style,
                    escape_url,
                    &crate::app::import::curl_fetch_image,
                );
                let extra_dir = (!created.is_empty() && folder != doc_dir).then_some(folder);
                let _ = tx.send(PasteLocalizeResult {
                    doc_id,
                    revision,
                    document,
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
                && self.effective_image_localize_remote()
                && let Some(doc) = self.editor.document_mut(res.doc_id)
                && doc.path.as_ref() == Some(&res.document)
                && doc.revision == res.revision
                && doc.edits_text()
                && doc.edit_blocked(&Command::Paste(String::new())).is_none()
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
            let owners = self.link.shared.cut_owners.take();
            self.move_entries_from(&moving, &dir, &owners);
            return;
        }
        if !files.is_empty() {
            let Some(owner) = self.workspace_folder_of(&dir) else {
                return;
            };
            let copy = move |copying: &plinth_editor::Copying| {
                let _lock = match note_io::acquire_workspace_write_lock(Some(&owner)) {
                    Ok(lock) => lock,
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

/// Resolve the deepest existing ancestor before creating any missing subdirectories.
pub(in crate::app) fn image_folder_inside(root: &Path, folder: &Path) -> bool {
    let Ok(root) = plinth_config::files::canonicalize(root) else {
        return false;
    };
    let mut ancestor = folder;
    loop {
        match plinth_backend::fs::symlink_metadata(ancestor) {
            Ok(_) => {
                return plinth_config::files::canonicalize(ancestor)
                    .is_ok_and(|real| real.starts_with(&root));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if ancestor.file_name().is_none() {
                    return false;
                }
                let Some(parent) = ancestor.parent() else {
                    return false;
                };
                ancestor = parent;
            }
            Err(_) => return false,
        }
    }
}

/// 返回当前本地时间，格式为 `20261119-153012`，用于图片名中的 `${date}`。
pub(in crate::app) fn local_stamp() -> String {
    let (y, mo, d, h, mi, sec) = crate::system::local_time();
    format!("{y:04}{mo:02}{d:02}-{h:02}{mi:02}{sec:02}")
}
