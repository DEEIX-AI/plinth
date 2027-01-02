//! Apply document visibility before resolving links or reading image files.
//! Keep offsets for later consumers (including automatic link detection).
use super::{ParseOptions, comment, emoji, mark, math_source};
use pulldown_cmark::{Event, LinkType, Tag, TagEnd};
use std::ops::Range;

type Spanned<'a> = (Event<'a>, Range<usize>);

mod emphasis;

/// Body events for static readers. The caller has already separated front matter.
pub fn body_events_with(text: &str, options: ParseOptions) -> impl Iterator<Item = Spanned<'_>> {
    let options = options.effective();
    let mut events = math_source::body_events_with(text, options).peekable();
    let paired =
        (options.comments && text.contains("%%")) || (options.highlight && text.contains("=="));
    let emphasis = !options.strict_mode && text.contains(['*', '~']) && !text.is_ascii();
    let mut pending = Vec::new().into_iter();
    let mut code = false;
    let mut address = false;
    std::iter::from_fn(move || {
        loop {
            if let Some(next) = pending.next() {
                return Some(next);
            }
            let (event, span) = events.next()?;
            match &event {
                Event::Start(Tag::CodeBlock(_)) => code = true,
                Event::End(TagEnd::CodeBlock) => code = false,
                _ if !code && (paired || emphasis) && inline(&event) => {
                    let mut leaf = vec![(event, span)];
                    while let Some(part) = events.next_if(|(e, _)| inline(e)) {
                        leaf.push(part);
                    }
                    let mut parts = if paired
                        || (options.emoji
                            && leaf
                                .iter()
                                .any(|(ev, _)| matches!(ev, Event::Text(s) if s.contains(':'))))
                    {
                        project(text, leaf, options)
                    } else {
                        leaf
                    };
                    if emphasis {
                        parts = emphasis::expand(text, parts, options.autolink);
                    }
                    pending = parts.into_iter();
                    continue;
                }
                Event::Start(Tag::Link {
                    link_type: LinkType::Autolink | LinkType::Email,
                    ..
                }) => address = true,
                Event::End(TagEnd::Link) => address = false,
                Event::Text(value) if !code && !address && options.emoji && value.contains(':') => {
                    return Some((emoji_text(value.as_ref()), span));
                }
                _ => {}
            }
            return Some((event, span));
        }
    })
}

fn inline(event: &Event<'_>) -> bool {
    let end = match event {
        Event::Start(tag) => tag.to_end(),
        Event::End(end) => *end,
        _ => return !matches!(event, Event::Rule | Event::Html(_)),
    };
    matches!(
        end,
        TagEnd::Emphasis
            | TagEnd::Strong
            | TagEnd::Strikethrough
            | TagEnd::Link
            | TagEnd::Image
            | TagEnd::Superscript
            | TagEnd::Subscript
    )
}

fn emoji_text(value: &str) -> Event<'static> {
    let mut output = String::new();
    emoji::replace(value, 0, &mut output, &mut Vec::new());
    Event::Text(output.into())
}

// One byte per original text byte. Non-text events occupy a single protected
// position, so paired comments can span emphasis, line breaks and images.
fn project<'a>(source: &str, leaf: Vec<Spanned<'a>>, options: ParseOptions) -> Vec<Spanned<'a>> {
    let mut visible = String::new();
    let mut positions = Vec::with_capacity(leaf.len());
    let mut protected = None;
    let mut escape = Vec::new();
    for (event, span) in &leaf {
        let start = visible.len();
        match event {
            Event::Start(
                tag @ Tag::Link {
                    link_type: LinkType::Autolink | LinkType::Email,
                    ..
                },
            ) => protected = Some(tag.to_end()),
            Event::End(tag) if Some(*tag) == protected => protected = None,
            _ => {}
        }
        if let Event::Text(s) = event
            && protected.is_none()
        {
            visible.push_str(s);
            if source.get(span.clone()) == Some(s.as_ref()) {
                if mark::escaped(source, span.start) {
                    escape.push(start);
                }
            } else {
                // Decoded entities cannot introduce delimiters.
                escape.extend(s.match_indices(['%', '=']).map(|(i, _)| start + i));
            }
        } else if matches!(event, Event::SoftBreak | Event::HardBreak) {
            visible.push('\n');
        } else {
            visible.push('\0');
        }
        positions.push(start..visible.len());
    }
    let literal = |i| escape.binary_search(&i).is_ok();
    let hidden = if options.comments {
        comment::pairs(&visible, literal)
    } else {
        vec![]
    };
    let marked = if options.highlight {
        mark::pairs(&visible, literal)
    } else {
        vec![]
    };
    let mut result = Vec::new();
    let mut stack = Vec::new();
    for ((event, span), pos) in leaf.into_iter().zip(positions) {
        let mut cursor = pos.start;
        let mut h = hidden.partition_point(|r| r.end <= cursor);
        let mut m = marked.partition_point(|[_, end]| end.end <= cursor);
        let hide = hidden.get(h).is_some_and(|r| r.contains(&cursor));
        // Keep matching tags paired even if a comment starts within a link.
        match &event {
            Event::Start(_) => stack.push(hide),
            Event::End(_) if stack.pop().unwrap_or(false) => continue,
            Event::End(_) => {
                result.push((event, span));
                continue;
            }
            _ => {}
        }
        let Event::Text(value) = &event else {
            if !hide {
                result.push((event, span));
            }
            continue;
        };
        if pos.len() != value.len() || visible.get(pos.clone()) != Some(value.as_ref()) {
            if !hide {
                result.push((event, span));
            }
            continue;
        }
        while cursor < pos.end {
            if let Some(r) = hidden.get(h)
                && r.contains(&cursor)
            {
                cursor = r.end;
                h += 1;
                continue;
            }
            while marked.get(m).is_some_and(|[_, end]| end.end <= cursor) {
                m += 1;
            }
            let mut end = hidden.get(h).map_or(pos.end, |r| r.start.min(pos.end));
            let mut highlight = false;
            if let Some([open, close]) = marked.get(m) {
                if open.contains(&cursor) || close.contains(&cursor) {
                    cursor += 2;
                    continue;
                }
                if cursor < open.start {
                    end = end.min(open.start);
                } else {
                    highlight = true;
                    end = end.min(close.start);
                }
            }
            let piece = &value[cursor - pos.start..end - pos.start];
            let range = if span.len() == value.len() {
                span.start + cursor - pos.start..span.start + end - pos.start
            } else {
                span.clone()
            };
            if highlight {
                result.push((Event::InlineHtml("<mark>".into()), range.start..range.start));
            }
            let text = if options.emoji && piece.contains(':') {
                emoji_text(piece)
            } else {
                Event::Text(piece.to_string().into())
            };
            result.push((text, range.clone()));
            if highlight {
                result.push((Event::InlineHtml("</mark>".into()), range.end..range.end));
            }
            cursor = end;
        }
    }
    result
}

/// Reduce simple containers to visible content. Rebuild only known tags,
/// without attributes. Raw HTML blocks can be split at line boundaries.
pub fn reading_fragment(raw: &str, container: &mut bool) -> Option<String> {
    let mut rest = raw;
    let mut out = String::new();
    let mut inside = *container;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix('<') {
            let end = super::html::tag_end(after)?;
            let tag = after[..end]
                .trim_end_matches('/')
                .split_whitespace()
                .next()?;
            match tag.to_ascii_lowercase().as_str() {
                "br" => out.push_str("<br>"),
                "mark" => out.push_str("<mark>"),
                "/mark" => out.push_str("</mark>"),
                "div" | "details" | "p" => {
                    inside = true;
                    out.push_str("<br>");
                }
                "/div" | "/details" | "/p" => {
                    inside = false;
                    out.push_str("<br>");
                }
                "summary" => {
                    inside = true;
                    out.push_str("<strong>");
                }
                "/summary" => out.push_str("</strong><br>"),
                _ => return None,
            }
            rest = &after[end + 1..];
        } else {
            let end = rest.find('<').unwrap_or(rest.len());
            let text = &rest[..end];
            if !inside && !text.trim().is_empty() {
                return None;
            }
            let decoded = super::html::decode_entities(text);
            out.push_str(
                &decoded
                    .replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;"),
            );
            rest = &rest[end..];
        }
    }
    *container = inside;
    Some(out)
}
