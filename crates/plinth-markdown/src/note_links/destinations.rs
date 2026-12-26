//! Source destinations shared by relocation, fragment paste and attachment discovery.
//! Offsets always address the author's bytes. URL interpretation uses the parser's value.

use super::{NoteReference, ReferenceKind, events_stream, reference};
use crate::html;
use pulldown_cmark::{Event, LinkType, Parser, Tag, TagEnd};
use std::ops::Range;

/// Rewriting a whole note must not change unused definitions. A clipboard fragment
/// may contain just a definition, without the paragraph that refers to it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RewriteScope {
    /// Only effective targets referenced in the note.
    Document,
    /// Include standalone reference definitions in copied Markdown.
    Fragment,
    /// Inline Markdown images and plain HTML images with a single source.
    /// Replacing one such address cannot change a shared reference definition.
    DirectImages,
}

/// Distinct encodings for the original source tokens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DestinationSyntax {
    /// Inline link or reference definition.
    Markdown,
    /// HTML image source or anchor href.
    Html,
    /// A complete Wiki link including its label.
    Wiki,
}

/// The source token and its path portion. Only the latter is replaced on rename.
#[derive(Debug)]
pub struct Destination {
    /// Format used by the source document.
    pub syntax: DestinationSyntax,
    /// An image can require copying during paste.
    pub kind: ReferenceKind,
    /// Parser-decoded target, before percent decoding.
    pub target: String,
    /// Complete address including angle brackets, excluding titles.
    pub source: Range<usize>,
    /// Raw path, excluding wrapping and the original query/fragment.
    pub path: Range<usize>,
}

impl Destination {
    /// Interpret URL delimiters before percent decoding filesystem characters.
    pub fn url_path(&self) -> &str {
        self.target.split(['?', '#']).next().unwrap_or_default()
    }

    /// Whether the author wrapped the destination in angle brackets.
    pub fn wrapped(&self) -> bool {
        self.source.start != self.path.start
    }

    /// Original suffix with all source escapes intact.
    pub fn suffix<'a>(&self, text: &'a str) -> &'a str {
        &text[self.path.end..self.source.end - usize::from(self.wrapped())]
    }

    fn address(
        text: &str,
        source: Range<usize>,
        syntax: DestinationSyntax,
        kind: ReferenceKind,
        target: String,
    ) -> Option<Self> {
        let raw = text.get(source.clone())?;
        let wrapped = syntax == DestinationSyntax::Markdown && raw.starts_with('<');
        let start = source.start + usize::from(wrapped);
        let inner = text.get(start..source.end - usize::from(wrapped))?;
        let len = if target.contains(['?', '#']) {
            suffix_offset(inner, syntax)?
        } else {
            inner.len()
        };
        Some(Self {
            syntax,
            kind,
            target,
            source,
            path: start..start + len,
        })
    }

    fn markdown(
        text: &str,
        span: Range<usize>,
        kind: ReferenceKind,
        target: String,
    ) -> Option<Self> {
        let local = markdown_destination_span(text.get(span.clone())?)?;
        let source = span.start + local.start..span.start + local.end;
        Self::address(text, source, DestinationSyntax::Markdown, kind, target)
    }
}

// A '#' inside '&#97;' belongs to a character reference, not a URL fragment.
// Escapes can also spell the delimiter itself. Never infer byte offsets from
// the length of a decoded string.
fn suffix_offset(raw: &str, syntax: DestinationSyntax) -> Option<usize> {
    let mut i = 0;
    let bytes = raw.as_bytes();
    while i < bytes.len() {
        match bytes[i] {
            b'?' | b'#' => return Some(i),
            b'\\'
                if syntax == DestinationSyntax::Markdown
                    && bytes.get(i + 1).is_some_and(u8::is_ascii_punctuation) =>
            {
                if matches!(bytes[i + 1], b'?' | b'#') {
                    return Some(i);
                }
                i += 1;
            }
            b'&' => {
                if let Some(n) = bytes[i..].iter().take(12).position(|b| *b == b';') {
                    let entity = &raw[i..=i + n];
                    if entity[1..].contains('&') {
                        i += 1;
                        continue;
                    }
                    let decoded = html::decode_entities(entity);
                    if matches!(decoded.as_str(), "#" | "?") {
                        return Some(i);
                    }
                    if decoded != entity {
                        i += n;
                    }
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

// A block can arrive one line per parser event. Keep suppression until the
// matching close tag, including when a comment spans multiple events.
#[derive(Default)]
struct ImageContext {
    comment: bool,
    containers: Vec<&'static str>,
}

impl ImageContext {
    fn suppressed(&self) -> bool {
        self.comment || !self.containers.is_empty()
    }

    fn accepts(&mut self, tag: &str) -> bool {
        const CONTAINERS: &[&str] = &[
            "picture", "pre", "code", "script", "style", "textarea", "template", "title",
            "noscript", "xmp", "iframe",
        ];
        let name = tag.split_ascii_whitespace().next().unwrap_or_default();
        if let Some(close) = name.strip_prefix('/') {
            if self
                .containers
                .last()
                .is_some_and(|top| close.eq_ignore_ascii_case(top))
            {
                self.containers.pop();
            }
            return false;
        }
        if let Some(&container) = CONTAINERS.iter().find(|n| name.eq_ignore_ascii_case(n)) {
            self.containers.push(container);
            return false;
        }
        !self.suppressed()
            && name.eq_ignore_ascii_case("img")
            && html::attribute_range(tag, "srcset").is_none()
    }
}

fn html_destinations(
    text: &str,
    span: Range<usize>,
    out: &mut Vec<Destination>,
    mut context: Option<&mut ImageContext>,
) {
    let mut rest = &text[span.clone()];
    if let Some(ctx) = context.as_deref_mut()
        && ctx.comment
    {
        let Some((_, tail)) = rest.split_once("-->") else {
            return;
        };
        rest = tail;
        ctx.comment = false;
    }
    while let Some(start) = rest.find('<') {
        rest = &rest[start..];
        if rest.starts_with("<!--") {
            let Some((_, tail)) = rest.split_once("-->") else {
                if let Some(ctx) = context.as_deref_mut() {
                    ctx.comment = true;
                }
                break;
            };
            rest = tail;
            continue;
        }
        let Some(end) = html::tag_end(rest) else {
            break;
        };
        let tag_start = span.end - rest.len() + 1;
        let tag = &rest[1..end];
        rest = &rest[end + 1..];
        if let Some(ctx) = context.as_deref_mut()
            && !ctx.accepts(tag)
        {
            continue;
        }
        let Some((name, _)) = tag.split_once(char::is_whitespace) else {
            continue;
        };
        let (key, kind) = if name.eq_ignore_ascii_case("img") {
            ("src", ReferenceKind::Image)
        } else if name.eq_ignore_ascii_case("a") {
            ("href", ReferenceKind::Link)
        } else {
            continue;
        };
        if let Some(range) = html::attribute_range(tag, key) {
            let start = tag_start + range.start;
            let raw = &tag[range];
            if let Some(dest) = Destination::address(
                text,
                start..start + raw.len(),
                DestinationSyntax::Html,
                kind,
                html::decode_entities(raw),
            ) {
                out.push(dest);
            }
        }
    }
}

/// Collect non-overlapping address tokens, including links inside link labels.
pub fn rewrite_targets(text: &str, scope: RewriteScope) -> Vec<Destination> {
    let mut out = collect(text, scope, |_| {});
    // One definition may be reused as both a link and an image. Prefer the
    // image so the optional attachment copy happens exactly once.
    out.sort_by_key(|d| (d.source.start, d.kind != ReferenceKind::Image));
    out.dedup_by_key(|d| d.source.start);
    out
}

// Discovery must protect even a URL whose source token cannot safely be changed.
fn collect(text: &str, scope: RewriteScope, mut observe: impl FnMut(&str)) -> Vec<Destination> {
    let stream = crate::math_source::rewrite_events(text, crate::options());
    let mut out = Vec::new();
    let mut open: Vec<(NoteReference, LinkType)> = Vec::new();
    let mut last_end = 0;
    let mut in_paragraph = false;
    let direct_images = scope == RewriteScope::DirectImages;
    let mut context = ImageContext::default();
    let fragment_defs = scope == RewriteScope::Fragment && text.contains("]:");
    for (event, source) in events_stream(stream, text, true) {
        let previous_end = std::mem::replace(&mut last_end, source.end);
        match event {
            Event::Start(Tag::Paragraph) => in_paragraph = true,
            Event::End(TagEnd::Paragraph) => in_paragraph = false,
            Event::Html(_) | Event::InlineHtml(_) => html_destinations(
                text,
                source,
                &mut out,
                direct_images.then_some(&mut context),
            ),
            Event::End(TagEnd::Link | TagEnd::Image) => {
                let Some((r, ty)) = open.pop() else { continue };
                if direct_images
                    && (ty != LinkType::Inline
                        || r.kind != ReferenceKind::Image
                        || context.suppressed())
                {
                    continue;
                }
                let mut span = r.source;
                match ty {
                    LinkType::Inline => {
                        let Some(pos) = text
                            .get(previous_end..source.end)
                            .and_then(|tail| tail.find("]("))
                        else {
                            continue;
                        };
                        span.start = previous_end + pos;
                    }
                    LinkType::Reference | LinkType::Collapsed | LinkType::Shortcut => {}
                    LinkType::WikiLink { .. } => {
                        // 只替换源码里的名称，不从解析后的目标长度推算字节范围。
                        let prefix = match r.kind {
                            ReferenceKind::Link => "[[",
                            ReferenceKind::Image => "![[",
                        };
                        let Some(inner) = text[span.clone()]
                            .strip_prefix(prefix)
                            .and_then(|s| s.strip_suffix("]]"))
                        else {
                            continue;
                        };
                        let name = inner.split(['#', '|']).next().unwrap_or_default();
                        let start =
                            span.start + prefix.len() + name.len() - name.trim_start().len();
                        out.push(Destination {
                            kind: r.kind,
                            syntax: DestinationSyntax::Wiki,
                            target: r.target,
                            path: start..start + name.trim().len(),
                            source: span,
                        });
                        continue;
                    }
                    _ => continue,
                }
                if let Some(dest) = Destination::markdown(text, span, r.kind, r.target) {
                    out.push(dest);
                }
            }
            // A selection can begin mid-paragraph; a definition-looking line after
            // ordinary text is a literal there but becomes a definition on its own.
            Event::Text(_)
                if in_paragraph
                    && fragment_defs
                    && text[source.clone()].starts_with('[')
                    && open.is_empty() =>
            {
                let start = source.start;
                let prefix = text[..start].trim_end_matches(' ');
                if start - prefix.len() <= 3 && (prefix.is_empty() || prefix.ends_with('\n')) {
                    let line = text[start..].lines().next().unwrap_or_default();
                    if line.contains("]:") {
                        add_definitions(line, start, text, &mut out);
                    }
                }
            }
            _ => {
                if let Some(pair) = reference((event, source)) {
                    observe(&pair.0.target);
                    last_end = pair.0.source.start;
                    open.push(pair);
                }
            }
        }
    }
    if fragment_defs {
        add_definitions(text, 0, text, &mut out);
    }
    out
}

fn add_definitions(fragment: &str, start: usize, text: &str, out: &mut Vec<Destination>) {
    let parser = Parser::new_ext(fragment, crate::options());
    for (_, def) in parser.reference_definitions().iter() {
        let span = start + def.span.start..start + def.span.end;
        if let Some(dest) =
            Destination::markdown(text, span, ReferenceKind::Link, def.dest.to_string())
        {
            out.push(dest);
        }
    }
}

/// Protect both interpretations of legacy filenames that resemble HTML entities.
pub fn extract_raw_targets(text: &str) -> Vec<String> {
    let mut targets = Vec::new();
    let destinations = collect(text, RewriteScope::Document, |url| {
        targets.push(url.to_owned())
    });
    for dest in destinations {
        let raw = &text[dest.path.clone()];
        if dest.syntax != DestinationSyntax::Wiki && raw.contains('&') && raw != dest.url_path() {
            targets.push(raw.to_owned());
        }
        if dest.syntax == DestinationSyntax::Html {
            targets.push(dest.target);
        }
    }
    targets
}

fn markdown_destination_span(raw_span: &str) -> Option<Range<usize>> {
    let bytes = raw_span.as_bytes();
    let definition = raw_span.starts_with('[');
    let mut i = if definition {
        // 定义标签可以含有反斜杠转义的右方括号。
        let mut end = 1;
        while let Some(&b) = bytes.get(end) {
            match b {
                b'\\' => end += 2,
                b']' => break,
                _ => end += 1,
            }
        }
        raw_span.get(end..)?.strip_prefix("]:")?;
        end + 2
    } else {
        raw_span.strip_prefix("](")?;
        2
    };
    // 引用定义允许目标另起一行。块引用的续行还会带有一个或多个 `>`。
    let mut continuation = false;
    while let Some(&b) = bytes.get(i) {
        match b {
            b'\r' | b'\n' => continuation = true,
            b' ' | b'\t' => {}
            b'>' if definition && continuation => {}
            _ => break,
        }
        i += 1;
    }
    let start = i;
    if bytes.get(i) == Some(&b'<') {
        i += 1;
        while i < bytes.len() {
            match bytes[i] {
                b'\\' => i += 2,
                b'>' => {
                    i += 1;
                    return Some(start..i);
                }
                _ => i += 1,
            }
        }
        return None;
    }
    let mut paren_depth = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'(' => {
                paren_depth += 1;
                i += 1;
            }
            b')' => {
                if paren_depth == 0 {
                    break;
                }
                paren_depth -= 1;
                i += 1;
            }
            b if b.is_ascii_whitespace() => break,
            _ => i += 1,
        }
    }
    (i > start).then_some(start..i)
}
