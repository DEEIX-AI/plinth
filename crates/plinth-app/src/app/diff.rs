//! 并排差异标签的几何、命中区与交互。
//!
//! 负责标题栏按钮、折叠的未改动段、上一处与下一处改动之间的跳转，以及把左侧的一段内容
//! 替换到右侧。绘制由 `view` 子模块完成；可点击区域在绘制时记录到 `DiffState::hits`，
//! 悬停与点击均据此判定目标。
//!
//! 右侧对应工作区文件时可直接编辑：右侧即编辑器中该文件的文档，光标、选区与撤销记录都属于该
//! 文档。在右侧点击放置光标后，按键与编辑命令转给该文档执行；文件未打开时先在后台打开一个
//! 标签，执行后重新比较。左侧（`HEAD`）只读。

mod edit;
mod files;
mod find;
mod fold;
mod pointer;

use crate::app::scroll::set_scroll_line;
use std::path::Path;

use plinth_core::{Lines, Selection, movement};
use std::sync::mpsc::{Receiver, Sender, channel};

use plinth_editor::background;
use plinth_editor::diff_view::{Compared, DiffView, LEFT, RIGHT, ReadSelection, SideRow};
use plinth_editor::{DocumentId, FoldCommand};
use plinth_i18n::t;
use plinth_render::Rect;
use winit::keyboard::{Key, NamedKey};

use super::animation::{Clock, FOLD_ANIMATION};
use super::{App, BackgroundJob, ConflictAction, Focus, ScrollArea, sticky_limit};
use crate::keymap::Action;
use crate::layout::{Scrollbar, hscrollbar_thumb};
use crate::theme::SCROLLBAR_HIT;

/// 差异标签顶部标题栏的高度（逻辑像素）；标题栏包含两侧的标题，右端为统计和按钮。
pub(crate) const DIFF_HEADER: f32 = 36.0;
/// 只有很窄的分栏才将三个文字按钮纵向排列，绘制与滚动共用这一边界。
pub(crate) const REVIEW_ROW_WIDTH: f32 = 320.0;
/// 两侧行号之间连接改动的连接带宽度（逻辑像素）。
const DIFF_RIBBON: f32 = 48.0;
/// 行号左右各留的空白（逻辑像素）。
pub(crate) const DIFF_GUTTER_PAD: f32 = 10.0;
/// 单栏时加减号列的宽度（字符宽度的倍数）：一个字符宽度加少量间距。
const DIFF_SIGN_CELLS: f32 = 1.5;
/// 文字和文字区边缘之间的空白（逻辑像素）。
pub(crate) const DIFF_TEXT_PAD: f32 = 10.0;

/// 一段改动的种类，决定改动的颜色。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HunkKind {
    /// 只在右侧有行。
    Added,
    /// 只在左侧有行。
    Deleted,
    /// 两侧都有行。
    Modified,
}

impl HunkKind {
    /// 返回 `hunk` 的种类。
    pub(crate) fn of(hunk: &plinth_core::diff::LineHunk) -> HunkKind {
        match (hunk.old.is_empty(), hunk.new.is_empty()) {
            (true, _) => HunkKind::Added,
            (_, true) => HunkKind::Deleted,
            _ => HunkKind::Modified,
        }
    }
}

/// 正在淡出的替换颜色。
#[derive(Debug, Clone)]
#[allow(dead_code, reason = "retained for cross-platform or future callers")]
pub(crate) struct DiffFade;

/// 同步重新比较的右侧行数上限（行）；超过时在后台比较。
///
/// 取自调参：debug 构建中实测 2000 行的比较约 4 ms；文档更大时若每次按键都同步比较，
/// 连续输入会明显滞后。
const REDIFF_IN_PLACE: usize = 3000;

/// 后台重新比较的一次结果。
pub(crate) struct Rediffed {
    /// 所属的差异标签。
    id: DocumentId,
    /// 比较时的左侧；采用结果前据此确认左侧未变。
    old: ropey::Rope,
    /// 比较时的右侧，即工作区文件当时的内容。
    new: ropey::Rope,
    /// 比较时右侧文档的版本号（`revision`），用于丢弃过时的结果。
    revision: u64,
    /// 两侧的比较结果。
    compared: Compared,
}

/// 后台重新比较的状态。
pub(crate) struct RediffState {
    /// 正在后台比较的差异标签。
    running: std::collections::HashSet<DocumentId>,
    /// 后台比较结果的通道：发送端交给工作线程，接收端由界面线程轮询。
    results: (Sender<Rediffed>, Receiver<Rediffed>),
}

impl Default for RediffState {
    fn default() -> Self {
        RediffState {
            running: Default::default(),
            results: channel(),
        }
    }
}

/// 点击和后台回执均绑定到绘制时的比较页。刷新会保留标签标识，但会改变修订号。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReviewTab {
    /// 比较页的文档标识。
    pub id: DocumentId,
    /// 生成本页的修订号。
    pub revision: u64,
}

/// 差异标签中的可点击目标。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffTarget {
    /// 在冲突比较页选择整篇处理方式，或重新比较。
    Resolve(ReviewTab, ConflictAction),
    /// 关闭比较页，原稿保持原状。
    Later(ReviewTab),
    /// 上一处改动。
    Previous,
    /// 下一处改动。
    Next,
    /// 切换单栏显示和并排显示。
    Layout,
    /// 折叠或展开所有未改动的长段。
    Collapse,
    /// 折叠的一段，参数为未改动段的序号；点击后展开。
    Fold(usize),
    /// 已展开的一段未改动内容的收起标记，参数为未改动段的序号；点击后重新折叠。
    Refold(usize),
    /// 固定在顶部的块头：（侧，行号）。点击后光标放到该行，该行滚到其外层的固定行之下。
    Sticky(usize, usize),
}

/// 差异中点击、拖选的单位：单击按字，双击按词，三击（或点击行号）按行。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SelectUnit {
    Char,
    Word,
    Line,
}

impl SelectUnit {
    /// 返回连击 `count` 次对应的单位。
    fn of(count: u8) -> SelectUnit {
        match count {
            2 => SelectUnit::Word,
            3 => SelectUnit::Line,
            _ => SelectUnit::Char,
        }
    }

    /// 返回 `pos` 处按该单位选中的范围（起点，终点）。
    fn around(self, text: &impl Lines, pos: usize) -> (usize, usize) {
        match self {
            SelectUnit::Char => (pos, pos),
            SelectUnit::Word => movement::word_at(text, pos),
            SelectUnit::Line => {
                let span = text.line_span(text.pos_to_line_col(pos).0);
                (span.start, span.end)
            }
        }
    }

    /// 返回从按下时选中的 `origin` 拖到 `pos` 后的（锚点，光标）。
    ///
    /// 向前拖动时锚点位于 `origin` 的末尾。按下时选中的词、行始终完整保留，
    /// 鼠标在该范围内小幅移动时选区也不会缩小。
    fn extend(self, text: &impl Lines, origin: (usize, usize), pos: usize) -> (usize, usize) {
        let (from, to) = self.around(text, pos);
        if from < origin.0 {
            (origin.1, from)
        } else {
            (origin.0, to.max(origin.1))
        }
    }
}

/// 右侧显示行上的一点，对应右侧文档的标签下标、行号与显示列。
struct DiffSpot {
    /// 右侧文档在 `documents` 中的下标。
    source: usize,
    /// 右侧文档中的行号（从 0 起）。
    line: usize,
    /// 显示列（从 0 起），制表符按当前 Tab 宽度展开。
    cell: usize,
    /// 是否位于最后一行下方。
    past_end: bool,
}

/// 差异的一侧在屏幕上的位置。
///
/// 左侧为文字在左、行号在右，右侧为行号在左、文字在右，两侧的行号都紧邻中间的连接带。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct DiffPane {
    /// 该侧的整体区域（文字与行号，左侧还包括「»」列）。
    pub rect: Rect,
    /// 行号栏。
    pub gutter: Rect,
    /// 行号右端的横坐标（逻辑像素），行号据此右对齐。
    pub number_end: f32,
    /// 文字区。
    pub text: Rect,
}

/// 差异标签的几何。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct DiffParts {
    /// 顶部的标题栏：两侧的标题各自与文字区对齐，右端依次为当前改动序号、增删行数、
    /// 上一处、下一处和折叠开关。
    pub header: Rect,
    /// 标题栏下方显示行的区域。
    pub body: Rect,
    /// 左侧（修改前）和右侧（修改后）。
    pub panes: [DiffPane; 2],
    /// 两侧行号之间连接改动的连接带。
    pub ribbon: Rect,
    /// 单栏时加减号的列；并排时为空。
    pub signs: Rect,
}

/// 差异标签中一段未改动内容展开或折叠的过渡。
///
/// 过渡期间差异保持该段展开的排版：该段的行自上而下逐行露出，其后的行向上收起尚未露出的高度。
/// 折叠在过渡结束时才写入差异（见 [`App::finish_diff_fold`]）。
#[derive(Debug, Clone)]
pub(crate) struct DiffFoldMotion {
    /// 过渡所属的文档。
    pub doc: DocumentId,
    /// 未改动内容的段号。
    pub gap: usize,
    /// 展开状态下，该段折叠后隐藏的行在左侧、右侧占用的显示行；两侧行数相同。
    pub rows: [std::ops::Range<usize>; 2],
    /// 是否为展开；`false` 表示折叠。
    pub expanding: bool,
    /// 过渡开始时的滚动位置（显示行）；滚动位置改变后过渡不再绘制。
    pub scroll: f64,
    /// 过渡的时钟。
    pub clock: Clock,
}

impl DiffFoldMotion {
    /// 返回该段尚未露出的高度（逻辑像素），其后的行向上收起相应高度。
    ///
    /// 折叠状态下该段显示为一行，因此完全折叠时保留一行的高度。
    pub(crate) fn hidden(&self, line_height: f32) -> f32 {
        let progress = self.clock.progress();
        let reveal = if self.expanding {
            progress
        } else {
            1.0 - progress
        };
        (1.0 - reveal) * self.rows[RIGHT].len().saturating_sub(1) as f32 * line_height
    }
}

impl App {
    /// 处理差异标签中 `target` 的点击。
    pub(super) fn press_diff(&mut self, target: DiffTarget) {
        match target {
            DiffTarget::Resolve(tab, action) => self.resolve_comparison(tab, action),
            DiffTarget::Later(tab) => self.leave_comparison(tab),
            DiffTarget::Previous => self.jump_difference(false),
            DiffTarget::Next => self.jump_difference(true),
            DiffTarget::Layout => self.settings_toggle(crate::layout::Setting::DiffInline),
            DiffTarget::Collapse => self.refold_diff(|view, row| {
                let on = !view.collapses();
                view.set_collapse(on, row)
            }),
            DiffTarget::Fold(gap) => {
                self.finish_diff_fold(true);
                if let Some(view) = self.editor.active_mut().and_then(|d| d.diff.as_deref_mut()) {
                    view.expand(gap);
                }
                self.clamp_scroll();
                self.start_diff_fold(gap, true);
            }
            DiffTarget::Refold(gap) => {
                self.finish_diff_fold(true);
                // 有过渡时折叠在过渡结束后写入；没有时立即折叠。
                if !self.start_diff_fold(gap, false) {
                    self.refold_diff(|view, row| view.fold(gap, row));
                }
            }
            DiffTarget::Sticky(side, line) => self.click_diff_sticky(side, line),
        }
        self.request_redraw();
    }

    /// 处理固定行上的点击：光标放到该行上点击处的列，并滚动使该行位于固定行之下（行为同
    /// 编辑区的固定行）。
    ///
    /// 右侧是工作区文件时光标放在右侧文档中，否则在该侧选中这一位置（只读）。
    fn click_diff_sticky(&mut self, side: usize, line: usize) {
        let max = self.max_scroll_line();
        let x = self.pointer.mouse.0;
        let Some(index) = self.editor.active else {
            return;
        };
        let depth = self.diff_sticky_depth(index, side, line);
        let Some(view) = self.editor.documents[index].diff.as_deref() else {
            return;
        };
        let row = view.row_of(side, line);
        let cell = self.diff_cell_at(view, side, row, x);
        let source = view
            .new
            .path
            .clone()
            .filter(|_| side == RIGHT)
            .and_then(|path| self.diff_source(&path, true));
        if let Some(source) = source {
            let tab_width = self.editor.active_tab_width();
            let doc = &mut self.editor.documents[source];
            let col = doc.cell_to_col(line, cell, tab_width);
            let pos = doc.text().line_col_to_pos(line, col);
            doc.collapse_selections();
            doc.selection = Selection::point(pos);
            doc.goal_cell = None;
        }
        let read = source
            .is_none()
            .then(|| self.diff_read_pos(side, line, cell))
            .flatten();
        let doc = &mut self.editor.documents[index];
        let Some(view) = doc.diff.as_deref_mut() else {
            return;
        };
        view.editing = source.is_some();
        view.read_selection = read.map(|pos| ReadSelection {
            side,
            range: (pos, pos),
        });
        let parts = diff_parts(self.layout.editor, view, self.metrics.cell);
        let visible = f64::from(parts.body.h / self.fonts.line_height);
        let row = row as f64;
        let top = if view.is_unified() {
            view.pos_of(side, row) - depth
        } else {
            view.pos_of_top(side, (row - depth).max(0.0), visible)
        };
        let before = doc.scroll_line;
        set_scroll_line(doc, top.clamp(0.0, max.max(0.0)));
        self.focus = Focus::Editor;
        self.glide_scroll(before);
        self.reset_blink();
    }

    /// 返回第 `side` 侧第 `line` 行显示在固定行下方时，顶部固定区域的高度（显示行）。
    ///
    /// 光标或查找到的匹配移到该行时，滚动需要再让出这些行；折叠了未改动内容或关闭了粘滞
    /// 滚动时为 0。高度按目标行计算，不依赖当前画面。并排时固定区域横贯两侧，高度取较深的
    /// 一侧：另一侧取与该行显示在同一高度的行。
    fn diff_sticky_depth(&mut self, index: usize, side: usize, line: usize) -> f64 {
        if self.config.sticky_scroll == Some(false) {
            return 0.0;
        }
        let tab_width = self.editor.tab_width;
        let lh = self.fonts.line_height;
        let editor = self.layout.editor;
        let cell = self.metrics.cell;
        let Some(view) = self.editor.documents[index].diff.as_deref_mut() else {
            return 0.0;
        };
        if view.collapses() {
            return 0.0;
        }
        let body = diff_parts(editor, view, cell).body.h / lh;
        let max = sticky_limit(body as usize);
        let own = view.side_mut(side).scope_depth(line, tab_width).min(max);
        if view.is_unified() {
            return own as f64;
        }
        let other = if side == LEFT { RIGHT } else { LEFT };
        let visible = f64::from(body);
        let row = view.row_of(side, line) as f64 - own as f64;
        let top = view.side_scroll(other, view.pos_of_top(side, row.max(0.0), visible), visible);
        let beside = view.line_at(other, (top + own as f64).floor() as usize);
        let deeper = beside.map_or(0, |l| view.side_mut(other).scope_depth(l, tab_width));
        own.max(deeper.min(max)) as f64
    }

    /// 返回右侧对应的文档下标；未打开且 `open` 为 `true` 时就地打开，但不切换当前标签。
    fn diff_source(&mut self, path: &Path, open: bool) -> Option<usize> {
        let found = self
            .editor
            .documents
            .iter()
            .position(|d| d.path.as_deref() == Some(path));
        if let Some(index) = found {
            // 右侧随文档编辑，尚未读取的文档需要先读取。
            self.editor.load(index);
            return Some(index);
        }
        if !open {
            return None;
        }
        let active = self.editor.active;
        // 右侧随文档编辑，需要立即有内容，因此就地读取。
        let index = self.editor.open(path);
        self.editor.active = active;
        self.editor.documents[index]
            .text_editable()
            .then_some(index)
    }

    /// 使差异标签 `index` 的右侧与编辑器中的文档同步。
    ///
    /// 文档发生变化（在差异中编辑、在文件的标签中编辑、撤销）时重新比较。
    pub(crate) fn sync_diff_source(&mut self, index: usize) {
        self.sync_diff(index, false);
    }

    /// 同步差异标签 `index` 的右侧，`now` 为 `true` 时无论文件大小都同步比较。
    ///
    /// 「»」替换完成后需要立即定位，因此要求结果立即可用。
    fn sync_diff(&mut self, index: usize, now: bool) {
        let Some(path) = self
            .editor
            .documents
            .get(index)
            .and_then(|d| d.diff.as_deref())
            .and_then(|v| v.new.path.clone())
        else {
            return;
        };
        let Some(source) = self.diff_source(&path, false) else {
            return;
        };
        let source = &self.editor.documents[source];
        let revision = source.revision;
        let Some(rope) = source.text().rope().cloned() else {
            return;
        };
        let id = self.editor.documents[index].id;
        let Some(view) = self.editor.documents[index].diff.as_deref_mut() else {
            return;
        };
        if view.source == Some(revision) {
            return;
        }
        // 不超过 `REDIFF_IN_PLACE` 行的文档同步比较；更大的文档在后台比较，同一标签同一时刻
        // 只比较一次，完成后若文档再次变化则重新比较，连续输入时任务不排队。
        let Some(proxy) = self
            .link
            .proxy
            .clone()
            .filter(|_| !now && rope.len_lines() > REDIFF_IN_PLACE)
        else {
            view.set_new_text(rope);
            view.source = Some(revision);
            return;
        };
        if !self.diff.rediff.running.insert(id) {
            return;
        }
        let old = view.old.text.clone();
        let sender = self.diff.rediff.results.0.clone();
        background::spawn(move || {
            let compared = Compared::new(&old, &rope);
            let _ = sender.send(Rediffed {
                id,
                old,
                new: rope,
                revision,
                compared,
            });
            let _ = proxy.send_event(BackgroundJob::Rediffed.into());
        });
    }

    /// 接收后台重新比较的结果并应用到差异标签。
    ///
    /// 文档在比较期间再次变化时，下一帧重新比较。
    pub(super) fn poll_rediffs(&mut self) {
        while let Ok(done) = self.diff.rediff.results.1.try_recv() {
            self.diff.rediff.running.remove(&done.id);
            let Some(view) = self
                .editor
                .document_mut(done.id)
                .and_then(|d| d.diff.as_deref_mut())
            else {
                continue;
            };
            // 比较期间左侧已变化（标签内容被替换），或已应用更新的结果时，丢弃该结果。
            if view.source.is_some_and(|s| s >= done.revision) || view.old.text != done.old {
                continue;
            }
            view.apply(done.new, done.compared);
            view.source = Some(done.revision);
            self.clamp_scroll();
            self.request_redraw();
        }
    }

    /// 光标在差异右侧时由右侧文档执行 `f`（按键、编辑命令），执行后重新比较并滚动到光标处。
    ///
    /// 光标不在右侧时返回 `None`，不做任何改动。
    fn in_diff_source<R>(&mut self, f: impl FnOnce(&mut App) -> R) -> Option<R> {
        let index = self.editor.active?;
        let view = self.editor.documents[index].diff.as_deref()?;
        if !view.editing {
            return None;
        }
        let id = self.editor.documents[index].id;
        let path = view.new.path.clone()?;
        let source = self.diff_source(&path, true)?;
        // 编辑后光标不一定仍在跳转到的那一段，因此清除当前段标记。
        if let Some(view) = self.editor.documents[index].diff.as_deref_mut() {
            view.focus = None;
        }
        self.editor.active = Some(source);
        let result = f(self);
        // `f` 可能关闭了标签：按标识找回差异标签。
        if let Some(index) = self.editor.index_of(id) {
            self.editor.active = Some(index);
            self.relayout();
            self.sync_diff_source(index);
            self.diff_caret_visible(index);
        }
        self.reset_blink();
        self.request_redraw();
        Some(result)
    }

    /// 使当前差异标签按设置和文字区宽度自动换行，视图停留在原先的内容上。
    ///
    /// 当前标签不是差异时返回 `false`。整篇断行的耗时与行数成正比：宽度逐帧变化时沿用已有的宽度，
    /// 变化结束后再断行一次。
    pub(in crate::app) fn sync_diff_wrap(&mut self) -> bool {
        let wrap = self.config.word_wrap == Some(true);
        let tab_width = self.editor.active_tab_width();
        let resizing = self.text_width_changing();
        let (editor, cell) = (self.layout.editor, self.metrics.cell);
        let line_height = self.fonts.line_height;
        let Some(doc) = self.editor.active_mut() else {
            return false;
        };
        let Some(view) = doc.diff.as_deref_mut() else {
            return false;
        };
        if resizing && wrap && view.is_wrapping() {
            return true;
        }
        let parts = diff_parts(editor, view, cell);
        let text_w = parts.panes[LEFT].text.w.min(parts.panes[RIGHT].text.w);
        let cols = ((text_w - 2.0 * DIFF_TEXT_PAD) / cell).floor().max(1.0) as usize;

        // 按屏幕上右侧最上方的显示行定位：两侧在视图中线对齐，该行不一定是由滚动位置换算出的行。
        let visible = f64::from(parts.body.h / line_height);
        let row = view.side_scroll(RIGHT, doc.scroll_line.max(0.0), visible);
        let (top, part) = match view.rows[RIGHT].get(row.floor() as usize) {
            Some(SideRow::Line { line, part, .. }) => (*line, *part),
            Some(SideRow::Fold { lines, .. }) => (lines.start, 0),
            None => (usize::MAX, 0),
        };
        if view.set_wrap(wrap.then_some((cols, tab_width))) {
            let part = part.min(view.breaks(RIGHT, top).rows().saturating_sub(1));
            let first = view.row_of_new(top) + part;
            let row = view.pos_of_top(RIGHT, first as f64 + row.fract(), visible);
            let wrapping = view.is_wrapping();
            set_scroll_line(doc, row);
            if wrapping {
                doc.scroll_x = 0.0;
            }
            self.clamp_scroll();
            self.request_redraw();
        }
        true
    }

    /// 使右侧光标可见：所在行被折叠时先展开，之后滚动到视口内。
    fn diff_caret_visible(&mut self, index: usize) {
        let Some(line) = self.diff_caret_line(index) else {
            return;
        };
        let tab_width = self.editor.active_tab_width();
        let path = self.editor.documents[index]
            .diff
            .as_deref()
            .and_then(|v| v.new.path.clone());
        let (caret_col, caret_cell) = path
            .and_then(|p| self.diff_source(&p, false))
            .map(|s| {
                let doc = &self.editor.documents[s];
                let (line, col) = doc.text().pos_to_line_col(doc.selection.head);
                (col, doc.col_to_cell(line, col, tab_width))
            })
            .unwrap_or((0, 0));
        self.diff_scroll_to(index, RIGHT, (line, caret_col), caret_cell);
    }

    /// 滚动标签 `index` 中的差异，使第 `side` 侧（行，列）处的光标可见；所在行被折叠时先
    /// 展开。`caret_cell` 是光标所在的显示列。
    fn diff_scroll_to(
        &mut self,
        index: usize,
        side: usize,
        (line, caret_col): (usize, usize),
        caret_cell: usize,
    ) {
        let visible = self.visible_lines().saturating_sub(2).max(1);
        let cell = self.metrics.cell;
        let sticky = self.diff_sticky_depth(index, side, line);
        let (width, pane_height) = {
            let Some(view) = self.editor.documents[index].diff.as_deref() else {
                return;
            };
            let parts = diff_parts(self.layout.editor, view, cell);
            (
                parts.panes[side].text.w - DIFF_TEXT_PAD,
                f64::from(parts.body.h / self.fonts.line_height),
            )
        };
        let doc = &mut self.editor.documents[index];
        let Some(view) = doc.diff.as_deref_mut() else {
            return;
        };
        view.reveal_line(side, line);
        // 按滚动位置比较：另一侧较长的改动中本侧不前进，按本侧的行数比较会产生偏差。光标所在
        // 行的外层块固定在顶部时，光标需要位于这些固定行之下。
        let row = view.row_of_col(side, line, caret_col) as f64;
        let at = view.pos_of(side, row);
        let covered = sticky > 0.0
            && if view.is_unified() {
                at < doc.scroll_line + sticky
            } else {
                row < view.side_scroll(side, doc.scroll_line, pane_height) + sticky
            };
        let wrapping = view.is_wrapping();
        if covered {
            let row = if view.is_unified() {
                (at - sticky).max(0.0)
            } else {
                view.pos_of_top(side, (row - sticky).max(0.0), pane_height)
            };
            set_scroll_line(doc, row);
        } else if at < doc.scroll_line {
            set_scroll_line(doc, at);
        } else if at >= doc.scroll_line + visible as f64 {
            set_scroll_line(doc, at - visible as f64 + 1.0);
        }
        let x = if wrapping {
            doc.scroll_x
        } else {
            caret_cell as f32 * cell
        };
        if x < doc.scroll_x {
            doc.scroll_x = (x - cell * 4.0).max(0.0);
        } else if x > doc.scroll_x + width - cell * 2.0 {
            doc.scroll_x = x - width + cell * 6.0;
        }
        self.clamp_scroll();
    }

    /// 在差异标签中执行查找 `f`，查找范围是右侧的工作区文件。
    ///
    /// 查找转给右侧文档执行，光标放到右侧，跳到的匹配即右侧的选区，差异随之滚动。
    ///
    /// 右侧不可编辑时（文件已删除，或比较的不是 Git 差异）返回 `None` 且不做任何改动。
    pub(super) fn in_diff_search<R>(&mut self, f: impl FnOnce(&mut App) -> R) -> Option<R> {
        let view = self.editor.active_mut()?.diff.as_deref_mut()?;
        view.new.path.as_ref()?;
        view.editing = true;
        view.read_selection = None;
        self.in_diff_source(f)
    }

    /// 当前标签是否为差异。
    pub(super) fn diff_active(&self) -> bool {
        self.editor.active().is_some_and(|d| d.diff.is_some())
    }

    /// 只遍历当前比较页实际显示的操作。确认时仍由点击入口复核版本。
    pub(super) fn review_key(&mut self, key: &Key, repeat: bool) -> bool {
        let Some(doc) = self.editor.active() else {
            return false;
        };
        if !matches!(key, Key::Named(NamedKey::Tab | NamedKey::Enter))
            || doc.diff.as_ref().is_none_or(|view| view.conflict.is_none())
        {
            return false;
        }
        let tab = ReviewTab {
            id: doc.id,
            revision: doc.revision,
        };
        let mut actions = self.hits.diff.entries().filter_map(|(_, &target)| {
            matches!(target, DiffTarget::Resolve(t, _) if t == tab).then_some(target)
        });
        let previous = self.diff.review_focus.take();
        if *key == Key::Named(NamedKey::Tab) {
            let mut choices: Vec<_> = actions.collect();
            if self.pointer.modifiers.shift_key() {
                choices.reverse();
            }
            self.diff.review_focus = choices
                .iter()
                .position(|&target| Some(target) == previous)
                .and_then(|i| choices.get(i + 1))
                .or(choices.first())
                .copied();
        } else if !repeat && let Some(target) = previous {
            let allowed = actions.any(|t| t == target);
            drop(actions);
            if allowed {
                self.press_diff(target);
            }
        }
        true
    }

    /// 处理差异标签中的滚动按键。
    ///
    /// `↑` `↓` 滚动一行，翻页键滚动一屏，`⌘↑` `⌘↓`（其他系统为 `Ctrl+Home` `Ctrl+End`）
    /// 与 `Home` `End` 跳到开头和结尾，`←` `→` 横向滚动。其他按键不处理。
    pub(super) fn diff_key(&mut self, key: &Key, cmd: bool) {
        let reviewing = self
            .editor
            .active()
            .and_then(|doc| doc.diff.as_ref())
            .is_some_and(|view| view.conflict.is_some());
        let lines = if reviewing {
            (self.scroll_track().h / self.fonts.line_height) as usize
        } else {
            self.visible_lines()
        };
        let page = lines.saturating_sub(1).max(1) as f64;
        let cell = self.metrics.cell;
        let Some(doc) = self.editor.active_mut() else {
            return;
        };
        match key {
            Key::Named(NamedKey::Escape) if reviewing => {
                let tab = ReviewTab {
                    id: doc.id,
                    revision: doc.revision,
                };
                self.leave_comparison(tab);
                return;
            }
            Key::Named(NamedKey::ArrowUp) if cmd => set_scroll_line(doc, 0.0),
            Key::Named(NamedKey::ArrowDown) if cmd => set_scroll_line(doc, f64::MAX),
            Key::Named(NamedKey::Home) => set_scroll_line(doc, 0.0),
            Key::Named(NamedKey::End) => set_scroll_line(doc, f64::MAX),
            Key::Named(NamedKey::ArrowUp) => set_scroll_line(doc, doc.scroll_line - 1.0),
            Key::Named(NamedKey::ArrowDown) => set_scroll_line(doc, doc.scroll_line + 1.0),
            Key::Named(NamedKey::PageUp) => set_scroll_line(doc, doc.scroll_line - page),
            Key::Named(NamedKey::PageDown) => set_scroll_line(doc, doc.scroll_line + page),
            Key::Named(NamedKey::ArrowLeft) => doc.scroll_x -= cell * 4.0,
            Key::Named(NamedKey::ArrowRight) => doc.scroll_x += cell * 4.0,
            _ => return,
        }
        set_scroll_line(doc, doc.scroll_line.floor());
        self.clamp_scroll();
        self.request_redraw();
    }

    /// 跳转到第 `hunk` 段改动。
    ///
    /// 滚动到使该段距视口顶部三行的位置，距离较远时平滑滚动；光标移到该段开头，
    /// 该段显示当前标记和一次短暂的高亮。
    fn go_to_hunk(&mut self, hunk: usize) {
        let Some(doc) = self.editor.active_mut() else {
            return;
        };
        let Some(view) = doc.diff.as_deref() else {
            return;
        };
        let before = doc.scroll_line;
        set_scroll_line(doc, (view.hunk_pos(hunk) - 3.0).max(0.0));
        self.clamp_scroll();
        self.glide_scroll(before);
        self.place_diff_caret(hunk);
        self.diff.pulse = self.clock(crate::app::animation::DIFF_PULSE);
        if let Some(doc) = self.editor.active_mut() {
            let scroll = doc.scroll_line;
            if let Some(view) = doc.diff.as_deref_mut() {
                view.focus = Some((hunk, scroll));
            }
        }
        self.reset_blink();
        self.request_redraw();
    }

    /// 把光标放到第 `hunk` 段改动的开头：右侧文件已打开时放在该文档中，否则使用只读光标。
    ///
    /// 不为此打开文件：打开文件会新增标签，连续查看时标签数会不断增加；点击右侧时再打开。
    /// 右侧没有内容时（文件已删除）只读光标放在左侧。
    fn place_diff_caret(&mut self, hunk: usize) {
        let Some(view) = self.editor.active().and_then(|d| d.diff.as_deref()) else {
            return;
        };
        let Some(lines) = view.hunks.get(hunk).map(|h| (h.old.start, h.new.start)) else {
            return;
        };
        let path = view.new.path.clone();
        let source = path.and_then(|path| self.diff_source(&path, false));
        if let Some(source) = source {
            let doc = &mut self.editor.documents[source];
            let line = lines.1.min(doc.text().line_count().saturating_sub(1));
            let pos = doc.text().line_col_to_pos(line, 0);
            doc.record_cursors();
            doc.collapse_selections();
            doc.selection = Selection::point(pos);
            doc.goal_cell = None;
        }
        let Some(view) = self.editor.active_mut().and_then(|d| d.diff.as_deref_mut()) else {
            return;
        };
        view.editing = source.is_some();
        view.read_selection = None;
        if source.is_none() {
            let (side, line) = if view.new.text.len_chars() > 0 {
                (RIGHT, lines.1)
            } else {
                (LEFT, lines.0)
            };
            let text = &view.side(side).text;
            let pos = text.line_to_char(line.min(text.len_lines().saturating_sub(1)));
            let range = (pos, pos);
            view.read_selection = Some(ReadSelection { side, range });
        }
    }

    /// 使所有已打开和之后打开的差异按设置（`diffInline`）显示。
    ///
    /// 各标签顶部的行保持在顶部；已跳转到的改动仍为当前段。
    pub(in crate::app) fn apply_diff_layout(&mut self) {
        let on = self.config.diff_inline == Some(true);
        self.editor.diff_unified = on;
        let visible = f64::from(self.layout.editor.h / self.fonts.line_height);
        for doc in &mut self.editor.documents {
            let Some(view) = doc.diff.as_deref_mut() else {
                continue;
            };
            let row = view.side_scroll(RIGHT, doc.scroll_line.max(0.0), visible);
            view.set_unified(on);
            let scroll = view.pos_of_top(RIGHT, row, visible);
            if let Some((hunk, _)) = view.focus {
                view.focus = Some((hunk, scroll));
            }
            set_scroll_line(doc, scroll);
        }
        self.relayout();
        self.clamp_scroll();
        self.request_redraw();
    }
}

/// 按键 `key` 是否修改文字；方向键、翻页键只移动光标，不为此打开文件。
pub(crate) fn edits_text(key: &Key) -> bool {
    matches!(
        key,
        Key::Named(NamedKey::Enter | NamedKey::Backspace | NamedKey::Delete | NamedKey::Tab)
    )
}

/// 差异两侧的水平滚动条，依次为左侧和右侧。
pub(crate) const DIFF_HSCROLL: [(ScrollArea, Scrollbar); 2] = [
    (
        ScrollArea::DiffLeftHorizontal,
        Scrollbar::DiffLeftHorizontal,
    ),
    (
        ScrollArea::DiffRightHorizontal,
        Scrollbar::DiffRightHorizontal,
    ),
];

/// 差异的横向滚动范围，以及两侧水平滚动条的轨道。
///
/// 两侧共用一个横向滚动位置，两条滚动条的滑块同步移动，拖动任意一条效果相同。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct DiffHScroll {
    /// 最大横向滚动量（逻辑像素）；自动换行或内容不超出文字区时为 0。
    pub max: f32,
    /// 左侧和右侧的轨道：各侧的文字区，右侧让出竖直滚动条。单栏时两侧显示在同一个文字区，
    /// 只有右侧的一条，左侧为 `None`。
    pub tracks: [Option<Rect>; 2],
}

impl DiffHScroll {
    /// 计算差异 `view` 在布局 `parts` 中的横向滚动范围和轨道；`cell` 是字符宽度（逻辑像素）。
    pub(crate) fn of(parts: &DiffParts, view: &DiffView, cell: f32, tab_width: usize) -> Self {
        let [left, right] = [parts.panes[LEFT].text, parts.panes[RIGHT].text];
        let max = if view.is_wrapping() {
            0.0
        } else {
            // 按两侧最长的一行、右侧文字区的宽度限制，末尾留出 8 个字符的空白。
            let widest = view.widest(tab_width) as f32 * cell;
            (widest - right.w + DIFF_TEXT_PAD + cell * 8.0).max(0.0)
        };
        let right = Rect::new(
            right.x,
            right.y,
            (right.w - SCROLLBAR_HIT).max(0.0),
            right.h,
        );
        Self {
            max,
            tracks: [(!view.is_unified()).then_some(left), Some(right)],
        }
    }

    /// 返回第 `side` 侧的轨道和横向滚动到 `scroll` 时的滑块；该侧没有滚动条或内容不超出时
    /// 返回 `None`。
    pub(crate) fn thumb(&self, side: usize, scroll: f32) -> Option<(Rect, Rect)> {
        let track = self.tracks[side]?;
        let thumb = hscrollbar_thumb(track, scroll, track.w + self.max)?;
        Some((track, thumb))
    }
}

impl App {
    /// 返回当前差异标签的横向滚动范围和轨道；当前标签不是差异时返回 `None`。
    pub(crate) fn diff_hscroll(&self) -> Option<DiffHScroll> {
        let view = self.editor.active()?.diff.as_deref()?;
        let parts = diff_parts(self.layout.editor, view, self.metrics.cell);
        let tab_width = self.editor.active_tab_width();
        Some(DiffHScroll::of(&parts, view, self.metrics.cell, tab_width))
    }
}

/// 绘制、选择、滚动与导航共用正文区域，操作栏不盖住最后几行。
pub(crate) fn diff_body(editor: Rect, view: &DiffView) -> Rect {
    let height = (editor.h - DIFF_HEADER).max(0.0);
    let footer: f32 = if view.conflict.is_none() {
        0.0
    } else if editor.w < REVIEW_ROW_WIDTH {
        128.0
    } else {
        68.0
    };
    Rect::new(
        editor.x,
        editor.y + DIFF_HEADER,
        editor.w,
        height - footer.min(height * 0.65),
    )
}

/// 在编辑区 `editor` 中计算差异 `view` 的几何布局。
///
/// 中间从左到右依次是「»」、左侧行号栏、连接带、右侧行号栏、勾选框，两侧文字区平分剩余宽度；
/// 行号栏按两侧最大行号的位数定宽。
pub(crate) fn diff_parts(editor: Rect, view: &DiffView, cell: f32) -> DiffParts {
    let header = Rect::new(editor.x, editor.y, editor.w, DIFF_HEADER);
    let body = diff_body(editor, view);
    let lines = view.old.text.len_lines().max(view.new.text.len_lines());
    let digits = lines.to_string().len().max(2) as f32;
    let gutter_w = (digits * cell + 2.0 * DIFF_GUTTER_PAD).round();
    let column = |x: f32, w: f32| Rect::new(x, body.y, w, body.h);
    if view.is_unified() {
        // 单栏：修改前的行号、修改后的行号、加减号和文字。
        let left_gutter = column(editor.x, gutter_w);
        let right_gutter = column(left_gutter.right(), gutter_w);
        let sign = (DIFF_SIGN_CELLS * cell).round();
        let signs = column(right_gutter.right(), sign);
        let text = column(signs.right(), (editor.right() - signs.right()).max(0.0));
        let rect = column(editor.x, editor.w);
        return DiffParts {
            header,
            body,
            panes: [
                DiffPane {
                    rect,
                    gutter: left_gutter,
                    number_end: left_gutter.right() - DIFF_GUTTER_PAD,
                    text,
                },
                DiffPane {
                    rect,
                    gutter: right_gutter,
                    number_end: right_gutter.right() - DIFF_GUTTER_PAD,
                    text,
                },
            ],
            ribbon: column(signs.right(), 0.0),
            signs,
        };
    }
    let middle = 2.0 * gutter_w + DIFF_RIBBON;
    let text_w = ((editor.w - middle) / 2.0).max(0.0).floor();

    let left_text = column(editor.x, text_w);
    let left_gutter = column(left_text.right(), gutter_w);
    let ribbon = column(left_gutter.right(), DIFF_RIBBON);
    let right_gutter = column(ribbon.right(), gutter_w);
    let right_text = column(
        right_gutter.right(),
        (editor.right() - right_gutter.right()).max(0.0),
    );
    DiffParts {
        header,
        body,
        panes: [
            DiffPane {
                rect: column(editor.x, left_gutter.right() - editor.x),
                gutter: left_gutter,
                number_end: left_gutter.right() - DIFF_GUTTER_PAD,
                text: left_text,
            },
            DiffPane {
                rect: column(right_gutter.x, editor.right() - right_gutter.x),
                gutter: right_gutter,
                number_end: right_gutter.right() - DIFF_GUTTER_PAD,
                text: right_text,
            },
        ],
        ribbon,
        signs: Rect::default(),
    }
}

/// 差异视图的界面状态：跳转高亮与后台重新比较。
#[derive(Default)]
pub struct DiffState {
    /// Tab 选中的操作，绑定比较页和修订号。打开、刷新时均不默认选择。
    pub(crate) review_focus: Option<DiffTarget>,
    /// 跳转到一处改动时该段改动的短暂高亮；没有时为 `None`。
    pub(crate) pulse: Option<crate::app::animation::Clock>,
    /// 大文件的差异在后台重新比较。
    pub(crate) rediff: RediffState,
}
