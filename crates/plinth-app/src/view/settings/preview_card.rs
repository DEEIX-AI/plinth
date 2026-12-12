//! 外观设置页嵌入的实时排版预览卡片。

use std::borrow::Cow;

use plinth_render::{Faux, FontKind, Frame, Rect};

use super::super::*;
use crate::layout::SettingsLayout;
use plinth_i18n::t;

const HEADER_H: f32 = 28.0;

/// 绘制「排版」分组下方的实时排版预览卡片，直观反馈字体、字号、行高、段距与页宽调整。
pub(super) fn draw(app: &App, frame: &mut Frame<'_>, layout: &SettingsLayout) {
    let Some(card) = layout.typography_preview else {
        return;
    };
    let clip = layout.body.intersect(card);
    if clip.w <= 0.0 || clip.h <= 0.0 {
        return;
    }

    let p = &app.palette;
    frame.rect_clipped(card, p.chrome_border(), SETTINGS_CARD_RADIUS, layout.body);
    let inner_r = (SETTINGS_CARD_RADIUS - 1.0).max(0.0);
    frame.rect_clipped(card.inset(1.0, 1.0), p.editor_bg, inner_r, layout.body);

    let header = Rect::new(
        card.x + 1.0,
        card.y + 1.0,
        (card.w - 2.0).max(0.0),
        HEADER_H,
    );
    frame.rect_corners(header, p.group_bg, [inner_r, inner_r, 0.0, 0.0], clip);
    let small = app.fonts.ui_small;
    let title = t!("settings-typography-preview-title");
    let metrics = metrics_summary(app);
    let metrics_w = frame.measure(FontKind::Ui, small, &metrics);
    let title_room = (header.w - SETTINGS_INSET * 2.0 - metrics_w - 12.0).max(0.0);
    let title_shown = truncate_end(frame, title, small, title_room);
    ui_text_small(
        frame,
        app,
        header.x + SETTINGS_INSET,
        header,
        &title_shown,
        p.text_muted,
        clip,
    );
    if metrics_w < header.w - SETTINGS_INSET * 2.0 {
        ui_text_small(
            frame,
            app,
            header.right() - SETTINGS_INSET - metrics_w,
            header,
            &metrics,
            p.accent,
            clip,
        );
    }

    let divider_y = header.bottom();
    frame.rect_clipped(
        Rect::new(header.x, divider_y, header.w, 1.0),
        p.separator,
        0.0,
        clip,
    );

    let content = Rect::new(
        card.x + 1.0,
        divider_y + 1.0,
        (card.w - 2.0).max(0.0),
        (card.bottom() - 1.0 - (divider_y + 1.0)).max(0.0),
    );
    let content_clip = clip.intersect(content);
    if content_clip.w <= 0.0 || content_clip.h <= 0.0 {
        return;
    }

    let width = app.markdown_content_width();
    let side_pad = preview_side_inset(width).min((content.w - 40.0).max(12.0) / 2.0);
    let text_x = content.x + side_pad;
    let text_right = content.right() - side_pad;
    let text_w = (text_right - text_x).max(0.0);

    // 两侧微弱的版心边界刻度线，调节「内容宽度」时可直接看出页边距收放变化。
    for tick_x in [text_x, text_right - 1.0] {
        frame.rect_clipped(
            Rect::new(tick_x, content.y + 5.0, 1.0, 6.0),
            p.separator,
            0.0,
            content_clip,
        );
    }

    let doc_colors = &app.theme_variant().colors;
    let base = app.markdown_base_size().clamp(12.0, 22.0);
    let line_height = app.markdown_line_height().clamp(1.0, 2.2);
    let paragraph_gap = app.markdown_paragraph_gap().clamp(0.0, 2.0);

    let heading_size = (base * 1.18).round();
    let heading_color = doc_colors.headings[1].unwrap_or(p.text);
    let heading_metrics = frame.metrics(FontKind::Heading, heading_size);
    let mut y = content.y + 11.0;
    let heading_base = y + heading_metrics.ascent;
    let heading = truncate_end_in(
        frame,
        FontKind::Heading,
        t!("settings-typography-preview-heading"),
        heading_size,
        text_w,
    );
    frame.text_faux(
        FontKind::Heading,
        Faux {
            bold: true,
            italic: false,
            weight: None,
        },
        heading_size,
        text_x,
        heading_base,
        &heading,
        heading_color,
        content_clip,
    );
    y += (heading_size * 1.25).round() + (base * paragraph_gap * 0.42).clamp(3.0, 11.0);

    let body_metrics = frame.metrics(FontKind::Body, base);
    let body_line_h = (base * line_height * 0.78).round().max(base + 2.0);
    let body_base = y + body_metrics.ascent;
    let body_text = t!("settings-typography-preview-body");
    let link_text = t!("settings-typography-preview-link");
    let mono_sample = "theme.toml";
    let link_color = doc_colors.link.unwrap_or(p.accent);

    let mut cursor_x = frame.text(
        FontKind::Body,
        base,
        text_x,
        body_base,
        body_text,
        p.text,
        content_clip,
    );
    if !body_text.ends_with('，') {
        cursor_x += 4.0;
    }
    cursor_x += (base * app.markdown_letter_spacing().clamp(-0.04, 0.12)).max(0.0);

    let link_w = frame.measure(FontKind::Body, base, link_text);
    if cursor_x + link_w <= text_right {
        let link_end = frame.text(
            FontKind::Body,
            base,
            cursor_x,
            body_base,
            link_text,
            link_color,
            content_clip,
        );
        frame.rect_clipped(
            Rect::new(
                cursor_x,
                body_base + 2.0,
                (link_end - cursor_x).max(0.0),
                1.0,
            ),
            link_color,
            0.0,
            content_clip,
        );
        cursor_x = link_end + 6.0;
    }

    let mono_size = (base * 0.86).round().max(10.0);
    let mono_w = frame.measure(FontKind::Mono, mono_size, mono_sample);
    let pill_w = mono_w + 8.0;
    if cursor_x + pill_w <= text_right {
        let mono_metrics = frame.metrics(FontKind::Mono, mono_size);
        let pill_h = (mono_metrics.ascent + mono_metrics.descent + 4.0).round();
        let pill_rect = Rect::new(
            cursor_x,
            (body_base - mono_metrics.ascent - 2.0).round(),
            pill_w,
            pill_h,
        );
        let pill_bg = doc_colors.inline_code_bg.unwrap_or(p.group_bg);
        let mono_fg = doc_colors.inline_code_text.unwrap_or(p.text);
        frame.rect_clipped(pill_rect, pill_bg, 4.0, content_clip);
        let pill_outline =
            icons::rounded_outline(pill_rect.x, pill_rect.y, pill_rect.w, pill_rect.h, 4.0);
        frame.stroke(&pill_outline, 1.0, p.control_border, content_clip);
        frame.text(
            FontKind::Mono,
            mono_size,
            cursor_x + 4.0,
            body_base,
            mono_sample,
            mono_fg,
            content_clip,
        );
    }

    y += body_line_h + (base * paragraph_gap * 0.42).clamp(3.0, 11.0);
    let quote_size = (base * 0.92).round().max(11.0);
    let quote_metrics = frame.metrics(FontKind::Body, quote_size);
    let quote_h = (quote_metrics.ascent + quote_metrics.descent + 2.0).round();
    if y + quote_h <= content.bottom() - 4.0 {
        let bar_color = doc_colors.quote_bar.unwrap_or(p.accent);
        let quote_color = doc_colors.quote_text.unwrap_or(p.text_muted);
        frame.rect_clipped(
            Rect::new(text_x, y + 1.0, 2.5, (quote_h - 2.0).max(8.0)),
            bar_color,
            1.25,
            content_clip,
        );
        let quote_x = text_x + 10.0;
        let quote = truncate_end_in(
            frame,
            FontKind::Body,
            t!("settings-typography-preview-quote"),
            quote_size,
            (text_right - quote_x).max(0.0),
        );
        frame.text(
            FontKind::Body,
            quote_size,
            quote_x,
            y + quote_metrics.ascent + 1.0,
            &quote,
            quote_color,
            content_clip,
        );
    }
}

fn preview_side_inset(content_width: f32) -> f32 {
    if content_width > 10_000.0 {
        16.0
    } else {
        let clamped = content_width.clamp(480.0, 1280.0);
        let ratio = (clamped - 480.0) / (1280.0 - 480.0);
        (40.0 - ratio * 24.0).round()
    }
}

fn metrics_summary(app: &App) -> String {
    let size = app.markdown_base_size();
    let lh = app.markdown_line_height();
    let width = app.markdown_content_width();
    let width_text: Cow<'_, str> = if width > 10_000.0 {
        Cow::Borrowed(t!("settings-content-width-full"))
    } else {
        Cow::Owned(format!("{width:.0}px"))
    };
    let letter = app.markdown_letter_spacing();
    if letter.abs() > 0.0005 {
        format!("{size:.0}px · {lh:.2}× · {letter:+.2}em · {width_text}")
    } else {
        format!("{size:.0}px · {lh:.2}× · {width_text}")
    }
}

fn truncate_end_in<'a>(
    frame: &mut Frame<'_>,
    kind: FontKind,
    text: &'a str,
    size: f32,
    max_width: f32,
) -> Cow<'a, str> {
    if max_width <= 0.0 {
        return Cow::Borrowed("");
    }
    if frame.measure(kind, size, text) <= max_width {
        return Cow::Borrowed(text);
    }
    let ellipsis = "…";
    let mut end = 0;
    for (idx, ch) in text.char_indices() {
        let next = idx + ch.len_utf8();
        let candidate = format!("{}{ellipsis}", &text[..next]);
        if frame.measure(kind, size, &candidate) <= max_width {
            end = next;
        } else {
            break;
        }
    }
    if end == 0 {
        Cow::Borrowed("")
    } else {
        Cow::Owned(format!("{}{ellipsis}", &text[..end]))
    }
}
