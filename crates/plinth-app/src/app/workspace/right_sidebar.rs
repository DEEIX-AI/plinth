//! 窗口级右侧边栏宿主：对称外层壳体、可扩展面板注册、宽度拖拽记忆、窄窗 Sheet 降级与滚动状态。

use std::collections::HashSet;

use plinth_editor::DocumentId;
use plinth_editor::symbols::Symbol;
use plinth_i18n::t;

use super::*;
use crate::app::ScrollTarget;
use crate::app::animation::{Clock, SIDEBAR_ANIMATION};
use crate::icons::UiIcon;
use crate::ui::ScrollViewport;

/// 右侧边栏内挂载的面板标识。
///
/// 后续接入大纲、双向链接、历史检查器或 Agent 对话时，只需在此登记并在渲染与点击分发中
/// 添加对应分支，无需扩展全局 `Focus` / `ScrollTarget` / `Hits`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RightPanelId {
    /// 当前文档的元数据与统计信息。
    #[default]
    Info,
    /// 当前文档的标题大纲。
    Outline,
    /// 当前文档与工作区的版本历史与审阅时间线。
    History,
}

impl RightPanelId {
    /// 全部已注册面板（按标签页从左到右排列）。
    pub const ALL: &'static [Self] = &[Self::Info, Self::Outline, Self::History];

    /// 持久化到 `state.json` 的稳定字符串 ID。
    pub const fn id(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Outline => "outline",
            Self::History => "history",
        }
    }

    /// 从持久化 ID 解析面板标识；未知 ID 返回 `None` 以便安全回退默认面板。
    pub fn from_id(raw: &str) -> Option<Self> {
        match raw {
            "info" => Some(Self::Info),
            "outline" => Some(Self::Outline),
            "history" => Some(Self::History),
            _ => None,
        }
    }

    /// 返回面板的本地化标题。
    pub fn label(self) -> &'static str {
        match self {
            Self::Info => t!("workspace-right-panel-info"),
            Self::Outline => t!("workspace-right-panel-outline"),
            Self::History => t!("history-title"),
        }
    }

    /// 返回面板对应的内置 SVG 图标；「历史」使用自绘时钟箭头矢量图标，返回 `None`。
    pub const fn icon(self) -> Option<UiIcon> {
        match self {
            Self::Info => Some(UiIcon::Info),
            Self::Outline => Some(UiIcon::List),
            Self::History => None,
        }
    }
}

/// 右侧边栏内的交互命中目标。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RightSidebarHit {
    /// 顶部面板标签页切换。
    Tab(RightPanelId),
    /// 复制当前文档路径。
    CopyPath,
    /// 在系统文件管理器中显示当前文档。
    RevealFile,
    /// 点击大纲中的某一行标题跳转。
    OutlineRow(usize),
    /// 点击大纲中的折叠/展开箭头（不跳转）。
    OutlineToggle(usize),
}

/// 右侧边栏的界面状态：宽度、显隐动画、窄窗浮动 Sheet、当前面板与滚动位置。
pub struct RightSidebar {
    /// 完全展开时的宽度（逻辑像素）。
    pub(in crate::app) width: f32,
    /// 是否应显示停靠右侧边栏；动画进行中取终点状态。
    pub(in crate::app) visible: bool,
    /// 窄窗模式下由右上角按钮触发的浮动圆角 Sheet（不挤压正文宽度）。
    pub(crate) peek: bool,
    /// 是否因窗口缩窄而自动收起，加宽到阈值以上时自动恢复。
    pub(in crate::app) auto_hidden: bool,
    /// 是否因进入专注模式而自动收起，退出专注模式时自动恢复。
    pub(in crate::app) focus_hidden: bool,
    /// 展开/收起过渡动画。
    pub(in crate::app) motion: Option<SidebarMotion>,
    /// 当前激活的面板。
    pub(crate) active: RightPanelId,
    /// 当前面板内容区的竖直滚动偏移（逻辑像素）。
    pub(crate) scroll: f32,
    /// 上一帧测得的当前面板内容总高度（逻辑像素）。
    pub(crate) content_h: f32,
    /// 右侧大纲面板中当前折叠状态的标题所属文档。
    pub(crate) outline_collapsed_doc: Option<DocumentId>,
    /// 右侧大纲面板中被折叠的标题下标集合（按当前标题列表）。
    pub(crate) outline_collapsed: HashSet<usize>,
    /// 信息面板缓存的当前文档非空白字符数 `(doc_id, revision, chars)`。
    pub(crate) info_chars: Option<(DocumentId, u64, usize)>,
}

impl Default for RightSidebar {
    fn default() -> Self {
        Self {
            width: DEFAULT_RIGHT_PANEL_WIDTH,
            visible: false,
            peek: false,
            auto_hidden: false,
            focus_hidden: false,
            motion: None,
            active: RightPanelId::default(),
            scroll: 0.0,
            content_h: 0.0,
            outline_collapsed_doc: None,
            outline_collapsed: HashSet::new(),
            info_chars: None,
        }
    }
}

impl App {
    /// 返回右侧边栏露出的比例：0 为隐藏，1 为完全展开，动画中介于两者之间。
    pub(in crate::app) fn right_sidebar_shown(&self) -> f32 {
        let target = if self.panels.right_sidebar.visible {
            1.0
        } else {
            0.0
        };
        let Some(motion) = self.panels.right_sidebar.motion else {
            return target;
        };
        motion.clock.between(motion.from, target)
    }

    /// 右侧边栏是否处于展开状态（动画目标状态）。
    pub(crate) fn right_sidebar_open(&self) -> bool {
        self.panels.right_sidebar.visible
    }

    /// 顶栏右上角的右侧边栏开关按钮是否显示（起始主页与独立设置窗口隐藏）。
    pub(crate) fn right_sidebar_button_shown(&self) -> bool {
        !self.is_start_home() && !self.settings.standalone
    }

    /// 窗口是否处于窄窗浮动 Sheet 区间：写作工作区窗口宽度低于 [`RIGHT_SIDEBAR_AUTO_HIDE_WIDTH`] 时，
    /// 打开右侧边栏以浮动圆角 Sheet 展示，避免与左侧栏共同挤压正文。
    pub(crate) fn right_sidebar_uses_sheet(&self) -> bool {
        self.writing_workspace()
            && !self.is_start_home()
            && self.layout.window.w > 0.0
            && self.layout.window.w < RIGHT_SIDEBAR_AUTO_HIDE_WIDTH
    }

    /// 右侧边栏在布局上是否可见（停靠展开、动画中或浮动 Sheet 打开）。
    pub(crate) fn right_sidebar_present(&self) -> bool {
        self.panels.right_sidebar.visible
            || self.panels.right_sidebar.peek
            || self.panels.right_sidebar.motion.is_some()
    }

    /// 切换右侧边栏（窄窗写作模式下切换浮动 Sheet）。
    pub(in crate::app) fn toggle_right_sidebar(&mut self) {
        if self.settings.standalone || self.is_start_home() {
            return;
        }
        if self.right_sidebar_uses_sheet() {
            if self.panels.right_sidebar.peek {
                self.close_right_sidebar_sheet();
            } else {
                self.open_right_sidebar_sheet();
            }
            return;
        }
        self.set_right_sidebar(!self.panels.right_sidebar.visible);
    }

    /// 带动画地显示或隐藏停靠右侧边栏。
    pub(in crate::app) fn set_right_sidebar(&mut self, visible: bool) {
        self.panels.right_sidebar.auto_hidden = false;
        self.panels.right_sidebar.focus_hidden = false;
        if visible {
            self.panels.right_sidebar.peek = false;
        }
        if visible == self.panels.right_sidebar.visible {
            return;
        }
        let from = self.right_sidebar_shown();
        self.panels.right_sidebar.visible = visible;
        if !visible && self.focus == Focus::RightSidebar {
            self.focus = Focus::Editor;
        }
        self.panels.right_sidebar.motion = self
            .motion_clock(plinth_config::Motion::Sidebar, SIDEBAR_ANIMATION)
            .map(|clock: Clock| SidebarMotion { from, clock });
        self.relayout();
        self.request_redraw();
    }

    /// 在窄窗阈值下打开浮动右侧边栏 Sheet。
    pub(in crate::app) fn open_right_sidebar_sheet(&mut self) {
        if self.is_start_home() || self.settings.standalone {
            return;
        }
        self.panels.right_sidebar.peek = true;
        self.relayout();
        self.request_redraw();
    }

    /// 收起浮动右侧边栏 Sheet，并将焦点归还编辑区。
    pub(in crate::app) fn close_right_sidebar_sheet(&mut self) {
        if !self.panels.right_sidebar.peek {
            return;
        }
        self.panels.right_sidebar.peek = false;
        if self.focus == Focus::RightSidebar {
            self.focus = Focus::Editor;
        }
        self.relayout();
        self.request_redraw();
    }

    /// 右侧边栏是否处于展开且当前激活「历史」面板的状态（含窄窗浮动 Sheet）。
    pub(crate) fn right_sidebar_history_active(&self) -> bool {
        (self.panels.right_sidebar.visible || self.panels.right_sidebar.peek)
            && self.panels.right_sidebar.active == RightPanelId::History
    }

    /// 切换右侧边栏当前面板并持久化选择。
    pub(in crate::app) fn select_right_panel(&mut self, panel: RightPanelId) {
        if self.panels.right_sidebar.active == panel {
            self.sync_history_inspector_visibility();
            return;
        }
        self.panels.right_sidebar.active = panel;
        self.panels.right_sidebar.scroll = 0.0;
        self.panels.right_sidebar.content_h = 0.0;
        let id = panel.id().to_owned();
        self.update_state(|state| state.right_sidebar_panel = Some(id));
        self.place_history_panel();
        self.request_redraw();
    }

    /// 窗口宽度跨越 [`RIGHT_SIDEBAR_AUTO_HIDE_WIDTH`] 时优先自动收起/恢复右侧停靠边栏。
    pub(in crate::app) fn sync_right_sidebar_for_width(&mut self, prev_w: f32, width: f32) {
        let crossed_narrow = (prev_w >= RIGHT_SIDEBAR_AUTO_HIDE_WIDTH
            || (prev_w == 0.0 && self.writing_workspace()))
            && width > 0.0
            && width < RIGHT_SIDEBAR_AUTO_HIDE_WIDTH;
        if crossed_narrow && self.panels.right_sidebar.visible {
            let from = self.right_sidebar_shown();
            self.panels.right_sidebar.visible = false;
            self.panels.right_sidebar.auto_hidden = true;
            self.panels.right_sidebar.peek = false;
            self.panels.right_sidebar.motion = if prev_w >= RIGHT_SIDEBAR_AUTO_HIDE_WIDTH {
                self.motion_clock(plinth_config::Motion::Sidebar, SIDEBAR_ANIMATION)
                    .map(|clock| SidebarMotion { from, clock })
            } else {
                None
            };
            if self.focus == Focus::RightSidebar {
                self.focus = Focus::Editor;
            }
            self.request_redraw();
        } else if width >= RIGHT_SIDEBAR_AUTO_HIDE_WIDTH
            && (self.panels.right_sidebar.peek || self.panels.right_sidebar.auto_hidden)
        {
            self.panels.right_sidebar.peek = false;
            self.panels.right_sidebar.auto_hidden = false;
            if !self.panels.right_sidebar.visible {
                let from = self.right_sidebar_shown();
                self.panels.right_sidebar.visible = true;
                self.panels.right_sidebar.motion = self
                    .motion_clock(plinth_config::Motion::Sidebar, SIDEBAR_ANIMATION)
                    .map(|clock| SidebarMotion { from, clock });
                self.request_redraw();
            }
        }
    }

    /// 从全局状态恢复右侧边栏宽度与上次选中的面板。
    pub(crate) fn restore_right_sidebar_state(&mut self) {
        self.panels.right_sidebar.width = self
            .state
            .right_panel_width
            .map_or(DEFAULT_RIGHT_PANEL_WIDTH, |w| {
                w.clamp(MIN_RIGHT_PANEL_WIDTH, MAX_RIGHT_PANEL_WIDTH)
            });
        self.panels.right_sidebar.active = self
            .state
            .right_sidebar_panel
            .as_deref()
            .and_then(RightPanelId::from_id)
            .unwrap_or_default();
    }

    /// 将当前右侧边栏宽度持久化到 `state.json`。
    pub(in crate::app) fn remember_right_panel_width(&mut self) {
        let width = self
            .panels
            .right_sidebar
            .width
            .clamp(MIN_RIGHT_PANEL_WIDTH, MAX_RIGHT_PANEL_WIDTH)
            .round();
        self.update_state(|state| state.right_panel_width = Some(width));
    }

    /// 右侧边栏内容区的滚动视口（绘制、滚动与命中共用）。
    pub(crate) fn right_sidebar_viewport(&self) -> ScrollViewport {
        self.scroll_viewport(
            ScrollTarget::RightSidebar,
            self.layout.right_sidebar_body,
            self.panels.right_sidebar.content_h,
            self.panels.right_sidebar.scroll,
        )
    }

    /// 右侧边栏内容区的最大竖直滚动位置（逻辑像素）。
    pub(crate) fn right_sidebar_max_scroll(&self) -> f32 {
        let metrics = self.right_sidebar_viewport().metrics();
        if metrics.can_scroll() {
            metrics.max_offset()
        } else {
            0.0
        }
    }

    /// 右侧边栏是否正在显示（展开动画完成或浮动 Sheet 打开）且具备可见内容区。
    pub(crate) fn right_sidebar_body_shown(&self) -> bool {
        self.layout.right_sidebar_body.w > 0.0
            && self.layout.right_sidebar_body.h > 0.0
            && (self.panels.right_sidebar.visible
                || self.panels.right_sidebar.peek
                || self.right_sidebar_shown() > 0.0)
    }

    /// 返回当前文档的缓存字符数（不含空白，按 `(doc.id, doc.revision)` 缓存）。
    pub(crate) fn right_sidebar_char_count(&mut self) -> Option<usize> {
        let doc = self.editor.active()?;
        if doc.is_large() || !doc.holds_file_text() {
            return None;
        }
        let key = (doc.id, doc.revision);
        if let Some((id, rev, chars)) = self.panels.right_sidebar.info_chars
            && (id, rev) == key
        {
            return Some(chars);
        }
        let chars = doc.text().rope().map(|rope| {
            plinth_preview::markdown::words::count_unit(
                rope.chunks(),
                plinth_preview::markdown::words::Unit::Characters,
            )
        })?;
        self.panels.right_sidebar.info_chars = Some((key.0, key.1, chars));
        Some(chars)
    }

    /// 返回当前文档在给定标题列表中正在阅读/光标所在的标题下标。
    pub(crate) fn right_sidebar_outline_current(&self, items: &[Symbol]) -> Option<usize> {
        let doc = self.editor.active()?;
        if items.is_empty() {
            return None;
        }
        if doc.preview_mode() != plinth_editor::PreviewMode::Source
            && let Some(laid) = self.preview.markdown.session.layout.as_ref()
            && let Some(rope) = doc.text().rope()
        {
            let md = &self.preview.markdown;
            let (scroll, max, area_h) = (md.scroll(), md.max_scroll(), md.area.h);
            let probe = if max > 0.0 && scroll >= max - 1.0 {
                scroll + area_h * 0.5
            } else {
                scroll + 24.0
            };
            let line_count = doc.text().line_count();
            let idx = items
                .partition_point(|item| {
                    let line = item.line.min(line_count.saturating_sub(1));
                    let byte = rope.line_to_byte(line);
                    let raw = laid
                        .source_top(byte)
                        .unwrap_or_else(|| laid.y_of_line(line as f32, line_count));
                    laid.content_y(raw).max(0.0) <= probe
                })
                .saturating_sub(1);
            return Some(idx);
        }
        let line = doc.text().pos_to_line_col(doc.selection.head).0;
        Some(
            items
                .partition_point(|item| item.line <= line)
                .saturating_sub(1),
        )
    }

    /// 切换右侧大纲面板中某个标题的折叠状态。
    pub(in crate::app) fn toggle_right_outline_heading(&mut self, index: usize) {
        let doc_id = self.editor.active().map(|d| d.id);
        let rs = &mut self.panels.right_sidebar;
        if rs.outline_collapsed_doc != doc_id {
            rs.outline_collapsed_doc = doc_id;
            rs.outline_collapsed.clear();
        }
        if !rs.outline_collapsed.remove(&index) {
            rs.outline_collapsed.insert(index);
        }
        self.request_redraw();
    }

    /// 点击右侧大纲中的标题跳转到对应位置。
    pub(in crate::app) fn jump_to_right_outline(&mut self, index: usize) {
        let headings = self.active_document_headings();
        let Some(symbol) = headings.get(index) else {
            return;
        };
        let (line, col, len) = (symbol.line, symbol.col, symbol.name.chars().count());
        if self.markdown_shown_area().is_some()
            && self
                .editor
                .active()
                .is_some_and(|d| d.preview_mode() != plinth_editor::PreviewMode::Source)
        {
            self.focus = Focus::Editor;
            self.when_loaded(move |app| app.jump_to_markdown_heading(line, col, len));
        } else {
            self.jump_to(line, col, len);
        }
        if self.panels.right_sidebar.peek {
            self.close_right_sidebar_sheet();
        }
    }

    /// 处理右侧边栏内的点击动作。
    pub(in crate::app) fn click_right_sidebar(&mut self, hit: RightSidebarHit) {
        match hit {
            RightSidebarHit::Tab(panel) => self.select_right_panel(panel),
            RightSidebarHit::CopyPath => {
                if let Some(path) = self
                    .editor
                    .active()
                    .and_then(|d| d.path.as_deref())
                    .map(|p| p.to_string_lossy().into_owned())
                {
                    self.set_clipboard(path, false);
                    self.flash_done(t!("workspace-path-copied"));
                }
            }
            RightSidebarHit::RevealFile => {
                if let Some(path) = self
                    .editor
                    .active()
                    .and_then(|d| d.path.as_deref())
                    .map(Path::to_path_buf)
                {
                    self.reveal_in_file_manager(&path);
                }
            }
            RightSidebarHit::OutlineRow(i) => self.jump_to_right_outline(i),
            RightSidebarHit::OutlineToggle(i) => self.toggle_right_outline_heading(i),
        }
    }
}
