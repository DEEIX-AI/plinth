//! Mermaid 图表共用的几何图元：节点形状尺寸与绘制、边缘裁剪、自环、B 样条平滑、线头、虚线与边界归一化。

use plinth_markdown::mermaid::{Dir, Head, Shape};
use plinth_render::{Color, Rect, Stroke, rounded_outline};

use super::super::Item;
use super::super::math::polyline;
use super::Look;

/// 屏幕上的一点（逻辑像素）。
pub(super) type Point = (f32, f32);

/// 所有项的外框（不小于 `(w, h)`），左上角挪到原点，返回宽高（逻辑像素）。
///
/// 外框四周各留 2 逻辑像素，避免线宽被裁掉一半。
pub(super) fn bounds(items: &mut [Item], w: f32, h: f32) -> (f32, f32) {
    let (w, h, _, _) = bounds_shift(items, w, h);
    (w, h)
}

pub(super) fn bounds_shift(items: &mut [Item], w: f32, h: f32) -> (f32, f32, f32, f32) {
    let (mut x0, mut y0, mut x1, mut y1) = (0f32, 0f32, w, h);
    for item in items.iter() {
        let r = match item.unwrapped() {
            Item::Fill { rect, .. }
            | Item::Path { rect, .. }
            | Item::Polygon { rect, .. }
            | Item::Control { rect, .. }
            | Item::Link { rect, .. }
            | Item::Action { rect, .. } => *rect,
            Item::Text {
                x,
                baseline,
                size,
                span,
                ..
            } => {
                let w = span.as_ref().map_or(0.0, |s| s.advances.iter().sum());
                Rect::new(*x, baseline - size, w, size * 1.3)
            }
            _ => continue,
        };
        (x0, y0, x1, y1) = (
            x0.min(r.x),
            y0.min(r.y),
            x1.max(r.right()),
            y1.max(r.bottom()),
        );
    }
    let pad = 2.0;
    for item in items.iter_mut() {
        *item = item.moved(pad - x0, pad - y0, 0);
    }
    (x1 - x0 + pad * 2.0, y1 - y0 + pad * 2.0, pad - x0, pad - y0)
}

/// 返回装下 `tw × th` 的文字（逻辑像素）所需的形状大小（宽、高）。
///
/// `vertical` 是上下走向的图（横条横着放）。
pub(super) fn shape_size(shape: Shape, tw: f32, th: f32, s: f32, vertical: bool) -> (f32, f32) {
    let (px, py) = (s * 1.0, s * 0.6);
    let (w, h) = (tw + px * 2.0, th + py * 2.0);
    match shape {
        Shape::Rect | Shape::Round => (w, h),
        Shape::Stadium => (w + h / 2.0, h),
        Shape::Subroutine => (w + s, h),
        Shape::Asym => (w + h / 4.0, h),
        Shape::Cylinder => (w, h + cylinder_ry(w) * 2.0),
        Shape::Circle => {
            let d = tw.max(th) + px * 1.2;
            (d, d)
        }
        Shape::DoubleCircle => {
            let d = tw.max(th) + px * 1.2 + s * 0.6;
            (d, d)
        }
        Shape::Diamond => {
            let side = (tw + th) * 0.8 + px * 2.0;
            (side.max(w * 1.3), (side * 0.75).max(h * 1.5))
        }
        Shape::Hexagon => (w + h / 2.0, h),
        Shape::Lean | Shape::LeanLeft | Shape::Trapezoid | Shape::TrapezoidDown => (w + h * 0.6, h),
        Shape::Start | Shape::End => (s, s),
        Shape::Bar if vertical => (s * 5.0, s * 0.5),
        Shape::Bar => (s * 0.5, s * 5.0),
    }
}

/// 圆柱上下椭圆的半高（逻辑像素）：按宽度的 6% 取，限制在 4–10 之间，窄节点不会太扁、
/// 宽节点不会太鼓。
pub(super) fn cylinder_ry(w: f32) -> f32 {
    (w * 0.06).clamp(4.0, 10.0)
}

fn hexagon(r: Rect) -> [Point; 6] {
    let (x0, y0, x1, y1) = (r.x, r.y, r.right(), r.bottom());
    let cy = y0 + r.h / 2.;
    let d = r.h / 4.;
    [
        (x0 + d, y0),
        (x1 - d, y0),
        (x1, cy),
        (x1 - d, y1),
        (x0 + d, y1),
        (x0, cy),
    ]
}

fn slanted(shape: Shape, r: Rect) -> [Point; 4] {
    let (x0, y0, x1, y1) = (r.x, r.y, r.right(), r.bottom());
    let d = r.h * 0.3;
    let (tl, tr, br, bl) = match shape {
        Shape::Lean => (d, 0., -d, 0.),
        Shape::LeanLeft => (0., -d, 0., d),
        Shape::Trapezoid => (d, -d, 0., 0.),
        _ => (0., 0., -d, d),
    };
    [(x0 + tl, y0), (x1 + tr, y0), (x1 + br, y1), (x0 + bl, y1)]
}

fn asymmetric(r: Rect) -> [Point; 5] {
    let (x0, y0, x1, y1) = (r.x, r.y, r.right(), r.bottom());
    [
        (x0, y0),
        (x1, y0),
        (x1, y1),
        (x0, y1),
        (x0 + r.h / 4., y0 + r.h / 2.),
    ]
}

/// 沿走线方向，从节点中心线量到轮廓。off 是垂直于走线的偏移，side 指接点所在的屏幕方向。
pub(super) fn reach(shape: Shape, size: Point, off: f32, side: Dir) -> f32 {
    let vertical = matches!(side, Dir::Down | Dir::Up);
    let positive = matches!(side, Dir::Down | Dir::Right);
    let (w, h) = (size.0 / 2., size.1 / 2.);
    let (across, along) = if vertical { (w, h) } else { (h, w) };
    let r = Rect::new(-w, -h, size.0, size.1);
    // 从外向内的第一个交点。斜边两端共用绘制时的坐标，凹口也能取到正确的一侧。
    let polygon = |vertices: &[Point]| {
        let axes = |(x, y)| if vertical { (x, y) } else { (y, x) };
        let mut prev = axes(vertices[vertices.len() - 1]);
        let mut outer = f32::NEG_INFINITY;
        for &v in vertices {
            let (x, y) = axes(v);
            let (a, b) = prev;
            if x != a && (a.min(x)..=a.max(x)).contains(&off) {
                let cut = b + (y - b) * ((off - a) / (x - a));
                outer = outer.max(if positive { cut } else { -cut });
            }
            prev = (x, y);
        }
        if outer.is_finite() { outer } else { along }
    };
    let arc = |delta: f32, radius: f32| {
        let t = (delta / radius.max(f32::EPSILON)).clamp(0., 1.);
        (1. - t * t).sqrt()
    };
    match shape {
        Shape::Diamond => along * (1. - (off.abs() / across.max(1.)).min(1.)),
        Shape::Circle | Shape::DoubleCircle | Shape::Start | Shape::End => {
            along * arc(off.abs(), across)
        }
        Shape::Hexagon => polygon(&hexagon(r)),
        Shape::Lean | Shape::LeanLeft | Shape::Trapezoid | Shape::TrapezoidDown => {
            polygon(&slanted(shape, r))
        }
        Shape::Asym => polygon(&asymmetric(r)),
        Shape::Stadium => {
            let radius = h.min(w);
            along - radius + radius * arc(off.abs() - (across - radius), radius)
        }
        Shape::Cylinder => {
            let ry = cylinder_ry(size.0);
            if vertical {
                h - ry + ry * arc(off.abs(), w)
            } else {
                w * arc(off.abs() - (h - ry), ry)
            }
        }
        _ => along,
    }
}

/// 矩形 `r` 的四条边（`radius` 为圆角）。
pub(super) fn outline(r: Rect, radius: f32) -> Vec<Stroke> {
    if radius > 0.0 {
        rounded_outline(r.x, r.y, r.w, r.h, radius).to_vec()
    } else {
        closed(&[
            (r.x, r.y),
            (r.right(), r.y),
            (r.right(), r.bottom()),
            (r.x, r.bottom()),
        ])
    }
}

/// 首尾相连的折线。
pub(super) fn closed(points: &[(f32, f32)]) -> Vec<Stroke> {
    let mut all = points.to_vec();
    all.extend(points.first());
    polyline(&all)
}

/// 中心 `(cx, cy)`、半轴 `rx`、`ry` 的椭圆上从角度 `from` 到 `to` 的点。
pub(super) fn ellipse(
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    from: f32,
    to: f32,
    n: usize,
) -> Vec<(f32, f32)> {
    (0..=n)
        .map(|k| {
            let a = from + (to - from) * k as f32 / n as f32;
            (cx + rx * a.cos(), cy + ry * a.sin())
        })
        .collect()
}

/// 画节点的形状（填色和边框）。
///
/// 默认边框线宽为 1 逻辑像素。
pub(super) fn draw_shape(shape: Shape, r: Rect, look: Look, out: &mut Vec<Item>) {
    let (fill, border) = (look.fill, look.border);
    let width = look.border_width;
    let (x0, y0, x1, y1) = (r.x, r.y, r.right(), r.bottom());
    let (cx, cy) = (x0 + r.w / 2.0, y0 + r.h / 2.0);
    let polygon = |points: Vec<(f32, f32)>, out: &mut Vec<Item>| {
        out.push(Item::path(closed(&points), width, border));
        out.insert(out.len() - 1, Item::polygon(points, fill));
    };
    match shape {
        Shape::Rect | Shape::Round | Shape::Subroutine | Shape::Stadium => {
            let radius = match shape {
                Shape::Round => look.round_radius.min(r.h / 2.0),
                Shape::Stadium => r.h / 2.0,
                _ => look.node_radius,
            };
            out.push(Item::Fill {
                rect: r,
                color: fill,
                radius,
            });
            out.push(Item::path(outline(r, radius), width, border));
            if shape == Shape::Subroutine {
                let inset = r.h.min(16.0) / 2.0;
                out.push(Item::path(
                    vec![
                        Stroke::Line(x0 + inset, y0, x0 + inset, y1),
                        Stroke::Line(x1 - inset, y0, x1 - inset, y1),
                    ],
                    width,
                    border,
                ));
            }
        }
        Shape::Circle | Shape::DoubleCircle => {
            let rad = r.w / 2.0;
            out.push(Item::Fill {
                rect: r,
                color: fill,
                radius: rad,
            });
            let mut strokes = vec![Stroke::Circle(cx, cy, rad)];
            if shape == Shape::DoubleCircle {
                strokes.push(Stroke::Circle(cx, cy, rad - 4.0));
            }
            out.push(Item::path(strokes, width, border));
        }
        Shape::Diamond => polygon(vec![(cx, y0), (x1, cy), (cx, y1), (x0, cy)], out),
        Shape::Hexagon => polygon(hexagon(r).to_vec(), out),
        Shape::Lean | Shape::LeanLeft | Shape::Trapezoid | Shape::TrapezoidDown => {
            polygon(slanted(shape, r).to_vec(), out)
        }
        Shape::Asym => {
            let n = r.h / 4.0;
            // 左边有个往里的缺口，不是凸的：分成一个矩形和两个三角形填色。
            out.push(Item::Fill {
                rect: Rect::new(x0 + n, y0, r.w - n, r.h),
                color: fill,
                radius: 0.0,
            });
            out.push(Item::polygon(
                vec![(x0, y0), (x0 + n, y0), (x0 + n, cy)],
                fill,
            ));
            out.push(Item::polygon(
                vec![(x0, y1), (x0 + n, cy), (x0 + n, y1)],
                fill,
            ));
            out.push(Item::path(closed(&asymmetric(r)), width, border));
        }
        Shape::Cylinder => {
            let ry = cylinder_ry(r.w);
            let rx = r.w / 2.0;
            let (top, bottom) = (y0 + ry, y1 - ry);
            use std::f32::consts::{PI, TAU};
            out.push(Item::Fill {
                rect: Rect::new(x0, top, r.w, bottom - top),
                color: fill,
                radius: 0.0,
            });
            out.push(Item::polygon(ellipse(cx, top, rx, ry, 0.0, TAU, 32), fill));
            out.push(Item::polygon(
                ellipse(cx, bottom, rx, ry, 0.0, TAU, 32),
                fill,
            ));
            let mut strokes = polyline(&ellipse(cx, top, rx, ry, 0.0, TAU, 32));
            strokes.extend(polyline(&ellipse(cx, bottom, rx, ry, 0.0, PI, 16)));
            strokes.push(Stroke::Line(x0, top, x0, bottom));
            strokes.push(Stroke::Line(x1, top, x1, bottom));
            out.push(Item::path(strokes, width, border));
        }
        Shape::Start => out.push(Item::Fill {
            rect: r,
            color: look.line,
            radius: r.w / 2.0,
        }),
        Shape::End => {
            out.push(Item::path(
                vec![Stroke::Circle(cx, cy, r.w / 2.0)],
                width,
                look.line,
            ));
            let inner = r.inset(r.w * 0.22, r.h * 0.22);
            out.push(Item::Fill {
                rect: inner,
                color: look.line,
                radius: inner.w / 2.0,
            });
        }
        Shape::Bar => out.push(Item::Fill {
            rect: r,
            color: look.line,
            radius: 1.0,
        }),
    }
}

/// 从形状中心往 `toward` 的方向，和形状边缘的交点。
pub(super) fn clip(shape: Shape, r: Rect, toward: (f32, f32)) -> (f32, f32) {
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let (dx, dy) = (toward.0 - cx, toward.1 - cy);
    let (hw, hh) = (r.w / 2.0, r.h / 2.0);
    if dx.abs() < 1e-3 && dy.abs() < 1e-3 {
        return (cx, cy);
    }
    let t = match shape {
        Shape::Diamond => 1.0 / (dx.abs() / hw + dy.abs() / hh),
        Shape::Circle | Shape::DoubleCircle | Shape::Start | Shape::End => {
            hw / (dx * dx + dy * dy).sqrt()
        }
        _ => {
            let tx = if dx.abs() > 1e-3 {
                hw / dx.abs()
            } else {
                f32::MAX
            };
            let ty = if dy.abs() > 1e-3 {
                hh / dy.abs()
            } else {
                f32::MAX
            };
            tx.min(ty)
        }
    };
    let t = t.min(1.0);
    (cx + dx * t, cy + dy * t)
}

/// 连到自己的线：从右边出去绕一圈回来。
pub(super) fn self_loop(r: Rect, s: f32) -> Vec<(f32, f32)> {
    let (x, cy) = (r.right(), r.y + r.h / 2.0);
    let d = r.h / 4.0;
    vec![
        (x, cy - d),
        (x + s * 1.5, cy - d),
        (x + s * 1.5, cy + d),
        (x, cy + d),
    ]
}

/// 把连线经过的折线点转换为平滑曲线：以各点为控制点的均匀三次 B 样条，首尾两点位于曲线上。
///
/// 曲线不经过中间的控制点，经过多个点的长连线因此不会在每个点处急转。每段曲线转换为三次
/// 贝塞尔曲线后取 8 个点，以折线绘制。
pub(super) fn smooth(points: &[(f32, f32)]) -> Vec<(f32, f32)> {
    if points.len() <= 2 {
        return points.to_vec();
    }
    type P = (f32, f32);
    fn cubic(out: &mut Vec<P>, p0: P, c1: P, c2: P, p1: P) {
        for k in 1..=8 {
            let t = k as f32 / 8.0;
            let u = 1.0 - t;
            let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            out.push((
                a * p0.0 + b * c1.0 + c * c2.0 + d * p1.0,
                a * p0.1 + b * c1.1 + c * c2.1 + d * p1.1,
            ));
        }
    }
    let mut out = vec![points[0]];
    let lerp = |a: (f32, f32), b: (f32, f32), wa: f32, wb: f32| {
        let w = wa + wb;
        ((a.0 * wa + b.0 * wb) / w, (a.1 * wa + b.1 * wb) / w)
    };
    // 以相邻三点 x0、x1、x 确定一段：起点为上一段的终点，控制点位于 x0 与 x1 的三等分处，终点为
    // (x0 + 4·x1 + x) / 6。第一段之前以直线连到 (5·p0 + p1) / 6，最后一段的终点为最后一点。
    let first = lerp(points[0], points[1], 5.0, 1.0);
    out.push(first);
    let mut at = first;
    for w in points.windows(3) {
        let (x0, x1, x) = (w[0], w[1], w[2]);
        let end = (
            (x0.0 + 4.0 * x1.0 + x.0) / 6.0,
            (x0.1 + 4.0 * x1.1 + x.1) / 6.0,
        );
        cubic(
            &mut out,
            at,
            lerp(x0, x1, 2.0, 1.0),
            lerp(x0, x1, 1.0, 2.0),
            end,
        );
        at = end;
    }
    let n = points.len();
    let (x0, x1) = (points[n - 2], points[n - 1]);
    cubic(
        &mut out,
        at,
        lerp(x0, x1, 2.0, 1.0),
        lerp(x0, x1, 1.0, 2.0),
        x1,
    );
    // 去除重复的点：箭头的方向由最后两点确定，两点重合时方向无法确定。
    out.dedup_by(|a, b| (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01);
    out
}

/// 画线头（尖在 `tip`，线从 `from` 那边来），返回线该画到哪里为止。
///
/// `len` 是线头的长度（逻辑像素）。
pub(crate) fn arrow_head(
    head: Head,
    tip: (f32, f32),
    from: (f32, f32),
    len: f32,
    color: Color,
    out: &mut Vec<Item>,
) -> (f32, f32) {
    let (dx, dy) = (tip.0 - from.0, tip.1 - from.1);
    let d = (dx * dx + dy * dy).sqrt().max(1e-3);
    let (ux, uy) = (dx / d, dy / d);
    let back = |k: f32| (tip.0 - ux * len * k, tip.1 - uy * len * k);
    match head {
        Head::Arrow => {
            let base = back(1.0);
            let (px, py) = (-uy * len * 0.45, ux * len * 0.45);
            out.push(Item::polygon(
                vec![tip, (base.0 + px, base.1 + py), (base.0 - px, base.1 - py)],
                color,
            ));
            back(0.8)
        }
        Head::Circle => {
            let r = len * 0.35;
            let c = back(0.35);
            out.push(Item::Fill {
                rect: Rect::new(c.0 - r, c.1 - r, r * 2.0, r * 2.0),
                color,
                radius: r,
            });
            back(0.7)
        }
        Head::Cross => {
            let c = back(0.5);
            let k = len * 0.35;
            out.push(Item::path(
                vec![
                    Stroke::Line(c.0 - k, c.1 - k, c.0 + k, c.1 + k),
                    Stroke::Line(c.0 - k, c.1 + k, c.0 + k, c.1 - k),
                ],
                len * 0.15,
                color,
            ));
            c
        }
        Head::None => tip,
    }
}

/// 虚线：沿折线画 `on` 长、空 `off` 长（都是逻辑像素）。
pub(crate) fn dashed(points: &[(f32, f32)], on: f32, off: f32) -> Vec<Stroke> {
    let mut out = Vec::new();
    let mut drawing = true;
    let mut left = on;
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        let mut at = 0.0;
        while at < len {
            let step = left.min(len - at);
            if drawing {
                let p = |t: f32| (a.0 + (b.0 - a.0) * t / len, a.1 + (b.1 - a.1) * t / len);
                let (p0, p1) = (p(at), p(at + step));
                out.push(Stroke::Line(p0.0, p0.1, p1.0, p1.1));
            }
            at += step;
            left -= step;
            if left <= 1e-3 {
                drawing = !drawing;
                left = if drawing { on } else { off };
            }
        }
    }
    out
}
