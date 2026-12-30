//! 阶段 3 交互命令规划：Callout 标题退格、表格 TSV 多格粘贴、末行全空 Enter 退表。

use std::ops::{Range, RangeInclusive};

use crate::paragraph;
use plinth_markdown::cells;
use ropey::Rope;

use super::{
    BackspaceAction, EditPlan, EnterPlan, LiveLeaf, diff_replace_plan, line_end, line_text,
};

/// Callout 提示块首行标记退格，或紧邻裸 `[!TYPE]` 首行之下的首个正文引用行退格：
/// 均无损退回普通引用块 `> ...`。
pub(super) fn plan_callout_backspace(rope: &Rope, caret_char: usize) -> Option<BackspaceAction> {
    let head = caret_char.min(rope.len_chars());
    let line = rope.char_to_line(head);
    let line_start_char = rope.line_to_char(line);
    let text = line_text(rope, line);
    let col_bytes = text
        .char_indices()
        .nth(head - line_start_char)
        .map_or(text.len(), |(b, _)| b);

    if let Some(header) = paragraph::callout_header(&text) {
        let trailing = &text[header.trailing.clone()];
        let after_space_col = header.marker.end + usize::from(trailing.starts_with(' '));
        let at_marker_edge = col_bytes == header.marker.start
            || col_bytes == header.marker.end
            || (!trailing.trim().is_empty() && col_bytes == after_space_col);
        if at_marker_edge {
            if trailing.trim().is_empty() && line + 1 < rope.len_lines() {
                let next_str = line_text(rope, line + 1);
                if let Some((next_quote, _, _)) = paragraph::quote_parts(&next_str) {
                    let next_start = rope.line_to_char(line + 1);
                    let quote_chars = next_quote.chars().count();
                    return Some(BackspaceAction::Replace {
                        range: line_start_char..next_start,
                        insert: String::new(),
                        caret: Some(line_start_char + quote_chars),
                    });
                }
            }
            let from = line_start_char + text[..header.marker.start].chars().count();
            let skip = if !trailing.trim().is_empty() {
                after_space_col
            } else {
                header.marker.end
            };
            let to = line_start_char + text[..skip].chars().count();
            return Some(BackspaceAction::Replace {
                range: from..to,
                insert: String::new(),
                caret: Some(from),
            });
        }
    }

    if line > 0 {
        let before = &text[..col_bytes];
        if let Some((quote, has_marker, rest)) = paragraph::quote_parts(before)
            && !has_marker
            && rest.trim().is_empty()
        {
            let prev = line_text(rope, line - 1);
            if let Some(header) = paragraph::callout_header(&prev)
                && prev[header.trailing.clone()].trim().is_empty()
            {
                let prev_depth = prev[..header.quote_end]
                    .bytes()
                    .filter(|&b| b == b'>')
                    .count();
                let cur_depth = quote.bytes().filter(|&b| b == b'>').count();
                if prev_depth == cur_depth {
                    let prev_start = rope.line_to_char(line - 1);
                    let deleted = line_start_char - prev_start;
                    return Some(BackspaceAction::Replace {
                        range: prev_start..line_start_char,
                        insert: String::new(),
                        caret: Some(head.saturating_sub(deleted)),
                    });
                }
            }
        }
    }

    None
}

/// 用一段内容替换矩形选区。链接只写入左上角一次，清空其他格与插入合并为同一次撤销。
/// 返回编辑方案和转义后内容在新文档中的起始字符位置，供粘贴后处理使用。
pub fn plan_replace_table_cells(
    opts: plinth_markdown::ParseOptions,
    rope: &Rope,
    table_range: Range<usize>,
    rows: RangeInclusive<usize>,
    cols: RangeInclusive<usize>,
    content: &str,
    placeholder: Option<Range<usize>>,
) -> Option<(EditPlan, usize)> {
    if content.is_empty() {
        return None;
    }
    let text = rope.get_byte_slice(table_range.clone())?.to_string();
    let (mut new, at) = cells::clear_cells(opts, &text, rows, cols)?;
    let (mut encoded, trailing_escape) = super::table_text::encode_table_text(content, false);
    if trailing_escape && new[at..].starts_with('|') {
        encoded.push(' ');
    }
    new.insert_str(at, &encoded);
    let mut plan = diff_replace_plan(
        rope,
        table_range.start,
        &text,
        &new,
        at + encoded.len(),
        true,
    );
    plan.paste = true;
    let start = plan.selection.head - encoded.chars().count();
    // 转义导致字符偏移变化时保留末尾光标，避免把邻近文本选作替代文字。
    if let Some(label) = placeholder.filter(|_| content == encoded) {
        plan.selection = plinth_core::Selection::new(start + label.start, start + label.end);
    }
    Some((plan, start))
}

/// 将制表符/换行分隔的多格文本粘贴到表格矩形选区中（按需自动扩充行与列），返回编辑方案及更新后的选区。
pub fn plan_paste_table_tsv(
    opts: plinth_markdown::ParseOptions,
    rope: &Rope,
    table_range: Range<usize>,
    rows: RangeInclusive<usize>,
    cols: RangeInclusive<usize>,
    tsv: &str,
) -> Option<(EditPlan, RangeInclusive<usize>, RangeInclusive<usize>)> {
    let range = table_range.start..table_range.end.min(rope.len_bytes());
    if range.start >= range.end {
        return None;
    }
    let text = rope.byte_slice(range.clone()).to_string();
    let (new, caret, rows, cols) = cells::paste_tsv(opts, &text, rows, cols, tsv)?;
    Some((
        diff_replace_plan(rope, range.start, &text, &new, caret, true),
        rows,
        cols,
    ))
}

/// 在表格最后一行所有单元格全空时按 `Enter`（`Step::Down`）：删去该空尾行并退出到表格下方的新段落。
pub fn plan_table_empty_last_row_exit(
    rope: &Rope,
    leaf: &LiveLeaf,
    caret_byte: usize,
    crlf: bool,
) -> Option<EnterPlan> {
    if !leaf.kind.is_table() || !(leaf.leaf.start..=leaf.leaf.end).contains(&caret_byte) {
        return None;
    }
    let table = rope.get_byte_slice(leaf.leaf.clone())?;
    let here = table.byte_to_line(caret_byte.checked_sub(leaf.leaf.start)?);
    if here < 2
        || (here + 1..table.len_lines()).any(|i| !table.line(i).chars().all(char::is_whitespace))
    {
        return None;
    }
    let separator = table.line(1).to_string();
    let layout = cells::TableLayout::new(leaf.parse_options, &separator);
    let line = table.line(here).to_string();
    let (_, body) = layout.row(table.line_to_byte(here), &line);
    let row_cells = cells::cells(leaf.parse_options, body);
    if body.trim().is_empty()
        || row_cells.is_empty()
        || !row_cells.iter().all(|c| c.content.is_empty())
    {
        return None;
    }
    let caret_char = rope.byte_to_char(caret_byte.min(rope.len_bytes()));
    let line = rope.char_to_line(caret_char);
    if line == 0 {
        return None;
    }
    // 与显式退表共用段首和行尾计算。收回纯插入不能还原删掉的行，交给撤销。
    let mut plan = EnterPlan::after_container(line_end(rope, line - 1), layout.margin(), crlf);
    plan.replace.end = super::CharOffset(line_end(rope, line));
    plan.retract = None;
    Some(plan)
}
