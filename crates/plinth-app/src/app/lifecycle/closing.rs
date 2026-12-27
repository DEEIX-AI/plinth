//! 关闭标签、切换目录和退出，以及有未保存修改时的「保存」「不保存」「取消」选择。

use plinth_editor::SaveConfirmation;
use plinth_i18n::t;

use crate::app::{AlertButton, AlertKey};

use super::*;

/// 要关闭的对象。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloseRequest {
    /// 指定的几个标签。
    Tabs(Vec<DocumentId>),
    /// 退出：关闭所有标签。
    Quit,
    /// 关闭窗口而不退出应用（macOS）：关闭所有标签和目录，隐藏窗口。
    CloseWindow,
    /// 切换到另一个目录：关闭所有标签，再打开该目录。
    Switch(PathBuf),
    /// 关闭目录，回到开始页。
    CloseFolder,
}

/// 提示框上被点击的按钮。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveChoice {
    /// 保存修改后再关闭。
    Save,
    /// 放弃修改并关闭。
    Discard,
    /// 取消，不关闭任何内容。
    Cancel,
}

impl SaveChoice {
    /// 提示框按钮的顺序，下标即按钮序号。
    ///
    /// `NSAlert` 的按钮按序号从右向左排列，因此从右向左依次为：保存（`↩`，默认按钮）、
    /// 取消（`Esc`）、不保存（`⌘D`）。
    const BUTTONS: [SaveChoice; 3] = [SaveChoice::Save, SaveChoice::Cancel, SaveChoice::Discard];

    /// 返回按钮序号 `index` 对应的选择；序号超出范围时视为取消。
    fn from_index(index: usize) -> SaveChoice {
        Self::BUTTONS
            .get(index)
            .copied()
            .unwrap_or(SaveChoice::Cancel)
    }
}

/// 正在询问的一次关闭请求：要关闭什么，其中哪些文档有未保存的修改。
#[derive(Debug, Clone)]
pub struct SavePrompt {
    /// 要执行的关闭请求。
    pub request: CloseRequest,
    /// 询问时的文档和版本，按保存顺序排列。
    pub dirty: Vec<SaveConfirmation>,
    /// 此次关闭没有列进提示、但已有可用备份的版本。
    covered: Vec<SaveConfirmation>,
}

impl App {
    /// 切换到目录 `folder` 后再打开 `targets` 里的文件，返回文件是否已交给别处打开。
    ///
    /// 切换立即完成时返回假，由调用方接着打开；目录开在另一个窗口里时交给那个窗口；还在询问
    /// （旧目录有未保存的修改、终端里有程序在运行）时记入 [`Closing::pending_open`]，切换完成后再打开。
    pub(in crate::app) fn switch_folder_for(
        &mut self,
        folder: &Path,
        targets: &[crate::cli::Target],
    ) -> bool {
        let folder =
            plinth_config::files::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
        self.closing.pending_open = None;
        self.switch_folder(&folder);
        if self.editor.root() == Some(folder.as_path()) {
            return false;
        }
        if self.forward_files(&folder, targets) {
            return true;
        }
        if self.closing_pending() {
            self.closing.pending_open = Some((folder, targets.to_vec()));
            return true;
        }
        false
    }

    fn forward_files(&self, folder: &Path, targets: &[crate::cli::Target]) -> bool {
        let Some(key) = self.link.shared.window_with(folder, self.link.key) else {
            return false;
        };
        for target in targets {
            self.link
                .shared
                .request(crate::plinth::Request::OpenFileIn(key, target.path.clone()));
        }
        true
    }

    /// 关闭第 `index` 个标签；有未保存的修改时先询问。
    pub(in crate::app) fn close_tab(&mut self, index: usize) {
        if let Some(doc) = self.editor.documents.get(index) {
            self.request_close(CloseRequest::Tabs(vec![doc.id]));
        }
    }

    /// 一次关闭多个标签：没有修改的直接关闭，有修改的合并为一次询问。
    pub(in crate::app) fn close_tabs(&mut self, ids: Vec<DocumentId>) {
        self.request_close(CloseRequest::Tabs(ids));
    }

    /// 处理退出请求：`⌘Q`、程序坞菜单中的「退出」、命令面板中的「退出」。
    ///
    /// 下次启动时打开当前目录（设置中关掉了「启动时打开上次的目录」时除外）。
    pub(crate) fn request_quit(&mut self) {
        if !self.confirm_terminal_quit(CloseRequest::Quit) {
            self.request_close(CloseRequest::Quit);
        }
    }

    /// 处理用户发起的退出：开了关闭前确认（`confirm_close`）时先询问，之后同
    /// [`App::request_quit`]。
    pub(crate) fn ask_quit(&mut self) {
        if !self.ask_before_close(CloseRequest::Quit) {
            self.request_quit();
        }
    }

    /// 处理关闭窗口：标题栏左侧的关闭按钮、`⇧⌘W`，以及没有标签时的 `⌘W`；开了关闭前确认
    /// 时先询问。
    pub(in crate::app) fn request_close_window(&mut self) {
        if !self.ask_before_close(CloseRequest::CloseWindow) {
            self.close_window_confirmed();
        }
    }

    /// 关闭最后一个窗口时是否自动退出进程（macOS 取决于设置，其余平台恒为是）。
    pub(crate) fn quits_on_last_window_close(&self) -> bool {
        !cfg!(target_os = "macos") || self.config.quit_on_last_window_close == Some(true)
    }

    /// 开了关闭前确认时弹出确认框并返回真，确认后由 [`ShellEvent::CloseConfirmed`] 继续
    /// `request`；没开、窗口已隐藏时返回假。
    fn ask_before_close(&mut self, request: CloseRequest) -> bool {
        if self.closing.confirming.is_some() {
            return true;
        }
        if self.config.confirm_close != Some(true) || self.window.hidden {
            return false;
        }
        let quits = request == CloseRequest::Quit
            || (!self.link.shared.others() && self.quits_on_last_window_close());
        let (message, button) = if quits {
            (t!("close-confirm-quit"), t!("cmd-quit"))
        } else {
            (t!("close-confirm-window"), t!("cmd-close-window"))
        };
        let buttons = vec![
            AlertButton::new(button),
            AlertButton::cancel(t!("common-cancel")),
        ];
        let asked = Some((t!("common-dont-ask"), false));
        let done = |i, never| {
            let decision = if i == 0 {
                ConfirmDecision::Confirm
            } else {
                ConfirmDecision::Cancel
            };
            Some(
                ShellEvent::CloseConfirmed {
                    decision,
                    ask: AskAgain::from_dont_ask(never),
                }
                .into(),
            )
        };
        if self.show_alert(message, "", buttons, asked, done) {
            self.closing.confirming = Some(request);
        }
        true
    }

    /// 关闭前确认的结果：确认时继续退出或关闭窗口；勾选「不再询问」并确认时关闭关闭前确认设置。
    pub(in crate::app) fn close_confirmed(&mut self, decision: ConfirmDecision, ask: AskAgain) {
        let ok = decision.confirmed();
        let never_ask = ask.suppress_future();
        let request = self.closing.confirming.take();
        if ok && never_ask {
            self.config.confirm_close = Some(false);
            self.save_config();
        }
        match request {
            Some(CloseRequest::Quit) if ok => self.request_quit(),
            Some(_) if ok => self.close_window_confirmed(),
            _ => {}
        }
    }

    /// 关闭窗口，不再询问是否关闭。
    ///
    /// macOS 上关闭窗口不退出应用：关闭目录和所有标签，隐藏窗口，应用留在程序坞中，点击
    /// 图标时窗口带着开始页回来，退出用 ⌘Q；其他平台上关闭窗口就是退出，还有别的窗口时只关闭
    /// 当前窗口。开着目录的窗口与退出一样不逐个询问，未保存的内容写入备份；没开目录的窗口逐个
    /// 询问。窗口关闭后其中的终端随之结束，有程序在运行时先确认；macOS 上终端继续运行，不确认。
    fn close_window_confirmed(&mut self) {
        if self.link.shared.others() {
            if !self.confirm_terminal_quit(CloseRequest::CloseWindow) {
                self.request_close(CloseRequest::CloseWindow);
            }
        } else if !self.quits_on_last_window_close() {
            self.request_close(CloseRequest::CloseWindow);
        } else {
            self.request_quit();
        }
    }

    /// 退出还没有结果：正在问要不要保存、在等另存为面板、在为关闭而格式化，或者在问要不要
    /// 结束终端里的程序。
    ///
    /// 应用层据此判断一次 ⌘Q 是还在进行还是被取消了。
    pub(crate) fn closing_pending(&self) -> bool {
        self.closing.prompt.is_some()
            || self.closing.continuation.is_some()
            || self.closing.confirming.is_some()
    }

    /// 是否正在为退出询问（要不要保存、要不要结束终端里的程序），而不是为别的关闭。
    pub(crate) fn quit_pending(&self) -> bool {
        let quits =
            |p: &Option<SavePrompt>| p.as_ref().is_some_and(|p| p.request == CloseRequest::Quit);
        quits(&self.closing.prompt)
            || quits(&self.closing.continuation)
            || self.closing.confirming == Some(CloseRequest::Quit)
    }

    /// 关闭目录（项目名菜单中的「关闭目录」）：先记录它的现场，再关闭所有标签和终端，回到开始页。
    pub(in crate::app) fn close_folder(&mut self) {
        if self.editor.workspace.is_none() {
            return;
        }
        self.remember_session();
        if !self.confirm_terminal_quit(CloseRequest::CloseFolder) {
            self.request_close(CloseRequest::CloseFolder);
        }
    }

    /// 处理关闭请求 `request`：没有修改的标签直接关闭，有未保存修改的先询问。
    ///
    /// 退出时先备份未保存的内容（热退出），已备份的文档不再询问。
    pub(in crate::app) fn request_close(&mut self, request: CloseRequest) {
        if !self.finish_property_picker() {
            return;
        }
        // 仅在关闭涉及正在后台保存的标签、或整窗/退出/切目录时才同步等待保存完成。
        let needs_wait = match &request {
            CloseRequest::Tabs(ids) => ids.iter().any(|&id| self.saving(id)),
            CloseRequest::Quit
            | CloseRequest::CloseWindow
            | CloseRequest::Switch(_)
            | CloseRequest::CloseFolder => true,
        };
        if needs_wait {
            self.wait_for_saves();
        }
        // 已经在询问时（例如提示框打开期间再次按 `⌘Q`）不再询问第二次。
        if self.closing.prompt.is_some() {
            return;
        }
        let restarting =
            request == CloseRequest::Quit && self.link.shared.restart_after_update.get();
        if restarting {
            for doc in &mut self.editor.documents {
                if doc.in_conflict()
                    || (doc.is_dirty() && (doc.check_overwrite() || doc.deleted_on_disk()))
                {
                    let id = doc.id;
                    self.block_update_restart(id);
                    return;
                }
            }
        }
        // 退出、关闭开着目录的窗口时先写入备份，已备份的文档不再询问（热退出），下次启动或再次
        // 打开该目录时恢复。没开目录的窗口关闭后，这些备份没有恢复的时机，因此逐个询问。
        let backed_up = match request {
            CloseRequest::Quit => self.back_up_for_quit(),
            CloseRequest::CloseWindow | CloseRequest::Switch(_)
                if self.editor.workspace.is_some() =>
            {
                self.back_up_for_quit()
            }
            _ => Default::default(),
        };
        let dirty: Vec<_> = self
            .editor
            .documents
            .iter()
            .filter(|d| d.is_dirty() && (restarting || !backed_up.contains(&d.id)))
            .filter(|d| match &request {
                // 其他窗格里还开着的文档只是去掉这里的标签，不用询问。
                CloseRequest::Tabs(ids) => {
                    ids.contains(&d.id) && !self.editor.panes.elsewhere(d.id)
                }
                CloseRequest::Quit
                | CloseRequest::CloseWindow
                | CloseRequest::Switch(_)
                | CloseRequest::CloseFolder => true,
            })
            .map(plinth_editor::Document::save_confirmation)
            .collect();

        // 没有修改的标签先关闭，只有剩下的才需要询问。
        let request = match request {
            CloseRequest::Tabs(ids) => {
                let clean: Vec<_> = ids
                    .iter()
                    .copied()
                    .filter(|id| !dirty.iter().any(|entry| entry.id == *id))
                    .collect();
                self.remove_tabs(&clean);
                CloseRequest::Tabs(dirty.iter().map(|entry| entry.id).collect())
            }
            other => other,
        };

        if dirty.is_empty() {
            self.finish_close(request);
            return;
        }

        let covered = self
            .editor
            .documents
            .iter()
            .filter(|doc| !restarting && backed_up.contains(&doc.id))
            .map(plinth_editor::Document::save_confirmation)
            .collect();
        self.closing.prompt = Some(SavePrompt {
            request,
            dirty,
            covered,
        });
        self.show_save_prompt();
    }

    /// 仅桌面端会归档正文，混合关闭时也只承诺保留非空文本。
    pub(in crate::app) fn discard_detail(&self, prompt: &SavePrompt) -> &'static str {
        #[cfg(not(target_arch = "wasm32"))]
        if prompt
            .dirty
            .iter()
            .filter_map(|entry| self.editor.document(entry.id))
            .any(super::discarded::can_archive)
        {
            return t!("workspace-close-save-recoverable");
        }
        #[cfg(target_arch = "wasm32")]
        let _ = prompt;
        t!("workspace-close-save-detail")
    }

    /// 弹出保存提示框。
    ///
    /// 没有窗口（测试中）时只保留 `Closing::prompt`，等待测试代码直接回答。
    fn show_save_prompt(&mut self) {
        let Some(prompt) = &self.closing.prompt else {
            return;
        };
        let names: Vec<String> = prompt
            .dirty
            .iter()
            .filter_map(|entry| self.editor.document(entry.id))
            .map(|d| d.name().into_owned())
            .collect();

        let detail = self.discard_detail(prompt);
        let (message, detail, save) = if let [name] = names.as_slice() {
            (
                t!("workspace-close-save-one", name = name.as_str()),
                detail.to_owned(),
                t!("workspace-close-save"),
            )
        } else {
            // 文件过多时只列出前 `SHOWN` 个，避免提示框高度超过屏幕。`SHOWN` 的单位为个，是经验值。
            const SHOWN: usize = 10;
            let mut list = names.iter().take(SHOWN).cloned().collect::<Vec<_>>();
            if names.len() > SHOWN {
                list.push(t!(
                    "workspace-close-more-files",
                    count = names.len() - SHOWN
                ));
            }
            (
                t!("workspace-close-save-many", count = names.len()),
                format!("{}\n\n{detail}", list.join("\n")),
                t!("workspace-close-save-all"),
            )
        };

        // 没有窗口（测试中）时不弹出，由测试直接回答（`answer_save_prompt`）。
        if self.window.handle.is_none() {
            return;
        }
        let buttons = vec![
            AlertButton::new(save),
            AlertButton::cancel(t!("common-cancel")),
            AlertButton {
                key: Some(AlertKey::Command('d')),
                ..AlertButton::new(t!("workspace-close-dont-save"))
            },
        ];
        let shown = self.show_alert(&message, &detail, buttons, None, move |index, _| {
            Some(UserEvent::Disk(crate::app::DiskEvent::SaveChoice(
                SaveChoice::from_index(index),
            )))
        });
        // 窗口上已有其他面板，提示框没有弹出：放弃这次询问，不关闭任何内容。
        if !shown {
            self.closing.prompt = None;
        }
    }

    /// 对话框或另存为面板等待期间，未在原确认范围内的稿件不能随窗口一起消失。
    pub(in crate::app) fn close_needs_review(&mut self, prompt: &SavePrompt) -> bool {
        let changed = self.editor.documents.iter().find(|doc| {
            let affected = match &prompt.request {
                CloseRequest::Tabs(ids) => {
                    ids.contains(&doc.id) && !self.editor.panes.elsewhere(doc.id)
                }
                _ => true,
            };
            affected
                && doc.is_dirty()
                && !prompt
                    .dirty
                    .iter()
                    .chain(&prompt.covered)
                    .any(|entry| entry.matches(doc))
        });
        let Some(doc) = changed else {
            return false;
        };
        if prompt.request == CloseRequest::Quit && self.link.shared.restart_after_update.get() {
            self.block_update_restart(doc.id);
        } else {
            self.request_close(prompt.request.clone());
        }
        true
    }

    /// 处理提示框上的选择 `choice`：取消则不做任何事，不保存则直接关闭，保存则先保存再关闭。
    pub(in crate::app) fn answer_save_prompt(&mut self, choice: SaveChoice) {
        let Some(prompt) = self.closing.prompt.take() else {
            return;
        };

        match choice {
            SaveChoice::Cancel => self.closing.pending_open = None,
            _ if self.close_needs_review(&prompt) => return,
            SaveChoice::Discard => {
                #[cfg(not(target_arch = "wasm32"))]
                if let Err(error) =
                    self.archive_discarded_drafts(prompt.dirty.iter().map(|entry| entry.id))
                {
                    self.closing.pending_open = None;
                    self.notify(
                        NoticeKind::Error,
                        t!("workspace-backup-failed", error = error.to_string()),
                    );
                    return;
                }
                if prompt.request == CloseRequest::Quit {
                    self.closing.quit_discard = prompt.dirty;
                }
                self.finish_close(prompt.request);
            }
            SaveChoice::Save => self.save_then_close(prompt),
        }

        self.request_redraw();
    }

    fn block_update_restart(&mut self, id: DocumentId) {
        self.raise();
        if let Some(doc) = self.editor.document(id) {
            let name = doc.name();
            self.flash(t!("workspace-update-save-first", name = name.as_ref()));
        }
    }

    /// 其他窗口等待保存确认期间，之前确认过的文档也可能再次被编辑。
    pub(crate) fn still_ready_to_restart(&mut self) -> bool {
        self.wait_for_saves();
        if let Some(doc) = self
            .editor
            .documents
            .iter()
            .find(|d| d.in_conflict() || (d.is_dirty() && !self.closing.discarded(d)))
        {
            self.block_update_restart(doc.id);
            return false;
        }
        self.closing.quit_requested
    }

    /// 按顺序保存 `prompt.dirty` 中的文档，全部保存后再执行关闭。
    ///
    /// 遇到未命名的文档时弹出「另存为」面板，选好路径后由 `on_picked` 回到这里；开启了保存时
    /// 格式化的文档先格式化，格式化并保存完成后由 `save_with_note` 回到这里。保存失败时中止，
    /// 不关闭。
    pub(in crate::app) fn save_then_close(&mut self, mut prompt: SavePrompt) {
        while let Some(entry) = prompt.dirty.first() {
            let id = entry.id;
            let Some(doc) = self.editor.document(id).filter(|d| d.is_dirty()) else {
                prompt.dirty.remove(0);
                continue;
            };

            if doc.path.is_none() {
                self.closing.continuation = Some(prompt);
                self.pick(Pick::SaveAs(id));
                return;
            }
            if prompt.request == CloseRequest::Quit
                && self.link.shared.restart_after_update.get()
                && doc.deleted_on_disk()
            {
                self.block_update_restart(id);
                return;
            }
            if !self.save_document(id, None) {
                return;
            }
            prompt.dirty.remove(0);
        }

        if !self.close_needs_review(&prompt) {
            self.finish_close(prompt.request);
        }
    }

    /// 在所有未保存的修改都已保存或放弃之后，执行 `request` 对应的关闭。
    fn finish_close(&mut self, request: CloseRequest) {
        match request {
            CloseRequest::Tabs(ids) => {
                self.remove_tabs(&ids);
                if self.is_start_home() {
                    // 下一个操作可能直接接管工作区，不能等下一轮定时备份才清理已确认的草稿。
                    self.discard_folder_backups();
                }
                self.ensure_default_home_tab();
            }
            // 退出时不关闭标签：退出前还需要把标签记入现场。
            CloseRequest::Quit => {
                // 其他窗口或安装程序仍可能取消重启，等真正退出时再清理恢复副本。
                if !self.link.shared.restart_after_update.get() {
                    self.quit_backups();
                }
                self.closing.quit_requested = true;
            }
            CloseRequest::CloseWindow => self.close_window_now(),
            CloseRequest::Switch(folder) => {
                // 等待保存或终端确认期间，目录可能已被移动，或已在另一个窗口打开。
                let pending = self
                    .closing
                    .pending_open
                    .take()
                    .filter(|(to, _)| to == &folder);
                if self.focus_window_with(&folder) {
                    if let Some((_, targets)) = pending {
                        self.forward_files(&folder, &targets);
                    }
                    return;
                }
                let Some(workspace) = self.prepare_folder(&folder) else {
                    return;
                };
                if workspace.root != folder {
                    self.notify(
                        NoticeKind::Warning,
                        t!("workspace-switch-folder-changed").to_owned(),
                    );
                    return;
                }
                if self.editor.workspace.is_some() {
                    self.quit_backups();
                    self.remember_session();
                    self.leave_backups_on_disk();
                } else {
                    // 无目录窗口的修改已逐项确认。换锁前清掉自己的备份，避免延迟删除其他窗口的草稿。
                    self.discard_folder_backups();
                    if self.window.standalone_doc {
                        self.remember_window();
                    }
                }
                self.remove_all_tabs();
                self.close_all_terminal_tabs();
                self.open_prepared_folder(workspace, true);
                if let Some((_, targets)) = pending {
                    self.open_files(&targets);
                }
            }
            CloseRequest::CloseFolder => {
                self.remove_all_tabs();
                self.close_all_terminal_tabs();
                self.set_terminal_open(false);
                // 放开备份锁之前删掉已写的备份：询问过的文档都已保存或放弃。
                self.discard_folder_backups();
                self.close_folder_now();
            }
        }
        self.relayout();
        self.request_redraw();
    }

    /// 关闭窗口而不退出应用（macOS）；询问过的文档都已保存或放弃。
    ///
    /// 与退出时一样留下已备份的内容，并记下目录的现场；再把这些备份交给磁盘保管（不随标签
    /// 关闭而删除），关闭所有标签和目录，隐藏窗口。`state.last` 保留，窗口记住这个目录：点击
    /// 程序坞图标重新打开窗口、或下次启动时，标签和未保存的内容都恢复。
    fn close_window_now(&mut self) {
        self.remember_window();
        self.quit_backups();
        self.remember_session();
        self.leave_backups_on_disk();
        self.remove_all_tabs();
        let folder = self.editor.root().map(Path::to_path_buf);
        if folder.is_some() {
            self.close_folder_keeping_last();
        }
        self.close_settings();
        self.hide_window();
        self.window.reopen_folder = folder;
    }

    fn remove_all_tabs(&mut self) {
        // 各窗格的文档都关掉：先合并成一个窗格。
        self.unsplit_editor();
        let ids: Vec<DocumentId> = self.editor.documents.iter().map(|d| d.id).collect();
        self.remove_tabs(&ids);
    }

    /// 直接关闭文档 `ids`，各窗格里的标签都去掉，不询问；用于文件删掉了、另存为覆盖了它。
    pub(in crate::app) fn close_documents(&mut self, ids: &[DocumentId]) {
        for &id in ids {
            let panes: Vec<_> = (self.editor.panes.others.iter())
                .filter(|p| p.tabs.contains(&id))
                .map(|p| p.id)
                .collect();
            for pane in panes {
                self.editor.remove_from_pane(pane, id);
            }
        }
        self.remove_tabs(ids);
    }

    /// 直接关闭 `ids` 对应的标签，不询问。
    ///
    /// 全部关完以后才重新排版一次：逐个排版时，中途轮到当前的每个文档都会按自动换行整篇折一遍，
    /// 下一步又被关掉。
    pub(in crate::app) fn remove_tabs(&mut self, ids: &[DocumentId]) {
        let previous = self.editor.active().map(|doc| doc.id);
        let return_to = self
            .editor
            .active()
            .filter(|doc| ids.contains(&doc.id))
            .and_then(|doc| self.preview.markdown.link_sources.get(&doc.id))
            .copied()
            .filter(|id| !ids.contains(id));
        let mut closed = false;
        for id in ids {
            if let Some(index) = self.editor.index_of(*id) {
                self.remove_tab(index);
                closed = true;
            }
        }
        if closed {
            self.finish_document_switch(previous);
            // 前台窗格的标签都关掉了：窗格跟着去掉。
            self.drop_empty_pane();
            self.forget_closed_panes();
            if let Some(index) = return_to.and_then(|id| self.editor.index_of(id)) {
                self.activate_tab(index);
            } else {
                if self.window.standalone_doc {
                    self.reveal_active();
                }
                self.relayout();
                self.request_redraw();
            }
        }
    }

    /// 直接关闭标签 `id`，不询问、不播放关闭动画、不记入最近关闭的标签；用于替换预览标签。
    pub(in crate::app) fn discard_tab(&mut self, id: DocumentId) {
        let Some(index) = self.editor.index_of(id) else {
            return;
        };
        let previous = self.editor.active().map(|doc| doc.id);
        if let Some(doc) = self.editor.close(index) {
            self.finish_document_switch(previous);
            self.disk.loads.text_scrolls.remove(&doc.id);
            self.preview.markdown.forget(doc.id);
        }
        self.bars.search.reset_position();
        self.check_waiting();
    }

    /// 直接关闭第 `index` 个标签，不询问，也不重新排版（由 [`App::remove_tabs`] 统一排版）。
    fn remove_tab(&mut self, index: usize) {
        if let Some(doc) = self.editor.documents.get(index) {
            let doc_id = doc.id;
            let caret = doc.selection.head;
            let path = doc.path.clone();
            let draft = if path.is_none() && doc.holds_file_text() && doc.text().end_pos() > 0 {
                doc.text().rope().map(|r| {
                    (
                        r.to_string(),
                        doc.highlighter.language(),
                        doc.preview_mode(),
                    )
                })
            } else {
                None
            };
            let pane = if index < self.editor.tab_count() {
                Some(self.editor.panes.focused)
            } else {
                self.editor
                    .panes
                    .tree
                    .panes()
                    .into_iter()
                    .find(|&p| self.editor.pane_tabs(p).0.contains(&doc_id))
            };
            self.remember_closed(path, draft, caret, pane);
        }
        self.animate_tab_close(index);
        // 不是前台窗格的标签：已经从各窗格去掉了，文档直接关掉。
        let closed = match self.editor.documents.get(index) {
            Some(doc) if index >= self.editor.tab_count() => self.editor.close_everywhere(doc.id),
            _ => self.editor.close(index),
        };
        if let Some(doc) = closed {
            self.disk.loads.text_scrolls.remove(&doc.id);
            self.preview.markdown.forget(doc.id);
        }
        self.bars.search.reset_position();
        self.check_waiting();
        self.close_empty_editor_tools();
    }

    fn close_empty_editor_tools(&mut self) {
        if self.editor.documents.is_empty() {
            // 最后一个标签关闭后，查找条和跳转条随之关闭。「只显示匹配的行」也必须关闭，
            // 否则之后打开其他文件并查找下一个时，该文件会因残留的筛选状态而被隐藏一部分行。
            self.bars.find.open = false;
            self.bars.find.filter_lines = false;
            let goto_open = self.bars.dismiss_prompt();

            // 文件树中输入名字同样使用 `Focus::Prompt`；只有跳转条打开时，该焦点才属于跳转条。
            if matches!(self.focus, Focus::Search | Focus::Replace)
                || (goto_open && self.focus == Focus::Prompt)
            {
                self.focus = Focus::Editor;
            }
            if self.is_start_home() {
                // 保留独立窗口的会话归属，避免从空白页退出时清空上一次工作区。
                self.clear_parent_tree();
                self.set_sidebar(false);
                if self.focus_in_sidebar() || self.focus == Focus::Outline {
                    self.focus = Focus::Editor;
                }
            }
        }
    }

    /// Removes a tab for a transfer once the receiving window is ready.
    pub(crate) fn take_tab_for_window(
        &mut self,
        id: DocumentId,
    ) -> Option<plinth_editor::Document> {
        let index = self.editor.index_of(id)?;
        if self.editor.documents[index].is_pending() || self.saving(id) {
            return None;
        }
        let doc = self.editor.close_everywhere(id)?;
        self.tabs.marked.retain(|tab| *tab != id);
        self.disk.loads.text_scrolls.remove(&id);
        self.preview.markdown.forget(id);
        self.bars.search.reset_position();
        self.close_empty_editor_tools();
        self.drop_empty_pane();
        self.forget_closed_panes();
        if self.window.standalone_doc {
            self.reveal_active();
        }
        self.relayout();
        self.request_redraw();
        Some(doc)
    }

    /// 从源窗口取走或复制标签，供跨窗口移动或分离为新窗口使用。
    pub(crate) fn take_or_copy_tab_for_window(
        &mut self,
        id: DocumentId,
        copy: bool,
    ) -> Option<TransferredTab> {
        if !copy {
            return self
                .take_tab_for_window(id)
                .map(|doc| TransferredTab::Document(Box::new(doc)));
        }
        let doc = self.editor.document(id)?;
        if doc.is_pending() || self.saving(id) {
            return None;
        }
        if let Some(path) = &doc.path {
            return Some(TransferredTab::CopyFile {
                path: path.clone(),
                caret: doc.selection.head,
            });
        }
        if !doc.holds_file_text() {
            return None;
        }
        let text = doc.text().rope()?.to_string();
        Some(TransferredTab::CopyUntitled {
            text,
            language: doc.highlighter.language(),
            preview_mode: doc.preview_mode(),
            caret: doc.selection.head,
        })
    }

    pub(crate) fn receive_tab_from_window(&mut self, doc: plinth_editor::Document) {
        let index = self.editor.adopt_document(doc);
        self.activate_tab(index);
    }

    /// 把跨窗口转移或复制的多页标签接入当前窗口，并激活原来选中的那一页。
    pub(crate) fn receive_transferred_tabs(&mut self, items: Vec<(bool, TransferredTab)>) {
        let mut active_index = None;
        for (is_active, item) in items {
            if let Some(new_id) = self.receive_transferred_tab(item)
                && is_active
            {
                active_index = self.editor.index_of(new_id);
            }
        }
        if let Some(index) = active_index {
            self.activate_tab(index);
        }
    }

    /// 把跨窗口转移来的文档或副本接入当前窗口，返回接收后的文档 ID。
    pub(crate) fn receive_transferred_tab(&mut self, item: TransferredTab) -> Option<DocumentId> {
        match item {
            TransferredTab::Document(doc) => {
                let index = self.editor.adopt_document(*doc);
                self.activate_tab(index);
                self.editor.documents.get(index).map(|d| d.id)
            }
            TransferredTab::CopyFile { path, caret } => {
                self.open_path_then(&path.clone(), move |app| {
                    if let Some(doc) = app.editor.active_mut()
                        && doc.path.as_deref() == Some(path.as_path())
                    {
                        let end = doc.text().end_pos();
                        doc.selection = Selection::point(caret.min(end));
                    }
                });
                self.editor.active().map(|d| d.id)
            }
            TransferredTab::CopyUntitled {
                text,
                language,
                preview_mode,
                caret,
            } => {
                self.restore_untitled_tab(text, language, preview_mode, caret);
                self.editor.active().map(|d| d.id)
            }
        }
    }

    fn restore_untitled_tab(
        &mut self,
        text: String,
        language: &'static plinth_syntax::Language,
        preview_mode: plinth_editor::PreviewMode,
        caret: usize,
    ) {
        self.new_file();
        if let Some(doc) = self.editor.active_mut() {
            doc.choose_language(language);
        }
        if !text.is_empty() {
            self.run(Command::Insert(text));
        }
        let preferred_markdown = self.preferred_markdown_mode();
        if let Some(doc) = self.editor.active_mut() {
            let kind = plinth_editor::PreviewKind::of(language);
            if kind == Some(plinth_editor::PreviewKind::Markdown) {
                doc.set_preview_mode(preferred_markdown);
            } else if kind.is_some() {
                doc.set_preview_mode(preview_mode);
            }
            let end = doc.text().end_pos();
            doc.selection = Selection::point(caret.min(end));
        }
        self.ensure_caret_visible();
        self.relayout();
        self.request_redraw();
    }

    /// 记录已关闭的标签（路径或非空未命名草稿、光标位置与所在窗格）；同一个文件只保留最近一次。
    fn remember_closed(
        &mut self,
        path: Option<PathBuf>,
        draft: Option<(
            String,
            &'static plinth_syntax::Language,
            plinth_editor::PreviewMode,
        )>,
        caret: usize,
        pane: Option<plinth_editor::PaneId>,
    ) {
        // 最多保留的已关闭标签数（个，经验值），超出时丢弃最早的。
        const MAX_CLOSED: usize = 20;

        let entry = if let Some(path) = path {
            self.history.closed.retain(|c| {
                !matches!(&c.content, crate::app::workspace::ClosedTabContent::File(p) if *p == path)
            });
            crate::app::workspace::ClosedTab {
                content: crate::app::workspace::ClosedTabContent::File(path),
                caret,
                pane,
            }
        } else if let Some((text, language, preview_mode)) = draft {
            crate::app::workspace::ClosedTab {
                content: crate::app::workspace::ClosedTabContent::Untitled {
                    text,
                    language,
                    preview_mode,
                },
                caret,
                pane,
            }
        } else {
            return;
        };
        self.history.closed.push(entry);
        if self.history.closed.len() > MAX_CLOSED {
            self.history.closed.remove(0);
        }
    }

    /// 重新打开最近关闭的标签（`⇧⌘T`），恢复原分屏窗格、未命名草稿内容与关闭时的光标位置。
    ///
    /// 文件已不存在时跳过该项，继续向更早的记录查找；文件已经打开时直接切换到该标签。
    /// 没有可重新打开的标签时在状态栏提示。
    pub(in crate::app) fn reopen_closed(&mut self) {
        while let Some(entry) = self.history.closed.pop() {
            let focus_origin = |app: &mut App| {
                if let Some(pane) = entry.pane
                    && app.editor.panes.tree.panes().contains(&pane)
                {
                    app.focus_pane(pane);
                }
            };
            match entry.content {
                crate::app::workspace::ClosedTabContent::File(path) => {
                    if !self.may_be_file(&path) {
                        continue;
                    }
                    focus_origin(self);
                    let caret = entry.caret;
                    // 读好以后再恢复光标位置。
                    self.open_path_then(&path.clone(), move |app| {
                        if let Some(doc) = app.editor.active_mut()
                            && doc.path.as_deref() == Some(path.as_path())
                        {
                            let end = doc.text().end_pos();
                            doc.selection = Selection::point(caret.min(end));
                        }
                        app.ensure_caret_visible();
                    });
                    self.request_redraw();
                    return;
                }
                crate::app::workspace::ClosedTabContent::Untitled {
                    text,
                    language,
                    preview_mode,
                } => {
                    focus_origin(self);
                    self.restore_untitled_tab(text, language, preview_mode, entry.caret);
                    return;
                }
            }
        }

        self.flash(t!("workspace-reopen-tab-none"));
    }
}

/// 跨窗口转移或复制的一页标签载荷。
pub(crate) enum TransferredTab {
    Document(Box<plinth_editor::Document>),
    CopyFile {
        path: PathBuf,
        caret: usize,
    },
    CopyUntitled {
        text: String,
        language: &'static plinth_syntax::Language,
        preview_mode: plinth_editor::PreviewMode,
        caret: usize,
    },
}

/// 关闭与退出流程的状态：进行中的保存确认、终端确认，以及是否已可以退出。
#[derive(Default)]
pub struct Closing {
    /// 仅允许丢弃用户在本次退出或更新重启中明确放弃的版本。
    pub(crate) quit_discard: Vec<SaveConfirmation>,
    /// 正在询问「要保存修改吗」。
    pub(crate) prompt: Option<SavePrompt>,
    /// 已选择「保存」、正在等待另存为面板：保存完成后继续处理余下的步骤。
    pub(crate) continuation: Option<SavePrompt>,
    /// 正在确认关闭（关闭前确认，或结束终端中运行的程序）时，确认后要执行的关闭（退出或
    /// 关闭窗口）。
    ///
    /// 为 `Some` 期间，退出流程尚未得出结果（见 [`crate::plinth`]）。
    pub(crate) confirming: Option<CloseRequest>,
    /// 退出前的处理均已完成；当前一轮事件处理结束后退出。
    pub(crate) quit_requested: bool,
    /// 切换到目录 `.0` 还在询问中（要不要保存、要不要结束终端里的程序）时，切换完成后要打开的文件
    /// `.1`；没有待打开的文件时为 `None`。
    ///
    /// 先打开的话，文件会打开在旧目录里，确认切换时又随旧目录的标签一起关掉。
    pub(crate) pending_open: Option<(PathBuf, Vec<crate::cli::Target>)>,
}

impl Closing {
    pub(super) fn discarded(&self, doc: &plinth_editor::Document) -> bool {
        self.quit_discard.iter().any(|choice| choice.matches(doc))
    }

    pub(crate) fn cancel_restart(&mut self) {
        self.quit_discard.clear();
        // 面板的回调可能稍后才到。只撤回退出请求，不影响普通的关标签或另存为。
        self.prompt.take_if(|p| p.request == CloseRequest::Quit);
        self.continuation
            .take_if(|p| p.request == CloseRequest::Quit);
        self.confirming.take_if(|r| *r == CloseRequest::Quit);
    }
}
