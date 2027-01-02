//! Markdown 文档解析产物的数据结构与辅助方法。

use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use super::{BlankRows, SourceMap, properties};

/// 行内图片在 [`Inline::text`] 里占的字符；第 n 个此字符对应 [`Inline::images`] 的第 n 项。
pub const IMAGE_MARK: char = '\u{FFFC}';

/// 是否为 Markdown 文件（按扩展名判断）。
pub fn is_markdown(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        ["md", "markdown", "mdown", "mkd", "mkdn"]
            .iter()
            .any(|m| e.eq_ignore_ascii_case(m))
    })
}

/// 叶子承载的内容。一个引用或列表内可以同时有正文、代码和分隔线。
/// 只描述这次解析的结果，不记录用户是手写、粘贴还是重新进入。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeafKind {
    /// 段落、标题和空列表项。
    Prose,
    /// 缩进或围栏代码。
    Code,
    /// 块级公式。
    Math,
    /// 分隔线。
    Rule,
    /// 表格。
    Table,
    /// 原生 HTML 块。
    Html,
}

impl LeafKind {
    /// 正文允许结构化回车和列表续写。
    pub fn is_prose(self) -> bool {
        self == Self::Prose
    }

    /// 表格按单元格处理光标与选择。
    pub fn is_table(self) -> bool {
        self == Self::Table
    }

    /// 正文和单元格按文字位置排版，其余按整块或块边缘排版。
    pub fn uses_text_position(self) -> bool {
        matches!(self, Self::Prose | Self::Table)
    }
}

/// 一个叶子块（见 [`Markdown::leaves`]）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeafRange {
    /// 在原文中的字节范围。
    pub range: Range<usize>,
    /// 叶子在所属容器内的语法类型。
    pub kind: LeafKind,
}

fn collect_inline_links<'a>(
    inline: &'a Inline,
    block_start: usize,
    visit: &mut impl FnMut(Range<usize>, &'a str, &'a str),
) {
    if inline.links.is_empty() || inline.map.is_empty() {
        return;
    }
    let base = block_start.saturating_add(inline.source);
    let mut run_start = 0usize;
    let mut active: Option<(u16, usize, usize)> = None;
    let mut flush = |active: Option<(u16, usize, usize)>| {
        if let Some((link, from, to)) = active
            && let Some(target) = inline.links.get(usize::from(link - 1))
            && let (Some(a), Some(b)) = (inline.map.source(from), inline.map.source_end(to))
            && a < b
        {
            visit(base + a..base + b, target, &inline.text[from..to]);
        }
    };
    for run in &inline.runs {
        let link = run.style.link;
        if link > 0 {
            match active {
                Some((cur, from, _)) if cur == link => {
                    active = Some((cur, from, run.end));
                }
                _ => {
                    flush(active);
                    active = Some((link, run_start, run.end));
                }
            }
        } else {
            flush(active);
            active = None;
        }
        run_start = run.end;
    }
    flush(active);
}

/// 在顶层块内记录可映射的链接。只缓存静态语法信息，断链状态由访问者实时判断。
#[derive(Debug, Clone, PartialEq, Eq)]
struct BodyLink {
    block: usize,
    range: Range<usize>,
    raw: Arc<str>,
}

/// 排版资源统计和链接索引。局部重解析只更新受影响的片段，
/// 避免每次按键都遍历整篇文档来确认不存在这些元素。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RenderIndex {
    /// 行内图片，含 Wiki 嵌入。
    pub images: usize,
    /// 语言为 base 的代码块。
    pub base_fences: usize,
    /// 可折叠的 details 块和 Mermaid 图。
    pub toggles: usize,
    links: Vec<BodyLink>,
    // 只收录可显示的顶层标题，顺序与 blocks 相同。
    headings: Vec<usize>,
}

impl RenderIndex {
    pub(crate) fn build(blocks: &[Block]) -> Self {
        Self::scan(blocks, true)
    }

    /// 页内大纲中的标题块序号。排版坐标从当前布局读取，不随解析结果缓存。
    pub fn heading_blocks(&self) -> &[usize] {
        &self.headings
    }

    fn scan(blocks: &[Block], index_content: bool) -> Self {
        let mut counts = Self::default();
        for (i, block) in blocks.iter().enumerate() {
            if index_content
                && let Block::Heading(_, inline) = block
                && inline
                    .text
                    .chars()
                    .any(|c| c != IMAGE_MARK && !c.is_control() && !c.is_whitespace())
            {
                counts.headings.push(i);
            }
            block.visit_parts(
                &mut |block| match block {
                    Block::Details { .. } => counts.toggles += 1,
                    Block::Code { lang, .. } if lang == "mermaid" => counts.toggles += 1,
                    Block::Code { lang, .. } if lang.eq_ignore_ascii_case("base") => {
                        counts.base_fences += 1
                    }
                    _ => {}
                },
                &mut |inline| {
                    counts.images += inline.images.len();
                    if !index_content {
                        return;
                    }
                    collect_inline_links(inline, 0, &mut |range, raw, _| {
                        let raw = counts
                            .links
                            .last()
                            .filter(|link| &*link.raw == raw)
                            .map_or_else(|| Arc::from(raw), |link| Arc::clone(&link.raw));
                        counts.links.push(BodyLink {
                            block: i,
                            range,
                            raw,
                        });
                    });
                },
            );
        }
        counts
    }

    /// 纯文本列表项在同一个顶层块内变化。后续列表项仍属该块，但块内字节位置改变。
    pub(crate) fn shift_list_links(&mut self, block: usize, after: usize, delta: isize) {
        let start = self.links.partition_point(|l| l.block < block);
        for link in self.links[start..]
            .iter_mut()
            .take_while(|l| l.block == block)
        {
            if link.range.start >= after {
                link.range.start = link.range.start.saturating_add_signed(delta);
                link.range.end = link.range.end.saturating_add_signed(delta);
            }
        }
    }

    pub(crate) fn replace(&mut self, start: usize, old: &[Block], new_len: usize, mut new: Self) {
        let end = start + old.len();
        // 块数不变时只更新编辑窗口，不移动后面未修改的标题。
        let first = self.headings.partition_point(|&i| i < start);
        let last = self.headings.partition_point(|&i| i < end);
        if new_len != old.len() {
            for i in &mut self.headings[last..] {
                *i = *i - old.len() + new_len;
            }
        }
        self.headings
            .splice(first..last, new.headings.into_iter().map(|i| i + start));

        let a = self.links.partition_point(|l| l.block < start);
        let b = self.links.partition_point(|l| l.block < end);
        if new_len != old.len() {
            for link in &mut self.links[b..] {
                link.block = link.block - old.len() + new_len;
            }
        }
        for link in &mut new.links {
            link.block += start;
        }
        self.links.splice(a..b, new.links);

        // 这里只需减去旧计数，不再分配已经移除的链接。
        let old = Self::scan(old, false);
        self.images = self.images - old.images + new.images;
        self.base_fences = self.base_fences - old.base_fences + new.base_fences;
        self.toggles = self.toggles - old.toggles + new.toggles;
    }
}

/// 解析完成的 Markdown 文档。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Markdown {
    /// 顶层的块，依次排列；脚注的内容统一放在最后。
    pub blocks: Vec<Block>,
    /// 与 blocks 同步的渲染元素统计和链接索引，含嵌套的内容。
    pub render_index: RenderIndex,
    /// 每个顶层块的内容哈希，与 `blocks` 一一对应。
    pub hashes: Vec<u64>,
    /// 每个顶层块的起始行号（从 0 起），与 `blocks` 一一对应，单调不减；分栏预览时两侧按它对齐
    /// 滚动。
    ///
    /// 移到最后的脚注算在原文末尾。
    pub lines: Vec<usize>,
    /// Packed byte offsets for blank rows, including the ordinary separator between blocks.
    pub blank_rows: BlankRows,
    /// Valid YAML header, kept separate from the normal Markdown blocks.
    pub properties: Option<(usize, Vec<properties::Field>)>,
    /// 每个顶层块在原文中的字节范围，与 `blocks` 一一对应；块里记下的原文位置（见
    /// [`SourceMap`]）都相对于范围的起点。
    ///
    /// 移到最后的脚注是脚注定义所在的范围，分隔线是原文末尾的空范围。
    pub ranges: Vec<Range<usize>>,
    /// 各叶子块（段落、标题、代码块、公式、分隔线、表格、HTML 块）按起点排列，互不重叠。
    ///
    /// 可编辑的预览中，光标所在的叶子块显示原文。
    pub leaves: Vec<LeafRange>,
    /// 原文的字节数：与当前文档的长度相比，得出解析之后又改了多少。
    pub len: usize,
    /// 本次解析使用的语法特性开关，供增量重解析和实时揭示保持一致。
    pub parse_options: crate::ParseOptions,
    /// 当前编辑位置有临时拆分的块。下一次解析不能直接复用旧窗口之外的结构。
    pub has_transient_blocks: bool,
    /// HTML 样式、锚点或图片在顶层块之间传递，需要保留完整上下文。
    pub(crate) has_cross_block_html: bool,
    /// 原文是否包含非脚注的链接引用定义（`[id]: url`），用于决定是否可安全局部增量重解析。
    pub has_link_defs: bool,
    /// 非脚注链接引用定义（`[id]: url`）所在原文行的字节范围，用于局部重解析时仅在命中时回退。
    pub link_def_ranges: Vec<Range<usize>>,
    /// 定义表与引用展开的保守上界。无定义或超出缓存预算时不建索引。
    pub(crate) reference_index: Option<crate::references::Index>,
    /// 原文是否包含已展开的 `[TOC]` 目录块，标题变化时需整篇重解析以刷新目录。
    pub has_toc: bool,
    /// 每行第一个双美元号的原文字节位置。未闭合的标记也会影响实时编辑。
    pub(crate) double_dollars: Vec<usize>,
}

// 只用于排除肯定没有公式围栏的前缀。一个超长的美元符号串只占一个位置。
pub(crate) fn double_dollars(source: &str) -> Vec<usize> {
    let mut positions = Vec::new();
    let mut start = 0;
    while let Some(next) = memchr::memmem::find(&source.as_bytes()[start..], b"$$") {
        let at = start + next;
        positions.push(at);
        let Some(end) = memchr::memchr2(b'\r', b'\n', &source.as_bytes()[at..]) else {
            break;
        };
        start = at + end + 1;
    }
    positions
}

impl Markdown {
    /// 编辑前缀内是否出现过 `$$`。候选可能在行内或代码里，命中时仍由原文判断。
    pub fn may_have_math_fence_before(&self, end: usize) -> bool {
        self.double_dollars
            .first()
            .is_some_and(|start| *start < end)
    }

    /// A single separator that only occupies block spacing in the editable view.
    pub fn collapsed_separator_before(&self, block: usize) -> Option<Range<usize>> {
        self.blocks.get(block.checked_sub(1)?)?;
        self.blank_rows.separator_before(block)
    }

    /// Source range of the collapsed separator containing `source`, if any.
    pub fn collapsed_separator_at(&self, source: usize) -> Option<Range<usize>> {
        let blocks = self.ranges.get(..self.blank_rows.before_len())?;
        let next = blocks.partition_point(|range| range.start <= source);
        let separator = self.collapsed_separator_before(next)?;
        separator.contains(&source).then_some(separator)
    }

    /// 枚举整篇解析文档中所有正文链接的原文 UTF-8 字节范围与强类型目标。
    ///
    /// 用于把断链校验等诊断信息统一接入非侵入式装饰层。
    pub fn links_with_ranges(&self) -> Vec<(Range<usize>, crate::note_links::LinkTarget)> {
        self.links_with_text()
            .into_iter()
            .map(|(range, target, _)| (range, target))
            .collect()
    }

    /// Source range, typed destination and visible text for each body link.
    pub fn links_with_text(&self) -> Vec<(Range<usize>, crate::note_links::LinkTarget, &str)> {
        let mut out = Vec::new();
        self.visit_raw_links(|range, raw, text| {
            if let Some(target) = crate::note_links::LinkTarget::from_inline_url(raw) {
                out.push((range, target, text));
            }
        });
        out
    }

    /// 依次访问链接，不为整篇文档分配临时列表。相邻的相同目标只解析一次。
    pub fn visit_link_ranges(
        &self,
        visit: impl FnMut(usize, Range<usize>, &crate::note_links::LinkTarget),
    ) {
        self.visit_mapped_link_ranges(std::convert::identity, visit);
    }

    /// 将连续相同的链接目标只转换一次。访问每处链接时保留原序号、范围，
    /// 转换结果仅在本次遍历中复用，文档和工作区变化后重新计算。
    pub fn visit_mapped_link_ranges<T>(
        &self,
        mut map: impl FnMut(crate::note_links::LinkTarget) -> T,
        mut visit: impl FnMut(usize, Range<usize>, &T),
    ) {
        let mut previous = None;
        let mut index = 0;
        for link in &self.render_index.links {
            let raw = &*link.raw;
            if !matches!(previous, Some((last, _)) if last == raw) {
                previous = Some((
                    raw,
                    crate::note_links::LinkTarget::from_inline_url(raw).map(&mut map),
                ));
            }
            if let Some((_, Some(target))) = &previous {
                let base = self.ranges[link.block].start;
                visit(
                    index,
                    base + link.range.start..base + link.range.end,
                    target,
                );
                index += 1;
            }
        }
    }

    fn visit_raw_links<'a>(&'a self, mut visit: impl FnMut(Range<usize>, &'a str, &'a str)) {
        for (block, range) in self.blocks.iter().zip(&self.ranges) {
            block
                .visit_inlines(&mut |inline| collect_inline_links(inline, range.start, &mut visit));
        }
    }
}

/// 在脚注 `number` 的内容末尾加一个跳回正文引用处的 ↩。
///
/// 该字符接在最后一段之后；最后一块不是段落时另起一段。
pub(super) fn backlink(blocks: &mut Vec<Block>, number: &str) {
    if !matches!(blocks.last(), Some(Block::Paragraph(_))) {
        blocks.push(Block::Paragraph(Inline::default()));
    }
    let Some(Block::Paragraph(inline)) = blocks.last_mut() else {
        return;
    };
    if !inline.text.is_empty() {
        inline.push(" ", Style::default());
    }
    inline.links.push(format!("#fnref-{number}"));
    let link = u16::try_from(inline.links.len()).unwrap_or(u16::MAX);
    inline.push(
        "↩",
        Style {
            link,
            ..Style::default()
        },
    );
}

/// 一个块。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Block {
    /// 段落。
    Paragraph(Inline),
    /// 标题，级别 1 至 6。
    Heading(u8, Inline),
    /// 代码块。
    Code {
        /// 围栏后面写的第一个词；没有写语言时为空。
        lang: String,
        /// 代码，末尾不带换行。
        text: String,
        /// 代码与原文的对照，原文位置相对所在顶层块的起点；HTML 的 `<pre>` 中没有对照。
        map: SourceMap,
        /// 围栏代码块开围栏在原文中的起点（相对所在顶层块）；缩进或 HTML 代码块为 `None`。
        fence: Option<usize>,
    },
    /// 引用；GFM 的 `> [!NOTE]` 这类提示块带上种类。
    Quote(Option<Alert>, Vec<Block>),
    /// 列表：有序列表的起始编号，无序列表为 `None`。
    List(Option<u64>, Vec<Item>),
    /// 表格：各列的对齐方式、各行单元格、第一行是不是表头（Markdown 的表格总是，HTML 写的
    /// 看第一行是不是 `<th>`）。
    Table(Vec<Align>, Vec<Vec<Inline>>, bool),
    /// 单独成行的公式（`$$…$$`、```` ```math ````）：LaTeX 原文（见 [`super::math`]）和公式在原文中的
    /// 起点（字节偏移，解析完成后相对所在的顶层块）。
    Math(String, usize),
    /// 分隔线和它在原文中的起点（字节偏移，解析完成后相对所在的顶层块）；HTML 的 `<hr>`、
    /// 脚注之前生成的分隔线没有对应的原文，为 `None`。
    Rule(Option<usize>),
    /// 一条脚注：编号（按正文里第一次引用的先后）和内容。
    Footnote(String, Vec<Block>),
    /// HTML 的 `<details>`：点标题（`<summary>`，没写时是「Details」）展开、收起的一块。
    Details {
        /// 是否写了 `open` 属性；带 `open` 时一开始就是展开的。
        open: bool,
        /// 标题。
        summary: Inline,
        /// 展开时显示的内容。
        blocks: Vec<Block>,
    },
}

impl Block {
    /// 列表项内，前方能放置空段的块及其相对顶层块的原文位置。索引与排版用同一落点。
    pub fn list_gap_anchor(&self) -> Option<usize> {
        match self {
            Self::Paragraph(text) | Self::Heading(_, text) => Some(text.source),
            Self::List(_, items) => Some(items.first()?.meta.as_ref()?.range.start),
            _ => None,
        }
    }

    pub(super) fn visit_inlines<'a>(&'a self, visit: &mut impl FnMut(&'a Inline)) {
        self.visit_parts(&mut |_| {}, visit);
    }

    fn visit_parts<'a>(
        &'a self,
        block: &mut impl FnMut(&'a Block),
        visit: &mut impl FnMut(&'a Inline),
    ) {
        block(self);
        match self {
            Block::Paragraph(inline) | Block::Heading(_, inline) => {
                visit(inline);
            }
            Block::Quote(_, blocks) | Block::Footnote(_, blocks) => {
                for b in blocks {
                    b.visit_parts(block, visit);
                }
            }
            Block::List(_, items) => {
                for item in items {
                    for b in &item.blocks {
                        b.visit_parts(block, visit);
                    }
                }
            }
            Block::Table(_, rows, _) => {
                for row in rows {
                    for cell in row {
                        visit(cell);
                    }
                }
            }
            Block::Details {
                summary, blocks, ..
            } => {
                visit(summary);
                for b in blocks {
                    b.visit_parts(block, visit);
                }
            }
            Block::Code { .. } | Block::Math(..) | Block::Rule(_) => {}
        }
    }

    /// 包含指定字节的候选图片原文，位置相对顶层块。HTML 块中后续空格可能
    /// 映射到标签内部，所以以解析图片时记录的长度为准。
    pub fn image_source_window(&self, byte: usize, leaf_end: usize) -> Option<Range<usize>> {
        let mut found = None;
        self.visit_inlines(&mut |inline| {
            if inline.images.is_empty() || inline.source > byte {
                return;
            }
            for ((at, _), image) in inline.text.match_indices(IMAGE_MARK).zip(&inline.images) {
                // 紧邻正文的零长度图片锚点可能合并到上一段的终点。
                let Some(start) = inline.source_of(at) else {
                    continue;
                };
                if start > byte {
                    break;
                }
                let end = start + image.source_len as usize;
                if byte < end && end <= leaf_end {
                    found = Some(start..end);
                }
            }
        });
        found
    }
}

/// 真实列表项的原文范围和源文本指纹。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ListItemMeta {
    /// 相对顶层块起点的原文字节范围。
    pub range: Range<usize>,
    /// 项原文的哈希，包含列表标记和内部换行。
    pub hash: u64,
    /// 单行普通项的正文相对于标记的字节偏移。显示额外空格时，排版叶子可以早于正文。
    pub(super) plain_content_start: Option<u8>,
}

impl ListItemMeta {
    /// 此项只有一行普通文本，其原文哈希足以标识排版内容。
    pub fn is_plain_line(&self) -> bool {
        self.plain_content_start.is_some()
    }
}

/// 列表里的一项。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Item {
    /// 原文的列表项范围，自动生成的项没有此范围。
    pub meta: Option<ListItemMeta>,
    /// 任务列表的勾选状态；不是任务时为 `None`。
    pub task: Option<bool>,
    /// 勾选框 `[ ]` 在原文中的位置（字节偏移，相对顶层块的开头）。
    ///
    /// 点击预览中的勾选框时据此修改原文；不是任务项时为 0。
    pub task_source: usize,
    /// 内容。
    pub blocks: Vec<Block>,
    /// Count of blank lines strictly between the preceding sibling item and this item.
    pub blank_lines_before: u16,
    /// 记号之后没有空格的空项（原文只有 `-`、`1.`）：按文字显示记号，不画圆点和序号。
    ///
    /// 输入记号后再输入空格才成为列表项；`blocks` 是记号原文构成的一个段落。
    pub bare: bool,
}

/// 表格一列的对齐方式；HTML 的 `align="center"` 等写法也归到这里的各变体。
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Align {
    /// 没有指定对齐方式，按左对齐显示。
    #[default]
    None,
    /// 左对齐。
    Left,
    /// 居中。
    Center,
    /// 右对齐。
    Right,
}

/// GFM 的提示块种类（`> [!NOTE]` 等）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Alert {
    /// `[!NOTE]`。
    Note,
    /// `[!TIP]`。
    Tip,
    /// `[!IMPORTANT]`。
    Important,
    /// `[!WARNING]`。
    Warning,
    /// `[!CAUTION]`。
    Caution,
}

impl Alert {
    /// 全部 5 种提示块种类（按展示顺序）。
    pub const ALL: [Self; 5] = [
        Self::Note,
        Self::Tip,
        Self::Important,
        Self::Warning,
        Self::Caution,
    ];

    /// 写在 `[!...]` 中的大写标记。
    pub fn tag(self) -> &'static str {
        match self {
            Self::Note => "NOTE",
            Self::Tip => "TIP",
            Self::Important => "IMPORTANT",
            Self::Warning => "WARNING",
            Self::Caution => "CAUTION",
        }
    }

    /// 提示块渲染时显示的默认标题。
    pub fn title(self) -> &'static str {
        match self {
            Self::Note => "Note",
            Self::Tip => "Tip",
            Self::Important => "Important",
            Self::Warning => "Warning",
            Self::Caution => "Caution",
        }
    }

    /// 按不区分大小写的标记名识别提示块种类。
    pub fn from_tag(tag: &str) -> Option<Self> {
        match tag.to_ascii_uppercase().as_str() {
            "NOTE" => Some(Self::Note),
            "TIP" => Some(Self::Tip),
            "IMPORTANT" => Some(Self::Important),
            "WARNING" => Some(Self::Warning),
            "CAUTION" => Some(Self::Caution),
            _ => None,
        }
    }
}

/// 一段行内文字：文字本身，加上按顺序覆盖全部文字的样式段。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Inline {
    /// 文字；软换行已换成空格，硬换行是 `\n`，图片是 [`IMAGE_MARK`]。
    pub text: String,
    /// 样式段：每段到 `end`（字节偏移，不含）为止，前一段的 `end` 是这一段的起点。
    pub runs: Vec<Run>,
    /// 链接地址，[`Style::link`] 从 1 起指向这里。
    pub links: Vec<String>,
    /// 图片，按在文字里出现的先后。
    pub images: Vec<Image>,
    /// 段落、标题的对齐：外面包着 `<p align="center">`、`<div align="center">` 这类 HTML 时
    /// 不为 [`Align::None`]（README 顶部居中的图标、徽章常用这种写法）。
    pub align: Align,
    /// 文字与原文的对照，原文位置相对于 [`Inline::source`]；由原文生成的文字（列表、表格之外
    /// 自动加的标题、front matter 的表格）为空。
    pub map: SourceMap,
    /// HTML 写的锚点（`<a id="…">`、`<a name="…">`，转成小写）：排版时记在这段文字所在块的
    /// 上边缘，链接 `#…` 可以转到这里。
    pub ids: Vec<String>,
    /// 这段文字最靠前的原文位置（字节偏移，相对所在顶层块的起点，见 [`Markdown::ranges`]）。
    ///
    /// 不计入哈希：排版缓存按内容取用，同样的文字挪了位置仍然命中，取出时再按记录的原文
    /// 位置偏移。
    pub source: usize,
}

impl Hash for Inline {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.text.hash(state);
        self.runs.hash(state);
        self.links.hash(state);
        self.images.hash(state);
        self.align.hash(state);
        self.map.hash(state);
        self.ids.hash(state);
    }
}

/// 一段同样式的文字，范围见 [`Inline::runs`]。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Run {
    /// 这一段的终点（字节偏移，不含）。
    pub end: usize,
    /// 样式。
    pub style: Style,
}

/// 行内样式。
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Style {
    /// [`Style::STRONG`] 等标志位。
    pub flags: u16,
    /// 所在链接在 [`Inline::links`] 中的序号加 1；不是链接时为 0。
    pub link: u16,
}

impl Style {
    /// 粗体。
    pub const STRONG: u16 = 1;
    /// 斜体。
    pub const EMPHASIS: u16 = 1 << 1;
    /// 删除线。
    pub const STRIKE: u16 = 1 << 2;
    /// 行内代码。
    pub const CODE: u16 = 1 << 3;
    /// 脚注引用（上标的编号）。
    pub const NOTE: u16 = 1 << 4;
    /// 上标（HTML 的 `<sup>`）。
    pub const SUP: u16 = 1 << 5;
    /// 下标（HTML 的 `<sub>`）。
    pub const SUB: u16 = 1 << 6;
    /// 行内公式：这一段文字是 LaTeX 原文，排版时按 [`super::math::parse`] 排成公式。
    pub const MATH: u16 = 1 << 7;
    /// 下划线（HTML 的 `<u>`、`<ins>`）。
    pub const UNDERLINE: u16 = 1 << 8;
    /// 荧光笔底色（HTML 的 `<mark>`）。
    pub const MARK: u16 = 1 << 9;
    /// 小一号的字（HTML 的 `<small>`）。
    pub const SMALL: u16 = 1 << 10;
    /// Markdown 的标记（`**`、`[`、`](网址)`、`` ` ``、`#` 等）。
    ///
    /// 可编辑的预览中，光标所在段落内光标接触到的元素显示其标记，以次要色排版（见 [`super::reveal`]）。
    pub const SYNTAX: u16 = 1 << 11;
    /// Text inserted by the platform IME before it is committed.
    pub const PREEDIT: u16 = 1 << 12;

    /// 是否带有标志 `flag`。
    pub fn has(self, flag: u16) -> bool {
        self.flags & flag != 0
    }
}

/// 一张图片。
#[derive(Debug, Default, Clone, PartialEq, Eq, Hash)]
pub struct Image {
    /// 图片标记在原文中的字节长度。不包括前后的文字和容器标记。
    pub source_len: u32,
    /// Wiki 嵌入的竖线后可直接写尺寸，只有这种嵌入允许按文件名回退查找。
    pub wiki: bool,
    /// 地址：相对路径、绝对路径或网址，不解析、不转义。
    pub url: String,
    /// 替代文字：图片无法显示时显示的文字。
    pub alt: String,
    /// 写明的宽度：HTML 的 `width`、`style="width: …"`，或替代文字末尾的 `|300`。
    pub width: Option<Length>,
    /// 写明的高度（像素）：HTML 的 `height`、`style="height: …"`，或替代文字末尾的 `|300x200`。
    pub height: Option<u32>,
    /// `style="zoom: …"` 写明的缩放比例（百分数），只在没有写明宽高时生效。
    pub zoom: Option<u32>,
    /// 深色外观时换用的地址：`<picture>` 里 `media="(prefers-color-scheme: dark)"` 的
    /// `<source>` 的地址（README 常这样为深色主题配一张图）。
    pub dark: Option<String>,
}

/// HTML 里写的宽度。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Length {
    /// 像素（`width="200"`、`width="200px"`）。
    Px(u32),
    /// 占一行宽度的百分比，取值单位是万分之一（`width="49.45%"` 为 4945）。
    ///
    /// 用这种写法可以让几张图并排显示。
    Percent(u32),
}

impl Inline {
    /// Resolve a 1-based link slot to a strongly typed [`crate::note_links::LinkTarget`].
    pub fn link_target(&self, link: u16) -> Option<crate::note_links::LinkTarget> {
        let raw = self.links.get(link.checked_sub(1)? as usize)?;
        crate::note_links::LinkTarget::from_inline_url(raw)
    }

    /// 依次返回各样式段的字节范围和样式。
    pub fn runs(&self) -> impl Iterator<Item = (Range<usize>, Style)> + '_ {
        let mut start = 0;
        self.runs.iter().map(move |run| {
            let range = start..run.end;
            start = run.end;
            (range, run.style)
        })
    }

    /// 文字中第 `at` 个字节在原文中的位置（字节偏移，相对所在顶层块的起点）；没有对照时
    /// 为 `None`。
    pub fn source_of(&self, at: usize) -> Option<usize> {
        self.map.source(at).map(|s| s + self.source)
    }

    /// 返回文字中第 `at` 个字节在所在顶层块原文中的位置；仅匹配真实对照段或零长度锚点。
    pub fn char_source_of(&self, at: usize) -> Option<usize> {
        self.map.char_source(at).map(|s| s + self.source)
    }

    /// 是否没有可显示的内容（只有空白）。
    pub fn is_blank(&self) -> bool {
        self.text.trim().is_empty()
    }

    /// 追加一段没有源码位置的生成文字，合并相邻且样式相同的段。
    pub fn push(&mut self, text: &str, style: Style) {
        if text.is_empty() {
            return;
        }
        self.text.push_str(text);
        match self.runs.last_mut() {
            Some(last) if last.style == style => last.end = self.text.len(),
            _ => self.runs.push(Run {
                end: self.text.len(),
                style,
            }),
        }
    }

    /// 去掉开头和末尾的空白（HTML 里常见，分段处的换行和缩进）。
    pub(super) fn trim(mut self) -> Inline {
        let start = self.text.len() - self.text.trim_start().len();
        let end = self.text.trim_end().len().max(start);
        if start == 0 && end == self.text.len() {
            return self;
        }
        let text = self.text[start..end].to_owned();
        self.map.replace(0..start, 0);
        let runs = self
            .runs()
            .filter_map(|(range, style)| {
                let (from, to) = (range.start.max(start), range.end.min(end));
                (from < to).then_some(Run {
                    end: to - start,
                    style,
                })
            })
            .collect();
        self.text = text;
        self.runs = runs;
        self
    }
}

#[test]
fn link_visitor_preserves_order_targets_and_ranges() {
    let source = "[one](a.md) [**two**](a.md) [three](#here)\n\n> [四](b.md) [five](a.md)";
    let parsed = crate::parse(source);
    let mut found = Vec::new();
    parsed.visit_link_ranges(|index, range, target| {
        assert_eq!(index, found.len());
        found.push((range, target.clone()));
    });
    assert_eq!(found.len(), 5);
    assert_eq!(found, parsed.links_with_ranges());
    assert_eq!(found[0].1, found[1].1);
    assert_ne!(found[1].1, found[2].1);
    assert_eq!(&source[found[3].0.clone()], "四");
    assert_eq!(found[0].1, found[4].1);
}

#[test]
fn outline_tracks_top_level_text_headings_through_block_replacement() {
    let mut doc = crate::parse("# A\n\n> # nested\n\n## ![pic](x.png)\n\n## B\n\nbody\n\n# C");
    assert_eq!(doc.render_index.heading_blocks(), &[0, 3, 5]);
    let new = crate::parse("text\n\n# D\n\n## E");
    doc.render_index
        .replace(3, &doc.blocks[3..4], new.blocks.len(), new.render_index);
    assert_eq!(doc.render_index.heading_blocks(), &[0, 4, 5, 7]);
    doc.render_index
        .replace(3, &new.blocks, 0, RenderIndex::default());
    assert_eq!(doc.render_index.heading_blocks(), &[0, 4]);
}

#[test]
fn render_index_includes_nested_blocks_and_inline_images() {
    let plain = crate::parse("a\n\n- one\n- two\n- three\n");
    assert_eq!(plain.render_index, RenderIndex::default());
    let source = "> ![cover](cover.png)\n\n- ![pic](pic.png)\n\n> ```BaSe\n> key\n> ```\n\n```mermaid\ngraph TD\n```\n\n<details><summary>Open</summary>\n\nText\n\n</details>\n";
    let parsed = crate::parse(source);
    assert_eq!(
        parsed.render_index,
        RenderIndex {
            images: 2,
            base_fences: 1,
            toggles: 2,
            ..Default::default()
        }
    );
}

#[test]
fn repeated_link_targets_are_resolved_once_without_renumbering() {
    let md = crate::parse("[a](a.md) [**two**](a.md)\n\n> [b](b.md) [c](a.md)");
    let mut calls = 0;
    let mut links = Vec::new();
    md.visit_mapped_link_ranges(
        |target| {
            calls += 1;
            target
        },
        |index, range, target| {
            assert_eq!(links.len(), index);
            links.push((range, target.clone()));
        },
    );
    assert_eq!(links, md.links_with_ranges());
    assert_eq!(links.len(), 4);
    assert_eq!(calls, 3);
}
