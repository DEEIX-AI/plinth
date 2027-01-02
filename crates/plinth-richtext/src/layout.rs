//! Markdown 预览的排版结果与位置查询。
//!
//! [`Laid`] 是整篇文档的排版结果，由 [`Laid::build`] 按顶层块生成并缓存：文字变化时只重排变化的
//! 块，宽度、字号、配色或图片大小变化时整篇重排。位置查询在预览坐标与原文位置之间换算，
//! 供点击、选择、滚动同步和可编辑的预览使用。本模块不依赖 `App`，绘制在
//! `view::preview::markdown` 中。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use plinth_render::{Color, Rect};
use plinth_typeset::LaidBlock;

use crate::decorations::DecorationId;
use crate::mapping::LayoutLiveKey;

mod access;
mod anchors;
mod blanks;
mod build;
mod incremental;
mod motion;
mod query;
mod types;
mod visible;
mod widgets;

pub use anchors::{ResolvedAnchor, resolve_markdown_anchor};
use blanks::BlankGaps;
pub(crate) use blanks::blank_separator_at;
pub use build::{Building, LayoutBudget};
pub use motion::{Before, Fading, Leaving, Moves};
pub use plinth_typeset::{Memo, TextDirection};
pub use types::{
    BASE_RATIO, Key, LAYOUT_BUDGET, Later, LayoutInput, MAX_WIDTH, NARROW_WIDTH, NEAR_BLOCKS, Near,
    PAD, PAD_NARROW, PAD_X, PAD_X_MEDIUM, PAD_X_NARROW, Point, SHED_BLOCKS, WIDE_WIDTH,
    horizontal_pad, interpolate, line_box,
};
pub use visible::VisibleHits;
use widgets::WidgetSlots;
pub use widgets::{LaidWidget, WIDGET_GAP};

/// 排版完成的文档。
pub struct Laid {
    /// 本次排版使用的外部条件键。
    pub key: Key,
    /// 正文排版所用的实际行框，含字体度量撑高的部分。
    pub body_line: plinth_typeset::TextLine,
    /// 排版依据的解析结果（`Arc` 的地址），换了说明文字改了。
    pub source: usize,
    /// 建立排版时可否按当前原文测量块间和块内可写行。临时预览可能只画了正文。
    source_rows: bool,
    /// 各顶层块：内容哈希和排版结果。
    blocks: Vec<(u64, Arc<LaidBlock>)>,
    /// 各顶层块的上边缘（相对内容顶部）。
    tops: Vec<f32>,
    /// 各顶层块的文字在整份文字（各块的 [`LaidBlock::text`] 连起来）里从第几个字符开始。
    starts: Vec<usize>,
    /// 整份文字的字符数。
    chars: usize,
    /// 各顶层块在原文里从第几行开始（见 `Markdown::lines`），分栏对齐滚动用。
    lines: Vec<usize>,
    /// 各顶层块在原文中的字节范围（见 `Markdown::ranges`），预览与原文互相定位用。
    ranges: Vec<std::ops::Range<usize>>,
    /// 可二分查找的有序前缀长度，实时编辑替换区间后也要重新确定。
    ordered_ranges: usize,
    /// 块间与文末可编辑空行槽位集合。
    blanks: BlankGaps,
    /// 文末虚拟段落的缩进和相对正文底部的光标上边距。
    pub(crate) next_paragraph: (f32, f32),
    /// 排版时光标所在的叶子块，见 [`LayoutLiveKey`]。
    ///
    /// 不能编辑时为 `None`；光标换了叶子块（表格里换了一格）、或者打了字，这一块要重排。
    live: Option<LayoutLiveKey>,
    /// 上一次找的光标位置和结果（见 [`Laid::point_of`]）：滚动时光标不动，不必每帧在大块里再找。
    caret: std::cell::Cell<Option<CachedCaret>>,
    /// 这一帧画在上一显示行末尾的光标位置（原文字节偏移）。
    drawn_upstream: Option<usize>,
    /// 内容总高度。
    pub height: f32,
    /// 上一次画的时候内容的左边缘（窗口坐标，逻辑像素），鼠标定位用。
    left: f32,
    /// 上一次画的时候内容四周的留白（逻辑像素），鼠标定位用。
    pad: f32,
    /// 超宽表格可横向滚动展开到的可视左右边界（内容坐标，相对于 `self.left`）。
    bleed_left: f32,
    bleed_right: f32,
    /// 比正文宽的表格的横向滚动位置（逻辑像素）：键为（顶层块序号，块中表格的序号，见
    /// [`LaidBlock::scrollers`]）。重排后按序号沿用。
    hscroll: HashMap<(usize, usize), f32>,
    /// 远端块恢复绘制内容时，沿用排版时的开关序号。
    toggle_repeats: types::ToggleRepeats,
    /// 上一次横向滚动使其可见的光标位置（原文字节偏移），见 [`Laid::follow_caret`]。
    followed: Option<usize>,
    /// 各顶层块是否仍沿用旧条件下的排版结果（见 [`Later`]）；全部按当前条件排好时为空。
    stale: Vec<bool>,
    /// 排版时保留了排版结果的范围（见 [`Near`]）；文档不长、全部保留时为 `None`。
    near: Option<Near>,
    /// 本次排版在块间预留出的块级虚拟挂件槽位集合。
    widgets: WidgetSlots,
    /// 本次排版使用的自定义表格列宽版本号。
    table_widths_rev: u64,
    /// 当前排版中是否任意块处于源码抽屉打开态，供快路径跳过全篇块扫描。
    has_open_drawer: bool,
    /// 被标题折叠隐藏的顶层块掩码（全部可见时为空）。
    hidden: Vec<bool>,
    /// 标题折叠状态版本号，用于在复用排版缓存时检测折叠变更。
    hidden_blocks_rev: u64,
}

/// 表格列宽和上一段的续行归属都可能在当前块原文不变时改变排版。
fn block_layout_hash(hash: u64, widths: Option<&[f32]>, continued: bool) -> u64 {
    if widths.is_none() && !continued {
        return hash;
    }
    plinth_typeset::memo_key(|h| {
        std::hash::Hash::hash(&(hash, continued), h);
        for &w in widths.unwrap_or_default() {
            std::hash::Hash::hash(&w.to_bits(), h);
        }
    })
}

#[derive(Clone, Copy)]
struct CachedCaret {
    source: usize,
    upstream: bool,
    point: Option<Point>,
}

impl Laid {
    /// 是否仍有沿用旧结果的块。
    pub fn pending(&self) -> bool {
        !self.stale.is_empty()
    }

    /// 检查 `range` 内是否仍有沿用旧结果的块。
    pub fn has_stale_in(&self, range: std::ops::Range<usize>) -> bool {
        range
            .into_iter()
            .any(|i| self.stale.get(i).copied().unwrap_or(false))
    }

    /// 排版时保留了绘制项的范围。
    pub fn near(&self) -> Option<&Near> {
        self.near.as_ref()
    }

    /// 第 `index` 个顶层块是否被标题折叠隐藏。
    pub fn is_block_hidden(&self, index: usize) -> bool {
        self.hidden.get(index).copied().unwrap_or(false)
    }

    /// 本次排版使用的标题折叠状态版本号。
    pub fn hidden_blocks_rev(&self) -> u64 {
        self.hidden_blocks_rev
    }

    fn visible_block_near(&self, mut i: usize) -> Option<usize> {
        if self.blocks.is_empty() {
            return None;
        }
        i = i.min(self.blocks.len() - 1);
        if self.hidden.is_empty() || !self.is_block_hidden(i) {
            return Some(i);
        }
        let mut back = i;
        while back > 0 {
            back -= 1;
            if !self.is_block_hidden(back) {
                return Some(back);
            }
        }
        let mut fwd = i + 1;
        while fwd < self.blocks.len() {
            if !self.is_block_hidden(fwd) {
                return Some(fwd);
            }
            fwd += 1;
        }
        None
    }

    /// 空白行可能已有全部行框，但光标会把所属叶子的可编辑范围延伸到当前行。
    /// 即使不必重新量字，也不能让点击、导航沿用上一次的字节范围。
    pub fn matches_live(&self, live: Option<&LayoutLiveKey>) -> bool {
        self.live.as_ref() == live
            || self
                .live
                .as_ref()
                .zip(live)
                .and_then(|(old, next)| old.gap_move(next))
                .is_some_and(|(from, to)| self.blanks.same_prose_gap(from.0, to.0))
    }

    /// 当前帧条件、源码、光标状态、块级挂件指纹与保留范围是否全部命中缓存。
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    pub fn matches_frame(
        &self,
        key: Key,
        source: usize,
        live: Option<&LayoutLiveKey>,
        widgets_hash: u64,
        table_widths_rev: u64,
        hidden_blocks_rev: u64,
        near: &Near,
        view_h: f32,
    ) -> bool {
        self.key == key
            && self.source == source
            && self.matches_live(live)
            && self.widgets.fingerprint() == widgets_hash
            && self.table_widths_rev == table_widths_rev
            && self.hidden_blocks_rev == hidden_blocks_rev
            && !self.pending()
            && self
                .near
                .as_ref()
                .is_none_or(|kept| kept.covers(near, view_h))
    }

    /// 是否只是续排上一帧未完的块或更新保留范围（条件、源码、光标、挂件、自定义列宽、折叠状态均未变）。
    pub fn can_resume(
        &self,
        key: Key,
        source: usize,
        live: Option<&LayoutLiveKey>,
        widgets_hash: u64,
        table_widths_rev: u64,
        hidden_blocks_rev: u64,
    ) -> bool {
        self.key == key
            && self.source == source
            && self.live.as_ref() == live
            && self.widgets.fingerprint() == widgets_hash
            && self.table_widths_rev == table_widths_rev
            && self.hidden_blocks_rev == hidden_blocks_rev
    }

    /// 当前排版是否包含任意块级虚拟挂件槽位。
    pub fn has_widgets(&self) -> bool {
        self.widgets.has_any()
    }

    /// 本次排版预留出的块级虚拟挂件槽位数量。
    pub fn widget_count(&self) -> usize {
        self.widgets.len()
    }

    /// 按装饰标识查找对应的已排版块级虚拟挂件槽位。
    pub fn widget_by_id(&self, id: DecorationId) -> Option<&LaidWidget> {
        self.widgets.find_by_id(id)
    }

    /// 枚举与视口裁剪区 `clip` 相交的块级虚拟挂件槽位及其窗口坐标系矩形。
    pub fn visible_widgets(
        &self,
        left: f32,
        origin_y: f32,
        clip: Rect,
    ) -> impl Iterator<Item = (&LaidWidget, Rect)> {
        self.widgets.visible(left, origin_y, clip)
    }

    /// 返回窗口坐标 `(x, y)` 命中的块级虚拟挂件槽位（若存在）。
    pub fn widget_at(&self, area_y: f32, scroll: f32, x: f32, y: f32) -> Option<&LaidWidget> {
        self.widgets
            .hit(x - self.left, y - (area_y + self.pad - scroll))
    }

    /// 若第 `block` 块下方存在 `after` 块级虚拟挂件，返回首个挂件的上边缘（相对内容顶部）。
    pub fn widget_top_after(&self, block: usize) -> Option<f32> {
        self.widgets.top_after(block)
    }

    /// 写入本帧的排版位置与折行归属；留白或归属变化时清除缓存的光标坐标。
    pub fn place(&mut self, left: f32, pad: f32, upstream: Option<usize>) {
        if self.drawn_upstream != upstream || (self.pad - pad).abs() >= 0.01 {
            self.caret.set(None);
        }
        self.left = left;
        self.pad = pad;
        self.drawn_upstream = upstream;
    }

    /// 设置本帧编辑区可视边界（内容坐标，相对于 `self.left`），供超宽表格全宽度横向滚动。
    pub fn set_viewport(&mut self, left_edge: f32, right_edge: f32) {
        self.bleed_left = left_edge.min(0.0);
        self.bleed_right = right_edge.max(self.key.width);
    }

    /// 内容一栏的左右边界（窗口横坐标，逻辑像素）。
    pub fn column_bounds(&self) -> (f32, f32) {
        (self.left, self.left + self.key.width)
    }

    /// 给定区域顶边 `area_y` 与滚动量 `scroll`，返回内容顶边在窗口中的纵坐标。
    pub fn origin_y(&self, area_y: f32, scroll: f32) -> f32 {
        area_y + self.pad - scroll
    }

    /// 把相对预览顶部的纵坐标 `y` 换算为相对首块顶边的内容坐标（减去上留白）。
    pub fn content_y(&self, y: f32) -> f32 {
        y - self.pad
    }

    /// 正文字号对应的一行高度。虚拟尾段与无文字光标的键盘选中对象共用。
    pub fn body_line_height(&self) -> f32 {
        line_box(0.0, self.key.base).1
    }

    /// 正文末尾（含上留白、不含下留白）相对预览顶部的纵坐标。
    pub fn body_bottom(&self) -> f32 {
        self.height + self.pad
    }

    /// 当时的解析和可编辑原文一致，已经处理了可写空行。即使稍后接到
    /// 更新的解析，旧画面中省略的空行也不能通过简单的坐标平移补回。
    pub fn has_source_rows(&self) -> bool {
        self.source_rows
    }

    /// 光标所在叶子块对应的文档版本号；不在实时编辑态时为 `None`。
    pub fn live_revision(&self) -> Option<u64> {
        self.live.as_ref().map(|k| k.revision)
    }

    /// 光标所在叶子块上一次排版使用的输入法组合文字；不在实时编辑态时为 `None`。
    pub fn live_preedit(&self) -> Option<&str> {
        self.live.as_ref().map(|k| k.preedit.as_str())
    }

    /// 判断本次重排是否仅来自实时输入（文档版本号变化或输入法组合文字变化）。
    pub fn is_typing_update(
        &self,
        current_rev: Option<u64>,
        live_key: Option<&LayoutLiveKey>,
    ) -> bool {
        self.live_revision()
            .is_some_and(|rev| Some(rev) != current_rev)
            || self
                .live_preedit()
                .is_some_and(|prev| live_key.is_some_and(|k| prev != k.preedit.as_str()))
    }

    /// 按顺序枚举各顶层块的（序号，上边缘，排版结果）。
    pub fn iter_blocks(&self) -> impl Iterator<Item = (usize, f32, &LaidBlock)> {
        self.blocks
            .iter()
            .zip(&self.tops)
            .enumerate()
            .map(|(i, ((_, block), &top))| (i, top, block.as_ref()))
    }

    /// 枚举与视口相交的块，包含恰好接触上、下边缘的块，供悬停控件命中测试。
    pub fn visible_blocks(
        &self,
        origin: f32,
        top: f32,
        bottom: f32,
    ) -> impl Iterator<Item = (usize, f32, &LaidBlock)> {
        let first = self
            .tops
            .partition_point(|&y| origin + y < top)
            .saturating_sub(1);
        self.iter_blocks()
            .skip(first)
            .take_while(move |&(_, y, _)| origin + y <= bottom)
            .filter(move |&(_, y, block)| origin + y + block.height >= top)
    }

    /// 返回第 `index` 个顶层块的排版结果。
    pub fn block_at(&self, index: usize) -> Option<&LaidBlock> {
        self.blocks.get(index).map(|(_, block)| block.as_ref())
    }

    /// 顶层块数量。
    pub fn block_count(&self) -> usize {
        self.blocks.len()
    }

    /// 复制顶层块列表供分帧排版沿用。
    pub fn clone_blocks(&self) -> Vec<(u64, Arc<LaidBlock>)> {
        self.blocks.clone()
    }

    /// 消费自身并取出顶层块列表。
    pub fn into_blocks(self) -> Vec<(u64, Arc<LaidBlock>)> {
        self.blocks
    }

    /// 若启用了远块卸载，清理排版缓存中不再使用的条目。
    pub fn sweep_memo(&self, memo: &mut Memo) {
        if self.near.is_some() {
            memo.keep_only(self.blocks.iter().map(|(_, block)| &*block.memo));
        }
    }

    /// 各顶层块的上边缘（相对内容顶部，逻辑像素）。
    pub fn tops(&self) -> &[f32] {
        &self.tops
    }

    /// 第 `index` 块的上边缘（相对内容顶部，逻辑像素）。
    pub fn top(&self, index: usize) -> f32 {
        self.tops[index]
    }

    /// 第 `index` 块的上边缘到下一块上边缘（末块到文末）的区间（逻辑像素）。
    pub fn block_span_y(&self, index: usize) -> Option<(f32, f32)> {
        let top = *self.tops.get(index)?;
        let bottom = self.tops.get(index + 1).copied().unwrap_or(self.height);
        Some((top, bottom))
    }

    /// 返回纵坐标 `y`（相对内容顶部）所在的顶层块序号。
    pub fn block_at_y(&self, y: f32) -> Option<usize> {
        let i = self.tops.partition_point(|&top| top <= y).checked_sub(1)?;
        self.visible_block_near(i)
    }

    /// 第 `index` 块的上沿到下一块上沿的距离（逻辑像素）。
    pub fn room_below(&self, index: usize) -> f32 {
        let top = self.tops[index];
        self.tops
            .get(index + 1)
            .map_or(self.blocks[index].1.height, |next| next - top)
    }

    /// 返回视口顶边 `view_top` 下首个可能需要绘制的顶层块序号。
    pub fn first_visible_block(&self, origin_y: f32, view_top: f32) -> usize {
        let i = self
            .tops
            .partition_point(|&t| origin_y + t <= view_top)
            .saturating_sub(1);
        self.visible_block_near(i).unwrap_or(0)
    }

    /// 字符选区 `a..b` 覆盖的顶层块范围（前后各多留一块）。
    pub fn block_range_for_selection(&self, a: usize, b: usize) -> std::ops::Range<usize> {
        let block = |at: usize| self.starts.partition_point(|&s| s <= at).saturating_sub(1);
        block(a.min(b)).saturating_sub(1)..block(a.max(b)) + 2
    }

    /// 第 `index` 块的文字在整份文字里的起始字符偏移。
    pub fn block_start(&self, index: usize) -> usize {
        self.starts[index]
    }

    /// 第 `index` 块在原文中的字节范围。
    pub fn block_range(&self, index: usize) -> Option<&std::ops::Range<usize>> {
        self.ranges.get(index)
    }

    /// 返回第 `block` 块第 `item` 项图片的原文开头、所在块结尾，以及是否位于块开头。
    pub fn image_source_at(&self, block: usize, item: usize) -> Option<(usize, usize, bool)> {
        let at = self.blocks.get(block)?.1.image_source(item)? as usize;
        let range = self.ranges.get(block)?;
        Some((range.start + at, range.end, at == 0))
    }

    /// 是否有任意块已排入输入法组字文字。
    pub fn has_preedit(&self) -> bool {
        self.blocks.iter().any(|(_, b)| b.has_preedit())
    }

    /// 记录各块在滚动位置 `scroll` 下的当前绘制位置，供重排后计算过渡动画。
    pub fn snapshot_before(
        &self,
        scroll: f32,
        offset: impl Fn(usize) -> f32,
        current_revision: Option<u64>,
    ) -> Before {
        Before::capture(
            &self.blocks,
            &self.tops,
            scroll,
            offset,
            self.live.as_ref().map(|k| k.revision).or(current_revision),
        )
    }

    /// 计算从重排前 `before` 过渡到当前排版所需的各块偏移与淡入项。
    pub fn motion_from(&self, before: &Before, scroll: f32, muted: Color, slide: bool) -> Moves {
        before.motion_to(
            &self.blocks,
            &self.tops,
            self.live.as_ref().map(|k| k.revision),
            scroll,
            muted,
            slide,
        )
    }

    /// 返回内容坐标 `y` 所在的顶层块，以及 `y` 到该块上边缘的距离（逻辑像素）。
    pub fn place_at(&self, y: f32) -> Option<(usize, f32)> {
        let raw = self.tops.partition_point(|&t| t <= y).checked_sub(1)?;
        let i = self.visible_block_near(raw)?;
        Some((i, y - self.tops[i]))
    }

    /// 返回与内容坐标 `from` 到 `to` 相交的顶层块。
    pub fn blocks_in(&self, from: f32, to: f32) -> std::ops::Range<usize> {
        let first = self.tops.partition_point(|&t| t <= from).saturating_sub(1);
        first..self.tops.partition_point(|&t| t < to).max(first)
    }

    /// 返回已按当前条件排好的块。
    pub fn fresh(&self) -> Vec<(u64, Arc<LaidBlock>)> {
        if !self.pending() {
            return self.blocks.clone();
        }
        let fresh = |i: &usize| !self.stale.get(*i).copied().unwrap_or(false);
        let blocks = (0..self.blocks.len()).filter(fresh);
        blocks.map(|i| self.blocks[i].clone()).collect()
    }

    /// 排版结果里是否有任意顶层块用到了 `paths` 中的图片。
    pub fn uses_any_image(&self, paths: &[PathBuf]) -> bool {
        !paths.is_empty() && self.blocks.iter().any(|(_, b)| b.uses_any(paths))
    }
}
