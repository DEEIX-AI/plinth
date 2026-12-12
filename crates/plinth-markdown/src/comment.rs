//! Markdown 行内注释语法（`%%注释%%`）：在渲染与预览中隐藏成对 `%%…%%` 及其内部注释内容，
//! 源码与实时编辑触及该段时保留原文不变。

use std::ops::Range;

use super::mark::{escaped, strip_spans};
use super::{Inline, Style};

/// 把 `inline` 里的 `%%注释%%` 整段剥除，保留周围文字样式和精确的源码偏移映射。
pub(super) fn apply(inline: &mut Inline, source: &str) {
    if !inline.text.contains('%') {
        return;
    }
    let styles: Vec<(Range<usize>, Style)> = inline.runs().collect();
    let inside = |at| {
        let Some((range, style)) = styles.iter().find(|(range, _)| range.contains(&at)) else {
            return false;
        };
        let address = (style.link as usize)
            .checked_sub(1)
            .and_then(|k| inline.links.get(k));
        let in_source = inline
            .map
            .source(at)
            .is_some_and(|s| source.as_bytes().get(s..s + 2) == Some(b"%%") && !escaped(source, s));
        style.has(Style::CODE)
            || style.has(Style::MATH)
            || address.is_some_and(|url| url.contains(&inline.text[range.clone()]))
            || !in_source
    };

    let drops = pairs(&inline.text, inside);
    if !drops.is_empty() {
        strip_spans(inline, &drops, None);
    }
}

/// 返回 `text` 中按先后成对出现的 `%%…%%` 字节范围列表。
pub(super) fn pairs(text: &str, inside: impl Fn(usize) -> bool) -> Vec<Range<usize>> {
    let bytes = text.as_bytes();
    let mut marks = Vec::new();
    let mut i = 0;
    while i + 1 < bytes.len() {
        if bytes[i] == b'%' && bytes[i + 1] == b'%' && !inside(i) {
            marks.push(i);
            i += 2;
        } else {
            i += 1;
        }
    }
    let mut out = Vec::new();
    let mut k = 0;
    while k + 1 < marks.len() {
        out.push(marks[k]..marks[k + 1] + 2);
        k += 2;
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::{ParseOptions, parse_with_options};

    #[test]
    fn inline_comments_hide_content_when_enabled_and_keep_literal_when_disabled() {
        let md = "正文%%隐藏注释%%继续 `%%code%%`";
        let on = parse_with_options(md, ParseOptions::default());
        let crate::Block::Paragraph(inline) = &on.blocks[0] else {
            panic!("expected paragraph");
        };
        assert_eq!(inline.text, "正文继续 %%code%%");

        let off = parse_with_options(
            md,
            ParseOptions {
                comments: false,
                ..ParseOptions::default()
            },
        );
        let crate::Block::Paragraph(inline_off) = &off.blocks[0] else {
            panic!("expected paragraph");
        };
        assert_eq!(inline_off.text, "正文%%隐藏注释%%继续 %%code%%");
    }

    #[test]
    fn escaped_or_unclosed_percent_markers_stay_visible() {
        let escaped_only = r"比例 50\% 与 \%%保留%% 文本";
        let on = parse_with_options(escaped_only, ParseOptions::default());
        let crate::Block::Paragraph(inline) = &on.blocks[0] else {
            panic!("expected paragraph");
        };
        assert!(inline.text.contains("%%保留%%"));

        let unclosed = "前缀 %%未闭合";
        let on_unclosed = parse_with_options(unclosed, ParseOptions::default());
        let crate::Block::Paragraph(inline2) = &on_unclosed.blocks[0] else {
            panic!("expected paragraph");
        };
        assert!(inline2.text.contains("%%未闭合"));
    }
}
