//! 排版结果的横向表格滚动、文本抽取、锚点定位、行号同步与鼠标命中包装。

use std::collections::HashMap;

use plinth_render::Rect;
use plinth_typeset::{Item, Span};

use super::Laid;
use super::query::{self, Hit};
use super::types::{CONTENT_SLACK, interpolate};

impl Laid {
    /// 沿用上一次排版记录的宽表格横向滚动位置。
    pub fn restore_hscroll_from(&mut self, old: Option<&Laid>) {
        if let Some(old) = old {
            self.hscroll = old.hscroll.clone();
        }
    }

    /// 是否记录过横向滚动位置。丢弃旧排版前需要保留这些表格的状态。
    pub fn has_hscroll(&self) -> bool {
        !self.hscroll.is_empty()
    }

    /// 设置表格 `key` 的横向滚动位置（逻辑像素）。
    pub fn set_hscroll(&mut self, key: (usize, usize), value: f32) {
        self.hscroll.insert(key, value);
    }

    /// 返回所有非零横向表格滚动状态的无序哈希摘要，供帧缓存/像素搬运快照判定变化。
    pub fn hscroll_fingerprint(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        if self.hscroll.is_empty() {
            return 0;
        }
        let mut combined = 0u64;
        for (&(block, scroller), &offset) in &self.hscroll {
            if offset != 0.0 {
                let mut h = std::collections::hash_map::DefaultHasher::new();
                block.hash(&mut h);
                scroller.hash(&mut h);
                offset.to_bits().hash(&mut h);
                combined ^= h.finish().max(1);
            }
        }
        combined
    }

    /// `blocks` 范围里的各顶层块中能选中的文字，逐段返回：所在块的上边缘（相对内容顶部）、在
    /// 整份文字里的起点、横坐标、基线、字号、各字宽度和原文位置，以及所在的块和文字本身。
    pub fn spans(
        &self,
        blocks: std::ops::Range<usize>,
    ) -> impl Iterator<Item = (f32, usize, f32, f32, f32, &Span, usize, &str)> {
        let blocks = blocks.start.min(self.blocks.len())..blocks.end.min(self.blocks.len());
        self.blocks[blocks.clone()]
            .iter()
            .zip(blocks)
            .flat_map(move |((_, block), i)| {
                block
                    .items()
                    .iter()
                    .enumerate()
                    .filter_map(move |(k, item)| match item {
                        Item::Text {
                            x,
                            baseline,
                            size,
                            text,
                            span: Some(span),
                            ..
                        } => Some((
                            self.tops[i],
                            self.starts[i] + span.start,
                            *x - self.shift(i, k).0,
                            *baseline,
                            *size,
                            span,
                            i,
                            &**text,
                        )),
                        _ => None,
                    })
            })
    }

    /// 返回超宽表格在全宽度可视视口下的显示/裁剪区域（内容坐标，相对于 `self.left`）。
    pub fn scroller_strip(&self, scroller: &plinth_typeset::Scroller) -> Rect {
        if scroller.clip_to_rect {
            return scroller.rect;
        }
        let vis_left = self.bleed_left.min(scroller.rect.x);
        let vis_right = self.bleed_right.max(scroller.rect.right());
        Rect::new(
            vis_left,
            scroller.rect.y,
            (vis_right - vis_left).max(scroller.rect.w),
            scroller.rect.h,
        )
    }

    /// 返回表格当前滚动偏移 `off` 下实际可见的矩形区域（内容坐标，相对于 `self.left`）。
    pub fn scroller_visible_strip(
        &self,
        block: usize,
        s: usize,
        scroller: &plinth_typeset::Scroller,
    ) -> Rect {
        let off = self.hscroll_of(block, s);
        let strip = self.scroller_strip(scroller);
        let left = (scroller.rect.x - off).max(strip.x);
        let right = (scroller.rect.x + scroller.content - off).min(strip.right());
        Rect::new(left, strip.y, (right - left).max(0.0), strip.h)
    }

    /// 返回超宽表格相对于当前可视右边界的最大横向滚动距离（逻辑像素）。
    pub fn scroller_max(&self, scroller: &plinth_typeset::Scroller) -> f32 {
        if scroller.clip_to_rect {
            return scroller.max();
        }
        let vis_right = self.bleed_right.max(scroller.rect.right());
        ((scroller.rect.x + scroller.content) - vis_right).max(0.0)
    }

    /// 返回超宽表格水平滚动条轨道区域（内容坐标：从表格初始左缘到全宽可视右缘）。
    pub fn scroller_track(&self, scroller: &plinth_typeset::Scroller) -> Rect {
        if scroller.clip_to_rect {
            return scroller.rect;
        }
        let vis_right = self.bleed_right.max(scroller.rect.right());
        Rect::new(
            scroller.rect.x,
            scroller.rect.y,
            (vis_right - scroller.rect.x).max(scroller.rect.w),
            scroller.rect.h,
        )
    }

    /// 第 `block` 块第 `item` 项的横向滚动位置（逻辑像素）和所在表格的显示区域（块里的坐标）；
    /// 不在可横向滚动的表格中时为 `(0.0, None)`。
    pub fn shift(&self, block: usize, item: usize) -> (f32, Option<Rect>) {
        let Some((_, laid)) = self.blocks.get(block) else {
            return (0.0, None);
        };
        laid.scroller_of(item).map_or((0.0, None), |s| {
            (
                self.hscroll_of(block, s),
                laid.scroller(s)
                    .map(|scroller| self.scroller_strip(scroller)),
            )
        })
    }

    /// 第 `block` 块第 `scroller` 个可横向滚动的表格当前的滚动位置，限制在可滚动的范围内。
    pub fn hscroll_of(&self, block: usize, scroller: usize) -> f32 {
        let max = self
            .blocks
            .get(block)
            .and_then(|(_, b)| b.scroller(scroller))
            .map_or(0.0, |s| self.scroller_max(s));
        self.hscroll
            .get(&(block, scroller))
            .copied()
            .unwrap_or(0.0)
            .clamp(0.0, max)
    }

    /// 光标（原文位置 `source`）落在可横向滚动的表格中、位于显示区域之外时，横向滚动该表格使
    /// 光标可见。只在光标移动后对齐一次，不干扰用户自行滚动。
    pub fn follow_caret(&mut self, source: usize) {
        if self.followed == Some(source) {
            return;
        }
        self.followed = Some(source);
        let Some((x, y, _)) = self.caret_point(source) else {
            return;
        };
        let Some(block) = self.block_at_source(source) else {
            return;
        };
        let y = y - self.pad - self.tops[block];
        let Some((s, scroller)) = self.blocks[block].1.scroller_at_y(y) else {
            return;
        };
        let rect = self.scroller_strip(scroller);
        let max = self.scroller_max(scroller);
        // 光标两侧至少留出的距离（逻辑像素），与单元格的内边距相近。
        let margin = (self.key.base * 0.8125).round();
        let now = self.hscroll_of(block, s);
        // Use the unscrolled grid even when the caret is outside the clip.
        let cell = super::query::table_cell(
            &self.blocks,
            &self.tops,
            block..block + 1,
            x + now,
            y + self.tops[block],
            &|_, _| (0.0, None),
        );
        let delta = table_reveal_delta(
            rect,
            cell.map(|(_, mut cell)| {
                cell.x -= now;
                cell
            }),
            x,
            margin,
        );
        if delta == 0.0 {
            return;
        }
        self.hscroll
            .insert((block, s), (now + delta).clamp(0.0, max));
        // 光标位置按滚动位置算过，滚动后重新计算。
        self.caret.set(None);
    }

    /// 内容坐标 `(x, y)`（相对内容左上角）处可横向滚动的表格：（块序号，表格序号，最大滚动距离）。
    fn scroller_at(&self, x: f32, y: f32) -> Option<(usize, usize, f32)> {
        let i = self.tops.partition_point(|&t| t <= y).checked_sub(1)?;
        let (_, block) = self.blocks.get(i)?;
        let y = y - self.tops[i];
        block
            .scrollers()
            .iter()
            .enumerate()
            .find(|&(s, sc)| self.scroller_visible_strip(i, s, sc).contains(x, y))
            .map(|(s, sc)| (i, s, self.scroller_max(sc)))
    }

    /// 返回整份文字里第 `from` 到 `to` 个字符。
    pub fn text(&self, from: usize, to: usize) -> String {
        let mut out = String::new();
        let first = self
            .starts
            .partition_point(|&s| s <= from)
            .saturating_sub(1);
        for (i, (_, block)) in self.blocks.iter().enumerate().skip(first) {
            let start = self.starts[i];
            if start >= to {
                break;
            }
            let (a, b) = (from.saturating_sub(start), to - start);
            block.append_text_range(a, b, &mut out);
        }
        out
    }

    /// 整份文字（各块的文字连起来），预览里查找用。
    pub fn full_text(&self) -> String {
        self.blocks.iter().map(|(_, b)| b.text()).collect()
    }

    /// 返回折叠切换按钮 `id` 所在的顶层块序号，以及它在内容坐标中的上边缘和高度（逻辑像素）。
    pub fn details_box(&self, id: u64) -> Option<(usize, f32, f32)> {
        self.blocks
            .iter()
            .zip(&self.tops)
            .enumerate()
            .find_map(|(i, ((_, block), top))| {
                let (y, h) = block.details_box(id)?;
                Some((i, top + y, h))
            })
    }

    /// 规范化（已做百分号解码并转小写）后的锚点 `anchor` 的范围：上边缘和高度。
    ///
    /// 以 `fnref-` 开头的锚点指向引用脚注的编号；脚注是整条脚注，标题是标题所在的块。
    pub fn anchor_box(&self, anchor: &str) -> Option<(f32, f32)> {
        // 脚注末尾的 ↩ 跳回正文里第一次引用该脚注的位置，即链到脚注的编号。
        let reference = anchor.strip_prefix("fnref-");
        self.blocks
            .iter()
            .zip(&self.tops)
            .find_map(|((_, block), top)| {
                let (y, h) = match reference {
                    Some(id) => block.footnote_ref_box(id),
                    None => block.anchor_box(anchor),
                }?;
                Some((top + y, h))
            })
    }

    /// 规范化后的锚点 `anchor` 在内容里的高度（逻辑像素）；找不到时返回 `None`。
    pub fn anchor_top(&self, anchor: &str) -> Option<f32> {
        self.anchor_box(anchor).map(|(top, _)| top)
    }

    /// 收集整篇排版中每个标题锚点首次出现的纵坐标（相对内容顶部，逻辑像素）。
    pub fn anchor_positions(&self) -> HashMap<&str, f32> {
        let mut found = HashMap::new();
        for ((_, block), top) in self.blocks.iter().zip(&self.tops) {
            for (id, y) in block.anchors() {
                found.entry(id.as_str()).or_insert(top + y);
            }
        }
        found
    }

    /// 返回整份文字的字符数。
    pub fn chars(&self) -> usize {
        self.chars
    }

    /// 行号与块顶位置均单调不减。只取夹住目标的两个同步点，避免滚动时
    /// 逐帧分配整篇坐标表。多个块对应同一行时使用第一个块，首行固定为原点。
    fn sync_position(&self, at: f32, total: usize, inverse: bool) -> f32 {
        let n = self.lines.len().min(self.tops.len());
        let lines = &self.lines[..n];
        let split = if inverse {
            self.tops[..n].partition_point(|&top| self.pad + top <= at)
        } else {
            lines.partition_point(|&line| line as f32 <= at)
        };
        let line = lines[..split].last().map_or(0.0, |&l| l as f32);
        let prev = if line == 0.0 {
            (0.0, 0.0)
        } else {
            let first = lines[..split].partition_point(|&l| (l as f32) < line);
            (line, self.pad + self.tops[first])
        };
        let next = lines.partition_point(|&l| l as f32 <= line);
        let end = if next < n {
            (lines[next] as f32, self.pad + self.tops[next])
        } else if total.max(1) as f32 > line {
            (total.max(1) as f32, self.height())
        } else {
            prev
        };
        interpolate(&[prev, end], at, inverse)
    }

    /// 原文第 `line` 行（可以是小数）对应的预览滚动位置。
    pub fn y_of_line(&self, line: f32, total: usize) -> f32 {
        self.sync_position(line, total, false)
    }

    /// 预览滚到 `y` 时对应原文的第几行（小数）。
    pub fn line_of_y(&self, y: f32, total: usize) -> f32 {
        self.sync_position(y, total, true)
    }

    /// 正文一栏的宽度（逻辑像素）。
    pub fn width(&self) -> f32 {
        self.key.width
    }

    /// 内容总高度（含四周留白）。
    ///
    /// 分栏对齐滚动时判断排版变了没有。
    pub fn height(&self) -> f32 {
        self.height + self.pad * 2.0
    }

    /// 窗口横坐标 `x` 是否落在预览的内容一栏内（左右各放宽 `CONTENT_SLACK`）。
    pub fn in_content(&self, x: f32) -> bool {
        let left = self.left - CONTENT_SLACK;
        let right = self.left + self.key.width + CONTENT_SLACK;
        (left..=right).contains(&x)
    }

    /// 窗口坐标 `(x, y)` 是否落在预览正文栏内，或落在已横向展开的宽表格可视区域内。
    pub fn in_content_at(&self, area_y: f32, scroll: f32, x: f32, y: f32) -> bool {
        if self.in_content(x) {
            return true;
        }
        let (cx, cy) = (x - self.left, y - (area_y + self.pad - scroll));
        self.scroller_at(cx, cy).is_some()
    }

    /// 预览上窗口坐标 `(x, y)`（逻辑像素）处是整份文字里的第几个字符。
    pub fn offset_at(
        &self,
        area_y: f32,
        scroll: f32,
        x: f32,
        y: f32,
    ) -> Option<crate::VisualOffset> {
        self.hit(area_y, scroll, x, y)?
            .offset
            .map(crate::VisualOffset)
    }

    /// 预览上窗口坐标 `(x, y)` 处的字在原文中的位置（字节偏移）。
    pub fn source_at(&self, area_y: f32, scroll: f32, x: f32, y: f32) -> Option<usize> {
        self.hit(area_y, scroll, x, y)?.source
    }

    /// 把窗口坐标 `(x, y)` 处可横向滚动的表格横向滚动 `dx`，返回被滚动的表格键。
    pub fn scroll_table(
        &mut self,
        area_y: f32,
        scroll: f32,
        x: f32,
        y: f32,
        dx: f32,
    ) -> Option<(usize, usize)> {
        let (cx, cy) = (x - self.left, y - (area_y + self.pad - scroll));
        let (block, s, max) = self.scroller_at(cx, cy).filter(|&(.., max)| max > 0.0)?;
        let now = self.hscroll_of(block, s);
        self.hscroll.insert((block, s), (now - dx).clamp(0.0, max));
        Some((block, s))
    }

    /// 上一次绘制时内容区的左边缘（窗口坐标，逻辑像素）。
    pub fn left(&self) -> f32 {
        self.left
    }

    /// 返回上一次绘制时内容区四周的留白（逻辑像素）。
    pub fn pad(&self) -> f32 {
        self.pad
    }

    fn hit(&self, area_y: f32, scroll: f32, x: f32, y: f32) -> Option<Hit> {
        let origin = area_y + self.pad - scroll;
        let (x, y) = (x - self.left, y - origin);
        query::hit_content(
            &self.blocks,
            &self.tops,
            &self.starts,
            &self.ranges,
            &self.blanks,
            x,
            y,
            &|block, item| self.shift(block, item),
        )
    }
}

// All positions are relative to the visible strip after horizontal scrolling.
fn table_reveal_delta(strip: Rect, cell: Option<Rect>, caret: f32, margin: f32) -> f32 {
    let margin = margin.min(strip.w * 0.5);
    let (left, right) = cell
        .filter(|cell| cell.w <= strip.w)
        .map_or((caret - margin, caret + margin), |cell| {
            (cell.x, cell.right())
        });
    (left - strip.x).min(0.0) + (right - strip.right()).max(0.0)
}

#[test]
fn polish_table_reveal_tracks_only_the_caret_in_an_oversized_cell() {
    let strip = Rect::new(15., 0., 300., 24.);
    let wide = Some(Rect::new(-115., 0., 660., 24.));
    for (x, expected) in [(200., 0.), (15., -10.), (318., 13.)] {
        assert_eq!(table_reveal_delta(strip, wide, x, 10.), expected);
    }
    for (x, expected) in [(15., 0.), (215., 0.), (2., -13.), (235., 20.)] {
        let cell = Some(Rect::new(x, 0., 100., 24.));
        assert_eq!(table_reveal_delta(strip, cell, x + 50., 10.), expected);
    }
}
