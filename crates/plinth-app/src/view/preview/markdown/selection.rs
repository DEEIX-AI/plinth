//! Editable Markdown selection backgrounds, measured in displayed rows.

use plinth_render::{Color, Frame, Rect};
use plinth_typeset::Item;

use super::{Laid, line_box};

struct Row {
    baseline: f32,
    top: f32,
    bottom: f32,
    start: usize,
    end: usize,
    selected: Option<(f32, f32)>,
}

#[derive(Clone, Copy)]
pub(super) struct SelectionPaint<'a> {
    pub body: Rect,
    pub clip: Rect,
    pub range: (usize, usize),
    pub color: Color,
    pub rope: Option<&'a ropey::Rope>,
}

/// Returns whether a selection starting at `from` before the next row's visible start
/// belongs to the trailing line-break of `row` rather than the start of `next`.
fn row_owns_break_start(
    rope: Option<&ropey::Rope>,
    row: &Row,
    next: Option<&Row>,
    from: usize,
) -> bool {
    if let Some(rope) = rope {
        let len = rope.len_bytes();
        let r_end = row.end.min(len);
        let sel_from = from.min(len);
        if sel_from > r_end && rope.byte_to_line(sel_from) > rope.byte_to_line(r_end) {
            return false;
        }
        if let Some(next) = next {
            let n_start = next.start.min(len);
            if rope.byte_to_line(n_start) == rope.byte_to_line(r_end) {
                // `laid` may be one revision behind `rope` during burst edits, so snap both ends.
                let s = rope.char_to_byte(rope.byte_to_char(sel_from));
                let e = rope.char_to_byte(rope.byte_to_char(n_start));
                return s < e
                    && rope
                        .byte_slice(s..e)
                        .bytes()
                        .any(|b| matches!(b, b' ' | b'\t'));
            }
        }
        true
    } else {
        next.is_none_or(|n| from <= row.end || from >= n.start)
    }
}

pub(crate) fn row_rects(
    laid: &Laid,
    block: usize,
    shown: &[u32],
    body: Rect,
    (from, to): (usize, usize),
    rope: Option<&ropey::Rope>,
) -> Vec<Rect> {
    let Some(range) = laid.block_range(block) else {
        return Vec::new();
    };
    if range.end < from || range.start >= to {
        return Vec::new();
    }
    let Some(items) = laid.block_at(block).map(plinth_typeset::LaidBlock::items) else {
        return Vec::new();
    };
    let mut spans: Vec<_> = shown
        .iter()
        .filter_map(|&i| match &items[i as usize] {
            Item::Text {
                x,
                baseline,
                text,
                span: Some(span),
                ..
            } if span.source.is_some() && !span.advances.is_empty() => {
                let (row_baseline, row_size) = span.row_geometry(*baseline);
                Some((row_baseline, *x, row_size, text, span))
            }
            _ => None,
        })
        .collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut rows: Vec<Row> = Vec::new();
    for (row_baseline, x, row_size, text, span) in spans {
        let (top, height) = line_box(body.y + row_baseline, row_size);
        let span_start = range.start + span.source.unwrap_or_default() as usize;
        let end = range.start
            + span
                .source_of(text, span.advances.len())
                .unwrap_or_default();
        if rows
            .last()
            .is_none_or(|row| (row.baseline - row_baseline).abs() >= 0.5)
        {
            rows.push(Row {
                baseline: row_baseline,
                top,
                bottom: top + height,
                start: span_start,
                end,
                selected: None,
            });
        }
        let row = rows.last_mut().unwrap();
        row.top = row.top.min(top);
        row.bottom = row.bottom.max(top + height);
        row.start = row.start.min(span_start);
        row.end = row.end.max(end);

        let a = span.chars_before(text, from.saturating_sub(range.start));
        let b = span.chars_before(text, to.saturating_sub(range.start));
        if a < b {
            let (left, right) = span.visual_range(a, b);
            let (left, right) = (body.x + x + left, body.x + x + right);
            row.selected = Some(
                row.selected
                    .map_or((left, right), |(l, r)| (l.min(left), r.max(right))),
            );
        }
    }

    let point = |offset, upstream| {
        (range.start..=range.end)
            .contains(&offset)
            .then(|| laid.caret_point_with_affinity(offset, upstream))
            .flatten()
            .map(|(x, y, _)| (body.x + x, body.y + laid.content_y(y) - laid.top(block)))
    };
    let start = point(from, false);
    let end_top = point(to, true).map(|(_, top)| top);
    let mut rects = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        let continues = to > row.end && end_top.is_none_or(|top| top > row.top + 0.5);
        let selected = row.selected.or_else(|| {
            let (x, top) = start?;
            (continues
                && (top - row.top).abs() < 0.5
                && row_owns_break_start(rope, row, rows.get(i + 1), from))
            .then_some((x, x))
        });
        let Some((left, mut right)) = selected else {
            continue;
        };
        // The previous block carries the selection to this block's top edge.
        let top = if i == 0 && block > 0 && from < range.start {
            row.top.min(body.y)
        } else {
            row.top
        };
        let mut bottom = row.bottom;
        // A continued selection includes the rest of the display line and its leading.
        if continues {
            right = right.max(body.right());
            if let Some(next) = rows.get(i + 1).filter(|row| row.selected.is_some()) {
                bottom = bottom.max(next.top);
            } else if to > range.end
                && let Some(next) = laid.tops().get(block + 1)
            {
                let mut limit = *next;
                if let Some(gap_top) = laid.gap_top_after(block) {
                    limit = limit.min(gap_top);
                }
                if let Some(widget_top) = laid.widget_top_after(block) {
                    limit = limit.min(widget_top);
                }
                bottom = bottom.max(body.y + limit - laid.top(block));
            }
        }
        rects.push(Rect::new(left, top, right - left, bottom - top));
    }
    rects
}

pub(super) fn draw(
    frame: &mut Frame<'_>,
    laid: &Laid,
    block: usize,
    shown: &[u32],
    paint: SelectionPaint<'_>,
) {
    for rect in row_rects(laid, block, shown, paint.body, paint.range, paint.rope) {
        frame.rect_clipped(rect, paint.color, 0.0, paint.clip);
    }
}

/// 绘制落在段间/文末可编辑空行上的选区背景（包括空行上键入的空格与跨行选区）。
pub(super) fn draw_gaps(
    frame: &mut Frame<'_>,
    laid: &Laid,
    left: f32,
    origin_y: f32,
    clip: Rect,
    (from, to): (usize, usize),
    color: Color,
) {
    for rect in laid.blank_selection_rects(from, to) {
        let screen = Rect::new(left + rect.x, origin_y + rect.y, rect.w, rect.h);
        if screen.bottom() > clip.y && screen.y < clip.bottom() {
            frame.rect_clipped(screen, color, 0.0, clip);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_owns_break_start_handles_stale_mid_char_offsets() {
        let rope = ropey::Rope::from_str("abc 中文");
        let row = Row {
            baseline: 0.0,
            top: 0.0,
            bottom: 16.0,
            start: 0,
            end: 3,
            selected: None,
        };
        let next = Row {
            baseline: 16.0,
            top: 16.0,
            bottom: 32.0,
            start: 5, // inside "中" (bytes 4..7)
            end: 10,
            selected: None,
        };
        assert!(row_owns_break_start(Some(&rope), &row, Some(&next), 3));
        assert!(!row_owns_break_start(Some(&rope), &row, Some(&next), 5));
    }
}
