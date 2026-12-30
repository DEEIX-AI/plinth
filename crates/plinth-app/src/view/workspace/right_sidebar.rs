//! 右侧边栏的顶栏开关、背景与原生插件面板。
pub(in crate::view) mod tools;
use super::*;
use crate::app::{
    Focus,
    hits::{PanelHit, PanelHits},
    workspace::right_sidebar::RightPanel,
};
use crate::extensions::PluginPanel;
use crate::ui::{ScrollMetrics, ScrollViewport};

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
    icons::with_emphasized(open || sheet_open, || {
        icons::right_sidebar(frame, center(button), open || sheet_open, color, button);
    });
}

/// 绘制只读取窗口状态。调用方在本帧结束前保存命中区域和实际滚动位置。
pub(in crate::view) fn draw_right_sidebar(
    app: &App,
    frame: &mut Frame<'_>,
    hits: &mut PanelHits,
) -> Option<f32> {
    let s = app.layout.right_sidebar;
    if s.w <= 0.0 || s.h <= 0.0 || s.x >= app.layout.window.right() {
        return None;
    }
    if !app.panels.right_sidebar.peek {
        let scroll = if workspace_glass(app) {
            frame.with_translucent(|frame| draw_contents(app, frame, hits, false))
        } else {
            draw_contents(app, frame, hits, false)
        };
        // 收起动画仍绘制内容，但隐藏的控件不再接收点击。
        if !app.right_sidebar_open() {
            hits.clear();
        }
        return scroll;
    }
    if app.right_sidebar_open() {
        return None;
    }
    if app.writing_workspace() {
        draw_writing_peek_surface(app, frame, s);
        let scroll = frame.within(s, |frame| draw_contents(app, frame, hits, true));
        draw_writing_peek_border(app, frame, s);
        scroll
    } else {
        let covered = frame.covered(s, 0.0);
        frame.shadow(s, 0.0, 16.0, 0.0, app.palette.shadow, Some(covered));
        frame.rect(s, app.palette.sidebar_bg);
        let scroll = draw_contents(app, frame, hits, true);
        frame.rect(Rect::new(s.x, s.y, 1.0, s.h), app.palette.chrome_border());
        draw_right_sidebar_button(app, frame);
        scroll
    }
}

fn draw_contents(
    app: &App,
    frame: &mut Frame<'_>,
    hits: &mut PanelHits,
    floating: bool,
) -> Option<f32> {
    let sidebar = app.layout.right_sidebar;
    let p = &app.palette;
    let side_bg = workspace_sidebar_bg(app);
    let translucent = workspace_glass(app) && !floating;
    if !floating && !translucent && app.layout.card.w <= 0.0 {
        frame.rect(sidebar, side_bg);
    }
    if !floating && (app.layout.card.w <= 0.0 || app.layout.card_radius <= 0.25) {
        frame.rect(
            Rect::new(sidebar.x, sidebar.y, 1.0, sidebar.h),
            p.chrome_border(),
        );
    }
    let top = if floating {
        sidebar.y + 8.
    } else {
        (app.sidebar_heading_center() - tools::HEADING_HEIGHT * 0.5)
            .max(app.layout.right_sidebar_button.bottom() + 4.)
    };
    // 展开动画沿用完整宽度，防止文字逐帧重新换行。停靠后让出正文所需的最小宽度。
    let width = if app.layout.right_splitter.w > 0. {
        sidebar.intersect(app.layout.window).w
    } else {
        sidebar.w
    };
    let body = Rect::new(sidebar.x, top, width, sidebar.bottom() - top - 8.);
    if body.w < 80. || body.h <= 40. {
        return None;
    }
    let body = tools::tabs(app, frame, body, hits);
    match app.active_right_panel() {
        Some(RightPanel::Plugin { .. }) => draw_plugin_panel(app, frame, body, hits),
        _ => tools::list(app, frame, body, hits),
    }
}

fn draw_plugin_panel(
    app: &App,
    frame: &mut Frame<'_>,
    body: Rect,
    hits: &mut PanelHits,
) -> Option<f32> {
    let panel = app.active_plugin_panel()?;
    let panels = app.plugin_panels();
    let state = &app.panels.right_sidebar.plugin;
    let p = &app.palette;
    let header = Rect::new(body.x + 10., body.y, body.w - 20., BUTTON + 2.);
    if panels.len() > 1 {
        hits.rows
            .push(header.intersect(app.layout.window), PanelHit::Selector);
    }
    draw_title(app, frame, header, panel, panels.len() > 1);

    let top = header.bottom() + 4.;
    let clip = Rect::new(body.x, top, body.w, body.bottom() - top);
    let menu = state.menu;
    let target = if !menu && app.can_insert_plugin_template() {
        app.plugin_template_target()
    } else {
        None
    };
    let enabled = menu || target.is_some();
    let count = if menu {
        panels.len()
    } else {
        panel.actions.len()
    };
    let row_h = if menu { 44. } else { BUTTON + 10. };
    // 说明随动作一起滚动，避免长说明在矮窗口中挤掉整个列表。
    let lines = if menu {
        Vec::new()
    } else {
        wrap_balanced_text(&panel.description, clip.w - 40., |s| {
            frame.measure(FontKind::Ui, app.fonts.ui_small, s)
        })
    };
    let line_h = (app.fonts.ui_small + 6.).ceil();
    let intro = if lines.is_empty() {
        0.
    } else {
        lines.len() as f32 * line_h + 10.
    };
    if !menu && !panel.groups.is_empty() {
        return draw_grouped_panel_actions(
            app,
            frame,
            GroupedPanelView {
                clip,
                panel,
                state,
                lines: &lines,
                line_h,
                intro,
                row_h,
                enabled,
                target,
            },
            hits,
        );
    }
    let content = intro + count as f32 * row_h;
    let metrics = ScrollMetrics::new(clip.h, content, state.scroll);
    let scroll = if state.reveal && state.selected < count {
        metrics.ensure_visible(intro + state.selected as f32 * row_h, row_h)
    } else {
        metrics.clamp(state.scroll)
    };
    let view = ScrollViewport::new(clip, content, scroll);
    for i in view.visible_rows(line_h, lines.len()) {
        ui_text_small(
            frame,
            app,
            clip.x + 20.,
            view.row(i, line_h),
            lines[i],
            p.text_muted,
            clip,
        );
    }
    let list = view.with_overscroll(intro);
    let mut keyboard = None;
    let viewport = clip.intersect(app.layout.window);
    for i in list.visible_rows(row_h, count) {
        let row = list.row(i, row_h).inset(12., 3.);
        let hit = if menu {
            PanelHit::Panel(i)
        } else {
            PanelHit::Action(i)
        };
        let focused =
            app.focus == Focus::RightSidebar && app.window_active() && state.selected == i;
        if enabled {
            hits.rows.push(row.intersect(viewport), hit);
            if focused && row.y >= viewport.y && row.bottom() <= viewport.bottom() {
                keyboard = Some(hit);
            }
        }
        if !menu {
            frame.rect_clipped(
                row,
                p.tint_neutral(TintTier::Subtle),
                p.control_radius,
                clip,
            );
        }
        let hovered = enabled && app.shell_hovered(row, clip);
        let pressed = hovered
            && app.pointer.armed_press == Some(crate::app::input::ArmedPress::SidebarTool(hit));
        draw_toggle(
            frame,
            p,
            row,
            clip,
            ButtonState {
                hovered,
                active: focused || pressed,
            },
        );
        if menu {
            let choice = &panels[i];
            draw_choice(
                app,
                frame,
                row,
                clip,
                choice,
                choice.plugin_id == panel.plugin_id && choice.id == panel.id,
            );
        } else {
            let color = if enabled { p.text } else { p.text_dim };
            let icon = if enabled { p.text_muted } else { p.text_dim };
            icons::plus(frame, (row.x + 16., center(row).1), 11., icon, clip);
            let title = ellipsize(frame, panel.actions[i].label(), app.fonts.ui, row.w - 40.);
            ui_text(frame, app, row.x + 30., row, &title, color, clip);
        }
    }
    if let Some(thumb) = scrollbar_thumb(clip, scroll, content) {
        hits.scrollbar = Some((clip, content));
        draw_thumb(
            frame,
            p,
            thumb,
            ThumbLook {
                opacity: 0.65,
                heat: 0.,
            },
        );
    } else {
        hits.scrollbar = None;
    }
    hits.keyboard = keyboard;
    hits.max_scroll = metrics.max_offset();
    hits.target = target;
    Some(scroll)
}

struct GroupedPanelView<'a> {
    clip: Rect,
    panel: &'a PluginPanel,
    state: &'a crate::app::workspace::right_sidebar::PluginPanelState,
    lines: &'a [&'a str],
    line_h: f32,
    intro: f32,
    row_h: f32,
    enabled: bool,
    target: Option<crate::app::workspace::templates::PluginTemplateTarget>,
}

fn draw_grouped_panel_actions(
    app: &App,
    frame: &mut Frame<'_>,
    view: GroupedPanelView<'_>,
    hits: &mut PanelHits,
) -> Option<f32> {
    const GROUP_HEADER_H: f32 = 26.0;
    const GROUP_GAP: f32 = 6.0;

    let p = &app.palette;
    let clip = view.clip;
    let panel = view.panel;
    let row_h = view.row_h;
    let mut items: Vec<(f32, f32, Option<usize>)> = Vec::new();
    let mut action_spans: Vec<(f32, f32)> = vec![(0.0, row_h); panel.actions.len()];
    let mut y = view.intro;
    for (i, span) in action_spans
        .iter_mut()
        .enumerate()
        .take(panel.ungrouped_len)
    {
        items.push((y, row_h, Some(i)));
        *span = (y, row_h);
        y += row_h;
    }
    let mut group_headers: Vec<(f32, &crate::extensions::registry::PluginPanelGroup)> =
        Vec::with_capacity(panel.groups.len());
    for group in &panel.groups {
        if y > view.intro {
            y += GROUP_GAP;
        }
        group_headers.push((y, group));
        items.push((y, GROUP_HEADER_H, None));
        y += GROUP_HEADER_H;
        for i in group.range.clone() {
            items.push((y, row_h, Some(i)));
            action_spans[i] = (y, row_h);
            y += row_h;
        }
    }
    let content = y;
    let metrics = ScrollMetrics::new(clip.h, content, view.state.scroll);
    let scroll = if view.state.reveal && view.state.selected < panel.actions.len() {
        let (ay, ah) = action_spans[view.state.selected];
        if view.state.selected == 0 && panel.ungrouped_len == 0 {
            metrics.ensure_visible(0.0, ay + ah)
        } else {
            metrics.ensure_visible(ay, ah)
        }
    } else {
        metrics.clamp(view.state.scroll)
    };
    let intro_view = ScrollViewport::new(clip, content, scroll);
    for i in intro_view.visible_rows(view.line_h, view.lines.len()) {
        ui_text_small(
            frame,
            app,
            clip.x + 20.,
            intro_view.row(i, view.line_h),
            view.lines[i],
            p.text_muted,
            clip,
        );
    }

    let heading_color = plinth_theme::ColorPair::on(
        workspace_sidebar_bg(app),
        Color::hex(0).alpha(0.0),
        p.text_muted,
    )
    .foreground;
    for (gy, group) in group_headers {
        let header = Rect::new(clip.x, clip.y + gy - scroll, clip.w, GROUP_HEADER_H);
        if header.bottom() < clip.y || header.y > clip.bottom() {
            continue;
        }
        let mut text_x = header.x + 14.0;
        if let Some(icon) = group.icon {
            icons::ui(
                frame,
                icon,
                (header.x + 21.0, center(header).1),
                13.0,
                heading_color,
                clip,
            );
            text_x = header.x + 33.0;
        }
        let title = ellipsize(
            frame,
            &group.title,
            app.fonts.ui_small,
            (header.right() - text_x - 14.0).max(0.0),
        );
        ui_text_small(frame, app, text_x, header, &title, heading_color, clip);
    }

    let mut keyboard = None;
    let viewport = clip.intersect(app.layout.window);
    for (ay, ah, idx) in items {
        let Some(i) = idx else {
            continue;
        };
        let row = Rect::new(clip.x, clip.y + ay - scroll, clip.w, ah).inset(12., 3.);
        if row.bottom() < clip.y || row.y > clip.bottom() {
            continue;
        }
        let hit = PanelHit::Action(i);
        let focused = app.focus == Focus::RightSidebar && view.state.selected == i;
        if view.enabled {
            hits.rows.push(row.intersect(viewport), hit);
            if focused && row.y >= viewport.y && row.bottom() <= viewport.bottom() {
                keyboard = Some(hit);
            }
        }
        frame.rect_clipped(
            row,
            p.tint_neutral(TintTier::Subtle),
            p.control_radius,
            clip,
        );
        let hovered = view.enabled && app.shell_hovered(row, clip);
        let pressed = hovered
            && app.pointer.armed_press == Some(crate::app::input::ArmedPress::SidebarTool(hit));
        draw_toggle(
            frame,
            p,
            row,
            clip,
            ButtonState {
                hovered,
                active: focused || pressed,
            },
        );
        let color = if view.enabled { p.text } else { p.text_dim };
        let icon = if view.enabled {
            p.text_muted
        } else {
            p.text_dim
        };
        icons::plus(frame, (row.x + 16., center(row).1), 11., icon, clip);
        let title = ellipsize(frame, panel.actions[i].label(), app.fonts.ui, row.w - 40.);
        ui_text(frame, app, row.x + 30., row, &title, color, clip);
    }
    if let Some(thumb) = scrollbar_thumb(clip, scroll, content) {
        hits.scrollbar = Some((clip, content));
        draw_thumb(
            frame,
            p,
            thumb,
            ThumbLook {
                opacity: 0.65,
                heat: 0.,
            },
        );
    } else {
        hits.scrollbar = None;
    }
    hits.keyboard = keyboard;
    hits.max_scroll = metrics.max_offset();
    hits.target = view.target;
    Some(scroll)
}

fn draw_title(app: &App, frame: &mut Frame<'_>, row: Rect, panel: &PluginPanel, multiple: bool) {
    let p = &app.palette;
    let y = center(row).1;
    if multiple {
        let menu = app.panels.right_sidebar.plugin.menu;
        draw_button(
            frame,
            p,
            row,
            row,
            ButtonState {
                hovered: app.shell_hovered(row, row),
                active: menu,
            },
        );
        let direction = if menu {
            icons::Direction::Up
        } else {
            icons::Direction::Down
        };
        icons::chevron(
            frame,
            (row.right() - 15., y),
            9.,
            direction,
            p.text_muted,
            row,
        );
    }
    icons::ui(
        frame,
        icons::UiIcon::Puzzle,
        (row.x + 17., y),
        16.,
        p.chrome_icon(),
        row,
    );
    let width = row.w - if multiple { 60. } else { 40. };
    let title = ellipsize(frame, &panel.title, app.fonts.ui + 1., width);
    label(
        frame,
        app,
        app.fonts.ui + 1.,
        (row.x + 33., row),
        &title,
        p.text,
        row,
    );
}

fn draw_choice(
    app: &App,
    frame: &mut Frame<'_>,
    row: Rect,
    clip: Rect,
    panel: &PluginPanel,
    active: bool,
) {
    let p = &app.palette;
    let (top, bottom) = location_lines(row);
    let title = ellipsize(frame, &panel.title, app.fonts.ui, row.w - 38.);
    let source = format!("{} · {}", panel.plugin_name, panel.plugin_id);
    let source = ellipsize(frame, &source, app.fonts.ui_small, row.w - 38.);
    ui_text(frame, app, row.x + 10., top, &title, p.text, clip);
    ui_text_small(frame, app, row.x + 10., bottom, &source, p.text_muted, clip);
    if active {
        icons::check(
            frame,
            (row.right() - 16., center(row).1),
            12.,
            p.accent,
            clip,
        );
    }
}
