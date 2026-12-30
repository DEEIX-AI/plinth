//! 叶子块语法区间分析：统一扫描行内定界符、链接、公式、图片与块级前缀在原文中的精确字节偏移。

use std::ops::Range;

use crate::LineEdge;

use plinth_markdown::{
    ParseOptions, enter,
    syntax::{MarkDelimiterKind, RawInlineSyntax, inspect_inline_syntax, list_prefix_end},
};

/// 隐藏语法区间的语义类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HiddenKind {
    /// 块级前缀（标题 `# `、引用 `> `、列表 `- ` / `1. ` / `- [ ] `）。
    BlockPrefix,
    /// 行内成对格式左定界符（`**`、`*`、`~~`、`==`、`` ` ``、`^`、`~`）。
    MarkOpen,
    /// 行内成对格式右定界符。
    MarkClose,
    /// 链接左前缀（`[`、`[[`、`[[target|`、`<`）。
    LinkPrefix,
    /// 链接右后缀（`](url)`、`]]`、`>`、`][ref]`）。
    LinkSuffix,
    /// 行内隐藏注释（`%%…%%`），渲染后无可见字符，光标单步跨过。
    Comment,
    /// 行内或行间数学公式（光标按单个原子步进，点击用浮层编辑）。
    MathAtomic,
    /// 行内图片（光标按单个原子步进）。
    ImageAtomic,
    /// 脚注引用（`[^id]`），渲染为单个角标原子，光标单步跨过。
    FootnoteAtomic,
}

/// 叶子块中的一段对用户隐藏或需原子跨过的语法区间（字节偏移相对于叶子块起点）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HiddenSpan {
    /// 字节范围（相对叶子块起点）。
    pub range: Range<usize>,
    /// 语义类别。
    pub kind: HiddenKind,
}

/// 一对配对的行内格式定界符。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkSpan {
    /// 格式种类。
    pub kind: MarkDelimiterKind,
    /// 左定界符字节范围（相对叶子块起点）。
    pub open: Range<usize>,
    /// 右定界符字节范围（相对叶子块起点）。
    pub close: Range<usize>,
}

impl MarkSpan {
    /// 返回规范定界符字符串。
    pub fn delimiter<'a>(&self, leaf_text: &'a str) -> &'a str {
        let canonical = self.kind.canonical();
        leaf_text
            .get(self.open.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or(canonical)
    }
}

/// 叶子块中的一个链接及其相对叶子块起点的字节位置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkSpan {
    /// 完整语法范围。
    pub full: Range<usize>,
    /// `[` 范围。
    pub prefix: Range<usize>,
    /// 可见文字范围。
    pub text: Range<usize>,
    /// `](url)` 范围。
    pub suffix: Range<usize>,
    /// URL 范围。
    pub url: Range<usize>,
    /// 解析出的链接文字。
    pub label: String,
    /// 解析出的目标地址。
    pub target: String,
    /// 是否为标准 `[text](url)` 可直接改写链接。
    pub editable: bool,
}

/// 叶子块中的一个数学公式及其相对叶子块起点的字节位置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MathSpan {
    /// 包含定界符在内的完整范围。
    pub full: Range<usize>,
    /// TeX 源码范围。
    pub tex: Range<usize>,
    /// 解析出的 TeX 源码文本。
    pub tex_text: String,
    /// 是否为显示公式。
    pub display: bool,
}

/// 单个叶子块的完整隐藏语法分析结果（所有偏移均相对于叶子块起点）。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LeafAnalysis {
    /// 按起点升序排列的隐藏/原子语法区间。
    pub hidden: Vec<HiddenSpan>,
    /// 全部配对的行内格式定界符。
    pub marks: Vec<MarkSpan>,
    /// 全部行内链接。
    pub links: Vec<LinkSpan>,
    /// 全部公式。
    pub maths: Vec<MathSpan>,
}

impl LeafAnalysis {
    /// 命中位于 `byte` 内的隐藏或原子区间（若落在一组相邻的零宽定界符内，返回覆盖的单个区间）。
    pub fn hidden_at(&self, byte: usize) -> Option<&HiddenSpan> {
        self.hidden
            .iter()
            .find(|h| h.range.start < byte && byte < h.range.end)
    }

    /// 返回包含或紧邻光标位置 `byte`（位于 `[open.end, close.start]` 内）的配对行内格式，由外到内排序。
    pub fn marks_covering(&self, byte: usize) -> Vec<&MarkSpan> {
        let mut out: Vec<&MarkSpan> = self
            .marks
            .iter()
            .filter(|m| m.open.end <= byte && byte <= m.close.start)
            .collect();
        out.sort_unstable_by_key(|m| (m.open.start, std::cmp::Reverse(m.close.end)));
        out
    }

    /// 返回以 `mark` 为定界符、且右定界符正好起始于 `byte` 的最内层格式，供无选区按格式快捷键直接跳出。
    pub fn closing_mark_at(&self, byte: usize, mark: &str) -> Option<&MarkSpan> {
        let wanted = MarkDelimiterKind::from_mark(mark)?;
        self.marks
            .iter()
            .filter(|m| m.kind == wanted && m.close.start == byte)
            .max_by_key(|m| m.open.start)
    }

    /// 返回 `byte` 命中的行内链接（含链接文字两端）。
    pub fn link_at(&self, byte: usize) -> Option<&LinkSpan> {
        self.links
            .iter()
            .find(|l| l.full.start <= byte && byte <= l.full.end)
    }

    /// 返回 `byte` 命中的数学公式。
    pub fn math_at(&self, byte: usize) -> Option<&MathSpan> {
        self.maths
            .iter()
            .find(|m| m.full.start <= byte && byte <= m.full.end)
    }

    /// 返回按 `kind` 判断为可见边界的安全字节位置：落入隐藏前缀、定界符内部或原子跨度内部时吸附到外缘。
    pub fn snap_visible_byte(&self, leaf_text: &str, mut byte: usize, forward: bool) -> usize {
        byte = byte.min(leaf_text.len());
        loop {
            let mut moved = false;
            for h in &self.hidden {
                match h.kind {
                    HiddenKind::BlockPrefix => {
                        let line_start = leaf_text[..h.range.start.min(leaf_text.len())]
                            .rfind('\n')
                            .map_or(0, |n| n + 1);
                        let min_vis = h.range.end;
                        if byte >= line_start && byte < min_vis {
                            // 对行首块级前缀，光标在同块内部只能落到前缀之后（`h.range.end`），
                            // 向左跨越整行时再由水平导航跳过前一换行符。
                            byte = min_vis;
                            moved = true;
                            break;
                        }
                    }
                    HiddenKind::MathAtomic
                    | HiddenKind::ImageAtomic
                    | HiddenKind::FootnoteAtomic => {
                        if h.range.start < byte && byte < h.range.end {
                            byte = if forward { h.range.end } else { h.range.start };
                            moved = true;
                            break;
                        }
                    }
                    HiddenKind::MarkOpen
                    | HiddenKind::MarkClose
                    | HiddenKind::LinkPrefix
                    | HiddenKind::LinkSuffix
                    | HiddenKind::Comment => {
                        if h.range.start < byte && byte < h.range.end {
                            byte = if forward { h.range.end } else { h.range.start };
                            moved = true;
                            break;
                        }
                    }
                }
            }
            if !moved {
                break;
            }
        }
        snap_char_boundary(leaf_text, byte)
    }

    /// 跨过与 `byte` 相邻且在方向 `forward` 上的非原子隐藏前缀/定界符，返回连续隐形屏障的另一端。
    pub fn skip_adjacent_hidden(&self, byte: usize, forward: bool) -> usize {
        let mut pos = byte;
        loop {
            let mut advanced = false;
            for h in &self.hidden {
                if matches!(
                    h.kind,
                    HiddenKind::MathAtomic | HiddenKind::ImageAtomic | HiddenKind::FootnoteAtomic
                ) {
                    continue;
                }
                if forward && h.range.start == pos && h.range.end > pos {
                    pos = h.range.end;
                    advanced = true;
                    break;
                }
                if !forward && h.range.end == pos && h.range.start < pos {
                    pos = h.range.start;
                    advanced = true;
                    break;
                }
            }
            if !advanced {
                break;
            }
        }
        pos
    }

    /// 返回包含 `byte`（起点或终点在方向 `forward` 上）的原子元素（公式或图片）。
    pub fn adjacent_atomic(&self, byte: usize, forward: bool) -> Option<&HiddenSpan> {
        self.hidden.iter().find(|h| {
            matches!(
                h.kind,
                HiddenKind::MathAtomic | HiddenKind::ImageAtomic | HiddenKind::FootnoteAtomic
            ) && if forward {
                h.range.start == byte
            } else {
                h.range.end == byte
            }
        })
    }

    /// 若 `byte` 正好位于某行块前缀结尾（即该行正文的首个可见字节），返回该行块前缀范围。
    pub fn block_prefix_ending_at(&self, byte: usize) -> Option<Range<usize>> {
        self.hidden
            .iter()
            .filter(|h| h.kind == HiddenKind::BlockPrefix && h.range.end == byte)
            .min_by_key(|h| h.range.start)
            .map(|h| h.range.clone())
    }
}

/// 扫描一段叶子块原文 `leaf_text` 的全部隐藏语法区间。
pub fn analyze_leaf(leaf_text: &str, opts: ParseOptions) -> LeafAnalysis {
    let mut hidden = Vec::new();
    collect_block_prefixes(leaf_text, &mut hidden);

    let RawInlineSyntax {
        marks: raw_marks,
        links: raw_links,
        maths: raw_maths,
        images: raw_images,
        comments: raw_comments,
        footnotes: raw_footnotes,
        html_tags: _,
    } = inspect_inline_syntax(leaf_text, opts);

    let mut marks = Vec::with_capacity(raw_marks.len());
    for m in raw_marks {
        hidden.push(HiddenSpan {
            range: m.open.clone(),
            kind: HiddenKind::MarkOpen,
        });
        hidden.push(HiddenSpan {
            range: m.close.clone(),
            kind: HiddenKind::MarkClose,
        });
        marks.push(MarkSpan {
            kind: m.kind,
            open: m.open,
            close: m.close,
        });
    }

    let mut links = Vec::with_capacity(raw_links.len());
    for l in raw_links {
        if !l.prefix.is_empty() {
            hidden.push(HiddenSpan {
                range: l.prefix.clone(),
                kind: HiddenKind::LinkPrefix,
            });
        }
        if !l.suffix.is_empty() {
            hidden.push(HiddenSpan {
                range: l.suffix.clone(),
                kind: HiddenKind::LinkSuffix,
            });
        }
        links.push(LinkSpan {
            full: l.full,
            prefix: l.prefix,
            text: l.text,
            suffix: l.suffix,
            url: l.url,
            label: l.label,
            target: l.target,
            editable: l.editable,
        });
    }

    let mut maths = Vec::with_capacity(raw_maths.len());
    for m in raw_maths {
        hidden.push(HiddenSpan {
            range: m.full.clone(),
            kind: HiddenKind::MathAtomic,
        });
        maths.push(MathSpan {
            full: m.full,
            tex: m.tex,
            tex_text: m.tex_text,
            display: m.display,
        });
    }

    for img in raw_images {
        hidden.push(HiddenSpan {
            range: img.full,
            kind: HiddenKind::ImageAtomic,
        });
    }

    for comment in raw_comments {
        hidden.push(HiddenSpan {
            range: comment,
            kind: HiddenKind::Comment,
        });
    }

    for footnote in raw_footnotes {
        hidden.push(HiddenSpan {
            range: footnote,
            kind: HiddenKind::FootnoteAtomic,
        });
    }

    hidden.sort_unstable_by_key(|h| (h.range.start, h.range.end));
    LeafAnalysis {
        hidden,
        marks,
        links,
        maths,
    }
}

fn collect_block_prefixes(leaf_text: &str, out: &mut Vec<HiddenSpan>) {
    let mut offset = 0usize;
    for (line_idx, raw_line) in leaf_text.split_inclusive('\n').enumerate() {
        let line = raw_line.trim_end_matches(['\n', '\r']);
        let (quote_end, _) = enter::margins(line);
        let after_quote = &line[quote_end..];
        let mut prefix_end = quote_end;

        if line_idx == 0 {
            if let Some(atx_end) = atx_heading_prefix_end(after_quote) {
                prefix_end = quote_end + atx_end;
            } else if let Some(list_end) = list_prefix_end_opt(after_quote) {
                prefix_end = quote_end + list_end;
            }
        }

        if prefix_end > 0 {
            out.push(HiddenSpan {
                range: offset..offset + prefix_end,
                kind: HiddenKind::BlockPrefix,
            });
        }
        offset += raw_line.len();
    }
    // 处理不含换行符结尾的单行已在 split_inclusive('\n') 覆盖，无需额外扫描。
}

fn atx_heading_prefix_end(s: &str) -> Option<usize> {
    let indent = s.bytes().take_while(|&b| b == b' ').count();
    if indent > 3 {
        return None;
    }
    let after_indent = &s[indent..];
    let hashes = after_indent.bytes().take_while(|&b| b == b'#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = &after_indent[hashes..];
    let ws = rest
        .bytes()
        .take_while(|&b| matches!(b, b' ' | b'\t'))
        .count();
    if ws == 0 && !rest.is_empty() {
        return None;
    }
    Some(indent + hashes + ws.min(1))
}

fn list_prefix_end_opt(s: &str) -> Option<usize> {
    list_prefix_end(s)
}

fn snap_char_boundary(s: &str, mut at: usize) -> usize {
    at = at.min(s.len());
    while at > 0 && !s.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// 若单行 `line` 中字节偏移 `at` 之后直到行尾只剩连续的闭合行内语法定界符
/// （如 `` ` ``、`**`、`*`、`~~`、`==`、`](url)`），返回行尾字节偏移 `line.len()`。
pub fn trailing_closing_syntax_end(line: &str, at: usize, opts: ParseOptions) -> Option<usize> {
    inline_boundary(line, at, opts, LineEdge::End, |_| None)
}

/// 单行扫描看不到文档其他位置的引用定义。只在需要时请原文层核验一次。
pub(crate) fn inline_boundary(
    line: &str,
    at: usize,
    opts: ParseOptions,
    edge: LineEdge,
    reference: impl FnOnce(usize) -> Option<usize>,
) -> Option<usize> {
    if at >= line.len() || !line.is_char_boundary(at) {
        return None;
    }
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    let (scan_line, shift) =
        if (indent >= 4 || line.starts_with('\t')) && list_prefix_end(&line[indent..]).is_some() {
            (&line[indent..], indent)
        } else {
            (line, 0)
        };
    if at < shift {
        return None;
    }
    let analysis = analyze_leaf(scan_line, opts);
    let mut cur = at - shift;
    let mut reference = Some(reference);
    loop {
        let next = match edge {
            LineEdge::Start => analysis
                .hidden
                .iter()
                .filter(|h| matches!(h.kind, HiddenKind::MarkOpen | HiddenKind::LinkPrefix))
                .filter(|h| h.range.start < cur && cur <= h.range.end)
                .map(|h| h.range.start)
                .min(),
            LineEdge::End => analysis
                .hidden
                .iter()
                .filter(|h| {
                    matches!(
                        h.kind,
                        HiddenKind::MarkClose | HiddenKind::LinkSuffix | HiddenKind::Comment
                    )
                })
                .filter(|h| h.range.start <= cur && cur < h.range.end)
                .map(|h| h.range.end)
                .max(),
        };
        let Some(next) = next.or_else(|| reference.take()?(cur + shift)?.checked_sub(shift)) else {
            break;
        };
        if next == cur || next > scan_line.len() {
            return None;
        }
        cur = next;
    }
    let target = shift + cur;
    match edge {
        LineEdge::Start => (target < at).then_some(target),
        LineEdge::End => (target == line.len()).then_some(target),
    }
}
