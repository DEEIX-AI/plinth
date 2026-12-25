//! Soft borderless inline mini-table rendering for homogeneous object arrays in YAML front matter.

use super::{NestedAction, PropertyControl};
use super::{PropertyStrings, draw_soft_pill, draw_toggle_switch, link};
use crate::{Cx, FontKind, Item, Rect};
use plinth_markdown::properties::YamlNode;
use plinth_markdown::properties::path::PathStep;

/// Detect whether `items` is a homogeneous array of flat scalar-valued maps suitable for
/// rendering as an inline compact mini table. Returns ordered union column names on match.
pub(super) fn detect_object_table(items: &[YamlNode]) -> Option<Vec<String>> {
    if items.is_empty() {
        return None;
    }
    let mut columns: Vec<String> = Vec::new();
    let mut max_entry_len = 0usize;

    for item in items {
        let YamlNode::Map { entries, .. } = item else {
            return None;
        };
        if entries.is_empty() {
            return None;
        }
        max_entry_len = max_entry_len.max(entries.len());
        for (k, v) in entries {
            if !v.is_scalar() {
                return None;
            }
            if !columns.contains(k) {
                columns.push(k.clone());
            }
        }
    }

    if columns.is_empty() || columns.len() > 5 || columns.len() > max_entry_len + 1 {
        return None;
    }

    if items.len() >= 2 {
        let has_shared_key = columns.iter().any(|col| {
            items
                .iter()
                .filter(|item| match item {
                    YamlNode::Map { entries, .. } => entries.iter().any(|(k, _)| k == col),
                    _ => false,
                })
                .count()
                >= 2
        });
        if !has_shared_key {
            return None;
        }
    }

    Some(columns)
}

impl Cx<'_, '_> {
    /// Render a homogeneous array of scalar-valued objects as a soft borderless mini table.
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    pub(super) fn draw_object_table(
        &mut self,
        rows_data: &[YamlNode],
        columns: &[String],
        seq_path: &[PathStep],
        area: Rect,
        size: f32,
        strings: &PropertyStrings<'_>,
        items: &mut Vec<Item>,
    ) -> f32 {
        let header_h = 24.0;
        let row_h = (size * 1.98).round().max(26.0);
        let footer_h = 26.0;
        let index_w = 28.0;
        let del_w = 24.0;
        let avail_w = (area.w - index_w - del_w).max(60.0);

        let col_widths = self.allocate_table_columns(rows_data, columns, avail_w, size);
        let total_h = header_h + rows_data.len() as f32 * row_h + footer_h;
        let table_rect = Rect::new(area.x, area.y, area.w, total_h);

        let inner_rule = self.colors.text.alpha(if self.dark { 0.06 } else { 0.05 });
        let inner_r = self.frontmatter_inner_radius(8.0);

        // Soft borderless inset surface.
        draw_soft_pill(
            table_rect,
            inner_r,
            self.colors
                .text
                .alpha(if self.dark { 0.034 } else { 0.025 }),
            items,
        );

        // Subtle header tint.
        draw_soft_pill(
            Rect::new(table_rect.x, table_rect.y, table_rect.w, header_h),
            inner_r,
            self.colors
                .text
                .alpha(if self.dark { 0.032 } else { 0.024 }),
            items,
        );

        // Warm UI header column labels.
        let hdr_s = size * 0.88;
        self.property_text_inset(
            "#",
            Rect::new(table_rect.x, table_rect.y, index_w, header_h),
            9.0,
            hdr_s,
            self.colors.muted.alpha(0.62),
            items,
        );
        let mut col_x = table_rect.x + index_w;
        for (col, &cw) in columns.iter().zip(&col_widths) {
            self.property_text_inset(
                col,
                Rect::new(col_x, table_rect.y, cw, header_h),
                6.0,
                hdr_s,
                self.colors.muted.alpha(0.84),
                items,
            );
            col_x += cw;
        }

        // Body rows with whisper horizontal hairlines only.
        let cell_s = size;
        for (ri, row_node) in rows_data.iter().enumerate() {
            let ry = table_rect.y + header_h + ri as f32 * row_h;
            let mut item_path = seq_path.to_vec();
            item_path.push(PathStep::Index(ri));

            if ri > 0 {
                items.push(Item::Fill {
                    rect: Rect::new(table_rect.x + 10.0, ry, (table_rect.w - 20.0).max(0.0), 1.0),
                    color: inner_rule,
                    radius: 0.0,
                });
            }

            // Left index gutter -> row context menu (move / convert / delete).
            let idx_rect = Rect::new(table_rect.x, ry, index_w, row_h);
            self.property_text_inset(
                &format!("{}", ri + 1),
                idx_rect,
                9.0,
                size * 0.86,
                self.colors.muted.alpha(0.60),
                items,
            );
            link(
                idx_rect,
                PropertyControl::Nested(item_path.clone(), NestedAction::Type),
                items,
            );

            let entries = match row_node {
                YamlNode::Map { entries, .. } => entries.as_slice(),
                _ => &[],
            };

            let mut cx = table_rect.x + index_w;
            for (col, &cw) in columns.iter().zip(&col_widths) {
                let cell_rect = Rect::new(cx, ry, cw, row_h);
                if let Some((_, val)) = entries.iter().find(|(k, _)| k == col) {
                    let mut cell_path = item_path.clone();
                    cell_path.push(PathStep::Key(col.clone()));

                    match val {
                        YamlNode::Bool(b) => {
                            let show_label = cw >= 86.0;
                            draw_toggle_switch(
                                self,
                                (cell_rect.x + 6.0, ry + row_h * 0.5),
                                *b,
                                show_label,
                                cell_s,
                                items,
                            );
                            link(
                                cell_rect,
                                PropertyControl::Nested(cell_path.clone(), NestedAction::Bool),
                                items,
                            );
                        }
                        YamlNode::Number(n) => {
                            let single = n.replace(['\r', '\n'], " ");
                            self.property_mono_inset(
                                &single,
                                cell_rect,
                                6.0,
                                cell_s * 0.92,
                                self.colors.text,
                                items,
                            );
                            link(
                                cell_rect,
                                PropertyControl::Nested(cell_path.clone(), NestedAction::Value),
                                items,
                            );
                        }
                        YamlNode::Text(t) => {
                            let single = t.replace(['\r', '\n'], " ");
                            let (txt, color) = if single.is_empty() {
                                (strings.empty, self.colors.muted.alpha(0.45))
                            } else if single.starts_with("http://")
                                || single.starts_with("https://")
                            {
                                (single.as_str(), self.accent)
                            } else {
                                (single.as_str(), self.colors.text)
                            };
                            self.property_text_inset(txt, cell_rect, 6.0, cell_s, color, items);
                            link(
                                cell_rect,
                                PropertyControl::Nested(cell_path.clone(), NestedAction::Value),
                                items,
                            );
                        }
                        _ => {
                            self.property_text_inset(
                                strings.empty,
                                cell_rect,
                                6.0,
                                cell_s,
                                self.colors.muted.alpha(0.45),
                                items,
                            );
                            link(
                                cell_rect,
                                PropertyControl::Nested(cell_path.clone(), NestedAction::Value),
                                items,
                            );
                        }
                    }
                } else {
                    self.property_text_inset(
                        "—",
                        cell_rect,
                        6.0,
                        cell_s,
                        self.colors.muted.alpha(0.35),
                        items,
                    );
                    link(
                        cell_rect,
                        PropertyControl::Nested(item_path.clone(), NestedAction::AddKey),
                        items,
                    );
                }
                cx += cw;
            }

            // Right hover delete button for row.
            let del_rect = Rect::new(table_rect.right() - del_w, ry, del_w, row_h);
            link(
                del_rect,
                PropertyControl::Nested(item_path.clone(), NestedAction::Delete),
                items,
            );
        }

        // Footer add item action.
        let fy = table_rect.y + header_h + rows_data.len() as f32 * row_h;

        let add_btn = Rect::new(
            table_rect.x + 8.0,
            fy,
            (table_rect.w - 16.0).min(140.0),
            footer_h,
        );
        self.draw_footer_add_button(
            strings.add_item,
            PropertyControl::Nested(seq_path.to_vec(), NestedAction::AddItem),
            add_btn,
            size * 0.92,
            items,
        );
        total_h
    }

    fn allocate_table_columns(
        &mut self,
        rows_data: &[YamlNode],
        columns: &[String],
        avail_w: f32,
        size: f32,
    ) -> Vec<f32> {
        let mut weights: Vec<f32> = Vec::with_capacity(columns.len());
        let hdr_s = size * 0.88;
        let cell_s = size;

        for col in columns {
            let mut max_w = self.frame.measure(FontKind::Ui, hdr_s, col) + 18.0;
            for row in rows_data {
                let YamlNode::Map { entries, .. } = row else {
                    continue;
                };
                if let Some((_, val)) = entries.iter().find(|(k, _)| k == col) {
                    let vw = match val {
                        YamlNode::Bool(_) => 34.0,
                        YamlNode::Number(n) => self.frame.measure(FontKind::Mono, cell_s * 0.92, n),
                        YamlNode::Text(t) => self.frame.measure(FontKind::Ui, cell_s, t),
                        _ => 18.0,
                    };
                    max_w = max_w.max(vw + 18.0);
                }
            }
            weights.push(max_w.clamp(56.0, 280.0));
        }

        let sum: f32 = weights.iter().sum::<f32>().max(1.0);
        let mut widths: Vec<f32> = weights
            .iter()
            .map(|w| (w / sum * avail_w).floor().max(40.0))
            .collect();
        let used: f32 = widths.iter().sum();
        if let Some(last) = widths.last_mut() {
            *last = (*last + avail_w - used).max(40.0);
        }
        widths
    }
}
