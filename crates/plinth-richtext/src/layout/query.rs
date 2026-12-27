//! 排版结果的几何查询：表格命中、点击定位、区间选区矩形投影、光标项定位与行号采集。

use std::ops::Range;
use std::sync::Arc;

use plinth_render::Rect;
use plinth_typeset::{Item, LaidBlock};

use super::blanks::BlankHits;
use super::types::{Point, is_markup, line_box};
use super::{CachedCaret, Laid};

/// 鼠标落在的显示字符和原文字节位置。空行没有显示文字，但可以定位到原文。
pub(super) struct Hit {
    pub(super) offset: Option<usize>,
    pub(super) source: Option<usize>,
}

/// 命中内容坐标 `(x, y)` 所在的表格单元格矩形（相对内容顶部与表格横向滚动偏移）。
pub(super) fn table_cell(
    blocks: &[(u64, Arc<LaidBlock>)],
    tops: &[f32],
    range: Range<usize>,
    x: f32,
    y: f32,
    shift: &impl Fn(usize, usize) -> (f32, Option<Rect>),
) -> Option<(usize, Rect)> {
    for block in range {
        let y = y - tops[block];
        for (k, rect, cols, rows) in blocks[block].1.tables() {
            let (off, strip) = shift(block, k);
            if strip.is_some_and(|s| !s.contains(x, y)) {
                continue;
            }
            let rect = Rect::new(rect.x - off, rect.y, rect.w, rect.h);
            if !rect.contains(x, y) {
                continue;
            }
            let (mut right, mut bottom) = (rect.x, rect.y);
            let c = cols.iter().position(|w| {
                right += w;
                x < right
            })?;
            let r = rows.iter().position(|h| {
                bottom += h;
                y < bottom
            })?;
            let cell = Rect::new(right - cols[c], bottom - rows[r], cols[c], rows[r]);
            return Some((block, cell));
        }
    }
    None
}

/// 在内容坐标 `(x, y)` 处命中最近的文字字素、公式/图片锚点或空行槽位。
#[allow(
    clippy::too_many_arguments,
    reason = "legacy signature with many parameters; group semantically or convert to a method later"
)]
pub(super) fn hit_content(
    blocks: &[(u64, Arc<LaidBlock>)],
    tops: &[f32],
    starts: &[usize],
    ranges: &[Range<usize>],
    blanks: &impl BlankHits,
    x: f32,
    y: f32,
    shift: &impl Fn(usize, usize) -> (f32, Option<Rect>),
) -> Option<Hit> {
    let mut best: Option<((f32, f32), Hit)> = None;
    let i = tops.partition_point(|&t| t <= y).saturating_sub(1);
    let mut lo = i;
    while lo > 0 {
        lo -= 1;
        if !blocks[lo].1.items().is_empty() {
            break;
        }
    }
    let mut hi = (i + 1).min(blocks.len());
    while hi < blocks.len() {
        let non_empty = !blocks[hi].1.items().is_empty();
        hi += 1;
        if non_empty {
            break;
        }
    }
    let visible = lo..hi;
    let table = table_cell(blocks, tops, visible.clone(), x, y, shift);
    // Restrict candidates to the clicked cell, including the unused area
    // beside a short formula or below text in a tall row.
    let (visible, cell) = match table {
        Some((block, rect)) => (block..block + 1, Some(rect)),
        None => (visible, None),
    };
    for block in visible.clone() {
        let top = tops[block];
        let laid = &blocks[block].1;
        let items = laid.items();
        let lines = match &cell {
            Some(cell) => laid.lines_in_band(cell.y, cell.bottom()),
            None => laid.candidate_lines_near_y(y - top, 48.0),
        };
        for line in lines {
            if !line.has_text {
                continue;
            }
            let base_y = top + line.baseline;
            let (hit_y0, row_h) = line_box(base_y, line.font_size);
            let hit_y1 = hit_y0 + row_h;
            let dy = (hit_y0 - y).max(y - hit_y1).max(0.0);
            let row_mid_local = hit_y0 + row_h * 0.5 - top;
            for &k_u32 in &line.items {
                let k = k_u32 as usize;
                let Item::Text {
                    x: ix_raw,
                    text,
                    span: Some(span),
                    ..
                } = &items[k]
                else {
                    continue;
                };
                let start = starts[block] + span.start;
                let ix = *ix_raw - shift(block, k).0;
                let width: f32 = span.advances.iter().sum();
                let dx = (ix - x).max(x - (ix + width)).max(0.0);
                if cell
                    .as_ref()
                    .is_some_and(|rect| !rect.contains(ix, row_mid_local))
                    || best.as_ref().is_some_and(|(d, _)| *d <= (dy, dx))
                {
                    continue;
                }
                let at = span.cluster_at_x(text, x - ix);
                let shared = (at == 0 && dy == 0.0)
                    .then(|| blanks.shared_start(ix, base_y))
                    .flatten();
                let hit = Hit {
                    offset: Some(start + at),
                    source: shared.or_else(|| {
                        ranges.get(block).map(|r| {
                            r.start
                                + span
                                    .source_of(text, at)
                                    .or(span.source.map(|s| s as usize))
                                    .unwrap_or(0)
                        })
                    }),
                };
                best = Some(((dy, dx), hit));
            }
        }
    }
    for block in visible {
        let top = tops[block];
        let laid = &blocks[block].1;
        let items = laid.items();
        let local_y = y - top;
        let lines = match &cell {
            Some(cell) => laid.lines_in_band(cell.y, cell.bottom()),
            None => laid.lines_in_band(local_y, local_y),
        };
        for line in lines {
            for &k_u32 in &line.items {
                let k = k_u32 as usize;
                let (rect, (start, source)) = match &items[k] {
                    Item::Image {
                        rect, at: Some(at), ..
                    }
                    | Item::Spot { rect, at } => (*rect, *at),
                    _ => continue,
                };
                let (off, clip) = shift(block, k);
                let (lx, ly) = (x + off, local_y);
                if rect.w <= 0.0
                    || clip.is_some_and(|r| !r.contains(x, ly))
                    || cell
                        .as_ref()
                        .is_some_and(|c| !c.contains(rect.x - off, rect.y))
                {
                    continue;
                }
                let mut edge = source as usize;
                if let Item::Image { source_len, .. } = &items[k] {
                    if cell.is_none() && (ly < rect.y || ly >= rect.bottom()) {
                        continue;
                    }
                    if lx >= rect.x + rect.w * 0.5 {
                        edge += *source_len as usize;
                    }
                } else if cell.is_none() && !rect.contains(lx, ly) {
                    continue;
                }
                let hit = Hit {
                    offset: Some(starts[block] + start),
                    source: ranges.get(block).map(|r| r.start + edge),
                };
                if cell.is_none() && matches!(&items[k], Item::Spot { .. }) {
                    return Some(hit);
                }
                let dx = (rect.x - lx).max(lx - rect.right()).max(0.0);
                let dy = (rect.y - ly).max(ly - rect.bottom()).max(0.0);
                if best.as_ref().is_none_or(|(d, _)| (dy, dx) < *d) {
                    best = Some(((dy, dx), hit));
                }
            }
        }
    }
    if cell.is_some() {
        return best.map(|(_, hit)| hit);
    }
    if best.as_ref().is_none_or(|((dy, _), _)| *dy > 0.0)
        && let Some(source) = blanks.hit(x, y)
    {
        return Some(Hit {
            offset: None,
            source: Some(source),
        });
    }
    best.map(|(_, hit)| hit)
}

/// 将任意原文区间 `range` 投影为内容坐标系下的正文高亮矩形列表，并追加到 `rects`。
fn append_mark_rects(layout: &Laid, range: Range<usize>, rects: &mut Vec<Rect>) {
    for block_idx in crate::mapping::source_candidates(
        &layout.ranges,
        layout.ordered_ranges,
        range.start..=range.end,
    ) {
        let block_range = &layout.ranges[block_idx];
        if block_range.end <= range.start || block_range.start >= range.end {
            continue;
        }
        let Some((_, laid)) = layout.blocks.get(block_idx) else {
            continue;
        };
        let top = layout.tops[block_idx];
        let items = laid.items();
        for line in laid.lines() {
            if !line.has_text || line.in_preview {
                continue;
            }
            let (y, h) = line_box(top + line.baseline, line.font_size);
            for &k_u32 in &line.items {
                let k = k_u32 as usize;
                let Item::Text {
                    x: ix_raw,
                    text,
                    span: Some(span),
                    ..
                } = &items[k]
                else {
                    continue;
                };
                if span.source.is_none() || span.advances.is_empty() {
                    continue;
                }
                let a = span.chars_before(text, range.start.saturating_sub(block_range.start));
                let b = span.chars_before(text, range.end.saturating_sub(block_range.start));
                if a >= b {
                    continue;
                }
                let ix = *ix_raw - layout.shift(block_idx, k).0;
                let (left, right) = span.visual_range(a, b);
                let x = ix + left;
                let w = right - left;
                if w <= 0.0 {
                    continue;
                }
                rects.push(Rect::new(x, y, w, h));
            }
        }
    }
}

/// 在第 `block` 块的项子区间 `items_range` 中查找块内原文偏移 `source` 的光标位置。
#[allow(
    clippy::too_many_arguments,
    reason = "legacy signature with many parameters; group semantically or convert to a method later"
)]
pub(super) fn point_in_items(
    laid: &LaidBlock,
    top: f32,
    pad: f32,
    block: usize,
    items_range: Range<usize>,
    source: usize,
    upstream: bool,
    shift: &impl Fn(usize, usize) -> (f32, Option<Rect>),
) -> Option<Point> {
    let end = items_range.end.min(laid.items().len());
    let start = items_range.start.min(end);
    // 行内图片的右边界与后文起点共享同一字节。编辑源码时，光标留在框内。
    let drawer = laid.source_drawer_at(source).map(|t| t.rect);
    let spans_iter = laid.items()[start..end]
        .iter()
        .enumerate()
        .filter_map(move |(off, item)| match item {
            Item::Text {
                x,
                baseline,
                text,
                span: Some(span),
                ..
            } => {
                let (row_baseline, row_size) = span.row_geometry(*baseline);
                if drawer.is_some_and(|r| {
                    *x < r.x - 1.0
                        || *x > r.right() + 1.0
                        || !(r.y..r.bottom()).contains(&row_baseline)
                }) {
                    return None;
                }
                Some((
                    top,
                    *x - shift(block, start + off).0,
                    row_baseline,
                    row_size,
                    span,
                    &**text,
                ))
            }
            _ => None,
        });
    if upstream
        && let Some((top, x, row_baseline, row_size, span, text)) = spans_iter
            .clone()
            .filter(|(.., span, _)| span.source.is_some_and(|s| (s as usize) < source))
            .max_by_key(|(.., span, _)| span.source)
        && span.source_of(text, span.advances.len()) == Some(source)
    {
        let x = x + span.x_at(span.advances.len());
        let (y, h) = line_box(top + row_baseline, row_size);
        return Some((x, pad + y, h));
    }
    // 文字折行的行尾归属优先。其余情况下光标贴着图片边缘，贯穿整张图片。
    for (off, item) in laid.items()[start..end].iter().enumerate() {
        let Item::Image {
            at: Some((_, at)),
            source_len,
            rect,
            ..
        } = item
        else {
            continue;
        };
        if rect.w <= 0.0 || rect.h <= 0.0 {
            continue;
        }
        let x = if source == *at as usize {
            rect.x - 2.0
        } else if source == *at as usize + *source_len as usize {
            rect.right() + 2.0
        } else {
            continue;
        };
        return Some((x - shift(block, start + off).0, pad + top + rect.y, rect.h));
    }
    if let Some((top, x, row_baseline, row_size, span, text)) = spans_iter
        .clone()
        .filter(|(.., span, _)| span.source.is_some_and(|s| s as usize <= source))
        .max_by_key(|(.., span, _)| span.source)
    {
        let k = span.char_at_source(text, source)?;
        let x = x + span.x_at(k);
        let (y, h) = line_box(top + row_baseline, row_size);
        return Some((x, pad + y, h));
    }
    if start == 0 && end == laid.items().len() {
        let (top, x, row_baseline, row_size, span, _) = spans_iter
            .filter(|(.., span, _)| span.source.is_some())
            .min_by_key(|(.., span, _)| span.source)?;
        let (y, h) = line_box(top + row_baseline, row_size);
        return Some((x + span.x_at(0), pad + y, h));
    }
    None
}

/// 采集视口纵向范围 `view` 内可标注原文行号的各显示行 `(原文行号, 显示行基线)`。
pub(super) fn source_lines_in_view(
    blocks: &[(u64, Arc<LaidBlock>)],
    tops: &[f32],
    ranges: &[Range<usize>],
    rope: &ropey::Rope,
    view: Range<f32>,
    shift: &impl Fn(usize, usize) -> (f32, Option<Rect>),
) -> Vec<(usize, f32)> {
    let first = tops.partition_point(|&t| t <= view.start).saturating_sub(1);
    let last = tops.partition_point(|&t| t < view.end).min(blocks.len());
    let mut rows: Vec<(f32, f32, usize)> = Vec::new();
    for block in first..last {
        let Some(range) = ranges.get(block) else {
            continue;
        };
        let top = tops[block];
        let laid = &blocks[block].1;
        let items = laid.items();
        for line in laid.lines_in_band(view.start - top, view.end - top) {
            if !line.has_text || line.in_preview {
                continue;
            }
            let y = top + line.baseline;
            if !(view.start..=view.end).contains(&y) {
                continue;
            }
            let mut best_on_line: Option<(f32, u32)> = None;
            for &k_u32 in &line.items {
                let k = k_u32 as usize;
                let Item::Text {
                    x,
                    span: Some(span),
                    ..
                } = &items[k]
                else {
                    continue;
                };
                let Some(start) = span.source else {
                    continue;
                };
                let vx = *x - shift(block, k).0;
                if best_on_line
                    .is_none_or(|(bx, bs)| vx.total_cmp(&bx).then(start.cmp(&bs)).is_lt())
                {
                    best_on_line = Some((vx, start));
                }
            }
            if let Some((vx, start)) = best_on_line {
                rows.push((y, vx, (range.start + start as usize).min(rope.len_bytes())));
            }
        }
    }
    rows.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    rows.dedup_by(|b, a| (a.0 - b.0).abs() < 0.5);
    rows.into_iter()
        .filter_map(|(y, _, from)| {
            let from = rope.char_to_byte(rope.byte_to_char(from));
            let line = rope.byte_to_line(from);
            let prefix = rope.byte_slice(rope.line_to_byte(line)..from);
            prefix.chars().all(is_markup).then_some((line, y))
        })
        .collect()
}

impl Laid {
    /// 已排版图片使用整篇文档解析时的范围，也支持定义在其他块里的引用式图片。
    pub fn image_item_range(
        &self,
        rope: &ropey::Rope,
        block: usize,
        item: usize,
    ) -> Option<Range<usize>> {
        let Item::Image {
            at: Some((_, source)),
            source_len,
            ..
        } = self.block_at(block)?.items().get(item)?
        else {
            return None;
        };
        let range = self.block_range(block)?;
        let start = range.start + *source as usize;
        let end = start + *source_len as usize;
        if end > range.end {
            return None;
        }
        let text = rope.get_byte_slice(start..end)?;
        matches!(text.get_byte(0), Some(b'!' | b'<')).then_some(start..end)
    }

    /// 只有起点的占位符仍从原文中解析图片范围。
    pub fn image_range_from(
        &self,
        rope: &ropey::Rope,
        block: usize,
        source: u32,
    ) -> Option<Range<usize>> {
        let range = self.block_range(block)?;
        let start = range.start + source as usize;
        let tail = rope.get_byte_slice(start..range.end)?;
        if !matches!(tail.get_byte(0), Some(b'!' | b'<')) {
            return None;
        }
        let span = plinth_markdown::resize::image_span(&std::borrow::Cow::<str>::from(tail))?;
        Some(start + span.start..start + span.end)
    }

    /// 查找原文字节所属的显示块。脚注的显示顺序与原文不同。
    pub fn block_at_source(&self, source: usize) -> Option<usize> {
        let mut end = None;
        let mut empty = None;
        for i in
            crate::mapping::source_candidates(&self.ranges, self.ordered_ranges, source..=source)
                .rev()
        {
            let r = &self.ranges[i];
            if r.contains(&source) {
                return Some(i);
            }
            if r.end == source {
                if r.is_empty() {
                    empty.get_or_insert(i);
                } else {
                    end.get_or_insert(i);
                }
            }
        }
        end.or(empty)
    }

    /// 可见空段行框的顶边，包含列表内空段，相对于内容原点。
    pub fn blank_row_tops(&self, band: std::ops::Range<f32>) -> impl Iterator<Item = f32> + '_ {
        let (y, h) = line_box(self.body_line.above, self.key.base);
        let center = y + h * 0.5;
        self.blanks
            .visible_centers(band.start + center - self.body_line.height()..band.end + center)
            .map(move |c| c - center)
    }

    /// Position and hit height of an explicit blank row.
    pub fn blank_point(&self, source: usize) -> Option<Point> {
        self.blanks.point(source, self.key.base, self.pad)
    }

    /// 若第 `block` 块与下一块之间存在可编辑空行槽，返回该空行槽的上边缘（相对内容顶部）。
    pub fn gap_top_after(&self, block: usize) -> Option<f32> {
        self.blanks.top_after(block)
    }

    /// 返回与原文选区 `from..to` 相交的空行高亮矩形（相对内容左上角，逻辑像素）。
    pub fn blank_selection_rects(&self, from: usize, to: usize) -> Vec<Rect> {
        self.blanks
            .selection_rects(from, to, self.key.base, self.key.width)
    }

    /// 将任意原文区间 `range` 投影为内容坐标系下的高亮矩形列表（覆盖单行、多行折行、
    /// 跨内联样式与空行空格，供统一装饰层绘制批注、搜索匹配与 AI 修订高亮）。
    pub fn mark_rects(&self, range: std::ops::Range<usize>) -> Vec<Rect> {
        if range.is_empty() {
            return Vec::new();
        }
        let mut rects = self.blank_selection_rects(range.start, range.end);
        append_mark_rects(self, range, &mut rects);
        rects
    }

    /// 返回行内虚拟挂件（如 AI 幽灵补全）在原文偏移 `at` 处的锚点 `(x, y, h)`（相对预览顶部）。
    pub fn inline_widget_point(&self, at: usize) -> Option<Point> {
        self.caret_point(at)
    }

    /// Whether a byte begins an actual glyph in the visible source mapping.
    pub(crate) fn shows_source(&self, source: usize) -> bool {
        let Some(block) = self
            .block_at_source(source)
            .filter(|&i| self.ranges[i].contains(&source))
        else {
            return false;
        };
        let source = source - self.ranges[block].start;
        self.spans(block..block + 1).any(|(.., span, _, text)| {
            span.char_at_source(text, source).is_some_and(|at| {
                at < span.advances.len() && span.source_of(text, at) == Some(source)
            })
        })
    }

    /// An arrow's normal line-height step may cross a shorter blank row. Stop on its
    /// centre first instead of moving directly to the next text row.
    pub(crate) fn limit_blank_step(&self, from: f32, target: f32) -> f32 {
        self.blanks.limit_step(from, target, self.pad)
    }

    /// Position of a character boundary within the IME string placed in this block.
    pub fn preedit_point(&self, source: usize, offset: usize) -> Option<Point> {
        let block = self.block_at_source(source)?;
        let (_, laid) = self.blocks.get(block)?;
        if !laid.has_preedit() {
            return None;
        }
        let mut offset = offset;
        let mut last = None;
        for (i, item) in laid.items().iter().enumerate() {
            let Item::Text {
                x,
                baseline,
                span: Some(span),
                ..
            } = item
            else {
                continue;
            };
            if !span.preedit {
                continue;
            }
            let (row_baseline, row_size) = span.row_geometry(*baseline);
            let (y, h) = line_box(self.tops[block] + row_baseline, row_size);
            let x = x - self.shift(block, i).0;
            let len = span.advances.len();
            if offset < len {
                return Some((x + span.x_at(offset), self.pad + y, h));
            }
            offset -= len;
            last = Some((x + span.x_at(len), self.pad + y, h));
        }
        last
    }

    /// 单元格内的显示行独立于相邻列。用光标所在行区分折行的两个落点，
    /// 原文范围不受横向滚动、列宽或单元格对齐方式影响。
    pub(crate) fn cell_line_range(&self, source: usize, y: f32) -> Option<Range<usize>> {
        let block = self.block_at_source(source)?;
        let y = y - self.pad - self.tops[block];
        let start = self.ranges[block].start;
        self.blocks[block]
            .1
            .lines_in_band(y, y)
            .iter()
            .find_map(|line| {
                line.cell?;
                let span = line.source.as_ref()?;
                let range = start + span.start as usize..start + span.end as usize;
                (line.top <= y && y <= line.bottom && range.start <= source && source <= range.end)
                    .then_some(range)
            })
    }

    /// 原文第 `source` 个字节按这一帧的光标归属显示的位置。
    pub fn caret_point(&self, source: usize) -> Option<Point> {
        self.caret_point_with_affinity(source, self.drawn_upstream == Some(source))
    }

    /// 按指定的折行归属定位。`upstream` 为真时，优先取上一显示行末尾。
    pub fn caret_point_with_affinity(&self, source: usize, upstream: bool) -> Option<Point> {
        if let Some(cached) = self.caret.get()
            && cached.source == source
            && cached.upstream == upstream
        {
            return cached.point;
        }
        let point = self.point_of_with_affinity(source, upstream);
        self.caret.set(Some(CachedCaret {
            source,
            upstream,
            point,
        }));
        point
    }

    fn point_of_with_affinity(&self, source: usize, upstream: bool) -> Option<Point> {
        if let Some(point) = self.blank_point(source) {
            return Some(point);
        }
        self.point_in_block(self.block_at_source(source)?, source, upstream)
    }

    fn point_in_block(&self, block: usize, source: usize, upstream: bool) -> Option<Point> {
        let source = source - self.ranges[block].start;
        // 超大块通过原位修补索引先查局部项窗口（O(log N)），未命中时再回退全块扫描。
        if let Some(win) = self.blocks[block].1.source_item_window(source)
            && let Some(point) = self.point_in_items(block, win, source, upstream)
        {
            return Some(point);
        }
        let len = self.blocks[block].1.items().len();
        self.point_in_items(block, 0..len, source, upstream)
    }

    fn point_in_items(
        &self,
        block: usize,
        items_range: std::ops::Range<usize>,
        source: usize,
        upstream: bool,
    ) -> Option<Point> {
        point_in_items(
            &self.blocks[block].1,
            self.tops[block],
            self.pad,
            block,
            items_range,
            source,
            upstream,
            &|b, item| self.shift(b, item),
        )
    }

    /// 可编辑的预览左侧写行号的各显示行：原文行号（从 0 起）和显示行的基线（相对内容顶部）。
    pub fn source_lines(
        &self,
        rope: &ropey::Rope,
        view: std::ops::Range<f32>,
    ) -> Vec<(usize, f32)> {
        source_lines_in_view(
            &self.blocks,
            &self.tops,
            &self.ranges,
            rope,
            view,
            &|block, item| self.shift(block, item),
        )
    }

    /// 原文第 `source` 个字节在预览上的位置。
    pub fn point_of(&self, source: usize) -> Option<Point> {
        self.point_of_with_affinity(source, self.drawn_upstream == Some(source))
    }

    /// 原文第 `byte` 个字节所在行或块的上边缘（含留白），用于定位跳转。
    pub fn source_top(&self, byte: usize) -> Option<f32> {
        // 大纲每帧会查询多个标题。复用块位置，避免二次查找或覆盖编辑光标缓存。
        let block = self.block_at_source(byte);
        let block_top = block
            .or_else(|| {
                self.ranges[..self.ordered_ranges]
                    .partition_point(|range| range.start <= byte)
                    .checked_sub(1)
            })
            .map(|i| self.tops[i] + self.pad);
        self.blank_point(byte)
            .or_else(|| self.point_in_block(block?, byte, self.drawn_upstream == Some(byte)))
            .map(|(_, top, height)| match block_top {
                Some(bt) if top - bt <= height * 0.35 => bt,
                _ => top,
            })
            .or(block_top)
    }

    /// 返回原文位置 `source` 处文字的字体、模拟粗斜体和字号。
    pub fn font_at(
        &self,
        source: usize,
    ) -> Option<(plinth_render::FontKind, plinth_render::Faux, f32)> {
        let block = self.block_at_source(source)?;
        let source = source - self.ranges[block].start;
        self.blocks[block].1.font_at_source(source)
    }

    /// 整份文字里第 `offset` 个字符所在那一行的上边缘（和滚动位置同一个量法）。
    pub fn offset_top(&self, offset: usize) -> Option<f32> {
        let i = self
            .starts
            .partition_point(|&s| s <= offset)
            .saturating_sub(1);
        let (_, block) = self.blocks.get(i)?;
        if block.is_shed() {
            let part = (offset - self.starts[i]) as f32 / block.chars.max(1) as f32;
            return Some(self.pad + self.tops[i] + block.height * part.min(1.0));
        }
        if let Some(line) = block.line_at_char(offset - self.starts[i]) {
            return Some(self.pad + line_box(self.tops[i] + line.baseline, line.font_size).0);
        }
        self.spans(i..i + 1)
            .find(|(_, start, _, _, _, span, _, _)| offset < start + span.advances.len())
            .map(|(top, _, _, baseline, _, span, ..)| {
                let (row_baseline, row_size) = span.row_geometry(baseline);
                self.pad + line_box(top + row_baseline, row_size).0
            })
    }

    /// 强类型字节偏移版本的 [`Self::caret_point`]。
    pub fn caret_point_at(&self, source: crate::ByteOffset) -> Option<(f32, f32, f32)> {
        self.caret_point(source.0)
    }

    /// 强类型字节偏移版本的 [`Self::source_at`]。
    pub fn source_byte_at(
        &self,
        origin_y: f32,
        scroll: f32,
        x: f32,
        y: f32,
    ) -> Option<crate::ByteOffset> {
        self.source_at(origin_y, scroll, x, y)
            .map(crate::ByteOffset)
    }

    /// 强类型字节范围版本的 [`Self::block_range`]。
    pub fn block_range_bytes(&self, block: usize) -> Option<crate::ByteRange> {
        self.block_range(block)
            .cloned()
            .map(crate::ByteOffset::range)
    }
}
