//! 表格原文中的单元格：可编辑的预览中光标所在的单元格显示原文，Tab、⇧Tab、回车在单元格之间
//! 移动，在最后一行继续向下时新增一行，连续录入无需切换到工具栏。
//!
//! 另外还处理插入、删除行和列，修改列的对齐方式（[`change`]）。切分只用当前原文（GFM 的
//! 规则：`|` 分格，`\|` 不分；两头的 `|` 可有可无），不依赖解析结果，输入快于后台解析时也正确。

use crate::ParseOptions;
use std::borrow::Cow;
use std::ops::{Range, RangeInclusive};

use memchr::{memchr, memrchr};

/// 一行里的一个单元格。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    /// 两个 `|` 之间的范围（字节偏移，相对这一行）。
    pub segment: Range<usize>,
    /// 内容（去掉两边的空白）的范围（字节偏移，相对这一行）。
    ///
    /// 空单元格是内容应当出现的位置（左侧空白之后）的空范围。
    pub content: Range<usize>,
}

/// 切分表格的一行 `line`（不含换行符），返回这一行的各个单元格。
pub fn cells(opts: ParseOptions, line: &str) -> Vec<Cell> {
    let bytes = line.as_bytes();
    let mut pipes = Vec::new();
    let mut spans = super::math_source::table_spans(opts, line)
        .into_iter()
        .peekable();
    let mut escaped = false;
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'|' && !escaped {
            while spans.next_if(|span| span.end <= i).is_some() {}
            if !spans.peek().is_some_and(|span| span.contains(&i)) {
                pipes.push(i);
            }
        }
        escaped = b == b'\\' && !escaped;
    }
    // GFM padding is ASCII whitespace. Ideographic and non-breaking spaces
    // are cell content, including when a cell consists entirely of them.
    let lead = line.len() - line.trim_ascii_start().len();
    let trail = line.trim_ascii_end().len();
    let mut bounds = Vec::with_capacity(pipes.len() + 2);
    // 开头没有 `|` 时第一格从行首起，末尾没有 `|` 时最后一格到行尾止。
    if pipes.first() != Some(&lead) {
        bounds.push(None);
    }
    bounds.extend(pipes.iter().map(|&p| Some(p)));
    if pipes.last().is_none_or(|&p| p + 1 != trail) {
        bounds.push(None);
    }
    bounds
        .windows(2)
        .map(|w| {
            let start = w[0].map_or(lead, |p| p + 1);
            let end = w[1].unwrap_or(trail).max(start);
            let inner = &line[start..end];
            let trimmed = inner.trim_ascii_start();
            let content = if trimmed.is_empty() {
                let at = start + inner.chars().next().map_or(0, char::len_utf8);
                at..at
            } else {
                end - trimmed.len()..start + inner.trim_ascii_end().len()
            };
            Cell {
                segment: start..end,
                content,
            }
        })
        .collect()
}

/// 是否为表头下面那一行（`|---|:--:|`）。
pub fn is_delimiter(line: &str) -> bool {
    let bytes = line.trim_ascii().as_bytes();
    if bytes.is_empty() {
        return false;
    }
    let start = usize::from(bytes[0] == b'|');
    let end = if bytes.len() > start
        && bytes[bytes.len() - 1] == b'|'
        && (bytes.len() < 2 || bytes[bytes.len() - 2] != b'\\')
    {
        bytes.len() - 1
    } else {
        bytes.len()
    };
    let mut seg_start = start;
    let mut count = 0usize;
    let mut i = start;
    let mut escaped = false;
    loop {
        let at_end = i >= end;
        if at_end || (bytes[i] == b'|' && !escaped) {
            let mut s = seg_start;
            let mut e = i;
            while s < e && bytes[s].is_ascii_whitespace() {
                s += 1;
            }
            while e > s && bytes[e - 1].is_ascii_whitespace() {
                e -= 1;
            }
            if s < e && bytes[s] == b':' {
                s += 1;
            }
            if e > s && bytes[e - 1] == b':' {
                e -= 1;
            }
            if s >= e || !bytes[s..e].iter().all(|&b| b == b'-') {
                return false;
            }
            count += 1;
            if at_end {
                break;
            }
            seg_start = i + 1;
            escaped = false;
        } else {
            escaped = bytes[i] == b'\\' && !escaped;
        }
        i += 1;
    }
    count > 0
}

/// 光标在单元格之间移动的一步。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Tab 键：移到下一格，行末时移到下一行的第一格。
    Next,
    /// ⇧Tab 键：移到上一格。
    Previous,
    /// 回车键：移到下一行的同一列。
    Down,
}

/// 走一步的结果：要插入的行和要走到的单元格。
///
/// 先在 `insert` 处插入一行（在最后一行继续向下时），再选中 `select`（插入之后的偏移，空
/// 单元格是一个位置）。偏移都相对表格原文 `text` 的起点。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// 要插入的新行：插入位置和文字（以换行符开头）。
    pub insert: Option<(usize, String)>,
    /// 插入之后要选中的单元格内容。
    pub select: Range<usize>,
    /// 源码省略的目标列，仅在用户写入时补齐。此时 `select` 位于行尾。
    pub missing_col: Option<usize>,
}

/// 返回光标在表格原文 `text` 的 `caret` 处（字节偏移）按 `step` 走到的单元格。
///
/// 光标在表头下面那一行或不在任何一格中时返回 `None`。
pub fn step(opts: ParseOptions, text: &str, caret: usize, step: Step) -> Option<Target> {
    let bytes = text.as_bytes();
    let start = memrchr(b'\n', bytes.get(..caret)?).map_or(0, |i| i + 1);
    let end = memchr(b'\n', &bytes[caret..]).map_or(text.len(), |i| caret + i);
    let before =
        text[..start.saturating_sub(1)]
            .rsplit('\n')
            .scan(start.saturating_sub(1), |end, line| {
                let offset = *end - line.len();
                *end = offset.saturating_sub(1);
                Some((offset, line))
            });
    let after = text
        .get(end + 1..)
        .into_iter()
        .flat_map(|s| s.split('\n'))
        .scan(end + 1, |start, line| {
            let offset = *start;
            *start += line.len() + 1;
            Some((offset, line))
        });
    let separator = memchr(b'\n', bytes)? + 1;
    let layout = TableLayout::new(opts, text[separator..].lines().next()?);
    step_in_rows(
        opts,
        caret,
        step,
        (start, &text[start..end]),
        before,
        after,
        (layout, separator, None),
    )
}

/// The leaf starts after the header's quote markers. Only the separator
/// reliably tells us how many markers belong to the surrounding block.
#[derive(Clone, Copy)]
pub struct TableLayout<'a> {
    prefix: &'a str,
    depth: usize,
    /// Number of columns declared by the separator.
    pub width: usize,
}

impl<'a> TableLayout<'a> {
    /// Read just the separator, including its container prefix.
    pub fn new(opts: ParseOptions, separator: &'a str) -> Self {
        let quotes = crate::enter::quote_prefix_bytes(separator, usize::MAX);
        let end = separator.len() - separator[quotes..].trim_start_matches([' ', '\t']).len();
        let (prefix, body) = separator.split_at(end);
        Self {
            prefix,
            depth: prefix.matches('>').count(),
            width: cells(opts, body).len(),
        }
    }

    /// Prefix for a new row or the paragraph following this table.
    pub fn margin(&self) -> &'a str {
        self.prefix
    }

    /// Return the source offset and content without the outer container or line ending.
    pub fn row<'r>(&self, at: usize, line: &'r str) -> (usize, &'r str) {
        let line = line.trim_end_matches(['\r', '\n']);
        let skip = if at == 0 {
            0
        } else if line.starts_with(self.prefix) {
            self.prefix.len()
        } else {
            crate::enter::quote_prefix_bytes(line, self.depth)
        };
        (at + skip, &line[skip..])
    }
}

/// Locate the cell to reveal while editing. Only the separator and the
/// current row need to be tokenized, even for very long tables.
pub fn focused_cell(
    opts: ParseOptions,
    text: &str,
    caret: usize,
) -> Option<(usize, usize, Range<usize>)> {
    let before = text.get(..caret)?;
    let line = memchr::memchr_iter(b'\n', before.as_bytes()).count();
    if line == 1 {
        return None;
    }
    let start = memrchr(b'\n', before.as_bytes()).map_or(0, |i| i + 1);
    let raw = text[start..].lines().next()?;
    let layout = TableLayout::new(opts, text.lines().nth(1)?);
    let (base, body) = layout.row(start, raw);
    let offset = caret.checked_sub(base)?;
    if body.trim_ascii().is_empty() || offset > body.len() {
        return None;
    }
    let row = cells(opts, body);
    let col = column_at(&row, offset, layout.width);
    let segment = &row.get(col)?.segment;
    Some((
        line.saturating_sub(1),
        col,
        base + segment.start..base + segment.end,
    ))
}

/// 在当前行与惰性相邻行中走一步，最后一项为表格布局、分隔行起点和当前省略列。
/// 针对同一行尾的多个省略格，`missing_col` 提供当前的视觉列号。
pub fn step_in_rows<S: AsRef<str>>(
    opts: ParseOptions,
    caret: usize,
    step: Step,
    (start, line): (usize, S),
    before: impl Iterator<Item = (usize, S)>,
    after: impl Iterator<Item = (usize, S)>,
    (layout, separator, missing_col): (TableLayout<'_>, usize, Option<usize>),
) -> Option<Target> {
    // Only physical line two is hidden. A header or data row may also contain only dashes.
    if start == separator {
        return None;
    }
    let width = layout.width;
    let (start, line) = layout.row(start, line.as_ref());
    let offset = caret.checked_sub(start)?;
    if width == 0 || offset > line.len() || line.trim_ascii().is_empty() {
        return None;
    }
    let current = cells(opts, line);
    let col = missing_col
        .filter(|&col| col < width && col >= current.len())
        .unwrap_or_else(|| column_at(&current, offset, width));
    let end = start + line.len();
    match step {
        Step::Next if col + 1 < width => Some(target(&current, start, end, col + 1)),
        Step::Previous if col > 0 => Some(target(&current, start, end, col - 1)),
        Step::Previous => {
            for (at, row) in before {
                if at == separator {
                    continue;
                }
                let (at, line) = layout.row(at, row.as_ref());
                if !line.trim_ascii().is_empty() {
                    return Some(target(&cells(opts, line), at, at + line.len(), width - 1));
                }
            }
            Some(target(&current, start, end, 0))
        }
        Step::Next | Step::Down => {
            let col = if step == Step::Down {
                col.min(width - 1)
            } else {
                0
            };
            let mut append_at = end;
            for (at, row) in after {
                let hidden = at == separator;
                let (at, line) = layout.row(at, row.as_ref());
                if line.trim_ascii().is_empty() {
                    break;
                }
                if hidden {
                    // A table with only a header still has a separator row.
                    append_at = at + line.len();
                    continue;
                }
                return Some(target(&cells(opts, line), at, at + line.len(), col));
            }
            Some(append(append_at, layout, col))
        }
    }
}

fn column_at(row: &[Cell], offset: usize, width: usize) -> usize {
    // Immediately after the closing pipe a short row has a virtual next cell.
    row.iter()
        .position(|cell| offset <= cell.segment.end)
        .unwrap_or_else(|| row.len().min(width.saturating_sub(1)))
}

fn target(row: &[Cell], start: usize, end: usize, col: usize) -> Target {
    let content = row.get(col).map(|cell| &cell.content);
    Target {
        insert: None,
        select: content.map_or(end..end, |range| start + range.start..start + range.end),
        missing_col: content.is_none().then_some(col),
    }
}

/// 在最后一行的换行符前插入同样多格的新行，光标移到第 `col` 格。
fn append(end: usize, layout: TableLayout<'_>, col: usize) -> Target {
    let row = format!("\n{}|{}", layout.prefix, "  |".repeat(layout.width));
    let caret = end + layout.prefix.len() + 3 + 3 * col;
    Target {
        insert: Some((end, row)),
        select: caret..caret,
        missing_col: None,
    }
}

/// 对表格的一种修改，对应表格工具栏、悬停边栏和右键菜单中的操作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// 在光标所在的行上方插入一行（表头上方不能插入）。
    RowAbove,
    /// 在光标所在的行下方插入一行（光标在表头上时插入到分隔行之后）。
    RowBelow,
    /// 在第 `at` 个内容行边界处插入一行（`1` 为表头正下方，`visual_rows` 为最末行下方）。
    InsertRowAt(usize),
    /// 在光标所在的列左侧插入一列。
    ColumnLeft,
    /// 在光标所在的列右侧插入一列。
    ColumnRight,
    /// 在第 `at` 个列边界处插入一列（`0..=cols`）。
    InsertColumnAt(usize),
    /// 删除光标所在的行（表头不能删除）。
    DeleteRow,
    /// 删除光标所在的列（只剩一列时不能删除）。
    DeleteColumn,
    /// 将当前数据行上移一行（表头与第一行数据不能上移）。
    MoveRowUp,
    /// 将当前数据行下移一行（表头与最后一行数据不能下移）。
    MoveRowDown,
    /// 将当前数据行重排到指定的视觉行下标（`1..visual_rows`）。
    MoveRowTo(usize),
    /// 将当前列左移一列。
    MoveColumnLeft,
    /// 将当前列右移一列。
    MoveColumnRight,
    /// 将当前列重排到指定列下标（`0..cols`）。
    MoveColumnTo(usize),
    /// 按当前列的内容对数据行升序或降序排序（保留表头与分隔行）。
    SortColumn {
        /// 是否按升序排列。
        ascending: bool,
    },
    /// 将光标所在的列设为指定的对齐方式，即修改分隔行中的 `:`。
    Align(super::Align),
}

struct ParsedTable<'a> {
    opts: ParseOptions,
    lines: Vec<&'a str>,
    starts: Vec<usize>,
    // 每行内容前面的原始字节，包括上一行的换行符。表头的容器前缀在叶子范围之外。
    margins: Vec<&'a str>,
    end: usize,
    delim: usize,
    visual: Vec<usize>,
}

impl ParsedTable<'_> {
    fn locate(&self, caret: usize) -> Option<(usize, usize, usize)> {
        let here = self.starts[..self.end]
            .partition_point(|&start| start <= caret)
            .checked_sub(1)?;
        let line = self.lines[here];
        let at = caret - self.starts[here];
        if here == self.delim || at > line.len() {
            return None;
        }
        let row = here - usize::from(here > self.delim);
        let row_cells = cells(self.opts, line);
        let col = column_at(
            &row_cells,
            at,
            cells(self.opts, self.lines[self.delim]).len(),
        );
        let Some(cell) = row_cells.get(col) else {
            return Some((row, col, 0));
        };
        let content = &cell.content;
        Some((
            row,
            col,
            at.saturating_sub(content.start).min(content.len()),
        ))
    }

    fn rectangle(
        &self,
        rows: RangeInclusive<usize>,
        cols: RangeInclusive<usize>,
    ) -> Option<(RangeInclusive<usize>, RangeInclusive<usize>)> {
        let clamp = |range: RangeInclusive<usize>, last| {
            let range = (*range.start()).min(last)..=(*range.end()).min(last);
            (!range.is_empty()).then_some(range)
        };
        let rows = clamp(rows, self.visual.len().checked_sub(1)?)?;
        let cols = clamp(
            cols,
            cells(self.opts, self.lines[self.delim])
                .len()
                .checked_sub(1)?,
        )?;
        Some((rows, cols))
    }
}

fn parse_table(opts: ParseOptions, text: &str) -> Option<ParsedTable<'_>> {
    let layout = TableLayout::new(opts, text.lines().nth(1)?);
    let mut lines = Vec::new();
    let mut starts = Vec::new();
    let mut margins = Vec::new();
    let mut offset = 0;
    let mut previous_end = 0;
    for raw in text.split('\n') {
        let (start, body) = layout.row(offset, raw);
        margins.push(&text[previous_end..start]);
        starts.push(start);
        lines.push(body);
        previous_end = start + body.len();
        offset += raw.len() + 1;
    }
    let end = lines
        .iter()
        .position(|l| l.trim_ascii().is_empty())
        .unwrap_or(lines.len());
    // GFM 表头也可能刚好全是短横线。只有第二行声明列数与对齐方式。
    let delim = 1;
    if end <= delim || !is_delimiter(lines[delim]) {
        return None;
    }
    let visual: Vec<usize> = (0..end).filter(|&i| i != delim).collect();
    if visual.is_empty() {
        return None;
    }
    Some(ParsedTable {
        opts,
        lines,
        starts,
        margins,
        end,
        delim,
        visual,
    })
}

fn join_rows(margins: &[&str], rows: &[String]) -> String {
    debug_assert_eq!(margins.len(), rows.len());
    let mut text = String::new();
    for (margin, row) in margins.iter().zip(rows) {
        text.push_str(margin);
        text.push_str(row);
    }
    text
}

/// 按 `change` 修改表格原文 `text`（光标位于 `caret`，字节偏移），返回修改后的原文和光标
/// 的新位置（字节偏移）。
///
/// 插入后光标位于新单元格开头，修改对齐或删除后留在同一或相邻单元格。光标位于分隔行上、
/// 不在任何单元格中、或修改无效时返回 `None`。只修改表格本身的行（至第一个空行为止）。
pub fn change(
    opts: ParseOptions,
    text: &str,
    caret: usize,
    change: Change,
) -> Option<(String, usize)> {
    let parsed = parse_table(opts, text)?;
    let (row, col, offset) = parsed.locate(caret)?;
    apply_change(parsed, row, col, offset, change)
}

/// 按视觉行列坐标 `(row, col)`（`row = 0` 为表头，`1..` 为数据行）直接修改表格原文 `text`。
pub fn change_at(
    opts: ParseOptions,
    text: &str,
    row: usize,
    col: usize,
    change: Change,
) -> Option<(String, usize)> {
    let parsed = parse_table(opts, text)?;
    if !matches!(change, Change::InsertRowAt(_)) && row >= parsed.visual.len() {
        return None;
    }
    let visual_row = row.min(parsed.visual.len() - 1);
    let cols = cells(opts, parsed.lines[parsed.delim]).len();
    if !matches!(change, Change::InsertColumnAt(_) | Change::InsertRowAt(_)) && col >= cols {
        return None;
    }
    apply_change(
        parsed,
        visual_row,
        col.min(cols.saturating_sub(1)),
        0,
        change,
    )
}

/// 返回字节偏移 `caret`（相对 `text` 起点）所在的视觉 `(row, col)`；位于分隔行或不在表格内时为 `None`。
pub fn cell_at(opts: ParseOptions, text: &str, caret: usize) -> Option<(usize, usize)> {
    parse_table(opts, text)?
        .locate(caret)
        .map(|(row, col, _)| (row, col))
}

/// 返回视觉第 `row` 行、第 `col` 列单元格（含左右留白，不含 `|`）相对 `text` 起点的字节范围。
pub fn cell_bounds(opts: ParseOptions, text: &str, row: usize, col: usize) -> Option<Range<usize>> {
    let parsed = parse_table(opts, text)?;
    let line_idx = *parsed.visual.get(row)?;
    let cell = cells(opts, parsed.lines[line_idx]).into_iter().nth(col)?;
    let start = parsed.starts[line_idx];
    Some(start + cell.segment.start..start + cell.segment.end)
}

/// 返回视觉第 `row` 行、第 `col` 列单元格有效内容（不含左右留白与 `|`）相对 `text` 起点的字节范围。
pub fn cell_content_bounds(
    opts: ParseOptions,
    text: &str,
    row: usize,
    col: usize,
) -> Option<Range<usize>> {
    let parsed = parse_table(opts, text)?;
    let line_idx = *parsed.visual.get(row)?;
    let cell = cells(opts, parsed.lines[line_idx]).into_iter().nth(col)?;
    let start = parsed.starts[line_idx];
    Some(start + cell.content.start..start + cell.content.end)
}

/// 按制表符/换行分隔复制 `rows × cols` 矩形选区内各单元格的文本。
pub fn copy_cells(
    opts: ParseOptions,
    text: &str,
    rows: RangeInclusive<usize>,
    cols: RangeInclusive<usize>,
) -> Option<String> {
    let parsed = parse_table(opts, text)?;
    let (rows, cols) = parsed.rectangle(rows, cols)?;
    let out = rows
        .map(|r| {
            let line = parsed.lines[parsed.visual[r]];
            let row_cells = cells(opts, line);
            cols.clone()
                .map(|c| {
                    row_cells
                        .get(c)
                        .map_or("", |cell| &line[cell.content.clone()])
                })
                .collect::<Vec<_>>()
                .join("\t")
        })
        .collect::<Vec<_>>()
        .join("\n");
    Some(out)
}

/// 清空 `rows × cols` 矩形选区内各单元格的内容并保留表格结构，返回新全文与左上角选中格光标位置。
pub fn clear_cells(
    opts: ParseOptions,
    text: &str,
    rows: RangeInclusive<usize>,
    cols: RangeInclusive<usize>,
) -> Option<(String, usize)> {
    let parsed = parse_table(opts, text)?;
    let (rows, cols) = parsed.rectangle(rows, cols)?;
    let (r0, c0) = (*rows.start(), *cols.start());
    let mut out: Vec<String> = parsed.lines.iter().map(|l| (*l).to_owned()).collect();
    for r in rows {
        let line_idx = parsed.visual[r];
        out[line_idx] = edit_row(opts, parsed.lines[line_idx], *cols.end() + 1, |row| {
            for c in cols.clone() {
                row[c] = Cow::Borrowed("  ");
            }
        });
    }
    let new = join_rows(&parsed.margins, &out);
    let caret = cell_caret(opts, &new, r0, c0).unwrap_or(0);
    Some((new, caret))
}

/// 返回视觉第 `row` 行、第 `col` 列单元格内容起点的字节偏移（相对 `text` 起点）。
pub fn cell_caret(opts: ParseOptions, text: &str, row: usize, col: usize) -> Option<usize> {
    cell_content_bounds(opts, text, row, col).map(|range| range.start)
}

/// 以制表符分隔复制第 `row` 行所有单元格的文本。
pub fn copy_row(opts: ParseOptions, text: &str, row: usize) -> Option<String> {
    let parsed = parse_table(opts, text)?;
    let line_idx = *parsed.visual.get(row)?;
    let line = parsed.lines[line_idx];
    let joined = cells(opts, line)
        .into_iter()
        .map(|c| &line[c.content])
        .collect::<Vec<_>>()
        .join("\t");
    Some(joined)
}

/// 以换行符分隔复制第 `col` 列所有视觉行单元格的文本。
pub fn copy_column(opts: ParseOptions, text: &str, col: usize) -> Option<String> {
    let parsed = parse_table(opts, text)?;
    let cols = cells(opts, parsed.lines[parsed.delim]).len();
    if col >= cols {
        return None;
    }
    let joined = parsed
        .visual
        .iter()
        .map(|&line_idx| {
            let line = parsed.lines[line_idx];
            cells(opts, line)
                .into_iter()
                .nth(col)
                .map_or("", |c| &line[c.content])
        })
        .collect::<Vec<_>>()
        .join("\n");
    Some(joined)
}

fn apply_change(
    parsed: ParsedTable<'_>,
    visual_row: usize,
    col: usize,
    offset: usize,
    change: Change,
) -> Option<(String, usize)> {
    let ParsedTable {
        opts,
        lines,
        end,
        delim,
        visual,
        mut margins,
        ..
    } = parsed;
    let here = visual[visual_row];
    let cols = cells(opts, lines[delim]).len();
    if col >= cols {
        return None;
    }
    let mut out: Vec<String> = lines.iter().map(|l| (*l).to_owned()).collect();

    let (line, col, offset) = match change {
        Change::RowAbove | Change::RowBelow => {
            let below = change == Change::RowBelow;
            let at = match (below, here) {
                (false, 0) => return None,
                (true, 0) => delim + 1,
                (true, _) => here + 1,
                (false, _) => here,
            };
            margins.insert(at, margins[delim]);
            out.insert(at, format!("|{}", "  |".repeat(cols)));
            (at, col, 0)
        }
        Change::InsertRowAt(at) => {
            if at == 0 || at > visual.len() {
                return None;
            }
            let line_at = if at < visual.len() { visual[at] } else { end };
            margins.insert(line_at, margins[delim]);
            out.insert(line_at, format!("|{}", "  |".repeat(cols)));
            (line_at, col.min(cols.saturating_sub(1)), 0)
        }
        Change::DeleteRow => {
            if here == 0 {
                return None;
            }
            margins.remove(here);
            out.remove(here);
            let line = if here + 1 < end { here } else { here - 1 };
            (if line == delim { 0 } else { line }, col, 0)
        }
        Change::MoveRowUp => {
            if visual_row <= 1 {
                return None;
            }
            let prev = visual[visual_row - 1];
            out.swap(here, prev);
            (prev, col, offset)
        }
        Change::MoveRowDown => {
            if visual_row == 0 || visual_row + 1 >= visual.len() {
                return None;
            }
            let next = visual[visual_row + 1];
            out.swap(here, next);
            (next, col, offset)
        }
        Change::MoveRowTo(target) => {
            if visual_row == 0 || target == 0 || target >= visual.len() || target == visual_row {
                return None;
            }
            let mut data: Vec<String> = visual[1..].iter().map(|&idx| out[idx].clone()).collect();
            let moved = data.remove(visual_row - 1);
            data.insert(target - 1, moved);
            for (&idx, row) in visual[1..].iter().zip(data) {
                out[idx] = row;
            }
            (visual[target], col, offset)
        }
        Change::ColumnLeft | Change::ColumnRight | Change::InsertColumnAt(_) => {
            let at = match change {
                Change::InsertColumnAt(at) => at,
                _ => col + usize::from(change == Change::ColumnRight),
            };
            if at > cols {
                return None;
            }
            for (i, line) in out[..end].iter_mut().enumerate() {
                let fill = if i == delim { "---" } else { "  " };
                *line = edit_row(opts, lines[i], cols, |row| {
                    row.insert(at, Cow::Borrowed(fill))
                });
            }
            (here, at, 0)
        }
        Change::DeleteColumn => {
            if cols <= 1 {
                return None;
            }
            for (i, line) in out[..end].iter_mut().enumerate() {
                *line = edit_row(opts, lines[i], cols, |row| {
                    row.remove(col);
                });
            }
            (here, col.min(cols - 2), 0)
        }
        Change::MoveColumnLeft | Change::MoveColumnRight | Change::MoveColumnTo(_) => {
            let target = match change {
                Change::MoveColumnLeft => col.checked_sub(1)?,
                Change::MoveColumnRight => col + 1,
                Change::MoveColumnTo(target) => target,
                _ => unreachable!(),
            };
            if target >= cols || target == col {
                return None;
            }
            for (i, line) in out[..end].iter_mut().enumerate() {
                *line = edit_row(opts, lines[i], cols, |row| {
                    let moved = row.remove(col);
                    row.insert(target, moved);
                });
            }
            (here, target, offset)
        }
        Change::SortColumn { ascending } => {
            let body_start = delim + 1;
            if body_start < end {
                let mut rows: Vec<(String, String)> = out[body_start..end]
                    .iter()
                    .map(|line| {
                        let key = cells(opts, line)
                            .into_iter()
                            .nth(col)
                            .map(|c| line[c.content].to_owned())
                            .unwrap_or_default();
                        (key, line.clone())
                    })
                    .collect();
                rows.sort_by(|(a, _), (b, _)| {
                    let ord = a
                        .to_lowercase()
                        .cmp(&b.to_lowercase())
                        .then_with(|| a.cmp(b));
                    if ascending { ord } else { ord.reverse() }
                });
                for (dst, (_, sorted)) in out[body_start..end].iter_mut().zip(rows) {
                    *dst = sorted;
                }
            }
            (here, col, offset)
        }
        Change::Align(align) => {
            let line = &mut out[delim];
            let seg = cells(opts, line).into_iter().nth(col)?.segment;
            let inner = &line[seg.clone()];
            let dashes = inner.bytes().filter(|&b| b == b'-').count().max(3);
            let lead = &inner[..inner.len() - inner.trim_ascii_start().len()];
            let trail = &inner[inner.trim_ascii_end().len()..];
            let dash = "-".repeat(dashes);
            let mark = match align {
                super::Align::None => dash,
                super::Align::Left => format!(":{dash}"),
                super::Align::Center => format!(":{dash}:"),
                super::Align::Right => format!("{dash}:"),
            };
            let cell = format!("{lead}{mark}{trail}");
            line.replace_range(seg, &cell);
            (here, col, offset)
        }
    };
    let start = out[..line].iter().map(String::len).sum::<usize>()
        + margins[..=line].iter().map(|m| m.len()).sum::<usize>();
    let Some(cell) = cells(opts, &out[line]).into_iter().nth(col) else {
        // The next row after a deletion or sort may omit the caret's column.
        let caret = start + out[line].trim_end_matches('\r').len();
        return Some((join_rows(&margins, &out), caret));
    };
    let content = &out[line][cell.content.clone()];
    let mut offset = offset.min(content.len());
    while !content.is_char_boundary(offset) {
        offset -= 1;
    }
    let caret = start + cell.content.start + offset;
    Some((join_rows(&margins, &out), caret))
}

/// Edit the same logical columns the renderer shows. Preserve authored segments,
/// indentation, line endings and any extra source cells outside the visible grid.
fn edit_row<'a>(
    opts: ParseOptions,
    line: &'a str,
    width: usize,
    edit: impl FnOnce(&mut Vec<Cow<'a, str>>),
) -> String {
    let cells = cells(opts, line);
    let start = cells
        .first()
        .map_or(line.trim_ascii_end().len(), |c| c.segment.start);
    let end = cells.last().map_or(start, |c| c.segment.end);
    let original_first = cells.first().map(|c| &line[c.segment.clone()]);
    let mut row: Vec<_> = cells
        .into_iter()
        .map(|c| Cow::Borrowed(&line[c.segment]))
        .collect();
    row.resize(row.len().max(width), Cow::Borrowed("  "));
    edit(&mut row);

    // A bare empty edge is parsed as a border. A single bare column is
    // parsed as a paragraph or a setext heading, not a table.
    let mut out = String::with_capacity(line.len());
    out.push_str(&line[..start]);
    let needs_border = |value: &Cow<'_, str>| row.len() == 1 || value.trim_ascii().is_empty();
    // An interior cell can be arbitrary Markdown, including indentation or a
    // block opener. Frame a new first cell instead of guessing its block type.
    if !out.ends_with('|')
        && row
            .first()
            .is_some_and(|first| needs_border(first) || Some(first.as_ref()) != original_first)
    {
        out.push('|');
    }
    for (i, value) in row.iter().enumerate() {
        if i > 0 {
            // The old unframed last column may now precede a separator.
            if out.ends_with('\\') {
                out.push(' ');
            }
            out.push('|');
        }
        out.push_str(value);
    }
    if !line[end..].starts_with('|') && row.last().is_some_and(needs_border) {
        if out.ends_with('\\') {
            out.push(' ');
        }
        out.push('|');
    }
    out.push_str(&line[end..]);
    out
}

/// 将制表符/换行分隔的 `tsv` 写入以 `(rows.start, cols.start)` 为起点的矩形选区（单值自动平铺，
/// 多格按需自动增补末尾行与右侧列），返回新表格原文、左上角格光标与填充后的矩形坐标。
pub fn paste_tsv(
    opts: ParseOptions,
    text: &str,
    rows: RangeInclusive<usize>,
    cols: RangeInclusive<usize>,
    tsv: &str,
) -> Option<(String, usize, RangeInclusive<usize>, RangeInclusive<usize>)> {
    let parsed = parse_table(opts, text)?;
    let (r0, c0) = (*rows.start(), *cols.start());
    let (r_sel_end, c_sel_end) = (*rows.end(), *cols.end());
    if r0 >= parsed.visual.len() {
        return None;
    }
    let normalized = tsv.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed = normalized.strip_suffix('\n').unwrap_or(&normalized);
    if trimmed.is_empty() {
        return None;
    }
    let grid: Vec<Vec<&str>> = trimmed
        .split('\n')
        .map(|line| line.split('\t').collect())
        .collect();
    let g_rows = grid.len();
    let g_cols = grid.iter().map(Vec::len).max().unwrap_or(0);
    if g_rows == 0 || g_cols == 0 {
        return None;
    }
    let mut working = text.to_owned();
    let multi_sel = r0 != r_sel_end || c0 != c_sel_end;
    let fill_single = g_rows == 1 && g_cols == 1 && multi_sel;
    let target_r_end = if fill_single {
        r_sel_end.min(parsed.visual.len() - 1)
    } else {
        r0 + g_rows - 1
    };
    let initial_cols = cells(opts, parsed.lines[parsed.delim]).len();
    let target_c_end = if fill_single {
        c_sel_end.min(initial_cols.saturating_sub(1))
    } else {
        c0 + g_cols - 1
    };

    if target_c_end >= initial_cols {
        for _ in initial_cols..=target_c_end {
            let cur_cols = parse_table(opts, &working)
                .map(|p| cells(opts, p.lines[p.delim]).len())
                .unwrap_or(0);
            working = change_at(
                opts,
                &working,
                0,
                cur_cols.saturating_sub(1),
                Change::InsertColumnAt(cur_cols),
            )?
            .0;
        }
    }
    let cur_visual = parse_table(opts, &working)?.visual.len();
    if target_r_end >= cur_visual {
        for _ in cur_visual..=target_r_end {
            let v_len = parse_table(opts, &working)?.visual.len();
            working = change_at(opts, &working, 0, 0, Change::InsertRowAt(v_len))?.0;
        }
    }

    let parsed = parse_table(opts, &working)?;
    let mut out: Vec<String> = parsed.lines.iter().map(|l| (*l).to_owned()).collect();
    let encode_cell = |raw: &str| {
        let mut out_s = String::with_capacity(raw.len());
        let mut escaped = false;
        for ch in raw.trim_ascii().chars() {
            match ch {
                '|' if !escaped => out_s.push_str("\\|"),
                _ => out_s.push(ch),
            }
            escaped = ch == '\\' && !escaped;
        }
        if out_s.is_empty() {
            "  ".to_owned()
        } else {
            format!(" {out_s} ")
        }
    };
    for r in r0..=target_r_end {
        let line_idx = parsed.visual[r];
        out[line_idx] = edit_row(opts, parsed.lines[line_idx], target_c_end + 1, |row| {
            for c in c0..=target_c_end {
                let val = if fill_single {
                    grid[0][0]
                } else {
                    grid.get(r - r0)
                        .and_then(|row| row.get(c - c0))
                        .copied()
                        .unwrap_or("")
                };
                row[c] = Cow::Owned(encode_cell(val));
            }
        });
    }
    let final_text = join_rows(&parsed.margins, &out);
    let caret = cell_caret(opts, &final_text, r0, c0).unwrap_or(0);
    Some((final_text, caret, r0..=target_r_end, c0..=target_c_end))
}

/// 把制表符分隔的文字 `text` 写成 GFM 表格，第一行作表头；不符合时返回 `None`。
///
/// 要求至少两行、每行列数相同、表头没有空单元格；单元格中的 `|` 转义，不支持多行单元格。
pub fn from_tsv(text: &str) -> Option<String> {
    let rows: Vec<Vec<&str>> = text
        .trim_end_matches(['\n', '\r'])
        .lines()
        .map(|line| line.trim_end_matches('\r').split('\t').collect())
        .collect();
    let columns = rows.first()?.len();
    if rows.len() < 2 || columns < 2 || rows.iter().any(|row| row.len() != columns) {
        return None;
    }
    // 表头有空单元格时不作为表格，排除用制表符缩进的代码。
    if rows[0].iter().any(|c| c.trim_ascii().is_empty()) {
        return None;
    }
    let line = |cells: Vec<String>| format!("| {} |", cells.join(" | "));
    let row = |cells: &[&str]| {
        line(
            cells
                .iter()
                .map(|c| c.trim_ascii().replace('|', "\\|"))
                .collect(),
        )
    };
    let mut out = row(&rows[0]);
    out.push('\n');
    out.push_str(&line(vec!["---".to_owned(); columns]));
    for cells in &rows[1..] {
        out.push('\n');
        out.push_str(&row(cells));
    }
    out.push('\n');
    Some(out)
}

#[cfg(test)]
mod tests;
