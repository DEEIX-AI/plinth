//! Only a top-level contents marker needs a look ahead. Use the native list
//! hierarchy and send its links through each reader's normal navigation policy.
use super::super::{escape_html_attr, escape_html_text};
use plinth_markdown::slug;
use pulldown_cmark::{Event, LinkType, Tag, TagEnd};
use std::collections::HashMap;
use std::fmt::Write;
use std::ops::Range;

/// A top-level heading with its deduplicated anchor ID.
pub(in crate::export) struct HeadingEntry {
    pub level: u8,
    pub text: String,
    pub id: String,
}

/// Assign deduplicated anchor IDs to top-level headings and return them in
/// document order. Existing non-empty heading IDs are preserved and reserved.
pub(in crate::export) fn assign_headings(events: &mut [Event<'_>]) -> Vec<HeadingEntry> {
    let positions = collect_headings(events);
    assign_heading_ids(events, positions)
}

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
                        let name = heading_text(body);
                        if !name.is_empty() {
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
    let entries = assign_heading_ids(&mut events, headings);
    let mut list = Vec::new();
    append_events(&mut list, &entries);
    substitute(events, markers, &list)
}

/// Render headings as a nested HTML `<ul>` list with escaped links and labels.
pub(in crate::export) fn render_toc_list(headings: &[HeadingEntry]) -> String {
    let mut out = String::new();
    append_html(&mut out, headings);
    out
}

fn collect_headings(events: &[Event<'_>]) -> Vec<(usize, u8, String)> {
    let mut depth = 0usize;
    let mut start = 0;
    let mut headings = Vec::new();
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
                if let TagEnd::Heading(level) = end {
                    let name = heading_text(&events[start + 1..i]);
                    if !name.is_empty() {
                        headings.push((start, *level as u8, name));
                    }
                }
            }
            _ => {}
        }
    }
    headings
}

fn heading_text(body: &[Event<'_>]) -> String {
    let mut name = String::new();
    for event in body {
        match event {
            Event::Text(s) | Event::Code(s) | Event::InlineMath(s) | Event::DisplayMath(s) => {
                name.push_str(s);
            }
            Event::SoftBreak | Event::HardBreak => name.push(' '),
            _ => {}
        }
    }
    name.trim().to_owned()
}

fn assign_heading_ids(
    events: &mut [Event<'_>],
    headings: Vec<(usize, u8, String)>,
) -> Vec<HeadingEntry> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut entries = Vec::with_capacity(headings.len());
    for (idx, level, text) in headings {
        let assigned = match &mut events[idx] {
            Event::Start(Tag::Heading { id, .. }) => {
                if let Some(existing) = id.as_deref().filter(|s| !s.is_empty()) {
                    let owned = existing.to_owned();
                    *seen.entry(owned.clone()).or_insert(0) += 1;
                    owned
                } else {
                    let unique = unique_slug(&text, &mut seen);
                    *id = Some(unique.clone().into());
                    unique
                }
            }
            _ => unique_slug(&text, &mut seen),
        };
        entries.push(HeadingEntry {
            level,
            text,
            id: assigned,
        });
    }
    entries
}

fn unique_slug(text: &str, seen: &mut HashMap<String, usize>) -> String {
    let raw = slug(text);
    let base = if raw.is_empty() {
        "section".to_owned()
    } else {
        raw
    };
    let current = {
        let count = seen.entry(base.clone()).or_insert(0);
        let value = *count;
        *count += 1;
        value
    };
    if current == 0 {
        base
    } else {
        let mut suffix = current;
        let mut candidate = format!("{base}-{suffix}");
        while seen.contains_key(&candidate) {
            suffix += 1;
            candidate = format!("{base}-{suffix}");
        }
        seen.insert(base, suffix + 1);
        seen.insert(candidate.clone(), 1);
        candidate
    }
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

fn append_events(out: &mut Vec<Event<'_>>, headings: &[HeadingEntry]) {
    out.push(Event::Start(Tag::List(None)));
    let mut i = 0;
    while i < headings.len() {
        let entry = &headings[i];
        let end = headings[i + 1..]
            .iter()
            .position(|h| h.level <= entry.level)
            .map_or(headings.len(), |k| i + 1 + k);
        out.push(Event::Start(Tag::Item));
        out.push(Event::Start(Tag::Link {
            link_type: LinkType::Inline,
            dest_url: format!("#{}", entry.id).into(),
            title: "".into(),
            id: "".into(),
        }));
        out.push(Event::Text(entry.text.clone().into()));
        out.push(Event::End(TagEnd::Link));
        if end > i + 1 {
            append_events(out, &headings[i + 1..end]);
        }
        out.push(Event::End(TagEnd::Item));
        i = end;
    }
    out.push(Event::End(TagEnd::List(false)));
}

fn append_html(out: &mut String, headings: &[HeadingEntry]) {
    if headings.is_empty() {
        return;
    }
    out.push_str("<ul>\n");
    let mut i = 0;
    while i < headings.len() {
        let entry = &headings[i];
        let end = headings[i + 1..]
            .iter()
            .position(|h| h.level <= entry.level)
            .map_or(headings.len(), |k| i + 1 + k);
        let cls = if entry.level == 1 {
            " class=\"toc-h1\""
        } else {
            ""
        };
        let _ = write!(
            out,
            "<li{cls}><a href=\"#{}\">{}</a>",
            escape_html_attr(&entry.id),
            escape_html_text(&entry.text)
        );
        if end > i + 1 {
            out.push('\n');
            append_html(out, &headings[i + 1..end]);
        }
        out.push_str("</li>\n");
        i = end;
    }
    out.push_str("</ul>\n");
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
