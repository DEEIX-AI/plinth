//! 纯净写作模式下的两层链接交互（悬停轻量胶囊 + 紧凑编辑浮层）与公式编辑浮层绘制。

use plinth_i18n::t;
use plinth_render::{FontKind, Frame, Rect, rounded_outline};

use crate::app::preview::markdown::seamless::{
    LinkHoverAction, LinkPopoverAction, LinkPopoverField, MathPopoverAction,
};
use crate::app::{App, Focus};
use crate::icons::{self, UiIcon};
use crate::theme::{RADIUS_POPUP, RADIUS_ROW};
use crate::ui::{PopoverOptions, place_below_or_above};
use crate::view::fields::draw_bar_field;
use crate::view::{FieldBoxState, draw_card, ellipsize, field_box, ui_text, ui_text_small};

const CARD_W: f32 = 396.0;
const PAD: f32 = 14.0;
const HDR_H: f32 = 20.0;
const ROW_H: f32 = 30.0;
const LABEL_W: f32 = 54.0;
const GAP: f32 = 10.0;
const BTN_H: f32 = 26.0;
const BTN_PAD_X: f32 = 11.0;

const HOVER_H: f32 = 34.0;
const HOVER_PAD_X: f32 = 6.0;
const HOVER_ICON_BTN: f32 = 26.0;
pub(in crate::view) const HOVER_URL_MAX_W: f32 = 216.0;

/// 若纯净模式打开了编辑浮层或悬停链接操作条，在正文的锚点下方/上方绘制卡片并记录命中矩形。
pub(in crate::view) fn draw_seamless_popovers(app: &mut App, frame: &mut Frame<'_>, area: Rect) {
    if !app.markdown_live() || !app.markdown_hide_syntax() {
        return;
    }
    if let Some(mut pop) = app.preview.markdown.link_popover.take() {
        let caret = draw_link_popover(app, frame, area, &mut pop);
        app.preview.markdown.link_popover = Some(pop);
        if caret.is_some() {
            app.ime.cursor = caret;
        }
        return;
    }
    if let Some(mut pop) = app.preview.markdown.math_popover.take() {
        let caret = draw_math_popover(app, frame, area, &mut pop);
        app.preview.markdown.math_popover = Some(pop);
        if caret.is_some() {
            app.ime.cursor = caret;
        }
        return;
    }
    if let Some(mut hover) = app.preview.markdown.link_hover.take() {
        draw_link_hover_card(app, frame, area, &mut hover);
        app.preview.markdown.link_hover = Some(hover);
    }
}

fn popover_card_rect(app: &App, area: Rect, span_start: usize, w: f32, h: f32) -> Rect {
    let w = w.min((area.w - 24.0).max(200.0));
    let anchor = app
        .preview
        .markdown
        .session
        .layout
        .as_ref()
        .and_then(|laid| {
            let (cx, cy, ch) = laid.caret_point(span_start)?;
            let left = laid.column_bounds().0;
            let origin_y = app.preview.markdown.drawn.screen_y(0.0);
            Some(Rect::new(left + cx, origin_y + cy, 1.0, ch))
        })
        .unwrap_or_else(|| Rect::new(area.x + area.w / 2.0, area.y + 24.0, 1.0, 20.0));

    place_below_or_above(
        anchor,
        area,
        (w, h),
        PopoverOptions {
            margin: 10.0,
            gap: 6.0,
            offset_x: 0.0,
            prefer_larger_side: true,
            min_height: None,
        },
    )
}

enum ButtonStyle {
    Primary,
    Secondary,
    Subtle,
}

fn draw_button_at(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    label: &str,
    style: ButtonStyle,
    clip: Rect,
) {
    let p = &app.palette;
    let (mx, my) = app.mouse();
    let hovered = rect.contains(mx, my);
    let colors = match style {
        ButtonStyle::Primary => p.popup_ui.controls.primary.resolve(true, hovered, false),
        ButtonStyle::Secondary => p.popup_ui.controls.secondary.resolve(true, hovered, false),
        ButtonStyle::Subtle if hovered => p.popup_ui.controls.danger.hover,
        ButtonStyle::Subtle => p.popup_ui.controls.ghost.normal,
    };
    let (bg, fg) = (colors.background, colors.foreground);
    if bg.a > 0.0 {
        frame.rect_clipped(rect, bg, RADIUS_ROW, clip);
    }
    if matches!(style, ButtonStyle::Secondary) {
        let b = rect.inset(0.5, 0.5);
        frame.stroke(
            &rounded_outline(b.x, b.y, b.w, b.h, RADIUS_ROW - 0.5),
            1.0,
            p.border,
            clip,
        );
    }
    ui_text_small(frame, app, rect.x + BTN_PAD_X, rect, label, fg, clip);
}

fn draw_pill_button_rev(
    app: &App,
    frame: &mut Frame<'_>,
    right_x: &mut f32,
    y: f32,
    label: &str,
    style: ButtonStyle,
    clip: Rect,
) -> Rect {
    let tw = frame.measure(FontKind::Ui, app.fonts.ui_small, label);
    let bw = (tw + BTN_PAD_X * 2.0).ceil();
    let rect = Rect::new((*right_x - bw).round(), y, bw, BTN_H);
    *right_x = rect.x - 8.0;
    draw_button_at(app, frame, rect, label, style, clip);
    rect
}

pub(in crate::view) fn format_url_preview(url: &str) -> &str {
    url.strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url)
        .trim_end_matches('/')
}

fn draw_link_hover_card(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    hover: &mut crate::app::preview::markdown::seamless::LinkHoverCard,
) {
    let p = &app.palette;
    let display_raw = format_url_preview(&hover.url);
    let url_shown = ellipsize(frame, display_raw, app.fonts.ui_small, HOVER_URL_MAX_W);
    let url_tw = frame.measure(FontKind::Ui, app.fonts.ui_small, &url_shown);
    let url_pill_w = (24.0 + url_tw + 8.0).ceil().min(HOVER_URL_MAX_W + 32.0);
    let action_count = if hover.editable && hover.span_bytes.is_some() {
        3.0
    } else {
        1.0
    };
    let sep_w = 9.0;
    let card_w = (HOVER_PAD_X * 2.0
        + url_pill_w
        + sep_w
        + action_count * HOVER_ICON_BTN
        + (action_count - 1.0).max(0.0) * 2.0)
        .ceil()
        .min((area.w - 16.0).max(120.0));

    let card = place_below_or_above(
        hover.anchor,
        area,
        (card_w, HOVER_H),
        PopoverOptions {
            margin: 8.0,
            gap: 5.0,
            offset_x: 0.0,
            prefer_larger_side: true,
            min_height: None,
        },
    );
    draw_card(frame, p, card, RADIUS_POPUP, p.popup_bg);

    let (mx, my) = app.mouse();
    let row_y = card.y + (HOVER_H - HOVER_ICON_BTN) * 0.5;
    let mut x = card.x + HOVER_PAD_X;
    let mut buttons = Vec::new();

    // 1. 网址胶囊按钮（点击直接在外部/文内跳转）
    let open_rect = Rect::new(x, row_y, url_pill_w, HOVER_ICON_BTN);
    if open_rect.contains(mx, my) {
        frame.rect_clipped(open_rect, p.hover_fill(), RADIUS_ROW, card);
    }
    let lead_icon = if hover.url.starts_with('#') || hover.url.starts_with("./") {
        UiIcon::Link
    } else {
        UiIcon::Globe
    };
    icons::ui(
        frame,
        lead_icon,
        (open_rect.x + 13.0, open_rect.y + HOVER_ICON_BTN * 0.5),
        14.0,
        if open_rect.contains(mx, my) {
            p.accent
        } else {
            p.text_muted
        },
        card,
    );
    ui_text_small(
        frame,
        app,
        open_rect.x + 24.0,
        open_rect,
        &url_shown,
        if open_rect.contains(mx, my) {
            p.accent
        } else {
            p.text_muted
        },
        card,
    );
    buttons.push((open_rect, LinkHoverAction::Open));
    x += url_pill_w + 4.0;

    // 2. 分隔线
    frame.rect_clipped(
        Rect::new(x, card.y + 8.0, 1.0, HOVER_H - 16.0),
        p.separator,
        0.0,
        card,
    );
    x += 5.0;

    // 3. 复制 / 编辑 / 移除链接图标按钮
    let copy_rect = Rect::new(x, row_y, HOVER_ICON_BTN, HOVER_ICON_BTN);
    let copy_hover = copy_rect.contains(mx, my);
    if copy_hover {
        frame.rect_clipped(copy_rect, p.hover_fill(), RADIUS_ROW, card);
    }
    icons::copy(
        frame,
        (
            copy_rect.x + HOVER_ICON_BTN * 0.5,
            copy_rect.y + HOVER_ICON_BTN * 0.5,
        ),
        if copy_hover { p.text } else { p.text_muted },
        card,
    );
    buttons.push((copy_rect, LinkHoverAction::Copy));
    x += HOVER_ICON_BTN + 2.0;

    if hover.editable && hover.span_bytes.is_some() {
        let edit_rect = Rect::new(x, row_y, HOVER_ICON_BTN, HOVER_ICON_BTN);
        let edit_hover = edit_rect.contains(mx, my);
        if edit_hover {
            frame.rect_clipped(edit_rect, p.hover_fill(), RADIUS_ROW, card);
        }
        icons::pencil(
            frame,
            (
                edit_rect.x + HOVER_ICON_BTN * 0.5,
                edit_rect.y + HOVER_ICON_BTN * 0.5,
            ),
            if edit_hover { p.text } else { p.text_muted },
            card,
        );
        buttons.push((edit_rect, LinkHoverAction::Edit));
        x += HOVER_ICON_BTN + 2.0;

        let unlink_rect = Rect::new(x, row_y, HOVER_ICON_BTN, HOVER_ICON_BTN);
        let unlink_hover = unlink_rect.contains(mx, my);
        if unlink_hover {
            frame.rect_clipped(
                unlink_rect,
                p.error.alpha(if p.dark { 0.16 } else { 0.10 }),
                RADIUS_ROW,
                card,
            );
        }
        icons::ui(
            frame,
            UiIcon::Trash2,
            (
                unlink_rect.x + HOVER_ICON_BTN * 0.5,
                unlink_rect.y + HOVER_ICON_BTN * 0.5,
            ),
            14.0,
            if unlink_hover { p.error } else { p.text_muted },
            card,
        );
        buttons.push((unlink_rect, LinkHoverAction::Unlink));
    }

    hover.card = card;
    hover.buttons = buttons;
}

fn draw_link_popover(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    pop: &mut crate::app::preview::markdown::seamless::LinkPopover,
) -> Option<Rect> {
    let h = PAD * 2.0 + HDR_H + GAP + ROW_H * 2.0 + GAP * 2.0 + BTN_H;
    let card = popover_card_rect(app, area, pop.span_bytes.start, CARD_W, h);
    let p = &app.palette;
    draw_card(frame, p, card, RADIUS_POPUP, p.popup_bg);

    let focused_editor = app.focus == Focus::Editor;
    let inner_x = card.x + PAD;
    let field_x = inner_x + LABEL_W + 8.0;
    let field_w = (card.right() - PAD - field_x).max(80.0);

    // 标题行
    let hdr_rect = Rect::new(inner_x, card.y + PAD, card.w - PAD * 2.0, HDR_H);
    ui_text(
        frame,
        app,
        hdr_rect.x,
        hdr_rect,
        t!("popover-link-title"),
        p.text,
        card,
    );

    // 行 1：显示文字
    let y1 = hdr_rect.bottom() + GAP;
    let label_tag = Rect::new(inner_x, y1, LABEL_W, ROW_H);
    ui_text_small(
        frame,
        app,
        label_tag.x,
        label_tag,
        t!("popover-link-text"),
        p.text_muted,
        card,
    );
    let label_rect = Rect::new(field_x, y1, field_w, ROW_H);
    let label_focused = focused_editor && pop.active == LinkPopoverField::Label;
    field_box(
        app,
        frame,
        label_rect,
        p.popup_bg,
        FieldBoxState::focused(label_focused),
    );
    let label_caret = draw_bar_field(
        app,
        frame,
        label_rect.inset(8.0, 0.0),
        &mut pop.label,
        "",
        label_focused,
    );
    let mut ime_cursor = None;
    if label_focused {
        ime_cursor = label_caret;
    }

    // 行 2：链接地址
    let y2 = y1 + ROW_H + GAP;
    let url_tag = Rect::new(inner_x, y2, LABEL_W, ROW_H);
    ui_text_small(
        frame,
        app,
        url_tag.x,
        url_tag,
        t!("popover-link-url"),
        p.text_muted,
        card,
    );
    let url_rect = Rect::new(field_x, y2, field_w, ROW_H);
    let url_focused = focused_editor && pop.active == LinkPopoverField::Url;
    field_box(
        app,
        frame,
        url_rect,
        p.popup_bg,
        FieldBoxState::focused(url_focused),
    );
    let url_caret = draw_bar_field(
        app,
        frame,
        url_rect.inset(8.0, 0.0),
        &mut pop.url,
        "https://",
        url_focused,
    );
    if url_focused {
        ime_cursor = url_caret;
    }

    // 底部按钮行
    let btn_y = y2 + ROW_H + GAP;
    let mut buttons = Vec::new();
    if pop.is_existing {
        let lbl = t!("popover-link-remove");
        let tw = frame.measure(FontKind::Ui, app.fonts.ui_small, lbl);
        let bw = (tw + BTN_PAD_X * 2.0).ceil();
        let unlink_rect = Rect::new(inner_x, btn_y, bw, BTN_H);
        draw_button_at(app, frame, unlink_rect, lbl, ButtonStyle::Subtle, card);
        buttons.push((unlink_rect, LinkPopoverAction::Unlink));
    }

    let mut right_x = card.right() - PAD;
    let apply_rect = draw_pill_button_rev(
        app,
        frame,
        &mut right_x,
        btn_y,
        t!("popover-link-apply"),
        ButtonStyle::Primary,
        card,
    );
    buttons.push((apply_rect, LinkPopoverAction::Apply));
    let cancel_rect = draw_pill_button_rev(
        app,
        frame,
        &mut right_x,
        btn_y,
        t!("popover-cancel"),
        ButtonStyle::Secondary,
        card,
    );
    buttons.push((cancel_rect, LinkPopoverAction::Cancel));

    pop.card = card;
    pop.label_rect = label_rect;
    pop.url_rect = url_rect;
    pop.buttons = buttons;
    ime_cursor
}

fn draw_math_popover(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    pop: &mut crate::app::preview::markdown::seamless::MathPopover,
) -> Option<Rect> {
    let p = &app.palette;
    let base = app.markdown_base_size();
    let preview = plinth_typeset::layout_inline_math(
        &mut frame.measurer(),
        p.dark,
        pop.tex.text(),
        base,
        p.text,
    );
    let preview_h = if preview.w > 0.0 && preview.asc + preview.desc > 0.0 {
        (preview.asc + preview.desc + 14.0).ceil().max(32.0)
    } else {
        0.0
    };
    let extra = if preview_h > 0.0 {
        preview_h + GAP
    } else {
        0.0
    };
    let h = PAD * 2.0 + HDR_H + GAP + ROW_H + GAP + extra + BTN_H;
    let card = popover_card_rect(app, area, pop.span_bytes.start, CARD_W, h);
    draw_card(frame, p, card, RADIUS_POPUP, p.popup_bg);

    let focused_editor = app.focus == Focus::Editor;
    let inner_x = card.x + PAD;
    let field_x = inner_x + LABEL_W + 8.0;
    let field_w = (card.right() - PAD - field_x).max(80.0);

    let hdr_rect = Rect::new(inner_x, card.y + PAD, card.w - PAD * 2.0, HDR_H);
    ui_text(
        frame,
        app,
        hdr_rect.x,
        hdr_rect,
        t!("popover-math-title"),
        p.text,
        card,
    );

    let y1 = hdr_rect.bottom() + GAP;
    let label_tag = Rect::new(inner_x, y1, LABEL_W, ROW_H);
    ui_text_small(
        frame,
        app,
        label_tag.x,
        label_tag,
        t!("popover-math-latex"),
        p.text_muted,
        card,
    );
    let field_rect = Rect::new(field_x, y1, field_w, ROW_H);
    field_box(
        app,
        frame,
        field_rect,
        p.popup_bg,
        FieldBoxState::focused(focused_editor),
    );
    let caret = draw_bar_field(
        app,
        frame,
        field_rect.inset(8.0, 0.0),
        &mut pop.tex,
        t!("popover-math-placeholder"),
        focused_editor,
    );
    let ime_cursor = focused_editor.then_some(caret).flatten();

    let mut next_y = y1 + ROW_H + GAP;
    if preview_h > 0.0 {
        let preview_box = Rect::new(inner_x, next_y, card.w - PAD * 2.0, preview_h);
        frame.rect_clipped(preview_box, p.editor_bg, RADIUS_ROW, card);
        let b = preview_box.inset(0.5, 0.5);
        frame.stroke(
            &rounded_outline(b.x, b.y, b.w, b.h, RADIUS_ROW - 0.5),
            1.0,
            p.border,
            card,
        );
        let ox = preview_box.x + ((preview_box.w - preview.w) * 0.5).max(8.0);
        let baseline =
            preview_box.y + (preview_h - (preview.asc + preview.desc)) * 0.5 + preview.asc;
        super::decorations::draw_items(
            frame,
            &preview.items,
            (ox, baseline),
            preview_box.intersect(card),
            false,
        );
        next_y += preview_h + GAP;
    }

    let mut right_x = card.right() - PAD;
    let mut buttons = Vec::new();
    let apply_rect = draw_pill_button_rev(
        app,
        frame,
        &mut right_x,
        next_y,
        t!("popover-math-apply"),
        ButtonStyle::Primary,
        card,
    );
    buttons.push((apply_rect, MathPopoverAction::Apply));
    let cancel_rect = draw_pill_button_rev(
        app,
        frame,
        &mut right_x,
        next_y,
        t!("popover-cancel"),
        ButtonStyle::Secondary,
        card,
    );
    buttons.push((cancel_rect, MathPopoverAction::Cancel));

    pop.card = card;
    pop.field_rect = field_rect;
    pop.buttons = buttons;
    ime_cursor
}
