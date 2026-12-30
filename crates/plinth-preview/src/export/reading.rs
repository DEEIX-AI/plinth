//! Presentation shared by standalone HTML and Finder. Run after the caller's
//! resource and raw HTML policy. Never interpret text from a document as markup.
pub(super) mod contents;
mod mathml;

use super::{escape_html_attr, escape_html_text};
use plinth_markdown::ParseOptions;
use plinth_syntax::{TokenKind, highlight_line, resolve_fence};
use pulldown_cmark::{BlockQuoteKind, CodeBlockKind, Event, Tag, TagEnd};
use std::fmt::Write;

/// Hosts provide a bounded RGBA8 rasterizer. No GUI or font dependency here.
pub type Diagram<'a> = &'a mut dyn FnMut(&str) -> Option<(u32, u32, Vec<u8>)>;

/// Styles used by both HTML hosts.
pub const CSS: &str = include_str!("reading/style.css");

/// Collect only when a possible table of contents needs later headings.
pub fn document(
    source: &str,
    options: ParseOptions,
) -> (Option<String>, impl Iterator<Item = Event<'_>>) {
    let (title, events) = super::html::document_events(source, options);
    let toc = options.effective().toc
        && source
            .as_bytes()
            .windows(5)
            .any(|part| part.eq_ignore_ascii_case(b"[toc]"));
    let (buffer, direct) = if toc {
        (contents::expand(events.collect()), None)
    } else {
        (Vec::new(), Some(events))
    };
    (
        title,
        buffer.into_iter().chain(direct.into_iter().flatten()),
    )
}

/// Expand display-only content without changing the source event stream used
/// for standards comparisons or the editor's source positions.
pub fn present<'a>(
    mut events: impl Iterator<Item = Event<'a>>,
    options: ParseOptions,
    diagram: Diagram<'_>,
) -> impl Iterator<Item = Event<'a>> {
    let mut pending = None;
    let mut remaining = 4 << 20;
    std::iter::from_fn(move || {
        if let Some(event) = pending.take() {
            return Some(event);
        }
        let event = events.next()?;
        Some(match event {
            Event::InlineMath(ref tex) | Event::DisplayMath(ref tex) => {
                mathml::formula(tex, matches!(event, Event::DisplayMath(_)))
                    .map_or(event, |markup| Event::InlineHtml(markup.into()))
            }
            Event::Start(Tag::BlockQuote(Some(kind))) => {
                let label = match kind {
                    BlockQuoteKind::Note => plinth_i18n::trusted!("menu-callout-note"),
                    BlockQuoteKind::Tip => plinth_i18n::trusted!("menu-callout-tip"),
                    BlockQuoteKind::Important => plinth_i18n::trusted!("menu-callout-important"),
                    BlockQuoteKind::Warning => plinth_i18n::trusted!("menu-callout-warning"),
                    BlockQuoteKind::Caution => plinth_i18n::trusted!("menu-callout-caution"),
                };
                pending = Some(Event::InlineHtml(
                    format!(
                        "<strong class=\"alert-title\">{}</strong>",
                        escape_html_text(label)
                    )
                    .into(),
                ));
                event
            }
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(ref info)))
                if !info.trim().is_empty() =>
            {
                let lang = info.split_whitespace().next().unwrap_or_default();
                let mut code = String::new();
                for part in events.by_ref() {
                    match part {
                        Event::End(TagEnd::CodeBlock) => break,
                        Event::Text(text) => code.push_str(&text),
                        _ => {}
                    }
                }
                let formula = options.math_enabled
                    && (lang.eq_ignore_ascii_case("math") || lang.eq_ignore_ascii_case("latex"));
                let markup = if formula {
                    mathml::formula(code.trim(), true)
                } else if lang.eq_ignore_ascii_case("mermaid") && remaining > 0 {
                    diagram(&code).and_then(|image| diagram_markup(image, &code, &mut remaining))
                } else {
                    None
                };
                Event::Html(markup.unwrap_or_else(|| code_block(lang, &code)).into())
            }
            _ => event,
        })
    })
}

fn code_block(lang: &str, code: &str) -> String {
    let mut out = format!("<pre><code class=\"language-{}\">", escape_html_attr(lang));
    if let Some(language) = resolve_fence(lang).filter(|_| code.len() <= 256 * 1024) {
        let mut state = Default::default();
        let mut tokens = Vec::new();
        for line in code.split_inclusive('\n') {
            let chars: Vec<_> = line.trim_end_matches('\n').chars().collect();
            tokens.clear();
            state = highlight_line(language, &chars, state, &mut tokens);
            let mut start = 0;
            for token in &tokens {
                if token.start < start || token.end > chars.len() {
                    continue;
                }
                let class = match token.kind {
                    TokenKind::Keyword | TokenKind::Tag | TokenKind::Strong => "kw",
                    TokenKind::Comment => "comment",
                    TokenKind::String | TokenKind::Inserted => "str",
                    TokenKind::Number | TokenKind::Builtin | TokenKind::Type => "value",
                    TokenKind::Function | TokenKind::Property | TokenKind::Attribute => "name",
                    _ => continue,
                };
                out.push_str(&escape_html_text(
                    &chars[start..token.start].iter().collect::<String>(),
                ));
                let text = chars[token.start..token.end].iter().collect::<String>();
                let _ = write!(
                    out,
                    "<span class=\"tok-{class}\">{}</span>",
                    escape_html_text(&text)
                );
                start = token.end;
            }
            out.push_str(&escape_html_text(
                &chars[start..].iter().collect::<String>(),
            ));
            if line.ends_with('\n') {
                out.push('\n');
            }
        }
    } else {
        out.push_str(&escape_html_text(code));
    }
    out.push_str("</code></pre>\n");
    out
}

fn diagram_markup(
    (width, height, rgba): (u32, u32, Vec<u8>),
    source: &str,
    remaining: &mut usize,
) -> Option<String> {
    use base64ct::{Base64, Encoding};
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().ok()?.write_image_data(&rgba).ok()?;
    *remaining = remaining.checked_sub(bytes.len())?;
    Some(format!(
        r#"<img class="diagram" width="{}" alt="{}" src="data:image/png;base64,{}">"#,
        width / 2,
        escape_html_attr(source.trim()),
        Base64::encode_string(&bytes)
    ))
}

#[cfg(test)]
mod tests;
