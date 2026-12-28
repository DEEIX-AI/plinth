//! 「关于」页的主卡片、Winc 友链卡与四层可交互动态「小隙」徽标。

use std::sync::LazyLock;
use std::time::Duration;

use plinth_i18n::t;
use plinth_preview::image::Pixels;
use plinth_render::{FontKind, Frame, Rect};

use super::*;
use crate::layout::{AboutAction, AboutLayout};

/// 第 1 层：底板纸感圆角方块、阴影、深色夹层、上层蓝板与眼白（与 `assets/icon.svg` 完全同源）。
const MASCOT_BG_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">
  <defs>
    <linearGradient id="paper" x1="0" y1="0" x2=".18" y2="1">
      <stop stop-color="#FFFDF9"/>
      <stop offset="1" stop-color="#F5EFE5"/>
    </linearGradient>
    <linearGradient id="edge" x1="0" y1="0" x2="0" y2="1">
      <stop stop-color="#FFFFFF" stop-opacity=".84"/>
      <stop offset=".48" stop-color="#FFFDF9" stop-opacity=".10"/>
      <stop offset="1" stop-color="#231639" stop-opacity=".13"/>
    </linearGradient>
    <radialGradient id="shadow">
      <stop stop-color="#211635" stop-opacity=".24"/>
      <stop offset=".5" stop-color="#392437" stop-opacity=".08"/>
      <stop offset="1" stop-color="#392437" stop-opacity="0"/>
    </radialGradient>
    <linearGradient id="top" x1="0" y1="0" x2=".36" y2=".92">
      <stop stop-color="#66A4FF"/>
      <stop offset=".5" stop-color="#415CFE"/>
      <stop offset="1" stop-color="#432AF6"/>
    </linearGradient>
  </defs>
  <rect x="52" y="52" width="920" height="920" rx="222" fill="url(#paper)"/>
  <rect x="56" y="56" width="912" height="912" rx="218" fill="none" stroke="url(#edge)" stroke-width="8"/>
  <ellipse cx="474" cy="804" rx="316" ry="39" fill="url(#shadow)"/>
  <g transform="translate(0 14)">
    <path fill="#14122E" d="M241 411 739 297Q777 366 778 510L729 629 257 666Z"/>
    <path fill="url(#top)" d="M175 485C159 387 234 324 370 305C524 283 591 177 724 227C826 265 871 427 726 418C524 396 436 550 256 545Q187 543 175 485Z"/>
    <g transform="translate(593 482) rotate(-11) scale(1.13)">
      <ellipse transform="translate(-62 0) rotate(6)" rx="57" ry="85" fill="#FFFBEB"/>
      <ellipse transform="translate(62 0) rotate(6)" rx="57" ry="85" fill="#FFFBEB"/>
    </g>
  </g>
</svg>"##;

/// 第 2 层：可随鼠标移动的瞳孔与高光。
const MASCOT_PUPILS_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">
  <g transform="translate(0 14)">
    <g transform="translate(593 482) rotate(-11) scale(1.13)">
      <g transform="translate(-62 0) rotate(6)">
        <ellipse cx="16" cy="-8" rx="32" ry="54" fill="#170E20"/>
        <circle cx="9" cy="-37" r="10" fill="#FFFDF8"/>
      </g>
      <g transform="translate(62 0) rotate(6)">
        <ellipse cx="16" cy="-8" rx="32" ry="54" fill="#170E20"/>
        <circle cx="9" cy="-37" r="10" fill="#FFFDF8"/>
      </g>
    </g>
  </g>
</svg>"##;

/// 第 3 层：下层蓝色板材（遮挡眼眶下沿，保持与 `assets/icon.svg` 一致的叠放顺序）。
const MASCOT_FRONT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">
  <defs>
    <linearGradient id="base" x1="0" y1="0" x2=".2" y2=".92">
      <stop stop-color="#556FFF"/>
      <stop offset=".5" stop-color="#3941F4"/>
      <stop offset="1" stop-color="#3213DF"/>
    </linearGradient>
  </defs>
  <g transform="translate(0 14)">
    <path fill="url(#base)" d="M203 686Q166 551 310 562C567 590 662 424 793 465C882 493 872 638 777 708Q703 763 572 762C456 761 276 843 203 686Z"/>
  </g>
</svg>"##;

/// 第 4 层：橙色灵感小火花（点击时轻抬、悬停时微浮）。
const MASCOT_SPARK_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">
  <defs>
    <linearGradient id="spark" x1="0" y1="0" x2=".6" y2="1">
      <stop stop-color="#FF9945"/>
      <stop offset="1" stop-color="#FF6828"/>
    </linearGradient>
  </defs>
  <g transform="translate(0 14)">
    <path fill="url(#spark)" d="M285 251C227 242 224 162 284 158C330 156 374 224 350 244Q342 254 285 251Z"/>
  </g>
</svg>"##;

struct MascotLayers {
    bg: Pixels,
    pupils: Pixels,
    front: Pixels,
    spark: Pixels,
}

fn mascot_layers() -> Option<&'static MascotLayers> {
    static LAYERS: LazyLock<Option<MascotLayers>> = LazyLock::new(|| {
        Some(MascotLayers {
            bg: plinth_preview::svg::thumbnail(MASCOT_BG_SVG, None, 128).ok()?,
            pupils: plinth_preview::svg::thumbnail(MASCOT_PUPILS_SVG, None, 128).ok()?,
            front: plinth_preview::svg::thumbnail(MASCOT_FRONT_SVG, None, 128).ok()?,
            spark: plinth_preview::svg::thumbnail(MASCOT_SPARK_SVG, None, 128).ok()?,
        })
    });
    LAYERS.as_ref()
}

fn draw_animated_mascot(
    app: &mut App,
    frame: &mut Frame<'_>,
    tile: Rect,
    hovered: bool,
    clip: Rect,
) {
    let Some(layers) = mascot_layers() else {
        super::workspace::start::draw_app_icon(frame, tile, clip);
        return;
    };

    let (blink, spark_extra) = if let Some(clock) = app.settings.about_mascot_hop {
        let t = clock.linear();
        let blink = if (0.06..=0.48).contains(&t) {
            let phase = (t - 0.06) / 0.42;
            1.0 - (phase * 2.0 - 1.0).abs()
        } else {
            0.0
        };
        let spark_t = ((t - 0.04) / 0.96).clamp(0.0, 1.0);
        let spark_extra = (spark_t * std::f32::consts::PI).sin().max(0.0) * 2.0;
        (blink, spark_extra)
    } else {
        (0.0, 0.0)
    };

    let anim_on = app.clock(Duration::from_millis(1)).is_some();
    let (gaze_x, gaze_y) = if anim_on
        && let Some((mx, my)) = widgets::pointer_in(app, clip, None)
        && (mx != 0.0 || my != 0.0)
    {
        let cx = tile.x + tile.w / 2.0;
        let cy = tile.y + tile.h / 2.0;
        let dx = mx - cx;
        let dy = my - cy;
        let dist = (dx * dx + dy * dy).sqrt();
        if dist > 0.5 {
            let strength = (dist / 130.0).min(1.0);
            let nx = dx / dist;
            let ny = dy / dist;
            let scale = tile.w / 42.0;
            // 默认瞳孔略向右看，收紧行程避免越出眼白或显得耷拉。
            let gx = if nx < 0.0 { nx * 1.8 } else { nx * 0.55 } * strength * scale;
            let gy = if ny < 0.0 { ny * 0.9 } else { ny * 0.75 } * strength * scale;
            (gx, gy)
        } else {
            (0.0, 0.0)
        }
    } else {
        (0.0, 0.0)
    };

    let spark_dy = -spark_extra - if hovered { 1.2 } else { 0.0 };

    // 柔和落地阴影
    let mut shadow = tile;
    shadow.y += 2.0;
    shadow = shadow.inset(2.0, 2.0);
    let shadow_alpha = if app.palette.dark { 0.30 } else { 0.09 };
    frame.rect_clipped(shadow, Color::hex(0).alpha(shadow_alpha), 10.0, clip);

    let inset = tile.w * (52.0 / 920.0);
    let to_icon = |dy: f32, dx: f32| {
        Rect::new(
            tile.x - inset + dx,
            tile.y - inset + dy,
            tile.w + inset * 2.0,
            tile.h + inset * 2.0,
        )
    };

    let body_rect = to_icon(0.0, 0.0);
    let mut pupil_rect = to_icon(gaze_y, gaze_x);
    if blink > 0.001 {
        let sy = 1.0 - blink * 0.82;
        let anchor_y = pupil_rect.y + pupil_rect.h * 0.476;
        let blink_h = pupil_rect.h * sy;
        pupil_rect = Rect::new(
            pupil_rect.x,
            anchor_y - blink_h * 0.476,
            pupil_rect.w,
            blink_h,
        );
    }
    let spark_rect = to_icon(spark_dy, 0.0);

    frame.pixels_scaled(
        body_rect,
        layers.bg.width,
        layers.bg.height,
        &layers.bg.rgba,
        clip,
    );
    frame.pixels_scaled(
        pupil_rect,
        layers.pupils.width,
        layers.pupils.height,
        &layers.pupils.rgba,
        clip,
    );
    frame.pixels_scaled(
        body_rect,
        layers.front.width,
        layers.front.height,
        &layers.front.rgba,
        clip,
    );
    frame.pixels_scaled(
        spark_rect,
        layers.spark.width,
        layers.spark.height,
        &layers.spark.rgba,
        clip,
    );
}

/// 友链 Winc 官方图标 SVG（来源：https://winc.si/favicon.svg），首次绘制时按 128×128 栅格化缓存。
const WINC_ICON_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024" fill="none">
  <defs>
    <linearGradient id="background" x1="190" y1="52" x2="805" y2="970" gradientUnits="userSpaceOnUse">
      <stop offset="0" stop-color="#2a2b30"/>
      <stop offset="1" stop-color="#0b0b0d"/>
    </linearGradient>
    <linearGradient id="ribbon" x1="480" y1="397" x2="480" y2="731" gradientUnits="userSpaceOnUse">
      <stop offset="0" stop-color="#ffffff"/>
      <stop offset="0.45" stop-color="#f8f8fa"/>
      <stop offset="1" stop-color="#e4e5ea"/>
    </linearGradient>
    <linearGradient id="middleFold" x1="382" y1="548" x2="491" y2="583" gradientUnits="userSpaceOnUse">
      <stop offset="0" stop-color="#a2a4af"/>
      <stop offset="1" stop-color="#d2d3da"/>
    </linearGradient>
    <linearGradient id="rightFold" x1="773" y1="437" x2="686" y2="668" gradientUnits="userSpaceOnUse">
      <stop offset="0" stop-color="#8fb0ff"/>
      <stop offset="1" stop-color="#3a66f5"/>
    </linearGradient>
    <path id="wShape" d="M 178 448 C 174 425, 193 405, 219 400 C 253 391, 288 402, 301 429 C 316 464, 339 533, 357 579 L 424 447 C 440 413, 468 398, 504 397 C 547 395, 579 412, 595 445 C 612 481, 636 541, 655 586 L 710 467 C 722 440, 739 430, 759 433 C 790 435, 817 450, 825 474 C 830 487, 823 503, 817 517 L 754 658 C 737 700, 706 729, 664 730 C 618 733, 584 711, 565 671 C 546 628, 529 567, 513 523 L 455 654 C 435 703, 405 729, 364 730 C 318 733, 286 714, 267 679 C 246 640, 209 536, 182 464 C 179 457, 178 452, 178 448 Z"/>
    <path id="middleFace" d="M 357 579 L 424 447 C 429 437, 435 430, 442 427 C 461 423, 479 442, 491 467 C 500 486, 507 506, 513 523 L 450 663 C 437 669, 422 667, 409 662 C 386 653, 371 618, 357 579 Z"/>
    <clipPath id="wClip"><use href="#wShape"/></clipPath>
  </defs>
  <rect x="52" y="52" width="920" height="918" rx="222" fill="url(#background)"/>
  <g transform="translate(0, -28)">
    <use href="#wShape" fill="url(#ribbon)"/>
    <g clip-path="url(#wClip)">
      <use href="#middleFace" fill="url(#middleFold)"/>
      <path d="M 655 586 L 710 467 C 722 440, 739 430, 759 433 C 790 435, 817 450, 825 474 C 830 487, 823 503, 817 517 L 754 658 C 751 664, 744 667, 736 668 C 714 672, 696 661, 682 645 C 671 632, 662 608, 655 586 Z" fill="url(#rightFold)"/>
    </g>
  </g>
</svg>"##;

fn winc_icon() -> Option<&'static Pixels> {
    static ICON: LazyLock<Option<Pixels>> =
        LazyLock::new(|| plinth_preview::svg::thumbnail(WINC_ICON_SVG, None, 128).ok());
    ICON.as_ref()
}

fn draw_winc_icon(frame: &mut Frame<'_>, rect: Rect, clip: Rect) {
    if let Some(pixels) = winc_icon() {
        let inset = rect.w * (52.0 / 920.0);
        let icon_rect = Rect::new(
            rect.x - inset,
            rect.y - inset,
            rect.w + inset * 2.0,
            rect.h + inset * 2.0,
        );
        frame.pixels_scaled(icon_rect, pixels.width, pixels.height, &pixels.rgba, clip);
    } else {
        frame.rect_clipped(rect, Color::hex(0x181a22), 8.5, clip);
    }
}

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, about: &AboutLayout) {
    let p = &app.palette.clone();
    let body = about.body;
    let divider = widgets::row_divider(p);
    let pill_bg = p.tint_neutral(TintTier::Soft);
    let pill_hover = p.tint_neutral(TintTier::Hover);

    // 主卡片
    widgets::card_surface(frame, p, about.main_card, body);
    for &sep in &about.separators {
        frame.rect_clipped(sep, divider, 0.0, body);
    }

    // 1. 品牌与版本号行（左侧小隙可点击眨眼、火花轻抬）
    let ver_hovered = matches!(
        app.settings.hover,
        Some(SettingsPart::About(AboutAction::Version))
    );
    let logo_hovered = matches!(
        app.settings.hover,
        Some(SettingsPart::About(AboutAction::Logo))
    );
    draw_animated_mascot(app, frame, about.icon, logo_hovered, body);

    let title_size = (app.fonts.ui + 2.0).round();
    let title_rect = Rect::new(
        about.icon.right() + 12.0,
        about.version_row.y,
        120.0,
        about.version_row.h,
    );
    widgets::label_bold(
        frame,
        app,
        title_size,
        (title_rect.x, title_rect),
        crate::layout::PRODUCT_NAME,
        widgets::title_color(p),
        body,
    );

    let ver_text = crate::layout::short_version_platform();
    let ver_w = frame.measure(FontKind::Ui, app.fonts.ui_small, &ver_text);
    let right_x = about.version_row.right() - SETTINGS_INSET;
    let copy_cx = right_x - 5.0;
    let cy_ver = about.version_row.y + about.version_row.h / 2.0;
    icons::copy(
        frame,
        (copy_cx, cy_ver),
        if ver_hovered {
            p.text_muted
        } else {
            p.text_dim
        },
        body,
    );
    ui_text_small(
        frame,
        app,
        right_x - crate::layout::LINK_ICON_W - ver_w,
        about.version_row,
        &ver_text,
        if ver_hovered {
            widgets::title_color(p)
        } else {
            p.text_muted
        },
        body,
    );

    // 2. 可选「检查更新」行
    if let Some(row) = about.update_row {
        ui_text(
            frame,
            app,
            row.x + SETTINGS_INSET,
            row,
            t!("settings-updates"),
            widgets::title_color(p),
            body,
        );
        let label = app
            .settings_update_action()
            .unwrap_or_else(|| t!("settings-check-now"));
        let lw = frame.measure(FontKind::Ui, app.fonts.ui_small, label);
        ui_text_small(
            frame,
            app,
            row.right() - SETTINGS_INSET - lw,
            row,
            label,
            p.accent,
            body,
        );
    }

    draw_about_links_and_info(app, frame, about, pill_bg, pill_hover);
    draw_about_footer_and_friends(app, frame, about);
    record_about_hits(&mut app.hits.settings_parts, about);

    // 矮窗口下内容超出时显示滚动条
    let max_scroll = about.max_scroll();
    let thumb = settings_thumb(body, app.settings.scroll, max_scroll);
    let look = app.scrollbar_look(
        ScrollArea::Settings,
        SettingsPage::About as u64,
        app.settings.scroll,
        thumb.map(|_| body),
    );
    if let Some(thumb) = thumb {
        let color = look.color(p.scrollbar, p.scrollbar_active);
        frame.rounded(thumb, color, 2.0);
    }
}

fn draw_about_links_and_info(
    app: &App,
    frame: &mut Frame<'_>,
    about: &AboutLayout,
    pill_bg: Color,
    pill_hover: Color,
) {
    let p = &app.palette;
    let body = about.body;
    // 3. 纯文字快捷链接行：官网 / 文档 / 更新日志 / GitHub
    let links_label_rect = Rect::new(
        about.links_row.x + SETTINGS_INSET,
        about.links_row.y,
        120.0,
        if about.links_row.h > 48.0 {
            36.0
        } else {
            about.links_row.h
        },
    );
    ui_text(
        frame,
        app,
        links_label_rect.x,
        links_label_rect,
        t!("settings-about-links"),
        widgets::title_color(p),
        body,
    );
    for btn in &about.link_buttons {
        let label = match btn.action {
            AboutAction::Website => t!("settings-website"),
            AboutAction::Documentation => t!("settings-about-docs-short"),
            AboutAction::ReleaseNotes => t!("settings-release-notes"),
            AboutAction::GitHub => t!("settings-about-github"),
            _ => continue,
        };
        let hovered = widgets::hovered_rect(app, btn.rect, body, None);
        frame.rect_clipped(
            btn.rect,
            if hovered { pill_hover } else { pill_bg },
            6.0,
            body,
        );
        let tw = frame.measure(FontKind::Ui, app.fonts.ui_small, label);
        ui_text_small(
            frame,
            app,
            btn.rect.x + (btn.rect.w - tw) / 2.0,
            btn.rect,
            label,
            widgets::title_color(p),
            body,
        );
    }

    // 4. 反馈行
    let fb_hovered = widgets::hovered_rect(app, about.feedback_row, body, None);
    ui_text(
        frame,
        app,
        about.feedback_row.x + SETTINGS_INSET,
        about.feedback_row,
        t!("settings-about-feedback"),
        widgets::title_color(p),
        body,
    );
    let fb_val = "GitHub Issues";
    let fb_vw = frame.measure(FontKind::Ui, app.fonts.ui_small, fb_val);
    let fb_rx = about.feedback_row.right() - SETTINGS_INSET;
    let fb_cy = about.feedback_row.y + about.feedback_row.h / 2.0;
    icons::external(
        frame,
        (fb_rx - 4.5, fb_cy),
        if fb_hovered { p.text_muted } else { p.text_dim },
        body,
    );
    ui_text_small(
        frame,
        app,
        fb_rx - crate::layout::LINK_ICON_W - fb_vw,
        about.feedback_row,
        fb_val,
        if fb_hovered {
            widgets::title_color(p)
        } else {
            p.text_muted
        },
        body,
    );

    // 5. 诊断信息行
    let diag_hovered = widgets::hovered_rect(app, about.diagnostics_row, body, None);
    let row = about.diagnostics_row;
    let title = Rect::new(row.x, row.y, row.w, 36.);
    let lines = crate::layout::wrap_text(
        t!("settings-copy-diagnostics-desc"),
        (row.w - 2. * SETTINGS_INSET).max(0.),
        &mut |text| frame.measure(FontKind::Ui, app.fonts.ui_small, text),
    );
    for (index, line) in lines.iter().enumerate() {
        let area = Rect::new(
            row.x,
            title.bottom() + index as f32 * SETTINGS_DESC_LINE,
            row.w,
            SETTINGS_DESC_LINE,
        );
        ui_text_small(
            frame,
            app,
            row.x + SETTINGS_INSET,
            area,
            line,
            widgets::desc_color(p),
            body,
        );
    }
    ui_text(
        frame,
        app,
        about.diagnostics_row.x + SETTINGS_INSET,
        title,
        t!("settings-about-diagnostics"),
        widgets::title_color(p),
        body,
    );
    let copy_label = t!("settings-copy");
    let cw = (frame.measure(FontKind::Ui, app.fonts.ui_small, copy_label) + 20.0).ceil();
    let d_cy = center(title).1;
    let copy_btn = Rect::new(
        about.diagnostics_row.right() - SETTINGS_INSET - cw,
        d_cy - 12.0,
        cw,
        24.0,
    );
    frame.rect_clipped(
        copy_btn,
        if diag_hovered { pill_hover } else { pill_bg },
        6.0,
        body,
    );
    let ltw = frame.measure(FontKind::Ui, app.fonts.ui_small, copy_label);
    ui_text_small(
        frame,
        app,
        copy_btn.x + (copy_btn.w - ltw) / 2.0,
        copy_btn,
        copy_label,
        widgets::title_color(p),
        body,
    );
}

fn draw_about_footer_and_friends(app: &App, frame: &mut Frame<'_>, about: &AboutLayout) {
    let p = &app.palette;
    let body = about.body;
    // 6. 末行版权与轻量链接（隐私 / 联系）
    let lic_hovered = widgets::hovered_rect(app, about.footer_license, body, None);
    let lic_str = truncate_end(
        frame,
        t!("settings-about-copyright"),
        app.fonts.ui_small,
        (about.footer_license.w - 8.0).max(0.0),
    );
    ui_text_small(
        frame,
        app,
        about.footer_license.x + 4.0,
        about.footer_license,
        &lic_str,
        if lic_hovered { p.text } else { p.text_muted },
        body,
    );

    let priv_hovered = widgets::hovered_rect(app, about.footer_privacy, body, None);
    let priv_lbl = t!("settings-about-privacy-short");
    let priv_w = frame.measure(FontKind::Ui, app.fonts.ui_small, priv_lbl);
    ui_text_small(
        frame,
        app,
        about.footer_privacy.x + (about.footer_privacy.w - priv_w) / 2.0,
        about.footer_privacy,
        priv_lbl,
        if priv_hovered { p.accent } else { p.text_muted },
        body,
    );

    let contact_hovered = widgets::hovered_rect(app, about.footer_contact, body, None);
    let contact_lbl = t!("settings-about-contact");
    let contact_w = frame.measure(FontKind::Ui, app.fonts.ui_small, contact_lbl);
    ui_text_small(
        frame,
        app,
        about.footer_contact.x + (about.footer_contact.w - contact_w) / 2.0,
        about.footer_contact,
        contact_lbl,
        if contact_hovered {
            p.accent
        } else {
            p.text_muted
        },
        body,
    );

    // 7. 友情链接：Winc
    widgets::section_heading(
        app,
        frame,
        about.friend_heading,
        t!("settings-about-friends"),
        body,
    );
    widgets::card_surface(frame, p, about.friend_card, body);
    let winc_hovered = widgets::hovered_rect(app, about.winc_row, body, None);
    let w_cy = about.winc_row.y + about.winc_row.h / 2.0;
    let w_tile = Rect::new(about.winc_row.x + SETTINGS_INSET, w_cy - 17.0, 34.0, 34.0);
    draw_winc_icon(frame, w_tile, body);

    let w_tx = w_tile.right() + 12.0;
    let w_domain = "winc.si";
    let w_dw = frame.measure(FontKind::Ui, app.fonts.ui_small, w_domain);
    let w_rx = about.winc_row.right() - SETTINGS_INSET;
    let w_room = (w_rx - crate::layout::LINK_ICON_W - w_dw - 12.0 - w_tx).max(0.0);
    let w_title_rect = Rect::new(w_tx, about.winc_row.y + 9.0, w_room, 20.0);
    let w_desc_rect = Rect::new(w_tx, about.winc_row.y + 28.0, w_room, 18.0);
    widgets::ui_text_medium(
        frame,
        app,
        w_tx,
        w_title_rect,
        "Winc",
        widgets::title_color(p),
        body,
    );
    let w_desc = truncate_end(
        frame,
        t!("settings-about-winc-desc"),
        app.fonts.ui_small,
        w_room,
    );
    ui_text_small(
        frame,
        app,
        w_tx,
        w_desc_rect,
        &w_desc,
        widgets::desc_color(p),
        body,
    );

    icons::external(
        frame,
        (w_rx - 4.5, w_cy),
        if winc_hovered {
            p.text_muted
        } else {
            p.text_dim
        },
        body,
    );
    ui_text_small(
        frame,
        app,
        w_rx - crate::layout::LINK_ICON_W - w_dw,
        about.winc_row,
        w_domain,
        if winc_hovered {
            widgets::title_color(p)
        } else {
            p.text_muted
        },
        body,
    );
}

fn record_about_hits(hits: &mut plinth_cpui::HitMap<SettingsPart>, about: &AboutLayout) {
    let body = about.body;
    let mut push = |rect: Rect, action: AboutAction| {
        let clipped = rect.intersect(body);
        if clipped.w > 0.0 && clipped.h > 0.0 {
            hits.push(clipped, SettingsPart::About(action));
        }
    };
    push(about.winc_row, AboutAction::Winc);
    push(about.footer_license, AboutAction::License);
    push(about.footer_contact, AboutAction::Contact);
    push(about.footer_privacy, AboutAction::Privacy);
    push(about.diagnostics_row, AboutAction::Diagnostics);
    push(about.feedback_row, AboutAction::Feedback);
    for btn in about.link_buttons.iter().rev() {
        push(btn.rect, btn.action);
    }
    if let Some(row) = about.update_row {
        push(row, AboutAction::CheckUpdates);
    }
    // Push Version before Logo so Logo wins on overlap, matching AboutLayout::part_at.
    push(about.version_row, AboutAction::Version);
    push(about.icon, AboutAction::Logo);
}
