//! 表格导航和省略格输入。移动时只读相邻行与分隔行，首次写入才补齐省略格。

use std::{borrow::Cow, ops::Range};

use plinth_core::{Change, EditKind, LineEnding, Selection, Transaction};
use plinth_markdown::cells::{self, Step as TableStep};
use ropey::Rope;

use super::{EditPlan, LiveLeaf, encode_table_text_at};

/// 表格单元格导航（Tab / ⇧Tab / Enter）的计算结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableStepPlan {
    /// 仅在视觉上存在的格子，按表格行列号定位，首次写入前保持原文不变。
    pub missing_cell: Option<(usize, usize)>,
    /// 需要追加新行时的插入位置（文档字符偏移）与行文本。
    pub insert: Option<(usize, String)>,
    /// 目标单元格在表格叶子块内的字节范围（相对 `leaf_start_byte`）。
    pub select_bytes: Range<usize>,
    /// 表格叶子块起点在原文中的字节偏移。
    pub leaf_start_byte: usize,
}

impl TableStepPlan {
    /// 按给定文档行尾风格将表格步进结果物化为可选原子 [`Transaction`] 与目标选区。
    pub fn into_transaction(
        &self,
        rope: &Rope,
        before: Selection,
        line_ending: LineEnding,
    ) -> (Option<Transaction>, Selection) {
        let ending = line_ending.as_str();
        let Some((pos_char, row)) = &self.insert else {
            let char_at =
                |b: usize| rope.byte_to_char((self.leaf_start_byte + b).min(rope.len_bytes()));
            let after = Selection::new(
                char_at(self.select_bytes.start),
                char_at(self.select_bytes.end),
            );
            return (None, after);
        };
        let insert_char = (*pos_char).min(rope.len_chars());
        let insert_byte = rope.char_to_byte(insert_char);
        let row_start_in_leaf = insert_byte.saturating_sub(self.leaf_start_byte);
        let char_after = |b: usize| {
            if b <= row_start_in_leaf {
                rope.byte_to_char((self.leaf_start_byte + b).min(rope.len_bytes()))
            } else {
                let rel = (b - row_start_in_leaf).min(row.len());
                insert_char + row[..rel].replace('\n', ending).chars().count()
            }
        };
        let after = Selection::new(
            char_after(self.select_bytes.start),
            char_after(self.select_bytes.end),
        );
        let change = Change {
            start: insert_char,
            removed: String::new(),
            inserted: row.replace('\n', ending),
        };
        (
            Some(Transaction::new(
                vec![change],
                before,
                after,
                EditKind::Other,
            )),
            after,
        )
    }
}

/// 规划表格单元格切换（Tab / ⇧Tab / Enter）。
pub fn plan_table_step(
    rope: &Rope,
    leaf: &LiveLeaf,
    caret_byte: usize,
    step: TableStep,
) -> Option<TableStepPlan> {
    plan_table_step_from(rope, leaf, caret_byte, step, None)
}

/// 与 `plan_table_step` 相同，但可指定行尾省略格的视觉列。
pub fn plan_table_step_from(
    rope: &Rope,
    leaf: &LiveLeaf,
    caret_byte: usize,
    step: TableStep,
    missing_col: Option<usize>,
) -> Option<TableStepPlan> {
    if !leaf.table || !(leaf.leaf.start..=leaf.leaf.end).contains(&caret_byte) {
        return None;
    }
    let table = rope.get_byte_slice(leaf.leaf.clone())?;
    let caret = caret_byte - leaf.leaf.start;
    let line = table.byte_to_line(caret);
    let row = |i| {
        let row = table.line(i);
        let text = row
            .as_str()
            .map_or_else(|| Cow::Owned(row.to_string()), Cow::Borrowed);
        (table.line_to_byte(i), text)
    };
    if table.len_lines() < 2 {
        return None;
    }
    let before = (0..line).rev().map(row);
    let after = (line + 1..table.len_lines()).map(row);
    let (separator_start, separator) = row(1);
    let layout = cells::TableLayout::new(leaf.parse_options, &separator);
    let target = cells::step_in_rows(
        leaf.parse_options,
        caret,
        step,
        row(line),
        before,
        after,
        (layout, separator_start, missing_col),
    )?;
    let missing_cell = target.missing_col.map(|col| {
        (
            table.byte_to_line(target.select.start).saturating_sub(1),
            col,
        )
    });
    let insert = target.insert.map(|(at, row)| {
        (
            rope.byte_to_char((leaf.leaf.start + at).min(rope.len_bytes())),
            row,
        )
    });
    Some(TableStepPlan {
        missing_cell,
        insert,
        select_bytes: target.select,
        leaf_start_byte: leaf.leaf.start,
    })
}

/// A visible cell omitted from a short source row. Several cells may share an
/// anchor. Padding belongs to the first edit, never to a click or a Tab.
pub struct MissingCell {
    /// Visual row and column. A byte position alone cannot disambiguate these.
    pub position: (usize, usize),
    /// Absolute byte position of the end of the row (before CR/LF).
    pub anchor: usize,
    padding: String,
}

impl MissingCell {
    /// Insert the separators and input in a single undoable edit.
    pub fn insert(self, rope: &Rope, text: &str) -> EditPlan {
        self.insert_at(rope, text, text.len())
    }

    /// Materialize the cell with a caret inside the supplied text (UTF-8 byte offset).
    pub fn insert_at(self, rope: &Rope, text: &str, cursor_byte: usize) -> EditPlan {
        let at = rope.byte_to_char(self.anchor);
        let mut insert = self.padding;
        insert.push(' ');
        let (encoded, _, cursor) = encode_table_text_at(text, false, cursor_byte);
        let selection =
            Selection::point(at + insert.chars().count() + encoded[..cursor].chars().count());
        insert.push_str(&encoded);
        insert.push_str(" |");
        EditPlan {
            replace: at..at,
            insert,
            selection,
            paste: true,
            slide: false,
        }
    }
}

/// Look at only the separator and the target row, even for a very large table.
pub fn missing_table_cell(
    opts: plinth_markdown::ParseOptions,
    rope: &Rope,
    range: &Range<usize>,
    (row, col): (usize, usize),
) -> Option<MissingCell> {
    if row == 0 {
        return None;
    }
    let table = rope.get_byte_slice(range.clone())?;
    let index = row.checked_add(1)?;
    let line = table.get_line(index)?.to_string();
    let separator = table.get_line(1)?.to_string();
    let layout = cells::TableLayout::new(opts, &separator);
    let (start, line) = layout.row(table.line_to_byte(index), &line);
    let actual = cells::cells(opts, line);
    if col < actual.len() || line.trim().is_empty() || col >= layout.width {
        return None;
    }
    let mut padding = String::new();
    if let Some(last) = actual.last()
        && !line[last.segment.end..].starts_with('|')
    {
        if line.ends_with('\\') {
            padding.push(' ');
        }
        padding.push('|');
    }
    padding.push_str(&"  |".repeat(col - actual.len()));
    Some(MissingCell {
        position: (row, col),
        anchor: range.start + start + line.len(),
        padding,
    })
}

/// Editing commands use physical line offsets, including the header prefix
/// that lies outside the parsed leaf. Never treat a quote as column zero.
pub(crate) fn table_row_cells(
    rope: &Rope,
    range: &Range<usize>,
    opts: plinth_markdown::ParseOptions,
    line: usize,
    text: &str,
) -> Vec<cells::Cell> {
    let Some(table) = rope.get_byte_slice(range.clone()) else {
        return Vec::new();
    };
    let start = rope.line_to_byte(line);
    if start >= range.end || table.len_lines() < 2 {
        return Vec::new();
    }
    let at = start.saturating_sub(range.start);
    if table.byte_to_line(at) == 1 {
        return Vec::new();
    }
    let header_prefix = range.start.saturating_sub(start);
    let Some(body) = text.get(header_prefix..) else {
        return Vec::new();
    };
    let separator = Cow::<str>::from(table.line(1));
    let layout = cells::TableLayout::new(opts, &separator);
    let (origin, body) = layout.row(at, body);
    let prefix = header_prefix + (origin - at);
    let mut row = cells::cells(opts, body);
    if prefix > 0 {
        for cell in &mut row {
            for offset in [&mut cell.segment, &mut cell.content] {
                offset.start += prefix;
                offset.end += prefix;
            }
        }
    }
    row
}
