//! 中日韩标点/括号紧邻强调标记（`**中文（括号）**后续`）的解析兼容。
//!
//! `CommonMark` 规则中，标点一侧紧邻非空白非标点字符时（如 `）` 后紧接 `后续`）不视为合法
//! 左/右定界符；当定界符前后涉及中日韩字符或全角标点时，此处在解析后补充识别并剥离标记，
//! 与高亮语法（[`super::mark`]）保持同一套原文映射与显隐机制。

use std::ops::Range;

use super::{Inline, Run, SourceMap, Style};

/// 一对强调定界符及其对应的样式标志。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Span {
    /// 左定界符在文字中的字节范围。
    pub open: Range<usize>,
    /// 右定界符在文字中的字节范围。
    pub close: Range<usize>,
    /// 需要附加到内部文字上的 [`Style`] 位掩码。
    pub flags: u16,
}

#[derive(Clone, Copy)]
struct Delim {
    start: usize,
    len: usize,
    ch: u8,
    std_left: bool,
    std_right: bool,
    cjk_left: bool,
    cjk_right: bool,
}

/// 是否为常见中日韩/全角标点（用于定界符贴边判定）。
fn is_cjk_punct(c: char) -> bool {
    matches!(
        c as u32,
        0x3000..=0x303F
            | 0xFE10..=0xFE1F
            | 0xFE30..=0xFE6F
            | 0xFF01..=0xFF0F
            | 0xFF1A..=0xFF20
            | 0xFF3B..=0xFF40
            | 0xFF5B..=0xFF65
    ) || matches!(c, '‘' | '’' | '“' | '”' | '—' | '…' | '·')
}

fn is_unicode_punct(c: char) -> bool {
    c.is_ascii_punctuation() || is_cjk_punct(c)
}

fn standard_left_flanking(before: Option<char>, after: Option<char>) -> bool {
    after.is_some_and(|a| !a.is_whitespace())
        && (after.is_some_and(|a| !is_unicode_punct(a))
            || before.is_none_or(|b| b.is_whitespace() || is_unicode_punct(b)))
}

fn standard_right_flanking(before: Option<char>, after: Option<char>) -> bool {
    before.is_some_and(|b| !b.is_whitespace())
        && (before.is_some_and(|b| !is_unicode_punct(b))
            || after.is_none_or(|a| a.is_whitespace() || is_unicode_punct(a)))
}

fn cjk_left_flanking(before: Option<char>, after: Option<char>) -> bool {
    after.is_some_and(|a| !a.is_whitespace())
        && (standard_left_flanking(before, after)
            || (after.is_some_and(is_unicode_punct)
                && (before.is_some_and(super::is_cjk) || after.is_some_and(is_cjk_punct))))
}

fn cjk_right_flanking(before: Option<char>, after: Option<char>) -> bool {
    before.is_some_and(|b| !b.is_whitespace())
        && (standard_right_flanking(before, after)
            || (before.is_some_and(is_unicode_punct)
                && (after.is_some_and(super::is_cjk) || before.is_some_and(is_cjk_punct))))
}

fn flags_for(ch: u8, len: usize) -> Option<u16> {
    match (ch, len) {
        (b'*', 1) => Some(Style::EMPHASIS),
        (b'*', 2) => Some(Style::STRONG),
        (b'*', 3) => Some(Style::STRONG | Style::EMPHASIS),
        (b'~', 2) => Some(Style::STRIKE),
        _ => None,
    }
}

/// 返回 `text` 中需要补充识别的强调/删除线定界符配对，按先后排列。
///
/// 至少有一端触发了中日韩标点兼容规则（即并非两边都已满足标准 `CommonMark` 定界规则），
/// 以免重复处理已由 `pulldown-cmark` 识别的普通定界符。
pub(super) fn pairs(text: &str, inside: impl Fn(usize) -> bool) -> Vec<Span> {
    if !text.contains('*') && !text.contains('~') {
        return Vec::new();
    }
    let bytes = text.as_bytes();
    let mut delims = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let ch = bytes[i];
        if (ch == b'*' || ch == b'~') && !inside(i) {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j] == ch && !inside(j) {
                j += 1;
            }
            let len = j - i;
            if flags_for(ch, len).is_some() {
                let before = text[..i].chars().next_back();
                let after = text[j..].chars().next();
                delims.push(Delim {
                    start: i,
                    len,
                    ch,
                    std_left: standard_left_flanking(before, after),
                    std_right: standard_right_flanking(before, after),
                    cjk_left: cjk_left_flanking(before, after),
                    cjk_right: cjk_right_flanking(before, after),
                });
            }
            i = j;
        } else {
            i += 1;
        }
    }

    let mut stack: Vec<Delim> = Vec::new();
    let mut out = Vec::new();
    for delim in delims {
        if delim.cjk_right
            && let Some(pos) = stack
                .iter()
                .rposition(|open| open.ch == delim.ch && open.len == delim.len)
        {
            let open = stack[pos];
            let content = &text[open.start + open.len..delim.start];
            if !content.is_empty() {
                stack.truncate(pos);
                if (!open.std_left || !delim.std_right)
                    && let Some(flags) = flags_for(delim.ch, delim.len)
                {
                    out.push(Span {
                        open: open.start..open.start + open.len,
                        close: delim.start..delim.start + delim.len,
                        flags,
                    });
                }
                continue;
            }
        }
        if delim.cjk_left {
            stack.push(delim);
        }
    }
    out.sort_unstable_by_key(|s| s.open.start);
    out
}

/// 把 `inline` 中因中日韩标点紧邻而未被标准解析器识别的 `*`/`**`/`***`/`~~` 转为对应样式并剥离标记。
pub(super) fn apply(inline: &mut Inline, source: &str) {
    if !inline.text.contains('*') && !inline.text.contains('~') {
        return;
    }
    let styles: Vec<(Range<usize>, Style)> = inline.runs().collect();
    let link_at = |at: usize| {
        styles
            .iter()
            .find(|(range, _)| range.contains(&at))
            .map_or(0, |(_, s)| s.link)
    };
    let literal = |at: usize| {
        let Some((range, style)) = styles.iter().find(|(range, _)| range.contains(&at)) else {
            return false;
        };
        let address = (style.link as usize)
            .checked_sub(1)
            .and_then(|k| inline.links.get(k));
        style.has(Style::CODE)
            || style.has(Style::MATH)
            || address.is_some_and(|url| url.contains(&inline.text[range.clone()]))
            || !in_source(inline, source, at)
    };
    let mut found = pairs(&inline.text, literal);
    found.retain(|span| {
        link_at(span.open.start) == link_at(span.close.start)
            && span_in_source(inline, source, &span.open)
            && span_in_source(inline, source, &span.close)
    });
    if found.is_empty() {
        return;
    }

    // `pairs` 允许嵌套（外层 `*` 包住内层 `**`），所有定界符范围互不重叠，按起点排序后即可切片保留。
    let mut removed: Vec<Range<usize>> = found
        .iter()
        .flat_map(|s| [s.open.clone(), s.close.clone()])
        .collect();
    removed.sort_unstable_by_key(|r| r.start);

    let mut keep = Vec::with_capacity(removed.len() + 1);
    let mut at = 0;
    for range in &removed {
        if at < range.start {
            keep.push(at..range.start);
        }
        at = range.end;
    }
    if at < inline.text.len() {
        keep.push(at..inline.text.len());
    }

    let old = std::mem::take(&mut inline.text);
    let mut text = String::with_capacity(old.len());
    for range in &keep {
        text.push_str(&old[range.clone()]);
    }

    let mut runs: Vec<Run> = Vec::with_capacity(styles.len() + found.len() * 2);
    let mut end = 0;
    for piece in &keep {
        let mut start = piece.start;
        for (range, style) in &styles {
            let (from, to) = (start.max(range.start), piece.end.min(range.end));
            if from >= to {
                continue;
            }
            let mut style = *style;
            for span in &found {
                if span.open.end <= from && to <= span.close.start {
                    style.flags |= span.flags;
                }
            }
            end += to - from;
            match runs.last_mut() {
                Some(last) if last.style == style => last.end = end,
                _ => runs.push(Run { end, style }),
            }
            start = to;
            if start >= piece.end {
                break;
            }
        }
    }

    let shift = |at: usize| {
        let cut: usize = removed
            .iter()
            .filter(|range| range.start < at)
            .map(|range| range.end.min(at) - range.start)
            .sum();
        at - cut
    };
    let mut map = SourceMap::default();
    for (from, src, len) in inline.map.iter_spans() {
        let to = from + len;
        if from == to {
            map.push(shift(from), src, 0);
            continue;
        }
        for piece in &keep {
            let (start, end) = (from.max(piece.start), to.min(piece.end));
            if start >= end {
                continue;
            }
            map.push(shift(start), src + (start - from), end - start);
        }
    }

    inline.text = text;
    inline.runs = runs;
    inline.map = map;
}

fn in_source(inline: &Inline, source: &str, at: usize) -> bool {
    let Some(start) = inline.map.source(at) else {
        return false;
    };
    !super::mark::escaped(source, start)
}

fn span_in_source(inline: &Inline, source: &str, range: &Range<usize>) -> bool {
    let Some(start) = inline.map.source(range.start) else {
        return false;
    };
    let len = range.len();
    let Some(raw) = source.as_bytes().get(start..start + len) else {
        return false;
    };
    raw == inline.text[range.clone()].as_bytes() && !super::mark::escaped(source, start)
}

#[cfg(test)]
mod tests {
    use super::super::{Block, clipboard, parse, reveal};

    fn runs_of(doc: &str) -> Vec<(String, u16)> {
        let md = parse(doc);
        let [Block::Paragraph(inline)] = md.blocks.as_slice() else {
            panic!("expected paragraph for {doc:?}: {:?}", md.blocks);
        };
        inline
            .runs()
            .map(|(r, s)| (inline.text[r].to_owned(), s.flags))
            .collect()
    }

    #[test]
    fn cjk_punct_adjacent_emphasis_and_strike_parse_cleanly() {
        use super::Style;

        assert_eq!(
            runs_of("**中文（括号）**后续"),
            vec![("中文（括号）".into(), Style::STRONG), ("后续".into(), 0),]
        );
        assert_eq!(
            runs_of("前缀**（括号）中文**"),
            vec![("前缀".into(), 0), ("（括号）中文".into(), Style::STRONG),]
        );
        assert_eq!(
            runs_of("前缀**（括号）**后续"),
            vec![
                ("前缀".into(), 0),
                ("（括号）".into(), Style::STRONG),
                ("后续".into(), 0),
            ]
        );
        assert_eq!(
            runs_of("*中文（括号）*后续"),
            vec![("中文（括号）".into(), Style::EMPHASIS), ("后续".into(), 0),]
        );
        assert_eq!(
            runs_of("***中文（括号）***后续"),
            vec![
                ("中文（括号）".into(), Style::STRONG | Style::EMPHASIS),
                ("后续".into(), 0),
            ]
        );
        assert_eq!(
            runs_of("~~中文（括号）~~后续"),
            vec![("中文（括号）".into(), Style::STRIKE), ("后续".into(), 0),]
        );
        assert_eq!(
            runs_of("**中文(括号)**后续"),
            vec![("中文(括号)".into(), Style::STRONG), ("后续".into(), 0),]
        );
    }

    #[test]
    fn escaped_and_inline_code_delimiters_stay_literal() {
        use super::Style;

        let escaped = runs_of(r"\*\*中文（括号）\*\*后续");
        assert!(escaped.iter().all(|(_, flags)| *flags == 0));

        assert_eq!(
            runs_of("`**中文（括号）**`后续"),
            vec![("**中文（括号）**".into(), Style::CODE), ("后续".into(), 0),]
        );
    }

    #[test]
    fn cjk_punct_emphasis_reveals_and_expands_markers() {
        let src = "**中文（括号）**后续";
        let at = src.find("括号").unwrap();
        let hidden = reveal::reveal(src, Some(src.len()), None, false);
        let Block::Paragraph(hidden_inline) = hidden else {
            panic!("expected paragraph");
        };
        assert_eq!(hidden_inline.text, "中文（括号）后续");

        let shown = reveal::reveal(src, Some(at), None, false);
        let Block::Paragraph(shown_inline) = shown else {
            panic!("expected paragraph");
        };
        assert_eq!(shown_inline.text, "**中文（括号）**后续");

        let vis_end = src.find("后续").unwrap() - "**".len();
        let vis_start = "**".len();
        assert_eq!(
            &src[clipboard::include_markers(src, vis_start..vis_end)],
            "**中文（括号）**"
        );
    }
}
