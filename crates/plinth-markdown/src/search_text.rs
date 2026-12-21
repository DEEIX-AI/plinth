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
    let mut out = SearchText::default();
    let mut skip = 0usize;
    let mut heading = None;
    for event in Parser::new_ext(source.trim_start_matches('\u{feff}'), options()) {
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
