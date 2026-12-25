//! 块级虚拟挂件槽位（批注卡片、AI 修订建议等）的排版分配、命中测试与可见枚举。

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use plinth_render::Rect;

use crate::decorations::{
    Decoration, DecorationId, DecorationKind, DecorationLayer, DecorationSet, WidgetAction,
};

/// 块级虚拟挂件卡片与相邻正文块之间的纵向留白（逻辑像素）。
pub const WIDGET_GAP: f32 = 8.0;

/// 在排版流中预留好纵向空间的块级虚拟挂件槽位（内容坐标系，逻辑像素）。
#[derive(Debug, Clone, PartialEq)]
pub struct LaidWidget {
    /// 对应的装饰标识。
    pub id: DecorationId,
    /// 所属语义层。
    pub layer: DecorationLayer,
    /// 宿主侧渲染与交互用的稳定键。
    pub key: Arc<str>,
    /// 可选默认卡片标题/摘要文字。
    pub label: Arc<str>,
    /// 卡片携带的交互按钮动作列表。
    pub actions: Vec<WidgetAction>,
    /// 锚定到的原文 UTF-8 字节偏移。
    pub source: usize,
    /// 锚定到的顶层块序号（空文档时为 `None`）。
    pub block: Option<usize>,
    /// `true` 表示排在锚定块下方，`false` 表示排在上方。
    pub after: bool,
    /// 相对内容左上角的矩形 `(0.0, top, width, height)`。
    pub rect: Rect,
}

/// 挂件在排版流中的位置。
#[derive(Clone, Copy)]
pub(super) enum WidgetPosition {
    Before(usize),
    After(usize),
    Orphan,
}

/// 排版期间按顶层块分桶的块级挂件集合。
pub(super) struct WidgetBuckets<'a> {
    hash: u64,
    before: HashMap<usize, Vec<&'a Decoration>>,
    after: HashMap<usize, Vec<&'a Decoration>>,
    orphan: Vec<&'a Decoration>,
}

impl<'a> WidgetBuckets<'a> {
    /// 根据装饰层与顶层块字节范围表预先将全部块级挂件分桶。
    pub(super) fn collect(
        decorations: Option<&'a DecorationSet>,
        ranges: &[Range<usize>],
        ordered: usize,
    ) -> Self {
        let hash = decorations.map_or(0, DecorationSet::block_widget_fingerprint);
        let mut before: HashMap<usize, Vec<&'a Decoration>> = HashMap::new();
        let mut after: HashMap<usize, Vec<&'a Decoration>> = HashMap::new();
        let mut orphan: Vec<&'a Decoration> = Vec::new();
        if hash != 0
            && let Some(decorations) = decorations
        {
            for dec in decorations.block_widgets() {
                if let DecorationKind::BlockWidget {
                    after: is_after, ..
                } = &dec.kind
                {
                    if ranges.is_empty() {
                        orphan.push(dec);
                    } else {
                        let source = dec.range.start.0;
                        let block_idx = block_index_for_source(ranges, source, ordered);
                        if *is_after {
                            after.entry(block_idx).or_default().push(dec);
                        } else {
                            before.entry(block_idx).or_default().push(dec);
                        }
                    }
                }
            }
        }
        Self {
            hash,
            before,
            after,
            orphan,
        }
    }

    /// 挂件集合的布局指纹。
    pub(super) fn hash(&self) -> u64 {
        self.hash
    }

    /// 排入指定位置的挂件，返回更新后的纵坐标。
    pub(super) fn place(
        &self,
        position: WidgetPosition,
        width: f32,
        mut y: f32,
        out: &mut Vec<LaidWidget>,
    ) -> f32 {
        let (block, list) = match position {
            WidgetPosition::Before(block) => (Some(block), self.before.get(&block)),
            WidgetPosition::After(block) => (Some(block), self.after.get(&block)),
            WidgetPosition::Orphan => (None, Some(&self.orphan)),
        };
        for dec in list.into_iter().flatten() {
            let DecorationKind::BlockWidget {
                key,
                label,
                actions,
                height,
                after,
            } = &dec.kind
            else {
                continue;
            };
            let h = height.max(0.0);
            let (top, next) = match position {
                WidgetPosition::Before(_) => (y, y + (h + WIDGET_GAP)),
                WidgetPosition::After(_) => {
                    let top = y + WIDGET_GAP;
                    (top, top + h)
                }
                WidgetPosition::Orphan => {
                    let top = if y > 0.0 { y + WIDGET_GAP } else { 0.0 };
                    (top, top + h)
                }
            };
            out.push(LaidWidget {
                id: dec.id,
                layer: dec.layer,
                key: Arc::clone(key),
                label: Arc::clone(label),
                actions: actions.clone(),
                source: dec.range.start.0,
                block,
                after: *after,
                rect: Rect::new(0.0, top, width, h),
            });
            y = next;
        }
        y
    }
}

/// Move review cards within a top-level list into the list's own flow.
/// Other widget layers and cards for the first row stay before the block.
pub(super) fn list_gaps(
    widgets: &mut [LaidWidget],
    block: &plinth_markdown::Block,
    start: usize,
    top: &mut f32,
) -> Vec<(usize, f32)> {
    let plinth_markdown::Block::List(_, items) = block else {
        return Vec::new();
    };
    if widgets.is_empty() || items.len() < 2 || items.iter().any(|item| item.meta.is_none()) {
        return Vec::new();
    }
    let index = |w: &LaidWidget| {
        if w.layer != DecorationLayer::Review {
            return 0;
        }
        let offset = w.source.saturating_sub(start);
        items
            .partition_point(|item| item.meta.as_ref().is_some_and(|m| m.range.end <= offset))
            .min(items.len() - 1)
    };
    let mut y = widgets[0].rect.y;
    widgets.sort_by_key(index);
    let mut gaps = Vec::new();
    for w in widgets {
        let item = index(w);
        let height = w.rect.h + WIDGET_GAP;
        if item == 0 {
            w.rect.y = y;
            y += height;
        } else {
            gaps.push((item, height));
        }
    }
    *top = y;
    gaps
}

/// 有序正文只需检查起点不晚于 source 的最后一块，再查重排到文末的脚注。
fn block_index_for_source(ranges: &[Range<usize>], source: usize, ordered: usize) -> usize {
    let prev = ranges[..ordered]
        .partition_point(|range| range.start <= source)
        .checked_sub(1);
    if ordered == ranges.len() {
        return prev.unwrap_or(0);
    }
    // 优先取最后一个包含该位置的块，再取恰好在此结束的块，最后取最近的前置块。
    prev.into_iter()
        .chain(ordered..ranges.len())
        .filter(|&i| ranges[i].start <= source)
        .max_by_key(|&i| match ranges[i].end.cmp(&source) {
            std::cmp::Ordering::Greater => (2, 0),
            std::cmp::Ordering::Equal => (1, 0),
            std::cmp::Ordering::Less => (0, ranges[i].start),
        })
        .unwrap_or(0)
}

/// 排版结果持有的块级挂件槽位集合与查询接口。
pub(super) struct WidgetSlots {
    items: Vec<LaidWidget>,
    hash: u64,
}

impl WidgetSlots {
    /// 由已完成排版的槽位列表与布局指纹构造。
    pub(super) fn new(items: Vec<LaidWidget>, hash: u64) -> Self {
        Self { items, hash }
    }

    /// 是否包含至少一个块级挂件槽位。
    pub(super) fn has_any(&self) -> bool {
        !self.items.is_empty()
    }

    /// 块级挂件槽位总数。
    pub(super) fn len(&self) -> usize {
        self.items.len()
    }

    /// 布局指纹（无挂件时恒为 `0`）。
    pub(super) fn fingerprint(&self) -> u64 {
        self.hash
    }

    /// 按装饰标识查找对应的已排版块级挂件槽位。
    pub(super) fn find_by_id(&self, id: DecorationId) -> Option<&LaidWidget> {
        self.items.iter().find(|w| w.id == id)
    }

    /// 返回内容坐标 `(cx, cy)` 命中的块级虚拟挂件槽位（利用纵向单调性做 $O(\log W)$ 检索）。
    pub(super) fn hit(&self, cx: f32, cy: f32) -> Option<&LaidWidget> {
        let start = self.items.partition_point(|w| w.rect.bottom() <= cy);
        for w in &self.items[start..] {
            if w.rect.y > cy {
                break;
            }
            if w.rect.contains(cx, cy) {
                return Some(w);
            }
        }
        None
    }

    /// 若第 `block` 块下方存在 `after` 块级虚拟挂件，返回首个挂件的上边缘（相对内容顶部）。
    pub(super) fn top_after(&self, block: usize) -> Option<f32> {
        self.items
            .iter()
            .filter(|w| w.block == Some(block) && w.after)
            .map(|w| w.rect.y)
            .min_by(f32::total_cmp)
    }

    /// 块级虚拟挂件总数（内部方法供局部增量刷新顺延纵坐标）。
    pub(super) fn shift_blocks(&mut self, block_shifts: &[(usize, f32)]) {
        for &(block, dy) in block_shifts {
            if dy.abs() > 0.0 {
                for widget in &mut self.items {
                    let after = match widget.block {
                        Some(b) => b > block || (b == block && widget.after),
                        None => true,
                    };
                    if after {
                        widget.rect.y += dy;
                    }
                }
            }
        }
    }

    /// 指定的顶层块上是否挂载了任意块级虚拟挂件。
    pub(super) fn has_widget_on_block(&self, block: usize) -> bool {
        self.items.iter().any(|w| w.block == Some(block))
    }

    /// 指定顶层块上方挂件槽位（含间隔）占用的总高度。
    pub(super) fn height_before(&self, block: usize) -> f32 {
        self.items
            .iter()
            .filter(|w| w.block == Some(block) && !w.after)
            .map(|w| w.rect.h + WIDGET_GAP)
            .sum()
    }

    /// 指定顶层块下方挂件槽位（含间隔）占用的总高度。
    pub(super) fn height_after(&self, block: usize) -> f32 {
        self.items
            .iter()
            .filter(|w| w.block == Some(block) && w.after)
            .map(|w| WIDGET_GAP + w.rect.h)
            .sum()
    }

    /// 校验当前挂件集合与新装饰集合是否一一对应（数量、标识、所属块、前后侧与高度均未变），
    /// 满足条件时可在单块增量快路径中仅平移纵坐标并同步文案/源码偏移。
    pub(super) fn can_patch_in_place(
        &self,
        decorations: Option<&DecorationSet>,
        new_ranges: &[Range<usize>],
        new_ordered: usize,
    ) -> bool {
        let Some(decs) = decorations else {
            return !self.has_any();
        };
        if !self.has_any() && !decs.has_block_widgets() {
            return true;
        }
        if new_ranges.is_empty() {
            return false;
        }
        let mut iter = decs.block_widgets();
        for old_w in &self.items {
            let Some(dec) = iter.next() else {
                return false;
            };
            let DecorationKind::BlockWidget { height, after, .. } = &dec.kind else {
                return false;
            };
            if old_w.id != dec.id
                || old_w.layer != dec.layer
                || old_w.after != *after
                || (height.max(0.0) - old_w.rect.h).abs() != 0.0
            {
                return false;
            }
            let block_idx = block_index_for_source(new_ranges, dec.range.start.0, new_ordered);
            if old_w.block != Some(block_idx) {
                return false;
            }
        }
        iter.next().is_none()
    }

    /// 在单块增量快路径提交时平移挂件纵坐标，并同步装饰指纹、源码锚点与展示字段。
    pub(super) fn commit_patch(
        &mut self,
        decorations: Option<&DecorationSet>,
        new_hash: u64,
        block_shifts: &[(usize, f32)],
    ) {
        self.shift_blocks(block_shifts);
        self.hash = new_hash;
        if new_hash == 0 {
            return;
        }
        if let Some(decs) = decorations {
            for (w, dec) in self.items.iter_mut().zip(decs.block_widgets()) {
                if let DecorationKind::BlockWidget {
                    key,
                    label,
                    actions,
                    ..
                } = &dec.kind
                {
                    w.source = dec.range.start.0;
                    w.key = Arc::clone(key);
                    w.label = Arc::clone(label);
                    w.actions.clone_from(actions);
                }
            }
        }
    }

    /// 枚举与视口裁剪区 `clip` 相交的块级挂件及其窗口坐标系矩形（$O(\log W + K)$）。
    pub(super) fn visible(
        &self,
        left: f32,
        origin_y: f32,
        clip: Rect,
    ) -> impl Iterator<Item = (&LaidWidget, Rect)> {
        let top = clip.y - origin_y;
        let bottom = clip.bottom() - origin_y;
        let start = self.items.partition_point(|w| w.rect.bottom() <= top);
        let end = self.items.partition_point(|w| w.rect.y < bottom).max(start);
        self.items[start..end].iter().filter_map(move |widget| {
            let r = Rect::new(
                left + widget.rect.x,
                origin_y + widget.rect.y,
                widget.rect.w,
                widget.rect.h,
            );
            (r.bottom() > clip.y && r.y < clip.bottom() && r.h > 0.0).then_some((widget, r))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scroll_pacing_widget_anchors_match_full_scan_with_footnotes() {
        let ranges = [10..18, 20..24, 24..24, 37..54, 80..80, 3..8, 28..35, 13..16];
        let ordered = super::super::Laid::ordered_prefix(&ranges);
        assert_eq!(ordered, 5);
        for source in 0..=81 {
            let expected = ranges
                .iter()
                .rposition(|r| r.contains(&source))
                .or_else(|| ranges.iter().rposition(|r| r.end == source))
                .or_else(|| {
                    (0..ranges.len())
                        .filter(|&i| ranges[i].start <= source)
                        .max_by_key(|&i| ranges[i].start)
                })
                .unwrap_or(0);
            assert_eq!(
                block_index_for_source(&ranges, source, ordered),
                expected,
                "byte {source}"
            );
        }
    }

    #[test]
    fn places_widgets_in_source_reordered_blocks_and_empty_documents() {
        let mut decorations = DecorationSet::new();
        for (id, source, after) in [(1, 25, false), (2, 5, true)] {
            decorations.upsert(Decoration::block_widget(
                DecorationId(id),
                DecorationLayer::Annotation,
                crate::ByteOffset(source),
                "note",
                16.0,
                after,
            ));
        }
        let ranges = [20..30, 40..50, 100..100, 0..10];
        let buckets = WidgetBuckets::collect(Some(&decorations), &ranges, 3);
        let mut items = Vec::new();
        let end = buckets.place(WidgetPosition::Before(0), 100.0, 12.0, &mut items);
        assert_eq!(
            (items[0].id, items[0].rect.y, end),
            (DecorationId(1), 12.0, 36.0)
        );
        let end = buckets.place(WidgetPosition::After(3), 100.0, 50.0, &mut items);
        assert_eq!(
            (items[1].id, items[1].rect.y, end),
            (DecorationId(2), 58.0, 74.0)
        );

        let buckets = WidgetBuckets::collect(Some(&decorations), &[], 0);
        items.clear();
        let end = buckets.place(WidgetPosition::Orphan, 100.0, 0.0, &mut items);
        assert_eq!(
            items
                .iter()
                .map(|item| (item.block, item.rect.y))
                .collect::<Vec<_>>(),
            [(None, 0.0), (None, 24.0)]
        );
        assert_eq!(end, 40.0);
    }
}
