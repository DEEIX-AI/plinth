//! 块间与文末可编辑空行槽位的几何存储、命中测试、光标与选区投影。

mod continuations;
pub(super) use continuations::Continuations;

use std::ops::Range;
use std::sync::Arc;

use plinth_markdown::{BlankRows, Markdown};
use plinth_render::Rect;
use plinth_typeset::{BlockGap, ParagraphGap};

use super::types::{Point, line_box};

/// What owns a [`BlankGap`] in the laid-out document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GapOwner {
    BeforeBlock(usize),
    BetweenItems(usize),
    WithinItem(usize),
    AfterText(usize),
    Trailing,
}

/// 第一处换行在填字时属于前段、续行，或独立正文。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FirstLine {
    Joined,
    Continuation,
    Paragraph,
}

impl FirstLine {
    /// 文首的一行空白可直接写入。块间同样的空白默认只作分隔，
    /// 除非刚生成了新段首。初排和局部更新必须同时看位置和归属。
    pub(super) fn before_block(
        md: &Markdown,
        block: usize,
        rope: Option<&ropey::Rope>,
        offsets: &[usize],
        paragraphs: &[usize],
    ) -> Option<Self> {
        if offsets.len() <= 1 {
            return None;
        }
        let starts_row = block == 0 || paragraphs.binary_search(&offsets[0]).is_ok();
        if !starts_row && offsets.len() == 2 {
            return None;
        }
        Some(Self::for_gap(
            md,
            GapOwner::BeforeBlock(block),
            rope,
            offsets,
            starts_row,
        ))
    }

    pub(super) fn for_gap(
        md: &Markdown,
        owner: GapOwner,
        rope: Option<&ropey::Rope>,
        offsets: &[usize],
        marked: bool,
    ) -> Self {
        use plinth_markdown::Block;
        let previous = match owner {
            GapOwner::BeforeBlock(i) => i.checked_sub(1),
            GapOwner::BetweenItems(_) | GapOwner::WithinItem(_) => return Self::Paragraph,
            GapOwner::AfterText(_) => return Self::Continuation,
            GapOwner::Trailing => md
                .ranges
                .iter()
                .enumerate()
                .filter(|(_, r)| !r.is_empty())
                .max_by_key(|(_, r)| r.end)
                .map(|(i, _)| i),
        }
        .and_then(|i| md.blocks.get(i));
        // 已登记的段内续行由所属叶子排版。这里仅处理未登记的分隔行和独立空段。
        if marked || !matches!(previous, Some(Block::Paragraph(_))) {
            return Self::Paragraph;
        }
        let hard = rope
            .filter(|r| offsets[0] <= r.len_bytes())
            .is_some_and(|r| {
                plinth_markdown::line_prefix::follows_hard_break(r.bytes_at(offsets[0]).reversed())
            });
        if hard || md.parse_options.preserve_line_breaks {
            Self::Continuation
        } else {
            Self::Joined
        }
    }
}

/// 相邻的源码分隔行整体折叠。快速按键不依赖上一帧是否已经画出。
pub(crate) fn blank_separator_at(
    md: &Markdown,
    rope: &ropey::Rope,
    source: usize,
    paragraphs: &[usize],
) -> Option<Range<usize>> {
    let blank = &md.blank_rows;
    let blocks = md.ranges.get(..blank.before_len())?;
    let next = blocks.partition_point(|r| r.start <= source);
    if blocks.is_empty() {
        if source == 0 || source >= rope.len_bytes() || !md.blocks.is_empty() {
            return None;
        }
        let k = paragraphs.partition_point(|&p| p <= source);
        let prev = k.checked_sub(1).map_or(0, |i| paragraphs[i]);
        let left = rope
            .get_line(rope.byte_to_line(prev))
            .map(|line| prev + line.len_bytes())?;
        return (source >= left)
            .then(|| left..paragraphs.get(k).copied().unwrap_or(rope.len_bytes()));
    }
    let offsets = blank.in_block_at(source).unwrap_or_else(|| {
        &blank.offsets()[if next == blocks.len() {
            blank.after()
        } else {
            blank.before(next)
        }]
    });
    let (&end, starts) = offsets.split_last()?;
    let end = end.min(rope.len_bytes());
    if source >= end || source < *starts.first()? {
        return None;
    }
    let i = starts.partition_point(|&s| s <= source) - 1;
    let row = starts[i];
    let k = paragraphs.partition_point(|&p| p < row);
    if row == 0 || paragraphs.get(k) == Some(&row) {
        return None;
    }
    // 完整跨过分隔符，但保留两侧可编辑的段首。
    let left = k
        .checked_sub(1)
        .and_then(|j| starts.binary_search(&paragraphs[j]).ok())
        .map_or(
            if starts[0] == 0 {
                offsets[1]
            } else {
                starts[0]
            },
            |j| offsets[j + 1],
        );
    let right = paragraphs.get(k).map_or(end, |&p| p.min(end));
    Some(left..right)
}

/// 初次排版和增量复用都需要扣除换行符。跨度相同的 CRLF 和“空格 + LF”
/// 不能混用。连续读取相邻行时复用当前 Rope 片段，避免每行多次遍历原文树。
struct RowColumns<'a> {
    rope: Option<&'a ropey::Rope>,
    chunk: &'a str,
    base: usize,
}

impl<'a> RowColumns<'a> {
    fn new(rope: Option<&'a ropey::Rope>) -> Self {
        Self {
            rope,
            chunk: "",
            base: 0,
        }
    }

    fn at(&mut self, start: usize, next: usize) -> usize {
        let Some(rope) = self.rope else {
            return 0;
        };
        // 文末边界 EOF + 1 是索引哨兵，不属于原文。
        let end = next.min(rope.len_bytes());
        if start >= end {
            return 0;
        }
        if start < self.base || start >= self.base + self.chunk.len() {
            (self.chunk, self.base, _, _) = rope.chunk_at_byte(start);
        }
        if let Some(text) = self.chunk.get(start - self.base..end - self.base) {
            return text.trim_end_matches(['\r', '\n']).len();
        }
        // 很长的缩进可能横跨多个片段。旧解析指向多字节字符内部时也走保护路径。
        let slice = rope.byte_slice(crate::mapping::snap_byte_range(rope, start..end));
        let mut len = slice.len_bytes();
        while len > 0 && matches!(slice.byte(len - 1), b'\r' | b'\n') {
            len -= 1;
        }
        len
    }
}

struct BlankRow {
    /// 光标中心相对于空行组顶部的距离。命中、选区和方向键使用同一个中心。
    center: f32,
    /// 换行符之前的水平空白字节数。
    cols: usize,
    /// 列表续段的结构前缀字节数及其排版后的正文起点。
    list: Option<(usize, f32)>,
}

/// 一段连续可编辑空行及其真实源码偏移。
pub(super) struct BlankGap {
    top: f32,
    height: f32,
    indent_x: f32,
    offsets: Range<usize>,
    rows: Vec<BlankRow>,
    // 完整源码索引保留给恢复选区和输入，只有可见行参与点击和方向键导航。
    stops: Vec<usize>,
    first: FirstLine,
    /// Owning block/edge for this gap.
    owner: GapOwner,
}

/// 所有容器共用正文的基线和首行缩进。只有编辑事务登记的段首占用行框。
pub(super) struct ParagraphRows<'a> {
    pub rope: Option<&'a ropey::Rope>,
    pub paragraphs: &'a [usize],
    pub indent: f32,
    pub center: f32,
}

/// 只扫描一次列表空白。在普通文档、阅读模式和没有新增段首时不遍历列表。
fn marked_gaps<'a>(
    blank: &'a BlankRows,
    paragraphs: &'a [usize],
    continuations: &'a Continuations,
) -> impl Iterator<Item = (usize, usize, Range<usize>)> + 'a {
    let mut cursor = 0;
    blank
        .list_gaps()
        .take_while(move |_| !paragraphs.is_empty())
        .filter_map(move |(i, at, range)| {
            let range = continuations.remaining(blank.in_offsets(), range);
            (range.len() > 1).then_some((i, at, range))
        })
        .filter(move |(_, _, range)| {
            let offsets = &blank.in_offsets()[range.clone()];
            cursor += paragraphs[cursor..].partition_point(|&p| p < offsets[0]);
            paragraphs
                .get(cursor)
                .is_some_and(|&at| at < offsets[offsets.len() - 1])
        })
}

impl ParagraphRows<'_> {
    /// 统一收集块内可写行。排版时容器负责给出行框原点，不用源码空格估计列表缩进。
    pub(super) fn block_rows<'a>(
        &'a self,
        md: &'a Markdown,
        gap: ParagraphGap,
        enabled: bool,
        continuations: &'a Continuations,
    ) -> impl FnMut(usize, usize) -> (Vec<BlockGap>, Vec<BlankGap>) + 'a {
        let blank = &md.blank_rows;
        let mut marked = marked_gaps(
            blank,
            if enabled { self.paragraphs } else { &[] },
            continuations,
        )
        .peekable();
        let mut runs = continuations.runs.iter().peekable();
        move |block, start| {
            if marked.peek().is_none() && runs.peek().is_none() {
                return (Vec::new(), Vec::new());
            }
            let mut groups = Vec::new();
            while let Some((i, at, range)) = marked.next_if(|&(i, _, _)| i <= block) {
                if i == block {
                    let owner = if blank.contains_in_block(blank.in_offsets()[range.start]) {
                        GapOwner::BetweenItems(i)
                    } else {
                        GapOwner::WithinItem(i)
                    };
                    let group =
                        self.measure(range, blank.in_offsets(), owner, gap, FirstLine::Paragraph);
                    groups.push((BlockGap::before_item(at - start, group.height), group));
                }
            }
            while let Some(run) = runs.next_if(|run| run.block <= block) {
                if run.block == block {
                    let group = self.measure(
                        run.rows.clone(),
                        &continuations.offsets,
                        GapOwner::AfterText(block),
                        gap.within_paragraph(),
                        FirstLine::Continuation,
                    );
                    let shared = if run.join && run.adjacent_block {
                        gap.within_paragraph().row_bottom(0)
                    } else {
                        0.
                    };
                    let slot = BlockGap::after_text(
                        run.leaf.clone(),
                        run.next_end,
                        run.join,
                        group.height - shared,
                    );
                    groups.push((slot, group));
                }
            }
            groups.sort_unstable_by_key(|(slot, _)| slot.source());
            groups.into_iter().unzip()
        }
    }

    pub(super) fn measure(
        &self,
        offsets: Range<usize>,
        all: &[usize],
        owner: GapOwner,
        gap: ParagraphGap,
        first: FirstLine,
    ) -> BlankGap {
        let starts = &all[offsets.clone()];
        let mut columns = RowColumns::new(self.rope);
        let mut rows = Vec::with_capacity(starts.len() - 1);
        let mut stops = Vec::new();
        let mut marked = self.paragraphs.partition_point(|&at| at < starts[0]);
        for (i, pair) in starts.windows(2).enumerate() {
            let (start, next) = (pair[0], pair[1]);
            let cols = columns.at(start, next);
            let top = if i == 0 && first != FirstLine::Paragraph {
                0.0
            } else {
                gap.row_top(stops.len())
            };
            rows.push(BlankRow {
                cols,
                list: None,
                center: top + self.center,
            });
            while self.paragraphs.get(marked).is_some_and(|&at| at < start) {
                marked += 1;
            }
            if start == 0 || self.paragraphs.get(marked) == Some(&start) {
                stops.push(i);
            }
        }
        let visible = stops.len();
        let height = match owner {
            GapOwner::Trailing if visible > 0 => gap.row_bottom(visible - 1),
            GapOwner::Trailing if starts.len() == 2 && first == FirstLine::Joined => 0.0,
            GapOwner::Trailing if starts.len() == 2 && first == FirstLine::Continuation => {
                gap.row_bottom(0) - gap.row_top(0)
            }
            GapOwner::Trailing => gap.row_bottom(0),
            _ => gap.height(visible),
        };
        BlankGap {
            top: 0.0,
            height,
            indent_x: self.indent,
            offsets,
            rows,
            stops,
            first,
            owner,
        }
    }
}

impl BlankGap {
    /// 不能只比较可见段首。折叠行依然可能通过原文定位或扩选访问。
    fn same_columns(&self, columns: &mut RowColumns, offsets: &[usize]) -> bool {
        offsets.len() == self.rows.len() + 1
            && self.rows.iter().zip(offsets.windows(2)).all(|(row, pair)| {
                // 单字节跨度只能是换行或文末哨兵。常见的 LF 空行不再查询 Rope。
                if pair[1] == pair[0] + 1 {
                    row.cols == 0
                } else {
                    row.cols == columns.at(pair[0], pair[1])
                }
            })
    }

    fn bottom(&self) -> f32 {
        self.top + self.height
    }

    pub(super) fn set_origin(&mut self, x: f32) {
        if matches!(self.owner, GapOwner::AfterText(_) | GapOwner::WithinItem(_)) {
            self.indent_x = x;
        }
    }

    fn column_width(&self, space: f32) -> f32 {
        if matches!(self.owner, GapOwner::AfterText(_)) {
            0.
        } else {
            space
        }
    }

    fn row_indent_x(&self, row: usize) -> f32 {
        if let Some((_, x)) = self.rows[row].list {
            x
        } else if matches!(self.owner, GapOwner::AfterText(_)) {
            self.indent_x
        } else if row == 0 && self.first != FirstLine::Paragraph {
            0.0
        } else {
            self.indent_x
        }
    }

    fn x_at(&self, row: usize, col: usize, space: f32) -> f32 {
        let prefix = self.rows[row].list.map_or(0, |(bytes, _)| bytes);
        self.row_indent_x(row) + col.saturating_sub(prefix) as f32 * self.column_width(space)
    }

    /// 相邻两行的命中边界取两个光标中心的中点。
    fn boundary(&self, index: usize) -> f32 {
        if index == 0 {
            self.top
        } else if index == self.stops.len() {
            self.bottom()
        } else {
            self.top
                + (self.rows[self.stops[index - 1]].center + self.rows[self.stops[index]].center)
                    * 0.5
        }
    }

    fn row_at(&self, y: f32) -> usize {
        let next = self
            .stops
            .partition_point(|&i| self.top + self.rows[i].center <= y);
        if next > 0 && (next == self.stops.len() || y < self.boundary(next)) {
            next - 1
        } else {
            next
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct HitRow {
    start: usize,
    cols: usize,
    prefix: usize,
    indent: f32,
    space: f32,
    shared: bool,
}

pub(super) trait BlankHits {
    fn hit_at(&self, y: f32) -> Option<HitRow>;

    fn hit(&self, x: f32, y: f32) -> Option<usize> {
        let row = self.hit_at(y)?;
        if row.shared {
            return Some(row.start + row.cols);
        }
        let col = if row.cols != 0 && x > row.indent {
            (((x - row.indent) / row.space).round() as usize).min(row.cols)
        } else {
            0
        };
        Some(row.start + (row.prefix + col).min(row.cols))
    }

    /// 合并软换行时，后文的首字与空续行共享行框。首字左侧应落在可写前缀之后。
    fn shared_start(&self, x: f32, y: f32) -> Option<usize> {
        let row = self.hit_at(y)?;
        (row.shared && (row.indent - x).abs() <= 0.5).then_some(row.start + row.cols)
    }
}

impl BlankHits for BlankGaps {
    fn hit_at(&self, y: f32) -> Option<HitRow> {
        let i = self
            .gaps
            .partition_point(|gap| gap.top <= y)
            .checked_sub(1)?;
        let gap = &self.gaps[i];
        if y >= gap.bottom() {
            return None;
        }
        self.hit_row(gap, gap.row_at(y))
    }
}

pub(super) struct VisibleBlanks(Vec<(Range<f32>, HitRow)>);

impl BlankHits for VisibleBlanks {
    fn hit_at(&self, y: f32) -> Option<HitRow> {
        let i = self
            .0
            .partition_point(|(band, _)| band.start <= y)
            .checked_sub(1)?;
        let (band, row) = &self.0[i];
        band.contains(&y).then_some(*row)
    }
}

/// 整篇排版文档中全部可编辑空行槽位的集合与坐标查询器。
pub(super) struct BlankGaps {
    gaps: Vec<BlankGap>,
    offsets: Arc<[usize]>,
    in_offsets: Arc<[usize]>,
    space_width: f32,
    pub(super) continuations: Continuations,
}

impl BlankGaps {
    /// 使用解析得到的空行偏移表与空格宽度构造空的空行槽集合。
    pub(super) fn new(offsets: Arc<[usize]>, in_offsets: Arc<[usize]>, space_width: f32) -> Self {
        Self {
            gaps: Vec::new(),
            offsets,
            in_offsets,
            space_width,
            continuations: Continuations::default(),
        }
    }

    fn slice_for(&self, gap: &BlankGap) -> &[usize] {
        match gap.owner {
            GapOwner::BetweenItems(_) | GapOwner::WithinItem(_) => {
                &self.in_offsets[gap.offsets.clone()]
            }
            GapOwner::AfterText(_) => &self.continuations.offsets[gap.offsets.clone()],
            _ => &self.offsets[gap.offsets.clone()],
        }
    }

    /// 行框确定后只平移整组位置。列表的顶边由所在容器提供。
    pub(super) fn place(&mut self, mut gap: BlankGap, top: f32) -> f32 {
        gap.top = top;
        let height = gap.height;
        self.gaps.push(gap);
        height
    }

    /// 只处理会话创建的缩进段首。段内换行已有排版原点，普通空白仍逐列测量。
    pub(super) fn align_list_rows(
        &mut self,
        md: &Markdown,
        rope: &ropey::Rope,
        cx: &mut plinth_typeset::Cx<'_, '_>,
    ) {
        for gap in &mut self.gaps {
            let offsets = match gap.owner {
                GapOwner::AfterText(_) => continue,
                GapOwner::BetweenItems(_) | GapOwner::WithinItem(_) => &self.in_offsets,
                _ => &self.offsets,
            };
            for &i in &gap.stops {
                let row = &mut gap.rows[i];
                if row.cols == 0 {
                    continue;
                }
                let start = offsets[gap.offsets.start + i];
                let line = rope.byte_to_line(start);
                let current = rope.line(line);
                let current = std::borrow::Cow::<str>::from(current);
                row.list = crate::mapping::list_continuation_at(
                    md,
                    rope,
                    start,
                    &current,
                    |first, count| cx.list_indent(first, count),
                );
                // 项内空段随容器排版，原文只负责告诉我们应跳过几字节的结构前缀。
                if matches!(gap.owner, GapOwner::WithinItem(_))
                    && let Some((_, x)) = &mut row.list
                {
                    *x = gap.indent_x;
                }
            }
        }
    }

    /// 当前排版是否包含任意段内空续行。
    pub(super) fn has_continuations(&self) -> bool {
        !self.continuations.runs.is_empty()
    }

    /// 先校验空行偏移表长度与段内空续行集合是否一致，避免快路径在确认脏块前重复收集续行。
    pub(super) fn matches_continuations(
        &self,
        md: &Markdown,
        rope: Option<&ropey::Rope>,
        paragraphs: &[usize],
    ) -> bool {
        let blank = &md.blank_rows;
        blank.offsets().len() == self.offsets.len()
            && blank.in_offsets().len() == self.in_offsets.len()
            && self.continuations == Continuations::collect(md, rope, paragraphs)
    }

    /// 判断新解析的 `blank` 空行索引结构是否与当前空行槽完全一致，以决定能否走单块就地平移快路径。
    /// 调用前须先通过 [`Self::matches_continuations`]。
    pub(super) fn matches_layout(
        &self,
        md: &Markdown,
        rope: Option<&ropey::Rope>,
        paragraphs: &[usize],
        old_ranges: &[Range<usize>],
        dirty: &[usize],
    ) -> bool {
        let blank = &md.blank_rows;
        let mut columns = RowColumns::new(rope);
        let mut marked = marked_gaps(blank, paragraphs, &self.continuations);
        for gap in &self.gaps {
            let (all, expected) = match gap.owner {
                GapOwner::AfterText(_) => {
                    if !gap.same_columns(&mut columns, self.slice_for(gap)) {
                        return false;
                    }
                    continue;
                }
                GapOwner::BeforeBlock(b) => (
                    blank.offsets(),
                    self.continuations
                        .remaining(blank.offsets(), blank.before(b)),
                ),
                GapOwner::Trailing => (
                    blank.offsets(),
                    self.continuations.remaining(blank.offsets(), blank.after()),
                ),
                GapOwner::BetweenItems(b) | GapOwner::WithinItem(b) => {
                    let Some((i, _, range)) = marked.next() else {
                        return false;
                    };
                    if b != i {
                        return false;
                    }
                    (blank.in_offsets(), range)
                }
            };
            let parent = match gap.owner {
                GapOwner::BeforeBlock(i) => i.checked_sub(1),
                GapOwner::Trailing => blank.before_len().checked_sub(1),
                GapOwner::BetweenItems(i) | GapOwner::WithinItem(i) => Some(i),
                GapOwner::AfterText(_) => None,
            };
            // 列表标记或层级变化时需要重算空段的可见前缀。
            if gap.offsets != expected
                || (parent.is_some_and(|i| dirty.contains(&i))
                    && gap.rows.iter().any(|r| r.cols > 0))
            {
                return false;
            }
            // 行数相同的替换也可能移动段首。所有可写位置都吻合才能复用几何。
            let offsets = &all[expected];
            if !gap.same_columns(&mut columns, offsets) {
                return false;
            }
            let first = paragraphs.partition_point(|&p| p < offsets[0]);
            let end = paragraphs.partition_point(|&p| p < offsets[offsets.len() - 1]);
            // 修改前一行末尾的空格就可能切换续行与段首，空行数量不一定改变；仅前一块可能变化时重查原文。
            let check_first_line = match gap.owner {
                GapOwner::BeforeBlock(b) if b > 0 => {
                    let prev = b - 1;
                    dirty.contains(&prev)
                        || match (
                            old_ranges.get(prev),
                            md.ranges.get(prev),
                            self.offsets.get(gap.offsets.start),
                        ) {
                            (Some(old_r), Some(new_r), Some(&old_off)) => {
                                old_r.len() != new_r.len()
                                    || offsets[0].saturating_sub(new_r.start)
                                        != old_off.saturating_sub(old_r.start)
                            }
                            _ => true,
                        }
                }
                _ => true,
            };
            if check_first_line
                && FirstLine::for_gap(
                    md,
                    gap.owner,
                    rope,
                    offsets,
                    paragraphs.get(first) == Some(&offsets[0]),
                ) != gap.first
            {
                return false;
            }
            let implicit = (offsets[0] == 0).then_some(0);
            if !gap.stops.iter().map(|&i| offsets[i]).eq(implicit
                .into_iter()
                .chain(paragraphs[first..end].iter().copied()))
            {
                return false;
            }
        }
        marked.next().is_none()
    }

    /// 按已变更块的纵向位移同步平移其后的空行槽位。
    pub(super) fn shift_blocks(&mut self, block_shifts: &[(usize, f32)]) {
        for &(block, dy) in block_shifts {
            if dy.abs() > 0.0 {
                for gap in &mut self.gaps {
                    let after = match gap.owner {
                        GapOwner::BeforeBlock(b)
                        | GapOwner::BetweenItems(b)
                        | GapOwner::WithinItem(b)
                        | GapOwner::AfterText(b) => b > block,
                        GapOwner::Trailing => true,
                    };
                    if after {
                        gap.top += dy;
                    }
                }
            }
        }
    }

    /// 块级单步编辑完成后，按各块高度变化同步平移其后的空行槽，并更新最新解析的空行偏移表。
    pub(super) fn commit_edit(
        &mut self,
        block_shifts: &[(usize, f32)],
        offsets: Arc<[usize]>,
        in_offsets: Arc<[usize]>,
    ) {
        self.shift_blocks(block_shifts);
        self.offsets = offsets;
        self.in_offsets = in_offsets;
    }

    fn hit_row(&self, gap: &BlankGap, stop: usize) -> Option<HitRow> {
        let row = *gap.stops.get(stop)?;
        let (_, starts) = self.slice_for(gap).split_last()?;
        let info = &gap.rows[row];
        Some(HitRow {
            start: *starts.get(row)?,
            cols: info.cols,
            prefix: info.list.map_or(0, |(bytes, _)| bytes),
            indent: gap.row_indent_x(row),
            space: self.space_width,
            shared: matches!(gap.owner, GapOwner::AfterText(_)),
        })
    }

    /// Retain only the visible stops, including a partial row at either edge.
    /// A file with thousands of blank lines costs one entry per visible stop.
    pub(super) fn visible_hits(&self, band: Range<f32>) -> VisibleBlanks {
        let mut rows = Vec::new();
        let first = self.gaps.partition_point(|g| g.bottom() <= band.start);
        for gap in self.gaps[first..].iter().take_while(|g| g.top < band.end) {
            for i in gap.row_at(band.start)..gap.stops.len() {
                let top = gap.boundary(i);
                if top >= band.end {
                    break;
                }
                if let Some(row) = self.hit_row(gap, i) {
                    rows.push((top..gap.boundary(i + 1), row));
                }
            }
        }
        VisibleBlanks(rows)
    }

    fn locate(&self, source: usize) -> Option<(&BlankGap, usize, &[usize])> {
        let i = self
            .gaps
            .partition_point(|gap| self.slice_for(gap)[0] <= source)
            .checked_sub(1)?;
        let gap = &self.gaps[i];
        let (end, starts) = self.slice_for(gap).split_last()?;
        if source >= *end {
            return None;
        }
        let row = starts.partition_point(|&s| s <= source) - 1;
        Some((gap, row, starts))
    }

    /// 只在同一段正文的空白内移动，版面无需重建。
    pub(super) fn same_prose_gap(&self, from: usize, to: usize) -> bool {
        self.locate(from).is_some_and(|(gap, _, starts)| {
            gap.first != FirstLine::Paragraph
                && starts[0] <= to
                && to < self.slice_for(gap)[starts.len()]
        })
    }

    /// 已经占据高度的可写行中心。折叠的分隔换行不占额外行框。
    pub(super) fn visible_centers(&self, band: Range<f32>) -> impl Iterator<Item = f32> + '_ {
        let first = self.gaps.partition_point(|g| g.bottom() < band.start);
        self.gaps[first..]
            .iter()
            .take_while(move |g| g.top <= band.end)
            .flat_map(move |g| {
                let start = g
                    .stops
                    .partition_point(|&i| g.top + g.rows[i].center < band.start);
                g.stops[start..]
                    .iter()
                    .map(|&i| g.top + g.rows[i].center)
                    .take_while(move |&y| y <= band.end)
            })
    }

    /// 返回显式空行上原文偏移 `source` 对应的光标位置与高度。
    pub(super) fn point(&self, source: usize, base: f32, pad: f32) -> Option<Point> {
        let (gap, row, starts) = self.locate(source)?;
        if row == 0 && gap.first == FirstLine::Joined && gap.rows[row].cols == 0 {
            // 沿用前段末尾字形的真实位置。
            return None;
        }
        let col = source.saturating_sub(starts[row]).min(gap.rows[row].cols);
        let x = gap.x_at(row, col, self.space_width);
        let center = gap.top + gap.rows[row].center;
        let (_, body_height) = line_box(0.0, base);
        Some((x, pad + center - body_height * 0.5, body_height))
    }

    /// 若第 `block` 块与下一块之间存在可编辑空行槽，返回该空行槽的上边缘（相对内容顶部）。
    pub(super) fn top_after(&self, block: usize) -> Option<f32> {
        self.gaps
            .iter()
            .find(|gap| gap.owner == GapOwner::BeforeBlock(block + 1))
            .map(|gap| gap.top)
    }

    /// 若第 `block` 块上方存在可编辑空行槽，返回 `(槽高, 可见停靠行数)`。
    pub(super) fn gap_before_info(&self, block: usize) -> Option<(f32, usize)> {
        self.gaps
            .iter()
            .find(|gap| gap.owner == GapOwner::BeforeBlock(block))
            .map(|gap| (gap.height, gap.stops.len()))
    }

    /// 若文末存在可编辑空行槽，返回 `(槽高, 偏移数, 可见停靠行数, 首行属性)`。
    pub(super) fn trailing_gap_info(&self) -> Option<(f32, usize, usize, FirstLine)> {
        self.gaps
            .iter()
            .find(|gap| gap.owner == GapOwner::Trailing)
            .map(|gap| (gap.height, gap.offsets.len(), gap.stops.len(), gap.first))
    }

    /// 返回与原文选区 `from..to` 相交的空行高亮矩形（相对内容左上角，逻辑像素）。
    pub(super) fn selection_rects(
        &self,
        from: usize,
        to: usize,
        base: f32,
        width: f32,
    ) -> Vec<Rect> {
        if from >= to {
            return Vec::new();
        }
        let (_, body_height) = line_box(0.0, base);
        let mut rects = Vec::new();
        // 空行槽按原文排列。与定位光标相同，从可能覆盖 from 的那一段开始。
        let first = self
            .gaps
            .partition_point(|gap| self.slice_for(gap)[0] < from)
            .saturating_sub(1);
        for gap in &self.gaps[first..] {
            let slice = self.slice_for(gap);
            let Some((&end, starts)) = slice.split_last() else {
                continue;
            };
            if starts[0] >= to {
                break;
            }
            if end <= from {
                continue;
            }
            let start = gap.stops.partition_point(|&row| slice[row + 1] <= from);
            let end = gap.stops.partition_point(|&row| starts[row] < to);
            for stop in start..end {
                let row = gap.stops[stop];
                let row_start = starts[row];
                let cols = gap.rows[row].cols;
                let text_end = row_start + cols;
                let a = from.saturating_sub(row_start).min(cols);
                let b = to.saturating_sub(row_start).min(cols);
                let continues = to > text_end;
                let x0 = gap.x_at(row, a, self.space_width);
                let x1 = if continues {
                    width
                } else {
                    gap.x_at(row, b, self.space_width)
                };
                if x1 <= x0 {
                    continue;
                }
                let slot_top = gap.boundary(stop);
                let slot_height = gap.boundary(stop + 1) - slot_top;
                let single_row = from >= row_start && to <= text_end;
                let (y, h) = if single_row {
                    let h = body_height.min(slot_height);
                    let top = gap.top + gap.rows[row].center - h / 2.0;
                    (top.clamp(slot_top, slot_top + (slot_height - h)), h)
                } else {
                    (slot_top, slot_height)
                };
                rects.push(Rect::new(x0, y, x1 - x0, h));
            }
        }
        rects
    }

    /// 方向键按正文行高跨过较矮的空行时，先停在空行槽中心，避免直接跳过空行。
    pub(super) fn limit_step(&self, from: f32, target: f32, pad: f32) -> f32 {
        let y = from - pad;
        let down = target > from;
        // 按实际停靠点二分查找，普通段落不再逐个试探折叠的分隔行。
        let i = self.gaps.partition_point(|gap| gap.bottom() <= y);
        let adjacent = |gap: &BlankGap| {
            let stop = if y < gap.top {
                if !down {
                    return None;
                }
                0
            } else if y >= gap.bottom() {
                if down {
                    return None;
                }
                gap.stops.len().checked_sub(1)?
            } else if down {
                gap.row_at(y) + 1
            } else {
                gap.row_at(y).checked_sub(1)?
            };
            Some(pad + gap.top + gap.rows[*gap.stops.get(stop)?].center)
        };
        if down {
            self.gaps[i..]
                .iter()
                .find_map(adjacent)
                .map_or(target, |v| target.min(v))
        } else {
            self.gaps[..(i + 1).min(self.gaps.len())]
                .iter()
                .rev()
                .find_map(adjacent)
                .map_or(target, |v| target.max(v))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_blank_row_counts_and_byte_spans_can_hide_a_changed_column() {
        let old = ropey::Rope::from_str("甲\n\r\n\n乙");
        let new = ropey::Rope::from_str("甲\n \n\n乙");
        let shifted = ropey::Rope::from_str("甲乙\n\r\n\n丙");
        for (rope, cols) in [(&old, 0), (&new, 1)] {
            let rows = ParagraphRows {
                rope: Some(rope),
                paragraphs: &[],
                indent: 0.,
                center: 10.,
            };
            let gap = rows.measure(
                0..3,
                &[4, 6, 7],
                GapOwner::BeforeBlock(1),
                ParagraphGap::between(10., 0., 10., 36.),
                FirstLine::Paragraph,
            );
            assert!(gap.stops.is_empty());
            assert_eq!(gap.rows[0].cols, cols);
            assert_eq!(
                gap.same_columns(&mut RowColumns::new(Some(&old)), &[4, 6, 7]),
                cols == 0
            );
            assert_eq!(
                gap.same_columns(&mut RowColumns::new(Some(&new)), &[4, 6, 7]),
                cols == 1
            );
            assert_eq!(
                gap.same_columns(&mut RowColumns::new(Some(&shifted)), &[7, 9, 10]),
                cols == 0
            );
        }
        for (text, cols) in [("", 0), (" ", 1), ("\r\n", 0), (" \t\r\n", 2), ("  \r", 2)] {
            let rope = ropey::Rope::from_str(text);
            assert_eq!(RowColumns::new(Some(&rope)).at(0, text.len() + 1), cols);
        }
    }

    #[test]
    fn blank_widths_match_the_source_across_chunks_and_reverse_lookups() {
        let text = "甲\n \r\n\t\n> \n\r\n".repeat(300) + &" ".repeat(4096) + "\r\n   ";
        let rope = ropey::Rope::from_str(&text);
        let mut widths = RowColumns::new(Some(&rope));
        for i in (0..rope.len_lines()).chain((0..rope.len_lines()).rev()) {
            let start = rope.line_to_byte(i);
            let next = if i + 1 == rope.len_lines() {
                text.len() + 1
            } else {
                rope.line_to_byte(i + 1)
            };
            let expected = rope.line(i).to_string();
            assert_eq!(
                widths.at(start, next),
                expected.trim_end_matches(['\r', '\n']).len()
            );
        }
        // 老偏移落在“甲”内部，向前夹到字符边界，不越界。
        assert_eq!(widths.at(1, 4), 3);
        assert_eq!(widths.at(text.len() + 1, text.len() + 2), 0);
    }

    #[test]
    fn paragraph_gap_clicks_and_arrows_use_the_visible_caret_centers() {
        let offsets = Arc::from([10_usize, 11, 12, 13, 14, 15]);
        let mut gaps = BlankGaps::new(offsets, Arc::from([]), 8.0);
        let gap = ParagraphGap::between(10.0, 0.0, 10.0, 36.0);
        let rows = ParagraphRows {
            rope: None,
            paragraphs: &[11, 13],
            indent: 40.0,
            center: 18.5,
        };
        gaps.place(
            rows.measure(
                0..6,
                &gaps.offsets,
                GapOwner::BeforeBlock(1),
                gap,
                FirstLine::Continuation,
            ),
            100.0,
        );
        for source in [10, 12, 14] {
            assert_eq!(gaps.locate(source).unwrap().1, source - 10);
            assert!(!gaps.gaps[0].stops.contains(&(source - 10)));
        }
        for source in [11, 13] {
            let (x, y, h) = gaps.point(source, 20.0, 0.0).unwrap();
            assert_eq!(gaps.hit(x, y + h * 0.5), Some(source));
        }
        let (x, y, h) = gaps.point(11, 20.0, 0.0).unwrap();
        assert!((x - 40.0).abs() < 0.01);
        let middle = y + h * 0.5;
        assert!((middle - 128.5).abs() < 0.01);
        let down = gaps.limit_step(middle, middle + 60.0, 0.0);
        assert_eq!(gaps.hit(x, down), Some(13));
        assert!((gaps.limit_step(down, down - 60.0, 0.0) - middle).abs() < 0.01);
        let rects = gaps.selection_rects(11, 12, 20.0, 400.0);
        assert_eq!(rects.len(), 1);
        assert!(rects[0].y <= middle && middle < rects[0].bottom());
    }

    #[test]
    fn narrow_multi_row_gap_keeps_distinct_carets_and_never_traps_arrows() {
        let offsets: Arc<[usize]> = Arc::from([10_usize, 11, 12]);
        let mut gaps = BlankGaps::new(offsets, Arc::from([]), 8.0);
        // 两行空行总高 36px（每行 18px < body_height 24px），以前会导致两行光标被夹到同侧并锁死。
        let rows = ParagraphRows {
            rope: None,
            paragraphs: &[10, 11],
            indent: 0.0,
            center: 9.0,
        };
        gaps.place(
            rows.measure(
                0..3,
                &gaps.offsets,
                GapOwner::BeforeBlock(1),
                ParagraphGap::between(0., 0., 0., 18.),
                FirstLine::Paragraph,
            ),
            100.0,
        );
        let pad = 24.0;
        let (_, y0, h0) = gaps.point(10, 16.0, pad).unwrap();
        let (_, y1, h1) = gaps.point(11, 16.0, pad).unwrap();
        assert!((y1 - y0).abs() >= 0.5, "y0={y0}, y1={y1}");

        let c0 = y0 + h0 / 2.0;
        let c1 = y1 + h1 / 2.0;
        // 第 0 行向上不得被重新夹回第 0 行自身；第 1 行向下不得被重新夹回第 1 行自身。
        let up_from_0 = gaps.limit_step(c0, c0 - 24.0, pad);
        assert!(up_from_0 < pad + 100.0, "up_from_0={up_from_0}");
        let down_from_1 = gaps.limit_step(c1, c1 + 24.0, pad);
        assert!(down_from_1 > pad + 136.0, "down_from_1={down_from_1}");

        // 第 0 行向下先停到第 1 行中心；第 1 行向上先停到第 0 行中心。
        let down_from_0 = gaps.limit_step(c0, c0 + 24.0, pad);
        assert!((down_from_0 - (pad + 127.0)).abs() < 0.01);
        let up_from_1 = gaps.limit_step(c1, c1 - 24.0, pad);
        assert!((up_from_1 - (pad + 109.0)).abs() < 0.01);
    }

    #[test]
    fn list_exit_maps_only_the_visible_paragraph_to_clicks_arrows_and_selection() {
        let (_, body_h) = line_box(0.0, 16.0);
        for (offsets, at) in [(vec![10, 11], 10), (vec![10, 11, 12, 13], 11)] {
            let mut gaps = BlankGaps::new(Arc::from([]), offsets.into(), 8.0);
            let rows = ParagraphRows {
                rope: None,
                paragraphs: &[at],
                indent: 16.,
                center: 12.,
            };
            let measured = rows.measure(
                0..gaps.in_offsets.len(),
                &gaps.in_offsets,
                GapOwner::BetweenItems(0),
                ParagraphGap::between(8., 8., 8., 24.),
                FirstLine::Paragraph,
            );
            assert_eq!(measured.stops.len(), 1);
            assert_eq!(gaps.place(measured, 40.), 40.);
            let (x, y, h) = gaps.point(at, 16., 0.).unwrap();
            assert_eq!((x, y + h / 2., h), (16., 60., body_h));
            for y in [41., 60., 79.] {
                assert_eq!(gaps.hit(16., y), Some(at));
            }
            assert_eq!(gaps.limit_step(30., 90., 0.), 60.);
            assert_eq!(gaps.limit_step(90., 30., 0.), 60.);
            assert_eq!(gaps.selection_rects(10, 13, 16., 400.).len(), 1);
            assert!(gaps.selection_rects(10, at, 16., 400.).is_empty());
        }
    }
}
