//! 只画示例文件树，不登记工作区的菜单、大纲或文件命中区域。
use super::*;
use crate::app::settings::preview::WorkspaceSample;
use crate::icons::UiIcon;
use crate::view::popup_menu;
use plinth_config::{FileTreeSortOrder, FileTreeVisibility, TreeMenuStyle, UiDensity};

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
            dock > 0.0,
            m.index == 2,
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
            mode,
            typing,
            visible,
        } => filter(app, frame, area, m, (*mode, *typing, visible)),
        WorkspaceSample::Sort { order, positions } => sort(app, frame, area, m, *order, positions),
        WorkspaceSample::Density => density(app, frame, area, m),
        WorkspaceSample::Tabs => window::tabs(app, frame, area, m),
        WorkspaceSample::Layout => window::layout(app, frame, area, m),
    });
}

fn file_row(app: &App, frame: &mut Frame<'_>, row: Rect, name: &str, icon: UiIcon) {
    let p = &app.palette;
    let ink = if icon == UiIcon::FolderOpen {
        p.accent
    } else {
        p.text_muted
    };
    icons::ui(frame, icon, (row.x + 12.0, center(row).1), 15.0, ink, row);
    ui_text(frame, app, row.x + 27.0, row, name, p.text, row);
}

fn density(app: &App, frame: &mut Frame<'_>, area: Rect, m: &Moment) {
    let compact = app.config.ui_sidebar_density == Some(UiDensity::Compact);
    let t = m.slide(1);
    let other = app.tree_row_height_for_density(!compact);
    let h = other + (app.tree_row_height() - other) * t;
    let p = &app.palette;
    for (i, text) in [
        t!("settings-demo-tree-root"),
        t!("settings-demo-tree-note"),
        t!("settings-demo-shore"),
        t!("settings-demo-tree-map"),
    ]
    .into_iter()
    .enumerate()
    {
        let row = Rect::new(area.x, area.y + 2.0 + i as f32 * h, area.w, h);
        if i == 0 {
            icons::chevron(
                frame,
                (row.x + 6.0, center(row).1),
                7.0,
                Direction::Down,
                p.text_muted,
                row,
            );
        }
        if i == 2 {
            frame.rect_clipped(row.inset(0.0, 1.0), p.accent.alpha(0.11), 5.0, area);
        }
        let indent = if i == 0 { 14.0 } else { 32.0 };
        let icon = if i == 0 {
            UiIcon::FolderOpen
        } else {
            UiIcon::FileText
        };
        file_row(
            app,
            frame,
            Rect::new(row.x + indent, row.y, row.w - indent, row.h),
            text,
            icon,
        );
    }
}

fn caption(app: &App, frame: &mut Frame<'_>, area: Rect, text: &str, icon: UiIcon) {
    let p = &app.palette;
    let row = Rect::new(area.x, area.y, area.w, 25.0);
    icons::ui(
        frame,
        icon,
        (row.x + 11.0, center(row).1),
        14.0,
        p.text_muted,
        row,
    );
    label(
        frame,
        app,
        app.fonts.ui_small,
        (row.x + 26.0, row),
        text,
        p.text_muted,
        row,
    );
    frame.rect_clipped(
        Rect::new(row.x + 3.0, row.bottom() + 1.0, row.w - 6.0, 1.0),
        p.separator,
        0.0,
        area,
    );
}

/// 只抬起走得最远的那一行，其他行从它下方补位。交叉时文字始终有独立底色。
fn sort(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    m: &Moment,
    order: FileTreeSortOrder,
    positions: &[usize; 3],
) {
    use FileTreeSortOrder::*;
    let p = &app.palette;
    let icon = if order == NameAsc {
        UiIcon::ArrowUp
    } else {
        UiIcon::ArrowDown
    };
    caption(
        app,
        frame,
        area,
        crate::layout::file_tree_sort_order_label(order),
        icon,
    );
    let t = m.slide(1);
    let raised = (0..3usize)
        .max_by_key(|&i| positions[i].abs_diff(i))
        .unwrap_or_default();
    let lift = 4.0 * t * (1.0 - t);
    for i in (0..3).filter(|&i| i != raised).chain([raised]) {
        let (name, created, modified) = WorkspaceSample::NOTES[i];
        let dy = i as f32 * (1.0 - t) + positions[i] as f32 * t;
        let shift = if i == raised { 7.0 * lift } else { 0.0 };
        let row = Rect::new(
            area.x + shift,
            area.y + 32.0 + dy * 29.0,
            area.w - 8.0,
            28.0,
        );
        if shift > 0.0 {
            frame.rounded(row, p.popup_bg, 5.0);
            frame.rounded(row, p.accent.alpha(0.12 * lift), 5.0);
        }
        file_row(app, frame, row, name, UiIcon::FileText);
        let time = match order {
            ModifiedDesc => modified,
            CreatedDesc => created,
            _ => continue,
        };
        label(
            frame,
            app,
            app.fonts.ui_small,
            (row.right() - 45.0, row),
            time,
            p.text_muted,
            row,
        );
    }
}

fn filter(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    m: &Moment,
    (mode, typing, visible): (FileTreeVisibility, bool, &[bool; 4]),
) {
    let p = &app.palette;
    let rule = WorkspaceSample::RULE;
    let custom = mode == FileTreeVisibility::Custom;
    if typing {
        let field = Rect::new(area.x + 1.0, area.y + 2.0, area.w - 2.0, 29.0);
        frame.rounded(field, p.editor_bg, 6.0);
        frame.stroke_rounded(field, 6.0, StrokeStyle::new(1.0), p.accent.alpha(0.6), area);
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
    } else {
        caption(
            app,
            frame,
            area,
            crate::layout::files_visibility_label(mode),
            UiIcon::List,
        );
        if custom {
            let row = Rect::new(area.right() - 55.0, area.y, 55.0, 25.0);
            frame.text(
                FontKind::Mono,
                app.fonts.ui_small,
                row.x,
                ui_baseline(app, row, app.fonts.ui_small),
                rule,
                p.accent,
                row,
            );
        }
    }
    let all = mode == FileTreeVisibility::All;
    let t = m.slide(if typing { rule.len() + 1 } else { 1 });
    let mut y = area.y + 37.0;
    for (i, name) in WorkspaceSample::FILES.into_iter().enumerate() {
        let reveal = if all && i == 2 {
            t
        } else if visible[i] {
            1.0
        } else {
            1.0 - t
        };
        let opacity = (reveal * 2.0 - 1.0).max(0.0);
        if opacity > 0.0 {
            let row = Rect::new(area.x + 8.0 * (1.0 - reveal), y, area.w - 8.0, 28.0);
            let icon = match i {
                2 => UiIcon::Binary,
                3 => UiIcon::Image,
                _ => UiIcon::FileText,
            };
            frame.with_opacity(opacity, |frame| file_row(app, frame, row, name, icon));
        }
        y += 28.0 * reveal;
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
        menu_rows(app, frame, left, labels, note, m.index >= 2);
        if note && m.index >= 3 {
            let sub = m.stage(3);
            let right = Rect::new(
                left.right() + 3.0 * sub,
                area.bottom() - left.h - 2.0,
                area.right() - left.right() - 4.0,
                left.h,
            );
            frame.with_opacity(sub, |frame| {
                menu_rows(app, frame, right, ["Markdown", "HTML", "PDF"], false, false)
            });
        }
    });
}

fn menu_rows(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    labels: [&str; 3],
    submenu: bool,
    highlight: bool,
) {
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
