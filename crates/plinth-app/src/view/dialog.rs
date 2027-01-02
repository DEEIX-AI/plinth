//! 表单对话框的绘制：目录组改名、文件与文件夹改名及笔记属性编辑。

use std::borrow::Cow;

use plinth_i18n::t;
use plinth_render::{Frame, Rect};

use super::*;
use crate::layout::{DialogLayout, DialogPart};
use crate::ui::widgets::{self, ButtonKind, ButtonSpec};
use crate::ui::{self, TextAlign};

#[cfg(not(target_arch = "wasm32"))]
mod extension;

/// 绘制对话框：遮罩，再绘制卡片（淡入途中按 [`draw_moving_card`] 整张叠上去）。
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    let layout =
        app.dialog_layout_with(|s| frame.measure(plinth_render::FontKind::Ui, app.fonts.ui, s));
    let card = layout.card;
    draw_moving_card(app, frame, Card::Dialog, card, |app, frame| {
        let p = &app.palette;
        draw_card(frame, p, card, p.popup_radius, p.popup_bg);
        let Some(mut dialog) = app.overlays.form_dialog.take() else {
            return;
        };
        let (hits, caret) = draw_question(app, frame, &layout, &mut dialog);
        app.overlays.form_dialog = Some(dialog);
        app.hits.dialog_parts = hits;
        if caret.is_some() {
            app.ime.cursor = caret;
        }
    });
}

/// 关闭后淡出期间绘制：遮罩和卡片一起淡出。
pub(super) fn draw_ghost(app: &App, frame: &mut Frame<'_>) {
    draw_card_ghost(app, frame, Card::Dialog);
}

/// 绘制表单卡片：标题行、只读信息、输入框和底部按钮。
fn draw_question(
    app: &App,
    frame: &mut Frame<'_>,
    layout: &DialogLayout,
    dialog: &mut crate::app::dialog::FormDialog,
) -> (plinth_cpui::HitMap<DialogPart>, Option<Rect>) {
    let p = &app.palette;
    let view = dialog.kind.view();
    let (focus, plan) = (dialog.focus, app.form_plan(dialog));
    let error = dialog.error.clone();
    let card = layout.card;

    #[cfg(not(target_arch = "wasm32"))]
    let mut header_hits = if let crate::app::dialog::FormKind::Desktop(
        crate::app::dialog::DesktopForm::Extension(preview),
    ) = &dialog.kind
    {
        extension::draw(app, frame, layout, preview)
    } else {
        render_dialog_header(app, frame, layout.header, &view.title)
    };
    #[cfg(target_arch = "wasm32")]
    let mut header_hits = render_dialog_header(app, frame, layout.header, &view.title);

    let labels = (view.values.iter().map(|v| v.label)).chain(view.inputs.iter().map(|i| i.label));
    render_right_labels(app, frame, &layout.labels, labels);
    for (rect, value) in layout.values.iter().zip(&view.values) {
        let area = rect.inset(DIALOG_FIELD_INSET, 0.0);
        let text = ellipsize(frame, &value.text, app.fonts.ui, area.w);
        ui_text(frame, app, area.x, area, &text, p.text, area);
    }

    let fields = [
        (layout.branch, DialogPart::Branch),
        (layout.second, DialogPart::Second),
        (layout.third, DialogPart::Third),
    ];
    let mut caret = None;
    for (input, (rect, part)) in view.inputs.iter().zip(fields) {
        let c = draw_field(app, frame, rect, part, input.placeholder, dialog);
        if c.is_some() {
            caret = c;
        }
    }
    let footer_hits = render_dialog_footer(
        app,
        frame,
        layout,
        error.as_deref(),
        plan.confirm,
        plan.enabled,
    );
    for (r, p) in footer_hits.into_entries() {
        header_hits.push(r, p);
    }
    let ring = match focus {
        DialogPart::Close | DialogPart::Cancel | DialogPart::Confirm => header_hits.rect_of(&focus),
        _ => None,
    };
    if let Some(rect) = ring
        && app.pointer.modality == crate::ui::InputModality::Keyboard
        && app.focus == crate::app::Focus::Dialog
        && app.window_active()
    {
        let ring = rect.inset(-2., -2.);
        let r = (p.control_radius + 2.).min(ring.w / 2.).min(ring.h / 2.);
        let outline = icons::rounded_outline(ring.x, ring.y, ring.w, ring.h, r);
        frame.stroke(&outline, 1.5, p.accent, card);
    }
    (header_hits, caret)
}

/// 用声明式 [`widgets::dialog_header`] 绘制标题行与关闭按钮，返回命中表。
fn render_dialog_header(
    app: &App,
    frame: &mut Frame<'_>,
    header: Rect,
    title: &str,
) -> ui::HitMap<DialogPart> {
    let theme = &app.palette.popup_ui;
    let (mx, my) = app.mouse();
    let pressed = matches!(
        app.pointer.armed_press,
        Some(crate::app::input::ArmedPress::DialogButton(
            DialogPart::Close
        ))
    ) && app.pointer.cursor_inside
        && app.dialog_part_at(mx, my) == Some(DialogPart::Close);
    let node = widgets::dialog_header(theme, app.fonts.ui, title, DialogPart::Close);
    ui::render_with_input(
        frame,
        ui::text_basis(app.fonts.ui, app.metrics.ui),
        header,
        node,
        app.ui_input()
            .with_pressed(pressed.then_some(&DialogPart::Close)),
    )
}

/// 用声明式右对齐文本绘制表单名称列。
fn render_right_labels<'a>(
    app: &App,
    frame: &mut Frame<'_>,
    rects: &[Rect],
    labels: impl IntoIterator<Item = &'a str>,
) {
    let p = &app.palette;
    let basis = ui::text_basis(app.fonts.ui, app.metrics.ui);
    for (&rect, label) in rects.iter().zip(labels) {
        let node = ui::text::<()>(label)
            .w_full()
            .h_full()
            .text_size(app.fonts.ui)
            .line_height(rect.h)
            .color(p.text_muted)
            .text_align(TextAlign::End);
        #[expect(
            clippy::let_underscore_must_use,
            reason = "display-only node with no interactive hits"
        )]
        let _ = ui::render(frame, basis, rect, node);
    }
}

/// 用声明式 [`widgets::dialog_footer`] 绘制底部错误说明与「取消 / 确认」按钮组，返回命中表。
fn render_dialog_footer(
    app: &App,
    frame: &mut Frame<'_>,
    layout: &DialogLayout,
    error: Option<&str>,
    confirm: &str,
    enabled: bool,
) -> ui::HitMap<DialogPart> {
    let normalized = error.map(|e| Cow::Owned(e.split_whitespace().collect::<Vec<_>>().join(" ")));
    let theme = &app.palette.popup_ui;
    let node = widgets::dialog_footer(
        theme,
        (app.fonts.ui, app.fonts.ui_small),
        normalized,
        ButtonSpec {
            label: Cow::Borrowed(t!("common-cancel")),
            kind: ButtonKind::Normal,
            enabled: true,
            action: DialogPart::Cancel,
        },
        ButtonSpec {
            label: Cow::Borrowed(confirm),
            kind: ButtonKind::Primary,
            enabled,
            action: DialogPart::Confirm,
        },
    );
    let (mx, my) = app.mouse();
    let pressed = match app.pointer.armed_press {
        Some(crate::app::input::ArmedPress::DialogButton(
            p @ (DialogPart::Cancel | DialogPart::Confirm),
        )) if app.pointer.cursor_inside && app.dialog_part_at(mx, my) == Some(p) => Some(p),
        _ => None,
    };
    ui::render_with_input(
        frame,
        ui::text_basis(app.fonts.ui, app.metrics.ui),
        layout.footer,
        node,
        app.ui_input().with_pressed(pressed.as_ref()),
    )
}

/// 绘制 `part` 对应的输入框：有焦点时与设置中正在编辑的输入框相同，编辑区底色、外圈强调色。
fn draw_field(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    part: DialogPart,
    placeholder: &str,
    dialog: &mut crate::app::dialog::FormDialog,
) -> Option<Rect> {
    let p = &app.palette;
    let focused = app.focus == crate::app::Focus::Dialog && dialog.focus == part;
    field_box(
        app,
        frame,
        rect,
        p.popup_bg,
        FieldBoxState::focused(focused),
    );
    let area = rect.inset(DIALOG_FIELD_INSET, 0.0);
    let field = match part {
        DialogPart::Second => &mut dialog.second,
        DialogPart::Third => &mut dialog.third,
        _ => &mut dialog.name,
    };
    draw_bar_field(app, frame, area, field, placeholder, focused)
}
