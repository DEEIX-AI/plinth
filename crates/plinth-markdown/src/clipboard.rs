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

/// 若单行选区完整覆盖了行内样式（粗体、斜体、删除线、上下标、行内代码、行内公式、高亮、链接或图片）的
/// 可见文字，则扩展选区包含其隐藏标记（未在 `revealed_at` 处显露时）。
///
/// 显示公式（`$$…$$`、`\[…\]`）属于非正文块级公式，不参与行内标记扩展。
pub fn include_hidden_markers(
    line: &str,
    selection: Range<usize>,
    revealed_at: Option<usize>,
    options: ParseOptions,
) -> Range<usize> {
    if selection.is_empty() {
        return selection;
    }
    let syntax = super::syntax::inspect_inline_syntax(line, options);
    let mut spans: Vec<(Range<usize>, Range<usize>)> = Vec::with_capacity(
        syntax.marks.len() + syntax.links.len() + syntax.maths.len() + syntax.images.len(),
    );
    for mark in syntax.marks {
        if !mark.visible.is_empty() {
            spans.push((mark.open.start..mark.close.end, mark.visible));
        }
    }
    for link in syntax.links {
        if (!link.prefix.is_empty() || !link.suffix.is_empty()) && !link.text.is_empty() {
            spans.push((link.full, link.text));
        }
    }
    for math in syntax.maths {
        if !math.display && !math.tex.is_empty() {
            spans.push((math.full, math.tex));
        }
    }
    for image in syntax.images {
        if let Some(visible) = image.visible
            && !visible.is_empty()
        {
            spans.push((image.full, visible));
        }
    }

    let mut result = selection;
    loop {
        let mut next = result.clone();
        for (syntax_range, visible) in &spans {
            maybe_expand_marker(
                &mut next,
                &result,
                revealed_at,
                syntax_range.clone(),
                visible.clone(),
            );
        }
        if next == result {
            return result;
        }
        result = next;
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
