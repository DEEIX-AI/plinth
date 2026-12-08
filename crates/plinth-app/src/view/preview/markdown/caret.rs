//! Markdown 光标与输入法组字的绘制。

use super::{App, Focus, Frame, Point, Rect};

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
        let bar = Rect::new(x.round() - 1.0, y + 1.0, 2.0, h - 2.0);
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
