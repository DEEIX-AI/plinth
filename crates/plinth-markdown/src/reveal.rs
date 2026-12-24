//! 可编辑预览中光标所在段落或标题的排版：按样式显示（比例字体、粗体、链接），只显示光标
//! 接触到的元素的 Markdown 标记（`**`、`[文字](网址)` 的括号和网址、`` ` ``、`#`），标记以次要
//! 色排版。单击或移动光标时段落外观保持不变，阅读不受干扰；光标进入粗体后，两侧的 `**` 才显示。
//!
//! 按当前原文解析该段落，不等待后台解析，输入快于解析时结果仍然正确。显示的文字逐字对应原文，
//! 标记同样有原文位置，光标、选区和删除都作用于原文。

use std::collections::BTreeSet;
use std::ops::Range;

use pulldown_cmark::{Event, Tag, TagEnd};

use super::{Block, Builder, Inline, Run, SourceMap, Style, parse_with_options};

/// 编辑器核心 · 行内标记显隐：从当前段落或标题的原文 `text` 生成可编辑的排版块。
/// 显露标记改变的是显示文本和位置映射，不是文件内容或撤销历史。
///
/// `text` 是叶子块的原文，续行带有引用的 `>` 和列表的缩进；`caret` 是光标相对 `text` 的
/// 字节偏移，为 `None` 时不显示标记；`insert` 是输入法组字，排在光标处并加下划线，没有原文位置。
/// `leading_quote` 表示首行同样带有外层引用的前缀。
/// 对照以 `text` 的开头为准（`Inline::source` 为 0）；原文已不是段落时逐字显示，不带样式。
pub fn reveal(
    text: &str,
    caret: Option<usize>,
    insert: Option<&str>,
    leading_quote: bool,
) -> Block {
    let mut blocks = reveal_blocks(text, caret, insert, leading_quote);
    if blocks.len() == 1
        && let Some(single) = blocks.pop()
    {
        return single;
    }
    let lines = Lines::strip(text, leading_quote);
    lines.verbatim_block(caret.zip(insert))
}

/// 编辑器核心 · 多块行内标记显隐：与 [`reveal`] 相同，但当实时编辑期间（例如回车拆段、
/// 异步解析尚未追上时）原文已经拆成多个段落或标题，逐块保持富文本排版，仅对光标所在块
/// 显露接触到的语法标记，避免整段退回为未排版的纯文本源码。
pub fn reveal_blocks(
    text: &str,
    caret: Option<usize>,
    insert: Option<&str>,
    leading_quote: bool,
) -> Vec<Block> {
    reveal_blocks_with_line_breaks(text, caret, insert, leading_quote, false)
}

/// Variant of `reveal_blocks` that optionally preserves ordinary single newlines as visible breaks.
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "legacy multi-bool signature; replace when refactoring this module"
)]
pub fn reveal_blocks_with_line_breaks(
    text: &str,
    caret: Option<usize>,
    insert: Option<&str>,
    leading_quote: bool,
    preserve_line_breaks: bool,
) -> Vec<Block> {
    reveal_blocks_with_options(
        text,
        caret,
        insert,
        leading_quote,
        super::ParseOptions::with_line_breaks(preserve_line_breaks),
    )
}

/// [`reveal_blocks`] 的完整选项版本，按 [`ParseOptions`](super::ParseOptions) 决定揭示与扩展开关。
pub fn reveal_blocks_with_options(
    text: &str,
    caret: Option<usize>,
    insert: Option<&str>,
    leading_quote: bool,
    parse_options: super::ParseOptions,
) -> Vec<Block> {
    reveal_blocks_with_quote_reveal(text, caret, insert, leading_quote, parse_options, true)
}

/// [`reveal_blocks_with_options`] 的引用前缀显露控制版本；Callout 内部传入 `reveal_quote = false`，
/// 避免光标位于行首时弹出原始 `>`。
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "legacy multi-bool signature; replace when refactoring this module"
)]
pub fn reveal_blocks_with_quote_reveal(
    text: &str,
    caret: Option<usize>,
    insert: Option<&str>,
    leading_quote: bool,
    parse_options: super::ParseOptions,
    reveal_quote: bool,
) -> Vec<Block> {
    let lines = Lines::strip(text, leading_quote);
    lines.reveal_blocks(
        text,
        caret,
        insert,
        leading_quote,
        parse_options,
        false,
        reveal_quote,
    )
}

/// 纯净写作模式下的块揭示：保持行内与块级排版外观并保留光标与组字映射，不显露语法符号（`#`、`>`、`**`、`` ` ``、`[](url)` 等）。
pub fn reveal_blocks_hidden(
    text: &str,
    caret: Option<usize>,
    insert: Option<&str>,
    leading_quote: bool,
    parse_options: super::ParseOptions,
) -> Vec<Block> {
    let lines = Lines::strip(text, leading_quote);
    lines.reveal_blocks(
        text,
        caret,
        insert,
        leading_quote,
        parse_options,
        true,
        false,
    )
}

/// Render a focused table cell with explicit [`super::ParseOptions`] and preserve literal block prefixes.
pub fn reveal_table_cell_with_options(
    text: &str,
    caret: usize,
    insert: Option<&str>,
    parse_options: super::ParseOptions,
) -> Inline {
    reveal_table_cell_with(text, caret, insert, parse_options, false)
}

/// 纯净写作模式下渲染表格单元格正文，保留光标与组字映射并隐藏行内语法符号。
pub fn reveal_table_cell_hidden(
    text: &str,
    caret: usize,
    insert: Option<&str>,
    parse_options: super::ParseOptions,
) -> Inline {
    reveal_table_cell_with(text, caret, insert, parse_options, true)
}

fn reveal_table_cell_with(
    text: &str,
    caret: usize,
    insert: Option<&str>,
    parse_options: super::ParseOptions,
    hide_syntax: bool,
) -> Inline {
    // A leading word and space force a paragraph while keeping the cell's
    // first character at an inline boundary. Exclude the prefix from every map.
    const PREFIX: &str = "x ";
    let wrapped = format!("{PREFIX}{text}");
    let events = || {
        super::source_events_with(&wrapped, parse_options).filter_map(|(event, range)| {
            let event = match event {
                Event::Text(value) if range.start < PREFIX.len() => {
                    let body = value.get(PREFIX.len() - range.start..)?;
                    if body.is_empty() {
                        return None;
                    }
                    Event::Text(body.to_owned().into())
                }
                other => other,
            };
            Some((
                event,
                range.start.saturating_sub(PREFIX.len())..range.end.saturating_sub(PREFIX.len()),
            ))
        })
    };
    // 与整表解析共用单元格语义。只有 <br> 的单元格仍包含可编辑的行。
    let mut builder = Builder {
        source: text,
        options: parse_options,
        ..Builder::default()
    };
    builder.step(Event::Start(Tag::Table(Vec::new())), 0..text.len());
    for (event, range) in events() {
        let event = match event {
            Event::Start(Tag::Paragraph) => Event::Start(Tag::TableCell),
            Event::End(TagEnd::Paragraph) => Event::End(TagEnd::TableCell),
            other => other,
        };
        builder.step(event, range);
    }
    let Some(super::Container::Table(_, _, cells, _)) = builder.stack.pop() else {
        return verbatim(text, insert.map(|text| (caret, text)), Some);
    };
    let [inline] = cells.as_slice() else {
        return verbatim(text, insert.map(|text| (caret, text)), Some);
    };
    let lines = Lines::strip(text, false);
    lines.reveal_slice(
        text,
        0..text.len(),
        0,
        0,
        inline,
        Some(caret),
        insert.map(|text| (caret, text)),
        false,
        Some(elements(text, events(), parse_options)),
        parse_options,
        hide_syntax,
        false,
    )
}

/// 在可编辑段落中补齐选区完整覆盖的隐藏标记，返回原文中的字节范围。
pub fn include_hidden_paragraph_markers(
    text: &str,
    selection: Range<usize>,
    revealed_at: Option<usize>,
    options: super::ParseOptions,
) -> Range<usize> {
    Lines::strip(text, false).include_hidden_markers(selection, revealed_at, options)
}

/// 带标记的行内元素类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ElementKind {
    Normal,
    Code,
    Image,
}

/// 带标记的行内元素在 `plain` 中的字节范围及其类别。
#[derive(Debug, Clone, PartialEq, Eq)]
struct Element {
    range: Range<usize>,
    kind: ElementKind,
}

/// 带标记的行内元素在 `plain` 中的字节范围。
///
/// 包括强调、粗体、删除线、高亮、链接、图片（标记为不展开原文）、行内代码、公式、HTML 标签和脚注引用。
fn elements<'a>(
    plain: &str,
    events: impl Iterator<Item = (Event<'a>, Range<usize>)>,
    opts: super::ParseOptions,
) -> Vec<Element> {
    let eff = opts.effective();
    let mut elements = Vec::new();
    // 行内代码和公式里的 `==`、`%%` 是文字。
    let mut code = Vec::new();
    for (event, range) in events {
        let kind = match &event {
            Event::Code(_) => ElementKind::Code,
            Event::Start(Tag::Image { .. }) => ElementKind::Image,
            _ => ElementKind::Normal,
        };
        match &event {
            Event::Code(_) | Event::InlineMath(_) | Event::DisplayMath(_) => {
                code.push(range.clone());
            }
            _ => {}
        }
        if matches!(
            &event,
            Event::Start(
                Tag::Emphasis
                    | Tag::Strong
                    | Tag::Strikethrough
                    | Tag::Superscript
                    | Tag::Subscript
                    | Tag::Link { .. }
                    | Tag::Image { .. }
            ) | Event::Code(_)
                | Event::InlineMath(_)
                | Event::DisplayMath(_)
                | Event::InlineHtml(_)
                | Event::FootnoteReference(_)
        ) {
            elements.push(Element { range, kind });
        }
    }
    code.sort_unstable_by_key(|range| range.end);
    let inside = |at| {
        let i = code.partition_point(|range| range.end <= at);
        code.get(i).is_some_and(|range| range.contains(&at)) || super::mark::escaped(plain, at)
    };
    if eff.highlight {
        elements.extend(
            super::mark::pairs(plain, inside)
                .into_iter()
                .map(|[open, close]| Element {
                    range: open.start..close.end,
                    kind: ElementKind::Normal,
                }),
        );
    }
    if eff.comments {
        elements.extend(
            super::comment::pairs(plain, inside)
                .into_iter()
                .map(|range| Element {
                    range,
                    kind: ElementKind::Normal,
                }),
        );
    }
    elements.extend(
        super::emphasis::pairs(plain, inside)
            .into_iter()
            .map(|span| Element {
                range: span.open.start..span.close.end,
                kind: ElementKind::Normal,
            }),
    );
    elements
}

/// 原文字节对应的最内层元素只在起止边界变化。保留同样长时先遇到的元素。
struct ElementIndex<'a>(Vec<(usize, Option<&'a Element>)>);

impl<'a> ElementIndex<'a> {
    fn new(ranges: &'a [Element]) -> Self {
        let mut boundaries: Vec<_> = ranges
            .iter()
            .enumerate()
            .filter(|(_, el)| !el.range.is_empty())
            .flat_map(|(i, el)| [(el.range.start, true, i), (el.range.end, false, i)])
            .collect();
        boundaries.sort_unstable();
        let mut open = BTreeSet::new();
        let mut innermost = Vec::with_capacity(boundaries.len());
        for (at, start, i) in boundaries {
            let entry = (ranges[i].range.len(), i);
            if start {
                open.insert(entry);
            } else {
                open.remove(&entry);
            }
            innermost.push((at, open.first().map(|&(_, i)| &ranges[i])));
        }
        Self(innermost)
    }

    fn at(&self, at: usize) -> Option<&'a Element> {
        let i = self.0.partition_point(|(start, _)| *start <= at);
        self.0.get(i.checked_sub(1)?)?.1
    }
}

/// 返回光标是否接触 `range`：位于其中或紧贴其两端。
fn touches(range: &Range<usize>, caret: Option<usize>) -> bool {
    caret.is_some_and(|c| range.start <= c && c <= range.end)
}

/// An existing quote prefix is editable from its first marker through the start of its text.
fn quote_at(text: &str, caret: usize, leading_quote: bool) -> Option<(&str, usize)> {
    let line = text.get(..caret)?.rfind('\n').map_or(0, |end| end + 1);
    if line == 0 && !leading_quote {
        return None;
    }
    let content = text[line..].split('\n').next()?;
    let prefix = content.trim_start_matches([' ', '\t']);
    if !prefix.starts_with('>') {
        return None;
    }
    let start = line + content.len() - prefix.len();
    let end = prefix
        .find(|c| !matches!(c, '>' | ' ' | '\t'))
        .unwrap_or(prefix.len());
    (caret <= start + end).then_some((&prefix[..end], start))
}

/// 去掉续行开头引用 `>` 和缩进后的原文，以及它与原文的对应关系。
struct Lines {
    plain: String,
    /// 各行在 `plain` 和原文中的起点（字节偏移）。
    starts: Vec<(usize, usize)>,
}

impl Lines {
    /// 返回去掉续行开头 `>` 和缩进后的文字，并记下各行在两个字符串中的起点。
    fn strip(text: &str, leading_quote: bool) -> Lines {
        let mut plain = String::with_capacity(text.len());
        let mut starts = Vec::new();
        let mut start = 0;
        for (i, line) in text.split('\n').enumerate() {
            // 段落续行开头的 `>` 只能视为引用标记，否则该行将开始一个新的引用。
            if i > 0 {
                plain.push('\n');
            }
            let skip = if i == 0 && !leading_quote {
                0
            } else {
                line.len() - line.trim_start_matches([' ', '\t', '>']).len()
            };
            starts.push((plain.len(), start + skip));
            plain.push_str(&line[skip..]);
            start += line.len() + 1;
        }
        Lines { plain, starts }
    }

    /// 返回 `plain` 中的位置在原文中的位置；行间的换行对应原文的换行。
    fn to_text(&self, at: usize) -> usize {
        let i = self
            .starts
            .partition_point(|&(p, _)| p <= at)
            .saturating_sub(1);
        let (p, t) = self.starts[i];
        t + (at - p)
    }

    /// 返回原文中的位置在 `plain` 中的位置；位于已去掉的行首标记中时取该行的开头。
    fn to_plain(&self, at: usize) -> usize {
        let i = self.starts.partition_point(|&(_, t)| t <= at);
        let Some(line) = i.checked_sub(1) else {
            return 0;
        };
        let (p, t) = self.starts[line];
        let next = self.starts.get(i).map_or(usize::MAX, |&(p, _)| p);
        (p + (at - t)).min(next)
    }

    /// 将去掉引用前缀后的文字按逐字段落返回。
    fn verbatim_block(&self, insert: Option<(usize, &str)>) -> Block {
        let plain = self.plain.trim_end_matches(['\n', '\r']);
        Block::Paragraph(verbatim(plain, insert, |at| Some(self.to_text(at))))
    }

    /// Preserve quote-container context when `Lines::strip` exposes a non-quoted Setext underline.
    ///
    /// Returns `Some(None)` if `text` is genuinely a `Heading` inside the quote,
    /// `Some(Some(inline))` if `text` is a single `Paragraph` inside the quote,
    /// or `None` if stripping `>` merged across a block break (e.g. `> foo\n---`).
    fn inspect_quoted_setext(
        &self,
        text: &str,
        parse_options: super::ParseOptions,
    ) -> Option<Option<Inline>> {
        let mut parsed = parse_with_options(text, parse_options);
        if parsed.blocks.len() != 1 {
            return None;
        }
        let block_start = parsed.ranges.first().map_or(0, |r| r.start);
        let mut cur = parsed.blocks.pop()?;
        while let Block::Quote(_, mut inner) = cur {
            if inner.len() != 1 {
                return None;
            }
            cur = inner.pop()?;
        }
        match cur {
            Block::Heading(1 | 2, _) => Some(None),
            Block::Paragraph(mut inline) => {
                let base = block_start + inline.source;
                let mut remapped = SourceMap::default();
                for (at, raw_src, len) in inline.map.iter_spans() {
                    let plain_src = self.to_plain(base + raw_src);
                    remapped.push(at, plain_src, len);
                }
                inline.map = remapped;
                inline.source = 0;
                Some(Some(inline))
            }
            _ => None,
        }
    }

    /// 逐块保持富文本排版，仅对光标所在块显露接触到的语法标记（`hide_syntax` 为真时仅保留富文本与位置映射）。
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "legacy multi-bool signature; replace when refactoring this module"
    )]
    fn reveal_blocks(
        &self,
        text: &str,
        caret: Option<usize>,
        insert: Option<&str>,
        leading_quote: bool,
        parse_options: super::ParseOptions,
        hide_syntax: bool,
        reveal_quote: bool,
    ) -> Vec<Block> {
        let insert = caret.zip(insert);
        let plain = &self.plain;
        // 去掉引用标记后没有内容（只输入了 `>`）：在纯净模式下保持空引用段落，不退回显示 `>`。
        if plain.trim().is_empty() && !text.trim().is_empty() {
            if hide_syntax || !reveal_quote {
                let mut empty = verbatim("", insert, |_| None);
                empty.source = self.to_text(0);
                return vec![Block::Paragraph(empty)];
            }
            let text = text.trim_end_matches(['\n', '\r']);
            return vec![Block::Paragraph(verbatim(text, insert, Some))];
        }
        if let Some(blocks) = self.split_new_list_blocks(
            text,
            caret,
            insert,
            leading_quote,
            parse_options,
            hide_syntax,
            reveal_quote,
        ) {
            return blocks;
        }
        let parsed = parse_with_options(plain, parse_options);
        if parsed.blocks.is_empty() {
            return vec![self.verbatim_block(insert)];
        }
        if parsed.blocks.len() == 1 {
            return match parsed.blocks.as_slice() {
                [Block::Paragraph(inline)] => {
                    let base = parsed.ranges.first().map_or(0, |r| r.start) + inline.source;
                    vec![Block::Paragraph(self.reveal_slice(
                        text,
                        0..plain.len(),
                        0,
                        base,
                        inline,
                        caret,
                        insert,
                        leading_quote,
                        None,
                        parse_options,
                        hide_syntax,
                        reveal_quote,
                    ))]
                }
                [Block::Heading(level, inline)] => {
                    if leading_quote
                        && matches!(level, 1 | 2)
                        && !plain.trim_start_matches([' ', '\t']).starts_with('#')
                    {
                        match self.inspect_quoted_setext(text, parse_options) {
                            Some(Some(para)) => {
                                return vec![Block::Paragraph(self.reveal_slice(
                                    text,
                                    0..plain.len(),
                                    0,
                                    0,
                                    &para,
                                    caret,
                                    insert,
                                    leading_quote,
                                    None,
                                    parse_options,
                                    hide_syntax,
                                    reveal_quote,
                                ))];
                            }
                            None => return vec![self.verbatim_block(insert)],
                            Some(None) => {}
                        }
                    }
                    let base = parsed.ranges.first().map_or(0, |r| r.start) + inline.source;
                    let skip_prefix = super::enter::atx_heading_prefix_len(plain).unwrap_or(0);
                    let mut revealed = self.reveal_slice(
                        text,
                        0..plain.len(),
                        skip_prefix,
                        base,
                        inline,
                        caret,
                        insert,
                        leading_quote,
                        None,
                        parse_options,
                        hide_syntax,
                        reveal_quote,
                    );
                    if revealed.map.is_empty() {
                        revealed.source = self.to_text(plain.len());
                    }
                    vec![Block::Heading(*level, revealed)]
                }
                _ => vec![self.verbatim_block(insert)],
            };
        }

        // 多个块（常见于回车拆段而后台解析尚未追上）：只对光标所在的块显露标记，其余块保持排版。
        let caret_plain = caret.map(|c| self.to_plain(c));
        let mut blocks = Vec::with_capacity(parsed.blocks.len());
        for (block, range) in parsed.blocks.into_iter().zip(parsed.ranges) {
            let line_limit = match plain[range.end..].find('\n') {
                Some(rel) => range.end + rel,
                None => plain.len(),
            };
            let slice_end = plain[..line_limit].trim_end_matches('\r').len();
            let slice = range.start..slice_end.max(range.start);
            let here = caret_plain.is_some_and(|c| slice.start <= c && c <= slice.end);
            let block_caret = here.then_some(caret).flatten();
            let block_insert = here.then_some(insert).flatten();
            match block {
                Block::Paragraph(inline) => {
                    let base = range.start + inline.source;
                    blocks.push(Block::Paragraph(self.reveal_slice(
                        text,
                        slice,
                        0,
                        base,
                        &inline,
                        block_caret,
                        block_insert,
                        leading_quote && range.start == 0,
                        None,
                        parse_options,
                        hide_syntax,
                        reveal_quote,
                    )));
                }
                Block::Heading(level, inline) => {
                    let base = range.start + inline.source;
                    let slice_end = slice.end;
                    let skip_prefix =
                        super::enter::atx_heading_prefix_len(&plain[slice.clone()]).unwrap_or(0);
                    let mut revealed = self.reveal_slice(
                        text,
                        slice,
                        skip_prefix,
                        base,
                        &inline,
                        block_caret,
                        block_insert,
                        leading_quote && range.start == 0,
                        None,
                        parse_options,
                        hide_syntax,
                        reveal_quote,
                    );
                    if revealed.map.is_empty() {
                        revealed.source = self.to_text(slice_end);
                    }
                    blocks.push(Block::Heading(level, revealed));
                }
                _ => {
                    let raw_part = plain[slice.clone()].trim_end_matches(['\n', '\r']);
                    let start = slice.start;
                    blocks.push(Block::Paragraph(verbatim(raw_part, block_insert, |at| {
                        Some(self.to_text(start + at))
                    })));
                }
            }
        }
        blocks
    }

    /// 当实时回车/缩进在尚未重解析的段落（或列表项）末尾追加了新的列表标记行（如 `"123\n   2. "`）时，
    /// `CommonMark` 会因列表标记不能打断前段或空项导致其被软换行并入上一行。此处按新列表行边界拆分为多块，
    /// 避免实时输入阶段把下一列表项揉进前一行正文。
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "legacy multi-bool signature; replace when refactoring this module"
    )]
    fn split_new_list_blocks(
        &self,
        text: &str,
        caret: Option<usize>,
        insert: Option<(usize, &str)>,
        leading_quote: bool,
        parse_options: super::ParseOptions,
        hide_syntax: bool,
        reveal_quote: bool,
    ) -> Option<Vec<Block>> {
        let plain = &self.plain;
        let mut splits = Vec::new();
        let mut offset = 0;
        for (i, line) in plain.split_inclusive('\n').enumerate() {
            if i > 0
                && super::enter::parse(line.trim_end_matches(['\r', '\n']))
                    .marker
                    .is_some()
            {
                splits.push(offset);
            }
            offset += line.len();
        }
        if splits.is_empty() {
            return None;
        }
        let caret_plain = caret.map(|c| self.to_plain(c));
        let mut blocks = Vec::with_capacity(splits.len() + 1);
        let mut start = 0;
        for end in splits.into_iter().chain(std::iter::once(plain.len())) {
            let part_end = plain[start..end].trim_end_matches(['\n', '\r']).len() + start;
            let part = start..part_end;
            start = end;
            if part.is_empty() && caret_plain != Some(part.start) {
                continue;
            }
            let here = caret_plain.is_some_and(|c| part.start <= c && c <= part.end);
            let block_caret = here.then_some(caret).flatten();
            let block_insert = here.then_some(insert).flatten();
            if part.start == 0 {
                let parsed = parse_with_options(&plain[part.clone()], parse_options);
                match parsed.blocks.as_slice() {
                    [Block::Paragraph(inline)] => {
                        let base = parsed.ranges.first().map_or(0, |r| r.start) + inline.source;
                        blocks.push(Block::Paragraph(self.reveal_slice(
                            text,
                            part,
                            0,
                            base,
                            inline,
                            block_caret,
                            block_insert,
                            leading_quote,
                            None,
                            parse_options,
                            hide_syntax,
                            reveal_quote,
                        )));
                        continue;
                    }
                    [Block::Heading(level, inline)] => {
                        let base = parsed.ranges.first().map_or(0, |r| r.start) + inline.source;
                        let part_end = part.end;
                        let skip_prefix =
                            super::enter::atx_heading_prefix_len(&plain[part.clone()]).unwrap_or(0);
                        let mut revealed = self.reveal_slice(
                            text,
                            part,
                            skip_prefix,
                            base,
                            inline,
                            block_caret,
                            block_insert,
                            leading_quote,
                            None,
                            parse_options,
                            hide_syntax,
                            reveal_quote,
                        );
                        if revealed.map.is_empty() {
                            revealed.source = self.to_text(part_end);
                        }
                        blocks.push(Block::Heading(*level, revealed));
                        continue;
                    }
                    _ => {}
                }
            }
            let p_start = part.start;
            blocks.push(Block::Paragraph(verbatim(
                &plain[part],
                block_insert,
                |at| Some(self.to_text(p_start + at)),
            )));
        }
        Some(blocks)
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "legacy multi-bool signature; replace when refactoring this module"
    )]
    fn reveal_slice(
        &self,
        text: &str,
        slice: Range<usize>,
        skip_prefix: usize,
        base: usize,
        inline: &Inline,
        caret: Option<usize>,
        insert: Option<(usize, &str)>,
        leading_quote: bool,
        cell_elements: Option<Vec<Element>>,
        parse_options: super::ParseOptions,
        hide_syntax: bool,
        reveal_quote: bool,
    ) -> Inline {
        let plain = &self.plain;
        let ranges = cell_elements.unwrap_or_else(|| {
            caret.map_or_else(Vec::new, |_| {
                let raw = &plain[slice.clone()];
                elements(
                    raw,
                    super::source_events_with(raw, parse_options),
                    parse_options,
                )
                .into_iter()
                .map(|el| Element {
                    range: slice.start + el.range.start..slice.start + el.range.end,
                    kind: el.kind,
                })
                .collect()
            })
        });
        let elements = ElementIndex::new(&ranges);
        let mut out = Out {
            insert,
            quote: (!hide_syntax && reveal_quote)
                .then(|| caret.and_then(|at| quote_at(text, at, leading_quote)))
                .flatten(),
            ..Out::default()
        };
        let caret = caret.map(|c| self.to_plain(c));
        // 已写入的文字和已处理的原文（相对 `plain`）的末尾位置；标题前缀 `## ` 始终不送入 `gap`。
        let (mut t, mut s) = (0, (slice.start + skip_prefix).min(slice.end));
        let emit = |out: &mut Out, gap: Range<usize>, made: Range<usize>| {
            let generated = &inline.text[made.clone()];
            // 由原文生成的文字（emoji、脚注编号）之前的标记单独成为一处：光标接触时显示原文，
            // 不显示生成的文字。
            let own = !generated.trim().is_empty();
            let gap_start = gap.start;
            let gap_end = gap.end;
            let shown = out.gap(plain, gap, &elements, caret, own, self, hide_syntax);
            let image = generated.contains(super::IMAGE_MARK);
            if !(shown && own) || image {
                if image && !shown {
                    let img_src = elements
                        .at(gap_start)
                        .filter(|e| e.kind == ElementKind::Image)
                        .map_or(gap_start, |e| e.range.start);
                    let source = self.to_text(img_src);
                    // 图片是生成字符，copy 不会像正文那样在它前面写入待排版的组字。
                    if out.insert.is_some_and(|(at, _)| at <= source) {
                        out.flush();
                    }
                    out.map.push(out.text.len(), source, 0);
                }
                let break_end =
                    generated.ends_with('\n') && inline.map.char_source(made.end).is_some();
                out.copy(inline, made, None, &elements, caret, hide_syntax);
                if break_end {
                    out.map.push(out.text.len(), self.to_text(gap_end), 0);
                }
            }
        };
        for (at, raw_src, len) in inline.map.iter_spans() {
            let src = base + raw_src;
            emit(&mut out, s..src.max(s), t..at.max(t));
            t = t.max(at);
            s = s.max(src);
            if len > 0 {
                out.copy(
                    inline,
                    at..at + len,
                    Some((src, self)),
                    &elements,
                    caret,
                    hide_syntax,
                );
                t = at + len;
                s = s.max(src + len);
            }
        }
        emit(&mut out, s..slice.end.max(s), t..inline.text.len());
        out.flush();
        Inline {
            text: out.text,
            runs: out.runs,
            links: inline.links.clone(),
            images: inline.images.clone(),
            align: inline.align,
            map: out.map,
            ids: inline.ids.clone(),
            source: 0,
        }
    }

    /// 补齐选区完整覆盖的隐藏标记并映射回原文偏移。
    fn include_hidden_markers(
        &self,
        selection: Range<usize>,
        revealed_at: Option<usize>,
        options: super::ParseOptions,
    ) -> Range<usize> {
        let selected = self.to_plain(selection.start)..self.to_plain(selection.end);
        let expanded = super::clipboard::include_hidden_markers(
            &self.plain,
            selected.clone(),
            revealed_at.map(|at| self.to_plain(at)),
            options,
        );
        let start = if expanded.start < selected.start {
            self.to_text(expanded.start)
        } else {
            selection.start
        };
        let end = if expanded.end > selected.end {
            self.to_text(expanded.end)
        } else {
            selection.end
        };
        start..end
    }
}

/// 逐字显示时也在原文位置插入组字。
fn verbatim(
    text: &str,
    insert: Option<(usize, &str)>,
    source: impl Fn(usize) -> Option<usize>,
) -> Inline {
    let mut out = Out {
        insert,
        ..Out::default()
    };
    for (i, c) in text.char_indices() {
        if c != '\r' {
            out.push(c, Style::default(), source(i));
        }
    }
    out.flush();
    Inline {
        text: out.text,
        runs: out.runs,
        map: out.map,
        ..Inline::default()
    }
}

/// 拼接生成的文字。
#[derive(Default)]
struct Out<'a> {
    text: String,
    runs: Vec<Run>,
    map: SourceMap,
    /// 尚未写入的输入法组字及其在原文中的位置；写入到原文位置不小于该值的第一个字符之前。
    insert: Option<(usize, &'a str)>,
    quote: Option<(&'a str, usize)>,
}

impl Out<'_> {
    fn push(&mut self, c: char, style: Style, source: Option<usize>) {
        if let Some((quote, start)) = self.quote
            && source.is_some_and(|source| source >= start + quote.len())
        {
            self.quote = None;
            let style = Style {
                flags: Style::SYNTAX,
                link: 0,
            };
            for (offset, c) in quote.char_indices() {
                self.push(c, style, Some(start + offset));
            }
        }
        if source.is_some_and(|s| self.insert.as_ref().is_some_and(|(at, _)| s >= *at)) {
            let in_code = style.has(Style::CODE)
                && self.runs.last().is_some_and(|r| r.style.has(Style::CODE));
            self.flush_with_code(in_code);
        }
        let at = self.text.len();
        self.text.push(c);
        match self.runs.last_mut() {
            Some(run) if run.style == style => run.end = self.text.len(),
            _ => self.runs.push(Run {
                end: self.text.len(),
                style,
            }),
        }
        if let Some(source) = source {
            self.map.push(at, source, c.len_utf8());
        }
    }

    /// 写入输入法组字（加下划线，没有原文位置）。
    fn flush(&mut self) {
        self.flush_with_code(false);
    }

    /// 写入输入法组字；位于行内代码内部时保留 `Style::CODE` 以避免拆断代码胶囊。
    fn flush_with_code(&mut self, in_code: bool) {
        if let Some((_, text)) = self.insert.take() {
            let flags = Style::UNDERLINE | Style::PREEDIT | if in_code { Style::CODE } else { 0 };
            let style = Style { flags, link: 0 };
            for c in text.chars() {
                self.push(c, style, None);
            }
        }
    }

    /// 写入原有的文字 `range`（样式不变）；`source` 是 `range` 在 `plain` 中的起点及对照。
    ///
    /// 由原文生成的文字没有起点；光标接触到的公式显示 LaTeX 原文。
    fn copy(
        &mut self,
        inline: &Inline,
        range: Range<usize>,
        source: Option<(usize, &Lines)>,
        elements: &ElementIndex<'_>,
        caret: Option<usize>,
        hide_syntax: bool,
    ) {
        if range.is_empty() {
            return;
        }
        let first = inline.runs.partition_point(|run| run.end <= range.start);
        let mut runs = inline.runs[first..].iter().peekable();
        for (i, c) in inline.text[range.clone()].char_indices() {
            let at = range.start + i;
            while runs.peek().is_some_and(|run| run.end <= at) {
                runs.next();
            }
            let mut style = runs.peek().map_or(Style::default(), |run| run.style);
            let plain = source.map(|(s, _)| s + i);
            if !hide_syntax
                && style.has(Style::MATH)
                && plain
                    .and_then(|p| elements.at(p))
                    .is_some_and(|e| touches(&e.range, caret))
            {
                style.flags = (style.flags & !Style::MATH) | Style::CODE;
            }
            self.push(c, style, source.map(|(s, lines)| lines.to_text(s + i)));
        }
    }

    /// 处理原文中未显示为文字的一段 `gap`（相对 `plain`），返回其中是否显示了内容。
    ///
    /// 光标接触的元素显示其标记，其余标记和换行不显示（软换行生成的空格已在文字中）。`own` 为真时，
    /// 不属于任何元素的标记单独成为一处（emoji 短码）；否则按行拆分，每段单独成为一处
    /// （标题的 `#`、转义的 `\`）。`hide_syntax` 为真时不显露语法符号，仅保留光标接触到的纯空白。
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "legacy multi-bool signature; replace when refactoring this module"
    )]
    fn gap(
        &mut self,
        plain: &str,
        gap: Range<usize>,
        elements: &ElementIndex<'_>,
        caret: Option<usize>,
        own: bool,
        lines: &Lines,
        hide_syntax: bool,
    ) -> bool {
        if caret.is_none() {
            return false;
        }
        let mut shown = false;
        let text = &plain[gap.clone()];
        // 不属于任何元素的一段，截止到换行或相邻元素的边界。
        let piece = |i: usize| {
            if own {
                return 0..text.len();
            }
            let line_start = text[..i].rfind('\n').map_or(0, |n| n + 1);
            let from = text[line_start..i]
                .char_indices()
                .rev()
                .find_map(|(off, ch)| {
                    elements
                        .at(gap.start + line_start + off)
                        .map(|_| line_start + off + ch.len_utf8())
                })
                .unwrap_or(line_start);
            let line_end = text[i..].find('\n').map_or(text.len(), |n| i + n);
            let to = text[i..line_end]
                .char_indices()
                .find_map(|(off, _)| elements.at(gap.start + i + off).map(|_| i + off))
                .unwrap_or(line_end);
            from..to
        };
        for (i, c) in text.char_indices() {
            if matches!(c, '\n' | '\r') {
                continue;
            }
            let at = gap.start + i;
            let (show, style) = match elements.at(at) {
                Some(e) if e.kind == ElementKind::Image => (false, Style::default()),
                Some(e) => (
                    !hide_syntax && touches(&e.range, caret),
                    Style {
                        flags: if e.kind == ElementKind::Code {
                            Style::CODE | Style::SYNTAX
                        } else {
                            Style::SYNTAX
                        },
                        link: 0,
                    },
                ),
                None => {
                    let p = piece(i);
                    let p = gap.start + p.start..gap.start + p.end;
                    if plain[p.clone()].trim().is_empty() {
                        // 光标接触空白段（含段落首尾空格与多行段落行尾空格）时按普通文字保留，
                        // 确保键入空格、移动光标与拖选空格都有真实宽度。
                        (touches(&p, caret), Style::default())
                    } else {
                        (
                            !hide_syntax && touches(&p, caret),
                            Style {
                                flags: Style::SYNTAX,
                                link: 0,
                            },
                        )
                    }
                }
            };
            if show {
                self.push(c, style, Some(lines.to_text(at)));
                shown = true;
            }
        }
        shown
    }
}

#[cfg(test)]
mod tests;
