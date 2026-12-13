//! 卡片底面、内嵌底面与圆角状态徽标组件。

use std::borrow::Cow;

use plinth_render::{Color, FontKind, Frame, Rect, rounded_outline};

use super::Theme;
use crate::layout::TextBasis;
use crate::node::{Node, hstack, text};

/// 徽标（Pill / Badge）色调分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadgeTone {
    /// 中性辅助色（用于次要标签或信息计数）。
    Neutral,
    /// 强调色（用于推荐、当前状态或高亮提示）。
    Accent,
    /// 成功色（用于已完成或健康状态）。
    Success,
}

/// 在 `rect` 内绘制圆角分组卡片底面、1 像素发丝轮廓线与浅色底缘轻投影线。
pub fn paint_card_surface(frame: &mut Frame<'_>, theme: &Theme, rect: Rect, clip: Rect) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    if !theme.dark {
        let lift = Rect::new(rect.x + 2.0, rect.bottom(), (rect.w - 4.0).max(0.0), 1.0);
        frame.rect_clipped(lift, Color::hex(0x000000).alpha(0.025), 0.5, clip);
    }
    frame.rect_clipped(rect, theme.surface, theme.card_radius, clip);
    let outline = rounded_outline(rect.x, rect.y, rect.w, rect.h, theme.card_radius);
    frame.stroke(&outline, 1.0, theme.surface_border, clip);
}

/// 构造卡片底面装饰容器节点：按 [`Theme::surface`]、[`Theme::card_radius`] 与 [`Theme::surface_border`]
/// 绘制卡片外框并容纳 `child`。
pub fn card_surface<'a, A>(theme: &Theme, child: Node<'a, A>) -> Node<'a, A> {
    crate::node::vstack()
        .bg(theme.surface)
        .rounded(theme.card_radius)
        .border(1.0, theme.surface_border)
        .child(child)
}

/// 绘制卡片内部嵌入底面（如分组内的块级底槽与代码块轮廓）。
pub fn paint_inset_surface(
    frame: &mut Frame<'_>,
    theme: &Theme,
    rect: Rect,
    radius: f32,
    clip: Rect,
) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    frame.rect_clipped(rect, theme.pill_bg(false), radius, clip);
    let outline = rounded_outline(rect.x, rect.y, rect.w, rect.h, radius);
    frame.stroke(&outline, 1.0, theme.surface_border, clip);
}

fn badge_colors(theme: &Theme, tone: BadgeTone) -> (Color, Option<Color>, Color) {
    match tone {
        BadgeTone::Neutral => (theme.pill_bg(false), None, theme.text_muted),
        BadgeTone::Accent => (
            theme.accent.alpha(if theme.dark { 0.18 } else { 0.11 }),
            Some(theme.accent.alpha(0.32)),
            theme.accent,
        ),
        BadgeTone::Success => (theme.success.alpha(0.12), None, theme.success),
    }
}

/// 直接在 `rect` 内绘制胶囊形状的圆角徽标。
#[allow(clippy::too_many_arguments)]
pub fn paint_badge(
    frame: &mut Frame<'_>,
    theme: &Theme,
    basis: TextBasis,
    rect: Rect,
    label: &str,
    font_size: f32,
    tone: BadgeTone,
    clip: Rect,
) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let (bg, border, text_color) = badge_colors(theme, tone);
    let radius = rect.h / 2.0;
    frame.rect_clipped(rect, bg, radius, clip);
    if let Some(border) = border {
        let outline = rounded_outline(rect.x, rect.y, rect.w, rect.h, radius);
        frame.stroke(&outline, 1.0, border, clip);
    }
    let w = frame.measure(FontKind::Ui, font_size, label);
    let x = rect.x + ((rect.w - w) / 2.0).max(0.0);
    let baseline = basis.baseline(rect, font_size);
    frame.text(
        FontKind::Ui,
        font_size,
        x,
        baseline,
        label,
        text_color,
        clip,
    );
}

/// 构造声明式胶囊状态徽标节点。
pub fn badge<'a, A>(
    theme: &Theme,
    font_size: f32,
    height: f32,
    label: impl Into<Cow<'a, str>>,
    tone: BadgeTone,
) -> Node<'a, A> {
    let (bg, border, text_color) = badge_colors(theme, tone);
    let radius = height / 2.0;
    let label: Cow<'a, str> = label.into();
    hstack()
        .h(height)
        .min_w(0.0)
        .flex_shrink(0.0)
        .px(8.0)
        .items_center()
        .justify_center()
        .bg(bg)
        .rounded(radius)
        .when(border.is_some(), |n| {
            n.border(1.0, border.unwrap_or(Color::hex(0)))
        })
        .child(
            text(label)
                .text_size(font_size)
                .line_height(height)
                .color(text_color)
                .flex_shrink(0.0),
        )
}

/// 构造圆角彩色标签徽章（Chip），常用于属性选项、状态标记和工具标签。
///
/// 内部文本超出可用宽度时自动裁剪，不会撑破所在行或遮挡右侧操作图标。
pub fn chip<'a, A>(
    label: impl Into<Cow<'a, str>>,
    fg: Color,
    bg: Color,
    size: f32,
    height: f32,
) -> Node<'a, A> {
    hstack()
        .h(height)
        .min_w(0.0)
        .flex_shrink(1.0)
        .px(7.0)
        .items_center()
        .bg(bg)
        .rounded(4.0)
        .overflow_hidden()
        .child(
            text(label)
                .min_w(0.0)
                .text_size(size)
                .line_height(height)
                .color(fg),
        )
}
