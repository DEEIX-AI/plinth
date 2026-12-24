//! 只画示例文件树，不登记工作区的菜单、大纲或文件命中区域。
use super::*;
use crate::app::settings::preview::WorkspaceSample;
use crate::icons::UiIcon;
use crate::view::popup_menu;
use plinth_config::TreeMenuStyle;

/// 正文列固定，只有跳转时才垂直滚动。停靠不推移正文。
fn outline(app: &App, frame: &mut Frame<'_>, area: Rect, m: &Moment) {
    let p = &app.palette;
    let open = m.stage(1);
    let dock = m.stage(2);
    let jump = m.slide(4);
    let headings = [
        t!("settings-demo-shore"),
        t!("settings-demo-tides"),
        t!("settings-demo-tower"),
    ];
    let lines = [
        t!("settings-demo-shore-line"),
        t!("settings-demo-tides-line"),
        t!("settings-demo-tower-line"),
    ];
    let gutter = area.w * 0.46;
    let body = Rect::new(
        area.x + gutter + 6.0,
        area.y + 6.0,
        area.w - gutter - 6.0,
        area.h - 12.0,
    );
    for (i, (&title, line)) in headings.iter().zip(lines).enumerate() {
        let top = body.y + 4.0 + i as f32 * 64.0 - jump * 64.0;
        let r = Rect::new(body.x, top, body.w, 24.0);
        let size = if i == 0 {
            app.fonts.ui + 2.0
        } else {
            app.fonts.ui + 0.5
        };
        widgets::label_bold(frame, app, size, (r.x, r), title, p.text, body);
        let r = Rect::new(r.x, top + 24.0, r.w, 23.0);
        label(
            frame,
            app,
            app.fonts.ui_small,
            (r.x, r),
            line,
            p.text_muted,
            body,
        );
    }
    let list = Rect::new(
        area.x - 4.0 - (1.0 - open) * 6.0,
        area.y + 7.0,
        gutter,
        100.0,
    );
    if open < 1.0 {
        for (i, w) in [16.0, 12.0, 12.0].into_iter().enumerate() {
            let r = Rect::new(list.right() - 24.0, list.y + 17.0 + i as f32 * 10.0, w, 2.0);
            let ink = if i == 0 {
                p.text.alpha(0.82)
            } else {
                p.text_dim.alpha(0.42)
            };
            frame.with_opacity(1.0 - open, |frame| frame.rounded(r, ink, 1.0));
        }
    }
    if open <= 0.0 {
        return;
    }
    frame.with_opacity(open, |frame| {
        if dock < 1.0 {
            frame.with_opacity(1.0 - dock, |frame| {
                draw_card(frame, p, list, 9.0, p.popup_bg)
            });
        }
        let pin = Rect::new(list.right() - 24.0, list.y + 5.0, 20.0, 20.0);
        if m.index == 2 {
            frame.rounded(pin, p.accent.alpha(0.16 * (1.0 - dock)), 4.0);
        }
        crate::view::workspace::outline::draw_pin_icon(
            frame,
            p,
            center(pin),
            crate::view::workspace::outline::PinIconState {
                pinned: dock > 0.0,
                hovered: m.index == 2,
            },
            pin,
        );
        for (i, title) in headings.into_iter().enumerate() {
            let row = Rect::new(
                list.x + 4.0,
                list.y + 6.0 + i as f32 * 29.0,
                list.w - 8.0,
                26.0,
            );
            let active = i == if m.index >= 4 { 2 } else { 0 };
            if i == 2 && m.index >= 3 {
                frame.rounded(row, p.accent.alpha(0.1 * m.stage(3) * (1.0 - jump)), 5.0);
            }
            let x = row.x + 6.0 + if i == 0 { 0.0 } else { 10.0 };
            let ink = if active { p.accent } else { p.text_muted };
            label(frame, app, app.fonts.ui_small, (x, row), title, ink, row);
        }
    });
}

pub(super) fn draw(
    app: &App,
    frame: &mut Frame<'_>,
    card: Rect,
    sample: &WorkspaceSample,
    m: &Moment,
) {
    let area = card.inset(18.0, 12.0);
    frame.with_opacity(m.opacity, |frame| match sample {
        WorkspaceSample::Outline => outline(app, frame, area, m),
        WorkspaceSample::Menu => menu(app, frame, area, m),
        WorkspaceSample::Filter {
            visible,
            supported_only,
        } => filter(app, frame, area, m, visible, *supported_only),
        WorkspaceSample::Tabs => window::tabs(app, frame, area, m),
        WorkspaceSample::Layout => window::layout(app, frame, area, m),
    });
}

pub(super) fn file_row(app: &App, frame: &mut Frame<'_>, row: Rect, name: &str, icon: UiIcon) {
    let p = &app.palette;
    let ink = p.text_muted;
    icons::ui(frame, icon, (row.x + 12.0, center(row).1), 15.0, ink, row);
    ui_text(frame, app, row.x + 27.0, row, name, p.text, row);
}

fn filter(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    m: &Moment,
    visible: &[bool; 4],
    supported_only: bool,
) {
    let p = &app.palette;
    let rule = WorkspaceSample::RULE;
    let mode = if supported_only {
        t!("settings-files-visibility-supported")
    } else {
        t!("settings-files-visibility-custom")
    };
    let size = app.fonts.ui_small;
    let w = frame.measure(FontKind::Ui, size, mode) + 12.0;
    let y_offset = if supported_only { 12.0 } else { 0.0 };
    let field = Rect::new(area.x + 1.0, area.y + 2.0 + y_offset, area.w - 2.0, 29.0);
    frame.rounded(field, p.editor_bg, 6.0);
    frame.stroke_rounded(field, 6.0, StrokeStyle::new(1.0), p.accent.alpha(0.6), area);
    let tag = Rect::new(field.right() - w - 5.0, field.y + 4.0, w, 21.0);
    frame.rounded(tag, p.text.alpha(0.055), 4.0);
    label(
        frame,
        app,
        size,
        (tag.x + 6.0, tag),
        mode,
        p.text_muted,
        tag,
    );
    let n = m.index.min(rule.len());
    let x = frame.text(
        FontKind::Mono,
        app.fonts.ui,
        field.x + 10.0,
        ui_baseline(app, field, app.fonts.ui),
        &rule[..n],
        p.text,
        field,
    );
    if n == m.index {
        caret(app, frame, x, center(field).1, 16.0, field);
    }
    let t = m.slide(rule.len() + 1);
    let mut y = field.bottom() + 6.0;
    let count = visible.iter().filter(|&&show| show).count().max(1);
    let row_h = ((area.bottom() - y) / count as f32).clamp(0.0, 28.0);
    for (i, name) in WorkspaceSample::FILES.into_iter().enumerate() {
        if !visible[i] {
            continue;
        }
        let reveal = if name.ends_with(&rule[1..]) {
            1.0 - t
        } else {
            1.0
        };
        let opacity = (reveal * 2.0 - 1.0).max(0.0);
        if opacity > 0.0 {
            let row = Rect::new(area.x + 8.0 * (1.0 - reveal), y, area.w - 8.0, row_h);
            let icon = match i {
                2 => UiIcon::Binary,
                3 => UiIcon::Image,
                _ => UiIcon::FileText,
            };
            frame.with_opacity(opacity, |frame| file_row(app, frame, row, name, icon));
        }
        y += row_h * reveal;
    }
}

/// 从当前风格的菜单中选取一组相邻操作，保留主菜单和子菜单的字号、选中条与箭头。
fn menu(app: &App, frame: &mut Frame<'_>, area: Rect, m: &Moment) {
    let p = &app.palette;
    let note = app.effective_tree_menu_style() == TreeMenuStyle::NoteFirst;
    let show = m.stage(1);
    let selected = Rect::new(area.x, area.y + 2.0, area.w, 26.0);
    frame.rounded(selected, p.accent.alpha(0.12 * show), 5.0);
    file_row(
        app,
        frame,
        selected,
        t!("settings-demo-shore"),
        UiIcon::FileText,
    );
    if show <= 0.0 {
        return;
    }
    let labels = if note {
        [
            t!("menu-tree-copy-note-link"),
            t!("menu-tree-copy-as-group"),
            t!("menu-export-group"),
        ]
    } else {
        [t!("cmd-cut"), t!("cmd-copy"), t!("cmd-copy-relative-path")]
    };
    let w = if note { area.w - 110.0 } else { area.w - 54.0 };
    let origin = (area.x + 10.0, area.y + 33.0 - 4.0 * (1.0 - show));
    let left = Rect::new(origin.0, origin.1, w, popup_menu::ROW * 3.0 + 8.0);
    frame.with_opacity(show, |frame| {
        menu_rows(
            app,
            frame,
            left,
            labels,
            MenuPreviewStyle {
                submenu: note,
                highlight: m.index >= 2,
            },
        );
        if note && m.index >= 3 {
            let sub = m.stage(3);
            let right = Rect::new(
                left.right() + 3.0 * sub,
                area.bottom() - left.h - 2.0,
                area.right() - left.right() - 4.0,
                left.h,
            );
            frame.with_opacity(sub, |frame| {
                menu_rows(
                    app,
                    frame,
                    right,
                    ["Markdown", "HTML", "PDF"],
                    MenuPreviewStyle {
                        submenu: false,
                        highlight: false,
                    },
                )
            });
        }
    });
}

#[derive(Clone, Copy)]
struct MenuPreviewStyle {
    submenu: bool,
    highlight: bool,
}

fn menu_rows(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    labels: [&str; 3],
    style: MenuPreviewStyle,
) {
    let MenuPreviewStyle { submenu, highlight } = style;
    let p = &app.palette;
    draw_card(frame, p, area, 8.0, p.popup_bg);
    for (i, text) in labels.into_iter().enumerate() {
        let row = Rect::new(
            area.x + 4.0,
            area.y + 4.0 + popup_menu::ROW * i as f32,
            area.w - 8.0,
            popup_menu::ROW,
        );
        let ink = if highlight && i == 2 {
            frame.rounded(row, p.popup_ui.controls.primary.normal.background, 5.0);
            popup_menu::band_ink(p).0
        } else {
            p.text
        };
        label(
            frame,
            app,
            app.fonts.ui_small,
            (row.x + 9.0, row),
            text,
            ink,
            row,
        );
        if submenu && i > 0 {
            icons::chevron(
                frame,
                (row.right() - 11.0, center(row).1),
                6.0,
                Direction::Right,
                ink,
                row,
            );
        }
    }
}
