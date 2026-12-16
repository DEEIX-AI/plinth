//! 只在预览卡片里演示打开单项后的效果，沿用设置页的播放与休眠时钟。
use super::*;
use crate::icons::UiIcon;
use plinth_config::Motion;

pub(super) fn draw(
    app: &App,
    frame: &mut Frame<'_>,
    card: Rect,
    effect: Option<Motion>,
    moment: &Moment,
) {
    let area = card.inset(16.0, 12.0);
    let travel = moment.slide(1) - moment.slide(2);
    frame.with_opacity(moment.opacity, |frame| {
        frame.within(area, |frame| match effect {
            None => window::window(app, frame, area, travel, travel, travel, 0.0),
            Some(Motion::Sidebar) => window::window(app, frame, area, travel, 0.0, 0.0, 0.0),
            Some(Motion::CaretGlide) => click(app, frame, area, moment),
            Some(Motion::TableDrag) => reorder(app, frame, area, travel, true),
            Some(Motion::Reorder) => reorder(app, frame, area, travel, false),
            Some(Motion::Fold) => folders(app, frame, area, travel),
            Some(Motion::Highlight) => notes(
                app,
                frame,
                area,
                0.0,
                Some(moment.stage(1) - moment.stage(2)),
            ),
            Some(Motion::SmoothScroll) => notes(app, frame, area, -60.0 * travel, None),
            Some(Motion::ScrollBounce) => {
                let pull = moment.slide(1) - moment.stage(2);
                notes(app, frame, area, 27.0 * pull, None);
            }
        })
    });
}

fn click(app: &App, frame: &mut Frame<'_>, area: Rect, m: &Moment) {
    let p = &app.palette;
    let x = area.x + 14.0;
    let title = Rect::new(x, area.y + 8.0, area.w - 28.0, 30.0);
    widgets::label_bold(
        frame,
        app,
        app.fonts.ui + 2.0,
        (x, title),
        t!("settings-demo-shore"),
        p.text,
        area,
    );
    let mut row = Rect::new(x, title.bottom() + 3.0, title.w, 28.0);
    let end = ui_text(
        frame,
        app,
        x,
        row,
        t!("settings-demo-shore-line"),
        p.text,
        area,
    );
    row.y += row.h;
    ui_text(
        frame,
        app,
        x,
        row,
        t!("settings-demo-tower-line"),
        p.text,
        area,
    );
    let ms = crate::app::animation::caret::DURATION.as_millis() as f32;
    let t = (m.age as f32 / ms).min(1.0);
    let shift = match m.index {
        0 => 0.0,
        1 => 1.0 - (1.0 - t).powi(3),
        _ => (1.0 - t).powi(3),
    };
    let y = center(row).1;
    if m.index > 0 && m.age < 300 {
        let (cx, cy) = if m.index == 1 {
            (end, y - row.h)
        } else {
            (x, y)
        };
        let r = 6.0 + 8.0 * m.glide();
        frame.rounded(
            Rect::new(cx - r, cy - r, 2.0 * r, 2.0 * r),
            p.accent.alpha(0.22 * (1.0 - m.glide())),
            r,
        );
    }
    caret(
        app,
        frame,
        x + (end - x) * shift,
        y - shift * row.h,
        19.0,
        area,
    );
}

fn notes(app: &App, frame: &mut Frame<'_>, area: Rect, offset: f32, highlight: Option<f32>) {
    let p = &app.palette;
    if let Some(t) = highlight {
        frame.rounded(
            Rect::new(area.x, area.y + 1.0 + 60.0 * t, area.w, 28.0),
            p.accent.alpha(0.14),
            6.0,
        );
    }
    let titles = [
        t!("settings-demo-shore"),
        t!("settings-demo-tides"),
        t!("settings-demo-tower"),
        t!("settings-demo-tree-map"),
        t!("settings-demo-tree-root"),
        t!("settings-demo-tree-note"),
    ];
    for (i, title) in titles.into_iter().enumerate() {
        let row = Rect::new(area.x, area.y + i as f32 * 30.0 + offset, area.w, 30.0);
        workspace::file_row(app, frame, row, title, UiIcon::FileText);
    }
    if highlight.is_none() {
        let bar = Rect::new(
            area.right() - 4.0,
            area.y + 2.0 + (-offset).max(0.0),
            3.0,
            56.0 - offset.max(0.0),
        );
        frame.rounded(bar, p.text_muted.alpha(0.52), 1.5);
    }
}

fn folders(app: &App, frame: &mut Frame<'_>, area: Rect, t: f32) {
    let row = |x: f32, n: f32| Rect::new(area.x + x, area.y + n * 30.0, area.w - x, 30.0);
    let icon = if t > 0.1 {
        UiIcon::FolderOpen
    } else {
        UiIcon::Folder
    };
    workspace::file_row(
        app,
        frame,
        row(0.0, 0.0),
        t!("settings-demo-tree-root"),
        icon,
    );
    if t > 0.0 {
        let clip = Rect::new(area.x, area.y + 30.0, area.w, t * 60.0);
        frame.within(clip, |frame| {
            workspace::file_row(
                app,
                frame,
                row(20.0, 1.0),
                t!("settings-demo-tree-note"),
                UiIcon::FileText,
            );
            workspace::file_row(
                app,
                frame,
                row(20.0, 2.0),
                t!("settings-demo-tree-map"),
                UiIcon::FileText,
            );
        });
    }
    workspace::file_row(
        app,
        frame,
        row(0.0, 1.0 + 2.0 * t),
        t!("settings-demo-shore"),
        UiIcon::Folder,
    );
}

// 移动行最后绘制，经过其他行时保持在它们上方。
fn reorder(app: &App, frame: &mut Frame<'_>, area: Rect, t: f32, table: bool) {
    let p = &app.palette;
    let entries = [
        ("08:30", t!("settings-demo-shore")),
        ("11:00", t!("settings-demo-tides")),
        ("17:15", t!("settings-demo-tower")),
    ];
    let lift = 4.0 * t * (1.0 - t);
    for (i, slot) in [(1, 1.0 - t), (2, 2.0 - t), (0, 2.0 * t)] {
        let (time, title) = entries[i];
        let row = Rect::new(area.x + 4.0, area.y + 6.0 + 36.0 * slot, area.w - 8.0, 36.0);
        if i == 0 {
            frame.rounded(row.inset(0.0, 1.0), p.popup_bg, 5.0);
            frame.rounded(row.inset(0.0, 1.0), p.accent.alpha(0.10 + 0.12 * lift), 5.0);
            for dx in [9.0, 13.0] {
                for dy in [-5.0, -1.0, 3.0] {
                    frame.rounded(
                        Rect::new(row.x + dx, center(row).1 + dy, 2.0, 2.0),
                        p.accent,
                        1.0,
                    );
                }
            }
        }
        if table {
            let rule = widgets::card_border(p);
            frame.stroke_rounded(row, 0.0, StrokeStyle::new(1.0), rule, area);
            frame.rect_clipped(Rect::new(row.x + 88.0, row.y, 1.0, row.h), rule, 0.0, area);
            ui_text_small(frame, app, row.x + 26.0, row, time, p.text_muted, area);
            ui_text(frame, app, row.x + 101.0, row, title, p.text, area);
        } else {
            workspace::file_row(
                app,
                frame,
                Rect::new(row.x + 20.0, row.y, row.w - 20.0, row.h),
                title,
                UiIcon::FileText,
            );
        }
    }
}
