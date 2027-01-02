//! 离散和连续滑杆共用的轨道、拖动几何与绘制。数值范围和编辑交给宿主。
use super::{Disableable, Theme, UiCtx, Widget};
use crate::node::{Node, custom};
use plinth_render::{Color, Frame, Rect};

const THUMB_W: f32 = 20.;
const THUMB_H: f32 = 13.;

/// 轨道、滑块中心移动范围和可选的读数区。无读数时 value 宽度为零。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SliderParts {
    /// 完整滑杆区域。
    pub bar: Rect,
    /// 滑块中心的有效范围。
    pub track: Rect,
    /// 右端读数和内联编辑区域。
    pub value: Rect,
}
impl SliderParts {
    /// 占满控件宽度。
    pub fn new(rect: Rect) -> Self {
        Self::split(rect, 0.)
    }

    /// 为数字与单位预留固定空间。
    pub fn with_value(rect: Rect) -> Self {
        Self::split(rect, 64f32.min(rect.w * 0.36))
    }

    fn split(rect: Rect, width: f32) -> Self {
        let value = Rect::new(rect.right() - width, rect.y, width, rect.h);
        let gap = if width > 0. { 10. } else { 0. };
        let bar = Rect::new(rect.x, rect.y, (rect.w - width - gap).max(0.), rect.h);
        let inset = (THUMB_W + if width > 0. { 0. } else { 2. }).min((bar.w - 1.).max(0.));
        let track = Rect::new(bar.x + inset / 2., bar.y, (bar.w - inset).max(0.), bar.h);
        Self { bar, track, value }
    }
    /// 数值与轨道对齐的中心线。
    pub fn center_y(self) -> f32 {
        self.bar.y + self.bar.h * 0.5 - 2.
    }
    /// 将比例映射到滑块中心。
    pub fn knob_x(self, fraction: f32) -> f32 {
        self.track.x + self.track.w * fraction.clamp(0., 1.)
    }
    /// 将鼠标或触控位置映射回进度，允许拖动时越过两端。
    pub fn fraction_at(track: Rect, x: f32) -> f32 {
        ((x - track.x) / track.w.max(1.)).clamp(0., 1.)
    }

    /// 从滑块边缘开始拖动时保留抓取偏移，直接点击轨道时跳到指针位置。
    pub fn drag_track(self, x: f32, fraction: f32) -> Rect {
        let grab = x - self.knob_x(fraction);
        let mut track = self.track;
        if grab.abs() <= (self.bar.w - self.track.w) * 0.5 {
            track.x += grab;
        }
        track
    }
}

/// 归一化滑杆。既可以生成带命中的节点，也可用宿主布局直接绘制。
pub struct Slider<A> {
    fraction: f32,
    origin: f32,
    ticks: usize,
    hovered: bool,
    dragging: bool,
    disabled: bool,
    action: A,
}
impl<A> Slider<A> {
    /// 当前进度和交互动作。
    pub fn new(fraction: f32, action: A) -> Self {
        Self {
            fraction: fraction.clamp(0., 1.),
            origin: 0.,
            ticks: 0,
            hovered: false,
            dragging: false,
            disabled: false,
            action,
        }
    }
    /// 刻度数量，包含两端。
    pub fn ticks(mut self, count: usize) -> Self {
        self.ticks = count;
        self
    }
    /// 填充的起点，适合带正负值的滑杆。
    pub fn origin(mut self, fraction: f32) -> Self {
        self.origin = fraction.clamp(0., 1.);
        self
    }
    /// 指针位于轨道。
    pub fn hovered(mut self, on: bool) -> Self {
        self.hovered = on;
        self
    }
    /// 当前正在拖动。
    pub fn dragging(mut self, on: bool) -> Self {
        self.dragging = on;
        self
    }

    /// 使用既有布局绘制，不接管读数和输入法。
    pub fn paint(&self, frame: &mut Frame<'_>, theme: &Theme, parts: SliderParts, clip: Rect) {
        let clip = clip.intersect(parts.bar);
        if clip.w <= 0. || clip.h <= 0. {
            return;
        }
        frame.with_opacity(if self.disabled { 0.42 } else { 1. }, |frame| {
            let cy = parts.center_y();
            let x = parts.knob_x(self.fraction);
            let readout = parts.value.w > 0.;
            let h = if readout { 4.5 } else { 6. };
            let groove = Rect::new(parts.bar.x, cy - h / 2., parts.bar.w, h);
            let start = if self.origin == 0. {
                groove.x
            } else {
                parts.knob_x(self.origin)
            };
            let fill = (self.fraction != self.origin).then_some((start, x));
            paint_recessed_track(frame, groove, fill, theme.dark, theme.accent_fill, clip);
            let stride = match self.ticks {
                0..=6 => 1,
                7..=14 => 2,
                _ => 4,
            };
            if self.ticks >= 2 {
                let y = cy + if readout { 9. } else { 10.5 };
                for i in 0..self.ticks {
                    let t = i as f32 / (self.ticks - 1) as f32;
                    let origin = self.origin > 0. && (t - self.origin).abs() < 0.01;
                    if !origin && i + 1 != self.ticks && i % stride != 0 {
                        continue;
                    }
                    let r = if origin { 1.25 } else { 1. };
                    let alpha = match (theme.dark, origin) {
                        (true, true) => 0.48,
                        (false, true) => 0.38,
                        (true, false) => 0.22,
                        _ => 0.16,
                    };
                    frame.rect_clipped(
                        Rect::new(parts.knob_x(t) - r, y - r, 2. * r, 2. * r),
                        theme.text.alpha(alpha),
                        r,
                        clip,
                    );
                }
            }
            let drag = self.dragging && !self.disabled;
            let w = THUMB_W + if drag { 1.5 } else { 0. };
            let h = THUMB_H + if drag { 1. } else { 0. };
            let knob = Rect::new(x - w / 2., cy - h / 2., w, h);
            let r = h / 2.;
            if self.hovered && !drag && !self.disabled {
                frame.rect_clipped(
                    knob.inset(-2., -2.),
                    theme.accent.alpha(if theme.dark { 0.18 } else { 0.12 }),
                    r + 2.,
                    clip,
                );
            }
            frame.within(clip, |frame| {
                let black = Color::hex(0);
                for (blur, offset, a) in [
                    (4.5, 1.5, if theme.dark { 0.44 } else { 0.14 }),
                    (1.5, 0.5, if theme.dark { 0.30 } else { 0.10 }),
                ] {
                    frame.shadow(knob, r, blur, offset, black.alpha(a), None);
                }
                frame.rect_clipped(
                    knob,
                    black.alpha(if theme.dark { 0.24 } else { 0.065 }),
                    r,
                    clip,
                );
                frame.rect_clipped(knob.inset(0.5, 0.5), theme.switch_knob, r - 0.5, clip);
            });
        });
    }
}
impl<A> Disableable for Slider<A> {
    fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
}
impl<'a, A> Widget<'a, A> for Slider<A> {
    fn build(self, ctx: UiCtx<'_>) -> Node<'a, A> {
        let theme = *ctx.theme;
        let enabled = !self.disabled;
        let action = self.action;
        let slider = Slider::new(self.fraction, ())
            .ticks(self.ticks)
            .origin(self.origin)
            .hovered(self.hovered)
            .dragging(self.dragging)
            .disabled(self.disabled);
        custom((120., theme.control_height), move |f, r, c| {
            slider.paint(f, &theme, SliderParts::new(r), c)
        })
        .w_full()
        .h(theme.control_height)
        .rounded(theme.row_radius)
        .when(enabled, |n| {
            n.focus_visible(|s| s.border(1.5, theme.border_focused))
                .hit(action)
        })
    }
}

fn paint_recessed_track(
    frame: &mut Frame<'_>,
    groove: Rect,
    fill_span: Option<(f32, f32)>,
    dark: bool,
    accent_fill: Color,
    clip: Rect,
) {
    let r = groove.h / 2.0;
    let base = if dark {
        Color::hex(0xffffff).alpha(0.14)
    } else {
        Color::hex(0).alpha(0.095)
    };
    frame.rect_clipped(groove, base, r, clip);

    if let Some((start_x, end_x)) = fill_span {
        let x0 = start_x.min(end_x).max(groove.x);
        let x1 = start_x.max(end_x).min(groove.right());
        let w = x1 - x0;
        if w > 0.5 {
            frame.rect_clipped(Rect::new(x0, groove.y, w, groove.h), accent_fill, r, clip);
        }
    }

    let rim = if dark {
        Color::hex(0xffffff).alpha(0.06)
    } else {
        Color::hex(0).alpha(0.045)
    };
    let outline = plinth_render::rounded_outline(
        groove.x + 0.5,
        groove.y + 0.5,
        (groove.w - 1.0).max(0.0),
        (groove.h - 1.0).max(0.0),
        (r - 0.5).max(0.0),
    );
    frame.stroke(&outline, 1.0, rim, clip);
}
