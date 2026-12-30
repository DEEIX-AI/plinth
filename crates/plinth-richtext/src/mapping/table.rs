//! 大表格超出局部解析上限时，只核验完整编辑记录指向的单元格。

use super::{COMMAND_PARSE_BYTES, LiveLeaf, SourceBridge, markdown};
use std::borrow::Cow;

/// 上一次解析在此处有表格，但尚不能确认当前的单元格边界。
#[derive(Debug)]
pub struct PendingTable;

impl SourceBridge<'_> {
    /// 按当前原文的字节位置查找表格。只有 `Ok(None)` 可以转入普通正文处理。
    ///
    /// # Errors
    ///
    /// 旧表格超出局部解析范围且无法确认当前单元格时，返回 [`PendingTable`]。
    /// 调用者应保留原文和选区，等解析更新后再试。
    pub fn table_for_insertion(&self, caret: usize) -> Result<Option<LiveLeaf>, PendingTable> {
        let checked = self.command_leaf_at(caret);
        if checked.is_none()
            && self.rope.len_bytes() > COMMAND_PARSE_BYTES
            && self.leaf_at(caret).is_some_and(|l| l.kind.is_table())
        {
            return Err(PendingTable);
        }
        Ok(checked.filter(|l| l.kind.is_table()))
    }

    /// 只接受有明确行首竖线的顶层数据行。所有修改须落在旧内容里，
    /// 修改后的区间也须完整留在同一格内。换行、改表头、跨格或缺日志都不能借用旧表格。
    pub(super) fn confirmed_table_edit(&self, leaf: LiveLeaf) -> Option<LiveLeaf> {
        self.checked?;
        let changes = self.changes.as_ref()?;
        let markdown::Block::Table(_, rows, true) = self.parsed.blocks.get(leaf.block)? else {
            return None;
        };
        let block = self.parsed.ranges.get(leaf.block)?;
        if self.parsed.has_transient_blocks || leaf.leaf.start != block.start {
            return None;
        }
        let line = self.rope.try_byte_to_line(leaf.at).ok()?;
        let header = self.rope.try_byte_to_line(leaf.leaf.start).ok()?;
        let row = line.checked_sub(header + 2)?;
        let old = rows.get(row + 1)?;
        let raw = self.rope.get_line(line)?;
        if raw.len_bytes() > COMMAND_PARSE_BYTES {
            return None;
        }
        let text = Cow::<str>::from(raw);
        let text = text.trim_end_matches(['\r', '\n']);
        if !text.trim_ascii_start().starts_with('|') {
            return None;
        }
        let start = self.rope.line_to_byte(line);
        let at = leaf.at.checked_sub(start)?;
        let cells = markdown::cells::cells(leaf.parse_options, text);
        let (column, cell) = cells
            .iter()
            .enumerate()
            .find(|(_, c)| c.segment.start <= at && at <= c.segment.end)?;
        let old = old.get(column)?;
        let origin = block.start + old.source;
        let from = origin + old.map.source(0)?;
        let to = origin + old.map.source_end(old.text.len())?;
        // 两侧必须精确对齐。反斜杠能吞掉列边界，反引号甚至能与表头组成跨行代码。
        // 只凭字节位置接近无法排除这些变化。
        let current = text.get(cell.content.clone())?;
        let plain = |s: &str| {
            s.chars().all(|c| {
                !c.is_ascii()
                    || c.is_ascii_alphanumeric()
                    || matches!(c, ' ' | '.' | ',' | ':' | '-')
            })
        };
        (from == start + cell.content.start
            && old.text.len() <= COMMAND_PARSE_BYTES
            && to.checked_sub(from)? == old.text.len()
            && changes.confined_to(from..to, start + cell.content.end)
            && plain(&old.text)
            && plain(current))
        .then_some(leaf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ropey::Rope;

    #[test]
    fn long_table_confirmation_needs_one_unchanged_cell_boundary_on_each_side() {
        for (before, eol) in [("开头\n\n", "\n"), ("# 标题\r\n", "\r\n")] {
            let row = format!("| 示例 | 2 |{eol}");
            let source = format!(
                "{before}| A | B |{eol}|---|---|{eol}{}|甲|乙|{eol}",
                row.repeat(COMMAND_PARSE_BYTES / row.len() + 1)
            );
            let old = markdown::parse(&source);
            let index = source.find('乙').unwrap();
            let head = source.find("---").unwrap();
            for (at, insert, keep) in [
                (index, "新", true),
                (index, "温度：3.14，🙂", true),
                (index, "甲|乙", false),
                (index - 1, "\\", false),
                (index, "甲\n\n乙", false),
                (head, "x", false),
                (0, "```\n", false),
            ] {
                let mut text = source.clone();
                text.insert_str(at, insert);
                let pos = text.rfind('乙').unwrap();
                let rope = Rope::from_str(&text);
                let stale = SourceBridge::new(&rope, &old, 9, Some(8)).with_byte_changes(vec![(
                    at,
                    0,
                    insert.len(),
                )]);
                let table = stale.command_leaf_at(pos).filter(|l| l.kind.is_table());
                assert_eq!(table.is_some(), keep, "{at} {insert:?}");
                if let Some(table) = table {
                    let current = markdown::parse(&text);
                    let expected = SourceBridge::current(&rope, &current).leaf_at(pos).unwrap();
                    assert!(expected.kind.is_table());
                    assert_eq!(table.leaf, expected.leaf);
                }
            }
        }
    }

    #[test]
    fn long_table_confirmation_does_not_borrow_a_header_changed_by_inline_code() {
        let row = "| 示例 | 2 |\n";
        let source = format!(
            "| A` $x|y$ | B |\n|---|---|\n{}| 甲 | 乙 |\n",
            row.repeat(COMMAND_PARSE_BYTES / row.len() + 1)
        );
        let old = markdown::parse(&source);
        let index = source.find('乙').unwrap();
        let initial = Rope::from_str(&source);
        assert!(
            SourceBridge::current(&initial, &old)
                .leaf_at(index)
                .unwrap()
                .kind
                .is_table()
        );
        let mut text = source;
        text.insert(index, '`');
        let rope = Rope::from_str(&text);
        let current = markdown::parse(&text);
        let table = |leaf: Option<LiveLeaf>| leaf.is_some_and(|l| l.kind.is_table());
        assert!(!table(
            SourceBridge::current(&rope, &current).leaf_at(index + 1)
        ));
        let stale =
            SourceBridge::new(&rope, &old, 2, Some(1)).with_byte_changes(vec![(index, 0, 1)]);
        assert!(!table(stale.command_leaf_at(index + 1)));
    }
}
