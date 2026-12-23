//! 四象限图（`quadrantChart`）：2×2 淡色象限分区、十字坐标轴、象限标签与散点。

use plinth_markdown::mermaid::Quadrant;
use plinth_render::{Rect, Stroke};

use super::super::{Cx, Item};
use super::{Label, Look, bounds, mix};

impl Cx<'_, '_> {
    /// 排四象限图，返回宽高。
    pub(crate) fn quadrant(
        &mut self,
        q: &Quadrant,
        s: f32,
        look: Look,
        out: &mut Vec<Item>,
    ) -> (f32, f32) {
        let size = s * 22.0;
        let half = size / 2.0;

        let y_top_lbl =
            (!q.y_top.is_empty()).then(|| self.label(&q.y_top, s * 0.82, look.soft_text, s * 7.5));
        let y_bot_lbl = (!q.y_bottom.is_empty())
            .then(|| self.label(&q.y_bottom, s * 0.82, look.soft_text, s * 7.5));
        let left_margin = y_top_lbl
            .iter()
            .chain(&y_bot_lbl)
            .map(|l| l.w)
            .fold(0.0f32, f32::max);
        let plot_x = if left_margin > 0.0 {
            left_margin + s * 0.9
        } else {
            s * 0.5
        };

        let mut top = 0.0;
        if let Some(title) = &q.title {
            let t = self.styled_label(title, s * 1.08, look.text, size, true);
            self.put_label(&t, plot_x + half, t.h / 2.0, out);
            top = t.h + s * 1.0;
        }

        let plot = Rect::new(plot_x, top, size, size);
        let tint_alpha = if look.dark { 0.14 } else { 0.08 };
        // quadrant-1(右上), quadrant-2(左上), quadrant-3(左下), quadrant-4(右下)
        let quads = [
            (Rect::new(plot.x + half, plot.y, half, half), 0usize),
            (Rect::new(plot.x, plot.y, half, half), 1usize),
            (Rect::new(plot.x, plot.y + half, half, half), 2usize),
            (Rect::new(plot.x + half, plot.y + half, half, half), 3usize),
        ];
        for (rect, qi) in quads {
            out.push(Item::Fill {
                rect,
                color: mix(look.label_bg, look.palette(qi), tint_alpha),
                radius: 0.0,
            });
            if !q.labels[qi].is_empty() {
                let lbl = self.styled_label(
                    &q.labels[qi],
                    s * 0.85,
                    look.soft_text,
                    half - s * 1.2,
                    true,
                );
                let cy = if qi < 2 {
                    rect.y + s * 0.7 + lbl.h / 2.0
                } else {
                    rect.bottom() - s * 0.7 - lbl.h / 2.0
                };
                self.put_label(&lbl, rect.x + half / 2.0, cy, out);
            }
        }

        // 外框与中心十字线。
        out.push(Item::path(
            vec![
                Stroke::Line(plot.x, plot.y, plot.right(), plot.y),
                Stroke::Line(plot.right(), plot.y, plot.right(), plot.bottom()),
                Stroke::Line(plot.right(), plot.bottom(), plot.x, plot.bottom()),
                Stroke::Line(plot.x, plot.bottom(), plot.x, plot.y),
                Stroke::Line(plot.x + half, plot.y, plot.x + half, plot.bottom()),
                Stroke::Line(plot.x, plot.y + half, plot.right(), plot.y + half),
            ],
            1.25,
            look.border,
        ));

        if let Some(lbl) = &y_top_lbl {
            self.put_label(
                lbl,
                plot.x - s * 0.6 - lbl.w / 2.0,
                plot.y + half * 0.5,
                out,
            );
        }
        if let Some(lbl) = &y_bot_lbl {
            self.put_label(
                lbl,
                plot.x - s * 0.6 - lbl.w / 2.0,
                plot.y + half * 1.5,
                out,
            );
        }

        let mut bottom = plot.bottom();
        let x_left: Option<Label> = (!q.x_left.is_empty())
            .then(|| self.label(&q.x_left, s * 0.82, look.soft_text, half - s));
        let x_right: Option<Label> = (!q.x_right.is_empty())
            .then(|| self.label(&q.x_right, s * 0.82, look.soft_text, half - s));
        let x_lbl_h = x_left
            .iter()
            .chain(&x_right)
            .map(|l| l.h)
            .fold(0.0f32, f32::max);
        if let Some(lbl) = &x_left {
            self.put_label(
                lbl,
                plot.x + half * 0.5,
                plot.bottom() + s * 0.55 + lbl.h / 2.0,
                out,
            );
        }
        if let Some(lbl) = &x_right {
            self.put_label(
                lbl,
                plot.x + half * 1.5,
                plot.bottom() + s * 0.55 + lbl.h / 2.0,
                out,
            );
        }
        if x_lbl_h > 0.0 {
            bottom += s * 0.8 + x_lbl_h;
        }

        // 数据点与标签。
        let dot_r = (s * 0.34).max(3.5);
        for (idx, pt) in q.points.iter().enumerate() {
            let px = plot.x + pt.x as f32 * plot.w;
            let py = plot.bottom() - pt.y as f32 * plot.h;
            let color = look.palette(idx);
            out.push(Item::Fill {
                rect: Rect::new(px - dot_r, py - dot_r, dot_r * 2.0, dot_r * 2.0),
                color,
                radius: dot_r,
            });
            out.push(Item::path(
                vec![Stroke::Circle(px, py, dot_r)],
                1.2,
                look.label_bg,
            ));
            let lbl = self.label(&pt.name, s * 0.78, look.text, s * 8.0);
            let min_lx = plot.x + lbl.w / 2.0 + 3.0;
            let max_lx = plot.right() - lbl.w / 2.0 - 3.0;
            let lx = if min_lx <= max_lx {
                px.clamp(min_lx, max_lx)
            } else {
                plot.x + plot.w / 2.0
            };
            let ly = if py + dot_r + lbl.h + s * 0.3 > plot.bottom() {
                py - dot_r - s * 0.25 - lbl.h / 2.0
            } else {
                py + dot_r + s * 0.25 + lbl.h / 2.0
            };
            self.put_label(&lbl, lx, ly, out);
        }

        bounds(out, plot.right() + s * 0.5, bottom)
    }
}
