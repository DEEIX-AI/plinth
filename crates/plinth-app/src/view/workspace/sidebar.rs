//! 侧栏绘制：第二行的项目和分支、文件树工具栏和「⋯」菜单、文件树、新建条目的输入行。
//!
//! 纵向和横向滚动、固定在顶部的目录，以及放不下的名称在编辑区上方的延续绘制都在这里处理；
//! 每一行的矩形和点击命中由 `app::tree` 在绘制时记录。

use super::*;
use crate::layout::SidebarView;

mod header;
mod overflow;
mod tree;

pub(in crate::view) use header::ContextBar;
pub(super) use header::draw_context_bar;
use header::draw_project_header;
pub(in crate::view) use overflow::{draw_tree_overflow, draw_tree_overflow_closing, tree_overflow};
use tree::draw_tree;

/// 绘制侧栏：
///
/// - 顶栏（窗口按钮和侧栏开关右边）：视图切换图标（文件、搜索、提交），见
///   [`panel::draw_view_tabs`]；
/// - 第二行：左边是项目和分支的上下文栏（[`draw_context_bar`]，三个视图都一样），
///   右端是当前视图的工具按钮；
/// - 下面是当前视图：文件树、全局搜索
///   面板或提交视图。
pub(in crate::view) fn draw_sidebar(app: &mut App, frame: &mut Frame<'_>) {
    panel::draw_view_tabs(app, frame);

    if app.panels.sidebar.view == SidebarView::Search {
        if app.notebook_sidebar() {
            super::notebook::draw_top_tools(app, frame);
            super::notebook::draw_mode_tabs(app, frame);
        } else {
            let right = app.panel_parts().tools[0].0.x - 4.0;
            let bar = ContextBar::new(app, frame);
            let project = draw_context_bar(app, frame, &bar, right);
            app.hits
                .sidebar_header
                .push(project, crate::app::hits::SidebarHeaderHit::Project);
        }
        if let Some(caret) = panel::draw_panel(app, frame) {
            app.ime.cursor = Some(caret);
        }
        if app.notebook_sidebar() {
            super::notebook::draw_footer(app, frame);
        }

        return;
    }

    if app.writing_workspace() {
        if !app.notebook_sidebar() {
            super::notebook::draw_top_tools(app, frame);
            super::notebook::draw_empty_sidebar(app, frame);
            return;
        }
        super::notebook::draw_top_tools(app, frame);
        super::notebook::draw_mode_tabs(app, frame);
        super::notebook::draw_workspace_header(app, frame);
        super::notebook::draw_quick_sections(app, frame);
        if app.layout.tree.h > 0.0 {
            if app.sidebar_flat_list() {
                super::flat_list::draw_flat_list(app, frame);
            } else if app.sidebar_left_outline() {
                super::notebook::draw_left_outline(app, frame);
            } else {
                draw_tree(app, frame);
            }
        }
        super::notebook::draw_footer(app, frame);
        return;
    }
    draw_project_header(app, frame);
    if app.layout.tree.h > 0.0 {
        draw_tree(app, frame);
    }
}

/// 绘制左上角主菜单按钮（`☰`）；菜单打开时按钮保持按下状态。
pub(in crate::view) fn draw_app_menu_button(app: &App, frame: &mut Frame<'_>) {
    let button = app.layout.app_menu_button;
    if button.w <= 0.0 {
        return;
    }
    let p = &app.palette;
    let hovered = app.shell_hovered(button, app.layout.window);
    let open = app.overlays.menu_button == Some(crate::app::MenuButton::AppMenu);
    draw_button(
        frame,
        p,
        button,
        app.layout.window,
        ButtonState {
            hovered,
            active: open,
        },
    );
    icons::with_emphasized(open, || {
        icons::menu(frame, center(button), p.text_muted, button);
    });
    if app.update_in_menu() {
        draw_update_dot(frame, button, p);
    }
}

pub(super) fn draw_update_dot(frame: &mut Frame<'_>, button: Rect, p: &Palette) {
    frame.rounded(
        Rect::new(button.right() - 8.0, button.y + 3.0, 6.0, 6.0),
        p.accent,
        3.0,
    );
}

/// 绘制侧栏开关按钮。
pub(in crate::view) fn draw_sidebar_button(app: &App, frame: &mut Frame<'_>) {
    if !app.sidebar_button_shown() {
        return;
    }
    let p = &app.palette;
    let button = app.layout.sidebar_button;
    let open = app.sidebar_open();
    let sheet_open = !open && app.panels.sidebar.peek;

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
    icons::sidebar(frame, center(button), open || sheet_open, color, button);
}
