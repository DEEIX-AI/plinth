//! Embedded Obsidian Bases (`.base`) layout inside Markdown previews (`![[file.base]]`,
//! `![[file.base#View]]`, and fenced ```` ```base ```` blocks).

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

use plinth_i18n::t;
use plinth_markdown::base::{CellValue, EvaluatedView, FileProp, PropRef, SummaryOp, ViewKind};
use plinth_markdown::note_links::WIKI_TARGET;
use plinth_render::{Color, Faux, FontKind, Rect, Stroke};

use super::{
    Cx, Flow, ImageStatus, Item, Out, SCROLL_BAR_ROOM, Scroller, property_chip_colors,
    rounded_frame,
};

/// Internal action URL prefix for switching views on an embedded Base card (`<embed_key>\0<idx>`).
pub const BASE_EMBED_VIEW: &str = "\u{1}base-view:";
/// Internal action URL prefix for toggling a checkbox inside an embedded Base (`<rel_path>\0<prop>\0<true|false>`).
pub const BASE_EMBED_CHECK: &str = "\u{1}base-check:";
/// Internal action URL prefix for opening the backing `.base` file (`<rel_or_target>`).
pub const BASE_EMBED_OPEN: &str = "\u{1}base-open:";
/// Internal action URL prefix for opening a workspace note row inside an embedded Base (`<rel_path>`).
pub const BASE_EMBED_NOTE: &str = "\u{1}base-note:";

const MAX_EMBED_ROWS: usize = 25;
const CARD_RADIUS: f32 = 8.0;
const HEADER_H: f32 = 34.0;
const TABLE_HEADER_H: f32 = 30.0;
const TABLE_ROW_H: f32 = 30.0;
const GROUP_H: f32 = 26.0;
const SUMMARY_H: f32 = 28.0;
const LIST_ROW_H: f32 = 30.0;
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
            } => self.layout_embed_error(&title, &message, source_url.as_deref(), x, y, width, out),
            BaseEmbedResult::Ready(data) => self.layout_embed_ready(&data, x, y, width, out),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn layout_embed_error(
        &mut self,
        title: &str,
        message: &str,
        source_url: Option<&str>,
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

        let open_w = if let Some(url) = source_url {
            let lbl = t!("base-embed-open");
            let w = self.frame.measure(FontKind::Ui, size, lbl) + 12.0;
            let r = Rect::new(x + width - pad_x - w, y + 5.0, w, top_h - 10.0);
            self.push_embed_text(lbl, r.x + 6.0, r, size, false, self.colors.link, out);
            out.items.push(Item::Link {
                rect: r,
                url: format!("{BASE_EMBED_OPEN}{url}").into(),
                underline: None,
            });
            w + 8.0
        } else {
            0.0
        };

        let title_r = Rect::new(
            x + pad_x,
            y,
            (width - pad_x * 2.0 - open_w).max(20.0),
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

        let mut right_limit = x + width - pad_x;
        if let Some(url) = &data.source_url {
            let lbl = t!("base-embed-open");
            let w = self.frame.measure(FontKind::Ui, small, lbl) + 10.0;
            let r = Rect::new(right_limit - w, y + 6.0, w, HEADER_H - 12.0);
            self.push_embed_text(lbl, r.x + 5.0, r, small, false, self.colors.link, out);
            out.items.push(Item::Link {
                rect: r,
                url: format!("{BASE_EMBED_OPEN}{url}").into(),
                underline: None,
            });
            right_limit = r.x - 6.0;
        }

        let count_lbl = t!("base-item-count", count = data.evaluated.total_rows);
        let count_w = self.frame.measure(FontKind::Ui, small, &count_lbl);
        if right_limit - count_w > x + pad_x + 40.0 {
            let cr = Rect::new(right_limit - count_w, y, count_w, HEADER_H);
            self.push_embed_text(&count_lbl, cr.x, cr, small, false, self.colors.muted, out);
            right_limit = cr.x - 10.0;
        }

        if data.views.len() > 1 {
            let mut tx = x + pad_x;
            for (idx, (name, _)) in data.views.iter().enumerate() {
                let tw = self.frame.measure(FontKind::Ui, small, name);
                let pw = (tw + 14.0).ceil();
                if tx + pw > right_limit {
                    break;
                }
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
                    name,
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
                    out.items.push(Item::Link {
                        rect: pr,
                        url: format!("{BASE_EMBED_VIEW}{}\0{idx}", data.embed_key).into(),
                        underline: None,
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
        Flow {
            height: total_h,
            first_baseline: None,
            first_marker_baseline: None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn layout_embed_table(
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
                let tw = self.frame.measure(FontKind::Ui, small, &fitted);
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
                    let tw = self.frame.measure(FontKind::Ui, small, &fitted);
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

    #[allow(clippy::too_many_arguments)]
    fn layout_embed_cards(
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
        let pad = 12.0;
        let gap = 10.0;
        let inner_w = (width - pad * 2.0).max(120.0);
        let target_w = data.card_size.unwrap_or(200) as f32;
        let cols =
            (((inner_w + gap) / (target_w.clamp(140.0, 280.0) + gap)).floor() as usize).clamp(1, 4);
        let card_w = ((inner_w - gap * cols.saturating_sub(1) as f32) / cols as f32).max(100.0);
        let cover_h = (card_w * 0.52).round().clamp(72.0, 128.0);
        let has_any_cover = eval
            .groups
            .iter()
            .flat_map(|g| &g.rows)
            .any(|r| r.cover.is_some());

        let prop_indices: Vec<usize> = eval
            .columns
            .iter()
            .enumerate()
            .filter(|&(_, c)| !matches!(c.prop, PropRef::File(FileProp::Name)))
            .map(|(i, _)| i)
            .take(4)
            .collect();
        let meta_line_h = 20.0;
        let card_h = (if has_any_cover { cover_h } else { 0.0 })
            + 30.0
            + prop_indices.len() as f32 * meta_line_h
            + 8.0;

        let mut cy = y + pad;
        let mut shown = 0usize;

        for group in &eval.groups {
            if shown >= MAX_EMBED_ROWS {
                break;
            }
            if eval.active_group.is_some() {
                let gr = Rect::new(x + pad, cy, inner_w, GROUP_H);
                let label = if group.label.is_empty() {
                    t!("base-group-empty").to_owned()
                } else {
                    format!("{} ({})", group.label, group.rows.len())
                };
                self.push_embed_text(&label, gr.x, gr, small, true, self.colors.muted, out);
                cy += GROUP_H + 4.0;
            }

            let remaining = MAX_EMBED_ROWS - shown;
            let row_slice = &group.rows[..group.rows.len().min(remaining)];
            for chunk in row_slice.chunks(cols) {
                for (c_idx, row) in chunk.iter().enumerate() {
                    let cx = x + pad + c_idx as f32 * (card_w + gap);
                    let card = Rect::new(cx, cy, card_w, card_h);
                    out.items.push(Item::Fill {
                        rect: card,
                        color: self.colors.table_stripe,
                        radius: 6.0,
                    });
                    let mut py = card.y;
                    if has_any_cover {
                        let cover_rect = Rect::new(card.x, py, card.w, cover_h);
                        out.items.push(Item::Corners {
                            rect: cover_rect,
                            color: self.colors.table_head,
                            radii: [6.0, 6.0, 0.0, 0.0],
                        });
                        if let Some(raw_cover) = &row.cover
                            && let Some(path) = data.cover_paths.get(raw_cover)
                        {
                            match self.images.image_status(path) {
                                Some(ImageStatus::Ready { .. }) => {
                                    out.items.push(Item::Image {
                                        rect: cover_rect,
                                        path: path.clone(),
                                        at: None,
                                    });
                                }
                                Some(ImageStatus::Loading) => {
                                    out.items.push(Item::Image {
                                        rect: Rect::new(cover_rect.x, cover_rect.y, 0.0, 0.0),
                                        path: path.clone(),
                                        at: None,
                                    });
                                }
                                None => {
                                    self.wanted.push((path.clone(), raw_cover.clone()));
                                    out.items.push(Item::Image {
                                        rect: Rect::new(cover_rect.x, cover_rect.y, 0.0, 0.0),
                                        path: path.clone(),
                                        at: None,
                                    });
                                }
                                Some(ImageStatus::Failed) => {}
                            }
                        }
                        py += cover_h;
                    }

                    let title_rect = Rect::new(card.x + 10.0, py + 4.0, card.w - 20.0, 24.0);
                    let title = self.fit_embed_text(FontKind::Ui, size, &row.name, title_rect.w);
                    self.push_embed_text(
                        &title,
                        title_rect.x,
                        title_rect,
                        size,
                        true,
                        self.colors.link,
                        out,
                    );
                    out.items.push(Item::Link {
                        rect: title_rect,
                        url: format!("{BASE_EMBED_NOTE}{}", row.rel_path).into(),
                        underline: None,
                    });
                    py += 30.0;

                    for &col_idx in &prop_indices {
                        let col = &eval.columns[col_idx];
                        let cell_val = &row.cells[col_idx];
                        let pr = Rect::new(card.x + 10.0, py, card.w - 20.0, meta_line_h);
                        let lbl = self.fit_embed_text(
                            FontKind::Ui,
                            small,
                            &col.label,
                            (pr.w * 0.36).max(32.0),
                        );
                        self.push_embed_text(&lbl, pr.x, pr, small, false, self.colors.muted, out);
                        let vx = pr.x + (pr.w * 0.40).max(40.0);
                        let vr = Rect::new(vx, pr.y, (pr.right() - vx).max(16.0), pr.h);
                        self.push_embed_compact_val(
                            vr,
                            col,
                            &cell_val.value,
                            &cell_val.text,
                            &row.rel_path,
                            small,
                            out,
                        );
                        py += meta_line_h;
                    }

                    out.items.push(Item::path(
                        rounded_frame(card, 6.0),
                        1.0,
                        self.colors.table_line,
                    ));
                    shown += 1;
                }
                cy += card_h + gap;
            }
        }
        (cy - y + 2.0, shown)
    }

    #[allow(clippy::too_many_arguments)]
    fn layout_embed_list(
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
        let pad_x = 12.0;
        let mut cy = y + 4.0;
        let mut shown = 0usize;

        for group in &eval.groups {
            if shown >= MAX_EMBED_ROWS {
                break;
            }
            if eval.active_group.is_some() {
                let gr = Rect::new(x + 1.0, cy, width - 2.0, GROUP_H);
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
                self.push_embed_text(&label, x + pad_x, gr, small, true, self.colors.muted, out);
                cy += GROUP_H;
            }

            for row in &group.rows {
                if shown >= MAX_EMBED_ROWS {
                    break;
                }
                let rrect = Rect::new(x + pad_x, cy, width - pad_x * 2.0, LIST_ROW_H);
                // Bullet dot
                let dot_y = rrect.y + rrect.h / 2.0;
                out.items.push(Item::Fill {
                    rect: Rect::new(rrect.x + 2.0, dot_y - 2.0, 4.0, 4.0),
                    color: self.colors.muted,
                    radius: 2.0,
                });
                let mut cx = rrect.x + 12.0;
                let max_x = rrect.right();
                let name_room = (max_x - cx).min(rrect.w * 0.52).max(40.0);
                let name_fit = self.fit_embed_text(FontKind::Ui, size, &row.name, name_room);
                let nw = self.frame.measure(FontKind::Ui, size, &name_fit);
                let nr = Rect::new(cx, rrect.y, nw.min(name_room), LIST_ROW_H);
                self.push_embed_text(&name_fit, nr.x, nr, size, false, self.colors.link, out);
                out.items.push(Item::Link {
                    rect: nr,
                    url: format!("{BASE_EMBED_NOTE}{}", row.rel_path).into(),
                    underline: None,
                });
                cx = nr.right() + 10.0;

                for (col, cell_val) in eval.columns.iter().zip(&row.cells) {
                    if matches!(col.prop, PropRef::File(FileProp::Name))
                        || cell_val.value.is_empty_value()
                    {
                        continue;
                    }
                    if cx + 28.0 > max_x {
                        break;
                    }
                    let txt = &cell_val.text;
                    let pill_fit =
                        self.fit_embed_text(FontKind::Ui, small, txt, (max_x - cx - 12.0).max(0.0));
                    let tw = self.frame.measure(FontKind::Ui, small, &pill_fit);
                    let pw = (tw + 12.0).min(max_x - cx);
                    if pw < 20.0 {
                        break;
                    }
                    let pr = Rect::new(cx, rrect.y + 5.0, pw, LIST_ROW_H - 10.0);
                    let (fg, bg) = property_chip_colors(&pill_fit, self.dark);
                    out.items.push(Item::Fill {
                        rect: pr,
                        color: bg,
                        radius: 4.0,
                    });
                    self.push_embed_text(&pill_fit, pr.x + 6.0, pr, small, false, fg, out);
                    cx = pr.right() + 6.0;
                }

                out.items.push(Item::Fill {
                    rect: Rect::new(x + 1.0, rrect.bottom() - 1.0, width - 2.0, 1.0),
                    color: self.colors.table_line,
                    radius: 0.0,
                });
                cy += LIST_ROW_H;
                shown += 1;
            }
        }
        (cy - y + 2.0, shown)
    }

    #[allow(clippy::too_many_arguments)]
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
            out.items.push(Item::Link {
                rect: lr,
                url: format!("{BASE_EMBED_NOTE}{rel_path}").into(),
                underline: None,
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
                    out.items.push(Item::Link {
                        rect: cell,
                        url: format!("{BASE_EMBED_CHECK}{rel_path}\0{prop_name}\0{next}").into(),
                        underline: None,
                    });
                }
            }
            CellValue::Number(_) => {
                let room = (cell.w - 16.0).max(0.0);
                let fitted = self.fit_embed_text(FontKind::Mono, small, text, room);
                let tw = self.frame.measure(FontKind::Mono, small, &fitted);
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
                    url: format!("{WIKI_TARGET}{target}").into(),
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
                    let tw = self.frame.measure(FontKind::Ui, small, &fit);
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

    #[allow(clippy::too_many_arguments)]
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
                    out.items.push(Item::Link {
                        rect,
                        url: format!("{BASE_EMBED_CHECK}{rel_path}\0{prop_name}\0{next}").into(),
                        underline: None,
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
                let mut w = self.frame.measure(FontKind::Ui, small, &col.label) + 20.0;
                for group in &eval.groups {
                    for row in group.rows.iter().take(MAX_EMBED_ROWS) {
                        let txt = &row.cells[col_idx].text;
                        if !txt.is_empty() {
                            w = w.max(self.frame.measure(FontKind::Ui, small, txt) + 20.0);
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

    #[allow(clippy::too_many_arguments)]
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

    #[allow(clippy::too_many_arguments)]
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
        let m = self.frame.metrics(font, size);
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

    fn fit_embed_text(&mut self, font: FontKind, size: f32, text: &str, max_w: f32) -> String {
        if max_w <= 0.0 || text.is_empty() {
            return String::new();
        }
        if self.frame.measure(font, size, text) <= max_w {
            return text.to_owned();
        }
        let ell = "…";
        let ell_w = self.frame.measure(font, size, ell);
        if ell_w >= max_w {
            return String::new();
        }
        let mut out = String::new();
        let mut w = 0.0_f32;
        for ch in text.chars() {
            let mut buf = [0u8; 4];
            let s = ch.encode_utf8(&mut buf);
            let cw = self.frame.measure(font, size, s);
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

fn is_embed_numeric_col(eval: &EvaluatedView, col_idx: usize) -> bool {
    eval.groups.iter().flat_map(|g| &g.rows).any(|row| {
        matches!(
            row.cells.get(col_idx).map(|c| &c.value),
            Some(CellValue::Number(_))
        )
    })
}

fn summary_short_label(op: SummaryOp) -> &'static str {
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
