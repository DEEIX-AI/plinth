//! 操作按钮及对话框头尾栏组件。

use std::borrow::Cow;

use plinth_render::{Color, FontKind, Frame, Rect, rounded_outline};

use super::{Theme, draw_close_mark};
use crate::layout::TextBasis;
use crate::node::{Node, TextAlign, custom, hstack, spacer, text, vstack};
use crate::wrap::truncate_end;

/// 对话框与提示框操作按钮的角色。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    /// 主按钮：强调色实底、高对比度文字。
    Primary,
    /// 普通按钮：浅灰底色。
    Normal,
    /// 危险操作按钮：带误差色提示。
    Destructive,
}

/// 底部操作按钮的状态配置（供 [`dialog_footer`] 组合使用）。
#[derive(Debug, Clone)]
pub struct ButtonSpec<'a, A> {
    /// 按钮文字。
    pub label: Cow<'a, str>,
    /// 按钮角色。
    pub kind: ButtonKind,
    /// 是否可点击；禁用时灰底淡字且不响应悬停。
    pub enabled: bool,
    /// 鼠标是否悬停在按钮上。
    pub hovered: bool,
    /// 点击或命中时对应的动作标识。
    pub action: A,
}

/// 直接在 `rect` 内绘制带启用、悬停、禁用态及柔和轮廓的按钮，居中截断显示 `label`。
#[allow(clippy::too_many_arguments)]
pub fn paint_button(
    frame: &mut Frame<'_>,
    theme: &Theme,
    basis: TextBasis,
    rect: Rect,
    label: &str,
    font_size: f32,
    kind: ButtonKind,
    enabled: bool,
    hovered: bool,
    clip: Rect,
) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let hovered = enabled && hovered;
    let radius = theme.control_radius();
    let (fill, border, color) = match (kind, enabled, hovered) {
        (ButtonKind::Primary, false, _) => (theme.hover, None, theme.text_dim),
        (ButtonKind::Primary, true, false) => (theme.accent_fill, None, theme.text_on_accent),
        (ButtonKind::Primary, true, true) => {
            (theme.accent_fill.alpha(0.88), None, theme.text_on_accent)
        }
        (ButtonKind::Destructive, false, _) => (
            theme.pill_bg(false),
            Some(theme.error.alpha(theme.error.a * 0.25)),
            theme.text_dim,
        ),
        (ButtonKind::Destructive, true, false) => (
            theme.error.alpha(if theme.dark { 0.12 } else { 0.08 }),
            Some(theme.error.alpha(theme.error.a * 0.35)),
            theme.error,
        ),
        (ButtonKind::Destructive, true, true) => (
            theme.error.alpha(if theme.dark { 0.20 } else { 0.14 }),
            Some(theme.error.alpha(theme.error.a * 0.50)),
            theme.error,
        ),
        (ButtonKind::Normal, false, _) => (
            if theme.dark {
                Color::hex(0xFFFFFF).alpha(0.04)
            } else {
                Color::hex(0x000000).alpha(0.03)
            },
            None,
            theme.text_dim,
        ),
        (ButtonKind::Normal, true, false) => (theme.pill_bg(false), None, theme.title_color()),
        (ButtonKind::Normal, true, true) => (theme.pill_bg(true), None, theme.title_color()),
    };
    frame.rect_clipped(rect, fill, radius, clip);
    if let Some(border) = border {
        let outline = rounded_outline(rect.x, rect.y, rect.w, rect.h, radius);
        frame.stroke(&outline, 1.0, border, clip);
    }
    let text_room = (rect.w - 12.0).max(0.0);
    let shown = truncate_end(label, text_room, |s| {
        frame.measure(FontKind::Ui, font_size, s)
    });
    let w = frame.measure(FontKind::Ui, font_size, &shown);
    let x = rect.x + ((rect.w - w) / 2.0).max(0.0);
    let baseline = basis.baseline(rect, font_size);
    frame.text(FontKind::Ui, font_size, x, baseline, &shown, color, clip);
}

/// 构造标准圆角操作按钮（高度与最小宽对齐弹窗规范，文字水平垂直居中）。
pub fn action_button<'a, A>(
    theme: &Theme,
    size: f32,
    title: impl Into<Cow<'a, str>>,
    kind: ButtonKind,
    hovered: bool,
    action: A,
) -> Node<'a, A> {
    action_button_with(theme, size, title, kind, true, hovered, None, action)
}

/// 构造支持启用/禁用状态和可选固定宽度的圆角操作按钮。
#[allow(clippy::too_many_arguments)]
pub fn action_button_with<'a, A>(
    theme: &Theme,
    size: f32,
    title: impl Into<Cow<'a, str>>,
    kind: ButtonKind,
    enabled: bool,
    hovered: bool,
    fixed_w: Option<f32>,
    action: A,
) -> Node<'a, A> {
    let hovered = enabled && hovered;
    let ink = match kind {
        ButtonKind::Destructive => theme.error,
        _ => theme.text,
    };
    let (fill, color) = match (kind == ButtonKind::Primary, enabled, hovered) {
        (true, false, _) => (theme.hover, theme.text_dim),
        (true, true, false) => (theme.accent_fill, theme.text_on_accent),
        (true, true, true) => (theme.accent_fill.alpha(0.85), theme.text_on_accent),
        (false, false, _) => (theme.hover, theme.text_dim),
        (false, _, false) => (theme.hover, ink),
        (false, _, true) => (theme.selected_inactive, ink),
    };

    let node = hstack()
        .h(theme.control_height)
        .items_center()
        .justify_center()
        .flex_shrink(0.0)
        .bg(fill)
        .rounded(theme.row_radius)
        .hit(action)
        .child(
            text(title)
                .text_size(size)
                .line_height(theme.control_height)
                .color(color)
                .text_align(TextAlign::Center)
                .flex_shrink(0.0),
        );

    match fixed_w {
        Some(w) => node.w(w),
        None => node.min_w(theme.dialog_button_width).px(14.0),
    }
}

/// 构造对话框标准标题栏：左侧标题文字，右侧悬停高亮的关闭按钮。
pub fn dialog_header<'a, A>(
    theme: &Theme,
    size: f32,
    title: impl Into<Cow<'a, str>>,
    close_hovered: bool,
    close_action: A,
) -> Node<'a, A> {
    let close_icon_color = theme.text_muted;
    let btn_size = theme.icon_button_size;
    let close_btn = custom((btn_size, btn_size), move |frame, rect, clip| {
        let center = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        draw_close_mark(frame, center, 7.0, close_icon_color, clip);
    })
    .rounded(theme.row_radius)
    .when(close_hovered, |n| n.bg(theme.hover))
    .hit(close_action);

    hstack()
        .w_full()
        .h_full()
        .pl(theme.panel_pad)
        .pr(12.0)
        .items_center()
        .justify_between()
        .gap(8.0)
        .child(text(title).min_w(0.0).text_size(size).color(theme.text))
        .child(close_btn)
}

/// 构造对话框标准底部操作栏：左侧可选自动折行的错误提示，右侧定宽「取消 + 确认」按钮组。
pub fn dialog_footer<'a, A>(
    theme: &Theme,
    (size, small): (f32, f32),
    error: Option<Cow<'a, str>>,
    cancel: ButtonSpec<'a, A>,
    confirm: ButtonSpec<'a, A>,
) -> Node<'a, A> {
    let left = match error {
        Some(message) => vstack()
            .flex_1()
            .min_w(0.0)
            .h_full()
            .justify_center()
            .overflow_hidden()
            .child(
                text(message)
                    .w_full()
                    .text_size(small)
                    .line_height(16.0)
                    .color(theme.error)
                    .wrap(),
            ),
        None => spacer(),
    };

    let buttons = hstack()
        .gap(8.0)
        .flex_shrink(0.0)
        .items_center()
        .child(action_button_with(
            theme,
            size,
            cancel.label,
            cancel.kind,
            cancel.enabled,
            cancel.hovered,
            Some(theme.dialog_button_width),
            cancel.action,
        ))
        .child(action_button_with(
            theme,
            size,
            confirm.label,
            confirm.kind,
            confirm.enabled,
            confirm.hovered,
            Some(theme.dialog_button_width),
            confirm.action,
        ));

    hstack()
        .w_full()
        .h_full()
        .items_center()
        .justify_between()
        .gap(16.0)
        .child(left)
        .child(buttons)
}
