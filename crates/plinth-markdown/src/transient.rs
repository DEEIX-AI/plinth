//! 编辑中间态隔离：未闭合代码围栏（```` ``` ```` / `~~~`）与未配对 `$$` 公式块的局部容错分段。
//!
//! 当用户在正文或列表上方刚输入开围栏或 `$$` 尚未闭合时，防止解析器临时将后文全部吞成代码块
//! 或数学块导致视口跳变与样式丢失；输入闭合定界符后立即无缝恢复完整解析。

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
    let mut lines = slice
        .split_inclusive('\n')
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

/// 扫描源码中的未闭合顶层代码围栏与跨空行未配对 `$$`，若无需隔离则返回 `None`。
pub(super) fn split_transient_chunks(text: &str) -> Option<Vec<Chunk>> {
    if !text.contains("```") && !text.contains("~~~") && !text.contains("$$") {
        return None;
    }
    let scan_start = match super::properties::header(text) {
        super::properties::Header::Valid { end, .. } => end,
        _ => 0,
    };

    // 1. 识别未闭合的顶层代码围栏，并在空行后的首条非空行处切断，同时收集已闭合围栏区间。
    let mut closed_fences: Vec<Range<usize>> = Vec::new();
    let mut fence_cuts: Vec<(usize, usize, Option<Range<usize>>, usize)> = Vec::new();
    let mut pos = scan_start;

    'outer: while pos < text.len() {
        let line_len = text[pos..].find('\n').map_or(text.len() - pos, |n| n + 1);
        let line_start = pos;
        let line_end = pos + line_len;
        let line = &text[line_start..line_end];
        pos = line_end;

        let Some((mark, open_len, _)) = parse_fence_open(line) else {
            continue;
        };

        let opener_end = line_content_end(text, line_start, line_end);
        let mut saw_blank = false;
        let mut last_body_end: Option<usize> = None;
        let mut first_break: Option<(Option<usize>, usize)> = None;
        let mut inner = line_end;

        while inner < text.len() {
            let next_len = text[inner..]
                .find('\n')
                .map_or(text.len() - inner, |n| n + 1);
            let next_start = inner;
            let next_end = inner + next_len;
            let inner_line = &text[next_start..next_end];
            inner = next_end;

            if is_fence_close(inner_line, mark, open_len) {
                closed_fences.push(line_start..next_end);
                pos = next_end;
                continue 'outer;
            }
            if is_blank(inner_line) {
                saw_blank = true;
            } else {
                if saw_blank && first_break.is_none() {
                    first_break = Some((last_body_end, next_start));
                }
                if !saw_blank {
                    last_body_end = Some(line_content_end(text, next_start, next_end));
                }
            }
        }

        // 到文件尾仍未闭合：仅当空行后仍有非空内容时进行中间态隔离；
        // 若末尾只是无后续内容的未闭合围栏，保留给块级解析与围栏工具一致。
        if let Some((body_end, tail_start)) = first_break {
            match body_end {
                None => fence_cuts.push((
                    line_start,
                    line_start,
                    Some(line_start..opener_end),
                    tail_start,
                )),
                Some(cut_at) => fence_cuts.push((line_start, cut_at, None, tail_start)),
            }
            pos = tail_start;
            continue 'outer;
        }
        closed_fences.push(line_start..text.len());
        break;
    }

    // 2. 识别未落在闭合/已隔离围栏内部、且后方隔空行又出现另一处 `$$` 的未配对独立 `$$` 行。
    let mut dollars: Vec<(usize, usize, usize)> = Vec::new();
    let in_isolated_or_closed = |at: usize| {
        closed_fences.iter().any(|r| r.contains(&at))
            || fence_cuts
                .iter()
                .any(|&(fence_start, _, _, tail)| (fence_start..tail).contains(&at))
    };
    if text.contains("$$") {
        let mut p = scan_start;
        while p < text.len() {
            let len = text[p..].find('\n').map_or(text.len() - p, |n| n + 1);
            let end = p + len;
            let line = &text[p..end];
            if !in_isolated_or_closed(p) && is_standalone_dollar(line) {
                dollars.push((p, line_content_end(text, p, end), end));
            }
            p = end;
        }
    }

    let mut literal_ranges: Vec<(Range<usize>, usize)> = Vec::new();
    let mut k = 0;
    while k < dollars.len() {
        let (d_start, d_content_end, d_end) = dollars[k];
        if k + 1 >= dollars.len() {
            break;
        }
        let next_start = dollars[k + 1].0;
        let between = &text[d_end..next_start];
        let has_blank = between.split_inclusive('\n').any(is_blank);
        let has_non_blank = between.split_inclusive('\n').any(|l| !is_blank(l));
        if has_blank && has_non_blank {
            let mut next_non_blank = d_end;
            while next_non_blank < next_start {
                let len = text[next_non_blank..]
                    .find('\n')
                    .map_or(next_start - next_non_blank, |n| n + 1);
                let line_end = next_non_blank + len;
                if !is_blank(&text[next_non_blank..line_end]) {
                    break;
                }
                next_non_blank = line_end;
            }
            literal_ranges.push((d_start..d_content_end, next_non_blank));
            k += 1;
        } else {
            k += 2;
        }
    }

    if fence_cuts.is_empty() && literal_ranges.is_empty() {
        return None;
    }

    // 3. 将所有切断点（`Parse` 边界与 `Literal` 隔离段）按顺序拼出互不重叠的 `Chunk` 列表。
    #[derive(Clone)]
    struct Cut {
        parse_end: usize,
        literal: Option<Range<usize>>,
        next_parse_start: usize,
    }
    let mut cuts: Vec<Cut> = Vec::with_capacity(fence_cuts.len() + literal_ranges.len());
    for (_, cut_at, lit, tail) in fence_cuts {
        cuts.push(Cut {
            parse_end: cut_at,
            literal: lit,
            next_parse_start: tail,
        });
    }
    for (lit, tail) in literal_ranges {
        let start = lit.start;
        cuts.push(Cut {
            parse_end: start,
            literal: Some(lit),
            next_parse_start: tail,
        });
    }
    cuts.sort_unstable_by_key(|c| c.parse_end);

    let mut chunks = Vec::new();
    let mut cursor = 0usize;
    for cut in cuts {
        if cut.parse_end > cursor {
            chunks.push(Chunk::Parse(cursor..cut.parse_end));
        } else if cut.parse_end < cursor {
            continue;
        }
        if let Some(lit) = cut.literal {
            chunks.push(Chunk::Literal(lit));
        }
        cursor = cut.next_parse_start.max(cursor);
    }
    if cursor < text.len() {
        chunks.push(Chunk::Parse(cursor..text.len()));
    }
    Some(chunks)
}

#[cfg(test)]
mod tests {
    use super::super::{Block, parse};
    use super::*;

    #[test]
    fn unclosed_fence_before_blank_line_does_not_swallow_following_blocks() {
        let doc = "前段\n\n```rust\n\n## 后文标题\n\n后续段落。\n";
        let md = parse(doc);
        assert!(matches!(md.blocks.first(), Some(Block::Paragraph(_))));
        assert!(
            md.blocks
                .iter()
                .any(|b| matches!(b, Block::Heading(2, inline) if inline.text == "后文标题")),
            "trailing heading should remain parsed: {:?}",
            md.blocks
        );
        assert!(
            md.blocks
                .iter()
                .any(|b| matches!(b, Block::Paragraph(inline) if inline.text == "后续段落。")),
            "trailing paragraph should remain parsed: {:?}",
            md.blocks
        );
    }

    #[test]
    fn unclosed_fence_with_body_lines_truncates_at_blank_line() {
        let doc = "```rust\nlet x = 1;\n\n后文内容。\n";
        let md = parse(doc);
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
    fn unclosed_dollar_fence_before_later_math_block_does_not_swallow_prose() {
        let doc = "$$\n\n普通段落。\n\n$$\nx^2\n$$\n";
        let md = parse(doc);
        assert_eq!(md.blocks.len(), 3, "blocks={:?}", md.blocks);
        assert!(matches!(&md.blocks[0], Block::Paragraph(i) if i.text == "$$"));
        assert!(matches!(&md.blocks[1], Block::Paragraph(i) if i.text == "普通段落。"));
        assert!(matches!(&md.blocks[2], Block::Math(tex, _) if tex == "x^2"));
    }

    #[test]
    fn valid_closed_fences_and_empty_dollar_blocks_stay_untouched() {
        assert!(split_transient_chunks("普通\n\n$$\n\n$$").is_none());
        assert!(split_transient_chunks("```rust\nlet x = 1;\n\nlet y = 2;\n```").is_none());
        assert!(split_transient_chunks("```rust\ncode").is_none());
    }
}
