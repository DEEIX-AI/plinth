//! 窗口里画出来的提示框（没有系统提示框时，见 `app/lifecycle/alert.rs`）：窗口上铺一层遮罩，
//! 中间一张卡片，上面是主句和说明，下面左边是「不再询问」这样的勾选框，右边一排按钮。
//! 第一个按钮是默认按钮（↩），排在最右边、铺强调色。危险操作的按钮文字用错误色。
//! 卡片宽度取决于内容和窗口可用空间。布局与可点击区域由 [`crate::ui`] 自动计算和收集。

use super::*;
use crate::app::{AlertLayoutKey, AlertPart, InAppAlert};
use crate::ui::widgets::{Button, Checkbox};
use crate::ui::{self, ButtonVariants, FluentBuilder, Node, Widget};

/// 卡片的内边距（逻辑像素）。
const PAD: f32 = SETTINGS_PAD;
/// 相邻两个按钮的间距（逻辑像素）。
const BUTTON_GAP: f32 = 8.0;
/// 主句、说明一行的高度（逻辑像素）。
const LINE: f32 = 20.0;
/// 卡片的最小宽度（逻辑像素）。内容较多时可加宽到 `DIALOG_W`。
const MIN_W: f32 = 320.0;

/// 绘制窗口内的提示框（打开着时），并把自动收集的命中表记回提示框；关闭后淡出期间绘制最后一帧。
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    app.track_card(Card::Alert, app.overlays.alert.is_some());
    let Some(alert) = app.overlays.alert.as_ref() else {
        if let Some((clock, ..)) = app.motion.alert_card.closing() {
            let fade = dialog_curve(false, clock).0;
            let scrim = app.palette.scrim;
            frame.rect(app.layout.window, scrim.alpha(scrim.a * fade));
        }
        draw_card_ghost(app, frame, Card::Alert);
        return;
    };

    let window = app.layout.window;
    let max_w = DIALOG_W.min(window.w - 32.0).max(160.0);
    let min_w = MIN_W.min(max_w);
    let basis = ui::text_basis(app.fonts.ui, app.metrics.ui);
    let key = AlertLayoutKey {
        min_w: min_w.to_bits(),
        max_w: max_w.to_bits(),
        checked: alert.checked,
        theme_rev: app.theme.rev,
        font_ui: app.fonts.ui.to_bits(),
        font_small: app.fonts.ui_small.to_bits(),
        scale: frame.scale().to_bits(),
    };
    let cache_hit = alert
        .layout_cache
        .as_ref()
        .is_some_and(|(cached_key, _)| *cached_key == key);
    if !cache_hit {
        let tree = build_card(app, frame, alert, min_w, max_w);
        let laid = ui::layout(frame, basis, (None, None), tree);
        if let Some(alert) = app.overlays.alert.as_mut() {
            alert.layout_cache = Some((key, laid));
            #[cfg(test)]
            {
                alert.layout_builds += 1;
            }
        }
    }

    let (width, height) = app
        .overlays
        .alert
        .as_ref()
        .and_then(|a| a.layout_cache.as_ref())
        .map_or((min_w, 120.0), |(_, laid)| laid.root_size());
    let width = width.round();
    let height = height.round();
    let card = Rect::new(
        (window.x + (window.w - width) / 2.0).round(),
        (window.y + (window.h - height) / 2.0).round(),
        width,
        height,
    );

    let p = &app.palette;
    let fade = match app.motion.alert_card.motion {
        Some((true, clock)) => dialog_curve(true, clock).0,
        _ => 1.0,
    };
    frame.rect(window, p.scrim.alpha(p.scrim.a * fade));
    draw_moving_card(app, frame, Card::Alert, card, |app, frame| {
        let (mx, my) = app.mouse();
        let pressed_part = match (app.pointer.armed_press, app.overlays.alert.as_ref()) {
            (Some(crate::app::input::ArmedPress::AlertButton(i)), Some(alert))
                if app.pointer.cursor_inside
                    && alert.part_at(mx, my) == Some(AlertPart::Button(i)) =>
            {
                Some(AlertPart::Button(i))
            }
            _ => None,
        };
        let frame_input: ui::FrameInput<'_, AlertPart> =
            app.ui_input().with_pressed(pressed_part.as_ref());
        if let Some(alert) = app.overlays.alert.as_mut()
            && let Some((_, laid)) = alert.layout_cache.as_mut()
        {
            alert.hits = laid.repaint_with_input(frame, (card.x, card.y), window, frame_input);
        }
    });
}

/// 构造提示框卡片的声明式界面树。
fn build_card(
    app: &App,
    frame: &mut Frame<'_>,
    alert: &InAppAlert,
    min_w: f32,
    max_w: f32,
) -> Node<'static, AlertPart> {
    let p = &app.palette;
    let theme = p.cpui_theme();
    let ctx = app.ui_ctx(theme);
    let size = app.fonts.ui;

    let text_block = ui::vstack()
        .w_full()
        .gap(plinth_cpui::space::MD)
        .child(
            ui::text(alert.message.clone())
                .w_full()
                .text_size(size + 2.0)
                .line_height(LINE + 2.0)
                .faux(plinth_render::Faux {
                    bold: false,
                    italic: false,
                    weight: Some(600),
                })
                .color(p.text)
                .wrap(),
        )
        .when(!alert.detail.is_empty(), |col| {
            col.child(
                ui::text(alert.detail.clone())
                    .w_full()
                    .text_size(size)
                    .line_height(LINE)
                    .color(p.text_muted)
                    .wrap(),
            )
        });

    let button_nodes: Vec<Node<'static, AlertPart>> = alert
        .buttons
        .iter()
        .enumerate()
        .map(|(i, button)| {
            Button::new(button.title.clone(), AlertPart::Button(i))
                .when(i == 0 && button.key.is_none(), ButtonVariants::primary)
                .when(button.destructive, ButtonVariants::danger)
                .build(ctx)
        })
        .collect();

    let buttons_w: f32 = alert
        .buttons
        .iter()
        .enumerate()
        .map(|(i, button)| {
            let w = (frame.measure(FontKind::Ui, size, &button.title) + 28.0)
                .max(theme.dialog_button_width);
            if i > 0 { BUTTON_GAP + w } else { w }
        })
        .sum();
    let checkbox_w = alert
        .suppression
        .as_ref()
        .map_or(0.0, |label| frame.measure(FontKind::Ui, size, label) + 24.0);
    let content_w = (max_w - 2.0 * PAD).max(0.0);
    let vertical = alert.buttons.len() >= 3 || buttons_w > content_w;
    let stacked =
        vertical || (checkbox_w > 0.0 && buttons_w + BUTTON_GAP * 2.0 + checkbox_w > content_w);

    let checkbox = alert
        .suppression
        .as_ref()
        .map(|label| Checkbox::new(label.clone(), alert.checked, AlertPart::Checkbox).build(ctx));

    let footer = if vertical {
        let stacked_buttons = ui::vstack()
            .w_full()
            .gap(BUTTON_GAP)
            .children(button_nodes.into_iter().map(|n| n.w_full()));
        ui::vstack()
            .w_full()
            .gap(BUTTON_GAP * 1.5)
            .when_some(checkbox, |col, box_node| col.child(box_node))
            .child(stacked_buttons)
    } else if stacked {
        let buttons = if cfg!(target_os = "windows") {
            ui::hstack()
        } else {
            ui::hstack_rev()
        }
        .w_full()
        .gap(BUTTON_GAP)
        .children(button_nodes);
        ui::vstack()
            .w_full()
            .gap(BUTTON_GAP)
            .when_some(checkbox, |col, box_node| col.child(box_node))
            .child(buttons)
    } else {
        // macOS/Linux 默认按钮在最右边（`hstack_rev`），Windows 默认按钮在左边（`hstack`）。
        let buttons = if cfg!(target_os = "windows") {
            ui::hstack()
        } else {
            ui::hstack_rev()
        }
        .gap(BUTTON_GAP)
        .flex_shrink(0.0)
        .children(button_nodes);
        ui::hstack()
            .w_full()
            .items_center()
            .justify_between()
            .gap(BUTTON_GAP * 2.0)
            .child(checkbox.unwrap_or_else(ui::spacer))
            .child(buttons)
    };

    ui::vstack()
        .min_w(min_w)
        .max_w(max_w)
        .p(PAD)
        .gap(22.0)
        .bg(p.popup_bg)
        .rounded(p.popup_radius)
        .card_frame(p.card_frame())
        .occlude()
        .child(text_block)
        .child(footer)
}
