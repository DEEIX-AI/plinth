//! 行内 Markdown 语法定界符、链接、公式、图片、注释与脚注区间的统一只读扫描器。
//!
//! 供 [`super::reveal`]、[`super::clipboard`] 与无语法编辑内核复用同一份区间表，确保渲染、
//! 光标显露、选区扩展与无缝导航对语法边界的判定完全一致。

use std::ops::Range;

use pulldown_cmark::{Event, LinkType, Tag, TagEnd};

use super::ParseOptions;

mod fragment;
pub use fragment::InlineFragment;

/// 可由工具栏/输入无痕管理的行内格式定界符种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MarkDelimiterKind {
    /// 粗体（`**` 或 `__`）。
    Bold,
    /// 斜体（`*` 或 `_`）。
    Italic,
    /// 删除线（`~~` 或 `~`）。
    Strike,
    /// 高亮（`==`）。
    Highlight,
    /// 行内代码（`` ` ``）。
    Code,
    /// 上标（`^`）。
    Superscript,
    /// 下标（`~`）。
    Subscript,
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
            Self::Superscript => "^",
            Self::Subscript => "~",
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
            "^" => Some(Self::Superscript),
            "~" => Some(Self::Subscript),
            _ => None,
        }
    }
}

/// 一对成对行内格式定界符在原文中的精确字节位置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawMarkSpan {
    /// 格式种类。
    pub kind: MarkDelimiterKind,
    /// 外层显露范围（连续同字符定界符组如 `***abc***` 共用整组外缘，其余等同于 `open.start..close.end`）。
    pub full: Range<usize>,
    /// 左定界符字节范围。
    pub open: Range<usize>,
    /// 右定界符字节范围。
    pub close: Range<usize>,
    /// 去除定界符（以及行内代码两端对称单空格填充）后的可见内容字节范围。
    pub visible: Range<usize>,
}

/// 正文中的一个行内链接及其各部分字节范围。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawLinkSpan {
    /// 整个链接语法（如 `[text](url)`、`[[note|alias]]`、`<https://...>`、`[text][ref]`）的字节范围。
    pub full: Range<usize>,
    /// 左前缀定界符字节范围（如 `[`、`[[`、`[[note|`、`<`）。
    pub prefix: Range<usize>,
    /// 可见文字区域的字节范围。
    pub text: Range<usize>,
    /// 右后缀定界符字节范围（如 `](url)`、`]]`、`>`、`][ref]`）。
    pub suffix: Range<usize>,
    /// URL 或目标路径的字节范围。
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
    /// 替代文字在原文中的字节范围（存在可见文字时非空）。
    pub visible: Option<Range<usize>>,
    /// 图片地址。
    pub url: String,
    /// 替代文字。
    pub alt: String,
}

/// 单块正文中解析出的全部行内语法区间集合。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RawInlineSyntax {
    /// 所有行内成对定界符（粗体、斜体、删除线、高亮、行内代码、上下标）。
    pub marks: Vec<RawMarkSpan>,
    /// 所有行内链接。
    pub links: Vec<RawLinkSpan>,
    /// 所有行内/显示数学公式。
    pub maths: Vec<RawMathSpan>,
    /// 所有行内图片。
    pub images: Vec<RawImageSpan>,
    /// 所有行内注释（`%%…%%`，仅在启用 `comments` 时产生）。
    pub comments: Vec<Range<usize>>,
    /// 所有脚注引用（`[^id]`）。
    pub footnotes: Vec<Range<usize>>,
    /// 所有行内 HTML 标签（`<kbd>`、`<br>` 等）。
    pub html_tags: Vec<Range<usize>>,
}

/// 去掉续行开头引用 `>` 和缩进后的原文，以及它与原文之间的字节偏移映射。
pub(crate) struct StrippedLines {
    pub(crate) plain: String,
    /// 各行在 `plain` 和原文中的起点（字节偏移）。
    starts: Vec<(usize, usize)>,
}

impl StrippedLines {
    /// 返回去掉续行开头 `>` 和缩进后的文字，并记下各行在两个字符串中的起点。
    pub(crate) fn strip(text: &str, leading_quote: bool) -> Self {
        Self::strip_preserving(text, leading_quote, &[])
    }

    /// 已按完整容器解析的正文可能保留额外空格，甚至包含字面量 `>`。
    /// 一个原文映射段中的字节必须在去前缀后仍然连续。
    pub(crate) fn strip_preserving(text: &str, leading_quote: bool, mapped: &[bool]) -> Self {
        let mut plain = String::with_capacity(text.len());
        let mut starts = Vec::new();
        let mut start = 0;
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                plain.push('\n');
            }
            let skip = if i == 0 && !leading_quote {
                0
            } else {
                line.len() - line.trim_start_matches([' ', '\t', '>']).len()
            };
            let skip = mapped
                .get(start..start + skip)
                .and_then(|prefix| prefix.iter().position(|&keep| keep))
                .unwrap_or(skip);
            starts.push((plain.len(), start + skip));
            plain.push_str(&line[skip..]);
            start += line.len() + 1;
        }
        Self { plain, starts }
    }

    /// 返回 `plain` 中的位置在原文中的位置；行间的换行对应原文的换行。
    pub(crate) fn to_text(&self, at: usize) -> usize {
        let i = self
            .starts
            .partition_point(|&(p, _)| p <= at)
            .saturating_sub(1);
        let (p, t) = self.starts[i];
        t + (at - p)
    }

    /// 返回原文中的位置在 `plain` 中的位置；位于已去掉的行首标记中时取该行的开头。
    pub(crate) fn to_plain(&self, at: usize) -> usize {
        let i = self.starts.partition_point(|&(_, t)| t <= at);
        let Some(line) = i.checked_sub(1) else {
            return 0;
        };
        let (p, t) = self.starts[line];
        let next = self.starts.get(i).map_or(usize::MAX, |&(p, _)| p);
        (p + (at - t)).min(next)
    }

    /// 把 `plain` 中的字节范围映射回原文；非空范围按末字节前移 1 后再加 1，避免跨过下一行被剥离的引用前缀。
    pub(crate) fn to_text_range(&self, range: Range<usize>) -> Range<usize> {
        if range.start < range.end {
            self.to_text(range.start)..(self.to_text(range.end - 1) + 1)
        } else {
            let p = self.to_text(range.start);
            p..p
        }
    }
}

struct OpenMark {
    kind: MarkDelimiterKind,
    full_start: usize,
    full_end: usize,
    len: usize,
    open: Range<usize>,
}

struct OpenLink {
    id: usize,
    link_type: LinkType,
    full: Range<usize>,
    target: String,
    label: String,
    child_max_end: usize,
}

struct OpenImage {
    full: Range<usize>,
    visible: Option<Range<usize>>,
    url: String,
    alt: String,
}

/// 查询给定原文字节所在的有效脚注引用。保留容器前缀与块边界，
/// 例如引用中的围栏不一定会吞掉文末的定义。
pub fn footnote_reference_at(text: &str, at: usize, opts: ParseOptions) -> Option<Range<usize>> {
    crate::note_links::events_with(text, opts).find_map(|(event, range)| {
        (range.contains(&at) && matches!(event, Event::FootnoteReference(_))).then_some(range)
    })
}

/// 扫描文本块 `text` 中的行内语法区间在原文中的精确字节位置。
///
/// 若多行叶子块首行不含引用 `>` 而续行包含引用 `>`（如 `前 **甲\n> 乙** 后`），
/// 会先剥离续行引用前缀后统一扫描，再将所有区间精确映射回 `text`。
pub fn inspect_inline_syntax(text: &str, opts: ParseOptions) -> RawInlineSyntax {
    inspect_prose(text, |plain| inspect_plain_inline_syntax(plain, opts))
}

impl super::Markdown {
    /// 在段落内识别 `[文字][标签]`、`[文字][]` 和 `[文字]` 的文字边界。`at` 是相对于
    /// 段落的字节位置。由原文解析器使用本篇的定义表处理转义、大小写和嵌套。
    /// `original` 是解析时的正文，`text` 是该段当前的完整原文。调用方
    /// 还需按当前原文确认段落范围，确保所有修改都在同一正文段之内。
    pub fn reference_at(
        &self,
        original: &super::LeafRange,
        text: &str,
        at: usize,
    ) -> Option<RawLinkSpan> {
        self.reference_within(original, original.range.clone(), text, at)
    }

    /// 从解析确认的完整格式片段查询引用。仅用替换前的片段计算整篇的引用预算，
    /// 段落其余部分的左括号仍占用原有额度。`at` 相对当前片段开头。
    pub fn reference_within(
        &self,
        original: &super::LeafRange,
        fragment: Range<usize>,
        text: &str,
        at: usize,
    ) -> Option<RawLinkSpan> {
        if !original.kind.is_prose()
            || fragment.start < original.range.start
            || fragment.end > original.range.end
            || fragment.is_empty()
            || !(text.get(at..)?.starts_with(']') || text.get(..at)?.ends_with('['))
        {
            return None;
        }
        let index = self.reference_index.as_ref()?;
        // 即便只改了一段，新增方括号也可能超过整篇的引用展开预算。
        let partial = fragment != original.range;
        index.plan(fragment, text)?;
        let scope = index.scope.clone();
        let opts = self.parse_options.effective();
        let syntax = inspect_prose(text, |plain| {
            let mut definitions = super::references::Capture::new(Some(scope));
            let events =
                super::math_source::configured_events(plain, opts, None, Some(&mut definitions));
            scan_events(
                plain,
                opts,
                super::note_links::events_stream(events, plain, opts.wiki_links),
            )
        });
        syntax.links.into_iter().find(|link| {
            // 空文字没有显示范围，局部映射不能把新写的一颗左括号认成另一条链接。
            (!partial || !link.text.is_empty())
                && ((link.text.end == at && link.suffix.start == at)
                    || (link.text.start == at && link.prefix.end == at))
                && text
                    .get(link.suffix.clone())
                    .is_some_and(|s| s == "]" || s.starts_with("]["))
        })
    }
}

fn inspect_prose(text: &str, scan: impl FnOnce(&str) -> RawInlineSyntax) -> RawInlineSyntax {
    let has_continuation_quote = {
        let mut lines = text.split('\n');
        let first_quoted = lines
            .next()
            .is_some_and(|l| l.trim_start_matches([' ', '\t']).starts_with('>'));
        !first_quoted && lines.any(|l| l.trim_start_matches([' ', '\t']).starts_with('>'))
    };
    if has_continuation_quote {
        let stripped = StrippedLines::strip(text, false);
        let mut syntax = scan(&stripped.plain);
        remap_syntax(&mut syntax, &stripped);
        syntax
    } else {
        scan(text)
    }
}

/// 扫描已经剥离续行引用前缀的纯段落/行内片段。
pub(crate) fn inspect_plain_inline_syntax(plain: &str, opts: ParseOptions) -> RawInlineSyntax {
    let eff = opts.effective();
    scan_events(plain, eff, crate::note_links::events_with(plain, eff))
}

/// 生成表格单元格专用的行内事件流（前置 `"x "` 避免首字符 `# ` / `- ` / `> ` 被误判为块级标记，
/// 并从所有返回事件及范围中排除该占位前缀）。
pub(crate) fn cell_events_with(
    text: &str,
    opts: ParseOptions,
) -> Vec<(Event<'static>, Range<usize>)> {
    const PREFIX: &str = "x ";
    let wrapped = format!("{PREFIX}{text}");
    let eff = opts.effective();
    crate::note_links::events_with(&wrapped, eff)
        .filter_map(|(event, range)| {
            let event = match event {
                Event::Text(value) if range.start < PREFIX.len() => {
                    let body = value.get(PREFIX.len() - range.start..)?;
                    if body.is_empty() {
                        return None;
                    }
                    Event::Text(body.to_owned().into())
                }
                other => other.into_static(),
            };
            Some((
                event,
                range.start.saturating_sub(PREFIX.len())..range.end.saturating_sub(PREFIX.len()),
            ))
        })
        .collect()
}

/// 扫描单个表格单元格内的行内语法区间，保持单元格首部的 `# ` / `- ` / `> ` 为字面量。
pub fn inspect_cell_inline_syntax(text: &str, opts: ParseOptions) -> RawInlineSyntax {
    let eff = opts.effective();
    let events = cell_events_with(text, eff);
    scan_events(text, eff, events.into_iter())
}

fn remap_syntax(syntax: &mut RawInlineSyntax, lines: &StrippedLines) {
    for m in &mut syntax.marks {
        m.full = lines.to_text_range(m.full.clone());
        m.open = lines.to_text_range(m.open.clone());
        m.close = lines.to_text_range(m.close.clone());
        m.visible = lines.to_text_range(m.visible.clone());
    }
    for l in &mut syntax.links {
        l.full = lines.to_text_range(l.full.clone());
        l.prefix = lines.to_text_range(l.prefix.clone());
        l.text = lines.to_text_range(l.text.clone());
        l.suffix = lines.to_text_range(l.suffix.clone());
        l.url = lines.to_text_range(l.url.clone());
    }
    for m in &mut syntax.maths {
        m.full = lines.to_text_range(m.full.clone());
        m.tex = lines.to_text_range(m.tex.clone());
    }
    for img in &mut syntax.images {
        img.full = lines.to_text_range(img.full.clone());
        if let Some(vis) = &mut img.visible {
            *vis = lines.to_text_range(vis.clone());
        }
    }
    for c in &mut syntax.comments {
        *c = lines.to_text_range(c.clone());
    }
    for f in &mut syntax.footnotes {
        *f = lines.to_text_range(f.clone());
    }
    for h in &mut syntax.html_tags {
        *h = lines.to_text_range(h.clone());
    }
}

fn scan_events<'a>(
    text: &str,
    eff: ParseOptions,
    events: impl Iterator<Item = (Event<'a>, Range<usize>)>,
) -> RawInlineSyntax {
    let mut out = RawInlineSyntax::default();
    let mut mark_stack: Vec<OpenMark> = Vec::new();
    let mut link_stack: Vec<OpenLink> = Vec::new();
    let mut image_stack: Vec<OpenImage> = Vec::new();
    let mut prose_chunks: Vec<(Range<usize>, usize)> = Vec::new();
    let mut literal_block: Option<TagEnd> = None;
    let mut next_link_id = 1usize;

    for (event, range) in events {
        if let Some(end) = literal_block {
            if matches!(event, Event::End(e) if e == end) {
                literal_block = None;
            }
            continue;
        }
        if let Event::Start(tag @ (Tag::CodeBlock(_) | Tag::MetadataBlock(_) | Tag::HtmlBlock)) =
            &event
        {
            literal_block = Some(tag.to_end());
            continue;
        }

        if let Some(link) = link_stack.last_mut()
            && !matches!(event, Event::End(TagEnd::Link))
            && range.end <= link.full.end
        {
            match &event {
                Event::Text(t) | Event::Code(t) | Event::InlineMath(t) => {
                    link.label.push_str(t);
                    link.child_max_end = link.child_max_end.max(range.end);
                }
                Event::DisplayMath(_)
                | Event::InlineHtml(_)
                | Event::FootnoteReference(_)
                | Event::SoftBreak
                | Event::HardBreak
                | Event::End(_) => {
                    link.child_max_end = link.child_max_end.max(range.end);
                }
                _ => {}
            }
        }
        if let Some(img) = image_stack.last_mut()
            && !matches!(event, Event::End(TagEnd::Image))
            && range.end <= img.full.end
        {
            match &event {
                Event::Text(t) => {
                    img.alt.push_str(t);
                    extend_opt_range(&mut img.visible, range.clone());
                }
                Event::Code(t) => {
                    img.alt.push_str(t);
                    extend_opt_range(&mut img.visible, code_visible_range(text, &range));
                }
                _ => {}
            }
        }

        let in_autolink = link_stack
            .iter()
            .any(|l| matches!(l.link_type, LinkType::Autolink | LinkType::Email));
        let current_link_group = link_stack.last().map_or(0, |l| l.id);

        match event {
            Event::Text(_) => {
                if image_stack.is_empty() && !in_autolink && !range.is_empty() {
                    push_prose_chunk(
                        text,
                        &mut prose_chunks,
                        range,
                        current_link_group,
                        eff.autolink,
                    );
                }
            }
            Event::Start(
                Tag::Strong
                | Tag::Emphasis
                | Tag::Strikethrough
                | Tag::Superscript
                | Tag::Subscript,
            ) => {
                let kind = match event {
                    Event::Start(Tag::Strong) => MarkDelimiterKind::Bold,
                    Event::Start(Tag::Emphasis) => MarkDelimiterKind::Italic,
                    Event::Start(Tag::Strikethrough) => MarkDelimiterKind::Strike,
                    Event::Start(Tag::Superscript) => MarkDelimiterKind::Superscript,
                    _ => MarkDelimiterKind::Subscript,
                };
                let slice = text.get(range.clone()).unwrap_or_default();
                let wanted = match kind {
                    MarkDelimiterKind::Bold => 2,
                    MarkDelimiterKind::Italic
                    | MarkDelimiterKind::Superscript
                    | MarkDelimiterKind::Subscript => 1,
                    MarkDelimiterKind::Strike => {
                        if slice.starts_with("~~") && slice.ends_with("~~") {
                            2
                        } else {
                            1
                        }
                    }
                    _ => 0,
                };
                let open_offset: usize = mark_stack
                    .iter()
                    .rev()
                    .take_while(|m| m.full_start == range.start)
                    .map(|m| m.len)
                    .sum();
                let open_start = (range.start + open_offset).min(range.end);
                let open_end = (open_start + wanted).min(range.end);
                mark_stack.push(OpenMark {
                    kind,
                    full_start: range.start,
                    full_end: range.end,
                    len: open_end - open_start,
                    open: open_start..open_end,
                });
            }
            Event::End(
                TagEnd::Strong
                | TagEnd::Emphasis
                | TagEnd::Strikethrough
                | TagEnd::Superscript
                | TagEnd::Subscript,
            ) => {
                let expected = match event {
                    Event::End(TagEnd::Strong) => MarkDelimiterKind::Bold,
                    Event::End(TagEnd::Emphasis) => MarkDelimiterKind::Italic,
                    Event::End(TagEnd::Strikethrough) => MarkDelimiterKind::Strike,
                    Event::End(TagEnd::Superscript) => MarkDelimiterKind::Superscript,
                    _ => MarkDelimiterKind::Subscript,
                };
                if let Some(pos) = mark_stack.iter().rposition(|m| m.kind == expected) {
                    let item = mark_stack.remove(pos);
                    let close_offset: usize = mark_stack[..pos]
                        .iter()
                        .rev()
                        .take_while(|m| m.full_end == item.full_end)
                        .map(|m| m.len)
                        .sum();
                    let close_end = item.full_end.saturating_sub(close_offset);
                    let close_start = close_end.saturating_sub(item.len);
                    let close = close_start..close_end;
                    if item.open.end <= close_start
                        && is_valid_delimiter_pair(text, item.kind, &item.open, &close)
                    {
                        let visible = item.open.end..close.start;
                        let full = item.open.start..close.end;
                        out.marks.push(RawMarkSpan {
                            kind: item.kind,
                            full,
                            open: item.open,
                            close,
                            visible,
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
                        let open = range.start..range.start + open_len;
                        let close = range.end - close_len..range.end;
                        let visible = code_visible_range(text, &range);
                        out.marks.push(RawMarkSpan {
                            kind: MarkDelimiterKind::Code,
                            full: range,
                            open,
                            close,
                            visible,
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
            Event::FootnoteReference(_) => {
                out.footnotes.push(range);
            }
            Event::InlineHtml(_) => {
                out.html_tags.push(range);
            }
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                ..
            }) => {
                let id = next_link_id;
                next_link_id += 1;
                link_stack.push(OpenLink {
                    id,
                    link_type,
                    full: range.clone(),
                    target: dest_url.into_string(),
                    label: String::new(),
                    child_max_end: (range.start + 1).min(range.end),
                });
            }
            Event::End(TagEnd::Link) => {
                if let Some(link) = link_stack.pop()
                    && link.full.start < link.full.end
                {
                    out.links.push(build_link_span(text, link));
                }
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                image_stack.push(OpenImage {
                    full: range,
                    visible: None,
                    url: dest_url.into_string(),
                    alt: String::new(),
                });
            }
            Event::End(TagEnd::Image) => {
                if let Some(img) = image_stack.pop() {
                    out.images.push(RawImageSpan {
                        full: img.full,
                        visible: img.visible,
                        url: img.url,
                        alt: img.alt,
                    });
                }
            }
            _ => {}
        }
    }

    prose_chunks.sort_unstable_by_key(|(r, _)| r.end);
    let is_unprotected =
        |at: usize| prose_group_at(&prose_chunks, at).is_some() && !super::mark::escaped(text, at);
    let protected_pair = |at: usize| !is_unprotected(at) || !is_unprotected(at + 1);

    if eff.highlight {
        for [open, close] in super::mark::pairs(text, protected_pair) {
            if !overlaps_existing(&out.marks, &open) && !overlaps_existing(&out.marks, &close) {
                let full = open.start..close.end;
                let visible = open.end..close.start;
                out.marks.push(RawMarkSpan {
                    kind: MarkDelimiterKind::Highlight,
                    full,
                    open,
                    close,
                    visible,
                });
            }
        }
    }

    if eff.comments {
        for range in super::comment::pairs(text, protected_pair) {
            if range.len() >= 4
                && !overlaps_existing(&out.marks, &(range.start..range.start + 2))
                && !overlaps_existing(&out.marks, &(range.end - 2..range.end))
            {
                out.comments.push(range);
            }
        }
        out.comments.sort_unstable_by_key(|r| r.start);
    }

    let in_comment = |at: usize| {
        let i = out.comments.partition_point(|r| r.end <= at);
        out.comments.get(i).is_some_and(|r| r.contains(&at))
    };
    let emphasis_inside = |at: usize| !is_unprotected(at) || in_comment(at);

    for span in super::emphasis::pairs(text, emphasis_inside) {
        if prose_group_at(&prose_chunks, span.open.start)
            != prose_group_at(&prose_chunks, span.close.start)
        {
            continue;
        }
        if overlaps_existing(&out.marks, &span.open) || overlaps_existing(&out.marks, &span.close) {
            continue;
        }
        let Some(open_str) = text.get(span.open.clone()) else {
            continue;
        };
        if open_str == "***" && span.open.len() == 3 && span.close.len() == 3 {
            let group_full = span.open.start..span.close.end;
            let italic_open = span.open.start..span.open.start + 1;
            let italic_close = span.close.start + 2..span.close.end;
            let bold_open = span.open.start + 1..span.open.end;
            let bold_close = span.close.start..span.close.start + 2;
            out.marks.push(RawMarkSpan {
                kind: MarkDelimiterKind::Italic,
                full: group_full.clone(),
                visible: italic_open.end..italic_close.start,
                open: italic_open,
                close: italic_close,
            });
            out.marks.push(RawMarkSpan {
                kind: MarkDelimiterKind::Bold,
                full: group_full,
                visible: bold_open.end..bold_close.start,
                open: bold_open,
                close: bold_close,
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
                full: span.open.start..span.close.end,
                visible: span.open.end..span.close.start,
                open: span.open,
                close: span.close,
            });
        }
    }

    propagate_shared_delimiter_group_full(&mut out.marks, text);
    out.marks
        .sort_unstable_by_key(|m| (m.open.start, m.close.end));
    out.links.sort_unstable_by_key(|l| l.full.start);
    out.maths.sort_unstable_by_key(|m| m.full.start);
    out.images.sort_unstable_by_key(|img| img.full.start);
    out.footnotes.sort_unstable_by_key(|r| r.start);
    out.html_tags.sort_unstable_by_key(|r| r.start);
    out
}

pub(super) fn push_prose_chunk(
    text: &str,
    chunks: &mut Vec<(Range<usize>, usize)>,
    range: Range<usize>,
    group: usize,
    autolink: bool,
) {
    let push_merged = |chunks: &mut Vec<(Range<usize>, usize)>, sub: Range<usize>| {
        if sub.is_empty() {
            return;
        }
        if let Some((last_r, last_g)) = chunks.last_mut()
            && *last_g == group
            && last_r.end == sub.start
        {
            last_r.end = sub.end;
        } else {
            chunks.push((sub, group));
        }
    };

    if !autolink || group != 0 || !super::autolink::candidate(&text[range.clone()]) {
        push_merged(chunks, range);
        return;
    }

    let mut at = range.start;
    while let Some((from, to)) = super::autolink::find(text, at, range.end) {
        if from > at {
            push_merged(chunks, at..from);
        }
        at = to;
    }
    if range.end > at {
        push_merged(chunks, at..range.end);
    }
}

pub(super) fn prose_group_at(chunks: &[(Range<usize>, usize)], at: usize) -> Option<usize> {
    let i = chunks.partition_point(|(r, _)| r.end <= at);
    let (r, group) = chunks.get(i)?;
    r.contains(&at).then_some(*group)
}

fn propagate_shared_delimiter_group_full(marks: &mut [RawMarkSpan], text: &str) {
    if marks.len() < 2 {
        return;
    }
    marks.sort_unstable_by_key(|m| (m.open.start, std::cmp::Reverse(m.close.end)));
    // 由外向内传播。相同内边界只记录最后一个外层标记，与逆序找到的最近一组一致。
    let mut groups = std::collections::HashMap::with_capacity(marks.len());
    for mark in marks {
        let Some(&ch) = text.as_bytes().get(mark.open.start) else {
            continue;
        };
        if let Some(full) = groups.get(&(mark.open.start, mark.close.end, ch)) {
            mark.full = Range::clone(full);
        }
        groups.insert((mark.open.end, mark.close.start, ch), mark.full.clone());
    }
}

fn build_link_span(text: &str, link: OpenLink) -> RawLinkSpan {
    let slice = text.get(link.full.clone()).unwrap_or_default();
    let suffix_candidate = text
        .get(link.child_max_end..link.full.end)
        .unwrap_or_default();
    let start = link.full.start;
    let end = link.full.end;

    match link.link_type {
        LinkType::WikiLink { has_pothole }
            if slice.starts_with("[[") && slice.ends_with("]]") && slice.len() >= 4 =>
        {
            let inner = &slice[2..slice.len() - 2];
            if has_pothole && let Some(pipe_rel) = inner.find('|') {
                let pipe_abs = start + 2 + pipe_rel;
                RawLinkSpan {
                    full: link.full,
                    prefix: start..(pipe_abs + 1),
                    text: (pipe_abs + 1)..(end - 2),
                    suffix: (end - 2)..end,
                    url: (start + 2)..pipe_abs,
                    label: link.label,
                    target: link.target,
                    editable: false,
                }
            } else {
                RawLinkSpan {
                    full: link.full,
                    prefix: start..(start + 2),
                    text: (start + 2)..(end - 2),
                    suffix: (end - 2)..end,
                    url: (start + 2)..(end - 2),
                    label: link.label,
                    target: link.target,
                    editable: false,
                }
            }
        }
        LinkType::Autolink | LinkType::Email
            if slice.starts_with('<') && slice.ends_with('>') && slice.len() >= 2 =>
        {
            RawLinkSpan {
                full: link.full,
                prefix: start..(start + 1),
                text: (start + 1)..(end - 1),
                suffix: (end - 1)..end,
                url: (start + 1)..(end - 1),
                label: link.label,
                target: link.target,
                editable: false,
            }
        }
        LinkType::Inline
            if slice.starts_with('[')
                && suffix_candidate.starts_with("](")
                && suffix_candidate.ends_with(')') =>
        {
            let prefix = start..(start + 1);
            let text_range = prefix.end..link.child_max_end;
            let suffix = link.child_max_end..end;
            let url_start = link.child_max_end + 2;
            let url_end = suffix_url_end(text, url_start, end - 1);
            RawLinkSpan {
                full: link.full,
                prefix,
                text: text_range,
                suffix,
                url: url_start..url_end,
                label: link.label,
                target: link.target,
                editable: true,
            }
        }
        _ if !matches!(link.link_type, LinkType::WikiLink { .. })
            && slice.starts_with('[')
            && suffix_candidate.starts_with(']') =>
        {
            let editable = suffix_candidate.starts_with("](") && suffix_candidate.ends_with(')');
            let url = if editable {
                let url_start = link.child_max_end + 2;
                url_start..suffix_url_end(text, url_start, end - 1)
            } else {
                end..end
            };
            RawLinkSpan {
                full: link.full,
                prefix: start..(start + 1),
                text: (start + 1)..link.child_max_end,
                suffix: link.child_max_end..end,
                url,
                label: link.label,
                target: link.target,
                editable,
            }
        }
        _ => RawLinkSpan {
            full: link.full.clone(),
            prefix: start..start,
            text: link.full,
            suffix: end..end,
            url: end..end,
            label: link.label,
            target: link.target,
            editable: false,
        },
    }
}

fn extend_opt_range(slot: &mut Option<Range<usize>>, range: Range<usize>) {
    if range.is_empty() {
        return;
    }
    match slot {
        Some(existing) => {
            existing.start = existing.start.min(range.start);
            existing.end = existing.end.max(range.end);
        }
        None => *slot = Some(range),
    }
}

fn code_visible_range(text: &str, range: &Range<usize>) -> Range<usize> {
    let Some(raw) = text.get(range.clone()) else {
        return range.clone();
    };
    let ticks = raw.bytes().take_while(|&b| b == b'`').count();
    if ticks == 0 || raw.len() < ticks * 2 || !raw[raw.len() - ticks..].bytes().all(|b| b == b'`') {
        return range.clone();
    }
    let mut start = range.start + ticks;
    let mut end = range.end - ticks;
    let inner = &text[start..end];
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
        MarkDelimiterKind::Superscript => o == "^" && c == "^",
        MarkDelimiterKind::Subscript => o == "~" && c == "~",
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
    crate::list_syntax::parse_list_line(line).map(|p| p.body_start())
}

#[cfg(test)]
mod tests;
