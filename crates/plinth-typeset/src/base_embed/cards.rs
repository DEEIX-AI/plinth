//! Obsidian Base 嵌入卡片：卡片视图布局。

use plinth_i18n::t;
use plinth_markdown::base::{FileProp, PropRef};
use plinth_render::{FontKind, Rect};

use super::super::{Cx, ImageStatus, Item, Out, rounded_frame};
use std::sync::Arc;

use super::{BaseEmbedData, GROUP_H, MAX_EMBED_ROWS};

impl Cx<'_, '_> {
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    pub(super) fn layout_embed_cards(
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
                                        source_len: 0,
                                    });
                                }
                                Some(ImageStatus::Loading) => {
                                    out.items.push(Item::Image {
                                        rect: Rect::new(cover_rect.x, cover_rect.y, 0.0, 0.0),
                                        path: path.clone(),
                                        at: None,
                                        source_len: 0,
                                    });
                                }
                                None => {
                                    self.wanted.push((path.clone(), raw_cover.clone()));
                                    out.items.push(Item::Image {
                                        rect: Rect::new(cover_rect.x, cover_rect.y, 0.0, 0.0),
                                        path: path.clone(),
                                        at: None,
                                        source_len: 0,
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
                    out.items.push(Item::Action {
                        rect: title_rect,
                        action: crate::PreviewAction::BaseOpenNote(Arc::from(
                            row.rel_path.as_str(),
                        )),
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
}
