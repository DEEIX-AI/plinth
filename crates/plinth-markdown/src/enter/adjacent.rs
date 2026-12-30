//! 用同一次局部解析核对列表内两块的归属。它只说明关系，不决定按键行为。
use crate::list_syntax::parse_list_item_at;
use pulldown_cmark::{Event, Tag};

/// 列表内，两个段落边界都找到了归属。上、下行都有缩进仍可能分属父子项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdjacentItemBlocks {
    /// 下行的结构前缀长度（字节）。不包含作者额外敲的空格。
    pub prefix_bytes: usize,
    /// 上一块的末尾和下一块的开头是什么关系。
    pub relation: ItemBlockRelation,
}

/// 描述原文归属，是否合并、移入或停住由按键策略决定。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemBlockRelation {
    /// 同一项内的正文或标题末尾与下一段正文。
    Prose,
    /// 两端属于不同项，但有共同的列表项祖先。
    DifferentItems,
    /// 至少一端有自己的块级语义，如表格、围栏、横线或下一段标题。
    Block,
}

/// 在同一原文窗口中核对两个落点。`left`、`right` 指向两行相邻的非空白字符。
/// 需要带上右侧的下一行，以区分普通正文、下划线标题和表格。已有文字不能追加占位符。
/// 两端没有共同的列表项，或在同一个字面块内部时，不构成项内段落边界。
pub fn adjacent_item_blocks(source: &str, left: usize, right: usize) -> Option<AdjacentItemBlocks> {
    if left >= right
        || right >= source.len()
        || !source.is_char_boundary(left)
        || !source.is_char_boundary(right)
    {
        return None;
    }
    let mut shared = false;
    let mut owners = [None; 2];
    let mut prose = [false; 2];
    for (event, range) in crate::source_events(source, crate::options()) {
        if range.start > right {
            break;
        }
        let Event::Start(tag) = event else { continue };
        if range.contains(&left) && range.contains(&right) {
            match tag {
                Tag::Item => shared = true,
                Tag::Table(_) | Tag::CodeBlock(_) | Tag::HtmlBlock => return None,
                _ => {}
            }
        }
        for (i, at) in [left, right].into_iter().enumerate() {
            if !range.contains(&at) {
                continue;
            }
            match tag {
                Tag::Item => owners[i] = Some(range.start),
                Tag::Paragraph => prose[i] = true,
                // Setext 下划线本身不能当作可插入正文的标题末尾。
                Tag::Heading { .. }
                    if i == 0 && !source.as_bytes()[range.start..left].contains(&b'\n') =>
                {
                    prose[i] = true;
                }
                _ => {}
            }
        }
    }
    if !shared {
        return None;
    }
    let line_start = |at: usize| {
        source
            .get(..at)
            .map(|s| s.rfind('\n').map_or(0, |pos| pos + 1))
    };
    let owner = owners[1]?;
    let start = line_start(owner)?;
    let marker = parse_list_item_at(source.get(start..)?.lines().next()?, owner - start)?;
    let row = line_start(right)?;
    let prefix_bytes = if start == row {
        marker.marker_start
    } else {
        marker.continuation_bytes(source.get(row..)?.lines().next()?)?
    };
    let relation = if owners[0] != owners[1] {
        ItemBlockRelation::DifferentItems
    } else if prose == [true, true] {
        ItemBlockRelation::Prose
    } else {
        ItemBlockRelation::Block
    };
    Some(AdjacentItemBlocks {
        prefix_bytes,
        relation,
    })
}

#[cfg(test)]
mod tests {
    use super::{ItemBlockRelation::*, *};

    #[test]
    fn adjacent_blocks_agree_on_ownership_and_exact_margin() {
        for (prefix, between, suffix, prefix_bytes, relation) in [
            ("- 甲", "\n\n  ", "乙", 2, Prose),
            (
                "- 父\n    - 子\n\n      ## 甲",
                "\n\n      ",
                "乙",
                6,
                Prose,
            ),
            ("> > 10) 甲", "\n> >\n> >      ", "乙", 8, Prose),
            ("- 甲\n\n  # 题", "\n\n   ", "乙", 2, Prose),
            ("- 甲\n  - 子", "\n\n  ", "回到父项", 2, DifferentItems),
            ("- 甲", "\n\n  ", "- 子", 2, DifferentItems),
            ("- 甲", "\n\n  ", "表头\n  ---", 2, Block),
            ("- 甲", "\n\n  ", "| 表 |\n  |---|", 2, Block),
            ("- 甲\n\n  ---", "\n\n  ", "乙", 2, Block),
            ("- 甲", "\n\n  ", "```txt\n  x\n  ```", 2, Block),
        ] {
            for eol in ["\n", "\r\n"] {
                let first = prefix.replace('\n', eol);
                let second = format!("{prefix}{between}").replace('\n', eol);
                let note = format!("{prefix}{between}{suffix}").replace('\n', eol);
                let left = first.char_indices().next_back().unwrap().0;
                assert_eq!(
                    adjacent_item_blocks(&note, left, second.len()),
                    Some(AdjacentItemBlocks {
                        prefix_bytes,
                        relation
                    }),
                    "{note:?}"
                );
            }
        }
    }

    #[test]
    fn a_literal_block_or_two_unrelated_items_make_no_internal_boundary() {
        for note in [
            "- 甲\n\n- 乙",
            "甲\n\n  乙",
            "- 甲\n\n乙",
            "- 列表\n\n  ```txt\n  甲\n\n  乙\n  ```",
        ] {
            assert_eq!(
                adjacent_item_blocks(note, note.find('甲').unwrap(), note.find('乙').unwrap()),
                None,
                "{note:?}"
            );
        }
        let note = "- 甲\n\n  乙";
        let a = note.find('甲').unwrap();
        let b = note.find('乙').unwrap();
        for (left, right) in [(a + 1, b), (a, b + 1), (a, usize::MAX), (a, a)] {
            assert_eq!(adjacent_item_blocks(note, left, right), None);
        }
    }
}
