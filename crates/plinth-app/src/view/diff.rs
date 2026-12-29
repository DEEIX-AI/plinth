//! 并排差异标签的绘制：标题栏（两侧标题、改动处数、增删行数和导航按钮），左右两栏的代码和行号，
//! 中间连接对应改动的带子，以及滚动条上每处改动的位置。
//!
//! 两侧分别绘制各自的行，行号靠近中间的带子。每段改动按类型使用主题中的柔和色（新增为绿、删除为灰、
//! 修改为蓝），两侧底色与带子同色；一侧没有行时，在该侧的插入位置绘制一道线；改动的字符再加深
//! 一层。并排时「»」和改动勾选框位于带子上，「»」用左侧的一段替换右侧；行勾选框位于行号栏靠近
//! 文字的一侧。折叠的一段同样用带子连接。

mod conflict;
mod sticky;

use std::fmt::Write as _;
use std::ops::Range;

use plinth_config::RenderWhitespace;
use plinth_core::text::{self, MAX_LINE_CHARS};
use plinth_core::wrap::{self, Breaks};
use plinth_core::{Lines, Selection};
use plinth_editor::diff_view::{DiffSide, DiffView, LEFT, RIGHT, SideRow};
use plinth_i18n::t;

use super::editor::{
    GlyphLine, HIGHLIGHT_BUDGET, caret_bar, draw_caret, draw_glyphs, draw_whitespace_mark,
    hunk_shade, kind_shade, trailing_whitespace, whitespace_shown,
};
use super::*;
use crate::app::PreviewHover;
use crate::app::diff::{DIFF_HSCROLL, DiffHScroll, DiffPane};
use crate::app::{DIFF_TEXT_PAD, DiffParts, DiffTarget, Focus, HunkKind, diff_parts};
use crate::icons::Direction;
use crate::layout::{GIT_LANE, Ruler, editor_content_height};

/// 工具栏按钮的边长（逻辑像素）。
const BUTTON: f32 = 24.0;

/// 标出跳转到的改动：在该侧边缘绘制强调色竖线，该侧没有行时在插入位置绘制横线；刚跳转时
/// 整段再叠加一层渐隐的强调色。
///
/// `(y0, y1)` 是该段在该侧的上下边，`clip` 是差异的文字区域。
fn draw_hunk_focus(app: &App, frame: &mut Frame<'_>, pane: Rect, (y0, y1): (f32, f32), clip: Rect) {
    /// 当前标记的粗细（逻辑像素）：粗于 1 逻辑像素的改动边线，以便与普通改动区分。
    const MARK: f32 = 3.0;
    /// 高亮开始时强调色的不透明度（0 到 1）：可辨认跳转位置，又不遮挡文字。
    const PULSE_ALPHA: f32 = 0.28;
    let accent = app.palette.accent;
    if y1 > y0 {
        if let Some(pulse) = app.diff.pulse {
            let band = Rect::new(pane.x, y0, pane.w, y1 - y0);
            frame.rect_clipped(
                band,
                accent.alpha(PULSE_ALPHA * pulse.fade_out()),
                0.0,
                clip,
            );
        }
        frame.rect_clipped(Rect::new(pane.x, y0, MARK, y1 - y0), accent, 0.0, clip);
    } else {
        let line = Rect::new(pane.x, y0 - MARK / 2.0, pane.w, MARK);
        frame.rect_clipped(line, accent, 0.0, clip);
    }
}

/// 两侧的滚动位置（显示行）。
#[derive(Clone, Copy)]
struct Scroll {
    /// 左侧、右侧的滚动位置。
    rows: [f64; 2],
    /// 两侧共用的横向滚动（逻辑像素）。
    x: f32,
}

/// 一段未改动内容展开或折叠的过渡在本帧的状态（见 `DiffFoldMotion`）。
#[derive(Clone)]
struct FoldShift {
    /// 该段折叠后隐藏的行在左侧、右侧占用的显示行。
    rows: [Range<usize>; 2],
    /// 该段尚未露出的高度（逻辑像素）。
    hidden: f32,
    /// 行高（逻辑像素）。
    line_height: f32,
}

impl FoldShift {
    /// 返回第 `side` 侧显示行 `row` 向上收起的高度（逻辑像素）；该行尚未完整露出时返回 `None`，
    /// 本帧不绘制。
    fn of(&self, side: usize, row: usize) -> Option<f32> {
        let rows = &self.rows[side];
        if row >= rows.end {
            return Some(self.hidden);
        }
        if row < rows.start {
            return Some(0.0);
        }
        let bottom = (row + 1 - rows.start) as f32 * self.line_height;
        let shown = rows.len() as f32 * self.line_height - self.hidden;
        (bottom <= shown + 0.5).then_some(0.0)
    }

    /// 尚未露出的高度相当于多少个显示行（向上取整）：其后的行上移，底部需要多绘制这些行。
    fn extra_rows(&self) -> usize {
        (self.hidden / self.line_height).ceil() as usize
    }
}

/// 绘制当前标签（第 `index` 个）的差异。
///
/// # Panics
///
/// `index` 超出 `documents` 的范围时 panic。
pub(super) fn draw_diff(app: &mut App, frame: &mut Frame<'_>, index: usize) {
    app.sync_diff_source(index);
    // 绘制时需要推进两侧的着色状态，同时读取 `app` 的字体和配色：先从文档中取出差异，绘制后恢复。
    let Some(mut view) = app.editor.documents[index].diff.take() else {
        return;
    };
    let parts = diff_parts(app.layout.editor, &view, app.metrics.cell);
    let doc = &app.editor.documents[index];
    let visible = f64::from(parts.body.h / app.fonts.line_height);
    // 滚动位置由两侧共用，各侧分别换算为自己的显示行（见 `DiffView::row_at`）。
    let pos = drawn_scroll_line(doc.scroll_line, app.fonts.line_height).max(0.0);
    let scroll = Scroll {
        rows: [
            view.side_scroll(LEFT, pos, visible),
            view.side_scroll(RIGHT, pos, visible),
        ],
        x: doc.scroll_x,
    };
    let rows = visible_rows(scroll.rows[RIGHT], parts.body.h, app.fonts.line_height);
    let edit = edit_state(app, &view, new_lines(&view, rows));
    let mut hits = plinth_cpui::HitMap::new();
    // 展开或折叠的过渡：滚动位置改变、该段已不处于展开状态时不再绘制过渡。
    let shift = (app.motion.diff_fold.as_ref())
        .filter(|m| m.doc == doc.id && m.scroll == doc.scroll_line && view.is_open(m.gap))
        .map(|m| FoldShift {
            rows: m.rows.clone(),
            hidden: m.hidden(app.fonts.line_height),
            line_height: app.fonts.line_height,
        });
    let scroll_state = DiffScroll {
        scroll,
        shift: shift.as_ref(),
        pos,
    };

    let tab = crate::app::diff::ReviewTab {
        id: doc.id,
        revision: doc.revision,
    };
    let body_out = draw_body(
        app,
        frame,
        &mut view,
        &parts,
        scroll_state,
        &edit,
        &mut hits,
    );
    app.caches.highlight_pending |= body_out.highlight_pending;
    if body_out.ime_cursor.is_some() {
        app.ime.cursor = body_out.ime_cursor;
    }
    app.caches.highlight_pending |=
        sticky::draw(app, frame, &mut view, &parts, scroll, pos, &mut hits);
    draw_header(app, frame, &view, &parts, pos, &mut hits, tab);
    draw_overview(app, frame, &view, &parts, index);
    if let Some(review) = &view.conflict {
        conflict::draw(app, frame, review, parts.body.bottom(), tab, &mut hits);
    }

    app.hits.diff = hits;
    app.editor.documents[index].diff = Some(view);
}

/// 绘制标题栏：两侧标题、改动处数与增删行数，右端是布局切换、折叠开关和导航按钮。
fn draw_header(
    app: &App,
    frame: &mut Frame<'_>,
    view: &DiffView,
    parts: &DiffParts,
    scroll: f64,
    hits: &mut plinth_cpui::HitMap<DiffTarget>,
    tab: crate::app::diff::ReviewTab,
) {
    let p = &app.palette;
    let header = parts.header;
    frame.rect(header, p.editor_bg);
    frame.rect(
        Rect::new(header.x, header.bottom() - 1.0, header.w, 1.0),
        p.separator,
    );

    // 右端从右往左依次为：布局切换、折叠开关、下一处、上一处。
    let y = header.y + (header.h - BUTTON) / 2.0;
    let mut right = header.right() - 10.0;
    if view.conflict.is_some() && header.w >= 480.0 {
        let target = DiffTarget::Later(tab);
        let text = t!("editor-disk-review-later");
        let width = frame.measure(FontKind::Ui, app.fonts.ui_small, text) + 18.0;
        let rect = Rect::new(right - width, y, width, BUTTON);
        draw_button(
            frame,
            p,
            rect,
            header,
            ButtonState::hover(app.pointer.hover == Hover::Preview(PreviewHover::Diff(target))),
        );
        ui_text_small(frame, app, rect.x + 9.0, rect, text, p.text_muted, rect);
        hits.push(rect, target);
        right = rect.x - 6.0;
    }
    for target in [
        DiffTarget::Layout,
        DiffTarget::Collapse,
        DiffTarget::Next,
        DiffTarget::Previous,
    ] {
        let rect = Rect::new(right - BUTTON, y, BUTTON, BUTTON);
        right = rect.x - 2.0;
        draw_button(
            frame,
            p,
            rect,
            header,
            ButtonState::hover(app.pointer.hover == Hover::Preview(PreviewHover::Diff(target))),
        );
        let c = center(rect);
        match target {
            DiffTarget::Previous => {
                icons::chevron(frame, c, 8.0, Direction::Up, p.text_muted, rect)
            }
            DiffTarget::Next => icons::chevron(frame, c, 8.0, Direction::Down, p.text_muted, rect),
            // 图标表示点击后切换到的布局。
            DiffTarget::Layout if view.is_unified() => {
                icons::split(frame, c, p.text_muted, rect);
            }
            DiffTarget::Layout => icons::single_column(frame, c, p.text_muted, rect),
            _ if view.collapses() => icons::expand_all(frame, c, p.text_muted, rect),
            _ => icons::collapse_all(frame, c, p.text_muted, rect),
        }
        hits.push(rect, target);
    }

    // 冲突选择依赖两侧来源。窄窗先收起统计，再把来源并排写在左边，不能截掉右侧标题。
    right -= 10.0;
    let mut joined = view.is_unified();
    let title_end = if view.conflict.is_some() {
        let width =
            frame.measure(FontKind::Ui, app.fonts.ui, &view.new.title) + DIFF_TEXT_PAD + 24.0;
        joined |= parts.panes[RIGHT].text.x + width > right;
        if joined {
            header.x
                + DIFF_TEXT_PAD
                + frame.measure(FontKind::Ui, app.fonts.ui, &view.old.title)
                + 24.0
                + width
        } else {
            parts.panes[RIGHT].text.x + width
        }
    } else {
        f32::NEG_INFINITY
    };
    if view.is_identical() {
        let text = t!("editor-diff-identical");
        let w = frame.measure(FontKind::Ui, app.fonts.ui_small, text);
        if right - w >= title_end {
            right -= w;
            ui_text_small(frame, app, right, header, text, p.text_muted, header);
        }
    } else {
        let (added, removed) = view.stats();
        let at = view.current_hunk(scroll).unwrap_or(0);
        let parts_text = [
            (format!("−{removed}"), p.git_deleted),
            (format!("+{added}"), p.git_added),
            (format!("{} / {}", at + 1, view.hunks.len()), p.text_muted),
        ];
        let widths = parts_text
            .each_ref()
            .map(|(text, _)| frame.measure(FontKind::Ui, app.fonts.ui_small, text));
        if right - widths.iter().sum::<f32>() - 24.0 >= title_end {
            for ((text, color), w) in parts_text.iter().zip(widths) {
                right -= w;
                ui_text_small(frame, app, right, header, text, *color, header);
                right -= 8.0;
            }
        }
    }
    let stats_left = right - 8.0;

    // 两侧的标题分别从各自文字区的左边开始，右侧标题不遮挡统计；只读一侧的标题前显示锁图标。
    // 单栏只有一个文字区，两个标题依次排列，中间以箭头分隔。
    let mut after = None;
    for (side, pane) in parts.panes.iter().enumerate() {
        let title = if side == LEFT { &view.old } else { &view.new };
        let (left, end) = if joined && view.conflict.is_some() {
            (header.x, stats_left)
        } else {
            (pane.text.x, pane.text.right().min(stats_left))
        };
        let clip = Rect::new(left, header.y, (end - left).max(0.0), header.h);
        let mut x = match after {
            Some(end) => ui_text(frame, app, end + 8.0, header, "→", p.text_dim, clip) + 8.0,
            None => left + DIFF_TEXT_PAD,
        };
        if title.path.is_none() {
            icons::with_emphasized(true, || {
                icons::lock(
                    frame,
                    (x + 4.0, header.y + header.h / 2.0),
                    p.text_dim,
                    clip,
                );
            });
            x += 15.0;
        }
        // 「HEAD · 7ca683c」「工作区 · 未保存」：前半部分表示版本，用正常字色；
        // 后半部分为补充说明，用淡色。
        let name = if view.conflict.is_some() && joined && title_end > stats_left {
            if side == LEFT {
                t!("editor-disk-review-disk-short")
            } else {
                t!("editor-disk-review-draft-short")
            }
        } else {
            title.title.as_str()
        };
        let (main, rest) = match name.split_once(" · ") {
            Some((main, rest)) => (main, Some(rest)),
            None => (name, None),
        };
        let mut end = ui_text(frame, app, x, header, main, p.text, clip);
        if let Some(rest) = rest {
            let rest = format!(" · {rest}");
            end = ui_text(frame, app, end, header, &rest, p.text_muted, clip);
        }
        // 文件路径显示在第一个标题之后（单栏显示在最后），过长时从中间截短。
        if side == if view.is_unified() { RIGHT } else { LEFT }
            && let Some(path) = view.repo_path.as_deref()
        {
            let path = path.display().to_string();
            let x = end + 12.0;
            let path = ellipsize(
                frame,
                &path,
                app.fonts.ui_small,
                (clip.right() - x).max(0.0),
            );
            ui_text_small(frame, app, x, header, &path, p.text_muted, clip);
        }
        after = joined.then_some(end);
    }
}

/// 一个选区的起点和终点（行，列），起点在前。
type Span = ((usize, usize), (usize, usize));

/// 右侧的光标和选区，以右侧的行号和列（字符）表示。
#[derive(Default)]
struct EditState {
    /// 光标是否在右侧。
    editing: bool,
    /// 主光标所在的（行，列）；输入法候选窗跟随主光标。
    caret: (usize, usize),
    /// 其余光标所在的（行，列），仅含位于可见行内的光标，按位置排序。
    carets: Vec<(usize, usize)>,
    /// 与可见行相交的非空选区，按位置排序。
    selections: Vec<Span>,
    /// 只读一侧的选区：（所在侧，选区）；没有选中内容时为 `None`。
    read: Option<(usize, Span)>,
    /// 只读一侧的光标：（所在侧，（行，列））。
    read_caret: Option<(usize, (usize, usize))>,
    /// 查找条打开时需要标出匹配的一侧（`LEFT` 或 `RIGHT`）；无需标出时为 `None`。
    searched: Option<usize>,
}

/// 读取右侧对应文档的光标和选区；多光标只取右侧文档第 `lines` 行（左闭右开）内的部分。
fn edit_state(app: &App, view: &DiffView, lines: Range<usize>) -> EditState {
    // 只读一侧的选区和光标按该侧的文本换算为（行，列）。
    let at = |side: usize, pos: usize| {
        let text = &view.side(side).text;
        let pos = pos.min(text.len_chars());
        let line = text.char_to_line(pos);
        (line, pos - text.line_to_char(line))
    };
    let snapshot = app
        .editor
        .active()
        .filter(|_| app.layout.search.h > 0.0)
        .and_then(|doc| app.bars.search.snapshot_side(doc));
    let read = view.read_selection.and_then(|selection| {
        let (side, (a, b)) = (selection.side, selection.range);
        if snapshot == Some(side) && app.bars.search.current_match() == Some((a, b)) {
            return None;
        }
        (a != b).then(|| (side, (at(side, a.min(b)), at(side, a.max(b)))))
    });
    let read_caret = view.read_caret().map(|(side, pos)| (side, at(side, pos)));
    let Some(source) = view.new.path.as_deref().and_then(|path| {
        app.editor
            .documents
            .iter()
            .find(|d| d.path.as_deref() == Some(path))
    }) else {
        return EditState {
            read,
            read_caret,
            searched: snapshot,
            ..EditState::default()
        };
    };
    let text = source.text();
    // 光标可能有上万个，只取可见范围内的：其余选区按位置排序、互不重叠，二分查找第一个相交的选区。
    let count = text.line_count();
    let from = text.line_start(lines.start.min(count - 1));
    let to = if lines.end < count {
        text.line_start(lines.end)
    } else {
        text.end_pos()
    };
    let extra = source.extra_selections();
    let skip = extra.partition_point(|s| s.to() < from);
    let extra = extra[skip..].iter().take_while(|s| s.from() <= to);
    let primary = source.selection;
    let span = |s: &Selection| (text.pos_to_line_col(s.from()), text.pos_to_line_col(s.to()));
    let mut selections: Vec<_> = extra.clone().filter(|s| !s.is_empty()).map(span).collect();
    if !primary.is_empty() && primary.to() >= from && primary.from() <= to {
        let primary = span(&primary);
        let at = selections.partition_point(|s| s.0 < primary.0);
        selections.insert(at, primary);
    }
    EditState {
        editing: view.editing,
        caret: text.pos_to_line_col(primary.head),
        carets: extra
            .filter(|s| (from..=to).contains(&s.head))
            .map(|s| text.pos_to_line_col(s.head))
            .collect(),
        selections,
        read,
        read_caret,
        searched: (app.layout.search.h > 0.0 && app.bars.search.document() == Some(source.id))
            .then_some(RIGHT),
    }
}

/// 返回右侧显示行 `rows` 覆盖的文档行（左闭右开）；折叠的一段计入其包含的全部行。
fn new_lines(view: &DiffView, rows: Range<usize>) -> Range<usize> {
    let all = &view.rows[RIGHT];
    let rows = &all[rows.start.min(all.len())..rows.end.min(all.len())];
    let lines = |row: &SideRow| match row {
        SideRow::Line { line, .. } => *line..*line + 1,
        SideRow::Fold { lines, .. } => lines.clone(),
    };
    match (rows.first(), rows.last()) {
        (Some(first), Some(last)) => lines(first).start..lines(last).end,
        _ => 0..0,
    }
}

/// 返回滚动到第 `scroll` 显示行（可以是小数）时，高 `height` 的区域内可见的显示行。
fn visible_rows(scroll: f64, height: f32, line_height: f32) -> Range<usize> {
    let first = scroll.floor() as usize;
    first..first + (height / line_height).ceil() as usize + 1
}

/// 要绘制的一个显示行。
struct DrawnRow {
    /// 所在侧。
    side: usize,
    /// 在该侧的显示行序号（从 0 起）。
    row: usize,
    /// 顶边的 y 坐标（逻辑像素）。
    y: f32,
    /// 左侧的行号（从 0 起）；单栏时未改动的行同时显示左侧行号。
    old_line: Option<usize>,
}

/// 返回本帧要绘制的显示行：并排时两侧分别按各自的滚动位置排列，单栏时排为一列。
///
/// `shift` 为进行中的展开或折叠过渡：尚未露出的行不绘制，其后的行上移，底部相应多绘制几行。
fn drawn_rows(
    view: &DiffView,
    body: Rect,
    (scroll, shift): (Scroll, Option<&FoldShift>),
    pos: f64,
    line_height: f32,
) -> Vec<DrawnRow> {
    let extra = shift.map_or(0, FoldShift::extra_rows);
    let lift = |side: usize, row: usize| shift.map_or(Some(0.0), |s| s.of(side, row));
    if !view.is_unified() {
        let side_rows = [LEFT, RIGHT].into_iter().flat_map(|side| {
            let rows = visible_rows(scroll.rows[side], body.h, line_height);
            let end = (rows.end + extra).min(view.rows[side].len());
            (rows.start..end).filter_map(move |row| {
                let y = body.y + (row as f64 - scroll.rows[side]) as f32 * line_height;
                Some(DrawnRow {
                    side,
                    row,
                    y: y - lift(side, row)?,
                    old_line: None,
                })
            })
        });
        return side_rows.collect();
    }
    let rows = visible_rows(pos, body.h, line_height);
    (rows.start..rows.end + extra)
        .filter_map(|index| {
            let (side, row) = view.unified_row(index)?;
            let old_line = unified_old_line(view, side, row, index as f64);
            Some(DrawnRow {
                side,
                row,
                y: body.y + (index as f64 - pos) as f32 * line_height - lift(side, row)?,
                old_line,
            })
        })
        .collect()
}

/// 单栏中第 `side` 侧显示行 `row`（位于单栏位置 `pos`）未改动时，返回同时显示的左侧行号；
/// 改动行和并排时为 `None`。
fn unified_old_line(view: &DiffView, side: usize, row: usize, pos: f64) -> Option<usize> {
    let unchanged = matches!(
        view.rows[side].get(row),
        Some(SideRow::Line { hunk: None, .. })
    );
    (view.is_unified() && unchanged)
        .then(|| view.line_at(LEFT, view.row_at(LEFT, pos) as usize))
        .flatten()
}

/// 绘制文字区与中间一栏之间的竖向分隔线：每侧从正文顶部画到 `ends` 中该侧的下端（窗口
/// 纵坐标），不超出正文区域。单栏只有右侧一条。
fn draw_pane_rules(
    app: &App,
    frame: &mut Frame<'_>,
    view: &DiffView,
    parts: &DiffParts,
    ends: [f32; 2],
) {
    let p = &app.palette;
    let body = parts.body;
    let rule = p.separator.alpha(p.separator.a * 0.7);
    for (side, x) in [
        (LEFT, parts.panes[LEFT].text.right()),
        (RIGHT, parts.panes[RIGHT].text.x - 1.0),
    ] {
        if view.is_unified() && side == LEFT {
            continue;
        }
        let end = ends[side].clamp(body.y, body.bottom());
        frame.rect(Rect::new(x, body.y, 1.0, end - body.y), rule);
    }
}

/// 在 `pane` 的行号栏中靠文字一侧右对齐绘制行号（`line` 从 0 起，显示时加 1）。
fn draw_line_number(
    app: &App,
    frame: &mut Frame<'_>,
    pane: &DiffPane,
    line: usize,
    baseline: f32,
    number: &mut String,
) {
    number.clear();
    #[expect(
        clippy::let_underscore_must_use,
        reason = "writing to String is infallible"
    )]
    let _ = write!(number, "{}", line + 1);
    let x = pane.number_end - number.chars().count() as f32 * app.metrics.cell;
    let p = &app.palette;
    frame.text(
        FontKind::Mono,
        app.fonts.code,
        x,
        baseline,
        number,
        p.gutter_text,
        pane.gutter,
    );
}

struct DiffScroll<'a> {
    scroll: Scroll,
    shift: Option<&'a FoldShift>,
    pos: f64,
}

struct DiffBodyOutput {
    highlight_pending: bool,
    ime_cursor: Option<Rect>,
}

/// 绘制两侧的代码与行号、改动的底色和带子、查找结果与选区、光标，以及勾选框和「»」按钮。
fn draw_body(
    app: &App,
    frame: &mut Frame<'_>,
    view: &mut DiffView,
    parts: &DiffParts,
    scroll_state: DiffScroll<'_>,
    edit: &EditState,
    hits: &mut plinth_cpui::HitMap<DiffTarget>,
) -> DiffBodyOutput {
    let mut highlight_pending = false;
    let mut ime_cursor = None;
    let DiffScroll { scroll, shift, pos } = scroll_state;
    let p = &app.palette;
    let lh = app.fonts.line_height;
    let body = parts.body;
    let (ascent, descent) = (app.metrics.mono.ascent, app.metrics.mono.descent);
    let tab_width = app.editor.tab_width;
    // 光标只在编辑区有焦点时绘制。
    let carets_shown = edit.editing && app.focus == Focus::Editor && app.window_active();
    let read_caret =
        (edit.read_caret).filter(|_| app.focus == Focus::Editor && app.window_active());
    let unified = view.is_unified();
    // 预先取出单栏时的换算表：绘制过程中需要修改差异两侧的着色状态。
    let map = view.unified_map();
    // 第 `side` 侧显示行 `row` 的顶边；展开或折叠的过渡期间，变化的行之后的行上移。
    let row_y = |side: usize, row: usize| {
        let y = if unified {
            body.y + (map.pos_of(side, row as f64) - pos) as f32 * lh
        } else {
            body.y + (row as f64 - scroll.rows[side]) as f32 * lh
        };
        y - shift.map_or(0.0, |s| s.of(side, row).unwrap_or(s.hidden))
    };
    // 第 `h` 段改动在单栏中第一行的顶边；并排时为 `None`。
    let _hunk_y =
        |view: &DiffView, h: usize| unified.then(|| body.y + (view.hunk_pos(h) - pos) as f32 * lh);
    let drawn = drawn_rows(view, body, (scroll, shift), pos, lh);
    let mut chars: Vec<char> = Vec::with_capacity(256);
    let mut tokens = Vec::with_capacity(32);
    let mut number = String::new();
    let view_wrap = view.wrap();

    // 先绘制文字区和中间一栏之间的分隔线，使改动行的底色覆盖分隔线，一段改动左右连续，
    // 不被竖线切开。分隔线只绘制到该侧最后一行的下沿，不延伸到下方的空白。
    let ends = [LEFT, RIGHT].map(|side| row_y(side, view.rows[side].len()));
    draw_pane_rules(app, frame, view, parts, ends);

    // 同一行的各段共用字符、分段和着色，切换到另一行时才重新读取。
    let mut loaded = None;
    let mut breaks = Breaks::default();
    let mut prefix = std::cell::OnceCell::new();
    for &DrawnRow {
        side,
        row,
        y,
        old_line,
    } in &drawn
    {
        let pane = parts.panes[side];
        let band = Rect::new(pane.rect.x, y, pane.rect.w, lh);
        let baseline = baseline_in(band, ascent, descent);
        let (line, hunk, part) = match view.rows[side][row] {
            SideRow::Fold { gap, ref lines } => {
                let hit =
                    draw_diff_fold_row(app, frame, &pane, band, body, (y, lh, gap, lines.len()));
                hits.push(hit, DiffTarget::Fold(gap));
                continue;
            }
            SideRow::Line { line, hunk, part } => (line, hunk, part),
        };

        // 单栏时左右两侧的行上下排列，需要以颜色区分：删除行与新增行使用不同的颜色。
        let shade = hunk.map(|h| diff_row_shade(p, view, h, unified, side));
        draw_diff_row_shade_and_sign(
            app,
            frame,
            RowShadeSpec {
                shade,
                unified,
                side,
                part,
                band,
                body,
                signs: parts.signs,
                baseline,
            },
        );
        // 行号在靠近中间带子的一侧右对齐；后续各段不绘制行号。
        if part == 0 {
            if let Some(line) = old_line {
                draw_line_number(app, frame, &parts.panes[LEFT], line, baseline, &mut number);
            }
            draw_line_number(app, frame, &pane, line, baseline, &mut number);
        }
        if part == 0
            && side == RIGHT
            && let Ok(index) = view.open_folds.binary_search_by_key(&row, |&(_, at)| at)
        {
            let target = DiffTarget::Refold(view.open_folds[index].0);
            hits.push(
                draw_diff_refold_mark(app, frame, &pane, body, (y, lh), target),
                target,
            );
        }

        let text_side = if side == LEFT {
            &mut view.old
        } else {
            &mut view.new
        };
        if loaded != Some((side, line)) {
            loaded = Some((side, line));
            line_chars(text_side, line, &mut chars);
            breaks = match view_wrap {
                Some((width, tab)) => wrap::breaks(&chars, width, tab),
                None => Breaks::default(),
            };
            prefix = std::cell::OnceCell::new();
            let state = text_side
                .highlighter
                .state_at(&text_side.text, line, HIGHLIGHT_BUDGET);
            highlight_pending |= state.is_none();
            let language = text_side.highlighter.language();
            tokens.clear();
            let _ = plinth_syntax::highlight_line(
                language,
                &chars,
                state.unwrap_or_default(),
                &mut tokens,
            );
        }
        // 本行各字符之前的格数在首次使用时计算一次，改动的字符、查找结果、选区、光标均按列查表。
        // 本段之外的列限制到本段的两端，绘制宽度为 0。
        let range = breaks.range(part.min(breaks.rows() - 1), chars.len());
        let last = range.end == chars.len();
        let cells = |col: usize| {
            prefix.get_or_init(|| text::prefix_cells(&chars, tab_width))[col.min(chars.len())]
        };
        let lead = breaks.indent_of(part) as f32 - cells(range.start) as f32;
        let at = |col: usize| cells(col.clamp(range.start, range.end)) as f32 + lead;
        let origin_x = pane.text.x + DIFF_TEXT_PAD - scroll.x;

        // 单栏布局中未改动的行只按右侧绘制一次；查找左侧时按左侧行号换算字符偏移。
        let search_start = match edit.searched {
            Some(searched) if searched == side => Some(text_side.text.line_to_char(line)),
            Some(LEFT) => old_line.map(|line| view.old.text.line_to_char(line)),
            _ => None,
        };
        draw_diff_inline_marks(
            app,
            frame,
            &InlineMarksCtx {
                view,
                hunk,
                shade,
                side,
                line,
                chars: &chars,
                range: &range,
                origin_x,
                y,
                clip: pane.text,
                at: &at,
            },
        );
        if let Some(start) = search_start {
            draw_diff_search_matches(
                app,
                frame,
                &DiffSearchMatchCtx {
                    start,
                    chars_len: chars.len(),
                    range: &range,
                    origin_x,
                    y,
                    clip: pane.text,
                    at: &at,
                },
            );
        }

        // 选区绘制在文字下方：光标在右侧时绘制右侧文档的各个选区，只读一侧绘制该侧自身的选区。
        // 选区按位置排序、互不重叠，二分查找第一个与本行相交的选区。
        let read = edit.read.as_ref().filter(|read| read.0 == side);
        let selections = match (side, read) {
            (RIGHT, _) if edit.editing => &edit.selections[..],
            (_, Some(read)) => std::slice::from_ref(&read.1),
            _ => &[],
        };
        let skip = selections.partition_point(|s| s.1.0 < line);
        draw_diff_selections_and_highlights(
            app,
            frame,
            &DiffLineHighlightCtx {
                line,
                chars: &chars,
                range: &range,
                last,
                origin_x,
                lead,
                y,
                clip: pane.text,
                tab_width,
                selections,
                skip,
                prefix: &prefix,
                at: &at,
            },
        );

        // 整行从行首绘制（制表符的宽度取决于其在行内的位置），只显示本段的范围。
        let clip = if breaks.starts.is_empty() {
            pane.text
        } else {
            let from = origin_x + at(range.start) * app.metrics.cell;
            let to = origin_x + at(range.end) * app.metrics.cell;
            Rect::new(from, pane.text.y, (to - from).max(0.0), pane.text.h).intersect(pane.text)
        };

        // 空白符绘制在文字下方，使用与编辑区相同的设置。
        draw_diff_whitespace(
            app,
            frame,
            &DiffWhitespaceCtx {
                line,
                chars: &chars,
                range: &range,
                origin_x,
                y,
                clip,
                selections,
                skip,
                at: &at,
            },
        );

        draw_glyphs(
            app,
            frame,
            &chars,
            &tokens,
            GlyphLine {
                origin_x: origin_x + lead * app.metrics.cell,
                baseline,
                tab_width,
                clip,
            },
        );

        // 其余光标与主光标同步闪烁；输入法组字只显示在主光标处，候选窗同样跟随主光标。
        if side == RIGHT && carets_shown {
            let skip = edit.carets.partition_point(|c| c.0 < line);
            for &(_, col) in edit.carets[skip..].iter().take_while(|c| c.0 == line) {
                if breaks.row_of(col) == part {
                    let x = origin_x + at(col) * app.metrics.cell;
                    caret_bar(app, frame, x, y, pane.text);
                }
            }
            if edit.caret.0 == line && breaks.row_of(edit.caret.1) == part {
                let x = origin_x + at(edit.caret.1) * app.metrics.cell;
                ime_cursor = Some(draw_caret(app, frame, x, y, baseline, pane.text));
            }
        }
        // 只读一侧不接受输入，输入法候选窗不跟随该侧的光标。
        if let Some((caret_side, (caret_line, col))) = read_caret
            && caret_side == side
            && caret_line == line
            && breaks.row_of(col) == part
        {
            let x = origin_x + at(col) * app.metrics.cell;
            caret_bar(app, frame, x, y, pane.text);
        }
    }

    if let Some(cursor) = draw_diff_trailing_carets(
        app,
        frame,
        view,
        parts,
        &row_y,
        TrailingCaretState {
            scroll_x: scroll.x,
            carets_shown,
            caret: edit.caret,
            read_caret,
        },
    ) {
        ime_cursor = Some(cursor);
    }
    draw_diff_ribbons_and_empty(app, frame, view, parts, &row_y);
    DiffBodyOutput {
        highlight_pending,
        ime_cursor,
    }
}

fn diff_row_shade(p: &Palette, view: &DiffView, h: usize, unified: bool, side: usize) -> DiffShade {
    if unified {
        kind_shade(
            p,
            if side == LEFT {
                HunkKind::Deleted
            } else {
                HunkKind::Added
            },
        )
    } else {
        hunk_shade(p, &view.hunks[h])
    }
}

struct RowShadeSpec {
    shade: Option<DiffShade>,
    unified: bool,
    side: usize,
    part: usize,
    band: Rect,
    body: Rect,
    signs: Rect,
    baseline: f32,
}

fn draw_diff_row_shade_and_sign(app: &App, frame: &mut Frame<'_>, spec: RowShadeSpec) {
    let p = &app.palette;
    if let Some(shade) = spec.shade {
        frame.rect_clipped(spec.band, shade.line, 0.0, spec.body);
        if spec.unified && spec.part == 0 {
            let sign = if spec.side == LEFT { "−" } else { "+" };
            frame.text(
                FontKind::Mono,
                app.fonts.code,
                spec.signs.right(),
                spec.baseline,
                sign,
                p.gutter_text,
                spec.band,
            );
        }
    }
}

type DiffSpan = ((usize, usize), (usize, usize));

/// 折叠的一段：绘制淡色底（不画上下边线），行号栏中一对朝外小箭头表示可展开。
fn draw_diff_fold_row(
    app: &App,
    frame: &mut Frame<'_>,
    pane: &DiffPane,
    band: Rect,
    body: Rect,
    (y, lh, gap, count): (f32, f32, usize, usize),
) -> Rect {
    let p = &app.palette;
    let hovered = app.pointer.hover == Hover::Preview(PreviewHover::Diff(DiffTarget::Fold(gap)));
    let fill = if hovered {
        p.hover_fill()
    } else {
        p.hover_fill().alpha(p.hover_fill().a * 0.6)
    };
    frame.rect_clipped(band, fill, 0.0, body);
    let icon = (pane.number_end - app.metrics.cell / 2.0, y + lh / 2.0);
    let color = if hovered { p.text } else { p.text_muted };
    icons::up_down(frame, icon, color, pane.gutter);
    let label = t!("editor-diff-unchanged-lines", count = count);
    let x = pane.text.x + DIFF_TEXT_PAD;
    ui_text_small(frame, app, x, band, &label, color, pane.text);
    band.intersect(body)
}

/// 已展开的未改动段：在重新折叠后第一个隐藏的行上绘制收起标记。
fn draw_diff_refold_mark(
    app: &App,
    frame: &mut Frame<'_>,
    pane: &DiffPane,
    body: Rect,
    (y, lh): (f32, f32),
    target: DiffTarget,
) -> Rect {
    let p = &app.palette;
    let pad = crate::app::diff::DIFF_GUTTER_PAD;
    let mark = Rect::new(pane.gutter.x, y, pad, lh);
    let hovered = app.pointer.hover == Hover::Preview(PreviewHover::Diff(target));
    let color = if hovered { p.text_muted } else { p.text_dim };
    // 标记略小于留白并偏向左侧，与行号之间留出间隙。
    let center = (mark.x + mark.w / 2.0 - 1.0, y + lh / 2.0);
    icons::chevron(frame, center, 5.0, Direction::Down, color, pane.gutter);
    mark.intersect(body)
}

struct DiffSearchMatchCtx<'a> {
    start: usize,
    chars_len: usize,
    range: &'a std::ops::Range<usize>,
    origin_x: f32,
    y: f32,
    clip: Rect,
    at: &'a dyn Fn(usize) -> f32,
}

fn draw_diff_search_matches(app: &App, frame: &mut Frame<'_>, ctx: &DiffSearchMatchCtx<'_>) {
    let p = &app.palette;
    let lh = app.fonts.line_height;
    let end = ctx.start + ctx.chars_len;
    let current = app.bars.search.current_match();
    for &(from, to) in app.bars.search.matches_in(ctx.start, end + 1) {
        if from == end && from != to {
            continue;
        }
        let (a, b) = (from.max(ctx.start) - ctx.start, to.min(end) - ctx.start);
        if if from == to {
            a < ctx.range.start || a > ctx.range.end
        } else {
            b <= ctx.range.start || a >= ctx.range.end
        } {
            continue;
        }
        let x0 = ctx.origin_x + (ctx.at)(a) * app.metrics.cell;
        let x1 = ctx.origin_x + (ctx.at)(b) * app.metrics.cell;
        let color = if current == Some((from, to)) {
            p.search_current
        } else {
            p.search_match
        };
        let rect = Rect::new(x0, ctx.y + 1.0, (x1 - x0).max(2.0), lh - 2.0);
        frame.rect_clipped(rect, color, 3.0, ctx.clip);
    }
}

struct DiffWhitespaceCtx<'a> {
    line: usize,
    chars: &'a [char],
    range: &'a std::ops::Range<usize>,
    origin_x: f32,
    y: f32,
    clip: Rect,
    selections: &'a [DiffSpan],
    skip: usize,
    at: &'a dyn Fn(usize) -> f32,
}

fn draw_diff_whitespace(app: &App, frame: &mut Frame<'_>, ctx: &DiffWhitespaceCtx<'_>) {
    let whitespace = app.config.render_whitespace.unwrap_or_default();
    if whitespace == RenderWhitespace::None {
        return;
    }
    let trailing = trailing_whitespace(ctx.chars);
    for col in ctx.range.clone() {
        let Some(&c) = ctx.chars.get(col).filter(|c| matches!(c, ' ' | '\t')) else {
            continue;
        };
        let in_selection = || {
            let mut near = ctx.selections[ctx.skip..]
                .iter()
                .take_while(|s| s.0.0 <= ctx.line);
            near.any(|&(start, end)| start <= (ctx.line, col) && (ctx.line, col) < end)
        };
        if whitespace_shown(whitespace, col, trailing, in_selection) {
            let x = ctx.origin_x + (ctx.at)(col) * app.metrics.cell;
            if x > ctx.clip.right() {
                break;
            }
            let width = ((ctx.at)(col + 1) - (ctx.at)(col)) * app.metrics.cell;
            draw_whitespace_mark(app, frame, c, (x, ctx.y), width, ctx.clip);
        }
    }
}

struct DiffLineHighlightCtx<'a> {
    line: usize,
    chars: &'a [char],
    range: &'a std::ops::Range<usize>,
    last: bool,
    origin_x: f32,
    lead: f32,
    y: f32,
    clip: Rect,
    tab_width: usize,
    selections: &'a [DiffSpan],
    skip: usize,
    prefix: &'a std::cell::OnceCell<Vec<usize>>,
    at: &'a dyn Fn(usize) -> f32,
}

fn draw_diff_selections_and_highlights(
    app: &App,
    frame: &mut Frame<'_>,
    ctx: &DiffLineHighlightCtx<'_>,
) {
    let p = &app.palette;
    let lh = app.fonts.line_height;
    for &((l0, c0), (l1, c1)) in ctx.selections[ctx.skip..]
        .iter()
        .take_while(|s| s.0.0 <= ctx.line)
    {
        let from = if ctx.line == l0 { c0 } else { 0 };
        let to = if ctx.line == l1 {
            c1
        } else {
            ctx.chars.len() + 1
        };
        let x0 = ctx.origin_x + (ctx.at)(from) * app.metrics.cell;
        let x1 = ctx.origin_x
            + (ctx.at)(to) * app.metrics.cell
            + if to > ctx.chars.len() && ctx.last {
                app.metrics.cell * 0.5
            } else {
                0.0
            };
        if x1 > x0 {
            let rect = Rect::new(x0, ctx.y, x1 - x0, lh);
            let sel_color = if app.focus == Focus::Editor && app.window_active() {
                p.selection
            } else {
                p.selected_inactive
            };
            frame.rect_clipped(rect, sel_color, 0.0, ctx.clip);
        }
    }

    // 固定高亮画在选区底色上方，选中的文字仍能看到颜色。不折行时 `range` 是整行，只取
    // 窗口中可见的列：超长的行不必逐帧整行查找。
    let shown = if app.word_highlights.is_empty() {
        0..0
    } else {
        let prefix = ctx
            .prefix
            .get_or_init(|| text::prefix_cells(ctx.chars, ctx.tab_width));
        let cell_at = |x: f32| ((x - ctx.origin_x) / app.metrics.cell - ctx.lead).max(0.0) as usize;
        let (left, right) = (cell_at(ctx.clip.x), cell_at(ctx.clip.right()) + 1);
        let first = prefix.partition_point(|&c| c <= left).saturating_sub(1);
        let last = prefix.partition_point(|&c| c <= right);
        first.max(ctx.range.start)..last.min(ctx.range.end).max(first.max(ctx.range.start))
    };
    for (from, to, color) in marked_occurrences(app, ctx.chars, shown) {
        let x0 = ctx.origin_x + (ctx.at)(from) * app.metrics.cell;
        let x1 = ctx.origin_x + (ctx.at)(to) * app.metrics.cell;
        let rect = Rect::new(x0, ctx.y + 1.0, (x1 - x0).max(2.0), lh - 2.0);
        frame.rect_clipped(rect, color, 3.0, ctx.clip);
    }
}

struct InlineMarksCtx<'a> {
    view: &'a DiffView,
    hunk: Option<usize>,
    shade: Option<DiffShade>,
    side: usize,
    line: usize,
    chars: &'a [char],
    range: &'a std::ops::Range<usize>,
    origin_x: f32,
    y: f32,
    clip: Rect,
    at: &'a dyn Fn(usize) -> f32,
}

fn draw_diff_inline_marks(app: &App, frame: &mut Frame<'_>, ctx: &InlineMarksCtx<'_>) {
    let lh = app.fonts.line_height;
    // 改动的字符：行首缩进和仅含空白的部分不标记。
    if let (Some(h), Some(shade)) = (ctx.hunk, ctx.shade)
        && let Some(marks) = ctx.view.inline[h].as_ref()
    {
        let hunk = &ctx.view.hunks[h];
        let (lines, start) = if ctx.side == LEFT {
            (&marks.old, hunk.old.start)
        } else {
            (&marks.new, hunk.new.start)
        };
        let word = shade.word;
        let marks = lines.get(ctx.line - start).map_or(&[][..], Vec::as_slice);
        let marks = if plinth_editor::diff_view::marks_cover_line(ctx.chars, marks) {
            &[][..]
        } else {
            marks
        };
        for mark in marks {
            let end = mark.end.min(ctx.chars.len());
            let from = (mark.start..end)
                .find(|&c| !ctx.chars[c].is_whitespace())
                .unwrap_or(end);
            let to = (from..end)
                .rev()
                .find(|&c| !ctx.chars[c].is_whitespace())
                .map_or(from, |c| c + 1);
            if from >= to || to <= ctx.range.start || from >= ctx.range.end {
                continue;
            }
            let x0 = ctx.origin_x + (ctx.at)(from) * app.metrics.cell;
            let x1 = ctx.origin_x + (ctx.at)(to) * app.metrics.cell;
            let rect = Rect::new(x0, ctx.y + 2.0, (x1 - x0).max(2.0), lh - 4.0);
            frame.rect_clipped(rect, word, 3.0, ctx.clip);
        }
    }
}

struct TrailingCaretState {
    scroll_x: f32,
    carets_shown: bool,
    caret: (usize, usize),
    read_caret: Option<(usize, (usize, usize))>,
}

fn draw_diff_trailing_carets(
    app: &App,
    frame: &mut Frame<'_>,
    view: &DiffView,
    parts: &DiffParts,
    row_y: &dyn Fn(usize, usize) -> f32,
    state: TrailingCaretState,
) -> Option<Rect> {
    let TrailingCaretState {
        scroll_x,
        carets_shown,
        caret,
        read_caret,
    } = state;
    let body = parts.body;
    let lh = app.fonts.line_height;
    let (ascent, descent) = (app.metrics.mono.ascent, app.metrics.mono.descent);
    // 只读一侧的光标位于文件末尾换行符之后的空行时，绘制在最后一行下方。
    if let Some((side, (line, _))) = read_caret
        && view.row_of(side, line) == view.rows[side].len()
    {
        let y = row_y(side, view.rows[side].len());
        if y >= body.y && y < body.bottom() {
            let pane = parts.panes[side];
            caret_bar(
                app,
                frame,
                pane.text.x + DIFF_TEXT_PAD - scroll_x,
                y,
                pane.text,
            );
        }
    }

    // 光标位于文件末尾换行符之后的空行时，该行没有对应的显示行，绘制在最后一行下方。
    if carets_shown && view.row_of_new(caret.0) == view.row_count() {
        let y = row_y(RIGHT, view.row_count());
        if y >= body.y && y < body.bottom() {
            let pane = parts.panes[RIGHT];
            let band = Rect::new(pane.text.x, y, pane.text.w, lh);
            let x = pane.text.x + DIFF_TEXT_PAD - scroll_x;
            let baseline = baseline_in(band, ascent, descent);
            return Some(draw_caret(app, frame, x, y, baseline, pane.text));
        }
    }
    None
}

fn draw_diff_ribbons_and_empty(
    app: &App,
    frame: &mut Frame<'_>,
    view: &DiffView,
    parts: &DiffParts,
    row_y: &dyn Fn(usize, usize) -> f32,
) {
    let p = &app.palette;
    let lh = app.fonts.line_height;
    let body = parts.body;
    let unified = view.is_unified();

    // 一侧为空（新文件、已删除的文件）时整个文件是一处改动，带子一端为点、另一端为整个文件，
    // 绘制结果是整块颜色，因此不绘制带子，空的一侧也不绘制插入线。文件不存在或已删除时标题已注明；
    // 版本存在但内容为空时标题无法体现，中间显示「空文件」。
    let empty_side = [
        view.old.text.len_chars() == 0,
        view.new.text.len_chars() == 0,
    ];
    let sides = [&view.old, &view.new];
    for side in [LEFT, RIGHT]
        .into_iter()
        .filter(|&s| !unified && empty_side[s] && !sides[s].missing)
    {
        let note = t!("editor-diff-empty-file");
        let text = parts.panes[side].text;
        let w = frame.measure(FontKind::Ui, app.fonts.ui_small, note);
        let row = Rect::new(text.x, body.y + 2.0 * lh, text.w, lh);
        let x = text.x + ((text.w - w) / 2.0).max(DIFF_TEXT_PAD);
        ui_text_small(frame, app, x, row, note, p.text_muted, text);
    }

    // 带子：每段改动从左侧的改动行连接到右侧的改动行；一侧没有行时该侧绘制一道线。
    let ribbon = parts.ribbon;
    // 折叠的一段在两侧的位置不一定相同：用与折叠行相同的淡色底连接，表示两侧为同一段。
    if !unified {
        let fill = p.hover_fill().alpha(p.hover_fill().a * 0.6);
        let shade = DiffShade {
            line: fill,
            word: fill,
            edge: fill,
            mark: fill,
        };
        for &(left, right) in &view.fold_rows {
            let (l0, r0) = (row_y(LEFT, left), row_y(RIGHT, right));
            if (l0 + lh).max(r0 + lh) < body.y || l0.min(r0) > body.bottom() {
                continue;
            }
            draw_ribbon(frame, ribbon, (l0, l0 + lh), (r0, r0 + lh), shade, body);
        }
    }
    let hunks = if view.one_side_empty() {
        &[][..]
    } else {
        &view.hunks[..]
    };
    for (h, hunk) in hunks.iter().enumerate() {
        let (l, r) = (&view.hunk_rows[LEFT][h], &view.hunk_rows[RIGHT][h]);
        let (l0, l1) = (row_y(LEFT, l.start), row_y(LEFT, l.end));
        let (r0, r1) = (row_y(RIGHT, r.start), row_y(RIGHT, r.end));
        if l1.max(r1) < body.y || l0.min(r0) > body.bottom() {
            continue;
        }
        let shade = hunk_shade(p, hunk);
        if !unified {
            draw_ribbon(frame, ribbon, (l0, l1), (r0, r1), shade, body);
        }
        for (side, (y0, y1)) in [(LEFT, (l0, l1)), (RIGHT, (r0, r1))] {
            if y0 == y1 && !unified {
                let pane = parts.panes[side];
                let line = Rect::new(pane.rect.x, y0 - 0.5, pane.rect.w, 1.0);
                frame.rect_clipped(line, shade.edge, 0.0, body);
            }
        }
        if view.focus.is_some_and(|(focus, _)| focus == h) {
            for (side, span) in [(LEFT, (l0, l1)), (RIGHT, (r0, r1))] {
                // 单栏时另一侧的行显示在同一位置，没有行的一侧无需绘制插入线。
                if !unified || span.1 > span.0 {
                    draw_hunk_focus(app, frame, parts.panes[side].rect, span, body);
                }
            }
        }
    }
}

/// 在 `area` 内绘制一条带子：左端为 `left` 的上下沿，右端为 `right` 的上下沿，中间按 S 形曲线
/// 过渡。
///
/// 逐列绘制：每列一段底色，上下沿各一段与前一列相连的边线。抗锯齿笔画按像素计算距离，
/// 大块曲线每帧需要一到两毫秒；逐列矩形在滚动时每帧的绘制开销较小。
pub(in crate::view) fn draw_ribbon(
    frame: &mut Frame<'_>,
    area: Rect,
    left: (f32, f32),
    right: (f32, f32),
    shade: DiffShade,
    clip: Rect,
) {
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let at = |t: f32| {
        let s = ease(t);
        (
            left.0 + (right.0 - left.0) * s,
            left.1 + (right.1 - left.1) * s,
        )
    };
    // 每列宽半个逻辑像素：缩放倍数为 2 时恰为一个物理像素，边线不出现可见的台阶。
    const STEP: f32 = 0.5;
    let columns = (area.w / STEP).max(1.0) as usize;
    let mut previous = at(0.0);
    for k in 0..columns {
        let x = area.x + k as f32 * STEP;
        let (top, bottom) = at((k as f32 + 1.0) / columns as f32);
        if bottom > top {
            frame.rect_clipped(Rect::new(x, top, STEP, bottom - top), shade.line, 0.0, clip);
        }
        // 边线：从前一列的位置连接到本列，高度至少 1 逻辑像素。
        for (from, to) in [(previous.0, top), (previous.1, bottom)] {
            let (y0, y1) = (from.min(to), from.max(to));
            let rect = Rect::new(x, y0 - 0.5, STEP, (y1 - y0).max(1.0));
            frame.rect_clipped(rect, shade.edge, 0.0, clip);
        }
        previous = (top, bottom);
    }
}

/// 在编辑区的滚动条上标出每处改动在右侧的位置（概览标尺的 Git 改动一列）。
fn draw_overview(
    app: &mut App,
    frame: &mut Frame<'_>,
    view: &DiffView,
    parts: &DiffParts,
    index: usize,
) {
    let p = &app.palette.clone();
    let doc = &app.editor.documents[index];
    let scroll = (doc.scroll_line * f64::from(app.fonts.line_height)) as f32;
    let owner = doc.id.0;
    let total = view.scroll_rows().max(1);
    // 轨道从正文上沿开始，不含标题栏；绘制时差异已从文档中取出，`App::scroll_track` 无法识别。
    let track = Rect::new(
        app.layout.editor.x,
        parts.body.y,
        app.layout.editor.w,
        parts.body.h,
    );
    let content = editor_content_height(total, track.h, app.fonts.line_height);
    // 使用普通文件概览标尺的同一列和颜色，半透明的滑块绘制在上方。一侧为空（新文件、已删除的
    // 文件）时整个文件是一处改动，贯穿全长的色条不提供位置信息，因此不绘制。
    let ruler = Ruler::new(track, total);
    if !view.one_side_empty() {
        // 按滚动位置标记，与滑块使用相同的换算。
        for (i, hunk) in view.hunks.iter().enumerate() {
            let span = view.hunk_span(i);
            let rows = span.start.floor() as usize..span.end.ceil() as usize;
            ruler.mark(frame, GIT_LANE, rows, hunk_shade(p, hunk).mark);
        }
    }
    draw_scrollbar(
        app,
        frame,
        ScrollArea::Editor,
        owner,
        track,
        scroll,
        content,
    );

    // 两侧各一条水平滚动条，共用一个滚动位置。
    let scroll_x = app.editor.documents[index].scroll_x;
    let tab_width = app.editor.active_tab_width();
    let bars = DiffHScroll::of(parts, view, app.metrics.cell, tab_width);
    for (side, (area, _)) in DIFF_HSCROLL.into_iter().enumerate() {
        let bar = bars.thumb(side, scroll_x);
        let look = app.scrollbar_look(area, owner, scroll_x, bar.map(|(track, _)| track));
        if let Some((_, thumb)) = bar {
            draw_thumb(frame, p, thumb, look);
        }
    }
}

/// 把该侧第 `line` 行去掉换行符的内容读入 `chars`，最多 [`MAX_LINE_CHARS`] 个字符。
pub(in crate::view) fn line_chars(side: &DiffSide, line: usize, chars: &mut Vec<char>) {
    chars.clear();
    if line >= side.text.len_lines() {
        return;
    }
    chars.extend(
        side.text
            .line(line)
            .chars()
            .take_while(|c| *c != '\n' && *c != '\r')
            .take(MAX_LINE_CHARS),
    );
}
