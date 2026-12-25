//! 侧栏的显示与隐藏、文件树的展开、滚动与定位，以及在文件树中新建文件和目录。
//!
//! 拖动项目见 `tree_drag.rs`，工具栏按钮的收起动画见 `tool_fold.rs`；滚动时固定在顶部的各级目录
//! 由 [`StickyRow`] 描述。

use plinth_editor::{EXPAND_DIRS, Workspace, natural_cmp};
use plinth_i18n::t;

use super::*;
use crate::layout::folding_row;
use crate::ui::ScrollViewport;

mod menu;

/// 文件树中正在输入名字的新建条目行：新建文件或目录。
pub struct NameInput {
    /// 新建时所在的目录。
    pub dir: PathBuf,
    /// 新建的是文件还是目录。
    pub kind: EntryKind,
    /// 绘制在文件树的第几行（从 0 起）：目标目录子树的第一行（插入的行）。
    pub index: usize,
    /// 这一行的缩进层级（从 0 起）。
    pub depth: usize,
    /// 名字输入框。
    pub field: TextField,
    /// 上一次提交失败的原因，显示在名字右边。
    pub error: Option<String>,
    /// 把文本或图片粘贴为新文件时要写入的内容；新建空文件或目录时为 `None`。
    pub contents: Option<Vec<u8>>,
    /// 原地重命名模式的目标原路径；新建模式时为 `None`。
    pub renaming: Option<PathBuf>,
    /// 取消编辑或完成原地重命名后应恢复的焦点目标（避免从编辑区触发重命名后抢走正文焦点）。
    pub return_focus: Focus,
}

/// Suggest the first unused note name in the destination directory without reserving it.
fn untitled_note_name(dir: &Path, dot_ext: &str) -> String {
    let mut name = format!("Untitled{dot_ext}");
    let mut suffix = 1;
    // A directory or dangling symbolic link also occupies the name.
    while plinth_backend::fs::symlink_metadata(dir.join(&name)).is_ok() {
        name = format!("Untitled {suffix}{dot_ext}");
        suffix += 1;
    }
    name
}

fn filename_field(name: &str) -> TextField {
    let mut field = TextField::default();
    let stem = name.rfind('.').filter(|&dot| dot > 0).unwrap_or(name.len());
    field.set_text(name);
    field.set_caret(0, false);
    field.set_caret(stem, true);
    field
}

/// Return the slot for a file among the visible children of its destination.
fn new_file_slot(
    rows: &[Entry],
    parent: Option<usize>,
    dir: &Path,
    name: &str,
    reverse: bool,
) -> usize {
    let (mut slot, end) = parent.map_or((0, rows.len()), |i| (i + 1, rows[i].end));
    // When the target is an intermediate segment of a compacted row, its only child
    // is the directory represented by the rest of that row and its subtree.
    if parent.is_some_and(|i| rows[i].path != dir) {
        return end;
    }
    while slot < end {
        let entry = &rows[slot];
        let order = natural_cmp(&entry.name, name);
        let order = if reverse { order.reverse() } else { order };
        if entry.kind == EntryKind::File && !order.is_lt() {
            break;
        }
        slot = entry.end;
    }
    slot
}

/// 滚动时固定在文件树顶部的目录层数上限（层，经验值）。
///
/// 实际层数还受 `App::tree_sticky_max` 限制：不超过文件树高度的 40%，避免固定行占去过多的显示空间。
const STICKY_MAX: usize = 7;

/// 固定在文件树顶部的一个目录。
///
/// 往下滚动时，顶部固定的各行是当前可见文件所在的各级目录；单击即可收起该目录，无需滚动回去查找。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct StickyRow {
    /// 目录在文件树条目中的序号（从 0 起）。
    pub index: usize,
    /// 嵌套层级（从 0 起）。
    ///
    /// 未被向上推时，该层就是固定区域中从上数的第几行（从 0 起）。
    pub level: usize,
    /// 绘制位置。
    ///
    /// 该目录的最后几行即将滚出可见区域时，该目录会被下面的行向上推，可能有一部分
    /// 落在文件树之外。
    pub rect: Rect,
}

/// 文件树中某个纵坐标对应的槽位内容。
pub(crate) enum TreeSlot {
    /// 文件树条目，参数为条目序号（从 0 起）。
    Entry(usize),
    /// 新建时插进来输入名字的那一行。
    Inserted,
    /// 收起动画里正在收回的子行。
    Removed(usize),
    /// 没有内容（空白）。
    Empty,
}

/// 同一套槽位映射用于绘制、命中、置顶目录和滚动条。收起的子行仍占有槽位，
/// 但只露出其中一部分。输入行也占一个槽位，不对应文件。
pub(crate) struct TreeRows {
    pub(crate) view: ScrollViewport,
    pub(crate) height: f32,
    count: usize,
    inserted: Option<usize>,
    block: Option<(usize, usize)>,
    removed: usize,
    hidden: f32,
}

impl TreeRows {
    pub(crate) fn visible(&self) -> std::ops::Range<usize> {
        let range = self.view.visible_rows(self.height, self.count);
        // 折叠和拖动过程中，下方的行可能进入可见区域。
        let extra = 1 + (self.hidden / self.height).ceil() as usize;
        range.start..(range.end + extra).min(self.count)
    }

    pub(crate) fn row(&self, v: usize) -> (Rect, Rect) {
        folding_row(self.view, v, self.height, self.block, self.hidden)
    }

    fn entry_row(&self, index: usize) -> (Rect, Rect) {
        let mut v = index;
        if self.block.is_some_and(|(start, _)| index >= start) {
            v += self.removed;
        }
        if self.inserted.is_some_and(|at| v >= at) {
            v += 1;
        }
        self.row(v)
    }

    pub(crate) fn slot(&self, v: usize) -> TreeSlot {
        if v >= self.count {
            return TreeSlot::Empty;
        }
        let v = match self.inserted {
            Some(at) if v == at => return TreeSlot::Inserted,
            Some(at) if v > at => v - 1,
            _ => v,
        };
        if let Some((start, end)) = self.block
            && self.removed > 0
            && v >= start
        {
            if v < end {
                return TreeSlot::Removed(v - start);
            }
            return TreeSlot::Entry(v - self.removed);
        }
        TreeSlot::Entry(v)
    }

    fn at(&self, y: f32) -> TreeSlot {
        let mut local = self.view.content_y(y);
        if local < 0.0 {
            return TreeSlot::Empty;
        }
        if let Some((_, end)) = self.block
            && local >= end as f32 * self.height - self.hidden
        {
            local += self.hidden;
        }
        self.slot((local / self.height).floor() as usize)
    }
}

/// 侧栏的显示动画：从露出比例 `from` 开始，朝 `Sidebar::visible` 对应的一端过渡。
#[derive(Debug, Clone, Copy)]
pub(in crate::app) struct SidebarMotion {
    /// 起始的露出比例：0 为隐藏，1 为完全展开。
    pub(in crate::app) from: f32,
    /// 动画的时钟。
    pub(in crate::app) clock: Clock,
}

/// 目录展开或收起的动画：子行从父行下方逐渐露出（或逐渐收回），下方的行随之移动，
/// 父行的箭头同时转向。
#[derive(Debug, Clone)]
pub struct TreeMotion {
    /// 展开或收起的目录是文件树的第几个条目（从 0 起）。
    ///
    /// 该目录之前的行不受影响，序号不变。
    pub parent: usize,
    /// 子行（连同展开着的子目录里的行）的行数。
    pub count: usize,
    /// 是否为展开；`false` 表示收起。
    pub expanding: bool,
    /// 收起时移除的子行，动画期间仍然绘制。
    ///
    /// 展开时为空，子行已经在文件树里。
    pub removed: Vec<Entry>,
    /// 动画的时钟。
    pub(in crate::app) clock: Clock,
}

impl TreeMotion {
    /// 返回子行已露出的比例：0 表示完全收起，1 表示完全展开。
    pub fn reveal(&self) -> f32 {
        let eased = self.clock.progress();
        if self.expanding { eased } else { 1.0 - eased }
    }

    /// 返回子行在绘制时占用的槽位范围 `[起, 止)`，按展开后的样子计数；收起时包括正在收回的行。
    pub fn block(&self) -> (usize, usize) {
        (self.parent + 1, self.parent + 1 + self.count)
    }

    /// 返回尚未显示的子行所占的高度（逻辑像素）：其下方的行向上收起相应高度。
    pub fn hidden(&self, row_height: f32) -> f32 {
        (1.0 - self.reveal()) * self.count as f32 * row_height
    }

    fn reversing_clock(&self, parent: usize, count: usize, expanding: bool) -> Option<Clock> {
        (self.parent == parent
            && self.count == count
            && self.expanding != expanding
            && !self.clock.done())
        .then(|| self.clock.reversed())
    }
}

impl App {
    /// 返回侧栏露出的比例：0 为隐藏，1 为完全展开，动画中介于两者之间。
    pub(in crate::app) fn sidebar_shown(&self) -> f32 {
        let target = if self.panels.sidebar.visible {
            1.0
        } else {
            0.0
        };
        let Some(motion) = self.panels.sidebar.motion else {
            return target;
        };
        motion.clock.between(motion.from, target)
    }

    /// 用状态文件里记下的侧栏宽度（启动、新开窗口时）。
    pub(crate) fn restore_panel_width(&mut self) {
        self.panels.sidebar.width = self.state.panel_width.map_or_else(
            || self.default_sidebar_width(),
            |width| width.max(crate::theme::MIN_PANEL_WIDTH),
        );
    }

    pub(in crate::app) fn default_sidebar_width(&self) -> f32 {
        if self.writing_workspace() {
            crate::theme::DEFAULT_WRITING_PANEL_WIDTH
        } else {
            crate::theme::DEFAULT_PANEL_WIDTH
        }
    }

    /// 把侧栏宽度记进状态文件：以后打开的窗口、下次启动都用这个宽度。
    pub(in crate::app) fn remember_panel_width(&mut self) {
        let width = self.panels.sidebar.width.round();
        self.update_state(|state| state.panel_width = Some(width));
    }

    /// 记录侧栏的默认视图偏好（大纲或目录），供后续新窗口与再次打开文件时沿用。
    pub(in crate::app) fn remember_sidebar_outline(&mut self, outline: bool) {
        if self.state.sidebar_outline != outline {
            self.update_state(|state| state.sidebar_outline = outline);
        }
    }

    /// 当前活动文档是否为 Markdown（含后台加载中按扩展名识别的情况）。
    pub(in crate::app) fn active_is_markdown(&self) -> bool {
        self.editor.active().is_some_and(|doc| {
            doc.preview_kind() == Some(plinth_editor::PreviewKind::Markdown)
                || doc
                    .path
                    .as_deref()
                    .is_some_and(plinth_preview::markdown::is_markdown)
        })
    }

    /// 是否处于未打开目录也未打开文档的起始主页。
    pub(crate) fn is_start_home(&self) -> bool {
        self.writing_workspace()
            && self.editor.workspace.is_none()
            && self.editor.documents.is_empty()
    }

    /// 顶栏左侧的侧栏开关按钮是否显示（起始主页隐藏）。
    pub(crate) fn sidebar_button_shown(&self) -> bool {
        !self.is_start_home()
    }

    /// 单文件窗口沿用普通写作界面，初始收起侧栏。
    pub(crate) fn init_standalone_doc(&mut self) {
        self.window.standalone_doc = true;
        self.restore_panel_width();
        self.clear_parent_tree();
        self.panels.sidebar.visible = false;
        self.panels.sidebar.view = SidebarView::Files;
        self.panels.right_sidebar.visible = false;
        self.panels.right_sidebar.peek = false;
    }

    /// 独立文档窗口被用作普通窗口时，恢复工作区的布局偏好。
    pub(in crate::app) fn leave_standalone_doc(&mut self) {
        if !self.window.standalone_doc {
            return;
        }
        self.window.standalone_doc = false;
        self.clear_parent_tree();
        self.restore_panel_width();
    }

    pub(in crate::app) fn clear_parent_tree(&mut self) {
        if self.panels.sidebar.parent_tree.take().is_some() {
            self.panels.tree = TreeState::default();
        }
    }

    /// 侧栏是否处于显示状态（动画的目标状态）。
    pub(crate) fn sidebar_open(&self) -> bool {
        self.panels.sidebar.visible
    }

    /// 带动画地显示或隐藏侧栏。
    ///
    /// 动画中途反向时从当前位置继续。
    pub(in crate::app) fn set_sidebar(&mut self, visible: bool) {
        self.panels.sidebar.auto_hidden = false;
        self.panels.sidebar.focus_hidden = false;
        if visible {
            self.panels.sidebar.peek = false;
        }
        if visible == self.panels.sidebar.visible {
            return;
        }

        let from = self.sidebar_shown();
        self.panels.sidebar.visible = visible;
        if visible {
            self.show_parent_tree();
        }
        self.panels.sidebar.motion = self
            .motion_clock(plinth_config::Motion::Sidebar, SIDEBAR_ANIMATION)
            .map(|clock| SidebarMotion { from, clock });
        self.relayout();
        self.request_redraw();
    }

    /// 当前窗口是否处于窄窗浮动侧栏（Sheet）区间：写作工作区窗口宽度低于 [`SIDEBAR_AUTO_HIDE_WIDTH`] 时，
    /// 点击侧栏按钮以浮动圆角 Sheet 展示侧栏，避免并排挤压正文区域。
    pub(crate) fn sidebar_uses_sheet(&self) -> bool {
        self.writing_workspace()
            && !self.is_start_home()
            && self.layout.window.w > 0.0
            && self.layout.window.w < SIDEBAR_AUTO_HIDE_WIDTH
    }

    /// 在窄窗阈值下打开浮动侧栏 Sheet。
    pub(in crate::app) fn open_sidebar_sheet(&mut self) {
        if self.is_start_home() {
            return;
        }
        self.panels.sidebar.peek = true;
        self.show_parent_tree();
        self.relayout();
        self.request_redraw();
    }

    /// 收起浮动侧栏 Sheet，并将侧栏内焦点归还编辑区。
    pub(in crate::app) fn close_sidebar_sheet(&mut self) {
        if !self.panels.sidebar.peek {
            return;
        }
        self.finish_name_input();
        self.panels.sidebar.peek = false;
        if matches!(
            self.focus,
            Focus::Tree | Focus::Outline | Focus::GlobalQuery
        ) {
            self.focus = Focus::Editor;
        }
        self.relayout();
        self.request_redraw();
    }

    /// 确保侧栏可见：窄窗写作工作区下打开浮动 Sheet，常规宽度下展开停靠侧栏。
    pub(in crate::app) fn ensure_sidebar_open(&mut self) {
        if self.sidebar_uses_sheet() {
            if !self.panels.sidebar.visible {
                self.open_sidebar_sheet();
            }
        } else if !self.panels.sidebar.visible {
            self.set_sidebar(true);
        }
    }

    /// 窗口宽度跨越 [`SIDEBAR_AUTO_HIDE_WIDTH`] 时自动收起或恢复侧栏（窄窗开启的浮动 Sheet
    /// 随窗口拉宽平滑转为停靠侧栏）。
    pub(in crate::app) fn sync_sidebar_for_width(&mut self, prev_w: f32, width: f32) {
        let crossed_narrow = (prev_w >= SIDEBAR_AUTO_HIDE_WIDTH
            || (prev_w == 0.0 && self.writing_workspace()))
            && width > 0.0
            && width < SIDEBAR_AUTO_HIDE_WIDTH;
        if crossed_narrow && self.panels.sidebar.visible {
            let from = self.sidebar_shown();
            self.panels.sidebar.visible = false;
            self.panels.sidebar.auto_hidden = true;
            self.panels.sidebar.peek = false;
            self.panels.sidebar.motion = if prev_w >= SIDEBAR_AUTO_HIDE_WIDTH {
                self.motion_clock(plinth_config::Motion::Sidebar, SIDEBAR_ANIMATION)
                    .map(|clock| SidebarMotion { from, clock })
            } else {
                None
            };
            if matches!(
                self.focus,
                Focus::Tree | Focus::Outline | Focus::GlobalQuery
            ) {
                self.focus = Focus::Editor;
            }
            self.request_redraw();
        } else if width >= SIDEBAR_AUTO_HIDE_WIDTH
            && (self.panels.sidebar.peek || self.panels.sidebar.auto_hidden)
        {
            self.panels.sidebar.peek = false;
            self.panels.sidebar.auto_hidden = false;
            if !self.panels.sidebar.visible {
                let from = self.sidebar_shown();
                self.panels.sidebar.visible = true;
                self.show_parent_tree();
                self.panels.sidebar.motion = self
                    .motion_clock(plinth_config::Motion::Sidebar, SIDEBAR_ANIMATION)
                    .map(|clock| SidebarMotion { from, clock });
                self.request_redraw();
            }
        }
    }

    /// 窗口建好时按现场恢复侧栏的开关：启动时恢复的目录在窗口创建之前打开。
    ///
    /// 侧栏直接到位，没有收起动画。
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn restore_sidebar_for_window(&mut self) {
        if self.window.standalone_doc {
            self.panels.sidebar.visible = false;
            self.panels.sidebar.view = SidebarView::Files;
            self.panels.sidebar.motion = None;
            self.panels.right_sidebar.visible = false;
            self.panels.right_sidebar.peek = false;
            self.panels.right_sidebar.motion = None;
            return;
        }
        let session = self
            .editor
            .root()
            .and_then(|root| self.state.session_for(root));
        if self.is_start_home() {
            self.panels.sidebar.visible = false;
            self.panels.sidebar.motion = None;
        }
        if session.is_some_and(|session| session.sidebar_hidden) {
            self.panels.sidebar.visible = false;
            self.panels.sidebar.motion = None;
        }
        if !self.is_start_home() && session.is_some_and(|session| session.right_sidebar_open) {
            self.panels.right_sidebar.visible = true;
            self.panels.right_sidebar.motion = None;
        } else {
            self.panels.right_sidebar.visible = false;
            self.panels.right_sidebar.motion = None;
        }
        if self.editor.workspace.is_none()
            && !self.is_start_home()
            && let Some(open) = self.state.draft_sidebar_open
        {
            self.panels.sidebar.visible = open;
            self.panels.sidebar.motion = None;
            if open && self.state.sidebar_outline && self.markdown_outline_eligible() {
                self.restore_sidebar_view();
            }
            return;
        }
        if !self.is_start_home() && self.state.sidebar_outline {
            self.restore_sidebar_view();
        }
    }

    /// 焦点是否在侧栏里（文件树、搜索面板或提交视图）。
    pub(in crate::app) fn focus_in_sidebar(&self) -> bool {
        matches!(
            self.focus,
            Focus::Tree
                | Focus::GlobalQuery
                | Focus::GlobalReplace
                | Focus::GlobalInclude
                | Focus::GlobalExclude
                | Focus::Results
        )
    }

    /// 项目侧栏顶栏的视图按钮。笔记侧栏在目录栏提供自己的入口。
    pub(crate) fn sidebar_views(&self) -> Vec<crate::layout::SidebarView> {
        if self.writing_workspace() {
            return Vec::new();
        }
        crate::layout::BASE_VIEWS.to_vec()
    }

    /// 顶栏里各视图切换图标的位置。
    pub(crate) fn sidebar_tabs(&self) -> Vec<(Rect, crate::layout::SidebarView)> {
        let views: Vec<_> = self
            .sidebar_views()
            .into_iter()
            .map(|v| (v, self.view_tab_share(v)))
            .collect();
        crate::layout::view_tabs(self.layout.sidebar_button, self.layout.sidebar, &views)
    }

    /// 视图 `view` 那一段的显示比例。
    pub(crate) fn view_tab_share(&self, _view: crate::layout::SidebarView) -> f32 {
        1.0
    }

    /// 侧栏视图切换中 `view` 一段图标的不透明度，0 到 1。
    pub(crate) fn view_tab_opacity(&self, _view: crate::layout::SidebarView) -> f32 {
        1.0
    }

    /// 鼠标没在拖东西、侧栏也没在开合：可以在悬停的行上展开写不下的名字。
    pub(crate) fn idle_pointer(&self) -> bool {
        self.panels.sidebar.motion.is_none() && matches!(self.pointer.drag, crate::app::Drag::None)
    }

    /// 展开或收起文件树里第 `index` 行的目录，带动画。
    ///
    /// `expand` 为 `None` 时切换。
    pub(in crate::app) fn set_dir_expanded(&mut self, index: usize, expand: Option<bool>) {
        let Some(ws) = self.sidebar_tree() else {
            return;
        };
        let Some(entry) = ws.rows().get(index) else {
            return;
        };
        let expanding = expand.unwrap_or(!entry.expanded);

        if entry.kind != EntryKind::Dir || entry.expanded == expanding {
            return;
        }
        self.change_dir(index, expanding, |ws| ws.toggle(index));
    }

    /// 递归展开或收起文件树里第 `index` 行的目录（`⌥` 单击），带动画：收起的目录展开到底，展开
    /// 的目录连同各级子目录一起收起。目录太多只展开了一部分时提示。
    pub(in crate::app) fn toggle_dir_recursively(&mut self, index: usize) {
        let Some(entry) = self.sidebar_tree().and_then(|w| w.rows().get(index)) else {
            return;
        };
        if entry.kind != EntryKind::Dir {
            return;
        }
        let expanding = !entry.expanded;
        let mut limited = false;
        self.change_dir(index, expanding, |ws| {
            if expanding {
                limited = ws.expand_recursively(index);
            } else {
                ws.collapse_recursively(index);
            }
        });
        if limited {
            self.flash(t!("workspace-tree-expand-limit", count = EXPAND_DIRS));
        }
    }

    /// 用 `change` 展开（`expanding` 为真）或收起第 `index` 行的目录，播放子行露出或收起的动画。
    fn change_dir(&mut self, index: usize, expanding: bool, change: impl FnOnce(&mut Workspace)) {
        let Some(ws) = self.sidebar_tree_mut() else {
            return;
        };
        let Some(entry) = ws.rows().get(index) else {
            return;
        };

        // 收起前先保存子行：`index + 1..entry.end` 是它展开后的全部子孙。
        let removed: Vec<Entry> = if expanding {
            Vec::new()
        } else {
            ws.rows()[index + 1..entry.end].to_vec()
        };
        let before = ws.rows().len();
        change(ws);
        let count = ws.rows().len().abs_diff(before);

        let clock = self
            .motion_clock(plinth_config::Motion::Fold, TREE_ANIMATION)
            .map(|clock| {
                // 连续点击同一个目录时，从已经露出的高度反向播放。
                self.panels
                    .tree
                    .motion
                    .as_ref()
                    .and_then(|motion| motion.reversing_clock(index, count, expanding))
                    .unwrap_or(clock)
            });
        self.panels.tree.motion = clock.map(|clock| TreeMotion {
            parent: index,
            count,
            expanding,
            removed,
            clock,
        });
        self.request_redraw();
    }

    /// 让文件树、提交视图的改动列表和历史提交的文件列表按设置合并或逐级显示连续的单子目录。
    pub(in crate::app) fn apply_compact_folders(&mut self) {
        let compact = self.config.compact_folders != Some(false);
        if let Some(ws) = self.sidebar_tree_mut() {
            ws.set_compact(compact);
        }
        self.request_redraw();
    }

    /// 返回第 `index` 行里横坐标 `x` 处合并显示的目录；不在其中时返回 `None`。
    pub(in crate::app) fn tree_segment_at(&self, index: usize, x: f32) -> Option<PathBuf> {
        self.hits
            .tree_segments
            .iter()
            .find(|(row, left, right, _)| *row == index && (*left..*right).contains(&x))
            .map(|(.., path)| path.clone())
    }

    /// 按鼠标现在的位置更新悬停的合并目录；同一行内换到另一级时悬停目标不变，要在这里请求重画。
    pub(in crate::app) fn track_tree_segment(&mut self) {
        if self.hits.tree_segments.is_empty() && self.panels.tree.hover_segment.is_none() {
            return;
        }
        let segment = match self.pointer.hover {
            Hover::Sidebar(SidebarHover::TreeRow(row)) => {
                self.tree_segment_at(row, self.pointer.mouse.0)
            }
            _ => None,
        };
        if segment != self.panels.tree.hover_segment {
            self.panels.tree.hover_segment = segment;
            self.request_redraw();
        }
    }

    /// 切换侧栏的显示（`⌘B`、`⌘1` 和顶栏按钮）。
    ///
    /// 显示时焦点交给文件树或搜索输入框，隐藏时还给编辑区；焦点在终端里时保持不变。
    pub(in crate::app) fn toggle_sidebar(&mut self) {
        if self.is_start_home() {
            return;
        }
        if self.panels.sidebar.peek {
            self.close_sidebar_sheet();
            if self.focus != Focus::Terminal {
                self.focus = Focus::Editor;
            }
            return;
        }
        if !self.panels.sidebar.visible && self.sidebar_uses_sheet() {
            self.open_sidebar_sheet();
            self.focus = match self.panels.sidebar.view {
                SidebarView::Files if self.sidebar_tree().is_some() => Focus::Tree,
                SidebarView::Files => Focus::Editor,
                SidebarView::Search => Focus::GlobalQuery,
            };
            return;
        }
        self.set_sidebar(!self.panels.sidebar.visible);
        if self.editor.workspace.is_none() && !self.window.standalone_doc {
            let visible = self.panels.sidebar.visible;
            self.update_state(|state| state.draft_sidebar_open = Some(visible));
        }
        self.focus = match (self.panels.sidebar.visible, self.panels.sidebar.view) {
            (true, SidebarView::Files) if self.sidebar_tree().is_some() => Focus::Tree,
            (true, SidebarView::Files) => Focus::Editor,
            (true, SidebarView::Search) => Focus::GlobalQuery,
            (false, _) if self.focus == Focus::Terminal => Focus::Terminal,
            (false, _) => Focus::Editor,
        };
    }

    /// 返回可能需要展开显示全名的文件树行序号：鼠标悬停在文件树的行或分隔条上时，
    /// 鼠标纵坐标所在的行。
    ///
    /// 动画中和拖动时不展开，返回 `None`。
    pub(crate) fn overflow_candidate(&self) -> Option<usize> {
        let idle = self.panels.sidebar.motion.is_none() && matches!(self.pointer.drag, Drag::None);
        // 拖动文件时没有悬停目标，放不下的名称同样要显示，才看得到、放得进那几级目录。
        let pointing = matches!(
            self.pointer.hover,
            Hover::Sidebar(SidebarHover::TreeRow(_)) | Hover::Editor(EditorHover::Splitter)
        ) || self.tree_dragging().is_some_and(|drag| drag.active);
        let (_, y) = self.pointer.mouse;
        let tree = self.layout.tree;

        if !(idle && pointing && (tree.y..tree.bottom()).contains(&y)) {
            return None;
        }

        // 展开、收起的动画中其他行在移动；正在展开、收起的这一行不动，继续显示完整名称。
        let row = self.tree_row_at(y)?;
        if self.notebook_sidebar() && self.sidebar_tree()?.rows()[row].kind == EntryKind::Dir {
            return None;
        }
        match &self.panels.tree.motion {
            Some(motion) if motion.parent != row => None,
            _ => Some(row),
        }
    }

    /// 文件树中 `y` 位置对应第几个条目；被固定在顶部的目录覆盖的区域算作该目录。
    pub(in crate::app) fn tree_row_at(&self, y: f32) -> Option<usize> {
        if let Some(sticky) = self.tree_sticky_at(y) {
            return Some(sticky.index);
        }
        match self.tree_slot_at(y) {
            TreeSlot::Entry(index) => Some(index),
            _ => None,
        }
    }

    /// 固定在顶部、位于 `y` 处的目录。
    ///
    /// 被推上去的层与其上一层重叠时，绘制在上方的是上一层。
    pub(in crate::app) fn tree_sticky_at(&self, y: f32) -> Option<StickyRow> {
        if y < self.layout.tree.y {
            return None;
        }
        self.tree_sticky()
            .into_iter()
            .find(|s| (s.rect.y..s.rect.bottom()).contains(&y))
    }

    /// 纵坐标 `y` 是否在文件树最后一行下方的空白区域内。
    pub(in crate::app) fn tree_blank_at(&self, y: f32) -> bool {
        self.tree_sticky_at(y).is_none() && matches!(self.tree_slot_at(y), TreeSlot::Empty)
    }

    pub(crate) fn tree_rows(&self) -> TreeRows {
        let rows = self.sidebar_tree().map_or(0, |w| w.rows().len());
        let motion = self.panels.tree.motion.as_ref().filter(|m| m.parent < rows);
        let height = self.tree_row_height();
        let hidden = motion.map_or(0.0, |m| m.hidden(height));
        let removed = motion.map_or(0, |m| m.removed.len());
        let inserted = self.inserted_row();
        let count = rows + removed + usize::from(inserted.is_some());
        let content = self.tree_content_height(count) - hidden;
        let view = self.scroll_viewport(
            ScrollTarget::Tree,
            self.layout.tree,
            content,
            self.panels.tree.scroll,
        );
        TreeRows {
            view,
            height,
            count,
            inserted,
            block: motion.map(TreeMotion::block),
            removed,
            hidden,
        }
    }

    fn tree_slot_at(&self, y: f32) -> TreeSlot {
        self.tree_rows().at(y)
    }

    /// 返回第 `index` 个条目所在行的上沿在窗口中的纵坐标（逻辑像素），排布规则与绘制相同。
    pub(crate) fn tree_row_top(&self, index: usize) -> f32 {
        self.tree_row_geometry(index).0.y
    }

    /// 返回普通树行的位置和裁剪区域，包含目录动画和新建输入行造成的偏移。
    pub(crate) fn tree_row_geometry(&self, index: usize) -> (Rect, Rect) {
        self.tree_rows().entry_row(index)
    }

    /// 返回文件树顶部最多固定的层数：不超过树高的 40%，也不超过 [`STICKY_MAX`]。
    fn tree_sticky_max(&self) -> usize {
        ((self.layout.tree.h * 0.4 / self.tree_row_height()).floor() as usize).min(STICKY_MAX)
    }

    /// 返回固定在文件树顶部的目录，外层在前。
    ///
    /// 逐层向下查找：已经固定了 n 层时，取紧挨着这些层下方露出的那一行；该行在第 n 层的上级
    /// 目录就是下一个固定的目录；如果该行本身是已展开的目录，且上沿已滚到固定区域之下，则
    /// 固定该行自己。目录最后一行的下沿滚到固定位置之下时，该目录被向上推；被推上去的这一层
    /// 之下不再固定其他目录。
    pub(crate) fn tree_sticky(&self) -> Vec<StickyRow> {
        let Some(ws) = self.sidebar_tree() else {
            return Vec::new();
        };
        let rows = ws.rows();
        let tree = self.layout.tree;
        let mut stack: Vec<StickyRow> = Vec::new();
        let row_height = self.tree_row_height();

        let layout = self.tree_rows();
        while stack.len() < self.tree_sticky_max() {
            let level = stack.len();
            let top = tree.y + level as f32 * row_height;
            // 露出的是输入名字的那一行时，取它所在的目录；是正在收回的子行时，取被收起的目录。
            let first = match layout.at(top) {
                TreeSlot::Entry(index) => index,
                TreeSlot::Inserted => {
                    let Some(parent) = self
                        .panels
                        .name_input
                        .as_ref()
                        .and_then(|input| ws.row_of(&input.dir))
                    else {
                        break;
                    };
                    parent
                }
                TreeSlot::Removed(_) => match &self.panels.tree.motion {
                    Some(m) => m.parent,
                    None => break,
                },
                TreeSlot::Empty => break,
            };

            let entry = &rows[first];
            // 顺着上级往上走到第 `level` 层，不往回扫一整段兄弟行。
            let index = if entry.depth > level {
                let mut i = first;
                while rows[i].depth > level
                    && let Some(parent) = rows[i].parent
                {
                    i = parent;
                }
                if rows[i].depth != level {
                    break;
                }
                i
            } else if entry.depth == level
                && entry.kind == EntryKind::Dir
                && entry.expanded
                && layout.entry_row(first).0.y < top - 0.5
            {
                first
            } else {
                break;
            };

            let count = rows[index].end - index - 1;
            if count == 0 {
                break;
            }
            let bottom = layout.entry_row(index + count).0.bottom();
            let y = top.min(bottom - row_height);
            stack.push(StickyRow {
                index,
                level,
                rect: Rect::new(tree.x, y, tree.w, row_height),
            });
            if y < top {
                break;
            }
        }

        stack
    }

    /// 点击固定在顶部的目录时先调用：滚动文件树，使该目录的实际行（条目 `index`）停在该目录被
    /// 固定的位置（第 `level` 层，从 0 起），画面看起来没有移动；之后再展开或收起。
    pub(super) fn settle_sticky(&mut self, index: usize, level: usize) {
        let target = self.layout.tree.y + level as f32 * self.tree_row_height();
        self.panels.tree.scroll =
            (self.panels.tree.scroll + self.tree_row_top(index) - target).max(0.0);
    }

    /// 返回新建时插入文件树的那一行所在的槽位序号。
    pub(in crate::app) fn inserted_row(&self) -> Option<usize> {
        self.panels
            .name_input
            .as_ref()
            .filter(|e| e.renaming.is_none())
            .map(|e| e.index)
    }

    /// 返回第 `index` 个条目绘制在第几个槽位：位于新建时插入的那一行之后的条目向下挪一格。
    pub(crate) fn tree_slot_of(&self, index: usize) -> usize {
        match self.inserted_row() {
            Some(at) if index >= at => index + 1,
            _ => index,
        }
    }

    /// 滚动文件树，使第 `index` 个条目可见；已经可见时不动，`center` 为 `true` 时把该条目放到中间。
    ///
    /// 条目滚到上方时，该条目的各级上级目录会固定在顶部，因此要停在这些固定行之下，不能被盖住。
    pub(in crate::app) fn scroll_tree_to(&mut self, index: usize, center: bool) {
        let depth = self
            .sidebar_tree()
            .and_then(|ws| ws.rows().get(index))
            .map_or(0, |e| e.depth);
        self.scroll_tree_to_slot(self.tree_slot_of(index), depth, center);
    }

    /// 滚动文件树，使第 `slot` 个槽位可见，该槽位位于第 `depth` 层。
    ///
    /// 新建时插入的那一行还没有条目序号，用槽位定位。
    fn scroll_tree_to_slot(&mut self, slot: usize, depth: usize, center: bool) {
        let tree_h = (self.layout.tree.h
            - if self.notebook_sidebar() {
                super::notebook::FOOTER
            } else {
                0.0
            })
        .max(0.0);
        let row_height = self.tree_row_height();
        let y = slot as f32 * row_height;
        let above = depth.min(self.tree_sticky_max()) as f32 * row_height;
        let visible = y >= self.panels.tree.scroll + above
            && y + row_height <= self.panels.tree.scroll + tree_h;

        let before = self.panels.tree.scroll;
        self.panels.tree.scroll = match (visible, center) {
            (true, _) => self.panels.tree.scroll,
            (false, true) => (y - tree_h / 2.0).max(0.0),
            (false, false) => {
                scroll_to_show(self.panels.tree.scroll, y - above, y + row_height, tree_h).max(0.0)
            }
        };
        if !self.sidebar_flat_list() {
            self.glide_pane(ScrollTarget::Tree, before);
        }
    }

    // 临时目录不注册工作区监听。重新展开时刷新已浏览过的目录，保留展开状态。
    fn show_parent_tree(&mut self) {
        if self.window.standalone_doc {
            self.refresh_parent_tree();
            self.reveal_active();
        }
    }

    pub(in crate::app) fn refresh_parent_tree(&mut self) {
        if let Some(tree) = &self.panels.sidebar.parent_tree
            && (self.sidebar_open() || self.panels.sidebar.peek)
            && self.panels.sidebar.view == SidebarView::Files
            && self
                .editor
                .active()
                .and_then(|d| d.path.as_deref())
                .is_some_and(|path| path.starts_with(&tree.root))
        {
            self.scan_tree(tree.scan(None));
        }
    }

    /// 文件浏览可以借用临时目录树。文件管理、项目设置和索引仍只使用 editor.workspace。
    pub(crate) fn sidebar_tree(&self) -> Option<&Workspace> {
        self.editor
            .workspace
            .as_ref()
            .or(self.panels.sidebar.parent_tree.as_ref())
    }

    pub(in crate::app) fn sidebar_tree_mut(&mut self) -> Option<&mut Workspace> {
        self.editor
            .workspace
            .as_mut()
            .or(self.panels.sidebar.parent_tree.as_mut())
    }

    pub(crate) fn sidebar_root(&self) -> Option<&Path> {
        self.sidebar_tree().map(|ws| ws.root.as_path())
    }

    pub(in crate::app) fn sidebar_folder_of(&self, path: &Path) -> Option<PathBuf> {
        if let Some(root) = self.workspace_folder_of(path) {
            return Some(root);
        }
        let tree = self.panels.sidebar.parent_tree.as_ref()?;
        tree.folder_of(path).map(Path::to_path_buf).or_else(|| {
            let canon = plinth_config::files::canonicalize(path).ok()?;
            tree.folder_of(&canon).map(Path::to_path_buf)
        })
    }

    pub(crate) fn writing_tree(&self) -> bool {
        self.notebook_sidebar()
    }

    /// 在文件树里展开并选中当前文件。
    ///
    /// 差异标签自身没有路径，取其对应的磁盘文件（[`DiffView::disk_path`]）；没有对应的磁盘
    /// 文件时保持原有的选中。
    ///
    /// [`DiffView::disk_path`]: plinth_editor::diff_view::DiffView::disk_path
    pub(in crate::app) fn reveal_active(&mut self) {
        let path = self.editor.active().and_then(|d| {
            let disk = || d.diff.as_deref().and_then(|v| v.disk_path());
            d.path.as_deref().or_else(disk).map(Path::to_path_buf)
        });
        if let Some(path) = path {
            if self.window.standalone_doc && self.editor.workspace.is_none() {
                if self.panels.sidebar.view != SidebarView::Files
                    || (!self.sidebar_open() && !self.panels.sidebar.peek)
                {
                    return;
                }
                let tree = &mut self.panels.sidebar.parent_tree;
                if tree.as_ref().is_none_or(|t| !path.starts_with(&t.root)) {
                    *tree = path.parent().and_then(|dir| Workspace::open(dir).ok());
                    self.apply_compact_folders();
                    self.panels.tree = TreeState::default();
                    self.relayout();
                } else if let Some(tree) = tree
                    && tree.row_of(&path).is_none()
                {
                    // 拖入或从外部打开刚写入的同目录文件，缓存中可能还没有这一行。
                    tree.refresh_paths(std::slice::from_ref(&path));
                }
            }
            self.reveal_path(&path);
        }
    }

    /// 在文件树里展开并选中 `path`，滚到能看见的地方。
    pub(in crate::app) fn reveal_path(&mut self, path: &Path) {
        let Some(ws) = self.sidebar_tree_mut() else {
            return;
        };

        ws.reveal(path);
        let selected = ws.selected;

        // 侧栏显示搜索、大纲或平铺列表时文件树不在屏幕上，只展开、选中，切回文件树后再滚动。
        if self.panels.sidebar.view != SidebarView::Files || self.sidebar_flat_list() {
            return;
        }

        if let Some(index) = selected {
            self.scroll_tree_to(index, true);
        }
    }

    /// 在文件树中插入一行用于输入名字，`folder` 为 `true` 时新建目录，否则新建文件。
    ///
    /// 有默认文件名时按名称定位输入行，否则放在目标目录子树的第一行。目标目录尚未展开时先展开。
    /// 没有打开目录时在状态栏提示。
    pub(in crate::app) fn start_new_entry(&mut self, folder: bool) {
        let kind = if folder {
            EntryKind::Dir
        } else {
            EntryKind::File
        };
        self.open_new_entry(kind, TextField::default(), None);
    }

    /// 与新建文件相同，插入一行用于输入名字，新文件的内容为 `contents`（粘贴的文本或图片）。
    ///
    /// 输入框中填好建议的名字 `name`，并选中扩展名之前的部分，直接键入即替换主名；
    /// 按 `↩` 用该名字新建。
    pub(in crate::app) fn start_pasted_entry(&mut self, name: String, contents: Vec<u8>) {
        self.open_new_entry(EntryKind::File, filename_field(&name), Some(contents));
    }

    /// 插入输入名字的那一行：新建 `kind`，输入框为 `field`，新文件的内容为 `contents`。
    fn open_new_entry(&mut self, kind: EntryKind, field: TextField, contents: Option<Vec<u8>>) {
        if self.panels.name_input.is_some() {
            self.finish_name_input();
        }
        let return_focus = if self.focus == Focus::Editor {
            Focus::Editor
        } else {
            Focus::Tree
        };
        self.bars.dismiss_prompt();
        if self.sidebar_tree().is_none() {
            self.flash(plinth_i18n::t!("workspace-open-folder-first"));
            return;
        }
        // 确保内联命名行可见：切回文件树视图、展开笔记本「文档」分组，再按窗宽展开侧栏或浮动 Sheet。
        if self.panels.sidebar.view != crate::layout::SidebarView::Files {
            self.panels.sidebar.view = crate::layout::SidebarView::Files;
        }
        if self.panels.sidebar.file_mode == crate::app::workspace::SidebarFileMode::FlatList {
            self.panels.sidebar.file_mode = crate::app::workspace::SidebarFileMode::Tree;
        }
        self.panels.sidebar.collapsed_sections[super::notebook::SidebarSection::Docs.index()] =
            false;
        self.ensure_sidebar_open();
        let notebook = self.notebook_sidebar();
        let default_ext = self.default_file_extension().dot_ext();
        let Some(ws) = self
            .editor
            .workspace
            .as_mut()
            .or(self.panels.sidebar.parent_tree.as_mut())
        else {
            return;
        };

        let dir = ws.target_dir();
        let at = ws.row_of(&dir);
        let (index, depth) = match at {
            Some(at) => (at + 1, ws.rows()[at].depth + 1),
            None if dir == ws.root => (0, 0),
            // 目标目录来自选中的那一行（它自己或它的上一级），一定在文件树中。
            None => return,
        };

        let collapsed = at.filter(|&at| !ws.rows()[at].expanded);
        let (index, field) = if notebook && kind == EntryKind::File && contents.is_none() {
            // Reveal the sorted slot immediately so the focused field isn't clipped by the fold animation.
            if let Some(at) = collapsed {
                ws.toggle(at);
            }
            self.panels.tree.motion = None;
            let name = untitled_note_name(&dir, default_ext);
            (
                new_file_slot(
                    ws.rows(),
                    at,
                    &dir,
                    &name,
                    self.panels.sidebar.reverse_name_order,
                ),
                filename_field(&name),
            )
        } else {
            if let Some(at) = collapsed {
                self.set_dir_expanded(at, Some(true));
            }
            (index, field)
        };
        self.panels.tree.scroll_x = 0.0;
        self.panels.name_input = Some(NameInput {
            dir,
            kind,
            index,
            depth,
            field,
            error: None,
            contents,
            renaming: None,
            return_focus,
        });
        self.focus = Focus::Prompt;
        self.ime.field_preedit.clear();
        // 先重排以拿到切回文件树/展开侧栏后的真实 `layout.tree.h`，再滚动到新插入行。
        self.relayout();
        self.scroll_tree_to_slot(index, depth, false);
        self.reset_blink();
        self.request_redraw();
    }

    /// 关闭文件树中输入名字的那一行，不新建。
    pub(in crate::app) fn close_name_input(&mut self) {
        let return_focus = self
            .panels
            .name_input
            .take()
            .map_or(Focus::Tree, |entry| entry.return_focus);
        self.finish_close_name_input(return_focus);
    }

    fn finish_close_name_input(&mut self, return_focus: Focus) {
        self.panels.name_input = None;
        self.ime.field_preedit.clear();
        // 焦点不能留在已经不存在的输入框上；跳转条同样使用 `Focus::Prompt`，
        // 跳转条打开时保持焦点不变。
        if self.focus == Focus::Prompt && self.bars.goto_input.is_none() {
            self.focus = return_focus;
        }
        self.relayout();
        self.request_redraw();
    }

    /// 其他输入部件要获得焦点时调用（跳转条、查找条、快速打开、搜索面板、设置）。
    ///
    /// 文件树中正在输入的名字与点击其他位置时一样先提交；提交失败（名字不合法）则放弃。
    /// 跳转条与名字输入共用 `Focus::Prompt`，按键只会输入到其中一个里，因此两者不能同时打开。
    pub(in crate::app) fn finish_name_input(&mut self) {
        if self.panels.name_input.is_some() {
            self.submit_name_input();
        }
        if self.panels.name_input.is_some() {
            self.close_name_input();
        }
    }

    /// 点击内联输入框外部时：已处于错误提示态则直接放弃关闭，否则尝试提交。
    pub(in crate::app) fn dismiss_or_submit_name_input(&mut self) {
        if self
            .panels
            .name_input
            .as_ref()
            .is_some_and(|e| e.error.is_some())
        {
            self.close_name_input();
        } else {
            self.submit_name_input();
        }
    }

    /// 返回文件树中输入名字那一行在窗口中的矩形；不在可见范围内时返回 `None`。
    pub(in crate::app) fn name_input_rect(&self) -> Option<Rect> {
        let entry = self.panels.name_input.as_ref()?;
        let (row, clip) = self.tree_rows().row(entry.index);
        (row.intersect(clip).h > 0.0).then_some(row)
    }

    /// 提交输入的新建名称。
    ///
    /// 失败时输入行保留，原因显示在名字右边。
    pub(in crate::app) fn submit_name_input(&mut self) {
        let Some(mut entry) = self.panels.name_input.take() else {
            return;
        };
        let input = entry.field.text().to_owned();

        if let Some(old_path) = entry.renaming.clone() {
            let return_focus = entry.return_focus;
            let trimmed = input.trim();
            if trimmed.is_empty() || trimmed == plinth_editor::segment_name(&old_path) {
                self.finish_close_name_input(return_focus);
                return;
            }
            self.wait_for_saves();
            let Some(root) = self.sidebar_folder_of(&old_path) else {
                self.finish_close_name_input(return_focus);
                return;
            };
            match super::note_io::with_write_locks([root.as_path()], || {
                plinth_editor::rename_at(&root, &old_path, &input)
            }) {
                Ok(target) => {
                    if target != old_path
                        && let Some(ws) = self.sidebar_tree_mut()
                    {
                        ws.relocated(&old_path, &target);
                    }
                    self.paths_moved(&old_path, &target);
                    self.ime.field_preedit.clear();
                    self.focus = return_focus;
                    if let Some(index) = self.sidebar_tree().and_then(|w| w.selected) {
                        self.scroll_tree_to(index, false);
                    }
                    self.relayout();
                    self.request_redraw();
                }
                Err(error) => {
                    entry.error = Some(error.to_string());
                    self.panels.name_input = Some(entry);
                    self.focus = Focus::Prompt;
                    self.reset_blink();
                    self.request_redraw();
                }
            }
            return;
        }

        if input.trim().is_empty() {
            self.finish_close_name_input(entry.return_focus);
            return;
        }

        let Some(root) = self.sidebar_folder_of(&entry.dir) else {
            self.flash(plinth_i18n::t!("workspace-open-folder-first"));
            self.finish_close_name_input(entry.return_focus);
            return;
        };
        let (dir, contents) = (entry.dir.clone(), entry.contents.clone());
        let name = input.trim().trim_matches('/');
        let basename = name.rsplit('/').next().unwrap_or_default();
        let default_ext = self.default_file_extension().dot_ext();
        let name = if self.notebook_sidebar()
            && entry.kind == EntryKind::File
            && contents.is_none()
            && !matches!(basename, "" | "." | "..")
            && Path::new(basename).extension().is_none()
        {
            format!("{name}{default_ext}")
        } else {
            input.clone()
        };
        let kind = match contents {
            Some(_) => EntryKind::File,
            None => entry.kind,
        };
        let created = super::note_io::with_write_locks([root.as_path()], || {
            plinth_editor::create_at(&root, &dir, &name, kind, contents.as_deref().unwrap_or(&[]))
        });
        self.entry_created(entry, created);
    }

    /// 新建完成：成功时更新文件树并打开新建的文件，失败时恢复输入行并显示原因。
    fn entry_created(&mut self, mut entry: NameInput, created: std::io::Result<PathBuf>) {
        match created {
            Ok(path) => {
                if entry.kind == EntryKind::File {
                    self.note_internal_create(&path, entry.contents.as_deref().unwrap_or_default());
                }
                if let Some(ws) = self.sidebar_tree_mut() {
                    ws.created(&path);
                    if let Some(index) = ws.selected {
                        self.scroll_tree_to(index, false);
                    }
                }

                self.ime.field_preedit.clear();
                self.focus = if entry.kind == EntryKind::Dir {
                    Focus::Tree
                } else {
                    Focus::Editor
                };

                if entry.kind == EntryKind::File {
                    self.open_path_then(&path, |app| {
                        if app.markdown_live() {
                            app.start_live_editing();
                        }
                        app.select(0, 0);
                    });
                }

                // 一次可能创建多级目录，文件表从新建的最上一级开始更新。
                let top = path
                    .strip_prefix(&entry.dir)
                    .ok()
                    .and_then(|relative| relative.components().next())
                    .map(|first| entry.dir.join(first));
                self.picker_touched(top.into_iter().collect());
                self.notebook_search_changed(false, std::slice::from_ref(&path));
            }
            Err(e) => {
                entry.error = Some(e.to_string());
                self.panels.name_input = Some(entry);
                self.focus = Focus::Prompt;
                self.reset_blink();
            }
        }

        self.relayout();
        self.request_redraw();
    }

    /// 在工具栏的「⋯」下方弹出系统菜单，列出收起的工具。
    pub(in crate::app) fn open_tree_tools_menu(&mut self) {
        let Some(more) = self
            .hits
            .sidebar_header
            .rect_of(&crate::app::hits::SidebarHeaderHit::More)
        else {
            return;
        };
        self.open_button_menu(
            crate::app::input::context_menu::MenuButton::TreeMore,
            crate::app::input::context_menu::MenuTarget::TreeTools,
            crate::app::input::context_menu::menu_below(more),
        );
    }

    /// 工作区文件树当前是否存在已展开的目录行。
    pub(crate) fn tree_has_expanded_folders(&self) -> bool {
        self.sidebar_tree().is_some_and(|ws| {
            ws.rows()
                .iter()
                .any(|e| e.kind == EntryKind::Dir && e.expanded)
        })
    }

    /// 切换文件树全部收起/全部展开：有展开目录时全部收起，全部收起时展开各级目录。
    pub(in crate::app) fn toggle_tree_expand_all(&mut self) {
        if self.tree_has_expanded_folders() {
            self.run_tree_tool(TreeTool::CollapseAll);
            return;
        }
        let Some(ws) = self.sidebar_tree_mut() else {
            return;
        };
        let limited = ws.expand_all();
        self.panels.tree.motion = None;
        self.clamp_tree_scroll();
        if limited {
            self.flash(t!("workspace-tree-expand-limit", count = EXPAND_DIRS));
        }
        self.request_redraw();
    }

    /// 执行文件树工具栏上的工具 `tool`。
    pub(in crate::app) fn run_tree_tool(&mut self, tool: TreeTool) {
        match tool {
            TreeTool::NewFile => self.start_new_entry(false),
            TreeTool::NewFolder => self.start_new_entry(true),
            TreeTool::Refresh => {
                if let Some(ws) = self.sidebar_tree_mut() {
                    ws.refresh();
                    self.panels.tree.motion = None;
                    self.clamp_tree_scroll();
                }

                self.picker_invalidate();
            }
            TreeTool::CollapseAll => {
                if let Some(ws) = self.sidebar_tree_mut() {
                    ws.collapse_all();
                    self.panels.tree.motion = None;
                    self.panels.tree.scroll = 0.0;
                    self.panels.tree.scroll_x = 0.0;
                }
            }
            TreeTool::Locate => {
                if self.editor.active.is_none() {
                    self.flash(plinth_i18n::t!("workspace-no-open-file"));
                    return;
                }

                self.focus = Focus::Tree;
                self.reveal_active();
            }
        }

        self.request_redraw();
    }

    /// 刷新或删除后，在下一帧绘制前也要按新的内容范围命中。
    pub(in crate::app) fn clamp_tree_scroll(&mut self) {
        self.panels.tree.scroll = self.tree_rows().view.metrics().offset;
    }

    pub(crate) fn tree_content_height(&self, rows: usize) -> f32 {
        let base = (rows as f32 + 1.0) * self.tree_row_height();
        if self.notebook_sidebar() {
            base + super::notebook::FOOTER
        } else {
            base
        }
    }

    pub(crate) fn tree_columns(&self, left: f32, depth: usize) -> crate::layout::TreeColumns {
        crate::layout::TreeColumns::new(
            left - self.panels.tree.scroll_x,
            depth,
            crate::layout::TreeColumnStyle {
                notebook: self.writing_tree(),
                icons: self.file_icons().prefers_icons()
                    || self.theme.active.layout.tree_icons.unwrap_or_default(),
            },
        )
    }

    pub(crate) fn tree_row_height(&self) -> f32 {
        let compact = self.config.ui_sidebar_density == Some(plinth_config::UiDensity::Compact);
        if self.writing_tree() {
            if compact {
                23.0
            } else {
                self.theme.active.layout.tree_row_height.map_or_else(
                    || match self.theme.active.layout.density {
                        Some(plinth_theme::ChromeDensity::Compact) => 22.0,
                        Some(plinth_theme::ChromeDensity::Spacious) => 28.0,
                        Some(plinth_theme::ChromeDensity::Comfortable) | None => 27.0,
                    },
                    f32::from,
                )
            }
        } else if compact {
            21.0
        } else {
            TREE_ROW
        }
    }

    /// 文件树禁止横向滚动，最大横向滚动量恒为 0。
    pub(in crate::app) fn tree_max_scroll_x(&self) -> f32 {
        0.0
    }

    /// 把文件树的横向滚动位置固定在 0。
    pub(crate) fn clamp_tree_scroll_x(&mut self) {
        self.panels.tree.scroll_x = self
            .panels
            .tree
            .scroll_x
            .clamp(0.0, self.tree_max_scroll_x());
    }
}

/// 文件树的界面状态：滚动位置、工具栏与行的命中区域、展开收起与拖动的过程。
pub struct TreeState {
    pub(crate) cloud: crate::app::workspace::cloud::CloudRows,
    /// 鼠标所在文件树行的名字显示不全时，叠加在编辑区上方绘制的区域，以及该行的序号。
    pub(crate) overflow: Option<(Rect, usize)>,
    /// 文件树的纵向滚动量（逻辑像素）。
    pub(crate) scroll: f32,
    /// 文件树的横向滚动量；缩进、图标和名字整体向左移动。
    pub(crate) scroll_x: f32,
    /// 文件树中最宽一行的内容宽度，横向滚动范围和滑块据此计算；绘制时测量。
    pub(crate) content_w: f32,
    /// 鼠标所在的合并显示目录；鼠标不在合并显示的目录上时为 `None`。
    pub(crate) hover_segment: Option<PathBuf>,
    /// 文件树各行名字的过渡状态。
    pub(crate) labels: crate::app::workspace::tree_label::TreeLabels,
    /// 上一次绘制高亮的文件，用于区分切换文件和同一个文件换了位置。
    pub(crate) highlighted_path: Option<PathBuf>,
    /// 文件树中连续键入的字符与最后一次键入的时刻，用于跳到名称以这些字符开头的行
    /// （`App::on_key_tree`）。
    pub(crate) typed: Option<(String, web_time::Instant)>,
    /// 目录展开、收起的动画。
    pub(crate) motion: Option<TreeMotion>,
    /// 在文件树中按住的项；拖动该项可移动到其他目录。
    pub(crate) drag: Option<crate::app::workspace::tree_drag::TreeDrag>,
    /// 正在后台重读的、文件树中被其他程序修改的目录。
    pub(in crate::app) scans: crate::app::workspace::watch::TreeScans,
    /// 正在后台进行的复制（拖入、粘贴）。
    pub(in crate::app) copies: crate::app::workspace::copying::Copies,
    /// 测试中代替系统拖放：最近一次拖出窗口的各项。
    #[cfg(test)]
    pub(crate) dragged_out: Vec<PathBuf>,
}

impl Default for TreeState {
    fn default() -> Self {
        Self {
            cloud: Default::default(),
            overflow: None,
            scroll: 0.0,
            scroll_x: 0.0,
            content_w: 0.0,
            hover_segment: None,
            labels: Default::default(),
            highlighted_path: None,
            typed: None,
            motion: None,
            drag: None,
            scans: Default::default(),
            copies: Default::default(),
            #[cfg(test)]
            dragged_out: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn reversing_a_folder_animation_preserves_its_reveal() {
        for expanding in [true, false] {
            let motion = TreeMotion {
                parent: 2,
                count: 3,
                expanding,
                removed: Vec::new(),
                clock: Clock::stopped(TREE_ANIMATION, Duration::from_millis(42)),
            };
            let reveal = motion.reveal();
            let reversed = TreeMotion {
                expanding: !expanding,
                clock: motion.reversing_clock(2, 3, !expanding).unwrap(),
                ..motion
            };
            assert!((reveal - reversed.reveal()).abs() < 0.001);
        }
    }
}
