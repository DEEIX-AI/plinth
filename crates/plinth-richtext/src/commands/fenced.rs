//! 围栏代码块与公式块内的回车自动缩进与 `Tab` / `⇧Tab` 多行缩进命令。

use plinth_core::Selection;
use plinth_markdown::enter;
use ropey::Rope;

use super::{EditPlan, chars_in, plan_replace_lines, selected_lines};
use crate::mapping::{Fenced, line_end, line_text};

fn fence_quote_depth(rope: &Rope, fenced: &Fenced) -> usize {
    let first_line = line_text(rope, fenced.first);
    let (quote, _) = enter::margins(&first_line);
    first_line[..quote].bytes().filter(|&b| b == b'>').count()
}

/// Opening line indentation belongs to the container, not the code.
/// An opening fence can also start on the marker line of a list item.
pub(super) fn fence_margin(rope: &Rope, fenced: &Fenced) -> String {
    let line = line_text(rope, fenced.first);
    let opening = enter::parse(&line);
    if opening.marker.is_some() {
        format!("{}{}", opening.quote, enter::list_continuation(&opening))
    } else {
        let (quote, indent) = enter::margins(&line);
        line[..quote + indent].to_owned()
    }
}

/// Keep every new line inside the original fence, without copying the first
/// line's language-specific indentation onto the remaining clipboard lines.
pub fn plan_fenced_paste(
    rope: &Rope,
    fenced: &Fenced,
    selection: Selection,
    content: &str,
) -> Option<String> {
    if !content.contains(['\r', '\n'])
        || selection.to() > rope.len_chars()
        || !fenced
            .content
            .contains(&rope.char_to_line(selection.from()))
        || !fenced.content.contains(&rope.char_to_line(selection.to()))
    {
        return None;
    }
    let margin = fence_margin(rope, fenced);
    (!margin.is_empty()).then(|| crate::clipboard::continue_with_margin(content, &margin))
}

/// 规划围栏块内容区内的回车：沿用当前行的引用前缀与前导缩进，不损坏闭合围栏行。
pub fn plan_fenced_enter(
    rope: &Rope,
    fenced: &Fenced,
    selection: Selection,
    crlf: bool,
) -> Option<EditPlan> {
    let chars = rope.len_chars();
    let from = selection.from().min(chars);
    let mut to = selection.to().min(chars);
    let from_line = rope.char_to_line(from);
    if !fenced.content.contains(&from_line) {
        return None;
    }
    let to_line = rope.char_to_line(to);
    if fenced.closed && to_line >= fenced.last {
        to = line_end(rope, fenced.last.saturating_sub(1)).max(from);
    }

    let quote_depth = fence_quote_depth(rope, fenced);
    let line = line_text(rope, from_line);
    let q_len = enter::quote_prefix_bytes(&line, quote_depth);
    let from_byte = (rope.char_to_byte(from) - rope.line_to_byte(from_line)).min(line.len());

    let quote_slice = if from_byte >= q_len {
        &line[..q_len]
    } else {
        &line[..from_byte]
    };
    let indent: String = if from_byte > q_len {
        line[q_len..from_byte]
            .chars()
            .take_while(|&c| c == ' ' || c == '\t')
            .collect()
    } else {
        String::new()
    };

    let insert = format!("\n{quote_slice}{indent}");
    let added = chars_in(&insert, insert.len(), crlf);
    Some(EditPlan {
        replace: from..to,
        insert,
        selection: Selection::point(from + added),
        paste: false,
        slide: false,
    })
}

/// 规划围栏块内的 `Tab` / `⇧Tab` 缩进（仅作用于内容行，开闭围栏行消费但不改动）。
///
/// 返回 `None` 表示选区不在该围栏块内；`Some(None)` 表示按键消费但无需改动文本（如在围栏行
/// 上或无缩进可减）；`Some(Some(plan))` 表示应应用的原子替换方案。
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "legacy multi-bool signature; replace when refactoring this module"
)]
pub fn plan_fenced_indent(
    rope: &Rope,
    fenced: &Fenced,
    selection: Selection,
    outdent: bool,
    indent_unit: &str,
    tab_width: usize,
    crlf: bool,
) -> Option<Option<EditPlan>> {
    let chars = rope.len_chars();
    let sel = Selection::new(selection.anchor.min(chars), selection.head.min(chars));
    let (sel_first, sel_last, _) = selected_lines(rope, sel);
    if sel_last < fenced.first || sel_first > fenced.last {
        return None;
    }

    let first = sel_first.max(fenced.content.start);
    let last = sel_last.min(fenced.content.end.saturating_sub(1));
    if fenced.content.is_empty() || first > last {
        return Some(None);
    }

    let quote_depth = fence_quote_depth(rope, fenced);
    let margin = fence_margin(rope, fenced);
    let margin_end = |line: &str| {
        if line.starts_with(&margin) {
            margin.len()
        } else {
            enter::quote_prefix_bytes(line, quote_depth)
        }
    };
    if sel.is_empty() && !outdent {
        let text = line_text(rope, first);
        let q_len = margin_end(&text);
        let line_start = rope.line_to_byte(first);
        let at = (rope.char_to_byte(sel.head) - line_start).clamp(q_len, text.len());
        let at_char = rope.byte_to_char(line_start + at);
        let inserted = if indent_unit == "\t" {
            "\t".to_owned()
        } else {
            let unit = indent_unit.chars().count().max(1);
            let cell = plinth_core::text::text_cells(text[q_len..at].chars(), 0, tab_width.max(1));
            " ".repeat(unit - (cell % unit))
        };
        let added = inserted.chars().count();
        return Some(Some(EditPlan {
            replace: at_char..at_char,
            insert: inserted,
            selection: Selection::point(at_char + added),
            paste: false,
            slide: false,
        }));
    }

    let unit_chars = indent_unit.chars().count();
    let outdent_spaces = if indent_unit == "\t" {
        tab_width.max(1)
    } else {
        unit_chars.max(1)
    };
    let mut new_lines = Vec::with_capacity(last - first + 1);
    let mut edits: Vec<(usize, usize, usize, usize)> = Vec::with_capacity(last - first + 1);
    let mut changed = false;

    for l in first..=last {
        let text = line_text(rope, l);
        let q_len = margin_end(&text);
        let q_chars = text[..q_len].chars().count();
        let tail = &text[q_len..];
        if !outdent {
            if tail.trim().is_empty() {
                new_lines.push(text);
                edits.push((q_chars, 0, 0, 0));
            } else {
                changed = true;
                new_lines.push(format!("{}{indent_unit}{tail}", &text[..q_len]));
                edits.push((q_chars, 0, unit_chars, 0));
            }
        } else {
            let drop = match tail.chars().next() {
                Some('\t') => 1,
                Some(' ') => tail
                    .chars()
                    .take(outdent_spaces)
                    .take_while(|&c| c == ' ')
                    .count(),
                _ => 0,
            };
            if drop == 0 {
                new_lines.push(text);
                edits.push((q_chars, 0, 0, 0));
            } else {
                changed = true;
                let cut_byte: usize = tail.chars().take(drop).map(char::len_utf8).sum();
                let remaining = tail[cut_byte..]
                    .chars()
                    .take_while(|&c| matches!(c, ' ' | '\t'))
                    .count();
                new_lines.push(format!("{}{}", &text[..q_len], &tail[cut_byte..]));
                edits.push((q_chars, drop, 0, remaining));
            }
        }
    }

    if !changed {
        return Some(None);
    }

    let total_delta: isize = edits
        .iter()
        .map(|&(_, removed, added, _)| added as isize - removed as isize)
        .sum();
    let shift_pos = |pos: usize| -> usize {
        let line = rope.char_to_line(pos);
        if line < first {
            return pos;
        }
        if line > last {
            return (pos as isize + total_delta).max(0) as usize;
        }
        let idx = line - first;
        let prior_delta: isize = edits[..idx]
            .iter()
            .map(|&(_, removed, added, _)| added as isize - removed as isize)
            .sum();
        let col = pos - rope.line_to_char(line);
        let (q_chars, removed, added, remaining) = edits[idx];
        let new_col = if added > 0 {
            if col >= q_chars { col + added } else { col }
        } else if removed > 0 {
            if col <= q_chars {
                col
            } else if col <= q_chars + removed {
                if first != last && pos == sel.to() && line == last && remaining > 0 {
                    q_chars + remaining
                } else {
                    q_chars
                }
            } else {
                col - removed
            }
        } else {
            col
        };
        ((rope.line_to_char(line) + new_col) as isize + prior_delta).max(0) as usize
    };

    let after = Selection::new(shift_pos(sel.anchor), shift_pos(sel.head));
    let mut plan = plan_replace_lines(rope, first, last, new_lines.join("\n"), 0..0, crlf);
    plan.paste = false;
    plan.selection = after;
    Some(Some(plan))
}
