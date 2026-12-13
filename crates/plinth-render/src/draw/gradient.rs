//! 线性渐变与径向渐变：色标插值、预乘透明度混色与 4×4 有序抖动。

use crate::{Color, Rect};

/// 渐变色带在矩形区域内的布局方式。
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum GradientShape {
    /// 经过矩形中心、按角度 `angle`（单位：度，0° 向上，顺时针为正，90° 从左到右，180° 从上到下）
    /// 的线性渐变；线段长度覆盖四角，使两端的颜色正好落在边界角落处。
    Linear(f32),
    /// 从矩形中心向外扩散的椭圆径向渐变，离心率随矩形宽高比例自适应，在四角处抵达末尾色标。
    Radial,
}

/// 渐变上的一个色标：位于 `at`（范围 `0.0..=1.0`）处的颜色 `color`。
///
/// 相邻色标之间在预乘透明度空间中线性插值，避免半透明渐变向透明色过渡时发灰；
/// 位置小于前一个色标的色标会对齐到前一色标位置，形成硬边界。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorStop {
    /// 色标颜色（非预乘 sRGB）。
    pub color: Color,
    /// 色标位置，从 `0.0`（起点）到 `1.0`（终点）。
    pub at: f32,
}

impl ColorStop {
    /// 创建一个位于 `at`（`0.0..=1.0`）处的色标。
    pub const fn new(color: Color, at: f32) -> ColorStop {
        ColorStop { color, at }
    }
}

/// 渐变色表采样点数。
pub(crate) const RAMP: usize = 256;

/// 色表中的单条记录：按 `(a, r, g, b)` 排列的 8.8 定点数，供 4×4 `Bayer` 抖动消弭色带。
pub(crate) type Fine = [u16; 4];

/// 将 `stops` 经 `ink` 调整不透明度后采样为长度 [`RAMP`] 的色表写入 `ramp`；`stops` 为空时全透明。
pub(crate) fn ramp(stops: &[ColorStop], ink: impl Fn(Color) -> Color, ramp: &mut Vec<Fine>) {
    let premultiplied = |c: Color| [c.r * c.a, c.g * c.a, c.b * c.a, c.a];
    let fine = |c: Color| {
        let c = ink(c);
        [c.a, c.r, c.g, c.b].map(|v| (v.clamp(0.0, 1.0) * 255.0 * 256.0) as u16)
    };
    ramp.clear();
    let at = |i: usize| {
        stops[..=i]
            .iter()
            .fold(f32::NEG_INFINITY, |acc, s| acc.max(s.at))
    };
    let mut next = 0usize;
    ramp.extend((0..RAMP).map(|i| {
        let t = i as f32 / (RAMP - 1) as f32;
        while next < stops.len() && at(next) <= t {
            next += 1;
        }
        let color = match next {
            _ if stops.is_empty() => Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            },
            0 => stops[0].color,
            n if n == stops.len() => stops[n - 1].color,
            n => {
                let (a, b) = (stops[n - 1].color, stops[n].color);
                let span = at(n) - at(n - 1);
                let k = if span > 0.0 {
                    (t - at(n - 1)) / span
                } else {
                    1.0
                };
                let (p, q) = (premultiplied(a), premultiplied(b));
                let [r, g, b, alpha] = std::array::from_fn(|idx| p[idx] + (q[idx] - p[idx]) * k);
                if alpha <= 0.0 {
                    Color {
                        r: a.r,
                        g: a.g,
                        b: a.b,
                        a: 0.0,
                    }
                } else {
                    Color {
                        r: r / alpha,
                        g: g / alpha,
                        b: b / alpha,
                        a: alpha,
                    }
                }
            }
        };
        fine(color)
    }));
}

/// 整条渐变色表是否完全透明（所有采样点 alpha 均为 0）。
pub(crate) fn is_ramp_clear(ramp: &[Fine]) -> bool {
    ramp.iter().all(|c| c[0] < 256)
}

/// 物理像素坐标到渐变色表位置的投影参数。
#[derive(Clone, Copy)]
pub(crate) enum Layout {
    /// 位置计算公式：`x * dx + y * dy + t0`。
    Linear { dx: f32, dy: f32, t0: f32 },
    /// 按矩形半宽高归一化后的椭圆径向距离。
    Radial { cx: f32, cy: f32, kx: f32, ky: f32 },
}

impl Layout {
    /// 为物理像素范围 `area` 计算 `shape` 的投影参数。
    pub(crate) fn new(shape: GradientShape, area: Rect) -> Layout {
        let (cx, cy) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
        match shape {
            GradientShape::Linear(angle) => {
                let (sin, cos) = angle.to_radians().sin_cos();
                let (ux, uy) = (sin, -cos);
                let length = (area.w * sin).abs() + (area.h * cos).abs();
                let scale = if length > 0.0 { 1.0 / length } else { 0.0 };
                let (dx, dy) = (ux * scale, uy * scale);
                Layout::Linear {
                    dx,
                    dy,
                    t0: 0.5 - cx * dx - cy * dy,
                }
            }
            GradientShape::Radial => {
                let reach = |half: f32| match half * std::f32::consts::SQRT_2 {
                    r if r > 0.0 => 1.0 / r,
                    _ => 0.0,
                };
                Layout::Radial {
                    cx,
                    cy,
                    kx: reach(area.w / 2.0),
                    ky: reach(area.h / 2.0),
                }
            }
        }
    }

    /// 计算像素中心 `(x, y)` 对应的色表下标。
    #[inline(always)]
    pub(crate) fn index(self, x: f32, y: f32) -> usize {
        let t = match self {
            Layout::Linear { dx, dy, t0 } => x * dx + y * dy + t0,
            Layout::Radial { cx, cy, kx, ky } => {
                let (u, v) = ((x - cx) * kx, (y - cy) * ky);
                (u * u + v * v).sqrt()
            }
        };
        (t * (RAMP - 1) as f32 + 0.5).clamp(0.0, (RAMP - 1) as f32) as usize
    }
}

/// 4×4 `Bayer` 有序抖动阈值表，单位 1/256 色阶。
const BAYER: [u16; 16] = {
    let order = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
    let mut out = [0; 16];
    let mut i = 0;
    while i < 16 {
        out[i] = order[i] * 16 + 8;
        i += 1;
    }
    out
};

/// 将 8.8 定点色表项 `color` 按相对渐变框左上角的坐标 `(x, y)` 做 4×4 抖动取整为 `0xAARRGGBB`。
#[inline(always)]
pub(crate) fn dither(color: Fine, x: i32, y: i32) -> u32 {
    let d = BAYER[((y & 3) * 4 + (x & 3)) as usize];
    let level = |v: u16| u32::from(v.saturating_add(d) >> 8);
    let [a, r, g, b] = color.map(level);
    (a << 24) | (r << 16) | (g << 8) | b
}
