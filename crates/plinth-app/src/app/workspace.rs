//! 工作区：打开的目录与其中的文件。
//!
//! 这一组模块覆盖工作区的全部功能：目录的现场（`session`）、文件树与拖动（`tree`、`TreeState::drag`）、
//! 工具栏收起（`tool_fold`）、两个文件的比较（`compare`）、监视磁盘变化（`watch`）、打开与保存
//! （`loading`、`files`、`background_save`）、标签切换与拖动（`tab_drag`）、快速打开（`picker`）、
//! 最近打开的目录（`recent`）、全局搜索（`global`）和拖入文件（`file_drop`）。

use std::collections::HashMap;

use super::*;

pub(super) mod background_save;
pub(crate) mod cloud;
pub(super) mod compare;
pub(super) mod copying;
pub(crate) mod doc_chrome;
pub(crate) mod drag_bridge;
pub(crate) mod drop_plan;
pub(super) mod file_drop;
pub(super) mod files;
pub(crate) mod flat_list;
pub(super) mod folders;
pub(super) mod global;
pub(super) mod history;
pub(in crate::app) mod link_rewrite;
pub(super) mod loading;
pub(crate) mod local_history;
pub(crate) mod note_io;
pub(crate) mod note_links;
pub(crate) mod note_search;
pub(crate) mod notebook;
pub(crate) mod notes;
pub(crate) mod outline;
pub(crate) mod panes;
pub(crate) mod picker;
pub(super) mod recent;
pub(crate) mod relocate;
pub(crate) mod right_sidebar;
pub(crate) mod scan;
pub(super) mod session;
pub(super) mod tab_drag;
pub(crate) mod tab_names;
pub(crate) mod templates;
pub(super) mod tool_fold;
pub(super) mod tree;
pub(crate) mod tree_drag;
pub(super) mod tree_label;
pub(super) mod watch;

pub(in crate::app) use files::OpenTabOptions;
#[cfg(test)]
pub(in crate::app) use files::SaveMode;
pub(in crate::app) use global::ResultOpen;

/// Workspace confirmation and completion events routed through [`UserEvent`].
#[derive(Debug)]
pub enum WorkspaceEvent {
    /// Confirmed cross-note internal link rewrite plan from a rename dialog.
    ApplyLinkRewrites(Box<link_rewrite::LinkRewritePlan>),
    /// Choice from the prompt asking which window should open a folder.
    OpenFolderIn {
        /// Target directory.
        path: PathBuf,
        /// Target window.
        open_in: OpenIn,
        /// Whether future confirmations remain enabled.
        ask: AskAgain,
    },
    /// Confirmed cross-file replace-all plan matching the displayed search snapshot.
    ReplaceAllConfirmed(std::sync::Arc<global::ReplacePlan>),
    /// Folder prompt prepared on a background thread for copying.
    #[cfg(not(target_arch = "wasm32"))]
    CopiedFolderPrompt(plinth_editor::FolderPrompt),
    /// Background workspace sync completed.
    #[cfg(not(target_arch = "wasm32"))]
    SyncDone(Box<crate::app::sync::SyncOutcome>),
    /// Background batch import completed.
    #[cfg(not(target_arch = "wasm32"))]
    ImportDone(Box<crate::app::import::ImportOutcome>),
    /// Confirmed destructive external-change review decision.
    #[cfg_attr(
        target_arch = "wasm32",
        allow(dead_code, reason = "desktop-only; not constructed on wasm32")
    )]
    ReviewConfirm(Box<crate::app::review::Ticket>),
    #[cfg(not(target_arch = "wasm32"))]
    ReviewTracking(Box<plinth_config::review::TrackingRequest>, bool),
    #[cfg(not(target_arch = "wasm32"))]
    ReviewCleanup(Box<plinth_config::review::CleanupPlan>),
}

impl From<WorkspaceEvent> for UserEvent {
    fn from(event: WorkspaceEvent) -> Self {
        Self::Workspace(event)
    }
}

impl App {
    pub(in crate::app) fn handle_workspace_event(&mut self, event: WorkspaceEvent) {
        match event {
            WorkspaceEvent::ApplyLinkRewrites(plan) => self.apply_link_rewrites(*plan),
            WorkspaceEvent::OpenFolderIn { path, open_in, ask } => {
                self.open_folder_in(&path, open_in, ask);
            }
            WorkspaceEvent::ReplaceAllConfirmed(plan) => self.replace_all_confirmed(&plan),
            #[cfg(not(target_arch = "wasm32"))]
            WorkspaceEvent::CopiedFolderPrompt(prompt) => self.finish_folder_prompt(prompt),
            #[cfg(not(target_arch = "wasm32"))]
            WorkspaceEvent::SyncDone(outcome) => self.finish_sync_workspace(*outcome),
            #[cfg(not(target_arch = "wasm32"))]
            WorkspaceEvent::ImportDone(outcome) => self.finish_import_done(*outcome),
            #[cfg(not(target_arch = "wasm32"))]
            WorkspaceEvent::ReviewTracking(request, enable) => {
                self.set_review_tracking(&request, enable)
            }
            #[cfg(not(target_arch = "wasm32"))]
            WorkspaceEvent::ReviewCleanup(plan) => self.clean_review_data(*plan),
            WorkspaceEvent::ReviewConfirm(ticket) => self.execute_decision(&ticket),
        }
    }
}

/// 侧栏文件区域的展示模式：层级目录树或按时间排序的平铺笔记列表。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum SidebarFileMode {
    #[default]
    Tree,
    FlatList,
}

/// 侧栏的界面状态：宽度、是否显示、当前视图，以及显示隐藏和切换视图的过渡。
pub struct Sidebar {
    pub(in crate::app) width: f32,
    /// 侧栏是否应显示；动画进行中取动画的终点。
    pub(in crate::app) visible: bool,
    /// 侧栏收起时由窗口左缘 5px 悬停触发的临时预览展开状态（不挤压编辑区宽度）。
    pub(crate) peek: bool,
    /// 侧栏是否因窗口缩窄而自动收起，加宽到阈值以上时自动恢复。
    pub(in crate::app) auto_hidden: bool,
    /// 侧栏是否因进入专注模式而自动收起，退出专注模式时自动恢复。
    pub(in crate::app) focus_hidden: bool,
    pub(in crate::app) motion: Option<SidebarMotion>,
    /// 侧栏当前显示文件树还是全局搜索。
    pub(crate) view: SidebarView,
    /// 写作侧栏文件区域当前显示文件树还是平铺笔记列表。
    pub(crate) file_mode: SidebarFileMode,
    /// 切换侧栏视图时，视图切换器中选中的一段从上一个视图滑入：记录上一个视图和动画时钟。
    pub(crate) view_slide: Option<(SidebarView, crate::app::animation::Clock)>,
    /// 单文件窗口中按需浏览的目录。与 Editor.workspace 分离，不能注册、加载项目配置或接管保存。
    pub(crate) parent_tree: Option<plinth_editor::Workspace>,
    pub(crate) navigation: notebook::Navigation,
    pub(crate) flat_notes: flat_list::FlatNotes,
    pub(in crate::app) reverse_name_order: bool,
    pub(in crate::app) sort_by_modified: bool,
    pub(in crate::app) sort_by_created: bool,
    pub(in crate::app) manual_sort: bool,
    pub(in crate::app) manual_orders: HashMap<PathBuf, Vec<String>>,
    /// 写作侧栏「置顶 / 文档」两个分组各自是否折叠。
    pub(crate) collapsed_sections: [bool; 2],
    /// Explicit compatibility mode for the original Plinth UI tests.
    #[cfg(test)]
    pub(in crate::app) legacy_chrome: bool,
}

impl Default for Sidebar {
    fn default() -> Self {
        Self {
            width: DEFAULT_PANEL_WIDTH,
            visible: false,
            peek: false,
            auto_hidden: false,
            focus_hidden: false,
            motion: None,
            view: SidebarView::Files,
            file_mode: SidebarFileMode::Tree,
            view_slide: None,
            parent_tree: None,
            navigation: notebook::Navigation::default(),
            flat_notes: flat_list::FlatNotes::default(),
            reverse_name_order: false,
            sort_by_modified: false,
            sort_by_created: false,
            manual_sort: false,
            manual_orders: HashMap::new(),
            collapsed_sections: [false; 2],
            #[cfg(test)]
            legacy_chrome: false,
        }
    }
}

/// 与磁盘的同步：目录的监视，以及文件在后台的读取、保存和改动。
pub(crate) struct DiskState {
    /// 已打开目录的文件监视器；目录内的文件被外部修改时发出通知。
    pub(in crate::app) watcher: Option<plinth_editor::Watcher>,
    /// 各个附加目录的文件监视器。
    pub(in crate::app) extra_watchers: Vec<plinth_editor::Watcher>,
    /// 工作区之外当前关注的文件。记录启动失败的路径，避免每帧重试。
    #[cfg_attr(
        target_arch = "wasm32",
        allow(dead_code, reason = "desktop-only; unused on wasm32")
    )]
    pub(in crate::app) single_watch: Option<(PathBuf, Option<plinth_editor::Watcher>)>,
    /// 打开的目录属于一组目录，但这个窗口单独打开了它，没有恢复附加的目录。
    pub(in crate::app) solo: bool,
    /// 下一次打开这个目录时单独打开，不恢复它那一组附加的目录。
    pub(in crate::app) open_alone: Option<PathBuf>,
    /// 已收到目录变化通知后，统一处理变化的时刻。
    pub(in crate::app) changes_due: Option<Instant>,
    /// 正在后台重读的、被其他程序修改的文件。
    pub(in crate::app) rereads: workspace::watch::Rereads,
    /// 正在后台保存的大文件。
    pub(in crate::app) saves: workspace::background_save::BackgroundSaves,
    /// 正在后台读取的、刚打开的文件。
    pub(in crate::app) loads: workspace::loading::Loads,
    pub(in crate::app) save_all: Option<workspace::files::SaveBatch>,
    pub(in crate::app) save_all_drafts: std::collections::VecDeque<DocumentId>,
}

/// 已关闭标签中保存的正文或文件路径。
#[derive(Debug, Clone)]
pub(in crate::app) enum ClosedTabContent {
    File(PathBuf),
    Untitled {
        text: String,
        language: &'static plinth_syntax::Language,
        preview_mode: plinth_editor::PreviewMode,
    },
}

/// 最近关闭的一条标签记录：文件或非空未命名草稿、光标位置及所在窗格。
#[derive(Debug, Clone)]
pub(in crate::app) struct ClosedTab {
    pub content: ClosedTabContent,
    pub caret: usize,
    pub pane: Option<plinth_editor::PaneId>,
}

/// 本窗口最近关闭的标签、最近切换到的文件和最近使用的命令。
pub(crate) struct History {
    /// 开始页的最近项目只在本窗口中展开。
    pub(crate) start_recent_expanded: bool,
    /// 开始页的最近项目是否已展开显示全部（默认仅预览前几条）。
    pub(crate) start_recent_show_all: bool,
    /// 最近切换到的文件，最近的在前。
    ///
    /// 快速打开（`⌘P`）未输入查询时先列出这些文件（当前文件除外），回车即可切回上一个文件。
    pub(in crate::app) files: Vec<PathBuf>,
    /// 命令面板中最近使用的命令，最近的在前；未输入查询时先列出这些命令。
    pub(in crate::app) commands: Vec<crate::keymap::Action>,
    /// 最近关闭的标签，⇧⌘T 按关闭的相反顺序重新打开。
    pub(in crate::app) closed: Vec<ClosedTab>,
    /// 测试覆盖本地版本历史目录时使用的临时根目录；运行时为 `None`。
    pub(crate) local_history_root: Option<PathBuf>,
    /// Successful checkpoints in this window, keyed by file even across tab switches.
    #[cfg_attr(
        target_arch = "wasm32",
        allow(dead_code, reason = "desktop-only; unused on wasm32")
    )]
    pub(in crate::app) recent_snapshots: HashMap<PathBuf, web_time::Instant>,
    #[cfg_attr(
        target_arch = "wasm32",
        allow(dead_code, reason = "desktop-only; unused on wasm32")
    )]
    pub(super) review: std::sync::Arc<std::sync::Mutex<watch::ReviewQueue>>,
    pub(crate) changes: crate::app::review::ReviewState,
    pub(crate) inspector: crate::app::inspector::Inspector,
}

impl History {
    pub(in crate::app) fn new(files: Vec<PathBuf>) -> Self {
        Self {
            start_recent_expanded: true,
            start_recent_show_all: false,
            files,
            commands: Vec::new(),
            closed: Vec::new(),
            local_history_root: None,
            recent_snapshots: HashMap::new(),
            review: Default::default(),
            changes: Default::default(),
            inspector: Default::default(),
        }
    }
}

/// 当前工作区 `.plinth/config.json` 中的 Markdown 局部覆盖项（除已在 `Panels::project_image_folder` 中维护的目录配置外）。
#[derive(Debug, Default, Clone)]
pub(crate) struct ProjectMarkdownOverrides {
    pub image_name: Option<String>,
    pub image_insert_action: Option<plinth_config::ImageInsertAction>,
    pub image_path_style: Option<plinth_config::ImagePathStyle>,
    pub escape_image_url: Option<bool>,
    pub localize_remote_images: Option<bool>,
    pub drop_file_action: Option<plinth_config::DropFileAction>,
}

/// 侧栏及其中的面板：文件树、搜索、大纲，以及文件树中的重命名和拖入。
pub(crate) struct Panels {
    /// 文件树的界面状态。
    pub tree: workspace::tree::TreeState,
    /// 侧栏的界面状态。
    pub sidebar: workspace::Sidebar,
    /// 文件树中正在重命名的项及其输入框；没有时为 `None`。
    pub name_input: Option<NameInput>,
    /// 从文件管理器等来源拖动文件经过窗口时的放置位置；未在拖动时为 `None`。
    pub(in crate::app) file_hover: Option<DropZone>,
    /// 从文件管理器等来源拖入窗口的路径（同时拖动多项时逐条收集）。
    pub(crate) file_hover_paths: Vec<PathBuf>,
    /// 本次拖入会话的来源（进程内同窗口回拉或外部/跨窗口）。
    pub(in crate::app) file_hover_origin: workspace::drop_plan::DropOrigin,
    /// 最近一次拖入悬停指针位置（逻辑像素）。
    pub(crate) file_hover_pos: Option<(f32, f32)>,
    /// 纯函数解析出的当前拖放计划（驱动光标反馈、悬浮选项条与松手执行）。
    pub(crate) drop_plan: Option<workspace::drop_plan::DropPlan>,
    /// 拖拽进入可弹出选择条的主区域起始时刻（悬停超过阈值后渐显悬浮选择条）。
    pub(crate) drop_dock_since: Option<web_time::Instant>,
    /// 悬浮选择条淡入完成后是否已触发最后一帧重绘。
    pub(in crate::app) drop_dock_settled: bool,
    /// Windows / Linux 回退模式下等待同帧合并的外部 `DroppedFile` 批次。
    pub(in crate::app) pending_drops: Vec<PathBuf>,
    /// Windows / Linux 回退模式下本批 `DroppedFile` 对应的落点坐标（逻辑像素）。
    pub(in crate::app) pending_drop_point: Option<(f32, f32)>,
    /// 当前工作区 `.plinth/config.json` 中缓存的 `markdown.imageFolder`。
    pub(crate) project_image_folder: Option<String>,
    /// 当前工作区 `.plinth/config.json` 中缓存的其余 `markdown.*` 覆盖项。
    pub(crate) project_markdown: ProjectMarkdownOverrides,
    /// 侧栏搜索面板的状态。
    pub global: GlobalSearch,
    /// 文件视图底部大纲的状态。
    pub outline: OutlineState,
    /// 窗口级右侧边栏的状态。
    pub right_sidebar: workspace::right_sidebar::RightSidebar,
}

impl App {
    /// 返回读写工作区 `.plinth/config.json` 所用的根目录（独立设置窗口优先取关联项目）。
    pub(crate) fn workspace_config_root(&self) -> Option<&Path> {
        if self.settings.standalone {
            self.settings.project.0.as_deref()
        } else {
            self.editor.root()
        }
    }

    /// 重新读取当前工作区 `.plinth/config.json` 中的项目级配置缓存（附件设置）。
    pub(in crate::app) fn refresh_project_markdown(&mut self) {
        let Some(root) = self.workspace_config_root() else {
            self.panels.project_image_folder = None;
            self.panels.project_markdown = Default::default();
            return;
        };
        if let Some((project, _)) = Config::load_project(root) {
            self.panels.project_image_folder = project
                .markdown_image_folder
                .filter(|s| !s.trim().is_empty());
            self.panels.project_markdown = crate::app::workspace::ProjectMarkdownOverrides {
                image_name: project.markdown_image_name,
                image_insert_action: project.markdown_image_insert_action,
                image_path_style: project.markdown_image_path_style,
                escape_image_url: project.markdown_escape_image_url,
                localize_remote_images: project.markdown_image_localize_remote,
                drop_file_action: project.markdown_drop_file_action,
            };
        } else {
            self.panels.project_image_folder = None;
            self.panels.project_markdown = Default::default();
        }
    }
}
