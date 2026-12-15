//! 补充解析器未识别的紧排上下标（x^2^、H~2~O）。在原文事件上配对，
//! 让预览、揭示、选区和导出使用同一份范围，不再从已经抹掉标记的可见文字猜测。

use pulldown_cmark::{Event, LinkType, Tag, TagEnd};
use std::ops::Range;

type Spanned<'a> = (Event<'a>, Range<usize>);

pub(super) fn expand<'a>(
    source: &'a str,
    events: impl Iterator<Item = Spanned<'a>> + 'a,
    enabled: bool,
) -> impl Iterator<Item = Spanned<'a>> + 'a {
    let enabled = enabled && source.contains(['^', '~']);
    let mut events = events.peekable();
    let mut pending = None;
    let mut literal = None;
    let mut code_depth = 0usize;
    std::iter::from_fn(move || {
        if let Some(event) = pending.as_mut().and_then(Iterator::next) {
            return Some(event);
        }
        let (event, mut range) = events.next()?;
        if !enabled {
            return Some((event, range));
        }
        match &event {
            Event::End(end) if Some(*end) == literal => literal = None,
            _ if literal.is_some() => {}
            Event::Start(
                tag @ (Tag::CodeBlock(_)
                | Tag::MetadataBlock(_)
                | Tag::HtmlBlock
                | Tag::Link {
                    link_type: LinkType::Autolink | LinkType::Email,
                    ..
                }),
            ) => {
                literal = Some(tag.to_end());
            }
            Event::InlineHtml(html) => {
                let name = html
                    .trim_start_matches('<')
                    .split([' ', '\t', '\n', '>'])
                    .next()
                    .unwrap_or_default();
                if ["code", "kbd", "tt", "samp"]
                    .iter()
                    .any(|tag| name.trim_start_matches('/').eq_ignore_ascii_case(tag))
                {
                    if name.starts_with('/') {
                        code_depth = code_depth.saturating_sub(1);
                    } else if !html.ends_with("/>") {
                        code_depth += 1;
                    }
                }
            }
            Event::End(
                TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::TableCell | TagEnd::Item,
            ) => code_depth = 0,
            Event::Text(text)
                if code_depth == 0
                    && !range.is_empty()
                    && source.get(range.clone()) == Some(text.as_ref()) =>
            {
                // 解析器可能把末尾的 ^ 单独发出。只拼接逐字对应、连续的原文，不能跨实体或行内元素。
                while let Some((Event::Text(next), span)) = events.peek()
                    && range.end == span.start
                    && source.get(span.clone()) == Some(next.as_ref())
                {
                    range.end = span.end;
                    events.next();
                }
                return pending.insert(split(source, range)).next();
            }
            _ => {}
        }
        Some((event, range))
    })
}

// 每次只展开一对，长段落无需缓存全部解析事件。
fn split(source: &str, range: Range<usize>) -> impl Iterator<Item = Spanned<'_>> {
    let chunk = move |span: Range<usize>| (Event::Text(source[span.clone()].into()), span);
    let mut from = range.start;
    let end = range.end;
    let mut pairs = pairs(source, range);
    let mut pending = None;
    std::iter::from_fn(move || {
        if let Some(event) = pending.as_mut().and_then(Iterator::next) {
            return Some(event);
        }
        let Some((span, tag)) = pairs.next() else {
            return (from < end).then(|| chunk(std::mem::replace(&mut from, end)..end));
        };
        let prefix = from..span.start;
        from = span.end;
        let close = tag.to_end();
        let events = pending.insert(
            [
                (Event::Start(tag), span.clone()),
                chunk(span.start + 1..span.end - 1),
                (Event::End(close), span),
            ]
            .into_iter(),
        );
        if prefix.is_empty() {
            events.next()
        } else {
            Some(chunk(prefix))
        }
    })
}

fn pairs(source: &str, range: Range<usize>) -> impl Iterator<Item = (Range<usize>, Tag<'_>)> {
    let text = &source[range.clone()];
    let mut open = None;
    let mut url = super::autolink::find(text, 0, text.len());
    text.match_indices(['^', '~'])
        .filter_map(move |(i, marker)| {
            while let Some((_, end)) = url
                && i >= end
            {
                url = super::autolink::find(text, end, text.len());
            }
            let at = range.start + i;
            if url.is_some_and(|(start, _)| i >= start)
                || super::mark::escaped(source, at)
                || text[..i].ends_with(marker)
                || text[i + 1..].starts_with(marker)
            {
                open = None;
                return None;
            }
            if let Some((start, ch)) = open
                && ch == marker
            {
                let body = &text[start + 1..i];
                let tight = text[..start].ends_with(char::is_alphanumeric)
                    || text[i + 1..].starts_with(char::is_alphanumeric);
                if tight && !body.contains(char::is_whitespace) && !body.contains(['[', ']', '`']) {
                    open = None;
                    let tag = if ch == "^" {
                        Tag::Superscript
                    } else {
                        Tag::Subscript
                    };
                    return Some((range.start + start..at + 1, tag));
                }
            }
            open = Some((i, marker));
            None
        })
}
