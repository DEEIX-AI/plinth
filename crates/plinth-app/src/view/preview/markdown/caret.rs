//! Markdown 光标与输入法组字的绘制。

use super::{App, Focus, Frame, Point, Rect};
use crate::app::preview::markdown::BlockMotion;
use crate::app::preview::markdown::laid::{Laid, line_box};

pub(super) type CaretOverlayFont =
    Option<Option<(plinth_render::FontKind, plinth_render::Faux, f32)>>;
pub(super) type LiveCaretPoint = (Point, CaretOverlayFont);

#[allow(clippy::too_many_arguments)]
pub(super) fn resolve_live_caret_point(
    laid: &Laid,
    parsed: &plinth_preview::markdown::Markdown,
    motion: Option<&BlockMotion>,
    live_caret: Option<usize>,
    (base, pad, blank, virtual_tail): (f32, f32, bool, bool),
    preedit_cursor: usize,
) -> Option<LiveCaretPoint> {
    if virtual_tail {
        let (x, y, h) = App::virtual_tail_caret_point(laid);
        let body = (plinth_render::FontKind::Body, Default::default(), base);
        return Some(((x, y, h), Some(Some(body))));
    }
    let source = live_caret?;
    let point = laid
        .preedit_point(source, preedit_cursor)
        .or_else(|| laid.caret_point(source));
    if point.is_none()
        && parsed
            .properties
            .as_ref()
            .is_some_and(|&(end, _)| source < end)
    {
        return None;
    }
    let (x, y, h) = point.unwrap_or((0.0, pad, line_box(0.0, base).1));
    let gap_row = laid.blank_point(source).is_some();
    // 空行的命中高度由段距决定：槽位高于正文光标时按正文字号居中，窄槽位保留安全高度避免撞进邻接段落。
    let (y, h) = if gap_row {
        let (_, body_height) = line_box(0.0, base);
        if h > body_height {
            (y + (h - body_height) / 2.0, body_height)
        } else {
            (y, h)
        }
    } else {
        (y, h)
    };
    let block = laid.block_at_source(source);
    let shift = motion.zip(block).map_or(0.0, |(m, b)| {
        // 光标位于刚显示原文的块的渲染结果中时，加上渲染结果的偏移。
        let below = laid
            .block_at(b)
            .and_then(|block| block.preview_split())
            .map(|(_, top)| top + laid.top(b) + pad);
        let inner = m
            .inner(b)
            .filter(|_| below.is_some_and(|top| y + h / 2.0 >= top));
        m.offset(b) + inner.map_or(0.0, |(_, d)| d)
    });
    let point = (x, y + shift, h);
    // 正文中的组字文字已排入所在的行，不再在其上重复绘制。
    let inline = laid.has_preedit();
    // 段落之后的空行上组字使用正文的字体，不沿用上方标题的字体。
    let body = (plinth_render::FontKind::Body, Default::default(), base);
    let font = if blank || gap_row {
        Some(body)
    } else {
        laid.font_at(source)
    };
    Some((point, (!inline).then_some(font)))
}

pub(super) fn draw_live_caret_overlay(
    app: &mut App,
    frame: &mut Frame<'_>,
    live_point: Option<LiveCaretPoint>,
    live_selection: Option<(usize, usize)>,
    (left, area, scroll, base): (f32, Rect, f32, f32),
) {
    // 与源代码的光标相同，只在编辑区持有焦点时绘制；焦点在终端、查找条等处时不显示，
    // 也不占用输入法候选窗的位置。
    if let Some(((x, y, h), font)) = live_point.filter(|_| {
        app.focus == Focus::Editor
            && app.window.focused
            && !app.has_seamless_popover()
            && app.active_table_selection().is_none()
            && app.active_block_selection().is_none()
            && (live_selection.is_none() || !app.preedit_at(Focus::Editor).is_empty())
    }) {
        let (x, y) = (left + x, area.y - scroll + y);
        app.ime.cursor = Some(draw_live_caret(app, frame, (x, y, h), font, area));
        if app.slash_hint_visible() {
            draw_slash_hint(frame, &app.palette, (x, y, h), base, area);
        }
    }
}

/// 画可编辑预览中的文字光标（左边缘 `x`、所在那一行的上边缘 `y` 和高度 `h`，窗口坐标），
/// 或输入法正在组字的文字；返回输入法候选框应对齐的矩形。
///
/// 正文中的组字文字已排入所在的行（`font` 为 `None`），只返回候选框位置；代码块和表格中组字覆盖在
/// 光标处绘制，字体字号同光标处的文字（`Some(None)`：无文字时用等宽字体，字号见 [`super::line_box`]）。
pub(super) fn draw_live_caret(
    app: &App,
    frame: &mut Frame<'_>,
    (x, y, h): Point,
    font: Option<Option<(plinth_render::FontKind, plinth_render::Faux, f32)>>,
    clip: Rect,
) -> Rect {
    let p = &app.palette;
    let preedit = app.preedit_at(Focus::Editor);
    let Some(font) = font.filter(|_| !preedit.is_empty()) else {
        if !preedit.is_empty() {
            if app.blink.visible {
                frame.rect_clipped(Rect::new(x, y + 1.0, 2.0, h - 2.0), p.caret, 1.0, clip);
            }
            return Rect::new(x, y, 2.0, h);
        }
        let scroll = (0.0, app.preview.markdown.scroll());
        let (gx, gy, gh) = app.glide_caret((x, y, h), scroll, true);
        let bar = Rect::new(gx.round() - 1.0, gy + 1.0, 2.0, gh - 2.0);
        if app.hardware_caret_eligible()
            && frame.push_hardware_caret(bar.intersect(clip), p.caret, 1.0)
        {
            return Rect::new(x, y, 2.0, h);
        }
        if app.blink.visible {
            frame.rect_clipped(bar, p.caret, 1.0, clip);
        }
        return Rect::new(x, y, 2.0, h);
    };
    let (font, faux, size) = font.unwrap_or((
        plinth_render::FontKind::Mono,
        plinth_render::Faux::default(),
        h / 1.4,
    ));
    // 光标的高度和基线均按 [`super::line_box`] 由字号计算。
    let baseline = y + size * 1.05;
    let width = frame.measure_faux(font, faux, size, preedit);
    frame.rect_clipped(Rect::new(x, y, width, h), p.editor_bg, 0.0, clip);
    frame.text_faux(font, faux, size, x, baseline, preedit, p.text, clip);
    frame.rect_clipped(
        Rect::new(x, baseline + 3.0, width, 1.0),
        p.accent,
        0.0,
        clip,
    );
    let prefix = app.ime.prefix(preedit);
    let caret_x = x + frame.measure_faux(font, faux, size, prefix);
    if prefix.len() < preedit.len() && app.blink.visible {
        frame.rect_clipped(
            Rect::new(caret_x, y + 1.0, 2.0, h - 2.0),
            p.caret,
            1.0,
            clip,
        );
    }
    Rect::new(caret_x, y, 2.0, h)
}

/// 在可编辑预览当前聚焦的空行上绘制 `Type [/] for commands...` 占位提示。
pub(super) fn draw_slash_hint(
    frame: &mut Frame<'_>,
    p: &crate::theme::Palette,
    (x, y, h): Point,
    size: f32,
    clip: Rect,
) {
    let before = plinth_i18n::t!("preview-slash-hint-before");
    let after = plinth_i18n::t!("preview-slash-hint-after");
    let baseline = y + size * 1.05;
    let mut cx = x + 3.0;

    if !before.is_empty() {
        frame.text(
            plinth_render::FontKind::Body,
            size,
            cx,
            baseline,
            before,
            p.text_dim,
            clip,
        );
        cx += frame.measure(plinth_render::FontKind::Body, size, before) + 5.0;
    }

    let key_size = (size * 0.85).round();
    let slash_w = frame.measure(plinth_render::FontKind::Ui, key_size, "/");
    let key_w = (slash_w + 10.0).max(18.0);
    let key_h = (size * 1.15).round();
    let key_y = y + (h - key_h) / 2.0;
    frame.stroke(
        &plinth_render::rounded_outline(cx, key_y, key_w, key_h, 4.0),
        1.0,
        p.border,
        clip,
    );
    let key_base = key_y + key_h / 2.0 + key_size * 0.35;
    frame.text(
        plinth_render::FontKind::Ui,
        key_size,
        cx + (key_w - slash_w) / 2.0,
        key_base,
        "/",
        p.text_dim,
        clip,
    );
    cx += key_w + 5.0;

    if !after.is_empty() {
        frame.text(
            plinth_render::FontKind::Body,
            size,
            cx,
            baseline,
            after,
            p.text_dim,
            clip,
        );
    }
}
