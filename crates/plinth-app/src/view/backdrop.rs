//! 工作区共享底面。只绘制卡片外露出的部分，所有条带使用同一个窗口坐标系。

use super::*;
use plinth_render::{ColorStop, GradientShape};
use plinth_theme::Backdrop;

pub(super) fn has_backdrop(app: &App) -> bool {
    let variant = app.theme_variant();
    variant.backdrop.is_some() || variant.backdrop_image.is_some()
}

pub(super) fn paint(app: &App, frame: &mut Frame<'_>, bg: Option<Backdrop>) {
    let l = &app.layout;
    let w = l.window;
    let c = l.card;
    let glass = app.sidebar_vibrancy_active();
    let opacity = if glass {
        (1.0 - f32::from(app.sidebar_transparency()) / 100.0).max(0.35)
    } else {
        1.0
    };
    let solid = if glass {
        sidebar_vibrancy_tint(app)
    } else {
        workspace_sidebar_bg(app)
    };
    let paint = |f: &mut Frame<'_>, clip: Rect| {
        if clip.w <= 0.0 || clip.h <= 0.0 {
            return;
        }
        if glass {
            f.clear_rect(clip, Color::hex(0).alpha(0.0));
        }
        if let Some(bg) = bg {
            fill(f, w, clip, bg, opacity, 0.0);
        } else {
            f.rect(clip, solid);
        }
        paint_image(app, f, w, clip, opacity);
    };
    if c.w > 0.0 && c.h > 0.0 {
        paint(frame, Rect::new(w.x, w.y, c.x - w.x, w.h));
        paint(frame, Rect::new(c.x, w.y, c.w, c.y - w.y));
        paint(frame, Rect::new(c.right(), w.y, w.right() - c.right(), w.h));
        paint(
            frame,
            Rect::new(c.x, c.bottom(), c.w, w.bottom() - c.bottom()),
        );
        // 系统标题栏只能用纯色。让渐变从同一颜色起步，在工具行内过渡回原来的底面。
        #[cfg(windows)]
        if app.config.ui_native_title_bar == Some(true) && bg.is_some() && c.y >= TOP_BAR {
            let tint = super::caption_bg(app);
            let strip = Rect::new(w.x, w.y, w.w, TOP_BAR);
            frame.fill_gradient(
                strip,
                0.,
                GradientShape::Linear(180.),
                &[ColorStop::new(tint, 0.), ColorStop::new(tint.alpha(0.), 1.)],
                strip,
            );
        }
        frame.rect(c, app.palette.editor_bg.over(app.palette.frame_bg));
    } else {
        frame.base(&base(app));
        // 分屏没有统一的编辑卡片。单独铺菜单和首行标签，沿用整窗渐变坐标。
        if l.title_menu.height > 0. {
            paint(frame, Rect::new(w.x, w.y, w.w, l.title_menu.height));
            let area = app.panes.area;
            paint(
                frame,
                Rect::new(
                    area.x,
                    l.title_menu.height,
                    area.w,
                    area.y + TOP_BAR - l.title_menu.height,
                ),
            );
        }
        if !app.panels.sidebar.peek {
            paint(frame, l.sidebar.intersect(w));
        }
        if !app.panels.right_sidebar.peek {
            paint(frame, l.right_sidebar.intersect(w));
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn paint_image(_app: &App, _frame: &mut Frame<'_>, _window: Rect, _clip: Rect, _opacity: f32) {}

#[cfg(not(target_arch = "wasm32"))]
fn paint_image(app: &App, frame: &mut Frame<'_>, window: Rect, clip: Rect, base_opacity: f32) {
    let Some(spec) = app.theme_variant().backdrop_image.as_ref() else {
        return;
    };
    let Some(spec_path) = spec.path.as_ref() else {
        return;
    };
    let alpha = (spec.opacity * base_opacity).clamp(0.0, 1.0);
    if alpha <= 0.001 {
        return;
    }
    let Some((cached_path, Some(px))) = app.frame.backdrop_image.as_ref() else {
        return;
    };
    if cached_path != spec_path || px.width == 0 || px.height == 0 {
        return;
    }
    frame.with_opacity(alpha, |f| match spec.fit {
        plinth_theme::BackdropFit::Stretch => {
            f.pixels_scaled(window, px.width, px.height, &px.rgba, clip);
        }
        plinth_theme::BackdropFit::Cover => {
            let src_ratio = px.width as f32 / px.height as f32;
            let dst_ratio = window.w / window.h.max(1.0);
            let (dw, dh) = if dst_ratio > src_ratio {
                (window.w, window.w / src_ratio)
            } else {
                (window.h * src_ratio, window.h)
            };
            let cover = Rect::new(
                window.x + (window.w - dw) * 0.5,
                window.y + (window.h - dh) * 0.5,
                dw,
                dh,
            );
            f.pixels_scaled(cover, px.width, px.height, &px.rgba, clip);
        }
        plinth_theme::BackdropFit::Tile => {
            let tw = (px.width as f32).max(16.0);
            let th = (px.height as f32).max(16.0);
            let start_col = ((clip.x - window.x) / tw).floor().max(0.0) as i32;
            let start_row = ((clip.y - window.y) / th).floor().max(0.0) as i32;
            let end_col = ((clip.right() - window.x) / tw).ceil().max(0.0) as i32;
            let end_row = ((clip.bottom() - window.y) / th).ceil().max(0.0) as i32;
            let mut drawn = 0usize;
            for row in start_row..end_row {
                for col in start_col..end_col {
                    if drawn >= 512 {
                        return;
                    }
                    let tile = Rect::new(
                        window.x + col as f32 * tw,
                        window.y + row as f32 * th,
                        tw,
                        th,
                    );
                    f.pixels_scaled(tile, px.width, px.height, &px.rgba, clip);
                    drawn += 1;
                }
            }
        }
    });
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
