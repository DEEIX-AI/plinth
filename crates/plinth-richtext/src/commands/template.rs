//! 模板的正文与属性一起提交。先核实选区，再决定是否转义正文。

use std::borrow::Cow;

use plinth_core::Selection;
use ropey::Rope;

use crate::mapping::{COMMAND_PARSE_BYTES, SourceBridge};

/// 模板正文的插入方式。
#[derive(Debug, PartialEq, Eq)]
pub enum TemplatePlacement {
    /// 不在表格中，沿用展开后的正文和光标。
    Text,
    /// 在一个单元格内替换，保留模板指定的光标。
    Cell {
        /// 转义竖线与换行后的内容。
        text: String,
        /// 新内容中的 UTF-8 字节偏移。
        cursor_byte: usize,
    },
}

/// 核对当前选区的两端。跨格、跨行或无法安全安放时返回 `None`。
pub fn plan_template_placement(
    rope: &Rope,
    source: Option<&SourceBridge<'_>>,
    selection: Selection,
    text: &str,
    cursor: usize,
) -> Option<TemplatePlacement> {
    text.get(..cursor)?;
    if selection.to() > rope.len_chars() {
        return None;
    }
    // 即使旧段落还不是表格，刚改的分隔行也可能已让表格生效。
    let Some(source) = source else {
        return (!may_touch_table(rope, selection)).then_some(TemplatePlacement::Text);
    };
    // 数据行允许省略其余列，甚至不写一根竖线。不能仅凭光标所在行排除表格。
    if !source.is_fresh()
        && let Some(window) = source.selection_window(selection)
    {
        let start = rope.byte_to_char(window.start);
        let local = rope.byte_slice(window);
        let parsed =
            plinth_markdown::parse_with_options(&Cow::from(local), source.parsed.parse_options);
        let local = Rope::from(local);
        let selected = Selection::new(
            selection.anchor.checked_sub(start)?,
            selection.head.checked_sub(start)?,
        );
        return place(
            &SourceBridge::current(&local, &parsed),
            selected,
            text,
            cursor,
        );
    }
    // 超过局部窗口后，仍可由完整改动记录核对大表里的普通改字。
    let result = place(source, selection, text, cursor)?;
    if result == TemplatePlacement::Text && !source.is_fresh() && may_touch_table(rope, selection) {
        return None;
    }
    Some(result)
}

// 局部解析也无法确认时，只在当前段内排查可能的表头。越过预算就保留原文。
fn may_touch_table(rope: &Rope, selection: Selection) -> bool {
    let touches = |last| {
        let end = rope.line_to_byte(last + 1);
        for line in (0..=last).rev() {
            if end - rope.line_to_byte(line) > COMMAND_PARSE_BYTES {
                return true;
            }
            let row = rope.line(line);
            if row.bytes().any(|b| b == b'|') {
                return true;
            }
            if row.bytes().all(|b| b.is_ascii_whitespace()) {
                break;
            }
        }
        false
    };
    let first = rope.char_to_line(selection.from());
    let last = rope.char_to_line(selection.to());
    touches(first) || (first != last && touches(last))
}

fn place(
    source: &SourceBridge<'_>,
    selection: Selection,
    text: &str,
    cursor: usize,
) -> Option<TemplatePlacement> {
    let rope = source.rope;
    for at in [selection.head, selection.anchor] {
        let caret = rope.char_to_byte(at);
        if let Some(leaf) = source.table_for_insertion(caret).ok()? {
            let (text, cursor_byte) =
                super::plan_table_paste_at(rope, Some(&leaf), selection, text, cursor)?;
            return Some(TemplatePlacement::Cell { text, cursor_byte });
        }
        if selection.is_empty() {
            break;
        }
    }
    Some(TemplatePlacement::Text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unchecked_template_does_not_split_a_possible_cell() {
        let pipe = Rope::from_str("| 甲 | 乙 |");
        let short = Rope::from_str("| A | B |\n|---|---|\n甲");
        let end = Selection::point(short.len_chars());
        assert_eq!(plan_template_placement(&short, None, end, "x|y", 1), None);
        let text = Rope::from_str("正文");
        let pos = Selection::point(2);
        assert_eq!(plan_template_placement(&pipe, None, pos, "a|b", 1), None);
        assert_eq!(plan_template_placement(&pipe, None, pos, "a\nb", 1), None);
        assert_eq!(
            plan_template_placement(&text, None, pos, "a|b", 1),
            Some(TemplatePlacement::Text)
        );
        assert_eq!(plan_template_placement(&text, None, pos, "甲", 1), None);
    }
}
