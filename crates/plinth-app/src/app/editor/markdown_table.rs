//! 源码模式下 GFM 表格的共享解析、列导航（`Tab` / `Shift+Tab`）与 CJK 宽度对齐格式化。

use std::ops::Range;

use plinth_core::text::{Behind, MAX_LINE_BYTES, MAX_LINE_CHARS};
use plinth_core::{Change, EditKind, Lines, Selection, Transaction};
use plinth_i18n::t;

use crate::app::{App, Focus};

/// 表格列的对齐方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TableAlign {
    None,
    Left,
    Center,
    Right,
}

/// 围绕光标行最多上下扫描的连续含 `|` 行数。
const TABLE_SCAN_LIMIT: usize = 256;

/// 判断字符序列是否为 GFM 表格分隔行（例如 `| :--- | ---: |` 或引用块内的 `> | --- |`）。
pub(crate) fn is_table_delimiter_chars(chars: impl Iterator<Item = char>) -> bool {
    let mut saw_pipe = false;
    let mut saw_dash = false;
    let mut started = false;
    for c in chars {
        if !started {
            if matches!(c, ' ' | '\t' | '>') {
                continue;
            }
            started = true;
        }
        match c {
            '|' => saw_pipe = true,
            '-' => saw_dash = true,
            ':' | ' ' | '\t' => {}
            _ => return false,
        }
    }
    saw_pipe && saw_dash
}

/// 拆分表格行的各单元格字符区间 `(content_range, left_pipe, right_pipe)`。
///
/// 会跳过转义的 `\|` 以及行内代码 `` `...` `` 内部的竖线。
pub(crate) fn table_cells(chars: &[char]) -> Vec<(Range<usize>, Option<usize>, Option<usize>)> {
    let mut pipes = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '\\' if i + 1 < chars.len() => i += 2,
            '`' => {
                let open_end = i + chars[i..].iter().take_while(|&&c| c == '`').count();
                let d = open_end - i;
                let mut k = open_end;
                let mut closed = None;
                while k < chars.len() {
                    if chars[k] == '`' {
                        let run_end = k + chars[k..].iter().take_while(|&&c| c == '`').count();
                        if run_end - k == d {
                            closed = Some(run_end);
                            break;
                        }
                        k = run_end;
                    } else {
                        k += 1;
                    }
                }
                i = closed.unwrap_or(open_end);
            }
            '|' => {
                pipes.push(i);
                i += 1;
            }
            _ => i += 1,
        }
    }
    if pipes.is_empty() {
        return Vec::new();
    }
    let first_non_ws = chars.iter().position(|c| !c.is_whitespace()).unwrap_or(0);
    let last_non_ws = chars.iter().rposition(|c| !c.is_whitespace()).unwrap_or(0);
    let leading = pipes.first().copied() == Some(first_non_ws);
    let trailing = pipes.last().copied() == Some(last_non_ws);
    let mut bounds = Vec::with_capacity(pipes.len() + 2);
    if !leading {
        bounds.push((None, 0));
    }
    for &p in &pipes {
        bounds.push((Some(p), p));
    }
    if !trailing {
        bounds.push((None, chars.len()));
    }
    let mut out = Vec::with_capacity(bounds.len().saturating_sub(1));
    for pair in bounds.windows(2) {
        let (lp, l_at) = pair[0];
        let (rp, r_at) = pair[1];
        let start = if lp.is_some() { l_at + 1 } else { l_at };
        out.push((start..r_at, lp, rp));
    }
    out
}

/// 返回光标 `caret_col` 在表格行 `chars` 中所在的 0-based 列下标。
pub(crate) fn table_col_at(chars: &[char], caret_col: usize) -> Option<usize> {
    let cells = table_cells(chars);
    if cells.is_empty() {
        return None;
    }
    for (idx, (range, lp, rp)) in cells.iter().enumerate() {
        let lo = lp.unwrap_or(range.start);
        let hi = rp.unwrap_or(range.end);
        if caret_col >= lo && caret_col <= hi {
            if Some(caret_col) == *rp && idx + 1 < cells.len() {
                return Some(idx + 1);
            }
            return Some(idx);
        }
    }
    if caret_col < cells[0].0.start {
        Some(0)
    } else {
        Some(cells.len() - 1)
    }
}

/// 围绕 `line` 在上下最多 [`TABLE_SCAN_LIMIT`] 行内定位连续 GFM 表格 `(header_line, end_line)`。
pub(crate) fn detect_table_at_line(text: &impl Lines, line: usize) -> Option<(usize, usize)> {
    let line_count = text.line_count();
    if line >= line_count {
        return None;
    }
    let has_pipe = |l: usize| {
        text.line_prefix(l, MAX_LINE_BYTES)
            .slice()
            .chars()
            .any(|c| c == '|')
    };
    if !has_pipe(line) {
        return None;
    }
    let mut start = line;
    while start > 0 && line - start < TABLE_SCAN_LIMIT && has_pipe(start - 1) {
        start -= 1;
    }
    let mut end = line;
    while end + 1 < line_count && end - line < TABLE_SCAN_LIMIT && has_pipe(end + 1) {
        end += 1;
    }
    if start + 1 > end {
        return None;
    }
    if !is_table_delimiter_chars(text.line_prefix(start + 1, MAX_LINE_BYTES).slice().chars()) {
        return None;
    }
    Some((start, end))
}

/// 提取 `line` 行第 `col` 列（0-based）的去首尾空白文本；超出长度上限时截断。
pub(crate) fn extract_cell_text(text: &impl Lines, line: usize, col: usize) -> Option<String> {
    let chars: Vec<char> = text
        .line_prefix(line, MAX_LINE_BYTES)
        .slice()
        .chars()
        .take(MAX_LINE_CHARS)
        .collect();
    let (range, _, _) = table_cells(&chars).into_iter().nth(col)?;
    let s: String = chars[range].iter().collect();
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.to_owned())
}

/// 解析分隔行各列的对齐方式。
pub(crate) fn parse_delimiter_alignments(chars: &[char]) -> Vec<TableAlign> {
    table_cells(chars)
        .into_iter()
        .map(|(range, _, _)| {
            let s: String = chars[range].iter().collect();
            let t = s.trim();
            let left = t.starts_with(':');
            let right = t.ends_with(':');
            match (left, right) {
                (true, true) => TableAlign::Center,
                (true, false) => TableAlign::Left,
                (false, true) => TableAlign::Right,
                (false, false) => TableAlign::None,
            }
        })
        .collect()
}

/// 按显示列宽测量单元格文本宽度（CJK 全角字符计 2 列，组合记号计 0 列）。
pub(crate) fn cell_display_width(s: &str, tab_width: usize) -> usize {
    let mut behind = Behind::default();
    let mut at = 0usize;
    for c in s.chars() {
        at += behind.cells(c, at, tab_width.max(1));
    }
    at
}

/// 提取表格行在第一个 `|` 之前的缩进/引用前缀（例如 `"  "` 或 `"> "`）。
fn line_prefix_before_table(line: &str) -> &str {
    let mut end = 0usize;
    for (idx, ch) in line.char_indices() {
        if matches!(ch, ' ' | '\t' | '>') {
            end = idx + ch.len_utf8();
        } else {
            break;
        }
    }
    &line[..end]
}

/// 格式化连续 GFM 表格文本行，按 CJK 实际显示宽度对齐所有列并保留对齐冒号与共同前缀。
pub(crate) fn format_table_lines(lines: &[String], tab_width: usize) -> Option<Vec<String>> {
    if lines.len() < 2 {
        return None;
    }
    let delim_chars: Vec<char> = lines[1].chars().collect();
    if !is_table_delimiter_chars(delim_chars.iter().copied()) {
        return None;
    }
    let prefix = line_prefix_before_table(&lines[0]);
    let delim_stripped = lines[1].strip_prefix(prefix).unwrap_or(lines[1].as_str());
    let aligns = parse_delimiter_alignments(&delim_stripped.chars().collect::<Vec<_>>());
    let mut rows: Vec<Vec<String>> = Vec::with_capacity(lines.len());
    let mut max_cols = aligns.len();

    for (idx, line) in lines.iter().enumerate() {
        let stripped = line.strip_prefix(prefix).unwrap_or(line.as_str());
        let chars: Vec<char> = stripped.chars().collect();
        let cells = table_cells(&chars);
        // 粗筛只看行内有没有竖线。若竖线都被转义或位于行内代码中，
        // 就不能把这行当成缺格的表格行补空，否则会清空原文。
        if cells.is_empty() {
            return None;
        }
        if idx == 1 {
            max_cols = max_cols.max(cells.len());
            rows.push(Vec::new());
            continue;
        }
        let values: Vec<String> = cells
            .into_iter()
            .map(|(r, _, _)| chars[r].iter().collect::<String>().trim().to_owned())
            .collect();
        max_cols = max_cols.max(values.len());
        rows.push(values);
    }
    let mut col_w = vec![3usize; max_cols];
    for (row_idx, row) in rows.iter().enumerate() {
        if row_idx == 1 {
            continue;
        }
        for (c, cell) in row.iter().enumerate() {
            col_w[c] = col_w[c].max(cell_display_width(cell, tab_width));
        }
    }

    let mut out = Vec::with_capacity(lines.len());
    for (row_idx, row) in rows.iter().enumerate() {
        let mut buf = String::with_capacity(prefix.len() + max_cols * 8);
        buf.push_str(prefix);
        buf.push('|');
        if row_idx == 1 {
            for (c, &w) in col_w.iter().enumerate() {
                let align = aligns.get(c).copied().unwrap_or(TableAlign::None);
                buf.push(' ');
                match align {
                    TableAlign::None => buf.push_str(&"-".repeat(w)),
                    TableAlign::Left => {
                        buf.push(':');
                        buf.push_str(&"-".repeat(w.saturating_sub(1)));
                    }
                    TableAlign::Right => {
                        buf.push_str(&"-".repeat(w.saturating_sub(1)));
                        buf.push(':');
                    }
                    TableAlign::Center => {
                        buf.push(':');
                        buf.push_str(&"-".repeat(w.saturating_sub(2)));
                        buf.push(':');
                    }
                }
                buf.push_str(" |");
            }
        } else {
            for (c, &w) in col_w.iter().enumerate() {
                let cell = row.get(c).map_or("", String::as_str);
                let pad = w.saturating_sub(cell_display_width(cell, tab_width));
                let align = aligns.get(c).copied().unwrap_or(TableAlign::None);
                buf.push(' ');
                match align {
                    TableAlign::None | TableAlign::Left => {
                        buf.push_str(cell);
                        buf.push_str(&" ".repeat(pad));
                    }
                    TableAlign::Right => {
                        buf.push_str(&" ".repeat(pad));
                        buf.push_str(cell);
                    }
                    TableAlign::Center => {
                        let left_pad = pad / 2;
                        let right_pad = pad - left_pad;
                        buf.push_str(&" ".repeat(left_pad));
                        buf.push_str(cell);
                        buf.push_str(&" ".repeat(right_pad));
                    }
                }
                buf.push_str(" |");
            }
        }
        out.push(buf);
    }
    Some(out)
}

/// 生成包含 `cols` 个空单元格的新表格行（保留共同前缀）。
fn blank_table_row(prefix: &str, cols: usize) -> String {
    let mut row = String::with_capacity(prefix.len() + cols * 4 + 1);
    row.push_str(prefix);
    row.push('|');
    for _ in 0..cols {
        row.push_str("  |");
    }
    row
}

/// 返回跳转进 `(line, col)` 单元格后的选区：非空时选中去除首尾空白的正文，为空时落在内侧空格处。
fn cell_landing_selection(text: &impl Lines, line: usize, col: usize) -> Option<Selection> {
    let chars: Vec<char> = text
        .line_prefix(line, MAX_LINE_BYTES)
        .slice()
        .chars()
        .take(MAX_LINE_CHARS)
        .collect();
    let (range, _, _) = table_cells(&chars).into_iter().nth(col)?;
    let line_start = text.line_start(line);
    let inner = &chars[range.clone()];
    let lead = inner.iter().take_while(|c| c.is_whitespace()).count();
    let trail = inner.iter().rev().take_while(|c| c.is_whitespace()).count();
    if lead < inner.len() {
        let a = line_start + range.start + lead;
        let b = line_start + range.end - trail;
        Some(Selection::new(a, b))
    } else {
        let caret = if range.len() >= 2 {
            line_start + range.start + 1
        } else {
            line_start + range.start
        };
        Some(Selection::point(caret))
    }
}

impl App {
    /// 在 Markdown 源码模式的 GFM 表格内用 `Tab` / `Shift+Tab` 切换单元格，末格自动追加新行。
    pub(in crate::app) fn step_markdown_source_table(&mut self, forward: bool) -> bool {
        if self.focus != Focus::Editor || self.markdown_live() || !self.markdown_writing() {
            return false;
        }
        let Some(doc) = self.editor.active_mut() else {
            return false;
        };
        if !doc.extra_selections().is_empty() || doc.readonly_reason().is_some() {
            return false;
        }
        let (from_line, _) = doc.text().pos_to_line_col(doc.selection.from());
        let (to_line, _) = doc.text().pos_to_line_col(doc.selection.to());
        if from_line != to_line {
            return false;
        }
        let (caret_line, caret_col) = doc.text().pos_to_line_col(doc.selection.head);
        let Some((header_line, end_line)) = detect_table_at_line(doc.text(), caret_line) else {
            return false;
        };
        let row_chars: Vec<char> = doc
            .text()
            .line_prefix(caret_line, MAX_LINE_BYTES)
            .slice()
            .chars()
            .take(MAX_LINE_CHARS)
            .collect();
        let cells = table_cells(&row_chars);
        let col_idx = table_col_at(&row_chars, caret_col).unwrap_or(0);
        let num_cols = cells.len().max(1);

        let delim_line = header_line + 1;
        let eol = doc.line_ending.as_str();

        if forward {
            let append_new_row = (caret_line == end_line && col_idx + 1 >= num_cols)
                || ((caret_line == delim_line
                    || (caret_line == header_line && col_idx + 1 >= num_cols))
                    && end_line == delim_line);
            if append_new_row {
                let header_text = doc.text().line_content(header_line).slice().to_string();
                let prefix = line_prefix_before_table(&header_text);
                let header_cols = table_cells(&header_text.chars().collect::<Vec<_>>())
                    .len()
                    .max(num_cols);
                let new_row = blank_table_row(prefix, header_cols);
                let insert_at = doc.text().line_end(end_line);
                let inserted = format!("{eol}{new_row}");
                let caret = insert_at + eol.chars().count() + prefix.chars().count() + 2;
                let before = doc.selection;
                let tx = Transaction::new(
                    vec![Change {
                        start: insert_at,
                        removed: String::new(),
                        inserted,
                    }],
                    before,
                    Selection::point(caret),
                    EditKind::Other,
                );
                doc.apply(tx);
                doc.goal_cell = None;
                self.ensure_caret_visible();
                self.reset_blink();
                self.request_redraw();
                return true;
            }
            let (target_line, target_col) = if caret_line == delim_line {
                (header_line + 2, 0)
            } else if col_idx + 1 < num_cols {
                (caret_line, col_idx + 1)
            } else if caret_line == header_line {
                (header_line + 2, 0)
            } else {
                (caret_line + 1, 0)
            };
            if let Some(sel) = cell_landing_selection(doc.text(), target_line, target_col) {
                doc.selection = sel;
                doc.goal_cell = None;
                self.ensure_caret_visible();
                self.reset_blink();
                self.request_redraw();
            }
            true
        } else {
            let (target_line, target_col) = if col_idx > 0 {
                (caret_line, col_idx - 1)
            } else if caret_line == header_line {
                return true;
            } else if caret_line == header_line + 2 || caret_line == delim_line {
                let header_chars: Vec<char> = doc
                    .text()
                    .line_prefix(header_line, MAX_LINE_BYTES)
                    .slice()
                    .chars()
                    .take(MAX_LINE_CHARS)
                    .collect();
                (
                    header_line,
                    table_cells(&header_chars).len().saturating_sub(1),
                )
            } else {
                let prev_line = caret_line - 1;
                let prev_chars: Vec<char> = doc
                    .text()
                    .line_prefix(prev_line, MAX_LINE_BYTES)
                    .slice()
                    .chars()
                    .take(MAX_LINE_CHARS)
                    .collect();
                (prev_line, table_cells(&prev_chars).len().saturating_sub(1))
            };
            if let Some(sel) = cell_landing_selection(doc.text(), target_line, target_col) {
                doc.selection = sel;
                doc.goal_cell = None;
                self.ensure_caret_visible();
                self.reset_blink();
                self.request_redraw();
            }
            true
        }
    }

    /// 格式化并按显示宽度对齐光标所在的 GFM 表格（单步可撤销）。
    pub(in crate::app) fn format_markdown_source_table(&mut self) -> bool {
        let tab_width = self.editor.active_tab_width();
        let Some(doc) = self.editor.active_mut() else {
            return false;
        };
        if doc.readonly_reason().is_some() || !doc.edits_text() {
            return false;
        }
        let (caret_line, caret_col) = doc.text().pos_to_line_col(doc.selection.head);
        let Some((header_line, end_line)) = detect_table_at_line(doc.text(), caret_line) else {
            return false;
        };
        let row_chars: Vec<char> = doc
            .text()
            .line_prefix(caret_line, MAX_LINE_BYTES)
            .slice()
            .chars()
            .take(MAX_LINE_CHARS)
            .collect();
        let active_col = table_col_at(&row_chars, caret_col).unwrap_or(0);

        let raw_lines: Vec<String> = (header_line..=end_line)
            .map(|l| doc.text().line_content(l).slice().to_string())
            .collect();
        let Some(formatted) = format_table_lines(&raw_lines, tab_width) else {
            return false;
        };
        // 每行只替换正文，保留原来的换行符。倒序应用，使每个行首仍是原文中的位置。
        let mut changes = Vec::new();
        for (offset, (removed, inserted)) in raw_lines.into_iter().zip(formatted).enumerate().rev()
        {
            if removed != inserted {
                changes.push(Change {
                    start: doc.text().line_start(header_line + offset),
                    removed,
                    inserted,
                });
            }
        }
        if changes.is_empty() {
            self.flash(t!("editor-table-formatted"));
            return true;
        }
        let before = doc.selection;
        let tx = Transaction::new(changes, before, before, EditKind::Other);
        doc.apply(tx);
        if let Some(sel) = cell_landing_selection(doc.text(), caret_line, active_col) {
            doc.selection = sel;
        }
        doc.goal_cell = None;
        self.ensure_caret_visible();
        self.reset_blink();
        self.flash(t!("editor-table-formatted"));
        self.request_redraw();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_cjk_table_preserving_alignment_and_prefix() {
        let input = vec![
            "> | 名称|数量|备注 |".to_owned(),
            "> |:---|:---:|---:|".to_owned(),
            "> | 苹果 | 2 | ok |".to_owned(),
            "> | 香蕉牛奶 | 100 | 好吃 |".to_owned(),
        ];
        let out = format_table_lines(&input, 4).expect("table should format");
        assert_eq!(out[0], "> | 名称     | 数量 | 备注 |");
        assert_eq!(out[1], "> | :------- | :--: | ---: |");
        assert_eq!(out[2], "> | 苹果     |  2   |   ok |");
        assert_eq!(out[3], "> | 香蕉牛奶 | 100  | 好吃 |");
    }

    #[test]
    fn table_cells_ignore_escaped_and_code_pipes() {
        let row: Vec<char> = "| `a|b` | c\\|d | value |".chars().collect();
        assert_eq!(table_col_at(&row, 2), Some(0));
        assert_eq!(table_col_at(&row, 10), Some(1));
        assert_eq!(table_col_at(&row, 18), Some(2));
        let no_edges: Vec<char> = "one | two | three".chars().collect();
        assert_eq!(table_col_at(&no_edges, 0), Some(0));
        assert_eq!(table_col_at(&no_edges, 6), Some(1));
        assert_eq!(table_col_at(&no_edges, 14), Some(2));
    }

    #[test]
    fn normalizes_short_rows_and_detects_table() {
        let input = vec![
            "| A | B | C |".to_owned(),
            "| --- | --- | --- |".to_owned(),
            "| only1 |".to_owned(),
        ];
        let out = format_table_lines(&input, 4).expect("table should format");
        assert_eq!(out[2], "| only1 |     |     |");
        let rope =
            ropey::Rope::from_str("intro\n\n| H1 | H2 |\n| --- | --- |\n| 1 | 2 |\n\ntail\n");
        assert_eq!(detect_table_at_line(&rope, 2), Some((2, 4)));
        assert_eq!(detect_table_at_line(&rope, 4), Some((2, 4)));
        assert_eq!(detect_table_at_line(&rope, 0), None);
        assert_eq!(extract_cell_text(&rope, 2, 1).as_deref(), Some("H2"));
    }
}
