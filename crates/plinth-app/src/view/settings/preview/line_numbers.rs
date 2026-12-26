//! 设置页「行号」的交互式动画演示：展示稀疏（悬停显影与行高亮）、逐行和关闭三种效果。

use super::*;
use plinth_config::LineNumbers;

pub(super) fn draw(app: &App, frame: &mut Frame<'_>, card: Rect, m: &Moment) {
    let p = &app.palette;
    let mode = app.line_numbers_mode();
    let area = card.inset(14.0, 14.0);
    let pad_y = 6.0;
    let lh = (area.h - pad_y * 2.0) / 5.0;
    let top = area.y + pad_y;
    let size = app.fonts.ui - 0.5;
    let metrics = frame.metrics(FontKind::Mono, size);
    let lines = [
        t!("settings-demo-line-num-1"),
        t!("settings-demo-line-num-2"),
        t!("settings-demo-line-num-3"),
        t!("settings-demo-line-num-4"),
        t!("settings-demo-line-num-5"),
    ];

    let enter = m.stage(1);
    let move_down = m.stage(2);
    let leave = m.stage(3);
    let reveal = if mode == LineNumbers::Sparse {
        (enter * (1.0 - leave)).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let pointer_vis = if mode == LineNumbers::Off {
        0.0
    } else {
        (enter * (1.0 - leave)).clamp(0.0, 1.0)
    };
    let hovered_row = if mode == LineNumbers::Off || m.index == 0 || m.index >= 3 {
        None
    } else if m.index == 1 {
        Some(3usize)
    } else {
        Some(4usize)
    };

    let gutter_w = match mode {
        LineNumbers::Off => 12.0,
        _ => 38.0,
    };
    let text_x = area.x + gutter_w + 10.0;
    let gutter_right = area.x + gutter_w;

    frame.with_opacity(m.opacity, |frame| {
        frame.rounded(area, p.editor_bg, 7.0);
        // 第 2 行（行号 9）作为当前光标行。
        let caret_row = Rect::new(area.x + 6.0, top + lh, area.w - 12.0, lh);
        frame.rect_clipped(caret_row, p.current_line, RADIUS_ROW, area);

        for (i, text) in lines.iter().enumerate() {
            let line_no = 8 + i;
            let is_caret = i == 1;
            let is_anchor = line_no.is_multiple_of(10);
            let is_hovered = hovered_row == Some(i);
            let y = top + i as f32 * lh;
            let row = Rect::new(area.x, y, area.w, lh);
            let baseline = baseline_in(row, metrics.ascent, metrics.descent);

            if mode != LineNumbers::Off {
                let color = match mode {
                    LineNumbers::Sparse => {
                        if is_hovered {
                            Some(p.gutter_text_current)
                        } else if is_caret {
                            Some(
                                p.gutter_text_current
                                    .alpha(p.gutter_text_current.a * (0.85 + 0.15 * reveal)),
                            )
                        } else if is_anchor {
                            Some(
                                p.gutter_text
                                    .alpha(p.gutter_text.a * (0.48 + 0.24 * reveal)),
                            )
                        } else if reveal > 0.001 {
                            Some(p.gutter_text.alpha(p.gutter_text.a * 0.72 * reveal))
                        } else {
                            None
                        }
                    }
                    LineNumbers::All => Some(if is_caret || is_hovered {
                        p.gutter_text_current
                    } else {
                        p.gutter_text.alpha(p.gutter_text.a * 0.65)
                    }),
                    LineNumbers::Off => None,
                };
                if let Some(color) = color {
                    let num = line_no.to_string();
                    let w = frame.measure(FontKind::Mono, size, &num);
                    frame.text(
                        FontKind::Mono,
                        size,
                        gutter_right - w - 2.0,
                        baseline,
                        &num,
                        color,
                        area,
                    );
                }
            }

            draw_demo_markdown_line(app, frame, text, (text_x, y, lh, baseline, size), area);
        }

        if pointer_vis > 0.01 {
            let start_x = area.x + gutter_w + 54.0;
            let target_x = gutter_right - 9.0;
            let start_y = top + 3.0 * lh + lh * 0.45;
            let row_11_y = top + 3.0 * lh + lh * 0.52;
            let row_12_y = top + 4.0 * lh + lh * 0.52;
            let (px, py) = if m.index <= 1 {
                (
                    start_x + (target_x - start_x) * enter,
                    start_y + (row_11_y - start_y) * enter,
                )
            } else if m.index == 2 {
                (target_x, row_11_y + (row_12_y - row_11_y) * move_down)
            } else {
                (
                    target_x + (start_x - target_x) * leave,
                    row_12_y + (start_y - row_12_y) * leave,
                )
            };
            frame.with_opacity(pointer_vis, |frame| {
                let mut arrow = Path::new();
                arrow
                    .move_to(px, py)
                    .line_to(px + 1.0, py + 13.0)
                    .line_to(px + 4.5, py + 9.8)
                    .line_to(px + 7.2, py + 14.8)
                    .line_to(px + 9.6, py + 13.6)
                    .line_to(px + 6.8, py + 8.8)
                    .line_to(px + 11.2, py + 8.0)
                    .close();
                frame.stroke_path(&arrow, StrokeStyle::new(2.2), p.popup_bg, area);
                frame.fill_path(&arrow, FillRule::NonZero, p.text, area);
            });
        }
    });
}

fn draw_demo_markdown_line(
    app: &App,
    frame: &mut Frame<'_>,
    text: &str,
    (x, y, lh, baseline, size): (f32, f32, f32, f32, f32),
    clip: Rect,
) {
    let p = &app.palette;
    let marker = p.text.alpha(if p.dark { 0.44 } else { 0.40 });
    if let Some(rest) = text.strip_prefix("## ") {
        let bx = frame.text(FontKind::Mono, size, x, baseline, "## ", marker, clip);
        frame.text_faux(
            FontKind::Mono,
            Faux {
                bold: true,
                ..Default::default()
            },
            size,
            bx,
            baseline,
            rest,
            p.text,
            clip,
        );
    } else if let Some(rest) = text.strip_prefix("> ") {
        let bar = Rect::new((x - 5.0).round(), y, 2.0, lh);
        frame.rect_clipped(bar, p.accent.alpha(0.5), 0.0, clip);
        let bx = frame.text(FontKind::Mono, size, x, baseline, "> ", marker, clip);
        frame.text(FontKind::Mono, size, bx, baseline, rest, p.text_muted, clip);
    } else if let Some(rest) = text.strip_prefix("- ") {
        let bx = frame.text(
            FontKind::Mono,
            size,
            x,
            baseline,
            "- ",
            p.accent.alpha(0.78),
            clip,
        );
        frame.text(FontKind::Mono, size, bx, baseline, rest, p.text, clip);
    } else {
        let mut cursor = x;
        for (idx, part) in text.split("**").enumerate() {
            if idx != 0 {
                cursor = frame.text(FontKind::Mono, size, cursor, baseline, "**", marker, clip);
            }
            if idx % 2 == 1 {
                cursor = frame.text_faux(
                    FontKind::Mono,
                    Faux {
                        bold: true,
                        ..Default::default()
                    },
                    size,
                    cursor,
                    baseline,
                    part,
                    p.text,
                    clip,
                );
            } else {
                cursor = frame.text(FontKind::Mono, size, cursor, baseline, part, p.text, clip);
            }
        }
    }
}
