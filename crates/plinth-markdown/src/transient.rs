//! 编辑中间态隔离：未闭合代码围栏（```` ``` ```` / `~~~`）与未配对 `$$` 公式块的局部容错分段。
//!
//! 当用户在正文或列表上方刚输入开围栏或 `$$` 尚未闭合时，防止解析器临时将后文全部吞成代码块
//! 或数学块导致视口跳变与样式丢失；输入闭合定界符后立即无缝恢复完整解析。

use crate::source_map::lines_inclusive;
use pulldown_cmark::{CodeBlockKind, Event, Tag};
use std::ops::Range;

/// 正在拆分的解析片段类型。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Chunk {
    /// 交给 `pulldown-cmark` 正常解析的字节区间（相对整篇源码）。
    Parse(Range<usize>),
    /// 按纯文本段落逐字显示的字节区间（不吞并后文）。
    Literal(Range<usize>),
}

/// 识别从行首（含最多 3 个空格）开始的围栏信息：`(围栏字符, 长度, 信息串起点相对行首偏移)`。
fn parse_fence_open(line: &str) -> Option<(u8, usize, usize)> {
    let content = line.trim_end_matches(['\r', '\n']);
    let indent = content.bytes().take_while(|&b| b == b' ').count();
    if indent > 3 {
        return None;
    }
    let rest = &content[indent..];
    let mark = *rest.as_bytes().first()?;
    if !matches!(mark, b'`' | b'~') {
        return None;
    }
    let len = rest.bytes().take_while(|&b| b == mark).count();
    if len < 3 {
        return None;
    }
    let info = &rest[len..];
    if mark == b'`' && info.contains('`') {
        return None;
    }
    Some((mark, len, indent + len))
}

fn is_fence_close(line: &str, mark: u8, open_len: usize) -> bool {
    let content = line.trim_end_matches(['\r', '\n']);
    let indent = content.bytes().take_while(|&b| b == b' ').count();
    if indent > 3 {
        return false;
    }
    let rest = &content[indent..];
    let len = rest.bytes().take_while(|&b| b == mark).count();
    len >= open_len && rest[len..].bytes().all(|b| matches!(b, b' ' | b'\t'))
}

fn is_standalone_dollar(line: &str) -> bool {
    let content = line.trim_end_matches(['\r', '\n']);
    let indent = content.bytes().take_while(|&b| b == b' ').count();
    indent <= 3 && content[indent..].trim_end_matches([' ', '\t']) == "$$"
}

fn is_blank(line: &str) -> bool {
    line.trim_matches([' ', '\t', '\r', '\n']).is_empty()
}

fn line_content_end(text: &str, start: usize, end: usize) -> usize {
    start + text[start..end].trim_end_matches(['\r', '\n']).len()
}

/// 校验一段切片是否构成完整闭合的围栏代码块（首行为合法开围栏，末个非空行为匹配闭围栏，
/// 且两者不是同一行）。用于增量重解析验证闭围栏未被打散。
pub(super) fn is_closed_fence_block(slice: &str) -> bool {
    let mut lines = lines_inclusive(slice)
        .scan(0usize, |offset, line| {
            let start = *offset;
            *offset += line.len();
            Some((start, line))
        })
        .collect::<Vec<_>>();
    while lines.last().is_some_and(|(_, line)| is_blank(line)) {
        lines.pop();
    }
    if lines.len() < 2 {
        return false;
    }
    let Some((mark, open_len, _)) = parse_fence_open(lines[0].1) else {
        return false;
    };
    is_fence_close(lines.last().unwrap().1, mark, open_len)
}

/// 校验一段切片是否构成完整闭合的数学公式块（围栏 ```` ```math ```` / ```` ```latex ````、
/// 多行 `$$...$$` 或单行 `$$...$$`）。用于增量重解析验证闭定界符未被打散。
pub(super) fn is_closed_math_block(slice: &str) -> bool {
    if is_closed_fence_block(slice) {
        return true;
    }
    let mut lines: Vec<&str> = lines_inclusive(slice).collect();
    while lines.last().is_some_and(|line| is_blank(line)) {
        lines.pop();
    }
    if lines.len() >= 2 {
        is_standalone_dollar(lines[0])
            && is_standalone_dollar(lines[lines.len() - 1])
            && lines[1..lines.len() - 1]
                .iter()
                .all(|line| !line.contains("$$"))
    } else if lines.len() == 1 {
        let content = lines[0].trim_end_matches(['\r', '\n']);
        let indent = content.bytes().take_while(|&b| b == b' ').count();
        if indent > 3 {
            return false;
        }
        let trimmed = content[indent..].trim_end_matches([' ', '\t']);
        if trimmed.len() <= 4 || !trimmed.starts_with("$$") || !trimmed.ends_with("$$") {
            return false;
        }
        let inner = &trimmed[2..trimmed.len() - 2];
        !inner.trim().is_empty() && !inner.contains("$$")
    } else {
        false
    }
}

struct Cut {
    parse_end: usize,
    literal: Option<Range<usize>>,
    next_parse_start: usize,
}

// 只在空行之后还有正文时隔离。尚无代码时显示字面开围栏，否则保留已经输入的代码。
fn fence_cut(text: &str, range: Range<usize>) -> Option<Cut> {
    let mut lines = lines_inclusive(&text[range.clone()]);
    let opening = lines.next()?;
    let mut pos = range.start + opening.len();
    let mut body_end = None;
    let mut blank = false;
    for line in lines {
        if is_blank(line) {
            blank = true;
        } else if blank {
            return Some(Cut {
                parse_end: body_end.unwrap_or(range.start),
                literal: body_end.is_none().then(|| {
                    range.start..line_content_end(text, range.start, range.start + opening.len())
                }),
                next_parse_start: pos,
            });
        } else {
            body_end = Some(line_content_end(text, pos, pos + line.len()));
        }
        pos += line.len();
    }
    None
}

/// 扫描源码中的未闭合顶层代码围栏与跨空行未配对 `$$`，若无需隔离则返回 `None`。
pub(super) fn split_transient_chunks(
    text: &str,
    options: crate::ParseOptions,
    at: usize,
) -> Option<Vec<Chunk>> {
    let prefix = text.get(..at)?;
    let prefix = if text[at..].starts_with('\n') {
        prefix.strip_suffix('\r').unwrap_or(prefix)
    } else {
        prefix
    };
    let start = prefix.rfind(['\r', '\n']).map_or(0, |i| i + 1);
    let active = lines_inclusive(&text[start..])
        .next()?
        .trim_end_matches(['\r', '\n']);
    let math = options.math_enabled && is_standalone_dollar(active);
    if !math && parse_fence_open(active).is_none() {
        return None;
    }

    // 仅根级、确实未闭合的代码块可以截断。列表和引用里的围栏边界由同一个块解析器提供，
    // 即便开围栏紧贴列表标记，也不会把它的闭围栏当成新的根级开围栏。
    let mut depth = 0usize;
    let mut protected = Vec::new();
    let mut cut = None;
    for (event, range) in crate::source_events_with(text, options) {
        match event {
            Event::Start(tag) => {
                if depth == 0 && !matches!(tag, Tag::Paragraph) {
                    if math {
                        protected.push(range);
                    } else if matches!(tag, Tag::CodeBlock(CodeBlockKind::Fenced(_)))
                        && (start..start + active.len()).contains(&range.start)
                    {
                        if !is_closed_fence_block(&text[start..range.end]) {
                            cut = fence_cut(text, start..range.end);
                        }
                        break;
                    } else if range.start > at {
                        break;
                    }
                }
                depth += 1;
            }
            Event::End(_) => depth -= 1,
            _ => {}
        }
    }
    let cut = if math {
        dollar_cut(text, start, &protected)
    } else {
        cut
    }?;
    let mut chunks = Vec::with_capacity(3);
    if cut.parse_end > 0 {
        chunks.push(Chunk::Parse(0..cut.parse_end));
    }
    if let Some(literal) = cut.literal {
        chunks.push(Chunk::Literal(literal));
    }
    if cut.next_parse_start < text.len() {
        chunks.push(Chunk::Parse(cut.next_parse_start..text.len()));
    }
    Some(chunks)
}

// 排除其他块的定界符，只隔离光标正在修改、会跨过空行吞并后文的开标记。
fn dollar_cut(text: &str, active: usize, protected: &[Range<usize>]) -> Option<Cut> {
    let mut ranges = protected.iter().peekable();
    let mut pending = None;
    let mut pos = 0;
    for line in lines_inclusive(text) {
        let start = pos;
        pos += line.len();
        if !is_standalone_dollar(line) {
            continue;
        }
        let at = start + line.len() - line.trim_start_matches(' ').len();
        while ranges.peek().is_some_and(|r| r.end <= at) {
            ranges.next();
        }
        if ranges.peek().is_some_and(|r| r.contains(&at)) {
            continue;
        }
        if let Some((open, end)) = pending.take() {
            let between: &str = &text[end..start];
            if lines_inclusive(between).any(is_blank)
                && lines_inclusive(between).any(|l| !is_blank(l))
            {
                if open == active {
                    let skipped = lines_inclusive(between)
                        .take_while(|l| is_blank(l))
                        .map(str::len)
                        .sum::<usize>();
                    return Some(Cut {
                        parse_end: open,
                        literal: Some(open..line_content_end(text, open, end)),
                        next_parse_start: end + skipped,
                    });
                }
                pending = Some((start, pos));
            }
        } else {
            pending = Some((start, pos));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::super::{Block, parse_for_editing};

    #[test]
    fn short_setext_underlines_depend_on_the_edit_not_on_a_following_newline() {
        for eol in ["\n", "\r\n", "\r"] {
            for marker in ["-", "--", "=", "==", "---", "==="] {
                let title = format!("标题{eol}{marker}");
                let at = title.len();
                for tail in ["", "\n", "\n正文", "\n\n正文"] {
                    let source = format!("{title}{}", tail.replace('\n', eol));
                    let fresh = crate::parse(&source);
                    let editing = parse_for_editing(&source, Default::default(), at);
                    let level = if marker.starts_with('-') { 2 } else { 1 };
                    assert!(matches!(&fresh.blocks[0], Block::Heading(l,_) if *l==level));
                    if marker.len() < 3 {
                        assert!(
                            matches!(&editing.blocks[0], Block::Paragraph(p) if p.text=="标题"),
                            "{source:?}"
                        );
                        assert!(
                            matches!(&editing.blocks[1], Block::Paragraph(p) if p.text==marker)
                        );
                        assert_eq!(editing.leaves[0].range, 0.."标题".len());
                        assert_eq!(editing.leaves[1].range, at - marker.len()..at);
                        if tail.contains("正文") {
                            assert!(
                                matches!(&editing.blocks[2],Block::Paragraph(p) if p.text=="正文")
                            );
                        }
                    } else {
                        assert_eq!(editing, fresh);
                    }
                    // 编辑下一行首时，不再把前一行视为正在输入的下划线。
                    if !tail.is_empty() {
                        assert_eq!(
                            parse_for_editing(&source, Default::default(), at + eol.len()),
                            fresh
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn unclosed_fence_with_body_lines_truncates_at_blank_line() {
        let doc = "```rust\nlet x = 1;\n\n后文内容。\n";
        let md = parse_for_editing(doc, crate::ParseOptions::default(), 3);
        assert_eq!(md.blocks.len(), 2, "blocks={:?}", md.blocks);
        assert!(matches!(
            &md.blocks[0],
            Block::Code { lang, text, .. } if lang == "rust" && text == "let x = 1;"
        ));
        assert!(matches!(
            &md.blocks[1],
            Block::Paragraph(inline) if inline.text == "后文内容。"
        ));
    }

    #[test]
    fn valid_closed_fences_and_empty_dollar_blocks_stay_untouched() {
        let split_transient_chunks =
            |text| super::split_transient_chunks(text, Default::default(), 0);
        assert!(split_transient_chunks("普通\n\n$$\n\n$$").is_none());
        assert!(split_transient_chunks("```rust\nlet x = 1;\n\nlet y = 2;\n```").is_none());
        assert!(split_transient_chunks("```rust\ncode").is_none());
    }
}

#[cfg(test)]
mod structure_tests {
    use crate::{Block, ParseOptions, parse, source_events_with};
    use pulldown_cmark::{Event, Tag};

    #[test]
    fn a_fence_token_inside_display_math_cannot_claim_the_next_paragraph() {
        for marker in ["```", "~~~"] {
            let text = format!("$$\n{marker}\n$$\n\n后文");
            let at = text.find(marker).unwrap();
            let full = parse(&text);
            assert!(matches!(
                full.blocks.as_slice(),
                [Block::Math(..), Block::Paragraph(_)]
            ));
            assert_eq!(
                crate::parse_for_editing(&text, ParseOptions::default(), at + 3),
                full
            );
            assert_eq!(crate::code_fences(&text).count(), 0);
            let raw = ParseOptions {
                math_enabled: false,
                ..Default::default()
            };
            let literal = crate::parse_for_editing(&text, raw, at + 3);
            assert!(literal.has_transient_blocks);
            assert!(
                literal
                    .blocks
                    .iter()
                    .any(|b| matches!(b, Block::Code { .. }))
            );
        }
    }

    #[test]
    fn nested_closers_cannot_split_an_item() {
        for (prefix, indent) in [("- ", "  "), ("1. ", "   "), ("10. ", "    ")] {
            for fence in ["```", "~~~"] {
                let source = format!(
                    "{prefix}{fence}rust\n{indent}run()\n{indent}{fence}\n\n{indent}说明\n"
                );
                for md in [
                    parse(&source),
                    crate::parse_for_editing(
                        &source,
                        ParseOptions::default(),
                        source.rfind(fence).unwrap(),
                    ),
                ] {
                    let [Block::List(_, items)] = md.blocks.as_slice() else {
                        panic!("{source:?} {:?}", md.blocks)
                    };
                    assert!(
                        matches!(items[0].blocks.as_slice(), [Block::Code { text, .. }, Block::Paragraph(p)] if text == "run()" && p.text == "说明")
                    );
                }
            }
        }
    }

    #[test]
    fn document_and_typing_have_distinct_marker_policies() {
        for src in ["标题\n==", "标题\n==\n", "标题\r\n==\r\n"] {
            assert!(matches!(
                parse(src).blocks.as_slice(),
                [Block::Heading(1, _)]
            ));
        }
        for src in ["-", "1.", "#", ">"] {
            let options = ParseOptions::default();
            assert_eq!(
                parse(src),
                crate::parse_for_editing(src, options, src.len())
            );
            assert_ne!(
                parse(src).blocks,
                crate::parse_in(src, options, crate::ParseMode::Reveal(src.len())).blocks
            );
        }
    }

    #[test]
    fn unfinished_fences_hold_the_rest_of_a_document() {
        let src = "`````\n\n```\naaa\n";
        let events = source_events_with(src, ParseOptions::default());
        assert_eq!(
            events
                .filter(|(e, _)| matches!(e, Event::Start(Tag::CodeBlock(_))))
                .count(),
            1
        );
        assert!(
            matches!(parse(src).blocks.as_slice(), [Block::Code { text, .. }] if text.contains("aaa"))
        );
    }
}
