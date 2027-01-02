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
        self.build_sized(theme, height, text_size)
    }
}

impl ButtonVariant {
    fn colors(self, theme: &Theme) -> &plinth_theme::InteractionColors {
        match self {
            Self::Primary => &theme.controls.primary,
            Self::Normal | Self::Secondary => &theme.controls.secondary,
            Self::Ghost => &theme.controls.ghost,
            Self::Danger => &theme.controls.danger,
        }
    }
}

impl<'a, A> Button<'a, A> {
    fn build_sized(self, theme: &Theme, height: f32, text_size: f32) -> Node<'a, A> {
        let radius = self.radius.unwrap_or_else(|| theme.control_radius());
        let colors = self.variant.colors(theme);
        let rest = colors.resolve(!self.disabled, false, false);
        let color = if !self.disabled
            && matches!(self.variant, ButtonVariant::Normal | ButtonVariant::Ghost)
        {
            self.text_color.unwrap_or(rest.foreground)
        } else {
            rest.foreground
        };
        let danger = self.variant == ButtonVariant::Danger;
        let (hover_colors, pressed_colors) = if !self.disabled
            && matches!(self.variant, ButtonVariant::Normal | ButtonVariant::Ghost)
            && let Some(custom_fg) = self.text_color
        {
            (
                plinth_theme::ColorPair::on(theme.surface, colors.hover.background, custom_fg),
                plinth_theme::ColorPair::on(theme.surface, colors.pressed.background, custom_fg),
            )
        } else {
            (colors.hover, colors.pressed)
        };
        let mut node = hstack()
            .h(height)
            .items_center()
            .justify_center()
            .flex_shrink(0.0)
            .rounded(radius)
            .overflow_hidden()
            .bg(rest.background)
            .when(danger, |n| {
                let opacity = if self.disabled { 0.25 } else { 0.35 };
                n.border(1.0, theme.error.alpha(theme.error.a * opacity))
            })
            .when(!self.disabled, |n| {
                n.hover(|s| s.colors(hover_colors))
                    .active(|s| s.colors(pressed_colors))
                    .when(danger, |m| {
                        m.hover(|s| s.border(1.0, theme.error.alpha(theme.error.a * 0.50)))
                    })
                    .focus_visible(|s| {
                        s.border(
                            1.5,
                            theme.focus_border(self.variant == ButtonVariant::Primary),
                        )
                    })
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

/// 独立于宿主图标表的按钮。绘制函数接收中心坐标、图标边长、当前状态颜色和裁剪区。
///
/// 启用 `visible_on_group_hover(group)` 后，按钮默认隐藏，祖先
/// `.group(group)` 悬停时自动显现。
pub struct IconButton<A, F = fn(&mut Frame<'_>, (f32, f32), f32, Color, Rect)> {
    paint: F,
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
        Self::new(action, draw_close_mark).icon_size(7.0)
    }
}

impl<A, F> IconButton<A, F> {
    /// 显示宿主提供的图标，保持与关闭按钮相同的悬停、按下、禁用和焦点规则。
    pub fn new(action: A, paint: F) -> Self
    where
        F: Fn(&mut Frame<'_>, (f32, f32), f32, Color, Rect),
    {
        Self {
            paint,
            action,
            size: Size::Medium,
            button_size: None,
            icon_size: 16.0,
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

    /// 设置图标的绘制边长（逻辑像素）。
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

impl<A, F> Disableable for IconButton<A, F> {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl<A, F> Sizable for IconButton<A, F> {
    fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }
}

impl<'a, A, F> Widget<'a, A> for IconButton<A, F>
where
    F: Fn(&mut Frame<'_>, (f32, f32), f32, Color, Rect) + 'a,
{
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
        let hover_color = self
            .hover_color
            .unwrap_or(theme.controls.ghost.hover.foreground);
        let icon_size = self.icon_size;
        let mut node = crate::node::custom_tinted(
            (btn_size, btn_size),
            icon_color,
            move |frame, rect, clip, color| {
                let center = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
                (self.paint)(frame, center, icon_size, color, clip);
            },
        )
        .rounded(theme.row_radius);

        if let Some(group) = self.group_hover_visible {
            node = node.visible(false).group_hover(group, |s| s.visible(true));
        }
        if !self.disabled {
            node = node
                .hover(move |s| {
                    s.bg(theme.controls.ghost.hover.background)
                        .text_color(hover_color)
                })
                .active(|s| s.colors(theme.controls.ghost.pressed))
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
#[allow(
    clippy::too_many_arguments,
    reason = "legacy signature with many parameters; group semantically or convert to a method later"
)]
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "legacy multi-bool signature; replace when refactoring this module"
)]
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
    let colors = ButtonVariant::from(kind)
        .colors(theme)
        .resolve(enabled, hovered, false);
    let color = colors.foreground;
    let border = (kind == ButtonKind::Destructive).then(|| {
        let opacity = if !enabled {
            0.25
        } else if hovered {
            0.50
        } else {
            0.35
        };
        theme.error.alpha(theme.error.a * opacity)
    });
    frame.rect_clipped(rect, colors.background, radius, clip);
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
    Button::new(title, action)
        .variant(kind.into())
        .px(14.0)
        .build_sized(theme, theme.control_height, size)
}

fn footer_button<'a, A>(theme: &Theme, size: f32, spec: ButtonSpec<'a, A>) -> Node<'a, A> {
    Button::new(spec.label, spec.action)
        .variant(spec.kind.into())
        .disabled(!spec.enabled)
        .px(14.0)
        .fixed_width(theme.dialog_button_width)
        .build_sized(theme, theme.control_height, size)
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
        .gap(super::space::MD)
        .child(
            text(title)
                .min_w(0.0)
                .text_size(size + 1.0)
                .faux(plinth_render::Faux {
                    bold: false,
                    italic: false,
                    weight: Some(600),
                })
                .color(theme.text),
        )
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

    let buttons = if cfg!(target_os = "windows") {
        hstack()
            .gap(8.0)
            .flex_shrink(0.0)
            .items_center()
            .child(footer_button(theme, size, confirm))
            .child(footer_button(theme, size, cancel))
    } else {
        hstack()
            .gap(8.0)
            .flex_shrink(0.0)
            .items_center()
            .child(footer_button(theme, size, cancel))
            .child(footer_button(theme, size, confirm))
    };

    hstack()
        .w_full()
        .h_full()
        .items_center()
        .justify_between()
        .gap(16.0)
        .child(left)
        .child(buttons)
}
