//! Markdown 预览的文档结构：pulldown-cmark 解析（CommonMark 加 GFM 扩展：表格、任务列表、
//! 删除线、脚注、`> [!NOTE]` 提示块），转成排版要用的块和行内文字。
//!
//! 这里只描述内容，不涉及字号、颜色和坐标。解析在后台线程进行，每个顶层块带内容哈希，未变化的
//! 块沿用上次的排版结果。HTML 只认常见的标签：其余去掉标签、只留文字，HTML 注释不显示。

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::ops::Range;

use pulldown_cmark::{
    Alignment, BlockQuoteKind, CodeBlockKind, Event, HeadingLevel, Options, Tag, TagEnd,
};

/// 解析时启用的扩展：GFM 的表格、删除线、任务列表、提示块，以及脚注、文首的 YAML 和公式。
pub fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_GFM
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
        | Options::ENABLE_MATH
        | Options::ENABLE_WIKILINKS
}

mod comment;
pub mod convert;
mod delims;
mod list_numbering;
pub mod list_syntax;
mod math_source;
pub mod note_links;
pub use note_links::LinkTarget;
mod parse_options;
pub use parse_options::ParseOptions;
mod references;
mod search_text;
pub use search_text::{SearchPassage, SearchText, search_source_line, search_text};
mod types;
use types::backlink;
pub use types::{
    Alert, Align, Block, IMAGE_MARK, Image, Inline, Item, LeafKind, LeafRange, Length,
    ListItemMeta, Markdown, RenderIndex, Run, Style, is_markdown,
};

/// 容器块的最大嵌套层数（层）：引用、列表和列表项、脚注、`<details>` 各算一层。
///
/// 解析结果的处理按层递归（收缩容量、调整原文位置、比较、释放，以及预览的排版和绘制），数万层
/// `>` 会导致栈溢出、进程中止。超过上限的引用、列表、`<details>` 结束时不再嵌套一层，其中的块
/// 直接放进外层容器，文字仍然显示。依据 Markdown 解析器 markdown-it 的 `maxNesting` 默认值。
const MAX_NESTING: usize = 100;

impl ListItemMeta {
    /// 从原文计算列表项的范围与内容哈希。临时空项也使用真实的标记位置。
    pub fn from_source(source: &str, range: Range<usize>) -> Option<Self> {
        let start = range.start;
        // 解析器在切片末尾会把分隔空行也算进最后一项。只保留到
        // 最后一行内容的行末，正文行的尾空格和项内换行仍属于写作者。
        let raw = source.get(range)?;
        let content_end = raw.trim_end_matches([' ', '\t', '\r', '\n']).len();
        let raw = match raw[content_end..].find(['\r', '\n']) {
            Some(offset) => &raw[..content_end + offset],
            None => raw,
        };
        let mut hash = DefaultHasher::new();
        raw.hash(&mut hash);
        Some(Self {
            range: start..start + raw.len(),
            hash: hash.finish(),
            plain_content_start: incremental::plain_list_content(raw)
                .and_then(|n| u8::try_from(n).ok()),
        })
    }
}

/// 编辑器核心 · Markdown 解析入口：从原文构建块、行内样式和源码位置映射。
/// 映射供点击、选区和结构编辑回到原文使用；解析结果不作为保存时的文本来源。
pub fn parse(text: &str) -> Markdown {
    parse_with_options(text, ParseOptions::default())
}

/// Parse Markdown with optional visible breaks at ordinary newlines.
pub fn parse_with_line_breaks(text: &str, preserve_line_breaks: bool) -> Markdown {
    parse_with_options(text, ParseOptions::with_line_breaks(preserve_line_breaks))
}

/// 按给定语法与排版开关解析 Markdown 文档。
pub fn parse_with_options(text: &str, options: ParseOptions) -> Markdown {
    parse_in(text, options, ParseMode::Document)
}

/// 仅供正在输入的可编辑预览使用。导出、打开原文和链接改写均使用完整文档语义。
pub fn parse_for_editing(text: &str, options: ParseOptions, at: usize) -> Markdown {
    parse_in(text, options, ParseMode::Editing(at.min(text.len())))
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
enum ParseMode {
    #[default]
    Document,
    Editing(usize),
    // 只在光标所在的原文视图显示裸标记，避免把光标样式写进文档快照。
    Reveal(usize),
}

impl ParseMode {
    fn at(self) -> Option<usize> {
        match self {
            Self::Document => None,
            Self::Editing(at) | Self::Reveal(at) => Some(at),
        }
    }

    fn editing(self, range: Range<usize>) -> bool {
        self.at()
            .is_some_and(|at| range.start <= at && at <= range.end)
    }

    fn revealing(self, range: Range<usize>) -> bool {
        matches!(self, Self::Reveal(_)) && self.editing(range)
    }
}

fn parse_in(text: &str, options: ParseOptions, mode: ParseMode) -> Markdown {
    parse_with_scope(text, options, mode, None)
}

fn parse_with_scope(
    text: &str,
    options: ParseOptions,
    mode: ParseMode,
    scope: Option<references::Scope>,
) -> Markdown {
    let eff = options.effective();
    let chunks = mode
        .at()
        .and_then(|at| transient::split_transient_chunks(text, eff, at));
    let mut builder = Builder {
        mode,
        has_transient_blocks: chunks.is_some(),
        options: eff,
        source: text,
        ..Builder::default()
    };
    let mut capture = references::Capture::new(scope);
    let events = math_source::configured_events(text, eff, chunks, Some(&mut capture));
    for (event, range) in note_links::events_stream(events, text, eff.wiki_links) {
        builder.step(event, range);
    }
    builder.finish(text, capture)
}

/// Return the source byte and state of each real Markdown task checkbox.
pub fn task_markers(text: &str) -> impl Iterator<Item = (usize, bool)> + '_ {
    source_events_with(text, ParseOptions::default()).filter_map(|(event, range)| match event {
        Event::TaskListMarker(checked) => Some((range.start, checked)),
        _ => None,
    })
}

pub(crate) use math_source::source_events;
pub use math_source::source_events_with;
mod reading;
pub use reading::{body_events_with, reading_fragment};

/// Source extent, info string, and code content of one fenced block.
pub struct CodeFence<'a> {
    /// The range includes both fence lines when the closing fence is present.
    pub source: Range<usize>,
    /// The parser's language and attributes from the opening line.
    pub info: pulldown_cmark::CowStr<'a>,
    /// The source range covering the code lines, without the fence lines.
    pub content: Option<Range<usize>>,
}

/// Find fenced code using the same block syntax as the preview.
pub fn code_fences(text: &str) -> impl Iterator<Item = CodeFence<'_>> + '_ {
    let mut fence: Option<CodeFence<'_>> = None;
    source_events(text, options()).filter_map(move |(event, range)| match event {
        Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) => {
            fence = Some(CodeFence {
                source: range,
                info,
                content: None,
            });
            None
        }
        Event::Text(_) => {
            if let Some(fence) = &mut fence {
                fence.content.get_or_insert(range).end = range.end;
            }
            None
        }
        Event::End(TagEnd::CodeBlock) => fence.take(),
        _ => None,
    })
}

/// 正在收集行内文字的块。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Leaf {
    Paragraph,
    Heading(u8),
    /// 表格的一个单元格。
    Cell,
    /// 紧凑列表的一项里直接写的文字（没有 `Paragraph` 包着），当作段落。
    Loose,
    /// `<details>` 的标题。
    Summary,
}

/// 还没结束的容器块。
#[derive(Debug)]
enum Container {
    Quote(Option<Alert>, Vec<Block>),
    List(Option<u64>, Vec<Item>),
    /// 列表的一项：原文起点、勾选状态、勾选框在原文中的位置（见 [`Item::task_source`]）和内容。
    Item(usize, Option<(bool, usize)>, Vec<Block>),
    Footnote(String, Vec<Block>),
    /// `<details>`：有没有 `open`、标签上的 `id`、标题、里面的块。
    Details(bool, Vec<String>, Option<Inline>, Vec<Block>),
    /// 各列对齐、已经结束的行、正在填的一行、第一行是不是表头。
    Table(Vec<Align>, Vec<Vec<Inline>>, Vec<Inline>, bool),
}

/// 解析过程中逐步收集块和行内文字的状态。
#[derive(Debug, Default)]
struct Builder<'s> {
    mode: ParseMode,
    has_transient_blocks: bool,
    has_cross_block_html: bool,
    options: ParseOptions,
    /// 原文。
    source: &'s str,
    /// 当前事件在原文中的范围（`start..end`），以及在其中已经对照到哪里（见 [`locate`]）。
    start: usize,
    cursor: usize,
    end: usize,
    /// 最近一个软换行在原文中的位置：换成的空格对应这里。
    soft_at: usize,
    /// 正在收集的代码块与原文的对照。
    code_map: SourceMap,
    root: Vec<Block>,
    stack: Vec<Container>,
    /// HTML 容器在栈中的深度。只有 HTML 自己打开的容器才能被结束标签关闭。
    html_containers: Vec<usize>,
    inline: Option<(Leaf, Inline)>,
    /// 行内样式的栈：强调、链接等开始时压入，结束时弹出。
    styles: Vec<Style>,
    /// 正在收集替代文字的图片。
    image: Option<Image>,
    /// 正在收集的代码块：语言、代码和开围栏在原文中的起点。
    code: Option<(String, String, Option<usize>)>,
    /// 正在收集的 HTML 块。
    html: Option<String>,
    /// 当前 HTML 块中已读到的 `<img>` 个数。
    html_images: usize,
    /// 正文里引用过的脚注标签，按第一次引用的先后；编号是位置加 1。
    notes: Vec<String>,
    /// 脚注的内容和定义所在的原文范围，放到文档最后。
    footnotes: Vec<(String, Vec<Block>, Range<usize>)>,
    /// 包着当前内容的 HTML 标签（`<p>`、`<div>`、`<center>`、`<h1>`……）各自的对齐，一层一层。
    aligns: Vec<Align>,
    /// 刚才有一个软换行，还没决定要不要换成空格：两边都是中日韩文字时不加（中文段落里折行处
    /// 不会多出一个空格），否则加一个空格。
    soft: bool,
    /// `<picture>` 里浅色、深色外观的 `<source>` 写的地址，留给后面的 `<img>`。
    sources: (Option<String>, Option<String>),
    /// 正在填的 HTML 表格单元格是 `<th>`（或者正在写 `<dt>`），压了一层粗体，结束时弹出。
    cell_style: bool,
    /// 正在收集的代码块是文件开头的 YAML front matter。
    front: bool,
    /// `pulldown-cmark` 实际解析出了文档开头的元数据块。
    has_metadata_block: bool,
    /// 当前顶层块在原文里的起点（字节偏移）。
    start_at: usize,
    /// 各顶层块在原文中的范围，与 `root` 一一对应。
    ranges: Vec<Range<usize>>,
    /// 各叶子块，见 [`Markdown::leaves`]。
    leaves: Vec<LeafRange>,
    /// 正在收集的行内文字所在叶子块的范围：参与收集的各事件的范围合起来。
    ///
    /// 紧凑列表的一项没有段落事件，范围只能这样得到。
    leaf: Option<Range<usize>>,
    /// 正在处理 HTML 块：块里排出的段落、表格不单独记为叶子块，整个 HTML 块是一个。
    in_html: bool,
    /// 还没有落到段落或标题上的锚点（见 [`Inline::ids`]）：写在段落之外，或者所在的段落没有
    /// 文字，记到下一个段落或标题上。
    ids: Vec<String>,
}

impl Builder<'_> {
    // 原生 Markdown 块边界上的样式栈应当已配平。HTML 可以让样式、
    // 图片来源或待绑定的锚点跨到下一个块，单独解析该块无法重建。
    fn carries_html(&self) -> bool {
        !self.styles.is_empty()
            || self.aligns.last().is_some_and(|&a| a != Align::None)
            || !self.ids.is_empty()
            || self.sources.0.is_some()
            || self.sources.1.is_some()
            || self.cell_style
    }

    fn step(&mut self, event: Event<'_>, range: Range<usize>) {
        // 顶层段落开头的 1–3 个空格在 CommonMark 中会被略过；保留到行首，使段首输入空格时
        // 仍归属该段落且能实时展示与定位。
        let block_start = if matches!(event, Event::Start(Tag::Paragraph)) && self.stack.is_empty()
        {
            let line_start = self.source[..range.start]
                .rfind(['\r', '\n'])
                .map_or(0, |n| n + 1);
            if line_start < range.start
                && self.source[line_start..range.start]
                    .bytes()
                    .all(|b| matches!(b, b' ' | b'\t'))
            {
                line_start
            } else {
                range.start
            }
        } else {
            range.start
        };
        // 顶层块开始的地方：不在任何容器、段落、代码块、HTML 块里。分隔线没有开始、结束两个
        // 事件，只有一个。
        if matches!(event, Event::Start(_) | Event::Rule)
            && self.stack.is_empty()
            && self.inline.is_none()
            && self.code.is_none()
            && self.html.is_none()
        {
            self.has_cross_block_html |= self.carries_html();
            self.start_at = block_start;
        }
        (self.start, self.cursor, self.end) = (range.start, range.start, range.end);
        self.event(event);
        if self.inline.is_some() {
            let leaf = self.leaf.get_or_insert(block_start..range.end);
            *leaf = leaf.start.min(block_start)..leaf.end.max(range.end);
        }
    }

    fn style(&self) -> Style {
        self.styles.last().copied().unwrap_or_default()
    }

    fn push_style(&mut self, flags: u16, link: Option<u16>) {
        let mut style = self.style();
        style.flags |= flags;
        if let Some(link) = link {
            style.link = link;
        }
        self.styles.push(style);
    }

    /// 当前行内文字；不在段落、标题或单元格里时（紧凑列表的一项）新开一段。
    fn inline(&mut self) -> &mut Inline {
        &mut self
            .inline
            .get_or_insert_with(|| (Leaf::Loose, Inline::default()))
            .1
    }

    fn text(&mut self, text: &str, flags: u16) {
        if let Some(image) = &mut self.image {
            image.alt.push_str(text);
        } else if let Some((_, code, _)) = &mut self.code {
            let at = code.len();
            code.push_str(text);
            locate(
                &mut self.code_map,
                at,
                text,
                self.source,
                &mut self.cursor,
                self.end,
            );
        } else if let Some(html) = &mut self.html {
            html.push_str(text);
        } else {
            self.resolve_soft(text.chars().next());
            let mut style = self.style();
            style.flags |= flags;
            let inline = &mut self
                .inline
                .get_or_insert_with(|| (Leaf::Loose, Inline::default()))
                .1;
            let at = inline.text.len();
            inline.push(text, style);
            locate(
                &mut inline.map,
                at,
                text,
                self.source,
                &mut self.cursor,
                self.end,
            );
        }
    }

    /// 前面有软换行时，按下一个字 `next` 决定加不加空格（见 [`Builder::soft`]）。
    fn resolve_soft(&mut self, next: Option<char>) {
        if !std::mem::take(&mut self.soft) {
            return;
        }
        let style = self.style();
        let soft_at = self.soft_at;
        let inline = self.inline();
        let joined =
            inline.text.chars().next_back().is_some_and(is_cjk) && next.is_some_and(is_cjk);
        if !joined {
            inline.map.push(inline.text.len(), soft_at, 0);
            inline.push(" ", style);
        }
    }

    /// 结束一个容器块（引用、列表、`<details>`）。
    ///
    /// 已经嵌套了 [`MAX_NESTING`] 层时不再嵌套，其中的块直接放进外层容器；叶子块的位置在开始时
    /// 已经记录，不再重复记录。
    fn push_container(&mut self, block: Block) {
        if self.stack.len() < MAX_NESTING {
            return self.place(block);
        }
        let blocks = match block {
            Block::Quote(_, blocks) => blocks,
            Block::List(_, items) => items.into_iter().flat_map(|item| item.blocks).collect(),
            Block::Details {
                summary, blocks, ..
            } => std::iter::once(Block::Paragraph(summary))
                .chain(blocks)
                .collect(),
            block => vec![block],
        };
        for block in blocks {
            self.place(block);
        }
    }

    /// 将原文 `range` 逐字作为一个段落放入当前容器，不带样式。
    ///
    /// 用于后面没有空格的块标记（`-`、`1.`、`#`、`>`）：输入空格之前按文字显示。
    fn literal(&mut self, range: Range<usize>) {
        let mut inline = Inline::default();
        inline.push(&self.source[range.clone()], Style::default());
        inline.map.push(0, range.start, range.len());
        self.leaf = Some(range);
        self.push_block(Block::Paragraph(inline));
        self.leaf = None;
    }

    /// 列表项的内容只有 `[ ]`、`[x]` 时按任务项处理：勾选框之后尚未输入文字。
    ///
    /// 解析器要求勾选框之后有内容才识别任务项；输入 `- [ ]` 后即显示勾选框，无需先输入文字。
    fn bare_task(&mut self) {
        let Some(&mut Container::Item(item_start, ref mut task @ None, ref mut blocks)) =
            self.stack.last_mut()
        else {
            return;
        };
        let [Block::Paragraph(inline)] = blocks.as_slice() else {
            return;
        };
        let checked = match inline.text.trim() {
            "[ ]" => false,
            "[x]" | "[X]" => true,
            _ => return,
        };
        let first_line = self
            .source
            .get(item_start..)
            .and_then(|s| s.split(['\r', '\n']).next())
            .unwrap_or_default();
        let Some(at) = first_line.find('[') else {
            return;
        };
        *task = Some((checked, item_start + at));
        blocks.clear();
        if !self.in_html {
            self.leaves.pop();
        }
    }

    /// 列表项首行只有记号（`- `、`- [ ] `）且紧接着子列表、表格或引用等块时，
    /// 提前在首行末尾放入空锚点，避免实时回车后光标越界滑进后面的子块。
    fn anchor_empty_item_lead(&mut self) {
        self.bare_task();
        let Some(&Container::Item(item_start, _, ref blocks)) = self.stack.last() else {
            return;
        };
        if !blocks.is_empty() || self.in_html || self.start <= item_start {
            return;
        }
        let lead = &self.source[item_start..self.start];
        let Some(nl) = lead.find(['\r', '\n']) else {
            return;
        };
        let first = lead[..nl].trim_end_matches('\r');
        self.anchor(item_start + first.len());
    }

    /// 只有记号的列表项（`- `、`1. `、`- [ ] `）中放一个空段落，位于记号所在行的末尾；返回该项
    /// 是否为记号之后没有空格的空项（见 [`Item::bare`]）。
    ///
    /// 可编辑的预览中光标需要落在某个叶子块里：回车续出的新项在输入文字之前是空项，没有这个
    /// 空段落时光标只能归到下一项，该项改为显示原文，新项和下一项的原文混在一起。
    fn empty_item(&mut self) -> bool {
        let Some(Container::Item(_, task, blocks)) = self.stack.last() else {
            return false;
        };
        if !blocks.is_empty() || self.in_html {
            return false;
        }
        let task = task.is_some();
        let item = &self.source[self.start..self.end.max(self.start)];
        let line = item.find(['\r', '\n']).unwrap_or(item.len());
        let text = item[..line].trim_end_matches('\r');
        let at = self.start + text.len();
        let marker = text.trim_start();
        if self.mode.revealing(self.start..at)
            && !task
            && !marker.is_empty()
            && !marker.ends_with([' ', '\t'])
        {
            self.literal(at - marker.len()..at);
            return true;
        }
        self.anchor(at);
        false
    }

    /// 在当前容器中放一个空段落，原文位置为 `at`：没有内容的列表项、引用中光标据此定位。
    fn anchor(&mut self, at: usize) {
        let mut inline = Inline::default();
        inline.map.push(0, at, 0);
        self.leaf = Some(at..at);
        self.push_block(Block::Paragraph(inline));
        self.leaf = None;
    }

    /// 当前块的原文第一行是否只由标记字符 `mark` 组成（后面没有空格）；是则返回这些字符的范围。
    fn bare_marks(&self, mark: u8) -> Option<Range<usize>> {
        let block = &self.source[self.start..self.end.max(self.start)];
        let line = block.split(['\r', '\n']).next().unwrap_or_default();
        let marks = line.trim_start();
        let end = self.start + line.len();
        (self.mode.revealing(self.start..end)
            && !marks.is_empty()
            && marks.bytes().all(|b| b == mark)
            && !self.in_html)
            .then(|| end - marks.len()..end)
    }

    fn prepend_spaces(inline: &mut Inline, at: usize, text: &str) {
        Self::prepend_prefix(inline, at, text, Style::default());
    }

    fn prepend_prefix(inline: &mut Inline, at: usize, text: &str, style: Style) {
        let len = text.len();
        let mut shown = Inline::default();
        shown.push(text, style);
        shown.map.push(0, at, len);
        for (range, style) in inline.runs() {
            shown.push(&inline.text[range], style);
        }
        for (offset, source, size) in inline.map.iter_spans() {
            shown.map.push(len + offset, source, size);
        }
        inline.text = shown.text;
        inline.runs = shown.runs;
        inline.map = shown.map;
    }

    /// 仅补回首行被标记或缩进语法吃掉的空格。后续段落、独立代码块和续行
    /// 仍由原解析器决定缩进。这里的映射尚未转成相对顶层块的偏移。
    fn show_marker_spaces(&mut self, block: &mut Block, range: &mut Range<usize>) -> bool {
        if let Block::Heading(_, inline) = block {
            let raw = &self.source[range.clone()];
            if let Some(prefix) = enter::atx_heading_prefix_len(raw) {
                let tail = &raw[prefix..];
                let spaces = tail.len() - tail.trim_start_matches([' ', '\t']).len();
                if spaces > 0 {
                    Self::prepend_spaces(inline, range.start + prefix, &tail[..spaces]);
                }
            }
            return true;
        }
        // 引用只消费 > 后的一个分隔符。保留正文前 1–3 格的原文位置，
        // 使隐藏标记与显露标记两种模式下的首个可见光标一致。
        if let Block::Paragraph(inline) = block
            && self.stack.iter().all(|c| matches!(c, Container::Quote(..)))
            && range.start < range.end
        {
            let row = self.source[..range.start]
                .rfind(['\r', '\n'])
                .map_or(0, |i| i + 1);
            let raw = &self.source[row..range.end];
            let at = row + list_syntax::parse_quote_prefix(raw).0.len();
            let body = &self.source[at..range.end];
            let spaces = body.len() - body.trim_start_matches(' ').len();
            if (1..=3).contains(&spaces)
                && at <= range.start
                && range.start <= at + spaces
                && inline.map.first().is_some_and(|first| first >= at + spaces)
            {
                Self::prepend_spaces(inline, at, &body[..spaces]);
                range.start = at;
                // 显露缩进的裸井号时，解析器报告的标题起点在这些空格之后。
                // 顶层块也要覆盖补回的字节，否则转成块内坐标时会把缩进再加一次。
                if self.stack.is_empty() {
                    self.start_at = self.start_at.min(at);
                }
            }
            return true;
        }
        let Some(Container::Item(start, _, blocks)) = self.stack.last() else {
            return false;
        };
        if !blocks.is_empty() {
            return false;
        }
        let line = self.source[*start..]
            .split(['\r', '\n'])
            .next()
            .unwrap_or_default();
        let Some(list) = list_syntax::parse_list_line(line) else {
            return false;
        };
        let body = list.editing_start();
        let text = &line[body..];
        if !text.starts_with(' ') {
            return false;
        }
        let at = start + body;
        let end = start + line.len();
        match block {
            Block::Paragraph(inline) => {
                let Some(first) = inline
                    .map
                    .first()
                    .filter(|pos| (at + 1..=end).contains(pos))
                else {
                    return false;
                };
                let len = (first - at).min(text.len() - text.trim_start_matches(' ').len());
                Self::prepend_spaces(inline, at, &text[..len]);
                range.start = at;
            }
            Block::Code {
                fence: None,
                text: code,
                map,
                ..
            } if !code.contains('\n')
                && map.source(0).is_some_and(|pos| (at..end).contains(&pos)) =>
            {
                let mut inline = Inline::default();
                inline.push(text, Style::default());
                inline.map.push(0, at, text.len());
                *range = at..end;
                *block = Block::Paragraph(inline);
            }
            _ => return false,
        }
        true
    }

    fn push_block(&mut self, mut block: Block) {
        let leaf = match block {
            Block::Paragraph(_) | Block::Heading(..) => {
                self.leaf.clone().map(|r| (r, LeafKind::Prose))
            }
            Block::Code { .. } => Some((self.start..self.end, LeafKind::Code)),
            Block::Math(..) => Some((self.start..self.end, LeafKind::Math)),
            Block::Rule(_) => Some((self.start..self.end, LeafKind::Rule)),
            Block::Table(..) => Some((self.start..self.end, LeafKind::Table)),
            _ => None,
        };
        if let Some((mut range, mut kind)) = leaf.filter(|_| !self.in_html) {
            if self.options.show_marker_spaces && self.show_marker_spaces(&mut block, &mut range) {
                kind = LeafKind::Prose;
            }
            self.leaves.push(LeafRange { range, kind });
        }
        self.place(block);
    }

    /// 只有 `#`、后面没有空格时已按文字显示；在实时编辑中间态（下一行仅输入 1–2 个 `-` / `=`，
    /// 或位于列表项容器内部由 `-` / `=` 触发的 Setext 标题）时，拆回段落与普通字面行/嵌套空列表项，
    /// 避免上方文本骤变为 H1/H2 标题。顶层普通段落下方完整的 `---` / `===`（≥ 3 个）仍按 Setext 标题处理。
    fn split_transient_setext_heading(&mut self, level: u8, inline: &mut Inline) -> bool {
        let expected_ch = match level {
            1 => '=',
            2 => '-',
            _ => return false,
        };
        let Some(range) = self.leaf.clone() else {
            return false;
        };
        let raw = self.source.get(range.clone()).unwrap_or_default();
        if raw.trim_start_matches([' ', '\t']).starts_with('#') {
            return false;
        }
        // 解析器的标题范围可能包括下划线末尾的行尾符。取末行正文，
        // 既要允许光标在最后一个标记之后，也不能把下一行首算进来。
        let raw = raw.trim_end_matches(['\r', '\n']);
        let Some(last_nl) = raw.rfind(['\r', '\n']) else {
            return false;
        };
        let split = range.start + last_nl;
        if !self.mode.editing(split + 1..range.start + raw.len()) {
            return false;
        }
        let tail_clean = &raw[last_nl + 1..];
        let trimmed = tail_clean.trim_start_matches([' ', '\t', '>']);
        let underline = trimmed.trim_end_matches([' ', '\t']);
        if underline.is_empty() || !underline.chars().all(|c| c == expected_ch) {
            return false;
        }
        let in_list = self.stack.iter().any(|c| matches!(c, Container::Item(..)));
        if underline.len() >= 3 && !in_list {
            return false;
        }
        self.has_transient_blocks = true;
        let para_end = if raw[..last_nl].ends_with('\r') {
            split - 1
        } else {
            split
        };
        let saved_start_at = self.start_at;
        let saved_end = self.end;
        if self.stack.is_empty() {
            self.end = para_end;
        }
        self.leaf = Some(range.start..para_end);
        self.push_block(Block::Paragraph(std::mem::take(inline)));
        if self.stack.is_empty() {
            self.start_at = split + 1;
            self.end = saved_end;
        }
        if expected_ch == '-'
            && underline.len() == 1
            && (trimmed.starts_with("- ") || trimmed.starts_with("-\t"))
        {
            let at = split + 1 + tail_clean.len();
            let mut empty_inline = Inline::default();
            empty_inline.map.push(0, at, 0);
            if !self.in_html {
                self.leaves.push(LeafRange {
                    range: at..at,
                    kind: LeafKind::Prose,
                });
            }
            self.leaf = None;
            let item = Item {
                meta: ListItemMeta::from_source(self.source, at - trimmed.len()..at),
                task: None,
                task_source: 0,
                blocks: vec![Block::Paragraph(empty_inline)],
                blank_lines_before: 0,
                bare: false,
            };
            self.place(Block::List(None, vec![item]));
        } else {
            let lead_off = tail_clean.len() - trimmed.len();
            let mark_start = split + 1 + lead_off;
            let mark_end = mark_start + underline.len();
            self.literal(mark_start..mark_end);
        }
        self.start_at = saved_start_at;
        self.end = saved_end;
        self.leaf = None;
        true
    }

    fn pop_container(&mut self) -> Option<Container> {
        if self.html_top().is_some() {
            self.html_containers.pop();
        }
        self.stack.pop()
    }

    /// 未写完的 HTML 列表或表格可能直接含有文字。把它交给最近
    /// 能容纳段落的父级，避免越过外层 Markdown 项或引用跑到文首。
    fn place(&mut self, block: Block) {
        for parent in self.stack.iter_mut().rev() {
            match parent {
                Container::Quote(_, blocks)
                | Container::Item(_, _, blocks)
                | Container::Footnote(_, blocks)
                | Container::Details(_, _, _, blocks) => {
                    blocks.push(block);
                    return;
                }
                Container::List(..) | Container::Table(..) => {}
            }
        }
        self.root.push(block);
        self.ranges.push(self.start_at..self.end.max(self.start_at));
    }

    fn finish_inline(&mut self) {
        self.soft = false;
        let Some((leaf, mut inline)) = self.inline.take() else {
            return;
        };
        if self.options.emoji {
            emoji::shortcodes(&mut inline);
        }
        if self.options.autolink {
            autolink::autolink(&mut inline, self.source);
        }
        if self.options.highlight {
            mark::apply(&mut inline, self.source);
        }
        if self.options.comments {
            comment::apply(&mut inline, self.source);
        }
        emphasis::apply(&mut inline, self.source);
        if leaf != Leaf::Cell && inline.align == Align::None {
            inline.align = self.aligns.last().copied().unwrap_or_default();
        }
        // 段落、标题和 `<summary>` 收下之前没有落下的锚点；其余位置的锚点留给下一个段落或标题。
        if matches!(
            leaf,
            Leaf::Paragraph | Leaf::Loose | Leaf::Heading(_) | Leaf::Summary
        ) {
            let waiting = std::mem::take(&mut self.ids);
            inline.ids.splice(0..0, waiting);
        } else {
            self.ids.append(&mut inline.ids);
        }
        match leaf {
            Leaf::Paragraph | Leaf::Loose => {
                // 紧凑列表项没有 `Tag::Paragraph` 包裹，其 `leaf.end` 不含行尾空格；
                // 延伸覆盖同行的水平空白，避免在列表项末尾输入空格时越界落入下一项。
                if let Some(range) = &mut self.leaf
                    && let Some(rest) = self.source.get(range.end..)
                {
                    let spaces = rest
                        .bytes()
                        .take_while(|&b| matches!(b, b' ' | b'\t'))
                        .count();
                    range.end += spaces;
                    // 松散列表的段落范围可能包含任务记号，复选框由列表项单独绘制。
                    if let Some(Container::Item(_, Some((_, marker)), _)) = self.stack.last()
                        && range.contains(marker)
                        && let Some(body) = self.source.get(marker + "[ ]".len()..range.end)
                    {
                        range.start = range.end - body.trim_start_matches([' ', '\t']).len();
                    }
                }
                if !inline.is_blank() || !inline.images.is_empty() {
                    self.push_block(Block::Paragraph(inline));
                } else {
                    self.ids.append(&mut inline.ids);
                }
            }
            // 只有 `#`、后面没有空格：按文字显示，输入空格后才成为标题。
            Leaf::Heading(level) => match self.bare_marks(b'#') {
                Some(range) if inline.is_blank() && inline.images.is_empty() => {
                    self.literal(range);
                }
                _ if matches!(level, 1 | 2)
                    && self.split_transient_setext_heading(level, &mut inline) => {}
                _ => {
                    if inline.map.is_empty()
                        && let Some(range) = &self.leaf
                    {
                        // 没有字形时，点击使用这个锚点。空标题的可写起点在
                        // 井号与必需分隔符之后，不能让首个按键插在井号之前。
                        let skip =
                            enter::atx_heading_prefix_len(&self.source[range.clone()]).unwrap_or(0);
                        inline.source = range.start + skip;
                    }
                    self.push_block(Block::Heading(level, inline));
                }
            },
            Leaf::Summary => match self.stack.last_mut() {
                Some(Container::Details(_, _, summary, _)) => *summary = Some(inline),
                _ => self.push_block(Block::Paragraph(inline)),
            },
            Leaf::Cell => {
                if let Some(Container::Table(_, _, row, _)) = self.stack.last_mut() {
                    row.push(inline);
                }
            }
        }
        self.leaf = None;
    }

    /// 正在填表格的一个单元格。
    fn in_cell(&self) -> bool {
        matches!(self.inline, Some((Leaf::Cell, _)))
    }

    fn start_leaf(&mut self, leaf: Leaf) {
        self.finish_inline();
        self.inline = Some((leaf, Inline::default()));
    }

    fn event(&mut self, event: Event<'_>) {
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => {
                if matches!(
                    tag,
                    TagEnd::BlockQuote(_)
                        | TagEnd::List(_)
                        | TagEnd::Item
                        | TagEnd::FootnoteDefinition
                        | TagEnd::Table
                ) {
                    self.finish_nested_html();
                }
                self.end(tag);
            }
            Event::Text(text) => self.text(&text, 0),
            Event::Code(text) => self.text(&text, Style::CODE),
            Event::InlineMath(text) => self.text(&text, Style::MATH),
            // `$$…$$` 单独成一块居中显示；写在表格里的只能留在格子里。
            Event::DisplayMath(text) if self.in_cell() => self.text(&text, Style::MATH),
            Event::DisplayMath(text) => {
                self.finish_inline();
                self.anchor_empty_item_lead();
                self.push_block(Block::Math(text.trim().to_owned(), self.start));
            }
            Event::Html(html) | Event::InlineHtml(html) => match &mut self.html {
                Some(block) => block.push_str(&html),
                None => self.html(&html, false),
            },
            Event::FootnoteReference(label) => {
                let n = match self.notes.iter().position(|l| *l == *label) {
                    Some(i) => i + 1,
                    None => {
                        self.notes.push(label.to_string());
                        self.notes.len()
                    }
                };
                // 编号是跳到脚注的链接；脚注末尾的 ↩ 跳回来（见 [`Builder::finish`]）。
                self.resolve_soft(Some('['));
                self.start_link(format!("#fn-{n}"));
                self.text(&format!("[{n}]"), Style::NOTE);
                self.styles.pop();
            }
            Event::SoftBreak
                if self.options.preserve_line_breaks
                    && self.inline.is_some()
                    && self.image.is_none() =>
            {
                self.text("\n", 0);
            }
            Event::SoftBreak if self.inline.is_some() && self.image.is_none() => {
                self.soft = true;
                self.soft_at = self.start;
            }
            Event::SoftBreak if self.image.is_some() => self.text(" ", 0),
            // 段落被单独成行的公式分开后，后半段不以空格开头。
            Event::SoftBreak => {}
            Event::HardBreak => self.text("\n", 0),
            Event::Rule => {
                self.finish_inline();
                self.anchor_empty_item_lead();
                self.push_block(Block::Rule(Some(self.start)));
            }
            Event::TaskListMarker(checked) => {
                if let Some(Container::Item(_, task, _)) = self.stack.last_mut() {
                    *task = Some((checked, self.start));
                }
            }
        }
    }

    fn start(&mut self, tag: Tag<'_>) {
        match tag {
            // HTML 的 `<td>` 里空一行写的 Markdown：接在单元格里，另起一行。
            Tag::Paragraph if self.in_cell() => {
                if self.inline().text.trim().is_empty() {
                    self.inline = Some((Leaf::Cell, Inline::default()));
                } else {
                    self.text("\n", 0);
                }
            }
            Tag::Paragraph => self.start_leaf(Leaf::Paragraph),
            Tag::Heading { level, .. } => {
                self.finish_inline();
                self.anchor_empty_item_lead();
                self.start_leaf(Leaf::Heading(heading_level(level)));
            }
            // 空单元格没有可对照的文字，因此记录内容应在的位置（左侧 `|` 之后一个空格处，
            // 规则同 `cells::cells`），使可编辑的预览中可以点击进入。
            Tag::TableCell => {
                self.start_leaf(Leaf::Cell);
                self.inline().source = (self.start + 1).min(self.end);
            }
            Tag::BlockQuote(kind) => {
                self.finish_inline();
                self.anchor_empty_item_lead();
                let alert = self.options.callouts.then_some(kind).flatten().map(alert);
                self.stack.push(Container::Quote(alert, Vec::new()));
            }
            Tag::CodeBlock(kind) => {
                self.finish_inline();
                self.anchor_empty_item_lead();
                let (lang, fence) = match kind {
                    CodeBlockKind::Fenced(info) => (
                        info.split(|c: char| c.is_whitespace() || c == ',' || c == '{')
                            .next()
                            .unwrap_or_default()
                            .to_owned(),
                        Some(self.start),
                    ),
                    CodeBlockKind::Indented => (String::new(), None),
                };
                self.code = Some((lang, String::new(), fence));
                self.code_map = SourceMap::default();
            }
            Tag::MetadataBlock(_) => {
                self.finish_inline();
                self.code = Some(("yaml".to_owned(), String::new(), None));
                self.code_map = SourceMap::default();
                self.front = true;
                if self.root.is_empty() && self.stack.is_empty() {
                    self.has_metadata_block = true;
                }
            }
            Tag::HtmlBlock => {
                // HTML 表格的单元格可以跨几个 HTML 块（中间空一行写 Markdown），不在这里结束。
                if !self.in_cell() {
                    self.finish_inline();
                    self.anchor_empty_item_lead();
                }
                self.html = Some(String::new());
                self.html_images = 0;
                self.in_html = true;
            }
            Tag::List(start) => {
                self.finish_inline();
                self.anchor_empty_item_lead();
                self.stack.push(Container::List(start, Vec::new()));
            }
            Tag::Item => {
                self.finish_inline();
                self.stack
                    .push(Container::Item(self.start, None, Vec::new()));
            }
            Tag::FootnoteDefinition(label) => {
                self.finish_inline();
                self.stack
                    .push(Container::Footnote(label.to_string(), Vec::new()));
            }
            Tag::Table(aligns) => {
                self.finish_inline();
                self.anchor_empty_item_lead();
                let aligns = aligns.into_iter().map(align).collect();
                self.stack
                    .push(Container::Table(aligns, Vec::new(), Vec::new(), true));
            }
            Tag::TableHead | Tag::TableRow => {}
            Tag::Emphasis => self.push_style(Style::EMPHASIS, None),
            Tag::Strong => self.push_style(Style::STRONG, None),
            Tag::Strikethrough => self.push_style(Style::STRIKE, None),
            Tag::Link {
                link_type,
                dest_url,
                ..
            } => self.start_link(match link_type {
                pulldown_cmark::LinkType::WikiLink { .. } => {
                    format!("{}{dest_url}", crate::note_links::WIKI_TARGET)
                }
                pulldown_cmark::LinkType::Email => format!("mailto:{dest_url}"),
                _ => dest_url.into_string(),
            }),
            Tag::Image {
                dest_url,
                link_type,
                ..
            } => {
                self.image = Some(Image {
                    source_len: u32::try_from(self.end - self.start).unwrap_or_default(),
                    wiki: matches!(link_type, pulldown_cmark::LinkType::WikiLink { .. }),
                    url: dest_url.to_string(),
                    ..Image::default()
                });
            }
            Tag::Superscript => self.push_style(Style::SUP, None),
            Tag::Subscript => self.push_style(Style::SUB, None),
            Tag::DefinitionList | Tag::DefinitionListTitle | Tag::DefinitionListDefinition => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph if self.in_cell() => {}
            TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::TableCell => self.finish_inline(),
            TagEnd::BlockQuote(_) => {
                self.finish_inline();
                let bare = self.bare_marks(b'>');
                let rel = self.stack.last_mut().and_then(|top| match top {
                    Container::Quote(kind, blocks) if !self.in_html => {
                        if kind.is_none() && blocks.is_empty() && bare.is_some() {
                            return None;
                        }
                        if kind.is_none() && self.options.callouts {
                            *kind = extract_callout(blocks);
                        }
                        let block = &self.source[self.start..self.end.max(self.start)];
                        blocks
                            .is_empty()
                            .then(|| enter::empty_quote_anchor(block, kind.is_some()))
                            .flatten()
                    }
                    _ => None,
                });
                if let Some(rel) = rel {
                    self.anchor(self.start + rel);
                }
                if let Some(Container::Quote(kind, blocks)) = self.pop_container() {
                    match bare {
                        Some(range) if kind.is_none() && blocks.is_empty() => self.literal(range),
                        _ => self.push_container(Block::Quote(kind, blocks)),
                    }
                }
            }
            TagEnd::CodeBlock | TagEnd::MetadataBlock(_) => {
                if let Some((lang, mut text, fence)) = self.code.take() {
                    if text.ends_with('\n') {
                        text.pop();
                    }
                    // front matter 是简单的「键: 值」时显示成一张表。
                    let table = std::mem::take(&mut self.front)
                        .then(|| front::table(&text))
                        .flatten();
                    let block = match table {
                        Some(table) => table,
                        // 语言为 math / latex 的围栏代码块在开启数学公式时按独立公式块排版。
                        None if self.options.math_enabled
                            && (lang.eq_ignore_ascii_case("math")
                                || lang.eq_ignore_ascii_case("latex")) =>
                        {
                            Block::Math(text, self.start)
                        }
                        None => Block::Code {
                            lang,
                            text,
                            map: std::mem::take(&mut self.code_map),
                            fence,
                        },
                    };
                    self.push_block(block);
                }
            }
            TagEnd::HtmlBlock => {
                if let Some(html) = self.html.take() {
                    self.html(&html, true);
                    if !self.in_cell() {
                        self.finish_inline();
                    }
                }
                self.in_html = false;
                self.leaves.push(LeafRange {
                    range: self.start..self.end,
                    kind: LeafKind::Html,
                });
            }
            TagEnd::List(_) => {
                self.finish_inline();
                if let Some(Container::List(start, items)) = self.pop_container() {
                    self.push_container(Block::List(start, items));
                }
            }
            TagEnd::Item => {
                self.finish_inline();
                self.bare_task();
                let bare = self.empty_item();
                if let Some(Container::Item(item_start, task, blocks)) = self.pop_container()
                    && let Some(Container::List(_, items)) = self.stack.last_mut()
                {
                    let range = item_start..self.end;
                    let meta = ListItemMeta::from_source(self.source, range);
                    let blank_lines_before = match (
                        items.last().and_then(|prev| prev.meta.as_ref()),
                        meta.as_ref(),
                    ) {
                        (Some(prev_meta), Some(cur_meta)) => source_map::count_blank_lines_between(
                            self.source,
                            prev_meta.range.start,
                            cur_meta.range.start,
                        )
                        .min(u16::MAX as usize)
                            as u16,
                        _ => 0,
                    };
                    items.push(Item {
                        meta,
                        task: task.map(|(checked, _)| checked),
                        task_source: task.map_or(0, |(_, at)| at),
                        blocks,
                        blank_lines_before,
                        bare,
                    });
                }
            }
            TagEnd::FootnoteDefinition => {
                self.finish_inline();
                // 和空列表项一样，空脚注也有可写的起点。返回正文的箭头只有
                // 显示文字，没有对应的原文。让空段先占住定义行末尾的位置。
                if !self.in_html
                    && matches!(self.stack.last(), Some(Container::Footnote(_, blocks)) if blocks.is_empty())
                    && let Some(raw) = self.source.get(self.start..self.end)
                    && let Some(line) = raw.split(['\n', '\r']).next()
                    && line.trim_end_matches([' ', '\t']).ends_with("]:")
                {
                    self.anchor(self.start + line.len());
                }
                if let Some(Container::Footnote(label, blocks)) = self.pop_container() {
                    self.footnotes.push((label, blocks, self.start..self.end));
                }
            }
            TagEnd::Table => {
                self.finish_inline();
                if let Some(Container::Table(aligns, rows, _, head)) = self.pop_container() {
                    self.push_block(Block::Table(aligns, rows, head));
                }
            }
            TagEnd::TableHead | TagEnd::TableRow => {
                self.finish_inline();
                if let Some(Container::Table(_, rows, row, _)) = self.stack.last_mut() {
                    rows.push(std::mem::take(row));
                }
            }
            TagEnd::Emphasis
            | TagEnd::Strong
            | TagEnd::Strikethrough
            | TagEnd::Superscript
            | TagEnd::Subscript
            | TagEnd::Link => {
                self.styles.pop();
            }
            TagEnd::Image => {
                if let Some(mut image) = self.image.take() {
                    resize::alt_size(&mut image);
                    self.push_image(image);
                }
            }
            TagEnd::DefinitionList
            | TagEnd::DefinitionListTitle
            | TagEnd::DefinitionListDefinition => {}
        }
    }

    fn start_link(&mut self, url: String) {
        let inline = self.inline();
        inline.links.push(url);
        let link = u16::try_from(inline.links.len()).unwrap_or(u16::MAX);
        self.push_style(0, Some(link));
    }

    fn push_image(&mut self, image: Image) {
        let at = self.start;
        self.push_image_at(image, at);
    }

    /// 加入一张图片，`at` 是其原文的开头（`![` 或 `<img` 处）。
    pub(crate) fn push_image_at(&mut self, image: Image, at: usize) {
        self.resolve_soft(Some(IMAGE_MARK));
        let style = self.style();
        let inline = self.inline();
        inline.images.push(image);
        inline.map.push(inline.text.len(), at, 0);
        inline.push(IMAGE_MARK.encode_utf8(&mut [0; 4]), style);
    }

    fn finish(mut self, source: &str, mut capture: references::Capture) -> Markdown {
        self.finish_inline();
        // 文末可能还有未结束的 HTML 标签。
        self.finish_nested_html();
        while !self.stack.is_empty() {
            self.end_any();
        }
        self.has_cross_block_html |= self.carries_html();
        let main = self.root.len();
        if !self.footnotes.is_empty() {
            self.root.push(Block::Rule(None));
            self.ranges.push(source.len()..source.len());
            let mut footnotes = std::mem::take(&mut self.footnotes);
            // 按正文里第一次引用的先后排；没有被引用的放在最后。
            footnotes.sort_by_key(|(label, _, _)| {
                self.notes
                    .iter()
                    .position(|l| l == label)
                    .unwrap_or(usize::MAX)
            });
            for (label, mut blocks, range) in footnotes {
                let number = match self.notes.iter().position(|l| *l == label) {
                    Some(i) => {
                        let number = (i + 1).to_string();
                        backlink(&mut blocks, &number);
                        number
                    }
                    None => label,
                };
                self.root.push(Block::Footnote(number, blocks));
                self.ranges.push(range);
            }
        }
        let has_metadata_block = self.has_metadata_block;
        let has_toc = self.options.toc && contents(&mut self.root[..main]);
        for (block, range) in self.root.iter_mut().zip(&self.ranges) {
            rebase(block, range.start);
        }
        shrink::shrink(&mut self.root);
        self.ranges.shrink_to_fit();
        let mut lines = Vec::with_capacity(self.root.len());
        let (mut line, mut counted) = (0, 0);
        for i in 0..self.root.len() {
            // 脚注没有记起点：算在末尾。起点不会往回走，取不小于上一个的值。
            let at = if i < main {
                self.ranges[i].start
            } else {
                source.len()
            };
            let at = at.max(counted);
            line += source_map::line_breaks(&source.as_bytes()[counted..at]);
            counted = at;
            lines.push(line);
        }
        // 原文也计入哈希：只改了标记（列表记号、缩进）时内容不变，块里记下的原文位置却变了。
        let hashes = self
            .root
            .iter()
            .zip(&self.ranges)
            .map(|(block, range)| block_hash(block, source.get(range.clone())))
            .collect();
        // 按起点排好，去掉落在前一个里面的（HTML 块里写的 Markdown 段落）。
        self.leaves
            .sort_by_key(|l| (l.range.start, std::cmp::Reverse(l.range.end)));
        let mut leaves: Vec<LeafRange> = Vec::with_capacity(self.leaves.len());
        for leaf in self.leaves {
            if leaves
                .last()
                .is_none_or(|last| leaf.range.start >= last.range.end)
            {
                leaves.push(leaf);
            }
        }
        let mut intra_gaps = Vec::new();
        for (block_idx, (block, range)) in self.root[..main].iter().zip(&self.ranges).enumerate() {
            collect_list_blank_gaps(block, range.start, block_idx, &mut intra_gaps);
        }
        let blank_rows = blank_rows(source, &self.ranges, main, &intra_gaps);
        let properties = match properties::document_header(source) {
            Some((end, fields))
                if has_metadata_block
                    && self
                        .ranges
                        .first()
                        .is_some_and(|r| r.start <= 3 && r.end <= end) =>
            {
                Some((end, fields))
            }
            _ => None,
        };
        Markdown {
            render_index: RenderIndex::build(&self.root),
            blocks: self.root,
            hashes,
            lines,
            blank_rows,
            properties,
            ranges: self.ranges,
            leaves,
            len: source.len(),
            parse_options: self.options,
            has_transient_blocks: self.has_transient_blocks,
            has_cross_block_html: self.has_cross_block_html,
            has_link_defs: !capture.ranges.is_empty(),
            reference_index: capture.finish(source),
            link_def_ranges: capture.ranges,
            has_toc,
            double_dollars: types::double_dollars(source),
        }
    }

    fn end_any(&mut self) {
        let tag = match self.stack.last() {
            Some(Container::Quote(..)) => TagEnd::BlockQuote(None),
            Some(Container::List(..)) => TagEnd::List(false),
            Some(Container::Item(..)) => TagEnd::Item,
            Some(Container::Footnote(..)) => TagEnd::FootnoteDefinition,
            Some(Container::Table(..)) => TagEnd::Table,
            Some(Container::Details(..)) => return self.end_details(),
            None => return,
        };
        self.end(tag);
    }
}

/// 把只有 `[TOC]`（或 `[[TOC]]`，不分大小写）的段落换成目录：按文中标题的层级嵌套的列表，每一项
/// 链接到对应的标题（锚点见 [`slug`]）。`blocks` 是正文的顶层块，不含脚注。
///
/// 目录随标题生成，标题改变时所在块的内容随之改变；没有标题时保留原段落。
fn contents(blocks: &mut [Block]) -> bool {
    let is_marker = |block: &Block| {
        matches!(block, Block::Paragraph(inline)
            if matches!(inline.text.trim().to_ascii_lowercase().as_str(), "[toc]" | "[[toc]]"))
    };
    if !blocks.iter().any(is_marker) {
        return false;
    }
    let headings: Vec<(u8, String)> = blocks
        .iter()
        .filter_map(|block| match block {
            Block::Heading(level, inline) if !inline.text.trim().is_empty() => {
                Some((*level, inline.text.clone()))
            }
            _ => None,
        })
        .collect();
    if headings.is_empty() {
        return true;
    }
    let list = Block::List(None, contents_items(&headings));
    for block in blocks.iter_mut().filter(|block| is_marker(block)) {
        *block = list.clone();
    }
    true
}

/// 把按先后排列的（级别，标题）排成嵌套的列表项：级别比前一项高的标题排在前一项下面。
pub fn contents_items(headings: &[(u8, String)]) -> Vec<Item> {
    let mut items = Vec::new();
    let mut i = 0;
    while i < headings.len() {
        let (level, text) = &headings[i];
        // 级别更深的后续标题都是这一项的子项。
        let end = headings[i + 1..]
            .iter()
            .position(|(l, _)| l <= level)
            .map_or(headings.len(), |k| i + 1 + k);
        let mut inline = Inline::default();
        inline.links.push(format!("#{}", slug(text)));
        let link = u16::try_from(inline.links.len()).unwrap_or(u16::MAX);
        inline.push(
            text,
            Style {
                link,
                flags: if *level == 1 { Style::STRONG } else { 0 },
            },
        );
        let mut blocks = vec![Block::Paragraph(inline)];
        if end > i + 1 {
            blocks.push(Block::List(None, contents_items(&headings[i + 1..end])));
        }
        items.push(Item {
            meta: None,
            task: None,
            task_source: 0,
            blocks,
            blank_lines_before: 0,
            bare: false,
        });
        i = end;
    }
    items
}

/// 依次记录列表项之间、同一项内正文或标题之后的空白。只有编辑会话决定哪些行可写。
fn collect_list_blank_gaps(
    block: &Block,
    block_start: usize,
    block_idx: usize,
    out: &mut Vec<(usize, usize, source_map::ListGap)>,
) {
    match block {
        Block::List(_, items) => {
            for item in items {
                if item.blank_lines_before > 0
                    && let Some(meta) = &item.meta
                {
                    out.push((
                        block_idx,
                        block_start + meta.range.start,
                        source_map::ListGap::BeforeItem(usize::from(item.blank_lines_before)),
                    ));
                }
                let mut previous = None;
                for child in &item.blocks {
                    if let (Some(start), Some(at)) = (previous, child.list_gap_anchor()) {
                        out.push((
                            block_idx,
                            block_start + at,
                            source_map::ListGap::AfterProse(start),
                        ));
                    }
                    previous = match child {
                        Block::Heading(_, text) | Block::Paragraph(text) => {
                            Some(block_start + text.source)
                        }
                        _ => None,
                    };
                    collect_list_blank_gaps(child, block_start, block_idx, out);
                }
            }
        }
        Block::Quote(_, blocks) | Block::Footnote(_, blocks) | Block::Details { blocks, .. } => {
            for child in blocks {
                collect_list_blank_gaps(child, block_start, block_idx, out);
            }
        }
        _ => {}
    }
}

fn block_hash(block: &Block, source: Option<&str>) -> u64 {
    let mut hasher = DefaultHasher::new();
    block.hash(&mut hasher);
    // A sourced list already hashes each item's raw source through metadata.
    if !matches!(block, Block::List(_, items) if !items.is_empty() && items.iter().all(|item| item.meta.is_some()))
    {
        source.hash(&mut hasher);
    }
    hasher.finish()
}

/// 把 `block` 里记下的原文位置改为相对于原文第 `start` 个字节（所在顶层块的起点）；
/// 行内文字的对照再改为相对于该段文字最靠前的位置（见 [`Inline::source`]）。
fn rebase(block: &mut Block, start: usize) {
    let inline = |inline: &mut Inline| {
        if let Some(first) = inline.map.first() {
            inline.source = first.saturating_sub(start);
            inline.map.rebase(first);
        } else {
            inline.source = inline.source.saturating_sub(start);
        }
    };
    let blocks = |blocks: &mut Vec<Block>| blocks.iter_mut().for_each(|b| rebase(b, start));
    match block {
        Block::Paragraph(i) | Block::Heading(_, i) => inline(i),
        Block::Code { map, fence, .. } => {
            map.rebase(start);
            if let Some(f) = fence {
                *f = f.saturating_sub(start);
            }
        }
        Block::Quote(_, b) | Block::Footnote(_, b) => blocks(b),
        Block::List(_, items) => items.iter_mut().for_each(|item| {
            item.task_source = item.task_source.saturating_sub(start);
            if let Some(meta) = &mut item.meta {
                meta.range.start = meta.range.start.saturating_sub(start);
                meta.range.end = meta.range.end.saturating_sub(start);
            }
            blocks(&mut item.blocks);
        }),
        Block::Table(_, rows, _) => rows.iter_mut().flatten().for_each(inline),
        Block::Details {
            summary, blocks: b, ..
        } => {
            inline(summary);
            blocks(b);
        }
        Block::Math(_, source) | Block::Rule(Some(source)) => {
            *source = source.saturating_sub(start);
        }
        Block::Rule(None) => {}
    }
}

fn heading_level(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

/// 中日韩文字和全角标点。
pub fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFFEF
        | 0x20000..=0x2FA1F)
}

/// 中日韩表意文字、假名、注音与谚文音节（不含全角标点）。
pub fn is_cjk_letter(c: char) -> bool {
    matches!(
        c as u32,
        0x3040..=0x309F
            | 0x30A0..=0x30FF
            | 0x3100..=0x312F
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xAC00..=0xD7AF
            | 0xF900..=0xFAFF
            | 0x20000..=0x2FA1F
    )
}

fn alert(kind: BlockQuoteKind) -> Alert {
    match kind {
        BlockQuoteKind::Note => Alert::Note,
        BlockQuoteKind::Tip => Alert::Tip,
        BlockQuoteKind::Important => Alert::Important,
        BlockQuoteKind::Warning => Alert::Warning,
        BlockQuoteKind::Caution => Alert::Caution,
    }
}

/// 识别 Obsidian 风格的提示块（如 `> [!NOTE] 自定义标题`、`> [!NOTE]- 标题`、`> [!TIP]+ 标题`），
/// 剥离 `[!TYPE]` 前缀并保留标题与正文。
fn extract_callout(blocks: &mut Vec<Block>) -> Option<Alert> {
    let Block::Paragraph(inline) = blocks.first_mut()? else {
        return None;
    };
    const KINDS: [(&str, Alert); 5] = [
        ("[!note]", Alert::Note),
        ("[!tip]", Alert::Tip),
        ("[!important]", Alert::Important),
        ("[!warning]", Alert::Warning),
        ("[!caution]", Alert::Caution),
    ];
    let (tag, kind) = KINDS.iter().find(|(tag, _)| {
        inline
            .text
            .get(..tag.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(tag))
    })?;
    let after_tag = &inline.text[tag.len()..];
    let fold_len = usize::from(after_tag.starts_with(['-', '+']));
    let after_marker = &after_tag[fold_len..];
    if !after_marker.is_empty() && !after_marker.starts_with([' ', '\t', '\n']) {
        return None;
    }
    let sep_len = if after_marker.starts_with('\n') {
        1
    } else {
        after_marker
            .bytes()
            .take_while(|&b| matches!(b, b' ' | b'\t'))
            .count()
    };
    let prefix_len = tag.len() + fold_len + sep_len;
    inline.text.drain(..prefix_len);
    let mut runs = Vec::with_capacity(inline.runs.len());
    for run in inline.runs.drain(..) {
        if run.end > prefix_len {
            runs.push(Run {
                end: run.end - prefix_len,
                ..run
            });
        }
    }
    inline.runs = runs;
    inline.map.replace(0..prefix_len, 0);
    if inline.is_blank() && inline.images.is_empty() {
        blocks.remove(0);
    }
    Some(*kind)
}

fn align(align: Alignment) -> Align {
    match align {
        Alignment::None => Align::None,
        Alignment::Left => Align::Left,
        Alignment::Center => Align::Center,
        Alignment::Right => Align::Right,
    }
}

mod autolink;
pub use autolink::linked_body_events;
mod source_map;
pub use source_map::{BlankRows, SourceMap, slug};
use source_map::{blank_rows, locate};
pub mod base;
pub mod blocks;
pub mod cells;
pub mod clipboard;
mod emoji;
mod emphasis;
pub mod enter;
pub mod format;
pub mod from_html;
/// 行首语法前缀（引用、缩进、硬换行、ATX 标题、列表记号）的只读词法查询。
pub mod line_prefix {
    pub use crate::blocks::parse_list_marker_line;
    pub use crate::enter::{
        Marker, Prefix, advance_column, atx_heading_prefix_len, follows_hard_break, indent,
        indent_columns, list_continuation, list_prefix, margins, parse, quote_prefix_bytes,
        task_body_start,
    };
}
mod front;
mod html;
mod incremental;
pub use incremental::{
    reparse_for_editing, reparse_local, reparse_local_bounded, reparse_local_in_place,
};
mod mark;
pub mod properties;
mod scripts;
mod shrink;
mod transient;
pub use html::{named_entity, single_html_image};
#[cfg(test)]
mod corpus;
pub mod math;
pub mod mermaid;
#[cfg(test)]
mod reference_tests;
pub mod resize;
pub mod reveal;
mod sections;
pub mod syntax;
#[cfg(test)]
mod tests;
pub mod words;
