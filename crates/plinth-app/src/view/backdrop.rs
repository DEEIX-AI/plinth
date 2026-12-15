//! 工作区共享底面。只绘制卡片外露出的部分，所有条带使用同一个窗口坐标系。

use super::*;
use plinth_render::{ColorStop, GradientShape};
use plinth_theme::Backdrop;

pub(super) fn paint(app: &App, frame: &mut Frame<'_>, bg: Backdrop) {
    let l = &app.layout;
    let w = l.window;
    let c = l.card;
    let glass = app.sidebar_vibrancy_active();
    let opacity = if glass {
        (1.0 - f32::from(app.sidebar_transparency()) / 100.0).max(0.35)
    } else {
        1.0
    };
    let paint = |f: &mut Frame<'_>, clip: Rect| {
        if clip.w <= 0.0 || clip.h <= 0.0 {
            return;
        }
        if glass {
            f.clear_rect(clip, Color::hex(0).alpha(0.0));
        }
        fill(f, w, clip, bg, opacity, 0.0);
    };
    if c.w > 0.0 && c.h > 0.0 {
        paint(frame, Rect::new(w.x, w.y, c.x - w.x, w.h));
        paint(frame, Rect::new(c.x, w.y, c.w, c.y - w.y));
        paint(frame, Rect::new(c.right(), w.y, w.right() - c.right(), w.h));
        paint(
            frame,
            Rect::new(c.x, c.bottom(), c.w, w.bottom() - c.bottom()),
        );
        frame.rect(c, app.palette.editor_bg.over(app.palette.frame_bg));
    } else {
        frame.base(&base(app));
        if !app.panels.sidebar.peek {
            paint(frame, l.sidebar.intersect(w));
        }
    }
}

/// 同一套渐变用于窗口和主题选择器的缩略色样。
pub(super) fn fill(
    frame: &mut Frame<'_>,
    rect: Rect,
    clip: Rect,
    bg: Backdrop,
    opacity: f32,
    radius: f32,
) {
    let [a, b, c] = bg.stops;
    frame.fill_gradient(
        rect,
        radius,
        GradientShape::Linear(bg.angle),
        &[
            ColorStop::new(a.alpha(opacity), 0.0),
            ColorStop::new(b.alpha(opacity), bg.middle),
            ColorStop::new(c.alpha(opacity), 1.0),
        ],
        clip,
    );
    if let Some(glow) = bg.glow.filter(|_| radius == 0.0) {
        // 两倍大小的椭圆把径向起点移到窗口左上角。
        let outer = Rect::new(rect.x - rect.w, rect.y - rect.h, rect.w * 2.0, rect.h * 2.0);
        let alpha = (opacity + 0.1).min(1.0) * glow.a;
        frame.fill_gradient(
            outer,
            0.0,
            GradientShape::Radial,
            &[
                ColorStop::new(glow.alpha(alpha), 0.0),
                ColorStop::new(glow.alpha(0.0), bg.reach),
            ],
            clip,
        );
    }
}

/// 卡片圆角会擦掉外侧像素，按各自角点采样，避免四角出现同色补丁。
pub(super) fn corner(bg: Backdrop, window: Rect, x: f32, y: f32) -> Color {
    let (dx, cos) = bg.angle.to_radians().sin_cos();
    let dy = -cos;
    let t = ((x - window.x - window.w * 0.5) * dx + (y - window.y - window.h * 0.5) * dy)
        / (window.w * dx.abs() + window.h * dy.abs()).max(1.0)
        + 0.5;
    let [a, b, c] = bg.stops;
    let under = if t < bg.middle {
        b.mix(a, t.max(0.0) / bg.middle)
    } else {
        c.mix(b, (t.min(1.0) - bg.middle) / (1.0 - bg.middle))
    };
    let d = ((x - window.x) / window.w.max(1.0)).hypot((y - window.y) / window.h.max(1.0));
    bg.glow.map_or(under, |g| {
        g.mix(
            under,
            g.a * (1.0 - d / std::f32::consts::SQRT_2 / bg.reach).max(0.0),
        )
    })
}
