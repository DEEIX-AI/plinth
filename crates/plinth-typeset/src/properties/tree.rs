//! Recursive interactive tree & soft borderless chip layout for nested YAML front matter.

use super::{
    Control, PropIcon, PropertyStrings, control_icon, draw_pastel_chip, draw_prop_icon,
    draw_soft_pill, draw_toggle_switch, link,
};
use super::{NestedAction, PropertyControl, RowAction};
use crate::{Cx, FontKind, Item, Out, Rect};
use plinth_markdown::properties::YamlNode;
use plinth_markdown::properties::path::PathStep;

/// Horizontal indent per nested sub-panel level (logical pixels).
pub(super) const TREE_INDENT: f32 = 18.0;

fn flow_value_height(node: &YamlNode, size: f32) -> f32 {
    let leaf_h = (size + 8.0).round().max(22.0);
    match node {
        YamlNode::Seq {
            items, flow: true, ..
        } if items.iter().any(|c| !c.is_scalar()) => leaf_h + 6.0,
        YamlNode::Map {
            entries,
            flow: true,
        } if entries.iter().any(|(_, v)| v.is_flow()) => leaf_h + 10.0,
        YamlNode::Map { flow: true, .. } => leaf_h + 6.0,
        _ => leaf_h,
    }
}

fn push_step(path: &[PathStep], step: PathStep) -> Vec<PathStep> {
    let mut next = path.to_vec();
    next.push(step);
    next
}

fn prop_icon_for_yaml(node: &YamlNode) -> PropIcon {
    match node {
        YamlNode::Null => PropIcon::Null,
        YamlNode::Bool(_) => PropIcon::Bool,
        YamlNode::Number(_) => PropIcon::Number,
        YamlNode::Text(t) => {
            if t.starts_with("http://") || t.starts_with("https://") {
                PropIcon::Url
            } else {
                PropIcon::Text
            }
        }
        YamlNode::Seq { .. } => PropIcon::List,
        YamlNode::Map { .. } => PropIcon::Map,
    }
}

impl Cx<'_, '_> {
    fn measure_scalar_value(&mut self, node: &YamlNode, empty_label: &str, size: f32) -> f32 {
        let s = size * 0.94;
        match node {
            YamlNode::Null => self.fonts.measure(FontKind::Ui, s, empty_label),
            YamlNode::Bool(_) => 26.0,
            YamlNode::Number(n) => self.fonts.measure(FontKind::Mono, s * 0.92, n),
            YamlNode::Text(t) => {
                if t.is_empty() {
                    self.fonts.measure(FontKind::Ui, s, empty_label)
                } else {
                    self.fonts.measure(FontKind::Ui, s, t)
                }
            }
            YamlNode::Seq { .. } | YamlNode::Map { .. } => 24.0,
        }
    }

    fn measure_scalar_chip(&mut self, node: &YamlNode, empty_label: &str, size: f32) -> f32 {
        let text_w = self.measure_scalar_value(node, empty_label, size);
        match node {
            YamlNode::Bool(_) => 34.0,
            YamlNode::Number(_) | YamlNode::Text(_) | YamlNode::Null => {
                (text_w + 26.0).ceil().max(36.0)
            }
            YamlNode::Seq { .. } | YamlNode::Map { .. } => 32.0,
        }
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    fn draw_scalar_chip(
        &mut self,
        node: &YamlNode,
        path: &[PathStep],
        rect: Rect,
        size: f32,
        empty_label: &str,
        pastel_text: bool,
        items: &mut Vec<Item>,
    ) {
        let s = size * 0.94;
        let cy = rect.y + rect.h * 0.5;
        let remove_w = if rect.w >= 32.0 { 11.0 } else { 0.0 };
        let body_rect = Rect {
            w: (rect.w - remove_w).max(0.0),
            ..rect
        };
        let soft_fill = self
            .colors
            .text
            .alpha(if self.dark { 0.075 } else { 0.052 });
        let pill_r = self.frontmatter_inner_radius(6.0);

        match node {
            YamlNode::Bool(b) => {
                draw_soft_pill(rect, pill_r, soft_fill, items);
                link(
                    rect,
                    PropertyControl::Nested(path.to_vec(), NestedAction::Bool),
                    items,
                );
                draw_toggle_switch(self, (rect.x + 4.0, cy), *b, false, s, items);
                return;
            }
            YamlNode::Null => {
                draw_soft_pill(rect, pill_r, soft_fill, items);
                self.property_text_inset(
                    empty_label,
                    body_rect,
                    6.0,
                    s,
                    self.colors.muted.alpha(0.45),
                    items,
                );
                link(
                    body_rect,
                    PropertyControl::Nested(path.to_vec(), NestedAction::Value),
                    items,
                );
            }
            YamlNode::Number(n) => {
                draw_soft_pill(rect, pill_r, soft_fill, items);
                self.property_mono_inset(n, body_rect, 6.0, s * 0.92, self.colors.text, items);
                link(
                    body_rect,
                    PropertyControl::Nested(path.to_vec(), NestedAction::Value),
                    items,
                );
            }
            YamlNode::Text(t) => {
                let (txt, color) = if t.is_empty() {
                    draw_soft_pill(rect, pill_r, soft_fill, items);
                    (empty_label, self.colors.muted.alpha(0.45))
                } else if pastel_text {
                    let fg = draw_pastel_chip(self, t, rect, pill_r, items);
                    (t.as_str(), fg)
                } else {
                    draw_soft_pill(rect, pill_r, soft_fill, items);
                    (t.as_str(), self.colors.text)
                };
                self.property_text_inset(txt, body_rect, 7.0, s, color, items);
                link(
                    body_rect,
                    PropertyControl::Nested(path.to_vec(), NestedAction::Value),
                    items,
                );
            }
            YamlNode::Seq { items: seq, .. } => {
                draw_soft_pill(rect, pill_r, soft_fill, items);
                self.property_text_inset(
                    &format!("[{}]", seq.len()),
                    rect,
                    6.0,
                    s * 0.90,
                    self.colors.muted,
                    items,
                );
                link(
                    rect,
                    PropertyControl::Nested(path.to_vec(), NestedAction::Type),
                    items,
                );
                return;
            }
            YamlNode::Map { entries, .. } => {
                draw_soft_pill(rect, pill_r, soft_fill, items);
                self.property_text_inset(
                    &format!("{{{}}}", entries.len()),
                    rect,
                    6.0,
                    s * 0.90,
                    self.colors.muted,
                    items,
                );
                link(
                    rect,
                    PropertyControl::Nested(path.to_vec(), NestedAction::Type),
                    items,
                );
                return;
            }
        }
        if remove_w > 0.0 {
            let del = Rect::new(rect.right() - remove_w, rect.y, remove_w, rect.h);
            link(
                del,
                PropertyControl::Nested(path.to_vec(), NestedAction::Delete),
                items,
            );
        }
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    fn draw_flow_seq(
        &mut self,
        items_list: &[YamlNode],
        seq_path: &[PathStep],
        cell: Rect,
        row_h: f32,
        size: f32,
        strings: &PropertyStrings<'_>,
        items: &mut Vec<Item>,
    ) -> f32 {
        let gap = 5.0;
        let chip_h = (size + 8.0).round().max(21.0);
        let inset = 6.0;
        let max_w = (cell.w - inset * 2.0).max(24.0);
        let mut x = cell.x + inset;
        let mut y = cell.y + (row_h - chip_h) * 0.5;
        let right = cell.right() - inset;

        for (i, node) in items_list.iter().enumerate() {
            let child_path = push_step(seq_path, PathStep::Index(i));
            let w = self
                .measure_scalar_chip(node, strings.empty, size)
                .min(max_w);
            if x > cell.x + inset && x + w > right {
                x = cell.x + inset;
                y += row_h;
            }
            let chip = Rect::new(x, y, w, chip_h);
            self.draw_scalar_chip(node, &child_path, chip, size, strings.empty, true, items);
            x += w + gap;
        }

        if x > cell.x + inset && x + chip_h > right {
            x = cell.x + inset;
            y += row_h;
        }
        let add_w = chip_h.min((right - x).max(18.0));
        let add = Rect::new(x, y, add_w, chip_h);
        if add.w >= 14.0 {
            draw_soft_pill(
                add,
                self.frontmatter_inner_radius(6.0),
                self.colors
                    .text
                    .alpha(if self.dark { 0.055 } else { 0.042 }),
                items,
            );
        }
        link(
            add,
            PropertyControl::Nested(seq_path.to_vec(), NestedAction::AddItem),
            items,
        );
        control_icon(add, Control::Add, self.colors.muted.alpha(0.74), items);
        y - cell.y + chip_h + (row_h - chip_h) * 0.5
    }

    fn measure_flow_kv_width(
        &mut self,
        key: &str,
        val: &YamlNode,
        empty_label: &str,
        size: f32,
    ) -> f32 {
        let s = size * 0.92;
        let key_w = self.fonts.measure(FontKind::Ui, s, key);
        let prefix_w = 18.0 + key_w + 10.0; // subtle icon + key + comfortable gap
        match val {
            YamlNode::Bool(_) => prefix_w + 34.0,
            YamlNode::Null | YamlNode::Number(_) | YamlNode::Text(_) => {
                prefix_w + self.measure_scalar_value(val, empty_label, size) + 16.0
            }
            YamlNode::Seq {
                items, flow: true, ..
            } => {
                let inner: f32 = items
                    .iter()
                    .map(|n| self.measure_scalar_chip(n, empty_label, size * 0.88))
                    .sum::<f32>()
                    + 4.0 * items.len().saturating_sub(1) as f32
                    + 22.0;
                prefix_w + inner + 4.0
            }
            YamlNode::Map {
                entries,
                flow: true,
            } => {
                let inner: f32 = entries
                    .iter()
                    .map(|(ek, ev)| self.measure_flow_kv_width(ek, ev, empty_label, size * 0.92))
                    .sum::<f32>()
                    + 5.0 * entries.len().saturating_sub(1) as f32
                    + 24.0;
                prefix_w + inner + 6.0
            }
            _ => prefix_w + 24.0,
        }
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    fn draw_flow_map(
        &mut self,
        entries: &[(String, YamlNode)],
        map_path: &[PathStep],
        cell: Rect,
        row_h: f32,
        size: f32,
        strings: &PropertyStrings<'_>,
        items: &mut Vec<Item>,
    ) -> f32 {
        let gap = 5.0;
        let inset = 6.0;
        let max_w = (cell.w - inset * 2.0).max(32.0);
        let mut x = cell.x + inset;
        let mut y = cell.y;
        let right = cell.right() - inset;
        let key_s = size;
        let val_s = size;
        let pill_bg = self.colors.text.alpha(if self.dark { 0.06 } else { 0.044 });
        let line_h = row_h.max(26.0);
        let mut cur_line_h = (size + 8.0).round().max(22.0);

        for (k, v) in entries {
            let entry_path = push_step(map_path, PathStep::Key(k.clone()));
            let w = self
                .measure_flow_kv_width(k, v, strings.empty, size)
                .min(max_w);
            let pill_h = flow_value_height(v, size);
            if x > cell.x + inset && x + w > right {
                x = cell.x + inset;
                y += cur_line_h.max(line_h) + 2.0;
                cur_line_h = pill_h;
            } else {
                cur_line_h = cur_line_h.max(pill_h);
            }
            let pill = Rect::new(x, y + (line_h - pill_h).max(0.0) * 0.5, w, pill_h);
            let cy = pill.y + pill.h * 0.5;

            // Soft borderless pill surface.
            draw_soft_pill(pill, self.frontmatter_inner_radius(6.0), pill_bg, items);

            let icon_r = Rect::new(pill.x + 2.0, pill.y, 16.0, pill.h);
            draw_prop_icon(
                self,
                prop_icon_for_yaml(v),
                (pill.x + 11.0, cy),
                size * 0.72,
                items,
            );
            link(
                icon_r,
                PropertyControl::Nested(entry_path.clone(), NestedAction::Type),
                items,
            );

            let kw = self
                .fonts
                .measure(FontKind::Ui, key_s, k)
                .min((pill.w - 30.0).max(0.0));
            let k_rect = Rect::new(icon_r.right(), pill.y, kw + 8.0, pill.h);
            self.property_text_inset(k, k_rect, 2.0, key_s, self.colors.muted, items);
            link(
                k_rect,
                PropertyControl::Nested(entry_path.clone(), NestedAction::Key),
                items,
            );

            let cur_x = k_rect.right() + 2.0;
            let val_avail = (pill.right() - cur_x - 3.0).max(0.0);
            match v {
                YamlNode::Bool(b) => {
                    let b_rect = Rect::new(cur_x, pill.y, val_avail.max(26.0), pill.h);
                    draw_toggle_switch(self, (cur_x + 2.0, cy), *b, false, val_s, items);
                    link(
                        b_rect,
                        PropertyControl::Nested(entry_path.clone(), NestedAction::Bool),
                        items,
                    );
                }
                YamlNode::Null => {
                    let vr = Rect::new(cur_x, pill.y, val_avail, pill.h);
                    self.property_text_inset(
                        strings.empty,
                        vr,
                        6.0,
                        val_s,
                        self.colors.muted.alpha(0.45),
                        items,
                    );
                    link(
                        vr,
                        PropertyControl::Nested(entry_path.clone(), NestedAction::Value),
                        items,
                    );
                }
                YamlNode::Number(n) => {
                    let vr = Rect::new(cur_x, pill.y, val_avail, pill.h);
                    self.property_mono_inset(n, vr, 6.0, val_s * 0.92, self.colors.text, items);
                    link(
                        vr,
                        PropertyControl::Nested(entry_path.clone(), NestedAction::Value),
                        items,
                    );
                }
                YamlNode::Text(t) => {
                    let vr = Rect::new(cur_x, pill.y, val_avail, pill.h);
                    let (txt, color) = if t.is_empty() {
                        (strings.empty, self.colors.muted.alpha(0.45))
                    } else {
                        (t.as_str(), self.colors.text)
                    };
                    self.property_text_inset(txt, vr, 6.0, val_s, color, items);
                    link(
                        vr,
                        PropertyControl::Nested(entry_path.clone(), NestedAction::Value),
                        items,
                    );
                }
                YamlNode::Seq {
                    items: seq,
                    flow: true,
                } => {
                    let inner_h = (size * 0.88 + 6.5).round().max(18.0);
                    let mut sx = cur_x + 1.0;
                    for (si, sub) in seq.iter().enumerate() {
                        let sub_path = push_step(&entry_path, PathStep::Index(si));
                        let avail = (pill.right() - sx - 20.0).max(0.0);
                        if avail < 16.0 {
                            break;
                        }
                        let sw = self
                            .measure_scalar_chip(sub, strings.empty, size * 0.88)
                            .min(avail);
                        let sub_rect =
                            Rect::new(sx, pill.y + (pill.h - inner_h) * 0.5, sw, inner_h);
                        self.draw_scalar_chip(
                            sub,
                            &sub_path,
                            sub_rect,
                            size * 0.88,
                            strings.empty,
                            false,
                            items,
                        );
                        sx += sw + 4.0;
                    }
                    let add_r = Rect::new(
                        sx,
                        pill.y + (pill.h - inner_h) * 0.5,
                        (pill.right() - sx - 2.0).clamp(14.0, 18.0),
                        inner_h,
                    );
                    link(
                        add_r,
                        PropertyControl::Nested(entry_path.clone(), NestedAction::AddItem),
                        items,
                    );
                    control_icon(add_r, Control::Add, self.colors.muted.alpha(0.72), items);
                }
                _ => {}
            }
            x += w + gap;
        }

        let btn_h = (size + 8.0).round().max(21.0);
        if x > cell.x + inset && x + btn_h > right {
            x = cell.x + inset;
            y += cur_line_h.max(line_h) + 2.0;
            cur_line_h = btn_h;
        }
        let add = Rect::new(x, y + (line_h - btn_h).max(0.0) * 0.5, btn_h, btn_h);
        draw_soft_pill(
            add,
            self.frontmatter_inner_radius(6.0),
            self.colors
                .text
                .alpha(if self.dark { 0.055 } else { 0.042 }),
            items,
        );
        link(
            add,
            PropertyControl::Nested(map_path.to_vec(), NestedAction::AddKey),
            items,
        );
        control_icon(add, Control::Add, self.colors.muted.alpha(0.74), items);
        (y - cell.y + cur_line_h.max(line_h)).max(row_h)
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    fn draw_block_subpanel<F>(
        &mut self,
        sub_x: f32,
        sub_y: f32,
        sub_w: f32,
        footer_label: &str,
        footer_control: PropertyControl,
        size: f32,
        out: &mut Out,
        render_rows: F,
    ) -> f32
    where
        F: FnOnce(&mut Self, Rect, &mut Out) -> f32,
    {
        let start = out.items.len();
        let pad_x = 12.0;
        let pad_y = 6.0;
        let inner = Rect::new(
            sub_x + pad_x,
            sub_y + pad_y,
            (sub_w - pad_x * 2.0).max(40.0),
            0.0,
        );
        let rows_h = render_rows(self, inner, out);

        let footer_h = (size * 1.85).round().max(24.0);
        let footer = Rect::new(
            sub_x + pad_x,
            sub_y + pad_y + rows_h + if rows_h > 0.0 { 4.0 } else { 0.0 },
            (sub_w - pad_x * 2.0).max(40.0),
            footer_h,
        );
        self.draw_footer_add_button(
            footer_label,
            footer_control,
            footer,
            size * 0.94,
            &mut out.items,
        );
        let total_h = (footer.bottom() - sub_y + 4.0).max(footer_h + 8.0);
        let box_rect = Rect::new(sub_x, sub_y, sub_w, total_h);

        out.items.insert(
            start,
            Item::Fill {
                rect: box_rect,
                color: self
                    .colors
                    .text
                    .alpha(if self.dark { 0.032 } else { 0.024 }),
                radius: 8.0,
            },
        );
        // Gentle 2px vertical guide bar inside left inset.
        out.items.push(Item::Fill {
            rect: Rect::new(
                box_rect.x + 2.0,
                box_rect.y + 8.0,
                2.0,
                (total_h - 16.0).max(0.0),
            ),
            color: self.colors.text.alpha(if self.dark { 0.14 } else { 0.10 }),
            radius: 1.0,
        });
        total_h
    }

    /// Render a structured [`YamlNode`] property row starting at `(area.x, y)`,
    /// returning its consumed total vertical height (including nested children and footers).
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    pub(super) fn draw_yaml_node_row(
        &mut self,
        key: &str,
        node: &YamlNode,
        path: &[PathStep],
        top_index: Option<usize>,
        area: Rect,
        y: f32,
        row_h: f32,
        label_w: f32,
        size: f32,
        strings: &PropertyStrings<'_>,
        out: &mut Out,
    ) -> f32 {
        let x = area.x;
        let effective_label_w = label_w.max(88.0);
        let icon_w = (size * 1.85).min(effective_label_w);
        let name_w = (effective_label_w - icon_w).max(20.0);
        let icon_rect = Rect::new(x, y, icon_w, row_h);
        let name_rect = Rect::new(icon_rect.right(), y, name_w, row_h);
        let delete_w = row_h.min(24.0);
        let cell_x = name_rect.right();
        let cell_w = (area.right() - delete_w - cell_x).max(0.0);
        let cell_rect = Rect::new(cell_x, y, cell_w, row_h);

        let start = out.items.len();
        if let Some(i) = top_index {
            link(
                name_rect,
                PropertyControl::Row(i, RowAction::Name),
                &mut out.items,
            );
            link(
                icon_rect,
                PropertyControl::Row(i, RowAction::Type),
                &mut out.items,
            );
        } else {
            if matches!(path.last(), Some(PathStep::Key(_))) {
                link(
                    name_rect,
                    PropertyControl::Nested(path.to_vec(), NestedAction::Key),
                    &mut out.items,
                );
            }
            link(
                icon_rect,
                PropertyControl::Nested(path.to_vec(), NestedAction::Type),
                &mut out.items,
            );
        }

        draw_prop_icon(
            self,
            prop_icon_for_yaml(node),
            (x + icon_rect.w * 0.45, y + row_h * 0.5),
            size * 0.82,
            &mut out.items,
        );
        self.property_text(key, name_rect, size, self.colors.muted, &mut out.items);

        let mut consumed = row_h;
        let mut children_h = 0.0;
        let sub_x = area.x + TREE_INDENT;
        let sub_w = (area.w - TREE_INDENT).max(80.0);

        match node {
            YamlNode::Map {
                entries,
                flow: true,
            } => {
                consumed = self.draw_flow_map(
                    entries,
                    path,
                    cell_rect,
                    row_h,
                    size,
                    strings,
                    &mut out.items,
                );
            }
            YamlNode::Map {
                entries,
                flow: false,
            } => {
                self.draw_count_hint(
                    &format!("{} 项", entries.len()),
                    cell_rect,
                    size,
                    &mut out.items,
                );
                let sub_y = y + row_h + 2.0;
                children_h = self.draw_block_subpanel(
                    sub_x,
                    sub_y,
                    sub_w,
                    strings.add_prop,
                    PropertyControl::Nested(path.to_vec(), NestedAction::AddKey),
                    size,
                    out,
                    |cx, sub_area, out| {
                        let max_inner_w = (size * 10.0).max(1.0);
                        let inner_label_w =
                            (sub_area.w * 0.25).clamp(88.0_f32.min(max_inner_w), max_inner_w);
                        let mut cy = sub_area.y;
                        for (ck, cv) in entries {
                            let child_path = push_step(path, PathStep::Key(ck.clone()));
                            let h = cx.draw_yaml_node_row(
                                ck,
                                cv,
                                &child_path,
                                None,
                                sub_area,
                                cy,
                                row_h,
                                inner_label_w,
                                size,
                                strings,
                                out,
                            );
                            cy += h + 3.0;
                        }
                        (cy - sub_area.y - 3.0).max(0.0)
                    },
                );
            }
            YamlNode::Seq { items: seq, .. }
                if super::table::detect_object_table(seq).is_some() =>
            {
                let columns = super::table::detect_object_table(seq).unwrap_or_default();
                self.draw_count_hint(
                    &format!("{} 项", seq.len()),
                    cell_rect,
                    size,
                    &mut out.items,
                );
                let table_area = Rect::new(sub_x, y + row_h + 2.0, sub_w, 0.0);
                children_h = self.draw_object_table(
                    seq,
                    &columns,
                    path,
                    table_area,
                    size,
                    strings,
                    &mut out.items,
                );
            }
            YamlNode::Seq {
                items: seq,
                flow: true,
            } if seq.iter().all(YamlNode::is_scalar) => {
                consumed =
                    self.draw_flow_seq(seq, path, cell_rect, row_h, size, strings, &mut out.items);
            }
            YamlNode::Seq { items: seq, .. } => {
                self.draw_count_hint(
                    &format!("{} 项", seq.len()),
                    cell_rect,
                    size,
                    &mut out.items,
                );
                let sub_y = y + row_h + 2.0;
                children_h = self.draw_block_subpanel(
                    sub_x,
                    sub_y,
                    sub_w,
                    strings.add_item,
                    PropertyControl::Nested(path.to_vec(), NestedAction::AddItem),
                    size,
                    out,
                    |cx, sub_area, out| {
                        let max_inner_w = (size * 5.6).max(1.0);
                        let inner_label_w =
                            (sub_area.w * 0.20).clamp(58.0_f32.min(max_inner_w), max_inner_w);
                        let mut cy = sub_area.y;
                        for (idx, item) in seq.iter().enumerate() {
                            let child_path = push_step(path, PathStep::Index(idx));
                            let label = format!("[{}]", idx + 1);
                            let h = cx.draw_yaml_node_row(
                                &label,
                                item,
                                &child_path,
                                None,
                                sub_area,
                                cy,
                                row_h,
                                inner_label_w,
                                size,
                                strings,
                                out,
                            );
                            cy += h + 3.0;
                        }
                        (cy - sub_area.y - 3.0).max(0.0)
                    },
                );
            }
            YamlNode::Null => {
                self.property_text(
                    strings.empty,
                    cell_rect,
                    size,
                    self.colors.muted.alpha(0.45),
                    &mut out.items,
                );
                link(
                    cell_rect,
                    PropertyControl::Nested(path.to_vec(), NestedAction::Value),
                    &mut out.items,
                );
            }
            YamlNode::Bool(b) => {
                draw_toggle_switch(
                    self,
                    (cell_rect.x + 6.0, cell_rect.y + row_h * 0.5),
                    *b,
                    true,
                    size,
                    &mut out.items,
                );
                link(
                    cell_rect,
                    PropertyControl::Nested(path.to_vec(), NestedAction::Bool),
                    &mut out.items,
                );
            }
            YamlNode::Number(v) => {
                let single = v.replace(['\r', '\n'], " ");
                self.property_mono_inset(
                    &single,
                    cell_rect,
                    6.0,
                    size * 0.92,
                    self.colors.text,
                    &mut out.items,
                );
                link(
                    cell_rect,
                    PropertyControl::Nested(path.to_vec(), NestedAction::Value),
                    &mut out.items,
                );
            }
            YamlNode::Text(v) => {
                let single = v.replace(['\r', '\n'], " ");
                let is_url = single.starts_with("http://") || single.starts_with("https://");
                let (txt, color) = if single.is_empty() {
                    (strings.empty, self.colors.muted.alpha(0.45))
                } else if is_url {
                    (single.as_str(), self.accent)
                } else {
                    (single.as_str(), self.colors.text)
                };
                self.property_text(txt, cell_rect, size, color, &mut out.items);
                link(
                    cell_rect,
                    PropertyControl::Nested(path.to_vec(), NestedAction::Value),
                    &mut out.items,
                );
            }
        }

        if let Some(i) = top_index {
            let delete = Rect::new(area.right() - delete_w, y, delete_w, row_h);
            link(
                delete,
                PropertyControl::Row(i, RowAction::Delete),
                &mut out.items,
            );
            out.items.insert(
                start,
                Item::Control {
                    rect: Rect::new(x, y, area.w, consumed),
                    handle: PropertyControl::Row(i, RowAction::Highlight),
                },
            );
        } else if matches!(path.last(), Some(PathStep::Key(_) | PathStep::Index(_))) {
            let delete = Rect::new(area.right() - delete_w, y, delete_w, row_h);
            link(
                delete,
                PropertyControl::Nested(path.to_vec(), NestedAction::Delete),
                &mut out.items,
            );
        }

        if children_h > 0.0 {
            consumed + 2.0 + children_h
        } else {
            consumed
        }
    }

    fn draw_count_hint(&mut self, text: &str, cell_rect: Rect, size: f32, items: &mut Vec<Item>) {
        let s = size * 0.84;
        let w = (self.fonts.measure(FontKind::Ui, s, text) + 14.0).ceil();
        if cell_rect.w < w + 8.0 {
            return;
        }
        let pill_h = 18.0;
        let pill = Rect::new(
            cell_rect.x + 6.0,
            cell_rect.y + (cell_rect.h - pill_h) * 0.5,
            w,
            pill_h,
        );
        draw_soft_pill(
            pill,
            self.frontmatter_inner_radius(5.0),
            self.colors
                .text
                .alpha(if self.dark { 0.055 } else { 0.042 }),
            items,
        );
        self.property_text_inset(text, pill, 6.0, s, self.colors.muted.alpha(0.74), items);
    }

    pub(super) fn draw_footer_add_button(
        &mut self,
        label: &str,
        handle: PropertyControl,
        rect: Rect,
        size: f32,
        items: &mut Vec<Item>,
    ) {
        let icon_w = 18.0;
        let text_w = self.fonts.measure(FontKind::Ui, size, label) + 12.0;
        let btn_w = (icon_w + text_w).min(rect.w);
        let btn = Rect::new(rect.x, rect.y, btn_w, rect.h);
        link(btn, handle, items);
        control_icon(
            Rect {
                w: btn.w.min(icon_w),
                ..btn
            },
            Control::Add,
            self.colors.muted.alpha(0.75),
            items,
        );
        if btn.w > icon_w {
            self.property_text_inset(
                label,
                Rect {
                    x: btn.x + icon_w - 2.0,
                    w: (btn.w - icon_w + 2.0).max(0.0),
                    ..btn
                },
                2.0,
                size,
                self.colors.muted.alpha(0.82),
                items,
            );
        }
    }
}
