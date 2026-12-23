//! 应用主体：`App` 的状态、窗口和事件循环。
//!
//! 各项功能的方法按主题分在子模块里：子模块只读取和修改 `App` 的字段，不持有自己的长期状态；
//! `view/` 读取这些状态绘制一帧。事件从 `winit` 的事件循环进入，经 `keyboard`、`mouse` 转成
//! [`Action`](crate::keymap::Action)，或直接修改状态。

pub(crate) mod animation;
pub(crate) mod dialog;
pub(crate) mod diff;
pub(crate) mod editor;
pub(crate) mod export;
mod fields;
pub(crate) mod file_icons;
pub(crate) mod hits;
pub(crate) mod import;
mod input;
mod lifecycle;
#[cfg(not(target_arch = "wasm32"))]
mod plugins;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use plugins::catalog::CatalogView;
pub(crate) mod preview;
mod release_notes;
pub(crate) mod scroll;
pub(crate) mod settings;
#[cfg(test)]
mod snapshot;
pub(crate) mod status;
pub(crate) mod sync;
pub(crate) mod terminal;
pub(crate) mod tickets;
#[cfg(target_arch = "wasm32")]
pub(crate) mod wasm_host;
pub(crate) mod workspace;

pub use animation::Clock;
use animation::{
    EXIT_FADE, FOLD_ANIMATION, PICKER_ANIMATION, POPUP_IN, POPUP_OUT, SIDEBAR_ANIMATION, TAB_SLIDE,
    TREE_ANIMATION,
};
pub(crate) use diff::{DIFF_TEXT_PAD, DiffParts, DiffTarget, HunkKind, diff_parts};
pub(crate) use editor::conflict::ReviewState;
pub use editor::conflict::{ConflictAction, DeletedAction, OverwriteChoice};
pub use editor::editing::BraceKey;
pub use editor::folding::FoldMotion;
pub(crate) use editor::folding::fold_column;
pub(crate) use editor::navigation::HistoryStep;
pub(crate) use editor::scrollbar::{ScrollArea, Scrollbars, ThumbLook};
pub use editor::sticky::StickyRow;
pub(crate) use editor::sticky::{place_sticky_rows, sticky_limit};
pub use hits::TreeRowAction;
pub(crate) use input::context_menu::{
    CHECK_COLUMN, ICON_COLUMN, MenuIcon, POPUP_PAD, POPUP_TEXT_X, PopupHit, PopupLevel, PopupMenu,
    PopupRow, WorkspaceMenuIcon, draw_callout_menu_icon, folder_rows,
};
pub use input::context_menu::{
    ContextMenu, MenuButton, MenuCommand, MenuEntry, MenuTarget, TableMenuKind,
};
pub(crate) use input::desktop_menu;
pub use input::palette::palette;
pub(crate) use lifecycle::BackdropLayer;
pub(crate) use lifecycle::alert::{AlertButton, AlertKey, AlertLayoutKey, AlertPart, InAppAlert};
#[cfg(not(target_arch = "wasm32"))]
use lifecycle::appearance::forced_theme;
pub(crate) use lifecycle::appearance::to_typeset_text_direction;
use lifecycle::appearance::unusable_font;
#[cfg(test)]
pub(crate) use lifecycle::backup::restore_tabs;
pub(crate) use lifecycle::backup::{
    Restored, restore_at_launch, restore_at_launch_with, restore_tabs_with,
};
pub use lifecycle::closing::{CloseRequest, SaveChoice};
pub use lifecycle::notice::{NoticeAction, NoticeGhost, NoticeKind};
pub use lifecycle::title_bar::WindowControl;
pub(crate) use lifecycle::title_bar::resize_cursor;
#[cfg(not(target_arch = "wasm32"))]
use lifecycle::window::frame_interval;
pub(crate) use scroll::ScrollTarget;
pub(crate) use settings::shortcuts::KeyEdit;
pub use settings::{DefaultMarkdownStatus, DialogCache, SettingsState};
pub(crate) use status::language_picker::LanguageRow;
pub use status::motion::{StatusEntry, StatusKey, StatusMotion, StatusRow};
pub use status::status_bar::{StatusItem, WindowUpdate, indent_label};
#[allow(unused_imports, reason = "向 app 子模块统一重导出")]
pub use workspace::file_drop::DropZone;
pub use workspace::files::{Pick, PlaceholderAction, TabBar, TabHit};
pub(crate) use workspace::global::{
    CARD_PAD_BOTTOM, CARD_PAD_TOP, FILE_HEADER_H, FILE_PATH_H, ResultOverflow,
};
pub use workspace::global::{GlobalSearch, ResultRow};
pub(crate) use workspace::outline::OUTLINE_ROW_H;
pub use workspace::outline::{OutlineDisplay, OutlineState, OutlineTarget};
pub use workspace::picker::{
    PICKER_ICON_X, PICKER_MAX_ROWS, PICKER_PAD, PICKER_ROW, PICKER_TEXT_X, PLACES_FOOTER,
    PickerFilter, PickerPart, PlacesGhost,
};
pub(crate) use workspace::recent::{Parent, Recent};
pub use workspace::session::StartAction;
pub use workspace::tab_drag::{TabDrag, TabSlide};
pub use workspace::tool_fold::ToolFold;
use workspace::tree::SidebarMotion;
pub(crate) use workspace::tree::TreeSlot;
pub use workspace::tree::{NameInput, TreeMotion};
pub use workspace::tree_drag::TreeDrag;
pub use workspace::tree_label::{LabelCause, LabelView, TreeLabels};

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
// 只在 macOS 的系统回调（⌘Q 前是否询问）中读写。
#[cfg(target_os = "macos")]
use std::sync::atomic::Ordering;
use web_time::{Duration, Instant};

use winit::application::ApplicationHandler;
#[cfg(not(target_arch = "wasm32"))]
use winit::dpi::LogicalSize;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::ModifiersState;
use winit::window::{CursorIcon, Theme, Window, WindowId};

use plinth_core::text::{self, MAX_LINE_BYTES, MAX_LINE_CHARS};
use plinth_core::{Lines, Selection};
use plinth_editor::{COPY_LIMIT, Command, DocumentId, Editor, Entry, EntryKind, FileIndex, Search};
use plinth_render::{FontError, FontKind, FontSpec, Metrics, Rect, Renderer};

use plinth_config::{Config, Session, State, ThemeChoice, resolve_font_list};

use crate::bench::{Bench, Next};
use crate::field::{TextField, Unit};
use crate::layout::{
    Layout, PanelButton, RowAction, Scrollbar, SearchButton, Setting, SettingControl,
    SettingsLayout, SettingsPage, SettingsPart, SidebarView, THEME_CHOICES, TreeTool,
    editor_content_height, scroll_to_show,
};
use crate::theme::*;
use crate::view;

/// 确认框上是否继续询问（对应「不再询问」复选框）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskAgain {
    /// 下次仍询问。
    Yes,
    /// 不再询问。
    No,
}

impl AskAgain {
    /// 从「不再询问」勾选状态转换。
    pub(crate) const fn from_dont_ask(dont_ask: bool) -> Self {
        if dont_ask { Self::No } else { Self::Yes }
    }

    /// 是否勾选了「不再询问」。
    pub(crate) const fn suppress_future(self) -> bool {
        matches!(self, Self::No)
    }
}

/// 确认框中的用户决定。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfirmDecision {
    /// 用户确认。
    Confirm,
    /// 用户取消或拒绝。
    Cancel,
}

impl ConfirmDecision {
    /// 是否为用户确认。
    pub(crate) const fn confirmed(self) -> bool {
        matches!(self, Self::Confirm)
    }
}

/// 主题安装来源选择。
#[cfg_attr(
    target_arch = "wasm32",
    allow(dead_code, reason = "仅桌面端 ThemeSource 事件使用")
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeInstallSource {
    /// 打开主题目录浏览更多主题。
    Catalog,
    /// 选择本机主题文件安装。
    LocalFile,
}

/// 打开目录的目标窗口。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenIn {
    /// 在当前窗口打开。
    CurrentWindow,
    /// 在新窗口打开。
    NewWindow,
}

/// 向正文拖入普通文件时的处理方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DroppedFileAction {
    /// 插入相对链接。
    InsertLink,
    /// 直接打开该文件。
    Open,
}

/// 关闭运行中终端时的作用范围。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalCloseScope {
    /// 仅关闭当前终端窗格。
    PaneOnly,
    /// 关闭整个终端标签。
    WholeTab,
}

/// 是否为终端加载检测到的 Python 环境。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PythonEnvChoice {
    /// 加载该环境。
    Load,
    /// 不加载。
    Decline,
}

/// 拖入目录时的处理方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DroppedFolderAction {
    /// 作为附加根目录加入工作区。
    AttachRoot,
    /// 按落点处理。
    HandleAtTarget,
}

/// 后台线程和系统回调（面板、菜单、提示框）送回事件循环的事件。
#[derive(Debug)]
pub enum UserEvent {
    #[cfg(target_os = "macos")]
    QuickLookReport(u64, String),
    #[cfg(target_os = "macos")]
    QuickLookChoice(u64, usize),
    #[cfg(not(target_arch = "wasm32"))]
    FontTransfer(crate::font_library::Change),
    /// 用户主题目录有变化。
    #[cfg(not(target_arch = "wasm32"))]
    ThemeFilesChanged,
    /// 用户全局配置文件 `config.json` 在磁盘上发生了外部变化。
    #[cfg(not(target_arch = "wasm32"))]
    ConfigFileChanged,
    /// 用户扩展目录有变化。
    #[cfg(not(target_arch = "wasm32"))]
    #[cfg_attr(
        not(feature = "experimental-modules"),
        allow(dead_code, reason = "仅实验性或资源扩展特性启用时调用")
    )]
    ExtensionFilesChanged,
    /// 选择本机目录、压缩包或 Git 源。
    #[cfg(not(target_arch = "wasm32"))]
    PluginSource(Option<String>, usize),
    #[cfg(not(target_arch = "wasm32"))]
    ThemeSource(ThemeInstallSource),
    /// 已验证的公共扩展索引。
    #[cfg(not(target_arch = "wasm32"))]
    ExtensionCatalog(Result<Vec<plinth_plugin::catalog::Release>, String>),
    /// 已校验的副本和实际来源。
    #[cfg(not(target_arch = "wasm32"))]
    PluginPrepared(Result<(Box<plinth_plugin::Change>, String), String>),
    /// 单次确认后提交暂存的副本。
    #[cfg(not(target_arch = "wasm32"))]
    PluginApproved(Box<plinth_plugin::Change>),
    /// 文件系统操作完成。
    #[cfg(not(target_arch = "wasm32"))]
    PluginFinished(Result<String, String>),
    /// 在语言菜单选择的离线语言包已经安装。
    #[cfg(not(target_arch = "wasm32"))]
    LanguageInstalled(Result<settings::LanguageInstall, String>),
    /// 用户同意启用指定版本的本机插件。
    #[cfg(not(target_arch = "wasm32"))]
    PluginGrant(String, String),
    /// 授权只适用于这个编号对应的单次调用。
    #[cfg(not(target_arch = "wasm32"))]
    PluginDecision {
        /// 本次授权调用的编号。
        number: u64,
        /// 用户是否允许本次调用。
        decision: ConfirmDecision,
    },
    /// 插件表单的原生弹窗回传当前步骤所选的选项。
    #[cfg(not(target_arch = "wasm32"))]
    PluginChoice(u64, usize),
    /// 已收齐命令输出，主线程重新核对文档和授权。
    #[cfg(not(target_arch = "wasm32"))]
    PluginOutput(u64),
    /// 打开或另存为面板已关闭；取消时路径为 `None`。
    #[cfg_attr(
        target_arch = "wasm32",
        allow(dead_code, reason = "桌面端专用，wasm32 目标不调用")
    )]
    Picked(Pick, Option<PathBuf>),
    /// 全局搜索产生了新结果，或已搜索完成。
    Searched,
    /// 快速打开的文件索引已建好。
    Indexed,
    /// macOS 上按下 ⌘Q（或程序坞中的「退出」）。
    ///
    /// 系统侧的退出已被取消，由事件循环按关闭窗口的规则处理。
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "仅 macOS 平台路径调用")
    )]
    QuitRequested,
    /// 菜单栏的「设置…」（或 ⌘,）被触发；设置已打开时关闭设置。
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "仅 macOS 平台路径调用")
    )]
    OpenSettings,
    /// macOS 应用菜单中的「检查更新…」被触发。
    #[cfg(target_os = "macos")]
    CheckForUpdates,
    /// macOS 标题栏重排或全屏过渡后，校正红绿灯位置并重新布局（见 `crate::macos::TrafficLights`）。
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "仅 macOS 平台路径调用")
    )]
    TrafficLightsMoved,
    /// 系统辅助功能的显示选项已变化。
    #[cfg(target_os = "macos")]
    AccessibilityDisplayChanged,
    /// 询问是否将应用移到「应用程序」文件夹（见 `crate::macos::install`）；在窗口显示后处理，
    /// 提示框依附于窗口。
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "仅 macOS 平台路径调用")
    )]
    OfferMoveToApplications,
    /// 「移到「应用程序」文件夹」提示框中的选择：是否移动，以及是否勾选「不再询问」。
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "仅 macOS 平台路径调用")
    )]
    MoveToApplications {
        /// 是否移到「应用程序」文件夹。
        decision: ConfirmDecision,
        /// 是否继续询问。
        ask: AskAgain,
    },
    /// 选择面板无法打开：参数为对应的选择与原因（没有桌面门户时原因为 `None`）。
    ///
    /// 仅出现在通过桌面门户选择文件的平台上。
    #[cfg(all(unix, not(target_os = "macos")))]
    PickFailed(Pick, Option<String>),
    /// 后台检查更新发现了新版本（参数为版本号），或状态栏上的更新提示需要收起（`None`）。
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "仅 macOS 平台路径调用")
    )]
    UpdateFound(Option<String>),
    /// 定时检查更新的时刻已到；设置中开启自动检查时执行检查。
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "仅 macOS 平台路径调用")
    )]
    UpdateTick,
    /// 应用内更新的状态发生变化。
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "仅 macOS 平台路径调用")
    )]
    UpdateState(crate::plinth::UpdateState),
    /// 右键菜单中选中一项，参数是 `AppKit` 菜单项的编号（`tag`）。
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "仅 macOS 平台路径调用")
    )]
    MenuCommand(isize),
    /// An action chosen from the macOS menu bar.
    #[cfg(target_os = "macos")]
    DesktopMenuAction(crate::keymap::Action),
    /// 已读取待删除条目的版本，可以请求确认。
    DeletePlanReady(Result<input::context_menu::DeletePlan, (PathBuf, std::io::Error)>),
    /// 已确认的删除计划，以及是否勾选了「不再询问」。
    Delete {
        /// 已确认的删除计划。
        plan: input::context_menu::DeletePlan,
        /// 是否继续询问。
        ask: AskAgain,
    },
    /// 完成恢复目录扫描，等待用户确认。
    #[cfg(not(target_arch = "wasm32"))]
    RecoveryScanned(Box<std::io::Result<lifecycle::recovery::Plan>>),
    /// 用户确认本次预览中的副本。
    #[cfg(not(target_arch = "wasm32"))]
    ConfirmRecoveryCleanup(std::sync::Arc<lifecycle::recovery::Plan>),
    /// 系统废纸篓处理结果。
    #[cfg(not(target_arch = "wasm32"))]
    RecoveryCleaned(lifecycle::recovery::Report),
    /// 用户确认切换更新通道（如从测试版切回稳定版）。
    ConfirmUpdateChannel(plinth_config::UpdateChannel),
    /// macOS 检测到需要手动覆盖安装的正式版退回目标。
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "仅 macOS 平台路径调用")
    )]
    ManualUpdatePrompt(String),
    /// 打开官方发布页以手动下载安装包。
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "仅 macOS 平台路径调用")
    )]
    OpenUpdateReleases,
    /// 非 macOS 平台在弹出系统保存面板前确认光栅 PDF 导出提示。
    #[cfg(all(not(target_os = "macos"), not(target_arch = "wasm32")))]
    ConfirmExportPdf(workspace::files::Pick),
    /// 重命名确认框中确认了跨笔记内部链接改写计划。
    ApplyLinkRewrites(Box<crate::app::workspace::link_rewrite::LinkRewritePlan>),
    /// 「要保存修改吗」提示框中的一个按钮被点击。
    SaveChoice(SaveChoice),
    /// 状态栏路径的目录菜单中选中了一个文件。
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "仅 macOS 平台路径调用")
    )]
    FolderItem(PathBuf),
    /// 文件树拖动后确认了「移动」：第一个参数中的各个路径移入第二个参数指定的目录；
    /// 勾选「不再询问」时第三个参数为 `true`。
    Move {
        /// 待移动的路径列表。
        paths: Vec<PathBuf>,
        /// 目标目录。
        dir: PathBuf,
        /// 是否继续询问。
        ask: AskAgain,
    },
    /// 「要在哪里打开」提示框中做了选择。
    OpenFolderIn {
        /// 目标目录。
        path: PathBuf,
        /// 打开所在窗口。
        open_in: OpenIn,
        /// 是否继续询问。
        ask: AskAgain,
    },
    /// 向正文拖入普通文件询问框中做了选择。
    DropFileChoice {
        /// 拖入的文件路径。
        path: PathBuf,
        /// 处理方式。
        action: DroppedFileAction,
        /// 是否继续询问。
        ask: AskAgain,
    },
    /// 已打开目录中有文件被外部修改。
    FilesChanged,
    /// 后台读到一段标准输入（`plinth -`）。
    #[cfg_attr(
        target_arch = "wasm32",
        allow(dead_code, reason = "桌面端专用，wasm32 目标不调用")
    )]
    StdinRead,
    /// 新启动的 `plinth` 进程交来要打开的目录、文件及其激活令牌（见 [`crate::instance`]）。
    ///
    /// 由应用层决定切换到哪个窗口或新建窗口，并经通道答复是否接收；该事件不会分发到窗口。
    Launched(crate::instance::Launch, std::sync::mpsc::Sender<bool>),
    /// 系统交来要打开的文件和目录（拖到程序坞图标上、文件管理器中的「打开方式」、
    /// `plinth://` 链接）。
    ///
    /// 处理方式同 [`UserEvent::Launched`]：由应用层决定在哪个窗口打开。
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "仅 macOS 平台路径调用")
    )]
    Opened(Vec<crate::cli::Target>),
    /// 程序坞菜单中选择了「新建窗口」。
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "仅 macOS 平台路径调用")
    )]
    NewWindow,
    /// 保存磁盘上已被修改的文档时，提示框上选择了是否覆盖。
    Overwrite(Arc<plinth_editor::SaveConfirmation>, OverwriteChoice),
    /// 确认重建已从磁盘删除的文件。
    RecreateDeleted(Arc<plinth_editor::SaveConfirmation>),
    /// 用户确认放弃未保存的修改，按指定编码重新打开文档。
    ReopenEncoding(DocumentId, plinth_editor::Encoding),
    /// 后台完成了一张图片的解码，或一个 SVG 的绘制。
    ImageReady,
    /// 粘贴到文件树中的文件已在后台复制完成：复制好的新路径、失败的原因（没有失败时为 `None`），
    /// 以及这次复制。
    Pasted(Vec<PathBuf>, Option<String>, Arc<plinth_editor::Copying>),
    /// 拖进文件树的文件和目录已在后台复制完成：各个副本的路径、复制失败的说明，以及这次复制。
    Copied(Vec<PathBuf>, Vec<String>, Arc<plinth_editor::Copying>),
    /// 窗口已关闭时点击了程序坞中的图标（macOS）：重新显示窗口。
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "仅 macOS 平台路径调用")
    )]
    Reopen,
    /// 后台已重新比较完一个差异标签。
    Rediffed,
    /// 后台已提取完大纲的符号。
    Outline,
    /// 终端的辅助进程发来了消息。
    Terminal,
    /// 确认框中确认关闭参数所指的终端（其中仍有程序在运行）：第二个参数为真时关掉它所在的
    /// 整个标签；勾选「不再询问」时第三个参数为 `true`。
    TerminalClose {
        /// 目标终端编号。
        id: u16,
        /// 关闭范围。
        scope: TerminalCloseScope,
        /// 是否继续询问。
        ask: AskAgain,
    },
    /// 确认框中确认重新启动参数所指的终端标签（伪终端已断开，其中的程序可能仍在运行）。
    TerminalRestart(u16),
    /// 提示框中回答了是否为终端加载指定的 Python 环境。
    PythonEnvironment {
        /// Python 虚拟环境路径。
        venv: PathBuf,
        /// 是否加载。
        choice: PythonEnvChoice,
    },
    /// 需要授权的 `plinth` 命令安装或卸载已结束。
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "仅 macOS 平台路径调用")
    )]
    ShellCommandDone(crate::shell_command::Done),
    /// 本机可用 shell 的检测已完成。
    #[cfg_attr(
        target_arch = "wasm32",
        allow(dead_code, reason = "桌面端专用，wasm32 目标不调用")
    )]
    TerminalShells(Vec<terminal::shells::ShellChoice>),
    /// 退出或关闭窗口前的确认结果（终端中有程序在运行）：用户确认时第一个参数为真，
    /// 勾选「不再询问」时第二个参数为真。
    TerminalQuit {
        /// 用户是否确认退出或关闭。
        decision: ConfirmDecision,
        /// 是否继续询问。
        ask: AskAgain,
    },
    /// 关闭前确认（`confirm_close`）的结果。
    CloseConfirmed {
        /// 用户是否确认关闭。
        decision: ConfirmDecision,
        /// 是否继续询问。
        ask: AskAgain,
    },
    /// 确认框中确认用选中的本地主题包替换同 ID 的已安装主题。
    #[cfg(not(target_arch = "wasm32"))]
    ReplaceTheme(PathBuf),
    /// 校验确认时的主题仍对应同一个用户包，防止误删后来替换的主题。
    #[cfg(not(target_arch = "wasm32"))]
    RemoveTheme(usize, std::sync::Arc<plinth_theme::Theme>),
    /// 确认框中确认把文字粘贴到指定的终端标签（多行文字，且程序未开启括号粘贴）。
    TerminalPaste(u16, String),
    /// 拖放结束后询问拖入的目录怎样处理：目录，以及落在文件树上时的目标目录。
    FolderDropAsk(PathBuf, Option<PathBuf>),
    /// 对拖入目录的询问的答复：目录、文件树上的目标目录、是否加为附加目录（否则按落点处理）、
    /// 是否记住这个选择。
    FolderDropped {
        /// 拖入的目录。
        path: PathBuf,
        /// 文件树上的目标目录。
        into: Option<PathBuf>,
        /// 处理方式。
        action: DroppedFolderAction,
        /// 是否继续询问。
        ask: AskAgain,
    },
    /// 后台已检查或重读被其他程序修改的文件。
    Reread,
    ReloadFiles(Vec<(DocumentId, u64)>),
    CopiedImage(Result<plinth_preview::image::Pixels, String>),
    #[cfg(not(target_arch = "wasm32"))]
    CopiedFolderPrompt(plinth_editor::FolderPrompt),
    /// 后台已重读文件树中被其他程序修改的目录。
    TreeScanned,
    /// 后台工作区同步完成。
    #[cfg(not(target_arch = "wasm32"))]
    SyncDone(Box<crate::app::sync::SyncOutcome>),
    /// 后台批量导入完成。
    #[cfg(not(target_arch = "wasm32"))]
    ImportDone(Box<crate::app::import::ImportOutcome>),
    /// 后台文档导出完成。
    #[cfg(not(target_arch = "wasm32"))]
    ExportDone(Box<crate::app::export::ExportOutcome>),
    /// 后台打印 PDF 生成完成。
    #[cfg(not(target_arch = "wasm32"))]
    PrintDone(Box<crate::app::export::ExportOutcome>),
    /// 后台删除或移入废纸篓完成。
    TrashDone(Box<crate::app::input::context_menu::TrashOutcome>),
    #[cfg(target_os = "macos")]
    CloudRows,
    NotebookSearchScanned,
    QuickBodySearched,
    QuickPassageLocated,
    NotebookQueryDone,
    /// 笔记链接索引已在后台更新。
    NoteLinksScanned,
    /// Bases 工作区笔记索引已在后台扫描完成。
    BaseScanned,
    /// Bases 视图封面缩略图已在后台解码完成。
    BaseCoverDecoded,
    /// Markdown 英文拼写候选扫描已在后台完成。
    SpellScanned,
    /// 一张粘贴的网络图片已结束下载，等待复核文档和保存位置。
    #[cfg_attr(
        any(target_arch = "wasm32", test),
        allow(dead_code, reason = "仅桌面非测试构建调用")
    )]
    PasteImagesLocalized,
    /// 后台已保存一个大文件。
    Saved,
    /// 后台已读取一个刚打开的文件。
    Loaded,
    /// 后台已数好 Markdown 文档的字数。
    Counted,
    /// 后台已写入一批热退出备份。
    BackedUp,
    /// 跨文件替换已在后台写回全部未打开的文件。
    Replaced,
    /// 大文件的后台断行已完成。
    Wrapped,
    /// 确认框打开时用户看到的替换范围及搜索版本。
    ReplaceAllConfirmed(std::sync::Arc<workspace::global::ReplacePlan>),
}

/// 编辑区顶部输入条的当前用途。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptKind {
    /// 跳转到行（`⌃G`）。
    GoTo,
    /// A clipboard image held until the name is confirmed.
    ImageName {
        png: std::sync::Arc<[u8]>,
        doc_id: plinth_editor::DocumentId,
        revision: u64,
        selection: plinth_core::Selection,
        document: PathBuf,
        folder: PathBuf,
    },
}

impl App {
    /// 跳转或输入条在当前窗口中的位置。
    pub(crate) fn prompt_bar(&self) -> Rect {
        crate::layout::goto_bar(self.overlay_area())
    }
}

/// 键盘焦点所在的区域。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Editor,
    Tree,
    /// 查找条的查找输入。
    Search,
    /// 查找条第二行的替换输入。
    Replace,
    /// 跳转条，或文件树中输入名字的那一行。
    Prompt,
    /// 侧栏搜索面板的查找输入。
    GlobalQuery,
    /// 侧栏搜索面板的替换输入。
    GlobalReplace,
    /// 侧栏搜索面板的「包含」输入。
    GlobalInclude,
    /// 侧栏搜索面板的「排除」输入。
    GlobalExclude,
    /// 侧栏搜索面板的结果列表。
    Results,
    /// 终端面板。
    Terminal,
    /// 终端的查找条。
    TerminalFind,
    /// 终端标签上的重命名输入框。
    TerminalRename,
    /// 快速打开的输入框（⌘P）。
    Picker,
    /// 设置浮层中正在编辑的字体名输入框。
    Setting,
    /// 设置浮层已打开且没有输入框在编辑：方向键在设置项之间移动并修改值。
    Settings,
    /// 设置中「快捷键」页的搜索框。
    KeySearch,
    /// 扩展管理页内的本地筛选。
    ExtensionSearch,
    /// 设置浮层分类栏顶部的搜索框。
    SettingsSearch,
    /// 外观 → 字体二级页的字体库搜索与自定义输入栏。
    FontSearch,
    /// 字库的临时试排样文，不写入字体配置。
    FontSample,
    /// 外观 → 主题工作室二级页的内联属性输入框。
    ThemeStudioField,
    /// 外观 → 主题工作室二级页的 TOML 多行源码编辑器。
    ThemeStudioSource,
    /// 文件视图底部大纲的符号列表。
    Outline,
    /// 表单对话框里的输入框。
    Dialog,
    /// `.base` 数据库工具栏上的快速筛选输入框。
    BaseSearch,
    /// `.base` 数据库表格或卡片中正在内联编辑的单元格。
    BaseCell,
    /// `.base` 数据库筛选器弹窗中的比较值输入框。
    BaseFilterValue,
}

impl Focus {
    /// 是否由某个输入框持有焦点（光标闪烁、输入法、剪贴板都按输入框处理）。
    pub fn is_field(self) -> bool {
        !matches!(
            self,
            Focus::Editor
                | Focus::Tree
                | Focus::Results
                | Focus::Settings
                | Focus::Outline
                | Focus::Terminal
        )
    }

    /// 是否由侧栏搜索面板持有焦点（四个输入框或结果列表）。
    pub fn in_panel(self) -> bool {
        matches!(
            self,
            Focus::GlobalQuery
                | Focus::GlobalReplace
                | Focus::GlobalInclude
                | Focus::GlobalExclude
                | Focus::Results
        )
    }
    /// 是否由终端面板持有焦点（网格、查找框、标签上的重命名输入框）。
    pub fn in_terminal(self) -> bool {
        matches!(
            self,
            Focus::Terminal | Focus::TerminalFind | Focus::TerminalRename
        )
    }
}

/// 鼠标悬停的目标，用于绘制悬停效果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hover {
    None,
    /// Markdown 文档大纲里的一处（标题行、固定/取消固定按钮）。
    Outline(OutlineTarget),
    /// 编辑区右侧的缩略图。
    Minimap,
    /// 应用绘制的标题栏上的窗口按钮。
    WindowControl(WindowControl),
    /// 可以拖动改变窗口大小的边缘，参数是方向。
    ResizeEdge(winit::window::ResizeDirection),
    /// 快速打开面板或位置浮窗中的一行，参数为结果的序号（从 0 起）。
    PickerRow(usize),
    ProjectName,
    SidebarButton,
    /// JSON 结构图的画布或按钮。
    Json(preview::json::Target),
    /// Obsidian Bases 数据库预览中的交互部件。
    Base(preview::base::Target),
    PickerPart(PickerPart),
    NotebookNav(workspace::notebook::SidebarTarget),
    WorkspaceHistory(HistoryStep),
    NewTab,
    /// 标签栏无法容纳全部标签时显示在最右端的「⌄」，用于列出全部标签。
    TabList,
    /// 标签栏右端「源代码 / 分栏 / 预览」三段切换中的一段。
    Preview(plinth_editor::PreviewMode),
    /// 标签栏右端「在浏览器中打开」。
    Browser,
    /// 顶栏右端的终端面板开关按钮。
    TerminalButton,
    /// 浮动/编辑区导航栏中的文档操作按钮（`⋯`）。
    DocAction(workspace::doc_chrome::DocActionButton),
    /// Markdown 预览里的链接（`MarkdownPreview::links` 的序号）。
    MarkdownLink(usize),
    /// A settings or retry action for an unavailable remote image.
    RemoteImage(usize),
    /// 链接地址补全列表的第几行。
    Suggest(usize),
    /// 格式工具栏中的按钮。
    SelectionTool(crate::app::preview::markdown::toolbar::Tool),
    /// 可编辑的 Markdown 预览中鼠标下的链接（单击放置光标，`⌘` 单击才打开）。
    MarkdownLinkText(usize),
    /// 顶部源码抽屉或悬停目标右上角的快捷按钮。
    SourceButton(crate::app::hits::SourceButtonKind),
    /// Markdown 预览中的图片主体（点击可打开全屏灯箱预览）。
    MarkdownImage,
    /// 悬停在 Markdown 表格列的右边界分隔线上（块序号，列序号）。
    TableColResize(usize, usize),
    /// 可编辑的 Markdown 预览中左侧块级手柄。
    BlockHandle,
    /// PDF 预览右下角工具栏上的按钮。
    PdfTool(crate::app::preview::pdf::PdfTool),
    Search(SearchButton),
    TreeRow(usize),
    /// Hovering over a directory row's `+` / `…` quick action button.
    TreeRowAction(usize, TreeRowAction),
    CloudBadge(usize),
    /// 标签序号，以及是否悬停在该标签的关闭按钮上。
    Tab(usize, bool),
    Splitter,
    /// 编辑区和终端面板之间的间距（拖动可调整面板大小）。
    TerminalDivider,
    /// 分栏预览中间的分隔线（左右拖动可调整两侧的宽度）。
    SplitDivider,
    /// 编辑区窗格之间的第几道分隔线（拖动可调整两侧的大小）。
    PaneDivider(usize),
    /// 终端面板标签栏上的标签、关闭按钮、「+」和位置按钮。
    TerminalHeader(terminal::HeaderHit),
    /// 终端中命令块的色带与吸顶的命令行。
    TerminalBlock(terminal::BlockHit),
    Placeholder(PlaceholderAction),
    /// 开始页上的一个可点击项。
    Start(StartAction),
    /// 文件树工具栏上的按钮。
    TreeTool(TreeTool),
    /// 文件树工具栏收起后的「⋯」按钮。
    TreeMore,
    /// 左上角主菜单按钮（`☰`）。
    AppMenuButton,
    /// 侧栏顶部的「文件」「搜索」切换按钮。
    ViewTab(SidebarView),
    /// 搜索面板中的按钮。
    Panel(PanelButton),
    /// 搜索结果的行序号。
    Result(usize),
    /// 悬停某一行搜索结果时出现的按钮，参数依次为行序号和按钮。
    RowAction(usize, RowAction),
    /// 状态栏路径中的一段，参数是段序号。
    Crumb(usize),
    /// 状态栏右侧可点击的一项（缩进、行尾）。
    Status(StatusItem),
    /// 编辑区顶部钉住的一层，参数是层级。
    Sticky(usize),
    /// 编辑区行号栏：显示可折叠行的箭头。
    Gutter,
    /// 已折叠行末尾的 `⋯`，参数是行号（从 0 起）。
    Folded(usize),
    /// 超长行截断说明中的「显示整行」，参数是行号（从 0 起）。
    LongLine(usize),
    /// 滚动条的可点击区域。
    Scrollbar(Scrollbar),
    /// 提示条上的按钮。
    NoticeButton,
    /// 冲突卡片上的按钮。
    ConflictButton(ConflictAction),
    /// 磁盘已删除提示卡片上的按钮。
    DeletedButton(DeletedAction),
    /// 差异标签中的可点击目标。
    Diff(DiffTarget),
}

impl Hover {
    /// 是否为悬停足够久后会显示提示文字的按钮。
    pub fn has_tooltip(self) -> bool {
        matches!(
            self,
            Hover::TreeTool(_)
                | Hover::TerminalHeader(
                    terminal::HeaderHit::Position
                        | terminal::HeaderHit::Maximize
                        | terminal::HeaderHit::ShellMenu
                        | terminal::HeaderHit::Find(_)
                        | terminal::HeaderHit::Hide,
                )
                | Hover::Status(
                    StatusItem::Settings
                        | StatusItem::ReadOnly
                        | StatusItem::Update
                        | StatusItem::Words
                        | StatusItem::Zoom
                        | StatusItem::Backlinks,
                )
                | Hover::Start(StartAction::Update(_))
                | Hover::TreeMore
                | Hover::TreeRowAction(..)
                | Hover::CloudBadge(_)
                | Hover::AppMenuButton
                | Hover::SidebarButton
                | Hover::WorkspaceHistory(_)
                | Hover::TabList
                | Hover::NewTab
                | Hover::Preview(_)
                | Hover::Browser
                | Hover::TerminalButton
                | Hover::DocAction(_)
                | Hover::ViewTab(_)
                | Hover::NotebookNav(
                    workspace::notebook::SidebarTarget::FilesTab
                        | workspace::notebook::SidebarTarget::Search
                        | workspace::notebook::SidebarTarget::NewNote
                        | workspace::notebook::SidebarTarget::NewFolder
                        | workspace::notebook::SidebarTarget::CollapseAll
                        | workspace::notebook::SidebarTarget::TreeMenu
                        | workspace::notebook::SidebarTarget::ViewModeToggle
                        | workspace::notebook::SidebarTarget::MoreFolders
                        | workspace::notebook::SidebarTarget::OpenFolder
                        | workspace::notebook::SidebarTarget::Update(_)
                        | workspace::notebook::SidebarTarget::Settings
                )
                | Hover::Outline(OutlineTarget::Pin)
                | Hover::MarkdownLink(_)
                | Hover::MarkdownLinkText(_)
                | Hover::RemoteImage(_)
                | Hover::SourceButton(_)
                | Hover::Search(_)
                | Hover::Panel(
                    PanelButton::Tool(_)
                        | PanelButton::Details
                        | PanelButton::Ignored
                        | PanelButton::Expand
                        | PanelButton::Case
                        | PanelButton::Word
                        | PanelButton::Regex
                        | PanelButton::ReplaceAll
                )
                | Hover::RowAction(..)
                | Hover::Diff(
                    DiffTarget::Previous
                        | DiffTarget::Next
                        | DiffTarget::Layout
                        | DiffTarget::Collapse
                        | DiffTarget::Resolve(
                            _,
                            ConflictAction::TakeDisk
                                | ConflictAction::KeepBoth
                                | ConflictAction::KeepMine
                        )
                )
        )
    }
}

/// 正在进行的鼠标拖动。
#[derive(Debug, Clone, PartialEq)]
enum Drag {
    None,
    /// 已选字体列表右侧的排序手柄。
    FontChain {
        from: usize,
    },
    /// 拖动设置卡片的标题行；`grab` 是按下处相对卡片左上角的位置。
    SettingsCard {
        grab: (f32, f32),
    },
    /// 拖选文字。
    ///
    /// `by_word` 表示双击后按词扩展；`origin` 是起点（按词时是起始词的范围）。
    Select {
        by_word: bool,
        origin: (usize, usize),
    },
    /// 拖选整行：三击或点击行号栏后，按整行扩大选区；`line` 是按下的那一行。
    SelectLine {
        line: usize,
    },
    /// 列选择：`⇧⌥` 拖动或中键拖动；`anchor` 是按下处的（行，显示列）。
    Columns {
        anchor: (usize, usize),
    },
    /// `⌥` 拖动：添加一个选区；`origin` 是按下处的位置（字符偏移）。
    AddSelect {
        origin: usize,
    },
    Splitter {
        start_x: f32,
        start_width: f32,
    },
    /// 在 Markdown 预览中拖选文字（`App::drag_markdown`）。
    MarkdownText,
    /// 按下可跳转链接，抬手时触发跳转；移动超过阈值则转为文字拖选。
    MarkdownLink {
        version: Option<preview::markdown::MarkdownVersion>,
        url: String,
        start: (f32, f32),
        click_count: Option<u8>,
    },
    /// 按下 Markdown 图片，抬手时打开灯箱预览；移动超过阈值则转为文字拖选。
    MarkdownImage {
        image: crate::app::preview::markdown::resize::ImageAt,
        start: (f32, f32),
        click_count: Option<u8>,
    },
    /// 拖动 JSON 结构图的画布。
    Json {
        at: (f32, f32),
    },
    /// 拖动 Markdown 表格列分隔线调整列宽（`App::drag_table_col_resize`）。
    TableColResize,
    /// 拖动 `.base` 数据库表格列分隔线调整列宽。
    BaseColumn {
        col_idx: usize,
        start_x: f32,
        start_w: f32,
    },
    /// 在表格中拖选单元格（`App::drag_table`）。
    TableCells,
    /// 拖动表格行或列手柄调整顺序（`App::drag_table_handle`）。
    TableHandle,
    /// 拖动左侧块级手柄调整块或列表项顺序（`App::drag_block_handle`）。
    BlockHandle,
    /// 在 Markdown 正文两侧空白边距框选多块（`App::drag_margin_marquee`）。
    MarginMarquee,
    /// 拖动图片预览中的图片（`App::drag_picture`）；`at` 是上一次的鼠标位置（窗口坐标）。
    Picture {
        at: (f32, f32),
    },
    /// 在终端中拖选文字。
    TerminalSelect,
    /// 终端中的程序启用了鼠标上报：按住参数所示的按键拖动，松开时上报。
    TerminalMouse(plinth_pty::input::Button),
    /// 拖动编辑区与终端面板之间的间距：按下时的坐标与面板当时的尺寸。
    ///
    /// 面板位于下方时为纵坐标和高度，位于右侧时为横坐标和宽度。
    TerminalDivider {
        start: f32,
        size: f32,
    },
    /// 拖动分栏预览中间的分隔线：按下时的横坐标、源代码一侧当时的宽度（逻辑像素）。
    SplitDivider {
        start_x: f32,
        start_left: f32,
    },
    /// 拖动编辑区窗格之间的第 `index` 道分隔线。
    PaneDivider {
        index: usize,
    },
    /// 拖动缩略图的滑块；指针在纵坐标 `from`（逻辑像素）时，滚动位置是 `scroll`。
    Minimap {
        from: f32,
        scroll: f64,
    },
    /// 拖动滚动条。
    ///
    /// `grab` 是按下点到滑块起点（顶边或左边）的距离（像素）。
    Scrollbar {
        bar: Scrollbar,
        grab: f32,
    },
    /// 在当前持有焦点的输入框中拖选文字。
    Field,
    /// 在差异右侧拖选：`unit` 为扩展单位（字、词或行），`origin` 为按下时选中的范围
    /// （右侧文档中的字符偏移）；`add` 为 `true` 时表示 `⌥` 拖动，只修改主选区并保留其余光标。
    DiffSelect {
        unit: diff::SelectUnit,
        origin: (usize, usize),
        add: bool,
    },
    /// 在差异右侧进行列选择（`⇧⌥` 拖动、中键拖动）；`anchor` 是按下处的（行，显示列）。
    DiffColumns {
        anchor: (usize, usize),
    },
    /// 在差异的只读一侧拖选；`unit`、`origin` 的含义同 [`Drag::DiffSelect`]，
    /// 位置按第 `side` 侧的文本计算。
    DiffSelectRead {
        side: usize,
        unit: diff::SelectUnit,
        origin: (usize, usize),
    },
    /// 只预览透明度，松开鼠标后再保存。
    SidebarTransparency {
        track: Rect,
        value: u8,
    },
    /// 拖动排版刻度滑杆：实时预览排版变化，松开鼠标后再落盘。
    SettingSlider {
        setting: crate::layout::Setting,
        track: Rect,
        dirty: bool,
    },
    /// 在主题工作室的拾色器色域面或滑条内拖动选色。
    StudioColorPicker {
        channel: crate::app::settings::theme_studio::StudioColorChannel,
        rect: Rect,
    },
}

/// 一次鼠标按下的记录，用于识别连击。
#[derive(Debug, Clone, Copy)]
struct Click {
    /// 按下的时刻。
    at: Instant,
    /// 按下位置的横坐标（逻辑像素）。
    x: f32,
    /// 按下位置的纵坐标（逻辑像素）。
    y: f32,
    /// 连击次数：1 为单击，2 为双击选词，3 为三击选行。
    count: u8,
}

/// 光标闪烁的半周期，即显示与隐藏各持续的时间。
///
/// 取自调参：半周期为 530 ms 时闪烁清晰可辨，且不显得跳动。
const BLINK: Duration = Duration::from_millis(530);
/// 光标停止闪烁、保持显示之前的无输入时长。
///
/// 闪烁停止后不再定时重绘，窗口长时间无变化时不再按 `BLINK` 的间隔唤醒事件循环。
const BLINK_STOP: Duration = Duration::from_secs(10);
/// 两次按下判定为连击的最大间隔。
///
/// 400 ms 不得短于系统双击间隔的常见设置，否则正常的双击会被判定为两次单击。
const DOUBLE_CLICK: Duration = Duration::from_millis(400);
/// 全局搜索进行中，界面主动收取一次结果的间隔。
///
/// 取自调参：结果每 100 ms 并入界面一次时，搜索期间的输入仍能及时响应。
const GLOBAL_POLL: Duration = Duration::from_millis(100);

/// 「只显示匹配的行」的缓存键，各项依次为：文档、版本号、匹配的行数、已搜索到的位置、是否有查询。
type FilterKey = (DocumentId, u64, usize, usize, bool);

/// 同时固定的高亮的最大数量（个），等于高亮调色板的颜色数。
///
/// 超出时移除最早的一个并沿用其颜色，同一屏中的颜色互不相同。
pub(crate) const WORD_HIGHLIGHT_COUNT: usize = 6;

/// 固定高亮的一个查找内容：编辑区与差异两栏中，各处字面相同的文字铺上同一种颜色。
#[derive(PartialEq, Eq)]
pub(crate) struct WordHighlight {
    /// 要标注的文字。
    pub chars: Vec<char>,
    /// 是否只标注完整的词：由光标所在的词生成时为真，由选中的文字生成时为假。
    pub whole_word: bool,
}

/// 应用状态：编辑器、界面状态、绘制时记录的几何，以及窗口和事件循环的句柄。
///
/// 各功能的事件处理方法分布在 `app/` 的子模块中，均只读写本结构的字段。
pub struct App {
    /// 本帧绘制时记录的可点击范围与位置。
    pub hits: hits::Hits,
    // 编辑器、配置和历史
    /// 打开的文档、工作区、光标和选区。
    pub editor: Editor,
    /// 终端面板（终端模块）。
    pub(crate) terminal: terminal::TerminalPanel,
    /// 当前生效的配置。
    pub config: Config,
    /// Export preset registry (`export-presets.json`).
    pub(crate) export_presets: plinth_config::ExportPresets,
    /// Per-folder remote sync profile registry (`sync-profiles.json`).
    pub(crate) sync_profiles: plinth_config::sync::SyncProfiles,
    /// Private workspace registry (`workspaces.json`: managed & in-place mounted workspaces).
    pub(crate) workspaces: plinth_config::WorkspaceRegistry,
    /// 配置与状态文件的写回：文件的路径、配置文件当前的内容和配置的版本号。
    pub(crate) store: settings::Store,
    /// 配置中的主题选择；`Auto` 时跟随系统外观。
    pub theme_choice: ThemeChoice,
    /// 最近打开的目录和各目录的现场。
    pub state: State,
    /// 未保存内容的备份，用于退出后恢复。
    pub backup: lifecycle::backup::BackupState,
    /// 临时打开（`--wait`、`-`）时需要等待的标签和标准输入的读取状态。
    pub(crate) one_off: lifecycle::one_off::OneOff,
    /// 测试和测量中请求打开终端的目录；此时不真正打开终端。
    pub opened_terminal: Option<PathBuf>,

    // 外观
    /// 当前主题的颜色。
    pub palette: Palette,
    /// 当前已解析主题。
    pub(crate) active_theme: std::sync::Arc<plinth_theme::Theme>,
    /// 随机主题混合器生成的临时实时预览主题（未保存前生效，关闭或改选主题后清空）。
    pub(crate) theme_preview: Option<std::sync::Arc<plinth_theme::Theme>>,
    /// 实时预览主题的修订号：用于同步到其他主窗口。
    pub(crate) theme_preview_rev: u64,
    /// 排版主题的修订号。
    pub(crate) theme_rev: u64,
    /// 当前可选择的主题。
    pub(crate) themes: crate::theme::registry::ThemeRegistry,
    /// 已安装的扩展与活跃 L0 贡献能力（由实验性开关控制）。
    pub(crate) extensions: crate::extensions::ExtensionRegistry,
    #[cfg(not(target_arch = "wasm32"))]
    plugin_runs: plugins::Runs,
    /// 界面字体和等宽字体的字体、字号。
    pub fonts: ViewFonts,
    /// 字体重载版本号，切换正文或代码字体时递增以失效排版缓存。
    pub(crate) font_rev: u64,
    /// 各字体的行高、基线等尺寸和字符格的宽度（逻辑像素），随字体设置和缩放比例更新。
    pub(crate) metrics: lifecycle::TextMetrics,

    // 焦点、鼠标和键盘
    /// 键盘焦点所在的区域。
    pub focus: Focus,
    /// 鼠标与修饰键的状态：位置、悬停与拖动的目标、按下时所在的控件。
    pub(crate) pointer: input::Pointer,
    /// 当前的触摸接触点与正在识别的触摸手势。
    touch: input::touch::TouchState,
    /// 系统窗口及其状态。
    pub window: lifecycle::window::WindowState,

    // 光标和输入法
    /// 光标闪烁的状态。
    pub blink: animation::Blink,
    /// 输入法的状态。
    pub ime: input::keyboard::ImeState,

    // 布局，以及绘制时记录、点击时使用的几何
    /// 上一帧的布局：各区域的位置与大小，点击时据此确定点击目标。
    pub layout: Layout,
    /// 标签栏的标签和滚动状态。
    pub tabs: TabBar,
    /// 编辑区的各个窗格在界面上的位置和状态。
    pub(crate) panes: workspace::panes::PaneUi,
    /// 差异视图的界面状态。
    pub diff: diff::DiffState,
    /// 状态栏的界面状态。
    pub status: status::StatusState,
    /// 编辑区跨帧复用的缓存和待采用的计算结果。
    pub(crate) caches: editor::EditorCaches,
    /// 各类预览的状态：图片、表格、分栏、Markdown 与 PDF。
    pub(crate) preview: preview::PreviewState,
    /// 界面各处出现、消失与折叠的过渡动画。
    pub(crate) motion: animation::Motions,
    /// 更新日志的状态：待显示的更新提示、所在的标签和要显示的版本范围。
    pub(crate) release_notes: release_notes::ReleaseNotes,
    /// 状态栏键路径的缓存与扫描记录。
    pub key_path: status::breadcrumb::KeyPath,
    /// 侧栏及其中的面板：文件树、搜索、大纲，以及文件树中的重命名和拖入。
    pub(crate) panels: workspace::Panels,
    /// 已保存笔记的链接索引和反链页尾状态。
    pub(crate) note_links: workspace::note_links::State,
    /// 滚动的状态：滚轮与触控板的输入、平滑滚动的过渡、惯性滚动和滚动条的显示。
    pub(crate) scroll: scroll::ScrollState,

    // 侧栏和文件树
    /// 跳转：位置历史、后台的定义查找和名字旁的提示。
    pub(crate) jumps: editor::Jumps,
    /// 覆盖在界面之上的浮层：右键菜单、快速打开、对话框、提示框和悬停提示。
    pub(crate) overlays: input::Overlays,
    /// 编辑区水平滚动条的内容宽度（逻辑像素），绘制时更新；没有水平滚动条时为 0。
    pub text_content_w: f32,
    /// 预览标签的文档；是否仍是预览标签见 [`App::preview_index`]。
    preview_tab: Option<plinth_editor::DocumentId>,

    // 编辑区
    /// 剪贴板。
    pub(crate) clipboard: editor::clipboard::Clipboard,

    // 查找条和跳转条
    /// 编辑区顶部的输入条：查找条与跳转条。
    pub(crate) bars: editor::InputBars,
    /// 阅读时固定的词或短选区及其颜色编号，按标记时间从早到晚排列。
    pub(crate) word_highlights: Vec<(usize, WordHighlight)>,
    /// 源码模式下的英文拼写检查问题缓存与可见文档。
    pub(crate) source_spell: editor::spell::SourceSpellState,
    /// 测试中记录最近一次触发「打印…」生成的临时 PDF 路径。
    #[cfg(test)]
    pub(crate) last_print_pdf: Option<std::path::PathBuf>,

    // 快速打开
    /// 与磁盘的同步：目录的监视，以及文件在后台的读取、保存和改动。
    pub(crate) disk: workspace::DiskState,
    /// 本窗口最近关闭的标签、最近切换到的文件和最近使用的命令。
    pub(crate) history: workspace::History,
    /// 两段组合键（如 `⌘K ⌘S`）的第一段，正在等待第二段。
    pub(crate) pending_chord: Option<crate::keymap::Stroke>,
    /// 单按修饰键的状态，用于连按两下修饰键的快捷键。
    pub(crate) taps: input::tap::Taps,

    /// 设置浮层：当前页、分类和各输入框。
    pub settings: SettingsState,

    // 右键菜单、关闭和退出
    /// 删除文件使用的函数：正常运行时移到废纸篓，测试中替换为直接删除，避免写入用户的废纸篓。
    pub trash: fn(&Path) -> std::io::Result<()>,
    /// 关闭与退出流程的状态。
    pub closing: lifecycle::closing::Closing,
    /// 退出前是否需要询问用户（各窗口共用同一个值，见 [`crate::plinth::Shared::ask_on_quit`]）。
    pub(crate) ask_on_quit: Arc<AtomicBool>,

    // 状态栏消息和悬停提示
    /// 文件已从磁盘删除、自动保存因此未写入且已提示过用户的文档；失去焦点时不再重复提示。
    deleted_told: HashSet<DocumentId>,
    /// 自动保存的时机：焦点是否离开编辑区，停止输入后何时保存。
    auto_save_watch: workspace::files::AutoSaveWatch,
    /// 右上角提示条的状态。
    pub notice: lifecycle::notice::Notice,

    // 窗口和事件循环
    /// 帧的绘制与呈现：渲染器、下一帧的安排和测量。
    pub(crate) frame: lifecycle::FrameState,
    /// 本窗口与应用层的联系：事件代理、窗口编号和各窗口共用的状态。
    pub(crate) link: lifecycle::AppLink,
    /// 创建窗口时使用一次的参数：位置、是否全屏、共用的字形缓存和激活令牌。
    pub(crate) opening: lifecycle::Opening,
    /// 在途的耗时后台任务状态，防止重复并发触发。
    pub(crate) tasks: lifecycle::BackgroundTasks,
}

impl App {
    /// 请求在下一帧重绘本窗口。
    ///
    /// 文件树的可见行变化后都会请求重绘：其中尚未读取的目录在此交给后台（[`App::fetch_tree`]）。
    /// 标记画面为脏，下一帧完整重绘，并使底层静态快照失效。
    pub(crate) fn request_redraw(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.tasks.sync_guard.is_some() {
            self.refresh_sync_guard();
        }
        self.frame.dirty = true;
        self.frame.damage = lifecycle::FrameDamage::Full;
        self.frame.backdrop.invalidate();
        self.fetch_tree();
    }

    /// 标记画面为脏并声明下一帧仅需重绘逻辑像素矩形 `rect`（如已有全量请求则保留全量）。
    pub(crate) fn request_damage_redraw(&mut self, rect: Rect) {
        self.frame.dirty = true;
        match &mut self.frame.damage {
            lifecycle::FrameDamage::Idle => {
                self.frame.damage = lifecycle::FrameDamage::Partial(vec![rect]);
            }
            lifecycle::FrameDamage::Partial(rects) => rects.push(rect),
            lifecycle::FrameDamage::Full => {}
        }
    }

    /// 标记画面为脏，但声明本帧变更仅发生在顶层浮层/模态卡片内部，保留底层静态主区快照可复用。
    pub(crate) fn request_overlay_redraw(&mut self) {
        self.frame.dirty = true;
    }

    /// 在后台线程上执行 `job`，完成后发送事件 `done` 唤醒界面线程处理结果（[`App::finished`]）。
    ///
    /// 测试中没有事件循环：在当前线程上执行 `job`，之后直接调用 [`App::finished`] 处理结果。
    fn spawn_then(&mut self, done: UserEvent, job: impl FnOnce() + Send + 'static) {
        match self.link.proxy.clone() {
            Some(proxy) => plinth_editor::background::spawn(move || {
                job();
                let _ = proxy.send_event(done);
            }),
            None => {
                job();
                self.finished(done);
            }
        }
    }

    /// 在单独创建的线程上执行 `job`，完成后发送事件 `done`；其余行为同 [`App::spawn_then`]。
    ///
    /// 用于运行子进程并等待其结束、耗时没有上限的任务
    /// （[`plinth_editor::background::spawn_blocking`]）。
    ///
    /// 测试中没有事件循环：在当前线程上执行 `job`，之后直接调用 [`App::finished`] 处理结果。
    fn spawn_blocking_then(&mut self, done: UserEvent, job: impl FnOnce() + Send + 'static) {
        match self.link.proxy.clone() {
            Some(proxy) => plinth_editor::background::spawn_blocking(move || {
                job();
                let _ = proxy.send_event(done);
            }),
            None => {
                job();
                self.finished(done);
            }
        }
    }

    /// 处理后台任务完成事件 `done`（见 [`App::spawn_then`]）对应的结果。
    ///
    /// 事件循环与测试中就地运行的任务都经由此处，事件与结果处理函数的对应关系只在此处定义。
    fn finished(&mut self, done: UserEvent) {
        match done {
            UserEvent::Reread => self.poll_rereads(),
            UserEvent::TreeScanned => self.poll_tree_scans(),
            #[cfg(target_os = "macos")]
            UserEvent::CloudRows => self.poll_cloud_rows(),
            UserEvent::NotebookSearchScanned => self.poll_notebook_search(),
            UserEvent::QuickBodySearched => self.poll_quick_body(),
            UserEvent::QuickPassageLocated => self.poll_passage_jump(),
            UserEvent::NotebookQueryDone => self.poll_notebook_query(),
            UserEvent::NoteLinksScanned => self.poll_note_links(),
            UserEvent::BaseScanned => self.poll_base_scans(),
            UserEvent::BaseCoverDecoded => self.poll_base_covers(),
            UserEvent::SpellScanned => self.poll_spell_scan(),
            UserEvent::PasteImagesLocalized => self.poll_paste_localized(),
            UserEvent::Saved => self.poll_saves(),
            UserEvent::Loaded => self.poll_loads(),
            UserEvent::Counted => self.poll_words(),
            UserEvent::BackedUp => self.collect_backups(false),
            UserEvent::Replaced => self.poll_replace_all(),
            UserEvent::Wrapped => self.poll_wraps(),
            other => debug_assert!(false, "{other:?} 不是后台任务做完的事件"),
        }
    }

    /// 返回本窗口的系统窗口编号；窗口尚未创建时为 `None`。
    pub(crate) fn window_id(&self) -> Option<winit::window::WindowId> {
        self.window.handle.as_ref().map(|w| w.id())
    }

    /// 返回鼠标位置（逻辑像素）。
    pub(crate) fn mouse(&self) -> (f32, f32) {
        self.pointer.mouse
    }

    /// 是否正在用鼠标拖动（拖选文字、拖动分隔条等）。
    pub(crate) fn dragging(&self) -> bool {
        self.pointer.drag != Drag::None
    }

    /// 是否按下主修饰键：macOS 上为 ⌘，其他系统上为 Ctrl（用于单击多选、比较、打开链接）。
    pub(crate) fn command_held(&self) -> bool {
        if cfg!(target_os = "macos") {
            self.pointer.modifiers.super_key()
        } else {
            self.pointer.modifiers.control_key()
        }
    }

    /// 设置悬停目标。
    ///
    /// 目标是带提示的按钮时记录悬停开始的时刻，悬停足够久后才显示提示。
    pub(super) fn set_hover(&mut self, hover: Hover) {
        // 窗口内的菜单覆盖在上方时，下方的部件均不视为悬停（`hover_at` 同样如此）。
        let popup_open = self.popup().is_some();
        let hover = if popup_open { Hover::None } else { hover };
        if hover == self.pointer.hover {
            return;
        }

        let now = Instant::now();
        if popup_open {
            self.overlays.tooltip.warm_until = None;
        }
        let was_shown = self.overlays.tooltip.shown
            || (self.overlays.tooltip.since)
                .is_some_and(|s| now.saturating_duration_since(s) >= crate::theme::TOOLTIP_DELAY);
        let is_warm =
            was_shown || (self.overlays.tooltip.warm_until).is_some_and(|until| now <= until);

        let picker_only =
            |h: Hover| matches!(h, Hover::None | Hover::PickerRow(_) | Hover::PickerPart(_));
        let overlay_only = self.picker_backdrop_eligible()
            && picker_only(hover)
            && picker_only(self.pointer.hover)
            && !hover.has_tooltip()
            && !self.pointer.hover.has_tooltip();
        let prev_hover = self.pointer.hover;
        self.pointer.hover = hover;

        if hover.has_tooltip() && is_warm {
            // 已展示或刚离开提示不久时直接切换到新按钮的提示，无需重新等待停留延迟。
            self.overlays.tooltip.link.take();
            self.overlays.tooltip.last.take();
            self.overlays.tooltip.leaving = None;
            self.overlays.tooltip.warm_until = None;
            let full = crate::theme::TOOLTIP_DELAY + crate::app::animation::TOOLTIP_FADE;
            self.overlays.tooltip.since = Some(now.checked_sub(full).unwrap_or(now));
            self.overlays.tooltip.shown = true;
        } else if !hover.has_tooltip() && was_shown {
            self.leave_tooltip();
            self.overlays.tooltip.warm_until = Some(now + crate::theme::TOOLTIP_WARM_WINDOW);
            self.overlays.tooltip.since = None;
            self.overlays.tooltip.shown = false;
        } else {
            self.leave_tooltip();
            self.overlays.tooltip.since = hover.has_tooltip().then_some(now);
            self.overlays.tooltip.shown = false;
            if !hover.has_tooltip()
                && self
                    .overlays
                    .tooltip
                    .warm_until
                    .is_some_and(|until| now > until)
            {
                self.overlays.tooltip.warm_until = None;
            }
        }

        let language_hover = self.preview.markdown.suggest.code_badge.is_some()
            && matches!((prev_hover, hover), (Hover::Suggest(_), Hover::Suggest(_)));
        if overlay_only || language_hover {
            self.request_overlay_redraw();
        } else {
            let passive_image_hover = |h: Hover| matches!(h, Hover::None | Hover::MarkdownImage);
            if !was_shown
                && !hover.has_tooltip()
                && self.preview.markdown.image_hover.is_none()
                && passive_image_hover(hover)
                && passive_image_hover(prev_hover)
            {
                return;
            }
            self.request_redraw();
        }
    }

    /// 结束所有进行中的拖动。
    ///
    /// 按住鼠标时切换到其他应用不会收到松开事件；若不结束拖动，切回后即使未按键，
    /// 移动鼠标时分隔条、选区、滚动条和标签仍会跟随移动。
    fn drop_drags(&mut self) {
        self.cancel_tree_drag();
        self.cancel_tab_drag();
        self.pointer.drag = Drag::None;
        self.pointer.close_pressed = None;
        self.pointer.control_pressed = None;
    }

    fn reset_blink(&mut self) {
        self.blink.epoch = Instant::now();
        self.blink.visible = true;
    }

    /// 主编辑区当前是否满足使用 macOS 硬件光标层的条件（窗口聚焦、位于编辑区、无输入法组字且无浮层遮挡）。
    pub(crate) fn hardware_caret_eligible(&self) -> bool {
        self.focus == Focus::Editor
            && self.bars.goto_input.is_none()
            && self.layout.search.h == 0.0
            && self.overlays.form_dialog.is_none()
            && self.caret_unobscured()
    }

    /// 编辑区与输入框光标共用的遮挡和动画检查。
    fn caret_unobscured(&self) -> bool {
        self.window.focused
            && self.ime.preedit.is_empty()
            && !self.settings.standalone
            && !self.settings.open
            && self.settings.motion.is_none()
            && self.overlays.alert.is_none()
            && self.popup().is_none()
            && !self.overlays.picker.open
            && self.overlays.picker.property.is_none()
            && self.overlays.picker.places_out.is_none()
            && !self.overlays.tooltip.shown
            && self.notice.text.is_none()
            && self.notice.leaving.is_none()
            && self.terminal.grow.is_none()
            && self.preview.markdown.suggest.at.is_none()
            && self.active_conflict().is_none()
            && self.file_hover().is_none()
            && self.tree_dragging().is_none()
            && self.tabs_dragged_out().is_empty()
            && self.panels.tree.overflow.is_none()
            && self.panels.global.overflow.is_none()
            && self.preview.markdown.diagram.is_none()
            && !self.has_seamless_popover()
            && self.preview.markdown.link_hover.is_none()
            && self.panes.drop.is_none()
            && self.overlays.tooltip.link.borrow().is_none()
            && !self.non_caret_animating()
    }

    /// 专注写作模式下鼠标不在顶部栏附近时，自动淡化顶部 chrome 以减少视觉干扰。
    pub(crate) fn focus_chrome_dimmed(&self) -> bool {
        let chrome_bottom = if self.layout.view_header.h > 0.0 {
            self.layout.view_header.bottom()
        } else {
            TOP_BAR_END + 12.0
        };
        self.markdown_focus()
            && !self.settings.open
            && self.overlays.context_menu.is_none()
            && self.pointer.mouse.1 > chrome_bottom + 2.0
    }

    /// 在每帧绘制之前推进搜索：继续搜索一个时间片；等待中的跳转已有结果时执行跳转，并按
    /// 搜索结果过滤行。
    fn advance_search(&mut self) {
        // 查找条关闭时也可能有等待中的跳转：⌘G、F3 在大文件中一个时间片内没有搜到下一处。
        let searching = self.bars.find.open || self.bars.find.pending_jump.is_some();
        if searching && let Some((id, _)) = self.update_diff_find(plinth_editor::SearchPass::Frame)
        {
            // 记录的跳转只对当时的文档有效，切换标签后作废。
            match self.bars.find.pending_jump {
                Some((pending, pos, backwards)) if pending == id => {
                    self.jump_to_match(pos, backwards);
                }
                Some(_) => self.bars.find.pending_jump = None,
                None => {}
            }
            self.apply_line_filter();
            return;
        }
        // 焦点在预览上时查找预览的文字。
        let preview = searching && self.markdown_focused() && self.markdown_find_doc().is_some();
        let doc = if preview {
            self.preview.markdown.find_doc.as_ref()
        } else {
            self.editor.active()
        };
        match doc {
            Some(doc) if searching => {
                self.bars
                    .search
                    .update_for(doc, plinth_editor::SearchPass::Frame);

                // 记录的跳转只对当时的文档有效，切换标签后作废。
                match self.bars.find.pending_jump {
                    Some((id, pos, backwards)) if id == doc.id => {
                        self.jump_to_match(pos, backwards);
                    }
                    Some(_) => self.bars.find.pending_jump = None,
                    None => {}
                }
            }
            // 标签全部关闭时，等待中的跳转作废；否则会一直按「尚未搜完」处理，每帧都继续绘制。
            None => self.bars.find.pending_jump = None,
            Some(_) => {}
        }
        self.apply_line_filter();
    }
}
