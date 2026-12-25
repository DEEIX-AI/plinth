//! 无窗口的块级选区、拖拽落点与边缘框选状态。

use std::ops::Range;

use plinth_markdown::blocks::DropTarget;
use plinth_render::Rect;

use crate::{ByteOffset, ByteRange};

/// 临时块级选区（点击/Shift-点击手柄或边缘框选产生；输入或点正文即消散）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockSelection<D> {
    /// 所属宿主文档标识。
    pub doc: D,
    /// 创建该选区时的文档修订号。
    pub revision: u64,
    /// Shift-多选的锚点块字节范围。
    pub anchor: ByteRange,
    /// 已选中的块字节范围列表。
    pub ranges: Vec<ByteRange>,
}

impl<D: Copy + Eq> BlockSelection<D> {
    /// 当前选区是否仍与给定文档和修订号匹配且非空。
    pub fn matches(&self, doc: D, revision: u64) -> bool {
        self.doc == doc && self.revision == revision && !self.ranges.is_empty()
    }

    /// 判断选区是否包含指定的强类型字节范围。
    pub fn contains(&self, range: &ByteRange) -> bool {
        self.ranges.iter().any(|r| r == range)
    }

    /// 判断选区是否包含指定的裸字节范围。
    pub fn contains_raw(&self, range: &Range<usize>) -> bool {
        let typed = ByteOffset::range(range.clone());
        self.contains(&typed)
    }

    /// 以裸 UTF-8 字节范围返回全部选中区间，供底层文本替换接口使用。
    pub fn raw_ranges(&self) -> Vec<Range<usize>> {
        self.ranges.iter().map(ByteOffset::raw_range).collect()
    }
}

/// 块拖拽期间计算出的实时插入线位置与结构上下文。
#[derive(Clone, Debug)]
pub struct DropSlot {
    /// 结构化拖拽落点。
    pub target: DropTarget,
    /// 插入指示线纵坐标（逻辑像素）。
    pub line_y: f32,
    /// 目标缩进层级。
    pub indent_depth: usize,
}

/// 在正文左右空白边缘拖拽框选多块时的状态。
#[derive(Clone, Debug)]
pub struct MarginMarquee<D> {
    /// 所属宿主文档标识。
    pub doc: D,
    /// 开始框选时的文档修订号。
    pub revision: u64,
    /// 指针起点（窗口逻辑坐标）。
    pub start: (f32, f32),
    /// 指针当前位置（窗口逻辑坐标）。
    pub current: (f32, f32),
    /// 起点相对文档内容顶部的纵坐标（逻辑像素）。
    pub start_doc_y: f32,
    /// 当前位置相对文档内容顶部的纵坐标（逻辑像素）。
    pub current_doc_y: f32,
    /// 是否已越过拖拽阈值进入框选态。
    pub active: bool,
}

impl<D> MarginMarquee<D> {
    /// 计算给定文档绘制原点 `origin_y` 下的框选矩形（逻辑像素）。
    pub fn rect(&self, origin_y: f32) -> Rect {
        let x0 = self.start.0.min(self.current.0);
        let x1 = self.start.0.max(self.current.0);
        let sy = origin_y + self.start_doc_y;
        let cy = origin_y + self.current_doc_y;
        let y0 = sy.min(cy);
        let y1 = sy.max(cy);
        Rect::new(x0, y0, (x1 - x0).max(1.0), (y1 - y0).max(1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_selection_matches_and_converts_ranges() {
        let r1 = ByteOffset::range(0..10);
        let r2 = ByteOffset::range(12..24);
        let sel = BlockSelection {
            doc: 7u32,
            revision: 3,
            anchor: r1.clone(),
            ranges: vec![r1.clone(), r2],
        };
        assert!(sel.matches(7, 3));
        assert!(!sel.matches(8, 3));
        assert!(!sel.matches(7, 4));
        assert!(sel.contains(&r1));
        assert!(sel.contains_raw(&(12..24)));
        assert!(!sel.contains_raw(&(0..5)));
        assert_eq!(sel.raw_ranges(), vec![0..10, 12..24]);
    }

    #[test]
    fn margin_marquee_rect_handles_reverse_drag() {
        let marquee = MarginMarquee {
            doc: 1u32,
            revision: 1,
            start: (120.0, 80.0),
            current: (40.0, 20.0),
            start_doc_y: 200.0,
            current_doc_y: 110.0,
            active: true,
        };
        assert_eq!(marquee.rect(30.0), Rect::new(40.0, 140.0, 80.0, 90.0));
    }
}
