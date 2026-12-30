//! 只从原文规划单元格内的文字操作。移动和矩形选区由各自的命令处理。

use plinth_core::Selection;
use plinth_markdown::{self as markdown, Block, cells};
use ropey::Rope;
use std::borrow::Cow;

use super::{EditPlan, LiveLeaf, line_end, line_text, table_row_cells};
use crate::mapping::COMMAND_PARSE_BYTES;

/// 规划表格单元格内 ⇧↩ 插入 `<br>` 软换行（仅限单个非分隔单元格内部）。
pub fn plan_table_line_break(
    rope: &Rope,
    leaf: Option<&LiveLeaf>,
    selection: Selection,
) -> Option<EditPlan> {
    table_edit_context(rope, leaf, selection)?;
    let from = selection.from();
    Some(EditPlan {
        replace: selection.range(),
        insert: "<br>".to_owned(),
        selection: Selection::point(from + 4),
        paste: false,
        slide: false,
    })
}

/// Encode ordinary text pasted into a single table cell without changing its row or columns.
pub fn plan_table_paste(
    rope: &Rope,
    leaf: Option<&LiveLeaf>,
    selection: Selection,
    content: &str,
) -> Option<String> {
    plan_table_paste_at(rope, leaf, selection, content, content.len()).map(|(text, _)| text)
}

/// 光标跟随原始 UTF-8 边界。转义竖线、把换行写成 <br> 后仍停在同一个字旁边。
pub fn plan_table_paste_at(
    rope: &Rope,
    leaf: Option<&LiveLeaf>,
    selection: Selection,
    content: &str,
    cursor_byte: usize,
) -> Option<(String, usize)> {
    match check_table_paste(rope, leaf?, selection, content, cursor_byte) {
        TablePaste::Insert { text, cursor_byte } => Some((text, cursor_byte)),
        TablePaste::Outside | TablePaste::WouldReshape => None,
    }
}

struct TableEdit {
    line: String,
    from: usize,
    to: usize,
    cells: Vec<cells::Cell>,
    column: usize,
}

impl TableEdit {
    fn encode(&self, content: &str, cursor_byte: usize) -> (String, usize) {
        let escaped = self.line[..self.from]
            .bytes()
            .rev()
            .take_while(|&b| b == b'\\')
            .count()
            % 2
            != 0;
        let (mut encoded, trailing_escape, at) =
            encode_table_text_at(content, escaped, cursor_byte);
        if trailing_escape && self.line[self.to..].starts_with('|') {
            // Keep an unescaped trailing backslash from escaping the existing cell separator.
            encoded.push(' ');
        }
        // 末尾的保护空格不属于用户的文字。
        (encoded, at)
    }
}

pub(super) fn encode_table_text(content: &str, escaped: bool) -> (String, bool) {
    let (text, trailing, _) = encode_table_text_at(content, escaped, content.len());
    (text, trailing)
}

pub(super) fn encode_table_text_at(
    content: &str,
    mut escaped: bool,
    cursor_byte: usize,
) -> (String, bool, usize) {
    let mut encoded = String::with_capacity(content.len());
    let mut cursor = 0;
    let mut chars = content.char_indices().peekable();
    while let Some((offset, ch)) = chars.next() {
        match ch {
            '\r' => {
                chars.next_if(|&(_, next)| next == '\n');
                encoded.push_str("<br>");
            }
            '\n' => encoded.push_str("<br>"),
            '|' if !escaped => encoded.push_str("\\|"),
            _ => encoded.push(ch),
        }
        escaped = ch == '\\' && !escaped;
        if offset < cursor_byte {
            cursor = encoded.len();
        }
    }
    (encoded, escaped, cursor)
}

/// 单元格内的选区可原位替换。跨列、跨行及分隔行都不属于单个可编辑区域。
pub fn selection_in_table_cell(rope: &Rope, leaf: &LiveLeaf, selection: Selection) -> bool {
    table_edit_context(rope, Some(leaf), selection).is_some()
}

fn table_edit_context(
    rope: &Rope,
    leaf: Option<&LiveLeaf>,
    selection: Selection,
) -> Option<TableEdit> {
    let leaf = leaf.filter(|l| l.kind.is_table())?;
    let (from, to) = (selection.from(), selection.to());
    if to > rope.len_chars() {
        return None;
    }
    let line = rope.char_to_line(from);
    if rope.char_to_line(to) != line {
        return None;
    }
    let start = rope.line_to_byte(line);
    let end_byte = rope.char_to_byte(line_end(rope, line));
    if end_byte < leaf.leaf.start || start > leaf.leaf.end {
        return None;
    }
    let text = line_text(rope, line);
    let a = (rope.char_to_byte(from) - start).min(text.len());
    let b = (rope.char_to_byte(to) - start).min(text.len());
    let cells = table_row_cells(rope, &leaf.leaf, leaf.parse_options, line, &text);
    let column = cells
        .iter()
        .position(|c| c.segment.start <= a && b <= c.segment.end)?;
    Some(TableEdit {
        line: text,
        from: a,
        to: b,
        cells,
        column,
    })
}

/// 在一个已核实的单元格内粘贴。只有 Outside 才能继续按普通正文粘贴。
#[derive(Debug, PartialEq, Eq)]
pub enum TablePaste {
    /// 选区不属于单个单元格。
    Outside,
    /// 原位替换会改变表格结构，宿主应保留原文和选区。
    WouldReshape,
    /// 保持原有列边界的替换文字。
    Insert {
        /// 可直接写入的 Markdown 原文。
        text: String,
        /// 转义后的 UTF-8 光标位置。
        cursor_byte: usize,
    },
}

/// 区分不在单元格和不能安全写入，防止拒绝后退回普通文本粘贴。
pub fn check_table_paste(
    rope: &Rope,
    leaf: &LiveLeaf,
    selection: Selection,
    content: &str,
    cursor_byte: usize,
) -> TablePaste {
    let Some(edit) = table_edit_context(rope, Some(leaf), selection) else {
        return TablePaste::Outside;
    };
    if !content.is_char_boundary(cursor_byte) {
        return TablePaste::WouldReshape;
    }
    let (text, cursor_byte) = edit.encode(content, cursor_byte);
    let row = rope.char_to_line(selection.from());
    if !edit.preserves_row(rope, leaf, row, &text) {
        return TablePaste::WouldReshape;
    }
    TablePaste::Insert { text, cursor_byte }
}

// 只比较真实的列边界，未加外框的首尾空格不算分隔符。
fn separators<'a>(line: &'a str, cells: &'a [cells::Cell]) -> impl Iterator<Item = usize> + 'a {
    let first = cells.first().and_then(|c| c.segment.start.checked_sub(1));
    first
        .into_iter()
        .chain(cells.iter().map(|c| c.segment.end))
        .filter(|&i| line.as_bytes().get(i) == Some(&b'|'))
}

impl TableEdit {
    fn preserves_row(&self, rope: &Rope, leaf: &LiveLeaf, row: usize, insert: &str) -> bool {
        let mut line = self.line.clone();
        line.replace_range(self.from..self.to, insert);
        let current = table_row_cells(rope, &leaf.leaf, leaf.parse_options, row, &line);
        let shifted = separators(&self.line, &self.cells).map(|pos| {
            if pos >= self.to {
                pos - (self.to - self.from) + insert.len()
            } else {
                pos
            }
        });
        if self.cells.len() != current.len() || !shifted.eq(separators(&line, &current)) {
            return false;
        }
        // 在未加外框的首格写入标题或列表会让整行离开表格。
        let first = self.cells[0].segment.start;
        if self.column == 0 && !self.line[..first].ends_with('|') {
            let body = &line[first..];
            if body.len() > COMMAND_PARSE_BYTES
                || !matches!(
                    markdown::parse_with_options(body, leaf.parse_options)
                        .blocks
                        .as_slice(),
                    [Block::Paragraph(_)]
                )
            {
                return false;
            }
        }
        // 数据行的反引号可以闭合从表头开始的代码，使公式内的竖线变成分隔符。
        // 只在可能改变代码跨度时核对表头，不扫描整张长表。
        if insert.contains('`')
            || self.line[self.from..self.to].contains('`')
            || self.line[self.to..].starts_with('`')
            || self.line[..self.from].ends_with('`')
        {
            let Some(table) = rope.get_byte_slice(leaf.leaf.clone()) else {
                return false;
            };
            let header = table.line(0);
            if header.len_bytes() > COMMAND_PARSE_BYTES {
                return false;
            }
            let header = Cow::<str>::from(header);
            if header.contains('`') && header.contains('$') {
                return false;
            }
        }
        true
    }
}
