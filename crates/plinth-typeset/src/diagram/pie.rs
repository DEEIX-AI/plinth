//! 饼图：从正上方顺时针一块块画，大扇区在块内标出占比，小扇区用短引线标在图外（拥挤时并入
//! 图例），右边是图例。
//!
//! 各块的颜色按 [`Look::palette`] 轮流取。坐标和尺寸都是逻辑像素，`s` 是排版用的字号。

use std::f32::consts::{FRAC_PI_2, TAU};

use plinth_markdown::mermaid::Pie;
use plinth_render::{Color, Rect, Stroke};

use super::super::{Cx, Item};
use super::{Label, Look, bounds, ellipse};

struct OutsideCallout {
    slice: usize,
    label: Label,
    mid: f32,
    natural_y: f32,
}

impl Cx<'_, '_> {
    /// 排饼图，返回宽高。
    pub(crate) fn pie(&mut self, pie: &Pie, s: f32, look: Look, out: &mut Vec<Item>) -> (f32, f32) {
        let total: f64 = pie.slices.iter().map(|(_, v)| v.max(0.0)).sum();
        // 饼的半径（逻辑像素，经验值）：字号的 7 倍，加上图例后仍能排进正文宽度。
        let r = s * 7.0;
        let (cx, cy) = (r, r);
        let ink = Color::hex(0x1f1f1f);
        let mut at = -FRAC_PI_2;
        let mut seams = Vec::new();
        let mut inside: Vec<(Label, f32)> = Vec::new();
        let mut right_callouts: Vec<OutsideCallout> = Vec::new();
        let mut left_callouts: Vec<OutsideCallout> = Vec::new();
        let mut pct_texts: Vec<String> = Vec::with_capacity(pie.slices.len());
        let mut in_legend = vec![false; pie.slices.len()];
        let label_r = r * 0.68;

        for (k, (_, value)) in pie.slices.iter().enumerate() {
            if total <= 0.0 {
                pct_texts.push("0%".to_owned());
                continue;
            }
            let clamped = value.max(0.0);
            let share = clamped / total;
            let pct_text = format_percent(share);
            let sweep = share as f32 * TAU;
            let color = look.palette(k);
            // 多边形要凸：每块切成不超过四分之一圈的小扇形。
            let chunks = (sweep / FRAC_PI_2).ceil().max(1.0) as usize;
            for c in 0..chunks {
                let a0 = at + sweep * c as f32 / chunks as f32;
                // 同一块里相邻的小扇形稍微叠一点，接缝处不会因为抗锯齿露出一道浅线。
                let overlap = if c + 1 < chunks { 0.02 } else { 0.0 };
                let a1 = at + sweep * (c + 1) as f32 / chunks as f32 + overlap;
                // 每圈至少切 96 段（经验值），小扇形连起来看不出棱角。
                let steps = ((a1 - a0) / TAU * 96.0).ceil().max(2.0) as usize;
                let mut points = vec![(cx, cy)];
                points.extend(ellipse(cx, cy, r, r, a0, a1, steps));
                out.push(Item::polygon(points, color));
            }
            if pie.slices.len() > 1 {
                seams.push(Stroke::Line(cx, cy, cx + r * at.cos(), cy + r * at.sin()));
            }
            if clamped > 0.0 {
                let mid = at + sweep / 2.0;
                let lbl = self.label(&pct_text, s * 0.85, ink, s * 6.0);
                let chord = 2.0 * label_r * (sweep * 0.5).min(FRAC_PI_2).sin();
                if share >= 0.05 && chord >= lbl.w + s * 0.4 {
                    inside.push((lbl, mid));
                } else {
                    let callout = OutsideCallout {
                        slice: k,
                        label: self.label(&pct_text, s * 0.8, look.soft_text, s * 6.0),
                        mid,
                        natural_y: cy + (r + s * 0.9) * mid.sin(),
                    };
                    if mid.cos() >= 0.0 {
                        right_callouts.push(callout);
                    } else {
                        left_callouts.push(callout);
                    }
                }
            }
            pct_texts.push(pct_text);
            at += sweep;
        }
        seams.push(Stroke::Circle(cx, cy, r));
        out.push(Item::path(seams, 1.5, look.label_bg));

        for (label, mid) in inside {
            self.put_label(
                &label,
                cx + label_r * mid.cos(),
                cy + label_r * mid.sin(),
                out,
            );
        }

        // 外侧引线标注：两侧分别按纵坐标排序去重；过于拥挤放不下时并入图例避免重叠。
        let mut leaders = Vec::new();
        let mut min_top = cy - r;
        let mut right_extent = cx + r;
        let y_min = cy - r - s * 1.8;
        let y_max = cy + r + s * 1.8;
        let min_gap = s * 0.1;

        for (callouts, is_right) in [(right_callouts, true), (left_callouts, false)] {
            if callouts.is_empty() {
                continue;
            }
            let Some(placed) = resolve_callouts(callouts, y_min, y_max, min_gap) else {
                continue;
            };
            let (entries, fits) = placed;
            if !fits {
                for (c, _) in entries {
                    in_legend[c.slice] = true;
                }
                continue;
            }
            let dir = if is_right { 1.0 } else { -1.0 };
            let shelf_x = cx + dir * (r + s * 1.4);
            for (c, resolved_y) in entries {
                let (sin, cos) = c.mid.sin_cos();
                let start = (cx + r * 0.98 * cos, cy + r * 0.98 * sin);
                let outer_r = r + s * 0.45;
                let dy = resolved_y - cy;
                let min_dx = (outer_r * outer_r - dy * dy).max(0.0).sqrt();
                let raw_x = cx + (r + s * 0.9) * cos;
                let elbow_x = if is_right {
                    raw_x.max(cx + min_dx).min(shelf_x)
                } else {
                    raw_x.min(cx - min_dx).max(shelf_x)
                };
                let elbow = (elbow_x, resolved_y);
                leaders.push(Stroke::Line(start.0, start.1, elbow.0, elbow.1));
                leaders.push(Stroke::Line(elbow.0, elbow.1, shelf_x, resolved_y));
                let lx = shelf_x + dir * (s * 0.25 + c.label.w / 2.0);
                self.put_label(&c.label, lx, resolved_y, out);
                min_top = min_top.min(resolved_y - c.label.h / 2.0);
                if is_right {
                    right_extent = right_extent.max(shelf_x + s * 0.25 + c.label.w);
                }
            }
        }
        if !leaders.is_empty() {
            out.push(Item::path(leaders, 1.0, look.line));
        }

        if let Some(title) = &pie.title {
            let t = self.label(title, s * 1.1, look.text, s * 30.0);
            self.put_label(&t, cx, min_top - s * 0.8 - t.h / 2.0, out);
        }

        // 图例：色块加名字（拥挤的小扇区并入占比），竖着一列，和饼的中间对齐。
        let rows: Vec<_> = pie
            .slices
            .iter()
            .enumerate()
            .map(|(k, (name, value))| {
                let text = match (pie.show_data, in_legend[k]) {
                    (true, true) => format!("{name} [{}] ({})", number(*value), pct_texts[k]),
                    (true, false) => format!("{name} [{}]", number(*value)),
                    (false, true) => format!("{name} ({})", pct_texts[k]),
                    (false, false) => name.clone(),
                };
                self.label(&text, s * 0.9, look.text, s * 16.0)
            })
            .collect();
        let row_h = rows.iter().map(|l| l.h).fold(s * 1.1, f32::max) + s * 0.4;
        let left = right_extent + s * 1.8;
        let mut y = cy - row_h * rows.len() as f32 / 2.0;
        for (k, label) in rows.iter().enumerate() {
            let sq = s * 0.9;
            out.push(Item::Fill {
                rect: Rect::new(left, y + (row_h - sq) / 2.0, sq, sq),
                color: look.palette(k),
                radius: 2.0,
            });
            self.put_label(
                label,
                left + sq + s * 0.5 + label.w / 2.0,
                y + row_h / 2.0,
                out,
            );
            y += row_h;
        }
        bounds(out, 0.0, cy + r)
    }
}

/// 在 `[y_min, y_max]` 内为同侧外侧标注分配不重叠的纵坐标；放不下时返回 `fits = false`。
fn resolve_callouts(
    mut callouts: Vec<OutsideCallout>,
    y_min: f32,
    y_max: f32,
    min_gap: f32,
) -> Option<(Vec<(OutsideCallout, f32)>, bool)> {
    if callouts.is_empty() {
        return None;
    }
    callouts.sort_by(|a, b| a.natural_y.total_cmp(&b.natural_y));
    let mut ys: Vec<f32> = callouts.iter().map(|c| c.natural_y).collect();
    let hs: Vec<f32> = callouts.iter().map(|c| c.label.h).collect();
    let first_min = y_min + hs[0] * 0.5;
    ys[0] = ys[0].max(first_min);
    for i in 1..ys.len() {
        let floor = ys[i - 1] + (hs[i - 1] + hs[i]) * 0.5 + min_gap;
        ys[i] = ys[i].max(floor);
    }
    let natural_mean = callouts.iter().map(|c| c.natural_y).sum::<f32>() / callouts.len() as f32;
    let resolved_mean = ys.iter().sum::<f32>() / ys.len() as f32;
    let shift_up = (resolved_mean - natural_mean)
        .max(0.0)
        .min(ys[0] - first_min);
    if shift_up > 0.0 {
        for y in &mut ys {
            *y -= shift_up;
        }
    }
    let last = ys.len() - 1;
    let last_max = y_max - hs[last] * 0.5;
    if ys[last] > last_max {
        ys[last] = last_max;
        for i in (0..last).rev() {
            let ceil = ys[i + 1] - (hs[i] + hs[i + 1]) * 0.5 - min_gap;
            ys[i] = ys[i].min(ceil);
        }
    }
    let mut fits = ys[0] >= first_min - 0.1 && ys[last] <= last_max + 0.1;
    for i in 1..ys.len() {
        if ys[i] - ys[i - 1] < (hs[i - 1] + hs[i]) * 0.5 + min_gap * 0.8 {
            fits = false;
            break;
        }
    }
    let pairs = callouts.into_iter().zip(ys).collect();
    Some((pairs, fits))
}

/// 格式化扇区百分比：整数值不带小数点，非整数保留一位小数，极小正值显示 `<0.1%`。
fn format_percent(share: f64) -> String {
    let pct = share * 100.0;
    if pct <= 0.0 {
        "0%".to_owned()
    } else if pct < 0.1 {
        "<0.1%".to_owned()
    } else if (pct - pct.round()).abs() < 0.05 {
        format!("{:.0}%", pct.round())
    } else {
        format!("{pct:.1}%")
    }
}

/// 图例里的数：整数不带小数点。
fn number(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

#[cfg(test)]
mod tests {
    use super::format_percent;

    #[test]
    fn format_percent_handles_tiny_positive_shares() {
        assert_eq!(format_percent(0.0), "0%");
        assert_eq!(format_percent(0.0001), "<0.1%");
        assert_eq!(format_percent(0.0008), "<0.1%");
        assert_eq!(format_percent(0.001), "0.1%");
        assert_eq!(format_percent(0.015), "1.5%");
        assert_eq!(format_percent(0.14), "14%");
        assert_eq!(format_percent(0.845), "84.5%");
        assert_eq!(format_percent(1.0), "100%");
    }
}
