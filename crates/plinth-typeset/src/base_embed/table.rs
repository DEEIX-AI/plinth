//! Obsidian Base 嵌入卡片：表格视图布局。

use plinth_i18n::t;
use plinth_render::{FontKind, Rect};

use super::super::{Cx, Item, Out, SCROLL_BAR_ROOM, Scroller};
use super::{
    BaseEmbedData, GROUP_H, MAX_EMBED_ROWS, SUMMARY_H, TABLE_HEADER_H, TABLE_ROW_H,
    is_embed_numeric_col, summary_short_label,
};

impl Cx<'_, '_> {
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    pub(super) fn layout_embed_table(
        &mut self,
        data: &BaseEmbedData,
        x: f32,
        y: f32,
        width: f32,
        size: f32,
        small: f32,
        out: &mut Out,
    ) -> (f32, usize) {
        let eval = &data.evaluated;
        if eval.columns.is_empty() {
            return (0.0, 0);
        }

        let col_widths = self.measure_embed_columns(data, width, small);
        let mut edges = Vec::with_capacity(col_widths.len() + 1);
        edges.push(0.0_f32);
        for &w in &col_widths {
            edges.push(edges.last().copied().unwrap_or(0.0) + w);
        }
        let total_w = edges.last().copied().unwrap_or(width).max(width);
        let hscroll = total_w > width + 0.5;
        let first_item = out.items.len();

        // Column header row.
        let hdr_rect = Rect::new(x, y, total_w, TABLE_HEADER_H);
        out.items.push(Item::Fill {
            rect: Rect::new(x + 1.0, y, total_w - 2.0, TABLE_HEADER_H),
            color: self.colors.table_stripe,
            radius: 0.0,
        });
        for (col_idx, col) in eval.columns.iter().enumerate() {
            let cx = x + edges[col_idx];
            let cw = edges[col_idx + 1] - edges[col_idx];
            let cell = Rect::new(cx, y, cw, TABLE_HEADER_H);
            let room = (cw - 16.0).max(0.0);
            let fitted = self.fit_embed_text(FontKind::Ui, small, &col.label, room);
            let right_num = is_embed_numeric_col(eval, col_idx);
            let lx = if right_num {
                let tw = self.fonts.measure(FontKind::Ui, small, &fitted);
                (cell.right() - 8.0 - tw).max(cell.x + 8.0)
            } else {
                cell.x + 8.0
            };
            self.push_embed_text(&fitted, lx, cell, small, true, self.colors.muted, out);
            if col_idx + 1 < eval.columns.len() {
                out.items.push(Item::Fill {
                    rect: Rect::new(cell.right() - 1.0, y + 6.0, 1.0, TABLE_HEADER_H - 12.0),
                    color: self.colors.table_line,
                    radius: 0.0,
                });
            }
        }
        out.items.push(Item::Fill {
            rect: Rect::new(x + 1.0, hdr_rect.bottom() - 1.0, total_w - 2.0, 1.0),
            color: self.colors.table_line,
            radius: 0.0,
        });

        let mut cy = hdr_rect.bottom();
        let mut shown = 0usize;

        for group in &eval.groups {
            if shown >= MAX_EMBED_ROWS {
                break;
            }
            if eval.active_group.is_some() {
                let gr = Rect::new(x + 1.0, cy, total_w - 2.0, GROUP_H);
                out.items.push(Item::Fill {
                    rect: gr,
                    color: self.colors.table_head,
                    radius: 0.0,
                });
                let label = if group.label.is_empty() {
                    t!("base-group-empty").to_owned()
                } else {
                    format!("{} ({})", group.label, group.rows.len())
                };
                self.push_embed_text(&label, x + 10.0, gr, small, true, self.colors.muted, out);
                out.items.push(Item::Fill {
                    rect: Rect::new(x + 1.0, gr.bottom() - 1.0, total_w - 2.0, 1.0),
                    color: self.colors.table_line,
                    radius: 0.0,
                });
                cy += GROUP_H;
            }

            for (r_idx, row) in group.rows.iter().enumerate() {
                if shown >= MAX_EMBED_ROWS {
                    break;
                }
                let rrect = Rect::new(x, cy, total_w, TABLE_ROW_H);
                if !r_idx.is_multiple_of(2) {
                    out.items.push(Item::Fill {
                        rect: Rect::new(x + 1.0, cy, total_w - 2.0, TABLE_ROW_H),
                        color: self.colors.table_stripe,
                        radius: 0.0,
                    });
                }
                for (col_idx, (col, cell_val)) in eval.columns.iter().zip(&row.cells).enumerate() {
                    let cx = x + edges[col_idx];
                    let cw = edges[col_idx + 1] - edges[col_idx];
                    let cell = Rect::new(cx, cy, cw, TABLE_ROW_H);
                    self.push_embed_cell(
                        cell,
                        col,
                        &cell_val.value,
                        &cell_val.text,
                        &row.rel_path,
                        size,
                        small,
                        out,
                    );
                    if col_idx + 1 < eval.columns.len() {
                        out.items.push(Item::Fill {
                            rect: Rect::new(cell.right() - 1.0, cy, 1.0, TABLE_ROW_H),
                            color: self.colors.table_line,
                            radius: 0.0,
                        });
                    }
                }
                out.items.push(Item::Fill {
                    rect: Rect::new(x + 1.0, rrect.bottom() - 1.0, total_w - 2.0, 1.0),
                    color: self.colors.table_line,
                    radius: 0.0,
                });
                cy += TABLE_ROW_H;
                shown += 1;
            }
        }

        // Summary bar if configured.
        let has_summaries = eval.summary_ops.iter().any(Option::is_some);
        if has_summaries {
            let srect = Rect::new(x, cy, total_w, SUMMARY_H);
            out.items.push(Item::Fill {
                rect: Rect::new(x + 1.0, cy, total_w - 2.0, SUMMARY_H),
                color: self.colors.table_head,
                radius: 0.0,
            });
            for (col_idx, (op, val)) in eval
                .summary_ops
                .iter()
                .zip(&eval.summary_values)
                .enumerate()
            {
                let (Some(op), Some(val)) = (op, val) else {
                    continue;
                };
                let cx = x + edges[col_idx];
                let cw = edges[col_idx + 1] - edges[col_idx];
                let cell = Rect::new(cx, cy, cw, SUMMARY_H);
                let txt = format!("{} {val}", summary_short_label(*op));
                let room = (cw - 16.0).max(0.0);
                let fitted = self.fit_embed_text(FontKind::Ui, small, &txt, room);
                let right_num = is_embed_numeric_col(eval, col_idx);
                let sx = if right_num {
                    let tw = self.fonts.measure(FontKind::Ui, small, &fitted);
                    (cell.right() - 8.0 - tw).max(cell.x + 8.0)
                } else {
                    cell.x + 8.0
                };
                self.push_embed_text(&fitted, sx, cell, small, false, self.colors.muted, out);
            }
            cy = srect.bottom();
        }

        let mut h = cy - y;
        if hscroll {
            h += SCROLL_BAR_ROOM;
            out.scrolls.push(Scroller {
                items: u32::try_from(first_item).unwrap_or(u32::MAX)
                    ..u32::try_from(out.items.len()).unwrap_or(u32::MAX),
                rect: Rect::new(x, y, width, h),
                content: total_w,
                clip_to_rect: true,
            });
        }
        (h, shown)
    }
}
