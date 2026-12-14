//! 操作按钮及对话框头尾栏组件。

use std::borrow::Cow;

use plinth_render::{Color, FontKind, Frame, Rect, rounded_outline};

use super::traits::{ButtonVariant, ButtonVariants, Disableable, Sizable, Size, UiCtx, Widget};
use super::{Theme, draw_close_mark};
use crate::layout::TextBasis;
use crate::node::{Node, TextAlign, hstack, spacer, text, vstack};
use crate::wrap::truncate_end;

/// 声明式可交互文本按钮 Builder（零 `hovered: bool` 参数）。
///
/// 悬停态（`.hover`）、按下态（`.active`）与键盘焦点环（`.focus_visible`）由
/// [`crate::render_with_input`] 自动解析；禁用态自动屏蔽交互与命中注册。
pub struct Button<'a, A> {
    label: Cow<'a, str>,
    action: A,
    variant: ButtonVariant,
    size: Size,
    disabled: bool,
    fixed_width: Option<f32>,
    fixed_height: Option<f32>,
    min_width: Option<f32>,
    px: Option<f32>,
    radius: Option<f32>,
    text_size: Option<f32>,
    text_color: Option<Color>,
}

impl<'a, A> Button<'a, A> {
    /// 创建一个普通按钮。
    pub fn new(label: impl Into<Cow<'a, str>>, action: A) -> Self {
        Self {
            label: label.into(),
            action,
            variant: ButtonVariant::Normal,
            size: Size::Medium,
            disabled: false,
            fixed_width: None,
            fixed_height: None,
            min_width: None,
            px: None,
            radius: None,
            text_size: None,
            text_color: None,
        }
    }

    /// 覆盖文字字号（逻辑像素）。
    pub fn text_size(mut self, size: f32) -> Self {
        self.text_size = Some(size);
        self
    }

    /// 设置固定按钮宽度（逻辑像素）。
    pub fn fixed_width(mut self, width: f32) -> Self {
        self.fixed_width = Some(width);
        self
    }

    /// 覆盖按钮高度（逻辑像素）。
    pub fn height(mut self, height: f32) -> Self {
        self.fixed_height = Some(height);
        self
    }

    /// 设置最小按钮宽度（逻辑像素）。
    pub fn min_width(mut self, width: f32) -> Self {
        self.min_width = Some(width);
        self
    }

    /// 设置水平内边距（仅在未指定固定宽度时生效）。
    pub fn px(mut self, px: f32) -> Self {
        self.px = Some(px);
        self
    }

    /// 覆盖圆角半径（逻辑像素）。
    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = Some(radius);
        self
    }

    /// 覆盖常规/幽灵按钮的文本前景色。
    pub fn text_color(mut self, color: Color) -> Self {
        self.text_color = Some(color);
        self
    }
}

impl<A> Disableable for Button<'_, A> {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl<A> Sizable for Button<'_, A> {
    fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }
}

impl<A> ButtonVariants for Button<'_, A> {
    fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }
}

impl<'a, A> Widget<'a, A> for Button<'a, A> {
    fn build(self, ctx: UiCtx<'_>) -> Node<'a, A> {
        let theme = ctx.theme;
        let height = self
            .fixed_height
            .unwrap_or_else(|| self.size.control_height(theme));
        let text_size = self.text_size.unwrap_or_else(|| self.size.font_size(ctx));
        let radius = self.radius.unwrap_or(theme.row_radius);
        let (fill, hover_fill, active_fill, border, hover_border, color) =
            match (self.variant, self.disabled) {
                (ButtonVariant::Primary, false) => (
                    Some(theme.accent_fill),
                    Some(theme.accent_fill.alpha(0.85)),
                    Some(theme.accent_fill.alpha(0.76)),
                    None,
                    None,
                    theme.text_on_accent,
                ),
                (ButtonVariant::Primary, true) => {
                    (Some(theme.hover), None, None, None, None, theme.text_dim)
                }
                (ButtonVariant::Secondary, false) => (
                    Some(theme.element_bg),
                    Some(theme.element_hover),
                    Some(theme.element_active),
                    None,
                    None,
                    theme.title_color(),
                ),
                (ButtonVariant::Secondary, true) => (
                    Some(if theme.dark {
                        Color::hex(0xFFFFFF).alpha(0.04)
                    } else {
                        Color::hex(0x000000).alpha(0.03)
                    }),
                    None,
                    None,
                    None,
                    None,
                    theme.text_dim,
                ),
                (ButtonVariant::Ghost, false) => (
                    None,
                    Some(theme.ghost_hover),
                    Some(theme.ghost_active),
                    None,
                    None,
                    self.text_color.unwrap_or(theme.text),
                ),
                (ButtonVariant::Ghost, true) => (None, None, None, None, None, theme.text_dim),
                (ButtonVariant::Danger, false) => (
                    Some(theme.error.alpha(if theme.dark { 0.12 } else { 0.08 })),
                    Some(theme.error.alpha(if theme.dark { 0.20 } else { 0.14 })),
                    Some(theme.error.alpha(if theme.dark { 0.26 } else { 0.18 })),
                    Some((1.0, theme.error.alpha(theme.error.a * 0.35))),
                    Some((1.0, theme.error.alpha(theme.error.a * 0.50))),
                    theme.error,
                ),
                (ButtonVariant::Danger, true) => (
                    Some(theme.element_bg),
                    None,
                    None,
                    Some((1.0, theme.error.alpha(theme.error.a * 0.25))),
                    None,
                    theme.text_dim,
                ),
                (ButtonVariant::Normal, false) => (
                    Some(theme.hover),
                    Some(theme.selected_inactive),
                    Some(theme.element_active),
                    None,
                    None,
                    self.text_color.unwrap_or(theme.text),
                ),
                (ButtonVariant::Normal, true) => {
                    (Some(theme.hover), None, None, None, None, theme.text_dim)
                }
            };

        let mut node = hstack()
            .h(height)
            .items_center()
            .justify_center()
            .flex_shrink(0.0)
            .rounded(radius)
            .when_some(fill, Node::bg)
            .when_some(border, |n, (w, c)| n.border(w, c))
            .when_some(hover_fill, |n, bg| n.hover(move |s| s.bg(bg)))
            .when_some(hover_border, |n, (w, c)| n.hover(move |s| s.border(w, c)))
            .when_some(active_fill, |n, bg| n.active(move |s| s.bg(bg)))
            .when(!self.disabled, |n| {
                n.focus_visible(|s| s.border(1.5, theme.border_focused))
                    .hit(self.action)
            })
            .child(
                text(self.label)
                    .text_size(text_size)
                    .line_height(height)
                    .color(color)
                    .text_align(TextAlign::Center)
                    .flex_shrink(0.0),
            );

        if let Some(w) = self.fixed_width {
            node = node.w(w);
        } else {
            let min_w = self.min_width.unwrap_or(match self.size {
                Size::Small => 0.0,
                Size::Medium | Size::Large => theme.dialog_button_width,
            });
            if min_w > 0.0 {
                node = node.min_w(min_w);
            }
            node = node.px(self.px.unwrap_or(match self.size {
                Size::Small => 8.0,
                Size::Medium | Size::Large => 14.0,
            }));
        }
        node
    }
}

/// 声明式轻量图标按钮 Builder（目前内建关闭叉号图标，可扩展更多图标种类）。
///
/// 支持 `visible_on_group_hover(group)` 对齐 Zed `VisibleOnHover` 模式：常态隐藏、祖先
/// `.group(group)` 悬停时自动显现。
pub struct IconButton<A> {
    action: A,
    size: Size,
    button_size: Option<f32>,
    icon_size: f32,
    color: Option<Color>,
    hover_color: Option<Color>,
    disabled: bool,
    group_hover_visible: Option<&'static str>,
}

impl<A> IconButton<A> {
    /// 创建一个关闭（×）图标按钮。
    pub fn close(action: A) -> Self {
        Self {
            action,
            size: Size::Medium,
            button_size: None,
            icon_size: 7.0,
            color: None,
            hover_color: None,
            disabled: false,
            group_hover_visible: None,
        }
    }

    /// 覆盖按钮正方形边长（逻辑像素）。
    pub fn button_size(mut self, size: f32) -> Self {
        self.button_size = Some(size);
        self
    }

    /// 设置内部关闭记号的绘制边长（逻辑像素）。
    pub fn icon_size(mut self, size: f32) -> Self {
        self.icon_size = size;
        self
    }

    /// 覆盖图标静态描边颜色。
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// 覆盖指针悬停时的图标描边颜色（默认取 `theme.text`）。
    pub fn hover_color(mut self, color: Color) -> Self {
        self.hover_color = Some(color);
        self
    }

    /// 设为仅当指定命名祖先组（`.group(group)`）被鼠标悬停时才可见。
    pub fn visible_on_group_hover(mut self, group: &'static str) -> Self {
        self.group_hover_visible = Some(group);
        self
    }
}

impl<A> Disableable for IconButton<A> {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl<A> Sizable for IconButton<A> {
    fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }
}

impl<'a, A> Widget<'a, A> for IconButton<A> {
    fn build(self, ctx: UiCtx<'_>) -> Node<'a, A> {
        let theme = ctx.theme;
        let btn_size = self.button_size.unwrap_or(match self.size {
            Size::Small => (theme.icon_button_size - 8.0).max(18.0),
            Size::Medium => theme.icon_button_size,
            Size::Large => theme.icon_button_size + 4.0,
        });
        let icon_color = if self.disabled {
            theme.text_dim
        } else {
            self.color.unwrap_or(theme.text_muted)
        };
        let hover_color = self.hover_color.unwrap_or(theme.text);
        let icon_size = self.icon_size;
        let mut node = crate::node::custom_tinted(
            (btn_size, btn_size),
            icon_color,
            move |frame, rect, clip, color| {
                let center = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
                draw_close_mark(frame, center, icon_size, color, clip);
            },
        )
        .rounded(theme.row_radius);

        if let Some(group) = self.group_hover_visible {
            node = node.visible(false).group_hover(group, |s| s.visible(true));
        }
        if !self.disabled {
            node = node
                .hover(move |s| s.bg(theme.ghost_hover).text_color(hover_color))
                .active(|s| s.bg(theme.ghost_active))
                .focus_visible(|s| s.border(1.5, theme.border_focused))
                .hit(self.action);
        }
        node
    }
}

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
///
/// 悬停与键盘焦点态由 [`crate::render_with_input`] 自动解析，无需手动传入 `hovered`。
#[derive(Debug, Clone)]
pub struct ButtonSpec<'a, A> {
    /// 按钮文字。
    pub label: Cow<'a, str>,
    /// 按钮角色。
    pub kind: ButtonKind,
    /// 是否可点击；禁用时灰底淡字且不响应悬停。
    pub enabled: bool,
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
///
/// 悬停态与键盘焦点环由 [`crate::render_with_input`] 根据指针位置与输入模态自动解析。
pub fn action_button<'a, A>(
    theme: &Theme,
    size: f32,
    title: impl Into<Cow<'a, str>>,
    kind: ButtonKind,
    action: A,
) -> Node<'a, A> {
    action_button_with(theme, size, title, kind, true, None, action)
}

/// 构造支持启用/禁用状态和可选固定宽度的圆角操作按钮。
///
/// 悬停与焦点环在渲染阶段自动解析，无需外部传入布尔标记。
pub fn action_button_with<'a, A>(
    theme: &Theme,
    size: f32,
    title: impl Into<Cow<'a, str>>,
    kind: ButtonKind,
    enabled: bool,
    fixed_w: Option<f32>,
    action: A,
) -> Node<'a, A> {
    let ink = match kind {
        ButtonKind::Destructive => theme.error,
        _ => theme.text,
    };
    let (fill, hover_fill, color) = match (kind == ButtonKind::Primary, enabled) {
        (true, false) => (theme.hover, None, theme.text_dim),
        (true, true) => (
            theme.accent_fill,
            Some(theme.accent_fill.alpha(0.85)),
            theme.text_on_accent,
        ),
        (false, false) => (theme.hover, None, theme.text_dim),
        (false, true) => (theme.hover, Some(theme.selected_inactive), ink),
    };

    let node = hstack()
        .h(theme.control_height)
        .items_center()
        .justify_center()
        .flex_shrink(0.0)
        .bg(fill)
        .rounded(theme.row_radius)
        .when_some(hover_fill, |n, bg| n.hover(move |s| s.bg(bg)))
        .when(enabled, |n| {
            n.focus_visible(|s| s.border(1.5, theme.accent))
        })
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

/// 构造对话框标准标题栏：左侧标题文字，右侧悬停自动高亮的关闭按钮。
pub fn dialog_header<'a, A>(
    theme: &Theme,
    size: f32,
    title: impl Into<Cow<'a, str>>,
    close_action: A,
) -> Node<'a, A> {
    let ctx = UiCtx::new(
        theme,
        TextBasis {
            ui_size: size,
            x_height: size * 0.52,
            cap_height: size * 0.72,
        },
        size,
        size,
    );
    let close_btn = IconButton::close(close_action).build(ctx);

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
            Some(theme.dialog_button_width),
            cancel.action,
        ))
        .child(action_button_with(
            theme,
            size,
            confirm.label,
            confirm.kind,
            confirm.enabled,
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
