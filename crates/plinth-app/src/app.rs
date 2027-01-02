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
pub(crate) mod image_hosts;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod image_upload;
pub(crate) mod import;
pub(crate) mod input;
mod lifecycle;
#[cfg(not(target_arch = "wasm32"))]
mod plugins;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use plugins::catalog::{CatalogView, SharedCatalog};
pub(crate) mod preview;
mod release_notes;
mod setup;
pub use setup::{SetupAction, SetupPage};
pub(crate) mod scroll;
pub(crate) mod settings;
#[cfg(test)]
mod snapshot;
pub(crate) mod status;
#[cfg(feature = "experimental-modules")]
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
#[cfg(test)]
pub use editor::conflict::OverwriteChoice;
pub(crate) use editor::conflict::ReviewState;
pub use editor::conflict::{ConflictAction, DeletedAction};
pub use editor::editing::BraceKey;
pub use editor::folding::FoldMotion;
pub(crate) use editor::folding::fold_column;
pub(crate) use editor::navigation::HistoryStep;
pub(crate) use editor::scrollbar::{ScrollArea, Scrollbars, ThumbLook};
pub use editor::sticky::StickyRow;
pub(crate) use editor::sticky::{place_sticky_rows, sticky_limit};
pub use hits::TreeRowAction;
pub(crate) use input::context_menu::{
    CHECK_COLUMN, ICON_COLUMN, MenuAnchor, MenuIcon, POPUP_PAD, POPUP_TEXT_X, PopupHit, PopupLevel,
    PopupMenu, PopupRow, WorkspaceMenuIcon, draw_callout_menu_icon, folder_rows,
};
pub use input::context_menu::{
    ContextMenu, DeleteEvent, MenuButton, MenuCommand, MenuEntry, MenuTarget, TableMenuKind,
};
pub(crate) use input::desktop_menu;
pub(crate) use input::palette::PaletteCommand;
#[cfg(test)]
pub use input::palette::palette;
pub(crate) use lifecycle::BackdropLayer;
pub use lifecycle::ShellEvent;
pub(crate) use lifecycle::alert::{AlertButton, AlertKey, AlertLayoutKey, AlertPart, InAppAlert};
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
pub(crate) use scroll::ScrollTarget;
pub(crate) use settings::shortcuts::KeyEdit;
pub use settings::{DefaultMarkdownStatus, DialogCache, SettingsState};
pub(crate) use status::language_picker::LanguageRow;
pub use status::motion::{StatusEntry, StatusKey, StatusMotion, StatusRow};
pub use status::status_bar::{StatusItem, WindowUpdate, indent_label};
pub use terminal::TerminalEvent;
#[allow(unused_imports, reason = "re-exports items to app submodules")]
pub use workspace::WorkspaceEvent;
pub use workspace::file_drop::DropZone;
pub use workspace::files::{Pick, PickEvent, PlaceholderAction, TabBar, TabHit};
pub(crate) use workspace::global::{
    CARD_PAD_BOTTOM, CARD_PAD_TOP, FILE_HEADER_H, FILE_PATH_H, ResultOverflow,
};
pub use workspace::global::{GlobalSearch, ResultRow};
pub use workspace::outline::OutlineState;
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

// Desktop event types and window helpers are unavailable on the canvas host.
#[cfg(not(target_arch = "wasm32"))]
pub use self::{
    export::ExportEvent,
    lifecycle::recovery::RecoveryEvent,
    plugins::PluginEvent,
    settings::{events::SettingsEvent, themes::ThemeEvent},
    workspace::files::DesktopPick,
};
#[cfg(not(target_arch = "wasm32"))]
use {
    self::lifecycle::{appearance::forced_theme, window::frame_interval},
    winit::dpi::LogicalSize,
};

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
// 只在 macOS 的系统回调（⌘Q 前是否询问）中读写。
#[cfg(target_os = "macos")]
use std::sync::atomic::Ordering;
use web_time::{Duration, Instant};

use winit::application::ApplicationHandler;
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
    Layout, Scrollbar, SearchButton, Setting, SettingControl, SettingsLayout, SettingsPage,
    SettingsPart, SidebarView, THEME_CHOICES, TreeTool, editor_content_height, scroll_to_show,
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

/// 打开目录的目标窗口。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenIn {
    /// 在当前窗口打开。
    CurrentWindow,
    /// 在新窗口打开。
    NewWindow,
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

/// Completion signals sent by background tasks, workers, and file watchers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackgroundJob {
    /// Cloud placeholder rows refreshed on macOS.
    #[cfg(target_os = "macos")]
    CloudRows,
    /// Externally modified files checked or reread in the background.
    Reread,
    /// File tree directories rescanned in the background.
    TreeScanned,
    /// Notebook search index scan produced a page or finished.
    NotebookSearchScanned,
    /// Quick-open modification times checked.
    QuickFilesSearched,
    /// Quick-open body search produced a batch or finished.
    QuickBodySearched,
    /// Quick-open passage location finished.
    QuickPassageLocated,
    /// The source line of a linked Markdown heading is ready.
    SourceHeadingLocated,
    /// Note link index updated in the background.
    NoteLinksScanned,
    /// Bases workspace note index scan finished.
    BaseScanned,
    /// Bases cover thumbnail decoded in the background.
    BaseCoverDecoded,
    /// Markdown spellcheck candidate scan finished.
    SpellScanned,
    /// Remote image pasted into Markdown finished downloading.
    #[cfg_attr(
        any(target_arch = "wasm32", test),
        allow(dead_code, reason = "called only in non-test desktop builds")
    )]
    PasteImagesLocalized,
    /// A local image scan or one upload completed.
    #[cfg(not(target_arch = "wasm32"))]
    ImageUpload,
    /// Background save of a document completed.
    Saved,
    /// Background read of a newly opened document completed.
    Loaded,
    /// Markdown word count finished in the background.
    Counted,
    /// Hot-exit backup batch finished writing.
    BackedUp,
    /// Cross-file replace-all finished writing unopened files.
    Replaced,
    /// Background soft-wrap computation for a large file completed.
    Wrapped,
    /// Global search produced new results or finished.
    Searched,
    /// Quick-open file index finished building.
    Indexed,
    /// Background image decode or SVG rasterization finished.
    ImageReady,
    /// Background diff tab recomputation finished.
    Rediffed,
    /// Background outline symbol extraction finished.
    Outline,
    /// Background flat notes directory scan or excerpt batch finished.
    FlatNotesScanned,
    /// File watcher reported external modifications in the workspace.
    FilesChanged,
    /// Background reader received stdin data (`plinth -`).
    #[cfg_attr(
        target_arch = "wasm32",
        allow(dead_code, reason = "desktop-only; not called on wasm32")
    )]
    StdinRead,
}

impl From<BackgroundJob> for UserEvent {
    fn from(job: BackgroundJob) -> Self {
        Self::Background(job)
    }
}

pub use editor::conflict::DiskEvent;
#[cfg(target_os = "macos")]
pub use lifecycle::install::InstallEvent;
pub use settings::UpdateEvent;
#[cfg(target_os = "macos")]
pub use settings::quick_look::QuickLookEvent;
pub use workspace::folders::WorkspaceTransferEvent;

/// 后台线程和系统回调（面板、菜单、提示框）送回事件循环的事件。
#[derive(Debug)]
pub enum UserEvent {
    /// macOS Quick Look diagnostic events.
    #[cfg(target_os = "macos")]
    QuickLook(QuickLookEvent),
    /// Desktop settings, font transfer, and language install events.
    #[cfg(not(target_arch = "wasm32"))]
    Settings(SettingsEvent),
    /// 主题子系统事件。
    #[cfg(not(target_arch = "wasm32"))]
    Theme(ThemeEvent),
    /// 插件与扩展子系统事件。
    #[cfg(not(target_arch = "wasm32"))]
    Plugin(PluginEvent),
    /// Native open and save file picker events.
    Pick(PickEvent),
    /// Window shell, OS menu, dock, and close-confirmation events.
    Shell(ShellEvent),
    /// Update-check, update-state, and update-channel events.
    Update(UpdateEvent),
    /// macOS Applications-folder installation prompt events.
    #[cfg(target_os = "macos")]
    Install(InstallEvent),
    /// 文件删除子系统事件。
    Delete(DeleteEvent),
    /// 本机恢复材料子系统事件。
    #[cfg(not(target_arch = "wasm32"))]
    Recovery(RecoveryEvent),
    /// 导出与打印子系统事件。
    #[cfg(not(target_arch = "wasm32"))]
    Export(ExportEvent),
    /// Workspace prompt confirmations and background completion events.
    Workspace(WorkspaceEvent),
    /// Drag-and-drop, move, paste, and copy completion events.
    WorkspaceTransfer(WorkspaceTransferEvent),
    /// 终端子系统事件。
    Terminal(TerminalEvent),
    /// 后台已检查或重读被其他程序修改的文件。
    CopiedImage(Result<plinth_preview::image::Pixels, String>),
    /// Disk-conflict, save-choice, and file-reload events.
    Disk(DiskEvent),
    /// Completion signal from a background job launched by [`App::spawn_then`].
    Background(BackgroundJob),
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
        table_selection: Option<Box<preview::markdown::TableSelection>>,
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
    /// 右侧栏当前面板。
    RightSidebar,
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
                | Focus::RightSidebar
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

pub use input::mouse::hover::{
    ChromeHover, EditorHover, Hover, MarkdownHover, OverlayHover, PreviewHover, SidebarHover,
    StatusHover, TerminalHover,
};

pub(in crate::app) use input::mouse::drag_state::{
    DividerDrag, Drag, EditorDrag, MarkdownDrag, PreviewDrag, SettingsDrag, TerminalDrag,
};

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
    /// Persistent registries loaded outside `config.json`.
    pub(crate) registries: settings::Registries,
    /// 配置与状态文件的写回：文件的路径、配置文件当前的内容和配置的版本号。
    pub(crate) store: settings::Store,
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
    /// Theme selection, active theme, live preview, and registry.
    pub theme: lifecycle::appearance::ThemeState,
    /// 已安装的扩展与活跃 L0 贡献能力（由实验性开关控制）。
    pub(crate) extensions: crate::extensions::ExtensionRegistry,
    #[cfg(not(target_arch = "wasm32"))]
    plugin_runs: plugins::Runs,
    /// 界面字体和等宽字体的字体、字号。
    pub fonts: ViewFonts,
    /// 字体重载版本号，切换正文或代码字体时递增以失效排版缓存。
    pub(crate) font_rev: u64,
    /// 本窗口上次成功加载字体时的外部语言。别的窗口可能先更新进程共享的语言。
    font_external_locale: Option<String>,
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
    pub(crate) setup: Option<SetupPage>,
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
        #[cfg(all(feature = "experimental-modules", not(target_arch = "wasm32")))]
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
    fn spawn_then(&mut self, done: BackgroundJob, job: impl FnOnce() + Send + 'static) {
        match self.link.proxy.clone() {
            Some(proxy) => plinth_editor::background::spawn(move || {
                job();
                let _ = proxy.send_event(UserEvent::Background(done));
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
    fn spawn_blocking_then(&mut self, done: BackgroundJob, job: impl FnOnce() + Send + 'static) {
        match self.link.proxy.clone() {
            Some(proxy) => plinth_editor::background::spawn_blocking(move || {
                job();
                let _ = proxy.send_event(UserEvent::Background(done));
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
    fn finished(&mut self, done: BackgroundJob) {
        match done {
            BackgroundJob::Reread => self.poll_rereads(),
            BackgroundJob::TreeScanned => self.poll_tree_scans(),
            #[cfg(target_os = "macos")]
            BackgroundJob::CloudRows => self.poll_cloud_rows(),
            BackgroundJob::NotebookSearchScanned => self.poll_notebook_search(),
            BackgroundJob::QuickFilesSearched => self.poll_quick_files(),
            BackgroundJob::QuickBodySearched => self.poll_quick_body(),
            BackgroundJob::QuickPassageLocated => self.poll_passage_jump(),
            BackgroundJob::SourceHeadingLocated => self.poll_source_heading(),
            BackgroundJob::NoteLinksScanned => self.poll_note_links(),
            BackgroundJob::BaseScanned => self.poll_base_scans(),
            BackgroundJob::BaseCoverDecoded => self.poll_base_covers(),
            BackgroundJob::SpellScanned => self.poll_spell_scan(),
            BackgroundJob::PasteImagesLocalized => self.poll_paste_localized(),
            #[cfg(not(target_arch = "wasm32"))]
            BackgroundJob::ImageUpload => self.poll_image_upload(),
            BackgroundJob::Saved => self.poll_saves(),
            BackgroundJob::Loaded => self.poll_loads(),
            BackgroundJob::Counted => self.poll_words(),
            BackgroundJob::BackedUp => self.collect_backups(false),
            BackgroundJob::Replaced => self.poll_replace_all(),
            BackgroundJob::Wrapped => self.poll_wraps(),
            BackgroundJob::Searched => self.poll_global(),
            BackgroundJob::Indexed => self.picker_indexed(),
            BackgroundJob::ImageReady => self.poll_images(),
            BackgroundJob::Rediffed => self.poll_rediffs(),
            BackgroundJob::Outline => self.poll_outline(),
            BackgroundJob::FlatNotesScanned => self.poll_flat_notes(),
            BackgroundJob::FilesChanged => self.files_changed(),
            BackgroundJob::StdinRead => self.poll_stdin(),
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

    /// 是否正在用鼠标拖动（拖选文字、拖动分隔条、文件树条目、标签或终端标签等）。
    pub(crate) fn dragging(&self) -> bool {
        self.active_drag_kind()
            .is_some_and(|kind| kind != input::mouse::drag_session::ActiveDragKind::ExternalDrop)
    }

    /// 是否按下主修饰键：macOS 上为 ⌘，其他系统上为 Ctrl（用于单击多选、比较、打开链接）。
    pub(crate) fn command_held(&self) -> bool {
        if cfg!(target_os = "macos") {
            self.pointer.modifiers.super_key()
        } else {
            self.pointer.modifiers.control_key()
        }
    }

    /// 返回用于提示「热切换」的同组工具条；正文行、截断项与链接不参与热切换。
    fn tooltip_strip_group(hover: Hover) -> Option<animation::TooltipGroup> {
        use crate::app::hits::PanelHit;
        use crate::app::workspace::notebook::SidebarTarget;
        use animation::TooltipGroup;
        match hover {
            Hover::Chrome(ChromeHover::AppMenuButton | ChromeHover::SidebarButton)
            | Hover::Sidebar(
                SidebarHover::ViewTab(_) | SidebarHover::NotebookNav(SidebarTarget::ModeTab(_)),
            ) => Some(TooltipGroup::SidebarModes),
            Hover::Sidebar(
                SidebarHover::NotebookNav(SidebarTarget::Search | SidebarTarget::TreeMenu)
                | SidebarHover::TreeTool(_)
                | SidebarHover::TreeMore,
            ) => Some(TooltipGroup::SidebarHeader),
            Hover::Sidebar(SidebarHover::NotebookNav(
                SidebarTarget::NewNote
                | SidebarTarget::NewMenu
                | SidebarTarget::Update(_)
                | SidebarTarget::Locate
                | SidebarTarget::Settings,
            )) => Some(TooltipGroup::SidebarFooter),
            Hover::Chrome(
                ChromeHover::WorkspaceHistory(_)
                | ChromeHover::TabList
                | ChromeHover::Tab(_, true)
                | ChromeHover::NewTab
                | ChromeHover::Preview(_)
                | ChromeHover::Browser
                | ChromeHover::TerminalButton
                | ChromeHover::DocAction(_)
                | ChromeHover::RightSidebarButton,
            ) => Some(TooltipGroup::Document),
            Hover::Sidebar(SidebarHover::PluginPanel(PanelHit::Tool(_) | PanelHit::More)) => {
                Some(TooltipGroup::PanelTools)
            }
            Hover::Sidebar(SidebarHover::PluginPanel(PanelHit::Tree | PanelHit::Sort)) => {
                Some(TooltipGroup::PanelHeader)
            }
            Hover::Status(StatusHover::Item(_)) => Some(TooltipGroup::Status),
            Hover::Editor(EditorHover::Search(_)) => Some(TooltipGroup::Find),
            Hover::Terminal(TerminalHover::Header(_)) => Some(TooltipGroup::Terminal),
            Hover::Markdown(MarkdownHover::SelectionTool(_)) => Some(TooltipGroup::Selection),
            Hover::Markdown(MarkdownHover::LinkHover(_)) => Some(TooltipGroup::LinkActions),
            Hover::Markdown(MarkdownHover::DiagramTool(_)) => Some(TooltipGroup::Diagram),
            // Content rows, truncation-only items, links, and gutter never participate in warm handoff.
            _ => None,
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
            self.overlays.tooltip.warm = None;
        }
        let prev_group = Self::tooltip_strip_group(self.pointer.hover);
        let next_group = Self::tooltip_strip_group(hover);
        let was_shown =
            self.overlays.tooltip.shown && self.overlays.tooltip.last.borrow().is_some();
        let warm_from_prev = was_shown && prev_group.is_some() && prev_group == next_group;
        let warm_from_window = self
            .overlays
            .tooltip
            .warm
            .is_some_and(|(group, until)| now <= until && Some(group) == next_group);
        let is_warm = warm_from_prev || warm_from_window;

        let picker_only = |h: Hover| {
            matches!(
                h,
                Hover::None
                    | Hover::Overlay(OverlayHover::PickerRow(_))
                    | Hover::Overlay(OverlayHover::PickerPart(_))
            )
        };
        let overlay_only = self.picker_backdrop_eligible()
            && picker_only(hover)
            && picker_only(self.pointer.hover)
            && !hover.has_tooltip()
            && !self.pointer.hover.has_tooltip();
        let prev_hover = self.pointer.hover;
        let on_toc = |h: Hover| {
            matches!(
                h,
                Hover::Markdown(MarkdownHover::Toc(_))
                    | Hover::Editor(EditorHover::Scrollbar(Scrollbar::MarkdownToc))
            )
        };
        let toc_changed = on_toc(hover) != on_toc(prev_hover);
        if toc_changed {
            let close = self.clock(animation::TOC_FADE);
            let glow = self.clock(animation::TOC_GLOW);
            self.preview
                .markdown
                .toc
                .on_hover_change(on_toc(hover), || close, || glow);
        }
        let overlay_only = overlay_only && !toc_changed && !on_toc(hover) && !on_toc(prev_hover);
        self.pointer.hover = hover;
        let was_gutter = prev_hover == Hover::Editor(EditorHover::Gutter);
        let is_gutter = hover == Hover::Editor(EditorHover::Gutter);
        if was_gutter != is_gutter {
            if self.writing_markdown_source()
                && self.line_numbers_mode() == plinth_config::LineNumbers::Sparse
            {
                self.motion.gutter_hover_fade =
                    self.clock(animation::MOTION_BASE).map(|c| (is_gutter, c));
            }
            if !is_gutter {
                self.motion.gutter_hover_line = None;
            }
        }

        if hover.has_tooltip() && is_warm {
            // 同组工具条内已展示或刚离开提示不久时直接切换，无需重新等待停留延迟。
            self.overlays.tooltip.link.take();
            self.overlays.tooltip.last.take();
            self.overlays.tooltip.leaving = None;
            self.overlays.tooltip.warm = None;
            let full = crate::theme::TOOLTIP_DELAY + crate::app::animation::TOOLTIP_FADE;
            self.overlays.tooltip.since = Some(now.checked_sub(full).unwrap_or(now));
            self.overlays.tooltip.shown = true;
        } else if !popup_open && !hover.has_tooltip() && was_shown {
            self.leave_tooltip();
            self.overlays.tooltip.warm =
                prev_group.map(|group| (group, now + crate::theme::TOOLTIP_WARM_WINDOW));
            self.overlays.tooltip.since = None;
            self.overlays.tooltip.shown = false;
        } else {
            self.leave_tooltip();
            self.overlays.tooltip.since = hover.has_tooltip().then_some(now);
            self.overlays.tooltip.shown = false;
            if hover.has_tooltip()
                || self
                    .overlays
                    .tooltip
                    .warm
                    .is_some_and(|(_, until)| now > until)
            {
                self.overlays.tooltip.warm = None;
            }
        }

        let language_hover = self.preview.markdown.suggest.code_badge.is_some()
            && matches!(
                (prev_hover, hover),
                (
                    Hover::Markdown(MarkdownHover::Suggest(_)),
                    Hover::Markdown(MarkdownHover::Suggest(_))
                )
            );
        if overlay_only || language_hover {
            self.request_overlay_redraw();
        } else {
            let passive_image_hover =
                |h: Hover| matches!(h, Hover::None | Hover::Markdown(MarkdownHover::Image));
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

    /// 取消当前正在进行的拖拽（按下 `Esc` 时调用），返回是否确实取消了某个拖拽。
    pub(in crate::app) fn cancel_active_drag(&mut self) -> bool {
        self.cancel_active_drag_session()
    }

    /// 结束所有进行中的拖动。
    ///
    /// 按住鼠标时切换到其他应用不会收到松开事件；若不结束拖动，切回后即使未按键，
    /// 移动鼠标时分隔条、选区、滚动条和标签仍会跟随移动。
    fn drop_drags(&mut self) {
        self.drop_all_drags();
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
            && !self.preview.markdown.toc.floating_open()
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
