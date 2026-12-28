//! 只读结构查询。来源是本次操作的原文和与之对应的叶子。
//! 局部解析的临时坐标只用于判断归属，所有写入仍由调用者生成事务。
use super::*;

pub(super) const CONTEXT_BYTES: usize = 64 * 1024;

// 局部结构查询共同使用的回看范围。end 是必须保留的原文末尾，
// 若边界落在长行里就跳过整行，不能从半截原文推断列表标记。
pub(super) fn context_start_line(rope: &Rope, first: usize, end: usize) -> usize {
    let min = end.saturating_sub(CONTEXT_BYTES);
    let line = rope.byte_to_line(min);
    let complete = line + usize::from(rope.line_to_byte(line) < min);
    first.saturating_sub(enter::LOOKBACK).max(complete)
}

pub(crate) fn lines_above(rope: &Rope, line: usize) -> Vec<String> {
    let start = context_start_line(rope, line, rope.line_to_byte(line));
    (start..line)
        .rev()
        .map(|row| line_text(rope, row))
        .collect()
}

// 只有看到文首、引用外侧或同一引用内的顶层边界，才允许自动移到第零列。
// 窗口截止和找到顶层是不同的结果。原文和本次缩进已生成的行使用相同约束。
pub(super) fn outer_level_known<'a>(
    line: usize,
    depth: usize,
    above: impl Iterator<Item = &'a str>,
) -> bool {
    let mut seen = 0;
    for row in above {
        seen += 1;
        match plinth_markdown::list_syntax::after_quotes(row, depth) {
            None => return true,
            Some((0, text)) if !text.is_empty() => return true,
            _ => {}
        }
    }
    seen == line
}

/// 当前行是否写成完整的分隔线标记。只检查这一行的形状，保留所有原始空白。
/// 这只能用来延续手写行高。标题下划线等相同形状的原文仍由解析器确定块类型。
pub fn has_rule_marker(rope: &Rope, head: CharOffset) -> bool {
    use plinth_markdown::list_syntax::{is_thematic_break, parse_quote_prefix};
    let Ok(line) = rope.try_char_to_line(head.0) else {
        return false;
    };
    let row = rope.line(line);
    if row.len_bytes() > CONTEXT_BYTES {
        return false;
    }
    let raw = Cow::<str>::from(row);
    let (prefix, _) = parse_quote_prefix(&raw);
    let body = &raw[prefix.len()..];
    let marker = body.trim_start_matches(' ');
    body.len() - marker.len() <= 3 && is_thematic_break(marker)
}

/// 只供观察手写状态。没有可用结构证据时，不为调试标签扫描整份长文。
/// 对象选择仍需 `SourceBridge` 核对实际块与版本。
pub fn rule_input_candidate(rope: &Rope, head: CharOffset, leaf: Option<&LiveLeaf>) -> bool {
    if !has_rule_marker(rope, head) {
        return false;
    }
    let line = rope.char_to_line(head.0);
    if rope.len_bytes() > CONTEXT_BYTES {
        return leaf
            .is_some_and(|l| l.fresh && l.kind.is_prose() && l.at == rope.char_to_byte(head.0));
    }
    crate::context::block_at(rope, line, leaf).is_none()
}

// 在分隔线前落笔可以改变本行的结构，例如 `>---` → `>#---` → `># ---`。
// 叶子只提供已核对的语法信息。原文中的围栏、属性和公式仍优先保护，
// 即使上一版在同一位置画的是横线，也不能据此决定是否允许起草。
fn protected_prefix(rope: &Rope, line: usize, at: usize, leaf: Option<&LiveLeaf>) -> bool {
    let here = leaf.filter(|l| l.at == at);
    here.is_some_and(|l| {
        l.fresh && !matches!(l.kind, crate::LeafKind::Prose | crate::LeafKind::Rule)
    }) || crate::context::block_at(rope, line, here).is_some()
}

/// 返回手写标题第一个井号的原文字节位置。只在可能的列表前缀上回看上文，
/// 不依赖输入时可能尚未更新的排版或解析快照。
pub fn heading_input_start(rope: &Rope, at: usize) -> Option<usize> {
    heading_input_start_with_leaf(rope, at, None)
}

/// 确认手写标题的原文位置。传入叶子仅用于快速排除已知正文中的保护块。
pub fn heading_input_start_with_leaf(
    rope: &Rope,
    at: usize,
    leaf: Option<&LiveLeaf>,
) -> Option<usize> {
    let line = rope.try_byte_to_line(at).ok()?;
    if protected_prefix(rope, line, at, leaf) {
        return None;
    }
    let row = rope.line_to_byte(line);
    if at == row {
        return Some(row);
    }
    let before = Cow::<str>::from(rope.get_byte_slice(row..at)?);
    let prefix = before.trim_end_matches('#');
    if before.len() - prefix.len() > 6 {
        return None;
    }
    let quote = enter::quote_prefix_bytes(prefix, usize::MAX);
    if prefix.len() != quote {
        let indent = prefix[quote..].bytes().all(|b| matches!(b, b' ' | b'\t'));
        if !indent
            && !plinth_markdown::list_syntax::parse_list_line(prefix)
                .is_some_and(|list| list.task.is_none() && list.rest.is_empty())
        {
            return None;
        }
        let above = lines_above(rope, line);
        if !enter::item_heading_prefix(prefix, above.iter().map(String::as_str)) {
            return None;
        }
    }
    Some(row + prefix.len())
}

/// 从原文字节位置获取最内层列表归属、上一个同级项和直接父项。
/// 只对需要结构信息的操作执行，普通键入和光标闪烁不调用。
///
/// # Errors
/// 当前位置在列表外、受块级保护或缺少足够上文时，返回对应的 `ItemBoundary`。
pub fn item_path_at(
    rope: &Rope,
    at: usize,
    leaf: Option<&LiveLeaf>,
) -> Result<enter::ItemPath, enter::ItemBoundary> {
    use enter::ItemBoundary::{Protected, Unknown};
    let line = rope.try_byte_to_line(at).map_err(|_| Unknown)?;
    if protected_prefix(rope, line, at, leaf) {
        return Err(Protected);
    }
    let start = rope.line_to_byte(line);
    let before = Cow::<str>::from(rope.get_byte_slice(start..at).ok_or(Unknown)?);
    item_path_in_line(rope, line, &before)
}

// 已确认正文的操作复用相同的前缀解析，不再扫描文首。
pub(super) fn item_path_in_line(
    rope: &Rope,
    line: usize,
    before: &str,
) -> Result<enter::ItemPath, enter::ItemBoundary> {
    let above = lines_above(rope, line);
    enter::resolve_item(line, before, above.iter().map(String::as_str))
}
