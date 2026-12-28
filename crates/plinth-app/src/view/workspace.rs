//! 打开的目录和文件的绘制：侧栏（项目和分支、工具栏、文件树）、全局搜索面板、标签栏、开始页。

use super::*;

pub(super) mod doc_chrome;
pub(super) mod flat_list;
mod notebook;
pub(super) mod outline;
pub(super) mod panel;
pub(super) mod right_sidebar;
pub(super) mod sidebar;
pub(super) mod start;
pub(super) mod top_bar;

pub(in crate::view) use super::controls::list::{RowFocus, retracting_color};
pub(in crate::view) use super::controls::{over, segment_colors};

/// 两行共用同一个左边界和可用宽度，避免长标题把路径挤出列表。
pub(in crate::view) fn location_lines(row: Rect) -> (Rect, Rect) {
    let mid = center(row).1 + 1.0;
    (
        Rect::new(row.x, mid - 17.0, row.w, 17.0),
        Rect::new(row.x, mid, row.w, 15.0),
    )
}

/// 开始页、单文件侧栏和快速打开共用标题与父目录的排列方式。
pub(in crate::view) fn draw_location_label(
    app: &App,
    frame: &mut Frame<'_>,
    row: Rect,
    name: &str,
    parent: Option<&std::path::Path>,
    clip: Rect,
) {
    let title = ellipsize(frame, name, app.fonts.ui, row.w);
    let Some(parent) = parent.filter(|_| row.h >= 34.0) else {
        ui_text(frame, app, row.x, row, &title, app.palette.text, clip);
        return;
    };
    let (top, bottom) = location_lines(row);
    let location = app.workspace_path_label(parent);
    let location = ellipsize(frame, &location, app.fonts.ui_small, row.w);
    ui_text(frame, app, row.x, top, &title, app.palette.text, clip);
    ui_text_small(
        frame,
        app,
        row.x,
        bottom,
        &location,
        app.palette.text_muted,
        clip,
    );
}

/// 起始页与无工作区侧栏共用的最近工作区行绘制（文件夹图标 + 名称 + 缩写上级路径 + 悬停移除按钮）。
pub(in crate::view) fn draw_recent_workspace_row(
    app: &App,
    frame: &mut Frame<'_>,
    row: Rect,
    item: &crate::app::workspace::recent::RecentWorkspaceItem,
    hovered: bool,
    clip: Rect,
) -> Rect {
    let p = &app.palette;
    if hovered {
        frame.rect_clipped(row, p.hover_fill(), p.tab_radius, clip);
    }
    let at = (row.x + 12.0, center(row).1);
    draw_folder_icon(frame, app, at, &item.name, clip);
    let close = Rect::new(
        row.right() - 10.0 - BUTTON_SMALL,
        center(row).1 - BUTTON_SMALL * 0.5,
        BUTTON_SMALL,
        BUTTON_SMALL,
    );
    let text_x = row.x + 36.0;
    let right = close.x - 6.0;
    let label = Rect::new(text_x, row.y, (right - text_x).max(0.0), row.h);
    draw_location_label(app, frame, label, &item.name, item.path.parent(), clip);
    if hovered {
        draw_cpui_close_button(app, frame, close, 6.5, clip, app.shell_ui_input_in(clip));
    }
    close
}
