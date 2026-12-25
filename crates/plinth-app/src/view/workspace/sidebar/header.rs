use plinth_i18n::t;

use super::super::*;
use crate::icons::Direction;
use crate::layout::{TREE_NAME_MIN, TreeTool, folding_tools, tree_tools};
use crate::view::controls::list::BADGE_ROOM;

/// 绘制文件视图的第二行：左边是上下文栏（项目、当前分支），右端是文件树工具栏。
pub(super) fn draw_project_header(app: &mut App, frame: &mut Frame<'_>) {
    let header = app.layout.sidebar_header;
    let bar = ContextBar::new(app, frame);

    // 侧栏变窄时先收工具栏、后截名字：为完整的项目名留出宽度（分支不占宽度：放不下时不再绘制，
    // 状态栏里始终显示），工具栏放不下时从右向左把按钮收进「⋯」菜单；只剩「⋯」时才截短名字，
    // 项目名截到最小宽度（`TREE_NAME_MIN`）为止，它是切换目录的入口，必须始终可点击。
    let (tools, more) = if bar.opened {
        let only_more = header.right() - 8.0 - BUTTON_SMALL - 4.0;
        let name_right = (bar.left + bar.project_full() + 8.0)
            .min(only_more)
            .max(bar.left + bar.name_offset() + TREE_NAME_MIN);
        tree_tools(header, name_right)
    } else {
        (Vec::new(), None)
    };
    app.hits.sidebar_header.clear();
    let right = tools
        .first()
        .map(|(button, _)| button.x)
        .or(more.map(|more| more.x))
        .map_or(header.right() - 8.0, |x| x - 4.0);
    for (rect, tool) in tools {
        app.hits
            .sidebar_header
            .push(rect, crate::app::hits::SidebarHeaderHit::Tool(tool));
    }
    if let Some(more) = more {
        app.hits
            .sidebar_header
            .push(more, crate::app::hits::SidebarHeaderHit::More);
    }
    app.step_tool_fold();

    let project = draw_context_bar(app, frame, &bar, right);
    app.hits
        .sidebar_header
        .push(project, crate::app::hits::SidebarHeaderHit::Project);
    draw_tree_tools(app, frame);
}

/// 侧栏第二行左边的上下文栏：现在在哪个项目。
///
/// 项目按钮两个视图（文件、搜索）都一样，切换视图时不动：首字母徽章、项目名和下拉箭头，
/// 点了弹项目菜单（最近的目录、打开目录、关闭目录）。
pub(in crate::view) struct ContextBar {
    /// 项目名；没有打开目录时是「未打开目录」。
    project: String,
    /// 打开了目录（可以绘制徽章，名称用正文色）。
    opened: bool,
    /// 项目按钮的左边。
    left: f32,
    /// 项目名完整显示时的文字宽度。
    project_w: f32,
}

impl ContextBar {
    /// 读出当前的项目名，并量出完整显示时的文字宽度。
    pub(in crate::view) fn new(app: &App, frame: &mut Frame<'_>) -> Self {
        let opened = app.editor.workspace.is_some();
        let project = app
            .project_name()
            .unwrap_or_else(|| t!("workspace-sidebar-no-folder").to_owned());
        let project_w = frame.measure(FontKind::Ui, app.fonts.ui, &project);
        ContextBar {
            project,
            opened,
            left: app.layout.sidebar_header.x + 8.0,
            project_w,
        }
    }

    /// 项目名文字相对项目按钮左边的偏移：打开了目录时让出徽章（徽章一直在，名字放不下时
    /// 截名字，不省徽章），否则留 6。
    fn name_offset(&self) -> f32 {
        if self.opened { BADGE_ROOM } else { 6.0 }
    }

    /// 项目按钮完整显示时的宽度。
    pub(in crate::view) fn project_full(&self) -> f32 {
        self.name_offset() + self.project_w + 18.0
    }
}

/// 在第二行左边绘制上下文栏（[`ContextBar`]），右边不超过 `right`；返回项目按钮的命中矩形。
pub(in crate::view::workspace) fn draw_context_bar(
    app: &App,
    frame: &mut Frame<'_>,
    bar: &ContextBar,
    right: f32,
) -> Rect {
    let p = &app.palette;
    let header = app.layout.sidebar_header;
    let clip = header.intersect(app.layout.sidebar);
    let room = (right - 4.0 - bar.left).max(0.0);
    // 留 0.5 的余量：刚好放得下时，浮点运算的误差不应该让名字被截短。
    let fits = bar.project_full() <= room + 0.5;
    let project_w = if fits { bar.project_full() } else { room };
    let name_x = bar.left + bar.name_offset();

    // 项目：徽章一直在；名称太长时从末尾截短，其后是下拉箭头。
    let badge_rect = Rect::new(
        bar.left + 6.0,
        header.y + (header.h - 20.0) / 2.0,
        20.0,
        20.0,
    );
    let name_max = if fits {
        f32::INFINITY
    } else {
        (bar.left + project_w - 18.0 - name_x).max(0.0)
    };
    let name = truncate_end(frame, &bar.project, app.fonts.ui, name_max);
    let name_end = name_x + frame.measure(FontKind::Ui, app.fonts.ui, &name);
    let hit = Rect::new(
        bar.left,
        header.y + (header.h - BUTTON_SMALL) / 2.0,
        name_end + 18.0 - bar.left,
        BUTTON_SMALL,
    );
    let open = app.overlays.menu_button == Some(MenuButton::Project);
    draw_button(
        frame,
        p,
        hit,
        clip,
        ButtonState {
            hovered: app.shell_hovered(hit, clip),
            active: open,
        },
    );
    if bar.opened {
        draw_badge(app, frame, badge_rect, &bar.project, clip);
    }
    let color = if bar.opened { p.text } else { p.text_muted };
    let x = ui_text(frame, app, name_x, header, &name, color, clip);
    let arrow = (x + 9.0, icon_center_y(app, header, app.fonts.ui));
    icons::chevron(frame, arrow, 6.5, Direction::Down, p.text_muted, clip);
    hit.intersect(clip)
}

/// 绘制项目名前面的徽章：圆角方块内是 [`crate::theme::ProjectBadge::initials`]；窗口中有附加的
/// 目录时是一组目录的图标。
fn draw_badge(app: &App, frame: &mut Frame<'_>, rect: Rect, project: &str, header: Rect) {
    let color = app
        .editor
        .root()
        .map_or(0, |root| app.state.badge_color(root));
    let badge = app.palette.project_badge(project, color);
    frame.rect_clipped(rect, badge.background, 6.0, header);

    let group = (app.editor.workspace.as_ref()).is_some_and(|ws| !ws.extra_folders().is_empty());
    if group {
        // 图标 15×12，在徽章中居中。
        let at = (
            (rect.x + (rect.w - 15.0) / 2.0).round(),
            (rect.y + (rect.h - 12.0) / 2.0).round(),
        );
        icons::folders(frame, at, badge.text, header);
    } else {
        let w = frame.measure(FontKind::Ui, app.fonts.initials, &badge.initials);
        caps_label(
            frame,
            app,
            app.fonts.initials,
            (rect.x + (rect.w - w) / 2.0, rect),
            &badge.initials,
            badge.text,
            header,
        );
    }
}

/// 绘制项目名右侧的文件树工具栏：新建文件、新建目录、刷新、全部折叠、定位当前文件；
/// 放不下的按钮收进「⋯」按钮。
///
/// 按收起动画的进度排布（`folding_tools`）：收起的按钮滑进「⋯」并淡出，展开时反过来；
/// 动画途中压到项目名上的部分不绘制。
fn draw_tree_tools(app: &App, frame: &mut Frame<'_>) {
    let p = &app.palette;
    let header = app.layout.sidebar_header;
    let left = app.hits.project_rect().right() + BUTTON_GAP;
    let clip = Rect::new(left, header.y, (header.right() - left).max(0.0), header.h);
    let (shown, more_shown) = app.motion.tool_fold.eased();
    let (tools, more) = folding_tools(header, &shown, more_shown);

    for (button, tool, shown) in tools {
        let kept = app
            .hits
            .sidebar_header
            .rect_of(&crate::app::hits::SidebarHeaderHit::Tool(tool))
            .is_some();
        let hovered = kept && app.shell_hovered(button, clip);
        let color = if hovered { p.text } else { p.text_muted };
        // 透明度比位置变化得快：滑到「⋯」上时已经接近透明，几个图标叠在一起也不会混成一片。
        frame.with_opacity(shown * shown, |frame| {
            draw_button(frame, p, button, clip, ButtonState::hover(hovered));
            draw_tree_tool_icon(frame, tool, center(button), color, button.intersect(clip));
        });
    }

    if let Some(more) = more {
        // 菜单打开时按钮显示为按下状态。
        let open = app.overlays.menu_button == Some(MenuButton::TreeMore);
        let hovered = app
            .hits
            .sidebar_header
            .rect_of(&crate::app::hits::SidebarHeaderHit::More)
            .is_some()
            && app.shell_hovered(more, clip);
        let color = if hovered || open {
            p.text
        } else {
            p.text_muted
        };
        frame.with_opacity(more_shown * more_shown, |frame| {
            draw_button(
                frame,
                p,
                more,
                clip,
                ButtonState {
                    hovered,
                    active: open,
                },
            );
            icons::more(frame, center(more), color, more.intersect(clip));
        });
    }
}

/// 绘制工具 `tool` 的图标，中心在 `center`，裁剪到 `clip`。
fn draw_tree_tool_icon(
    frame: &mut Frame<'_>,
    tool: TreeTool,
    center: (f32, f32),
    color: Color,
    clip: Rect,
) {
    match tool {
        TreeTool::NewFile => icons::add_file(frame, center, color, clip),
        TreeTool::NewFolder => icons::add_folder(frame, center, color, clip),
        TreeTool::Refresh => icons::refresh(frame, center, color, clip),
        TreeTool::CollapseAll => icons::collapse_all(frame, center, color, clip),
        TreeTool::Locate => icons::locate(frame, center, color, clip),
    }
}
