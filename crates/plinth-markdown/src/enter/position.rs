//! 从当前原文按需解析一条列表路径。结构只说明归属，回车、选择和撤销另行决策。
//! 行号以零为起点。查询借用最近的完整行，永不把局部解析偏移当作文档偏移。

use super::{LOOKBACK, depth, parse};
use crate::list_syntax::parse_list_line;
use pulldown_cmark::{Event, Tag};
use std::ops::Range;

/// 光标在最内层项中的位置。首段里手动换行仍在首段。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemPart {
    /// 当前行只有列表标记或任务标记。
    EmptyItem,
    /// 第一段正文。
    FirstParagraph,
    /// 分隔行后的第一行缩进代码，只能在其后另起正文。
    IndentedCode,
    /// 项内标题。
    Heading,
    /// 后续的独立段落。
    Body,
}

/// 原文中的列表标记。标记的字节位置与对齐用的列宽分开。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemAnchor {
    /// 标记所在的原文行。
    pub line: usize,
    /// 从原文行首到列表符号的字节数。
    pub marker_byte: usize,
    /// 外层引用的层数。
    pub quote_depth: usize,
    /// 相对引用前缀末尾的正文列，不计任务框。
    pub content_col: usize,
}

/// 当前项、直接父项、同层前项彼此独立，空项退格才会选择其中之一。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemPath {
    /// 当前行所属的最内层项。
    pub item: ItemAnchor,
    /// 外层最近的项。未出现在窗口内时不推测。
    pub parent: Option<ItemAnchor>,
    /// 同一个列表中紧邻的前项。
    pub previous_sibling: Option<ItemAnchor>,
    /// 最内层项中的块角色。
    pub part: ItemPart,
    /// 本行延续当前项时结构前缀的字节数。标记行、惰性续行没有该值。
    pub continuation_bytes: Option<usize>,
    /// 上一行是同层引用下的空白分隔行。
    pub separated: bool,
}

impl ItemPath {
    /// 可供正文增减缩进的边界。缩进代码虽有父项，内部空格仍由代码命令处理。
    pub fn prose_margin(&self) -> Option<usize> {
        match self.part {
            ItemPart::IndentedCode => None,
            _ => self.continuation_bytes,
        }
    }
}

/// 未获得路径时，调用方须区分普通正文、受保护块和证据不足。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemBoundary {
    /// 当前前缀不属于列表。
    Outside,
    /// 代码、表格、HTML 等区域需要自己的编辑规则。
    Protected,
    /// 上文被截断或无法把局部结构安全映射到原文。
    Unknown,
}

/// 仅查看行首到光标的原文和从近到远的完整上文。`line` 是真实行号，
/// 即使调用方已因字节预算丢弃更远的行，也能识别未确定的归属。
///
/// # Errors
/// 当前位置在列表外、受块级保护或缺少足够上文时，返回对应的 `ItemBoundary`。
pub fn resolve_item<'a>(
    line: usize,
    before: &str,
    above: impl Iterator<Item = &'a str>,
) -> Result<ItemPath, ItemBoundary> {
    let rows: Vec<_> = above.take(line.min(LOOKBACK)).collect();
    resolve_rows(line, before, &rows)
}

/// 在同一个原文窗口中核对两个落点。只接受同一项内的正文或标题末尾与下一段正文。
/// `left`、`right` 是两个可见字符在窗口中的字节位置。传入右侧的下一行，
/// 以区分普通正文、下划线标题和表格。此处不能给已有文字追加占位符。
pub fn item_prose_pair(source: &str, left: usize, right: usize) -> bool {
    if left >= right || right >= source.len() {
        return false;
    }
    let mut owners = [None; 2];
    let mut prose = [false; 2];
    for (event, range) in crate::source_events(source, crate::options()) {
        if range.start > right {
            break;
        }
        let Event::Start(tag) = event else { continue };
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
    prose == [true, true] && owners[0].is_some() && owners[0] == owners[1]
}

pub(super) fn resolve_rows(
    line: usize,
    before: &str,
    rows: &[&str],
) -> Result<ItemPath, ItemBoundary> {
    let current = parse(before);
    let separated = rows.first().is_some_and(|row| {
        let previous = parse(row);
        previous.marker.is_none()
            && previous.rest.trim().is_empty()
            && depth(previous.quote) == depth(current.quote)
    });
    let (source, start) = probe_source(rows, before);
    let partial = line > rows.len();
    let loc = locate(&source, start, separated).map_err(|e| {
        if partial && e == ItemBoundary::Outside {
            ItemBoundary::Unknown
        } else {
            e
        }
    })?;
    let anchor = |at| {
        let prev = source.get(..at)?;
        let begin = prev.rfind('\n').map_or(0, |i| i + 1);
        let up = source.get(at..)?.bytes().filter(|&b| b == b'\n').count();
        let row = if up == 0 { before } else { *rows.get(up - 1)? };
        let parsed = parse_list_line(row)?;
        if begin + parsed.marker_start != at {
            return None;
        }
        Some((
            ItemAnchor {
                line: line.checked_sub(up)?,
                marker_byte: parsed.marker_start,
                quote_depth: parsed.quote_depth,
                content_col: parsed.content_col(),
            },
            parsed,
        ))
    };
    let (item, marker) = anchor(loc.item).ok_or(ItemBoundary::Unknown)?;
    let adjacent = |offset| {
        anchor(offset)
            .map(|(row, _)| row)
            .ok_or(ItemBoundary::Unknown)
    };
    let parent = loc.parent.map(adjacent).transpose()?;
    let previous_sibling = loc.previous_sibling.map(adjacent).transpose()?;
    let part = if item.line == line && marker.rest.trim().is_empty() {
        ItemPart::EmptyItem
    } else {
        loc.position
    };
    let continuation_bytes = if item.line == line {
        None
    } else {
        marker.continuation_bytes(before)
    };
    Ok(ItemPath {
        item,
        parent,
        previous_sibling,
        part,
        continuation_bytes,
        separated,
    })
}

struct Location {
    item: usize,
    parent: Option<usize>,
    previous_sibling: Option<usize>,
    position: ItemPart,
}

fn probe_source(rows: &[&str], before: &str) -> (String, usize) {
    // 追加正文占位符，让解析器识别尚未填写的段落。所有锚点回查真实行。
    let mut source = String::with_capacity(
        before.len() + 1 + rows.iter().map(|line| line.len() + 1).sum::<usize>(),
    );
    for line in rows.iter().rev() {
        source.push_str(line);
        source.push('\n');
    }
    let start = source.len();
    source.push_str(before);
    source.push('x');
    (source, start)
}

fn locate(source: &str, start: usize, separated: bool) -> Result<Location, ItemBoundary> {
    let probe = source.len() - 1;
    let mut sibling: Option<Range<usize>> = None;
    let mut owner = None;
    let mut enclosing_item = None;
    let mut position = ItemPart::FirstParagraph;
    for (event, range) in crate::source_events(source, crate::options()) {
        if !range.contains(&probe) {
            match event {
                Event::Start(Tag::Item)
                    if owner.is_none()
                        && sibling.as_ref().is_none_or(|prev| range.start >= prev.end) =>
                {
                    sibling = Some(range);
                }
                // 紧列表省略段落事件。独立块后的正文已经不是首段内的换行。
                Event::Rule
                | Event::Start(
                    Tag::Heading { .. }
                    | Tag::CodeBlock(_)
                    | Tag::HtmlBlock
                    | Tag::Table(_)
                    | Tag::List(_)
                    | Tag::BlockQuote(_),
                ) if owner.is_some() && range.end <= start => {
                    position = ItemPart::Body;
                }
                _ => {}
            }
            continue;
        }
        let Event::Start(tag) = event else { continue };
        match tag {
            // 同级项只在当前列表有效。首个子项还没有同级项，退格时回到直接父项的正文列。
            Tag::List(_) => {
                sibling = None;
                enclosing_item = owner.take();
            }
            Tag::Item => {
                owner = Some(range.start);
                position = ItemPart::FirstParagraph;
            }
            Tag::Paragraph
                if owner.is_some_and(|item| source[item..range.start].contains('\n')) =>
            {
                position = ItemPart::Body;
            }
            Tag::CodeBlock(pulldown_cmark::CodeBlockKind::Indented)
                if range.start >= start && separated =>
            {
                position = ItemPart::IndentedCode;
            }
            // 项内标题与续段共用回车规则，但标题自身不是可粘入列表的空段。
            Tag::Heading { .. } => position = ItemPart::Heading,
            Tag::CodeBlock(_) | Tag::HtmlBlock | Tag::Table(_) => {
                return Err(ItemBoundary::Protected);
            }
            _ => {}
        }
    }
    Ok(Location {
        item: owner.ok_or(ItemBoundary::Outside)?,
        parent: enclosing_item,
        previous_sibling: sibling.map(|range| range.start),
        position,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn position_keeps_the_parent_and_sibling_independent_in_source_rows() {
        let rows = ["> 9. 准备", ">    - 工具", ">    - 资料", ">"];
        let path = resolve_item(103, ">      ## 标题", rows.iter().rev().copied()).unwrap();
        assert_eq!(
            path.parent,
            Some(ItemAnchor {
                line: 99,
                marker_byte: 2,
                quote_depth: 1,
                content_col: 3
            })
        );
        assert_eq!(
            path.previous_sibling,
            Some(ItemAnchor {
                line: 100,
                marker_byte: 5,
                quote_depth: 1,
                content_col: 5
            })
        );
        assert_eq!(
            path.item,
            ItemAnchor {
                line: 101,
                marker_byte: 5,
                quote_depth: 1,
                content_col: 5
            }
        );
        assert_eq!(path.part, ItemPart::Heading);
        assert_eq!(path.prose_margin(), Some(7));
        assert!(path.separated);
        let empty = resolve_item(103, ">    - ", rows.iter().rev().copied()).unwrap();
        assert_eq!(empty.part, ItemPart::EmptyItem);
        assert_eq!(empty.previous_sibling, Some(path.item));
        assert_eq!(empty.parent, path.parent);
        assert_eq!(empty.item.line, 103);
    }

    #[test]
    fn a_child_above_the_caret_cannot_be_the_previous_peer_of_its_parent() {
        let path =
            resolve_item(4, "  说明", ["", "  - 子", "- 本项", "- 上项"].into_iter()).unwrap();
        assert_eq!(path.part, ItemPart::Body);
        assert_eq!(path.item.line, 1);
        assert!(path.parent.is_none());
        assert_eq!(path.previous_sibling.unwrap().line, 0);
    }

    #[test]
    fn position_distinguishes_protected_unknown_and_unowned_prefixes() {
        assert_eq!(
            resolve_item(0, "普通段落", std::iter::empty()),
            Err(ItemBoundary::Outside)
        );
        assert_eq!(
            resolve_item(240, "  说明", ["  上一行"].into_iter()),
            Err(ItemBoundary::Unknown)
        );
        assert_eq!(
            resolve_item(2, "  - 假项", ["  ```js", "- 工具"].into_iter()),
            Err(ItemBoundary::Protected)
        );
        let code = resolve_item(2, "      写代码", ["", "- 工具"].into_iter()).unwrap();
        assert_eq!(code.part, ItemPart::IndentedCode);
        assert_eq!(code.continuation_bytes, Some(2));
        assert_eq!(code.prose_margin(), None);
        let child = resolve_item(1, "   - [x] 已完成", ["9. 父项"].into_iter()).unwrap();
        assert_eq!(child.item.content_col, 5);
        assert!(child.previous_sibling.is_none());
        assert_eq!(child.parent.unwrap().line, 0);
        assert_eq!(child.part, ItemPart::FirstParagraph);
    }
}
