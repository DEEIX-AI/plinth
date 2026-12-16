//! 提取笔记正文中的链接及其源码范围，不解析文件目标。

use std::ops::Range;

use pulldown_cmark::{Event, LinkType, Options, Tag, TagEnd};

/// Marks a Wiki target in the preview's string-only link address channel.
/// Markdown input cannot supply a literal NUL to that channel.
pub const WIKI_TARGET: &str = "\0wiki:";

/// Whether the link opens a web page outside the editor.
pub fn is_web(target: &str) -> bool {
    target.split_once(':').is_some_and(|(scheme, _)| {
        scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http")
    })
}

/// 链接目标的解释规则由源码语法决定。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkSyntax {
    /// 目标是 Markdown 链接地址。
    Markdown,
    /// 目标是 Wiki 笔记名或路径。
    Wiki,
}

/// 笔记正文中的单次链接引用，范围采用源码的 UTF-8 字节偏移。
#[derive(Debug, PartialEq, Eq)]
pub struct NoteLink {
    /// 用于选择目标解析规则的语法。
    pub syntax: LinkSyntax,
    /// 解析器给出的目标，尚未进行 URI 百分号解码。
    pub target: String,
    /// 链接在正文里的使用位置，而非引用定义的位置。
    pub source: Range<usize>,
    /// 不含 Markdown 样式标记的链接文字。
    pub label: String,
}

/// Whether a parsed Markdown reference is a link or an embedded image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReferenceKind {
    /// A Markdown or Wiki hyperlink.
    Link,
    /// An embedded image or Wiki media reference.
    Image,
}

/// A parsed link or image occurrence with its source UTF-8 byte span.
#[derive(Debug, PartialEq, Eq)]
pub struct NoteReference {
    /// Whether this reference is a hyperlink or an image.
    pub kind: ReferenceKind,
    /// Syntax family used to interpret the target.
    pub syntax: LinkSyntax,
    /// Destination string reported by the Markdown parser.
    pub target: String,
    /// UTF-8 byte span in the source document.
    pub source: Range<usize>,
}

/// Extracts inline/wiki links and images in source order, skipping code blocks, inline code, and frontmatter.
pub fn extract_references(text: &str) -> impl Iterator<Item = NoteReference> + '_ {
    events(text, crate::options())
        .filter_map(reference)
        .map(|(r, _)| r)
}

/// 定位可改写的链接与图片。内联地址范围从 `](` 开始，引用式链接返回生效的定义，
/// 双链返回整段。导航与反向链接仍使用正文中的每个引用位置。
pub fn rewrite_targets(text: &str) -> impl Iterator<Item = NoteReference> + '_ {
    let stream = crate::math_source::rewrite_events(text, crate::options());
    let mut seen = std::collections::HashSet::new();
    let mut open: Vec<(NoteReference, LinkType)> = Vec::new();
    let mut last_end = 0;
    events_stream(stream, text, true).filter_map(move |(event, source)| {
        let previous_end = std::mem::replace(&mut last_end, source.end);
        if matches!(event, Event::End(TagEnd::Link | TagEnd::Image)) {
            let (mut r, link_type) = open.pop()?;
            match link_type {
                LinkType::Inline => {
                    // 从最后一个子事件之后找分隔符，跳过标签中的代码示例和嵌套图片。
                    let tail = text.get(previous_end..source.end)?;
                    r.source.start = previous_end + tail.find("](")?;
                }
                LinkType::Reference | LinkType::Collapsed | LinkType::Shortcut => {
                    if !seen.insert(r.source.start) {
                        return None;
                    }
                }
                LinkType::WikiLink { .. } => {}
                _ => return None,
            }
            return Some(r);
        }
        if let Some(pair) = reference((event, source)) {
            last_end = pair.0.source.start; // 空标签没有子事件。
            open.push(pair);
        }
        None
    })
}

fn reference((event, source): (Event<'_>, Range<usize>)) -> Option<(NoteReference, LinkType)> {
    let (kind, link_type, dest_url) = match event {
        Event::Start(Tag::Link {
            link_type,
            dest_url,
            ..
        }) => (ReferenceKind::Link, link_type, dest_url),
        Event::Start(Tag::Image {
            link_type,
            dest_url,
            ..
        }) => (ReferenceKind::Image, link_type, dest_url),
        _ => return None,
    };
    Some((
        NoteReference {
            kind,
            syntax: match link_type {
                LinkType::WikiLink { .. } => LinkSyntax::Wiki,
                _ => LinkSyntax::Markdown,
            },
            target: dest_url.into_string(),
            source,
        },
        link_type,
    ))
}

/// 按源码顺序提取正文链接，排除图片、代码和文档属性。
pub fn extract(text: &str) -> impl Iterator<Item = NoteLink> + '_ {
    let mut image_depth = 0;
    let mut pending: Option<NoteLink> = None;
    events(text, crate::options()).filter_map(move |(event, source)| match event {
        Event::Start(Tag::Image { .. }) => {
            image_depth += 1;
            None
        }
        Event::End(TagEnd::Image) => {
            image_depth -= 1;
            None
        }
        Event::Start(Tag::Link {
            link_type,
            dest_url,
            ..
        }) if image_depth == 0 => {
            pending = Some(NoteLink {
                syntax: match link_type {
                    LinkType::WikiLink { .. } => LinkSyntax::Wiki,
                    _ => LinkSyntax::Markdown,
                },
                target: dest_url.into_string(),
                source,
                label: String::new(),
            });
            None
        }
        Event::End(TagEnd::Link) if image_depth == 0 => pending.take(),
        Event::Text(text) | Event::Code(text) | Event::InlineMath(text) => {
            if let Some(link) = &mut pending {
                link.label.push_str(&text);
            }
            None
        }
        Event::SoftBreak | Event::HardBreak => {
            if let Some(link) = &mut pending {
                link.label.push(' ');
            }
            None
        }
        _ => None,
    })
}

/// 提取正文中所有 Markdown 链接、图片与 HTML 原始块片段，供附件引用扫描复用。
pub fn extract_raw_targets(text: &str) -> Vec<String> {
    let mut targets = Vec::new();
    for (event, _) in events(text, crate::options()) {
        match event {
            Event::Start(Tag::Image { dest_url, .. } | Tag::Link { dest_url, .. }) => {
                targets.push(dest_url.into_string());
            }
            Event::Html(raw) | Event::InlineHtml(raw) => {
                let lower = raw.to_ascii_lowercase();
                let mut offset = 0;
                while let Some(pos) = lower[offset..].find("<img") {
                    let start = offset + pos;
                    let Some(rel_end) = raw[start..].find('>') else {
                        break;
                    };
                    let tag = &raw[start..=start + rel_end];
                    if let Some(src) = crate::html::attribute(tag, "src") {
                        targets.push(src);
                    }
                    offset = start + rel_end + 1;
                }
            }
            _ => {}
        }
    }
    targets
}

/// Share the Markdown event stream with the renderer, including its legacy standalone `[[TOC]]` marker.
pub(crate) fn events(
    text: &str,
    options: Options,
) -> impl Iterator<Item = (Event<'_>, Range<usize>)> + '_ {
    events_stream(crate::source_events(text, options), text, true)
}

/// Share the configured Markdown event stream with the renderer.
pub(crate) fn events_with(
    text: &str,
    opts: crate::ParseOptions,
) -> impl Iterator<Item = (Event<'_>, Range<usize>)> + '_ {
    let wiki_links = opts.effective().wiki_links;
    events_stream(crate::source_events_with(text, opts), text, wiki_links)
}

fn events_stream<'a>(
    stream: impl Iterator<Item = (Event<'a>, Range<usize>)> + 'a,
    text: &'a str,
    wiki_links: bool,
) -> impl Iterator<Item = (Event<'a>, Range<usize>)> + 'a {
    let mut toc = false;
    let mut skip_link = false;
    stream.filter_map(move |(event, range)| match event {
        Event::Start(Tag::Paragraph) => {
            toc = wiki_links && text[range.clone()].trim().eq_ignore_ascii_case("[[TOC]]");
            Some((event, range))
        }
        Event::End(TagEnd::Paragraph) => {
            toc = false;
            Some((event, range))
        }
        Event::Start(Tag::Link {
            link_type: LinkType::WikiLink { .. },
            ..
        }) if toc => {
            skip_link = true;
            Some((Event::Text(text[range.clone()].into()), range))
        }
        Event::End(TagEnd::Link) if skip_link => {
            skip_link = false;
            None
        }
        _ if skip_link => None,
        _ => Some((event, range)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_syntax_keeps_distinct_occurrences_and_utf8_ranges() {
        let source = "中文段落：[[音乐审美？|笔记]] [笔记](./音乐审美？.md)\r\n[[音乐审美？]]";
        let links: Vec<_> = extract(source).collect();
        let actual: Vec<_> = links
            .iter()
            .map(|link| {
                (
                    link.syntax,
                    link.target.as_str(),
                    &source[link.source.clone()],
                )
            })
            .collect();
        assert_eq!(
            actual,
            [
                (LinkSyntax::Wiki, "音乐审美？", "[[音乐审美？|笔记]]"),
                (
                    LinkSyntax::Markdown,
                    "./音乐审美？.md",
                    "[笔记](./音乐审美？.md)"
                ),
                (LinkSyntax::Wiki, "音乐审美？", "[[音乐审美？]]"),
            ]
        );
    }

    #[test]
    fn skips_code_math_images_and_front_matter() {
        let source = concat!(
            "---\ntitle: '[[属性]]'\n---\n\n",
            "`[[代码]]` $[[公式]]$ ![[图片]] ![图](./a.png)\n\n",
            "```md\n[[代码块]]\n```\n\n",
            "[[正文]]"
        );
        let targets: Vec<_> = extract(source).map(|link| link.target).collect();
        assert_eq!(targets, ["正文"]);
    }
}
