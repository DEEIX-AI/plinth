use super::*;
use crate::app::workspace::right_sidebar::tools::{Action, Tool};
use icons::UiIcon;
use plinth_i18n::t;

pub(in crate::view) fn title(tool: Tool) -> String {
    match tool {
        Tool::Outline => t!("workspace-outline-title"),
        Tool::Incoming => t!("sidebar-tools-incoming"),
        Tool::Outgoing => t!("sidebar-tools-outgoing"),
        Tool::Tags => t!("sidebar-tools-tags"),
        Tool::Keys => t!("sidebar-tools-keys"),
        Tool::Properties => t!("sidebar-tools-properties"),
        Tool::Plugins => t!("sidebar-tools-plugins"),
    }
    .to_string()
}

pub(super) fn tabs(app: &App, frame: &mut Frame<'_>, body: Rect, hits: &mut PanelHits) -> Rect {
    let tabs = [
        (Tool::Outline, UiIcon::ListTree),
        (Tool::Incoming, UiIcon::Link),
        (Tool::Outgoing, UiIcon::ExternalLink),
        (Tool::Tags, UiIcon::Hash),
        (Tool::Keys, UiIcon::Database),
        (Tool::Properties, UiIcon::Info),
        (Tool::Plugins, UiIcon::Puzzle),
    ];
    let count = if app.plugin_panels().is_empty() { 6 } else { 7 };
    let toggle = app.layout.right_sidebar_button;
    let available = toggle.x.min(body.right()) - body.x - 16.;
    // 窄窗浮层和系统窗口按钮占位过宽时，工具留在面板内部。
    let inline = !app.panels.right_sidebar.peek && toggle.w > 0. && available >= count as f32 * 22.;
    let (y, space, clip) = if inline {
        (
            toggle.y + (toggle.h - 28.) * 0.5,
            available,
            app.layout.right_sidebar,
        )
    } else {
        (body.y, body.w - 16., body)
    };
    let width = (space / count as f32).min(32.);
    let clip = clip.intersect(app.layout.window);
    for (i, &(tool, icon)) in tabs[..count].iter().enumerate() {
        let r = Rect::new(body.x + 8. + i as f32 * width, y, width, 28.).inset(1., 1.);
        let active = app.sidebar_tool() == tool;
        let hovered = app.shell_hovered(r, clip);
        draw_button(
            frame,
            &app.palette,
            r,
            clip,
            ButtonState { active, hovered },
        );
        icons::ui(
            frame,
            icon,
            center(r),
            15.,
            if active || hovered {
                app.palette.text
            } else {
                app.palette.chrome_icon()
            },
            clip,
        );
        hits.rows.push(r.intersect(clip), PanelHit::Tool(tool));
    }
    if inline {
        body
    } else {
        Rect::new(body.x, body.y + 34., body.w, (body.h - 34.).max(0.))
    }
}

pub(super) fn list(
    app: &App,
    frame: &mut Frame<'_>,
    body: Rect,
    hits: &mut PanelHits,
) -> Option<f32> {
    let panel = &app.panels.right_sidebar;
    let tools = &panel.tools;
    let p = &app.palette;
    let tool = app.sidebar_tool();
    let head = Rect::new(body.x + 14., body.y, body.w - 28., 26.);
    let mut name = title(tool);
    if !tools.rows.is_empty() && tool != Tool::Properties {
        name.push_str(&format!("   {}", tools.rows.len()));
    }
    label(
        frame,
        app,
        app.fonts.ui_small,
        (head.x, head),
        &name,
        p.text_muted,
        body,
    );
    let mut edge = head.right();
    for (hit, icon, on, show) in [
        (
            PanelHit::Tree,
            UiIcon::FolderTree,
            tools.tree,
            tool == Tool::Tags,
        ),
        (
            PanelHit::Sort,
            UiIcon::ArrowUpNarrowWide,
            tools.alphabetical,
            tool == Tool::Keys || (tool == Tool::Tags && !tools.tree),
        ),
    ] {
        if !show {
            continue;
        }
        edge -= 26.;
        let r = Rect::new(edge, head.y, 24., 24.);
        draw_button(
            frame,
            p,
            r,
            body,
            ButtonState {
                active: on,
                hovered: app.shell_hovered(r, body),
            },
        );
        icons::ui(frame, icon, center(r), 14., p.chrome_icon(), body);
        hits.rows.push(r.intersect(body), hit);
    }
    let clip = Rect::new(
        body.x + 7.,
        head.bottom() + 2.,
        body.w - 14.,
        (body.bottom() - head.bottom() - 2.).max(0.),
    )
    .intersect(app.layout.window);
    if clip.h <= 0. {
        return None;
    }
    let h = (app.fonts.ui + 14.).max(27.);
    if tools.rows.is_empty() {
        let r = Rect::new(head.x, clip.y, head.w, h);
        let text = ellipsize(frame, &tools.message, app.fonts.ui, head.w);
        label(
            frame,
            app,
            app.fonts.ui,
            (r.x, r),
            &text,
            p.text_muted,
            clip,
        );
    }
    hits.max_scroll = (h * tools.visible.len() as f32 - clip.h).max(0.);
    let mut scroll = panel.plugin.scroll.clamp(0., hits.max_scroll);
    let selected = tools.selected.filter(|_| app.focus == Focus::RightSidebar);
    if panel.plugin.reveal
        && let Some(i) = selected
    {
        let y = i as f32 * h;
        scroll = scroll.min(y).max(y + h - clip.h).clamp(0., hits.max_scroll);
    }
    let active = if tool == Tool::Outline {
        app.outline_current()
    } else {
        None
    };
    let first = (scroll / h).floor() as usize;
    for (position, &i) in tools
        .visible
        .iter()
        .enumerate()
        .skip(first)
        .take((clip.h / h).ceil() as usize + 1)
    {
        let item = &tools.rows[i];
        let r = Rect::new(clip.x, clip.y + position as f32 * h - scroll, clip.w, h);
        let hit = r.intersect(clip);
        if hit.h <= 0. {
            continue;
        }
        let enabled = !matches!(item.action, Action::ReadOnly);
        let action = if enabled {
            Some(PanelHit::Item(i))
        } else if tools.parent(i) {
            Some(PanelHit::Fold(i))
        } else {
            None
        };
        let hovered = action.is_some() && app.shell_hovered(r, clip);
        if selected == Some(position) && hit.h >= r.h - 0.1 {
            hits.keyboard = action;
        }
        if hovered || selected == Some(position) || (selected.is_none() && active == Some(i)) {
            frame.rect_clipped(r.inset(0., 1.), p.chrome_border(), 5., clip);
        }
        let mut x = r.x + 8. + item.depth.min(5) as f32 * 11.;
        let disclosure = Rect::new(x - 4., r.y, 17., r.h);
        if tool == Tool::Outline || (tool == Tool::Tags && tools.tree) {
            x += 15.;
        }
        let right = r.right() - 8.;
        let mut end = right;
        if !item.detail.is_empty() {
            let size = app.fonts.ui_small;
            let detail = ellipsize(frame, &item.detail, size, (right - x) * 0.5);
            let w = frame.measure(FontKind::Ui, size, &detail);
            label(
                frame,
                app,
                size,
                (right - w, r),
                &detail,
                p.text_muted,
                clip,
            );
            end -= w + 10.;
        }
        let name = ellipsize(frame, &item.name, app.fonts.ui, (end - x).max(0.));
        label(
            frame,
            app,
            app.fonts.ui,
            (x, r),
            &name,
            if matches!(item.action, Action::Add) {
                p.accent
            } else {
                p.text
            },
            clip,
        );
        if let Some(action) = action {
            hits.rows.push(hit, action);
        }
        if tools.parent(i) {
            let direction = if tools.folded.contains(&i) {
                icons::Direction::Right
            } else {
                icons::Direction::Down
            };
            icons::chevron(frame, center(disclosure), 8., direction, p.text_muted, clip);
            if enabled {
                hits.rows
                    .push(disclosure.intersect(clip), PanelHit::Fold(i));
            }
        }
    }
    Some(scroll)
}
