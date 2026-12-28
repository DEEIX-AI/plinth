//! 文本与坐标层：位置映射、坐标桥、块结构与围栏边界查询。
//!
//! 职责：
//! - 通过 [`ChangeMap`] 在文本变更后精确映射派生位置（异步解析范围、光标锚点、装饰层区间等）；
//! - 通过 [`SourceBridge`] 统一字符偏移、UTF-8 字节偏移与解析块范围的换算；
//! - 提供叶子块、围栏块、行边界与段落边界的无状态查询。

use std::borrow::Cow;
use std::ops::Range;

use plinth_core::Selection;
use plinth_markdown::{self as markdown, LeafKind, LeafRange, Markdown};
use ropey::{Rope, RopeSlice};

/// 正文区间的起点和终点均递增。保留边界上相邻的候选块，调用方分别处理
/// 半开区间、行末与空块。重排到文末的脚注仍按显示顺序参与查找。
pub(crate) fn source_candidates(
    ranges: &[Range<usize>],
    ordered: usize,
    query: std::ops::RangeInclusive<usize>,
) -> impl DoubleEndedIterator<Item = usize> {
    let body = &ranges[..ordered];
    let start = body.partition_point(|r| r.end < *query.start());
    let end = body.partition_point(|r| r.start <= *query.end());
    (start..end).chain(ordered..ranges.len())
}

/// 选中一个原文字节时不借用前一个块的末尾。插入点可以落在块的右端。
#[derive(Clone, Copy)]
pub(crate) enum SourcePosition {
    Byte,
    Caret,
}

/// 排版和编辑按同一顺序找块。正文优先于空范围。例如文末的空脚注、
/// 列表项和引用可以与脚注区的装饰横线共用一个位置。
pub(crate) fn source_block_at(
    ranges: &[Range<usize>],
    ordered: usize,
    source: usize,
    position: SourcePosition,
) -> Option<usize> {
    let mut end = None;
    let mut empty = None;
    for i in source_candidates(ranges, ordered, source..=source).rev() {
        let r = &ranges[i];
        if r.contains(&source) {
            return Some(i);
        }
        if r.end == source {
            if r.is_empty() {
                empty.get_or_insert(i);
            } else if matches!(position, SourcePosition::Caret) {
                end.get_or_insert(i);
            }
        }
    }
    end.or(empty)
}

/// 找到本行能延续的最深列表。源文件缩进由标记决定，屏幕上每级宽度交给当前主题测量。
pub(crate) fn list_continuation_at(
    md: &Markdown,
    rope: &Rope,
    start: usize,
    line: &str,
    mut measure: impl FnMut(Option<u64>, usize) -> f32,
) -> Option<(usize, f32)> {
    use markdown::{Block, list_syntax};
    let ranges = md.ranges.get(..md.blank_rows.before_len())?;
    let index = ranges.partition_point(|r| r.start < start).checked_sub(1)?;
    let base = ranges[index].start;
    let relative = start - base;
    let precedes = |block: &&Block| match block {
        Block::List(_, items) => items
            .first()
            .and_then(|item| item.meta.as_ref())
            .is_some_and(|meta| meta.range.start < relative),
        _ => false,
    };
    let mut list = md.blocks.get(index)?;
    while let Block::Quote(_, blocks) = list {
        list = blocks
            .iter()
            .rev()
            .find(|block| matches!(block, Block::Quote(..)) || precedes(block))?;
    }
    let mut indent = 0.;
    let mut result = None;
    while let Block::List(first, items) = list {
        let n = items
            .partition_point(|item| item.meta.as_ref().is_some_and(|m| m.range.start < relative));
        let Some(item) = n.checked_sub(1).and_then(|i| items.get(i)) else {
            break;
        };
        let Some(meta) = &item.meta else { break };
        let at = base + meta.range.start;
        let marker_line = rope.byte_to_line(at);
        let marker = Cow::<str>::from(rope.line(marker_line));
        let Some(parsed) = list_syntax::parse_list_line(&marker) else {
            break;
        };
        if rope.line_to_byte(marker_line) + parsed.marker_start != at {
            break;
        };
        let Some(prefix) = parsed.continuation_bytes(line) else {
            break;
        };
        indent += measure(*first, items.len());
        result = Some((prefix, indent));
        let Some(child) = item.blocks.iter().rev().find(precedes) else {
            break;
        };
        list = child;
    }
    result
}

/// 将字节区间夹紧到 `rope` 长度并向下对齐到 UTF-8 字符边界，避免过期解析区间导致切片 panic。
pub(crate) fn snap_byte_range(rope: &Rope, range: Range<usize>) -> Range<usize> {
    let len = rope.len_bytes();
    let end = rope.char_to_byte(rope.byte_to_char(range.end.min(len)));
    let start = rope.char_to_byte(rope.byte_to_char(range.start.min(end)));
    start..end
}

/// 后台解析尚未完成时，短文可以按当前原文只读核对结构。
pub const COMMAND_PARSE_BYTES: usize = 16 * 1024;

/// 排版只关心正文中的字节落点，或者非正文块已显露的边缘行。
/// 行号和字节偏移不能互相比较。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum LayoutFocus {
    Text(ByteOffset),
    Edge(usize),
    Block,
}

/// 由 [`LiveLeaf::key`] 生成。顶层块覆盖范围和叶子范围都参与命中判断，
/// 以免空白行框不动时沿用旧光标延伸出的原文范围。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LayoutLiveKey {
    pub(crate) block: usize,
    range: crate::ByteRange,
    leaf: crate::ByteRange,
    /// 当前原文修订号。
    pub revision: u64,
    focus: LayoutFocus,
    /// 本次排入正文、表格或替换整线的组字。
    pub preedit: String,
    preedit_end: Option<ByteOffset>,
    typing_rule: bool,
}

impl LayoutLiveKey {
    /// 仅供已由空行索引独立排版的同一处空白使用。此时叶子延伸出的范围
    /// 不参与块排版，仍须排除跨块、组字和分隔线阶段变化。
    pub(crate) fn gap_move(&self, next: &Self) -> Option<(ByteOffset, ByteOffset)> {
        let (LayoutFocus::Text(from), LayoutFocus::Text(to)) = (self.focus, next.focus) else {
            return None;
        };
        (self.block == next.block
            && self.revision == next.revision
            && self.preedit.is_empty()
            && next.preedit.is_empty()
            && self.preedit_end.is_none()
            && next.preedit_end.is_none()
            && self.typing_rule == next.typing_rule)
            .then_some((from, to))
    }
}

/// 可编辑的预览中光标所在的叶子块（见 [`plinth_markdown::Markdown::leaves`]），该块显示原文。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveLeaf {
    /// 所在顶层块序号。
    pub block: usize,
    /// 所在顶层块在原文中的字节范围。
    pub range: Range<usize>,
    /// 当前叶子块在原文中的字节范围。
    pub leaf: Range<usize>,
    /// 上一版解析记录的叶子块末尾字节偏移。
    pub parsed_end: usize,
    /// 当前文档版本号。
    pub revision: u64,
    /// 叶子来自当前版本，光标没有从间隙或容器前缀借用相邻的叶子。
    pub fresh: bool,
    /// 截至当前行的原文可能带有公式开栏。过期叶子不得凭此跳过原文核对。
    pub may_have_math_fence: bool,
    /// 当前显示位置的类型。块间空行和可编辑的列表额外空白以正文处理。
    pub kind: LeafKind,
    /// Same grammar that produced the visible cells in this leaf.
    pub parse_options: plinth_markdown::ParseOptions,
    /// 光标当前行是否为叶子块内的空白行。
    pub blank: bool,
    /// 光标在原文中的字节偏移。
    pub at: usize,
    /// 组字时待替换选区的末尾字节，起点为 at。仅用于排版。
    pub preedit_end: Option<usize>,
    /// 非正文块中光标位于首行或末行时的行号。
    pub edge: Option<usize>,
    /// 手写分隔线时保留原先的正文行高。
    pub typing_rule: bool,
}

impl LiveLeaf {
    /// 按键规划已定位叶子，避免再次查询或重映射同一位置。
    pub(crate) fn fenced(&self, rope: &Rope) -> Option<Fenced> {
        if self.kind.uses_text_position() {
            return None;
        }
        fenced_lines(rope, self.leaf.clone())
    }

    /// 仅整线替换的组字期间按文字测量，原文的块类型不变。
    pub(crate) fn replacing_rule(&self) -> bool {
        self.kind == LeafKind::Rule && self.preedit_end.is_some()
    }

    /// 构造本叶子块的缓存键；`preedit` 是输入法正在组合的文字，在正文中排入光标所在的行，
    /// 因此其变化同样需要重排。
    pub fn key(&self, preedit: &str) -> LayoutLiveKey {
        let text = self.kind.uses_text_position() || self.replacing_rule();
        LayoutLiveKey {
            block: self.block,
            range: ByteOffset::range(self.range.clone()),
            leaf: ByteOffset::range(self.leaf.clone()),
            revision: self.revision,
            focus: if text {
                LayoutFocus::Text(ByteOffset(self.at))
            } else {
                self.edge.map_or(LayoutFocus::Block, LayoutFocus::Edge)
            },
            preedit: if text {
                preedit.to_owned()
            } else {
                String::new()
            },
            preedit_end: self.preedit_end.map(ByteOffset),
            typing_rule: self.typing_rule,
        }
    }
}

/// 位置映射时的边界倾向：当偏移落在插入点或被删除区间内时的落点规则。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Assoc {
    /// 偏向变更起点（插入点左侧 / 删除区间起点）。
    Before,
    /// 偏向变更终点（插入点右侧 / 删除区间替换后的末尾）。
    After,
}

use crate::coords::{ByteOffset, CharOffset, CoordUnit};

/// 原文 UTF-8 字节变更。
pub type ByteChangeMap = ChangeMap<ByteOffset>;

/// 原文 Unicode 标量变更。
pub type CharChangeMap = ChangeMap<CharOffset>;

/// 一次原子替换。多处编辑按实际应用顺序保存在 [`ChangeSeq`] 中。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ChangeMap<U: CoordUnit = ByteOffset> {
    start: U,
    old_len: usize,
    new_len: usize,
}

impl<U: CoordUnit> ChangeMap<U> {
    /// 空映射：所有位置保持不变。
    pub fn empty() -> Self {
        Self::default()
    }

    /// 构造单处替换的映射：原文本 `start..start + old_len` 替换为长度为 `new_len` 的文本。
    pub fn single(start: U, old_len: usize, new_len: usize) -> Self {
        if old_len == 0 && new_len == 0 {
            return Self::empty();
        }
        Self {
            start,
            old_len,
            new_len,
        }
    }

    /// 是否不包含任何有效变更。
    pub fn is_empty(&self) -> bool {
        self.old_len == 0 && self.new_len == 0
    }

    /// 新旧文本的总长度差。
    pub fn len_delta(&self) -> isize {
        self.new_len as isize - self.old_len as isize
    }

    /// 将旧文本中的位置 `pos` 映射到新文本。替换区间的两端保持各自的方向，
    /// 仅在纯插入点或替换区间内部使用边界倾向。
    pub fn map_pos(&self, pos: U, assoc: Assoc) -> U {
        if pos < self.start || (pos == self.start && self.old_len != 0) {
            return pos;
        }
        let start = self.start.offset();
        let end = start + self.old_len;
        if pos.offset() >= end && (self.old_len != 0 || pos > self.start) {
            return U::from_offset(pos.offset() - self.old_len + self.new_len);
        }
        match assoc {
            Assoc::Before => self.start,
            Assoc::After => U::from_offset(start + self.new_len),
        }
    }

    /// 已知正文整体在这次替换之后。接壤处属于正文，落在被改写部分的锚点失效。
    /// 这里只移动由编辑器持有的位置，不用于验证旧画面的点击。
    pub fn map_suffix(&self, pos: U) -> Option<U> {
        (pos.offset() >= self.start.offset().checked_add(self.old_len)?)
            .then(|| self.map_pos(pos, Assoc::After))
    }

    // A visible hit is weaker evidence than an editor-owned anchor. Neither
    // edge of a replacement identifies a unique old glyph after the edit.
    fn map_untouched(&self, range: Range<U>) -> Option<Range<U>> {
        if self.is_empty() || range.end < self.start {
            return Some(range);
        }
        if range.start.offset() <= self.start.offset().checked_add(self.old_len)? {
            return None;
        }
        Some(self.map_range(range))
    }

    /// 将旧文本中的左闭右开区间 `range` 映射到新文本。
    ///
    /// 起点使用 [`Assoc::After`]、终点使用 [`Assoc::Before`]，避免在区间外部紧贴边界处输入时
    /// 意外把新文字吸进旧区间（适合装饰层、批注锚点等）。
    pub fn map_range(&self, range: Range<U>) -> Range<U> {
        let start = self.map_pos(range.start, Assoc::After);
        let end = self.map_pos(range.end, Assoc::Before);
        start..end.max(start)
    }

    /// 将旧文本中的块范围 `range` 映射到新文本，允许在块边界继续输入时向外扩展。
    pub fn map_block_range(&self, range: Range<U>) -> Range<U> {
        let start = self.map_pos(range.start, Assoc::Before);
        let end = self.map_pos(range.end, Assoc::After);
        start..end.max(start)
    }
}

/// 按时间顺序排列的多步 [`ChangeMap`] 序列，用于在多次增量编辑后依次映射旧位置。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ChangeSeq<U: CoordUnit = ByteOffset> {
    steps: Vec<ChangeMap<U>>,
}

impl ChangeSeq<ByteOffset> {
    /// 编辑器按实际应用顺序记录的字节替换，每一步相对上一步的结果。
    pub fn from_byte_changes(steps: Vec<(usize, usize, usize)>) -> Self {
        let mut changes = Self {
            steps: Vec::with_capacity(steps.len()),
        };
        for (start, old, new) in steps {
            changes.push(ChangeMap::single(ByteOffset(start), old, new));
        }
        changes
    }

    /// 检查每一步替换是否都在原区间内，并核对最后的右边界。
    /// 即使两处修改的长度抵消，也不能把第二处当作未改动的原文。
    fn confined_to(&self, original: Range<usize>, final_end: usize) -> bool {
        let mut end = original.end;
        for step in &self.steps {
            if step.start.0 < original.start
                || step.start.0 > end
                || step.old_len > end - step.start.0
            {
                return false;
            }
            let Some(next) = (end - step.old_len).checked_add(step.new_len) else {
                return false;
            };
            end = next;
        }
        !self.steps.is_empty() && end == final_end
    }

    /// 将当前光标映回旧语法树。删除后相接的两个边界优先取后一个块。
    fn parsed_caret(&self, caret: usize) -> usize {
        self.steps
            .iter()
            .rev()
            .fold(ByteOffset(caret), |pos, step| {
                ChangeMap::single(step.start, step.new_len, step.old_len).map_pos(pos, Assoc::After)
            })
            .0
    }
}

impl<U: CoordUnit> ChangeSeq<U> {
    /// 是否为空序列。
    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    /// 返回按先后排列的全部变更步骤。
    pub fn steps(&self) -> &[ChangeMap<U>] {
        &self.steps
    }

    /// 追加一步变更映射。
    pub fn push(&mut self, map: ChangeMap<U>) {
        if !map.is_empty() {
            self.steps.push(map);
        }
    }

    /// 清空已累积的变更（通常在新一版解析完成后调用）。
    pub fn clear(&mut self) {
        self.steps.clear();
    }

    /// Project a hit only when every intervening edit is disjoint from the
    /// entire closed span, including both endpoints. Use `p..p` for a caret.
    /// Unlike `map_range` this never snaps a deleted hit onto adjacent text.
    pub fn map_untouched(&self, range: Range<U>) -> Option<Range<U>> {
        self.steps.iter().try_fold(range, |r, s| s.map_untouched(r))
    }

    /// Whether the current selection existed, without edits or ambiguous
    /// boundaries, in the original frame. Test the full drag, not only its ends.
    pub fn was_untouched(&self, range: Range<U>) -> bool {
        self.steps
            .iter()
            .rev()
            .try_fold(range, |r, s| {
                ChangeMap::single(s.start, s.new_len, s.old_len).map_untouched(r)
            })
            .is_some()
    }

    /// 依次经过全部步骤映射位置 `pos`。
    pub fn map_pos(&self, mut pos: U, assoc: Assoc) -> U {
        for step in &self.steps {
            pos = step.map_pos(pos, assoc);
        }
        pos
    }

    /// 依次经过全部步骤映射区间 `range`（内收缩边界语义）。
    pub fn map_range(&self, mut range: Range<U>) -> Range<U> {
        for step in &self.steps {
            range = step.map_range(range);
        }
        range
    }

    /// 依次经过全部步骤映射块区间 `range`（外扩展边界语义）。
    pub fn map_block_range(&self, mut range: Range<U>) -> Range<U> {
        for step in &self.steps {
            range = step.map_block_range(range);
        }
        range
    }
}

/// 光标所在的围栏代码块或 `$$` 公式块的边界信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fenced {
    /// 开围栏所在的行号。
    pub first: usize,
    /// 该块最后一行的行号：已闭合时为闭围栏。
    pub last: usize,
    /// 是否有闭围栏。
    pub closed: bool,
    /// 开围栏是否只有围栏字符，不带语言名。
    pub bare: bool,
    /// 内容是否为空（没有行，或各行均为空白）。
    pub empty: bool,
    /// 内容各行的行号范围。
    pub content: Range<usize>,
}

impl Fenced {
    /// 局部全选和复制用同一段原文。最后一行的换行留给闭围栏。
    pub(crate) fn body_chars(&self, rope: &Rope) -> Option<Range<usize>> {
        if self.content.is_empty() {
            return None;
        }
        let start = rope.line_to_char(self.content.start);
        let end = line_end(rope, self.content.end - 1);
        (start < end).then_some(start..end)
    }
}

/// 可编辑 Markdown 的原文坐标桥与结构查询视图。
///
/// 统一处理字符偏移 ↔ UTF-8 字节偏移 ↔ 上一版解析范围的位移对齐，以及叶子块定位、
/// 正文判定、隐藏块前缀长度与围栏边界查询。
pub struct SourceBridge<'a> {
    pub(crate) paragraph_starts: &'a [usize],
    pub(crate) rope: &'a Rope,
    pub(crate) parsed: &'a Markdown,
    revision: u64,
    checked: Option<u64>,
    changes: Option<ChangeSeq>,
}

impl<'a> SourceBridge<'a> {
    /// 基于当前原文 `rope`、最新解析结果 `parsed` 及对应版本号构造坐标桥。
    pub fn new(rope: &'a Rope, parsed: &'a Markdown, revision: u64, checked: Option<u64>) -> Self {
        Self {
            paragraph_starts: &[],
            rope,
            parsed,
            revision,
            checked,
            changes: None,
        }
    }

    /// 只读查询当前原文和由它直接解析得到的语法树。
    pub fn current(rope: &'a Rope, parsed: &'a Markdown) -> Self {
        Self::new(rope, parsed, 0, Some(0))
    }

    /// 按键导航和排版共用当前文档的可编辑段首。
    pub fn with_paragraph_starts(mut self, starts: &'a [usize]) -> Self {
        self.paragraph_starts = starts;
        self
    }

    /// 编辑日志可用时，按各次替换实际发生的位置映射解析边界。
    /// 例如刚在围栏下方的段首插入中文又向左移动，不能把光标映回上一块。
    pub fn with_byte_changes(mut self, steps: Vec<(usize, usize, usize)>) -> Self {
        self.changes = Some(ChangeSeq::from_byte_changes(steps));
        self
    }

    fn mapped_start(&self, start: usize) -> usize {
        self.changes.as_ref().map_or(start, |changes| {
            changes.map_pos(ByteOffset(start), Assoc::Before).0
        })
    }

    /// 供现有结构命令核对原文与解析版本。
    pub(crate) fn revisions(&self) -> (u64, Option<u64>) {
        (self.revision, self.checked)
    }

    /// 解析结果是否与当前文档版本一致。
    pub fn is_fresh(&self) -> bool {
        self.checked == Some(self.revision)
    }

    /// Select a complete top-level thematic break in the current source.
    /// The parser omits indentation, but editing owns up to three spaces.
    /// Footnotes are moved after the body and are not sorted by source.
    pub fn top_level_rule_at(&self, head: CharOffset) -> Option<Selection> {
        self.is_fresh().then_some(())?;
        self.rule_line(head, None).map(|(selection, _)| selection)
    }

    /// Confirm that a rule outside the changed neighborhood is still a root
    /// rule. Return its current selection and the start of the line in the
    /// old layout. Only called from input, never while measuring or drawing.
    pub fn retained_rule_at(
        &self,
        head: CharOffset,
        old: crate::ByteRange,
        new: crate::ByteRange,
    ) -> Option<(Selection, ByteOffset)> {
        if self.is_fresh() || self.checked.is_none() {
            return None;
        }
        self.rule_line(
            head,
            Some((ByteOffset::raw_range(&old), ByteOffset::raw_range(&new))),
        )
    }

    fn rule_line(
        &self,
        head: CharOffset,
        edit: Option<(Range<usize>, Range<usize>)>,
    ) -> Option<(Selection, ByteOffset)> {
        const LIMIT: usize = 16 * 1024;
        let rope = self.rope;
        if head.0 > rope.len_chars() {
            return None;
        }
        let line = rope.char_to_line(head.0);
        let start = rope.line_to_char(line);
        let byte = rope.char_to_byte(start);
        let old_byte = if edit.is_some() {
            self.changes.as_ref()?.parsed_caret(byte)
        } else {
            byte
        };
        let body = &self.parsed.ranges[..self.parsed.blank_rows.before_len()];
        let i = body.partition_point(|r| r.start < old_byte);
        let indent = body.get(i)?.start - old_byte;
        if indent > 3 || !matches!(self.parsed.blocks.get(i)?, markdown::Block::Rule(Some(_))) {
            return None;
        }
        let end = line_end(rope, line);
        if head.0 > end || start >= end {
            return None;
        }
        let last = rope.char_to_byte(end);
        let range = if let Some((old, new)) = edit {
            if self
                .parsed
                .len
                .checked_sub(old.len())?
                .checked_add(new.len())?
                != rope.len_bytes()
                || last - byte > LIMIT
                || !self
                    .changes
                    .as_ref()?
                    .was_untouched(ByteOffset(byte)..ByteOffset(last))
                || !markdown::list_syntax::is_thematic_break(&Cow::<str>::from(
                    rope.get_byte_slice(byte + indent..last)?,
                ))
            {
                return None;
            }
            self.parsed.retained_rule(
                i,
                old,
                new,
                |at| rope.byte_to_line(at),
                |r| rope.byte_slice(snap_byte_range(rope, r)).to_string(),
                LIMIT,
            )?
        } else {
            body[i].clone()
        };
        (range.start == byte + indent
            && last <= range.end
            && rope
                .get_byte_slice(byte..range.start)?
                .bytes()
                .all(|b| b == b' '))
        .then(|| (Selection::new(start, end), ByteOffset(old_byte)))
    }

    /// A new rule between two known root paragraphs or headings can be
    /// verified even while a worker still holds the old tree. Require a pure
    /// insertion within one pre-existing blank row and a blank on both sides.
    /// Never infer a root from the spelling of a line inside a container.
    pub fn inserted_rule_in_gap(
        &self,
        head: CharOffset,
        old: crate::ByteRange,
        new: crate::ByteRange,
    ) -> Option<(Selection, usize)> {
        use markdown::{Block, list_syntax::is_thematic_break};
        let (rope, parsed) = (self.rope, self.parsed);
        let bytes = ByteOffset::raw_range(&new);
        if self.is_fresh()
            || !old.is_empty()
            || old.start != new.start
            || bytes.is_empty()
            || head.0 > rope.len_chars()
            || parsed.len.checked_add(bytes.len())? != rope.len_bytes()
        {
            return None;
        }
        let line = rope.char_to_line(head.0);
        let start = rope.line_to_byte(line);
        let end = rope.char_to_byte(line_end(rope, line));
        if bytes.start < start || bytes.end > end || end - start > 16 * 1024 {
            return None;
        }
        let rows = &parsed.blank_rows;
        let next = parsed
            .ranges
            .get(..rows.before_len())?
            .partition_point(|r| r.start < start);
        let known = |i| {
            matches!(
                parsed.blocks.get(i),
                Some(Block::Paragraph(_) | Block::Heading(..))
            )
        };
        if next >= rows.before_len() || !known(next.checked_sub(1)?) || !known(next) {
            return None;
        }
        let gap = &rows.offsets()[rows.before(next)];
        if gap.len() != 4 || gap[1] != start {
            return None;
        }

        let text = Cow::<str>::from(rope.get_byte_slice(start..end)?);
        let mark = text.trim_start_matches(' ');
        (text.len() - mark.len() <= 3 && is_thematic_break(mark)).then(|| {
            (
                Selection::new(rope.line_to_char(line), rope.byte_to_char(end)),
                next,
            )
        })
    }

    /// 解析未追平时，只给导航临时解析光标所在的正文及相邻行。保留行首标记与
    /// 段间空行，不把临时结果提交给会话，也不在键盘事件里重解析长篇文档。
    pub(crate) fn navigation_window(&self, leaf: &LiveLeaf) -> Option<(usize, Rope, Markdown)> {
        const MAX_BYTES: usize = 16 * 1024;
        if self.is_fresh() || !leaf.kind.uses_text_position() {
            return None;
        }
        // 相邻块按完整叶子取，固定向前或向后读取两行会把闭围栏误判为
        // 新围栏，也可能只拿到表头而缺少分隔行。旧叶子只用来确定窗口边界。
        let leaves = &self.parsed.leaves;
        let index = leaves.partition_point(|l| l.range.end < leaf.parsed_end);
        let prev = index.checked_sub(1).and_then(|i| leaves.get(i));
        let next = leaves.get(index + 1);
        let len = self.rope.len_bytes();
        let line_start = |byte: usize| {
            self.rope
                .line_to_byte(self.rope.byte_to_line(byte.min(len)))
        };
        let line_end = |byte: usize| {
            let line = self.rope.byte_to_line(byte.min(len).saturating_sub(1));
            self.rope.line_to_byte(line + 1)
        };
        let mut start = line_start(leaf.leaf.start.min(leaf.at));
        let mut end = line_end(leaf.leaf.end.max(leaf.at));
        if end.checked_sub(start)? > MAX_BYTES {
            return None;
        }
        // 相邻的长代码块或表格不应让当前短段丢失图片和行内标记。
        if let Some(prev) = prev {
            let first = line_start(self.mapped_start(prev.range.start)).min(start);
            if end - first <= MAX_BYTES {
                start = first;
            }
        }
        if let Some(next) = next {
            let last = line_end(self.shift_parsed(next.range.end)).max(end);
            if last - start <= MAX_BYTES {
                end = last;
            }
        }
        let slice = self.rope.byte_slice(start..end);
        let parsed = markdown::parse_with_options(&Cow::<str>::from(slice), leaf.parse_options);
        Some((start, Rope::from(slice), parsed))
    }

    /// 按当前语法树定位图片。快速输入后，上一帧显示项中的块号和图片偏移都可能已失效。
    pub fn image_range_at(&self, leaf: &LiveLeaf, byte: usize) -> Option<Range<usize>> {
        if leaf.revision != self.revision {
            return None;
        }
        if !self.is_fresh() {
            let (start, rope, parsed) = self.navigation_window(leaf)?;
            let local = SourceBridge::current(&rope, &parsed);
            let at = byte.checked_sub(start)?;
            let image = local.image_range_at(&local.leaf_at(at)?, at)?;
            return Some(start + image.start..start + image.end);
        }
        if !leaf.fresh {
            return None;
        }
        let block = self.parsed.blocks.get(leaf.block)?;
        let base = leaf.range.start;
        let candidate =
            block.image_source_window(byte.checked_sub(base)?, leaf.leaf.end.checked_sub(base)?)?;
        let start = base + candidate.start;
        if !leaf.leaf.contains(&start) {
            return None;
        }
        // 引用式图片的定义可能在文档另一端，单独重解析这一小段会丢失引用。
        let range = start..base + candidate.end;
        let text = self.rope.get_byte_slice(range.clone())?;
        matches!(text.get_byte(0), Some(b'!' | b'<')).then_some(range)
    }

    /// 将字符偏移安全转换为 UTF-8 字节偏移（超出文档长度时钳制到末尾）。
    pub fn char_to_byte(&self, char_idx: CharOffset) -> ByteOffset {
        Self::to_byte(self.rope, char_idx)
    }

    /// 将字符偏移转换为字节偏移，不需要解析快照。
    pub fn to_byte(rope: &Rope, offset: CharOffset) -> ByteOffset {
        ByteOffset(rope.char_to_byte(offset.0.min(rope.len_chars())))
    }

    /// 将 UTF-8 字节偏移安全转换为字符偏移（超出文档长度时钳制到末尾）。
    pub fn byte_to_char(&self, byte_idx: ByteOffset) -> CharOffset {
        Self::to_char(self.rope, byte_idx)
    }

    /// 将字节偏移转换为字符偏移，不需要解析快照。
    pub fn to_char(rope: &Rope, offset: ByteOffset) -> CharOffset {
        CharOffset(rope.byte_to_char(offset.0.min(rope.len_bytes())))
    }

    /// 将任意字节偏移钳制并对齐到合法 UTF-8 字符边界。
    pub fn snap_byte(&self, byte_idx: usize) -> usize {
        self.char_to_byte(self.byte_to_char(ByteOffset(byte_idx))).0
    }

    /// 当输入领先于后台解析时，将上一版解析结果中的字节位置按当前文档长度差平移。
    pub fn shift_parsed(&self, parsed_byte: usize) -> usize {
        let len = self.rope.len_bytes();
        if let Some(changes) = &self.changes {
            return changes
                .map_pos(ByteOffset(parsed_byte), Assoc::After)
                .0
                .min(len);
        }
        let delta = len as i64 - self.parsed.len as i64;
        usize::try_from(parsed_byte as i64 + delta)
            .unwrap_or(0)
            .min(len)
    }

    /// 旧解析能否确定这段末尾的原文字节仍然相同。触及边界也算改动。
    pub(crate) fn unchanged_suffix(&self, start: usize) -> bool {
        self.is_fresh()
            || self.changes.as_ref().is_some_and(|seq| {
                seq.was_untouched(ByteOffset(start)..ByteOffset(self.rope.len_bytes()))
            })
    }

    /// 从未改动的顶层块边界开始核对当前选区，包含首尾段和末行后可能的表头分隔行。
    /// 旧树只用来截取窗口，不判断新内容是不是正文。无法证明上文完整就不截断。
    pub(crate) fn selection_window(&self, selection: Selection) -> Option<Range<usize>> {
        let rope = self.rope;
        let from = rope.char_to_byte(selection.from().min(rope.len_chars()));
        let last = rope.char_to_line(selection.to().min(rope.len_chars()));
        let mut end = rope.line_to_byte(last + 1);
        let start = if end <= COMMAND_PARSE_BYTES {
            0
        } else {
            let first_edit = self
                .changes
                .as_ref()?
                .steps()
                .iter()
                .map(|s| s.start.0)
                .min()?;
            let at = from.min(first_edit);
            let body = self
                .parsed
                .ranges
                .get(..self.parsed.blank_rows.before_len())?;
            let index = body.partition_point(|r| r.start <= at).checked_sub(1)?;
            let first = rope.try_byte_to_line(body[index].start).ok()?;
            // 连同前一空行一起解析，避免文中的 --- 被识别成文档开头的属性栏。
            if first > 0 && !blank_separator(rope, first - 1) {
                return None;
            }
            rope.line_to_byte(first.saturating_sub(1))
        };
        if end.checked_sub(start)? > COMMAND_PARSE_BYTES {
            return None;
        }
        for line in last + 1..rope.len_lines() {
            end = rope.line_to_byte(line + 1);
            if end - start > COMMAND_PARSE_BYTES {
                return None;
            }
            if blank_separator(rope, line) {
                break;
            }
        }
        Some(start..end)
    }

    /// 核实原文在该字节的语法归属。活动叶子可以为编辑空格而扩大范围，
    /// 因此涉及结构的操作使用这里的原始类型。解析落后时只信可验证的窗口。
    fn verified_leaf_range(
        &self,
        at: usize,
        accepts: impl Fn(&Markdown, &LeafRange) -> bool,
    ) -> Option<Range<usize>> {
        let range = |md: &Markdown, base: usize| {
            let pos = at.checked_sub(base)?;
            let leaf = leaf_at_or_before(md, pos)?;
            (leaf.range.contains(&pos) && accepts(md, leaf))
                .then(|| base + leaf.range.start..base + leaf.range.end)
        };
        if self.is_fresh() {
            return range(self.parsed, 0);
        }
        let caret = self.rope.try_byte_to_char(at).ok()?;
        let window = self.selection_window(Selection::point(caret))?;
        let base = window.start;
        let text = Cow::<str>::from(self.rope.byte_slice(window));
        range(
            &markdown::parse_with_options(&text, self.parsed.parse_options),
            base,
        )
    }

    /// 未确认正文时，不授权移动命令跨越行内标记。
    pub(crate) fn prose_range(&self, at: usize) -> Option<Range<usize>> {
        self.verified_leaf_range(at, |_, leaf| leaf.kind.is_prose())
    }

    /// 区分容器内的代码与顶层代码。首行可能只剩空白缩进，
    /// 例如列表第二段里的围栏，不能只查这一行的字符。
    pub(crate) fn nested_code_range(&self, at: usize) -> Option<Range<usize>> {
        self.verified_leaf_range(at, |md, leaf| {
            leaf.kind == LeafKind::Code
                && source_block_at(
                    &md.ranges,
                    md.blank_rows.before_len(),
                    leaf.range.start,
                    SourcePosition::Byte,
                )
                .and_then(|i| md.blocks.get(i))
                .is_some_and(|block| {
                    matches!(
                        block,
                        markdown::Block::List(..) | markdown::Block::Quote(..)
                    )
                })
        })
    }

    /// 右移和 Tab 共用同一份引用依据。只在两个括号相邻时查询段落，
    /// 定义可能位于段落外。返回值和 head 都是原文字符位置。
    pub(crate) fn reference_exit(&self, head: usize) -> Option<usize> {
        let rope = self.rope;
        if rope.get_char(head)? != ']' || rope.get_char(head + 1)? != '[' {
            return None;
        }
        let end = self.reference_edge(rope.char_to_byte(head), crate::LineEdge::End)?;
        rope.try_byte_to_char(end).ok()
    }

    /// 从引用文字的内侧边界走到原文外侧。输入和返回值都是原文字节位置。
    pub(crate) fn reference_edge(&self, at: usize, edge: crate::LineEdge) -> Option<usize> {
        use crate::LineEdge;
        let rope = self.rope;
        let bracket = match edge {
            LineEdge::Start => rope.get_byte(at.checked_sub(1)?)? == b'[',
            LineEdge::End => rope.get_byte(at)? == b']',
        };
        if !bracket || (self.is_fresh() && !self.parsed.has_link_defs) {
            return None;
        }
        if !self.is_fresh() && rope.len_bytes() <= COMMAND_PARSE_BYTES {
            let current =
                markdown::parse_with_options(&rope.to_string(), self.parsed.parse_options);
            return SourceBridge::current(rope, &current).reference_edge(at, edge);
        }
        let range = self.prose_range(at)?;
        if range.len() > COMMAND_PARSE_BYTES {
            return None;
        }
        let start = range.start;
        let original = leaf_at_or_before(self.parsed, start)?;
        if original.range.start != start || original.range.len() > COMMAND_PARSE_BYTES {
            return None;
        }
        // 光标前刚补上的可能是整个左括号和文字。以重新确认的正文段为
        // 界，逐步核对所有变更。新链接的开头在旧原文中可能还不存在。
        // 增删定义、跨段粘贴、合段或改动其他段落均不能借用旧定义表。
        if !self.is_fresh()
            && (self.checked.is_none()
                || self.parsed.has_transient_blocks
                || !self
                    .changes
                    .as_ref()?
                    .confined_to(original.range.clone(), range.end))
        {
            return None;
        }
        let text = Cow::<str>::from(rope.get_byte_slice(range)?);
        let link = self.parsed.reference_at(original, &text, at - start)?;
        match edge {
            LineEdge::Start if start + link.text.start == at => Some(start + link.full.start),
            LineEdge::End if start + link.text.end == at => Some(start + link.full.end),
            _ => None,
        }
    }

    /// 输入决策专用。表格按键会改写整行，必须确认当前表头和光标归属。
    /// 在两帧间删掉多余的一个字也可能让表头重新生效。其余结构仍由各自的
    /// 保护区规则裁决，局部解析不能给旧树增加新的围栏命令或列表操作。
    pub fn command_leaf_at(&self, caret: usize) -> Option<LiveLeaf> {
        let mut leaf = self.leaf_at(caret)?;
        if self.is_fresh() {
            return Some(leaf);
        }
        let rope = self.rope;
        let len = rope.len_bytes();
        if len <= COMMAND_PARSE_BYTES {
            if !leaf.kind.is_table()
                && !rope
                    .line(rope.byte_to_line(leaf.at))
                    .bytes()
                    .any(|c| c == b'|')
            {
                return Some(leaf);
            }
            let now = markdown::parse_with_options(&rope.to_string(), self.parsed.parse_options);
            let current =
                SourceBridge::new(rope, &now, self.revision, Some(self.revision)).leaf_at(caret)?;
            return if current.kind.is_table() {
                Some(current)
            } else {
                (!leaf.kind.is_table()).then_some(leaf)
            };
        }
        if !leaf.kind.is_table() {
            return Some(leaf);
        }
        // 大文档从旧顶层块开始，只有块前未改动且有独立空行时才能截断。
        // 例如远处新增的开围栏会让竖线和表头整体成为代码。
        let block = self.parsed.ranges.get(leaf.block)?;
        let first = rope.try_byte_to_line(block.start).ok()?;
        let start = rope.line_to_byte(first);
        let blank_before = first == 0 || blank_separator(rope, first - 1);
        if !blank_before
            || self
                .changes
                .as_ref()?
                .steps()
                .iter()
                .any(|s| s.start.0 < start)
        {
            return None;
        }
        let last = rope.byte_to_line(leaf.range.end);
        let end = rope.line_to_byte((last + 1).min(rope.len_lines()));
        if end.checked_sub(start)? > COMMAND_PARSE_BYTES {
            return None;
        }
        let slice = rope.get_byte_slice(start..end)?;
        let now = markdown::parse_with_options(&Cow::<str>::from(slice), leaf.parse_options);
        let local = Rope::from(slice);
        let current = SourceBridge::current(&local, &now).leaf_at(leaf.at.checked_sub(start)?)?;
        if !current.kind.is_table() || start + current.leaf.start != leaf.leaf.start {
            return None;
        }
        // 保留旧快照的块号和版本。只用核对过的表格范围规划事务。
        leaf.leaf.end = start + current.leaf.end;
        Some(leaf)
    }

    /// 查找原文字节偏移 `caret` 所在的叶子块，输入领先于解析时按当前原文对齐范围。
    pub fn leaf_at(&self, caret: usize) -> Option<LiveLeaf> {
        let len = self.rope.len_bytes();
        let caret = self.snap_byte(caret);
        // 先将光标映回旧语法树，叶子和顶层块必须用同一个坐标查找。
        // 日志过期才退回文档长度差的估算。
        let parsed_caret = self.changes.as_ref().map_or_else(
            || caret.saturating_sub(len.saturating_sub(self.parsed.len)),
            |changes| changes.parsed_caret(caret),
        );
        let i = self
            .parsed
            .leaves
            .partition_point(|l| l.range.start <= parsed_caret);
        let line = self.rope.byte_to_line(caret);
        let line_start = self.rope.line_to_byte(line);
        let row = self.rope.line(line);
        // 末行可能没有换行，CRLF 则占两个字节。不能一概减一，否则文末
        // 的空正文落到行外，最后一个汉字也可能在字节中间被截断。
        let line_end = (line_start + row.len_bytes() - ending_len(row)).max(caret);
        let row_has_content = || {
            let text = Cow::<str>::from(row);
            let (quote, _) = markdown::line_prefix::margins(&text);
            !text[quote..].trim().is_empty()
        };
        let row_is_quote_blank = || {
            let text = Cow::<str>::from(row);
            let (quote, _) = markdown::line_prefix::margins(&text);
            quote > 0 && text[quote..].trim().is_empty()
        };
        let ranges = &self.parsed.ranges;
        let ordered = self.parsed.blank_rows.before_len().min(ranges.len());
        // 文末空项的正文是零宽插入点。查标记所属的下一叶子和最终取块
        // 要遵守同一条边界规则，否则在 `- [ |]` 中会误借上一段显示括号。
        let owner = |leaf: &LeafRange| {
            let position = if leaf.range.is_empty() {
                SourcePosition::Caret
            } else {
                SourcePosition::Byte
            };
            source_block_at(ranges, ordered, leaf.range.start, position)
        };
        let prev = i.checked_sub(1).map(|k| &self.parsed.leaves[k]);
        let next = self.parsed.leaves.get(i);
        let (found, mut leaf, gap) = match (prev, next) {
            (Some(leaf), _)
                if caret
                    <= self
                        .shift_parsed(leaf.range.end)
                        .max(self.mapped_start(leaf.range.start)) =>
            {
                (
                    leaf,
                    self.mapped_start(leaf.range.start)..self.shift_parsed(leaf.range.end),
                    false,
                )
            }
            // 光标在块的标记上（引用的 `>`、提示块的 `[!NOTE]`、列表的序号）或引用开头的空行上，
            // 尚未到达其第一个叶子块：取该叶子块，从当前空引用行/块起点显示原文。
            (_, Some(leaf))
                if owner(leaf).is_some_and(|block| {
                    source_block_at(ranges, ordered, parsed_caret, SourcePosition::Byte)
                        == Some(block)
                }) && (row_has_content()
                    || (row_is_quote_blank() && prev.is_none_or(|p| owner(p) != owner(leaf)))) =>
            {
                let start = self.mapped_start(leaf.range.start);
                let raw_start = if row_is_quote_blank() {
                    owner(leaf).map_or(start, |block| {
                        self.mapped_start(self.parsed.ranges[block].start)
                            .min(line_start)
                            .min(start)
                    })
                } else if leaf.kind.is_prose()
                    && (line_start..=line_end).contains(&start)
                    && markdown::line_prefix::task_body_start(
                        Cow::<str>::from(row).trim_end_matches(['\r', '\n']),
                    )
                    .is_some_and(|body| line_start + body <= start)
                {
                    start
                } else {
                    line_start.min(start)
                };
                (
                    leaf,
                    raw_start..self.shift_parsed(leaf.range.end).max(start),
                    false,
                )
            }
            // 光标在叶子块之后的空行上：范围延伸到光标所在行，使光标在原文的空行上有位置。
            (Some(leaf), _) => (leaf, self.mapped_start(leaf.range.start)..line_end, true),
            (None, Some(leaf)) => {
                let start = self.mapped_start(leaf.range.start);
                // 文首的空行没有前一块。可以借下一块测量，不能继承它的表格、
                // 分隔线或代码语义。首行内部的标记仍归该块。
                (
                    leaf,
                    start..self.shift_parsed(leaf.range.end).max(start),
                    line_end < start,
                )
            }
            (None, None) => return None,
        };
        // 解析范围可能包含末尾换行。换行之后是另一行，即使没有下一块。
        // 未闭合的代码或公式围栏仍拥有自己的尾行。
        let gap = gap
            || (!found.kind.is_prose()
                && caret == line_start
                && caret == leaf.end
                && leaf.start < caret
                && fenced_lines(self.rope, leaf.clone()).is_none_or(|f| f.closed));
        // 块之间的空行视为正文：回车另起一段。
        let mut kind = if gap { LeafKind::Prose } else { found.kind };
        let before = self.rope.byte_slice(line_start..caret.max(line_start));
        let blank = line_start > self.mapped_start(found.range.start)
            && found.kind.is_prose()
            && before.chars().all(char::is_whitespace);
        let block = owner(found)?;
        // 解析器把空项的空白归入列表前缀，填字后还可能转为缩进代码。
        // 在活动首行保留相同的可编辑范围，阅读和导出仍沿用原来的块结构。
        if !gap
            && !kind.is_table()
            && (line_start..=line_end).contains(&leaf.start)
            && matches!(
                self.parsed.blocks.get(block),
                Some(markdown::Block::List(..) | markdown::Block::Quote(..))
            )
        {
            let text = Cow::<str>::from(row);
            let text = text.trim_end_matches(['\r', '\n']);
            if let Some(body) = self.list_body_start(line_start, text) {
                let extra = text[body..]
                    .bytes()
                    .take_while(|b| matches!(b, b' ' | b'\t'))
                    .count();
                let start = line_start + body;
                if extra > 0
                    && (start..=start + extra).contains(&leaf.start)
                    && (kind.is_prose() || (extra >= 4 && leaf.end <= line_start + row.len_bytes()))
                {
                    leaf.start = start;
                    kind = LeafKind::Prose;
                }
            }
        }
        let range = self.mapped_start(self.parsed.ranges[block].start)
            ..self
                .shift_parsed(self.parsed.ranges[block].end)
                .max(leaf.end);
        // 输入之后、重新解析之前，范围来自上一版文档：起点可能已超出文档，也可能不在字符边界上；
        // 先将范围限制在当前文档内，之后才能按范围截取原文。
        let leaf =
            self.snap_byte(leaf.start)..self.snap_byte(leaf.end).max(self.snap_byte(leaf.start));
        let range =
            self.snap_byte(range.start)..self.snap_byte(range.end).max(self.snap_byte(range.start));
        let last = self.rope.byte_to_line(leaf.end.min(len));
        let edge = (!kind.uses_text_position()
            && (line <= self.rope.byte_to_line(leaf.start) || line + 1 >= last))
            .then_some(line);
        Some(LiveLeaf {
            block,
            range,
            leaf,
            parsed_end: found.range.end,
            parse_options: self.parsed.parse_options,
            revision: self.revision,
            // 展开引用标记时，排版会把下一叶子的显示范围延到行首。
            // 保护区仍从实际语法起点算起，不能用扩大的显示范围阻止项内起草。
            fresh: self.is_fresh() && !gap && caret >= found.range.start,
            may_have_math_fence: self.parsed.may_have_math_fence_before(line_end),
            kind,
            blank,
            at: caret,
            preedit_end: None,
            edge,
            typing_rule: false,
        })
    }

    /// 原文第 `at` 个字节所在的叶子块是否为正文（段落、标题）；解析结果不是当前版本时为 `None`。
    pub fn prose_at(&self, at: usize) -> Option<bool> {
        if !self.is_fresh() {
            return None;
        }
        Some(
            leaf_at_or_before(self.parsed, at)
                .is_some_and(|leaf| leaf.kind.is_prose() && at <= leaf.range.end),
        )
    }

    fn list_body_start(&self, start: usize, text: &str) -> Option<usize> {
        if let Some(list) = markdown::list_syntax::parse_list_line(text) {
            return Some(list.editing_start());
        }
        if !text.starts_with([' ', '\t', '>']) {
            return None;
        }
        self.list_continuation_bytes(start, text)
    }

    /// 续段的结构前缀字节数，供光标映射和缩进决策共用。
    /// 与本行可见的列表标记不同，续段依赖祖先列表，不能套用旧版解析。
    pub(crate) fn list_continuation_bytes(&self, start: usize, text: &str) -> Option<usize> {
        if !self.is_fresh() {
            return None;
        }
        list_continuation_at(self.parsed, self.rope, start, text, |_, _| 0.).map(|(bytes, _)| bytes)
    }

    /// 返回第 `line` 行开头在预览中不显示的块标记长度（字符）；解析结果落后时返回 0。
    pub fn hidden_prefix_chars(&self, line: usize) -> usize {
        if !self.is_fresh() || line >= self.rope.len_lines() {
            return 0;
        }
        let start = self.rope.line_to_byte(line);
        let text = self.rope.line(line).to_string();
        let text = text.trim_end_matches(['\n', '\r']);
        let Some(leaf) = leaf_at_or_before(self.parsed, start + text.len()) else {
            return 0;
        };
        let hidden = if leaf.range.start >= start {
            let mut prefix = leaf.range.start - start;
            if let Some(body) = self.list_body_start(start, text)
                && body < prefix
                && text[body..prefix]
                    .bytes()
                    .all(|b| matches!(b, b' ' | b'\t'))
            {
                prefix = body;
            }
            if leaf.kind.is_prose()
                && let Some(atx) = markdown::line_prefix::atx_heading_prefix_len(&text[prefix..])
            {
                prefix += atx;
            }
            prefix
        } else if leaf.kind.is_prose() && start <= leaf.range.end {
            markdown::line_prefix::indent(text)
        } else {
            0
        };
        self.byte_to_char(ByteOffset(start + hidden)).0 - self.rope.line_to_char(line)
    }

    /// 返回 `caret` 所在的围栏代码块或 `$$` 公式各行的位置；不在围栏块中时为 `None`。
    pub fn fenced_at(&self, caret: usize) -> Option<Fenced> {
        self.leaf_at(caret)?.fenced(self.rope)
    }

    /// 在解析结果与原文保持一致的范围内，返回 `source` 所在段落（或回退到单行）的选区。
    pub fn paragraph_selection(
        &self,
        source: usize,
        unchanged_lines: impl FnOnce(u64) -> usize,
        line_span: impl FnOnce(usize) -> Range<usize>,
    ) -> Option<Selection> {
        let revision = self.checked?;
        let leaf = leaf_at_or_before(self.parsed, source).filter(|leaf| {
            let mut end = leaf.range.end.min(self.rope.len_bytes());
            let start = leaf.range.start.min(end);
            while end > start && matches!(self.rope.get_byte(end - 1), Some(b'\r' | b'\n')) {
                end -= 1;
            }
            source <= end
        });
        if revision != self.revision {
            // 相邻行的修改也可能改变段落结构，例如加入标题下划线。
            let unchanged = unchanged_lines(revision);
            let limit = self.rope.line_to_byte(unchanged.saturating_sub(1));
            if source >= limit || leaf.is_some_and(|leaf| leaf.range.end > limit) {
                return None;
            }
        }

        let Some(leaf) = leaf.filter(|leaf| leaf.kind.is_prose()) else {
            let line = self.rope.byte_to_line(source);
            let span = line_span(line);
            let start = (span.start + self.hidden_prefix_chars(line)).min(span.end);
            return Some(Selection::new(start, span.end));
        };
        let mut start = leaf.range.start;
        let mut end = leaf.range.end;
        // 保留段内换行，段尾的分隔换行留在选区外。
        while end > start && matches!(self.rope.get_byte(end - 1), Some(b'\r' | b'\n')) {
            end -= 1;
        }
        let slice = self.rope.byte_slice(start..end);
        let first_line = Cow::<str>::from(slice.line(0));
        let first_line = first_line.trim_end_matches(['\r', '\n']);
        if let Some(atx) = markdown::line_prefix::atx_heading_prefix_len(first_line) {
            start = (start + atx).min(end);
        }
        Some(Selection::new(
            self.byte_to_char(ByteOffset(start)).0,
            self.byte_to_char(ByteOffset(end)).0,
        ))
    }
}

fn blank_separator(rope: &Rope, index: usize) -> bool {
    let line = rope.line(index);
    line.len_bytes() <= COMMAND_PARSE_BYTES
        && line
            .bytes()
            .all(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
}

/// 返回起点不晚于 `source` 的最后一个叶子块。
pub fn leaf_at_or_before(parsed: &Markdown, source: usize) -> Option<&LeafRange> {
    let end = parsed
        .leaves
        .partition_point(|leaf| leaf.range.start <= source);
    end.checked_sub(1).map(|index| &parsed.leaves[index])
}

/// 查找已解析围栏代码块或公式块的边界；较短或后跟代码的围栏行视为内容。
pub fn fenced_lines(rope: &Rope, range: Range<usize>) -> Option<Fenced> {
    let len = rope.len_bytes();
    let start = rope.char_to_byte(rope.byte_to_char(range.start.min(len)));
    let first = rope.byte_to_line(start);
    let opening = rope.byte_slice(start..rope.line_to_byte(first + 1));
    let opening = Cow::<str>::from(opening);
    let open = opening.trim();
    let mark = open.bytes().next()?;
    let min = match mark {
        b'`' | b'~' => 3,
        b'$' => 2,
        _ => return None,
    };
    let count = open.bytes().take_while(|&b| b == mark).count();
    if count < min {
        return None;
    }
    let quotes = rope
        .byte_slice(rope.line_to_byte(first)..start)
        .chars()
        .filter(|&c| c == '>')
        .count();
    let text = |line| {
        let raw = Cow::<str>::from(rope.line(line));
        let mut body = raw.as_ref();
        for _ in 0..quotes {
            let Some(rest) = body.trim_start_matches([' ', '\t']).strip_prefix('>') else {
                break;
            };
            body = rest;
        }
        body.trim_matches([' ', '\t', '\r', '\n']).to_owned()
    };
    let end = range.end.min(len).saturating_sub(1).max(start);
    let mut last = rope.byte_to_line(end);
    while last > first && text(last).is_empty() {
        last -= 1;
    }
    // 单行 `$$...$$` 公式没有独立的闭围栏行。
    if first == last && mark == b'$' && open[count..].ends_with("$$") {
        return None;
    }
    let close = text(last);
    let closed = last > first && close.len() >= count && close.bytes().all(|b| b == mark);
    let content = first + 1..if closed { last } else { last + 1 };
    Some(Fenced {
        first,
        last,
        closed,
        bare: count == open.len(),
        empty: content.clone().all(|line| text(line).is_empty()),
        content,
    })
}

/// 返回第 `line` 行末尾（换行符之前）的位置（字符偏移）。
pub fn line_end(rope: &Rope, line: usize) -> usize {
    let text = rope.line(line);
    rope.line_to_char(line) + text.len_chars() - ending_len(text)
}

// CR 和 LF 的字节数各自等于字符数。
fn ending_len(text: RopeSlice<'_>) -> usize {
    text.chars_at(text.len_chars())
        .reversed()
        .take_while(|c| matches!(c, '\n' | '\r'))
        .count()
}

/// 第 `line` 行的文字，不含换行符。
pub fn line_text(rope: &Rope, line: usize) -> String {
    let text = rope.line(line).to_string();
    text.trim_end_matches(['\n', '\r']).to_owned()
}

/// 找段落的边界时往前、往后各看多少行：很长的一段不再找下去。
const PARAGRAPH_LOOK: usize = 500;

/// 光标 `at`（字符位置）所在的段落：前后到空行为止的首行和末行，各方向最多看 500 行。
pub fn paragraph_lines(rope: &Rope, at: usize) -> (usize, usize) {
    let line = rope.char_to_line(at.min(rope.len_chars()));
    let blank = |l: usize| line_text(rope, l).trim().is_empty();
    if blank(line) {
        return (line, line);
    }
    let lines = rope.len_lines();
    let first = (line.saturating_sub(PARAGRAPH_LOOK)..line)
        .rev()
        .find(|&l| blank(l))
        .map_or(line.saturating_sub(PARAGRAPH_LOOK), |l| l + 1);
    let last = (line + 1..lines.min(line + 1 + PARAGRAPH_LOOK))
        .find(|&l| blank(l))
        .map_or((lines - 1).min(line + PARAGRAPH_LOOK), |l| l - 1);
    (first, last)
}

/// `lines` 中的各行结束后是否处于围栏代码块内。
///
/// 依据 `CommonMark` 统计开、闭围栏：行首最多 3 个空格，之后为至少 3 个反引号或波浪号；
/// 闭围栏与开围栏字符相同、长度不短于开围栏，且其后没有其他字符。
pub fn in_fence<'a>(lines: impl Iterator<Item = RopeSlice<'a>>) -> bool {
    let mut open: Option<(u8, usize)> = None;
    for line in lines {
        let text = Cow::<str>::from(line);
        let text = text.trim_end_matches(['\n', '\r']);
        let trimmed = text.trim_start_matches(' ');
        if text.len() - trimmed.len() > 3 {
            continue;
        }
        let Some(&mark) = trimmed
            .as_bytes()
            .first()
            .filter(|b| matches!(b, b'`' | b'~'))
        else {
            continue;
        };
        let run = trimmed.bytes().take_while(|&b| b == mark).count();
        if run < 3 {
            continue;
        }
        match open {
            None if mark == b'~' || !trimmed[run..].contains('`') => open = Some((mark, run)),
            Some((m, n)) if m == mark && run >= n && trimmed[run..].trim_end().is_empty() => {
                open = None;
            }
            _ => {}
        }
    }
    open.is_some()
}

/// 网址 `url` 是否指向图片（按 `?`、`#` 之前的扩展名判断）。
pub fn is_image_url(url: &str) -> bool {
    let path = url
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let images = [
        ".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg", ".avif", ".bmp",
    ];
    url.starts_with("http") && images.iter().any(|ext| path.ends_with(ext))
}

/// `text` 是否像一个网址。
pub fn is_url(text: &str) -> bool {
    ["https://", "http://", "mailto:"]
        .iter()
        .any(|p| text.len() > p.len() && text.starts_with(p))
        && !text.contains(char::is_whitespace)
}

fn is_cjk_sentence_char(c: char) -> bool {
    matches!(
        c as u32,
        0x3040..=0x309F
            | 0x30A0..=0x30FF
            | 0x3100..=0x312F
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xAC00..=0xD7AF
            | 0xF900..=0xFAFF
    )
}

fn is_sentence_closer(c: char) -> bool {
    matches!(
        c,
        '”' | '’' | '」' | '』' | '）' | '】' | '》' | '"' | '\'' | ')' | ']'
    )
}

fn consume_closers(text: &str, mut end: usize) -> usize {
    for c in text[end..].chars() {
        if !is_sentence_closer(c) {
            break;
        }
        end += c.len_utf8();
    }
    end
}

fn sentence_spans_in_paragraph(para: &str) -> Vec<Range<usize>> {
    let mut spans = Vec::new();
    let mut raw_start = 0usize;
    let mut i = 0usize;
    while i < para.len() {
        let ch = para[i..].chars().next().unwrap_or('\0');
        let next_i = i + ch.len_utf8();

        if matches!(ch, '。' | '！' | '？') {
            let end = consume_closers(para, next_i);
            spans.push(raw_start..end);
            raw_start = end;
            i = end;
            continue;
        }

        if matches!(ch, '.' | '!' | '?') {
            let prev = para[..i].chars().next_back();
            let next_after_ch = para[next_i..].chars().next();
            let is_decimal_or_identifier_dot = ch == '.'
                && ((prev.is_some_and(|p| p.is_ascii_digit())
                    && next_after_ch.is_some_and(|n| n.is_ascii_digit()))
                    || (prev.is_some_and(|p| !p.is_whitespace())
                        && next_after_ch.is_some_and(|n| {
                            n.is_ascii_alphanumeric() || matches!(n, '/' | ':' | '_' | '-')
                        })));
            if is_decimal_or_identifier_dot
                || (ch == '.'
                    && next_after_ch.is_some_and(char::is_whitespace)
                    && crate::cjk::is_non_breaking_period(para, i))
            {
                i = next_i;
                continue;
            }
            let mut end = next_i;
            while end < para.len() && matches!(para[end..].chars().next(), Some('.' | '!' | '?')) {
                end += 1;
            }
            end = consume_closers(para, end);
            let boundary_ok = para[end..]
                .chars()
                .next()
                .is_none_or(|c| c.is_whitespace() || is_cjk_sentence_char(c));
            if boundary_ok {
                spans.push(raw_start..end);
                raw_start = end;
                i = end;
                continue;
            }
            i = end;
            continue;
        }

        i = next_i;
    }
    if raw_start < para.len() || spans.is_empty() {
        spans.push(raw_start..para.len());
    }
    spans
        .into_iter()
        .map(|range| {
            let slice = &para[range.clone()];
            let lead = slice.len() - slice.trim_start().len();
            let trail = slice.trim_end().len();
            if lead >= trail {
                range.start..range.start
            } else {
                (range.start + lead)..(range.start + trail)
            }
        })
        .collect()
}

/// 返回包含字节位置 `caret_byte` 的句子字节范围（限定于光标所在段落内，识别中文与英文句末标点并跳过小数点与域名点）。
pub fn sentence_byte_range(rope: &Rope, caret_byte: usize) -> Range<usize> {
    let caret_byte = caret_byte.min(rope.len_bytes());
    let caret_char = rope.byte_to_char(caret_byte);
    let (first_line, last_line) = paragraph_lines(rope, caret_char);
    let p_start = rope.line_to_byte(first_line);
    let p_end = rope.char_to_byte(line_end(rope, last_line));
    if p_start >= p_end {
        return p_start..p_start;
    }
    let para = rope.byte_slice(p_start..p_end).to_string();
    let rel = caret_byte.saturating_sub(p_start).min(para.len());
    let spans = sentence_spans_in_paragraph(&para);
    let picked = spans
        .iter()
        .find(|span| span.start <= rel && rel <= span.end)
        .or_else(|| {
            spans
                .iter()
                .rev()
                .find(|span| span.start <= rel)
                .or_else(|| spans.first())
        })
        .cloned()
        .unwrap_or(0..para.len());
    (p_start + picked.start)..(p_start + picked.end)
}

/// 返回包含字符位置 `caret_char` 的句子字符范围。
pub fn sentence_char_range(rope: &Rope, caret_char: usize) -> Range<usize> {
    let caret_byte = rope.char_to_byte(caret_char.min(rope.len_chars()));
    let bytes = sentence_byte_range(rope, caret_byte);
    rope.byte_to_char(bytes.start)..rope.byte_to_char(bytes.end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reference_edit_cannot_consume_a_definition_or_exceed_the_opening_budget() {
        let prefix = "上文\n\n".repeat(2400);
        let before = format!("{prefix}[红茶][名] 后\n\n[名]: /url");
        let label = prefix.len() + 1;
        let parsed = markdown::parse(&before);
        // 一次替换、删除或粘贴的内容可以包含多字节字符。
        for word in ["奶茶", "茶", "🧋", "**现泡**", "茶，"] {
            let next = before.replace("红茶", word);
            let rope = Rope::from_str(&next);
            let bridge = SourceBridge::new(&rope, &parsed, 2, Some(1)).with_byte_changes(vec![(
                label,
                "红茶".len(),
                word.len(),
            )]);
            let head = prefix.chars().count() + 1 + word.chars().count();
            assert_eq!(bridge.reference_exit(head), Some(head + 4), "{word}");
        }

        let many = format!("`{}`\n\n[茶][名] 后\n\n[名]: /url", "[".repeat(8193));
        let rope = Rope::from_str(&many);
        let parsed = markdown::parse(&many);
        let bridge = SourceBridge::current(&rope, &parsed);
        let at = rope.byte_to_char(many.find("][").unwrap());
        assert_eq!(bridge.reference_exit(at), None);
    }

    #[test]
    fn reference_exits_can_follow_changes_across_a_whole_prose_line() {
        let prefix = "上文\n\n".repeat(2400);
        let original = format!("{prefix}][x] 后\n\n[x]: /tea");
        let parsed = markdown::parse(&original);
        for (rewritten, edits) in [
            ("新 [茶][x]", vec![(prefix.len(), 0, "新 [茶".len())]),
            ("[茶][x]", vec![(prefix.len(), 4, "[茶][x]".len())]),
            (
                "[茶][x]",
                vec![
                    (prefix.len(), 0, "[".len()),
                    (prefix.len() + 1, 0, "茶".len()),
                ],
            ),
        ] {
            let current = format!("{prefix}{rewritten} 后\n\n[x]: /tea");
            let rope = Rope::from_str(&current);
            let head = rope.byte_to_char(current.find("][").unwrap());
            let bridge = SourceBridge::new(&rope, &parsed, 3, Some(1)).with_byte_changes(edits);
            assert_eq!(bridge.reference_exit(head), Some(head + 4), "{rewritten}");
        }
    }

    #[test]
    fn a_replaced_paragraph_cannot_supply_its_old_reference_label() {
        let prefix = "上文\n\n".repeat(2400);
        let old = "[茶][x]";
        let original = format!("{prefix}{old} 后\n\n[x]: /tea");
        let parsed = markdown::parse(&original);
        for rewritten in [
            "[茶][y]",
            "`[茶][x]`",
            "```md\n[茶][x]",
            "[茶][x]\n\n[x]: /other",
        ] {
            let current = format!("{prefix}{rewritten} 后\n\n[x]: /tea");
            let rope = Rope::from_str(&current);
            let head = rope.byte_to_char(current.find("][").unwrap());
            let bridge = SourceBridge::new(&rope, &parsed, 2, Some(1)).with_byte_changes(vec![(
                prefix.len(),
                old.len(),
                rewritten.len(),
            )]);
            assert_eq!(bridge.reference_exit(head), None, "{rewritten}");
        }
    }

    #[test]
    fn a_collapsed_reference_exit_uses_the_display_label() {
        for (body, before, after) in [
            ("[茶][] 后", "[茶", "[茶][]"),
            ("[tea][][] 后", "[tea", "[tea][]"),
            ("[茶][Name][] 后", "[茶", "[茶][Name]"),
        ] {
            let text = format!("{body}\n\n[茶]: /url\n[tea]: /url\n[Name]: /url");
            let parsed = markdown::parse(&text);
            let rope = Rope::from_str(&text);
            let bridge = SourceBridge::current(&rope, &parsed);
            let head = before.chars().count();
            assert_eq!(
                bridge.reference_exit(head),
                Some(after.chars().count()),
                "{body}"
            );
            assert_eq!(bridge.reference_exit(head + 1), None);
        }
    }

    #[test]
    fn reference_exits_check_the_current_definition_before_using_the_old_index() {
        for count in [1, 2400] {
            let prefix = "上文\n\n".repeat(count);
            let body = format!("{prefix}[茶][Name] 后\n\n");
            let initial = format!("{body}[Name]: /路径");
            let parsed = markdown::parse(&initial);
            let caret = prefix.chars().count() + 2;
            let insert = prefix.len() + "[茶".len();
            let next = initial.replacen("茶", "茶7好", 1);
            let rope = Rope::from_str(&next);
            let bridge = SourceBridge::new(&rope, &parsed, 3, Some(1))
                .with_byte_changes(vec![(insert, 0, 1), (insert + 1, 0, "好".len())]);
            assert_eq!(bridge.reference_exit(caret + 2), Some(caret + 9));

            // 原文长度、光标和语法窗口没变，只有后面的定义改了一个字母。
            let mixed = next.replace("[Name]:", "[Namo]:");
            let changed = Rope::from_str(&mixed);
            let both = SourceBridge::new(&changed, &parsed, 3, Some(1))
                .with_byte_changes(vec![(insert, 0, 4), (body.len() + 8, 1, 1)]);
            assert_eq!(both.reference_exit(caret + 2), None);

            let removed = initial.replace("[Name]:", "[Namo]:");
            let rope = Rope::from_str(&removed);
            let bridge = SourceBridge::new(&rope, &parsed, 2, Some(1)).with_byte_changes(vec![(
                body.len() + 4,
                1,
                1,
            )]);
            assert_eq!(bridge.reference_exit(caret), None);
            assert_eq!(
                SourceBridge::new(&rope, &parsed, 4, None).reference_exit(caret),
                None
            );
        }
    }

    #[test]
    fn a_caret_inside_the_last_marker_uses_its_empty_body() {
        for eol in ["\n", "\r\n"] {
            let prefix = format!("上文{eol}{eol}");
            for marker in ["- [ ]", "> - [x]", "1. [X]", "- ", "> "] {
                let text = format!("{prefix}{marker}");
                let parsed = markdown::parse(&text);
                let rope = Rope::from_str(&text);
                let src = SourceBridge::current(&rope, &parsed);
                let body = src.leaf_at(text.len()).unwrap();
                assert_eq!(body.range.start, prefix.len(), "{marker}");
                for at in prefix.len()..text.len() {
                    let inside = src.leaf_at(at).unwrap();
                    assert_eq!(inside.block, body.block, "{marker} at {at}: {inside:?}");
                    assert_eq!(inside.range, body.range, "{marker} at {at}");
                    if marker.ends_with(']') {
                        assert_eq!(inside.leaf, body.leaf, "{marker} at {at}");
                    }
                }
                let gap = src.leaf_at(prefix.len() - eol.len()).unwrap();
                assert_ne!(gap.block, body.block, "不能把上面的空行并入 {marker}");
            }
        }
    }

    #[test]
    fn a_trailing_empty_leaf_belongs_to_its_container_before_the_decorative_rule() {
        for tail in ["[^茶]: ", "- ", "> "] {
            let prefix = if tail.starts_with('[') {
                "甲[^茶]\n\n后文\n\n"
            } else {
                "甲[^茶]\n\n[^茶]: 说明\n\n"
            };
            let text = format!("{prefix}{tail}");
            let parsed = markdown::parse(&text);
            let rope = Rope::from_str(&text);
            let src = SourceBridge::current(&rope, &parsed);
            let leaf = src.leaf_at(text.len()).expect("文末空内容");
            assert!(leaf.kind.is_prose(), "{tail} {leaf:?}");
            assert_eq!(leaf.leaf, text.len()..text.len(), "{tail}");
            assert_eq!(leaf.range, prefix.len()..text.len(), "{tail}");
            assert!(
                matches!(
                    parsed.blocks[leaf.block],
                    markdown::Block::Footnote(..)
                        | markdown::Block::Quote(..)
                        | markdown::Block::List(..)
                ),
                "{tail}"
            );
        }
    }

    #[test]
    fn a_leading_blank_never_belongs_to_a_later_table_fence_or_rule() {
        for tail in [
            "---\n\n末",
            "~~~md\nx\n~~~",
            "| 甲 | 乙 |\n| --- | --- |\n| 左 | 右 |",
            "$$\n1\n$$",
            "> 引用",
            "- 普通项",
        ] {
            for eol in ["\n", "\r\n"] {
                let text = format!("\n\n{tail}").replace('\n', eol);
                let rope = Rope::from_str(&text);
                let parsed = markdown::parse(&text);
                let bridge = SourceBridge::current(&rope, &parsed);
                for at in [0, eol.len()] {
                    let leaf = bridge.command_leaf_at(at);
                    assert!(
                        leaf.as_ref().is_none_or(|l| l.kind.is_prose()),
                        "{text:?} {at} {leaf:?}"
                    );
                    assert_eq!(
                        crate::commands::heading_input_start_with_leaf(&rope, at, leaf.as_ref()),
                        Some(at),
                        "{text:?}"
                    );
                }
                let at = 2 * eol.len();
                if tail.starts_with('|') || tail.starts_with("~~~") || tail.starts_with("---") {
                    let leaf = bridge.command_leaf_at(at).unwrap();
                    assert!(
                        !leaf.kind.is_prose() && leaf.fresh,
                        "{text:?} {at} {leaf:?}"
                    );
                    assert_eq!(leaf.kind.is_table(), tail.starts_with('|'));
                }
            }
        }
    }

    #[test]
    fn only_a_verified_table_can_own_an_edit_while_parsing_is_behind() {
        for prefix in [String::new(), "开头\n\n".repeat(4_000)] {
            let text = format!("{prefix}| 甲 | 乙 |\n| --- | --- |\n| 左 | 右 |\n\n后");
            let parsed = markdown::parse(&text);
            let body = text.find('左').unwrap();
            let separator = text.find("---").unwrap();
            for (at, inserted, still_a_table) in [
                (body, "测", true),
                (prefix.len(), "测", false),
                (separator, "测", false),
                (body, "\n\n", false),
                (0, "```\n", false),
            ] {
                let mut changed = text.clone();
                changed.insert_str(at, inserted);
                let target = changed.find('左').unwrap();
                let rope = Rope::from_str(&changed);
                let bridge = SourceBridge::new(&rope, &parsed, 2, Some(1))
                    .with_byte_changes(vec![(at, 0, inserted.len())]);
                let current = markdown::parse(&changed);
                let reference = SourceBridge::current(&rope, &current)
                    .leaf_at(target)
                    .filter(|l| l.kind.is_table());
                assert_eq!(reference.is_some(), still_a_table, "{at} {inserted:?}");
                let checked = bridge.command_leaf_at(target).filter(|l| l.kind.is_table());
                assert_eq!(checked.map(|l| l.leaf), reference.map(|l| l.leaf));
            }
        }
    }

    #[test]
    fn retained_rule_requires_more_than_unchanged_dashes() {
        let check = |before: &str, remove: Range<usize>, insert: &str, ok: bool| {
            let mut after = before.to_owned();
            after.replace_range(remove.clone(), insert);
            let parsed = markdown::parse(before);
            let rope = Rope::from_str(&after);
            let marker = CharOffset(rope.byte_to_char(after.rfind("---").unwrap()));
            let old = ByteOffset::range(remove.clone());
            let new = ByteOffset::range(remove.start..remove.start + insert.len());
            let src = SourceBridge::new(&rope, &parsed, 2, Some(1));
            assert!(
                src.retained_rule_at(marker, old.clone(), new.clone())
                    .is_none()
            );
            let src = src.with_byte_changes(vec![(remove.start, remove.len(), insert.len())]);
            let target = src.retained_rule_at(marker, old, new);
            assert_eq!(
                target.is_some(),
                ok,
                "remove={remove:?} len={}",
                insert.len()
            );
            if ok {
                let full = markdown::parse(&after);
                let current = SourceBridge::new(&rope, &full, 2, Some(2));
                let (selection, layout) = target.unwrap();
                assert_eq!(Some(selection), current.top_level_rule_at(marker));
                assert_eq!(layout.0, before.find("\n\n").unwrap() + 2);
            }
        };
        check("A\n\n---\n\nB", 1..1, "中文🚀", true);
        check("A\n\n  ---\n\nB", 1..1, "x", true);
        check("A\n\n---\n\nB", 1..2, "", false); // Setext
        check("A\n\n---\n\nB", 0..1, "~~~", false);
        check("A\n\n---\n\nB", 0..1, "<script>", false);
        check("A\n\n---\n\nB", 0..1, "---", false); // front matter
        check("A\n\n---\n\nB", 3..3, "> ", false);
        check("A\n\n---\n\nB", 4..5, "-", false);
        check("A\n\n---\n\nB", 1..1, &"a".repeat(16_385), false);
        check("A\n\n    ---\n\nB", 1..1, "x", false);
    }

    #[test]
    fn scroll_pacing_source_lookup_only_visits_neighbors_and_reordered_tail() {
        let count = 200_000;
        let mut ranges: Vec<_> = (0..count).map(|i| 4 * i..4 * i + 4).collect();
        ranges.extend([5..8, 0..3]);
        for at in [0, 1, 4, 8, 400_000, 799_999, 800_000, 800_001] {
            let candidates: Vec<_> = source_candidates(&ranges, count, at..=at).collect();
            assert!(candidates.len() <= 4, "{at}");
            let expected: Vec<_> = (0..ranges.len())
                .filter(|&i| ranges[i].contains(&at) || ranges[i].end == at)
                .collect();
            assert_eq!(
                candidates
                    .into_iter()
                    .filter(|&i| ranges[i].contains(&at) || ranges[i].end == at)
                    .collect::<Vec<_>>(),
                expected
            );
        }
    }

    #[test]
    fn frame_hits_do_not_survive_touched_boundaries_or_a_reverted_replacement() {
        let seq = ChangeSeq::from_byte_changes(vec![(2, 0, 7), (15, 2, 2), (15, 2, 2)]);
        let b = ByteOffset::range;
        assert_eq!(seq.map_untouched(b(0..1)), Some(b(0..1)));
        assert_eq!(seq.map_untouched(b(2..2)), None);
        assert_eq!(seq.map_untouched(b(3..7)), Some(b(10..14)));
        assert_eq!(seq.map_untouched(b(8..8)), None);
        assert_eq!(seq.map_untouched(b(9..9)), None);
        assert_eq!(seq.map_untouched(b(10..10)), None);
        assert_eq!(seq.map_untouched(b(11..11)), Some(b(18..18)));
        assert!(seq.was_untouched(b(10..14)));
        assert!(!seq.was_untouched(b(1..11)));
        assert!(!seq.was_untouched(b(10..19)));
        let deleted = ChangeSeq::from_byte_changes(vec![(2, 4, 0)]);
        assert!(!deleted.was_untouched(b(2..2)));
        assert_eq!(deleted.map_untouched(b(7..7)), Some(b(3..3)));
    }

    #[test]
    fn a_body_anchor_must_belong_to_the_unchanged_suffix() {
        let chars = ChangeMap::single(CharOffset(2), 1, 4);
        assert_eq!(chars.map_suffix(CharOffset(1)), None);
        assert_eq!(chars.map_suffix(CharOffset(2)), None);
        assert_eq!(chars.map_suffix(CharOffset(3)), Some(CharOffset(6)));
        let bytes = ChangeMap::single(ByteOffset(2), 3, 0);
        assert_eq!(bytes.map_suffix(ByteOffset(4)), None);
        assert_eq!(bytes.map_suffix(ByteOffset(5)), Some(ByteOffset(2)));
        let add = ChangeMap::single(ByteOffset(0), 0, 6);
        assert_eq!(add.map_suffix(ByteOffset(0)), Some(ByteOffset(6)));
        assert!(add.map_untouched(ByteOffset::range(0..3)).is_none());
    }

    #[test]
    fn change_map_tracks_insert_delete_and_replace_positions() {
        // 在偏移 5 处插入 3 个单位。
        let ins = ChangeMap::single(ByteOffset(5), 0, 3);
        assert_eq!(ins.map_pos(ByteOffset(4), Assoc::Before), ByteOffset(4));
        assert_eq!(ins.map_pos(ByteOffset(5), Assoc::Before), ByteOffset(5));
        assert_eq!(ins.map_pos(ByteOffset(5), Assoc::After), ByteOffset(8));
        assert_eq!(ins.map_pos(ByteOffset(6), Assoc::Before), ByteOffset(9));

        // 紧贴装饰区间的两侧输入不会把新字吸进装饰区间。
        assert_eq!(
            ins.map_range(ByteOffset(5)..ByteOffset(10)),
            ByteOffset(8)..ByteOffset(13)
        );
        assert_eq!(
            ins.map_range(ByteOffset(0)..ByteOffset(5)),
            ByteOffset(0)..ByteOffset(5)
        );
        // 块范围允许在边界向外扩展。
        assert_eq!(
            ins.map_block_range(ByteOffset(5)..ByteOffset(10)),
            ByteOffset(5)..ByteOffset(13)
        );
        assert_eq!(
            ins.map_block_range(ByteOffset(0)..ByteOffset(5)),
            ByteOffset(0)..ByteOffset(8)
        );

        // 删除区间 4..8 替换为 2 个单位（4..6）。
        let rep = ChangeMap::single(ByteOffset(4), 4, 2);
        assert_eq!(rep.map_pos(ByteOffset(3), Assoc::After), ByteOffset(3));
        assert_eq!(rep.map_pos(ByteOffset(4), Assoc::After), ByteOffset(4));
        assert_eq!(rep.map_pos(ByteOffset(6), Assoc::Before), ByteOffset(4));
        assert_eq!(rep.map_pos(ByteOffset(6), Assoc::After), ByteOffset(6));
        assert_eq!(rep.map_pos(ByteOffset(8), Assoc::Before), ByteOffset(6));
        assert_eq!(rep.map_pos(ByteOffset(10), Assoc::Before), ByteOffset(8));
        assert_eq!(rep.len_delta(), -2);
    }

    #[test]
    fn coordinate_bridge_handles_multibyte_utf8_and_clamping() {
        let text = "你好🚀world\n第二行";
        let rope = Rope::from_str(text);
        let parsed = markdown::parse(text);
        let src = SourceBridge::new(&rope, &parsed, 1, Some(1));

        // 「你」占 3 字节，「好」占 3 字节，「🚀」占 4 字节。
        assert_eq!(src.char_to_byte(CharOffset(0)), ByteOffset(0));
        assert_eq!(src.char_to_byte(CharOffset(1)), ByteOffset(3));
        assert_eq!(src.char_to_byte(CharOffset(2)), ByteOffset(6));
        assert_eq!(src.char_to_byte(CharOffset(3)), ByteOffset(10));
        assert_eq!(src.char_to_byte(CharOffset(999)), ByteOffset(text.len()));

        // 落在多字节字符中间的字节偏移会自动对齐到合法字符边界，不会 panic。
        assert_eq!(src.snap_byte(1), 0);
        assert_eq!(src.snap_byte(7), 6);
        assert_eq!(src.snap_byte(999), text.len());
        assert_eq!(src.byte_to_char(ByteOffset(10)), CharOffset(3));
    }

    #[test]
    fn leaf_at_shifts_ranges_when_typing_ahead_of_parse() {
        let old = "第一段文字\n\n第二段";
        let parsed = markdown::parse(old);
        // 模拟用户在后台解析回来前在第一段末尾继续输入了 2 个汉字（6 字节）。
        let typed = "第一段文字追加\n\n第二段";
        let rope = Rope::from_str(typed);
        let src = SourceBridge::new(&rope, &parsed, 2, Some(1));

        assert!(!src.is_fresh());
        assert_eq!(src.prose_at(0), None);
        assert_eq!(src.hidden_prefix_chars(0), 0);

        let caret = "第一段文字追加".len();
        let leaf = src.leaf_at(caret).expect("应定位到正在输入的第一段");
        assert!(leaf.kind.is_prose());
        assert!(!leaf.kind.is_table());
        assert_eq!(leaf.revision, 2);
        assert!(leaf.leaf.end >= caret);
        assert!(typed.is_char_boundary(leaf.leaf.start));
        assert!(typed.is_char_boundary(leaf.leaf.end));
    }

    #[test]
    fn navigation_window_requires_current_parse_for_list_continuations_only() {
        for eol in ["\n", "\r\n"] {
            let first = "> 10. 准备";
            let second = ">       说明";
            let text = format!("{first}{eol}>{eol}{second}");
            let rope = Rope::from_str(&text);
            let parsed = markdown::parse(&text);
            let at = rope.line_to_byte(2);
            for (revision, continuation) in [(1, Some(6)), (2, None)] {
                let src = SourceBridge::new(&rope, &parsed, revision, Some(1));
                // 本行的标记可直接读，续段只能由当前解析确认，额外两个空格属于正文。
                assert_eq!(src.list_body_start(0, first), Some(6));
                assert_eq!(src.list_body_start(at, second), continuation);
            }
        }
    }

    #[test]
    fn navigation_window_ignores_later_edits_when_locating_a_list_prefix() {
        let before = "前文\n\n- 项目\n\n后文";
        let parsed = markdown::parse(before);
        let rope = Rope::from_str(&format!("{before}新增"));
        let bridge = SourceBridge::new(&rope, &parsed, 2, Some(1)).with_byte_changes(vec![(
            before.len(),
            0,
            "新增".len(),
        )]);
        let at = before.find("- ").unwrap();
        let leaf = bridge.leaf_at(at).unwrap();
        assert_eq!(leaf.range.start, at);
        assert_eq!(leaf.leaf.start, at);
    }

    #[test]
    fn navigation_window_tracks_edits_on_both_sides_of_the_caret() {
        let before = "首段\n\n~~~md\n示例\n~~~\n\n正文\n\n末段";
        let parsed = markdown::parse(before);
        let text = "首段甲\n\n~~~md\n示例\n~~~\n\n🚀正文\n\n末段乙";
        let rope = Rope::from_str(text);
        let at = text.find('🚀').unwrap();
        let bridge = SourceBridge::new(&rope, &parsed, 4, Some(1)).with_byte_changes(vec![
            ("首段".len(), 0, "甲".len()),
            (at, 0, "🚀".len()),
            (text.len() - "乙".len(), 0, "乙".len()),
        ]);
        let leaf = bridge.leaf_at(at).unwrap();
        assert!(leaf.kind.is_prose());
        assert_eq!(leaf.leaf.start, at);
        assert!(
            !bridge
                .leaf_at(text.find("示例").unwrap())
                .unwrap()
                .kind
                .is_prose()
        );
        let (start, slice, local) = bridge.navigation_window(&leaf).unwrap();
        assert_eq!(start, text.find("~~~").unwrap());
        assert_eq!(slice.to_string(), text[start..]);
        assert_eq!(local, markdown::parse(&text[start..]));
    }

    #[test]
    fn navigation_window_keeps_the_current_image_next_to_large_blocks() {
        let long = "字".repeat(6000);
        for old in [
            format!("{long}\n\n正文 ![图](a.png)"),
            format!("正文 ![图](a.png)\n\n{long}"),
        ] {
            let parsed = markdown::parse(&old);
            let text = old.replace("正文", "正文中");
            let rope = Rope::from_str(&text);
            let at = text.find('!').unwrap();
            let bridge = SourceBridge::new(&rope, &parsed, 2, Some(1)).with_byte_changes(vec![(
                text.find('中').unwrap(),
                0,
                "中".len(),
            )]);
            let leaf = bridge.leaf_at(at).unwrap();
            assert_eq!(
                bridge.image_range_at(&leaf, at),
                Some(at..at + "![图](a.png)".len())
            );
        }
    }

    #[test]
    fn navigation_window_stays_local_in_a_long_document() {
        let prefix = "正文\n\n".repeat(5000);
        let old = format!("{prefix}最后一段 ![图](a.png)");
        let parsed = markdown::parse(&old);
        let text = old.replace("最后", "最后新增");
        let rope = Rope::from_str(&text);
        let bridge = SourceBridge::new(&rope, &parsed, 2, Some(1));
        let at = text.find('!').unwrap();
        let leaf = bridge.leaf_at(at).unwrap();
        let (_, slice, _) = bridge.navigation_window(&leaf).unwrap();
        assert!(slice.len_bytes() < 128);
        assert_eq!(
            &text[bridge.image_range_at(&leaf, at).unwrap()],
            "![图](a.png)"
        );
    }

    #[test]
    fn sentence_range_handles_cjk_english_decimals_urls_and_multiline_paragraphs() {
        let text = "第一句：Pi≈3.14。第二句访问 https://plinth.dev/docs！\nThird line? Wait \"really?\" Yes.\n\nNext paragraph.";
        let rope = Rope::from_str(text);

        let at_pi = text.find("3.14").unwrap();
        let s1 = sentence_byte_range(&rope, at_pi);
        assert_eq!(&text[s1], "第一句：Pi≈3.14。");

        let at_url = text.find("plinth.dev").unwrap();
        let s2 = sentence_byte_range(&rope, at_url);
        assert_eq!(&text[s2], "第二句访问 https://plinth.dev/docs！");

        let at_third = text.find("Third").unwrap();
        let s3 = sentence_byte_range(&rope, at_third);
        assert_eq!(&text[s3], "Third line?");

        let at_really = text.find("really").unwrap();
        let s4 = sentence_byte_range(&rope, at_really);
        assert_eq!(&text[s4], "Wait \"really?\"");

        let at_next = text.find("Next").unwrap();
        let s5 = sentence_char_range(&rope, rope.byte_to_char(at_next));
        assert_eq!(rope.slice(s5).to_string(), "Next paragraph.");
    }
}

#[test]
fn source_focus_keeps_abbreviations_inside_sentences() {
    for text in [
        "Use e.g. v0.1.0-beta.3 here.",
        "Try i.e. this.",
        "Dr. Lee wrote it.",
    ] {
        let r = Rope::from_str(text);
        assert_eq!(sentence_byte_range(&r, 1), 0..text.len());
    }
}
