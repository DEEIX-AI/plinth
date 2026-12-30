//! `CommonMark` section 4.5 allows trailing tabs on a closing fence. The block scanner in
//! pulldown-cmark 0.13.6 only skips ASCII spaces there. Keep byte positions stable
//! and let the scanner itself check container depth, indentation and fence length.

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

pub(super) fn normalized(source: &str, options: Options) -> Option<String> {
    if !source.contains('\t') || !(source.contains("```") || source.contains("~~~")) {
        return None;
    }
    // Each candidate is a whitespace suffix, never an entire code line.
    let mut candidates = Vec::new();
    let mut at = 0;
    for line in crate::source_map::lines_inclusive(source) {
        let body = line.trim_end_matches(['\r', '\n']);
        let head = body.trim_end_matches([' ', '\t']);
        if (head.ends_with("```") || head.ends_with("~~~")) && body[head.len()..].contains('\t') {
            candidates.push((at, at + head.len()..at + body.len(), false));
        }
        at += line.len();
    }
    if candidates.is_empty() {
        return None;
    }
    let mut masked = source.to_owned();
    for (_, span, _) in &candidates {
        masked.replace_range(span.clone(), &" ".repeat(span.len()));
    }
    // An unclosed block can end at EOF with exactly the same byte offset.
    // A real close is on a later line and is never part of a text event.
    let mut fenced = None;
    for (event, range) in Parser::new_ext(&masked, options).into_offset_iter() {
        match event {
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(_))) => {
                fenced = Some((range.start, range.start));
            }
            Event::Text(_) => {
                if let Some((_, end)) = &mut fenced {
                    *end = range.end;
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some((open, last)) = fenced.take()
                    && let Ok(index) =
                        candidates.binary_search_by_key(&range.end, |(_, s, _)| s.end)
                {
                    let (line, _, closed) = &mut candidates[index];
                    *closed = open < *line && last <= *line;
                }
            }
            _ => {}
        }
    }
    let mut changed = false;
    for (_, span, closed) in candidates {
        if closed {
            changed = true;
        } else {
            masked.replace_range(span.clone(), &source[span]);
        }
    }
    changed.then_some(masked)
}
