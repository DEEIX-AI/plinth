//! Only a top-level contents marker needs a look ahead. Use the native list
//! hierarchy and send its links through each reader's normal navigation policy.
use plinth_markdown::{Block, Item, contents_items, slug};
use pulldown_cmark::{Event, LinkType, Tag, TagEnd};
use std::ops::Range;

pub(super) fn expand<'a>(mut events: Vec<Event<'a>>) -> Vec<Event<'a>> {
    let mut depth = 0usize;
    let mut start = 0;
    let mut headings = Vec::new();
    let mut markers = Vec::new();
    for (i, event) in events.iter().enumerate() {
        match event {
            Event::Start(_) => {
                if depth == 0 {
                    start = i;
                }
                depth += 1;
            }
            Event::End(end) => {
                depth = depth.saturating_sub(1);
                if depth != 0 {
                    continue;
                }
                let body = &events[start + 1..i];
                match end {
                    TagEnd::Heading(level) => {
                        let name: String = body
                            .iter()
                            .filter_map(|event| match event {
                                Event::Text(s) | Event::Code(s) | Event::InlineMath(s) => {
                                    Some(s.as_ref())
                                }
                                _ => None,
                            })
                            .collect();
                        if !name.trim().is_empty() {
                            headings.push((start, *level as u8, name));
                        }
                    }
                    TagEnd::Paragraph if is_marker(body) => markers.push(start..i + 1),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    if markers.is_empty() || headings.is_empty() {
        return events;
    }
    // Repeated markers must not multiply a large document without bound.
    let bytes: usize = headings.iter().map(|(_, _, name)| name.len()).sum();
    if headings.len().saturating_mul(markers.len()) > 8192
        || bytes.saturating_mul(markers.len()) > 2 * 1024 * 1024
    {
        return events;
    }
    let headings: Vec<_> = headings
        .into_iter()
        .map(|(i, level, text)| {
            if let Event::Start(Tag::Heading { id, .. }) = &mut events[i] {
                *id = Some(slug(&text).into());
            }
            (level, text)
        })
        .collect();
    let mut list = Vec::new();
    append(&mut list, contents_items(&headings));
    substitute(events, markers, &list)
}

fn is_marker(events: &[Event<'_>]) -> bool {
    let mut value = String::new();
    for event in events {
        match event {
            Event::Text(s) => value.push_str(s),
            Event::Start(Tag::Link {
                link_type: LinkType::WikiLink { has_pothole: false },
                ..
            }) => value.push_str("[["),
            Event::End(TagEnd::Link) => value.push_str("]]"),
            _ => return false,
        }
    }
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "[toc]" | "[[toc]]"
    )
}

fn append(out: &mut Vec<Event<'_>>, items: Vec<Item>) {
    out.push(Event::Start(Tag::List(None)));
    for item in items {
        out.push(Event::Start(Tag::Item));
        for block in item.blocks {
            match block {
                Block::List(_, nested) => append(out, nested),
                Block::Paragraph(inline) => {
                    out.push(Event::Start(Tag::Link {
                        link_type: LinkType::Inline,
                        dest_url: inline.links[0].clone().into(),
                        title: "".into(),
                        id: "".into(),
                    }));
                    out.push(Event::Text(inline.text.into()));
                    out.push(Event::End(TagEnd::Link));
                }
                _ => {}
            }
        }
        out.push(Event::End(TagEnd::Item));
    }
    out.push(Event::End(TagEnd::List(false)));
}

fn substitute<'a>(
    events: Vec<Event<'a>>,
    markers: Vec<Range<usize>>,
    list: &[Event<'a>],
) -> Vec<Event<'a>> {
    let mut result = Vec::new();
    let mut events = events.into_iter();
    let mut next = 0;
    for marker in markers {
        result.extend(events.by_ref().take(marker.start - next));
        events.by_ref().nth(marker.len() - 1);
        result.extend_from_slice(list);
        next = marker.end;
    }
    result.extend(events);
    result
}
