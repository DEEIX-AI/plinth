//! 状态栏右侧可点击的项：只读开关、缩进、行尾、编码、语言、更新和设置。
//!
//! 点击缩进、行尾、编码、语言或只读开关时，在该项处弹出系统菜单。

use plinth_core::{Indent, LineEnding};
use plinth_editor::encoding::CHOICES;
use plinth_editor::{DocumentId, Encoding, EncodingRead, PreviewMode};
use plinth_i18n::t;

use super::*;
use crate::app::input::context_menu::{MenuTarget, indent_size_title};
use crate::app::status::breadcrumb::MENU_TITLE_INSET;
use crate::app::workspace::watch::DiskBack;

/// 状态栏右侧可点击的项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusItem {
    /// 缩进：空格还是制表符，以及缩进宽度。
    Indent,
    /// 换行符：`LF` 或 `CRLF`。
    LineEnding,
    /// 文档的保存编码。
    Encoding,
    /// 文档的语言：手动改用别的语言（没保存过的文件选了语言才能格式化），或按文件名重新识别。
    Language,
    /// 设置按钮（始终在最右边）：点了打开设置。
    Settings,
    /// 后台检查找到了新版本：点了打开更新窗口。
    Update,
    /// 只读开关：菜单中可把当前文件或全部文件设为只读，或恢复为可以编辑。
    ReadOnly,
    /// 字数统计：点击弹出完整字数统计卡片及统计单位切换菜单。
    Words,
    /// 界面缩放比例：点击弹出缩放档位选择菜单。
    Zoom,
    /// 反向链接计数：点击在侧栏中打开反向链接列表。
    Backlinks,
    /// 标题大纲：点击弹出当前文档标题跳转菜单。
    HeadingOutline,
    /// 光标位置：点击打开跳转行号栏。
    Position,
    /// 保存状态：点击查看文件状态、版本历史、文件管理器定位与只读切换。
    SaveState,
    /// 拼写检查状态：点击跳至首个问题、重新检查或开关即时拼写检查。
    SpellCheck,
    /// 合并的编码与行尾项：点击切换 LF/CRLF 或重新打开/另存编码。
    EncodingEol,
    /// 专注模式图标开关。
    FocusMode,
    /// 打字机模式图标开关。
    TypewriterMode,
    /// 文字方向选择器（`Auto / LTR / RTL`）。
    TextDirection,
}

/// 返回状态栏上显示的缩进文案，例如「空格: 4」「制表符长度: 4」。
///
/// 制表符缩进时，数字为一个制表符占的列数 `tab_width`。
pub fn indent_label(indent: Indent, tab_width: usize) -> String {
    match indent {
        Indent::Spaces(n) => t!("workspace-status-spaces", size = n),
        Indent::Tabs => format!("{}: {tab_width}", indent_size_title(indent)),
    }
}

impl App {
    /// 响应状态栏上 `item` 的点击：在该项处弹出菜单；设置按钮直接打开设置。
    ///
    /// 分支名弹出的是提交视图里同一个分支选择器（往上展开），不另做一套菜单：切换、新建、同步都
    /// 在一处。
    pub(in crate::app) fn open_status_menu(&mut self, item: StatusItem) {
        if item == StatusItem::Settings {
            return self.open_settings();
        }
        if item == StatusItem::Update {
            #[cfg(not(target_arch = "wasm32"))]
            if self.window_update().is_some_and(WindowUpdate::enabled) {
                self.click_update();
            }
            return;
        }
        if item == StatusItem::Backlinks {
            use crate::app::workspace::right_sidebar::{RightPanel, tools::Tool};
            self.panels.right_sidebar.tools.links_filter =
                crate::app::workspace::right_sidebar::tools::LinksFilter::Incoming;
            self.open_right_panel(RightPanel::Tool(Tool::Links));
            return;
        }
        if item == StatusItem::Position {
            self.open_goto();
            return;
        }
        if item == StatusItem::FocusMode {
            let next = match self.config.markdown_focus_mode() {
                plinth_config::FocusMode::Off => plinth_config::FocusMode::Sentence,
                plinth_config::FocusMode::Sentence => plinth_config::FocusMode::Paragraph,
                plinth_config::FocusMode::Paragraph => plinth_config::FocusMode::Off,
            };
            self.set_markdown_focus_mode(next);
            return;
        }
        if item == StatusItem::TypewriterMode {
            self.settings_toggle(crate::layout::Setting::MarkdownTypewriter);
            return;
        }
        let Some(rect) = self
            .hits
            .status
            .rect_of(&crate::app::hits::StatusHit::Item(item))
        else {
            return;
        };
        let right_side = matches!(
            item,
            StatusItem::Words | StatusItem::TextDirection | StatusItem::Zoom
        );
        let anchor = if right_side {
            (rect.right(), rect.y - 4.0)
        } else {
            (rect.x - MENU_TITLE_INSET, rect.y - 4.0)
        };
        match item {
            StatusItem::Words => {
                self.prepare_word_stats();
                self.open_button_menu(MenuButton::Status(item), MenuTarget::StatusWords, anchor);
                return;
            }
            StatusItem::HeadingOutline => {
                self.prepare_heading_menu();
                self.open_button_menu(
                    MenuButton::Status(item),
                    MenuTarget::StatusHeadingOutline,
                    anchor,
                );
                return;
            }
            StatusItem::SpellCheck => {
                self.open_button_menu(
                    MenuButton::Status(item),
                    MenuTarget::StatusSpellCheck,
                    anchor,
                );
                return;
            }
            StatusItem::TextDirection => {
                self.open_button_menu(
                    MenuButton::Status(item),
                    MenuTarget::StatusTextDirection,
                    anchor,
                );
                return;
            }
            StatusItem::Zoom => {
                self.open_button_menu(MenuButton::Status(item), MenuTarget::Zoom, anchor);
                return;
            }
            _ => {}
        }
        let target = match (item, self.editor.active().map(|d| d.id)) {
            (_, None) => return,
            (StatusItem::Indent, Some(id)) => MenuTarget::Indent(id),
            (StatusItem::LineEnding, Some(id)) => MenuTarget::LineEnding(id),
            (StatusItem::Encoding, Some(id)) => MenuTarget::Encoding(id),
            (StatusItem::EncodingEol, Some(id)) => MenuTarget::StatusEncodingEol(id),
            (StatusItem::SaveState, Some(id)) => MenuTarget::StatusSaveState(id),
            (StatusItem::Language, Some(id)) => MenuTarget::Language(id),
            (StatusItem::ReadOnly, Some(id)) => MenuTarget::ReadOnly(id),
            (
                StatusItem::Settings
                | StatusItem::Update
                | StatusItem::Words
                | StatusItem::Zoom
                | StatusItem::Backlinks
                | StatusItem::HeadingOutline
                | StatusItem::Position
                | StatusItem::SpellCheck
                | StatusItem::FocusMode
                | StatusItem::TypewriterMode
                | StatusItem::TextDirection,
                _,
            ) => return,
        };
        // 在打开文件详情时读取日期，避免为了状态栏文字在每帧访问磁盘。
        if item == StatusItem::SaveState {
            let path = self.editor.active().and_then(|doc| doc.path.clone());
            self.active_file_date_secs(path.as_deref());
        }
        self.open_button_menu(MenuButton::Status(item), target, anchor);
    }

    /// 打开当前文档的「通过编码重新打开」或「通过编码保存」菜单（文件菜单/命令面板触发）。
    pub(in crate::app) fn open_encoding_action_menu(&mut self, reopen: bool) {
        let Some(id) = self.editor.active().map(|d| d.id) else {
            return;
        };
        let target = if reopen {
            MenuTarget::ReopenEncoding(id)
        } else {
            MenuTarget::SaveEncoding(id)
        };
        let rect = self.layout.editor;
        self.open_context_menu(target, (rect.x + 24.0, rect.y + 8.0));
    }

    /// 执行状态栏菜单中选中的 `command`；`id` 不再是当前文档时忽略。
    pub(in crate::app) fn run_status_command(&mut self, command: MenuCommand, id: DocumentId) {
        if self.editor.active().map(|d| d.id) != Some(id) {
            return;
        }
        match command {
            MenuCommand::ReadOnly(on) => self.set_read_only(id, on),
            MenuCommand::ReadOnlyAll(on) => self.set_read_only_all(on),
            MenuCommand::IndentUsingSpaces => self.use_indent(false),
            MenuCommand::IndentUsingTabs => self.use_indent(true),
            MenuCommand::IndentSize(size) => {
                if let Some(doc) = self.editor.active_mut() {
                    doc.set_indent_size(size);
                }
                self.relayout();
            }
            MenuCommand::ConvertToSpaces => self.convert_indentation(false),
            MenuCommand::ConvertToTabs => self.convert_indentation(true),
            MenuCommand::DetectIndentation => self.detect_indentation(),
            MenuCommand::LineEnding(eol) => self.change_line_ending(eol),
            MenuCommand::ReopenEncoding(i) => {
                if let Some(&(encoding, _)) = CHOICES.get(i) {
                    self.ask_reopen_with_encoding(id, encoding);
                }
            }
            MenuCommand::SaveEncoding(i) => {
                if let Some(&(encoding, _)) = CHOICES.get(i) {
                    self.save_with_encoding(encoding);
                }
            }
            MenuCommand::UseLanguage(i) => {
                if let Some(&language) = plinth_syntax::languages().get(i) {
                    self.use_language(language);
                }
            }
            MenuCommand::UsePlainText => self.use_language(plinth_syntax::detect("")),
            MenuCommand::DetectLanguage => {
                let name = self
                    .editor
                    .active()
                    .and_then(|d| d.path.as_deref()?.file_name());
                if let Some(name) = name.and_then(|n| n.to_str()) {
                    self.use_language(plinth_syntax::detect(name));
                }
            }
            _ => {}
        }
    }

    /// 请求按 `encoding` 重新打开文档 `id`。
    ///
    /// 文档有未保存的修改时，先弹出确认框，用户选择「放弃更改并重新打开」后才执行。
    pub(super) fn ask_reopen_with_encoding(&mut self, id: DocumentId, encoding: Encoding) {
        let Some(doc) = self.editor.document(id) else {
            return;
        };
        if !doc.is_dirty() {
            self.reopen_with_encoding(id, encoding);
            return;
        }
        if self.window.handle.is_some() {
            let message = t!("workspace-reopen-confirm");
            let detail = t!("workspace-reopen-confirm-detail");
            let button = t!("workspace-reopen-discard");
            // 确认只适用于弹窗时的草稿。原生弹窗的应答会排队，不能等读盘时才记录版本。
            let confirmation = Arc::new(doc.save_confirmation());
            self.show_confirm(message, detail, button, move |ok| {
                ok.then(|| {
                    crate::app::DiskEvent::ReopenEncoding(Arc::clone(&confirmation), encoding)
                        .into()
                })
            });
            return;
        }
        // 没有窗口（测试中）无法弹出确认框，改为在状态栏提示原因。
        self.flash(t!("workspace-reopen-dirty"));
    }

    /// 按 `encoding` 重新读取文档 `id`，丢弃未保存的修改。
    ///
    /// 读取和解码在后台进行，只采用该文档最近一次发出的这类读取。读好后由
    /// [`App::finish_reopen_with_encoding`] 换入。
    pub(in crate::app) fn reopen_with_encoding(&mut self, id: DocumentId, encoding: Encoding) {
        let Some(doc) = self.editor.document(id) else {
            return;
        };
        match doc.begin_reopen_with_encoding(encoding) {
            Ok(job) => {
                let ticket = self.disk.rereads.reencodes.issue(id);
                let sender = self.disk.rereads.results.0.clone();
                self.spawn_then(BackgroundJob::Reread, move || {
                    let _ = sender.send((id, ticket, DiskBack::Reencoded(job.read())));
                });
            }
            Err(reason) => {
                self.notify(
                    NoticeKind::Error,
                    t!("workspace-reopen-failed", error = reason),
                );
                self.request_redraw();
            }
        }
    }

    /// 换入按用户选择的编码读好的文档 `id` 的内容 `read`。
    ///
    /// 内容无法完整解码时文档以只读方式打开，并在状态栏提示；读取失败时在编辑区提示原因。读取
    /// 期间文档被编辑过时不换入。
    pub(in crate::app) fn finish_reopen_with_encoding(
        &mut self,
        id: DocumentId,
        read: EncodingRead,
    ) {
        let Some(doc) = self.editor.document_mut(id) else {
            return;
        };
        let encoding = read.encoding();
        match doc.finish_reopen_with_encoding(read) {
            Ok(true) => {
                let damaged = doc.encoding == Encoding::Lossy;
                if self.editor.active().is_some_and(|d| d.id == id) {
                    self.caches.sticky_cache = None;
                    self.relayout();
                    self.clamp_scroll();
                    self.ensure_caret_visible();
                }
                if damaged {
                    self.flash(t!("workspace-reopen-lossy", encoding = encoding.label()));
                }
            }
            Ok(false) => {}
            Err(reason) => self.notify(
                NoticeKind::Error,
                t!("workspace-reopen-failed", error = reason),
            ),
        }
        self.request_redraw();
    }

    /// 将当前文档的保存编码改为 `encoding`，并立即保存。
    pub(super) fn save_with_encoding(&mut self, encoding: Encoding) {
        let Some(doc) = self.editor.active_mut() else {
            return;
        };
        if doc.set_save_encoding(encoding) {
            self.save_active();
        }
        self.request_redraw();
    }

    /// 将之后输入的缩进改为空格（`tabs` 为真时改为制表符），缩进宽度不变；已有文本不改动。
    pub(in crate::app) fn use_indent(&mut self, tabs: bool) {
        let tab_width = self.editor.tab_width;
        if let Some(doc) = self.editor.active_mut() {
            doc.use_indent(tabs, tab_width);
            self.request_redraw();
        }
    }

    /// 将已有的缩进全部转换为空格（`to_tabs` 为真时转换为制表符）；失败时在状态栏提示原因。
    pub(in crate::app) fn convert_indentation(&mut self, to_tabs: bool) {
        let tab_width = self.editor.tab_width;
        let Some(doc) = self.editor.active_mut() else {
            return;
        };
        match doc.convert_indentation(to_tabs, tab_width) {
            Ok(()) => self.after_whole_file_edit(),
            Err(reason) => self.flash(reason),
        }
    }

    /// 清除手动选择的缩进设置，改为根据文档内容检测，并在状态栏提示检测结果。
    pub(in crate::app) fn detect_indentation(&mut self) {
        let tab_width = self.editor.tab_width;
        let Some(doc) = self.editor.active_mut() else {
            return;
        };
        doc.detect_indentation();
        let label = indent_label(doc.indent(), doc.tab_width(tab_width));
        self.relayout();
        self.flash(t!("workspace-indent-detected", indent = label));
    }

    /// 将文档中所有换行符转换为 `eol`；失败时在状态栏提示原因。
    pub(super) fn change_line_ending(&mut self, eol: LineEnding) {
        let Some(doc) = self.editor.active_mut() else {
            return;
        };
        match doc.change_line_ending(eol) {
            Ok(()) => self.after_whole_file_edit(),
            Err(reason) => self.flash(reason),
        }
    }

    /// 已保存的 Markdown 文件和未命名的笔记都不通过语言菜单切换到源码编辑器。
    pub(in crate::app) fn can_change_language(&self) -> bool {
        self.editor.active().is_some_and(|doc| {
            doc.title.is_none()
                && !doc.path.as_deref().map_or_else(
                    || doc.preview_kind() == Some(plinth_editor::PreviewKind::Markdown),
                    plinth_preview::markdown::is_markdown,
                )
        })
    }

    /// 把当前文档改用 `language`：高亮、折叠、格式化都跟着变。
    ///
    /// 文件之后改名、另存为时按新的文件名重新识别。
    pub(in crate::app) fn use_language(&mut self, language: &'static plinth_syntax::Language) {
        if !self.can_change_language() {
            return;
        }
        // 预览或分栏中换成预览方式不同的语言时，先回到源代码。
        let leaves = self.editor.active().is_some_and(|doc| {
            doc.preview_mode() != PreviewMode::Source
                && plinth_editor::PreviewKind::of(language) != doc.preview_kind()
        });
        if leaves {
            self.set_preview_mode(PreviewMode::Source);
        }
        let preferred_markdown = self.preferred_markdown_mode();
        if let Some(doc) = self.editor.active_mut() {
            doc.choose_language(language);
            if doc.preview_kind() == Some(plinth_editor::PreviewKind::Markdown) {
                doc.set_preview_mode(preferred_markdown);
            }
        }
        self.relayout();
        self.request_redraw();
    }

    /// 执行命令面板中的「更改行尾序列」：弹出状态栏上的行尾菜单。
    pub(in crate::app) fn open_line_ending_menu(&mut self) {
        self.open_status_menu(StatusItem::LineEnding);
    }

    fn after_whole_file_edit(&mut self) {
        self.relayout();
        self.ensure_caret_visible();
        self.request_redraw();
    }
}

/// 入口记录用户看到的动作，避免菜单展开期间「下载」悄悄变成「重启」。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowUpdate {
    Download,
    Progress(u8),
    Verifying,
    Restart,
    Restarting,
    Retry,
}

impl WindowUpdate {
    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Download | Self::Restart | Self::Restarting => t!("workspace-status-update"),
            Self::Progress(_) => t!("workspace-update-downloading"),
            Self::Verifying => t!("workspace-status-update-verifying"),
            Self::Retry => t!("workspace-status-update-retry"),
        }
    }

    pub(crate) fn enabled(self) -> bool {
        !matches!(self, Self::Progress(_) | Self::Verifying | Self::Restarting)
    }
}

impl App {
    pub(crate) fn window_update(&self) -> Option<WindowUpdate> {
        use crate::plinth::UpdateState;
        if (self.window.standalone_doc && !self.is_start_home()) || self.settings.standalone {
            return None;
        }
        let displayed = self.link.shared.update.borrow();
        let displayed = displayed.as_ref()?;
        Some(match &*self.link.shared.update_state.borrow() {
            UpdateState::Downloading(_, percent) => WindowUpdate::Progress(*percent),
            UpdateState::Verifying(_) => WindowUpdate::Verifying,
            UpdateState::Ready(version) if version != displayed => return None,
            UpdateState::Ready(_) if self.link.shared.restart_after_update.get() => {
                WindowUpdate::Restarting
            }
            UpdateState::Ready(_) => WindowUpdate::Restart,
            UpdateState::PrepareFailed(_) => WindowUpdate::Retry,
            UpdateState::Latest => return None,
            _ => WindowUpdate::Download,
        })
    }

    pub(crate) fn update_in_menu(&self) -> bool {
        !self.sidebar_footer_present() && self.window_update().is_some()
    }

    pub(in crate::app) fn activate_window_update(&mut self, update: WindowUpdate) {
        if update.enabled() && self.window_update() == Some(update) {
            #[cfg(not(target_arch = "wasm32"))]
            self.click_update();
        }
    }

    /// 状态栏和设置页共用的更新动作。下载完成后，由应用逐窗处理保存和退出。
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn click_update(&mut self) {
        use crate::plinth::UpdateState;
        #[cfg(not(target_os = "macos"))]
        use crate::updates::Delivery;
        let state = self.link.shared.update_state.borrow().clone();
        match state {
            UpdateState::Ready(_) => {
                if self.link.shared.restart_after_update.replace(true) {
                    return;
                }
                self.close_settings();
                self.request_redraw();
            }
            UpdateState::Downloading(..) | UpdateState::Verifying(_) => {}
            #[cfg(target_os = "macos")]
            _ => self.request_update_check(),
            #[cfg(not(target_os = "macos"))]
            _ => match crate::updates::delivery() {
                Some(Delivery::Download) => {
                    let page = crate::release_notes::RELEASES;
                    if let Err(e) = crate::system::open_url(page) {
                        self.flash(t!(
                            "preview-markdown-link-open-failed",
                            error = e.to_string()
                        ));
                    }
                }
                Some(Delivery::Pacman) => self.flash(t!("workspace-status-update-pacman")),
                Some(Delivery::Scoop) => self.flash(t!("workspace-status-update-scoop")),
                _ => crate::updates::install(),
            },
        }
    }
}
