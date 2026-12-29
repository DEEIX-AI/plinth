//! Embedded Obsidian Bases (`.base`) layout inside Markdown previews (`![[file.base]]`,
//! `![[file.base#View]]`, and fenced ```` ```base ```` blocks).

mod cards;
mod list;
mod table;

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

use plinth_i18n::t;
use plinth_markdown::base::{CellValue, EvaluatedView, FileProp, PropRef, SummaryOp, ViewKind};
use plinth_markdown::note_links::LinkTarget;
use plinth_render::{Color, Faux, FontKind, Rect, Stroke};

use super::{
    Cx, Flow, Item, Out, PreviewAction, SourceBlockKind, property_chip_colors, rounded_frame,
};

pub(super) const MAX_EMBED_ROWS: usize = 25;
const CARD_RADIUS: f32 = 8.0;
const HEADER_H: f32 = 34.0;
// Leave room for the source toggle painted over the top-right corner on hover.
const SOURCE_INSET: f32 = 38.0;
pub(super) const TABLE_HEADER_H: f32 = 30.0;
pub(super) const TABLE_ROW_H: f32 = 30.0;
pub(super) const GROUP_H: f32 = 26.0;
pub(super) const SUMMARY_H: f32 = 28.0;
pub(super) const LIST_ROW_H: f32 = 30.0;
const FOOTER_H: f32 = 26.0;

/// Pre-evaluated embedded Base view passed from the host application into `plinth-typeset`.
#[derive(Clone, Debug)]
pub struct BaseEmbedData {
    /// Stable identifier for tracking per-embed active view tab state.
    pub embed_key: String,
    /// Display title shown when the embed only has one view tab.
    pub title: String,
    /// Optional path/target for opening the backing `.base` file in an editor tab.
    pub source_url: Option<String>,
    /// All view tabs `(name, kind)` defined in the `.base` spec.
    pub views: Vec<(String, ViewKind)>,
    /// Active view index in [`Self::views`].
    pub active_view: usize,
    /// Active layout kind (`Table`, `Cards`, or `List`).
    pub view_kind: ViewKind,
    /// Optional target card width (for `Cards` views).
    pub card_size: Option<u32>,
    /// Saved column widths keyed by canonical property key.
    pub column_sizes: BTreeMap<String, u32>,
    /// Evaluated view data (columns, grouped rows, summaries).
    pub evaluated: EvaluatedView,
    /// Pre-resolved cover image paths keyed by raw cover string from
    /// [`plinth_markdown::base::EvaluatedRow::cover`].
    pub cover_paths: HashMap<String, PathBuf>,
}

/// Resolution result for an inline ```` ```base ```` block or `![[...base]]` file embed.
#[derive(Clone, Debug)]
pub enum BaseEmbedResult {
    /// Successfully parsed and evaluated Base view.
    Ready(Box<BaseEmbedData>),
    /// Unresolved file reference in a standalone note.
    NeedsWorkspace(String),
    /// Parse error or missing `.base` target.
    Error {
        /// Short title for the card header.
        title: String,
        /// Human-readable error message.
        message: String,
        /// Optional path/target allowing the user to open the backing `.base` file to fix it.
        source_url: Option<String>,
    },
}

/// Read-only host resolver invoked by [`Cx`] when laying out embedded Base blocks.
pub trait BaseEmbedResolver {
    /// Resolve an inline ```` ```base ```` fenced code block against the current workspace records
    /// and host `this` note.
    fn resolve_inline(&self, yaml: &str) -> BaseEmbedResult;

    /// Resolve a `![[target.base]]` or `![[target.base#View]]` file embed.
    fn resolve_file(&self, target: &str, view_name: Option<&str>) -> BaseEmbedResult;
}

impl Cx<'_, '_> {
    pub(super) fn base_embed_inline(
        &mut self,
        yaml: &str,
        x: f32,
        y: f32,
        width: f32,
        out: &mut Out,
    ) -> Option<Flow> {
        let resolver = self.base_embeds?;
        let res = resolver.resolve_inline(yaml);
        Some(self.layout_base_embed(res, x, y, width, out))
    }

    pub(super) fn base_embed_file(
        &mut self,
        target: &str,
        view_name: Option<&str>,
        x: f32,
        y: f32,
        width: f32,
        out: &mut Out,
    ) -> Option<Flow> {
        let resolver = self.base_embeds?;
        let res = resolver.resolve_file(target, view_name);
        Some(self.layout_base_embed(res, x, y, width, out))
    }

    fn layout_base_embed(
        &mut self,
        result: BaseEmbedResult,
        x: f32,
        y: f32,
        width: f32,
        out: &mut Out,
    ) -> Flow {
        let width = width.max(120.0);
        match result {
            BaseEmbedResult::Error {
                title,
                message,
                source_url,
            } => self.layout_embed_error(
                &title,
                &message,
                source_url.as_deref().map(|url| {
                    (
                        t!("base-embed-open"),
                        PreviewAction::BaseOpen(Arc::from(url)),
                    )
                }),
                x,
                y,
                width,
                out,
            ),
            BaseEmbedResult::NeedsWorkspace(target) => self.layout_embed_error(
                &target,
                t!("base-embed-no-workspace"),
                Some((
                    t!("base-embed-open-workspace"),
                    PreviewAction::BaseOpenWorkspace,
                )),
                x,
                y,
                width,
                out,
            ),
            BaseEmbedResult::Ready(data) => self.layout_embed_ready(&data, x, y, width, out),
        }
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    fn layout_embed_error(
        &mut self,
        title: &str,
        message: &str,
        button: Option<(&str, PreviewAction)>,
        x: f32,
        y: f32,
        width: f32,
        out: &mut Out,
    ) -> Flow {
        let size = (self.base * 0.85).round();
        let pad_x = 12.0;
        let top_h = HEADER_H;
        let body_h = 44.0;
        let total_h = top_h + body_h;

        out.items.push(Item::Corners {
            rect: Rect::new(x, y, width, top_h),
            color: self.colors.table_head,
            radii: [CARD_RADIUS, CARD_RADIUS, 0.0, 0.0],
        });
        out.items.push(Item::Fill {
            rect: Rect::new(x + 1.0, y + top_h - 1.0, width - 2.0, 1.0),
            color: self.colors.table_line,
            radius: 0.0,
        });

        let open_w = if let Some((lbl, action)) = button {
            let available = (width - SOURCE_INSET - pad_x - 20.0).max(0.0);
            let fitted = self.fit_embed_text(FontKind::Ui, size, lbl, available);
            let w = self.fonts.measure(FontKind::Ui, size, &fitted) + 12.0;
            let r = Rect::new(x + width - SOURCE_INSET - w, y + 5.0, w, top_h - 10.0);
            self.push_embed_text(&fitted, r.x + 6.0, r, size, false, self.colors.link, out);
            out.items.push(Item::Action { rect: r, action });
            w + 8.0
        } else {
            0.0
        };

        let title_r = Rect::new(
            x + pad_x,
            y,
            (width - pad_x - SOURCE_INSET - open_w).max(0.0),
            top_h,
        );
        let fitted_title = self.fit_embed_text(FontKind::Ui, size, title, title_r.w);
        self.push_embed_text(
            &fitted_title,
            title_r.x,
            title_r,
            size,
            true,
            self.colors.text,
            out,
        );

        let msg_r = Rect::new(x + pad_x, y + top_h, width - pad_x * 2.0, body_h);
        let fitted_msg = self.fit_embed_text(FontKind::Ui, size, message, msg_r.w);
        let err_col = Color::hex(if self.dark { 0xf48771 } else { 0xb5342a });
        self.push_embed_text(&fitted_msg, msg_r.x, msg_r, size, false, err_col, out);

        out.items.push(Item::path(
            rounded_frame(Rect::new(x, y, width, total_h), CARD_RADIUS),
            1.0,
            self.colors.table_frame,
        ));
        self.push_source_target(
            out,
            Rect::new(x, y, width, total_h),
            0..u32::MAX,
            SourceBlockKind::Base,
            Arc::from(""),
        );
        Flow {
            height: total_h,
            first_baseline: None,
            first_marker_baseline: None,
        }
    }

    fn layout_embed_ready(
        &mut self,
        data: &BaseEmbedData,
        x: f32,
        y: f32,
        width: f32,
        out: &mut Out,
    ) -> Flow {
        let size = (self.base * 0.85).round();
        let small = (size * 0.90).round();
        let pad_x = 12.0;

        // Card header bar.
        out.items.push(Item::Corners {
            rect: Rect::new(x, y, width, HEADER_H),
            color: self.colors.table_head,
            radii: [CARD_RADIUS, CARD_RADIUS, 0.0, 0.0],
        });
        out.items.push(Item::Fill {
            rect: Rect::new(x + 1.0, y + HEADER_H - 1.0, width - 2.0, 1.0),
            color: self.colors.table_line,
            radius: 0.0,
        });

        let mut right_limit = x + width - SOURCE_INSET;
        if let Some(url) = &data.source_url {
            let lbl = t!("base-embed-open");
            let w = self.fonts.measure(FontKind::Ui, small, lbl) + 10.0;
            let r = Rect::new(right_limit - w, y + 6.0, w, HEADER_H - 12.0);
            self.push_embed_text(lbl, r.x + 5.0, r, small, false, self.colors.link, out);
            out.items.push(Item::Action {
                rect: r,
                action: PreviewAction::BaseOpen(Arc::from(url.as_str())),
            });
            right_limit = r.x - 6.0;
        }

        let count_lbl = t!("base-item-count", count = data.evaluated.total_rows);
        let count_w = self.fonts.measure(FontKind::Ui, small, &count_lbl);
        if right_limit - count_w > x + pad_x + 100.0 {
            let cr = Rect::new(right_limit - count_w, y, count_w, HEADER_H);
            self.push_embed_text(&count_lbl, cr.x, cr, small, false, self.colors.muted, out);
            right_limit = cr.x - 10.0;
        }

        if data.views.len() > 1 {
            let mut tx = x + pad_x;
            // When the full tab strip cannot fit, keep a reachable next view,
            // including when the current view has no rows.
            let room = (right_limit - tx).max(0.0);
            let needed: f32 = data
                .views
                .iter()
                .map(|(name, _)| {
                    (self.fonts.measure(FontKind::Ui, small, name) + 14.0).ceil() + 4.0
                })
                .sum();
            let compact = needed - 4.0 > room;
            for (idx, (name, _)) in data.views.iter().enumerate() {
                if compact && idx != (data.active_view + 1) % data.views.len() {
                    continue;
                }
                let label = if compact {
                    format!("→ {name}")
                } else {
                    name.clone()
                };
                let text = self.fit_embed_text(FontKind::Ui, small, &label, (room - 14.0).max(0.0));
                let tw = self.fonts.measure(FontKind::Ui, small, &text);
                let pw = (tw + 14.0).ceil().min(room);
                let pr = Rect::new(tx, y + 6.0, pw, HEADER_H - 12.0);
                let active = idx == data.active_view;
                if active {
                    out.items.push(Item::Fill {
                        rect: pr,
                        color: self.colors.code_inline,
                        radius: 5.0,
                    });
                }
                self.push_embed_text(
                    &text,
                    pr.x + 7.0,
                    pr,
                    small,
                    active,
                    if active {
                        self.colors.text
                    } else {
                        self.colors.muted
                    },
                    out,
                );
                if !active {
                    out.items.push(Item::Action {
                        rect: pr,
                        action: PreviewAction::BaseSwitchView {
                            embed_key: Arc::from(data.embed_key.as_str()),
                            view_idx: idx,
                        },
                    });
                }
                tx = pr.right() + 4.0;
            }
        } else {
            let title = if !data.title.is_empty() {
                data.title.as_str()
            } else {
                data.views.first().map_or("", |(n, _)| n.as_str())
            };
            let room = (right_limit - (x + pad_x)).max(20.0);
            let fitted = self.fit_embed_text(FontKind::Ui, size, title, room);
            let tr = Rect::new(x + pad_x, y, room, HEADER_H);
            self.push_embed_text(&fitted, tr.x, tr, size, true, self.colors.text, out);
        }

        let mut cur_y = y + HEADER_H;
        let eval = &data.evaluated;
        if eval.total_rows == 0 {
            let empty_r = Rect::new(x + pad_x, cur_y, width - pad_x * 2.0, 44.0);
            self.push_embed_text(
                t!("base-empty"),
                empty_r.x,
                empty_r,
                small,
                false,
                self.colors.muted,
                out,
            );
            cur_y += 44.0;
        } else {
            let displayed = match data.view_kind {
                ViewKind::Table => {
                    let (h, shown) =
                        self.layout_embed_table(data, x, cur_y, width, size, small, out);
                    cur_y += h;
                    shown
                }
                ViewKind::Cards => {
                    let (h, shown) =
                        self.layout_embed_cards(data, x, cur_y, width, size, small, out);
                    cur_y += h;
                    shown
                }
                ViewKind::List => {
                    let (h, shown) =
                        self.layout_embed_list(data, x, cur_y, width, size, small, out);
                    cur_y += h;
                    shown
                }
            };
            if displayed < eval.total_rows {
                let more = t!("base-embed-more", count = eval.total_rows - displayed);
                let mr = Rect::new(x + pad_x, cur_y, width - pad_x * 2.0, FOOTER_H);
                out.items.push(Item::Fill {
                    rect: Rect::new(x + 1.0, cur_y, width - 2.0, 1.0),
                    color: self.colors.table_line,
                    radius: 0.0,
                });
                self.push_embed_text(&more, mr.x, mr, small, false, self.colors.muted, out);
                cur_y += FOOTER_H;
            }
        }

        let total_h = cur_y - y + 1.0;
        out.items.push(Item::path(
            rounded_frame(Rect::new(x, y, width, total_h), CARD_RADIUS),
            1.0,
            self.colors.table_frame,
        ));
        self.push_source_target(
            out,
            Rect::new(x, y, width, total_h),
            0..u32::MAX,
            SourceBlockKind::Base,
            Arc::from(""),
        );
        Flow {
            height: total_h,
            first_baseline: None,
            first_marker_baseline: None,
        }
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    fn push_embed_cell(
        &mut self,
        cell: Rect,
        col: &plinth_markdown::base::EvaluatedColumn,
        val: &CellValue,
        text: &str,
        rel_path: &str,
        size: f32,
        small: f32,
        out: &mut Out,
    ) {
        let is_name = matches!(col.prop, PropRef::File(FileProp::Name));
        if is_name {
            let room = (cell.w - 16.0).max(0.0);
            let fitted = self.fit_embed_text(FontKind::Ui, size, text, room);
            let lr = Rect::new(cell.x + 8.0, cell.y, room, cell.h);
            self.push_embed_text(&fitted, lr.x, lr, size, false, self.colors.link, out);
            out.items.push(Item::Action {
                rect: lr,
                action: PreviewAction::BaseOpenNote(Arc::from(rel_path)),
            });
            return;
        }
        match val {
            CellValue::Bool(checked) => {
                let sz = 13.0;
                let bx = (cell.x + (cell.w - sz) / 2.0).round();
                let by = (cell.y + (cell.h - sz) / 2.0).round();
                let box_rect = Rect::new(bx, by, sz, sz);
                if *checked {
                    out.items.push(Item::Fill {
                        rect: box_rect,
                        color: self.accent,
                        radius: 3.0,
                    });
                    let check_fg = if self.dark {
                        Color::hex(0x111111)
                    } else {
                        Color::hex(0xffffff)
                    };
                    out.items.push(Item::path(
                        vec![
                            Stroke::Line(bx + 3.0, by + 6.8, bx + 5.6, by + 9.4),
                            Stroke::Line(bx + 5.6, by + 9.4, bx + 10.2, by + 3.8),
                        ],
                        1.5,
                        check_fg,
                    ));
                } else {
                    out.items.push(Item::path(
                        rounded_frame(box_rect, 3.0),
                        1.1,
                        self.colors.muted,
                    ));
                }
                if let Some(prop_name) = col.prop.note_key() {
                    let next = if *checked { "false" } else { "true" };
                    out.items.push(Item::Action {
                        rect: cell,
                        action: PreviewAction::BaseToggleCheck {
                            rel_path: Arc::from(rel_path),
                            property: Arc::from(prop_name),
                            next_value: Arc::from(next),
                        },
                    });
                }
            }
            CellValue::Number(_) => {
                let room = (cell.w - 16.0).max(0.0);
                let fitted = self.fit_embed_text(FontKind::Mono, small, text, room);
                let tw = self.fonts.measure(FontKind::Mono, small, &fitted);
                let tx = (cell.right() - 8.0 - tw).max(cell.x + 8.0);
                self.push_embed_text_font(
                    &fitted,
                    tx,
                    cell,
                    FontKind::Mono,
                    small,
                    false,
                    self.colors.text,
                    out,
                );
            }
            CellValue::Date(d) => {
                let room = (cell.w - 16.0).max(0.0);
                let fitted = self.fit_embed_text(FontKind::Mono, small, d, room);
                self.push_embed_text_font(
                    &fitted,
                    cell.x + 8.0,
                    cell,
                    FontKind::Mono,
                    small,
                    false,
                    self.colors.muted,
                    out,
                );
            }
            CellValue::Link(target) => {
                let room = (cell.w - 16.0).max(0.0);
                let fitted = self.fit_embed_text(FontKind::Ui, small, target, room);
                let lr = Rect::new(cell.x + 8.0, cell.y, room, cell.h);
                self.push_embed_text(&fitted, lr.x, lr, small, false, self.colors.link, out);
                out.items.push(Item::Link {
                    rect: lr,
                    target: LinkTarget::Wiki(target.clone()),
                    underline: None,
                });
            }
            CellValue::List(items) if !items.is_empty() => {
                let mut px = cell.x + 6.0;
                let max_x = cell.right() - 6.0;
                for item in items {
                    let avail = max_x - px;
                    if avail < 22.0 {
                        break;
                    }
                    let fit =
                        self.fit_embed_text(FontKind::Ui, small, item, (avail - 10.0).max(0.0));
                    let tw = self.fonts.measure(FontKind::Ui, small, &fit);
                    let pw = (tw + 10.0).min(avail);
                    let pr = Rect::new(px, cell.y + 5.0, pw, cell.h - 10.0);
                    let (fg, bg) = property_chip_colors(&fit, self.dark);
                    out.items.push(Item::Fill {
                        rect: pr,
                        color: bg,
                        radius: 4.0,
                    });
                    self.push_embed_text(&fit, pr.x + 5.0, pr, small, false, fg, out);
                    px = pr.right() + 4.0;
                }
            }
            _ => {
                let room = (cell.w - 16.0).max(0.0);
                let fitted = self.fit_embed_text(FontKind::Ui, small, text, room);
                self.push_embed_text(
                    &fitted,
                    cell.x + 8.0,
                    cell,
                    small,
                    false,
                    self.colors.muted,
                    out,
                );
            }
        }
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    fn push_embed_compact_val(
        &mut self,
        rect: Rect,
        col: &plinth_markdown::base::EvaluatedColumn,
        val: &CellValue,
        text: &str,
        rel_path: &str,
        small: f32,
        out: &mut Out,
    ) {
        match val {
            CellValue::Bool(checked) => {
                let sz = 12.0;
                let by = (rect.y + (rect.h - sz) / 2.0).round();
                let br = Rect::new(rect.x, by, sz, sz);
                if *checked {
                    out.items.push(Item::Fill {
                        rect: br,
                        color: self.accent,
                        radius: 3.0,
                    });
                } else {
                    out.items
                        .push(Item::path(rounded_frame(br, 3.0), 1.1, self.colors.muted));
                }
                if let Some(prop_name) = col.prop.note_key() {
                    let next = if *checked { "false" } else { "true" };
                    out.items.push(Item::Action {
                        rect,
                        action: PreviewAction::BaseToggleCheck {
                            rel_path: Arc::from(rel_path),
                            property: Arc::from(prop_name),
                            next_value: Arc::from(next),
                        },
                    });
                }
            }
            _ => {
                let fitted = self.fit_embed_text(FontKind::Ui, small, text, rect.w);
                self.push_embed_text(&fitted, rect.x, rect, small, false, self.colors.text, out);
            }
        }
    }

    fn measure_embed_columns(
        &mut self,
        data: &BaseEmbedData,
        avail_w: f32,
        small: f32,
    ) -> Vec<f32> {
        let eval = &data.evaluated;
        let mut widths: Vec<f32> = eval
            .columns
            .iter()
            .enumerate()
            .map(|(col_idx, col)| {
                if let Some(&saved) = data.column_sizes.get(&col.key) {
                    return (saved as f32).clamp(54.0, 320.0);
                }
                let mut w = self.fonts.measure(FontKind::Ui, small, &col.label) + 20.0;
                for group in &eval.groups {
                    for row in group.rows.iter().take(MAX_EMBED_ROWS) {
                        let txt = &row.cells[col_idx].text;
                        if !txt.is_empty() {
                            w = w.max(self.fonts.measure(FontKind::Ui, small, txt) + 20.0);
                        }
                    }
                }
                w.clamp(62.0, 240.0)
            })
            .collect();

        let total: f32 = widths.iter().sum();
        if total < avail_w && !widths.is_empty() {
            let extra = (avail_w - total) / widths.len() as f32;
            for w in &mut widths {
                *w += extra;
            }
        }
        widths
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    fn push_embed_text(
        &mut self,
        text: &str,
        x: f32,
        rect: Rect,
        size: f32,
        bold: bool,
        color: Color,
        out: &mut Out,
    ) {
        self.push_embed_text_font(text, x, rect, FontKind::Ui, size, bold, color, out);
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    fn push_embed_text_font(
        &mut self,
        text: &str,
        x: f32,
        rect: Rect,
        font: FontKind,
        size: f32,
        bold: bool,
        color: Color,
        out: &mut Out,
    ) {
        if text.is_empty() {
            return;
        }
        let m = self.fonts.metrics(font, size);
        let baseline = rect.y + (rect.h - m.ascent - m.descent) / 2.0 + m.ascent;
        out.items.push(Item::Text {
            x,
            baseline,
            text: Arc::from(text),
            font,
            faux: Faux {
                bold,
                ..Faux::default()
            },
            size,
            color,
            span: None,
        });
    }

    pub(super) fn fit_embed_text(
        &mut self,
        font: FontKind,
        size: f32,
        text: &str,
        max_w: f32,
    ) -> String {
        if max_w <= 0.0 || text.is_empty() {
            return String::new();
        }
        if self.fonts.measure(font, size, text) <= max_w {
            return text.to_owned();
        }
        let ell = "…";
        let ell_w = self.fonts.measure(font, size, ell);
        if ell_w >= max_w {
            return String::new();
        }
        let mut out = String::new();
        let mut w = 0.0_f32;
        for ch in text.chars() {
            let mut buf = [0u8; 4];
            let s = ch.encode_utf8(&mut buf);
            let cw = self.fonts.measure(font, size, s);
            if w + cw + ell_w > max_w {
                break;
            }
            out.push(ch);
            w += cw;
        }
        out.push('…');
        out
    }
}

pub(super) fn is_embed_numeric_col(eval: &EvaluatedView, col_idx: usize) -> bool {
    eval.groups.iter().flat_map(|g| &g.rows).any(|row| {
        matches!(
            row.cells.get(col_idx).map(|c| &c.value),
            Some(CellValue::Number(_))
        )
    })
}

/// 返回 Base 汇总运算在脚注/标签栏显示用的简短本地化标签。
pub fn summary_short_label(op: SummaryOp) -> &'static str {
    match op {
        SummaryOp::Count => t!("base-summary-count"),
        SummaryOp::Empty => t!("base-summary-empty"),
        SummaryOp::Filled => t!("base-summary-filled"),
        SummaryOp::Unique => t!("base-summary-unique"),
        SummaryOp::Sum => t!("base-summary-sum"),
        SummaryOp::Average => t!("base-summary-average"),
        SummaryOp::Min => t!("base-summary-min"),
        SummaryOp::Max => t!("base-summary-max"),
        SummaryOp::Median => t!("base-summary-median"),
        SummaryOp::Range => t!("base-summary-range"),
        SummaryOp::Checked => t!("base-summary-checked"),
        SummaryOp::Unchecked => t!("base-summary-unchecked"),
    }
}
