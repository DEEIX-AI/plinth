//! 雷达图（`radar-beta`）：极坐标同心刻度网、径向维度轴、半透明填充与图例。

use std::f32::consts::{FRAC_PI_2, TAU};

use plinth_markdown::mermaid::Radar;
use plinth_render::{Rect, Stroke};

use super::super::{Cx, Item};
use super::{Label, Look, bounds, mix};

impl Cx<'_, '_> {
    /// 排雷达图，返回宽高。
    pub(crate) fn radar(
        &mut self,
        rd: &Radar,
        s: f32,
        look: Look,
        out: &mut Vec<Item>,
    ) -> (f32, f32) {
        let m = rd.axes.len();
        if m < 3 || rd.curves.is_empty() {
            return (0.0, 0.0);
        }

        let r = s * 8.5;
        let axis_labels: Vec<Label> = rd
            .axes
            .iter()
            .map(|a| self.label(&a.label, s * 0.85, look.text, s * 9.0))
            .collect();
        let max_lw = axis_labels.iter().map(|l| l.w).fold(0.0f32, f32::max);
        let max_lh = axis_labels.iter().map(|l| l.h).fold(0.0f32, f32::max);
        let pad_x = max_lw + s * 1.4;
        let pad_y = max_lh + s * 1.4;

        let cx = r + pad_x;
        let mut cy = r + pad_y;
        if let Some(title) = &rd.title {
            let t = self.styled_label(title, s * 1.08, look.text, r * 2.5, true);
            self.put_label(&t, cx, t.h / 2.0, out);
            cy += t.h + s * 0.8;
        }

        let (vmin, vmax) = radar_bounds(rd);
        let span = (vmax - vmin).max(1e-9);
        let angle_of = |i: usize| -> f32 { -FRAC_PI_2 + TAU * i as f32 / m as f32 };
        let grid_color = mix(look.label_bg, look.border, 0.65);

        // 同心刻度网格（圆形或正多边形）。
        let mut grid_strokes = Vec::new();
        for tick in 1..=rd.ticks.max(1) {
            let rr = r * tick as f32 / rd.ticks.max(1) as f32;
            if rd.circle {
                grid_strokes.push(Stroke::Circle(cx, cy, rr));
            } else {
                for i in 0..m {
                    let a0 = angle_of(i);
                    let a1 = angle_of((i + 1) % m);
                    grid_strokes.push(Stroke::Line(
                        cx + rr * a0.cos(),
                        cy + rr * a0.sin(),
                        cx + rr * a1.cos(),
                        cy + rr * a1.sin(),
                    ));
                }
            }
        }
        for i in 0..m {
            let a = angle_of(i);
            grid_strokes.push(Stroke::Line(cx, cy, cx + r * a.cos(), cy + r * a.sin()));
        }
        out.push(Item::path(grid_strokes, 1.0, grid_color));

        // 维度轴外圈标签。
        for (i, lbl) in axis_labels.iter().enumerate() {
            let a = angle_of(i);
            let (ca, sa) = (a.cos(), a.sin());
            let dist = r + s * 0.85;
            let lx = cx + dist * ca + ca * lbl.w / 2.0;
            let ly = cy + dist * sa + sa * lbl.h / 2.0;
            self.put_label(lbl, lx, ly, out);
        }

        // 各条曲线：扇形三角填充 + 封闭轮廓线 + 顶点圆点。
        for (k, curve) in rd.curves.iter().enumerate() {
            let color = look.palette(k);
            let fill = color.alpha(if look.dark { 0.24 } else { 0.18 });
            let pts: Vec<(f32, f32)> = (0..m)
                .map(|i| {
                    let v = curve.values.get(i).copied().unwrap_or(vmin);
                    let t = ((v - vmin) / span).clamp(0.0, 1.0) as f32;
                    let a = angle_of(i);
                    (cx + r * t * a.cos(), cy + r * t * a.sin())
                })
                .collect();

            for i in 0..m {
                let p0 = pts[i];
                let p1 = pts[(i + 1) % m];
                out.push(Item::polygon(vec![(cx, cy), p0, p1], fill));
            }
            let outline: Vec<Stroke> = (0..m)
                .map(|i| {
                    let p0 = pts[i];
                    let p1 = pts[(i + 1) % m];
                    Stroke::Line(p0.0, p0.1, p1.0, p1.1)
                })
                .collect();
            out.push(Item::path(outline, 2.0, color));
            for (px, py) in pts {
                out.push(Item::Fill {
                    rect: Rect::new(px - 2.8, py - 2.8, 5.6, 5.6),
                    color,
                    radius: 2.8,
                });
            }
        }

        let mut bottom = cy + r + pad_y;
        if rd.show_legend && !rd.curves.is_empty() {
            let legend: Vec<(usize, Label)> = rd
                .curves
                .iter()
                .enumerate()
                .map(|(k, c)| (k, self.label(&c.label, s * 0.82, look.text, s * 10.0)))
                .collect();
            let sq = s * 0.8;
            let gap = s * 1.2;
            let total_w: f32 = legend.iter().map(|(_, l)| sq + s * 0.4 + l.w).sum::<f32>()
                + legend.len().saturating_sub(1) as f32 * gap;
            let mut lx = cx - total_w / 2.0;
            let ly = bottom + s * 0.3;
            for (k, lbl) in legend {
                out.push(Item::Fill {
                    rect: Rect::new(lx, ly - sq / 2.0, sq, sq),
                    color: look.palette(k),
                    radius: 2.0,
                });
                self.put_label(&lbl, lx + sq + s * 0.4 + lbl.w / 2.0, ly, out);
                lx += sq + s * 0.4 + lbl.w + gap;
            }
            bottom = ly + s * 0.9;
        }

        bounds(out, cx * 2.0, bottom)
    }
}

fn radar_bounds(rd: &Radar) -> (f64, f64) {
    let mut dmin = f64::INFINITY;
    let mut dmax = f64::NEG_INFINITY;
    for c in &rd.curves {
        for &v in &c.values {
            dmin = dmin.min(v);
            dmax = dmax.max(v);
        }
    }
    let min = rd.min.unwrap_or_else(|| dmin.min(0.0));
    let max = rd
        .max
        .unwrap_or(if dmax <= min { min + 10.0 } else { dmax });
    if (max - min).abs() < 1e-9 {
        (min, min + 1.0)
    } else {
        (min, max)
    }
}
