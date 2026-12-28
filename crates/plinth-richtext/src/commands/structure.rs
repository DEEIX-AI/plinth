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

/// 项内两个独立段落之间，排版不显示分隔行和后段的列表缩进。段落填字后再打开，
/// 两侧的移动仍应对称。没有正文时，只有会话登记过的段首才能作为落点。
pub(crate) fn list_paragraph_gap(src: &SourceBridge<'_>, at: usize) -> Option<Range<usize>> {
    use plinth_markdown::list_syntax::{parse_list_line, parse_quote_prefix};

    let rope = src.rope;
    if !matches!(rope.get_byte(at)?, b' ' | b'\t' | b'\n' | b'\r' | b'>') {
        return None;
    }
    let row = rope.byte_to_line(at);
    let starts = src.paragraph_starts;
    let marked = |line| starts.binary_search(&rope.line_to_byte(line)).is_ok();
    let read = |line| {
        let raw = rope.get_line(line)?;
        (raw.len_bytes() <= CONTEXT_BYTES).then(|| Cow::<str>::from(raw))
    };
    let here = read(row)?;
    let current = here.trim_end_matches(['\r', '\n']);
    let separator = current == parse_quote_prefix(current).0.trim_end() && !marked(row);
    let line = row + usize::from(separator);
    let previous = line.checked_sub(1)?;
    let raw = if separator { read(line)? } else { here };
    let text = raw.trim_end_matches(['\r', '\n']);
    let (quote, _) = parse_quote_prefix(text);
    let rest = text[quote.len()..].trim_start_matches([' ', '\t']);
    let indent = text.len() - rest.len();
    let start = rope.line_to_byte(line);
    if indent == quote.len() || at >= start + indent || rest.is_empty() && !marked(line) {
        return None;
    }
    // 与回车生成的引用层级完全吻合时才跳过分隔行。不能跨过作者的空格或另一可写段。
    let separated = previous > 0
        && !marked(previous)
        && read(previous)?.trim_end_matches(['\r', '\n']) == quote.trim_end();
    if !rest.is_empty() && (!separated || parse_list_line(text).is_some()) {
        return None;
    }
    let margin = if src.is_fresh() {
        if !rest.is_empty() {
            let leaf = leaf_at_or_before(src.parsed, start + text.len())?;
            if !leaf.kind.is_prose() || leaf.range.start < start {
                return None;
            }
        }
        src.list_continuation_bytes(start, text)?
    } else {
        // 相邻叶子的窗口可能不含父项，用回车及 Tab 所用的原文路径确认，缺少证据就放弃。
        item_path_in_line(rope, line, text).ok()?.prose_margin()?
    };
    let left = if separated {
        rope.line_to_byte(previous)
    } else {
        start
    };
    let gap = left..start + margin;
    gap.contains(&at).then_some(gap)
}

/// 段首前的列表缩进可整体跨过。删除还须确认两端属于同一项，且没有手写分隔行。
/// 返回字符范围，与其他删除计划使用相同坐标。
pub(super) fn list_paragraph_deletion(
    src: &SourceBridge<'_>,
    head: usize,
    forward: bool,
) -> Option<Range<usize>> {
    let rope = src.rope;
    let at = rope.char_to_byte(head);
    let line = rope.byte_to_line(at);
    let below = if forward {
        if !matches!(rope.get_byte(at)?, b'\r' | b'\n') || head != line_end(rope, line) {
            return None;
        }
        line + 2
    } else {
        if !matches!(rope.get_byte(at.checked_sub(1)?)?, b' ' | b'\t') {
            return None;
        }
        let start = rope.line_to_byte(line);
        if at - start > CONTEXT_BYTES
            || !rope
                .byte_slice(start..at)
                .bytes()
                .all(|b| matches!(b, b' ' | b'\t' | b'>'))
        {
            return None;
        }
        line
    };
    let above = below.checked_sub(2)?;
    let raw = rope.get_line(below)?;
    if raw.len_bytes() > CONTEXT_BYTES || !matches!(raw.get_byte(0)?, b' ' | b'\t' | b'>') {
        return None;
    }
    let raw = Cow::<str>::from(raw);
    let text = raw.trim_end_matches(['\r', '\n']);
    let right = item_path_in_line(rope, below, text).ok()?;
    if right.part != enter::ItemPart::Body || !right.separated {
        return None;
    }
    let end = rope.line_to_byte(below) + right.prose_margin()?;
    // 作者多敲的空格逐个退掉。即使这行尚未填字，也不能把它收回。
    if !forward && at > end {
        return rope
            .byte_slice(end..at)
            .bytes()
            .all(|b| matches!(b, b' ' | b'\t'))
            .then_some(head - 1..head);
    }
    if !forward && at != end {
        return None;
    }
    let separator = rope.line_to_byte(above + 1);
    if list_paragraph_gap(src, separator)? != (separator..end) {
        return None;
    }
    let first = line_end(rope, above);
    if !same_item_prose(src, first, below, end, right.item.line) {
        return None;
    }
    Some(first..rope.byte_to_char(end))
}

// 对结构性删除，既有路径用来定位内容列，再读两侧完整段落以验证归属。
// 只多取下一行，不能把相邻表格的第一行或 Setext 标题当成普通文字。
fn same_item_prose(
    src: &SourceBridge<'_>,
    first: usize,
    below: usize,
    end: usize,
    owner: usize,
) -> bool {
    let rope = src.rope;
    let stop = rope.line_to_byte((below + 2).min(rope.len_lines()));
    let row = context_start_line(rope, below, stop);
    if row > owner || row + 2 > below {
        return false;
    }
    let start = rope.line_to_byte(row);
    let mut source = Cow::<str>::from(rope.byte_slice(start..stop));
    let left_end = rope.char_to_byte(first) - start;
    let left_line = rope.line_to_byte(below - 2) - start;
    let left_text = source[left_line..left_end].trim_end_matches([' ', '\t']);
    let Some((last, _)) = left_text.char_indices().next_back() else {
        return false;
    };
    let suffix = &source[end - start..];
    let content = suffix.trim_start_matches([' ', '\t']);
    let right = if content.is_empty() || content.starts_with(['\r', '\n']) {
        // 只有会话登记的可写空段会到这里。占位符只存在于本次只读查询中。
        source.to_mut().insert(end - start, 'x');
        end - start
    } else {
        source.len() - content.len()
    };
    enter::item_prose_pair(&source, left_line + last, right)
}
