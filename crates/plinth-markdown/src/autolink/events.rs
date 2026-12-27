//! 导出正文需要和实时预览指向同一地址。只在普通文本事件中补链接，
//! 任何文件和剪贴板写出仍由各自的资源策略处理。
use super::{candidate, next_link, trim_decoded_entity};
use crate::{ParseOptions, SourceMap, body_events_with};
use pulldown_cmark::{Event, LinkType, Tag, TagEnd, TextMergeWithOffset};
use std::ops::Range;

/// 产生带自动链接的正文事件，供网页导出和便携富文本共用。
/// 传入的正文应当已剥离属性头，原始 HTML 和链接仍需调用者自行处理。
pub fn linked_body_events(source: &str, options: ParseOptions) -> impl Iterator<Item = Event<'_>> {
    let enabled = options.effective().autolink;
    let mut parser = TextMergeWithOffset::new(body_events_with(source, options));
    let mut pending = Vec::new().into_iter();
    let mut protected = 0usize;
    let mut html_link = false;
    std::iter::from_fn(move || {
        if let Some(part) = pending.next() {
            return Some(part);
        }
        let (mut event, span) = parser.next()?;
        match &mut event {
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                ..
            }) => {
                protected += 1;
                // 普通 HTML 写出器会自动补 mailto，便携富文本不会。
                // 在事件层还原实际地址，并统一标为已有完整目标的链接。
                if *link_type == LinkType::Email {
                    *dest_url = format!("mailto:{dest_url}").into();
                    *link_type = LinkType::Autolink;
                }
            }
            Event::Start(Tag::Image { .. } | Tag::CodeBlock(_) | Tag::HtmlBlock) => protected += 1,
            Event::End(TagEnd::Link | TagEnd::Image | TagEnd::CodeBlock | TagEnd::HtmlBlock) => {
                protected = protected.saturating_sub(1);
            }
            Event::InlineHtml(raw) => {
                let tag = raw.trim_start_matches('<');
                let name = tag
                    .trim_start_matches('/')
                    .split([' ', '\n', '\t', '\r', '>', '/'])
                    .next()
                    .unwrap_or_default();
                if name.eq_ignore_ascii_case("a") {
                    html_link = !tag.starts_with('/') && !tag.ends_with("/>");
                }
            }
            Event::Text(text) if enabled && protected == 0 && !html_link && candidate(text) => {
                if let Some(parts) = split_links(text, source, span) {
                    pending = parts.into_iter();
                    return pending.next();
                }
            }
            _ => {}
        }
        Some(event)
    })
}

fn split_links<'a>(text: &str, source: &str, span: Range<usize>) -> Option<Vec<Event<'a>>> {
    let mut found = next_link(text, 0, text.len())?;
    let mut map = SourceMap::default();
    if source.get(span.clone()) != Some(text) {
        let mut cursor = span.start;
        crate::source_map::locate(&mut map, 0, text, source, &mut cursor, span.end);
    }
    let mut parts = Vec::new();
    let mut cursor = 0;
    let literal = |s: &str| Event::Text(s.to_owned().into());
    loop {
        let (from, end, kind) = found;
        let to = trim_decoded_entity(text, from, end, source, &map);
        if from > cursor {
            parts.push(literal(&text[cursor..from]));
        }
        let label = &text[from..to];
        parts.push(Event::Start(Tag::Link {
            link_type: LinkType::Autolink,
            dest_url: kind.destination(label).into(),
            title: "".into(),
            id: "".into(),
        }));
        parts.push(literal(label));
        parts.push(Event::End(TagEnd::Link));
        cursor = to;
        let Some(next) = next_link(text, cursor, text.len()) else {
            break;
        };
        found = next;
    }
    if cursor < text.len() {
        parts.push(literal(&text[cursor..]));
    }
    Some(parts)
}
