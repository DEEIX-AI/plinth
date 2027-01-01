//! 文档右上角浮动操作按钮（`⋮`）与二级导航条绘制。

use super::*;
use crate::app::workspace::doc_chrome::DocActionButton;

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
    let clip = capsule.intersect(app.layout.window);
    let any_hovered = rects.iter().any(|&(rect, _)| app.shell_hovered(rect, clip));
    let base_dim = if app.focus_chrome_dimmed() { 0.18 } else { 1.0 };
    let pane_dim = if front || any_hovered { 1.0 } else { 0.72 };

    frame.with_opacity(base_dim * pane_dim, |frame| {
        for (rect, button) in rects {
            let hovered = app.shell_hovered(rect, clip);
            let active = front
                && button == DocActionButton::More
                && app.overlays.menu_button == Some(MenuButton::DocMore);
            draw_button(frame, p, rect, clip, ButtonState { hovered, active });
            let color = if active || hovered {
                p.text
            } else {
                p.chrome_icon()
            };
            let icon = match button {
                DocActionButton::More => icons::UiIcon::Ellipsis,
            };
            icons::with_emphasized(active, || {
                icons::ui(frame, icon, center(rect), 14.5, color, clip);
            });
            if front
                && button == DocActionButton::More
                && app.layout.app_menu_button.w <= 0.0
                && app.update_in_menu()
            {
                super::sidebar::draw_update_dot(frame, rect, p);
            }
        }
    });
}

/// Hits produced when drawing the secondary view header bar.
pub(in crate::view) struct ViewHeaderHits {
    pub(in crate::view) top_bar: plinth_cpui::HitMap<crate::app::hits::TopBarHit>,
    pub(in crate::view) crumbs: plinth_cpui::HitMap<usize>,
}

/// 绘制编辑区上方的 二级导航条（`←` `→` · 相对路径面包屑 · `⋯`）。
pub(in crate::view) fn draw_view_header(
    app: &App,
    frame: &mut Frame<'_>,
    front: bool,
) -> Option<ViewHeaderHits> {
    let vh = app.layout.view_header;
    if vh.w <= 0.0 || vh.h <= 0.0 {
        return None;
    }
    let p = &app.palette;
    let dim = if app.focus_chrome_dimmed() { 0.18 } else { 1.0 };

    let mut hist_hits = plinth_cpui::HitMap::new();
    let mut crumb_hits = plinth_cpui::HitMap::new();
    frame.with_opacity(dim, |frame| {
        if app.layout.title_menu.height == 0.0 {
            hist_hits = super::top_bar::draw_history_buttons(app, frame, vh, vh.x + 12.0, front);
        }

        let actions_left = if app.layout.doc_actions.w > 0.0 {
            app.layout.doc_actions.x - 10.0
        } else {
            vh.right() - 12.0
        };
        let crumb_x = vh.x
            + if app.layout.title_menu.height > 0.0 {
                12.0
            } else {
                70.0
            };
        let row = Rect::new(crumb_x, vh.y, (actions_left - crumb_x).max(0.0), vh.h);
        if row.w > 24.0 {
            let segments = super::top_bar::writing_breadcrumb_items(app);
            let last_color = if front { p.text_muted } else { p.text_dim };
            super::top_bar::draw_nav_breadcrumbs(
                app,
                frame,
                row,
                &segments,
                super::top_bar::BreadcrumbStyle {
                    sep_w: 16.0,
                    last_color,
                    other_color: p.text_dim,
                    show_dirty: front,
                },
                &mut crumb_hits,
            );
        }
    });

    if app.layout.view_header.h > 0.0 && app.layout.doc_actions.y >= app.layout.view_header.y {
        draw_doc_actions_for_pane(app, frame, front);
    }

    front.then_some(ViewHeaderHits {
        top_bar: hist_hits,
        crumbs: crumb_hits,
    })
}
