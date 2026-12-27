//! 右侧边栏的顶栏开关、背景与分隔线。
use super::*;

/// 绘制顶栏右上角的右侧边栏开关按钮（与左侧栏按钮对称）。
pub(in crate::view) fn draw_right_sidebar_button(app: &App, frame: &mut Frame<'_>) {
    if !app.right_sidebar_button_shown() {
        return;
    }
    let button = app.layout.right_sidebar_button;
    if button.w <= 0.0 || button.h <= 0.0 {
        return;
    }
    let p = &app.palette;
    let open = app.right_sidebar_open();
    let sheet_open = !open && app.panels.right_sidebar.peek;
    let hovered = app.shell_hovered(button, app.layout.window);
    draw_button(
        frame,
        p,
        button,
        app.layout.window,
        ButtonState {
            hovered,
            active: sheet_open,
        },
    );
    let color = if hovered || sheet_open {
        p.text
    } else if app.writing_workspace() {
        p.chrome_icon()
    } else {
        p.text_muted
    };
    icons::right_sidebar(frame, center(button), open || sheet_open, color, button);
}

pub(in crate::view) fn draw_right_sidebar(app: &App, frame: &mut Frame<'_>) {
    let sidebar = app.layout.right_sidebar;
    if sidebar.w <= 0.0 || sidebar.h <= 0.0 {
        return;
    }
    let p = &app.palette;
    let side_bg = workspace_sidebar_bg(app);
    let translucent = sidebar_backdrop_translucent(app);
    let floating = app.panels.right_sidebar.peek && !app.right_sidebar_open();
    if !floating && !translucent && app.layout.card.w <= 0.0 {
        frame.rect(sidebar, side_bg);
    }
    if !floating && (app.layout.card.w <= 0.0 || app.layout.card_radius <= 0.25) {
        frame.rect(
            Rect::new(sidebar.x, sidebar.y, 1.0, sidebar.h),
            p.chrome_border(),
        );
    }
}
