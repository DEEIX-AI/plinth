//! 下拉选择器与二级子页面触发器组件。

use std::borrow::Cow;
use std::f32::consts::FRAC_PI_2;

use plinth_render::{Color, FontKind, Frame, Rect, Stroke, rounded_outline};

use super::Theme;
use super::traits::{Disableable, Sizable, Size, UiCtx, Widget};
use crate::layout::TextBasis;
use crate::node::{Node, custom};
use crate::wrap::truncate_end;

/// 声明式下拉选择器 / 子页面触发器 Builder（零 `hovered: bool` 参数）。
pub struct Select<'a, A> {
    label: Cow<'a, str>,
    width: f32,
    height: Option<f32>,
    size: Size,
    swatch: Option<Color>,
    open: bool,
    chevron_right: bool,
    disabled: bool,
    action: A,
}

impl<'a, A> Select<'a, A> {
    /// 创建一个默认宽 180px 的下拉选择器。
    pub fn new(label: impl Into<Cow<'a, str>>, action: A) -> Self {
        Self {
            label: label.into(),
            width: 180.0,
            height: None,
            size: Size::Medium,
            swatch: None,
            open: false,
            chevron_right: false,
            disabled: false,
            action,
        }
    }

    /// 设置控件宽度（逻辑像素）。
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// 覆盖控件高度（逻辑像素）。
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    /// 设置左侧可选颜色圆点。
    pub fn swatch(mut self, color: Color) -> Self {
        self.swatch = Some(color);
        self
    }

    /// 设置菜单展开状态。
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// 设置右侧箭头是否指向右侧（子页面跳转指示）。
    pub fn chevron_right(mut self, right: bool) -> Self {
        self.chevron_right = right;
        self
    }
}

impl<A> Disableable for Select<'_, A> {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl<A> Sizable for Select<'_, A> {
    fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }
}

impl<'a, A> Widget<'a, A> for Select<'a, A> {
    fn build(self, ctx: UiCtx<'_>) -> Node<'a, A> {
        let theme = *ctx.theme;
        let h = self
            .height
            .unwrap_or_else(|| self.size.control_height(&theme));
        let font_size = self.size.font_size(ctx);
        let radius = theme.control_radius();
        let disabled = self.disabled;
        let open = self.open;
        let states = theme.controls.secondary;
        let rest = states.resolve(!disabled, false, open);
        let label = self.label;
        let swatch = self.swatch;
        let chevron_right = self.chevron_right;
        let basis = ctx.basis;

        crate::node::custom_tinted(
            (self.width, h),
            rest.foreground,
            move |frame, rect, clip, color| {
                if rect.w <= 0.0 || rect.h <= 0.0 {
                    return;
                }
                let icon_only = label.is_empty() && swatch.is_none();
                let right = rect.right() - GLYPH_PAD;
                let arrow_color = if icon_only || open {
                    color
                } else if disabled {
                    theme.text_dim
                } else {
                    theme.text_muted
                };
                let arrow_center = if icon_only {
                    (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5)
                } else {
                    (right - 4.0, rect.y + rect.h / 2.0)
                };
                draw_chevron_glyph(frame, arrow_center, 6.0, chevron_right, arrow_color, clip);
                if icon_only {
                    return;
                }
                let mut x = rect.x + SELECT_INSET;
                if let Some(col) = swatch {
                    let dot = Rect::new(x, rect.y + (rect.h - 10.0) / 2.0, 10.0, 10.0);
                    frame.rect_clipped(dot, col, 5.0, clip);
                    let ring = rounded_outline(dot.x, dot.y, dot.w, dot.h, 5.0);
                    frame.stroke(&ring, 0.8, theme.surface_border, clip);
                    x = dot.right() + 7.0;
                }
                let room = Rect::new(x, rect.y, (right - ARROW_ROOM - x).max(0.0), rect.h);
                let shown = truncate_end(label.as_ref(), room.w, |s| {
                    frame.measure(FontKind::Ui, font_size, s)
                });
                let baseline = basis.baseline(room, font_size);
                frame.text(
                    FontKind::Ui,
                    font_size,
                    room.x,
                    baseline,
                    &shown,
                    color,
                    room.intersect(clip),
                );
            },
        )
        .bg(rest.background)
        .rounded(radius)
        .when(!disabled && !open, |n| {
            n.hover(move |s| s.colors(states.hover))
                .active(move |s| s.colors(states.pressed))
        })
        .when(!disabled, |n| {
            n.focus_visible(move |s| s.border(1.5, theme.border_focused))
                .hit(self.action)
        })
    }
}

const CHEVRON_STROKE: f32 = 1.2;
const SELECT_INSET: f32 = 10.0;
/// 下拉选择器文字起点相对控件左边缘的内边距（逻辑像素）。
pub const SELECT_TEXT_INSET: f32 = SELECT_INSET;
const GLYPH_PAD: f32 = 8.0;
const ARROW_ROOM: f32 = 16.0;

/// 下拉选择器与子页面触发器的渲染状态。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SelectState<'a> {
    /// 显示文字。
    pub label: &'a str,
    /// 可选前置颜色圆点（例如强调色指示圆点）。
    pub swatch: Option<Color>,
    /// 是否允许交互。
    pub enabled: bool,
    /// 指针是否悬停。
    pub hovered: bool,
    /// 下拉菜单是否处于展开态。
    pub open: bool,
    /// 右侧箭头是否朝右（子页面触发器）；为 `false` 时朝下（下拉选择器）。
    pub chevron_right: bool,
}

impl<'a> SelectState<'a> {
    /// 构造默认已启用、朝下的下拉选择器状态。
    pub const fn new(label: &'a str) -> Self {
        Self {
            label,
            swatch: None,
            enabled: true,
            hovered: false,
            open: false,
            chevron_right: false,
        }
    }
}

fn draw_chevron_glyph(
    frame: &mut Frame<'_>,
    (cx, cy): (f32, f32),
    size: f32,
    right: bool,
    color: Color,
    clip: Rect,
) {
    let mut draw_one = |(ox, oy): (f32, f32), span: f32, angle: f32| {
        let (a, b) = (span / 2.0, span / 4.0);
        let (sin, cos) = angle.sin_cos();
        let turn = |(x, y): (f32, f32)| (ox + x * cos - y * sin, oy + x * sin + y * cos);
        let [p0, p1, p2] = [(-b, -a), (b, 0.0), (-b, a)].map(turn);
        let lines = [
            Stroke::Line(p0.0, p0.1, p1.0, p1.1),
            Stroke::Line(p1.0, p1.1, p2.0, p2.1),
        ];
        frame.stroke(&lines, CHEVRON_STROKE, color, clip);
    };
    if right {
        draw_one((cx, cy), size, 0.0);
    } else if cfg!(target_os = "macos") {
        draw_one((cx, cy - 2.6), 5.0, -FRAC_PI_2);
        draw_one((cx, cy + 2.6), 5.0, FRAC_PI_2);
    } else {
        draw_one((cx, cy + 0.5), size, FRAC_PI_2);
    }
}

/// 在 `rect` 内绘制带可选颜色圆点与方向箭头的下拉选择/子页面触发器。
pub fn paint_select(
    frame: &mut Frame<'_>,
    theme: &Theme,
    basis: TextBasis,
    rect: Rect,
    font_size: f32,
    state: SelectState<'_>,
    clip: Rect,
) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let hovered = state.enabled && state.hovered;
    let radius = theme.control_radius();
    let colors = theme
        .controls
        .secondary
        .resolve(state.enabled, hovered, state.open);
    frame.rect_clipped(rect, colors.background, radius, clip);

    let icon_only = state.label.is_empty() && state.swatch.is_none();
    let right = rect.right() - GLYPH_PAD;
    let arrow_color = if !state.enabled {
        theme.text_dim
    } else if icon_only || state.open || hovered {
        colors.foreground
    } else {
        theme.text_muted
    };
    let arrow_center = if icon_only {
        (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5)
    } else {
        (right - 4.0, rect.y + rect.h / 2.0)
    };
    draw_chevron_glyph(
        frame,
        arrow_center,
        6.0,
        state.chevron_right,
        arrow_color,
        clip,
    );
    if icon_only {
        return;
    }

    let mut x = rect.x + SELECT_INSET;
    if let Some(col) = state.swatch {
        let dot = Rect::new(x, rect.y + (rect.h - 10.0) / 2.0, 10.0, 10.0);
        frame.rect_clipped(dot, col, 5.0, clip);
        let ring = rounded_outline(dot.x, dot.y, dot.w, dot.h, 5.0);
        frame.stroke(&ring, 0.8, theme.surface_border, clip);
        x = dot.right() + 7.0;
    }
    let room = Rect::new(x, rect.y, (right - ARROW_ROOM - x).max(0.0), rect.h);
    let text = truncate_end(state.label, room.w, |s| {
        frame.measure(FontKind::Ui, font_size, s)
    });
    let color = colors.foreground;
    let baseline = basis.baseline(room, font_size);
    frame.text(
        FontKind::Ui,
        font_size,
        room.x,
        baseline,
        &text,
        color,
        room.intersect(clip),
    );
}

/// 构造声明式下拉选择器 / 子页面触发器节点。
pub fn select<'a, A>(
    theme: &Theme,
    font_size: f32,
    width: f32,
    state: SelectState<'a>,
    action: A,
) -> Node<'a, A> {
    let theme = *theme;
    let label = state.label.to_owned();
    let swatch = state.swatch;
    let enabled = state.enabled;
    let hovered = state.hovered;
    let open = state.open;
    let chevron_right = state.chevron_right;
    let ui_size = font_size;

    custom((width, theme.control_height), move |frame, rect, clip| {
        let m = frame.measure(FontKind::Ui, ui_size, "Hg");
        let _ = m;
        // 尽量从矩形高度与字体比例估算近似光学中心，避免额外捕获状态。
        let basis = TextBasis {
            ui_size,
            x_height: ui_size * 0.52,
            cap_height: ui_size * 0.72,
        };
        paint_select(
            frame,
            &theme,
            basis,
            rect,
            ui_size,
            SelectState {
                label: &label,
                swatch,
                enabled,
                hovered,
                open,
                chevron_right,
            },
            clip,
        );
    })
    .hit(action)
}
