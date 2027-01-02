//! 数值步进器（Stepper `[ − | 数值 | + ]`）组件。

use std::borrow::Cow;

use plinth_render::{FontKind, Frame, Rect, Stroke};

use super::Theme;
use super::traits::{Disableable, Sizable, Size, UiCtx, Widget};
use crate::layout::TextBasis;
use crate::node::{Node, custom, hstack};
use crate::wrap::truncate_end;

/// 声明式数值步进器 `[ − | 数值 | + ]` Builder（零 `*_hovered: bool` 参数）。
pub struct Stepper<'a, A> {
    value: Cow<'a, str>,
    width: f32,
    height: Option<f32>,
    button_width: f32,
    can_decrease: bool,
    can_increase: bool,
    editable: bool,
    editing: bool,
    disabled: bool,
    size: Size,
    actions: (A, A, A),
}

impl<'a, A> Stepper<'a, A> {
    /// 创建一个默认宽 136px、按钮宽 28px 的步进器。
    pub fn new(
        value: impl Into<Cow<'a, str>>,
        (on_decrease, on_edit, on_increase): (A, A, A),
    ) -> Self {
        Self {
            value: value.into(),
            width: 136.0,
            height: None,
            button_width: 28.0,
            can_decrease: true,
            can_increase: true,
            editable: true,
            editing: false,
            disabled: false,
            size: Size::Medium,
            actions: (on_decrease, on_edit, on_increase),
        }
    }

    /// 设置整体宽度（逻辑像素）。
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// 覆盖控件高度（逻辑像素）。
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    /// 设置两侧减/加按钮宽度（逻辑像素）。
    pub fn button_width(mut self, width: f32) -> Self {
        self.button_width = width;
        self
    }

    /// 设置是否允许继续减小。
    pub fn can_decrease(mut self, can: bool) -> Self {
        self.can_decrease = can;
        self
    }

    /// 设置是否允许继续增大。
    pub fn can_increase(mut self, can: bool) -> Self {
        self.can_increase = can;
        self
    }

    /// 设置中间数值区域是否允许点击进入键入编辑态。
    pub fn editable(mut self, editable: bool) -> Self {
        self.editable = editable;
        self
    }

    /// 设置中间区域是否处于编辑输入态。
    pub fn editing(mut self, editing: bool) -> Self {
        self.editing = editing;
        self
    }
}

impl<A> Disableable for Stepper<'_, A> {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl<A> Sizable for Stepper<'_, A> {
    fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }
}

impl<'a, A> Widget<'a, A> for Stepper<'a, A> {
    fn build(self, ctx: UiCtx<'_>) -> Node<'a, A> {
        let theme = *ctx.theme;
        let radius = theme.control_radius();
        let h = self
            .height
            .unwrap_or_else(|| self.size.control_height(&theme));
        let font_size = self.size.font_size(ctx);
        let parts = StepperParts::new(Rect::new(0., 0., self.width, h), self.button_width);
        let bw = parts.minus.w;
        // 分隔线只占用中间的空间，避免在极窄控件里把加号挤出命中区域。
        let separator_width = (parts.value.w / 2.0).min(1.0);
        let vw = parts.value.w - 2.0 * separator_width;
        let (on_decrease, on_edit, on_increase) = self.actions;
        let disabled = self.disabled;
        let editable = self.editable && !disabled;
        let editing = self.editing && editable;
        let basis = ctx.basis;
        let value = self.value;
        let value_color = if disabled { theme.text_dim } else { theme.text };

        let step_btn = |is_left: bool, enabled: bool, action: A| {
            let idle_color = if enabled {
                theme.text_muted
            } else {
                theme.text_dim.alpha(theme.text_dim.a * 0.45)
            };
            let slot_r = (radius - 1.0).max(0.0);
            crate::node::custom_tinted((bw, h), idle_color, move |frame, rect, clip, color| {
                let center = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
                if is_left {
                    draw_minus(frame, center, 8.0, color, clip);
                } else {
                    draw_plus(frame, center, 8.0, color, clip);
                }
            })
            .flex_shrink(0.0)
            .rounded(slot_r)
            .when(enabled, |n| {
                n.hover(|s| s.colors(theme.controls.ghost.hover))
                    .active(|s| s.colors(theme.controls.ghost.pressed))
                    .focus_visible(|s| s.border(1.5, theme.border_focused))
                    .hit(action)
            })
        };

        let center = crate::node::custom_tinted(
            (vw, h),
            value_color,
            move |frame, rect, clip, value_color| {
                if editing {
                    frame.rect_clipped(
                        rect,
                        theme.border_focused.alpha(0.85),
                        theme.row_radius,
                        clip,
                    );
                    frame.rect_clipped(
                        rect.inset(1.0, 1.0),
                        theme.surface,
                        (theme.row_radius - 1.0).max(0.0),
                        clip,
                    );
                    return;
                }
                let shown = truncate_end(value.as_ref(), (rect.w - 6.0).max(0.0), |s| {
                    frame.measure(FontKind::Ui, font_size, s)
                });
                let w = frame.measure(FontKind::Ui, font_size, shown.as_ref());
                let x = (rect.x + (rect.w - w) / 2.0).round();
                let baseline = basis.caps_baseline(rect, font_size, shown.as_ref());
                frame.text(
                    FontKind::Ui,
                    font_size,
                    x,
                    baseline,
                    shown.as_ref(),
                    value_color,
                    clip,
                );
            },
        )
        .rounded((radius - 1.0).max(0.0))
        .when(editable && !editing, |n| {
            n.hover(|s| s.colors(theme.controls.ghost.hover))
                .focus_visible(move |s| s.border(1.5, theme.border_focused))
        })
        .when(editable, |n| n.hit(on_edit));

        let div_h = (h - 12.0).max(0.0);
        let separator = || {
            crate::node::box_()
                .w(separator_width)
                .h(div_h)
                .flex_shrink(0.0)
                .bg(theme.divider)
        };

        hstack()
            .w(self.width)
            .h(h)
            .bg(theme.controls.secondary.normal.background)
            .rounded(radius)
            .overflow_hidden()
            .items_center()
            .child(step_btn(true, !disabled && self.can_decrease, on_decrease))
            .child(separator())
            .child(center)
            .child(separator())
            .child(step_btn(false, !disabled && self.can_increase, on_increase))
    }
}

/// 步进器内部的减号、数值与加号三块逻辑像素区域。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StepperParts {
    /// 左侧减号按钮矩形。
    pub minus: Rect,
    /// 中间数值显示 / 编辑区矩形。
    pub value: Rect,
    /// 右侧加号按钮矩形。
    pub plus: Rect,
}

impl StepperParts {
    /// 根据控件整体矩形 `control` 与两侧按钮宽度 `button_width` 切分三块区域。
    pub fn new(control: Rect, button_width: f32) -> Self {
        let bw = button_width.min(control.w / 2.0).max(0.0);
        let minus = Rect::new(control.x, control.y, bw, control.h);
        let plus = Rect::new(control.right() - bw, control.y, bw, control.h);
        let value = Rect::new(
            minus.right(),
            control.y,
            (plus.x - minus.right()).max(0.0),
            control.h,
        );
        Self { minus, value, plus }
    }
}

/// 步进器渲染状态（仅包含外观与文字状态，编辑光标内容可由宿主按需绘制在 `parts.value` 上）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepperState<'a> {
    /// 中间展示的数值文本。
    pub value: &'a str,
    /// 是否可继续减小。
    pub can_decrease: bool,
    /// 是否可继续增大。
    pub can_increase: bool,
    /// 减号按钮是否悬停。
    pub decrease_hovered: bool,
    /// 加号按钮是否悬停。
    pub increase_hovered: bool,
    /// 中间数值区域是否悬停。
    pub value_hovered: bool,
    /// 中间数值区域是否处于内联键入编辑态。
    pub editing: bool,
}

fn draw_minus(
    frame: &mut Frame<'_>,
    (cx, cy): (f32, f32),
    size: f32,
    color: plinth_render::Color,
    clip: Rect,
) {
    let icon_size = size * 1.4;
    let half = (7.0 / 24.0) * icon_size;
    frame.stroke_snapped(
        &[Stroke::Line(cx - half, cy, cx + half, cy)],
        1.15,
        color,
        clip,
    );
}

fn draw_plus(
    frame: &mut Frame<'_>,
    (cx, cy): (f32, f32),
    size: f32,
    color: plinth_render::Color,
    clip: Rect,
) {
    let icon_size = size * 1.4;
    let half = (7.0 / 24.0) * icon_size;
    frame.stroke_snapped(
        &[
            Stroke::Line(cx - half, cy, cx + half, cy),
            Stroke::Line(cx, cy - half, cx, cy + half),
        ],
        1.15,
        color,
        clip,
    );
}

/// 在 `rect` 内绘制步进器底座、左右减加按钮、悬停高亮、竖向分隔线以及非编辑态时的居中数值
/// （处于编辑态时绘制焦点外框并留出 `parts.value` 给宿主绘制输入框）。
#[allow(
    clippy::too_many_arguments,
    reason = "legacy signature with many parameters; group semantically or convert to a method later"
)]
pub fn paint_stepper_chrome(
    frame: &mut Frame<'_>,
    theme: &Theme,
    basis: TextBasis,
    rect: Rect,
    parts: StepperParts,
    font_size: f32,
    state: StepperState<'_>,
    clip: Rect,
) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let radius = theme.control_radius();
    frame.rect_clipped(rect, theme.pill_bg(false), radius, clip);

    for (button_rect, enabled, hovered, is_left) in [
        (
            parts.minus,
            state.can_decrease,
            state.decrease_hovered,
            true,
        ),
        (
            parts.plus,
            state.can_increase,
            state.increase_hovered,
            false,
        ),
    ] {
        let hovered = enabled && hovered;
        if hovered {
            let corners = if is_left {
                [radius, 0.0, 0.0, radius]
            } else {
                [0.0, radius, radius, 0.0]
            };
            frame.rect_corners(
                button_rect,
                theme.controls.ghost.hover.background,
                corners,
                clip,
            );
        }
        let color = if enabled {
            if hovered {
                theme.controls.ghost.hover.foreground
            } else {
                theme.text_muted
            }
        } else {
            theme.text_dim.alpha(theme.text_dim.a * 0.45)
        };
        let center = (
            button_rect.x + button_rect.w / 2.0,
            button_rect.y + button_rect.h / 2.0,
        );
        if is_left {
            draw_minus(frame, center, 8.0, color, clip);
        } else {
            draw_plus(frame, center, 8.0, color, clip);
        }
    }

    let div_h = (rect.h - 12.0).max(0.0);
    frame.rect_clipped(
        Rect::new(parts.minus.right(), rect.y + 6.0, 1.0, div_h),
        theme.divider,
        0.0,
        clip,
    );
    frame.rect_clipped(
        Rect::new(parts.plus.x, rect.y + 6.0, 1.0, div_h),
        theme.divider,
        0.0,
        clip,
    );

    if state.editing {
        frame.rect_clipped(
            parts.value.inset(-1.0, -1.0),
            theme.accent.alpha(0.85),
            theme.row_radius,
            clip,
        );
        frame.rect_clipped(
            parts.value,
            theme.surface,
            (theme.row_radius - 1.0).max(0.0),
            clip,
        );
        return;
    }

    if state.value_hovered {
        frame.rect_clipped(
            parts.value,
            theme.controls.ghost.hover.background,
            0.0,
            clip,
        );
    }
    let shown = truncate_end(state.value, (parts.value.w - 6.0).max(0.0), |s| {
        frame.measure(FontKind::Ui, font_size, s)
    });
    let w = frame.measure(FontKind::Ui, font_size, shown.as_ref());
    let x = (parts.value.x + (parts.value.w - w) / 2.0).round();
    let baseline = basis.caps_baseline(parts.value, font_size, shown.as_ref());
    frame.text(
        FontKind::Ui,
        font_size,
        x,
        baseline,
        shown.as_ref(),
        theme.text,
        clip,
    );
}

/// 构造声明式 `[ − | 数值 | + ]` 步进器节点，三部分各自绑定独立的命中动作标识。
pub fn stepper<'a, A>(
    theme: &Theme,
    font_size: f32,
    width: f32,
    button_width: f32,
    state: StepperState<'a>,
    (on_decrease, on_edit, on_increase): (A, A, A),
) -> Node<'a, A> {
    let theme = *theme;
    let radius = theme.control_radius();
    let value = state.value.to_owned();
    let can_decrease = state.can_decrease;
    let can_increase = state.can_increase;
    let decrease_hovered = state.decrease_hovered;
    let increase_hovered = state.increase_hovered;
    let value_hovered = state.value_hovered;
    let editing = state.editing;
    let h = theme.control_height;
    let bw = button_width.min(width / 2.0).max(0.0);
    let vw = (width - 2.0 * bw - 2.0).max(0.0);

    let step_btn = |is_left: bool, enabled: bool, hovered: bool, action: A| {
        let hovered = enabled && hovered;
        let color = if enabled {
            if hovered {
                theme.controls.ghost.hover.foreground
            } else {
                theme.text_muted
            }
        } else {
            theme.text_dim.alpha(theme.text_dim.a * 0.45)
        };
        let hover_bg = theme.controls.ghost.hover.background;
        custom((bw, h), move |frame, rect, clip| {
            if hovered {
                let corners = if is_left {
                    [radius, 0.0, 0.0, radius]
                } else {
                    [0.0, radius, radius, 0.0]
                };
                frame.rect_corners(rect, hover_bg, corners, clip);
            }
            let center = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
            if is_left {
                draw_minus(frame, center, 8.0, color, clip);
            } else {
                draw_plus(frame, center, 8.0, color, clip);
            }
        })
        .hit(action)
    };

    let center = custom((vw, h), move |frame, rect, clip| {
        if editing {
            frame.rect_clipped(
                rect.inset(-1.0, -1.0),
                theme.accent.alpha(0.85),
                theme.row_radius,
                clip,
            );
            frame.rect_clipped(rect, theme.surface, (theme.row_radius - 1.0).max(0.0), clip);
            return;
        }
        if value_hovered {
            frame.rect_clipped(rect, theme.controls.ghost.hover.background, 0.0, clip);
        }
        let basis = TextBasis {
            ui_size: font_size,
            x_height: font_size * 0.52,
            cap_height: font_size * 0.72,
        };
        let shown = truncate_end(&value, (rect.w - 6.0).max(0.0), |s| {
            frame.measure(FontKind::Ui, font_size, s)
        });
        let w = frame.measure(FontKind::Ui, font_size, shown.as_ref());
        let x = (rect.x + (rect.w - w) / 2.0).round();
        let baseline = basis.caps_baseline(rect, font_size, shown.as_ref());
        frame.text(
            FontKind::Ui,
            font_size,
            x,
            baseline,
            shown.as_ref(),
            theme
                .controls
                .ghost
                .resolve(true, value_hovered, false)
                .foreground,
            clip,
        );
    })
    .hit(on_edit);

    let div_h = (h - 12.0).max(0.0);
    let separator = || {
        crate::node::box_()
            .w(1.0)
            .h(div_h)
            .flex_shrink(0.0)
            .bg(theme.divider)
    };

    hstack()
        .w(width)
        .h(h)
        .bg(theme.pill_bg(false))
        .rounded(radius)
        .items_center()
        .child(step_btn(true, can_decrease, decrease_hovered, on_decrease))
        .child(separator())
        .child(center)
        .child(separator())
        .child(step_btn(false, can_increase, increase_hovered, on_increase))
}
