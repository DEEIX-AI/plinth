//! 笔记卡片与搜索预览共用的紧凑表格。

use plinth_preview::markdown::Align;
use plinth_render::Faux;

use super::*;
use crate::app::workspace::library::PreviewTable;
use crate::layout::{fit_text, wrap_text};

/// 在摘要的可用空间里绘制完整的行，返回绘制内容底部的位置。
pub(super) fn draw(
    frame: &mut Frame<'_>,
    table: &PreviewTable,
    area: Rect,
    clip: Rect,
    p: &Palette,
    size: f32,
) -> f32 {
    let cols = table.aligns.len();
    let min_col_w = size * 3.6;
    if cols == 0 || area.w < min_col_w {
        return area.y;
    }
    let overflow_w = size * 1.65;
    let overflow = table.more_columns || area.w < cols as f32 * min_col_w;
    let gutter = if overflow { overflow_w } else { 0.0 };
    let visible = (((area.w - gutter) / min_col_w) as usize).clamp(1, cols);
    let col_w = (area.w - gutter) / visible as f32;
    let pad_x = size * 0.42;
    let pad_y = size * 0.32;
    let line_h = size * 1.25;
    let text_w = col_w - 2.0 * pad_x;
    let border = 0.75;
    let mut y = area.y;
    let mut drawn = 0;
    for (i, row) in table.rows.iter().enumerate() {
        let available = ((area.bottom() - y - 2.0 * pad_y) / line_h) as usize;
        if available == 0 {
            break;
        }
        let max_lines = available.min(2);
        let header = table.header && i == 0;
        let faux = Faux {
            bold: header,
            italic: false,
            weight: None,
        };
        let cells: Vec<_> = (0..visible)
            .map(|col| {
                let text = row.get(col).map_or("", String::as_str);
                wrap_text(text, text_w, |s| {
                    frame.measure_faux(FontKind::Ui, faux, size, s)
                })
            })
            .collect();
        let line_count = cells.iter().map(Vec::len).max().unwrap_or(1).min(max_lines);
        let row_h = line_h * line_count as f32 + 2.0 * pad_y;
        if header {
            frame.rect_clipped(
                Rect::new(area.x, y, area.w, row_h),
                p.hover_fill(),
                0.0,
                clip,
            );
        }
        let baseline = y + pad_y + size;
        let ink = if header { p.text } else { p.text_muted };
        for (col, lines) in cells.iter().enumerate() {
            let x = area.x + col as f32 * col_w;
            let cell_clip = clip.intersect(Rect::new(x + pad_x, y, text_w, row_h));
            for (j, &line) in lines.iter().take(max_lines).enumerate() {
                let continued = j + 1 == max_lines && lines.len() > max_lines;
                let suffix;
                let line = if continued {
                    suffix = format!("{line}…");
                    suffix.as_str()
                } else {
                    line
                };
                let mut measure = |s: &str| frame.measure_faux(FontKind::Ui, faux, size, s);
                let text = fit_text(line, text_w, false, &mut measure);
                let space = (text_w - measure(&text)).max(0.0);
                let offset = match table.aligns[col] {
                    Align::Center => space * 0.5,
                    Align::Right => space,
                    Align::Left | Align::None => 0.0,
                };
                frame.text_faux(
                    FontKind::Ui,
                    faux,
                    size,
                    x + pad_x + offset,
                    baseline + j as f32 * line_h,
                    &text,
                    ink,
                    cell_clip,
                );
            }
        }
        if overflow && i == 0 {
            let x = area.right() - (gutter + frame.measure(FontKind::Ui, size, "…")) * 0.5;
            frame.text(FontKind::Ui, size, x, baseline, "…", p.text_muted, clip);
        }
        frame.rect_clipped(Rect::new(area.x, y, area.w, border), p.border, 0.0, clip);
        y += row_h;
        drawn += 1;
    }
    if drawn == 0 {
        return y;
    }

    frame.rect_clipped(
        Rect::new(area.x, y - border, area.w, border),
        p.border,
        0.0,
        clip,
    );
    for col in 0..visible + usize::from(overflow) {
        let x = area.x + col as f32 * col_w;
        frame.rect_clipped(
            Rect::new(x, area.y, border, y - area.y),
            p.border,
            0.0,
            clip,
        );
    }
    frame.rect_clipped(
        Rect::new(area.right() - border, area.y, border, y - area.y),
        p.border,
        0.0,
        clip,
    );
    if (table.more_rows || drawn < table.rows.len()) && y + line_h <= area.bottom() {
        frame.text(
            FontKind::Ui,
            size,
            area.x + pad_x,
            y + size,
            "…",
            p.text_muted,
            clip,
        );
        y += line_h;
    }
    y
}
