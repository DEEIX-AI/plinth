//! 图标描边与细线宽度的物理像素网格对齐。
//!
//! 1 倍和分数倍（125%、150%、175%）缩放下，未对齐像素边界的横竖线条或非整数像素线宽会
//! 产生半透明溢色，导致线性图标发虚或相邻分隔线粗细不一致。本模块对不含倾斜旋转的描边形状
//! 计算不超过半个物理像素的微调量，使直线边缘尽量落在整数物理像素上。

use super::canvas::Stroke;

/// 单组图标最多采集的直笔画数量。
const MAX_STEMS: usize = 48;

/// 图标微调允许的相对比例，优先保持原尺寸 `1.0`。
const SIZE_SCALES: &[f32] = &[1.0, 0.99, 1.01, 0.98, 1.02];

/// 把逻辑像素线宽（通常为 1 px 边框或分割线）规范为整数物理像素对应的逻辑像素厚度。
///
/// 至少保留 1 个物理像素（`1.0 / scale`），其余按四舍五入或向下取整避免 150%/175% 缩放下
/// 同为 1 逻辑像素的边框随坐标取整出现 1 px / 2 px 跳变。
pub fn snap_stroke_width(width: f32, scale: f32) -> f32 {
    if !width.is_finite() || !scale.is_finite() || width <= 0.0 || scale <= 0.0 {
        return width;
    }
    (width * scale).floor().max(1.0) / scale
}

/// 一条沿轴向的直笔画：在相对物理像素坐标系中的位置与长度。
type Stem = (f32, f32);

#[derive(Clone, Copy)]
struct Stems {
    items: [Stem; MAX_STEMS],
    len: usize,
}

impl Stems {
    const EMPTY: Self = Self {
        items: [(0.0, 0.0); MAX_STEMS],
        len: 0,
    };

    fn push(&mut self, stem: Stem) {
        if let Some(slot) = self.items.get_mut(self.len) {
            *slot = stem;
            self.len += 1;
        }
    }

    /// 返回在 `room` 范围内使所有直笔画边缘模糊总量最小的物理像素位移，以及剩余模糊量。
    fn best_shift(&self, scale: f32, origin: f32, half_w: f32, room: (f32, f32)) -> (f32, f32) {
        let stems = &self.items[..self.len];
        if stems.is_empty() {
            return (0.0, 0.0);
        }
        let blur = |at: f32| {
            let part = |edge: f32| (edge - edge.floor()) * (edge.ceil() - edge);
            part(at - half_w) + part(at + half_w)
        };
        let total = |by: f32| -> f32 {
            stems
                .iter()
                .map(|&(pos, len)| len * blur(origin + pos * scale + by))
                .sum()
        };
        let mut best = (0.0f32, total(0.0));
        for &(pos, _) in stems {
            let at = origin + pos * scale;
            for edge in [at - half_w, at + half_w] {
                let by = edge.round() - edge;
                if by < room.0 || by > room.1 {
                    continue;
                }
                let blurred = total(by);
                let nearer = blurred < best.1 + 1e-3 && by.abs() < best.0.abs();
                if blurred < best.1 - 1e-3 || nearer {
                    best = (by, blurred);
                }
            }
        }
        best
    }
}

/// 把 `shapes` 中包含的横竖直线与小圆点对齐到物理像素边界后写入 `out`。
///
/// 若所有形状均不含水平/竖直直线且无小圆点（如纯对角线或圆弧），原样写入 `out`。
pub(crate) fn snap_strokes(shapes: &[Stroke], width: f32, scale: f32, out: &mut Vec<Stroke>) {
    out.clear();
    if shapes.is_empty() || !scale.is_finite() || scale <= 0.0 || width <= 0.0 {
        out.extend_from_slice(shapes);
        return;
    }

    let mut across = Stems::EMPTY;
    let mut down = Stems::EMPTY;
    let mut dots = [Stems::EMPTY; 2];
    let (mut min_x, mut min_y) = (f32::MAX, f32::MAX);
    let (mut max_x, mut max_y) = (f32::MIN, f32::MIN);
    let mut extend = |x: f32, y: f32| {
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
    };

    let width_px = width * scale;
    for &shape in shapes {
        match shape {
            Stroke::Line(x0, y0, x1, y1) => {
                extend(x0, y0);
                extend(x1, y1);
                if (x0 - x1).abs() < 1e-4 && (y1 - y0).abs() > 1e-4 {
                    across.push((x0, (y1 - y0).abs() * scale));
                }
                if (y0 - y1).abs() < 1e-4 && (x1 - x0).abs() > 1e-4 {
                    down.push((y0, (x1 - x0).abs() * scale));
                }
            }
            Stroke::Circle(cx, cy, r) if width_px + 2.0 * r * scale <= 1.5 => {
                extend(cx, cy);
                dots[0].push((cx, 1.0));
                dots[1].push((cy, 1.0));
            }
            Stroke::Circle(cx, cy, r) | Stroke::Arc(cx, cy, r, ..) => {
                extend(cx - r, cy - r);
                extend(cx + r, cy + r);
            }
        }
    }

    let mut half_w = [width_px / 2.0; 2];
    if across.len == 0 && dots[0].len > 0 {
        across = dots[0];
        half_w[0] = 0.5;
    }
    if down.len == 0 && dots[1].len > 0 {
        down = dots[1];
        half_w[1] = 0.5;
    }
    if across.len == 0 && down.len == 0 {
        out.extend_from_slice(shapes);
        return;
    }

    let span_x = (max_x - min_x).max(0.0);
    let span_y = (max_y - min_y).max(0.0);
    let side_px = span_x.max(span_y) * scale;
    let cx = (min_x + max_x) * 0.5;
    let cy = (min_y + max_y) * 0.5;

    let mut best = (1.0f32, (0.0f32, 0.0f32), f32::MAX);
    for &factor in SIZE_SCALES
        .iter()
        .filter(|&&f| (f - 1.0).abs() * side_px <= 1.0)
    {
        let s = scale * factor;
        // 以图标中心为锚点缩放后，相对原坐标原点的偏移。
        let origin_x = cx * scale * (1.0 - factor);
        let origin_y = cy * scale * (1.0 - factor);
        let (dx, blur_x) = across.best_shift(s, origin_x, half_w[0], (-0.5, 0.5));
        let (dy, blur_y) = down.best_shift(s, origin_y, half_w[1], (-0.5, 0.5));
        let blur = blur_x + blur_y;
        if blur < best.2 * 0.9 {
            best = (factor, (dx, dy), blur);
        }
    }

    let (factor, (dx_px, dy_px), _) = best;
    let dx = dx_px / scale;
    let dy = dy_px / scale;
    let map_x = |x: f32| cx + (x - cx) * factor + dx;
    let map_y = |y: f32| cy + (y - cy) * factor + dy;

    out.extend(shapes.iter().map(|&shape| match shape {
        Stroke::Line(x0, y0, x1, y1) => Stroke::Line(map_x(x0), map_y(y0), map_x(x1), map_y(y1)),
        Stroke::Circle(x, y, r) => Stroke::Circle(map_x(x), map_y(y), r * factor),
        Stroke::Arc(x, y, r, from, to) => Stroke::Arc(map_x(x), map_y(y), r * factor, from, to),
    }));
}
