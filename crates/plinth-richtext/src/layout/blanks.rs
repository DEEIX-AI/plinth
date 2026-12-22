//! 块间与文末可编辑空行槽位的几何存储、命中测试、光标与选区投影。

use std::ops::Range;
use std::sync::Arc;

use plinth_markdown::{BlankRows, Markdown};
use plinth_render::Rect;
use plinth_typeset::ParagraphGap;

use super::types::{Point, line_box};

/// What owns a [`BlankGap`] in the laid-out document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GapOwner {
    BeforeBlock(usize),
    InBlock(usize),
    Trailing,
}

/// 第一处换行在填字时属于前段、续行，或独立正文。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FirstLine {
    Joined,
    Continuation,
    Paragraph,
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
    let tail = next == blocks.len();
    let offsets = &blank.offsets()[if tail {
        blank.after()
    } else {
        blank.before(next)
    }];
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

struct BlankRow {
    /// 光标中心相对于空行组顶部的距离。命中、选区和方向键使用同一个中心。
    center: f32,
    /// 换行符之前的水平空白字节数。
    cols: usize,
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
    first: Option<FirstLine>,
    /// Owning block/edge for this gap.
    owner: GapOwner,
}

impl BlankGap {
    fn new(
        offsets: Range<usize>,
        all_offsets: &[usize],
        rope: Option<&ropey::Rope>,
        top: f32,
        height: f32,
        indent_x: f32,
        owner: GapOwner,
    ) -> Self {
        let count = offsets.len() - 1;
        let row = height / count as f32;
        let mut rows = Vec::with_capacity(count);
        for i in 0..count {
            let start = all_offsets[offsets.start + i];
            let next = all_offsets[offsets.start + i + 1];
            // 文末空行的右边界是 EOF + 1，哨兵不属于原文。
            let next = rope.map_or(next, |r| next.min(r.len_bytes()));
            let cols = rope
                .filter(|r| start <= next && next <= r.len_bytes())
                .map_or(0, |r| {
                    let slice = r.byte_slice(start..next);
                    let mut len = slice.len_bytes();
                    while len > 0 && matches!(slice.byte(len - 1), b'\r' | b'\n') {
                        len -= 1;
                    }
                    len
                });
            rows.push(BlankRow {
                cols,
                center: (i as f32 + 0.5) * row,
            });
        }
        Self {
            top,
            height,
            indent_x,
            offsets,
            rows,
            stops: (0..count).collect(),
            first: None,
            owner,
        }
    }

    fn bottom(&self) -> f32 {
        self.top + self.height
    }

    pub(super) fn align_paragraphs(
        &mut self,
        gap: ParagraphGap,
        center: f32,
        indent: f32,
        first: FirstLine,
        offsets: &[usize],
        paragraphs: &[usize],
    ) -> f32 {
        self.indent_x = indent;
        self.first = Some(first);
        let starts = &offsets[self.offsets.clone()];
        self.stops
            .retain(|&i| starts[i] == 0 || paragraphs.binary_search(&starts[i]).is_ok());
        let mut visible = 0;
        for (i, row) in self.rows.iter_mut().enumerate() {
            let top = if i == 0 && first != FirstLine::Paragraph {
                0.0
            } else {
                gap.row_top(visible)
            };
            row.center = top + center;
            if self.stops.get(visible) == Some(&i) {
                visible += 1;
            }
        }
        self.height = match self.owner {
            GapOwner::Trailing if visible > 0 => gap.row_bottom(visible - 1),
            GapOwner::Trailing if starts.len() == 2 && first == FirstLine::Joined => 0.0,
            GapOwner::Trailing if starts.len() == 2 && first == FirstLine::Continuation => {
                gap.row_bottom(0) - gap.row_top(0)
            }
            GapOwner::Trailing => gap.row_bottom(0),
            _ => gap.height(visible),
        };
        self.height
    }

    fn row_indent_x(&self, row: usize) -> f32 {
        match self.owner {
            GapOwner::InBlock(_) if self.rows.len() != 1 => 0.0,
            _ if row == 0
                && matches!(
                    self.first,
                    Some(FirstLine::Joined | FirstLine::Continuation)
                ) =>
            {
                0.0
            }
            _ => self.indent_x,
        }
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

/// 整篇排版文档中全部可编辑空行槽位的集合与坐标查询器。
pub(super) struct BlankGaps {
    gaps: Vec<BlankGap>,
    offsets: Arc<[usize]>,
    in_offsets: Arc<[usize]>,
    space_width: f32,
}

impl BlankGaps {
    /// 使用解析得到的空行偏移表与空格宽度构造空的空行槽集合。
    pub(super) fn new(offsets: Arc<[usize]>, in_offsets: Arc<[usize]>, space_width: f32) -> Self {
        Self {
            gaps: Vec::new(),
            offsets,
            in_offsets,
            space_width,
        }
    }

    fn slice_for(&self, gap: &BlankGap) -> &[usize] {
        match gap.owner {
            GapOwner::InBlock(_) => &self.in_offsets[gap.offsets.clone()],
            _ => &self.offsets[gap.offsets.clone()],
        }
    }

    /// 追加一段连续空行槽位。
    #[allow(clippy::too_many_arguments)]
    pub(super) fn push(
        &mut self,
        offsets: Range<usize>,
        rope: Option<&ropey::Rope>,
        top: f32,
        height: f32,
        indent_x: f32,
        owner: GapOwner,
    ) -> &mut BlankGap {
        let all = match owner {
            GapOwner::InBlock(_) => &*self.in_offsets,
            _ => &*self.offsets,
        };
        self.gaps.push(BlankGap::new(
            offsets, all, rope, top, height, indent_x, owner,
        ));
        self.gaps.last_mut().unwrap()
    }

    /// 判断新解析的 `blank` 空行索引结构是否与当前空行槽完全一致，以决定能否走单块就地平移快路径。
    pub(super) fn matches_layout(&self, blank: &BlankRows, paragraphs: &[usize]) -> bool {
        if blank.offsets().len() != self.offsets.len()
            || blank.in_offsets().len() != self.in_offsets.len()
        {
            return false;
        }
        let mut in_counts: Vec<(usize, usize)> = Vec::new();
        for gap in &self.gaps {
            // 行数相同的替换仍可能移除段首。快路径只复用可见行完全一致的几何。
            if gap.first.is_some() {
                let offsets = &blank.offsets()[gap.offsets.clone()];
                let first = paragraphs.partition_point(|&p| p < offsets[0]);
                let end = paragraphs.partition_point(|&p| p < offsets[offsets.len() - 1]);
                let implicit = (offsets[0] == 0).then_some(0);
                if !gap.stops.iter().map(|&i| offsets[i]).eq(implicit
                    .into_iter()
                    .chain(paragraphs[first..end].iter().copied()))
                {
                    return false;
                }
            }
            match gap.owner {
                GapOwner::BeforeBlock(b) => {
                    if gap.offsets != blank.before(b) {
                        return false;
                    }
                }
                GapOwner::Trailing => {
                    if gap.offsets != blank.after() {
                        return false;
                    }
                }
                GapOwner::InBlock(b) => {
                    let seen = match in_counts.iter_mut().find(|(block, _)| *block == b) {
                        Some((_, count)) => {
                            let idx = *count;
                            *count += 1;
                            idx
                        }
                        None => {
                            in_counts.push((b, 1));
                            0
                        }
                    };
                    if blank.in_block(b).nth(seen).as_ref() != Some(&gap.offsets) {
                        return false;
                    }
                }
            }
        }
        true
    }

    /// 按已变更块的纵向位移同步平移其后的空行槽位。
    pub(super) fn shift_blocks(&mut self, block_shifts: &[(usize, f32)]) {
        for &(block, dy) in block_shifts {
            if dy.abs() > 0.0 {
                for gap in &mut self.gaps {
                    let after = match gap.owner {
                        GapOwner::BeforeBlock(b) | GapOwner::InBlock(b) => b > block,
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

    /// 命中内容坐标 `(x, y)` 处的空行原文字节偏移。
    pub(super) fn hit(&self, x: f32, y: f32) -> Option<usize> {
        let i = self
            .gaps
            .partition_point(|gap| gap.top <= y)
            .checked_sub(1)?;
        let gap = &self.gaps[i];
        if y >= gap.bottom() {
            return None;
        }
        let row = *gap.stops.get(gap.row_at(y))?;
        let slice = self.slice_for(gap);
        let start = *slice[..slice.len().saturating_sub(1)].get(row)?;
        let max_col = gap.rows[row].cols;
        let rel_x = x - gap.row_indent_x(row);
        let col = if max_col > 0 && rel_x > 0.0 {
            ((rel_x / self.space_width).round() as usize).min(max_col)
        } else {
            0
        };
        Some(start + col)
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
            matches!(gap.first, Some(FirstLine::Joined | FirstLine::Continuation))
                && starts[0] <= to
                && to < self.slice_for(gap)[starts.len()]
        })
    }

    /// 返回显式空行上原文偏移 `source` 对应的光标位置与高度。
    pub(super) fn point(&self, source: usize, base: f32, pad: f32) -> Option<Point> {
        let (gap, row, starts) = self.locate(source)?;
        if row == 0 && gap.first == Some(FirstLine::Joined) && gap.rows[row].cols == 0 {
            // 沿用前段末尾字形的真实位置。
            return None;
        }
        let col = source.saturating_sub(starts[row]).min(gap.rows[row].cols);
        let x = gap.row_indent_x(row) + col as f32 * self.space_width;
        let center = gap.top + gap.rows[row].center;
        let (_, body_height) = line_box(0.0, base);
        // 空行光标与正文光标保持一致高度；在整段空行槽内居中并留出上下 1px 间隙，
        // 既不会因为单行槽高偏窄而变短，也不会侵入上下相邻段落。
        let (caret_y, caret_h) = if gap.first.is_some() {
            (center - body_height * 0.5, body_height)
        } else {
            let min_y = gap.top + 1.0;
            let max_bottom = gap.bottom() - 1.0;
            let available = (max_bottom - min_y).max(0.0);
            let h = body_height.min(available).max(12.0);
            let ideal = center - h / 2.0;
            let y = ideal.clamp(min_y, (max_bottom - h).max(min_y));
            (y, h)
        };
        Some((x, pad + caret_y, caret_h))
    }

    /// 若第 `block` 块与下一块之间存在可编辑空行槽，返回该空行槽的上边缘（相对内容顶部）。
    pub(super) fn top_after(&self, block: usize) -> Option<f32> {
        self.gaps
            .iter()
            .find(|gap| gap.owner == GapOwner::BeforeBlock(block + 1))
            .map(|gap| gap.top)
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
                let indent = gap.row_indent_x(row);
                let x0 = indent + a as f32 * self.space_width;
                let x1 = if continues {
                    width
                } else {
                    indent + b as f32 * self.space_width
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
    fn paragraph_gap_clicks_and_arrows_use_the_visible_caret_centers() {
        let offsets = Arc::from([10_usize, 11, 12, 13, 14, 15]);
        let mut gaps = BlankGaps::new(offsets, Arc::from([]), 8.0);
        let gap = ParagraphGap::between(10.0, 0.0, 10.0, 36.0);
        gaps.push(
            0..6,
            None,
            100.0,
            gap.height(2),
            0.0,
            GapOwner::BeforeBlock(1),
        )
        .align_paragraphs(
            gap,
            18.5,
            40.0,
            FirstLine::Continuation,
            &[10, 11, 12, 13, 14, 15],
            &[11, 13],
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
        gaps.push(0..3, None, 100.0, 36.0, 0.0, GapOwner::BeforeBlock(1));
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
    fn full_height_blank_rows_align_single_list_blank_and_outdent_split_gap() {
        let row_h = plinth_typeset::blank_row_height_with(16.0, 1.65, 0.8);
        let (_, body_h) = line_box(0.0, 16.0);
        assert!(row_h >= body_h + 2.0, "row_h={row_h}, body_h={body_h}");

        // 列表内单空行（如 `- |` 退格删 `- ` 后）：满高度且对齐内容列 `indent_x`。
        let mut single = BlankGaps::new(Arc::from([]), Arc::from([10_usize, 11]), 8.0);
        single.push(0..2, None, 40.0, row_h, 24.0, GapOwner::InBlock(0));
        let (x, _, h) = single.point(10, 16.0, 20.0).unwrap();
        assert!((x - 24.0).abs() < 0.01, "expected indent_x=24.0, got {x}");
        assert!(
            (h - body_h).abs() < 0.01,
            "expected full body_h={body_h}, got {h}"
        );

        // 列表中间退出产生的 3 行空行：每行满高度且光标回到最左正文列 `0.0`。
        let mut split = BlankGaps::new(Arc::from([]), Arc::from([10_usize, 11, 12, 13]), 8.0);
        split.push(0..4, None, 40.0, 3.0 * row_h, 24.0, GapOwner::InBlock(0));
        let (x_mid, _, h_mid) = split.point(11, 16.0, 20.0).unwrap();
        assert!(x_mid.abs() < 0.01, "expected x=0.0, got {x_mid}");
        assert!(
            (h_mid - body_h).abs() < 0.01,
            "expected full body_h={body_h}, got {h_mid}"
        );
    }
}
