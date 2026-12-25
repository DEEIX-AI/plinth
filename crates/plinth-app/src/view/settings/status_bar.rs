//! 状态栏样式选择。整张缩略图（包括标题）是一个分段按钮。
use super::*;
use plinth_config::StatusBarMode;

pub(super) fn draw_styles(app: &App, frame: &mut Frame<'_>, layout: &SettingsLayout, clip: Rect) {
    let setting = Setting::StatusBarMode;
    let Some(rects) = layout.segment_rects(setting) else {
        return;
    };
    let labels = setting.segmented_labels().unwrap();
    let p = &app.palette;
    for ((mode, &rect), label) in StatusBarMode::ALL.into_iter().zip(rects).zip(labels) {
        let clip = clip.intersect(rect);
        if clip.h <= 0.0 || clip.w <= 0.0 {
            continue;
        }
        let active = app.status_bar_mode() == mode;
        let hovered = widgets::hovered_rect(app, rect, clip, None);
        let window = Rect::new(rect.x, rect.y, rect.w, rect.h - 25.0).inset(1.0, 1.0);
        let border = if active {
            p.accent
        } else if hovered {
            p.text_muted
        } else {
            p.text.alpha(0.16)
        };
        let frame_r = p.pill_tab_radius;
        frame.rect_clipped(window, p.editor_bg, frame_r, clip);
        if hovered || active {
            frame.rect_clipped(
                window,
                p.accent.alpha(if hovered { 0.085 } else { 0.04 }),
                frame_r,
                clip,
            );
        }
        draw_window(frame, app, window, mode, clip.intersect(window));
        let edge = icons::rounded_outline(window.x, window.y, window.w, window.h, frame_r);
        frame.stroke(&edge, if active { 1.7 } else { 1.0 }, border, clip);

        let row = Rect::new(rect.x, window.bottom() + 4.0, rect.w, 22.0);
        let mark = if active { 15.0 } else { 0.0 };
        let title = truncate_end(frame, label(), app.fonts.ui_small, (rect.w - mark).max(0.0));
        let width = frame.measure(FontKind::Ui, app.fonts.ui_small, &title);
        let x = (rect.x + (rect.w - width) / 2.0).round();
        let color = if active {
            p.accent
        } else if hovered {
            p.text
        } else {
            p.text_muted
        };
        if active {
            icons::check(frame, (x - 9.0, row.y + row.h / 2.0), 4.0, color, clip);
        }
        ui_text_small(frame, app, x, row, &title, color, clip);
    }
}

/// 窗口内容留空，只展示底栏的位置。
fn draw_window(frame: &mut Frame<'_>, app: &App, window: Rect, mode: StatusBarMode, clip: Rect) {
    let p = &app.palette;
    let ink = p.text;
    let line = |frame: &mut Frame<'_>, x, y, w, h, color| {
        frame.rect_clipped(Rect::new(x, y, w, h), color, h / 2.0, clip);
    };
    for offset in [10.0, 16.0, 22.0] {
        line(
            frame,
            window.x + offset - 2.0,
            window.y + 8.0,
            4.0,
            4.0,
            ink.alpha(0.22),
        );
    }
    // 位置、保存标记与字数以和编辑器相同的左右关系排列。
    match mode {
        StatusBarMode::Hidden => {}
        StatusBarMode::Bar => {
            let y = window.bottom() - 15.0;
            frame.rect_clipped(
                Rect::new(window.x, y, window.w, 15.0),
                p.accent.alpha(0.09),
                0.0,
                clip,
            );
            icons::check(frame, (window.x + 10.0, y + 7.5), 2.8, p.accent, clip);
            line(
                frame,
                window.right() - 30.0,
                y + 6.0,
                22.0,
                3.0,
                p.accent.alpha(0.8),
            );
        }
        StatusBarMode::Floating => {
            let pill = Rect::new(window.right() - 51.0, window.bottom() - 21.0, 44.0, 14.0);
            frame.rect_clipped(pill, p.tint_accent(TintTier::Soft), p.pill_tab_radius, clip);
            icons::check(frame, (pill.x + 8.0, pill.y + 7.0), 2.8, p.accent, clip);
            line(
                frame,
                pill.x + 16.0,
                pill.y + 5.5,
                21.0,
                3.0,
                p.accent.alpha(0.85),
            );
        }
    }
}
