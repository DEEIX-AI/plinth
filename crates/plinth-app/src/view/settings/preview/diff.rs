//! 同一栏里保留上下文、两列行号和行内改动，不打开实际的差异标签。
use super::*;
use crate::app::settings::preview::DiffSample;

pub(super) fn draw(app: &App, frame: &mut Frame<'_>, card: Rect, sample: &DiffSample, m: &Moment) {
    let p = &app.palette;
    let area = card.inset(14.0, 14.0);
    let line = (area.h - 12.0) / 4.0;
    let size = app.fonts.ui;
    let metrics = frame.metrics(FontKind::Mono, size);
    let inserted = m.stage(2);
    let emphasis = m.stage(3);
    let origin = area.x + 68.0;
    let top = area.y + 6.0 + (1.0 - inserted) * line * 0.5;
    frame.with_opacity(m.opacity, |frame| {
        frame.rounded(area, p.editor_bg, 7.0);
        for (i, text) in sample.lines.iter().enumerate() {
            if i == 2 && inserted <= 0.75 {
                continue;
            }
            let y = top
                + match i {
                    0 => 0.0,
                    1 => line,
                    2 => line * (1.0 + inserted),
                    _ => line * (2.0 + inserted),
                };
            let row = Rect::new(area.x, y, area.w, line);
            let base = baseline_in(row, metrics.ascent, metrics.descent);
            // 行间距足够后再显出新增文字。
            let alpha = if i == 2 { inserted * 4.0 - 3.0 } else { 1.0 };
            frame.with_opacity(alpha, |frame| {
                let (old, new) = match i {
                    0 => ("1", "1"),
                    1 => ("2", if m.index == 0 { "2" } else { "" }),
                    2 => ("", "2"),
                    _ => ("3", "3"),
                };
                if i == 1 || i == 2 {
                    let (sign, shade, progress) = if i == 1 {
                        ("−", p.diff_deleted, m.stage(1))
                    } else {
                        ("+", p.diff_added, 1.0)
                    };
                    frame.with_opacity(progress, |frame| {
                        frame.rect_clipped(row, shade.line, 0.0, area);
                        frame.text(
                            FontKind::Mono,
                            size,
                            origin - 17.0,
                            base,
                            sign,
                            shade.mark.readable(shade.line, 4.5),
                            row,
                        );
                        let at = |offset| {
                            text.char_indices()
                                .nth(offset)
                                .map_or(text.len(), |(n, _)| n)
                        };
                        for range in &sample.marks[i - 1] {
                            let x = origin
                                + frame.measure(FontKind::Mono, size, &text[..at(range.start)]);
                            let w = frame.measure(
                                FontKind::Mono,
                                size,
                                &text[at(range.start)..at(range.end)],
                            );
                            frame.with_opacity(emphasis, |frame| {
                                frame.rect_clipped(
                                    Rect::new(x, y + 3.0, w, line - 6.0),
                                    shade.word,
                                    3.0,
                                    row,
                                );
                            });
                        }
                    });
                }
                for (n, x) in [(old, area.x + 10.0), (new, area.x + 30.0)] {
                    if !n.is_empty() {
                        frame.text(FontKind::Mono, size, x, base, n, p.text_muted, row);
                    }
                }
                frame.text(FontKind::Mono, size, origin, base, text, p.text, row);
            });
        }
    });
}
