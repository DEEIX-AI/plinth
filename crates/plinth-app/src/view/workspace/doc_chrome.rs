//! 文档右上角浮动操作按钮（`⋮`）与二级导航条绘制。

use super::*;
use crate::app::workspace::doc_chrome::DocActionButton;

/// 绘制文档正文左上/右上的浮动目录开关按钮（展开左侧或右侧页内目录）。
pub(in crate::view) fn draw_doc_outline_toggle(app: &App, frame: &mut Frame<'_>) {
    let rect = app.layout.doc_outline_toggle;
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let p = &app.palette;
    let clip = rect.intersect(app.layout.window);
    let hovered = app.pointer.hover == Hover::DocAction(DocActionButton::Outline);
    draw_button(frame, p, rect, clip, hovered, false);
    let color = if hovered { p.text } else { p.chrome_icon() };
    let (cx, cy) = center(rect);
    let outline_right = app.config.ui_outline_side == Some(plinth_config::OutlineSide::Right);
    let left = cx - 6.5;
    let right = cx + 6.5;
    let bars = [(cy - 4.0, 13.0), (cy, 9.0), (cy + 4.0, 11.0)];
    let strokes = bars.map(|(y, len)| {
        if outline_right {
            plinth_render::Stroke::Line(right - len, y, right, y)
        } else {
            plinth_render::Stroke::Line(left, y, left + len, y)
        }
    });
    frame.stroke(&strokes, 1.4, color, clip);
}

/// 绘制右上角平坦式文档操作按钮（`⋮`）。
pub(in crate::view) fn draw_doc_actions(app: &App, frame: &mut Frame<'_>) {
    draw_doc_actions_for_pane(app, frame, true);
}

fn draw_doc_actions_for_pane(app: &App, frame: &mut Frame<'_>, front: bool) {
    let capsule = app.layout.doc_actions;
    if capsule.w <= 0.0 || capsule.h <= 0.0 {
        return;
    }
    let p = &app.palette;
    let rects = app.doc_action_rects();
    let any_hovered = rects
        .iter()
        .any(|&(_, button)| app.pointer.hover == Hover::DocAction(button));
    let base_dim = if app.focus_chrome_dimmed() { 0.18 } else { 1.0 };
    let pane_dim = if front || any_hovered { 1.0 } else { 0.72 };
    let clip = capsule.intersect(app.layout.window);

    frame.with_opacity(base_dim * pane_dim, |frame| {
        for (rect, button) in rects {
            let hovered = app.pointer.hover == Hover::DocAction(button);
            let active = front && app.overlays.menu_button == Some(MenuButton::DocMore);
            draw_button(frame, p, rect, clip, hovered, active);
            let color = if active || hovered {
                p.text
            } else {
                p.chrome_icon()
            };
            let icon = match button {
                DocActionButton::Outline => icons::LucideIcon::List,
                DocActionButton::More => icons::LucideIcon::Ellipsis,
            };
            icons::lucide(frame, icon, center(rect), 14.5, color, clip);
        }
    });
}

/// 绘制编辑区上方的 Obsidian 风格二级导航条（`←` `→` · 相对路径面包屑 · `⋯`）。
pub(in crate::view) fn draw_view_header(app: &mut App, frame: &mut Frame<'_>, front: bool) {
    let vh = app.layout.view_header;
    if vh.w <= 0.0 || vh.h <= 0.0 {
        return;
    }
    let p = &{ app.palette };
    let dim = if app.focus_chrome_dimmed() { 0.18 } else { 1.0 };

    let mut crumb_hits = Vec::new();
    frame.with_opacity(dim, |frame| {
        super::top_bar::draw_history_buttons(app, frame, vh, vh.x + 12.0, front);

        let actions_left = if app.layout.doc_actions.w > 0.0 {
            app.layout.doc_actions.x - 10.0
        } else {
            vh.right() - 12.0
        };
        let crumb_x = vh.x + 70.0;
        let row = Rect::new(crumb_x, vh.y, (actions_left - crumb_x).max(0.0), vh.h);
        if row.w > 24.0 {
            let segments = super::top_bar::writing_breadcrumb_items(app);
            let last_color = if front { p.text_muted } else { p.text_dim };
            super::top_bar::draw_nav_breadcrumbs(
                app,
                frame,
                row,
                &segments,
                16.0,
                last_color,
                p.text_dim,
                front,
                &mut crumb_hits,
            );
        }
    });
    if front {
        app.hits.crumbs = crumb_hits;
    }

    if app.layout.view_header.h > 0.0 && app.layout.doc_actions.y >= app.layout.view_header.y {
        draw_doc_actions_for_pane(app, frame, front);
    }
}
