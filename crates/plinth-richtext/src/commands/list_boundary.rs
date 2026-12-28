//! 同一列表项里，光标可以跨过隐藏的原文，删除还须验证实际块和父项。
use super::*;
use plinth_markdown::list_syntax::{parse_list_line, parse_quote_prefix};

fn read(rope: &Rope, line: usize) -> Option<Cow<'_, str>> {
    let raw = rope.get_line(line)?;
    (raw.len_bytes() <= CONTEXT_BYTES).then(|| Cow::<str>::from(raw))
}

fn marked(src: &SourceBridge<'_>, line: usize) -> bool {
    src.paragraph_starts
        .binary_search(&src.rope.line_to_byte(line))
        .is_ok()
}

/// 项内两个独立段落之间，排版不显示分隔行和后段的列表缩进。段落填字后再打开，
/// 两侧的移动仍应对称。没有正文时，只有会话登记过的段首才能作为落点。
pub(crate) fn list_paragraph_gap(src: &SourceBridge<'_>, at: usize) -> Option<Range<usize>> {
    let rope = src.rope;
    if !matches!(rope.get_byte(at)?, b' ' | b'\t' | b'\n' | b'\r' | b'>') {
        return None;
    }
    let row = rope.byte_to_line(at);
    let here = read(rope, row)?;
    let current = here.trim_end_matches(['\r', '\n']);
    let separator = current == parse_quote_prefix(current).0.trim_end() && !marked(src, row);
    let line = row + usize::from(separator);
    let previous = line.checked_sub(1)?;
    let raw = if separator { read(rope, line)? } else { here };
    let text = raw.trim_end_matches(['\r', '\n']);
    let (quote, _) = parse_quote_prefix(text);
    let rest = text[quote.len()..].trim_start_matches([' ', '\t']);
    let indent = text.len() - rest.len();
    let start = rope.line_to_byte(line);
    if indent == quote.len() || at >= start + indent || rest.is_empty() && !marked(src, line) {
        return None;
    }
    // 与回车生成的引用层级完全吻合时才跳过分隔行。不能跨过作者的空格或另一可写段。
    let separated = previous > 0
        && !marked(src, previous)
        && read(rope, previous)?.trim_end_matches(['\r', '\n']) == quote.trim_end();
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

/// 找到相邻的两块，允许夹着多行空白。手敲的空格和引用层级分别记录。
struct Gap {
    above: usize,
    below: usize,
    nearest: usize,
    handwritten: bool,
}

fn gap_rows(src: &SourceBridge<'_>, line: usize, forward: bool) -> Option<Gap> {
    let rope = src.rope;
    let step = |n| {
        if forward {
            line.checked_add(n)
        } else {
            line.checked_sub(n)
        }
    };
    let nearest = step(1)?;
    let raw = read(rope, nearest)?;
    let text = raw.trim_end_matches(['\r', '\n']);
    let separator = parse_quote_prefix(text).0.trim_end();
    if marked(src, nearest) || text.trim_end_matches([' ', '\t']) != separator {
        return None;
    }
    let start = rope.line_to_byte(line);
    for n in 2..=enter::LOOKBACK {
        let other = step(n)?;
        let raw = read(rope, other)?;
        if rope.line_to_byte(other).abs_diff(start) > CONTEXT_BYTES {
            return None;
        }
        if !marked(src, other) && raw.trim_end_matches(['\r', '\n', ' ', '\t']) == separator {
            continue;
        }
        let below = line.max(other);
        let body = if forward { raw } else { read(rope, line)? };
        if parse_quote_prefix(&body).0.trim_end() != separator {
            return None;
        }
        return Some(Gap {
            above: line.min(other),
            below,
            nearest,
            handwritten: text != separator,
        });
    }
    None
}

impl Gap {
    // 多出来的空行逐行删除，保留光标所在段和内容列。手敲空格的分隔行可以直接编辑。
    fn spacing(&self, rope: &Rope, head: usize, forward: bool) -> Option<KeyPlan> {
        if self.handwritten {
            return Some(KeyPlan::Move(Selection::point(line_end(
                rope,
                self.nearest,
            ))));
        }
        if self.below == self.above + 2 {
            return None;
        }
        let range = if forward {
            head..line_end(rope, self.nearest)
        } else {
            rope.line_to_char(self.nearest)..rope.line_to_char(self.below)
        };
        let caret = if forward {
            head
        } else {
            head.checked_sub(range.len())?
        };
        Some(
            BackspaceAction::Replace {
                range,
                insert: String::new(),
                caret: Some(caret),
            }
            .into(),
        )
    }
}

/// 只在分隔的列表续段边界上判定。None 表示这里应交给其他按键规则。
/// 已找到受保护的块时必须给出明确动作，不能再回落到删一个原文字符。
pub(super) fn deletion(src: &SourceBridge<'_>, head: usize, forward: bool) -> Option<KeyPlan> {
    let rope = src.rope;
    let at = rope.char_to_byte(head);
    let line = rope.byte_to_line(at);
    if forward {
        if !matches!(rope.get_byte(at)?, b'\r' | b'\n') || head != line_end(rope, line) {
            return None;
        }
    } else if !matches!(rope.get_byte(at.checked_sub(1)?)?, b' ' | b'\t') {
        return None;
    }
    let gap = gap_rows(src, line, forward)?;
    let Gap { above, below, .. } = gap;
    let raw = read(rope, below)?;
    let start = rope.line_to_byte(below);
    let text = raw.trim_end_matches(['\r', '\n']);
    let (quote, _) = parse_quote_prefix(text);
    let body = text[quote.len()..].trim_start_matches([' ', '\t']);
    let content = start + text.len() - body.len();
    if content == start + quote.len() || !forward && at > content {
        return None;
    }
    let first = line_end(rope, above);
    let pair = adjacent(rope, above, below, content, body.is_empty())?;
    let end = start + pair.prefix_bytes;
    // 公式等扩展可能在通用的块事件里仍表现为段落。用编辑器的保护区规则再核对一次。
    if pair.relation == enter::ItemBlockRelation::Prose
        && (protected(src, rope.char_to_byte(first.checked_sub(1)?)) || protected(src, content))
    {
        return Some(KeyPlan::Consume);
    }
    if !forward && at > end {
        return (pair.relation == enter::ItemBlockRelation::Prose)
            .then(|| KeyPlan::from(DeleteAction::Delete(head - 1..head)));
    }
    if (!forward && at != end) || body.is_empty() && !marked(src, below) {
        return None;
    }
    if let Some(plan) = gap.spacing(rope, head, forward) {
        return Some(plan);
    }
    let action = match pair.relation {
        enter::ItemBlockRelation::Prose => DeleteAction::Delete(first..rope.byte_to_char(end)),
        enter::ItemBlockRelation::DifferentItems => DeleteAction::Consume,
        enter::ItemBlockRelation::Block => {
            let target = if forward { below } else { above };
            let edge = gap_edge(
                rope,
                src.parsed,
                src.leaf_at(at).as_ref(),
                src.is_fresh(),
                target,
                !forward,
            );
            match edge {
                Some(edge) if !edge.prose => DeleteAction::MoveCaret(edge.pos),
                _ => DeleteAction::Consume,
            }
        }
    };
    Some(action.into())
}

fn protected(src: &SourceBridge<'_>, at: usize) -> bool {
    let leaf = src.leaf_at(at);
    leaf.as_ref().is_some_and(|l| l.fresh && !l.kind.is_prose())
        || crate::context::block_at(src.rope, src.rope.byte_to_line(at), leaf.as_ref()).is_some()
}

// 只在潜在段间分隔处读取上下文。带上下一行，才能看见表头下的分隔符和 Setext 下划线。
fn adjacent(
    rope: &Rope,
    above: usize,
    below: usize,
    content: usize,
    empty: bool,
) -> Option<enter::AdjacentItemBlocks> {
    let stop = rope.line_to_byte((below + 2).min(rope.len_lines()));
    let row = context_start_line(rope, below, stop);
    if row > above {
        return None;
    }
    let start = rope.line_to_byte(row);
    let mut source = Cow::<str>::from(rope.byte_slice(start..stop));
    let left_end = rope.char_to_byte(line_end(rope, above)) - start;
    let left_line = rope.line_to_byte(above) - start;
    let left_text = source[left_line..left_end].trim_end_matches([' ', '\t']);
    let (last, _) = left_text.char_indices().next_back()?;
    let right = content - start;
    if empty {
        // 仅让解析器识别还没有写字的段首。是否允许收回由真实会话决定。
        source.to_mut().insert(right, 'x');
    }
    enter::adjacent_item_blocks(&source, left_line + last, right)
}
