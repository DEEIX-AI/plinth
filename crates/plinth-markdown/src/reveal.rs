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
    let cell_events = super::syntax::cell_events_with(text, parse_options);
    // 与整表解析共用单元格语义。只有 <br> 的单元格仍包含可编辑的行。
    let mut builder = Builder {
        source: text,
        options: parse_options,
        ..Builder::default()
    };
    builder.step(Event::Start(Tag::Table(Vec::new())), 0..text.len());
    for (event, range) in cell_events {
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
    let cell_elements = elements_from_syntax(
        super::syntax::inspect_cell_inline_syntax(text, parse_options),
        0,
    );
    lines.reveal_slice(
        text,
        0..text.len(),
        0,
        0,
        inline,
        Some(caret),
        insert.map(|text| (caret, text)),
        false,
        Some(cell_elements),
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

/// 将统一行内语法表 [`super::syntax::RawInlineSyntax`] 转为揭示器使用的元素范围列表。
fn elements_from_syntax(syntax: super::syntax::RawInlineSyntax, offset: usize) -> Vec<Element> {
    let shift = |r: Range<usize>| (offset + r.start)..(offset + r.end);
    let mut elements = Vec::with_capacity(
        syntax.marks.len()
            + syntax.links.len()
            + syntax.images.len()
            + syntax.maths.len()
            + syntax.comments.len()
            + syntax.footnotes.len()
            + syntax.html_tags.len(),
    );
    for m in syntax.marks {
        elements.push(Element {
            range: shift(m.full),
            kind: if m.kind == super::syntax::MarkDelimiterKind::Code {
                ElementKind::Code
            } else {
                ElementKind::Normal
            },
        });
    }
    for l in syntax.links {
        elements.push(Element {
            range: shift(l.full),
            kind: ElementKind::Normal,
        });
    }
    for img in syntax.images {
        elements.push(Element {
            range: shift(img.full),
            kind: ElementKind::Image,
        });
    }
    for m in syntax.maths {
        elements.push(Element {
            range: shift(m.full),
            kind: ElementKind::Normal,
        });
    }
    for r in syntax
        .comments
        .into_iter()
        .chain(syntax.footnotes)
        .chain(syntax.html_tags)
    {
        elements.push(Element {
            range: shift(r),
            kind: ElementKind::Normal,
        });
    }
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
fn quote_at<'a>(
    lines: &Lines,
    text: &'a str,
    caret: usize,
    leading_quote: bool,
) -> Option<(&'a str, usize)> {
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
    // 只补回实际被去掉的标记，正文映射已包含的空格不再画一遍。
    let removed = lines.to_text(lines.to_plain(start)).saturating_sub(start);
    (caret <= start + end && removed > 0).then(|| (&prefix[..end.min(removed)], start))
}

/// 去掉续行开头引用 `>` 和缩进后的原文，复用 [`super::syntax::StrippedLines`] 的偏移映射。
struct Lines(super::syntax::StrippedLines);

impl std::ops::Deref for Lines {
    type Target = super::syntax::StrippedLines;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Lines {
    /// 返回去掉续行开头 `>` 和缩进后的文字，并记下各行在两个字符串中的起点。
    fn strip(text: &str, leading_quote: bool) -> Lines {
        Lines(super::syntax::StrippedLines::strip(text, leading_quote))
    }

    /// 将去掉引用前缀后的文字按逐字段落返回。
    fn verbatim_block(&self, insert: Option<(usize, &str)>) -> Block {
        let plain = self.plain.trim_end_matches(['\n', '\r']);
        Block::Paragraph(verbatim(plain, insert, |at| Some(self.to_text(at))))
    }

    /// 从原文剥出正好一个引用内容块。跨越了多个块时无法合并成一段。
    fn quoted_block(text: &str, parse_options: super::ParseOptions) -> Option<Block> {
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
        if let Block::Paragraph(inline) = &mut cur {
            inline.source += block_start;
        }
        Some(cur)
    }

    /// 把完整段落的原文坐标转到去掉引用前缀的文字中。
    fn quoted_paragraph(text: &str, inline: &mut Inline) -> Option<Self> {
        let base = inline.source;
        // 例如 `>  甲\n=`。完整段落保留第二个空格，直接套用去掉
        // 所有行首空白的映射会把“甲”的末尾推到下一个字符里。
        let mut mapped = vec![false; text.len()];
        for (_, offset, len) in inline.map.iter_spans() {
            let start = base + offset;
            mapped.get_mut(start..start + len)?.fill(true);
        }
        let lines = Self(super::syntax::StrippedLines::strip_preserving(
            text, true, &mapped,
        ));
        let mut remapped = SourceMap::default();
        for (at, raw_src, len) in inline.map.iter_spans() {
            let plain_src = lines.to_plain(base + raw_src);
            remapped.push(at, plain_src, len);
        }
        inline.map = remapped;
        inline.source = 0;
        Some(lines)
    }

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
        let parsed = match caret {
            Some(at) => super::parse_in(
                plain,
                parse_options,
                super::ParseMode::Reveal(self.to_plain(at)),
            ),
            None => parse_with_options(plain, parse_options),
        };
        if parsed.blocks.is_empty() {
            return vec![self.verbatim_block(insert)];
        }
        // 去掉容器后看似标题的两行，需要用原来的引用边界核对。
        // 光标移到短下划线上时，编辑解析可能已经暂时把它拆成两段。
        if leading_quote
            && !plain.trim_start_matches([' ', '\t']).starts_with('#')
            && (matches!(&parsed.blocks[..], [Block::Heading(1 | 2, _)])
                || (parsed.has_transient_blocks
                    && matches!(
                        &parse_with_options(plain, parse_options).blocks[..],
                        [Block::Heading(1 | 2, _)]
                    )))
        {
            match Self::quoted_block(text, parse_options) {
                Some(Block::Heading(1 | 2, _)) => {}
                Some(Block::Paragraph(mut para)) => {
                    let Some(lines) = Self::quoted_paragraph(text, &mut para) else {
                        return vec![self.verbatim_block(insert)];
                    };
                    return vec![Block::Paragraph(lines.reveal_slice(
                        text,
                        0..lines.plain.len(),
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
                _ => return vec![self.verbatim_block(insert)],
            }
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
                let parsed = match caret_plain.filter(|_| here) {
                    Some(at) => super::parse_in(
                        &plain[part.clone()],
                        parse_options,
                        super::ParseMode::Reveal(at - part.start),
                    ),
                    None => parse_with_options(&plain[part.clone()], parse_options),
                };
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
                elements_from_syntax(
                    super::syntax::inspect_plain_inline_syntax(
                        &plain[slice.clone()],
                        parse_options,
                    ),
                    slice.start,
                )
            })
        });
        let elements = ElementIndex::new(&ranges);
        let mut out = Out {
            insert,
            quote: (!hide_syntax && reveal_quote)
                .then(|| caret.and_then(|at| quote_at(self, text, at, leading_quote)))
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

impl Inline {
    /// 组字文字已插在选区前。只收起能直接映射到同一段原文的文字，保留后文的源码位置。
    pub fn hide_preedit_selection(&mut self, source: usize, selected: &str) {
        let Some(i) = self.runs.iter().position(|r| r.style.has(Style::PREEDIT)) else {
            return;
        };
        let start = self.runs[i].end;
        let end = start + selected.len();
        if selected.is_empty()
            || self.text.get(start..end) != Some(selected)
            || self.runs.get(i + 1).is_none_or(|run| run.end < end)
            || self.char_source_of(start) != Some(source)
            || self.map.source_end(end).map(|s| s + self.source) != Some(source + selected.len())
            || selected.contains(super::IMAGE_MARK)
        {
            return;
        }
        self.text.replace_range(start..end, "");
        self.map.replace(start..end, 0);
        for run in &mut self.runs[i + 1..] {
            run.end -= selected.len();
        }
        if self.runs[i + 1].end == start {
            self.runs.remove(i + 1);
        }
    }
}

/// 编辑中的独立井号还没有分隔符。只在显示草稿时识别它，不扩大正式标题前缀的范围。
pub fn bare_heading_marks(text: &str) -> bool {
    (1..=6).contains(&text.len()) && text.bytes().all(|b| b == b'#')
}

/// 手写 ATX 标题确认前仍按正文排版。保留语法、行内样式和组字的原文映射。
pub fn draft_heading(
    text: &str,
    caret: Option<usize>,
    insert: Option<&str>,
    options: super::ParseOptions,
) -> Option<Block> {
    // 只揭示行内井号仍会沿用标题的段前距。连同外层块一起按正文排版。
    if bare_heading_marks(text) {
        return Some(Block::Paragraph(verbatim(text, caret.zip(insert), Some)));
    }
    let prefix = super::enter::atx_heading_prefix_len(text)?;
    let mut blocks = reveal_blocks_with_options(text, caret, insert, false, options);
    let Block::Heading(_, mut inline) = blocks.pop()? else {
        return None;
    };
    if !blocks.is_empty() {
        return None;
    }
    for run in &mut inline.runs {
        run.style.flags |= Style::STRONG;
    }
    // 前缀内组字时，候选串应插入井号之间，而非正文前。
    if let Some((at, preedit)) = caret.zip(insert).filter(|(at, _)| *at < prefix) {
        return Some(Block::Paragraph(verbatim(text, Some((at, preedit)), Some)));
    }
    inline.source = 0;
    Builder::prepend_prefix(
        &mut inline,
        0,
        &text[..prefix],
        Style {
            flags: Style::SYNTAX,
            link: 0,
        },
    );
    Some(Block::Paragraph(inline))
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
                        // 活动段首尾的空白始终占宽度。否则首次按 End 或点击时，
                        // 行尾所有空格都映射到最后一个可见字的右边界。
                        (
                            p.start == 0 || p.end == plain.len() || touches(&p, caret),
                            Style::default(),
                        )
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
