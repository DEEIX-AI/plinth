//! 文件树右键菜单：当前目标的菜单项、文案和命令执行。

use plinth_i18n::t;

use super::*;
use crate::app::input::context_menu::{MenuCommand, MenuEntry, tree_menu, tree_selection_menu};

impl App {
    #[cfg(not(target_arch = "wasm32"))]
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

    /// 返回右键点中文件树时的菜单项；`path` 为 `None` 时作用于根目录。
    pub(in crate::app) fn tree_menu_entries(&mut self, path: Option<&Path>) -> Vec<MenuEntry> {
        if path.is_some()
            && self
                .editor
                .workspace
                .as_ref()
                .is_some_and(|w| w.multi_selected())
        {
            return tree_selection_menu(self.tree_selected_files().len());
        }

        // 目录自己的一行和空白处一样：不能改名、剪切、删除。
        let folder =
            path.filter(|p| (self.editor.workspace.as_ref()).is_some_and(|ws| ws.is_folder_row(p)));
        let kind = path.filter(|_| folder.is_none()).and_then(|p| {
            let ws = self.editor.workspace.as_ref()?;
            ws.row_of(p)
                .map(|i| ws.rows()[i].kind)
                .or_else(|| self.note_in_library(p).then_some(EntryKind::File))
        });
        let can_paste = self.can_paste_into_tree();
        if self.notebook_sidebar()
            && self.effective_tree_menu_style() == plinth_config::TreeMenuStyle::NoteFirst
            && kind == Some(EntryKind::File)
        {
            let is_image_or_svg = path.is_some_and(|p| {
                plinth_preview::image::is_image(p) || plinth_preview::image::is_svg(p)
            });
            let is_active_doc =
                path.is_some() && self.editor.active().and_then(|d| d.path.as_deref()) == path;
            let can_export = is_active_doc
                && self
                    .desktop_menu_state(crate::keymap::Action::ExportPdf)
                    .enabled;
            return notebook_note_first_file_menu(can_paste, is_image_or_svg, can_export);
        }
        let mut menu = if self.notebook_sidebar() {
            notebook_tree_menu(kind, can_paste)
        } else {
            tree_menu(kind, can_paste)
        };
        if kind.is_none() && !self.notebook_sidebar() {
            menu.extend(self.folder_items(folder));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if kind != Some(EntryKind::File) {
            menu.push(MenuEntry::Item(MenuCommand::CopyFolderPrompt, true));
        }
        if !cfg!(target_arch = "wasm32") {
            if kind == Some(EntryKind::File) {
                menu.insert(
                    2.min(menu.len()),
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
            let default_pos =
                if kind == Some(EntryKind::File) || (self.notebook_sidebar() && kind.is_none()) {
                    4
                } else {
                    3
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
        let Some(root) = self.editor.root().map(Path::to_path_buf) else {
            return;
        };
        let target = path.clone().unwrap_or_else(|| root.clone());

        // 选中了多项时（菜单只有这几项）作用于选中的各项。
        if path.is_some()
            && self
                .editor
                .workspace
                .as_ref()
                .is_some_and(|w| w.multi_selected())
        {
            let selection = self.editor.workspace.as_ref().map(|w| w.selection());
            let selection = selection.unwrap_or_default();
            match command {
                MenuCommand::OpenFiles => self.open_tree_selection(),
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
                self.open_file_with(&target, false, true);
            }
            MenuCommand::TreeOpenSplitRight => {
                self.panes.dropped_into = None;
                self.open_dropped_in_split(
                    &target,
                    self.editor.panes.focused,
                    (plinth_editor::panes::Axis::Row, false),
                );
                self.panes.dropped_into = None;
            }
            MenuCommand::SplitDown => {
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
            #[cfg(not(target_arch = "wasm32"))]
            MenuCommand::CopyFolderPrompt => {
                if let Some(proxy) = self.link.proxy.clone() {
                    plinth_editor::background::spawn(move || {
                        let prompt = plinth_editor::folder_prompt(&target);
                        let _ = proxy.send_event(UserEvent::CopiedFolderPrompt(prompt));
                    });
                } else {
                    self.finish_folder_prompt(plinth_editor::folder_prompt(&target));
                }
            }
            MenuCommand::Rename => self.start_rename(&target),
            MenuCommand::Delete => self.ask_delete(&target),
            MenuCommand::Cut => self.cut_entries(std::slice::from_ref(&target)),
            MenuCommand::Copy => self.copy_entry(&target),
            // 右键时已选中了那一行（空白处则取消选中），粘贴到的目录由选中的行决定。
            MenuCommand::Paste => self.paste_into_tree(),
            _ => {}
        }
    }

    fn tree_file_markdown_source(&self, target: &Path) -> Option<String> {
        let active_text = (self.editor.active().and_then(|d| d.path.as_deref()) == Some(target))
            .then(|| {
                self.editor
                    .active()
                    .and_then(|d| d.text().rope().map(|r| r.to_string()))
            })
            .flatten();
        active_text.or_else(|| plinth_backend::fs::read_to_string(target).ok())
    }
}

/// The notebook sidebar shows only applicable clipboard commands and keeps item actions separate.
fn notebook_tree_menu(kind: Option<EntryKind>, can_paste: bool) -> Vec<MenuEntry> {
    use MenuCommand::*;
    use MenuEntry::{Item, Separator};

    let mut menu = Vec::new();
    if kind == Some(EntryKind::File) {
        menu.extend([
            Item(OpenInNewTab, true),
            Item(TreeOpenSplitRight, true),
            Item(SplitDown, true),
            Item(OpenInNewWindow, true),
            Separator,
        ]);
    } else if kind == Some(EntryKind::Dir) {
        menu.extend([Item(OpenInNewWindow, true), Separator]);
    }
    menu.extend([
        Item(NewFile, true),
        Item(NewBase, true),
        Item(NewFolder, true),
        Separator,
    ]);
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

/// 笔记优先（Bear 风格）单篇笔记右键菜单：高频笔记操作置顶，文件系统与路径操作折叠到最下方子菜单。
fn notebook_note_first_file_menu(
    can_paste: bool,
    is_image_or_svg: bool,
    can_export: bool,
) -> Vec<MenuEntry> {
    use crate::keymap::Action;
    use MenuCommand::*;
    use MenuEntry::{Item, Separator, Submenu};

    let copy_as = vec![
        Item(CopyMarkdown, !is_image_or_svg),
        Item(TreeCopyAsRichText, !is_image_or_svg),
        Item(TreeCopyAsHtml, !is_image_or_svg),
        Item(TreeCopyAsPlainText, !is_image_or_svg),
    ];
    let export = vec![
        Item(DesktopAction(Action::ExportMarkdown), can_export),
        Item(DesktopAction(Action::ExportHtml), can_export),
        Item(DesktopAction(Action::ExportPdf), can_export),
    ];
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
    file_ops.extend([
        Item(NewFile, true),
        Item(NewBase, true),
        Item(NewFolder, true),
        Item(OpenInNewWindow, true),
    ]);
    if is_image_or_svg && !cfg!(target_arch = "wasm32") {
        file_ops.push(Item(CopyImagePixels, true));
    }

    let mut menu = vec![Item(TreePinNotePlanned, false)];
    if !cfg!(target_arch = "wasm32") {
        menu.push(Item(OpenInStandaloneWindow, true));
    }
    menu.extend([
        Item(OpenInNewTab, true),
        Item(TreeOpenSplitRight, true),
        Item(SplitDown, true),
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
        Item(TreeDuplicateNotePlanned, false),
        Item(TreeMoveToPlanned, false),
        Item(Delete, true),
        Separator,
        Submenu(t!("menu-tree-file-ops-group").to_owned(), None, file_ops),
    ]);
    menu
}
