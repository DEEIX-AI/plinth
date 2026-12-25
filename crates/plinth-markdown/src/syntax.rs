//! 行内 Markdown 语法定界符、链接与公式区间的只读扫描器（供无语法编辑内核复用，保持与渲染解析一致）。

use std::ops::Range;

use pulldown_cmark::{Event, LinkType, Tag, TagEnd};

use super::ParseOptions;

/// 可由工具栏/输入无痕管理的行内格式定界符种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MarkDelimiterKind {
    /// 粗体（`**` 或 `__`）。
    Bold,
    /// 斜体（`*` 或 `_`）。
    Italic,
    /// 删除线（`~~`）。
    Strike,
    /// 高亮（`==`）。
    Highlight,
    /// 行内代码（`` ` ``）。
    Code,
}

impl MarkDelimiterKind {
    /// 返回规范化后的 Markdown 定界符字符串。
    pub fn canonical(self) -> &'static str {
        match self {
            Self::Bold => "**",
            Self::Italic => "*",
            Self::Strike => "~~",
            Self::Highlight => "==",
            Self::Code => "`",
        }
    }

    /// 按字符串识别格式定界符种类。
    pub fn from_mark(mark: &str) -> Option<Self> {
        match mark {
            "**" | "__" => Some(Self::Bold),
            "*" | "_" => Some(Self::Italic),
            "~~" => Some(Self::Strike),
            "==" => Some(Self::Highlight),
            "`" => Some(Self::Code),
            _ => None,
        }
    }
}

/// 一对成对行内格式定界符在原文中的精确字节位置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawMarkSpan {
    /// 格式种类。
    pub kind: MarkDelimiterKind,
    /// 左定界符字节范围。
    pub open: Range<usize>,
    /// 右定界符字节范围。
    pub close: Range<usize>,
}

/// 正文中的一个行内链接及其各部分字节范围。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawLinkSpan {
    /// 整个链接语法（如 `[text](url)`）的字节范围。
    pub full: Range<usize>,
    /// 左前缀 `[` 的字节范围（标准内联链接非空）。
    pub prefix: Range<usize>,
    /// 可见文字区域的字节范围。
    pub text: Range<usize>,
    /// 右后缀 `](url)` 的字节范围。
    pub suffix: Range<usize>,
    /// URL 地址的字节范围。
    pub url: Range<usize>,
    /// 解析得到的可见标签文本。
    pub label: String,
    /// 解析得到的目标 URL。
    pub target: String,
    /// 是否为可直接改写标签与地址的标准 `[text](url)` 内联链接。
    pub editable: bool,
}

/// 正文中的一个行内或行间数学公式及其源码范围。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawMathSpan {
    /// 包含定界符在内的完整字节范围。
    pub full: Range<usize>,
    /// 公式内部 TeX 源码字节范围。
    pub tex: Range<usize>,
    /// TeX 公式源码。
    pub tex_text: String,
    /// 是否为独立块级/显示公式。
    pub display: bool,
}

/// 正文中的一个行内图片语法范围。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawImageSpan {
    /// 整个图片语法（如 `![alt](src)`）的字节范围。
    pub full: Range<usize>,
    /// 图片地址。
    pub url: String,
    /// 替代文字。
    pub alt: String,
}

/// 行内语法元素的揭示类别（供聚焦块标记显隐使用）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InlineElementKind {
    /// 普通成对语法或行内标签（粗体、斜体、删除线、上下标、链接、公式、高亮、注释、HTML、脚注）。
    Normal,
    /// 行内代码（显露反引号时保留代码胶囊样式）。
    Code,
    /// 行内图片（光标接触时不展开源码，由独立抽屉编辑）。
    Image,
}

/// 行内语法元素在原文切片中的字节范围与揭示类别。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineElement {
    /// 包含定界符在内的完整字节范围。
    pub range: Range<usize>,
    /// 揭示类别。
    pub kind: InlineElementKind,
}

/// 单块正文中解析出的全部行内语法区间集合。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RawInlineSyntax {
    /// 所有行内成对定界符（粗体、斜体、删除线、高亮、行内代码）。
    pub marks: Vec<RawMarkSpan>,
    /// 所有行内链接。
    pub links: Vec<RawLinkSpan>,
    /// 所有行内/显示数学公式。
    pub maths: Vec<RawMathSpan>,
    /// 所有行内图片。
    pub images: Vec<RawImageSpan>,
    /// 所有行内上下标元素范围。
    pub scripts: Vec<Range<usize>>,
    /// 所有行内 HTML 标签范围。
    pub html: Vec<Range<usize>>,
    /// 所有行内脚注引用范围。
    pub footnotes: Vec<Range<usize>>,
    /// 所有行内 `%%` 注释范围。
    pub comments: Vec<Range<usize>>,
    /// 供聚焦块标记显隐使用的全部行内元素范围与类别。
    pub elements: Vec<InlineElement>,
}

struct OpenMark {
    kind: MarkDelimiterKind,
    full_start: usize,
    full_end: usize,
    len: usize,
    open: Range<usize>,
}

struct OpenLink {
    full: Range<usize>,
    target: String,
    label: String,
    child_max_end: usize,
    is_wiki: bool,
}

struct OpenImage {
    full: Range<usize>,
    url: String,
    alt: String,
}

/// 扫描文本块 `text` 中的行内定界符、链接、公式、图片、上下标、HTML、脚注、注释及揭示元素。
pub fn inspect_inline_syntax(text: &str, opts: ParseOptions) -> RawInlineSyntax {
    let eff = opts.effective();
    scan_inline_events::<true>(text, crate::note_links::events_with(text, eff), opts)
}

/// 仅扫描供聚焦块标记显隐使用的行内元素区间与类别，避免为链接/公式/图片分配额外字符串。
pub(crate) fn inspect_inline_elements(text: &str, opts: ParseOptions) -> Vec<InlineElement> {
    let eff = opts.effective();
    inspect_inline_elements_events(text, crate::note_links::events_with(text, eff), opts)
}

pub(crate) fn inspect_inline_elements_events<'a>(
    text: &str,
    events: impl Iterator<Item = (Event<'a>, Range<usize>)>,
    opts: ParseOptions,
) -> Vec<InlineElement> {
    scan_inline_events::<false>(text, events, opts).elements
}

#[derive(Default)]
struct ScanStacks {
    marks: Vec<OpenMark>,
    links: Vec<OpenLink>,
    images: Vec<OpenImage>,
}

fn scan_inline_events<'a, const FULL: bool>(
    text: &str,
    events: impl Iterator<Item = (Event<'a>, Range<usize>)>,
    opts: ParseOptions,
) -> RawInlineSyntax {
    let mut out = RawInlineSyntax::default();
    let mut stacks = ScanStacks::default();
    let mut code_ranges: Vec<Range<usize>> = Vec::new();

    for (event, range) in events {
        if FULL {
            update_open_labels(&event, &range, &mut stacks);
        }
        if let Some(kind) = inline_element_kind(&event) {
            out.elements.push(InlineElement {
                range: range.clone(),
                kind,
            });
        }
        if matches!(
            event,
            Event::Code(_) | Event::InlineMath(_) | Event::DisplayMath(_)
        ) {
            code_ranges.push(range.clone());
        }
        if FULL {
            record_full_event(text, event, range, &mut stacks, &mut out);
        }
    }

    append_extension_syntax::<FULL>(text, opts, &mut code_ranges, &mut out);

    if FULL {
        out.marks
            .sort_unstable_by_key(|m| (m.open.start, m.close.end));
        out.links.sort_unstable_by_key(|l| l.full.start);
        out.maths.sort_unstable_by_key(|m| m.full.start);
        out.images.sort_unstable_by_key(|m| m.full.start);
        out.scripts.sort_unstable_by_key(|r| r.start);
        out.html.sort_unstable_by_key(|r| r.start);
        out.footnotes.sort_unstable_by_key(|r| r.start);
        out.comments.sort_unstable_by_key(|r| r.start);
    }
    out
}

fn inline_element_kind(event: &Event<'_>) -> Option<InlineElementKind> {
    match event {
        Event::Code(_) => Some(InlineElementKind::Code),
        Event::Start(Tag::Image { .. }) => Some(InlineElementKind::Image),
        Event::Start(
            Tag::Emphasis
            | Tag::Strong
            | Tag::Strikethrough
            | Tag::Superscript
            | Tag::Subscript
            | Tag::Link { .. },
        )
        | Event::InlineMath(_)
        | Event::DisplayMath(_)
        | Event::InlineHtml(_)
        | Event::FootnoteReference(_) => Some(InlineElementKind::Normal),
        _ => None,
    }
}

fn update_open_labels(event: &Event<'_>, range: &Range<usize>, stacks: &mut ScanStacks) {
    if let Some(link) = stacks.links.last_mut()
        && !matches!(event, Event::End(TagEnd::Link))
        && range.end <= link.full.end
    {
        match event {
            Event::Text(t) | Event::Code(t) => {
                link.label.push_str(t);
                link.child_max_end = link.child_max_end.max(range.end);
            }
            Event::End(
                TagEnd::Strong
                | TagEnd::Emphasis
                | TagEnd::Strikethrough
                | TagEnd::Superscript
                | TagEnd::Subscript,
            ) => {
                link.child_max_end = link.child_max_end.max(range.end);
            }
            _ => {}
        }
    }
    if let Some(img) = stacks.images.last_mut()
        && !matches!(event, Event::End(TagEnd::Image))
        && let Event::Text(t) | Event::Code(t) = event
    {
        img.alt.push_str(t);
    }
}

fn record_full_event(
    text: &str,
    event: Event<'_>,
    range: Range<usize>,
    stacks: &mut ScanStacks,
    out: &mut RawInlineSyntax,
) {
    match event {
        Event::Start(Tag::Superscript | Tag::Subscript) => out.scripts.push(range),
        Event::InlineHtml(_) => out.html.push(range),
        Event::FootnoteReference(_) => out.footnotes.push(range),
        Event::Start(Tag::Strong | Tag::Emphasis | Tag::Strikethrough) => {
            let kind = match event {
                Event::Start(Tag::Strong) => MarkDelimiterKind::Bold,
                Event::Start(Tag::Emphasis) => MarkDelimiterKind::Italic,
                _ => MarkDelimiterKind::Strike,
            };
            let slice = text.get(range.clone()).unwrap_or_default();
            let wanted = match kind {
                MarkDelimiterKind::Bold => 2,
                MarkDelimiterKind::Italic => 1,
                MarkDelimiterKind::Strike => {
                    if slice.starts_with("~~") && slice.ends_with("~~") {
                        2
                    } else {
                        1
                    }
                }
                _ => 0,
            };
            let open_offset: usize = stacks
                .marks
                .iter()
                .rev()
                .take_while(|m| m.full_start == range.start)
                .map(|m| m.len)
                .sum();
            let open_start = (range.start + open_offset).min(range.end);
            let open_end = (open_start + wanted).min(range.end);
            stacks.marks.push(OpenMark {
                kind,
                full_start: range.start,
                full_end: range.end,
                len: open_end - open_start,
                open: open_start..open_end,
            });
        }
        Event::End(TagEnd::Strong | TagEnd::Emphasis | TagEnd::Strikethrough) => {
            let expected = match event {
                Event::End(TagEnd::Strong) => MarkDelimiterKind::Bold,
                Event::End(TagEnd::Emphasis) => MarkDelimiterKind::Italic,
                _ => MarkDelimiterKind::Strike,
            };
            if let Some(pos) = stacks.marks.iter().rposition(|m| m.kind == expected) {
                let item = stacks.marks.remove(pos);
                let close_offset: usize = stacks
                    .marks
                    .iter()
                    .skip(pos)
                    .filter(|m| m.full_end == item.full_end)
                    .map(|m| m.len)
                    .sum();
                let close_end = item.full_end.saturating_sub(close_offset);
                let close_start = close_end.saturating_sub(item.len);
                if item.open.end <= close_start
                    && is_valid_delimiter_pair(
                        text,
                        item.kind,
                        &item.open,
                        &(close_start..close_end),
                    )
                {
                    out.marks.push(RawMarkSpan {
                        kind: item.kind,
                        open: item.open,
                        close: close_start..close_end,
                    });
                }
            }
        }
        Event::Code(_) => {
            if let Some(slice) = text.get(range.clone()) {
                let open_len = slice.bytes().take_while(|&b| b == b'`').count();
                let close_len = slice.bytes().rev().take_while(|&b| b == b'`').count();
                if open_len > 0
                    && open_len == close_len
                    && range.start + open_len <= range.end - close_len
                {
                    out.marks.push(RawMarkSpan {
                        kind: MarkDelimiterKind::Code,
                        open: range.start..range.start + open_len,
                        close: range.end - close_len..range.end,
                    });
                }
            }
        }
        Event::InlineMath(tex) => {
            let tex_range = math_tex_range(text, &range);
            out.maths.push(RawMathSpan {
                full: range,
                tex: tex_range,
                tex_text: tex.into_string(),
                display: false,
            });
        }
        Event::DisplayMath(tex) => {
            let tex_range = math_tex_range(text, &range);
            out.maths.push(RawMathSpan {
                full: range,
                tex: tex_range,
                tex_text: tex.into_string(),
                display: true,
            });
        }
        Event::Start(Tag::Link {
            link_type,
            dest_url,
            ..
        }) => {
            stacks.links.push(OpenLink {
                full: range.clone(),
                target: dest_url.into_string(),
                label: String::new(),
                child_max_end: (range.start + 1).min(range.end),
                is_wiki: matches!(link_type, LinkType::WikiLink { .. }),
            });
        }
        Event::End(TagEnd::Link) => {
            if let Some(link) = stacks.links.pop()
                && link.full.start < link.full.end
            {
                let slice = text.get(link.full.clone()).unwrap_or_default();
                let suffix_candidate = text
                    .get(link.child_max_end..link.full.end)
                    .unwrap_or_default();
                if !link.is_wiki
                    && slice.starts_with('[')
                    && suffix_candidate.starts_with("](")
                    && suffix_candidate.ends_with(')')
                {
                    let prefix = link.full.start..link.full.start + 1;
                    let text_range = prefix.end..link.child_max_end;
                    let suffix = link.child_max_end..link.full.end;
                    let url_start = link.child_max_end + 2;
                    let url_end = suffix_url_end(text, url_start, link.full.end - 1);
                    out.links.push(RawLinkSpan {
                        full: link.full,
                        prefix,
                        text: text_range,
                        suffix,
                        url: url_start..url_end,
                        label: link.label,
                        target: link.target,
                        editable: true,
                    });
                } else {
                    out.links.push(RawLinkSpan {
                        full: link.full.clone(),
                        prefix: link.full.start..link.full.start,
                        text: link.full.clone(),
                        suffix: link.full.end..link.full.end,
                        url: link.full.end..link.full.end,
                        label: link.label,
                        target: link.target,
                        editable: false,
                    });
                }
            }
        }
        Event::Start(Tag::Image { dest_url, .. }) => {
            stacks.images.push(OpenImage {
                full: range,
                url: dest_url.into_string(),
                alt: String::new(),
            });
        }
        Event::End(TagEnd::Image) => {
            if let Some(img) = stacks.images.pop() {
                out.images.push(RawImageSpan {
                    full: img.full,
                    url: img.url,
                    alt: img.alt,
                });
            }
        }
        _ => {}
    }
}

fn append_extension_syntax<const FULL: bool>(
    text: &str,
    opts: ParseOptions,
    code_ranges: &mut [Range<usize>],
    out: &mut RawInlineSyntax,
) {
    let eff = opts.effective();
    code_ranges.sort_unstable_by_key(|r| r.end);
    let inside_code_or_escaped = |at: usize| {
        let i = code_ranges.partition_point(|r| r.end <= at);
        code_ranges.get(i).is_some_and(|r| r.contains(&at)) || super::mark::escaped(text, at)
    };

    if eff.highlight {
        for [open, close] in super::mark::pairs(text, inside_code_or_escaped) {
            out.elements.push(InlineElement {
                range: open.start..close.end,
                kind: InlineElementKind::Normal,
            });
            if FULL
                && !overlaps_existing(&out.marks, &open)
                && !overlaps_existing(&out.marks, &close)
            {
                out.marks.push(RawMarkSpan {
                    kind: MarkDelimiterKind::Highlight,
                    open,
                    close,
                });
            }
        }
    }

    if eff.comments {
        for range in super::comment::pairs(text, inside_code_or_escaped) {
            out.elements.push(InlineElement {
                range: range.clone(),
                kind: InlineElementKind::Normal,
            });
            if FULL {
                out.comments.push(range);
            }
        }
    }

    for span in super::emphasis::pairs(text, inside_code_or_escaped) {
        out.elements.push(InlineElement {
            range: span.open.start..span.close.end,
            kind: InlineElementKind::Normal,
        });
        if !FULL
            || overlaps_existing(&out.marks, &span.open)
            || overlaps_existing(&out.marks, &span.close)
        {
            continue;
        }
        let Some(open_str) = text.get(span.open.clone()) else {
            continue;
        };
        if open_str == "***" && span.open.len() == 3 && span.close.len() == 3 {
            out.marks.push(RawMarkSpan {
                kind: MarkDelimiterKind::Italic,
                open: span.open.start..span.open.start + 1,
                close: span.close.start + 2..span.close.end,
            });
            out.marks.push(RawMarkSpan {
                kind: MarkDelimiterKind::Bold,
                open: span.open.start + 1..span.open.end,
                close: span.close.start..span.close.start + 2,
            });
        } else {
            let kind = match open_str {
                "**" => MarkDelimiterKind::Bold,
                "*" => MarkDelimiterKind::Italic,
                "~~" => MarkDelimiterKind::Strike,
                _ => continue,
            };
            out.marks.push(RawMarkSpan {
                kind,
                open: span.open,
                close: span.close,
            });
        }
    }
}

fn is_valid_delimiter_pair(
    text: &str,
    kind: MarkDelimiterKind,
    open: &Range<usize>,
    close: &Range<usize>,
) -> bool {
    let (Some(o), Some(c)) = (text.get(open.clone()), text.get(close.clone())) else {
        return false;
    };
    match kind {
        MarkDelimiterKind::Bold => matches!(o, "**" | "__") && o == c,
        MarkDelimiterKind::Italic => matches!(o, "*" | "_") && o == c,
        MarkDelimiterKind::Strike => matches!(o, "~~" | "~") && o == c,
        MarkDelimiterKind::Highlight => o == "==" && c == "==",
        MarkDelimiterKind::Code => !o.is_empty() && o == c && o.bytes().all(|b| b == b'`'),
    }
}

fn overlaps_existing(marks: &[RawMarkSpan], range: &Range<usize>) -> bool {
    marks.iter().any(|m| {
        (m.open.start < range.end && range.start < m.open.end)
            || (m.close.start < range.end && range.start < m.close.end)
    })
}

fn suffix_url_end(text: &str, start: usize, limit: usize) -> usize {
    let slice = text.get(start..limit).unwrap_or_default();
    if let Some(rel) = slice.find(char::is_whitespace) {
        start + rel
    } else {
        limit
    }
}

fn math_tex_range(text: &str, full: &Range<usize>) -> Range<usize> {
    let slice = text.get(full.clone()).unwrap_or_default();
    if slice.len() >= 4
        && ((slice.starts_with("$$") && slice.ends_with("$$"))
            || (slice.starts_with("\\(") && slice.ends_with("\\)"))
            || (slice.starts_with("\\[") && slice.ends_with("\\]")))
    {
        full.start + 2..full.end - 2
    } else if slice.starts_with('$') && slice.ends_with('$') && slice.len() >= 2 {
        full.start + 1..full.end - 1
    } else {
        full.clone()
    }
}

/// 若单行以有序/无序/任务列表记号开头，返回前缀结束（正文首个字节）在 `line` 中的偏移。
pub fn list_prefix_end(line: &str) -> Option<usize> {
    let parsed = super::enter::parse(line);
    parsed.marker.as_ref().map(|marker| {
        let bullet_start = parsed.quote.len() + parsed.indent.len();
        let task_bytes = if marker.task { 4 } else { 0 };
        (bullet_start + marker.bullet.len() + marker.gap.len() + task_bytes).min(line.len())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inspects_scripts_html_footnotes_comments_wiki_and_elements() {
        let text = "a ^2^ <b>hi</b> [^1] %%note%% [[target|alias]] **bold** `code` ![alt](img.png)\n\n[^1]: note";
        let syntax = inspect_inline_syntax(text, ParseOptions::default());

        assert_eq!(syntax.scripts.len(), 1);
        assert_eq!(&text[syntax.scripts[0].clone()], "^2^");

        assert_eq!(syntax.html.len(), 2);
        assert_eq!(&text[syntax.html[0].clone()], "<b>");
        assert_eq!(&text[syntax.html[1].clone()], "</b>");

        assert_eq!(syntax.footnotes.len(), 1);
        assert_eq!(&text[syntax.footnotes[0].clone()], "[^1]");

        assert_eq!(syntax.comments.len(), 1);
        assert_eq!(&text[syntax.comments[0].clone()], "%%note%%");

        assert_eq!(syntax.links.len(), 1);
        assert_eq!(syntax.links[0].target, "target");
        assert_eq!(syntax.links[0].label, "alias");
        assert!(!syntax.links[0].editable);

        assert!(
            syntax
                .elements
                .iter()
                .any(|el| el.kind == InlineElementKind::Code && &text[el.range.clone()] == "`code`")
        );
        assert!(syntax.elements.iter().any(|el| {
            el.kind == InlineElementKind::Image && &text[el.range.clone()] == "![alt](img.png)"
        }));
        assert!(syntax.elements.iter().any(
            |el| el.kind == InlineElementKind::Normal && &text[el.range.clone()] == "%%note%%"
        ));
    }

    #[test]
    fn inspect_inline_elements_matches_full_syntax_elements() {
        let text = "a ==mark== ^2^ ~sub~ <b>hi</b> [^1] %%note%% [[target|alias]] [web](https://example.com) **bold** *em* ~~del~~ `code` $x+1$ ![alt](img.png)\n\n[^1]: note";
        for opts in [
            ParseOptions::default(),
            ParseOptions {
                strict_mode: true,
                ..ParseOptions::default()
            },
        ] {
            assert_eq!(
                inspect_inline_elements(text, opts),
                inspect_inline_syntax(text, opts).elements
            );
        }
    }
}
