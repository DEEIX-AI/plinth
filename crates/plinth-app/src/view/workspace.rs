//! 打开的目录和文件的绘制：侧栏（项目和分支、工具栏、文件树）、全局搜索面板、标签栏、开始页。

use super::*;

pub(super) mod doc_chrome;
pub(super) mod flat_list;
pub(super) mod note_search;
mod notebook;
pub(super) mod outline;
pub(super) mod panel;
mod preview_table;
pub(super) mod right_sidebar;
pub(super) mod sidebar;
pub(super) mod start;
pub(super) mod top_bar;

pub(in crate::view) use super::controls::list::{RowFocus, retracting_color};
pub(in crate::view) use super::controls::{over, segment_colors};

/// 工作区侧栏与右侧检查器共用的当前选中行强调色（背景胶囊填充, 文字前景色）。
pub(in crate::view) fn workspace_active_row_colors(app: &App) -> (Color, Color) {
    let p = &app.palette;
    let side_bg = workspace_sidebar_bg(app);
    let fill = if sidebar_backdrop_translucent(app) {
        p.accent.alpha(if p.dark { 0.24 } else { 0.16 })
    } else {
        over(side_bg, p.accent.alpha(if p.dark { 0.17 } else { 0.11 }))
    };
    let text = if p.dark {
        over(p.text, p.accent.alpha(0.35))
    } else {
        over(p.accent, p.text.alpha(0.28))
    };
    (fill, text)
}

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
