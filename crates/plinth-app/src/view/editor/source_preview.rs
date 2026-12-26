//! 源码模式轻量悬浮预览浮层：公式、Mermaid 图表、本地图片缩略图与链接/锚点/笔记摘要。
//!
//! 宽屏居中排版且右侧留白充足时停靠在右侧页边距，否则置于光标行下方（空间不足时翻转到上方）；
//! 不抢占键盘焦点，按 `Esc` 可临时收起直到移动光标行或编辑文档。

use plinth_core::Lines;
use plinth_i18n::t;
use plinth_render::{FontKind, Frame, Rect};

use crate::app::editor::source_actions::{
    SourceImageThumb, SourceNoteSnippet, SourcePreviewCache, SourcePreviewTarget,
    detect_source_preview_target, find_heading_anchor_snippet, resolve_local_image_path,
    resolve_note_link_path,
};
use crate::app::{App, Focus};
use crate::theme::{RADIUS_POPUP, RADIUS_ROW};
use crate::view::preview::markdown::{draw_items, with_isolated_typesetter};
use crate::view::{draw_card, ui_text_small};

const PAD: f32 = 10.0;
const HDR_H: f32 = 16.0;
const GAP: f32 = 6.0;
const RIGHT_MARGIN_MIN: f32 = 300.0;
const MAX_CARD_W: f32 = 340.0;
const MAX_CARD_H: f32 = 240.0;

/// 绘制源码模式当前光标或悬停处的轻量悬浮预览卡；返回是否实际绘制了卡片。
pub(super) fn draw_source_preview(
    app: &App,
    frame: &mut Frame<'_>,
    doc: &plinth_editor::Document,
    cache: &mut SourcePreviewCache,
    caret_y: f32,
    sticky_h: f32,
) -> bool {
    if app.focus != Focus::Editor
        || app.settings.open
        || app.overlays.picker.open
        || app.popup().is_some()
        || app.preview.markdown.diagram.is_some()
        || app.has_active_drag()
    {
        return false;
    }

    let (caret_line, caret_col) = doc.text().pos_to_line_col(doc.selection.head);
    let hover_target = app
        .motion
        .source_hover_pos
        .and_then(|(line, col)| detect_source_preview_target(doc.text(), line, col, true));
    let target = match hover_target {
        Some(t) => Some(t),
        None if !cache.is_dismissed(doc.id, doc.revision, caret_line) => {
            detect_source_preview_target(doc.text(), caret_line, caret_col, false)
        }
        None => None,
    };
    let Some(target) = target else {
        return false;
    };

    let anchor_y = if target.anchor_line() == caret_line {
        caret_y
    } else {
        let scroll = app.editor_view_line(doc);
        app.layout.text.y
            + (doc.row_of(target.anchor_line()) as f64 - scroll) as f32 * app.editor_line_height()
    };

    match target {
        SourcePreviewTarget::Math { tex, display, .. } => {
            draw_math_card(app, frame, cache, (&tex, display), anchor_y, sticky_h)
        }
        SourcePreviewTarget::Mermaid { source, .. } => {
            draw_mermaid_card(app, frame, cache, &source, anchor_y, sticky_h)
        }
        SourcePreviewTarget::Image { alt, target, .. } => {
            draw_image_card(app, frame, doc, (&alt, &target), anchor_y, sticky_h)
        }
        SourcePreviewTarget::Link {
            label,
            target,
            is_wiki,
            ..
        } => draw_link_card(
            app,
            frame,
            doc,
            (&label, &target, is_wiki),
            anchor_y,
            sticky_h,
        ),
    }
}

fn place_card(app: &App, w: f32, h: f32, anchor_y: f32, sticky_h: f32) -> Rect {
    let editor = app.layout.editor;
    let text_rect = app.layout.text;
    let lh = app.editor_line_height();
    let w = w.clamp(140.0, MAX_CARD_W.min((editor.w - 20.0).max(140.0)));
    let h = h.clamp(
        48.0,
        MAX_CARD_H.min((text_rect.h - sticky_h - 16.0).max(48.0)),
    );
    let min_y = text_rect.y + sticky_h + 6.0;
    let max_y = (editor.bottom() - h - 8.0).max(min_y);

    if app.writing_markdown_source() {
        let band = app.editor_row_band(anchor_y, lh);
        let right_room = editor.right() - band.right();
        if right_room >= RIGHT_MARGIN_MIN {
            let x = (band.right() + 16.0).min(editor.right() - w - 12.0);
            let y = anchor_y.clamp(min_y, max_y);
            return Rect::new(x.round(), y.round(), w.round(), h.round());
        }
    }

    let x = (editor.x + (editor.w - w) * 0.5).clamp(
        editor.x + 8.0,
        (editor.right() - w - 8.0).max(editor.x + 8.0),
    );
    let below_y = anchor_y + lh + 8.0;
    let above_y = anchor_y - h - 8.0;
    let y = if below_y + h <= editor.bottom() - 8.0 {
        below_y
    } else if above_y >= min_y {
        above_y
    } else {
        below_y.clamp(min_y, max_y)
    };
    Rect::new(x.round(), y.round(), w.round(), h.round())
}

fn draw_shell(app: &App, frame: &mut Frame<'_>, card: Rect, title: &str) -> Rect {
    let p = &app.palette;
    let editor = app.layout.editor;
    draw_card(frame, p, card, RADIUS_POPUP, p.popup_bg);
    let hdr = Rect::new(card.x + PAD, card.y + PAD * 0.75, card.w - PAD * 2.0, HDR_H);
    ui_text_small(frame, app, hdr.x, hdr, title, p.text_dim, card);
    let hint = t!("source-preview-esc-hint");
    let hint_w = frame.measure(FontKind::Ui, app.fonts.ui_small, hint);
    if hdr.w > hint_w + 90.0 {
        ui_text_small(
            frame,
            app,
            hdr.right() - hint_w,
            hdr,
            hint,
            p.text_dim.alpha(p.text_dim.a * 0.75),
            editor,
        );
    }
    Rect::new(
        card.x + PAD,
        hdr.bottom() + GAP,
        (card.w - PAD * 2.0).max(1.0),
        (card.bottom() - PAD - hdr.bottom() - GAP).max(1.0),
    )
}

fn draw_math_card(
    app: &App,
    frame: &mut Frame<'_>,
    cache: &mut SourcePreviewCache,
    (tex, display): (&str, bool),
    anchor_y: f32,
    sticky_h: f32,
) -> bool {
    let p = &app.palette;
    let base = app.markdown_base_size();
    let key = (tex.to_owned(), display, p.dark, base.to_bits());
    let need_layout = cache.math_cache.as_ref().is_none_or(|(k, ..)| *k != key);
    if need_layout {
        let mbox = if display {
            plinth_typeset::layout_display_math(&mut frame.measurer(), p.dark, tex, base, p.text)
        } else {
            plinth_typeset::layout_inline_math(&mut frame.measurer(), p.dark, tex, base, p.text)
        };
        cache.math_cache = Some((key, mbox.items, mbox.w, mbox.asc, mbox.desc));
    }
    let Some((_, items, w, asc, desc)) = cache.math_cache.as_ref() else {
        return false;
    };
    if *w <= 0.0 || *asc + *desc <= 0.0 {
        return false;
    }
    let content_w = (*w + 24.0).clamp(150.0, MAX_CARD_W - PAD * 2.0);
    let content_h = (*asc + *desc + 18.0).clamp(38.0, 150.0);
    let card = place_card(
        app,
        content_w + PAD * 2.0,
        PAD * 1.75 + HDR_H + GAP + content_h,
        anchor_y,
        sticky_h,
    );
    let body = draw_shell(app, frame, card, t!("source-preview-math"));
    frame.rect_clipped(body, p.editor_bg, RADIUS_ROW, card);
    let b = body.inset(0.5, 0.5);
    frame.stroke(
        &plinth_render::rounded_outline(b.x, b.y, b.w, b.h, RADIUS_ROW - 0.5),
        1.0,
        p.border,
        card,
    );
    let ox = body.x + ((body.w - *w) * 0.5).max(8.0);
    let baseline = body.y + (body.h - (*asc + *desc)) * 0.5 + *asc;
    draw_items(frame, items, (ox, baseline), body.intersect(card), false);
    true
}

fn draw_mermaid_card(
    app: &App,
    frame: &mut Frame<'_>,
    cache: &mut SourcePreviewCache,
    source: &str,
    anchor_y: f32,
    sticky_h: f32,
) -> bool {
    let p = &app.palette;
    let base = app.markdown_base_size();
    let key = (source.to_owned(), p.dark, base.to_bits());
    let need_layout = cache.mermaid_cache.as_ref().is_none_or(|(k, ..)| *k != key);
    if need_layout {
        let laid = with_isolated_typesetter(app, &mut frame.measurer(), base, |cx, env| {
            cx.diagram_alone(source, 0.55, true, env)
        });
        let err = if laid.is_none() {
            plinth_typeset::mermaid_error_message(source)
                .or_else(|| Some(t!("preview-mermaid-unsupported").to_owned()))
        } else {
            None
        };
        cache.mermaid_cache = Some((key, laid, err));
    }
    let Some((_, laid, err)) = cache.mermaid_cache.as_ref() else {
        return false;
    };
    let (cw, ch) = match laid {
        Some((_, w, h)) => (
            (*w + 20.0).clamp(200.0, MAX_CARD_W - PAD * 2.0),
            (*h + 16.0).clamp(72.0, MAX_CARD_H - PAD * 2.0 - HDR_H - GAP),
        ),
        None => (260.0, 44.0),
    };
    let card = place_card(
        app,
        cw + PAD * 2.0,
        PAD * 1.75 + HDR_H + GAP + ch,
        anchor_y,
        sticky_h,
    );
    let body = draw_shell(app, frame, card, t!("source-preview-mermaid"));
    match laid {
        Some((items, w, h)) => {
            frame.rect_clipped(body, p.editor_bg, RADIUS_ROW, card);
            let ox = (body.x + (body.w - *w) * 0.5).max(body.x + 6.0);
            let oy = (body.y + (body.h - *h) * 0.5).max(body.y + 6.0);
            draw_items(frame, items, (ox, oy), body.intersect(card), true);
        }
        None => {
            let msg = err.as_deref().unwrap_or("");
            ui_text_small(frame, app, body.x, body, msg, p.text_muted, body);
        }
    }
    true
}

fn draw_image_card(
    app: &App,
    frame: &mut Frame<'_>,
    doc: &plinth_editor::Document,
    (alt, raw_target): (&str, &str),
    anchor_y: f32,
    sticky_h: f32,
) -> bool {
    let p = &app.palette;
    let resolved = resolve_local_image_path(doc.path.as_deref(), app.editor.root(), raw_target);
    let Some(path) = resolved else {
        // 远端图片或未解析路径只展示轻量地址说明，不自动发起网络请求。
        let text = if alt.is_empty() {
            raw_target.to_owned()
        } else {
            format!("{alt}\n{raw_target}")
        };
        return draw_text_card(
            app,
            frame,
            t!("source-preview-image"),
            &text,
            anchor_y,
            sticky_h,
        );
    };
    let entry = app
        .caches
        .source_preview
        .image_cache
        .lock()
        .ok()
        .and_then(|m| m.get(&path).cloned());
    let Some(entry) = entry else {
        app.request_source_image_thumb(path);
        return false;
    };
    let SourceImageThumb::Ready { pixels, natural } = entry else {
        return false;
    };
    let max_w = 260.0;
    let max_h = 160.0;
    let (nw, nh) = (natural.0.max(1) as f32, natural.1.max(1) as f32);
    let scale = (max_w / nw).min(max_h / nh).min(1.0);
    let iw = (nw * scale).round().max(32.0);
    let ih = (nh * scale).round().max(24.0);
    let card_w = (iw + PAD * 2.0).max(180.0);
    let caption_h = 18.0;
    let card_h = PAD * 1.75 + HDR_H + GAP + ih + 6.0 + caption_h;
    let card = place_card(app, card_w, card_h, anchor_y, sticky_h);
    let body = draw_shell(app, frame, card, t!("source-preview-image"));
    let img_rect = Rect::new(
        (body.x + (body.w - iw) * 0.5).round(),
        body.y.round(),
        iw,
        ih,
    );
    frame.rect_clipped(img_rect, p.editor_bg, RADIUS_ROW, card);
    frame.pixels_scaled(img_rect, pixels.width, pixels.height, &pixels.rgba, card);
    let fname = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let caption = format!("{fname} · {}×{}", natural.0, natural.1);
    let cap_rect = Rect::new(body.x, img_rect.bottom() + 4.0, body.w, caption_h);
    ui_text_small(
        frame,
        app,
        cap_rect.x,
        cap_rect,
        &caption,
        p.text_muted,
        cap_rect,
    );
    true
}

fn draw_link_card(
    app: &App,
    frame: &mut Frame<'_>,
    doc: &plinth_editor::Document,
    (label, target, is_wiki): (&str, &str, bool),
    anchor_y: f32,
    sticky_h: f32,
) -> bool {
    let snippet = if target.starts_with('#') {
        find_heading_anchor_snippet(doc.text(), target).unwrap_or_else(|| target.to_owned())
    } else if let Some(path) =
        resolve_note_link_path(doc.path.as_deref(), app.editor.root(), target, is_wiki)
    {
        let cached = app
            .caches
            .source_preview
            .note_cache
            .lock()
            .ok()
            .and_then(|m| m.get(&path).cloned());
        match cached {
            Some(SourceNoteSnippet::Ready(s)) if !s.is_empty() => s,
            Some(SourceNoteSnippet::Ready(_) | SourceNoteSnippet::Failed) => path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| target.to_owned()),
            Some(SourceNoteSnippet::Loading) => return false,
            None => {
                app.request_source_note_snippet(path);
                return false;
            }
        }
    } else if !label.is_empty() && label != target {
        format!("{label}\n{target}")
    } else {
        target.to_owned()
    };
    draw_text_card(
        app,
        frame,
        t!("source-preview-link"),
        &snippet,
        anchor_y,
        sticky_h,
    )
}

fn draw_text_card(
    app: &App,
    frame: &mut Frame<'_>,
    title: &str,
    content: &str,
    anchor_y: f32,
    sticky_h: f32,
) -> bool {
    let p = &app.palette;
    let size = app.fonts.ui_small;
    let room = MAX_CARD_W - PAD * 2.0;
    let mut lines: Vec<String> = Vec::new();
    for raw in content.lines().take(5) {
        let wrapped =
            crate::layout::wrap_text(raw, room, |piece| frame.measure(FontKind::Ui, size, piece));
        for piece in wrapped {
            lines.push(piece.to_owned());
            if lines.len() >= 5 {
                break;
            }
        }
        if lines.len() >= 5 {
            break;
        }
    }
    if lines.is_empty() {
        return false;
    }
    let text_w = lines
        .iter()
        .map(|l| frame.measure(FontKind::Ui, size, l))
        .fold(120.0_f32, f32::max);
    let line_h = 17.0;
    let card_w = (text_w + PAD * 2.0).clamp(180.0, MAX_CARD_W);
    let card_h = PAD * 1.75 + HDR_H + GAP + line_h * lines.len() as f32;
    let card = place_card(app, card_w, card_h, anchor_y, sticky_h);
    let body = draw_shell(app, frame, card, title);
    for (i, line) in lines.iter().enumerate() {
        let row = Rect::new(body.x, body.y + i as f32 * line_h, body.w, line_h);
        let color = if i == 0 { p.text } else { p.text_muted };
        ui_text_small(frame, app, row.x, row, line, color, body);
    }
    true
}
