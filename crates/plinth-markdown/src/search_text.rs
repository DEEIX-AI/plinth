//! Readable text for the notebook index. No layout, link resolution or asset loading.
use super::{Event, HeadingLevel, Parser, Tag, TagEnd, options};

/// Text prepared for matching without resolving any external resources.
#[derive(Default)]
pub struct SearchText {
    /// First top-level heading, if present.
    pub heading: String,
    /// Visible Markdown content including headings.
    pub text: String,
}

/// Keep visible link labels and code, but never match an image path, link destination
/// or YAML property as if it were part of a paragraph.
pub fn search_text(source: &str) -> SearchText {
    collect(source, |_, _| {})
}

/// Find a visible passage in the currently loaded Markdown. Unlike a raw string
/// search, an earlier URL or front matter field cannot steal the jump.
pub fn search_source_line(source: &str, passage: &str) -> Option<usize> {
    if passage.is_empty() {
        return None;
    }
    let source = source.trim_start_matches('\u{feff}');
    let mut offsets = Vec::new();
    let visible = collect(source, |plain, original| offsets.push((plain, original)));
    let hit = visible.text.to_lowercase().find(&passage.to_lowercase())?;
    // Unicode case folding can change byte lengths. Walk the original once.
    let mut lower = 0;
    let pos = visible.text.char_indices().find_map(|(pos, c)| {
        lower += c.to_lowercase().map(char::len_utf8).sum::<usize>();
        (lower > hit).then_some(pos)
    })?;
    let (plain, original) = offsets.into_iter().rev().find(|&(start, _)| start <= pos)?;
    let prefix = &visible.text[plain..pos];
    let byte = if source[original..].starts_with(prefix) {
        original + prefix.len()
    } else {
        original
    };
    Some(source[..byte].bytes().filter(|&b| b == b'\n').count())
}

fn collect(source: &str, mut locate: impl FnMut(usize, usize)) -> SearchText {
    let mut out = SearchText::default();
    let mut skip = 0usize;
    let mut heading = None;
    let parser = Parser::new_ext(source.trim_start_matches('\u{feff}'), options());
    for (event, range) in parser.into_offset_iter() {
        match event {
            Event::Start(Tag::MetadataBlock(_) | Tag::Image { .. }) => skip += 1,
            Event::End(TagEnd::MetadataBlock(_) | TagEnd::Image) => skip = skip.saturating_sub(1),
            _ if skip > 0 => {}
            Event::Start(Tag::Heading {
                level: HeadingLevel::H1,
                ..
            }) if out.heading.is_empty() => {
                heading = Some(out.text.len());
            }
            Event::Text(s) | Event::Code(s) | Event::InlineMath(s) | Event::DisplayMath(s) => {
                locate(out.text.len(), range.start);
                out.text.push_str(&s);
            }
            Event::End(
                TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough | TagEnd::Link,
            ) => {}
            Event::SoftBreak => out.text.push(' '),
            Event::End(end) => {
                if matches!(end, TagEnd::Heading(_))
                    && let Some(at) = heading.take()
                {
                    out.heading = out.text[at..].trim().to_owned();
                }
                if !out.text.ends_with('\n') && !out.text.is_empty() {
                    out.text.push('\n');
                }
            }
            Event::HardBreak | Event::Rule => out.text.push('\n'),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_passage_resolves_against_current_source() {
        let source = "---\nicon: menu\n---\n# İ\n\n![](icon.svg)\n\n[Menu](icon) **Icon** 样式\n";
        assert_eq!(search_source_line(source, "icon 样式"), Some(7));
        assert_eq!(search_source_line(source, "icon"), Some(7));
        assert_eq!(search_source_line(source, "icon.svg"), None);
        assert_eq!(search_source_line(source, "removed"), None);
    }
}
