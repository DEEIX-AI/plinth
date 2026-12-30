//! 将 CPUI 的 24 格笔画映射到设备像素。位置和笔宽一起对齐，避免小图标的平行线虚实不一。

use cpui_icons::{GRID, IconName, Shape};
use plinth_render::{Color, Frame, Rect, Stroke};

use super::{STROKE, Strokes};

pub(super) fn draw(
    frame: &mut Frame<'_>,
    glyph: IconName,
    center: (f32, f32),
    side: f32,
    color: Color,
    clip: Rect,
) {
    draw_turned(frame, (glyph, 0.0), center, side, STROKE, color, clip);
}

pub(super) fn draw_turned(
    frame: &mut Frame<'_>,
    (glyph, degrees): (IconName, f32),
    (cx, cy): (f32, f32),
    side: f32,
    width: f32,
    color: Color,
    clip: Rect,
) {
    if side <= 0.0 {
        return;
    }
    // 静止图标按设备像素微调。旋转时保持中心和半径不变，以免动画跳动。
    let (unit, left, top) = if degrees == 0.0 {
        let scale = frame.scale();
        let place = glyph.placement(side * scale, width * scale);
        let origin = |c: f32, offset: f32| (((c - side * 0.5) * scale).round() + offset) / scale;
        (
            place.side / scale / GRID,
            origin(cx, place.offset.0),
            origin(cy, place.offset.1),
        )
    } else {
        (side / GRID, cx - side * 0.5, cy - side * 0.5)
    };
    let (sin, cos) = degrees.to_radians().sin_cos();
    let point = |(x, y): (f32, f32)| {
        if degrees == 0.0 {
            return (left + x * unit, top + y * unit);
        }
        let dx = (x - GRID * 0.5) * unit;
        let dy = (y - GRID * 0.5) * unit;
        (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos)
    };
    // cpui-icons 的单个图标最多含 40 个笔画。
    let mut strokes = Strokes::<40>::new();
    for shape in &glyph.shapes() {
        strokes.push(match *shape {
            Shape::Line { from, to } => {
                let (x, y) = point(from);
                let (u, v) = point(to);
                Stroke::Line(x, y, u, v)
            }
            Shape::Circle { center, radius } => {
                let (x, y) = point(center);
                Stroke::Circle(x, y, radius * unit)
            }
            Shape::Arc {
                center,
                radius,
                start,
                end,
            } => {
                let (x, y) = point(center);
                // 起点保持在 [-π, π)，与渲染器的 atan2 范围一致。
                let angle = (start + degrees + 180.0).rem_euclid(360.0) - 180.0;
                Stroke::Arc(
                    x,
                    y,
                    radius * unit,
                    angle.to_radians(),
                    (angle + (end - start)).to_radians(),
                )
            }
        });
    }
    frame.stroke(strokes.as_slice(), width, color, clip);
}
