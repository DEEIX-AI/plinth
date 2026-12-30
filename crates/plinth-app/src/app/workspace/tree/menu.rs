//! 文件树右键菜单：当前目标的菜单项、文案和命令执行。

use plinth_i18n::t;

use super::*;
use crate::app::input::context_menu::{MenuCommand, MenuEntry, tree_menu, tree_selection_menu};

impl App {
    /// 返回右键点中文件树时的菜单项；`path` 为 `None` 时作用于根目录。
    pub(in crate::app) fn tree_menu_entries(&mut self, path: Option<&Path>) -> Vec<MenuEntry> {
        let has_workspace = self.editor.workspace.is_some();
        let mut menu = self.raw_tree_menu_entries(path);
        if !has_workspace {
            disable_workspace_only_tree_entries(&mut menu);
        }
        menu
    }

    fn raw_tree_menu_entries(&mut self, path: Option<&Path>) -> Vec<MenuEntry> {
        if self.tree_rows_visible()
            && path.is_some()
            && self.sidebar_tree().is_some_and(|w| w.multi_selected())
        {
            let mut menu = tree_selection_menu(self.tree_selected_files().len());
            if !cfg!(target_arch = "wasm32") && self.tree_selected_markdown_files().len() >= 2 {
                let insert_at = menu
                    .iter()
                    .position(|entry| matches!(entry, MenuEntry::Separator))
                    .unwrap_or(menu.len());
                menu.insert(
                    insert_at,
                    MenuEntry::Item(MenuCommand::TreeMergeNotes, true),
                );
            }
            return menu;
        }

        // 目录自己的一行和空白处一样：不能改名、剪切、删除。
        let folder = path.filter(|p| self.sidebar_tree().is_some_and(|ws| ws.is_folder_row(p)));
        let kind = path.filter(|_| folder.is_none()).and_then(|p| {
            let ws = self.sidebar_tree()?;
            ws.row_of(p).map(|i| ws.rows()[i].kind).or_else(|| {
                ws.folder_of(p)
                    .is_some_and(|f| f != p)
                    .then(|| plinth_backend::fs::metadata(p).ok())
                    .flatten()
                    .map(|m| {
                        if m.is_dir() {
                            EntryKind::Dir
                        } else {
                            EntryKind::File
                        }
                    })
            })
        });
        let can_paste = self.can_paste_into_tree();
        // 独立文档窗口的父目录树不注册为工作区，不提供会写入会话的置顶项。
        let pinned = kind.and_then(|_| {
            self.editor
                .workspace
                .as_ref()
                .map(|_| path.is_some_and(|p| self.is_note_pinned(p)))
        });
        if self.notebook_sidebar()
            && self.effective_tree_menu_style() == plinth_config::TreeMenuStyle::NoteFirst
            && kind == Some(EntryKind::File)
        {
            let is_image_or_svg = path.is_some_and(|p| {
                plinth_preview::image::is_image(p) || plinth_preview::image::is_svg(p)
            });
            let can_export = !cfg!(target_arch = "wasm32")
                && !is_image_or_svg
                && path.is_some_and(plinth_preview::markdown::is_markdown);
            return notebook_note_first_file_menu(NoteFirstFileMenu {
                can_paste,
                is_image_or_svg,
                can_export,
                pinned,
            });
        }
        let mut menu = if self.notebook_sidebar() {
            notebook_tree_menu(kind, can_paste, pinned)
        } else {
            tree_menu(kind, can_paste)
        };
        if kind.is_none() {
            menu.extend(self.folder_items(folder));
        }
        Self::extend_desktop_tree_menu(&mut menu, kind);
        if !cfg!(target_arch = "wasm32") {
            if kind == Some(EntryKind::File) {
                let standalone_at = menu
                    .iter()
                    .position(|e| matches!(e, MenuEntry::Item(MenuCommand::OpenInNewTab, _)))
                    .map_or(0, |i| i + 1);
                menu.insert(
                    standalone_at,
                    MenuEntry::Item(MenuCommand::OpenInStandaloneWindow, true),
                );
            }
            if kind == Some(EntryKind::File)
                && path.is_some_and(|p| {
                    plinth_preview::image::is_image(p) || plinth_preview::image::is_svg(p)
                })
            {
                menu.push(MenuEntry::Item(MenuCommand::CopyImagePixels, true));
            }
            let default_pos = if kind == Some(EntryKind::File) {
                menu.iter()
                    .position(|e| matches!(e, MenuEntry::Item(MenuCommand::OpenInNewWindow, _)))
                    .map_or(menu.len(), |i| i + 1)
            } else {
                let pin_offset = if self.notebook_sidebar() && pinned.is_some() {
                    2
                } else {
                    0
                };
                pin_offset
                    + if self.notebook_sidebar() && kind.is_none() {
                        4
                    } else {
                        3
                    }
            };
            menu.insert(
                default_pos.min(menu.len()),
                MenuEntry::Item(MenuCommand::OpenDefaultApp, true),
            );
        }
        menu
    }

    /// 返回文件树菜单里的「复制路径」文案。
    pub(in crate::app) fn tree_copy_path_label(&self) -> &'static str {
        if self.notebook_sidebar() {
            t!("menu-copy-file-path")
        } else {
            MenuCommand::CopyPath.label()
        }
    }

    /// 执行文件树菜单中的命令 `command`；`path` 为右键点中的项，`None` 表示根目录。
    pub(in crate::app) fn run_tree_command(&mut self, command: MenuCommand, path: Option<PathBuf>) {
        let Some(root) = self.sidebar_root().map(Path::to_path_buf) else {
            return;
        };
        let target = path.clone().unwrap_or_else(|| root.clone());

        // 选中了多项时（菜单只有这几项）作用于选中的各项。
        if self.tree_rows_visible()
            && path.is_some()
            && self.sidebar_tree().is_some_and(|w| w.multi_selected())
        {
            let selection = self.sidebar_tree().map(|w| w.selection());
            let selection = selection.unwrap_or_default();
            match command {
                MenuCommand::OpenFiles => self.open_tree_selection(),
                MenuCommand::TreeMergeNotes => self.merge_selected_notes(),
                MenuCommand::CompareFiles => {
                    if let [left, right] = &self.tree_selected_files()[..] {
                        self.compare_files(left, right);
                    }
                }
                MenuCommand::Cut => self.cut_entries(&self.tree_targets()),
                MenuCommand::Copy => {
                    self.copy_entries(&self.tree_targets());
                }
                MenuCommand::Delete => self.ask_delete_all(self.tree_targets(), false),
                MenuCommand::CopyPath => self.copy_paths(&selection, false),
                MenuCommand::CopyRelativePath => self.copy_paths(&selection, true),
                _ => {}
            }
            return;
        }

        match command {
            MenuCommand::OpenInNewTab => {
                self.open_file_with(&target, OpenTabOptions::NEW_TAB);
            }
            MenuCommand::TreePinNote(pin) => self.set_note_pinned(&target, pin),
            MenuCommand::TreeOpenSplitRight => {
                self.panes.dropped_into = None;
                self.open_dropped_in_split(
                    &target,
                    self.editor.panes.focused,
                    (plinth_editor::panes::Axis::Row, false),
                );
                self.panes.dropped_into = None;
            }
            MenuCommand::TreeOpenSplitDown | MenuCommand::SplitDown => {
                self.panes.dropped_into = None;
                self.open_dropped_in_split(
                    &target,
                    self.editor.panes.focused,
                    (plinth_editor::panes::Axis::Column, false),
                );
                self.panes.dropped_into = None;
            }
            MenuCommand::TreeCopyNoteLink => {
                let name = target
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or_default();
                let stem = crate::app::lifecycle::window::strip_markdown_ext(name);
                if !stem.is_empty() {
                    self.set_clipboard(format!("[[{stem}]]"), false);
                }
            }
            MenuCommand::CopyMarkdown => {
                if let Some(text) = self.tree_file_markdown_source(&target) {
                    self.set_clipboard(text, false);
                }
            }
            MenuCommand::TreeCopyAsRichText => {
                if let Some(text) = self.tree_file_markdown_source(&target) {
                    self.copy_markdown_source_as_rich_text(&text);
                }
            }
            MenuCommand::TreeCopyAsHtml => {
                if let Some(text) = self.tree_file_markdown_source(&target) {
                    self.copy_markdown_source_as_html(&text);
                }
            }
            MenuCommand::TreeCopyAsPlainText => {
                if let Some(text) = self.tree_file_markdown_source(&target) {
                    self.copy_markdown_source_as_plain_text(&text);
                }
            }
            MenuCommand::DesktopAction(action) => self.run_desktop_menu_action(action),
            MenuCommand::OpenInStandaloneWindow => {
                self.link
                    .shared
                    .request(crate::plinth::Request::OpenStandaloneFile(target));
            }
            MenuCommand::OpenInNewWindow => {
                if self.is_folder(&target) {
                    self.open_in_new_window(&target);
                } else {
                    self.link
                        .shared
                        .request(crate::plinth::Request::OpenFileInNewWindow(target));
                }
            }
            MenuCommand::NewFile | MenuCommand::NewFolder => {
                if path.is_some()
                    && self
                        .sidebar_tree()
                        .is_some_and(|ws| ws.row_of(&target).is_none())
                    && let Some(ws) = self.sidebar_tree_mut()
                {
                    ws.reveal(&target);
                }
                // 右键时已选中了那一行（空白处则取消选中），新建的位置由选中的行决定。
                self.start_new_entry(command == MenuCommand::NewFolder);
            }
            MenuCommand::NewBase => {
                let dir = if self.is_folder(&target) {
                    target
                } else {
                    target.parent().unwrap_or(&root).to_path_buf()
                };
                self.create_new_base_file(&dir);
            }
            MenuCommand::NewFromTemplate => {
                let dir = if self.is_folder(&target) {
                    target
                } else {
                    target.parent().unwrap_or(&root).to_path_buf()
                };
                self.open_template_picker(
                    crate::app::workspace::templates::TemplatePickerAction::NewNote {
                        target_dir: Some(dir),
                    },
                );
            }
            MenuCommand::CloseFolder if target == root => self.close_folder(),
            MenuCommand::AddFolder => self.ask_add_folder(),
            MenuCommand::RemoveFolder => self.remove_folder(&target),
            MenuCommand::Reveal => self.reveal_in_file_manager(&target),
            MenuCommand::OpenDefaultApp => {
                if let Err(error) = crate::system::open_with_default_app(&target) {
                    self.notify(
                        NoticeKind::Error,
                        t!(
                            "workspace-open-default-app-failed",
                            error = error.to_string()
                        ),
                    );
                }
            }
            MenuCommand::OpenInTerminal => self.open_in_terminal(Some(&target)),
            MenuCommand::FindInFolder => self.find_in_folder(&target),
            MenuCommand::CopyImagePixels => self.copy_image_pixels(target),
            MenuCommand::CopyPath => self.copy_path(&target, false),
            MenuCommand::CopyRelativePath => self.copy_path(&target, true),
            MenuCommand::Rename => {
                if path.is_some()
                    && self
                        .sidebar_tree()
                        .is_some_and(|ws| ws.row_of(&target).is_none())
                    && let Some(ws) = self.sidebar_tree_mut()
                {
                    ws.reveal(&target);
                }
                self.start_rename(&target);
            }
            MenuCommand::TreeExport(format) => self.start_export_path(format, target),
            MenuCommand::Delete => self.ask_delete(&target),
            MenuCommand::Cut => self.cut_entries(std::slice::from_ref(&target)),
            MenuCommand::Copy => self.copy_entry(&target),
            // 右键时已选中了那一行（空白处则取消选中），粘贴到的目录由选中的行决定。
            MenuCommand::Paste => self.paste_into_tree(),
            other => self.run_desktop_tree_menu_command(other, target),
        }
    }

    fn tree_file_markdown_source(&self, target: &Path) -> Option<String> {
        let active_text = self.open_file_markdown_source(target);
        active_text.or_else(|| plinth_backend::fs::read_to_string(target).ok())
    }

    fn open_file_markdown_source(&self, target: &Path) -> Option<String> {
        self.editor
            .documents
            .iter()
            .find(|d| d.holds_file_text() && d.path.as_deref() == Some(target))
            .and_then(|d| d.text().rope().map(|r| r.to_string()))
    }

    pub(in crate::app) fn is_note_pinned(&self, path: &Path) -> bool {
        let Some(ws) = &self.editor.workspace else {
            return false;
        };
        if ws.is_pinned_note(path) {
            return true;
        }
        plinth_config::files::canonicalize(path)
            .ok()
            .is_some_and(|canon| ws.is_pinned_note(&canon))
    }

    pub(in crate::app) fn set_note_pinned(&mut self, path: &Path, pin: bool) {
        let on_disk = plinth_backend::fs::exists(path);
        let key = if on_disk {
            plinth_config::files::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
        } else {
            path.to_path_buf()
        };
        let changed = if let Some(ws) = &mut self.editor.workspace {
            let mut changed = ws.set_note_pinned(key, pin);
            if !pin && on_disk {
                changed |= ws.set_note_pinned(path.to_path_buf(), false);
            }
            changed
        } else {
            false
        };
        if changed {
            self.sync_workspace_pins();
            self.invalidate_flat_notes();
            self.remember_session();
            self.relayout();
            self.request_redraw();
        }
    }

    fn tree_selected_markdown_files(&self) -> Vec<PathBuf> {
        self.tree_selected_files()
            .into_iter()
            .filter(|p| plinth_preview::markdown::is_markdown(p))
            .collect()
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl App {
    pub(in crate::app) fn finish_folder_prompt(&mut self, prompt: plinth_editor::FolderPrompt) {
        if prompt.files == 0 {
            self.flash(t!("workspace-prompt-no-files"));
        } else {
            self.set_clipboard(prompt.text, false);
            self.flash(if prompt.limited {
                t!("workspace-prompt-copied-limited", count = prompt.files)
            } else {
                t!("workspace-prompt-copied", count = prompt.files)
            });
        }
    }

    fn extend_desktop_tree_menu(menu: &mut Vec<MenuEntry>, kind: Option<EntryKind>) {
        if kind != Some(EntryKind::File) {
            menu.push(MenuEntry::Item(
                MenuCommand::Desktop(
                    crate::app::input::context_menu::DesktopMenuCommand::CopyFolderPrompt,
                ),
                true,
            ));
        }
    }

    fn run_desktop_tree_menu_command(&mut self, command: MenuCommand, target: PathBuf) {
        match command {
            MenuCommand::Desktop(
                crate::app::input::context_menu::DesktopMenuCommand::CopyFolderPrompt,
            ) => {
                if let Some(proxy) = self.link.proxy.clone() {
                    plinth_editor::background::spawn(move || {
                        let prompt = plinth_editor::folder_prompt(&target);
                        let _ = proxy.send_event(WorkspaceEvent::CopiedFolderPrompt(prompt).into());
                    });
                } else {
                    self.finish_folder_prompt(plinth_editor::folder_prompt(&target));
                }
            }
            MenuCommand::TreeDuplicateNote => self.duplicate_paths(vec![target]),
            MenuCommand::TreeMoveTo => {
                self.pick(Pick::Desktop(crate::app::DesktopPick::MoveTo(vec![target])))
            }
            _ => {}
        }
    }

    fn merge_selected_notes(&mut self) {
        let notes = self.tree_selected_markdown_files();
        if notes.len() < 2 {
            return;
        }
        let Some(first) = notes.first() else {
            return;
        };
        let Some(dir) = first
            .parent()
            .map(Path::to_path_buf)
            .or_else(|| self.editor.root().map(Path::to_path_buf))
        else {
            return;
        };
        let Some(root) = self.workspace_folder_of(&dir) else {
            return;
        };

        let mut sections = Vec::with_capacity(notes.len());
        let mut front_matter = String::new();
        for (idx, path) in notes.iter().enumerate() {
            let text = match self.open_file_markdown_source(path) {
                Some(t) => t,
                None => match plinth_backend::fs::read_to_string(path) {
                    Ok(t) => t,
                    Err(error) => {
                        self.notify(
                            NoticeKind::Error,
                            t!(
                                "workspace-compare-read-failed",
                                name = plinth_editor::display_name(path),
                                error = error.to_string()
                            ),
                        );
                        return;
                    }
                },
            };
            let normalized = text.replace("\r\n", "\n");
            let body = if let plinth_preview::markdown::properties::Header::Valid { end, .. } =
                plinth_preview::markdown::properties::header(&normalized)
            {
                if idx == 0 {
                    front_matter = normalized[..end].trim_end().to_owned();
                }
                normalized[end..].trim()
            } else {
                normalized.trim()
            };
            let raw_name = plinth_editor::display_name(path);
            let title = self.note_display_name(&raw_name);
            let section = if body.starts_with("# ") {
                body.to_owned()
            } else if body.is_empty() {
                format!("# {title}")
            } else {
                format!("# {title}\n\n{body}")
            };
            sections.push(section);
        }

        let mut merged = String::new();
        if !front_matter.is_empty() {
            merged.push_str(&front_matter);
            merged.push_str("\n\n");
        }
        merged.push_str(&sections.join("\n\n---\n\n"));
        merged.push('\n');

        let first_stem = first
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("Merged");
        let suffix = t!("workspace-merged-note-stem");
        let mut name = format!("{first_stem} - {suffix}.md");
        let mut index = 2usize;
        while plinth_backend::fs::symlink_metadata(dir.join(&name)).is_ok() {
            name = format!("{first_stem} - {suffix} {index}.md");
            index += 1;
        }

        match crate::app::workspace::note_io::with_write_locks([root.as_path()], || {
            plinth_editor::create_at(&root, &dir, &name, EntryKind::File, merged.as_bytes())
        }) {
            Ok(dest) => {
                if let Some(ws) = &mut self.editor.workspace {
                    ws.created(&dest);
                    if let Some(row) = ws.selected {
                        self.scroll_tree_to(row, false);
                    }
                }
                self.open_path(&dest);
                self.invalidate_flat_notes();
                self.picker_touched(vec![dest.clone()]);
                self.notebook_search_changed(false, std::slice::from_ref(&dest));
                self.flash(t!(
                    "workspace-notes-merged",
                    count = notes.len(),
                    name = name
                ));
                self.request_redraw();
            }
            Err(error) => {
                self.notify(NoticeKind::Error, error.to_string());
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
impl App {
    fn extend_desktop_tree_menu(_menu: &mut Vec<MenuEntry>, _kind: Option<EntryKind>) {}
    fn run_desktop_tree_menu_command(&mut self, _command: MenuCommand, _target: PathBuf) {}
    fn merge_selected_notes(&mut self) {}
}

/// The notebook sidebar shows only applicable clipboard commands and keeps item actions separate.
fn notebook_tree_menu(
    kind: Option<EntryKind>,
    can_paste: bool,
    pinned: Option<bool>,
) -> Vec<MenuEntry> {
    use MenuCommand::*;
    use MenuEntry::{Item, Separator};

    let mut menu = Vec::new();
    if let Some(is_pinned) = pinned {
        menu.extend([Item(TreePinNote(!is_pinned), true), Separator]);
    }
    if kind == Some(EntryKind::File) {
        menu.extend([
            Item(OpenInNewTab, true),
            Item(TreeOpenSplitRight, true),
            Item(TreeOpenSplitDown, true),
            Item(OpenInNewWindow, true),
            Separator,
        ]);
    } else if kind == Some(EntryKind::Dir) {
        menu.extend([Item(OpenInNewWindow, true), Separator]);
    }
    if kind != Some(EntryKind::File) {
        menu.extend([
            Item(NewFile, true),
            Item(NewFromTemplate, true),
            Item(NewBase, true),
            Item(NewFolder, true),
            Separator,
        ]);
    }
    if can_paste {
        menu.extend([Item(Paste, true), Separator]);
    }
    menu.extend([Item(CopyPath, true), Item(Reveal, true)]);
    if kind.is_some() {
        menu.extend([
            Separator,
            Item(Cut, true),
            Item(Copy, true),
            Item(CopyRelativePath, true),
            Item(Rename, true),
            Item(Delete, true),
        ]);
    }
    menu
}

struct NoteFirstFileMenu {
    can_paste: bool,
    is_image_or_svg: bool,
    can_export: bool,
    pinned: Option<bool>,
}

/// 单篇笔记右键菜单的笔记优先模式：高频笔记操作置顶，文件系统与路径操作折叠到最下方子菜单。
fn notebook_note_first_file_menu(menu: NoteFirstFileMenu) -> Vec<MenuEntry> {
    let NoteFirstFileMenu {
        can_paste,
        is_image_or_svg,
        can_export,
        pinned,
    } = menu;
    use crate::app::export::ExportFormat;
    use MenuCommand::*;
    use MenuEntry::{Item, Separator, Submenu};

    let copy_as = vec![
        Item(CopyMarkdown, !is_image_or_svg),
        Item(TreeCopyAsRichText, !is_image_or_svg),
        Item(TreeCopyAsHtml, !is_image_or_svg),
        Item(TreeCopyAsPlainText, !is_image_or_svg),
    ];
    #[cfg_attr(
        not(feature = "experimental-modules"),
        allow(unused_mut, reason = "mutated when experimental-modules is enabled")
    )]
    let mut export = vec![
        Item(TreeExport(ExportFormat::Markdown), can_export),
        Item(TreeExport(ExportFormat::Html), can_export),
        Item(TreeExport(ExportFormat::Pdf), can_export),
        Item(TreeExport(ExportFormat::Png), can_export),
    ];
    #[cfg(feature = "experimental-modules")]
    export.extend([
        Item(TreeExport(ExportFormat::Docx), can_export),
        Item(TreeExport(ExportFormat::Epub), can_export),
        Item(TreeExport(ExportFormat::Latex), can_export),
        Item(TreeExport(ExportFormat::Rtf), can_export),
    ]);
    let mut file_ops = Vec::new();
    if !cfg!(target_arch = "wasm32") {
        file_ops.push(Item(OpenDefaultApp, true));
    }
    file_ops.extend([
        Item(Reveal, true),
        Item(CopyPath, true),
        Item(CopyRelativePath, true),
        Separator,
        Item(Cut, true),
        Item(Copy, true),
    ]);
    if can_paste {
        file_ops.push(Item(Paste, true));
    }
    file_ops.push(Item(OpenInNewWindow, true));
    if is_image_or_svg && !cfg!(target_arch = "wasm32") {
        file_ops.push(Item(CopyImagePixels, true));
    }

    let mut menu = Vec::new();
    if let Some(is_pinned) = pinned {
        menu.push(Item(TreePinNote(!is_pinned), true));
    }
    if !cfg!(target_arch = "wasm32") {
        menu.push(Item(OpenInStandaloneWindow, true));
    }
    menu.extend([
        Item(OpenInNewTab, true),
        Item(TreeOpenSplitRight, true),
        Item(TreeOpenSplitDown, true),
        Separator,
        Item(TreeCopyNoteLink, true),
        Submenu(t!("menu-tree-copy-as-group").to_owned(), None, copy_as),
        Submenu(
            t!("menu-export-group").to_owned(),
            Some(crate::app::desktop_menu::spec::MenuAnchorIcon::Export),
            export,
        ),
        Separator,
        Item(Rename, true),
        Item(TreeDuplicateNote, !cfg!(target_arch = "wasm32")),
        Item(TreeMoveTo, !cfg!(target_arch = "wasm32")),
        Item(Delete, true),
        Separator,
        Submenu(t!("menu-tree-file-ops-group").to_owned(), None, file_ops),
    ]);
    menu
}

/// 独立文档窗口的父目录树不注册为工作区；禁用仍依赖 `editor.workspace` 的文件树操作，
/// 避免用户点击到静默无效的菜单项。
fn disable_workspace_only_tree_entries(entries: &mut [MenuEntry]) {
    use MenuCommand::*;
    for entry in entries {
        match entry {
            MenuEntry::Item(
                Delete | Cut | Paste | TreeDuplicateNote | TreeMoveTo | NewBase | NewFromTemplate
                | TreeMergeNotes | FindInFolder,
                enabled,
            ) => {
                *enabled = false;
            }
            MenuEntry::Submenu(_, _, children) => disable_workspace_only_tree_entries(children),
            _ => {}
        }
    }
}
