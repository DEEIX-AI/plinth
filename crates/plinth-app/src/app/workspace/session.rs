//! 目录的打开、切换和关闭，最近打开的目录，以及每个目录的现场（标签和当前标签）。

use super::*;
use plinth_editor::Workspace;

/// 开始页上可以点击的项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartAction {
    Setup(SetupAction),
    /// 打开应用设置（`⌘,`）。
    Settings,
    Update(crate::app::WindowUpdate),
    /// 新建文稿（`⌘N`）。
    NewFile,
    QuickOpen,
    OpenFolder,
    ToggleRecent,
    ToggleRecentMore,
    RecentFile(usize),
    /// 打开最近列表中的目录，参数为列表下标（从 0 起）。
    Recent(usize),
    /// 从最近列表中移除一项（悬停时右端的 ✕），参数为列表下标（从 0 起）。
    Forget(usize),
}

impl App {
    /// 打开目录 `path`（「打开」面板、最近列表、拖进窗口）。
    ///
    /// 窗口里已经开着另一个目录时，按 `editor.openFolderInNewWindow` 在新窗口或此窗口打开；
    /// 没有设置时弹出提示框询问。其余情况同 [`Self::switch_folder`]。
    pub(in crate::app) fn open_folder(&mut self, path: &Path) {
        let target =
            plinth_config::files::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let other = self.editor.root().is_some_and(|root| root != target);
        if !other || self.focus_window_with(&target) {
            self.switch_folder(&target);
            return;
        }
        match self.config.open_folder_in_new_window {
            Some(true) => self.new_window(Some(target)),
            Some(false) => self.switch_folder(&target),
            None => self.ask_open_folder(target),
        }
    }

    /// 询问在新窗口还是此窗口打开目录 `target`。
    ///
    /// 按钮从右向左为「此窗口」（↩）、「新窗口」、「取消」（Esc），上方是「不再询问」勾选框。
    /// 没有窗口（测试中）时直接在此窗口打开。
    fn ask_open_folder(&mut self, target: PathBuf) {
        if self.window.handle.is_some() {
            use crate::app::AlertButton;
            use plinth_i18n::t;

            let name = plinth_editor::display_name(&target);
            let current = self.editor.root().map(plinth_editor::display_name);
            let message = t!("workspace-open-folder-where", name = name);
            let detail = t!(
                "workspace-open-folder-where-detail",
                current = current.unwrap_or_default()
            );
            let buttons = vec![
                AlertButton::new(t!("workspace-open-folder-this-window")),
                AlertButton::new(t!("workspace-open-folder-new-window")),
                AlertButton::cancel(t!("common-cancel")),
            ];
            let asked = Some((t!("workspace-tree-dont-ask"), false));
            self.show_alert(&message, &detail, buttons, asked, move |index, never| {
                let open_in = match index {
                    0 => OpenIn::CurrentWindow,
                    1 => OpenIn::NewWindow,
                    _ => return None,
                };
                Some(
                    WorkspaceEvent::OpenFolderIn {
                        path: target.clone(),
                        open_in,
                        ask: AskAgain::from_dont_ask(never),
                    }
                    .into(),
                )
            });
            return;
        }

        self.switch_folder(&target);
    }

    /// 处理「要在哪里打开」提示框上的选择：决定在新窗口还是此窗口打开 `path`。
    ///
    /// `ask` 为不再询问时把这次的选择写入配置，之后不再询问。
    pub(in crate::app) fn open_folder_in(&mut self, path: &Path, open_in: OpenIn, ask: AskAgain) {
        let new_window = open_in == OpenIn::NewWindow;
        if ask.suppress_future() {
            self.config.open_folder_in_new_window = Some(new_window);
            self.save_config();
        }
        match open_in {
            OpenIn::NewWindow => self.new_window(Some(path.to_path_buf())),
            OpenIn::CurrentWindow => self.switch_folder(path),
        }
    }

    /// 打开目录 `path`。
    ///
    /// 已经打开了其他目录时先替换：记录当前目录的现场，关闭该目录的标签（有未保存修改的先询问）
    /// 和终端（有程序在运行的先确认），再打开新目录。`path` 就是当前目录时只显示文件树；已在
    /// 另一个 plinth 窗口里打开时切到该窗口。
    pub(crate) fn switch_folder(&mut self, path: &Path) {
        let target =
            plinth_config::files::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());

        // 开在另一个窗口里：切到该窗口，不在当前窗口再打开。
        if self.focus_window_with(&target) {
            return;
        }

        match self.editor.root().map(Path::to_path_buf) {
            Some(root) if root == target => {
                self.remember_workspace();
                self.show_files();
            }
            // 终端随原目录一起关掉（标签记入原目录的现场），有程序在运行时先确认。
            Some(_) => {
                self.remember_session();
                let request = CloseRequest::Switch(target);
                if !self.confirm_terminal_quit(request.clone()) {
                    self.request_close(request);
                }
            }
            None if self.writing_workspace() && !self.editor.documents.is_empty() => {
                let request = CloseRequest::Switch(target);
                if !self.confirm_terminal_quit(request.clone()) {
                    self.request_close(request);
                }
            }
            None => self.open_folder_now(&target),
        }
    }

    pub(crate) fn restore_folder_order(&mut self, root: &Path, session: Option<&Session>) {
        self.panels.sidebar.manual_sort = session.is_some_and(|s| s.manual_sort);
        self.panels.sidebar.manual_orders = session
            .map(|s| s.manual_orders.iter().cloned().collect())
            .unwrap_or_default();
        if self.panels.sidebar.manual_sort {
            self.panels.sidebar.sort_by_modified = false;
            self.panels.sidebar.sort_by_created = false;
        }
        let manual_sort = self.notebook_sidebar() && self.panels.sidebar.manual_sort;
        let mut pinned_notes = session.map(|s| s.pinned_notes.clone()).unwrap_or_default();
        for rel in self.registries.workspaces.pinned_for(root) {
            let abs = root.join(rel);
            if plinth_backend::fs::exists(&abs) {
                let key = plinth_config::files::canonicalize(&abs).unwrap_or(abs);
                if !pinned_notes.contains(&key) {
                    pinned_notes.push(key);
                }
            }
        }
        if let Some(ws) = &mut self.editor.workspace {
            ws.set_manual_orders(self.panels.sidebar.manual_orders.clone());
            ws.set_pinned_notes(pinned_notes);
        }
        if manual_sort {
            self.sync_sidebar_sort();
        } else {
            self.apply_file_tree_sort_order();
        }
    }

    /// 立即打开目录 `path` 并恢复该目录上次的标签。
    ///
    /// 不处理当前已打开的目录和标签，调用方须先完成这些处理。
    pub(crate) fn open_folder_now(&mut self, path: &Path) {
        self.open_folder_now_with(path, true);
    }

    /// 立即打开目录 `path`，并按 `restore_saved_files` 决定是否重新打开上次已保存的标签。
    pub(crate) fn open_folder_now_with(&mut self, path: &Path, restore_saved_files: bool) {
        if let Some(workspace) = self.prepare_folder(path) {
            self.open_prepared_folder(workspace, restore_saved_files);
        }
    }

    pub(in crate::app) fn prepare_folder(&mut self, path: &Path) -> Option<Workspace> {
        match Workspace::open(path) {
            Ok(workspace) => Some(workspace),
            Err(e) => {
                self.notify(
                    NoticeKind::Error,
                    plinth_i18n::t!(
                        "workspace-open-folder-failed",
                        name = plinth_editor::display_name(path),
                        error = e.to_string()
                    ),
                );
                None
            }
        }
    }

    pub(in crate::app) fn open_prepared_folder(
        &mut self,
        workspace: Workspace,
        restore_saved_files: bool,
    ) {
        self.window.reopen_folder = None;
        self.editor.install_workspace(workspace);
        self.init_sidebar_tree();
        self.folder_opened();
        self.focus = match self.panels.sidebar.view {
            SidebarView::Files => Focus::Tree,
            SidebarView::Search => Focus::GlobalQuery,
        };

        let Some(root) = self.editor.root().map(Path::to_path_buf) else {
            return;
        };
        let session = self.state.session_for(&root).cloned();
        self.restore_folder_order(&root, session.as_ref());
        // 单独打开一组中的打开的目录时不恢复附加的目录，这一组仍记在会话里。
        let alone = self.disk.open_alone.take().is_some_and(|path| path == root);
        self.disk.solo = alone && session.as_ref().is_some_and(|s| !s.folders.is_empty());
        if !self.disk.solo {
            self.restore_group(session.as_ref());
        }
        self.watch_extra_folders();
        let placeholder_tabs: Vec<_> = self
            .editor
            .documents
            .iter()
            .filter(|doc| doc.reading == Some(plinth_editor::Reading::NewTab))
            .map(|doc| doc.id)
            .collect();
        if !placeholder_tabs.is_empty() {
            self.close_documents(&placeholder_tabs);
        }
        let restored = restore_tabs_with(
            &mut self.editor,
            session.as_ref(),
            self.backup.root.as_deref(),
            restore_saved_files,
        );
        self.adopt_restored(restored);
        if session
            .as_ref()
            .is_some_and(|session| session.sidebar_hidden)
        {
            self.set_sidebar(false);
            if self.focus_in_sidebar() {
                self.focus = Focus::Editor;
            }
        }
        let open_right = session
            .as_ref()
            .is_some_and(|session| session.right_sidebar_open);
        self.set_right_sidebar(open_right);
        // 当前标签在后台读取：上次的当前标签可能是很大的文件或在很慢的磁盘上。
        self.load_active_in_background();
        if self.editor.active.is_some() {
            self.focus = Focus::Editor;
            self.note_recent_file();
        }
        self.ensure_default_home_tab();
        self.register_opened_workspace(&root);
        self.switch_terminal(session.as_ref().and_then(|s| s.terminal.as_ref()));

        self.relayout();
        self.ensure_caret_visible();
        self.reset_blink();
        self.request_redraw();
    }

    /// 在工作区换成新打开的目录之后，完成界面切换。
    ///
    /// 清除与上一个目录相关的状态，展开侧栏，把窗口标题改为目录名，并记入最近列表。不恢复标签。
    ///
    /// 保留侧栏当前视图。若「搜索」面板已有查询，在新目录中重新搜索。
    pub(super) fn folder_opened(&mut self) {
        // 目录已成功打开。必须先切换窗口模式，侧栏布局和会话恢复才能识别这个工作区。
        self.leave_standalone_doc();
        self.reset_folder_views();
        self.refresh_project_markdown();
        self.watch_folder();
        self.set_sidebar(true);
        if self.panels.sidebar.view == SidebarView::Search
            && !self.panels.global.query.text().is_empty()
        {
            self.run_global_search();
        }
        self.update_window_title();
        self.remember_workspace();
    }

    /// 关闭目录并回到开始页；调用方须先关闭所有标签。
    ///
    /// 打开目录时为应对进程异常中止而记下的 `last` 一并清除：之后再中止，下次启动是开始页。
    pub(in crate::app) fn close_folder_now(&mut self) {
        // `last` 是别的 plinth 进程写的（指向别的目录）时不动，该进程异常中止后仍需用它恢复。
        if let Some(root) = self.editor.root().map(Path::to_path_buf) {
            self.update_state(|state| {
                if state.last.as_deref() == Some(root.as_path()) {
                    state.last = None;
                }
            });
        }
        self.close_folder_keeping_last();
    }

    /// 同 [`Self::close_folder_now`]，但不清除 `state.last`：macOS 上关闭窗口（应用留在程序坞里）
    /// 时用，之后退出仍要在下次启动时回到该目录。
    pub(in crate::app) fn close_folder_keeping_last(&mut self) {
        let placeholder_tabs: Vec<_> = self
            .editor
            .documents
            .iter()
            .filter(|doc| doc.reading == Some(plinth_editor::Reading::NewTab))
            .map(|doc| doc.id)
            .collect();
        if !placeholder_tabs.is_empty() {
            self.close_documents(&placeholder_tabs);
        }
        self.editor.workspace = None;
        self.editor.set_all_locked(false);
        self.refresh_project_markdown();
        // 标签都关了，没有要备份的：放开这个目录的备份锁（见 `release_folder_lock`）。
        self.release_folder_lock();
        self.reset_folder_views();
        self.watch_folder();
        self.set_sidebar_view(SidebarView::Files);
        self.set_sidebar(false);
        self.focus = Focus::Editor;
        self.set_window_title(crate::layout::PRODUCT_NAME);
        self.relayout();
        self.request_redraw();
    }

    /// 清除与上一个目录相关的状态。
    ///
    /// 包括输入框和浮层、全局搜索结果、`⌘P` 面板的文件表、文件树的滚动位置和动画、
    /// 已关闭标签的记录（`⇧⌘T`）以及后退前进历史。
    fn reset_folder_views(&mut self) {
        self.note_links = Default::default();
        // 输入框和浮层中保存的行号、路径属于旧目录，在新目录中无效。
        self.panels.name_input = None;
        self.bars.dismiss_prompt();
        self.panels.tree.drag = None;
        self.panels.global.engine.clear();
        if !self.notebook_sidebar() {
            self.panels.global.file_names = false;
        }
        self.panels.global.collapsed.clear();
        self.panels.global.selected = None;
        self.panels.global.due = None;
        self.panels.global.rebuild_rows();
        self.overlays.picker.index.cancel();
        self.overlays.picker.index = FileIndex::default();
        self.overlays.picker.notebook_cache = Default::default();
        if self.overlays.picker.open {
            self.close_picker();
        }
        self.panels.tree.motion = None;
        self.panels.tree.scroll = 0.0;
        self.panels.tree.scroll_x = 0.0;
        self.panels.sidebar.manual_sort = false;
        self.panels.sidebar.manual_orders.clear();
        self.panels.sidebar.flat_notes.scroll = 0.0;
        self.invalidate_flat_notes();
        self.history.closed.clear();
        self.jumps.navigation.clear();
    }

    /// 把当前目录移到最近列表的最前面并立即写入状态文件，避免进程异常中止后丢失。
    pub(crate) fn remember_workspace(&mut self) {
        let Some(root) = self.editor.root().map(Path::to_path_buf) else {
            return;
        };

        // 退出时会再记录一次；此处先设置 `last`，使进程异常中止后下次启动仍能回到该目录，
        // 并找回未保存的内容。还没有现场的目录先记一个空现场：`last` 只认有现场的目录。
        let notebook = self.notebook_sidebar();
        let remember = self.config.remember_recent_files != Some(false);
        self.update_state(|state| {
            state.setup_pending = false;
            if remember {
                state.remember(&root);
            }
            if notebook {
                state.register_notebook(&root);
            }
            if state.session_for(&root).is_none() {
                state.set_session(Session {
                    folder: root.clone(),
                    ..Session::default()
                });
            }
            state.last = Some(root);
        });
    }

    /// 目录 `folder` 开在另一个窗口里时请应用层切到该窗口，返回是否存在已打开 `folder` 的窗口。
    ///
    /// 另一个窗口开着的目录与 `folder` 互相包含（一个是另一个的上级）时同样不在此窗口打开：
    /// 切到那个窗口并在其中说明，与附加目录的重叠检查一致。
    pub(in crate::app) fn focus_window_with(&self, folder: &Path) -> bool {
        use crate::plinth::Request;
        let shared = &self.link.shared;
        if let Some(key) = shared.window_with(folder, self.link.key) {
            shared.request(Request::Focus(key));
            return true;
        }
        if let Some(key) = shared.window_overlapping(folder, self.link.key) {
            shared.request(Request::Overlapping(key, folder.to_path_buf()));
            return true;
        }
        false
    }

    /// 在此窗口说明：要打开的目录 `folder` 与此窗口开着的目录互相包含，没有另开一份。
    pub(crate) fn warn_overlapping_folder(&mut self, folder: &Path) {
        let Some(root) = self.editor.root().map(Path::to_path_buf) else {
            return;
        };
        self.notify(
            NoticeKind::Warning,
            plinth_i18n::t!(
                "workspace-open-overlaps-window",
                name = plinth_editor::display_name(folder),
                other = plinth_editor::display_name(&root)
            ),
        );
    }

    /// 退出前调用：记录当前目录的现场，以及下次启动时要打开的目录。
    ///
    /// 没有打开目录（例如 macOS 上先关闭了窗口），或设置中关掉了「启动时打开上次的目录」时，
    /// 下次启动显示开始页；只是 `last` 指向的目录正开在另一个窗口里时不清，那是它记下的。
    /// 目录的现场仍然记下，以后打开它时恢复标签和未保存的内容。
    pub(in crate::app) fn save_session(&mut self) {
        // 只打开独立文档时没有恢复工作区，也不能用空目录覆盖它的启动记录。
        if self.window.standalone_doc {
            return;
        }
        let reopen =
            self.config.effective_startup_behavior() != plinth_config::StartupBehavior::StartPage;
        let root = self.editor.root().map(Path::to_path_buf).or_else(|| {
            // macOS 上关掉的窗口记着关闭前开着的目录，退出时仍以它为下次启动打开的目录。
            self.window
                .reopen_folder
                .clone()
                .filter(|_| self.window.hidden)
        });
        let shared = self.link.shared.clone();
        self.update_state(|state| match root {
            Some(root) if reopen => state.last = Some(root),
            _ if !reopen => state.last = None,
            _ => {
                if state
                    .last
                    .as_deref()
                    .is_some_and(|last| shared.window_with(last, None).is_none())
                {
                    state.last = None;
                }
            }
        });
        self.remember_session();
    }

    /// 记录当前目录的现场。
    ///
    /// 内容包括：有路径且仍在磁盘上的标签、有备份的未保存内容、书签、折叠的块、大纲里收起的
    /// 符号、各 PDF 文件的阅读位置，以及当前标签。
    pub(in crate::app) fn remember_session(&mut self) {
        if self.window.standalone_doc || self.settings.standalone {
            return;
        }
        let folder = self.editor.root().map(Path::to_path_buf);

        let mut tabs = Vec::new();
        let mut active = None;
        let mut slots = Vec::new();
        let mut pinned_tabs = Vec::new();
        let mut readonly_drafts = Vec::new();
        let mut markdown_views = std::collections::BTreeMap::new();
        let background = self.background_markdown_views();
        for (i, doc) in self.editor.documents.iter().enumerate() {
            let Some(tab) = self.session_tab(doc) else {
                continue;
            };
            if self.editor.active == Some(i) {
                active = Some(tabs.len());
            }
            if doc.is_pinned() {
                pinned_tabs.push(tabs.len());
            }
            if doc.is_locked() && matches!(tab, plinth_config::Tab::Untitled(_)) {
                readonly_drafts.push(tabs.len());
            }
            // Shared tabs use the focused pane's reading position.
            let view = if i < self.editor.tab_count() {
                self.preview.markdown.session_view(doc.id)
            } else {
                background.get(&doc.id).copied()
            };
            if doc.unsupported.is_none()
                && let Some(view) = view
            {
                markdown_views.insert(tabs.len(), view);
            }
            slots.push((doc.id, tabs.len()));
            tabs.push(tab);
        }
        let panes = self.session_panes(&slots);
        let mut expanded_folders = self
            .editor
            .workspace
            .as_ref()
            .map(plinth_editor::Workspace::expanded_folders)
            .unwrap_or_default();
        let pinned_notes = self
            .editor
            .workspace
            .as_ref()
            .map(plinth_editor::Workspace::pinned_notes)
            .unwrap_or_default();

        let terminal = folder.as_ref().and_then(|_| self.terminal_session());
        let mut folders = self.extra_folders();
        let mut name = (self.editor.workspace.as_ref())
            .and_then(|workspace| workspace.alias().map(str::to_owned));
        // 单独打开着一组中的打开的目录：这一组保持原样。
        if self.disk.solo
            && folders.is_empty()
            && let Some(session) = folder.as_deref().and_then(|f| self.state.session_for(f))
        {
            expanded_folders.extend(
                session
                    .expanded_folders
                    .iter()
                    .filter(|dir| session.folders.iter().any(|root| dir.starts_with(root)))
                    .cloned(),
            );
            folders = session.folders.clone();
            name = session.name.clone();
        }
        let left = &self.panels.sidebar;
        let sidebar_hidden = !(left.visible || left.auto_hidden || left.focus_hidden);
        let sidebar = self.sidebar_session();
        let right_sidebar_open = self.panels.right_sidebar.visible
            || self.panels.right_sidebar.auto_hidden
            || self.panels.right_sidebar.focus_hidden;
        let manual_sort = self.panels.sidebar.manual_sort;
        let manual_orders: Vec<(PathBuf, Vec<String>)> = if folder.is_some() {
            self.panels
                .sidebar
                .manual_orders
                .iter()
                .map(|(dir, names)| (dir.clone(), names.clone()))
                .collect()
        } else {
            Vec::new()
        };
        let readonly_all = self.editor.all_locked();
        let encodings = self
            .editor
            .documents
            .iter()
            .filter_map(|doc| {
                let encoding = doc.reads_with()?.key()?;
                Some((doc.path.clone()?, encoding.to_owned()))
            })
            .collect();
        let text_scrolls = self
            .editor
            .documents
            .iter()
            .filter_map(|doc| {
                let path = doc.path.as_ref()?;
                let position = self
                    .disk
                    .loads
                    .text_scrolls
                    .get(&doc.id)
                    .copied()
                    .unwrap_or((doc.scroll_line, doc.scroll_x));
                (position.0 > 0.0 || position.1 > 0.0).then(|| (path.clone(), position))
            })
            .collect();
        let bookmarks = self
            .editor
            .all_bookmarks()
            .into_iter()
            .map(|(path, marks)| (path, marks.lines().to_vec()))
            .collect();
        let outline = folder
            .as_deref()
            .map_or_else(Vec::new, |f| self.outline_session(f));
        let folds = self.editor.all_folds().into_iter().collect();
        let pdf_places = folder
            .as_deref()
            .map_or_else(Vec::new, |f| self.pdf_session(f));
        let book_places = folder
            .as_deref()
            .map_or_else(Vec::new, |f| self.book_session(f));
        let earlier = folder
            .as_deref()
            .and_then(|f| self.state.session_for(f))
            .or(self.state.folderless_session.as_ref())
            .and_then(|s| s.window);
        let window = self.window_frame_now().or(earlier);
        let hidden = self.window.hidden;
        self.update_state(|state| {
            // Preserve the legacy open-tab subset without reviving locks cleared in other windows.
            let readonly = tabs
                .iter()
                .filter_map(|tab| match tab {
                    plinth_config::Tab::File(path) if state.readonly_files.contains(path) => {
                        Some(path.clone())
                    }
                    _ => None,
                })
                .collect();
            let session = Session {
                folder: folder.clone().unwrap_or_default(),
                tabs,
                active,
                bookmarks,
                outline,
                folds,
                pdf_places,
                book_places,
                terminal,
                folders,
                name,
                readonly,
                readonly_drafts,
                readonly_all,
                sidebar,
                encodings,
                text_scrolls,
                markdown_views,
                sidebar_hidden,
                right_sidebar_open,
                manual_sort,
                manual_orders,
                expanded_folders,
                pinned_notes,
                pinned_tabs,
                window,
                panes,
            };
            if folder.is_some() {
                state.set_session(session);
            } else if !hidden || !session.tabs.is_empty() {
                state.folderless_session = (!session.tabs.is_empty()).then_some(session);
            }
        });
    }

    /// 最近列表中的目录已不存在（删除、移动，或者外接磁盘未挂载）：从列表中移除并提示。
    pub(in crate::app) fn forget_missing_recent(&mut self, folder: &Path) {
        self.update_state(|state| state.forget(folder));
        self.notify(
            NoticeKind::Warning,
            plinth_i18n::t!(
                "workspace-recent-missing",
                path = plinth_editor::display_path(folder, None)
            ),
        );
    }

    /// 修改状态（最近目录、各目录的现场）并写入状态文件；失败时在标准错误输出原因。
    ///
    /// 先重新读出状态文件，在其上修改再写回（见 [`State::update`]），不会盖掉别的 plinth 进程
    /// 刚写入的内容；内存中的状态随之换成最新的。测试和测量时没有状态文件，只改内存。
    pub(in crate::app) fn update_state(&mut self, change: impl FnOnce(&mut State)) {
        self.update_preference(change);
        self.sync_system_recents();
    }

    // UI-only preferences don't need to stat recent files or rebuild the system menu.
    pub(in crate::app) fn update_preference(&mut self, change: impl FnOnce(&mut State)) {
        self.invalidate_sync_folders();
        let Some(path) = self.store.state_path.clone() else {
            change(&mut self.state);
            return;
        };
        let (state, result) = State::update(&path, change);
        self.state = state;
        if let Err(e) = result {
            eprintln!("plinth: 无法保存运行状态：{e}");
        }
    }

    /// 把最近打开的目录和文件交给系统：macOS 的最近文档列表（程序坞菜单）、Windows 的任务栏
    /// 跳转列表。没有状态文件（测试、测量）时不做任何事，其他平台没有对应的入口。
    pub(in crate::app) fn sync_system_recents(&self) {
        #[cfg(any(target_os = "macos", windows))]
        let (folders, files) = (&self.state.recent, &self.state.recent_files);
        #[cfg(target_os = "macos")]
        if self.store.state_path.is_some() {
            let exists = |path: &Path| plinth_backend::fs::exists(path);
            let (folders, files) = crate::recents::dock_entries(folders, files, exists);
            crate::macos::sync_recent_documents(&folders, &files);
        }
        #[cfg(windows)]
        if let Some(path) = &self.store.state_path {
            crate::windows::sync_jump_list(folders, files, path);
        }
    }

    /// 新建窗口（`⇧⌘N`）；带 `folder` 时在新窗口中打开它（已经开在某个窗口里就切到该窗口）。
    pub(in crate::app) fn new_window(&mut self, folder: Option<PathBuf>) {
        self.link
            .shared
            .request(crate::plinth::Request::NewWindow(folder));
    }

    pub(in crate::app) fn move_active_to_new_window(&mut self) {
        if let (Some(key), Some(doc)) = (self.link.key, self.editor.active()) {
            self.link
                .shared
                .request(crate::plinth::Request::MoveTabToWindow(key, doc.id));
        }
    }

    /// 在新窗口中打开最近列表中的第 `index` 个目录（项目菜单里按住 `⌥`、开始页上按住 `⌥` 单击）。
    pub(in crate::app) fn open_recent_in_new_window(&mut self, index: usize) {
        let Some(folder) = self.state.recent.get(index).cloned() else {
            return;
        };
        if plinth_backend::fs::is_dir(&folder) {
            self.new_window(Some(folder));
        } else {
            self.forget_missing_recent(&folder);
        }
    }

    pub(super) fn open_recent_folder(&mut self, folder: &Path) {
        if plinth_backend::fs::is_dir(folder) {
            self.open_path(folder);
        } else {
            self.forget_missing_recent(folder);
        }
    }

    /// 执行开始页上被点击的项 `action`。
    pub(in crate::app) fn run_start_action(&mut self, action: StartAction) {
        match action {
            StartAction::Setup(choice) => self.run_setup(choice),
            StartAction::Settings => self.open_settings(),
            StartAction::Update(update) => self.activate_window_update(update),
            StartAction::NewFile => self.new_file(),
            StartAction::QuickOpen => {
                self.run_action(crate::keymap::Action::QuickOpen);
            }
            StartAction::ToggleRecent => {
                self.history.start_recent_expanded = !self.history.start_recent_expanded;
                if !self.history.start_recent_expanded {
                    self.history.start_recent_show_all = false;
                }
            }
            StartAction::ToggleRecentMore => {
                self.history.start_recent_show_all = !self.history.start_recent_show_all;
            }
            StartAction::RecentFile(index) => {
                let path = self
                    .recent_file_items_filtered()
                    .get(index)
                    .map(|p| (*p).to_owned());
                if let Some(path) = path {
                    self.open_recent_file(&path, false);
                }
            }
            StartAction::OpenFolder => self.pick(Pick::OpenFolder),
            StartAction::Recent(index) => {
                let Some(folder) = self.state.recent.get(index).cloned() else {
                    return;
                };
                self.open_recent_folder(&folder);
            }
            StartAction::Forget(index) => {
                if let Some(folder) = self.state.recent.get(index).cloned() {
                    self.update_state(|state| state.forget(&folder));
                }
            }
        }

        self.set_hover(Hover::None);
        self.request_redraw();
    }

    pub(in crate::app) fn save_workspaces(&self) {
        self.invalidate_sync_folders();
        #[cfg(not(any(test, target_arch = "wasm32")))]
        self.registries.workspaces.save();
    }

    pub(in crate::app) fn sync_workspace_pins(&mut self) {
        let Some(root) = self.editor.root().map(Path::to_path_buf) else {
            return;
        };
        let canon_root = plinth_config::files::canonicalize(&root).unwrap_or_else(|_| root.clone());
        let pins = self
            .editor
            .workspace
            .as_ref()
            .map(|ws| {
                ws.pinned_notes()
                    .iter()
                    .filter_map(|p| {
                        p.strip_prefix(&root)
                            .or_else(|_| p.strip_prefix(&canon_root))
                            .ok()
                            .map(|rel| rel.to_string_lossy().replace('\\', "/"))
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        self.registries.workspaces.set_pins(&canon_root, pins);
        self.save_workspaces();
    }

    pub(in crate::app) fn register_opened_workspace(&mut self, root: &Path) {
        self.registries.workspaces.ensure_mounted(root);
        self.registries.workspaces.mark_active(root);
        self.save_workspaces();
    }

    /// 用户在首次设置中选择个人工作区后，再创建示例文档。
    pub(in crate::app) fn create_personal_workspace(&mut self) {
        if self.frame.bench.silent() || self.settings.standalone || !self.is_start_home() {
            return;
        }
        let Some(root) = plinth_config::managed_workspaces_root() else {
            self.notify(
                NoticeKind::Error,
                plinth_i18n::t!("workspace-setup-create-error").to_owned(),
            );
            return;
        };
        let name = plinth_i18n::t!("workspace-personal-name").to_owned();
        let legacy_personal = root.join("personal");
        let dir = if plinth_backend::fs::exists(&legacy_personal) {
            legacy_personal
        } else {
            root.join(plinth_config::sanitize_workspace_dir_name(&name))
        };
        self.create_managed_workspace_in(&dir, &name);
    }

    /// 打开新建工作区命名弹窗；确认后以输入名称创建对应文件夹与欢迎文档。
    pub(in crate::app) fn create_managed_workspace(&mut self) {
        let field = crate::app::TextField::default();
        self.show_form_dialog(
            crate::app::dialog::FormKind::NewWorkspace,
            field,
            crate::layout::DialogPart::Branch,
        );
    }

    /// 使用用户提供的名称 `name` 在应用托管目录下创建并激活新工作区。
    pub(in crate::app) fn create_named_managed_workspace(&mut self, name: &str) {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return;
        }
        let Some(root) = plinth_config::managed_workspaces_root() else {
            return;
        };
        let slug = plinth_config::sanitize_workspace_dir_name(trimmed);
        let mut suffix = 1usize;
        let dir = loop {
            let candidate = if suffix == 1 {
                root.join(&slug)
            } else {
                root.join(format!("{slug}-{suffix}"))
            };
            if !plinth_backend::fs::exists(&candidate) {
                break candidate;
            }
            suffix += 1;
        };
        if !self.settings.standalone {
            self.close_settings();
        }
        let zh = plinth_config::locale_is_chinese();
        let Ok(entry) = plinth_config::bootstrap_named_workspace(&dir, trimmed, zh) else {
            return;
        };
        self.activate_managed_workspace(entry);
    }

    /// 在指定目录 `dir` 创建并激活托管工作区（可供测试直接传入临时目录调用）。
    pub(crate) fn create_managed_workspace_in(&mut self, dir: &Path, name: &str) {
        let zh = plinth_config::locale_is_chinese();
        let Ok(entry) = plinth_config::bootstrap_managed_workspace(dir, name, zh) else {
            self.notify(
                NoticeKind::Error,
                plinth_i18n::t!("workspace-setup-create-error").to_owned(),
            );
            return;
        };
        self.activate_managed_workspace(entry);
    }

    fn activate_managed_workspace(&mut self, entry: plinth_config::WorkspaceEntry) {
        let path = entry.path.clone();
        self.registries.workspaces.upsert_managed(entry);
        self.save_workspaces();
        // 成功切换后由 register_opened_workspace 标记为当前工作区。取消时保留原窗口。
        let welcome = path.join("Welcome.md");
        if !plinth_backend::fs::is_file(&welcome) {
            self.switch_folder(&path);
            return;
        }
        let target = crate::cli::Target {
            path: welcome,
            line: None,
            col: None,
        };
        if !self.switch_folder_for(&path, std::slice::from_ref(&target))
            && self.editor.root() == Some(path.as_path())
        {
            self.open_path(&target.path);
        }
    }
}
