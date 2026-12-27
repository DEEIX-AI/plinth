//! Explicit visual line-box index for [`LaidBlock`].
//!
//! Groups selectable text spans (including raised/lowered superscripts, subscripts,
//! footnotes, and scaled inline code runs), inline images, and inline math/card spots
//! into canonical visual lines ([`LineBox`]) scoped to their enclosing container
//! (body flow, table cell, horizontal scroller, open source drawer, or preview split).

use std::ops::Range;

use plinth_render::Rect;

use crate::{Item, Scroller, SourceTarget};

/// Table cell coordinates owning a [`LineBox`] inside an [`Item::Table`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineCell {
    /// Index of the enclosing [`Item::Table`] in [`crate::LaidBlock::items`].
    pub table_item: u32,
    /// Zero-based visual row index (including the header row when present).
    pub row: u16,
    /// Zero-based visual column index.
    pub col: u16,
}

/// An explicit visual line box inside a [`crate::LaidBlock`].
#[derive(Debug, Clone)]
pub struct LineBox {
    /// Top edge of the visual line in block coordinates (logical pixels).
    pub top: f32,
    /// Bottom edge of the visual line in block coordinates (logical pixels).
    pub bottom: f32,
    /// Canonical row baseline in block coordinates (`item.baseline + span.rise`).
    pub baseline: f32,
    /// Canonical row font size (`para.size` for prose/headings/tables, `row.size` for code).
    pub font_size: f32,
    /// Leftmost X coordinate of items on this line in block coordinates.
    pub left: f32,
    /// Rightmost X coordinate of items on this line in block coordinates.
    pub right: f32,
    /// Indices into [`crate::LaidBlock::items`] participating in this visual line.
    pub items: Box<[u32]>,
    /// Character range in [`crate::LaidBlock::text`] covered by this line.
    pub chars: Range<usize>,
    /// Block-relative source byte span `min_start..max_end` mapped on this line, if any.
    pub source: Option<Range<u32>>,
    /// Index into [`crate::LaidBlock::scrollers`] when inside a horizontal scroller.
    pub scroller: Option<u16>,
    /// Enclosing table cell when inside an [`Item::Table`].
    pub cell: Option<LineCell>,
    /// Index into [`crate::LaidBlock::source_targets`] when inside an open source drawer.
    pub drawer: Option<u16>,
    /// Whether this line belongs to the rendered preview section of a raw-with-preview block.
    pub in_preview: bool,
    /// Whether this line contains at least one selectable [`Item::Text`] span.
    pub has_text: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct LineOwner {
    cell: Option<LineCell>,
    drawer: Option<u16>,
    scroller: Option<u16>,
    in_preview: bool,
}

struct TableGrid {
    table_item: u32,
    rect: Rect,
    col_rights: Vec<f32>,
    row_bottoms: Vec<f32>,
}

struct LineBuilder {
    top: f32,
    bottom: f32,
    baseline: f32,
    font_size: f32,
    left: f32,
    right: f32,
    items: Vec<u32>,
    chars: Option<Range<usize>>,
    source: Option<Range<u32>>,
    owner: LineOwner,
    has_text: bool,
}

impl LineBuilder {
    fn merge_chars(&mut self, range: Range<usize>) {
        self.chars = Some(match &self.chars {
            Some(cur) => cur.start.min(range.start)..cur.end.max(range.end),
            None => range,
        });
    }

    fn merge_source(&mut self, range: Option<Range<u32>>) {
        let Some(range) = range else {
            return;
        };
        self.source = Some(match &self.source {
            Some(cur) => cur.start.min(range.start)..cur.end.max(range.end),
            None => range,
        });
    }

    fn finish(self) -> LineBox {
        LineBox {
            top: self.top,
            bottom: self.bottom,
            baseline: self.baseline,
            font_size: self.font_size,
            left: self.left,
            right: self.right,
            items: self.items.into_boxed_slice(),
            chars: self.chars.unwrap_or(0..0),
            source: self.source,
            scroller: self.owner.scroller,
            cell: self.owner.cell,
            drawer: self.owner.drawer,
            in_preview: self.owner.in_preview,
            has_text: self.has_text,
        }
    }
}

fn find_drawer(open_drawers: &[(u16, Rect)], left: f32, right: f32, cy: f32) -> Option<u16> {
    let cx = (left + right) * 0.5;
    open_drawers
        .iter()
        .find(|(_, r)| {
            cx >= r.x - 1.0 && cx <= r.right() + 1.0 && cy >= r.y - 1.0 && cy <= r.bottom() + 1.0
        })
        .map(|(idx, _)| *idx)
}

fn find_cell(tables: &[TableGrid], item_idx: usize, cx: f32, cy: f32) -> Option<LineCell> {
    for t in tables {
        if item_idx >= t.table_item as usize
            || t.col_rights.is_empty()
            || t.row_bottoms.is_empty()
            || cx < t.rect.x - 0.5
            || cx > t.rect.right() + 0.5
            || cy < t.rect.y - 0.5
            || cy > t.rect.bottom() + 0.5
        {
            continue;
        }
        let col = t
            .col_rights
            .partition_point(|&right| cx >= right)
            .min(t.col_rights.len() - 1) as u16;
        let row = t
            .row_bottoms
            .partition_point(|&bottom| cy >= bottom)
            .min(t.row_bottoms.len() - 1) as u16;
        return Some(LineCell {
            table_item: t.table_item,
            row,
            col,
        });
    }
    None
}

/// Builds the sorted [`LineBox`] index and vertical binary-search envelope bounds
/// `(lines, max_line_above, max_line_span)` for a [`crate::LaidBlock`].
pub(crate) fn build_line_boxes(
    items: &[Item],
    scrolls: &[Scroller],
    preview: Option<(u32, f32)>,
    source_targets: &[SourceTarget],
) -> (Vec<LineBox>, f32, f32) {
    if items.is_empty() {
        return (Vec::new(), 0.0, 0.0);
    }
    let open_drawers: Vec<(u16, Rect)> = source_targets
        .iter()
        .enumerate()
        .filter(|(_, t)| t.drawer_open && t.rect.w > 0.0 && t.rect.h > 0.0)
        .filter_map(|(i, t)| u16::try_from(i).ok().map(|idx| (idx, t.rect)))
        .collect();
    let tables: Vec<TableGrid> = items
        .iter()
        .enumerate()
        .filter_map(|(idx, item)| match item {
            Item::Table {
                rect, cols, rows, ..
            } if rect.w > 0.0 && rect.h > 0.0 && !cols.is_empty() && !rows.is_empty() => {
                let mut x = rect.x;
                let col_rights = cols
                    .iter()
                    .map(|&w| {
                        x += w;
                        x
                    })
                    .collect();
                let mut y = rect.y;
                let row_bottoms = rows
                    .iter()
                    .map(|&h| {
                        y += h;
                        y
                    })
                    .collect();
                Some(TableGrid {
                    table_item: u32::try_from(idx).unwrap_or(u32::MAX),
                    rect: *rect,
                    col_rights,
                    row_bottoms,
                })
            }
            _ => None,
        })
        .collect();

    let mut builders: Vec<LineBuilder> = Vec::new();
    let mut scroll_cursor = 0usize;
    // 顺排长列表时，每行的第一个文字片段通常已经在所有旧行下方。
    // 纯图行按相交判定，含文字的行按基线判定，两种上界都只能用于排除。
    let mut max_text_baseline = f32::NEG_INFINITY;
    let mut max_object_bottom = f32::NEG_INFINITY;
    for (k, item) in items.iter().enumerate() {
        let k_u32 = u32::try_from(k).unwrap_or(u32::MAX);
        while scroll_cursor < scrolls.len() && scrolls[scroll_cursor].items.end <= k_u32 {
            scroll_cursor += 1;
        }
        let scroller = scrolls
            .get(scroll_cursor)
            .filter(|s| s.items.contains(&k_u32))
            .and_then(|_| u16::try_from(scroll_cursor).ok());
        let in_preview = preview.is_some_and(|(first, _)| k_u32 >= first);

        match item {
            Item::Text {
                x,
                baseline,
                text,
                span: Some(span),
                ..
            } => {
                let (row_baseline, row_size) = span.row_geometry(*baseline);
                let (top, bottom) = span.line_bounds(*baseline);
                let width: f32 = span.advances.iter().sum();
                let (left, right) = (*x, *x + width);
                let cx = (left + right) * 0.5;
                let cy = row_baseline - row_size * 0.35;
                let drawer = find_drawer(&open_drawers, left, right, cy);
                let cell = if drawer.is_some() {
                    None
                } else {
                    find_cell(&tables, k, cx, cy)
                };
                let owner = LineOwner {
                    cell,
                    drawer,
                    scroller,
                    in_preview,
                };
                let chars = span.start..(span.start + span.advances.len());
                let source = span.source.map(|s0| {
                    let s1 = span
                        .source_of(text, span.advances.len())
                        .and_then(|s| u32::try_from(s).ok())
                        .unwrap_or(s0);
                    s0..s1.max(s0)
                });
                let starts_below =
                    row_baseline - max_text_baseline > 0.5 && top + 0.5 >= max_object_bottom;
                max_text_baseline = max_text_baseline.max(row_baseline);
                let merged = if starts_below {
                    None
                } else {
                    builders.iter_mut().rev().take(64).find(|b| {
                        let aligned = if b.has_text {
                            (b.baseline - row_baseline).abs() <= 0.5
                        } else {
                            b.bottom > top + 0.5 && b.top < bottom - 0.5
                        };
                        aligned && b.owner == owner
                    })
                };
                if let Some(b) = merged {
                    if !b.has_text {
                        b.has_text = true;
                        b.baseline = row_baseline;
                        b.font_size = row_size;
                    } else {
                        b.font_size = b.font_size.max(row_size);
                    }
                    b.top = b.top.min(top);
                    b.bottom = b.bottom.max(bottom);
                    b.left = b.left.min(left);
                    b.right = b.right.max(right);
                    b.items.push(k_u32);
                    b.merge_chars(chars);
                    b.merge_source(source);
                } else {
                    builders.push(LineBuilder {
                        top,
                        bottom,
                        baseline: row_baseline,
                        font_size: row_size,
                        left,
                        right,
                        items: vec![k_u32],
                        chars: Some(chars),
                        source,
                        owner,
                        has_text: true,
                    });
                }
            }
            Item::Image {
                rect,
                at: Some((ch, src)),
                source_len,
                ..
            } => {
                let (left, right, top, bottom) = (rect.x, rect.right(), rect.y, rect.bottom());
                max_object_bottom = max_object_bottom.max(bottom);
                let cx = rect.x + rect.w * 0.5;
                let cy = rect.y + rect.h * 0.5;
                let drawer = find_drawer(&open_drawers, left, right, cy);
                let cell = if drawer.is_some() {
                    None
                } else {
                    find_cell(&tables, k, cx, cy)
                };
                let owner = LineOwner {
                    cell,
                    drawer,
                    scroller,
                    in_preview,
                };
                let chars = *ch..*ch;
                let source = Some(*src..src.saturating_add(*source_len));
                let merged = builders
                    .iter_mut()
                    .rev()
                    .take(64)
                    .find(|b| b.owner == owner && b.bottom > top + 0.5 && b.top < bottom - 0.5);
                if let Some(b) = merged {
                    b.top = b.top.min(top);
                    b.bottom = b.bottom.max(bottom);
                    b.left = b.left.min(left);
                    b.right = b.right.max(right);
                    b.items.push(k_u32);
                    b.merge_chars(chars);
                    b.merge_source(source);
                } else {
                    builders.push(LineBuilder {
                        top,
                        bottom,
                        baseline: bottom,
                        font_size: rect.h.max(1.0),
                        left,
                        right,
                        items: vec![k_u32],
                        chars: Some(chars),
                        source,
                        owner,
                        has_text: false,
                    });
                }
            }
            Item::Spot {
                rect,
                at: (ch, src),
            } => {
                let (left, right, top, bottom) = (rect.x, rect.right(), rect.y, rect.bottom());
                max_object_bottom = max_object_bottom.max(bottom);
                let cx = rect.x + rect.w * 0.5;
                let cy = rect.y + rect.h * 0.5;
                let drawer = find_drawer(&open_drawers, left, right, cy);
                let cell = if drawer.is_some() {
                    None
                } else {
                    find_cell(&tables, k, cx, cy)
                };
                let owner = LineOwner {
                    cell,
                    drawer,
                    scroller,
                    in_preview,
                };
                let chars = *ch..*ch;
                let source = Some(*src..*src);
                let merged = builders
                    .iter_mut()
                    .rev()
                    .take(64)
                    .find(|b| b.owner == owner && b.bottom > top + 0.5 && b.top < bottom - 0.5);
                if let Some(b) = merged {
                    b.top = b.top.min(top);
                    b.bottom = b.bottom.max(bottom);
                    b.left = b.left.min(left);
                    b.right = b.right.max(right);
                    b.items.push(k_u32);
                    b.merge_chars(chars);
                    b.merge_source(source);
                } else {
                    builders.push(LineBuilder {
                        top,
                        bottom,
                        baseline: bottom,
                        font_size: rect.h.max(1.0),
                        left,
                        right,
                        items: vec![k_u32],
                        chars: Some(chars),
                        source,
                        owner,
                        has_text: false,
                    });
                }
            }
            _ => {}
        }
    }

    let mut lines: Vec<LineBox> = builders.into_iter().map(LineBuilder::finish).collect();
    lines.sort_by(|a, b| a.top.total_cmp(&b.top).then(a.left.total_cmp(&b.left)));

    let mut max_above = 0.0_f32;
    let mut max_span = 0.0_f32;
    for l in &lines {
        let (env_top, env_bottom) = if l.has_text {
            (
                l.top.min(l.baseline - l.font_size * 1.1),
                l.bottom.max(l.baseline + l.font_size * 0.45),
            )
        } else {
            (l.top, l.bottom)
        };
        max_above = max_above.max(l.top - env_top);
        max_span = max_span.max(env_bottom - l.top);
    }
    (lines, max_above, max_span)
}
