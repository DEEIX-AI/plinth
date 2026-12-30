//! 提取笔记正文中的链接及其源码范围，不解析文件目标。

use std::ops::Range;

use pulldown_cmark::{Event, LinkType, Options, Tag, TagEnd};

/// Marks a Wiki target in the preview's string-only link address channel.
/// Markdown input cannot supply a literal NUL to that channel.
pub const WIKI_TARGET: &str = "\0wiki:";

/// Wiki 地址的语法部分。目标是否存在、重名时如何选择由笔记索引决定。
#[derive(Debug, PartialEq, Eq)]
pub enum Wiki<'a> {
    /// 当前笔记中的标题。
    Heading(&'a str),
    /// 笔记名或路径，以及可选标题。
    Note(&'a str, Option<&'a str>),
    /// 名称和标题都为空。
    Missing,
}

/// 拆分解析器给出的 Wiki 目标。别名已由 Markdown 解析器分离。
pub fn wiki_target(raw: &str) -> Wiki<'_> {
    let (name, anchor) = raw.split_once('#').map_or((raw, None), |(name, anchor)| {
        (name, Some(anchor.trim()).filter(|s| !s.is_empty()))
    });
    match (name.trim(), anchor) {
        ("", Some(anchor)) => Wiki::Heading(anchor),
        ("", None) => Wiki::Missing,
        (name, anchor) => Wiki::Note(name, anchor),
    }
}

/// Whether the link opens a web page outside the editor.
pub fn is_web(target: &str) -> bool {
    target.split_once(':').is_some_and(|(scheme, _)| {
        scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http")
    })
}

/// Strongly typed destination for a document link.
///
/// Internal preview controls (`\u{1}*`) are represented separately via
/// `PreviewAction` / `ControlHandle` rather than masquerading as links.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum LinkTarget {
    /// A `[[WikiLink]]` target (without the `\0wiki:` sentinel prefix).
    Wiki(String),
    /// A relative, absolute, `file://`, or `file:line[:col]` local file target.
    LocalPath(String),
    /// An in-document heading anchor (slug without the leading `#`).
    Anchor(String),
    /// A footnote reference (`#fn-<id>`) or backlink (`#fnref-<id>`).
    Footnote {
        /// Footnote identifier without the `fn-` / `fnref-` prefix.
        id: String,
        /// `true` for the return arrow (`#fnref-<id>`), `false` for body superscript (`#fn-<id>`).
        is_ref: bool,
    },
    /// An external URL or non-file URI scheme (`https://`, `mailto:`, `obsidian://`, etc.).
    External(String),
}

impl LinkTarget {
    /// Classify a raw Markdown link destination (without the `\0wiki:` sentinel).
    /// Returns `None` for empty strings or internal control sentinels (`\0`, `\u{1}`).
    pub fn parse_markdown(dest: &str) -> Option<Self> {
        if dest.is_empty() || dest.starts_with('\0') || dest.starts_with('\u{1}') {
            return None;
        }
        if let Some(id) = dest.strip_prefix("#fn-") {
            return Some(Self::Footnote {
                id: id.to_owned(),
                is_ref: false,
            });
        }
        if let Some(id) = dest.strip_prefix("#fnref-") {
            return Some(Self::Footnote {
                id: id.to_owned(),
                is_ref: true,
            });
        }
        if let Some(slug) = dest.strip_prefix('#') {
            return Some(Self::Anchor(slug.to_owned()));
        }
        if dest
            .get(..7)
            .is_some_and(|p| p.eq_ignore_ascii_case("file://"))
        {
            return Some(Self::LocalPath(dest.to_owned()));
        }
        let path_part = dest.split(['#', '?']).next().unwrap_or_default();
        if path_part.is_empty() {
            return Some(Self::External(dest.to_owned()));
        }
        if let Some((before_colon, after_colon)) = path_part.split_once(':') {
            let is_win_drive = before_colon.len() == 1
                && before_colon.as_bytes()[0].is_ascii_alphabetic()
                && matches!(after_colon.as_bytes().first(), Some(b'/' | b'\\'));
            // A telephone URI often has a digits-only subscriber. It is not a file position.
            let is_line_pos = !before_colon.eq_ignore_ascii_case("tel")
                && !after_colon.is_empty()
                && after_colon
                    .split(':')
                    .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
            if !is_win_drive
                && !is_line_pos
                && !before_colon.is_empty()
                && !before_colon.contains(['/', '\\'])
                && before_colon.as_bytes()[0].is_ascii_alphabetic()
                && before_colon
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
            {
                return Some(Self::External(dest.to_owned()));
            }
        }
        Some(Self::LocalPath(dest.to_owned()))
    }

    /// Decode an entry from `Inline::links`, recognizing the `\0wiki:` prefix.
    pub fn from_inline_url(raw: &str) -> Option<Self> {
        if let Some(wiki) = raw.strip_prefix(WIKI_TARGET) {
            return Some(Self::Wiki(wiki.to_owned()));
        }
        Self::parse_markdown(raw)
    }

    /// Whether this target renders as an inline note/path button pill.
    pub fn is_button(&self) -> bool {
        matches!(self, Self::Wiki(_) | Self::LocalPath(_))
    }

    /// Whether this target is a footnote reference or return link.
    pub fn is_footnote(&self) -> bool {
        matches!(self, Self::Footnote { .. })
    }

    /// Whether this target is an in-document heading anchor.
    pub fn is_anchor(&self) -> bool {
        matches!(self, Self::Anchor(_))
    }

    /// Whether this target is an external URL or non-file scheme.
    pub fn is_external(&self) -> bool {
        matches!(self, Self::External(_))
    }

    /// Clean user-facing destination string without internal sentinel prefixes.
    pub fn display_label(&self) -> std::borrow::Cow<'_, str> {
        use std::borrow::Cow;
        match self {
            Self::Wiki(target) => Cow::Borrowed(target.as_str()),
            Self::LocalPath(path) => Cow::Borrowed(path.as_str()),
            Self::External(url) => Cow::Borrowed(url.as_str()),
            Self::Anchor(slug) => Cow::Owned(format!("#{slug}")),
            Self::Footnote { id, is_ref: false } => Cow::Owned(format!("#fn-{id}")),
            Self::Footnote { id, is_ref: true } => Cow::Owned(format!("#fnref-{id}")),
        }
    }
}

/// Whether a preview link URL targets a workspace note or local file path
/// (rendered as an inline button pill rather than an underlined external/anchor link).
pub fn is_note_or_path_link(url: &str) -> bool {
    LinkTarget::from_inline_url(url).is_some_and(|t| t.is_button())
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

mod destinations;
pub use destinations::{
    Destination, DestinationSyntax, RewriteScope, extract_raw_targets, rewrite_targets,
};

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
    extract_with_tags(text, |_| {})
}

/// Report body tags while parsing links. Code, destinations and metadata are excluded.
pub fn extract_with_tags<'a>(
    text: &'a str,
    mut tag: impl FnMut(&str) + 'a,
) -> impl Iterator<Item = NoteLink> + 'a {
    let mut code = false;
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
        Event::Start(Tag::CodeBlock(_)) => {
            code = true;
            None
        }
        Event::End(TagEnd::CodeBlock) => {
            code = false;
            None
        }
        Event::Text(value) if !code && image_depth == 0 && pending.is_none() => {
            if value.contains('#') {
                for (i, _) in value.match_indices('#') {
                    if value[..i]
                        .chars()
                        .next_back()
                        .is_some_and(|c| !c.is_whitespace() && !matches!(c, '(' | '（' | '['))
                    {
                        continue;
                    }
                    let name = value[i + 1..]
                        .split(|c: char| !c.is_alphanumeric() && !matches!(c, '_' | '-' | '/'))
                        .next()
                        .unwrap_or_default()
                        .trim_matches('/');
                    if name.chars().any(|c| c.is_alphabetic() || c == '_') {
                        tag(name);
                    }
                }
            }
            None
        }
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

pub(super) fn events_stream<'a>(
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
    fn wiki_paths_exclude_markup_anchors_aliases_and_unicode_whitespace() {
        let text = "前 ![[　目录/文稿 #第一节|别名]] [[ 文稿.md ]] [[#原地]]";
        let links = rewrite_targets(text, RewriteScope::Document);
        assert_eq!(links.len(), 3);
        assert_eq!(links[0].kind, ReferenceKind::Image);
        assert_eq!(
            &text[links[0].source.clone()],
            "![[　目录/文稿 #第一节|别名]]"
        );
        assert_eq!(&text[links[0].path.clone()], "目录/文稿");
        assert_eq!(
            wiki_target(&links[0].target),
            Wiki::Note("目录/文稿", Some("第一节"))
        );
        assert_eq!(links[1].kind, ReferenceKind::Link);
        assert_eq!(&text[links[1].path.clone()], "文稿.md");
        assert!(links[2].path.is_empty());
        assert_eq!(wiki_target(&links[2].target), Wiki::Heading("原地"));
    }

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

    #[test]
    fn classifies_note_and_path_links_separately_from_web_and_anchors() {
        for url in [
            "\0wiki:目标",
            "./工作台/主页.md",
            "../docs/guide.md#节",
            "资料/目标.md",
            "file:///tmp/a.md",
            "notes/2026:plan.md",
        ] {
            assert!(is_note_or_path_link(url), "expected button link: {url:?}");
        }
        for url in [
            "https://example.com",
            "http://example.com",
            "mailto:a@b.com",
            "obsidian://open",
            "#heading",
            "#fn-1",
            "\u{1}copy",
            "",
            "?q=1",
        ] {
            assert!(
                !is_note_or_path_link(url),
                "expected non-button link: {url:?}"
            );
        }
    }

    #[test]
    fn parses_link_targets_with_drive_paths_positions_and_schemes() {
        assert_eq!(
            LinkTarget::from_inline_url("\0wiki:目标"),
            Some(LinkTarget::Wiki("目标".into()))
        );
        assert_eq!(
            LinkTarget::from_inline_url("\0wiki:目标")
                .unwrap()
                .display_label(),
            "目标"
        );
        for local in [
            "C:/abs/path/guide.md",
            "target.md:3",
            "target.md:3:10",
            "file:///tmp/a.md",
            "./工作台/主页.md",
        ] {
            assert_eq!(
                LinkTarget::parse_markdown(local),
                Some(LinkTarget::LocalPath(local.into())),
                "{local}"
            );
        }
        assert_eq!(
            LinkTarget::parse_markdown("#fn-1"),
            Some(LinkTarget::Footnote {
                id: "1".into(),
                is_ref: false
            })
        );
        assert_eq!(
            LinkTarget::parse_markdown("#fnref-1"),
            Some(LinkTarget::Footnote {
                id: "1".into(),
                is_ref: true
            })
        );
        assert_eq!(
            LinkTarget::parse_markdown("#intro"),
            Some(LinkTarget::Anchor("intro".into()))
        );
        for ext in [
            "https://example.com",
            "mailto:a@b.com",
            "tel:+123",
            "tel:123",
            "TeL:123?ext=4",
            "javascript:alert(1)",
            "data:image/png;base64,AA==",
            "obsidian://open",
            "?q=1",
        ] {
            assert_eq!(
                LinkTarget::parse_markdown(ext),
                Some(LinkTarget::External(ext.into())),
                "{ext}"
            );
        }
        assert_eq!(LinkTarget::parse_markdown(""), None);
        assert_eq!(LinkTarget::parse_markdown("\u{1}copy"), None);
    }
}
