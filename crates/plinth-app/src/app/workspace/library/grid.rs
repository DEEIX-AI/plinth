//! 笔记库主页响应式网格与紧凑列表视图几何模型，以及点击命中目标定义。

use super::Card;
use crate::app::Rect;

pub(crate) const GRID_TOP: f32 = 78.0;
pub(crate) const LIST_ROW_H: f32 = 40.0;
const LIST_ROW_GAP: f32 = 2.0;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(crate) enum LibraryTarget {
    Root,
    ViewMode(bool),
    Card(usize),
    NewInFolder(usize),
    FolderMenu(usize),
}

/// 响应式卡片网格 / 紧凑列表视图的统一几何；绘图、拖拽和滚动共用同一组尺寸。
pub(crate) struct Grid {
    pub(crate) body: Rect,
    pub(crate) cols: usize,
    pub(crate) width: f32,
    pub(crate) paper: f32,
    pub(crate) height: f32,
    pub(crate) gap: f32,
    pub(crate) list: bool,
}

impl Grid {
    pub(crate) fn for_mode(area: Rect, cards: &[Card], list: bool) -> Self {
        if list {
            let inset = (area.w * 0.25).min(24.0);
            let body = Rect::new(
                area.x + inset,
                area.y + GRID_TOP,
                (area.w - 2.0 * inset).max(0.0),
                (area.h - GRID_TOP).max(0.0),
            );
            return Self {
                body,
                cols: 1,
                width: body.w,
                paper: LIST_ROW_H,
                height: LIST_ROW_H,
                gap: LIST_ROW_GAP,
                list: true,
            };
        }
        Self::for_cards(area, cards.iter().any(Card::is_folder))
    }

    pub(crate) fn for_cards(area: Rect, has_folders: bool) -> Self {
        // Quiet MD home.rs: 24px page margins, a 5:6 paper, and extra room around folders.
        let inset = (area.w * 0.25).min(24.0);
        let body = Rect::new(
            area.x + inset,
            area.y + GRID_TOP,
            (area.w - 2.0 * inset).max(0.0),
            (area.h - GRID_TOP).max(0.0),
        );
        let gap = if has_folders { 24.0 } else { 16.0 };
        let capacity = |width: f32| ((body.w + gap) / (width + gap)).floor() as usize;
        let cols = if capacity(200.0) >= 4 {
            capacity(240.0).max(4)
        } else {
            capacity(160.0).clamp(1, 3)
        };
        let width = ((body.w - gap * (cols - 1) as f32) / cols as f32).floor();
        let paper = (width * 1.2).max(1.0);
        let height = if has_folders { paper / 0.94 } else { paper };
        Self {
            body,
            cols,
            width,
            paper,
            height,
            gap,
            list: false,
        }
    }

    pub(crate) fn card(&self, index: usize, scroll: f32, folder: bool) -> Rect {
        let height = if self.list || folder {
            self.height
        } else {
            self.paper
        };
        Rect::new(
            self.body.x + (index % self.cols) as f32 * (self.width + self.gap),
            self.body.y + (index / self.cols) as f32 * (self.height + self.gap) + self.height
                - height
                - scroll,
            self.width,
            height,
        )
    }

    pub(crate) fn visible(&self, count: usize, scroll: f32) -> std::ops::Range<usize> {
        let stride = self.height + self.gap;
        let first = (scroll / stride).floor() as usize * self.cols;
        let end = ((scroll + self.body.h) / stride).ceil() as usize * self.cols;
        first.min(count)..end.min(count)
    }

    pub(crate) fn content_height(&self, count: usize) -> f32 {
        count.div_ceil(self.cols) as f32 * (self.height + self.gap)
    }

    pub(crate) fn max_scroll(&self, count: usize) -> f32 {
        (self.content_height(count) - self.body.h).max(0.0)
    }

    /// Covers the same vertical span as the tiles but hugs the editor edge.
    pub(crate) fn scroll_track(&self, editor: Rect) -> Rect {
        Rect::new(editor.x, self.body.y, editor.w, self.body.h)
    }
}
