//! 主题工作室悬浮交互式拾色器与透明色块绘制（纯硬件抗锯齿 SDF 圆角，拒绝锯齿方角与假透明）。

use plinth_render::{FontKind, Frame, Rect};
use plinth_theme::{Palette, Rgba, contrast};

use super::super::*;
use super::widgets;
use crate::app::settings::theme_studio::meta::hsv_to_rgba;
use crate::layout::SettingsPart;
use crate::layout::theme_studio::ColorPickerLayout;

const WHITE: Rgba = Rgba::hex(0xFFFFFF);

/// 按需绘制颜色触发块预览：不透明色直接填充圆角矩形；仅在 `alpha < 0.995` 时渲染真透明棋盘底纹。
pub(super) fn draw_swatch(
    frame: &mut Frame<'_>,
    p: &Palette,
    rect: Rect,
    color: Rgba,
    radius: f32,
    clip: Rect,
) {
    if color.a >= 0.995 {
        frame.rect_clipped(rect, color, radius, clip);
        return;
    }
    let fg = color;
    rasterize_rounded(frame, rect, radius, clip, |u, _v, px, py, cell| {
        let _ = u;
        let ch = checker_rgb(px, py, cell, p.dark);
        let a = fg.a.clamp(0.0, 1.0);
        (
            fg.r * a + ch.0 * (1.0 - a),
            fg.g * a + ch.1 * (1.0 - a),
            fg.b * a + ch.2 * (1.0 - a),
            1.0,
        )
    });
}

/// 在卡片最顶层绘制带软阴影的悬浮拾色器弹窗。
pub(super) fn draw_popover(
    app: &App,
    frame: &mut Frame<'_>,
    cp: &ColorPickerLayout,
    clip: Rect,
    hits: &mut plinth_cpui::HitMap<SettingsPart>,
) {
    let p = &app.palette;
    draw_card(frame, p, cp.card, SETTINGS_CARD_RADIUS, p.popup_bg);

    // 1. 顶部信息栏：当前色块预览 + 色值/变量文本 + 对比度 + 关闭按钮
    draw_swatch(frame, p, cp.preview_rect, cp.current_color, 4.0, clip);
    let p_outline = icons::rounded_outline(
        cp.preview_rect.x,
        cp.preview_rect.y,
        cp.preview_rect.w,
        cp.preview_rect.h,
        4.0,
    );
    frame.stroke(&p_outline, 0.9, p.border, clip);

    hits.merge(widgets::close_button(
        app,
        frame,
        cp.close_rect,
        5.8,
        clip,
        None,
        Some(SettingsPart::ThemeStudio(
            crate::app::settings::ThemeStudioPart::PickerClose,
        )),
    ));

    let card_c = app
        .settings
        .theme_studio()
        .and_then(|s| s.preview_theme.as_ref())
        .and_then(|t| t.variant(app.palette.dark))
        .map_or(p.editor_bg, |v| v.palette.editor_bg);
    let ratio = contrast(cp.current_color.over(card_c), card_c);
    let ratio_text = format!("{ratio:.1}:1");
    let ratio_w = frame.measure(FontKind::Ui, app.fonts.ui_small, &ratio_text);
    let ratio_x = (cp.close_rect.x - 8.0 - ratio_w).max(cp.preview_rect.right() + 6.0);
    ui_text_small(
        frame,
        app,
        ratio_x,
        cp.header_rect,
        &ratio_text,
        p.text_muted,
        clip,
    );

    let val_x = cp.preview_rect.right() + 8.0;
    let val_room = (ratio_x - 8.0 - val_x).max(0.0);
    if val_room > 16.0 {
        let shown_val = ellipsize(frame, &cp.value_label, app.fonts.ui_small, val_room);
        ui_text_small(
            frame,
            app,
            val_x,
            cp.header_rect,
            &shown_val,
            widgets::title_color(p),
            clip,
        );
    }

    // 2. 2D 饱和度 × 明度色域格（逐像素连续渐变 + SDF 圆角）
    let hue = cp.state.h;
    rasterize_rounded(frame, cp.sv_rect, 6.0, clip, |u, v, _, _, _| {
        let c = hsv_to_rgba(hue, u, 1.0 - v, 1.0);
        (c.r, c.g, c.b, 1.0)
    });
    let svo = icons::rounded_outline(cp.sv_rect.x, cp.sv_rect.y, cp.sv_rect.w, cp.sv_rect.h, 6.0);
    frame.stroke(&svo, 1.0, p.border, clip);

    let tx = (cp.sv_rect.x + cp.state.s.clamp(0.0, 1.0) * cp.sv_rect.w)
        .clamp(cp.sv_rect.x + 5.0, cp.sv_rect.right() - 5.0);
    let ty = (cp.sv_rect.y + (1.0 - cp.state.v.clamp(0.0, 1.0)) * cp.sv_rect.h)
        .clamp(cp.sv_rect.y + 5.0, cp.sv_rect.bottom() - 5.0);
    draw_slider_knob(frame, (tx, ty), 5.5, cp.current_color.alpha(1.0), p, clip);

    // 3. 色相胶囊滑条（逐像素连续彩虹 + SDF 胶囊圆角）
    let hue_r = cp.hue_rect.h * 0.5;
    rasterize_rounded(frame, cp.hue_rect, hue_r, clip, |u, _, _, _, _| {
        let c = hsv_to_rgba(u * 360.0, 1.0, 1.0, 1.0);
        (c.r, c.g, c.b, 1.0)
    });
    let ho = icons::rounded_outline(
        cp.hue_rect.x,
        cp.hue_rect.y,
        cp.hue_rect.w,
        cp.hue_rect.h,
        hue_r,
    );
    frame.stroke(&ho, 1.0, p.border, clip);
    let hx = (cp.hue_rect.x + (cp.state.h / 360.0).clamp(0.0, 1.0) * cp.hue_rect.w)
        .clamp(cp.hue_rect.x + 6.5, cp.hue_rect.right() - 6.5);
    let hue_color = hsv_to_rgba(cp.state.h, 1.0, 1.0, 1.0);
    draw_slider_knob(
        frame,
        (hx, cp.hue_rect.y + cp.hue_rect.h * 0.5),
        6.5,
        hue_color,
        p,
        clip,
    );

    // 4. 透明度胶囊滑条（主题色棋盘底纹 + 连续透明度渐变 + SDF 胶囊圆角）
    let alpha_r = cp.alpha_rect.h * 0.5;
    let base = cp.current_color;
    let dark = p.dark;
    rasterize_rounded(frame, cp.alpha_rect, alpha_r, clip, |u, _, px, py, cell| {
        let ch = checker_rgb(px, py, cell, dark);
        (
            base.r * u + ch.0 * (1.0 - u),
            base.g * u + ch.1 * (1.0 - u),
            base.b * u + ch.2 * (1.0 - u),
            1.0,
        )
    });
    let ao = icons::rounded_outline(
        cp.alpha_rect.x,
        cp.alpha_rect.y,
        cp.alpha_rect.w,
        cp.alpha_rect.h,
        alpha_r,
    );
    frame.stroke(&ao, 1.0, p.border, clip);
    let ax = (cp.alpha_rect.x + cp.state.a.clamp(0.0, 1.0) * cp.alpha_rect.w)
        .clamp(cp.alpha_rect.x + 6.5, cp.alpha_rect.right() - 6.5);
    let alpha_knob_color = cp.current_color.over(widgets::card_bg(p));
    draw_slider_knob(
        frame,
        (ax, cp.alpha_rect.y + cp.alpha_rect.h * 0.5),
        6.5,
        alpha_knob_color,
        p,
        clip,
    );

    // 5. 语义变量快捷绑定胶囊 (`$frame`, `$card`, `$text`, ...)
    for &(idx, rect, label) in &cp.semantic_rects {
        hits.merge(widgets::button_sized(
            app,
            frame,
            rect,
            widgets::ButtonStyle {
                label,
                font_size: 11.0,
                role: ButtonRole::Normal,
                enabled: true,
                action: Some(SettingsPart::ThemeStudio(
                    crate::app::settings::ThemeStudioPart::PickerSemantic(idx),
                )),
            },
            clip,
        ));
    }

    // 6. 协调快速色卡
    for &(_idx, rect, col) in &cp.swatch_rects {
        let hovered = widgets::hovered_rect(app, rect, clip, None);
        frame.rect_clipped(rect, col, 4.0, clip);
        let so = icons::rounded_outline(rect.x, rect.y, rect.w, rect.h, 4.0);
        frame.stroke(
            &so,
            if hovered { 1.6 } else { 0.8 },
            if hovered { p.accent } else { p.border },
            clip,
        );
    }
}

pub(in crate::view::settings) fn draw_slider_knob(
    frame: &mut Frame<'_>,
    center: (f32, f32),
    radius: f32,
    fill: Rgba,
    _p: &Palette,
    clip: Rect,
) {
    let outer = Rect::new(
        center.0 - radius,
        center.1 - radius,
        radius * 2.0,
        radius * 2.0,
    );
    frame.rect_clipped(outer, fill, radius, clip);
    let dark_ring = icons::rounded_outline(
        outer.x - 0.8,
        outer.y - 0.8,
        outer.w + 1.6,
        outer.h + 1.6,
        radius + 0.8,
    );
    frame.stroke(&dark_ring, 1.0, Rgba::hex(0x000000).alpha(0.32), clip);
    let white_ring = icons::rounded_outline(outer.x, outer.y, outer.w, outer.h, radius);
    frame.stroke(&white_ring, 1.8, WHITE, clip);
}

fn checker_rgb(px: usize, py: usize, cell: usize, dark: bool) -> (f32, f32, f32) {
    let even = ((px / cell) + (py / cell)).is_multiple_of(2);
    let col = match (dark, even) {
        (true, true) => Rgba::hex(0x2F3440),
        (true, false) => Rgba::hex(0x21242D),
        (false, true) => Rgba::hex(0xFFFFFF),
        (false, false) => Rgba::hex(0xE2E5EC),
    };
    (col.r, col.g, col.b)
}

fn rounded_rect_coverage(px: f32, py: f32, w: f32, h: f32, radius: f32) -> f32 {
    let hw = w * 0.5;
    let hh = h * 0.5;
    let r = radius.clamp(0.0, hw.min(hh));
    let cx = px + 0.5 - hw;
    let cy = py + 0.5 - hh;
    let qx = cx.abs() - (hw - r);
    let qy = cy.abs() - (hh - r);
    let out = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    let inside = qx.max(qy).min(0.0);
    let dist = out + inside - r;
    (0.5 - dist).clamp(0.0, 1.0)
}

fn rasterize_rounded(
    frame: &mut Frame<'_>,
    rect: Rect,
    radius: f32,
    clip: Rect,
    sample: impl Fn(f32, f32, usize, usize, usize) -> (f32, f32, f32, f32),
) {
    let scale = frame.scale().max(0.5);
    let x0 = (rect.x * scale).round() as i32;
    let y0 = (rect.y * scale).round() as i32;
    let x1 = (rect.right() * scale).round() as i32;
    let y1 = (rect.bottom() * scale).round() as i32;
    let pw = (x1 - x0).max(0) as usize;
    let ph = (y1 - y0).max(0) as usize;
    if pw == 0 || ph == 0 {
        return;
    }

    let cell = (4.0 * scale).round().max(2.0) as usize;
    let r_px = radius * scale;
    let wf = pw as f32;
    let hf = ph as f32;
    let mut buf = vec![0u8; pw * ph * 4];

    for py in 0..ph {
        let v = (py as f32 + 0.5) / hf;
        for px in 0..pw {
            let cov = rounded_rect_coverage(px as f32, py as f32, wf, hf, r_px);
            if cov <= 0.001 {
                continue;
            }
            let u = (px as f32 + 0.5) / wf;
            let (r, g, b, a) = sample(u, v, px, py, cell);
            let idx = (py * pw + px) * 4;
            buf[idx] = (r.clamp(0.0, 1.0) * 255.0).round() as u8;
            buf[idx + 1] = (g.clamp(0.0, 1.0) * 255.0).round() as u8;
            buf[idx + 2] = (b.clamp(0.0, 1.0) * 255.0).round() as u8;
            buf[idx + 3] = ((a * cov).clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }

    frame.pixels((rect.x, rect.y), pw as u32, ph as u32, &buf, clip);
}
