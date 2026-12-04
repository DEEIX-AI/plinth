//! 外观设置页的「主题」卡片网格与明暗槽位切换几何。

use plinth_render::Rect;

pub(crate) const SLOT_BAR_H: f32 = 28.0;
pub(crate) const SLOT_BAR_W: f32 = 188.0;
pub(crate) const CARD_COLS: usize = 3;
pub(crate) const CARD_GAP: f32 = 10.0;
pub(crate) const CARD_PREVIEW_H: f32 = 68.0;
pub(crate) const CARD_LABEL_H: f32 = 28.0;
pub(crate) const CARD_H: f32 = CARD_PREVIEW_H + CARD_LABEL_H;
pub(crate) const CARD_RADIUS: f32 = 8.0;
pub(crate) const FOOTER_GAP: f32 = 10.0;

/// 外观页「主题」区的槽位切换条与缩略卡片网格布局。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ThemeGalleryLayout {
    /// 「跟随系统」模式下的浅色 / 深色槽位切换轨道。
    pub slot_bar: Option<Rect>,
    /// 槽位切换轨道的两段：`[浅色, 深色]`。
    pub slot_tabs: Option<[Rect; 2]>,
    /// 3 列排布的主题卡片矩形。
    pub cards: Vec<Rect>,
}

/// 在 `(x, *y)` 处计算槽位切换条与卡片网格，并推进 `*y` 至底部留白前。
pub(crate) fn compute(
    x: f32,
    y: &mut f32,
    group_w: f32,
    theme_auto: bool,
    count: usize,
) -> ThemeGalleryLayout {
    let mut layout = ThemeGalleryLayout::default();
    *y += 12.0;
    if theme_auto {
        let bar = Rect::new(x, *y, SLOT_BAR_W.min(group_w), SLOT_BAR_H);
        let inner = bar.inset(2.0, 2.0);
        let tab_w = (inner.w / 2.0).max(0.0);
        layout.slot_bar = Some(bar);
        layout.slot_tabs = Some([
            Rect::new(inner.x, inner.y, tab_w, inner.h),
            Rect::new(inner.x + tab_w, inner.y, tab_w, inner.h),
        ]);
        *y += SLOT_BAR_H + 10.0;
    }

    if count > 0 {
        let card_w = ((group_w - CARD_GAP * (CARD_COLS - 1) as f32) / CARD_COLS as f32).max(0.0);
        layout.cards.reserve(count);
        for index in 0..count {
            let col = index % CARD_COLS;
            let row = index / CARD_COLS;
            let card_x = x + col as f32 * (card_w + CARD_GAP);
            let card_y = *y + row as f32 * (CARD_H + CARD_GAP);
            layout
                .cards
                .push(Rect::new(card_x, card_y, card_w, CARD_H));
        }
        let rows = count.div_ceil(CARD_COLS);
        *y += rows as f32 * CARD_H + rows.saturating_sub(1) as f32 * CARD_GAP;
    }
    layout
}
