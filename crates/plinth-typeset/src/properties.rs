//! Layout for the soft-surface Plinth front matter card in the writing view.

use super::*;
use plinth_markdown::properties::control::{NestedAction, PropertyControl, RowAction};
use plinth_markdown::properties::path::PathStep;
use plinth_markdown::properties::{KIND_MAP, KIND_SEQ, Kind, YAML_NODE, YamlNode};

mod summary;
mod table;
mod tree;

#[derive(Clone, Copy)]
pub(super) enum PropIcon {
    Text,
    Number,
    Bool,
    Date,
    Url,
    List,
    Select,
    Map,
    Null,
}

impl From<Kind> for PropIcon {
    fn from(kind: Kind) -> Self {
        match kind {
            Kind::Text => Self::Text,
            Kind::Number => Self::Number,
            Kind::Checkbox => Self::Bool,
            Kind::Date => Self::Date,
            Kind::Url | Kind::Link => Self::Url,
            Kind::List | Kind::MultiSelect => Self::List,
            Kind::Select => Self::Select,
        }
    }
}

pub(super) struct PropertyStrings<'a> {
    pub(super) empty: &'a str,
    pub(super) add_prop: &'a str,
    pub(super) add_item: &'a str,
}

impl Cx<'_, '_> {
    pub(super) fn property_panel(
        &mut self,
        open: bool,
        summary: &Inline,
        blocks: &[Block],
        area: Rect,
        env: Env,
        out: &mut Out,
    ) -> Flow {
        let fm = self.style.frontmatter;
        if fm.style == plinth_theme::FrontmatterStyle::Hidden {
            return Flow::default();
        }
        let card_radius = fm.radius.unwrap_or(match fm.style {
            plinth_theme::FrontmatterStyle::Pill => 10.0,
            plinth_theme::FrontmatterStyle::Minimal
            | plinth_theme::FrontmatterStyle::Table
            | plinth_theme::FrontmatterStyle::Raw
            | plinth_theme::FrontmatterStyle::Hidden => 0.0,
        });
        let pill_radius = card_radius.min(5.0);
        let size = self.base * 0.84;
        let pad_x = if fm.style == plinth_theme::FrontmatterStyle::Minimal {
            0.0
        } else {
            self.base.round()
        };
        let header_h = 34.0;
        let header = Rect::new(area.x, area.y, area.w, header_h);
        let card_start = out.items.len();

        let source = matches!(blocks.first(), Some(Block::Code { .. }));
        let table_rows = match blocks.first() {
            Some(Block::Table(_, rows, _)) => rows.as_slice(),
            _ => &[],
        };
        let prop_count = if !table_rows.is_empty() {
            table_rows.len()
        } else {
            summary.links.len().saturating_sub(1)
        };

        // Title zone: disclosure chevron + "属性" + soft borderless count pill.
        let count_str = prop_count.to_string();
        let count_s = size * 0.80;
        let count_pill_w = if prop_count > 0 {
            (self.fonts.measure(FontKind::Ui, count_s, &count_str) + 14.0).ceil()
        } else {
            0.0
        };
        let label_w = self.fonts.measure(FontKind::Ui, size, &summary.text);
        let title_w = (pad_x + 15.0 + label_w + 8.0 + count_pill_w + 8.0).min(header.w);
        let toggle = Rect {
            w: title_w,
            ..header
        };
        link(
            if open { toggle } else { header },
            PropertyControl::Toggle,
            &mut out.items,
        );

        let disclosure = Rect::new(
            header.x + (pad_x - 3.0).max(0.0),
            header.y,
            16.0_f32.min(toggle.w),
            header.h,
        );
        control_icon(
            disclosure,
            if open {
                Control::Collapse
            } else {
                Control::Expand
            },
            self.colors.muted.alpha(0.78),
            &mut out.items,
        );
        let title_x = disclosure.right() + 2.0;
        self.property_text_inset(
            &summary.text,
            Rect::new(
                title_x,
                header.y,
                (label_w + 8.0).min((toggle.right() - title_x).max(0.0)),
                header.h,
            ),
            0.0,
            size,
            self.colors.muted.alpha(0.95),
            &mut out.items,
        );
        if prop_count > 0 {
            let pill_x = title_x + label_w + 6.0;
            if pill_x + count_pill_w <= toggle.right() {
                let pill_h = 17.0;
                let pill = Rect::new(
                    pill_x,
                    header.y + (header.h - pill_h) * 0.5,
                    count_pill_w,
                    pill_h,
                );
                if fm.style != plinth_theme::FrontmatterStyle::Minimal {
                    draw_soft_pill(
                        pill,
                        pill_radius,
                        self.colors.text.alpha(if self.dark { 0.065 } else { 0.05 }),
                        &mut out.items,
                    );
                }
                self.property_text_inset(
                    &count_str,
                    pill,
                    5.0,
                    count_s,
                    self.colors.muted.alpha(0.82),
                    &mut out.items,
                );
            }
        }

        let (toggle_text, cancel_text, tab_fields, tab_yaml, strings) = if source {
            match blocks.last() {
                Some(Block::Paragraph(p)) => (
                    p.text.as_str(),
                    p.links.get(1).map(String::as_str).unwrap_or(""),
                    p.links.get(3).map(String::as_str).unwrap_or("Fields"),
                    p.links.get(4).map(String::as_str).unwrap_or("YAML"),
                    PropertyStrings {
                        empty: p.links.get(2).map(String::as_str).unwrap_or("—"),
                        add_prop: "",
                        add_item: "",
                    },
                ),
                _ => (
                    "",
                    "",
                    "Fields",
                    "YAML",
                    PropertyStrings {
                        empty: "—",
                        add_prop: "",
                        add_item: "",
                    },
                ),
            }
        } else {
            match blocks.last() {
                Some(Block::Paragraph(p)) => (
                    p.text.as_str(),
                    "",
                    p.links.get(4).map(String::as_str).unwrap_or("Fields"),
                    p.links.get(5).map(String::as_str).unwrap_or("YAML"),
                    PropertyStrings {
                        empty: p.links.get(1).map(String::as_str).unwrap_or("—"),
                        add_prop: p.links.get(2).map(String::as_str).unwrap_or("+"),
                        add_item: p.links.get(3).map(String::as_str).unwrap_or("+"),
                    },
                ),
                _ => (
                    "",
                    "",
                    "Fields",
                    "YAML",
                    PropertyStrings {
                        empty: "—",
                        add_prop: "+",
                        add_item: "+",
                    },
                ),
            }
        };

        if open {
            self.draw_header_controls(
                header,
                pad_x,
                title_w,
                size,
                source,
                toggle_text,
                cancel_text,
                tab_fields,
                tab_yaml,
                &mut out.items,
            );
        } else {
            self.draw_collapsed_summary(
                table_rows,
                summary,
                header,
                toggle.right(),
                size,
                &mut out.items,
            );
        }

        let card_h = if open {
            // Whisper divider inset with card padding.
            out.items.push(Item::Fill {
                rect: Rect::new(
                    area.x + pad_x,
                    header.bottom(),
                    (area.w - pad_x * 2.0).max(0.0),
                    1.0,
                ),
                color: self.colors.text.alpha(if self.dark { 0.06 } else { 0.05 }),
                radius: 0.0,
            });

            let body_top = header.bottom() + 6.0;
            let inside = Rect::new(
                area.x + pad_x,
                body_top,
                (area.w - pad_x * 2.0).max(40.0),
                0.0,
            );
            let body_height = match blocks.first() {
                Some(Block::Table(_, rows, _)) => {
                    self.property_rows(rows, inside, env, &strings, out)
                }
                Some(Block::Code { text, .. }) => self.property_source(text, inside, out),
                _ => 0.0,
            };

            if let Some(Block::Paragraph(add)) = blocks
                .get(1)
                .filter(|_| matches!(blocks.first(), Some(Block::Table(..))))
            {
                let gap = if body_height > 0.0 { 4.0 } else { 0.0 };
                let footer_h = (size * 1.9).round().max(26.0);
                let footer = Rect::new(
                    area.x + pad_x,
                    body_top + body_height + gap,
                    (area.w - pad_x * 2.0).max(40.0),
                    footer_h,
                );
                self.draw_footer_add_button(
                    &add.text,
                    PropertyControl::Add,
                    footer,
                    size * 0.94,
                    &mut out.items,
                );
                (footer.bottom() - area.y + 6.0).max(header_h)
            } else {
                (body_top - area.y + body_height + 10.0).max(header_h)
            }
        } else {
            header_h
        };

        let card_rect = Rect::new(area.x, area.y, area.w, card_h);
        match fm.style {
            plinth_theme::FrontmatterStyle::Minimal => {
                if let Some(bg) = self.colors.elements.frontmatter_bg {
                    out.items.insert(
                        card_start,
                        Item::Fill {
                            rect: card_rect,
                            color: bg,
                            radius: card_radius,
                        },
                    );
                }
                let bw = fm.border_width;
                if bw > 0.0 {
                    let rule_color = self
                        .colors
                        .elements
                        .frontmatter_border
                        .unwrap_or(self.colors.border);
                    out.items.push(Item::Fill {
                        rect: Rect::new(card_rect.x, card_rect.y, card_rect.w, bw),
                        color: rule_color,
                        radius: 0.0,
                    });
                    out.items.push(Item::Fill {
                        rect: Rect::new(card_rect.x, card_rect.bottom() - bw, card_rect.w, bw),
                        color: rule_color,
                        radius: 0.0,
                    });
                }
            }
            plinth_theme::FrontmatterStyle::Pill
            | plinth_theme::FrontmatterStyle::Table
            | plinth_theme::FrontmatterStyle::Raw
            | plinth_theme::FrontmatterStyle::Hidden => {
                let bg = self
                    .colors
                    .elements
                    .frontmatter_bg
                    .unwrap_or_else(|| match fm.style {
                        plinth_theme::FrontmatterStyle::Pill => self
                            .colors
                            .text
                            .alpha(if self.dark { 0.036 } else { 0.026 }),
                        plinth_theme::FrontmatterStyle::Table => self.colors.table_head,
                        plinth_theme::FrontmatterStyle::Raw => self.colors.code_block,
                        _ => self.colors.text.alpha(0.03),
                    });
                out.items.insert(
                    card_start,
                    Item::Fill {
                        rect: card_rect,
                        color: bg,
                        radius: card_radius,
                    },
                );
                let bw = fm.border_width;
                if bw > 0.0 {
                    let border_color =
                        self.colors
                            .elements
                            .frontmatter_border
                            .unwrap_or_else(|| match fm.style {
                                plinth_theme::FrontmatterStyle::Pill => self
                                    .colors
                                    .text
                                    .alpha(if self.dark { 0.055 } else { 0.045 }),
                                _ => self.colors.border,
                            });
                    push_styled_border(
                        &mut out.items,
                        card_rect,
                        card_radius,
                        bw,
                        fm.border_style,
                        border_color,
                        self.colors.bevel_light,
                        self.colors.bevel_dark,
                    );
                }
            }
        }

        Flow {
            height: card_h + 12.0,
            ..Flow::default()
        }
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    fn draw_header_controls(
        &mut self,
        header: Rect,
        pad_x: f32,
        title_w: f32,
        size: f32,
        source: bool,
        toggle_text: &str,
        cancel_text: &str,
        tab_fields: &str,
        tab_yaml: &str,
        items: &mut Vec<Item>,
    ) {
        let right_edge = header.right() - pad_x;
        let room = (right_edge - (header.x + title_w + 8.0)).max(0.0);
        if room < 18.0 {
            return;
        }

        let tab_s = size * 0.90;
        let seg_h = 23.0;
        let seg_y = header.y + (header.h - seg_h) * 0.5;
        let tab_pad = 10.0;
        let f_w = (self.fonts.measure(FontKind::Ui, tab_s, tab_fields) + tab_pad * 2.0 + 2.0)
            .ceil()
            .max(42.0);
        let y_w = (self.fonts.measure(FontKind::Ui, tab_s, tab_yaml) + tab_pad * 2.0 + 2.0)
            .ceil()
            .max(46.0);
        let seg_pad = 2.0;
        let seg_w = f_w + y_w + seg_pad * 2.0;

        if room >= seg_w {
            let seg = Rect::new(right_edge - seg_w, seg_y, seg_w, seg_h);
            let seg_r = self
                .style
                .frontmatter
                .radius
                .unwrap_or(
                    if self.style.frontmatter.style == plinth_theme::FrontmatterStyle::Pill {
                        7.0
                    } else {
                        0.0
                    },
                )
                .min(7.0);
            let active_r = seg_r.min(5.5);
            // Soft borderless track matching Plinth `controls::segment_track`.
            items.push(Item::Fill {
                rect: seg,
                color: self
                    .colors
                    .text
                    .alpha(if self.dark { 0.075 } else { 0.052 }),
                radius: seg_r,
            });

            let fields_r = Rect::new(seg.x + seg_pad, seg.y + seg_pad, f_w, seg_h - seg_pad * 2.0);
            let yaml_r = Rect::new(fields_r.right(), fields_r.y, y_w, fields_r.h);
            let active_rect = if source { yaml_r } else { fields_r };
            let (raised, edge) = if self.dark {
                (
                    self.colors.text.alpha(0.13),
                    Color::hex(0xffffff).alpha(0.10),
                )
            } else {
                (Color::hex(0xffffff), Color::hex(0x000000).alpha(0.06))
            };
            items.push(Item::Fill {
                rect: active_rect,
                color: raised,
                radius: active_r,
            });
            items.push(Item::path(rounded_frame(active_rect, active_r), 1.0, edge));

            self.property_text_inset(
                tab_fields,
                fields_r,
                tab_pad,
                tab_s,
                if source {
                    self.colors.muted.alpha(0.82)
                } else {
                    self.colors.text
                },
                items,
            );
            self.property_text_inset(
                tab_yaml,
                yaml_r,
                tab_pad,
                tab_s,
                if source {
                    self.colors.text
                } else {
                    self.colors.muted.alpha(0.82)
                },
                items,
            );

            // Fields mode ONLY emits PropertyControl::Source; source mode emits PropertyControl::Fields + PropertyControl::Cancel.
            if source {
                link(fields_r, PropertyControl::Fields, items);
                if !cancel_text.is_empty() {
                    let cancel_w = self.fonts.measure(FontKind::Ui, tab_s, cancel_text) + 18.0;
                    if room >= seg_w + cancel_w + 6.0 {
                        let cancel_btn = Rect::new(seg.x - cancel_w - 6.0, seg_y, cancel_w, seg_h);
                        link(cancel_btn, PropertyControl::Cancel, items);
                        self.property_text_inset(
                            cancel_text,
                            cancel_btn,
                            7.0,
                            tab_s,
                            self.colors.muted.alpha(0.78),
                            items,
                        );
                    }
                }
            } else {
                link(yaml_r, PropertyControl::Source, items);
            }
            return;
        }

        // Ultra-narrow fallback: keep the toggle link intact.
        let target = if source {
            PropertyControl::Fields
        } else {
            PropertyControl::Source
        };
        let fallback_w = if toggle_text.is_empty() {
            room.min(22.0)
        } else {
            (self.fonts.measure(FontKind::Ui, tab_s, toggle_text) + 14.0).min(room)
        };
        let btn = Rect::new(right_edge - fallback_w, seg_y, fallback_w, seg_h);
        link(btn, target, items);
        control_icon(btn, Control::Source, self.colors.muted.alpha(0.82), items);
    }

    fn property_source(&mut self, text: &str, area: Rect, out: &mut Out) -> f32 {
        let size = self.base * 0.83;
        let line = 20.0;
        let metrics = self.fonts.metrics(FontKind::Mono, size);
        let row = Row {
            room: (area.w - 20.0).max(size),
            size,
            line_h: line,
            ascent: metrics.ascent,
            descent: metrics.descent,
        };
        let max_height = line * 14.0;
        let first = out.items.len();
        let mut top = 8.0;
        let mut state = plinth_syntax::LineState::default();
        for line in text.split('\n') {
            let piece = self.code_piece(line, 0, "", None, &mut state, row);
            for item in &piece.items {
                if let Item::Text { baseline, .. } = item
                    && top + baseline < max_height + 8.0
                {
                    let mut item = item.moved(area.x + 10.0, area.y + top, 0);
                    if let Item::Text { span, .. } = &mut item {
                        *span = None;
                    }
                    out.items.push(item);
                }
            }
            top += piece.height;
            if top >= max_height + 8.0 {
                break;
            }
        }
        let min_h = row.line_h * 3.0;
        let height = top.clamp(min_h, (max_height + 8.0).max(min_h)) + 6.0;
        let box_rect = Rect::new(area.x, area.y + 2.0, area.w, height);
        let box_r = self.frontmatter_inner_radius(8.0);
        out.items.insert(
            first,
            Item::Fill {
                rect: box_rect,
                color: self.colors.text.alpha(if self.dark { 0.045 } else { 0.03 }),
                radius: box_r,
            },
        );
        out.items.insert(
            first + 1,
            Item::path(
                rounded_frame(box_rect, box_r),
                1.0,
                self.colors.text.alpha(if self.dark { 0.06 } else { 0.05 }),
            ),
        );
        link(box_rect, PropertyControl::Raw, &mut out.items);
        height + 4.0
    }

    fn is_pairable_short_scalar(
        &mut self,
        row: &[Inline],
        half_w: f32,
        pair_label_w: f32,
        size: f32,
    ) -> bool {
        let [label, value] = row else {
            return false;
        };
        if value
            .links
            .first()
            .is_some_and(|u| u.starts_with(YAML_NODE))
        {
            return false;
        }
        let kind_token = label.links.first().map(String::as_str).unwrap_or("text");
        let kind = Kind::from_id(kind_token).unwrap_or(Kind::Text);
        if matches!(
            kind,
            Kind::List | Kind::MultiSelect | Kind::Url | Kind::Link
        ) {
            return false;
        }
        if label.text.chars().count() > 16 || value.text.chars().count() > 20 {
            return false;
        }
        let single = value.text.replace(['\r', '\n'], " ");
        if single.starts_with("http://") || single.starts_with("https://") {
            return false;
        }
        let icon_w = (size * 1.9).min(pair_label_w);
        let key_w = self.fonts.measure(FontKind::Ui, size, &label.text);
        if key_w > pair_label_w - icon_w - 8.0 {
            return false;
        }
        let val_room = (half_w - pair_label_w - 28.0).max(0.0);
        let val_w = match kind {
            Kind::Checkbox => 74.0,
            Kind::Select => {
                let chip_label = value.links.get(1).map(String::as_str).unwrap_or("");
                self.fonts.measure(FontKind::Ui, size * 0.94, chip_label) + 20.0
            }
            Kind::Number | Kind::Date => {
                self.fonts.measure(FontKind::Mono, size * 0.92, &single) + 8.0
            }
            _ => self.fonts.measure(FontKind::Ui, size, &single) + 8.0,
        };
        val_w <= val_room
    }

    fn property_rows(
        &mut self,
        rows: &[Vec<Inline>],
        area: Rect,
        env: Env,
        strings: &PropertyStrings<'_>,
        out: &mut Out,
    ) -> f32 {
        let size = self.base * 0.83;
        let height = (size * 2.04).round().max(26.0);
        let max_label_w = (size * 9.5).max(1.0);
        let label_width = (area.w * 0.22).clamp(96.0_f32.min(max_label_w), max_label_w);
        let can_pair = area.w >= 440.0;
        let col_gap = 20.0;
        let half_w = ((area.w - col_gap) * 0.5).floor();
        let pair_label_w = label_width.min((half_w * 0.44).max(80.0));

        let mut y = area.y;
        let mut r = 0usize;
        while r < rows.len() {
            if can_pair
                && r + 1 < rows.len()
                && self.is_pairable_short_scalar(&rows[r], half_w, pair_label_w, size)
                && self.is_pairable_short_scalar(&rows[r + 1], half_w, pair_label_w, size)
            {
                let left_rect = Rect::new(area.x, y, half_w, height);
                let right_rect = Rect::new(
                    area.x + half_w + col_gap,
                    y,
                    area.w - half_w - col_gap,
                    height,
                );
                let h1 = self.draw_scalar_row(
                    &rows[r],
                    left_rect,
                    pair_label_w,
                    size,
                    env,
                    strings,
                    out,
                );
                let h2 = self.draw_scalar_row(
                    &rows[r + 1],
                    right_rect,
                    pair_label_w,
                    size,
                    env,
                    strings,
                    out,
                );
                y += h1.max(h2) + 3.0;
                r += 2;
                continue;
            }

            let row = &rows[r];
            let [label, value] = row.as_slice() else {
                r += 1;
                continue;
            };
            if let Some(encoded) = value.links.first().and_then(|u| u.strip_prefix(YAML_NODE))
                && let Some(node) = YamlNode::decode(encoded)
            {
                let top_index = value.links.get(1).and_then(|s| s.parse::<usize>().ok());
                let path = [PathStep::Key(label.text.clone())];
                let consumed = self.draw_yaml_node_row(
                    &label.text,
                    &node,
                    &path,
                    top_index,
                    area,
                    y,
                    height,
                    label_width,
                    size,
                    strings,
                    out,
                );
                y += consumed + 3.0;
                r += 1;
                continue;
            }

            let consumed = self.draw_scalar_row(
                row,
                Rect::new(area.x, y, area.w, height),
                label_width,
                size,
                env,
                strings,
                out,
            );
            y += consumed + 3.0;
            r += 1;
        }
        (y - area.y - 3.0).max(0.0)
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    fn draw_scalar_row(
        &mut self,
        row: &[Inline],
        row_rect: Rect,
        label_width: f32,
        size: f32,
        env: Env,
        strings: &PropertyStrings<'_>,
        out: &mut Out,
    ) -> f32 {
        let [label, value] = row else {
            return 0.0;
        };
        let (x, y, width, height) = (row_rect.x, row_rect.y, row_rect.w, row_rect.h);
        let kind_token = label.links.first().map(String::as_str).unwrap_or("text");
        let kind = Kind::from_id(kind_token).unwrap_or(Kind::Text);
        let prop_icon = match kind_token {
            KIND_MAP => PropIcon::Map,
            KIND_SEQ => PropIcon::List,
            "null" => PropIcon::Null,
            _ => PropIcon::from(kind),
        };

        let icon = Rect::new(x, y, (size * 1.85).min(label_width), height);
        let name = Rect::new(icon.right(), y, (label_width - icon.w).max(0.0), height);
        let delete_w = height.min(24.0);
        let delete = Rect::new(row_rect.right() - delete_w, y, delete_w, height);
        let cell = Rect::new(name.right(), y, (delete.x - name.right()).max(0.0), height);
        let start = out.items.len();
        let mut row_height = height;
        let index = value
            .links
            .first()
            .and_then(|target| target.parse::<usize>().ok());
        if let Some(index) = index {
            link(
                name,
                PropertyControl::Row(index, RowAction::Name),
                &mut out.items,
            );
            link(
                icon,
                PropertyControl::Row(index, RowAction::Type),
                &mut out.items,
            );
        }
        draw_prop_icon(
            self,
            prop_icon,
            (x + icon.w * 0.45, y + height * 0.5),
            size * 0.82,
            &mut out.items,
        );
        self.property_text(&label.text, name, size, self.colors.muted, &mut out.items);

        if let Some(index) = index {
            if matches!(kind, Kind::List | Kind::MultiSelect) {
                row_height =
                    self.property_list(&value.links[1..], index, cell, size, &mut out.items);
            } else if kind == Kind::Checkbox {
                draw_toggle_switch(
                    self,
                    (cell.x + 6.0, cell.y + cell.h * 0.5),
                    value.text == "☑",
                    true,
                    size,
                    &mut out.items,
                );
            } else if kind == Kind::Select
                && let Some(choice) = value.links.get(1)
            {
                let chip_h = (size + 8.0).round().max(21.0);
                let chip_s = size * 0.94;
                let w = (self.fonts.measure(FontKind::Ui, chip_s, choice) + 18.0)
                    .min((cell.w - 10.0).max(0.0));
                let chip = Rect::new(cell.x + 6.0, cell.y + (cell.h - chip_h) * 0.5, w, chip_h);
                let fg = draw_pastel_chip(self, choice, chip, 6.0, &mut out.items);
                self.property_text_inset(choice, chip, 8.0, chip_s, fg, &mut out.items);
            } else if matches!(kind, Kind::Number | Kind::Date) {
                let text = value.text.replace(['\r', '\n'], " ");
                if text.is_empty() {
                    self.property_text(
                        strings.empty,
                        cell,
                        size,
                        self.colors.muted.alpha(0.45),
                        &mut out.items,
                    );
                } else {
                    self.property_mono_inset(
                        &text,
                        cell,
                        6.0,
                        size * 0.92,
                        env.color,
                        &mut out.items,
                    );
                }
            } else {
                let text = value.text.replace(['\r', '\n'], " ");
                let is_url = kind == Kind::Url
                    || kind == Kind::Link
                    || text.starts_with("http://")
                    || text.starts_with("https://");
                let (text, color) = if text.is_empty() {
                    (strings.empty, self.colors.muted.alpha(0.45))
                } else if is_url {
                    (text.as_str(), self.accent)
                } else {
                    (text.as_str(), env.color)
                };
                self.property_text(text, cell, size, color, &mut out.items);
            }
            link(
                Rect {
                    h: row_height,
                    ..cell
                },
                PropertyControl::Row(index, RowAction::Value),
                &mut out.items,
            );
            link(
                delete,
                PropertyControl::Row(index, RowAction::Delete),
                &mut out.items,
            );
            out.items.insert(
                start,
                Item::Control {
                    rect: Rect::new(x, y, width, row_height),
                    handle: PropertyControl::Row(index, RowAction::Highlight),
                },
            );
        } else {
            self.property_text(&value.text, cell, size, self.colors.muted, &mut out.items);
        }
        row_height
    }

    fn property_list(
        &mut self,
        labels: &[String],
        index: usize,
        cell: Rect,
        size: f32,
        items: &mut Vec<Item>,
    ) -> f32 {
        let gap = 5.0;
        let chip_h = (size + 8.0).round().max(21.0);
        let inset = 6.0;
        let close = (size + 1.0).max(14.0);
        let chip_s = size * 0.94;
        let hash_w = self.fonts.measure(FontKind::Ui, chip_s, "#");
        let mut x = cell.x + inset;
        let mut y = cell.y + (cell.h - chip_h) * 0.5;
        let right = cell.right() - inset;

        for (i, label) in labels.iter().enumerate() {
            let w = (self.fonts.measure(FontKind::Ui, chip_s, label) + hash_w + 11.0 + close)
                .min((right - cell.x - inset).max(0.0));
            if x > cell.x + inset && x + w > right {
                x = cell.x + inset;
                y += cell.h;
            }
            let chip = Rect::new(x, y, w, chip_h);
            let fg = draw_pastel_chip(self, label, chip, 6.0, items);
            if w > hash_w + close + 6.0 {
                self.property_text_inset(
                    "#",
                    Rect::new(chip.x + 6.0, chip.y, hash_w + 3.0, chip.h),
                    0.0,
                    chip_s,
                    fg.alpha(0.55),
                    items,
                );
            }
            let text_x = if w > hash_w + close + 6.0 {
                chip.x + 7.5 + hash_w
            } else {
                chip.x + 5.0
            };
            let text_w = (chip.right() - text_x - close + 2.0).max(0.0);
            self.property_text_inset(
                label,
                Rect::new(text_x, chip.y, text_w, chip.h),
                2.0,
                chip_s,
                fg,
                items,
            );
            let remove_w = (close + 2.0).min(w);
            let remove = Rect::new(chip.right() - remove_w, y, remove_w, chip_h);
            link(
                remove,
                PropertyControl::Row(index, RowAction::RemoveItem(i)),
                items,
            );
            x += w + gap;
        }
        // Keep space to enter an item even after a long chip at the edge of the column.
        let input_width = (cell.w * 0.42).min(size * 8.0);
        if x > cell.x + inset && x + input_width > right {
            x = cell.x + inset;
            y += cell.h;
        }
        let add_w = (right - x).clamp(0.0, chip_h);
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
        let hit = Rect::new(add.x, add.y - (cell.h - chip_h) * 0.5, add.w, cell.h);
        link(hit, PropertyControl::Row(index, RowAction::AddItem), items);
        control_icon(add, Control::Add, self.colors.muted.alpha(0.76), items);
        y - cell.y + chip_h + (cell.h - chip_h) * 0.5
    }

    pub(super) fn frontmatter_inner_radius(&self, default: f32) -> f32 {
        self.style
            .frontmatter
            .radius
            .unwrap_or(
                if self.style.frontmatter.style == plinth_theme::FrontmatterStyle::Pill {
                    default
                } else {
                    0.0
                },
            )
            .min(default)
    }

    pub(super) fn property_text(
        &mut self,
        text: &str,
        rect: Rect,
        size: f32,
        color: Color,
        items: &mut Vec<Item>,
    ) {
        self.property_text_inset(text, rect, 6.0, size, color, items);
    }

    pub(super) fn property_mono_inset(
        &mut self,
        text: &str,
        rect: Rect,
        pad_x: f32,
        size: f32,
        color: Color,
        items: &mut Vec<Item>,
    ) {
        self.property_text_font_inset(FontKind::Mono, text, rect, pad_x, size, color, items);
    }

    pub(super) fn property_text_inset(
        &mut self,
        text: &str,
        rect: Rect,
        pad_x: f32,
        size: f32,
        color: Color,
        items: &mut Vec<Item>,
    ) {
        self.property_text_font_inset(FontKind::Ui, text, rect, pad_x, size, color, items);
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    fn property_text_font_inset(
        &mut self,
        font: FontKind,
        text: &str,
        rect: Rect,
        pad_x: f32,
        size: f32,
        color: Color,
        items: &mut Vec<Item>,
    ) {
        let room = rect.w - pad_x * 2.0;
        if room <= 0.0 {
            return;
        }
        let text: Arc<str> = if self.fonts.measure(font, size, text) <= room {
            text.into()
        } else {
            let mut used = self.fonts.measure(font, size, "…");
            let mut end = 0;
            for (i, ch) in text.char_indices() {
                used += self.fonts.measure(font, size, ch.encode_utf8(&mut [0; 4]));
                if used > room {
                    break;
                }
                end = i + ch.len_utf8();
            }
            format!("{}…", &text[..end]).into()
        };
        let metrics = self.fonts.metrics(font, size);
        items.push(Item::Text {
            x: rect.x + pad_x,
            baseline: rect.y + (rect.h + metrics.ascent - metrics.descent) * 0.5,
            text,
            font,
            faux: Faux::default(),
            size,
            color,
            span: None,
        });
    }
}

/// Borderless soft rounded fill matching Plinth's native surface layering.
pub(super) fn draw_soft_pill(rect: Rect, radius: f32, fill: Color, items: &mut Vec<Item>) {
    items.push(Item::Fill {
        rect,
        color: fill,
        radius,
    });
}

/// Borderless Morandi pastel pill backed by Plinth's [`property_chip_colors`]; returns label color.
pub(super) fn draw_pastel_chip(
    cx: &Cx<'_, '_>,
    label: &str,
    rect: Rect,
    radius: f32,
    items: &mut Vec<Item>,
) -> Color {
    let fm = cx.style.frontmatter;
    let chip_r = fm
        .radius
        .unwrap_or(if fm.style == plinth_theme::FrontmatterStyle::Pill {
            radius
        } else {
            0.0
        })
        .min(radius);
    match fm.style {
        plinth_theme::FrontmatterStyle::Minimal => cx.colors.text.alpha(0.84),
        plinth_theme::FrontmatterStyle::Table | plinth_theme::FrontmatterStyle::Raw => {
            items.push(Item::Fill {
                rect,
                color: cx.colors.text.alpha(if cx.dark { 0.08 } else { 0.06 }),
                radius: chip_r,
            });
            push_styled_border(
                items,
                rect,
                chip_r,
                1.0,
                plinth_theme::BorderStyle::Solid,
                cx.colors.border,
                cx.colors.bevel_light,
                cx.colors.bevel_dark,
            );
            cx.colors.text
        }
        _ => {
            let (fg, bg) = property_chip_colors(label, cx.dark);
            items.push(Item::Fill {
                rect,
                color: bg,
                radius: chip_r,
            });
            fg
        }
    }
}

/// Borderless native Plinth switch matching `controls::switch`, with optional UI boolean label.
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "legacy multi-bool signature; replace when refactoring this module"
)]
pub(super) fn draw_toggle_switch(
    cx: &mut Cx<'_, '_>,
    (x, cy): (f32, f32),
    checked: bool,
    show_label: bool,
    size: f32,
    items: &mut Vec<Item>,
) {
    match cx.style.frontmatter.bool_style {
        plinth_theme::FrontmatterBoolStyle::Text => {
            let label = if checked { "true" } else { "false" };
            let color = if checked {
                cx.colors.text.alpha(0.84)
            } else {
                cx.colors.muted.alpha(0.68)
            };
            cx.property_text_inset(
                label,
                Rect::new(x, cy - 11.0, 44.0, 22.0),
                0.0,
                size * 0.90,
                color,
                items,
            );
            return;
        }
        plinth_theme::FrontmatterBoolStyle::Checkbox => {
            let box_size = 13.0;
            let rect = Rect::new(x, cy - box_size * 0.5, box_size, box_size);
            let r = cx.style.frontmatter.radius.unwrap_or(0.0).min(2.0);
            if checked {
                items.push(Item::Fill {
                    rect,
                    color: cx.accent,
                    radius: r,
                });
                let check = vec![
                    Stroke::Line(rect.x + 3.0, rect.y + 6.8, rect.x + 5.4, rect.y + 9.4),
                    Stroke::Line(rect.x + 5.4, rect.y + 9.4, rect.x + 10.2, rect.y + 3.6),
                ];
                items.push(Item::path(check, 1.6, Color::hex(0xffffff)));
            } else {
                items.push(Item::path(rounded_frame(rect, r), 1.2, cx.colors.border));
            }
            if show_label {
                let label = if checked { "true" } else { "false" };
                let color = if checked {
                    cx.colors.text.alpha(0.78)
                } else {
                    cx.colors.muted.alpha(0.62)
                };
                cx.property_text_inset(
                    label,
                    Rect::new(x + box_size + 6.0, cy - 11.0, 44.0, 22.0),
                    0.0,
                    size * 0.90,
                    color,
                    items,
                );
            }
            return;
        }
        plinth_theme::FrontmatterBoolStyle::Switch => {}
    }
    let w = 26.0;
    let h = 15.0;
    let r = h * 0.5;
    let track = Rect::new(x, cy - r, w, h);
    let track_fill = if checked {
        cx.accent
    } else {
        cx.colors.text.alpha(if cx.dark { 0.16 } else { 0.13 })
    };
    items.push(Item::Fill {
        rect: track,
        color: track_fill,
        radius: r,
    });
    let knob = h - 4.0;
    let knob_x = if checked {
        track.right() - 2.0 - knob
    } else {
        track.x + 2.0
    };
    items.push(Item::Fill {
        rect: Rect::new(knob_x, track.y + 2.0, knob, knob),
        color: Color::hex(0xffffff),
        radius: knob * 0.5,
    });
    if show_label {
        let label = if checked { "true" } else { "false" };
        let color = if checked {
            cx.colors.text.alpha(0.78)
        } else {
            cx.colors.muted.alpha(0.62)
        };
        cx.property_text_inset(
            label,
            Rect::new(x + w + 7.0, cy - 11.0, 44.0, 22.0),
            0.0,
            size * 0.90,
            color,
            items,
        );
    }
}

fn prop_icon_color(icon: PropIcon, cx: &Cx<'_, '_>) -> Color {
    let (light, dark) = match icon {
        PropIcon::Text => return cx.colors.muted.alpha(0.76),
        PropIcon::Null => return cx.colors.muted.alpha(0.48),
        PropIcon::Url | PropIcon::Select => return cx.accent.alpha(0.84),
        PropIcon::Number | PropIcon::Date => (Color::hex(0x9a6700), Color::hex(0xd29922)),
        PropIcon::Bool => (Color::hex(0x1a7f37), Color::hex(0x3fb950)),
        PropIcon::List => (Color::hex(0x2b6f78), Color::hex(0x5fb3bd)),
        PropIcon::Map => (Color::hex(0x6e4eb5), Color::hex(0xa78bfa)),
    };
    if cx.dark { dark } else { light }.alpha(0.76)
}

/// Delicate, subtly tinted Plinth-native semantic icon beside each property key.
pub(super) fn draw_prop_icon(
    cx: &Cx<'_, '_>,
    kind: PropIcon,
    (x, y): (f32, f32),
    size: f32,
    items: &mut Vec<Item>,
) {
    let s = size / 2.0;
    let color = prop_icon_color(kind, cx);
    let line = |ax: f32, ay: f32, bx: f32, by: f32| {
        Stroke::Line(x + ax * s, y + ay * s, x + bx * s, y + by * s)
    };
    let strokes = match kind {
        // Editorial 3-line paragraph marks
        PropIcon::Text => vec![
            line(-0.74, -0.48, 0.74, -0.48),
            line(-0.74, 0.0, 0.50, 0.0),
            line(-0.74, 0.48, 0.62, 0.48),
        ],
        PropIcon::Number => vec![
            line(-0.24, -0.76, -0.46, 0.76),
            line(0.46, -0.76, 0.24, 0.76),
            line(-0.74, -0.24, 0.78, -0.24),
            line(-0.78, 0.24, 0.74, 0.24),
        ],
        // Mini rounded toggle-switch capsule icon
        PropIcon::Bool => vec![
            line(-0.56, -0.42, 0.56, -0.42),
            line(-0.56, 0.42, 0.56, 0.42),
            Stroke::Circle(x - 0.56 * s, y, s * 0.42),
            Stroke::Circle(x + 0.56 * s, y, s * 0.42),
            Stroke::Circle(x + 0.46 * s, y, s * 0.18),
        ],
        PropIcon::Date => vec![
            line(-0.78, -0.58, 0.78, -0.58),
            line(0.78, -0.58, 0.78, 0.74),
            line(0.78, 0.74, -0.78, 0.74),
            line(-0.78, 0.74, -0.78, -0.58),
            line(-0.78, -0.14, 0.78, -0.14),
            line(-0.40, -0.84, -0.40, -0.38),
            line(0.40, -0.84, 0.40, -0.38),
        ],
        PropIcon::Url => vec![
            line(-0.68, 0.68, 0.62, -0.62),
            line(-0.12, -0.62, 0.62, -0.62),
            line(0.62, -0.62, 0.62, 0.12),
        ],
        // Stacked dot-and-bar list glyph
        PropIcon::List => vec![
            Stroke::Circle(x - 0.62 * s, y - 0.48 * s, s * 0.16),
            line(-0.24, -0.48, 0.74, -0.48),
            Stroke::Circle(x - 0.62 * s, y, s * 0.16),
            line(-0.24, 0.0, 0.74, 0.0),
            Stroke::Circle(x - 0.62 * s, y + 0.48 * s, s * 0.16),
            line(-0.24, 0.48, 0.52, 0.48),
        ],
        PropIcon::Select => vec![
            Stroke::Circle(x, y, s * 0.78),
            line(-0.32, -0.10, 0.0, 0.24),
            line(0.0, 0.24, 0.32, -0.10),
        ],
        // Indented nested-blocks hierarchy glyph
        PropIcon::Map => vec![
            line(-0.74, -0.52, 0.68, -0.52),
            line(-0.46, -0.52, -0.46, 0.50),
            line(-0.46, 0.02, 0.74, 0.02),
            line(-0.46, 0.50, 0.52, 0.50),
        ],
        PropIcon::Null => vec![line(-0.54, 0.0, 0.54, 0.0)],
    };
    items.push(Item::path(strokes, 1.2, color));
}

#[derive(Clone, Copy)]
pub(super) enum Control {
    Collapse,
    Expand,
    Source,
    Add,
}

pub(super) fn control_icon(rect: Rect, icon: Control, color: Color, items: &mut Vec<Item>) {
    if rect.w < 10.0 || rect.h < 10.0 {
        return;
    }
    let x = (rect.x + rect.w * 0.5).round();
    let y = (rect.y + rect.h * 0.5).round();
    let line = |a, b, c, d| Stroke::Line(x + a, y + b, x + c, y + d);
    let strokes = match icon {
        Control::Collapse => vec![line(-3.5, -1.5, 0.0, 2.0), line(0.0, 2.0, 3.5, -1.5)],
        Control::Expand => vec![line(-1.5, -3.5, 2.0, 0.0), line(2.0, 0.0, -1.5, 3.5)],
        Control::Add => vec![line(-3.5, 0.0, 3.5, 0.0), line(0.0, -3.5, 0.0, 3.5)],
        Control::Source => vec![
            line(-2.2, -3.2, -5.0, 0.0),
            line(-5.0, 0.0, -2.2, 3.2),
            line(-0.8, 3.8, 0.8, -3.8),
            line(2.2, -3.2, 5.0, 0.0),
            line(5.0, 0.0, 2.2, 3.2),
        ],
    };
    items.push(Item::path(strokes, 1.2, color));
}

pub(super) fn link(rect: Rect, handle: PropertyControl, items: &mut Vec<Item>) {
    if rect.w > 0.0 && rect.h > 0.0 {
        items.push(Item::Control { rect, handle });
    }
}
