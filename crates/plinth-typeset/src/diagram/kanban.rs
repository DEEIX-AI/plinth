//! 看板图（`kanban`）：按列并排容器、顶部色条标识与竖向任务卡片堆叠。

use plinth_markdown::mermaid::Kanban;
use plinth_render::Rect;

use super::super::{Cx, Item};
use super::{Label, Look, bounds, palette, rounded_outline};

impl Cx<'_, '_> {
    /// 排看板图，返回宽高。
    pub(crate) fn kanban(
        &mut self,
        kb: &Kanban,
        s: f32,
        look: Look,
        out: &mut Vec<Item>,
    ) -> (f32, f32) {
        if kb.columns.is_empty() {
            return (0.0, 0.0);
        }
        let col_w = s * 11.5;
        let col_gap = s * 1.0;
        let pad_x = s * 0.7;
        let pad_y = s * 0.55;
        let card_gap = s * 0.5;
        let inner_w = col_w - pad_x * 2.0;

        struct LaidCol {
            title: Label,
            cards: Vec<Label>,
            height: f32,
        }

        let mut laid_cols = Vec::with_capacity(kb.columns.len());
        let mut max_h = 0.0f32;
        for col in &kb.columns {
            let title = self.styled_label(&col.title, s * 0.92, look.text, inner_w, true);
            let cards: Vec<Label> = col
                .cards
                .iter()
                .map(|c| self.label(c, s * 0.84, look.text, inner_w - pad_x))
                .collect();
            let cards_h: f32 = cards.iter().map(|c| c.h + pad_y * 1.6).sum();
            let gaps_h = cards.len().saturating_sub(1) as f32 * card_gap;
            let h = pad_y + title.h + s * 0.7 + cards_h + gaps_h + pad_y;
            max_h = max_h.max(h);
            laid_cols.push(LaidCol {
                title,
                cards,
                height: h,
            });
        }

        let total_w =
            kb.columns.len() as f32 * col_w + kb.columns.len().saturating_sub(1) as f32 * col_gap;

        for (i, col) in laid_cols.iter().enumerate() {
            let x = i as f32 * (col_w + col_gap);
            let col_rect = Rect::new(x, 0.0, col_w, max_h.max(col.height));
            out.push(Item::Fill {
                rect: col_rect,
                color: look.group_fill,
                radius: 8.0,
            });
            out.push(Item::path(
                rounded_outline(col_rect.x, col_rect.y, col_rect.w, col_rect.h, 8.0).to_vec(),
                1.0,
                look.group_border,
            ));
            out.push(Item::Fill {
                rect: Rect::new(x + 1.0, 0.0, col_w - 2.0, 3.0),
                color: palette(i),
                radius: 2.0,
            });

            let mut cy = pad_y + 2.0;
            self.put_label(&col.title, x + col_w / 2.0, cy + col.title.h / 2.0, out);
            cy += col.title.h + s * 0.65;

            for card in &col.cards {
                let ch = card.h + pad_y * 1.6;
                let rect = Rect::new(x + pad_x, cy, inner_w, ch);
                out.push(Item::Fill {
                    rect,
                    color: look.fill,
                    radius: 5.0,
                });
                out.push(Item::path(
                    rounded_outline(rect.x, rect.y, rect.w, rect.h, 5.0).to_vec(),
                    1.0,
                    look.border,
                ));
                self.put_label(card, rect.x + rect.w / 2.0, rect.y + rect.h / 2.0, out);
                cy += ch + card_gap;
            }
        }

        bounds(out, total_w, max_h)
    }
}
