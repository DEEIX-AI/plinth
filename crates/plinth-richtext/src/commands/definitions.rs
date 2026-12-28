//! 跨段删除前检查两边的原文归属。链接定义没有正文叶子，脚注定义排在全文末尾，
//! 用画面上的相邻段落做拼接会吞掉定义或让整段正文变成注释。
use super::*;
use plinth_markdown::Block;

fn has_definitions(doc: &Markdown) -> bool {
    doc.has_link_defs || matches!(doc.blocks.last(), Some(Block::Footnote(..)))
}

// 脚注依引用顺序排列，既不是源文件顺序，也可能与引用块或列表的范围重叠。
fn notes(doc: &Markdown) -> impl Iterator<Item = &Range<usize>> {
    doc.blocks
        .iter()
        .zip(&doc.ranges)
        .rev()
        .take_while(|(block, _)| matches!(block, Block::Footnote(..)))
        .map(|(_, span)| span)
}

/// 自动添加引用时，不改写链接定义，也不碰脚注定义的标签。
pub(super) fn protects_marker(src: &SourceBridge<'_>, at: usize) -> bool {
    let doc = src.parsed;
    let rope = src.rope;
    let links = &doc.link_def_ranges;
    let first = links.partition_point(|span| span.end < at);
    if links[first..]
        .iter()
        .take_while(|r| r.start <= at)
        .any(|r| {
            r.contains(&at)
                || (r.end == at && at > 0 && !matches!(rope.byte(at - 1), b'\r' | b'\n'))
        })
    {
        return true;
    }
    // 脚注的说明是可编辑正文。只保护第一行的标签、冒号和前缀空白。
    notes(doc).any(|span| {
        if !(span.start..=span.end).contains(&at) {
            return false;
        }
        let line = rope.byte_to_line(span.start);
        if line != rope.byte_to_line(at) {
            return false;
        }
        let end = rope.line_to_byte(line + 1);
        if end - span.start > crate::mapping::COMMAND_PARSE_BYTES {
            return true;
        }
        let raw = Cow::<str>::from(rope.byte_slice(span.start..end));
        raw.find("]:").is_none_or(|i| {
            let first = i + 2;
            let spaces = raw[first..]
                .bytes()
                .take_while(|b| matches!(b, b' ' | b'\t'))
                .count();
            at < span.start + first + spaces
        })
    })
}

fn separate(doc: &Markdown, left: usize, right: usize) -> bool {
    let links = &doc.link_def_ranges;
    let first = links.partition_point(|span| span.end <= left);
    links[first..]
        .iter()
        .take_while(|span| span.start <= right)
        .chain(notes(doc))
        .any(|span| span.contains(&left) != span.contains(&right))
}

fn crosses_definition(src: &SourceBridge<'_>, above: usize, below: usize) -> bool {
    let rope = src.rope;
    // 已找到两行非空内容。取末字符避开行首缩进、引用前缀和多字节行尾。
    let last = |line| line_end(rope, line) - 1;
    let selection = Selection::new(last(above), last(below));
    let left = rope.char_to_byte(selection.anchor);
    let right = rope.char_to_byte(selection.head);
    if src.is_fresh() {
        return separate(src.parsed, left, right);
    }
    // 只用当前原文确认归属。定义的地址和标题可能继续写在下面几行。
    let window = src.selection_window(selection).unwrap_or_else(|| {
        let mut end = rope.line_to_byte(below + 1);
        let first = context_start_line(rope, below, end);
        let start = rope.line_to_byte(first);
        for line in below + 1..rope.len_lines().min(below + enter::LOOKBACK) {
            let next = rope.line_to_byte(line + 1);
            if next - start > CONTEXT_BYTES || rope.line(line).chars().all(char::is_whitespace) {
                break;
            }
            end = next;
        }
        start..end
    });
    let start = window.start;
    if start > left {
        // 一行已经超过窗口。不要让无法核对的定义退回普通拼接。
        return has_definitions(src.parsed)
            || [above, below].iter().any(|&line| {
                rope.line(line)
                    .bytes()
                    .take(CONTEXT_BYTES)
                    .any(|b| b == b'[')
            });
    }
    // 旧的长定义从截断处之外开始时，位置映射只能否决危险拼接。
    // 截断处以内的旧标记不算证据，允许用户刚刚删掉或转义它。
    if start != 0
        && notes(src.parsed)
            .chain(&src.parsed.link_def_ranges)
            .any(|span| {
                src.shift_parsed(span.start) < start
                    && (left..right).contains(&src.shift_parsed(span.end).saturating_sub(1))
            })
    {
        return true;
    }
    let text = Cow::<str>::from(rope.byte_slice(window));
    if !text.contains('[') {
        return false;
    }
    let now = plinth_markdown::parse_with_options(&text, src.parsed.parse_options);
    separate(&now, left - start, right - start)
}

/// 不让普通的跨段拼接跳过链接定义或脚注前缀，也不能退回普通字符删除吞掉换行。
pub(super) fn deletion(src: &SourceBridge<'_>, head: usize, forward: bool) -> Option<KeyPlan> {
    if src.is_fresh() && !has_definitions(src.parsed) {
        return None;
    }
    let rope = src.rope;
    let line = rope.char_to_line(head);
    let start = rope.line_to_char(line);
    if forward {
        if line + 1 == rope.len_lines() || head != line_end(rope, line) {
            return None;
        }
    } else if line == 0
        || !rope
            .chars_at(head)
            .reversed()
            .take(head - start)
            .all(|c| matches!(c, ' ' | '\t'))
    {
        return None;
    }
    let blank = |row| rope.line(row).chars().all(char::is_whitespace);
    let inside = blank(line);
    let above = if !forward || inside {
        (0..line).rev().find(|&i| !blank(i))?
    } else {
        line
    };
    let below = if forward || inside {
        (line + 1..rope.len_lines()).find(|&i| !blank(i))?
    } else {
        line
    };
    if !crosses_definition(src, above, below) {
        return None;
    }
    // 已经进入原文行首的缩进时只退一格，不能把这一整行带到上段。
    if !forward && start < head {
        return Some(
            BackspaceAction::Replace {
                range: head - 1..head,
                insert: String::new(),
                caret: None,
            }
            .into(),
        );
    }
    if below > above + 2 && !inside {
        // 两块之间的多余空行可以逐行删掉，最后一行承担分隔作用。
        let row = if forward { line + 1 } else { line - 1 };
        let range = rope.line_to_char(row)..rope.line_to_char(row + 1);
        let target = if forward { head } else { head - range.len() };
        return Some(
            BackspaceAction::Replace {
                range,
                insert: String::new(),
                caret: Some(target),
            }
            .into(),
        );
    }
    Some(KeyPlan::Consume)
}

#[cfg(test)]
mod tests {
    use super::*;
    use plinth_markdown::{ParseOptions, parse, parse_with_options};

    #[test]
    fn edit_a_definition_before_background_parsing_completes() {
        for (old, current, protected) in [
            ("甲\n\n[^a]: 注", "甲\n\n\\[^a]: 注", false),
            ("甲\n\n\\[^a]: 注", "甲\n\n[^a]: 注", true),
            ("甲\n\n[茶]: 路", "甲\n\n[茶] 路", false),
            ("甲\n\n[茶] 路", "甲\n\n[茶]: 路", true),
            ("甲\n\n[茶] 路", "甲\n\n[茶]:\n   <路>", true),
            ("甲\n\n乙", "甲\n\n```\n[^a]: 注\n```", false),
        ] {
            for extra in [String::new(), "长文\n\n".repeat(9000)] {
                let tree = parse(&format!("{extra}{old}"));
                let rope = Rope::from_str(&format!("{extra}{current}"));
                let at = extra.chars().count() + 1;
                let src = SourceBridge::new(&rope, &tree, 2, Some(1));
                assert_eq!(
                    matches!(deletion(&src, at, true), Some(KeyPlan::Consume)),
                    protected,
                    "{current}"
                );
                assert_eq!(
                    matches!(deletion(&src, at + 2, false), Some(KeyPlan::Consume)),
                    protected,
                    "{current}"
                );
            }
        }
    }

    #[test]
    fn literal_text_and_an_unbroken_definition_have_no_artificial_boundary() {
        let options = ParseOptions {
            footnotes: false,
            ..ParseOptions::default()
        };
        for source in [
            "甲\n\n[^tea]: a b c",
            "甲\n\n\\[茶]: a",
            "甲\n\n`[茶]: a`",
            "甲\n\n[茶] 尚未写完",
            "```\n\n[^a]: 注\n```",
        ] {
            let rope = Rope::from_str(source);
            let tree = parse_with_options(source, options);
            let src = SourceBridge::current(&rope, &tree);
            assert!(
                deletion(&src, line_end(&rope, 0), true).is_none(),
                "{source}"
            );
        }
        for source in ["[^甲]: 注\n    续行", "[茶]:\n   <a.md>"] {
            let tree = parse(source);
            let rope = Rope::from_str(source);
            let src = SourceBridge::current(&rope, &tree);
            assert!(
                deletion(&src, line_end(&rope, 0), true).is_none(),
                "{source}"
            );
        }
    }

    #[test]
    fn a_long_definition_or_a_long_line_cannot_fall_through_to_a_destructive_join() {
        for text in [
            format!(
                "[^1]: 首段\n{}    续段\n\n末",
                "    说明\n".repeat(enter::LOOKBACK + 3)
            ),
            format!("甲\n\n[^1]: {}", "茶".repeat(CONTEXT_BYTES)),
            format!("{}\n\n[茶]: a", "字".repeat(CONTEXT_BYTES)),
        ] {
            let tree = parse(&text);
            let rope = Rope::from_str(&text);
            let at = line_end(&rope, rope.len_lines() - 3);
            let src = SourceBridge::new(&rope, &tree, 2, Some(1));
            assert!(matches!(deletion(&src, at, true), Some(KeyPlan::Consume)));
        }
    }
}
