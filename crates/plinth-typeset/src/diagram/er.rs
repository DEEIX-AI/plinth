//! 实体关系图（`erDiagram`）：节点是带属性表的方框，按分层布局排开；关系线两端画基数标记（鸦脚）。
//!
//! 坐标和尺寸都是逻辑像素，`s` 是排版用的字号。

use plinth_markdown::mermaid::{Card, Er, Flow};
use plinth_render::{Rect, Stroke};

use super::super::math::polyline;
use super::super::{Cx, Item};
use super::class::{PAD_X, PAD_Y, frame, plain_edge, plain_node, unit};
use super::flow::BoxStyle;
use super::{Label, Look, bounds, dashed};

impl Cx<'_, '_> {
    /// 排实体关系图，返回宽高。
    pub(crate) fn er(
        &mut self,
        er: &Er,
        s: f32,
        wrap: f32,
        look: Look,
        out: &mut Vec<Item>,
    ) -> (f32, f32) {
        let max = s * 16.0 * wrap;
        // 各实体：名字和属性表（类型、名字、键、说明四列）。
        let tables: Vec<(Label, Vec<[Label; 4]>)> = er
            .entities
            .iter()
            .map(|e| {
                let name = self.styled_label(&e.label, s, look.text, max, true);
                let rows = e
                    .attributes
                    .iter()
                    .map(|a| {
                        [
                            self.label(&a.kind, s * 0.85, look.soft_text, max),
                            self.label(&a.name, s * 0.85, look.text, max),
                            self.label(&a.keys, s * 0.75, look.title, max),
                            self.label(&a.comment, s * 0.8, look.soft_text, max),
                        ]
                    })
                    .collect();
                (name, rows)
            })
            .collect();
        let gap = s * 0.8;
        // 各实体属性表的列宽和行高。
        let grids: Vec<([f32; 4], Vec<f32>)> = tables
            .iter()
            .map(|(_, rows)| {
                let mut cols = [0f32; 4];
                for row in rows {
                    for (c, l) in row.iter().enumerate() {
                        cols[c] = cols[c].max(l.w);
                    }
                }
                let heights = rows
                    .iter()
                    .map(|r| r.iter().map(|l| l.h).fold(0.0, f32::max) + s * PAD_Y * 1.5)
                    .collect();
                (cols, heights)
            })
            .collect();
        let sizes: Vec<(f32, f32)> = tables
            .iter()
            .zip(&grids)
            .map(|((name, _), (cols, heights))| {
                let used = cols.iter().filter(|&&w| w > 0.0);
                let table = used.clone().sum::<f32>() + gap * used.count().saturating_sub(1) as f32;
                let w = name.w.max(table) + s * PAD_X * 2.0;
                let h = name.h + s * PAD_Y * 2.0 + heights.iter().sum::<f32>();
                (w.max(s * 6.0), h)
            })
            .collect();
        let flow = Flow {
            title: None,
            dir: er.dir,
            nodes: er.entities.iter().map(|_| plain_node()).collect(),
            edges: er
                .links
                .iter()
                .map(|l| plain_edge(l.from, l.to, &l.label))
                .collect(),
            groups: Vec::new(),
        };
        let style = BoxStyle {
            size: s,
            wrap,
            look,
        };
        let (rects, w, h) = self.boxed(&flow, &sizes, style, out, |_, k, points, out| {
            let link = &er.links[k];
            let strokes = if link.identifying {
                polyline(points)
            } else {
                dashed(points, s * 0.3, s * 0.25)
            };
            out.push(Item::path(strokes, look.edge_width, look.line));
            let n = points.len();
            let len = s * 1.1;
            er_end(link.from_card, points[0], points[1], len, look, out);
            er_end(link.to_card, points[n - 1], points[n - 2], len, look, out);
        });
        for (rect, ((name, rows), (cols, heights))) in rects.iter().zip(tables.iter().zip(&grids)) {
            let head = name.h + s * PAD_Y * 2.0;
            let cuts: Vec<f32> = if rows.is_empty() {
                Vec::new()
            } else {
                vec![head]
            };
            frame(*rect, head, &cuts, look, out);
            self.put_label(name, rect.x + rect.w / 2.0, rect.y + head / 2.0, out);
            let mut y = rect.y + head;
            let mut lines = Vec::new();
            for (k, (row, &rh)) in rows.iter().zip(heights).enumerate() {
                let mut x = rect.x + s * PAD_X;
                for (c, label) in row.iter().enumerate() {
                    if cols[c] <= 0.0 {
                        continue;
                    }
                    self.paste(&label.piece, x, y + (rh - label.h) / 2.0, 0, out);
                    x += cols[c] + gap;
                }
                if k > 0 {
                    lines.push(Stroke::Line(rect.x, y, rect.right(), y));
                }
                y += rh;
            }
            if !lines.is_empty() {
                out.push(Item::path(lines, 1.0, look.group_border));
            }
        }
        bounds(out, w, h)
    }
}

/// 画实体关系图的基数标记（鸦脚记法）：端点 `tip` 在实体边缘，线从 `from` 那边来。
///
/// 靠近实体的一侧表示上限（竖线为一个，鸦脚为多个），远离实体的一侧表示下限（竖线为至少一个，
/// 圆圈为可以没有）。`len` 是标记的长度（逻辑像素）。
fn er_end(
    card: Card,
    tip: (f32, f32),
    from: (f32, f32),
    len: f32,
    look: Look,
    out: &mut Vec<Item>,
) {
    let (ux, uy) = unit(tip, from);
    let (nx, ny) = (-uy, ux);
    let at = |k: f32, side: f32| {
        (
            tip.0 - ux * len * k + nx * len * side,
            tip.1 - uy * len * k + ny * len * side,
        )
    };
    let bar = |k: f32| {
        let (a, b) = (at(k, 0.4), at(k, -0.4));
        Stroke::Line(a.0, a.1, b.0, b.1)
    };
    let mut strokes = Vec::new();
    let many = matches!(card, Card::ZeroOrMore | Card::OneOrMore);
    if many {
        let root = at(0.65, 0.0);
        for side in [0.45, 0.0, -0.45] {
            let p = at(0.0, side);
            strokes.push(Stroke::Line(root.0, root.1, p.0, p.1));
        }
    } else {
        strokes.push(bar(0.35));
    }
    let far = if many { 0.95 } else { 0.7 };
    let ring = match card {
        Card::ExactlyOne | Card::OneOrMore => {
            strokes.push(bar(far));
            None
        }
        Card::ZeroOrOne | Card::ZeroOrMore => Some(at(far + 0.2, 0.0)),
    };
    out.push(Item::path(strokes, look.edge_width, look.line));
    if let Some(c) = ring {
        let r = len * 0.2;
        out.push(Item::Fill {
            rect: Rect::new(c.0 - r, c.1 - r, r * 2.0, r * 2.0),
            color: look.label_bg,
            radius: r,
        });
        out.push(Item::path(
            vec![Stroke::Circle(c.0, c.1, r)],
            look.edge_width,
            look.line,
        ));
    }
}
