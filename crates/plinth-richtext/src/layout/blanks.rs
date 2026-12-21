//! 块间与文末可编辑空行槽位的几何存储、命中测试、光标与选区投影。

use std::ops::Range;
use std::sync::Arc;

use plinth_markdown::BlankRows;
use plinth_render::Rect;

use super::types::{Point, line_box};

/// What owns a [`BlankGap`] in the laid-out document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GapOwner {
    BeforeBlock(usize),
    InBlock(usize),
    AfterFence(usize),
    BeforeTail,
    Trailing,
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
            owner,
        }
    }

    fn bottom(&self) -> f32 {
        self.top + self.height
    }

    /// 第一个空行是段落分隔符。其后的每行都可能开始新段落，
    /// 按该行之前的实际空行数计算基线，避免输入首字时重新分配段距。
    pub(super) fn align_paragraphs(&mut self, margin: f32, line: f32, center: f32, indent: f32) {
        self.indent_x = indent;
        for (i, row) in self.rows.iter_mut().enumerate().skip(1) {
            row.center = plinth_typeset::paragraph_spacing(margin, line, i) + center;
        }
        // 段距很小时，分隔符和首个可输入行也应能单独命中。
        if self.rows.len() > 1 {
            self.rows[0].center = self.rows[0].center.min(self.rows[1].center * 0.5);
        }
    }

    fn row_indent_x(&self, row: usize) -> f32 {
        match self.owner {
            GapOwner::InBlock(_) if self.rows.len() != 1 => 0.0,
            GapOwner::BeforeBlock(_) | GapOwner::BeforeTail if row == 0 => 0.0,
            _ => self.indent_x,
        }
    }

    /// 相邻两行的命中边界取两个光标中心的中点。
    fn boundary(&self, index: usize) -> f32 {
        if index == 0 {
            self.top
        } else if index == self.rows.len() {
            self.bottom()
        } else {
            self.top + (self.rows[index - 1].center + self.rows[index].center) * 0.5
        }
    }

    fn row_at(&self, y: f32) -> usize {
        let next = self.rows.partition_point(|row| self.top + row.center <= y);
        if next > 0 && (next == self.rows.len() || y < self.boundary(next)) {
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
    pub(super) fn matches_layout(&self, blank: &BlankRows) -> bool {
        if blank.offsets().len() != self.offsets.len()
            || blank.in_offsets().len() != self.in_offsets.len()
        {
            return false;
        }
        let mut in_counts: Vec<(usize, usize)> = Vec::new();
        for gap in &self.gaps {
            match gap.owner {
                // 该行只在光标紧邻闭围栏时单独排版，输入后需要重新按块分配。
                GapOwner::AfterFence(_) => return false,
                GapOwner::BeforeBlock(b) => {
                    if gap.offsets != blank.before(b) {
                        return false;
                    }
                }
                GapOwner::BeforeTail | GapOwner::Trailing => {
                    let after = blank.after();
                    if after.len() < 3 {
                        return false;
                    }
                    let expected = if gap.owner == GapOwner::Trailing {
                        after.end - 2..after.end
                    } else {
                        after.start..after.end - 1
                    };
                    if gap.offsets != expected {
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
                        GapOwner::AfterFence(b) => b >= block,
                        GapOwner::BeforeTail | GapOwner::Trailing => true,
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
        let row = gap.row_at(y);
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

    /// 返回显式空行上原文偏移 `source` 对应的光标位置与高度。
    pub(super) fn point(&self, source: usize, base: f32, pad: f32) -> Option<Point> {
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
        let col = source.saturating_sub(starts[row]).min(gap.rows[row].cols);
        let x = gap.row_indent_x(row) + col as f32 * self.space_width;
        let center = gap.top + gap.rows[row].center;
        let (_, body_height) = line_box(0.0, base);
        // 空行光标与正文光标保持一致高度；在整段空行槽内居中并留出上下 1px 间隙，
        // 既不会因为单行槽高偏窄而变短，也不会侵入上下相邻段落。
        let (caret_y, caret_h) =
            if matches!(gap.owner, GapOwner::Trailing | GapOwner::AfterFence(_)) {
                (gap.top, body_height)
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
        for gap in &self.gaps {
            let slice = self.slice_for(gap);
            let Some((&end, starts)) = slice.split_last() else {
                continue;
            };
            if end <= from || starts[0] >= to {
                continue;
            }
            for (row, &row_start) in starts.iter().enumerate() {
                let row_next = slice[row + 1];
                if to <= row_start || from >= row_next {
                    continue;
                }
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
                let slot_top = gap.boundary(row);
                let slot_height = gap.boundary(row + 1) - slot_top;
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
        let down = target > from;
        let from_y = from - pad;
        let current = self
            .gaps
            .iter()
            .position(|gap| gap.top <= from_y && from_y <= gap.bottom());
        let (gap, row) = if let Some(i) = current {
            let gap = &self.gaps[i];
            let count = gap.offsets.len() - 1;
            let cur_row = gap.row_at(from_y);
            if down {
                if cur_row + 1 < count {
                    (gap, cur_row + 1)
                } else {
                    let Some(next) = self.gaps.get(i + 1) else {
                        return target;
                    };
                    (next, 0)
                }
            } else if cur_row > 0 {
                (gap, cur_row - 1)
            } else {
                let Some(prev) = i.checked_sub(1).and_then(|j| self.gaps.get(j)) else {
                    return target;
                };
                (prev, prev.offsets.len() - 2)
            }
        } else if down {
            let i = self.gaps.partition_point(|gap| gap.top <= from_y);
            let Some(next) = self.gaps.get(i) else {
                return target;
            };
            (next, 0)
        } else {
            let Some(i) = self
                .gaps
                .partition_point(|gap| gap.bottom() < from_y)
                .checked_sub(1)
            else {
                return target;
            };
            let prev = &self.gaps[i];
            (prev, prev.offsets.len() - 2)
        };
        let center = pad + gap.top + gap.rows[row].center;
        if down {
            if center > from {
                target.min(center)
            } else {
                target
            }
        } else if center < from {
            target.max(center)
        } else {
            target
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paragraph_gap_clicks_and_arrows_use_the_visible_caret_centers() {
        let offsets = Arc::from([10_usize, 11, 12, 13]);
        let mut gaps = BlankGaps::new(offsets, Arc::from([]), 8.0);
        gaps.push(0..4, None, 100.0, 108.0, 0.0, GapOwner::BeforeBlock(1))
            .align_paragraphs(10.0, 36.0, 18.5, 40.0);
        for source in 10..13 {
            let (x, y, h) = gaps.point(source, 20.0, 0.0).unwrap();
            assert_eq!(gaps.hit(x, y + h * 0.5), Some(source));
        }
        let (x, y, h) = gaps.point(11, 20.0, 0.0).unwrap();
        assert!((x - 40.0).abs() < 0.01);
        let middle = y + h * 0.5;
        assert!((middle - 128.5).abs() < 0.01);
        let up = gaps.limit_step(middle, middle - 36.0, 0.0);
        assert_eq!(gaps.hit(x, up), Some(10));
        assert!((gaps.limit_step(up, up + 36.0, 0.0) - middle).abs() < 0.01);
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
