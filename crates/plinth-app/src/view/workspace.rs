//! 打开的目录和文件的绘制：侧栏（项目和分支、工具栏、文件树）、全局搜索面板、标签栏、开始页。

use super::*;
use crate::ui::sidebar::{flat_tab, toolbar, toolbar_on};
use crate::ui::widgets::{CountBadge, ListRow};

pub(super) mod doc_chrome;
pub(super) mod flat_list;
mod notebook;
pub(super) mod panel;
pub(super) mod right_sidebar;
pub(super) mod sidebar;
pub(super) mod start;
pub(super) mod top_bar;

pub(in crate::view) use super::controls::list::{RowFocus, retracting_color};
pub(in crate::view) use super::controls::{over, tab_opacity};

/// 使用布局已提供的矩形，不重新测量工具按钮或注册第二份命中。
fn paint_tool(
    frame: &mut Frame<'_>,
    rect: Rect,
    clip: Rect,
    state: ButtonState,
    colors: plinth_theme::InteractionColors,
    radius: f32,
) -> Color {
    let pair = colors.resolve(true, state.hovered, state.active);
    if pair.background.a > 0. {
        frame.rect_clipped(rect, pair.background, radius, clip);
    }
    pair.foreground
}

/// 鼠标选中只保留底色。键盘导航时在行内画焦点边框。
fn sidebar_focus_ring(
    app: &App,
    frame: &mut Frame<'_>,
    focus: crate::app::Focus,
    rect: Rect,
    clip: Rect,
) {
    if app.focus != focus
        || !app.window_active()
        || app.pointer.modality != crate::ui::InputModality::Keyboard
    {
        return;
    }
    let ring = rect.inset(0.625, 0.625);
    let outline =
        icons::rounded_outline(ring.x, ring.y, ring.w, ring.h, (RADIUS_ROW - 0.625).max(0.));
    frame.stroke(&outline, 1.25, app.palette.accent, clip);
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
    if let Some(parent) = parent.filter(|_| row.h >= 34.0) {
        draw_two_line_label(
            app,
            frame,
            row,
            name,
            &app.workspace_path_label(parent),
            clip,
        );
    } else {
        let p = &app.palette;
        ListRow::new(app.ui_ctx(p.cpui_theme()), row, clip).label(frame, name, p.text, false);
    }
}

fn draw_two_line_label(
    app: &App,
    frame: &mut Frame<'_>,
    row: Rect,
    title: &str,
    detail: &str,
    clip: Rect,
) {
    let (top, bottom) = location_lines(row);
    let p = &app.palette;
    let ctx = app.ui_ctx(p.cpui_theme());
    ListRow::new(ctx, top, clip).label(frame, title, p.text, false);
    ListRow::new(ctx, bottom, clip).detail(frame, detail, p.text_muted);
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
    let text_x = row.x + if app.show_file_icons() { 36.0 } else { 12.0 };
    let right = close.x - 6.0;
    let label = Rect::new(text_x, row.y, (right - text_x).max(0.0), row.h);
    draw_location_label(app, frame, label, &item.name, item.path.parent(), clip);
    if hovered {
        draw_cpui_close_button(app, frame, close, 6.5, clip, app.shell_ui_input_in(clip));
    }
    close
}

const OUTLINE_INDENT: f32 = 10.0;

pub(super) fn outline_text_x(row: Rect, depth: u8, expandable: bool) -> f32 {
    let lead = if expandable { 18.0 } else { 8.0 };
    row.x + lead + f32::from(depth.min(5)) * OUTLINE_INDENT
}

pub(super) fn outline_disclosure_rect(row: Rect, text_x: f32) -> Rect {
    Rect::new(text_x - 16.0, row.y, 14.0, row.h)
}

/// Align each guide with its parent disclosure, including the gap between rows.
fn draw_indent_guides(frame: &mut Frame<'_>, row: Rect, depth: usize, color: Color, clip: Rect) {
    for level in 0..depth {
        let x = row.x + 9.0 + level as f32 * OUTLINE_INDENT;
        frame.rect_clipped(Rect::new(x, row.y - 1., 1., row.h + 2.), color, 0., clip);
    }
}
