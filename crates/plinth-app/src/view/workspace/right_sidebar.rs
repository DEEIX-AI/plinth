//! 右侧边栏外壳、单行顶栏分段切换与子面板共享原语（「信息」「大纲」「历史」）。

use plinth_cpui::widgets::Theme;
use plinth_cpui::{HitMap, Node, custom_tinted, hstack, render_with_input, text, vstack};
use plinth_render::{Color, Faux, Frame, Rect, Stroke};

use super::*;
use crate::app::workspace::right_sidebar::{RightPanelId, RightSidebarHit};
use crate::icons::UiIcon;

mod info;
mod outline;

const HEADER_PAD_X: f32 = 10.0;
const SEGMENT_H: f32 = 26.0;
pub(super) const BODY_PAD_X: f32 = 12.0;
pub(super) const BODY_PAD_TOP: f32 = 6.0;
pub(super) const BODY_PAD_BOTTOM: f32 = 14.0;

pub(super) const MEDIUM: Faux = Faux {
    bold: false,
    italic: false,
    weight: Some(500),
};

pub(super) const SEMIBOLD: Faux = Faux {
    bold: false,
    italic: false,
    weight: Some(600),
};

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

/// 绘制右侧边栏外壳（单行顶栏分段切换）及当前激活的面板内容。
pub(in crate::view) fn draw_right_sidebar(app: &mut App, frame: &mut Frame<'_>) {
    let sidebar = app.layout.right_sidebar;
    let header = app.layout.right_sidebar_header;
    let body = app.layout.right_sidebar_body;
    if sidebar.w <= 0.0 || sidebar.h <= 0.0 {
        return;
    }
    let p = app.palette.clone();
    let theme = p.cpui_theme().clone();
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

    let basis = crate::ui::text_basis(app.fonts.ui, app.metrics.ui);
    let mut all_hits = HitMap::new();

    // 顶栏面板分段切换：复用 Plinth 底槽 + 凸起白胶囊分段控件，与左侧栏保持无分割线的通透过渡。
    if header.w > 0.0 && header.h > 0.0 {
        let tab_area = if !floating
            && app.right_sidebar_button_shown()
            && app.layout.right_sidebar_button.w > 0.0
            && app.layout.right_sidebar_button.x > header.x
        {
            Rect::new(
                header.x,
                header.y,
                (app.layout.right_sidebar_button.x - header.x - 4.0).max(0.0),
                header.h,
            )
        } else {
            header
        };
        if tab_area.w > 0.0 {
            let header_input = app.shell_ui_input_in(tab_area);
            let header_node = build_header_node(app, &p, &theme, side_bg);
            let header_hits = frame.within(sidebar, |frame| {
                render_with_input(frame, basis, tab_area, header_node, header_input)
            });
            for (rect, hit) in header_hits.into_entries() {
                all_hits.push(rect, hit);
            }
        }
    }

    // 内容区（交由当前面板自由排版，预留完整 `body` 矩形以适配未来的消息流+输入框）
    if body.w > 0.0 && body.h > 0.0 {
        match app.panels.right_sidebar.active {
            RightPanelId::Info => {
                info::draw_info_panel(app, frame, body, &p, &theme, basis, &mut all_hits);
            }
            RightPanelId::Outline => {
                outline::draw_outline_panel(app, frame, body, &p, basis, &mut all_hits);
            }
            RightPanelId::History => {
                let out = crate::view::inspector::draw_in(app, frame, body, &mut all_hits);
                app.apply_inspector_frame(out);
                let view = app.right_sidebar_viewport();
                if view.metrics().can_scroll() {
                    draw_viewport_scrollbar(app, frame, ScrollArea::RightSidebar, 0, view);
                }
            }
        }
    }

    app.hits.right_sidebar = all_hits;
}

/// 构造 Plinth 风格的单行分段切换条：浅色底槽内当前项凸起为「图标 + 标题」白底胶囊，其余收成紧凑图标。
fn build_header_node<'a>(
    app: &'a App,
    p: &'a Palette,
    theme: &'a Theme,
    side_bg: Color,
) -> Node<'a, RightSidebarHit> {
    let active = app.panels.right_sidebar.active;
    let track_tint = p.sidebar.search.normal.background;
    let track_bg = over(side_bg, track_tint);
    let (raised, edge) = theme.segment_colors(track_bg);
    let hover = p.sidebar.search.hover;
    let radius = theme.row_radius;

    let mut track = hstack()
        .h(SEGMENT_H)
        .p(2.0)
        .gap(2.0)
        .bg(track_tint)
        .rounded(radius + 2.0)
        .items_center()
        .flex_shrink(0.0);

    for &panel in RightPanelId::ALL {
        let is_active = panel == active;
        let icon = panel.icon();
        if is_active {
            let pill = hstack()
                .h_full()
                .px(8.0)
                .gap(5.0)
                .items_center()
                .rounded(radius)
                .bg(raised)
                .border(1.0, edge)
                .flex_shrink(0.0)
                .hit(RightSidebarHit::Tab(panel))
                .child(
                    custom_tinted((13.0, 13.0), p.text, move |f, r, c, color| {
                        draw_panel_tab_icon(f, icon, center(r), true, color, c);
                    })
                    .flex_shrink(0.0),
                )
                .child(
                    text(panel.label())
                        .text_size(app.fonts.ui_small)
                        .color(p.text)
                        .faux(MEDIUM),
                );
            track = track.child(pill);
        } else {
            let icon_btn = hstack()
                .w(24.0)
                .h_full()
                .justify_center()
                .items_center()
                .rounded(radius)
                .flex_shrink(0.0)
                .hit(RightSidebarHit::Tab(panel))
                .hover(move |s| s.colors(hover))
                .child(
                    custom_tinted((13.0, 13.0), p.text_muted, move |f, r, c, color| {
                        draw_panel_tab_icon(f, icon, center(r), false, color, c);
                    })
                    .flex_shrink(0.0),
                );
            track = track.child(icon_btn);
        }
    }

    hstack()
        .w_full()
        .h_full()
        .px(HEADER_PAD_X)
        .items_center()
        .child(track)
}

/// 绘制右侧边栏标签页图标：内置 SVG 图标直接走 `ui_variant`，历史面板绘制逆时针时钟箭头。
fn draw_panel_tab_icon(
    frame: &mut Frame<'_>,
    icon: Option<UiIcon>,
    c: (f32, f32),
    filled: bool,
    color: Color,
    clip: Rect,
) {
    if let Some(icon) = icon {
        icons::ui_variant(frame, icon, c, 13.0, filled, color, clip);
    } else {
        let (x, y) = c;
        let r = 5.4;
        let stroke = if filled { 1.35 } else { 1.2 };
        frame.stroke(
            &[
                Stroke::Arc(
                    x,
                    y,
                    r,
                    -std::f32::consts::PI * 0.96,
                    std::f32::consts::PI * 0.8,
                ),
                Stroke::Line(x - r, y, x - r, y - 3.0),
                Stroke::Line(x - r, y, x - r + 2.8, y),
                Stroke::Line(x, y - 2.9, x, y),
                Stroke::Line(x, y, x + 2.3, y + 1.3),
            ],
            stroke,
            color,
            clip,
        );
    }
}

pub(super) fn draw_empty_state(
    app: &mut App,
    frame: &mut Frame<'_>,
    body: Rect,
    p: &Palette,
    basis: plinth_cpui::TextBasis,
    message: &str,
) {
    let empty: Node<'_, RightSidebarHit> = vstack().w_full().px(BODY_PAD_X + 4.0).py(20.0).child(
        text(message)
            .text_size(app.fonts.ui_small)
            .color(p.text_dim)
            .wrap(),
    );
    let layout = plinth_cpui::layout(frame, basis, (Some(body.w), None), empty);
    app.panels.right_sidebar.content_h = layout.root_size().1;
    drop(layout.paint_with_input(frame, (body.x, body.y), body, app.shell_ui_input_in(body)));
}

pub(super) fn paint_scrollable_body(
    app: &mut App,
    frame: &mut Frame<'_>,
    body: Rect,
    basis: plinth_cpui::TextBasis,
    content: Node<'_, RightSidebarHit>,
    all_hits: &mut HitMap<RightSidebarHit>,
) {
    let laid = plinth_cpui::layout(frame, basis, (Some(body.w), None), content);
    let content_h = laid.root_size().1;
    app.panels.right_sidebar.content_h = content_h;

    let view = app.right_sidebar_viewport();
    app.panels.right_sidebar.scroll = view.metrics().offset;
    let scroll_y = view.visual_offset();
    let input = app.shell_ui_input_in(body);
    let painted = frame.within(body, |frame| {
        laid.paint_with_input(frame, (body.x, body.y - scroll_y), body, input)
    });
    for (rect, hit) in painted.into_entries() {
        let clipped = rect.intersect(body);
        if clipped.w > 0.0 && clipped.h > 0.0 {
            all_hits.push(clipped, hit);
        }
    }

    if view.metrics().can_scroll() {
        draw_viewport_scrollbar(app, frame, ScrollArea::RightSidebar, 0, view);
    }
}

/// 分组小标题：与左侧栏「置顶 / 文档」保持同字号、同字重与同色阶。
pub(super) fn section_heading<'a>(
    title: &'a str,
    size: f32,
    p: &'a Palette,
) -> Node<'a, RightSidebarHit> {
    hstack()
        .w_full()
        .px(4.0)
        .child(text(title).text_size(size).color(p.text_dim).faux(SEMIBOLD))
}

pub(super) fn icon_action_btn(
    icon: UiIcon,
    p: &Palette,
    hover: plinth_theme::ColorPair,
    hit: RightSidebarHit,
) -> Node<'_, RightSidebarHit> {
    custom_tinted((22.0, 22.0), p.text_dim, move |f, r, c, color| {
        icons::ui(f, icon, center(r), 12.5, color, c);
    })
    .rounded(5.0)
    .flex_shrink(0.0)
    .hit(hit)
    .hover(move |s| s.colors(hover))
}
