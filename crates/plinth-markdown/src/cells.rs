//! 表格原文中的单元格：可编辑的预览中光标所在的单元格显示原文，Tab、⇧Tab、回车在单元格之间
//! 移动，在最后一行继续向下时新增一行，连续录入无需切换到工具栏。
//!
//! 另外还处理插入、删除行和列，修改列的对齐方式（[`change`]）。切分只用当前原文（GFM 的
//! 规则：`|` 分格，`\|` 不分；两头的 `|` 可有可无），不依赖解析结果，输入快于后台解析时也正确。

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
pub fn cells(line: &str) -> Vec<Cell> {
    let bytes = line.as_bytes();
    let mut pipes = Vec::new();
    let mut formulas = super::math_source::table_formulas(line)
        .into_iter()
        .peekable();
    let mut escaped = false;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'`' && !escaped {
            let mut open_end = i + 1;
            while open_end < bytes.len() && bytes[open_end] == b'`' {
                open_end += 1;
            }
            let open_len = open_end - i;
            if let Some(close_end) = find_closing_backticks(bytes, open_end, open_len) {
                i = close_end;
                escaped = false;
                continue;
            }
            i = open_end;
            escaped = false;
            continue;
        }
        if b == b'|' && !escaped {
            while formulas.next_if(|formula| formula.end <= i).is_some() {}
            if !formulas.peek().is_some_and(|formula| formula.contains(&i)) {
                pipes.push(i);
            }
        }
        escaped = b == b'\\' && !escaped;
        i += 1;
    }
    let lead = line.len() - line.trim_start().len();
    let trail = line.trim_end().len();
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
            let trimmed = inner.trim_start();
            let content = if trimmed.is_empty() {
                let at = start + inner.chars().next().map_or(0, char::len_utf8);
                at..at
            } else {
                end - trimmed.len()..start + inner.trim_end().len()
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
    let bytes = line.trim().as_bytes();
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
}

/// 返回光标在表格原文 `text` 的 `caret` 处（字节偏移）按 `step` 走到的单元格。
///
/// 光标在表头下面那一行或不在任何一格中时返回 `None`。
pub fn step(text: &str, caret: usize, step: Step) -> Option<Target> {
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
    step_in_rows(caret, step, (start, &text[start..end]), before, after)
}

/// 在当前行与惰性相邻行中走一步。`before` 从近到远向上，`after` 从近到远向下。
/// 每行带相对于表格起点的字节偏移，可以包含行尾换行符。仅在离开当前行时读取相邻行。
pub fn step_in_rows<S: AsRef<str>>(
    caret: usize,
    step: Step,
    (start, line): (usize, S),
    mut before: impl Iterator<Item = (usize, S)>,
    mut after: impl Iterator<Item = (usize, S)>,
) -> Option<Target> {
    let line = line.as_ref();
    let line = line.strip_suffix('\n').unwrap_or(line);
    let offset = caret.checked_sub(start)?;
    if offset > line.len() {
        return None;
    }
    let current = navigable_cells(line)?;
    let col = current
        .iter()
        .position(|cell| offset <= cell.segment.end)
        .unwrap_or(current.len() - 1);
    let row_at = |(offset, row): (usize, S)| Some((offset, navigable_cells(row.as_ref())?));

    let select = match step {
        Step::Next if col + 1 < current.len() => cell_selection(&current, start, col + 1),
        Step::Previous if col > 0 => cell_selection(&current, start, col - 1),
        Step::Previous => before.find_map(&row_at).map_or_else(
            || cell_selection(&current, start, 0),
            |(offset, row)| cell_selection(&row, offset, row.len() - 1),
        ),
        Step::Next | Step::Down => {
            let col = if step == Step::Down { col } else { 0 };
            let Some((offset, row)) = after.find_map(row_at) else {
                let line_end = start + line.trim_end_matches('\r').len();
                return Some(append(line_end, current.len(), col));
            };
            cell_selection(&row, offset, col.min(row.len() - 1))
        }
    };
    Some(Target {
        insert: None,
        select,
    })
}

fn navigable_cells(line: &str) -> Option<Vec<Cell>> {
    if line.trim().is_empty() || is_delimiter(line) {
        return None;
    }
    let row = cells(line);
    (!row.is_empty()).then_some(row)
}

fn cell_selection(row: &[Cell], offset: usize, col: usize) -> Range<usize> {
    let content = &row[col].content;
    offset + content.start..offset + content.end
}

/// 在最后一行的换行符前插入同样多格的新行，光标移到第 `col` 格。
fn append(end: usize, cols: usize, col: usize) -> Target {
    // 新行以 `\n|` 开头，之后每格是两个空格加一个 `|`：第 `col` 格的内容从 `\n` 起第
    // `3 + 3 * col` 个字节处开始。
    let row = format!("\n|{}", "  |".repeat(cols));
    let caret = end + 3 + 3 * col;
    Target {
        insert: Some((end, row)),
        select: caret..caret,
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
    lines: Vec<&'a str>,
    starts: Vec<usize>,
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
        let row_cells = cells(line);
        let col = row_cells
            .iter()
            .position(|c| at <= c.segment.end)
            .unwrap_or_else(|| row_cells.len().saturating_sub(1));
        let content = &row_cells.get(col)?.content;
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
        let cols = clamp(cols, cells(self.lines[self.delim]).len().checked_sub(1)?)?;
        Some((rows, cols))
    }
}

fn parse_table(text: &str) -> Option<ParsedTable<'_>> {
    let lines: Vec<&str> = text.split('\n').collect();
    let starts: Vec<usize> = lines
        .iter()
        .scan(0, |at, line| {
            let start = *at;
            *at += line.len() + 1;
            Some(start)
        })
        .collect();
    let end = lines
        .iter()
        .position(|l| l.trim().is_empty())
        .unwrap_or(lines.len());
    let delim = lines[..end].iter().position(|l| is_delimiter(l))?;
    let visual: Vec<usize> = (0..end).filter(|&i| i != delim).collect();
    if visual.is_empty() {
        return None;
    }
    Some(ParsedTable {
        lines,
        starts,
        end,
        delim,
        visual,
    })
}

/// 按 `change` 修改表格原文 `text`（光标位于 `caret`，字节偏移），返回修改后的原文和光标
/// 的新位置（字节偏移）。
///
/// 插入后光标位于新单元格开头，修改对齐或删除后留在同一或相邻单元格。光标位于分隔行上、
/// 不在任何单元格中、或修改无效时返回 `None`。只修改表格本身的行（至第一个空行为止）。
pub fn change(text: &str, caret: usize, change: Change) -> Option<(String, usize)> {
    let parsed = parse_table(text)?;
    let (row, col, offset) = parsed.locate(caret)?;
    apply_change(parsed, row, col, offset, change)
}

/// 按视觉行列坐标 `(row, col)`（`row = 0` 为表头，`1..` 为数据行）直接修改表格原文 `text`。
pub fn change_at(text: &str, row: usize, col: usize, change: Change) -> Option<(String, usize)> {
    let parsed = parse_table(text)?;
    if !matches!(change, Change::InsertRowAt(_)) && row >= parsed.visual.len() {
        return None;
    }
    let visual_row = row.min(parsed.visual.len() - 1);
    let cols = cells(parsed.lines[parsed.delim])
        .len()
        .max(cells(parsed.lines[parsed.visual[visual_row]]).len());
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
pub fn cell_at(text: &str, caret: usize) -> Option<(usize, usize)> {
    parse_table(text)?
        .locate(caret)
        .map(|(row, col, _)| (row, col))
}

/// 返回视觉第 `row` 行、第 `col` 列单元格（含左右留白，不含 `|`）相对 `text` 起点的字节范围。
pub fn cell_bounds(text: &str, row: usize, col: usize) -> Option<Range<usize>> {
    let parsed = parse_table(text)?;
    let line_idx = *parsed.visual.get(row)?;
    let cell = cells(parsed.lines[line_idx]).into_iter().nth(col)?;
    let start = parsed.starts[line_idx];
    Some(start + cell.segment.start..start + cell.segment.end)
}

/// 返回视觉第 `row` 行、第 `col` 列单元格有效内容（不含左右留白与 `|`）相对 `text` 起点的字节范围。
pub fn cell_content_bounds(text: &str, row: usize, col: usize) -> Option<Range<usize>> {
    let parsed = parse_table(text)?;
    let line_idx = *parsed.visual.get(row)?;
    let cell = cells(parsed.lines[line_idx]).into_iter().nth(col)?;
    let start = parsed.starts[line_idx];
    Some(start + cell.content.start..start + cell.content.end)
}

/// 按制表符/换行分隔复制 `rows × cols` 矩形选区内各单元格的文本。
pub fn copy_cells(
    text: &str,
    rows: RangeInclusive<usize>,
    cols: RangeInclusive<usize>,
) -> Option<String> {
    let parsed = parse_table(text)?;
    let (rows, cols) = parsed.rectangle(rows, cols)?;
    let out = rows
        .map(|r| {
            let line = parsed.lines[parsed.visual[r]];
            let row_cells = cells(line);
            cols.clone()
                .map(|c| {
                    row_cells
                        .get(c)
                        .map_or("", |cell| line[cell.content.clone()].trim())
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
    text: &str,
    rows: RangeInclusive<usize>,
    cols: RangeInclusive<usize>,
) -> Option<(String, usize)> {
    let parsed = parse_table(text)?;
    let (rows, cols) = parsed.rectangle(rows, cols)?;
    let (r0, c0) = (*rows.start(), *cols.start());
    let mut out: Vec<String> = parsed.lines.iter().map(|l| (*l).to_owned()).collect();
    for r in rows {
        let line_idx = parsed.visual[r];
        let line = &mut out[line_idx];
        let row_cells = cells(line);
        for c in cols.clone().rev() {
            if let Some(cell) = row_cells.get(c) {
                line.replace_range(cell.segment.clone(), "  ");
            }
        }
    }
    let new = out.join("\n");
    let caret = cell_caret(&new, r0, c0).unwrap_or(0);
    Some((new, caret))
}

/// 返回视觉第 `row` 行、第 `col` 列单元格内容起点的字节偏移（相对 `text` 起点）。
pub fn cell_caret(text: &str, row: usize, col: usize) -> Option<usize> {
    cell_content_bounds(text, row, col).map(|range| range.start)
}

/// 以制表符分隔复制第 `row` 行所有单元格的文本。
pub fn copy_row(text: &str, row: usize) -> Option<String> {
    let parsed = parse_table(text)?;
    let line_idx = *parsed.visual.get(row)?;
    let line = parsed.lines[line_idx];
    let joined = cells(line)
        .into_iter()
        .map(|c| line[c.content].trim())
        .collect::<Vec<_>>()
        .join("\t");
    Some(joined)
}

/// 以换行符分隔复制第 `col` 列所有视觉行单元格的文本。
pub fn copy_column(text: &str, col: usize) -> Option<String> {
    let parsed = parse_table(text)?;
    let cols = cells(parsed.lines[parsed.delim]).len();
    if col >= cols {
        return None;
    }
    let joined = parsed
        .visual
        .iter()
        .map(|&line_idx| {
            let line = parsed.lines[line_idx];
            cells(line)
                .into_iter()
                .nth(col)
                .map_or("", |c| line[c.content].trim())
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
        lines,
        end,
        delim,
        visual,
        ..
    } = parsed;
    let here = visual[visual_row];
    let row_cells = cells(lines[here]);
    let cols = cells(lines[delim]).len().max(row_cells.len());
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
            out.insert(at, format!("|{}", "  |".repeat(cols)));
            (at, col, 0)
        }
        Change::InsertRowAt(at) => {
            if at == 0 || at > visual.len() {
                return None;
            }
            let line_at = if at < visual.len() { visual[at] } else { end };
            out.insert(line_at, format!("|{}", "  |".repeat(cols)));
            (line_at, col.min(cols.saturating_sub(1)), 0)
        }
        Change::DeleteRow => {
            if here == 0 {
                return None;
            }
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
        Change::ColumnLeft | Change::ColumnRight => {
            let new = col + usize::from(change == Change::ColumnRight);
            for (i, line) in out[..end].iter_mut().enumerate() {
                let fill = if i == delim { "---" } else { "  " };
                add_column(line, new, fill);
            }
            (here, new, 0)
        }
        Change::InsertColumnAt(at) => {
            if at > cols {
                return None;
            }
            for (i, line) in out[..end].iter_mut().enumerate() {
                let fill = if i == delim { "---" } else { "  " };
                add_column(line, at, fill);
            }
            (here, at, 0)
        }
        Change::DeleteColumn => {
            if row_cells.len() <= 1 {
                return None;
            }
            for line in &mut out[..end] {
                let Some(cell) = cells(line).into_iter().nth(col) else {
                    continue;
                };
                let seg = cell.segment;
                // 连同右侧的 `|` 一起删除；最后一个单元格右侧没有 `|` 时删除左侧的 `|`。
                let range = if line[seg.end..].starts_with('|') {
                    seg.start..seg.end + 1
                } else {
                    seg.start.saturating_sub(1)..seg.end
                };
                line.replace_range(range, "");
            }
            (here, col.min(row_cells.len() - 2), 0)
        }
        Change::MoveColumnLeft => {
            if col == 0 || col >= cols {
                return None;
            }
            for line in &mut out[..end] {
                swap_columns(line, col - 1, col);
            }
            (here, col - 1, offset)
        }
        Change::MoveColumnRight => {
            if col + 1 >= cols {
                return None;
            }
            for line in &mut out[..end] {
                swap_columns(line, col, col + 1);
            }
            (here, col + 1, offset)
        }
        Change::MoveColumnTo(target) => {
            if col >= cols || target >= cols || target == col {
                return None;
            }
            for line in &mut out[..end] {
                move_column(line, col, target);
            }
            (here, target, offset)
        }
        Change::SortColumn { ascending } => {
            let body_start = delim + 1;
            if body_start < end {
                let mut rows: Vec<(String, String)> = out[body_start..end]
                    .iter()
                    .map(|line| {
                        let key = cells(line)
                            .into_iter()
                            .nth(col)
                            .map(|c| line[c.content].trim().to_owned())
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
            let seg = cells(line).into_iter().nth(col)?.segment;
            let inner = &line[seg.clone()];
            let dashes = inner.bytes().filter(|&b| b == b'-').count().max(3);
            let lead = &inner[..inner.len() - inner.trim_start().len()];
            let trail = &inner[inner.trim_end().len()..];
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
    let start: usize = out[..line].iter().map(|l| l.len() + 1).sum();
    let cell = cells(&out[line]).into_iter().nth(col)?;
    let content = &out[line][cell.content.clone()];
    let mut offset = offset.min(content.len());
    while !content.is_char_boundary(offset) {
        offset -= 1;
    }
    let caret = start + cell.content.start + offset;
    Some((out.join("\n"), caret))
}

/// 交换表格行 `line` 中第 `a` 列与第 `b` 列（要求 `a < b`）。
fn swap_columns(line: &mut String, a: usize, b: usize) {
    let row = cells(line);
    let (Some(ca), Some(cb)) = (row.get(a), row.get(b)) else {
        return;
    };
    let seg_a = ca.segment.clone();
    let seg_b = cb.segment.clone();
    let text_a = line[seg_a.clone()].to_owned();
    let text_b = line[seg_b.clone()].to_owned();
    line.replace_range(seg_b, &text_a);
    line.replace_range(seg_a, &text_b);
}

/// 将表格行 `line` 中第 `from` 列移动到第 `to` 列。
fn move_column(line: &mut String, from: usize, to: usize) {
    let row = cells(line);
    if from >= row.len() || to >= row.len() || from == to {
        return;
    }
    let mut segs: Vec<String> = row
        .iter()
        .map(|c| line[c.segment.clone()].to_owned())
        .collect();
    let moved = segs.remove(from);
    segs.insert(to, moved);
    for (cell, text) in row.iter().zip(segs).rev() {
        line.replace_range(cell.segment.clone(), &text);
    }
}

/// 将制表符/换行分隔的 `tsv` 写入以 `(rows.start, cols.start)` 为起点的矩形选区（单值自动平铺，
/// 多格按需自动增补末尾行与右侧列），返回新表格原文、左上角格光标与填充后的矩形坐标。
pub fn paste_tsv(
    text: &str,
    rows: RangeInclusive<usize>,
    cols: RangeInclusive<usize>,
    tsv: &str,
) -> Option<(String, usize, RangeInclusive<usize>, RangeInclusive<usize>)> {
    let parsed = parse_table(text)?;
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
    let initial_cols = cells(parsed.lines[parsed.delim]).len();
    let target_c_end = if fill_single {
        c_sel_end.min(initial_cols.saturating_sub(1))
    } else {
        c0 + g_cols - 1
    };

    if target_c_end >= initial_cols {
        for _ in initial_cols..=target_c_end {
            let cur_cols = parse_table(&working)
                .map(|p| cells(p.lines[p.delim]).len())
                .unwrap_or(0);
            working = change_at(
                &working,
                0,
                cur_cols.saturating_sub(1),
                Change::InsertColumnAt(cur_cols),
            )?
            .0;
        }
    }
    let cur_visual = parse_table(&working)?.visual.len();
    if target_r_end >= cur_visual {
        for _ in cur_visual..=target_r_end {
            let v_len = parse_table(&working)?.visual.len();
            working = change_at(&working, 0, 0, Change::InsertRowAt(v_len))?.0;
        }
    }

    let parsed = parse_table(&working)?;
    let mut out: Vec<String> = parsed.lines.iter().map(|l| (*l).to_owned()).collect();
    let encode_cell = |raw: &str| {
        let mut out_s = String::with_capacity(raw.len());
        let mut escaped = false;
        for ch in raw.trim().chars() {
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
        let line = &mut out[line_idx];
        let row_cells = cells(line);
        for c in (c0..=target_c_end).rev() {
            let val = if fill_single {
                grid[0][0]
            } else {
                grid.get(r - r0)
                    .and_then(|row| row.get(c - c0))
                    .copied()
                    .unwrap_or("")
            };
            if let Some(cell) = row_cells.get(c) {
                line.replace_range(cell.segment.clone(), &encode_cell(val));
            }
        }
    }
    let final_text = out.join("\n");
    let caret = cell_caret(&final_text, r0, c0).unwrap_or(0);
    Some((final_text, caret, r0..=target_r_end, c0..=target_c_end))
}

/// 在表格的一行 `line` 中插入内容为 `fill` 的单元格，作为第 `col` 个单元格。
fn add_column(line: &mut String, col: usize, fill: &str) {
    let row = cells(line);
    let Some(last) = row.last() else {
        return;
    };
    match row.get(col) {
        // 第一个单元格前没有 `|` 时补上，否则新单元格会与原来的第一个单元格合并。
        Some(cell) if col == 0 && !line.trim_start().starts_with('|') => {
            line.insert_str(cell.segment.start, &format!("|{fill}|"));
        }
        Some(cell) => line.insert_str(cell.segment.start, &format!("{fill}|")),
        // 插入到末尾：最后一个单元格右侧有 `|` 时插入到该 `|` 之后。
        None if line[last.segment.end..].starts_with('|') => {
            line.insert_str(last.segment.end + 1, &format!("{fill}|"));
        }
        None => line.insert_str(last.segment.end, &format!("|{fill}")),
    }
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
    if rows[0].iter().any(|c| c.trim().is_empty()) {
        return None;
    }
    let line = |cells: Vec<String>| format!("| {} |", cells.join(" | "));
    let row = |cells: &[&str]| line(cells.iter().map(|c| c.trim().replace('|', "\\|")).collect());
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

/// 在 `bytes[from..]` 中查找长度恰好等于 `len` 的反引号闭合串；命中时返回闭合串之后的位置。
fn find_closing_backticks(bytes: &[u8], from: usize, len: usize) -> Option<usize> {
    let mut i = from;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            let mut end = i + 1;
            while end < bytes.len() && bytes[end] == b'`' {
                end += 1;
            }
            if end - i == len {
                return Some(end);
            }
            i = end;
        } else {
            i += 1;
        }
    }
    None
}
