//! 应用和窗口的生命周期。
//!
//! 启动、事件循环、窗口和绘制、外观、提示条、关闭和退出、热退出的备份、临时打开模式。

use super::*;

pub(super) mod alert;
pub(crate) mod appearance;
pub(super) mod backup;
pub(super) mod closing;
pub(super) mod corners;
#[cfg(not(target_arch = "wasm32"))]
pub(super) mod discarded;
pub(super) mod events;
#[cfg(target_os = "macos")]
pub(super) mod install;
pub(super) mod notice;
pub(super) mod one_off;
pub(in crate::app) mod placement;
#[cfg(not(target_arch = "wasm32"))]
pub(super) mod recovery;
pub(super) mod redraw;
pub(super) mod relayout;
pub(super) mod shell_command;
pub(super) mod startup;
pub(super) mod terminal_layout;
pub(super) mod title_bar;
pub(super) mod window;

/// Window shell, OS menu, dock, and close-confirmation events routed through [`UserEvent`].
#[derive(Debug)]
pub enum ShellEvent {
    /// macOS `Cmd+Q` or Dock Quit was intercepted for close confirmation.
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "called only on macOS")
    )]
    QuitRequested,
    /// Menu bar Settings item (or `Cmd+,`) was triggered.
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "called only on macOS")
    )]
    OpenSettings,
    /// macOS traffic lights need repositioning after title-bar or fullscreen changes.
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "called only on macOS")
    )]
    TrafficLightsMoved,
    /// System accessibility display options changed.
    #[cfg(target_os = "macos")]
    AccessibilityDisplayChanged,
    /// An item in a native context menu was selected by `AppKit` tag.
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "called only on macOS")
    )]
    MenuCommand(isize),
    /// Registration, layout or command request from the Plasma global menu.
    #[cfg(target_os = "linux")]
    PlasmaMenu(desktop_menu::plasma::Event),
    /// An action chosen from the macOS menu bar.
    #[cfg(target_os = "macos")]
    DesktopMenuAction(crate::keymap::Action),
    /// A file was selected from a status-bar breadcrumb folder menu.
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "called only on macOS")
    )]
    FolderItem(PathBuf),
    /// New Window was selected from the Dock or window menu.
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "called only on macOS")
    )]
    NewWindow,
    /// Dock icon clicked on macOS while the window was closed.
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "called only on macOS")
    )]
    Reopen,
    /// Privileged `plinth` CLI installation or removal finished.
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "called only on macOS")
    )]
    ShellCommandDone(crate::shell_command::Done),
    /// Result of the close-confirmation alert.
    CloseConfirmed {
        /// Whether the user confirmed closing.
        decision: ConfirmDecision,
        /// Whether future confirmations remain enabled.
        ask: AskAgain,
    },
}

impl From<ShellEvent> for UserEvent {
    fn from(event: ShellEvent) -> Self {
        Self::Shell(event)
    }
}

/// 下一帧待重绘的脏区范围。
#[derive(Debug, Clone, Default)]
pub(in crate::app) enum FrameDamage {
    /// 无未决脏区（仍可检测纯垂直滚动等增量变化）。
    Idle,
    /// 仅需重绘指定的逻辑像素区域（例如非硬件光标下的单行闪烁）。
    Partial(Vec<Rect>),
    /// 全帧重绘。
    #[default]
    Full,
}

/// 上一帧纯文本编辑区的视图快照，用于判定下一帧是否符合整块像素滚动搬运条件。
#[derive(Debug, Clone, PartialEq)]
pub(in crate::app) struct TextScrollSnapshot {
    pub(in crate::app) doc_id: plinth_editor::DocumentId,
    pub(in crate::app) revision: u64,
    pub(in crate::app) selection: plinth_core::Selection,
    pub(in crate::app) extra_selections_len: usize,
    pub(in crate::app) scroll_y: f32,
    pub(in crate::app) scroll_x: f32,
    pub(in crate::app) text_area: Rect,
    pub(in crate::app) gutter_area: Rect,
    pub(in crate::app) editor_area: Rect,
    pub(in crate::app) window_area: Rect,
    pub(in crate::app) scale: f32,
    pub(in crate::app) blink_visible: bool,
    pub(in crate::app) editor_focused: bool,
    pub(in crate::app) dark: bool,
    pub(in crate::app) hover: Hover,
}

/// 上一帧 Markdown 全文预览的视图快照，用于判定下一帧是否符合整块像素滚动搬运条件。
#[derive(Debug, Clone, PartialEq)]
pub(in crate::app) struct MarkdownScrollSnapshot {
    pub(in crate::app) doc_id: plinth_editor::DocumentId,
    pub(in crate::app) revision: u64,
    pub(in crate::app) parse_serial: usize,
    pub(in crate::app) theme_rev: u64,
    pub(in crate::app) font_rev: u64,
    pub(in crate::app) images_paint_rev: u64,
    pub(in crate::app) table_widths_rev: u64,
    pub(in crate::app) folded_headings_rev: u64,
    pub(in crate::app) decorations_rev: u64,
    pub(in crate::app) layout_flags_hash: u64,
    pub(in crate::app) hscroll_hash: u64,
    pub(in crate::app) last_table: Option<(usize, usize)>,
    pub(in crate::app) live_editing: bool,
    pub(in crate::app) live_caret: Option<usize>,
    pub(in crate::app) selection: plinth_core::Selection,
    pub(in crate::app) scroll_y: f32,
    pub(in crate::app) content_height: f32,
    pub(in crate::app) area: Rect,
    pub(in crate::app) window_area: Rect,
    pub(in crate::app) scale: f32,
    pub(in crate::app) status_mode: plinth_config::StatusBarMode,
    pub(in crate::app) blink_visible: bool,
    pub(in crate::app) editor_focused: bool,
    pub(in crate::app) dark: bool,
    pub(in crate::app) hover: Hover,
}

/// 上一帧编辑区/预览区的视图快照。
#[derive(Debug, Clone, PartialEq)]
pub(in crate::app) enum ScrollSnapshot {
    Text(TextScrollSnapshot),
    Markdown(MarkdownScrollSnapshot),
}

/// 不同浮层截取底图的时机不同，不能复用彼此的快照。
#[derive(PartialEq)]
pub(crate) enum BackdropLayer {
    Modal,
    Picker,
    CodeLanguages(usize),
}

/// 帧的绘制与呈现：渲染器、下一帧的安排和测量。
pub(crate) struct FrameState {
    /// 本窗口按类型缓存的 macOS 系统文件和目录图标。
    #[cfg(target_os = "macos")]
    pub(in crate::app) system_icons: super::file_icons::SystemIcons,
    /// 渲染器；尚未创建时为 `None`。
    pub(in crate::app) renderer: Option<Renderer>,
    /// 缓存当前正文字体是否原生支持偏细（350）字重，避免绘制期间 `renderer` 被移出时误判。
    pub(in crate::app) body_supports_light: std::cell::Cell<bool>,
    /// 系统窗口连续变宽或变窄时暂缓长文档的全量断行。
    pub(in crate::app) resize_wrap: Option<relayout::ResizeWrap>,
    #[cfg(test)]
    pub(in crate::app) resize_wrap_now: Option<Instant>,
    /// 动画下一帧的绘制时刻（没有显示链接时按计时器安排）。
    pub(in crate::app) next_frame: Option<Instant>,
    /// 显示器每刷新一次触发一次回调；有动画时据此绘制下一帧（macOS 14 起、Windows）。
    #[cfg(target_os = "macos")]
    pub(in crate::app) display_link: Option<crate::macos::DisplayLink>,
    /// 显示器每刷新一次触发一次回调；有动画时据此绘制下一帧（macOS 14 起、Windows）。
    #[cfg(windows)]
    pub(in crate::app) display_link: Option<crate::windows::DisplayLink>,
    /// 相邻两帧的间隔；动画开始时按窗口所在显示器的刷新率计算。
    pub(in crate::app) frame_interval: Duration,
    /// 测量钩子的状态。
    pub(in crate::app) bench: Bench,
    /// 帧日志（`PLINTH_FRAME_LOG`）。
    frame_log: crate::frame_log::FrameLog,
    /// 仅在开发者面板可见时分配，不影响独立帧日志或基准测量。
    pub(crate) monitor: Option<Box<crate::frame_log::monitor::Monitor>>,
    /// 面板不透明内层的像素，键依次为主题、字体、语言与最近一次读数更新。
    pub(crate) panel_cache: crate::ui::SurfaceCache<(u64, u64, u64, Option<Instant>)>,
    /// 已呈现的帧数，供测量钩子使用。
    presented: usize,
    /// 是否需要重新绘制。
    pub(in crate::app) dirty: bool,
    /// 下一帧请求重绘的脏区声明。
    pub(in crate::app) damage: FrameDamage,
    /// 上一次成功呈现的纯文本编辑区滚动状态快照。
    pub(in crate::app) scroll_snapshot: Option<ScrollSnapshot>,
    /// 静态底层主区的像素快照缓存：模态对话框/提示框或高频局部浮层刷新时复用，跳过主区重绘。
    pub(crate) backdrop: crate::ui::SurfaceCache<BackdropLayer>,
    /// 当前主题 `backdrop.image` 的解码缓存 `(规范路径, 可选像素)`。
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) backdrop_image: Option<(std::path::PathBuf, Option<plinth_preview::image::Pixels>)>,
}

impl FrameState {
    pub(in crate::app) fn resize_wrap_now(&self) -> Instant {
        #[cfg(test)]
        if let Some(now) = self.resize_wrap_now {
            return now;
        }
        Instant::now()
    }
}

/// 各字体的行高、基线等尺寸和字符格的宽度（逻辑像素），随字体设置和缩放比例更新。
pub(crate) struct TextMetrics {
    /// 界面字体的行高、基线等尺寸（逻辑像素）。
    pub ui: Metrics,
    /// 等宽字体的行高、基线等尺寸（逻辑像素）。
    pub mono: Metrics,
    /// 等宽字体单个字符格的宽度（逻辑像素）。
    pub cell: f32,
    /// 终端字体的行高、基线等尺寸（逻辑像素）。
    pub terminal: Metrics,
    /// 终端里一个字符格的宽度（逻辑像素）。
    pub terminal_cell: f32,
}

/// 创建窗口时使用一次的参数：位置、设置窗口的来源、是否全屏、共用的字形缓存和激活令牌。
pub(crate) struct Opening {
    /// 新建设置窗口时的来源窗口；在显示前按它的外框居中，已有设置窗口的位置不变。
    pub(crate) settings_owner: Option<std::sync::Arc<winit::window::Window>>,
    /// 新窗口的位置（外框左上角，物理像素）与来源窗口的缩放比例；新窗口相对来源窗口向右下错开。
    ///
    /// 创建窗口时按当前显示器校验后使用一次，见 `App::cascade_from`。
    pub(crate) cascade: Option<((f64, f64), f64)>,
    /// 窗口创建并显示后是否进入全屏（来源窗口处于全屏时），使用一次。
    pub(crate) fullscreen: bool,
    /// 新窗口与来源窗口共用的字体和字形缓存（创建渲染器时使用一次）。
    pub(crate) glyphs_from: Option<plinth_render::SharedGlyphs>,
    /// 待使用的激活令牌（见 [`App::set_activation`]）。
    #[cfg(all(unix, not(target_os = "macos")))]
    activation: Option<winit::window::ActivationToken>,
}

/// 本窗口与应用层的联系：事件代理、窗口编号和各窗口共用的状态。
pub(crate) struct AppLink {
    /// 后台线程和系统回调通过该代理把事件送回事件循环（附带本窗口的编号，见 [`crate::plinth`]）；
    /// 测试中没有事件循环，为 `None`。
    pub(in crate::app) proxy: Option<crate::plinth::WindowProxy>,
    /// 窗口的红绿灯（见 [`crate::macos::TrafficLights`]），窗口创建后才有，随窗口一同释放。
    #[cfg(target_os = "macos")]
    traffic_lights: Option<crate::macos::TrafficLights>,
    /// 辅助功能变化时通知本窗口刷新（含独立设置窗口）。
    #[cfg(target_os = "macos")]
    display_options: Option<crate::macos::WindowObserver>,
    /// 内容视图的原生 `NSDraggingDestination` 注册守卫。
    #[cfg(any(target_os = "macos", windows))]
    pub(crate) drag_target: Option<crate::app::workspace::drag_bridge::OsDragTarget>,
    /// 本窗口在进程内的编号；测试中单独创建的 `App` 为 `None`。
    pub(crate) key: Option<crate::plinth::WindowKey>,
    /// 各窗口共用的状态：其他窗口打开的内容、剪切的文件，以及请求应用层执行的操作。
    pub(crate) shared: std::rc::Rc<crate::plinth::Shared>,
}

/// 防止耗时后台任务（同步、导入、导出、删除）在界面线程重复触发的在途状态标记。
#[derive(Default)]
pub(crate) struct BackgroundTasks {
    #[cfg(all(feature = "experimental-modules", not(target_arch = "wasm32")))]
    pub(crate) syncing: bool,
    #[cfg(all(feature = "experimental-modules", not(target_arch = "wasm32")))]
    pub(crate) sync_guard: Option<std::sync::Arc<super::sync::SyncGuard>>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) import_cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) exporting: bool,
    pub(crate) last_export_format: Option<crate::app::export::ExportFormat>,
    pub(crate) preparing_delete: bool,
    pub(crate) deleting: bool,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) cleaning_recovery: bool,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) uploads: super::image_upload::State,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) paste_localize_rxs:
        Vec<std::sync::mpsc::Receiver<crate::app::editor::paste::PasteLocalizeResult>>,
}
