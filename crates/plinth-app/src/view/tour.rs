//! 5 步聚光灯新手引导覆盖层绘制（四周遮罩 + 聚焦框 + 引导卡片）。

use plinth_i18n::t;
use plinth_render::{Color, Frame, Rect};

use super::*;
use crate::app::tour::TOUR_STEP_COUNT;

/// 当 `app.tour.active` 为真时绘制聚光灯蒙版与当前步骤说明卡片。
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    if !app.tour.active {
        return;
    }
    let win = app.layout.window;
    if win.w <= 0.0 || win.h <= 0.0 {
        return;
    }
    let fade = app.tour.clock.map_or(1.0, |c| c.progress());
    let (raw_target, title, desc) = app.tour_step_content();
    let target = raw_target.intersect(win);
    let p = &app.palette;

    // 1. 在聚焦目标周围绘制四块半透明暗色遮罩，避免整窗遮蔽丢失上下文。
    let scrim = Color::hex(0x000000).alpha(0.46 * fade);
    if target.w > 0.0 && target.h > 0.0 {
        if target.y > win.y {
            frame.rect(
                Rect::new(win.x, win.y, win.w, (target.y - win.y).max(0.0)),
                scrim,
            );
        }
        if target.bottom() < win.bottom() {
            frame.rect(
                Rect::new(
                    win.x,
                    target.bottom(),
                    win.w,
                    (win.bottom() - target.bottom()).max(0.0),
                ),
                scrim,
            );
        }
        if target.x > win.x {
            frame.rect(
                Rect::new(win.x, target.y, (target.x - win.x).max(0.0), target.h),
                scrim,
            );
        }
        if target.right() < win.right() {
            frame.rect(
                Rect::new(
                    target.right(),
                    target.y,
                    (win.right() - target.right()).max(0.0),
                    target.h,
                ),
                scrim,
            );
        }
        let halo = target.inset(-3.0, -3.0).intersect(win);
        let outline = icons::rounded_outline(halo.x, halo.y, halo.w, halo.h, RADIUS_CARD);
        frame.stroke(&outline, 2.0, p.accent.alpha(0.95 * fade), win);
    } else {
        frame.rect(win, scrim);
    }

    // 2. 在聚焦区域附近摆放说明卡片（优先置于下方，空间不足则置于上方或居中）。
    let card_w = 340.0_f32.min((win.w - 32.0).max(200.0));
    let body_lines = crate::layout::wrap_text(desc, card_w - 32.0, |s| {
        frame.measure(FontKind::Ui, app.fonts.ui_small, s)
    });
    let body_h = (body_lines.len().max(1) as f32) * 18.0;
    let card_h = 20.0 + 22.0 + 8.0 + body_h + 16.0 + 30.0 + 14.0;
    let cx = (target.x + (target.w - card_w) / 2.0)
        .clamp(
            win.x + 16.0,
            (win.right() - card_w - 16.0).max(win.x + 16.0),
        )
        .round();
    let below_y = target.bottom() + 14.0;
    let above_y = target.y - card_h - 14.0;
    let cy = if below_y + card_h <= win.bottom() - 16.0 {
        below_y
    } else if above_y >= win.y + 16.0 {
        above_y
    } else {
        (win.y + (win.h - card_h) / 2.0).max(win.y + 16.0)
    }
    .round();
    let card = Rect::new(cx, cy, card_w, card_h);
    draw_card(frame, p, card, RADIUS_CARD, p.popup_bg);

    let pad_x = card.x + 16.0;
    let content_w = (card.w - 32.0).max(0.0);
    let step_badge = format!("{} / {}", app.tour.step + 1, TOUR_STEP_COUNT);
    let badge_w = frame.measure(FontKind::Ui, app.fonts.ui_small, &step_badge);
    let title_row = Rect::new(pad_x, card.y + 14.0, content_w, 22.0);
    ui_text_small(
        frame,
        app,
        title_row.right() - badge_w,
        title_row,
        &step_badge,
        p.accent,
        card,
    );
    let title_shown = ellipsize(
        frame,
        title,
        app.fonts.ui,
        (content_w - badge_w - 10.0).max(40.0),
    );
    ui_text(frame, app, pad_x, title_row, &title_shown, p.text, card);

    let mut y = title_row.bottom() + 8.0;
    for line in body_lines {
        let row = Rect::new(pad_x, y, content_w, 18.0);
        ui_text_small(frame, app, pad_x, row, line, p.text_muted, card);
        y += 18.0;
    }

    // 底部按钮行：左侧「跳过」，右侧「上一步」「下一步 / 完成」。
    let btn_y = card.bottom() - 42.0;
    let btn_h = 28.0;
    let skip_label = t!("tour-skip");
    let prev_label = t!("tour-prev");
    let next_label = if app.tour.step + 1 >= TOUR_STEP_COUNT {
        t!("tour-done")
    } else {
        t!("tour-next")
    };
    let mut btn_w = |label: &str| frame.measure(FontKind::Ui, app.fonts.ui_small, label) + 20.0;
    let skip_rect = Rect::new(pad_x, btn_y, btn_w(skip_label), btn_h);
    let next_w = btn_w(next_label);
    let next_rect = Rect::new(card.right() - 16.0 - next_w, btn_y, next_w, btn_h);
    let prev_rect = if app.tour.step > 0 {
        let pw = btn_w(prev_label);
        Rect::new(next_rect.x - 8.0 - pw, btn_y, pw, btn_h)
    } else {
        Rect::default()
    };

    frame.rect_clipped(skip_rect, p.hover, RADIUS_ROW, card);
    ui_text_small(
        frame,
        app,
        skip_rect.x + 10.0,
        skip_rect,
        skip_label,
        p.text_muted,
        card,
    );
    if prev_rect.w > 0.0 {
        frame.rect_clipped(prev_rect, p.hover, RADIUS_ROW, card);
        ui_text_small(
            frame,
            app,
            prev_rect.x + 10.0,
            prev_rect,
            prev_label,
            p.text,
            card,
        );
    }
    frame.rect_clipped(next_rect, p.accent, RADIUS_ROW, card);
    ui_text_small(
        frame,
        app,
        next_rect.x + 10.0,
        next_rect,
        next_label,
        p.text_on_accent,
        card,
    );

    app.tour.skip_rect = skip_rect;
    app.tour.prev_rect = prev_rect;
    app.tour.next_rect = next_rect;
}
