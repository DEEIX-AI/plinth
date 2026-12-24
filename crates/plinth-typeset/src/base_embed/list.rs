//! Obsidian Base 嵌入卡片：列表视图布局。

use plinth_i18n::t;
use plinth_markdown::base::{FileProp, PropRef};
use plinth_render::{FontKind, Rect};

use super::super::{Cx, Item, Out, property_chip_colors};
use super::{BASE_EMBED_NOTE, BaseEmbedData, GROUP_H, LIST_ROW_H, MAX_EMBED_ROWS};

impl Cx<'_, '_> {
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    pub(super) fn layout_embed_list(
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
}
