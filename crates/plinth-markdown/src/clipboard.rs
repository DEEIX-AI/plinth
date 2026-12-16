//! Copy a small Markdown fragment as plain text and portable HTML.

use super::ParseOptions;
use std::ops::Range;

use pulldown_cmark::{Event, Tag, TagEnd, html};

/// Recover boundary markers when a whole formatted span was selected by its visible text.
/// A partial selection does not pull in any unselected words.
pub fn include_markers(line: &str, selection: Range<usize>) -> Range<usize> {
    include_hidden_markers(line, selection, None, ParseOptions::default())
}

// 复制片段与扩展选区须识别同一组行内标签。图片只参与整段扩展。
fn inline_format(end: TagEnd) -> bool {
    matches!(
        end,
        TagEnd::Strong
            | TagEnd::Emphasis
            | TagEnd::Strikethrough
            | TagEnd::Superscript
            | TagEnd::Subscript
            | TagEnd::Link
    )
}

/// Expand a formatted selection while keeping any syntax already shown at the layout caret.
fn maybe_expand_marker(
    result: &mut Range<usize>,
    selection: &Range<usize>,
    revealed_at: Option<usize>,
    syntax: Range<usize>,
    visible: Range<usize>,
) {
    if selection.start <= visible.start
        && selection.end >= visible.end
        && !revealed_at.is_some_and(|at| syntax.start <= at && at <= syntax.end)
    {
        result.start = result.start.min(syntax.start);
        result.end = result.end.max(syntax.end);
    }
}

fn code_visible_range(line: &str, range: Range<usize>) -> Range<usize> {
    let raw = &line[range.clone()];
    let ticks = raw.bytes().take_while(|&b| b == b'`').count();
    if ticks == 0 || raw.len() < ticks * 2 || !raw[raw.len() - ticks..].bytes().all(|b| b == b'`') {
        return range;
    }
    let mut start = range.start + ticks;
    let mut end = range.end - ticks;
    let inner = &line[start..end];
    if inner.len() >= 2
        && inner.starts_with(' ')
        && inner.ends_with(' ')
        && inner.bytes().any(|b| b != b' ')
    {
        start += 1;
        end -= 1;
    }
    start..end
}

fn math_visible_range(line: &str, range: Range<usize>) -> Range<usize> {
    let raw = &line[range.clone()];
    let dollars = raw.bytes().take_while(|&b| b == b'$').count();
    if dollars == 0
        || raw.len() < dollars * 2
        || !raw[raw.len() - dollars..].bytes().all(|b| b == b'$')
    {
        return range;
    }
    (range.start + dollars)..(range.end - dollars)
}

/// 若单行选区完整覆盖了行内样式（粗体、斜体、删除线、上下标、行内代码、行内公式、高亮、链接或图片）的
/// 可见文字，则扩展选区包含其隐藏标记（未在 `revealed_at` 处显露时）。
pub fn include_hidden_markers(
    line: &str,
    selection: Range<usize>,
    revealed_at: Option<usize>,
    options: ParseOptions,
) -> Range<usize> {
    let mut result = selection.clone();
    let mut stack: Vec<(Range<usize>, Option<Range<usize>>)> = Vec::new();
    let mut code_ranges: Vec<Range<usize>> = Vec::new();
    for (event, range) in super::source_events_with(line, options) {
        match event {
            Event::Start(tag)
                if inline_format(tag.to_end()) || matches!(tag, Tag::Image { .. }) =>
            {
                stack.push((range, None));
            }
            Event::End(end) if inline_format(end) || end == TagEnd::Image => {
                if let Some((syntax, Some(visible))) = stack.pop() {
                    maybe_expand_marker(
                        &mut result,
                        &selection,
                        revealed_at,
                        syntax,
                        visible.clone(),
                    );
                    extend_visible(&mut stack, visible);
                }
            }
            Event::Text(_) => {
                extend_visible(&mut stack, range);
            }
            Event::Code(_) => {
                code_ranges.push(range.clone());
                let visible = code_visible_range(line, range.clone());
                maybe_expand_marker(&mut result, &selection, revealed_at, range, visible.clone());
                extend_visible(&mut stack, visible);
            }
            Event::InlineMath(_) => {
                code_ranges.push(range.clone());
                let visible = math_visible_range(line, range.clone());
                maybe_expand_marker(&mut result, &selection, revealed_at, range, visible.clone());
                extend_visible(&mut stack, visible);
            }
            _ => {}
        }
    }
    let current = result.clone();
    let inside = |at| code_ranges.iter().any(|r| r.contains(&at)) || super::mark::escaped(line, at);
    for [open, close] in super::mark::pairs(line, inside) {
        maybe_expand_marker(
            &mut result,
            &current,
            revealed_at,
            open.start..close.end,
            open.end..close.start,
        );
    }
    for span in super::emphasis::pairs(line, inside) {
        maybe_expand_marker(
            &mut result,
            &current,
            revealed_at,
            span.open.start..span.close.end,
            span.open.end..span.close.start,
        );
    }
    result
}

fn extend_visible(stack: &mut [(Range<usize>, Option<Range<usize>>)], range: Range<usize>) {
    if let Some((_, visible)) = stack.last_mut() {
        let current = visible.get_or_insert_with(|| range.clone());
        current.end = current.end.max(range.end);
    }
}

/// Preserve the formatting of a selection contained in a single visible text run.
/// Use source offsets only for events whose visible text maps byte-for-byte to the input.
pub fn formatted_run(
    line: &str,
    selection: Range<usize>,
    options: ParseOptions,
) -> Option<(String, String)> {
    let mut tags = Vec::new();
    for (event, range) in super::source_events_with(line, options) {
        match event {
            Event::Start(tag) if inline_format(tag.to_end()) => tags.push(tag),
            Event::End(end) if inline_format(end) => {
                tags.pop();
            }
            Event::Text(text)
                if !tags.is_empty()
                    && range.start <= selection.start
                    && selection.end <= range.end
                    && &line[range] == text.as_ref() =>
            {
                let plain = line[selection].to_owned();
                for tag in &mut tags {
                    if let Tag::Link { dest_url, .. } = tag
                        && !safe_destination(dest_url)
                    {
                        *dest_url = "".into();
                    }
                }
                let mut rich = String::new();
                let starts = tags.iter().cloned().map(Event::Start);
                let ends = tags.iter().rev().map(|tag| Event::End(tag.to_end()));
                html::push_html(
                    &mut rich,
                    starts
                        .chain([Event::Text(plain.as_str().into())])
                        .chain(ends),
                );
                return Some((plain, rich));
            }
            _ => {}
        }
    }
    None
}

/// Render a selection that cuts through an inline format in its original context.
/// Return `None` if the excerpt does not need its context or an endpoint cannot
/// be mapped exactly (for example, a partial decoded entity).
pub fn formatted_range(
    source: &str,
    selection: Range<usize>,
    options: ParseOptions,
) -> Option<(String, String)> {
    if source.get(selection.clone())?.is_empty() {
        return None;
    }
    let mut boundary = false;
    let mut exact = true;
    let events = super::source_events_with(source, options).filter_map(|(event, range)| {
        let from = range.start.max(selection.start);
        let to = range.end.min(selection.end);
        if from >= to {
            return None;
        }
        if from == range.start && to == range.end {
            return Some(event);
        }
        match event {
            Event::Start(ref tag) if inline_format(tag.to_end()) => {
                boundary = true;
                Some(event)
            }
            Event::Text(text) if source.get(range) == Some(text.as_ref()) => {
                Some(Event::Text(source.get(from..to)?.into()))
            }
            Event::Text(_) | Event::Code(_) | Event::InlineMath(_) | Event::DisplayMath(_) => {
                exact = false;
                None
            }
            _ => Some(event),
        }
    });
    let output = copy_events(events);
    (boundary && exact && !output.0.is_empty()).then_some(output)
}

/// Clipboard fallback text plus HTML for targets that support formatting.
/// Source HTML never becomes active clipboard HTML; only safe parser events are emitted.
pub fn formatted(markdown: &str) -> (String, String) {
    formatted_with_options(markdown, ParseOptions::default())
}

/// Copy using the same Markdown dialect as the active document.
pub fn formatted_with_options(markdown: &str, options: ParseOptions) -> (String, String) {
    copy_events(super::source_events_with(markdown, options).map(|(event, _)| event))
}

fn copy_events<'a>(events: impl Iterator<Item = Event<'a>>) -> (String, String) {
    let mut plain = String::new();
    let mut rich = String::new();
    let events = events.filter_map(|mut event| {
        match &mut event {
            Event::Html(_) | Event::InlineHtml(_) => return None,
            Event::Start(Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. }) => {
                if !safe_destination(dest_url) {
                    *dest_url = "".into();
                }
            }
            Event::Text(s) | Event::Code(s) | Event::InlineMath(s) | Event::DisplayMath(s) => {
                plain.push_str(s);
            }
            Event::SoftBreak => plain.push(' '),
            Event::HardBreak => plain.push('\n'),
            Event::Start(Tag::Item) => plain.push_str("• "),
            Event::TaskListMarker(done) => plain.push_str(if *done { "[x] " } else { "[ ] " }),
            Event::End(TagEnd::TableCell) => plain.push('\t'),
            Event::End(TagEnd::TableRow | TagEnd::TableHead) => {
                if plain.ends_with('\t') {
                    plain.pop();
                }
                plain.push('\n');
            }
            Event::End(
                TagEnd::Paragraph
                | TagEnd::Heading(_)
                | TagEnd::CodeBlock
                | TagEnd::Item
                | TagEnd::Table,
            ) if !plain.ends_with('\n') => plain.push('\n'),
            _ => {}
        }
        Some(event)
    });
    html::push_html(&mut rich, events);
    plain.truncate(plain.trim_end_matches('\n').len());
    (plain, rich)
}

fn safe_destination(url: &str) -> bool {
    if url.contains(|c: char| c.is_control() || c == '\\') {
        return false;
    }
    let url = url.trim();
    let first = url.split(['/', '?', '#']).next().unwrap_or_default();
    first.split_once(':').is_none_or(|(scheme, _)| {
        ["http", "https", "mailto"]
            .iter()
            .any(|s| scheme.eq_ignore_ascii_case(s))
    })
}

#[cfg(test)]
mod tests;
