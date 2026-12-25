//! 滑动开关（Toggle Switch）及开关行组件。

use std::borrow::Cow;

use plinth_render::{Color, Frame, Rect, rounded_outline};

use super::Theme;
use super::traits::{Disableable, Selectable, UiCtx, Widget};
use crate::node::{Node, custom, hstack, spacer, text};

/// 声明式滑动开关 Builder（零 `hovered: bool` 参数，自动解析悬停与键盘焦点态）。
pub struct Switch<A> {
    on: bool,
    progress: Option<f32>,
    width: f32,
    height: f32,
    disabled: bool,
    action: A,
}

impl<A> Switch<A> {
    /// 创建一个默认尺寸（34 × 20）的滑动开关。
    pub fn new(on: bool, action: A) -> Self {
        Self {
            on,
            progress: None,
            width: 34.0,
            height: 20.0,
            disabled: false,
            action,
        }
    }

    /// 设置开关过渡动画进度（`0.0..=1.0`）。
    pub fn progress(mut self, progress: f32) -> Self {
        self.progress = Some(progress);
        self
    }

    /// 设置开关轨道宽度（逻辑像素）。
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// 设置开关轨道高度（逻辑像素）。
    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }
}

impl<A> Disableable for Switch<A> {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl<A> Selectable for Switch<A> {
    fn selected(mut self, selected: bool) -> Self {
        self.on = selected;
        self
    }
}

impl<'a, A> Widget<'a, A> for Switch<A> {
    fn build(self, ctx: UiCtx<'_>) -> Node<'a, A> {
        let theme = *ctx.theme;
        let t = self
            .progress
            .unwrap_or(if self.on { 1.0 } else { 0.0 })
            .clamp(0.0, 1.0);
        let radius = self.height / 2.0;
        let disabled = self.disabled;
        let track_base = if t <= 0.0 {
            theme.switch_off
        } else {
            let fill = if disabled {
                theme.accent_fill.alpha(theme.accent_fill.a * t * 0.45)
            } else {
                theme.accent_fill.alpha(theme.accent_fill.a * t)
            };
            Theme::over(theme.switch_off, fill)
        };
        let tint = if theme.dark {
            Color::hex(0xFFFFFF).alpha(0.08)
        } else {
            Color::hex(0x000000).alpha(0.05)
        };
        let active_tint = if theme.dark {
            Color::hex(0xFFFFFF).alpha(0.14)
        } else {
            Color::hex(0x000000).alpha(0.10)
        };
        let track_hover = Theme::over(track_base, tint);
        let track_active = Theme::over(track_base, active_tint);

        let knob_layer = custom((self.width, self.height), move |frame, track, clip| {
            if track.w <= 0.0 || track.h <= 0.0 {
                return;
            }
            if t < 1.0 {
                let outline = rounded_outline(
                    track.x + 0.5,
                    track.y + 0.5,
                    (track.w - 1.0).max(0.0),
                    (track.h - 1.0).max(0.0),
                    (radius - 0.5).max(0.0),
                );
                frame.stroke(&outline, 1.0, theme.surface_border, clip);
            }
            let knob = (track.h - 4.0).max(0.0);
            let left = track.x + 2.0;
            let x = left + (track.right() - 2.0 - knob - left) * t;
            let knob_rect = Rect::new(x, track.y + 2.0, knob, knob);
            if !theme.dark && !disabled {
                let shadow = Rect::new(knob_rect.x, knob_rect.y + 0.5, knob_rect.w, knob_rect.h);
                frame.rect_clipped(shadow, Color::hex(0x000000).alpha(0.08), knob / 2.0, clip);
            }
            let knob_color = if !disabled {
                theme.switch_knob
            } else {
                theme.switch_knob.alpha(0.6)
            };
            frame.rect_clipped(knob_rect, knob_color, knob_rect.h / 2.0, clip);
        });

        hstack()
            .w(self.width)
            .h(self.height)
            .flex_shrink(0.0)
            .bg(track_base)
            .rounded(radius)
            .when(!disabled, |n| {
                n.hover(move |s| s.bg(track_hover))
                    .active(move |s| s.bg(track_active))
                    .focus_visible(|s| s.border(1.5, theme.border_focused))
                    .hit(self.action)
            })
            .child(knob_layer)
    }
}

/// 开关组件渲染状态（支持离散状态及平滑滑动过渡进度）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SwitchState {
    /// 逻辑开关是否打开。
    pub on: bool,
    /// 可选动画进度（`0.0..=1.0`）；为 `None` 时直接取 `0.0` 或 `1.0`。
    pub progress: Option<f32>,
    /// 指针是否悬停。
    pub hovered: bool,
    /// 是否启用交互。
    pub enabled: bool,
}

impl SwitchState {
    /// 创建常规无动画、已启用的开关状态。
    pub const fn new(on: bool) -> Self {
        Self {
            on,
            progress: None,
            hovered: false,
            enabled: true,
        }
    }

    fn effective_progress(self) -> f32 {
        self.progress
            .unwrap_or(if self.on { 1.0 } else { 0.0 })
            .clamp(0.0, 1.0)
    }
}

/// 在 `track` 矩形内直接绘制开关轨道、状态填充、悬停遮罩与圆形滑块。
pub fn paint_switch(
    frame: &mut Frame<'_>,
    theme: &Theme,
    track: Rect,
    state: SwitchState,
    clip: Rect,
) {
    if track.w <= 0.0 || track.h <= 0.0 {
        return;
    }
    let t = state.effective_progress();
    let radius = track.h / 2.0;
    frame.rect_clipped(track, theme.switch_off, radius, clip);
    if t < 1.0 {
        let outline = rounded_outline(
            track.x + 0.5,
            track.y + 0.5,
            (track.w - 1.0).max(0.0),
            (track.h - 1.0).max(0.0),
            (radius - 0.5).max(0.0),
        );
        frame.stroke(&outline, 1.0, theme.surface_border, clip);
    }
    if t > 0.0 {
        let fill = if state.enabled {
            theme.accent_fill.alpha(theme.accent_fill.a * t)
        } else {
            theme.accent_fill.alpha(theme.accent_fill.a * t * 0.45)
        };
        frame.rect_clipped(track, fill, radius, clip);
    }
    if state.hovered && state.enabled {
        let tint = if theme.dark {
            Color::hex(0xFFFFFF).alpha(0.08)
        } else {
            Color::hex(0x000000).alpha(0.05)
        };
        frame.rect_clipped(track, tint, radius, clip);
    }
    let knob = (track.h - 4.0).max(0.0);
    let left = track.x + 2.0;
    let x = left + (track.right() - 2.0 - knob - left) * t;
    let knob_rect = Rect::new(x, track.y + 2.0, knob, knob);
    if !theme.dark && state.enabled {
        let shadow = Rect::new(knob_rect.x, knob_rect.y + 0.5, knob_rect.w, knob_rect.h);
        frame.rect_clipped(shadow, Color::hex(0x000000).alpha(0.08), knob / 2.0, clip);
    }
    let knob_color = if state.enabled {
        theme.switch_knob
    } else {
        theme.switch_knob.alpha(0.6)
    };
    frame.rect_clipped(knob_rect, knob_color, knob_rect.h / 2.0, clip);
}

/// 构造声明式开关节点（按给定宽高绘制并绑定点击命中标识 `action`）。
pub fn switch<'a, A>(
    theme: &Theme,
    width: f32,
    height: f32,
    state: SwitchState,
    action: A,
) -> Node<'a, A> {
    let theme = *theme;
    custom((width, height), move |frame, rect, clip| {
        paint_switch(frame, &theme, rect, state, clip);
    })
    .flex_shrink(0.0)
    .when(state.enabled, |n| n.hit(action))
}

/// 构造「左侧标签 + 右侧开关」整行声明式控件节点。
pub fn switch_row<'a, A>(
    theme: &Theme,
    font_size: f32,
    label: impl Into<Cow<'a, str>>,
    state: SwitchState,
    action: A,
) -> Node<'a, A> {
    let color = if state.enabled {
        theme.title_color()
    } else {
        theme.text_dim
    };
    hstack()
        .w_full()
        .min_h(theme.control_height)
        .items_center()
        .gap(12.0)
        .child(text(label).min_w(0.0).text_size(font_size).color(color))
        .child(spacer())
        .child(switch(theme, 34.0, 20.0, state, action))
}
