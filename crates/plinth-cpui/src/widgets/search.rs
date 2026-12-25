//! 带放大镜与可选清除按钮的搜索框外框组件。

use plinth_render::{Color, Frame, Rect, Stroke, rounded_outline};

use super::traits::{Disableable, Sizable, Size, UiCtx, Widget};
use super::{IconButton, Theme, draw_close_mark};
use crate::node::{Node, PaintFn, box_, custom, hstack};

/// 声明式搜索框 Builder（零 `clear_hovered: bool` 参数，内建放大镜与自动悬停清除按钮）。
pub struct SearchBox<'a, A> {
    size: Size,
    height: Option<f32>,
    focused: bool,
    disabled: bool,
    clear_action: Option<A>,
    paint_input: PaintFn<'a>,
}

impl<'a, A> SearchBox<'a, A> {
    /// 创建一个声明式搜索框，内部通过 `paint_input` 绘制真实输入文本与光标。
    pub fn new(paint_input: impl FnMut(&mut Frame<'_>, Rect, Rect) + 'a) -> Self {
        Self {
            size: Size::Medium,
            height: None,
            focused: false,
            disabled: false,
            clear_action: None,
            paint_input: Box::new(paint_input),
        }
    }

    /// 覆盖搜索框高度（逻辑像素）。
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    /// 设置输入聚焦框样式。
    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }

    /// 配置右侧清除（×）按钮动作（有文本可清空时传入 `Some(action)`）。
    pub fn clear_action(mut self, action: A) -> Self {
        self.clear_action = Some(action);
        self
    }
}

impl<A> Disableable for SearchBox<'_, A> {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl<A> Sizable for SearchBox<'_, A> {
    fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }
}

impl<'a, A> Widget<'a, A> for SearchBox<'a, A> {
    fn build(mut self, ctx: UiCtx<'_>) -> Node<'a, A> {
        let theme = ctx.theme;
        let height = self
            .height
            .unwrap_or_else(|| self.size.control_height(theme));
        let icon_color = if self.disabled {
            theme.text_dim.alpha(theme.text_dim.a * 0.5)
        } else {
            theme.muted_heading_color()
        };
        let radius = theme.control_radius();
        let inner_h = (height - 3.0).max(12.0);
        let inner_radius = (radius - 1.5).max(0.0);
        let fill = if theme.dark {
            Color::hex(0xFFFFFF).alpha(0.06)
        } else {
            theme.surface
        };
        let border_color = if self.focused {
            theme.hairline().alpha(0.0)
        } else {
            theme.hairline()
        };

        let icon_slot = custom((26.0, inner_h), move |frame, rect, clip| {
            draw_magnifier(
                frame,
                (rect.x + 14.0, rect.y + rect.h / 2.0),
                icon_color,
                clip,
            );
        })
        .flex_shrink(0.0);

        let input_slot = custom((0.0, inner_h), move |frame, rect, clip| {
            (self.paint_input)(frame, rect, clip);
        })
        .flex_1()
        .min_w(0.0)
        .h(inner_h);

        let mut row = hstack()
            .w_full()
            .h_full()
            .pr(4.0)
            .gap(4.0)
            .bg(fill)
            .rounded(inner_radius)
            .border(1.0, border_color)
            .items_center()
            .child(icon_slot)
            .child(input_slot);

        if let Some(action) = self.clear_action {
            row = row.child(
                IconButton::close(action)
                    .size(Size::Small)
                    .button_size((inner_h - 2.0).clamp(16.0, 22.0))
                    .icon_size(6.0)
                    .disabled(self.disabled)
                    .build(ctx),
            );
        }
        // 与 `paint_search_chrome` 保持一致：聚焦环画在半透明底色外侧，避免深色底混色发灰。
        let ring = if self.focused {
            theme.border_focused.alpha(0.85)
        } else {
            Color::hex(0).alpha(0.0)
        };
        box_()
            .w_full()
            .h(height)
            .p(1.5)
            .rounded(radius)
            .border(1.5, ring)
            .child(row)
    }
}

/// 搜索框外框与装饰图标的渲染状态。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SearchChromeState {
    /// 输入框是否处于键盘聚焦态。
    pub focused: bool,
    /// 可选自定义填充底色；为 `None` 时深色取透明白、浅色取 `theme.surface`。
    pub fill: Option<Color>,
    /// 左侧放大镜图标颜色。
    pub icon_color: Color,
    /// 可选右侧清除按钮矩形（传入 `Some` 时绘制内部 × 按钮）。
    pub clear: Option<Rect>,
    /// 指针是否悬停在清除按钮上。
    pub clear_hovered: bool,
}

fn draw_magnifier(frame: &mut Frame<'_>, (cx, cy): (f32, f32), color: Color, clip: Rect) {
    let size = 15.0;
    let factor = size / 24.0;
    let origin_x = cx - 12.0 * factor;
    let origin_y = cy - 12.0 * factor;
    let pt = |x: f32, y: f32| (origin_x + x * factor, origin_y + y * factor);
    let lens = pt(11.0, 11.0);
    let (h0, h1) = (pt(21.0, 21.0), pt(16.66, 16.66));
    let strokes = [
        Stroke::Circle(lens.0, lens.1, 8.0 * factor),
        Stroke::Line(h0.0, h0.1, h1.0, h1.1),
    ];
    frame.stroke_snapped(&strokes, 1.22, color, clip);
}

/// 在 `rect` 内绘制搜索框的聚焦环、底色、细边框、左侧放大镜与可选清除按钮。
pub fn paint_search_chrome(
    frame: &mut Frame<'_>,
    theme: &Theme,
    rect: Rect,
    state: SearchChromeState,
    clip: Rect,
) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let radius = theme.control_radius();
    let fill = state.fill.unwrap_or_else(|| {
        if theme.dark {
            Color::hex(0xFFFFFF).alpha(0.06)
        } else {
            theme.surface
        }
    });
    frame.rect_clipped(rect, fill, radius, clip);
    // The dark field is translucent. Keep the focus color outside its fill.
    let (inset, width, color) = if state.focused {
        (0.75, 1.5, theme.accent.alpha(0.85))
    } else {
        (0.0, 1.0, theme.hairline())
    };
    let edge = rect.inset(-inset, -inset);
    let outline = rounded_outline(edge.x, edge.y, edge.w, edge.h, radius + inset);
    frame.stroke(&outline, width, color, clip);
    let cy = rect.y + rect.h / 2.0;
    draw_magnifier(frame, (rect.x + 14.0, cy), state.icon_color, clip);

    if let Some(clear_rect) = state.clear {
        if state.clear_hovered {
            frame.rect_clipped(
                clear_rect,
                theme.controls.ghost.hover.background,
                theme.row_radius,
                clip,
            );
        }
        let icon_color = if state.clear_hovered {
            theme.controls.ghost.hover.foreground
        } else {
            theme.text_muted
        };
        draw_close_mark(
            frame,
            (
                clear_rect.x + clear_rect.w / 2.0,
                clear_rect.y + clear_rect.h / 2.0,
            ),
            6.0,
            icon_color,
            clip,
        );
    }
}

/// 构造声明式搜索框容器节点：包含外框、左侧放大镜槽、中间自定义输入内容区与可选清除按钮。
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "legacy multi-bool signature; replace when refactoring this module"
)]
pub fn search_box<'a, A>(
    theme: &Theme,
    height: f32,
    focused: bool,
    clear_action: Option<A>,
    clear_hovered: bool,
    mut paint_input: impl FnMut(&mut Frame<'_>, Rect, Rect) + 'a,
) -> Node<'a, A> {
    let icon_color = theme.muted_heading_color();
    let radius = theme.control_radius();
    let fill = if theme.dark {
        Color::hex(0xFFFFFF).alpha(0.06)
    } else {
        theme.surface
    };
    let border_color = if focused {
        theme.accent.alpha(0.85)
    } else {
        theme.hairline()
    };
    let border_w = if focused { 1.5 } else { 1.0 };

    let icon_slot = custom((26.0, height), move |frame, rect, clip| {
        draw_magnifier(
            frame,
            (rect.x + 14.0, rect.y + rect.h / 2.0),
            icon_color,
            clip,
        );
    })
    .flex_shrink(0.0);

    let input_slot = custom((0.0, height), move |frame, rect, clip| {
        paint_input(frame, rect, clip);
    })
    .flex_1()
    .min_w(0.0)
    .h(height);

    let mut row = hstack()
        .w_full()
        .h(height)
        .pr(6.0)
        .gap(4.0)
        .bg(fill)
        .rounded(radius)
        .border(border_w, border_color)
        .items_center()
        .child(icon_slot)
        .child(input_slot);

    if let Some(action) = clear_action {
        let btn_color = if clear_hovered {
            theme.controls.ghost.hover.foreground
        } else {
            theme.text_muted
        };
        let hover_bg = theme.controls.ghost.hover.background;
        let btn_radius = theme.row_radius;
        let btn = custom((20.0, 20.0), move |frame, rect, clip| {
            if clear_hovered {
                frame.rect_clipped(rect, hover_bg, btn_radius, clip);
            }
            draw_close_mark(
                frame,
                (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0),
                6.0,
                btn_color,
                clip,
            );
        })
        .flex_shrink(0.0)
        .hit(action);
        row = row.child(btn);
    }
    row
}
