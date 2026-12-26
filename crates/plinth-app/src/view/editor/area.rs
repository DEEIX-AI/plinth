//! 文本区：当前行、选区、各行的内容（见 `line`、`gutter`）和合并冲突的标题。
//!
//! 折叠或展开动画进行中按展开后的位置与高度绘制。

mod gutter;
mod line;

use plinth_core::text::Columns;
use plinth_core::wrap::Breaks;
use plinth_editor::Document;
use plinth_syntax::{Language, Token};

use super::*;
use crate::app::EditorHover;
use crate::app::FoldMotion;

/// 绘制当前文档的文本区，`index` 是它在 `documents` 中的位置。
///
/// # Panics
///
/// `index` 超出 `documents` 的范围时 panic。
pub(super) fn draw_text_area(app: &mut App, frame: &mut Frame<'_>, index: usize) {
    let layout = app.layout;

    // 折叠或展开动画进行中，按展开后的位置与高度绘制：临时替换为该状态的折叠与滚动位置，
    // 绘制后恢复。
    let mut motion = app
        .motion
        .fold_motion
        .take()
        .filter(|m| m.applies_to(&app.editor.documents[index]));
    if let Some(m) = &mut motion {
        let doc = &mut app.editor.documents[index];
        doc.swap_folds(&mut m.open);
        crate::app::scroll::swap_scroll_line(doc, &mut m.scroll);
    }
    let motion_ref = motion.as_ref();
    let lh = app.editor_line_height();
    let hidden = motion_ref.map_or(0.0, |m| m.hidden(lh));

    // `scroll_line` 以显示行计；折叠隐藏的行不显示，因此屏幕上显示的是文件中若干段连续的行。
    let scroll = app.editor_view_line(&app.editor.documents[index]);
    let doc = &mut app.editor.documents[index];
    let first_row = scroll.floor().max(0.0) as usize;
    // 动画中变化的行仅收起了一部分，因此下方额外绘制与这些行数量相同的行。
    let rows = (layout.text.h / lh).ceil() as usize + 1 + motion_ref.map_or(0, |m| m.rows.len());
    let segments = doc
        .folds()
        .segments(first_row, rows, doc.text().line_count());
    // CSV 按列对齐时需要每一列的起始位置。
    let tab_width = doc.tab_width(app.editor.tab_width);
    let columns = doc.columns(tab_width);
    let origin_x = layout.text.x + TEXT_PAD - doc.scroll_x;
    let span = (origin_x, layout.text.right(), app.metrics.cell);
    let read_cap = line_read_cap(doc, columns.is_some(), span, (layout.text.x, tab_width));
    let mut pending = false;
    let states: Vec<Option<LineState>> = segments
        .iter()
        .map(|range| {
            let start = doc.highlight_state(range.start, HIGHLIGHT_BUDGET);
            // 行未读全时，下一行的高亮状态无法由该行顺推：先推算到本段最后一行，绘制时逐行取用。
            if read_cap < MAX_LINE_BYTES {
                doc.highlight_state(range.end.saturating_sub(1), HIGHLIGHT_BUDGET);
            }
            // 精确的状态尚未推算到时（远距离跳转之后），先按附近的内容推算的近似状态着色。
            pending |= start.is_none();
            start.or_else(|| Some(doc.approx_highlight_state(range.start)))
        })
        .collect();
    app.caches.highlight_pending |= pending;
    // 鼠标在行号栏上时，所有可折叠的行都绘制箭头（已折叠的行始终绘制）。
    let foldable: Vec<usize> = if app.pointer.hover == Hover::Editor(EditorHover::Gutter) {
        let tab_width = doc.tab_width(app.editor.tab_width);
        doc.block_starts(segments.iter().flat_map(|r| r.clone()), tab_width)
    } else {
        Vec::new()
    };
    let mut brace_cache = app.caches.brace_cache;
    let brace = matching_brace(app, index, &mut brace_cache);
    app.caches.brace_cache = brace_cache;
    if !app.markdown_live() {
        app.refresh_source_spell_issues(false);
    }

    let mut scratch = Scratch::new();

    {
        let app = &*app;
        let doc = &app.editor.documents[index];
        let text = doc.text();
        let tab_width = doc.tab_width(app.editor.tab_width);
        let lh = app.editor_line_height();
        // 查找对象是分栏右侧的预览时，匹配位置属于预览文字，不在左侧标注。
        let show_matches = layout.search.h > 0.0 && !app.markdown_focused();

        let selection = doc.selection;
        let (caret_line, caret_col) = text.pos_to_line_col(selection.head);
        // 多光标：主选区以外、位于可见范围内的选区和光标（行，列）。光标可能有上万个，
        // 只取可见的部分。
        let shown_range = {
            let first = segments.first().map_or(0, |r| r.start);
            let end = segments.last().map_or(0, |r| r.end);
            let to = if end < text.line_count() {
                text.line_start(end)
            } else {
                text.end_pos()
            };
            text.line_start(first.min(text.line_count() - 1))..=to
        };
        let extra: Vec<Selection> =
            visible_selections(doc.extra_selections(), &shown_range).to_vec();
        let extra_carets: Vec<(usize, usize)> = extra
            .iter()
            .filter(|s| shown_range.contains(&s.head))
            .map(|s| text.pos_to_line_col(s.head))
            .collect();

        let indent_unit = match doc.indent() {
            Indent::Tabs => tab_width,
            Indent::Spaces(n) => n,
        };
        let visible = segments.first().map_or(0, |r| r.start)..segments.last().map_or(0, |r| r.end);
        // 专注模式：计算聚焦的行范围，以及按句专注时的精确字符范围。
        let FocusRanges {
            lines: focus,
            sentence: focus_sentence,
            hover: hover_para,
        } = compute_focus_ranges(app, doc);
        let markdown_styled = app.markdown_source_styled(doc);
        let frontmatter_end = if markdown_styled && visible.start < 128 {
            detect_frontmatter_end(text)
        } else {
            None
        };
        let active_table = if markdown_styled {
            detect_active_table(text, caret_line, caret_col)
        } else {
            None
        };
        let screen = Screen {
            app,
            doc,
            segments: &segments,
            visible: visible.clone(),
            first_row,
            offset: (scroll - first_row as f64) as f32 * lh,
            motion: motion_ref,
            hidden,
            turning: motion_ref.map(|m| (doc.line_of_row(m.rows.start - 1), m.reveal())),
            text_rect: layout.text,
            gutter: layout.gutter,
            editor: layout.editor,
            origin_x,
            read_cap,
            cell: app.metrics.cell,
            lh,
            tab_width,
            // 缩进参考线使用该文件自身的缩进宽度，与按 Tab 键插入的缩进一致。
            indent_unit,
            active_guide: line::active_guide(text, caret_line, &visible, tab_width, indent_unit),
            columns: columns.as_deref(),
            language: doc.highlighter.language(),
            focused: app.focus == Focus::Editor,
            show_matches,
            // 光标所在的词在屏幕上其他位置的出现。查找条打开时只标注查找结果，避免两种底色混杂；
            // 屏幕上只有该词本身时不标注。
            occurrences: (!show_matches)
                .then(|| Occurrences::of(doc))
                .flatten()
                .filter(|o| o.count(text, &segments) >= 2),
            brace,
            foldable: &foldable,
            selection,
            extra: &extra,
            caret_line,
            caret_col,
            extra_carets: &extra_carets,
            focus_sentence,
            markdown_styled,
            frontmatter_end,
            active_table,
        };

        screen.draw_current_lines(frame);
        screen.draw_jump_pulse(frame);
        screen.draw_selections(frame);

        // 动画中变化的行：位置不变，只显示动画已展开的部分；起始行的箭头随进度旋转。
        let curtain = motion_ref.map(|m| {
            let top = screen.top_of(m.rows.start) as f32;
            let h = m.rows.len() as f32 * lh - hidden;
            Rect::new(layout.editor.x, top, layout.editor.w, h.max(0.0))
        });
        // 每一段都从行首的高亮状态开始绘制：精确状态，或尚未推算到时的近似状态。
        let mut callout_buf: Vec<char> = Vec::new();
        for (range, start) in segments.iter().zip(&states) {
            let mut state = start.unwrap_or(LineState::Normal);
            let mut callout_alert = if screen.markdown_styled {
                initial_callout_alert(text, range.start, &mut callout_buf)
            } else {
                None
            };
            text.visit_lines(range.start, read_cap, |line, line_start, content| {
                if line >= range.end {
                    return ControlFlow::Break(());
                }
                if read_cap < MAX_LINE_BYTES {
                    state = doc.known_highlight_state(line).unwrap_or(state);
                }
                let line_callout = if screen.markdown_styled {
                    let trimmed = content.trim_start();
                    if !trimmed.starts_with('>') {
                        callout_alert = None;
                    } else if trimmed.contains("[!") {
                        callout_buf.clear();
                        callout_buf.extend(content.chars().take(MAX_LINE_CHARS));
                        if let Some((idx, ..)) =
                            super::markdown_source::detect_callout_alert(&callout_buf)
                        {
                            callout_alert = Some(idx);
                        }
                    }
                    callout_alert
                } else {
                    None
                };
                let mut draw = |frame: &mut Frame<'_>| {
                    scratch.callout_alert = line_callout;
                    screen.draw_line(frame, &mut scratch, line, line_start, content, &mut state)
                };
                let in_focus = match focus {
                    Some((first, last)) => line >= first && line <= last,
                    None => true,
                };
                let in_hover = hover_para.is_some_and(|(h0, h1)| line >= h0 && line <= h1);
                let opacity = if in_focus || in_hover {
                    1.0
                } else {
                    app.palette.focus_dim
                };
                frame.with_opacity(opacity, |frame| {
                    match curtain.filter(|_| screen.in_curtain(line)) {
                        Some(curtain) => frame.within(curtain, draw),
                        None => draw(frame),
                    }
                });
                ControlFlow::Continue(())
            });
        }
    }

    app.hits.folded = scratch.folded_hits;
    app.hits.long_lines = scratch.long_hits;
    app.hits.source_tasks = scratch.task_hits;
    draw_sticky(app, frame, index);
    let mut overlay_out = super::source_widgets::SourceOverlayOut {
        table_actions: std::mem::take(&mut app.hits.source_table_actions),
        fence_blocks: std::mem::take(&mut app.hits.source_fence_blocks),
        fence_actions: std::mem::take(&mut app.hits.source_fence_actions),
        preview: std::mem::take(&mut app.caches.source_preview),
    };
    super::source_widgets::draw_all_source_overlays(
        &*app,
        frame,
        index,
        &scratch.fence_track,
        &mut overlay_out,
    );
    app.hits.source_table_actions = overlay_out.table_actions;
    app.hits.source_fence_blocks = overlay_out.fence_blocks;
    app.hits.source_fence_actions = overlay_out.fence_actions;
    app.caches.source_preview = overlay_out.preview;
    minimap::draw_minimap(app, frame, index);
    // 滚动条绘制在固定行的上层，使滚动条从上到下是完整的一条。
    draw_editor_scrollbar(app, frame, index);

    if let Some(mut m) = motion {
        let doc = &mut app.editor.documents[index];
        doc.swap_folds(&mut m.open);
        crate::app::scroll::swap_scroll_line(doc, &mut m.scroll);
        app.motion.fold_motion = Some(m);
    }

    if scratch.ime_cursor.is_some() {
        app.ime.cursor = scratch.ime_cursor;
    }
}

/// 一帧里绘制文本区时各行共用的数据。
struct Screen<'a> {
    app: &'a App,
    doc: &'a Document,
    /// 屏幕上显示的各段连续的行（文件中的行号）；`visible` 是从第一段开头到最后一段末尾的范围。
    segments: &'a [Range<usize>],
    visible: Range<usize>,
    /// 第一个显示行，以及该行顶边超出文本区上沿的距离（逻辑像素）。
    first_row: usize,
    offset: f32,
    /// 折叠或展开动画、变化的行尚未显示的高度，以及起始行的箭头（行，展开的比例）。
    motion: Option<&'a FoldMotion>,
    hidden: f32,
    turning: Option<(usize, f32)>,
    text_rect: Rect,
    gutter: Rect,
    editor: Rect,
    /// 每行第 0 个单元格的 x 坐标（已减去横向滚动）。
    origin_x: f32,
    /// 逐行读取的字节上限（字节），见 `line_read_cap`。
    read_cap: usize,
    /// 一个单元格的宽度（逻辑像素）。
    cell: f32,
    lh: f32,
    /// 制表符展开的宽度（单元格）。
    tab_width: usize,
    /// 缩进参考线的间隔（单元格）。
    indent_unit: usize,
    /// 光标所在代码块的参考线（所在的格与覆盖的行范围），加深绘制；见 `line::active_guide`。
    active_guide: Option<(usize, Range<usize>)>,
    /// CSV 按列对齐时各列的位置。
    columns: Option<&'a Columns>,
    language: &'static Language,
    /// 是否绘制光标；仅编辑区有焦点时为真。
    focused: bool,
    /// 是否标注查找结果。
    show_matches: bool,
    occurrences: Option<Occurrences>,
    /// 光标旁的括号和与之配对的括号（字符偏移）。
    brace: Option<(usize, usize)>,
    /// 绘制折叠箭头的行（鼠标在行号栏上时）。
    foldable: &'a [usize],
    /// 主选区，以及位于可见范围内的其余选区和光标（行，列）。
    selection: Selection,
    extra: &'a [Selection],
    caret_line: usize,
    caret_col: usize,
    extra_carets: &'a [(usize, usize)],
    focus_sentence: Option<Range<usize>>,
    markdown_styled: bool,
    frontmatter_end: Option<usize>,
    active_table: Option<ActiveTable>,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct ActiveTable {
    pub(super) header_line: usize,
    pub(super) end_line: usize,
    pub(super) active_col: usize,
}

/// 行尾可点击的区域及其所在的行。
type LineHits = plinth_cpui::HitMap<usize>;

/// 逐行绘制时复用的缓冲区，以及从各行收集的结果。
struct Scratch {
    chars: Vec<char>,
    /// 按列对齐时各字符的单元格位置和所属的列。
    cells: Vec<usize>,
    fields: Vec<usize>,
    tokens: Vec<Token>,
    number: String,
    /// 上一个非空行的缩进（单元格）；空行按该缩进绘制缩进参考线。
    guide_indent: usize,
    /// 折叠行之后的小块及其所在的行，点击小块后展开。
    folded_hits: LineHits,
    /// 截断说明中「显示整行」的位置及其所在的行。
    long_hits: LineHits,
    /// 源码模式任务复选框 `[ ]` / `[x]` 的点击区域及内部字符偏移。
    task_hits: LineHits,
    /// 主光标的位置；输入法候选框跟随该位置。
    ime_cursor: Option<Rect>,
    /// Markdown 源码语法降噪与行内样式覆盖层。
    md_overlay: super::markdown_source::SourceOverlay,
    /// 当前行的 GFM Callout 类型下标（跨引用块续行继承）。
    callout_alert: Option<usize>,
    /// 本帧绘制的可见围栏代码块纵向区间。
    fence_track: Vec<super::source_widgets::VisibleFence>,
}

impl Scratch {
    fn new() -> Self {
        Self {
            chars: Vec::with_capacity(256),
            cells: Vec::new(),
            fields: Vec::new(),
            tokens: Vec::with_capacity(32),
            number: String::new(),
            guide_indent: 0,
            folded_hits: plinth_cpui::HitMap::new(),
            long_hits: plinth_cpui::HitMap::new(),
            task_hits: plinth_cpui::HitMap::new(),
            ime_cursor: None,
            md_overlay: super::markdown_source::SourceOverlay::default(),
            callout_alert: None,
            fence_track: Vec::new(),
        }
    }
}

/// 正在绘制的一行。
///
/// 按整行断开的长行只取屏幕上可见的若干段（行内窗口，见 `Document::line_window`）：此时
/// `line_start`、`chars`、`breaks`、`y` 等均以窗口开头为准，`origin`、`first_part` 给出窗口在
/// 整行中的位置。不换行时显示整行的超长行只取可见的列（`Document::long_line_span`），`base`
/// 给出这些字符之前的显示列数。其他行的窗口即整行。
struct Row<'r> {
    line: usize,
    /// 整行行首的字符偏移。
    origin: usize,
    /// `chars` 起止处的字符偏移（末尾为截断后的位置）。
    line_start: usize,
    line_end: usize,
    /// `chars` 的第一段在整行中的段号（从 0 起），以及 `chars` 是否到行尾为止。
    first_part: usize,
    ends: bool,
    /// 只有一段时第 0 个单元格的 x 坐标，以及 `chars` 的第一个字符所在的单元格。
    ///
    /// 只取可见列的超长行以 `chars` 之前最近的制表位为第 0 格：制表符的宽度不变，坐标也不必由
    /// 数千万像素之外的行首算起（`f32` 在该量级上只能精确到几个像素）。其他行即行首和 0。
    x0: f32,
    base: usize,
    /// `chars` 第一段的顶边和基线。
    y: f32,
    baseline: f32,
    /// 行号、书签、折叠箭头在行号栏中的顶边和基线（见 `Screen::draw_line`）。
    gutter_y: f32,
    gutter_baseline: f32,
    slice: RopeSlice<'r>,
    /// 整行的开头部分，用于计算缩进。
    head: RopeSlice<'r>,
    /// 绘制的字符（过长的行只取开头部分），以及是否已截断。
    chars: &'r [char],
    truncated: bool,
    /// 与编辑区相交的段（左闭右开）。
    parts: Range<usize>,
    /// 自动换行时的分段。
    breaks: Breaks,
    /// 按列对齐时各字符的单元格位置、所属的列和分隔符。
    aligned: Option<(&'r [usize], &'r [usize], char)>,
    /// 本行是否已折叠。
    collapsed: bool,
    /// 第 `i` 项是 `chars` 的前 `i` 个字符末尾所在的单元格（含 `base`）；首次使用时计算
    /// （见 `Screen::place`），一行中的标记无论多少只计算一次。
    prefix: std::cell::OnceCell<Vec<usize>>,
}

impl Row<'_> {
    /// 可见各段覆盖的列（行内字符序号，左闭右开）；只有一段时为整行。
    ///
    /// 按整行断开的长行可达数 MB，标记和空白只在这些列内计算。
    fn shown_cols(&self) -> Range<usize> {
        let len = self.chars.len();
        let rows = self.breaks.rows();
        if rows == 1 {
            return 0..len;
        }
        let end = match self.parts.end {
            end if end < rows => self.breaks.start_of(end),
            _ => len,
        };
        let start = self.breaks.start_of(self.parts.start.min(rows - 1));
        start.min(len)..end.min(len)
    }
}

impl Screen<'_> {
    /// 行 `line` 是否显示（没有被折叠隐藏）。
    fn shown(&self, line: usize) -> bool {
        self.segments.iter().any(|r| r.contains(&line))
    }

    /// 显示行 `row` 的顶边，不计动画中收起的高度。
    ///
    /// 按 `f64` 计算：显示行号可超过 2²⁴，`f32` 无法逐一表示。
    fn top_of(&self, row: usize) -> f64 {
        let rows = row as f64 - self.first_row as f64;
        f64::from(self.text_rect.y) + rows * f64::from(self.lh) - f64::from(self.offset)
    }

    /// 行 `line` 第一段的顶边。
    ///
    /// 长行的第一段可在屏幕之外数亿像素处，加上段的偏移之后才能转为 `f32`（见 [`Self::part_y`]）。
    fn line_y(&self, line: usize) -> f64 {
        let row = self.doc.row_of(line);
        let shift = match self.motion {
            Some(m) if row >= m.rows.end => self.hidden,
            _ => 0.0,
        };
        self.top_of(row) - f64::from(shift)
    }

    /// [`Self::line_y`] 转为 `f32`，用于第一段在屏幕附近的行。
    fn row_y(&self, line: usize) -> f32 {
        self.line_y(line) as f32
    }

    /// 行 `line` 第 `part` 段的顶边。
    fn part_y(&self, line: usize, part: usize) -> f32 {
        (self.line_y(line) + part as f64 * f64::from(self.lh)) as f32
    }

    /// 行 `line` 是否属于动画中变化的行。
    fn in_curtain(&self, line: usize) -> bool {
        self.motion
            .is_some_and(|m| m.rows.contains(&self.doc.row_of(line)))
    }

    /// 为每个光标所在的显示段（自动换行时的一个显示行）绘制当前行底色，同一段只绘制一次。
    ///
    /// 带选区的光标不绘制：整行底色叠在选区下方时，无法分辨选中的范围。其余光标已按位置排序，
    /// 落在同一段的光标相邻，只需与前一个比较；主光标所在的段已经绘制过。
    fn draw_current_lines(&self, frame: &mut Frame<'_>) {
        let primary = (
            self.caret_line,
            self.doc.part_of(self.caret_line, self.caret_col),
        );
        let drawn = self.selection.is_empty().then_some(primary);
        if let Some(row) = drawn {
            self.draw_current_line(frame, row);
        }
        let mut previous = drawn;
        let text = self.doc.text();
        // 断行结果按行计算一次：同一行上的多个光标在 `extra` 中相邻，屏幕外的行不计算。
        // 有行内索引的长行不计算整行断点，按光标所在的窗口换算段号。
        let mut breaks = None;
        for s in self.extra.iter().filter(|s| s.is_empty()) {
            let (line, col) = text.pos_to_line_col(s.head);
            if !self.visible.contains(&line) {
                continue;
            }
            if breaks.as_ref().is_none_or(|&(l, _)| l != line) {
                let whole = (!self.doc.is_long_line(line)).then(|| self.doc.line_breaks(line));
                breaks = Some((line, whole));
            }
            let part = match &breaks {
                Some((_, Some(line_breaks))) => line_breaks.row_of(col),
                _ => self.doc.part_of(line, col),
            };
            let row = (line, part);
            if Some(row) != drawn && Some(row) != previous {
                self.draw_current_line(frame, row);
            }
            previous = Some(row);
        }
    }

    /// 为行 `line` 的第 `part` 段铺当前行底色。
    fn draw_current_line(&self, frame: &mut Frame<'_>, (line, part): (usize, usize)) {
        if !self.shown(line) {
            return;
        }
        let y = self.part_y(line, part);
        let row = self.app.editor_row_band(y, self.lh);
        frame.rect_clipped(row, self.app.palette.current_line, RADIUS_ROW, self.editor);
    }

    /// 外部唤起跳转定位时在目标行绘制淡出的强调色脉冲底纹。
    fn draw_jump_pulse(&self, frame: &mut Frame<'_>) {
        let Some((doc_id, line, clock)) = self.app.motion.jump_pulse else {
            return;
        };
        if doc_id != self.doc.id || !self.shown(line) {
            return;
        }
        let parts = self.doc.rows_of(line).max(1);
        let editor = self.editor;
        let accent = self.app.palette.accent;
        let color = accent.alpha(accent.a * 0.22 * clock.fade_out());
        for part in 0..parts {
            let y = self.part_y(line, part);
            let row = self.app.editor_row_band(y, self.lh);
            frame.rect_clipped(row, color, RADIUS_ROW, editor);
        }
    }

    /// 绘制主选区和其余选区。
    fn draw_selections(&self, frame: &mut Frame<'_>) {
        let row_y = |line: usize| self.row_y(line);
        let line_y = |line: usize| self.line_y(line);
        let selections = std::iter::once(&self.selection).chain(self.extra);
        for &selection in selections {
            if selection.is_empty() {
                continue;
            }
            let (app, segments, columns, origin_x) =
                (self.app, self.segments, self.columns, self.origin_x);
            if self.doc.is_wrapping() {
                draw_wrapped_selection(app, frame, selection, segments, origin_x, &line_y);
            } else {
                draw_selection(app, frame, selection, segments, columns, origin_x, &row_y);
            }
        }
    }
}

/// 返回 `all`（按位置排序、互不重叠的选区）中与位置范围 `shown` 相交的部分。
///
/// 以二分查找确定两端，避免每帧逐个比较：光标可能有上万个，可见的只有数十个。
pub(super) fn visible_selections<'a>(
    all: &'a [Selection],
    shown: &std::ops::RangeInclusive<usize>,
) -> &'a [Selection] {
    let first = all.partition_point(|s| s.to() < *shown.start());
    let last = first + all[first..].partition_point(|s| s.from() <= *shown.end());
    &all[first..last]
}

struct FocusRanges {
    lines: Option<(usize, usize)>,
    sentence: Option<Range<usize>>,
    hover: Option<(usize, usize)>,
}

/// 计算专注模式下的聚焦行范围、句内高亮范围以及鼠标悬停段落的行范围。
fn compute_focus_ranges(app: &App, doc: &Document) -> FocusRanges {
    let empty = FocusRanges {
        lines: None,
        sentence: None,
        hover: None,
    };
    if !app.markdown_focus() || app.focus != Focus::Editor {
        return empty;
    }
    let text = doc.text();
    let Some(rope) = text.rope() else {
        return empty;
    };
    let hover = app.motion.focus_hover_line.and_then(|hover_line| {
        if hover_line >= text.line_count() {
            return None;
        }
        Some(crate::app::preview::markdown::paragraph_lines(
            rope,
            text.line_start(hover_line),
        ))
    });
    match app.markdown_focus_mode() {
        plinth_config::FocusMode::Off => empty,
        plinth_config::FocusMode::Paragraph => FocusRanges {
            lines: Some(crate::app::preview::markdown::paragraph_lines(
                rope,
                doc.selection.head,
            )),
            sentence: None,
            hover,
        },
        plinth_config::FocusMode::Sentence => {
            let sent = plinth_richtext::sentence_char_range(rope, doc.selection.head);
            let lines = if sent.start < sent.end {
                (
                    text.pos_to_line_col(sent.start).0,
                    text.pos_to_line_col(sent.end - 1).0,
                )
            } else {
                let l = text.pos_to_line_col(doc.selection.head).0;
                (l, l)
            };
            FocusRanges {
                lines: Some(lines),
                sentence: (sent.start < sent.end).then_some(sent),
                hover,
            }
        }
    }
}

/// 围绕光标行 `caret_line` 在上下最多 256 行内定位连续 GFM 表格与光标所在列。
fn detect_active_table(
    text: &impl Lines,
    caret_line: usize,
    caret_col: usize,
) -> Option<ActiveTable> {
    let (header_line, end_line) =
        crate::app::editor::markdown_table::detect_table_at_line(text, caret_line)?;
    let caret_chars: Vec<char> = text
        .line_prefix(caret_line, MAX_LINE_BYTES)
        .slice()
        .chars()
        .take(MAX_LINE_CHARS)
        .collect();
    let active_col = crate::app::editor::markdown_table::table_col_at(&caret_chars, caret_col)?;
    Some(ActiveTable {
        header_line,
        end_line,
        active_col,
    })
}

/// 若文档首行是 YAML `---` 或 TOML `+++` 且在前 128 行内存在闭合分隔行，返回闭合行号。
fn detect_frontmatter_end(text: &impl Lines) -> Option<usize> {
    if text.line_count() < 2 {
        return None;
    }
    let delim = frontmatter_fence_char(text.line_prefix(0, MAX_LINE_BYTES).slice())?;
    let is_yaml = delim == '-';
    let limit = text.line_count().min(128);
    for line in 1..limit {
        let content = text.line_prefix(line, MAX_LINE_BYTES);
        if trimmed_eq_fence(content.slice(), delim, is_yaml) {
            return Some(line);
        }
    }
    None
}

fn frontmatter_fence_char(slice: RopeSlice<'_>) -> Option<char> {
    let mut it = slice.chars().skip_while(|c| c.is_whitespace());
    let (Some(a), Some(b), Some(c)) = (it.next(), it.next(), it.next()) else {
        return None;
    };
    let is_fence = (a == '-' && b == '-' && c == '-') || (a == '+' && b == '+' && c == '+');
    (is_fence && it.all(char::is_whitespace)).then_some(a)
}

fn trimmed_eq_fence(slice: RopeSlice<'_>, delim: char, allow_dots: bool) -> bool {
    let mut it = slice.chars().skip_while(|c| c.is_whitespace());
    let (Some(a), Some(b), Some(c)) = (it.next(), it.next(), it.next()) else {
        return false;
    };
    let is_mark = (a == delim && b == delim && c == delim)
        || (allow_dots && a == '.' && b == '.' && c == '.');
    is_mark && it.all(char::is_whitespace)
}

/// 从 `start_line` 向上回溯当前连续引用块（最多 32 行），返回最近的 GFM Callout 类型下标。
fn initial_callout_alert(
    text: &impl Lines,
    start_line: usize,
    buf: &mut Vec<char>,
) -> Option<usize> {
    let mut line = start_line;
    let mut steps = 0;
    while line > 0 && steps < 32 {
        line -= 1;
        steps += 1;
        let content = text.line_prefix(line, MAX_LINE_BYTES);
        let slice = content.slice();
        if slice.chars().find(|c| !c.is_whitespace()) != Some('>') {
            break;
        }
        buf.clear();
        buf.extend(slice.chars().take(MAX_LINE_CHARS));
        if let Some((idx, ..)) = super::markdown_source::detect_callout_alert(buf) {
            return Some(idx);
        }
    }
    None
}
