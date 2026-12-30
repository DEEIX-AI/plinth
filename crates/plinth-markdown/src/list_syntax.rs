//! 统一的 Markdown 列表标记、引用前缀与 Tab 列宽解析器。
//!
//! 集中维护 `CommonMark` / GFM 列表行的语法扫描，避免 `enter`、`blocks`、`incremental`、
//! `input_rules`、`clipboard` 与 `plinth-typeset` 各自维护一套规则不一致的前缀检查。

use std::ops::Range;

mod containers;
pub use containers::{ItemMargin, ListFence, ListRow, ListScan, after_quotes};

/// 按 `CommonMark` Tab Stop（4 列对齐）将单个字节推进后的列号返回。
pub fn advance_column(col: usize, byte: u8) -> usize {
    if byte == b'\t' {
        col + 4 - col % 4
    } else {
        col + 1
    }
}

/// 按 `CommonMark` Tab Stop（4 列对齐）从起始列号 `start_col` 计算推进后的视觉列号。
pub fn advance_columns(start_col: usize, s: &str) -> usize {
    s.bytes().fold(start_col, advance_column)
}

/// 按 `CommonMark` Tab Stop（4 列对齐）计算缩进前缀的视觉列宽。
pub fn indent_columns(s: &str) -> usize {
    advance_columns(0, s)
}

/// 按 `CommonMark` 规则计算列表项正文内容的起始列号（不含任务框 `[ ] `）。
///
/// 标点后紧跟 1..=4 列空白且其后非空时，内容列紧跟该空白；空白超过 4 列（缩进代码块）
/// 或空项时，仅计入 1 列分隔空白。
pub fn content_column(
    indent_cols: usize,
    marker_len: usize,
    gap: &str,
    empty_after_gap: bool,
) -> usize {
    let marker = indent_cols + marker_len;
    let end = gap.bytes().fold(marker, advance_column);
    if !empty_after_gap && (1..=4).contains(&(end - marker)) {
        end
    } else {
        marker + 1
    }
}

/// 从行首移除至多 `cols` 个视觉列的空白（`' '` / `'\t'`）；若 Tab 被部分截断或后续前导空白含 Tab
/// 导致 Tab Stop 偏移，则按整段前导空白列宽展开为空格。
pub fn strip_columns(line: &str, cols: usize) -> String {
    if cols == 0 || line.is_empty() {
        return line.to_owned();
    }
    let ws_end = line
        .bytes()
        .take_while(|&b| matches!(b, b' ' | b'\t'))
        .count();
    let mut col = 0usize;
    let mut consumed = 0usize;
    for b in line[..ws_end].bytes() {
        let next = advance_column(col, b);
        consumed += 1;
        if next >= cols {
            if line[consumed..ws_end].contains('\t') {
                let orig_cols = indent_columns(&line[..ws_end]);
                let mut out = " ".repeat(orig_cols.saturating_sub(cols));
                out.push_str(&line[ws_end..]);
                return out;
            }
            let mut out = " ".repeat(next - cols);
            out.push_str(&line[consumed..]);
            return out;
        }
        col = next;
    }
    line[consumed..].to_owned()
}

/// 判断去除了前导缩进后的行是否构成 `CommonMark` 水平分隔线（`---`、`- - -`、`***`、`___`）。
pub fn is_thematic_break(trimmed: &str) -> bool {
    let bytes = trimmed.trim_end_matches(['\r', '\n']).as_bytes();
    let Some(&mark) = bytes.first() else {
        return false;
    };
    if !matches!(mark, b'-' | b'*' | b'_') {
        return false;
    }
    let mut count = 0usize;
    for &b in bytes {
        if b == mark {
            count += 1;
        } else if !matches!(b, b' ' | b'\t') {
            return false;
        }
    }
    count >= 3
}

/// `CommonMark` 列表序号最多九位。主动生成标记时才限制数值。
pub const MAX_ORDERED_MARKER: u64 = 999_999_999;

/// 新建空项时沿用最后一个合法编号，避免第十位把新项变成普通段落。
pub(crate) fn next_marker(number: u64) -> u64 {
    number.saturating_add(1).min(MAX_ORDERED_MARKER)
}

/// 列表标记的类型与序号信息。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListMarkerKind {
    /// 无序列表标记（`'-'`、`'*'` 或 `'+'`）。
    Bullet(char),
    /// 有序列表标记（1..=9 位数字加 `'.'` 或 `')'`）。
    Ordered {
        /// 起始/当前数字。
        number: u64,
        /// 序号后的定界符（`'.'` 或 `')'`）。
        delimiter: char,
    },
}

/// GFM 任务列表复选框信息。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaskMarker {
    /// 是否为已勾选状态（`[x]` / `[X]`）。
    pub checked: bool,
    /// 复选框连同可选尾随空白在行内的字节长度（带空白为 4，行尾裸框为 3）。
    pub len: usize,
}

/// 单行列表前缀的完整结构化解析结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParsedListLine<'a> {
    /// 行首引用前缀（含 `>` 与相邻空白）。
    pub quote: &'a str,
    /// 引用层数（`>` 的个数）。
    pub quote_depth: usize,
    /// 引用前缀之后、列表标记之前的缩进切片。
    pub indent: &'a str,
    /// `indent` 按 4 列 Tab Stop 换算的视觉列宽。
    pub indent_cols: usize,
    /// 列表标记首字节在整行中的偏移（等于 `quote.len() + indent.len()`）。
    pub marker_start: usize,
    /// 列表标记本体切片（如 `"-"`、`"."` 前带数字的 `"1."`、`"12)"`）。
    pub bullet: &'a str,
    /// 列表标记的结构化类型。
    pub kind: ListMarkerKind,
    /// 列表标记后紧跟的空白切片（至少 1 字节）。
    pub gap: &'a str,
    /// 可选的 GFM 任务列表复选框。
    pub task: Option<TaskMarker>,
    /// 列表标记（以及可选任务框）之后的正文切片。
    pub rest: &'a str,
}

impl ParsedListLine<'_> {
    /// 列表标记及尾随空白结束处的字节偏移（**不含**任务框 `[ ] `）。
    pub fn marker_end(&self) -> usize {
        self.marker_start + self.bullet.len() + self.gap.len()
    }

    /// 正文内容开始的字节偏移（**包含**任务框 `[ ] `）。
    pub fn body_start(&self) -> usize {
        self.marker_end() + self.task.map_or(0, |t| t.len)
    }

    /// 实时输入的起点。列表和任务框只占用一个分隔符，其余空白逐字可编辑。
    /// 续行的语法缩进仍由 [`Self::content_col`] 决定。
    pub fn editing_start(&self) -> usize {
        if self.task.is_some() {
            self.body_start()
        } else {
            self.marker_start + self.bullet.len() + self.gap.len().min(1)
        }
    }

    /// 列表标记（含尾随空白与可选任务框）在整行中的字节范围。
    pub fn prefix_range(&self) -> Range<usize> {
        self.marker_start..self.body_start()
    }

    /// 该列表项的 `CommonMark` 内容起始列号（**不含**任务框 `[ ] `，相对引用前缀之后）。
    pub fn content_col(&self) -> usize {
        let quote_cols = indent_columns(self.quote);
        let indent_end = advance_columns(quote_cols, self.indent);
        content_column(
            indent_end,
            self.bullet.len(),
            self.gap,
            self.task.is_none() && self.rest.trim().is_empty(),
        )
        .saturating_sub(quote_cols)
    }

    /// 续行中属于此项缩进的字节数。任务框不计入续行，额外输入的空格仍属于正文。
    pub fn continuation_bytes(&self, line: &str) -> Option<usize> {
        let (quote, depth) = parse_quote_prefix(line);
        if depth != self.quote_depth {
            return None;
        }
        let mut col = indent_columns(quote);
        let target = col + self.content_col();
        for (i, b) in line[quote.len()..].bytes().enumerate() {
            if !matches!(b, b' ' | b'\t') {
                break;
            }
            col = advance_column(col, b);
            if col >= target {
                return (col == target).then_some(quote.len() + i + 1);
            }
        }
        None
    }

    /// 是否为有序列表项。
    pub fn is_ordered(&self) -> bool {
        matches!(self.kind, ListMarkerKind::Ordered { .. })
    }

    /// 是否带任务复选框。
    pub fn is_task(&self) -> bool {
        self.task.is_some()
    }

    /// 有序列表项的序号；无序列表项返回 `None`。
    pub fn number(&self) -> Option<u64> {
        match self.kind {
            ListMarkerKind::Ordered { number, .. } => Some(number),
            ListMarkerKind::Bullet(_) => None,
        }
    }

    /// 列表标记的末尾定界字节（`'-'`/`'*'`/`'+'`/`'.'`/`')'`）。
    pub fn delimiter_byte(&self) -> u8 {
        match self.kind {
            ListMarkerKind::Bullet(ch) => ch as u8,
            ListMarkerKind::Ordered { delimiter, .. } => delimiter as u8,
        }
    }
}

/// 解析行首连续的引用标记（`>` 及其前后空白），返回 `(前缀切片, 引用层数)`。
pub fn parse_quote_prefix(line: &str) -> (&str, usize) {
    let bytes = line.as_bytes();
    let mut at = 0usize;
    let mut depth = 0usize;
    loop {
        let ws = bytes[at..]
            .iter()
            .take_while(|&&b| b == b' ' || b == b'\t')
            .count();
        if bytes.get(at + ws) != Some(&b'>') {
            break;
        }
        depth += 1;
        at += ws + 1;
        if matches!(bytes.get(at), Some(b' ' | b'\t')) {
            at += 1;
        }
    }
    (&line[..at], depth)
}

/// 剥离行首恰好 `depth` 层引用标记（`>` 及其前后空白，规则与 [`parse_quote_prefix`] 一致）；
/// 若引用层数不足 `depth` 则返回 `None`。
pub fn strip_n_quotes(line: &str, depth: usize) -> Option<&str> {
    let bytes = line.as_bytes();
    let mut at = 0usize;
    for _ in 0..depth {
        let ws = bytes[at..]
            .iter()
            .take_while(|&&b| matches!(b, b' ' | b'\t'))
            .count();
        if bytes.get(at + ws) != Some(&b'>') {
            return None;
        }
        at += ws + 1;
        if matches!(bytes.get(at), Some(b' ' | b'\t')) {
            at += 1;
        }
    }
    Some(&line[at..])
}

fn parse_task_prefix(after: &str) -> Option<TaskMarker> {
    let bytes = after.trim_end_matches(['\r', '\n']).as_bytes();
    if bytes.len() < 3 || bytes[0] != b'[' || bytes[2] != b']' {
        return None;
    }
    let checked = match bytes[1] {
        b' ' => false,
        b'x' | b'X' => true,
        _ => return None,
    };
    if bytes.len() == 3 {
        Some(TaskMarker { checked, len: 3 })
    } else if matches!(bytes[3], b' ' | b'\t') {
        Some(TaskMarker { checked, len: 4 })
    } else {
        None
    }
}

fn parse_list_line_inner(line: &str, allow_bare: bool) -> Option<ParsedListLine<'_>> {
    let (quote, quote_depth) = parse_quote_prefix(line);
    let after_quote = &line[quote.len()..];
    let indent_len = after_quote
        .bytes()
        .take_while(|&b| b == b' ' || b == b'\t')
        .count();
    let indent = &after_quote[..indent_len];
    let body = &after_quote[indent_len..];
    if is_thematic_break(body) {
        return None;
    }
    let bytes = body.as_bytes();
    let (bullet_len, kind) = match bytes.first()? {
        b @ (b'-' | b'*' | b'+') => (1, ListMarkerKind::Bullet(*b as char)),
        b'0'..=b'9' => {
            let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
            if !(1..=9).contains(&digits) {
                return None;
            }
            let delim = match bytes.get(digits) {
                Some(&d @ (b'.' | b')')) => d as char,
                _ => return None,
            };
            let number = body[..digits].parse::<u64>().ok()?;
            (
                digits + 1,
                ListMarkerKind::Ordered {
                    number,
                    delimiter: delim,
                },
            )
        }
        _ => return None,
    };
    let gap_len = bytes[bullet_len..]
        .iter()
        .take_while(|&&b| b == b' ' || b == b'\t')
        .count();
    let after_gap = &body[bullet_len + gap_len..];
    if gap_len == 0 && !(allow_bare && after_gap.trim_end_matches(['\r', '\n']).is_empty()) {
        return None;
    }
    let quote_cols = indent_columns(quote);
    let indent_end_col = advance_columns(quote_cols, indent);
    let marker_end_col = indent_end_col + bullet_len;
    let raw_gap = &body[bullet_len..bullet_len + gap_len];
    let gap_cols = advance_columns(marker_end_col, raw_gap) - marker_end_col;
    let is_indented_code_gap = !after_gap.trim().is_empty() && gap_cols > 4;
    let (gap, task, rest) = if is_indented_code_gap {
        let split = if raw_gap.starts_with(' ') || raw_gap.starts_with('\t') {
            1
        } else {
            gap_len
        };
        (
            &body[bullet_len..bullet_len + split],
            None,
            &body[bullet_len + split..],
        )
    } else {
        let task = if gap_len > 0 {
            parse_task_prefix(after_gap)
        } else {
            None
        };
        let rest = match task {
            Some(t) => &after_gap[t.len..],
            None => after_gap,
        };
        (raw_gap, task, rest)
    };
    Some(ParsedListLine {
        quote,
        quote_depth,
        indent,
        indent_cols: indent_end_col.saturating_sub(quote_cols),
        marker_start: quote.len() + indent_len,
        bullet: &body[..bullet_len],
        kind,
        gap,
        task,
        rest,
    })
}

/// 解析单行开头的列表标记（允许前导引用前缀 `>`，拒绝 `- - -` / `* * *` 分隔线）。
pub fn parse_list_line(line: &str) -> Option<ParsedListLine<'_>> {
    parse_list_line_inner(line, false)
}

/// 解析事件可以从列表标记前的可选缩进开始。只接受同一行、同一引用内的缩进，
/// 返回的标记位置和内容列始终由原文决定。
pub fn parse_list_item_at(row: &str, event_start: usize) -> Option<ParsedListLine<'_>> {
    let marker = parse_list_line(row)?;
    (marker.quote.len()..=marker.marker_start)
        .contains(&event_start)
        .then_some(marker)
}

/// 仅在不含前导引用前缀（`>`）时解析列表标记。
pub fn parse_list_line_no_quote(line: &str) -> Option<ParsedListLine<'_>> {
    parse_list_line_inner(line, false).filter(|p| p.quote_depth == 0)
}

/// 仅在不含前导引用前缀（`>`）时解析列表标记，并允许行尾裸记号（`-`、`1.`）。
pub fn parse_list_line_allow_bare_no_quote(line: &str) -> Option<ParsedListLine<'_>> {
    parse_list_line_inner(line, true).filter(|p| p.quote_depth == 0)
}

/// 剥离行首无序或有序列表记号（允许行尾裸记号 `-`、`1.`，拒绝分隔线），返回剩余切片。
///
/// `ordered` 为 `Some(true)` 时仅匹配有序标记，`Some(false)` 时仅匹配无序标记，`None` 时二者皆可。
pub fn strip_list_prefix_allow_bare(trimmed: &str, ordered: Option<bool>) -> Option<&str> {
    if is_thematic_break(trimmed) {
        return None;
    }
    let bytes = trimmed.as_bytes();
    let bullet_len = if ordered != Some(true)
        && matches!(bytes.first(), Some(b'-' | b'*' | b'+'))
        && matches!(bytes.get(1), None | Some(b' ' | b'\t' | b'\n' | b'\r'))
    {
        1
    } else if ordered != Some(false) {
        let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
        if (1..=9).contains(&digits)
            && matches!(bytes.get(digits), Some(b'.' | b')'))
            && matches!(
                bytes.get(digits + 1),
                None | Some(b' ' | b'\t' | b'\n' | b'\r')
            )
        {
            digits + 1
        } else {
            return None;
        }
    } else {
        return None;
    };
    let skip = if matches!(bytes.get(bullet_len), Some(b' ' | b'\t')) {
        bullet_len + 1
    } else {
        bullet_len
    };
    Some(&trimmed[skip..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bullets_ordered_and_tasks() {
        let b = parse_list_line("- item").unwrap();
        assert_eq!(b.kind, ListMarkerKind::Bullet('-'));
        assert_eq!(b.task, None);
        assert_eq!(b.marker_end(), 2);
        assert_eq!(b.body_start(), 2);
        assert_eq!(b.content_col(), 2);
        assert_eq!(b.rest, "item");

        let o = parse_list_line("  12) [x]\tdone").unwrap();
        assert_eq!(o.indent_cols, 2);
        assert_eq!(
            o.kind,
            ListMarkerKind::Ordered {
                number: 12,
                delimiter: ')'
            }
        );
        assert_eq!(
            o.task,
            Some(TaskMarker {
                checked: true,
                len: 4
            })
        );
        assert_eq!(o.rest, "done");
        assert_eq!(o.content_col(), 6);
        assert_eq!(o.body_start(), 10);

        let eol_task = parse_list_line("- [ ]").unwrap();
        assert_eq!(
            eol_task.task,
            Some(TaskMarker {
                checked: false,
                len: 3
            })
        );
        assert_eq!(eol_task.rest, "");
        assert_eq!(eol_task.body_start(), 5);

        let quoted = parse_list_line("> - [X] done").unwrap();
        assert_eq!(quoted.quote, "> ");
        assert_eq!(quoted.quote_depth, 1);
        assert!(parse_list_line_no_quote("> - [X] done").is_none());
    }

    #[test]
    fn rejects_thematic_breaks() {
        for s in ["---", "- - -", "* * *", "___", "  - - -  ", "> - - -"] {
            assert!(parse_list_line(s).is_none(), "expected None for {s:?}");
        }
        assert!(strip_list_prefix_allow_bare("- - -", None).is_none());
        assert!(strip_list_prefix_allow_bare("* * *", Some(false)).is_none());
    }

    #[test]
    fn content_col_respects_commonmark_rules_and_excludes_checkbox() {
        assert_eq!(parse_list_line("- a").unwrap().content_col(), 2);
        assert_eq!(parse_list_line("-    a").unwrap().content_col(), 5);
        assert_eq!(parse_list_line("-     a").unwrap().content_col(), 2);
        assert_eq!(parse_list_line("-\ta").unwrap().content_col(), 4);
        assert_eq!(parse_list_line("- ").unwrap().content_col(), 2);
        let task = parse_list_line("10. [ ] a").unwrap();
        assert_eq!(task.content_col(), 4);
        assert_eq!(task.marker_end(), 4);
        assert_eq!(task.body_start(), 8);
    }

    #[test]
    fn strip_columns_handles_mixed_tabs_and_spaces() {
        assert_eq!(strip_columns("\t- a", 4), "- a");
        assert_eq!(strip_columns("      - b", 4), "  - b");
        assert_eq!(strip_columns("\t- a", 2), "  - a");
        assert_eq!(strip_columns("  x", 4), "x");
    }

    #[test]
    fn strip_list_prefix_allow_bare_handles_bare_and_spaced_markers() {
        assert_eq!(strip_list_prefix_allow_bare("-", Some(false)), Some(""));
        assert_eq!(
            strip_list_prefix_allow_bare("- item", Some(false)),
            Some("item")
        );
        assert_eq!(strip_list_prefix_allow_bare("-item", Some(false)), None);
        assert_eq!(strip_list_prefix_allow_bare("1.", Some(true)), Some(""));
        assert_eq!(strip_list_prefix_allow_bare("2) a", Some(true)), Some("a"));
        assert_eq!(strip_list_prefix_allow_bare("2) a", Some(false)), None);
        assert_eq!(strip_list_prefix_allow_bare("- a", Some(true)), None);
    }

    #[test]
    fn review_regressions_eol_code_gap_quote_tabs_and_bare_no_quote() {
        // Trailing \r / \n in thematic break & bare task.
        assert_eq!(strip_list_prefix_allow_bare("- - -\r\n", None), None);
        assert!(parse_list_line("- - -\r\n").is_none());
        let cr_task = parse_list_line("- [ ]\r").unwrap();
        assert_eq!(
            cr_task.task,
            Some(TaskMarker {
                checked: false,
                len: 3
            })
        );

        // CommonMark 5.2: 5+ space gap on non-empty line is indented code, not a task item.
        let code_gap = parse_list_line("-     [ ] foo").unwrap();
        assert_eq!(code_gap.task, None);
        assert_eq!(code_gap.gap, " ");
        assert_eq!(code_gap.rest, "    [ ] foo");
        assert_eq!(code_gap.content_col(), 2);

        // Tab-stop column calculation starts from column 0 including quote prefix.
        let qt = parse_list_line("> -\ta").unwrap();
        assert_eq!(qt.content_col(), 2);
        // ">  -\ta": quote="> "(2 cols), indent=" "(1 col), "-" at col 3 -> 4, "\t" -> col 8 (gap=4), rel=6.
        let qt2 = parse_list_line(">  -\ta").unwrap();
        assert_eq!(qt2.content_col(), 6);

        // strip_columns expands leading whitespace when a remaining '\t' would shift stops.
        assert_eq!(strip_columns("  \t- b", 2), "  - b");
        assert_eq!(strip_columns("  \t- b", 4), "- b");

        // Bare marker no-quote parser accepts "-" / "1." and rejects thematic breaks / quotes.
        assert!(parse_list_line_allow_bare_no_quote("-").is_some());
        assert!(parse_list_line_allow_bare_no_quote("1.").is_some());
        assert!(parse_list_line_allow_bare_no_quote("---").is_none());
        assert!(parse_list_line_allow_bare_no_quote("> -").is_none());
    }
}
