//! XY 图表（`xychart-beta`）：支持竖向/横向柱状图、折线图、多序列分组与自动刻度。

use plinth_markdown::mermaid::{XyAxis, XyChart, XySeriesKind};
use plinth_render::{Rect, Stroke};

use super::super::{Cx, Item};
use super::{Label, Look, bounds, mix};

impl Cx<'_, '_> {
    /// 排 XY 图表，返回宽高。
    pub(crate) fn xychart(
        &mut self,
        chart: &XyChart,
        s: f32,
        look: Look,
        out: &mut Vec<Item>,
    ) -> (f32, f32) {
        let mut top = 0.0;
        let plot_w = s * 28.0;
        let plot_h = s * 15.0;

        let categories: Vec<String> = match &chart.x_axis {
            XyAxis::Categories(cats) => cats.clone(),
            XyAxis::Range(a, b) => {
                let n = chart
                    .series
                    .iter()
                    .map(|sr| sr.values.len())
                    .max()
                    .unwrap_or(2)
                    .max(2);
                (0..n)
                    .map(|i| {
                        let t = i as f64 / (n - 1) as f64;
                        fmt_tick(a + (b - a) * t)
                    })
                    .collect()
            }
        };
        let n_cats = categories.len().max(
            chart
                .series
                .iter()
                .map(|sr| sr.values.len())
                .max()
                .unwrap_or(1),
        );

        let has_bar = chart.series.iter().any(|sr| sr.kind == XySeriesKind::Bar);
        let (v_min, v_max) = data_range(chart, has_bar);
        let (tick_min, tick_max, ticks) = nice_ticks(v_min, v_max, 5);

        let tick_labels: Vec<Label> = ticks
            .iter()
            .map(|&v| self.label(&fmt_tick(v), s * 0.78, look.soft_text, s * 6.0))
            .collect();
        let cat_labels: Vec<Label> = categories
            .iter()
            .map(|c| {
                let max_w = if chart.horizontal {
                    s * 9.0
                } else {
                    (plot_w / n_cats.max(1) as f32 * 0.92).max(s * 2.5)
                };
                self.label(c, s * 0.8, look.soft_text, max_w)
            })
            .collect();

        let left_margin = if chart.horizontal {
            cat_labels.iter().map(|l| l.w).fold(s * 2.0, f32::max) + s * 1.2
        } else {
            tick_labels.iter().map(|l| l.w).fold(s * 2.0, f32::max) + s * 1.2
        };

        let y_title_lbl = chart
            .y_label
            .as_deref()
            .map(|t| self.label(t, s * 0.82, look.soft_text, s * 10.0));
        let plot_x = left_margin + y_title_lbl.as_ref().map_or(0.0, |l| l.w + s * 0.8);

        if let Some(title) = &chart.title {
            let t = self.styled_label(title, s * 1.08, look.text, plot_w, true);
            self.put_label(&t, plot_x + plot_w / 2.0, t.h / 2.0, out);
            top = t.h + s * 1.1;
        }

        let plot = Rect::new(plot_x, top, plot_w, plot_h);
        if let Some(lbl) = &y_title_lbl {
            self.put_label(lbl, lbl.w / 2.0, plot.y + plot.h / 2.0, out);
        }

        let grid_color = mix(look.label_bg, look.border, 0.55);
        let span = (tick_max - tick_min).max(1e-9);
        let norm = |v: f64| -> f32 { ((v - tick_min) / span).clamp(0.0, 1.0) as f32 };

        // 网格线与数值轴刻度。
        let mut grid_strokes = Vec::new();
        for (i, &val) in ticks.iter().enumerate() {
            let t = norm(val);
            if chart.horizontal {
                let gx = plot.x + t * plot.w;
                grid_strokes.push(Stroke::Line(gx, plot.y, gx, plot.bottom()));
                let lbl = &tick_labels[i];
                self.put_label(lbl, gx, plot.bottom() + s * 0.4 + lbl.h / 2.0, out);
            } else {
                let gy = plot.bottom() - t * plot.h;
                grid_strokes.push(Stroke::Line(plot.x, gy, plot.right(), gy));
                let lbl = &tick_labels[i];
                self.put_label(lbl, plot.x - s * 0.45 - lbl.w / 2.0, gy, out);
            }
        }
        out.push(Item::path(grid_strokes, 1.0, grid_color));

        // 坐标轴边框（左、下两条主轴线）。
        out.push(Item::path(
            vec![
                Stroke::Line(plot.x, plot.y, plot.x, plot.bottom()),
                Stroke::Line(plot.x, plot.bottom(), plot.right(), plot.bottom()),
            ],
            1.25,
            look.line,
        ));

        // 分类标签。
        let slot_span = if chart.horizontal {
            plot.h / n_cats.max(1) as f32
        } else {
            plot.w / n_cats.max(1) as f32
        };
        for (i, lbl) in cat_labels.iter().enumerate() {
            if chart.horizontal {
                let cy = plot.y + (i as f32 + 0.5) * slot_span;
                self.put_label(lbl, plot.x - s * 0.5 - lbl.w / 2.0, cy, out);
            } else {
                let cx = plot.x + (i as f32 + 0.5) * slot_span;
                self.put_label(lbl, cx, plot.bottom() + s * 0.45 + lbl.h / 2.0, out);
            }
        }

        // 先画柱状序列，再画折线序列避免遮挡。
        let bar_count = chart
            .series
            .iter()
            .filter(|sr| sr.kind == XySeriesKind::Bar)
            .count();
        let zero_t = norm(0.0_f64.clamp(tick_min, tick_max));
        let mut bar_idx = 0usize;

        for (series_idx, series) in chart.series.iter().enumerate() {
            let color = look.palette(series_idx);
            if series.kind == XySeriesKind::Bar {
                let group_span = slot_span * 0.68;
                let each_w = (group_span / bar_count.max(1) as f32).max(2.0);
                let gap = if bar_count > 1 {
                    (each_w * 0.14).min(3.0)
                } else {
                    0.0
                };
                let bar_thick = (each_w - gap).max(2.0);
                for (i, &val) in series.values.iter().enumerate().take(n_cats) {
                    let t = norm(val);
                    let offset = -group_span / 2.0 + bar_idx as f32 * each_w + gap / 2.0;
                    let rect = if chart.horizontal {
                        let y = plot.y + (i as f32 + 0.5) * slot_span + offset;
                        let x0 = plot.x + zero_t.min(t) * plot.w;
                        let x1 = plot.x + zero_t.max(t) * plot.w;
                        Rect::new(x0, y, (x1 - x0).max(1.5), bar_thick)
                    } else {
                        let x = plot.x + (i as f32 + 0.5) * slot_span + offset;
                        let y0 = plot.bottom() - zero_t.max(t) * plot.h;
                        let y1 = plot.bottom() - zero_t.min(t) * plot.h;
                        Rect::new(x, y0, bar_thick, (y1 - y0).max(1.5))
                    };
                    out.push(Item::Fill {
                        rect,
                        color,
                        radius: 2.0,
                    });
                }
                bar_idx += 1;
            }
        }

        for (series_idx, series) in chart.series.iter().enumerate() {
            if series.kind != XySeriesKind::Line {
                continue;
            }
            let color = look.palette(series_idx);
            let pts: Vec<(f32, f32)> = series
                .values
                .iter()
                .enumerate()
                .take(n_cats)
                .map(|(i, &val)| {
                    let t = norm(val);
                    if chart.horizontal {
                        (plot.x + t * plot.w, plot.y + (i as f32 + 0.5) * slot_span)
                    } else {
                        (
                            plot.x + (i as f32 + 0.5) * slot_span,
                            plot.bottom() - t * plot.h,
                        )
                    }
                })
                .collect();
            if pts.len() >= 2 {
                let segs: Vec<Stroke> = pts
                    .windows(2)
                    .map(|w| Stroke::Line(w[0].0, w[0].1, w[1].0, w[1].1))
                    .collect();
                out.push(Item::path(segs, 2.0, color));
            }
            for (px, py) in pts {
                out.push(Item::Fill {
                    rect: Rect::new(px - 3.0, py - 3.0, 6.0, 6.0),
                    color,
                    radius: 3.0,
                });
            }
        }

        let mut bottom = plot.bottom() + s * 1.8;
        if let Some(x_title) = &chart.x_label {
            let lbl = self.label(x_title, s * 0.82, look.soft_text, plot.w);
            self.put_label(&lbl, plot.x + plot.w / 2.0, bottom + lbl.h / 2.0, out);
            bottom += lbl.h + s * 0.6;
        }

        // 若存在命名序列，在底部居中绘出紧凑图例。
        let named: Vec<(usize, Label)> = chart
            .series
            .iter()
            .enumerate()
            .filter_map(|(idx, sr)| {
                sr.label
                    .as_deref()
                    .map(|t| (idx, self.label(t, s * 0.8, look.text, s * 10.0)))
            })
            .collect();
        if !named.is_empty() {
            let gap = s * 1.2;
            let sq = s * 0.75;
            let total_w: f32 = named.iter().map(|(_, l)| sq + s * 0.4 + l.w).sum::<f32>()
                + named.len().saturating_sub(1) as f32 * gap;
            let mut lx = plot.x + (plot.w - total_w) / 2.0;
            let ly = bottom + s * 0.5;
            for (idx, lbl) in named {
                out.push(Item::Fill {
                    rect: Rect::new(lx, ly - sq / 2.0, sq, sq),
                    color: look.palette(idx),
                    radius: 2.0,
                });
                self.put_label(&lbl, lx + sq + s * 0.4 + lbl.w / 2.0, ly, out);
                lx += sq + s * 0.4 + lbl.w + gap;
            }
            bottom = ly + s * 0.9;
        }

        bounds(out, plot.right() + s * 0.8, bottom)
    }
}

fn data_range(chart: &XyChart, has_bar: bool) -> (f64, f64) {
    if let Some((min, max)) = chart.y_range {
        return if (max - min).abs() < 1e-9 {
            (min, min + 1.0)
        } else {
            (min, max)
        };
    }
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    for sr in &chart.series {
        for &v in &sr.values {
            min = min.min(v);
            max = max.max(v);
        }
    }
    if !min.is_finite() || !max.is_finite() {
        return (0.0, 10.0);
    }
    if has_bar {
        min = min.min(0.0);
        max = max.max(0.0);
    }
    if (max - min).abs() < 1e-9 {
        (min - 1.0, max + 1.0)
    } else {
        (min, max)
    }
}

fn nice_ticks(min: f64, max: f64, target_count: usize) -> (f64, f64, Vec<f64>) {
    let raw_step = (max - min).max(1e-9) / target_count.max(2) as f64;
    let mag = 10.0_f64.powf(raw_step.log10().floor());
    let frac = raw_step / mag;
    let nice_frac = if frac <= 1.0 {
        1.0
    } else if frac <= 2.0 {
        2.0
    } else if frac <= 2.5 {
        2.5
    } else if frac <= 5.0 {
        5.0
    } else {
        10.0
    };
    let step = nice_frac * mag;
    let lo = (min / step).floor() * step;
    let hi = (max / step).ceil() * step;
    let mut ticks = Vec::new();
    let mut v = lo;
    for _ in 0..16 {
        ticks.push(if v.abs() < step * 1e-6 { 0.0 } else { v });
        if v >= hi - step * 1e-6 {
            break;
        }
        v += step;
    }
    (lo, hi.max(lo + step), ticks)
}

fn fmt_tick(v: f64) -> String {
    if (v - v.round()).abs() < 1e-6 && v.abs() < 1e12 {
        format!("{}", v.round() as i64)
    } else {
        format!("{v:.1}")
    }
}
