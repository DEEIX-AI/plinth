//! 在同一张文档上展开侧栏和标签，复用编辑区连体标签的边缘绘制。
use super::*;
use crate::icons::UiIcon;
use plinth_config::{LayoutPreset, TabBarMode, TabStyle};

pub(super) fn tabs(app: &App, frame: &mut Frame<'_>, area: Rect, m: &Moment) {
    let second = m.slide(1) - m.slide(2);
    let tabs = if app.effective_tab_bar_mode() == TabBarMode::Always {
        1.0
    } else {
        second
    };
    window(app, frame, area, 0.0, tabs, second, 0.0);
}

pub(super) fn layout(app: &App, frame: &mut Frame<'_>, area: Rect, m: &Moment) {
    let t = m.slide(1);
    let (sidebar, workbench) = match app.effective_layout_preset() {
        LayoutPreset::Minimal => (1.0 - t, 0.0),
        LayoutPreset::Document => (t, 0.0),
        LayoutPreset::Workbench => (1.0, t),
    };
    window(app, frame, area, sidebar, workbench, 0.0, workbench);
}

pub(super) fn window(
    app: &App,
    frame: &mut Frame<'_>,
    r: Rect,
    sidebar: f32,
    tabs: f32,
    second: f32,
    status: f32,
) {
    let p = &app.palette;
    frame.rounded(r, p.secondary_bg(), p.tab_radius);
    let left = (r.w * 0.32 * sidebar).round();
    if left > 0.0 {
        let pane = Rect::new(r.x, r.y, left, r.h);
        frame.within(pane, |frame| {
            for (i, name) in [
                t!("settings-demo-tree-root"),
                t!("settings-demo-tree-note"),
                t!("settings-demo-tree-map"),
            ]
            .into_iter()
            .enumerate()
            {
                let y = r.y + 6.0 + i as f32 * 26.0;
                let row = Rect::new(r.x + 4.0, y, r.w * 0.32 - 8.0, 24.0);
                if i == 1 {
                    frame.rounded(row, p.accent.alpha(0.12), p.selection_radius);
                }
                let icon = if i == 0 {
                    UiIcon::FolderOpen
                } else {
                    UiIcon::FileText
                };
                icons::ui(
                    frame,
                    icon,
                    (row.x + 10.0, center(row).1),
                    12.0,
                    p.text_muted,
                    row,
                );
                label(
                    frame,
                    app,
                    app.fonts.ui_small,
                    (row.x + 20.0, row),
                    name,
                    p.text,
                    row,
                );
            }
        });
        frame.rect_clipped(
            Rect::new(pane.right() - 1.0, pane.y, 1.0, pane.h),
            p.chrome_border(),
            0.0,
            r,
        );
    }
    let bar = Rect::new(r.x + left, r.y, r.w - left, 33.0);
    let body = Rect::new(bar.x, bar.bottom(), bar.w, r.h - bar.h);
    frame.rect_corners(body, p.editor_bg, [0.0, 0.0, 8.0, 8.0 * (1.0 - sidebar)], r);
    if tabs < 1.0 {
        frame.with_opacity(1.0 - tabs, |frame| {
            let end = label(
                frame,
                app,
                app.fonts.ui_small,
                (bar.x + 12.0, bar),
                t!("settings-demo-tree-root"),
                p.text_muted,
                bar,
            );
            icons::chevron(
                frame,
                (end + 10.0, center(bar).1),
                6.0,
                Direction::Right,
                p.text_dim,
                bar,
            );
            label(
                frame,
                app,
                app.fonts.ui_small,
                (end + 20.0, bar),
                t!("settings-demo-tree-note"),
                p.text,
                bar,
            );
        });
    }
    if tabs > 0.0 {
        frame.with_opacity(tabs, |frame| {
            let w = (bar.w * 0.42).min(106.0);
            let pill = app.effective_tab_style() == TabStyle::Pill;
            for (i, name) in [t!("settings-demo-tree-note"), t!("settings-demo-tree-map")]
                .into_iter()
                .enumerate()
            {
                let active = i == usize::from(second >= 0.5);
                let x = bar.x + 7.0 + i as f32 * (w + 5.0 + (1.0 - second) * 10.0);
                let tab = Rect::new(x, bar.y + 5.0, w, if pill { 23.0 } else { 28.0 });
                frame.with_opacity(if i == 0 { 1.0 } else { second }, |frame| {
                    if active {
                        if pill {
                            frame.rounded(tab, p.editor_bg, p.control_radius);
                        } else {
                            crate::view::workspace::top_bar::draw_connected_tab_fill(
                                frame,
                                tab,
                                p.editor_bg,
                                p.chrome_border(),
                                bar,
                                bar,
                                p.tab_radius,
                            );
                        }
                    }
                    let ink = if active { p.text } else { p.text_muted };
                    label(
                        frame,
                        app,
                        app.fonts.ui_small,
                        (tab.x + 9.0, tab),
                        name,
                        ink,
                        tab,
                    );
                    if active {
                        icons::ui(
                            frame,
                            UiIcon::X,
                            (tab.right() - 11.0, center(tab).1),
                            10.0,
                            p.text_muted,
                            tab,
                        );
                    }
                });
            }
        });
    }
    let title = Rect::new(body.x + 14.0, body.y + 8.0, body.w - 28.0, 25.0);
    for (name, line, alpha) in [
        (
            t!("settings-demo-tree-note"),
            t!("settings-demo-shore-line"),
            1.0 - second,
        ),
        (
            t!("settings-demo-tree-map"),
            t!("settings-demo-tower-line"),
            second,
        ),
    ] {
        if alpha > 0.0 {
            frame.with_opacity(alpha, |frame| {
                widgets::label_bold(
                    frame,
                    app,
                    app.fonts.ui + 1.0,
                    (title.x, title),
                    name,
                    p.text,
                    title,
                );
                let text = Rect::new(title.x, title.bottom(), title.w, 23.0);
                label(
                    frame,
                    app,
                    app.fonts.ui_small,
                    (text.x, text),
                    line,
                    p.text_muted,
                    text,
                );
            });
        }
    }
    if status > 0.0 {
        let chip = Rect::new(body.right() - 98.0, body.bottom() - 29.0, 89.0, 21.0);
        frame.with_opacity(status, |frame| {
            frame.rounded(chip, p.text.alpha(0.06), 10.5);
            label(
                frame,
                app,
                10.0,
                (chip.x + 10.0, chip),
                "1 : 1    UTF-8",
                p.text_muted,
                chip,
            );
        });
    }
    frame.stroke_rounded(
        r,
        p.tab_radius,
        StrokeStyle::new(1.0),
        widgets::card_border(p),
        r,
    );
}
