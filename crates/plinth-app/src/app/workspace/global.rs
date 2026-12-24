//! 侧栏的全局搜索面板：条件输入、后台搜索、结果列表和跨文件替换。
//!
//! [`GlobalSearch`] 保存输入框、选项、折叠状态和选中的行；搜索交给 [`ProjectSearch`] 在后台
//! 进行，结果按版本号增量更新到列表。替换前先在 [`ReplacePreview`] 中确认，再改写文件或已打开
//! 的文档。

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use web_time::{Duration, Instant};

use plinth_core::text::line_slice;
use plinth_editor::{Document, ProjectSearch, Query, ReplacePreview, replace_in_document};
use plinth_i18n::t;
use plinth_render::Rect;

use super::*;
use crate::app::animation::Presence;
use crate::app::input::context_menu::MenuCommand;
use crate::layout::{PanelButton, PanelParts, PanelTool, RowAction, SidebarView};

mod replace;
pub use replace::ReplacePlan;
use replace::ReplaceTally;

/// How to open a global search result row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum ResultOpen {
    /// Preview the match while keeping focus in the results list.
    Preview,
    /// Open in a regular tab and move focus to the editor.
    FocusEditor,
}

impl ResultOpen {
    pub(in crate::app) const fn from_commit(commit: bool) -> Self {
        if commit {
            Self::FocusEditor
        } else {
            Self::Preview
        }
    }
}

/// 搜索条件变化之后到开始搜索之间的等待时间。
///
/// 取 300 ms（经验值）：连续键入时只在停顿之后搜索一次，避免每输入一个字符就重新搜索整个目录。
pub const SEARCH_DELAY: Duration = Duration::from_millis(300);

/// 结果列表中单个文件折叠或展开的动画，实现方式与改动列表的 `CommitMotion` 相同。
#[derive(Debug)]
pub struct ResultMotion {
    /// 动画期间绘制的结果行：展开时为展开后的行，折叠时为折叠前的行。
    pub rows: Vec<ResultRow>,
    /// 正在折叠或展开的文件行在 `rows` 中的下标。
    pub parent: usize,
    /// 露出或收回的匹配行数。
    pub count: usize,
    /// 是否为展开；`false` 表示折叠。
    pub expanding: bool,
    /// 本次动画的时钟。
    pub(in crate::app) clock: Clock,
}

impl ResultMotion {
    /// 返回匹配行在 `rows` 中的下标范围 `[起, 止)`。
    pub fn block(&self) -> (usize, usize) {
        (self.parent + 1, self.parent + 1 + self.count)
    }

    /// 返回尚未露出的匹配行的总高度（逻辑像素），其下方的行按该距离上移。
    pub fn hidden(&self) -> f32 {
        let eased = self.clock.progress();
        let reveal = if self.expanding { eased } else { 1.0 - eased };
        (1.0 - reveal) * self.count as f32 * TREE_ROW
    }

    /// 返回文件行箭头的旋转比例：0 朝右（折叠），1 朝下（展开）。
    pub fn turned(&self) -> f32 {
        1.0 - self.hidden() / (self.count as f32 * TREE_ROW)
    }
}

/// 笔记搜索卡片默认每个文件最多展示的匹配数。
pub(crate) const NOTEBOOK_MATCH_LIMIT: usize = 5;
/// 笔记搜索结果卡片之间的纵向间距（逻辑像素）。
pub(crate) const CARD_GAP: f32 = 10.0;
/// 笔记搜索结果卡片顶部内边距（逻辑像素）。
pub(crate) const CARD_PAD_TOP: f32 = 8.0;
/// 笔记搜索结果卡片底部内边距（逻辑像素）。
pub(crate) const CARD_PAD_BOTTOM: f32 = 8.0;
/// 笔记搜索结果文件标题行的高度（逻辑像素）。
pub(crate) const FILE_HEADER_H: f32 = 22.0;
/// 笔记搜索结果文件路径副行的高度（逻辑像素）。
pub(crate) const FILE_PATH_H: f32 = 16.0;
/// 笔记搜索结果单条匹配行的高度（逻辑像素）。
pub(crate) const MATCH_ROW_H: f32 = 21.0;
/// 笔记搜索结果卡片底部「显示其余 N 个匹配项」行的高度（逻辑像素）。
pub(crate) const MORE_ROW_H: f32 = 24.0;

/// 结果列表中的一行：文件、文件中的一处匹配，或卡片底部的「显示其余匹配项」。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultRow {
    /// 文件行，参数为文件在结果中的序号（从 0 起）。
    File(usize),
    /// 文件中的一处匹配，参数依次为文件序号和该文件内的匹配序号（均从 0 起）。
    Match(usize, usize),
    /// 卡片底部展开剩余匹配项的按钮，参数为文件序号与剩余未展示的匹配数。
    More(usize, usize),
}

impl ResultRow {
    /// 返回这一行所属文件在结果中的序号。
    pub fn file(self) -> usize {
        match self {
            ResultRow::File(f) | ResultRow::Match(f, _) | ResultRow::More(f, _) => f,
        }
    }
}

/// 全局搜索面板的状态。
#[derive(Default)]
pub struct GlobalSearch {
    /// 后台项目搜索引擎，同时保存搜索结果。
    pub engine: ProjectSearch,
    /// 查找输入框。
    pub query: TextField,
    /// 替换输入框。
    pub replace: TextField,
    /// 「包含」文件的 glob 输入框。
    pub include: TextField,
    /// 「排除」文件的 glob 输入框。
    pub exclude: TextField,
    /// 是否区分大小写。
    pub case_sensitive: bool,
    /// 是否全字匹配。
    pub whole_word: bool,
    /// 是否按正则表达式搜索。
    pub regex: bool,
    /// Search file names instead of contents.
    pub file_names: bool,
    /// 是否也搜索被忽略的文件。
    pub include_ignored: bool,
    /// 查找、替换输入框的文字折成的行数。
    pub field_lines: (usize, usize),
    /// 输入框高度的过渡：开始时查找、替换输入框的高度和时钟；不在过渡时为 `None`。
    pub field_motion: Option<(f32, f32, crate::app::animation::Clock)>,
    /// 替换行是否展开。
    pub replace_open: bool,
    /// 「包含」「排除」输入框是否展开。
    pub details_open: bool,
    /// 替换行展开、收起的动画。
    pub(in crate::app) replace_fx: Presence,
    /// 「包含」「排除」两行展开、收起的动画。
    pub(in crate::app) details_fx: Presence,
    /// 是否已记录初始的展开状态。
    ///
    /// 第一帧只记录两行是否展开，不播放动画：恢复上次会话时两行已处于展开状态。
    fx_primed: bool,
    /// 文件折叠或展开的动画；不在动画中时为 `None`。
    pub motion: Option<ResultMotion>,
    /// 已折叠的文件。
    pub collapsed: HashSet<PathBuf>,
    /// 结果列表的纵向滚动位置（逻辑像素）。
    pub scroll: f32,
    /// 选中的一行：文件路径和该文件中第几处匹配（`None` 表示文件行）。
    ///
    /// 按路径记录，搜索过程中陆续插入的文件不会使选中的行变成别的。
    pub selected: Option<(PathBuf, Option<usize>)>,
    /// 条件变化后开始搜索的时刻。
    pub due: Option<Instant>,
    /// 正在后台写回磁盘的跨文件替换：接收统计结果的通道，以及开始替换时结果列表中的总处数。
    replacing: Option<(mpsc::Receiver<ReplaceTally>, usize)>,
    /// 正在后台替换的单个未打开文件：每个文件一个通道，接收路径和替换的处数（或失败的原因）。
    row_replacing: Vec<mpsc::Receiver<(PathBuf, Result<usize, String>)>>,
    /// 展开后的结果行；结果或折叠状态变化时重新生成。
    rows: Vec<ResultRow>,
    /// 每行相对结果区域顶部的 `(y_top, height)` 几何（笔记卡片模式支持变高）。
    row_layout: Vec<(f32, f32)>,
    /// 结果列表总内容高度（逻辑像素）。
    pub(crate) content_height: f32,
    /// 是否以笔记卡片模式组织结果行。
    pub notebook_cards: bool,
    /// 笔记卡片模式下已展开显示全部匹配项的文件路径。
    pub expanded_files: HashSet<PathBuf>,
    /// 生成 `rows` 时结果的版本号。
    rows_version: Option<u64>,
    /// 替换预览用的正则，按搜索条件和替换文字缓存。
    preview: Option<(Query, String, ReplacePreview)>,
    /// 鼠标停着的文件行名字放不下时，这一行写全名（每帧绘制前计算）。
    pub(crate) overflow: Option<ResultOverflow>,
    /// 各文件行名字随鼠标展开、收回的过渡，与文件树相同，按文件路径区分。
    pub(crate) names: crate::app::TreeLabels,
}

/// 搜索结果中写全名的文件行，见 [`GlobalSearch::overflow`]。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ResultOverflow {
    /// 第几个结果行（[`GlobalSearch::rows`] 的下标）。
    pub index: usize,
    /// 伸出侧栏的那一段；全名在侧栏里写得下、只需让开按钮时为 `None`。
    pub spill: Option<Rect>,
    /// 跟在全名之后的「替换」（替换行展开时才有）和「从结果中移除」按钮的终点位置。
    pub actions: (Option<Rect>, Rect),
}

/// 查找、替换输入框最多显示的行数（经验值）；更长的文字在框内滚动。
const FIELD_MAX_LINES: usize = 6;
/// 查找、替换输入框每多一行增加的高度（逻辑像素），与折行的行高相同。
const FIELD_LINE: f32 = 20.0;

impl GlobalSearch {
    /// 返回查找、替换输入框当前的高度，过渡途中是过渡到的位置。
    pub(crate) fn field_heights(&self) -> (f32, f32) {
        let (query, replace) = self.settled_field_heights();
        self.field_motion
            .map_or((query, replace), |(from_q, from_r, clock)| {
                (clock.between(from_q, query), clock.between(from_r, replace))
            })
    }

    /// 返回查找、替换输入框按行数应有的高度。
    pub(crate) fn settled_field_heights(&self) -> (f32, f32) {
        let height = |lines: usize| {
            let extra = lines.clamp(1, FIELD_MAX_LINES) - 1;
            crate::layout::PANEL_FIELD + extra as f32 * FIELD_LINE
        };
        (height(self.field_lines.0), height(self.field_lines.1))
    }

    /// 返回由输入框和选项组成的当前搜索条件。
    pub fn current_query(&self) -> Query {
        Query {
            text: self.query.text().to_owned(),
            case_sensitive: self.case_sensitive,
            whole_word: self.whole_word,
            regex: self.regex,
            file_names: self.file_names,
            hybrid: false,
            rank_relevance: false,
            include_ignored: self.include_ignored,
            include: self.include.text().to_owned(),
            exclude: self.exclude.text().to_owned(),
            workspace_exclude: Vec::new(),
            required: String::new(),
        }
    }

    /// 返回展开后的结果行。
    pub fn rows(&self) -> &[ResultRow] {
        &self.rows
    }

    /// 结果变化（后台新增文件、替换、移除）时重新生成结果行。
    pub fn sync_rows(&mut self) {
        if self.rows_version != Some(self.engine.version()) {
            self.rebuild_rows();
        }
    }

    /// 返回替换行展开的比例：0 为收起，1 为完全展开，介于两者之间表示动画进行中。
    pub fn replace_share(&self) -> f32 {
        self.replace_fx.share(self.replace_open)
    }

    /// 返回「包含」「排除」两行展开的比例：0 为收起，1 为完全展开，介于两者之间表示动画进行中；
    /// 比例的计算方式与 [`Self::replace_share`] 相同。
    pub fn details_share(&self) -> f32 {
        self.details_fx.share(self.details_open)
    }

    /// 替换行或「包含」「排除」两行是否正在展开或收起。
    pub fn rows_moving(&self) -> bool {
        self.replace_fx.moving() || self.details_fx.moving()
    }

    /// 折叠或展开状态变化后重新生成结果行及每行纵坐标布局。
    ///
    /// 进行中的折叠动画按旧的结果行绘制，因此重新生成结果行时同时取消该动画。
    pub fn rebuild_rows(&mut self) {
        self.motion = None;
        self.rows_version = Some(self.engine.version());
        self.rows.clear();
        self.row_layout.clear();

        if !self.notebook_cards {
            for (f, file) in self.engine.results.iter().enumerate() {
                self.rows.push(ResultRow::File(f));

                if !self.collapsed.contains(&file.path) {
                    self.rows
                        .extend((0..file.matches.len()).map(|m| ResultRow::Match(f, m)));
                }
            }
            for i in 0..self.rows.len() {
                self.row_layout.push((i as f32 * TREE_ROW, TREE_ROW));
            }
            self.content_height = (self.rows.len() as f32 + 1.0) * TREE_ROW;
        } else {
            let mut y = CARD_GAP * 0.5;
            for (f, file) in self.engine.results.iter().enumerate() {
                y += CARD_PAD_TOP;
                let has_dir = file.relative.contains('/');
                let collapsed = self.collapsed.contains(&file.path);
                let visible_matches = if collapsed || file.matches.is_empty() {
                    0
                } else if self.expanded_files.contains(&file.path)
                    || file.matches.len() <= NOTEBOOK_MATCH_LIMIT
                {
                    file.matches.len()
                } else {
                    NOTEBOOK_MATCH_LIMIT
                };
                let more = if !collapsed && file.matches.len() > visible_matches {
                    file.matches.len() - visible_matches
                } else {
                    0
                };
                let header_h = FILE_HEADER_H
                    + if has_dir { FILE_PATH_H } else { 0.0 }
                    + if visible_matches > 0 { 4.0 } else { 0.0 };
                self.rows.push(ResultRow::File(f));
                self.row_layout.push((y, header_h));
                y += header_h;

                for m in 0..visible_matches {
                    self.rows.push(ResultRow::Match(f, m));
                    self.row_layout.push((y, MATCH_ROW_H));
                    y += MATCH_ROW_H;
                }
                if more > 0 {
                    self.rows.push(ResultRow::More(f, more));
                    self.row_layout.push((y, MORE_ROW_H));
                    y += MORE_ROW_H;
                }
                y += CARD_PAD_BOTTOM + CARD_GAP;
            }
            self.content_height = if self.rows.is_empty() { 0.0 } else { y + 16.0 };
        }

        // 结果大幅减少（清空、更换查找内容）后不保留上一次的容量；结果陆续送达、行数增长时
        // 不收缩。
        if self.rows.len() * 4 < self.rows.capacity() {
            self.rows.shrink_to_fit();
        }
    }

    /// 返回第 `index` 行相对结果区顶部的 `(y_top, height)`。
    pub(crate) fn row_span(&self, index: usize) -> (f32, f32) {
        self.row_layout
            .get(index)
            .copied()
            .unwrap_or((index as f32 * TREE_ROW, TREE_ROW))
    }

    /// 返回选中的那一行在结果行中的序号；没有选中时返回 `None`。
    pub fn selected_row(&self) -> Option<usize> {
        let (path, m) = self.selected.as_ref()?;
        let f = self.engine.results.iter().position(|r| &r.path == path)?;
        let row = match m {
            Some(m) => ResultRow::Match(f, *m),
            None => ResultRow::File(f),
        };
        self.rows.iter().position(|&r| r == row)
    }

    /// 选中第 `index` 个结果行；`index` 超出范围时清除选中。
    pub fn select_row(&mut self, index: usize) {
        self.selected = self.rows.get(index).map(|&row| match row {
            ResultRow::File(f) | ResultRow::More(f, _) => {
                (self.engine.results[f].path.clone(), None)
            }
            ResultRow::Match(f, m) => (self.engine.results[f].path.clone(), Some(m)),
        });
    }

    /// 是否所有文件都已折叠；没有结果时为 `false`。
    pub fn all_collapsed(&self) -> bool {
        !self.engine.results.is_empty()
            && self
                .engine
                .results
                .iter()
                .all(|f| self.collapsed.contains(&f.path))
    }

    /// 返回替换预览；搜索条件或替换文字变化时才重新编译正则。
    ///
    /// 还没有搜索过（没有查询条件）时返回 `None`。
    pub fn preview(&mut self) -> Option<&ReplacePreview> {
        let query = self.engine.query()?;
        let replacement = self.replace.text();
        let stale = self
            .preview
            .as_ref()
            .is_none_or(|(q, r, _)| q != query || r != replacement);

        if stale {
            let preview = ReplacePreview::new(query, replacement);
            self.preview = Some((query.clone(), replacement.to_owned(), preview));
        }

        self.preview.as_ref().map(|(_, _, p)| p)
    }

    /// 返回上一次 [`GlobalSearch::preview`] 算好的替换预览，不检查是否过时。
    ///
    /// 绘制结果列表时每帧先调用一次 `preview` 更新，各行再用它读出，不必每行比较一遍条件。
    pub fn cached_preview(&self) -> Option<&ReplacePreview> {
        self.preview.as_ref().map(|(_, _, p)| p)
    }
}

impl App {
    /// 返回侧栏中顶栏以下的区域，搜索面板绘制在这里。
    pub(crate) fn panel_rect(&self) -> Rect {
        let s = self
            .sidebar_card()
            .map_or(self.layout.sidebar, |(rect, _)| rect);
        let top = s.y.max(TOP_BAR_END);
        let bottom = if self.notebook_sidebar() {
            (s.bottom() - super::notebook::FOOTER).max(top)
        } else {
            s.bottom()
        };
        Rect::new(s.x, top, s.w, (bottom - top).max(0.0))
    }

    /// 返回当前生效的全局搜索条件（笔记侧栏下按文件名或正文单模切换，启用相关性排序，不使用包含/排除过滤）。
    pub(in crate::app) fn global_query(&self) -> Query {
        let mut query = self.panels.global.current_query();
        query
            .workspace_exclude
            .clone_from(&self.config.files_exclude);
        if self.notebook_sidebar() {
            query.hybrid = false;
            query.rank_relevance = true;
            query.include.clear();
            query.exclude.clear();
        }
        query
    }

    /// 返回搜索面板各部分的布局。
    pub(crate) fn panel_parts(&self) -> PanelParts {
        let g = &self.panels.global;
        // 笔记侧栏下隐藏「X 个文件中有 Y 个结果」统计行，仅出错时保留提示行。
        let summary = if self.notebook_sidebar() {
            g.engine.error().is_some() || g.engine.incomplete()
        } else {
            (!g.query.text().is_empty() && !self.no_search_results()) || g.engine.error().is_some()
        };
        let can_replace = self.editor.workspace.is_some();
        let replace = if can_replace { g.replace_share() } else { 0.0 };
        let details = g.details_share();
        let panel = self.panel_rect();
        let heights = g.field_heights();
        if self.notebook_sidebar() {
            let mut parts = PanelParts::notebook(panel, replace, 0.0, summary, heights);
            if g.file_names {
                parts.expand = Rect::default();
            }
            parts
        } else {
            let mut parts = PanelParts::new(panel, replace, details, summary, heights);
            if !can_replace {
                parts.expand = Rect::default();
            }
            parts
        }
    }

    /// 记下查找、替换输入框折成的行数；变化时框高从当前高度过渡到新高度。
    pub(crate) fn set_search_field_lines(&mut self, lines: (usize, usize)) {
        if lines == self.panels.global.field_lines {
            return;
        }
        let settled = self.panels.global.settled_field_heights();
        let (from_q, from_r) = self.panels.global.field_heights();
        self.panels.global.field_lines = lines;
        // 行数变了、高度不变（超过最多行数之后）时不用过渡。
        if self.panels.global.settled_field_heights() == settled {
            return;
        }
        let clock = self.clock(crate::app::animation::TREE_ANIMATION);
        self.panels.global.field_motion = clock.map(|c| (from_q, from_r, c));
        self.clamp_results_scroll();
    }

    /// 在每帧绘制前检查替换行与「包含」「排除」两行的展开状态，变化时开始展开或收起的动画。
    ///
    /// 与 [`App::track_modules`] 相同，按上一帧的状态比较，切换开关的代码无需各自记录。
    pub(in crate::app) fn track_search_rows(&mut self) {
        let g = &self.panels.global;
        let changed = g.replace_fx.changed(g.replace_open) || g.details_fx.changed(g.details_open);
        let primed = std::mem::replace(&mut self.panels.global.fx_primed, true);
        let clock = if primed && changed {
            self.motion_clock(plinth_config::Motion::Fold, TREE_ANIMATION)
        } else {
            None
        };
        let g = &mut self.panels.global;
        g.replace_fx.track(g.replace_open, clock);
        g.details_fx.track(g.details_open, clock);
    }

    /// 折叠（`collapse` 为 `true`）或展开第 `f` 个文件的结果，并播放动画。
    ///
    /// 匹配行从文件行下方逐渐露出或收回，其下方的行随之移动。
    pub(in crate::app) fn set_result_collapsed(&mut self, f: usize, collapse: bool) {
        let g = &mut self.panels.global;
        let Some(file) = g.engine.results.get(f) else {
            return;
        };
        let (path, count) = (file.path.clone(), file.matches.len());
        let changed = if collapse {
            g.collapsed.insert(path)
        } else {
            g.collapsed.remove(&path)
        };
        if !changed {
            return;
        }

        let before = std::mem::take(&mut g.rows);
        g.rebuild_rows();
        let parent = g.rows.iter().position(|&r| r == ResultRow::File(f));
        let clock = self.motion_clock(plinth_config::Motion::Fold, TREE_ANIMATION);
        let g = &mut self.panels.global;
        // 动画期间按行数较多的状态绘制：展开时绘制展开后的行，折叠时绘制折叠前的行。
        let rows = if collapse { before } else { g.rows.clone() };
        g.motion = match (parent, clock) {
            (Some(parent), Some(clock)) if count > 0 => Some(ResultMotion {
                rows,
                parent,
                count,
                expanding: !collapse,
                clock,
            }),
            _ => None,
        };
        self.clamp_results_scroll();
    }

    /// 是否已搜索完成但没有任何结果，且没有出错。
    pub(crate) fn no_search_results(&self) -> bool {
        let g = &self.panels.global;
        !g.query.text().is_empty()
            && g.engine.results.is_empty()
            && !g.engine.incomplete()
            && !g.engine.is_running()
            && g.due.is_none()
            && g.engine.error().is_none()
    }

    /// 搜索面板是否正在显示：侧栏当前是搜索视图，且侧栏可见。
    pub(crate) fn panel_shown(&self) -> bool {
        self.panels.sidebar.view == SidebarView::Search && self.layout.sidebar.right() > 0.0
    }

    /// 把侧栏切换到视图 `view`（文件树或搜索）。
    pub(in crate::app) fn set_sidebar_view(&mut self, view: SidebarView) {
        if self.panels.sidebar.view == view {
            return;
        }

        let from = std::mem::replace(&mut self.panels.sidebar.view, view);
        self.panels.sidebar.view_slide = self
            .motion_clock(
                plinth_config::Motion::Sidebar,
                crate::app::animation::VIEW_SLIDE,
            )
            .map(|clock| (from, clock));
        self.finish_name_input();
        self.relayout();

        // 切回文件树时，在搜索中打开过的文件已在树中展开并选中，滚动文件树使其可见。
        if view == SidebarView::Files {
            self.clamp_tree_scroll();
            self.reveal_active();
        }

        self.request_redraw();
    }

    /// 把侧栏切换到文件树，并把焦点交给文件树（`⇧⌘E`）。
    pub(in crate::app) fn show_files(&mut self) {
        self.set_sidebar_view(SidebarView::Files);

        if self.writing_workspace() {
            self.ensure_sidebar_open();
        } else if !self.panels.sidebar.visible {
            self.set_sidebar(true);
        }

        self.focus = Focus::Tree;
        self.request_redraw();
    }

    /// 把侧栏切换到搜索面板，并把焦点放进查找输入框（`⇧⌘F` / `⇧⌘H`）。
    ///
    /// 有合适的选区（没有选区时为光标所在的词）时，用它作为查找内容。`replace` 为 `true` 时
    /// 同时展开替换行；此时如果已有查找内容，焦点放进替换输入框。没有打开目录时在状态栏提示。
    pub(in crate::app) fn open_global_search(&mut self, replace: bool) {
        let seed = self.search_seed();
        self.focus_global_search(replace, seed);
    }

    pub(in crate::app) fn focus_global_search(&mut self, replace: bool, seed: Option<String>) {
        let replace = replace && self.editor.workspace.is_some();
        if self.editor.workspace.is_none() {
            self.panels.global.replace_open = false;
        }
        self.set_sidebar_view(SidebarView::Search);

        if self.writing_workspace() {
            self.ensure_sidebar_open();
        } else if !self.panels.sidebar.visible {
            self.set_sidebar(true);
        }

        let switched_scope = replace && std::mem::take(&mut self.panels.global.file_names);
        if let Some(seed) = seed
            && seed != self.panels.global.query.text()
        {
            self.panels.global.query.remember();
            self.panels.global.query.set_text(&seed);
            self.global_changed(true);
        } else {
            self.panels.global.query.select_all();
            if switched_scope {
                self.run_global_search();
            }
        }

        if replace {
            self.panels.global.replace_open = true;
        }

        self.focus = if replace && !self.panels.global.query.text().is_empty() {
            self.panels.global.replace.select_all();
            Focus::GlobalReplace
        } else {
            Focus::GlobalQuery
        };
        self.ime.field_preedit.clear();
        self.relayout();
        self.reset_blink();
        self.request_redraw();
    }

    /// 处理查找条件的变化：`now` 为 `true` 时立即搜索，否则等待 [`SEARCH_DELAY`] 之后再搜索。
    ///
    /// 查找内容删空时立即搜索：统计行随输入框清空而消失，结果列表须在同一帧清除，
    /// 避免延迟期间仍显示旧结果。
    pub(in crate::app) fn global_changed(&mut self, now: bool) {
        if now || self.panels.global.query.text().is_empty() {
            self.run_global_search();
        } else {
            self.panels.global.due = Some(Instant::now() + SEARCH_DELAY);
        }

        self.request_redraw();
    }

    /// 按输入框中的条件从头搜索整个目录。
    pub(in crate::app) fn run_global_search(&mut self) {
        self.panels.global.due = None;

        let root = self.editor.root().map(Path::to_path_buf);
        if root.is_none() {
            self.panels.global.replace_open = false;
        }
        let query = self.global_query();

        // 有未保存修改的文档按内存中的内容搜索。
        let dirty = if query.file_names {
            Vec::new()
        } else {
            self.dirty_ropes()
        };

        let proxy = self.link.proxy.clone();
        let wake = move || {
            if let Some(proxy) = &proxy {
                let _ = proxy.send_event(BackgroundJob::Searched.into());
            }
        };

        let notebook = self.notebook_sidebar();
        if let Some(root) = root {
            (self.panels.global.engine).set_extra_folders(self.extra_folders());
            self.panels.global.engine.start(&root, &query, dirty, wake);
        } else {
            let docs = self
                .editor
                .documents
                .iter()
                .filter_map(|doc| {
                    if !doc.holds_file_text() || doc.is_pending() {
                        return None;
                    }
                    let rope = doc.text().rope()?.clone();
                    Some((doc.id, doc.path.clone(), doc.name().into_owned(), rope))
                })
                .collect();
            self.panels
                .global
                .engine
                .start_open_documents(&query, docs, wake);
        }
        self.panels.global.notebook_cards = notebook;
        self.panels.global.expanded_files.clear();
        self.panels.global.scroll = 0.0;
        self.panels.global.selected = None;
        self.panels.global.rebuild_rows();
        self.request_redraw();
    }

    /// 文件被改名、移动或删除之后调用，有结果时按当前条件重新搜索一遍。
    ///
    /// 结果中仍记录着旧路径：点击会打开不存在的文件，替换也会作用到旧路径上。
    pub(in crate::app) fn files_changed_under_results(&mut self) {
        if self.panels.global.engine.query().is_some() {
            self.run_global_search();
        }
    }

    /// 处理后台搜索的进展：有新结果时重新生成结果行并重绘。
    ///
    /// 后台重新搜索一批文件后，选中的那一处可能已经不在结果中：改为选中原位置上的行，与替换、
    /// 移除结果之后相同（见 [`Self::after_results_changed`]）。
    pub(in crate::app) fn poll_global(&mut self) {
        let selected = self.panels.global.selected_row();
        if self.panels.global.engine.poll() {
            self.panels.global.sync_rows();
            if let Some(index) = selected
                && self.panels.global.selected_row().is_none()
            {
                self.after_results_changed(index);
            }
            self.clamp_results_scroll();
            self.request_redraw();
        }
    }

    /// 笔记列表的标题和匹配行高度不同，所有操作都使用排版后的总高度。
    pub(crate) fn results_viewport(&self) -> crate::ui::ScrollViewport {
        let state = &self.panels.global;
        crate::ui::ScrollViewport::new(
            self.panel_parts().results,
            state.content_height,
            state.scroll,
        )
    }

    pub(in crate::app) fn results_max_scroll(&self) -> f32 {
        self.results_viewport().metrics().max_offset()
    }

    fn clamp_results_scroll(&mut self) {
        self.panels.global.scroll = self.results_viewport().metrics().offset;
    }

    /// 返回窗口纵坐标 `y`（逻辑像素）处的结果行序号；没有对应的行时返回 `None`。
    pub(in crate::app) fn result_row_at(&self, y: f32) -> Option<usize> {
        let view = self.results_viewport();
        let y_in = view.content_y(y);
        if y_in < 0.0 {
            return None;
        }
        let layout = &self.panels.global.row_layout;
        if !layout.is_empty() {
            let pos = layout.partition_point(|&(top, _)| top <= y_in);
            let index = pos.checked_sub(1)?;
            let (top, h) = layout[index];
            return (y_in < top + h).then_some(index);
        }
        view.row_at(y, TREE_ROW, self.panels.global.rows().len())
    }

    /// 返回第 `index` 个结果行的「替换」（替换行展开时才有）和「从结果中移除」按钮：写全名的
    /// 那一行在全名之后，其余在行的右端。
    pub(crate) fn result_actions(&self, index: usize) -> (Option<Rect>, Rect) {
        match self.panels.global.overflow {
            Some(overflow) if overflow.index == index => overflow.actions,
            _ => crate::layout::row_actions(
                self.result_row_rect(index),
                self.panels.global.replace_open,
            ),
        }
    }

    /// `y` 是否在写全名的结果行的高度内：该行覆盖在滚动条和分隔条之上。
    pub(in crate::app) fn over_result_overflow_row(&self, y: f32) -> bool {
        self.panel_shown()
            && (self.panels.global.overflow)
                .map(|o| self.result_row_rect(o.index))
                .is_some_and(|row| (row.y..row.bottom()).contains(&y))
    }

    /// (`x`, `y`) 是否在写全名的结果行伸出侧栏的那一段内。
    pub(in crate::app) fn in_result_overflow(&self, x: f32, y: f32) -> bool {
        self.panel_shown()
            && (self.panels.global.overflow)
                .and_then(|o| o.spill)
                .is_some_and(|r| r.contains(x, y))
    }

    /// 返回第 `index` 个结果行在窗口中的矩形。
    pub(crate) fn result_row_rect(&self, index: usize) -> Rect {
        let view = self.results_viewport();
        let (top, h) = self.panels.global.row_span(index);
        Rect::new(view.clip().x, view.screen_y(top), view.clip().w, h)
    }

    /// 滚动结果列表，使第 `index` 个结果行进入可见范围。
    fn scroll_result_into_view(&mut self, index: usize) {
        let h = self.panel_parts().results.h;
        let (y, row_h) = self.panels.global.row_span(index);
        let before = self.panels.global.scroll;
        self.panels.global.scroll = scroll_to_show(self.panels.global.scroll, y, y + row_h, h);
        self.clamp_results_scroll();
        self.glide_pane(ScrollTarget::Results, before);
    }

    /// 处理搜索面板上按钮 `button` 的点击。
    pub(in crate::app) fn press_panel_button(&mut self, button: PanelButton) {
        if self.notebook_sidebar() && matches!(button, PanelButton::Ignored | PanelButton::Details)
        {
            return;
        }
        let can_replace = self.editor.workspace.is_some();
        let g = &mut self.panels.global;

        match button {
            PanelButton::Tool(PanelTool::Refresh) => self.run_global_search(),
            PanelButton::Tool(PanelTool::Clear) => {
                g.engine.clear();
                g.query.remember();
                g.query.set_text("");
                g.rebuild_rows();
                g.selected = None;
                g.scroll = 0.0;
                g.due = None;
                self.focus = Focus::GlobalQuery;
            }
            PanelButton::Tool(PanelTool::CollapseAll) => {
                if g.all_collapsed() {
                    g.collapsed.clear();
                } else {
                    g.collapsed = g.engine.results.iter().map(|f| f.path.clone()).collect();
                }

                if let Some((_, m)) = &mut g.selected {
                    *m = None;
                }

                g.rebuild_rows();
                g.scroll = 0.0;
            }
            PanelButton::Scope { file_names } => {
                if g.file_names != file_names {
                    g.file_names = file_names;
                    if file_names {
                        g.replace_open = false;
                        self.focus = Focus::GlobalQuery;
                    }
                    self.global_changed(true);
                    self.relayout();
                }
            }
            PanelButton::Expand if can_replace && !g.file_names => {
                g.replace_open = !g.replace_open;
                self.focus = if g.replace_open {
                    Focus::GlobalReplace
                } else {
                    Focus::GlobalQuery
                };
            }
            PanelButton::Case => {
                g.case_sensitive = !g.case_sensitive;
                self.global_changed(true);
            }
            PanelButton::Word => {
                g.whole_word = !g.whole_word;
                self.global_changed(true);
            }
            PanelButton::Regex => {
                g.regex = !g.regex;
                self.global_changed(true);
            }
            PanelButton::Ignored => {
                g.include_ignored = !g.include_ignored;
                self.global_changed(true);
            }
            PanelButton::Details => {
                g.details_open = !g.details_open;

                if g.details_open {
                    self.focus = Focus::GlobalInclude;
                }
            }
            PanelButton::ReplaceAll => self.ask_replace_all(),
            PanelButton::Expand => {}
        }

        self.clamp_results_scroll();
        self.reset_blink();
        self.request_redraw();
    }

    /// 把第 `index` 个结果行从结果中移除（不改文件），用于全部替换前排除不想修改的位置。
    pub(in crate::app) fn dismiss_row(&mut self, index: usize) {
        let Some(&row) = self.panels.global.rows().get(index) else {
            return;
        };
        let path = self.panels.global.engine.results[row.file()].path.clone();

        match row {
            ResultRow::File(_) => self.panels.global.engine.remove_file(&path),
            ResultRow::Match(_, m) => self.panels.global.engine.remove_match(&path, m),
            ResultRow::More(..) => return,
        }

        self.after_results_changed(index);
    }

    /// 处理 `paths` 中的文件在磁盘上的变化（被其他程序修改或删除）。
    ///
    /// 只重新搜索结果中包含的文件，已删除的从结果中移除。不在结果中的文件（包括新建的文件
    /// 和内容改变后才匹配的文件）不处理，需要时由用户手动重新搜索。重新搜索在后台进行，搜完
    /// 由 [`Self::poll_global`] 更新结果列表；整体搜索进行中时不处理，规则见
    /// [`plinth_editor::ProjectSearch::refresh_files`]。
    pub(super) fn results_touched(&mut self, paths: &[PathBuf]) {
        // 切换分支时一次可能变化上千个文件，结果中也可能有上千个文件：用集合查找，避免逐对比较。
        let in_results: HashSet<&Path> = self
            .panels
            .global
            .engine
            .results
            .iter()
            .map(|f| f.path.as_path())
            .collect();
        let touched: Vec<PathBuf> = paths
            .iter()
            .filter(|p| in_results.contains(p.as_path()))
            .cloned()
            .collect();
        if touched.is_empty() {
            return;
        }
        let files: Vec<_> = touched
            .into_iter()
            .map(|path| {
                let rope = self.dirty_rope(&path);
                (path, rope)
            })
            .collect();
        self.panels.global.engine.refresh_files(files);
        self.request_redraw();
    }

    /// 结果行数变化之后：重新生成结果行，并选中原位置（序号 `index`，超出时取最后一行）上的行。
    fn after_results_changed(&mut self, index: usize) {
        self.panels.global.rebuild_rows();
        let rows = self.panels.global.rows().len();

        if rows == 0 {
            self.panels.global.selected = None;
        } else {
            self.panels.global.select_row(index.min(rows - 1));
        }

        self.clamp_results_scroll();
        self.request_redraw();
    }

    /// 处理对第 `index` 个结果行的单击：笔记卡片下文件行直接打开、「显示更多」展开全部匹配；
    /// 非笔记模式文件行折叠或展开。
    pub(in crate::app) fn click_result(&mut self, index: usize, double: bool) {
        self.focus = Focus::Results;
        self.panels.global.select_row(index);

        match self.panels.global.rows().get(index).copied() {
            Some(ResultRow::More(f, _)) => {
                let path = self.panels.global.engine.results[f].path.clone();
                self.panels.global.expanded_files.insert(path);
                self.panels.global.rebuild_rows();
                self.clamp_results_scroll();
            }
            Some(ResultRow::File(f))
                if self.notebook_sidebar()
                    || self.panels.global.file_names
                    || self.panels.global.engine.results[f].matches.is_empty() =>
            {
                self.open_result(index, ResultOpen::from_commit(double));
            }
            Some(ResultRow::File(f)) => {
                let path = &self.panels.global.engine.results[f].path;
                let collapse = !self.panels.global.collapsed.contains(path);
                self.set_result_collapsed(f, collapse);
            }
            Some(ResultRow::Match(..)) => self.open_result(index, ResultOpen::from_commit(double)),
            None => {}
        }

        self.request_redraw();
    }

    /// 打开第 `index` 个结果行所在的文件；是匹配行时选中该处并滚动到中间。
    ///
    /// [`ResultOpen::Preview`] 保持焦点在结果列表，启用了预览标签时复用同一个标签；
    /// [`ResultOpen::FocusEditor`] 在普通标签中打开并聚焦编辑区。
    pub(in crate::app) fn open_result(&mut self, index: usize, open: ResultOpen) {
        let keep = open == ResultOpen::FocusEditor;
        let focus_editor = keep;
        let Some(&row) = self.panels.global.rows().get(index) else {
            return;
        };
        let file = &self.panels.global.engine.results[row.file()];
        let open_document = file.open_document;
        let path = file.path.clone();
        let target = match row {
            ResultRow::Match(_, m) => file.matches.get(m).map(|m| (m.line, m.cols.clone())),
            ResultRow::File(_) | ResultRow::More(..) => None,
        };

        let then = move |app: &mut App| {
            let Some((line, cols)) = target else {
                return;
            };
            app.center_line(line);

            if let Some(doc) = app.editor.active() {
                let text = doc.text();
                let line = line.min(text.line_count().saturating_sub(1));
                let start = text.line_start(line);
                let len = text.line_len(line);
                // 跨行匹配的结尾超出所在行，因此结尾位置不按行长截断。
                let end = (start + cols.end).min(text.end_pos());
                app.select(start + cols.start.min(len), end);
            }
        };
        if let Some(id) = open_document {
            let Some(index) = self.editor.index_of(id) else {
                self.run_global_search();
                return;
            };
            self.activate_tab(index);
            then(self);
        } else if keep {
            self.open_path_then(&path, then);
        } else {
            self.preview_path_then(&path, then);
        }

        self.focus = if focus_editor {
            Focus::Editor
        } else {
            Focus::Results
        };
        self.request_redraw();
    }

    /// 第 `line` 行不在可见范围内时，滚动到使它位于中间。
    fn center_line(&mut self, line: usize) {
        self.scroll_to_line(line, 0.5, true);
    }

    /// 在结果列表中移动选中的行，`delta` 为移动的行数（正数向下，负数向上），到两端后绕回。
    ///
    /// `open` 为 `true` 时同时打开选中的匹配。
    pub(in crate::app) fn step_result(&mut self, delta: isize, open: bool) {
        let rows = self.panels.global.rows().len();

        if rows == 0 {
            return;
        }

        let index = match self.panels.global.selected_row() {
            Some(i) => (i as isize + delta).rem_euclid(rows as isize) as usize,
            None if delta < 0 => rows - 1,
            None => 0,
        };

        self.panels.global.select_row(index);
        self.scroll_result_into_view(index);

        if open && matches!(self.panels.global.rows()[index], ResultRow::Match(..)) {
            self.open_result(index, ResultOpen::Preview);
        }

        self.request_redraw();
    }

    /// 选中第 `index` 个结果行并滚动到可见；超出范围时停在最后一行，不绕回。
    ///
    /// 供 `Home`、`End`、`PageUp`、`PageDown` 使用，行为与文件树相同。
    pub(in crate::app) fn jump_result(&mut self, index: usize) {
        let rows = self.panels.global.rows().len();
        if rows == 0 {
            return;
        }
        let index = index.min(rows - 1);
        self.panels.global.select_row(index);
        self.scroll_result_into_view(index);
        self.request_redraw();
    }

    /// 返回结果列表翻一页移动的行数。
    ///
    /// 取可见整行数减一，使上一页的最后一行在翻页后仍然可见。
    pub(in crate::app) fn result_page(&self) -> usize {
        let row_h = if self.notebook_sidebar() {
            MATCH_ROW_H
        } else {
            TREE_ROW
        };
        let visible = (self.panel_parts().results.h / row_h).floor() as usize;
        visible.saturating_sub(1).max(1)
    }

    /// 跳到下一处匹配（`backwards` 为 `true` 时为上一处），跳过文件行与展开提示行（`F4` / `⇧F4`）。
    ///
    /// 已折叠的文件会先全部展开。
    pub(in crate::app) fn next_result(&mut self, backwards: bool) {
        if self.panels.global.engine.results.is_empty() {
            return;
        }

        // 已折叠的文件中的匹配也必须能跳到，因此先全部展开。
        if !self.panels.global.collapsed.is_empty() {
            self.panels.global.collapsed.clear();
            self.panels.global.rebuild_rows();
        }

        let delta = if backwards { -1 } else { 1 };
        self.step_result(delta, false);

        while matches!(
            self.panels
                .global
                .selected_row()
                .map(|i| self.panels.global.rows()[i]),
            Some(ResultRow::File(_) | ResultRow::More(..))
        ) {
            let before = self.panels.global.selected_row();
            self.step_result(delta, false);
            if self.panels.global.selected_row() == before {
                break;
            }
        }

        if let Some(index) = self.panels.global.selected_row() {
            self.open_result(index, ResultOpen::Preview);
        }
    }

    /// 输入框中的条件是否与当前结果不一致（条件已修改但尚未搜索）。
    fn global_stale(&self) -> bool {
        let g = &self.panels.global;
        g.due.is_some() || g.engine.query() != Some(&self.global_query())
    }

    /// 处理查找输入框中的 `↩` / `⇧↩`：跳到下一处、上一处，焦点留在输入框。
    ///
    /// 条件改了还没有搜索时，先搜索。
    pub(in crate::app) fn step_from_field(&mut self, backwards: bool) {
        if self.global_stale() {
            self.run_global_search();
            return;
        }

        let focus = self.focus;
        self.next_result(backwards);
        self.focus = focus;
    }

    /// 处理替换输入框中的 `↩`：选中的是一处匹配时替换它并跳到下一处；没有选中匹配时只选中下一处，
    /// 再次执行才替换，使用户先看到再替换。
    ///
    /// 焦点留在替换输入框。
    pub(in crate::app) fn replace_from_field(&mut self) {
        if self.global_stale() {
            self.run_global_search();
            return;
        }

        let focus = self.focus;
        let selected = self.panels.global.selected_row();

        match selected.map(|i| (i, self.panels.global.rows()[i])) {
            Some((index, ResultRow::Match(..))) => {
                self.replace_row(index);

                // 替换后原位置上是下一处匹配；该文件的匹配都已替换时，
                // 原位置可能是下一个文件的文件行。
                match self.panels.global.selected_row() {
                    Some(i) if matches!(self.panels.global.rows()[i], ResultRow::Match(..)) => {
                        self.open_result(i, ResultOpen::Preview);
                    }
                    Some(_) => self.next_result(false),
                    None => {}
                }
            }
            _ => self.next_result(false),
        }

        self.focus = focus;
    }

    /// 执行结果行菜单里的命令 `command`：作用于文件 `path` 的文件行（`m` 为 `None`），或其中
    /// 第 `m` 处匹配。
    ///
    /// 弹出菜单以后结果变了、这一行已经不在时什么也不做。
    pub(in crate::app) fn run_search_result_command(
        &mut self,
        command: MenuCommand,
        path: PathBuf,
        m: Option<usize>,
    ) {
        self.panels.global.selected = Some((path.clone(), m));
        let Some(index) = self.panels.global.selected_row() else {
            return;
        };
        match command {
            MenuCommand::OpenFiles => self.open_result(index, ResultOpen::FocusEditor),
            MenuCommand::CopyPath | MenuCommand::CopyRelativePath => {
                self.copy_path(&path, command == MenuCommand::CopyRelativePath);
            }
            MenuCommand::RevealInTree => {
                self.show_files();
                self.reveal_path(&path);
            }
            MenuCommand::Copy => self.copy_result_line(index),
            MenuCommand::ReplaceResult(_) => self.replace_row(index),
            MenuCommand::DismissResult => self.dismiss_row(index),
            _ => {}
        }
    }

    /// 把第 `index` 个结果行（匹配行）所在那一行的文字复制到剪贴板，不带行尾。
    ///
    /// 预览去掉了行首空白、可能截去两端，所以取原文：文件打开着时取文档里的（可能还没保存），
    /// 否则读磁盘上的文件；都取不到（超大文件、刚被删掉）时才用预览。
    fn copy_result_line(&mut self, index: usize) {
        let Some(&ResultRow::Match(f, m)) = self.panels.global.rows().get(index) else {
            return;
        };
        let file = &self.panels.global.engine.results[f];
        let found = &file.matches[m];
        let text = file
            .open_document
            .and_then(|id| {
                let text = self.editor.document(id)?.text().line_content(found.line);
                Some(text.slice().to_string())
            })
            .or_else(|| self.line_text(&file.path, found.line))
            .unwrap_or_else(|| found.preview.clone());
        self.set_clipboard(text, false);
        self.flash(t!("workspace-search-line-copied"));
    }

    /// 返回文件 `path` 第 `line` 行（从 0 起）的文字，不带行尾；见 [`Self::copy_result_line`]。
    fn line_text(&self, path: &Path, line: usize) -> Option<String> {
        let docs = &self.editor.documents;
        if let Some(doc) = docs
            .iter()
            .find(|d| d.path.as_deref() == Some(path) && !d.is_pending())
        {
            let rope = doc.text().rope()?;
            return (line < rope.len_lines()).then(|| line_slice(rope, line).to_string());
        }
        let bytes = plinth_backend::fs::read(path).ok()?;
        let (text, _) = plinth_editor::encoding::decode_unknown(&bytes);
        text.lines().nth(line).map(str::to_owned)
    }

    /// 处理第 `index` 个结果行上悬停时出现的按钮 `action` 的点击。
    pub(in crate::app) fn press_row_action(&mut self, index: usize, action: RowAction) {
        match action {
            RowAction::Replace => self.replace_row(index),
            RowAction::Dismiss => self.dismiss_row(index),
        }
    }

    /// 返回侧栏中可依次用 `Tab` 切换的焦点：输入框，以及有结果时的结果列表。
    fn panel_fields(&self) -> Vec<Focus> {
        let g = &self.panels.global;
        let mut fields = vec![Focus::GlobalQuery];

        if g.replace_open {
            fields.push(Focus::GlobalReplace);
        }

        if g.details_open {
            fields.extend([Focus::GlobalInclude, Focus::GlobalExclude]);
        }

        if !g.rows().is_empty() {
            fields.push(Focus::Results);
        }

        fields
    }

    /// 处理 `Tab` / `⇧Tab`：在面板的输入框和结果列表之间切换焦点。
    pub(in crate::app) fn cycle_panel_focus(&mut self, backwards: bool) {
        let fields = self.panel_fields();
        let at = fields.iter().position(|&f| f == self.focus).unwrap_or(0);
        let n = fields.len() as isize;
        let next = (at as isize + if backwards { -1 } else { 1 }).rem_euclid(n);
        self.focus = fields[next as usize];

        if self.focus == Focus::Results && self.panels.global.selected.is_none() {
            self.panels.global.select_row(0);
        }

        self.ime.field_preedit.clear();
        self.reset_blink();
        self.request_redraw();
    }
}
