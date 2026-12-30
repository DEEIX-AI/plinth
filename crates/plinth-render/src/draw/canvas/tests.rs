//! `Canvas` 的测试：混合与覆盖率的取整、圆角、阴影、描边的裁剪，
//! 以及跳过被不透明卡片覆盖的像素。

use super::*;

const ALL: IRect = IRect {
    x0: i32::MIN,
    y0: i32::MIN,
    x1: i32::MAX,
    y1: i32::MAX,
};

fn canvas(px: &mut [u32], w: usize, h: usize) -> Canvas<'_> {
    Canvas::new(px, w, h, w)
}

#[test]
fn span_loops_match_the_single_pixel_functions() {
    let row: Vec<u32> = (0..1031u32)
        .map(|i| 0xff00_0000 | ((i * 89) & 0xff) << 16 | ((i * 3) & 0xff) << 8 | ((i * 17) & 0xff))
        .collect();
    let other: Vec<u32> = row.iter().rev().copied().collect();
    let weights: Vec<u32> = (0..row.len() as u32).map(|i| i % 257).collect();
    let run = |f: &dyn Fn(&mut [u32])| {
        let mut out = row.clone();
        f(&mut out);
        out
    };
    for (color, a) in [(0x00c8_4010, 0), (0x80c8_4010, 128), (0xfe01_ff7f, 256)] {
        let sa = a.min(255);

        // 半透明矩形按颜色自带的透明度填满，结果与逐像素调用 `blend` 相同。
        let want: Vec<u32> = row.iter().map(|&p| blend(p, color, 255)).collect();
        assert_eq!(run(&|o| wide::mix_span(o, color, color >> 24)), want);
        let want: Vec<u32> = row.iter().map(|&p| mix(p, color, sa)).collect();
        assert_eq!(run(&|o| wide::mix_span(o, color, sa)), want);
        let want: Vec<u32> = other.iter().map(|&s| mix(s, color, sa)).collect();
        assert_eq!(run(&|o| wide::mix_from(o, &other, color, sa)), want);

        let want: Vec<u32> = (0..row.len()).map(|i| lerp(other[i], row[i], a)).collect();
        assert_eq!(run(&|o| wide::lerp_rows(o, &other, &row, a)), want);

        let want: Vec<u32> = (0..row.len()).map(|i| lerp(row[i], other[i], a)).collect();
        assert_eq!(run(&|o| wide::lerp_onto(o, &other, a)), want);

        let want: Vec<u32> = (0..row.len())
            .map(|i| lerp(row[i], lerp(row[i], other[i], weights[i]), a))
            .collect();
        assert_eq!(
            run(&|o| wide::lerp_pairs_onto(o, &row, &other, &weights, a)),
            want
        );
    }
}

/// 返回逐像素判断覆盖率、按四个相邻像素取样的合成结果；实现独立于 `Canvas::blend_layer`。
fn reference_layer(
    (w, h): (usize, usize),
    under: u32,
    layer: &[u32],
    (opacity, scale, radius): (f32, f32, f32),
) -> Vec<u32> {
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let (hw, hh, r) = (cx * scale, cy * scale, radius * scale);
    let channel = |p: u32, shift: u32| (p >> shift) & 0xff;
    let mut out = vec![under; w * h];
    for y in 0..h {
        let py = (y as f32 + 0.5 - cy).abs();
        let sy = (cy + (y as f32 + 0.5 - cy) / scale - 0.5).clamp(0.0, (h - 1) as f32);
        let (y0, fy) = (sy.floor() as usize, ((sy - sy.floor()) * 256.0) as u32);
        let y1 = (y0 + 1).min(h - 1);
        for x in 0..w {
            let px = (x as f32 + 0.5 - cx).abs();
            if px > hw + 1.0 || py > hh + 1.0 {
                continue;
            }
            let qx = px - (hw - r);
            let qy = py - (hh - r);
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r;
            let a = (opacity * (0.5 - d).clamp(0.0, 1.0) * 256.0).round() as u32;
            let sx = (cx + (x as f32 + 0.5 - cx) / scale - 0.5).clamp(0.0, (w - 1) as f32);
            let (x0, fx) = (sx.floor() as usize, ((sx - sx.floor()) * 256.0) as u32);
            let x1 = (x0 + 1).min(w - 1);
            let ch = |shift: u32| {
                let c = |px: usize, py: usize| channel(layer[py * w + px], shift);
                let top = c(x0, y0) * (256 - fx) + c(x1, y0) * fx;
                let bottom = c(x0, y1) * (256 - fx) + c(x1, y1) * fx;
                let s = (top * (256 - fy) + bottom * fy) >> 16;
                let d = channel(under, shift);
                ((d * (256 - a) + s * a) >> 8) << shift
            };
            out[y * w + x] = ch(24) | ch(16) | ch(8) | ch(0);
        }
    }
    out
}

#[test]
fn composite_matches_the_pixel_by_pixel_result() {
    let (w, h) = (41usize, 29usize);
    let under = 0xc220_3040u32;
    let layer: Vec<u32> = (0..w * h)
        .map(|i| premultiply_argb((i as u32).wrapping_mul(0x496d_8355)))
        .collect();
    let area = IRect::new(0, 0, w as i32, h as i32);
    for opacity in [0.0, 0.25, 0.6, 1.0] {
        for scale in [0.5, 0.9, 0.97, 1.0] {
            for radius in [0.0, 3.0, 8.0, 14.0] {
                let mut px = vec![under; w * h];
                canvas(&mut px, w, h).blend_layer(area, &layer, opacity, scale, radius);
                let expected = reference_layer((w, h), under, &layer, (opacity, scale, radius));
                for (i, (&got, &want)) in px.iter().zip(&expected).enumerate() {
                    // 缩放时纵向、横向分两步取整，每个通道最多相差 2。
                    let tolerance = if scale == 1.0 { 0 } else { 2 };
                    for shift in [24, 16, 8, 0] {
                        let (g, e) = ((got >> shift) & 0xff, (want >> shift) & 0xff);
                        assert!(
                            g.abs_diff(e) <= tolerance,
                            "pixel {i}: {got:x} vs {want:x}, {opacity} {scale} {radius}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn skipping_what_an_opaque_card_covers_changes_nothing_you_can_see() {
    // 依次绘制阴影、半透明边框和遮罩，最后绘制不透明的圆角卡片：无论是否跳过卡片覆盖的像素，
    // 最终像素都必须完全相同。
    let draw = |covered: bool| {
        let mut px = vec![0xff20_4060u32; 40 * 40];
        let mut c = canvas(&mut px, 40, 40);
        let card = IRect::new(8, 6, 24, 26);
        let skip = covered.then(|| Covered::new(card, 5.0));
        c.rect(IRect::new(0, 0, 40, 40), 0x5900_0000, ALL, skip);
        c.shadow(IRect::new(8, 9, 24, 26), 5.0, 6.0, 0x8000_0000, ALL, skip);
        c.rounded_rect(IRect::new(7, 5, 26, 28), [6.0; 4], 0x14ff_ffff, ALL, skip);
        c.rounded_rect(card, [5.0; 4], 0xffee_eeee, ALL, None);
        px
    };
    assert_eq!(draw(true), draw(false));
}

#[test]
fn strokes_blend_once_where_they_cross() {
    let mut px = vec![0xff00_0000u32; 20 * 20];
    let mut c = canvas(&mut px, 20, 20);
    let cross = [
        Stroke::Line(2.0, 10.0, 18.0, 10.0),
        Stroke::Line(10.0, 2.0, 10.0, 18.0),
    ];
    c.stroke(&cross, 2.0, 1.0, 0x80ff_ffff, ALL);
    // 交点与只有一条线经过的像素颜色相同（只叠加一次颜色），距线较远的像素不变。
    assert_eq!(px[10 * 20 + 10], px[10 * 20 + 4]);
    assert_ne!(px[10 * 20 + 4], 0xff00_0000);
    assert_eq!(px[4 * 20 + 4], 0xff00_0000);

    let mut px = vec![0xff00_0000u32; 20 * 20];
    let mut c = canvas(&mut px, 20, 20);
    c.stroke(
        &[Stroke::Circle(10.0, 10.0, 6.0)],
        2.0,
        1.0,
        0xffff_ffff,
        ALL,
    );
    // 圆周上有颜色，圆心处没有颜色。
    assert_eq!(px[10 * 20 + 15], 0xffff_ffff);
    assert_eq!(px[10 * 20 + 10], 0xff00_0000);

    let mut px = vec![0xff00_0000u32; 20 * 20];
    let mut c = canvas(&mut px, 20, 20);
    let upper = Stroke::Arc(10.0, 10.0, 6.0, -std::f32::consts::PI, 0.0);
    c.stroke(&[upper], 2.0, 1.0, 0xffff_ffff, ALL);
    // 上半圆有颜色，下半圆没有。
    assert_eq!(px[4 * 20 + 10], 0xffff_ffff);
    assert_eq!(px[16 * 20 + 10], 0xff00_0000);
}

#[test]
fn shadow_row_spans_match_pixel_distances() {
    let background = 0xffc0_90e0;
    let color = 0x9917_2391;
    let clip = IRect::new(2, 2, 29, 33);
    for (area, radius, blur) in [
        (IRect::new(4, 8, 28, 16), 3.5_f32, 6.5_f32),
        (IRect::new(8, 5, 17, 31), 5.0, 6.0),
        (IRect::new(8, 5, 25, 28), 0.0, 4.0),
    ] {
        for covered in [None, Some(Covered::new(IRect::new(10, 10, 18, 23), 2.0))] {
            let mut pixels = vec![background; 34 * 34];
            canvas(&mut pixels, 34, 34).shadow(area, radius, blur, color, clip, covered);
            let radius = radius.min(area.width().min((area.y1 - area.y0) as usize) as f32 / 2.0);
            let spread = blur.ceil() as i32;
            for y in 0..34 {
                for x in 0..34 {
                    let in_clip =
                        (clip.x0..clip.x1).contains(&x) && (clip.y0..clip.y1).contains(&y);
                    let in_shadow = (area.x0 - spread..area.x1 + spread).contains(&x)
                        && (area.y0 - spread..area.y1 + spread).contains(&y);
                    let want = if in_clip
                        && in_shadow
                        && !covered.is_some_and(|c| {
                            let (left, right) = c.span(y);
                            (left..right).contains(&x)
                        }) {
                        let d = rounded_distance(area, radius, x as f32 + 0.5, y as f32 + 0.5);
                        let u = ((d / blur + 1.0) / 2.0).clamp(0.0, 1.0);
                        let alpha = ((color >> 24) as f32 * (1.0 - u * u * (3.0 - 2.0 * u))) as u32;
                        mix(background, color, alpha)
                    } else {
                        background
                    };
                    assert_eq!(pixels[(y * 34 + x) as usize], want, "shadow pixel {x}, {y}");
                }
            }
        }
    }
}

#[test]
fn polygon_rows_match_four_subpixel_samples_with_clipping() {
    let polygons: &[&[(f32, f32)]] = &[
        &[(2.1, 1.2), (15.6, 1.2), (15.6, 12.8), (2.1, 12.8)],
        &[
            (-3.0, 3.25),
            (10.2, 1.15),
            (16.1, 6.8),
            (12.3, 13.8),
            (1.4, 11.7),
        ],
        &[(4.5, 2.38), (5.13, 15.0), (4.32, 15.0)],
    ];
    let clip = IRect::new(2, 2, 15, 13);
    for &polygon in polygons {
        for gradient in [false, true] {
            let color = |row: i32| {
                if gradient {
                    ((row as u32 * 16) << 24) | 0x0030_b0d0
                } else {
                    0xff30_b0d0
                }
            };
            let background = 0xffe0_c080;
            let mut pixels = vec![background; 18 * 16];
            let mut c = canvas(&mut pixels, 18, 16);
            if gradient {
                c.polygon_rows(polygon, clip, color);
            } else {
                c.polygon(polygon, color(0), clip);
            }
            for y in 0..16 {
                for x in 0..18 {
                    let mut want = background;
                    if (clip.x0..clip.x1).contains(&x) && (clip.y0..clip.y1).contains(&y) {
                        let coverage: f32 = (0..4)
                            .map(|k| {
                                let sy = y as f32 + 0.125 + k as f32 * 0.25;
                                let (mut left, mut right) = (f32::MAX, f32::MIN);
                                for (&(ax, ay), &(bx, by)) in
                                    polygon.iter().zip(polygon.iter().cycle().skip(1))
                                {
                                    if (ay <= sy) != (by <= sy) {
                                        let at = ax + (sy - ay) / (by - ay) * (bx - ax);
                                        (left, right) = (left.min(at), right.max(at));
                                    }
                                }
                                (right.min(x as f32 + 1.0) - left.max(x as f32)).clamp(0.0, 1.0)
                                    * 0.25
                            })
                            .sum();
                        want = blend(want, color(y), (coverage * 255.0).round() as u32);
                    }
                    assert_eq!(
                        pixels[(y * 18 + x) as usize],
                        want,
                        "pixel {x}, {y}, gradient {gradient}"
                    );
                }
            }
        }
    }
}

/// 返回作为参照的覆盖率：逐像素求到每个形状的距离，不筛选形状，每个像素都计算三角函数。
fn reference_coverage(shapes: &[Stroke], width: f32, scale: f32, x: i32, y: i32) -> u32 {
    let (px, py) = ((x as f32 + 0.5) / scale, (y as f32 + 0.5) / scale);
    let distance = |s: Stroke| match s {
        Stroke::Arc(cx, cy, r, from, to) => {
            let angle = (py - cy).atan2(px - cx);
            let on_arc = [angle - TAU, angle, angle + TAU]
                .iter()
                .any(|a| (from..=to).contains(a));
            if on_arc {
                ((px - cx).hypot(py - cy) - r).abs()
            } else {
                let end = |a: f32| (px - cx - r * a.cos()).hypot(py - cy - r * a.sin());
                end(from).min(end(to))
            }
        }
        s => Prepared::new(s, 0.0, scale).distance(px, py),
    };
    let d = shapes.iter().map(|&s| distance(s)).fold(f32::MAX, f32::min);
    ((width * scale / 2.0 + 0.5 - d * scale).clamp(0.0, 1.0) * 255.0) as u32
}

#[test]
fn culled_strokes_match_testing_every_shape() {
    use std::f32::consts::{FRAC_PI_2, PI};
    // 两组样本：图标式的小形状（圆角框、超过半圈的圆弧、零长度的点），以及图表式的大而空的形状
    // （矩形的四条边、斜向长线、折线、大小不同的圆环）。坐标均为非整数，按 1×、2× 和非整数倍
    // 各绘制一次，与逐像素求全部形状距离的结果逐点比较。
    let (x, y) = (3.3, 2.6);
    let icon = [
        Stroke::Line(x + 1.5, y, x + 10.5, y),
        Stroke::Arc(x + 10.5, y + 1.5, 1.5, -FRAC_PI_2, 0.0),
        Stroke::Line(x + 12.0, y + 1.5, x + 12.0, y + 9.5),
        Stroke::Arc(x + 6.0, y + 6.0, 4.0, -0.75 * PI, PI),
        Stroke::Arc(x + 6.0, y + 6.0, 2.5, 0.0, 1.75 * PI),
        Stroke::Circle(x + 3.0, y + 9.0, 1.2),
        Stroke::Line(x + 8.0, y + 9.0, x + 8.0, y + 9.0),
    ];
    let diagram = [
        Stroke::Line(x, y, x + 60.0, y),
        Stroke::Line(x + 60.0, y, x + 60.0, y + 30.0),
        Stroke::Line(x + 60.0, y + 30.0, x, y + 30.0),
        Stroke::Line(x, y + 30.0, x, y),
        Stroke::Line(x + 5.0, y + 40.0, x + 55.0, y + 33.0),
        Stroke::Line(x + 10.0, y + 31.0, x + 13.5, y + 52.0),
        Stroke::Line(x + 13.5, y + 52.0, x + 20.2, y + 55.1),
        Stroke::Circle(x + 30.0, y + 15.0, 9.5),
        Stroke::Circle(x + 45.0, y + 45.0, 0.6),
    ];
    for (shapes, scale) in [&icon[..], &diagram[..]]
        .into_iter()
        .flat_map(|s| [1.0, 2.0, 1.5].map(|k| (s, k)))
    {
        let area = stroke_area(shapes, 1.25, scale).unwrap();
        let mask = StrokeRaster::new(shapes, 1.25, scale).unwrap().mask();
        let w = area.width();
        for yy in area.y0..area.y1 {
            for xx in area.x0..area.x1 {
                let i = (yy - area.y0) as usize * w + (xx - area.x0) as usize;
                let want = reference_coverage(shapes, 1.25, scale, xx, yy);
                assert_eq!(u32::from(mask[i]), want, "({xx}, {yy}) ×{scale}");
            }
        }
    }
}

#[test]
fn rounded_rect_spans_match_pixel_by_pixel() {
    // 分为左角、实心部分、右角三部分绘制，结果与逐像素判断相同：奇数宽度（两个半径之和大于
    // 宽度）、半透明、被卡片覆盖一部分的情况都包括在内。
    let reference = |area: IRect, radii: [f32; 4], color: u32, covered: Option<Covered>| {
        let mut px = vec![0xff20_4060u32; 30 * 30];
        let limit = ((area.x1 - area.x0).min(area.y1 - area.y0) as f32 / 2.0).max(0.0);
        let radii = radii.map(|r| r.clamp(0.0, limit));
        let r_max = radii.iter().copied().fold(0.0, f32::max).ceil() as i32;
        let center = (
            (area.x0 + area.x1) as f32 / 2.0,
            (area.y0 + area.y1) as f32 / 2.0,
        );
        let v = area.intersect(IRect::new(0, 0, 30, 30));
        for y in v.y0..v.y1 {
            let py = y as f32 + 0.5;
            let solid = if y >= area.y0 + r_max && y < area.y1 - r_max {
                i32::MIN..i32::MAX
            } else {
                area.x0 + r_max..area.x1 - r_max
            };
            for (a, b) in uncovered(v, covered, y) {
                for x in a..b {
                    let p = &mut px[y as usize * 30 + x as usize];
                    if solid.contains(&x) {
                        *p = blend(*p, color, 255);
                        continue;
                    }
                    let px = x as f32 + 0.5;
                    let r = corner_radius(radii, px < center.0, py < center.1);
                    let d = rounded_distance(area, r, px, py);
                    let cov = ((0.5 - d).clamp(0.0, 1.0) * 255.0) as u32;
                    if cov > 0 {
                        *p = blend(*p, color, cov);
                    }
                }
            }
        }
        px
    };
    let cases = [
        (IRect::new(2, 3, 21, 17), [6.0, 2.0, 0.0, 4.5]),
        (IRect::new(4, 4, 5, 12), [4.0; 4]),
        (IRect::new(-3, 1, 30, 25), [7.0; 4]),
    ];
    for (area, radii) in cases {
        for color in [0xffee_eeee, 0x80ff_ffff] {
            for covered in [None, Some(Covered::new(IRect::new(6, 6, 12, 14), 3.0))] {
                let mut px = vec![0xff20_4060u32; 30 * 30];
                canvas(&mut px, 30, 30).rounded_rect(area, radii, color, ALL, covered);
                let want = reference(area, radii, color, covered);
                assert!(px == want, "{area:?} {radii:?} {color:08x}");
            }
        }
    }
}

/// 覆盖率已是最终值的蒙版，绘制结果与按恒等映射表逐像素叠加相同，包括覆盖率为 0 和 255、
/// 半透明的颜色，以及裁剪后只显示一部分的情况。
#[test]
fn coverage_matches_mask_with_an_identity_gamma() {
    let identity: [u8; 256] = std::array::from_fn(|i| i as u8);
    let (w, h) = (37, 9);
    let data: Vec<u8> = (0..w * h).map(|i| (i * 7 % 256) as u8).collect();
    let dst: Vec<u32> = (0..w * h)
        .map(|i| 0xff00_0000 | (i as u32).wrapping_mul(2_654_435_761) >> 8)
        .collect();
    let clips = [ALL, IRect::new(3, 2, 30, 7)];
    for color in [
        0xffff_ffff,
        0xff12_3456,
        0x8040_c0ff,
        0x01ff_0000,
        0x00ff_ffff,
    ] {
        for (area, clip) in [IRect::new(0, 0, 37, 9), IRect::new(-5, -2, 32, 7)]
            .into_iter()
            .flat_map(|area| clips.map(|clip| (area, clip)))
        {
            let (mut a, mut b) = (dst.clone(), dst.clone());
            canvas(&mut a, w, h).mask(area, &data, color, &identity, clip);
            canvas(&mut b, w, h).coverage(area, &data, color, clip);
            assert!(a == b, "{color:08x} {area:?} {clip:?}");
        }
    }
}

#[test]
fn layered_fill_matches_filling_then_drawing_each_rect() {
    let rect = |x0, y0, x1, y1| IRect { x0, y0, x1, y1 };
    let rects = [
        (rect(1, 1, 4, 6), 0xff11_1111),
        // 与上一个重叠；alpha 不是 `0xff`。
        (rect(3, 0, 9, 3), 0x0022_2222),
        // 超出画布。
        (rect(-5, 5, 30, 40), 0xff33_3333),
        // 空矩形、完全位于画布之外的矩形。
        (rect(4, 4, 4, 6), 0xff44_4444),
        (rect(-8, 0, 0, 7), 0xff55_5555),
    ];
    // 行宽大于画布宽度；`short` 为真时最后一行没有行尾的填充部分。
    let (w, h, stride) = (9, 7, 12);
    let mut row = Vec::new();
    for (count, short) in [(5, false), (5, true), (1, false), (0, false)] {
        let len = stride * h - if short { stride - w } else { 0 };
        let rects = &rects[..count];
        let mut want = vec![7; len];
        let mut c = Canvas::new(&mut want, w, h, stride);
        c.fill(0x123456);
        for &(area, color) in rects {
            c.rect(area, color | 0xff00_0000, ALL, None);
        }
        let mut got = vec![7; len];
        let mut c = Canvas::new(&mut got, w, h, stride);
        c.fill_layered(0x123456, rects, &mut row);
        assert_eq!(got, want, "{count} 个矩形，short = {short}");
    }
    // 宽度为 0 的画布不 panic。
    canvas(&mut [], 0, 4).fill_layered(0x123456, &rects, &mut row);
}

/// 回归：`paste` 不先裁剪到画布内时，`area` 超出画布会导致越界 panic 或写入下一行。
#[test]
fn pasting_clips_to_the_canvas() {
    // 把 3 × 2 的像素写回左上角位于 `(-1, 1)` 的区域：只有中间、右侧两列的第一行落在 2 × 2 的
    // 画布内，画布上的值应为 `[0, 0, 2, 3]`。
    let mut px = vec![0; 4];
    let mut c = canvas(&mut px, 2, 2);
    let area = IRect::new(-1, 1, 3, 2);
    c.paste(area, &[1, 2, 3, 4, 5, 6]);
    assert_eq!(px, [0, 0, 2, 3]);
    // 叠加颜色的写回同样先裁剪；完全位于画布之外的区域不写入。
    let mut px = vec![0; 4];
    let mut c = canvas(&mut px, 2, 2);
    c.paste_tinted(IRect::new(1, -1, 2, 2), &[0xff00_0000; 4], 0x80ff_ffff);
    c.paste(IRect::new(5, 5, 1, 1), &[9]);
    assert_eq!(px[0], 0);
    assert_ne!(px[1], 0);
    assert_eq!(px[2..], [0, 0]);
}

#[test]
fn window_frame_rounds_corners_premultiplied_and_draws_single_border() {
    for scale in [1.0f32, 2.0] {
        let w = (80.0 * scale) as usize;
        let h = (60.0 * scale) as usize;
        let bg = 0xfff0_f0f0u32;
        let border = 0x8000_0000u32;
        let mut px = vec![bg; w * h];
        let mut c = canvas(&mut px, w, h);
        c.window_frame(12.0 * scale, scale, border, true);

        // 四个最外角像素完全透明。
        for &(x, y) in &[(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)] {
            assert_eq!(px[y * w + x], 0, "scale {scale} corner ({x}, {y})");
        }

        // 沿顶边进入圆角时，alpha 单调平滑递增到完全不透明。
        let alphas: Vec<u32> = (0..(12 * scale as usize)).map(|x| px[x] >> 24).collect();
        assert!(
            alphas.windows(2).all(|w| w[0] <= w[1]),
            "scale {scale} non-monotonic corner alphas: {alphas:?}"
        );
        assert_eq!(alphas[0], 0);
        assert!(*alphas.last().unwrap() > 0);

        // 所有半透明/不透明像素都满足预乘不变式（r <= a, g <= a, b <= a）。
        for &p in &px {
            let a = (p >> 24) & 0xff;
            assert!(((p >> 16) & 0xff) <= a, "{p:08x}");
            assert!(((p >> 8) & 0xff) <= a, "{p:08x}");
            assert!((p & 0xff) <= a, "{p:08x}");
        }

        // 四条直边中点处有清晰的描边（且无重复混合），内部远离边框保持原底色。
        let top_mid = px[w / 2];
        let bot_mid = px[(h - 1) * w + w / 2];
        let left_mid = px[(h / 2) * w];
        let right_mid = px[(h / 2) * w + (w - 1)];
        let want_edge = blend(bg, border, 255);
        assert_eq!(top_mid, want_edge);
        assert_eq!(bot_mid, want_edge);
        assert_eq!(left_mid, want_edge);
        assert_eq!(right_mid, want_edge);
        assert_eq!(px[(h / 2) * w + w / 2], bg);

        // 非透明矩形模式（如 X11 退化路径）：保留所有像素为不透明并画出四角对齐的矩形描边。
        let mut opaque_px = vec![bg; w * h];
        let mut c2 = canvas(&mut opaque_px, w, h);
        c2.window_frame(12.0 * scale, scale, border, false);
        assert!(opaque_px.iter().all(|&p| (p >> 24) == 0xff));
        assert_eq!(opaque_px[0], want_edge);
        assert_eq!(opaque_px[w - 1], want_edge);
        assert_eq!(opaque_px[(h - 1) * w], want_edge);
        assert_eq!(opaque_px[h * w - 1], want_edge);
    }
}

#[test]
fn move_rect_shifts_pixels_in_all_directions_and_clips() {
    let (w, h) = (10usize, 8usize);
    let mut base = vec![0u32; w * h];
    for y in 0..h {
        for x in 0..w {
            base[y * w + x] = 0xff00_0000 | ((y as u32) << 8) | x as u32;
        }
    }
    let rect = IRect::new(2, 1, 6, 5);
    let mut seam = Vec::new();
    for (dx, dy) in [(0, -2), (0, 2), (-1, 0), (2, -1)] {
        let mut got = base.clone();
        Canvas::new(&mut got, w, h, w).move_rect(rect, (dx, dy), &mut seam);
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                let p = got[y as usize * w + x as usize];
                let dest_x0 = rect.x0 + dx.max(0);
                let dest_x1 = rect.x1 + dx.min(0);
                let dest_y0 = rect.y0 + dy.max(0);
                let dest_y1 = rect.y1 + dy.min(0);
                let in_dest = (dest_x0..dest_x1).contains(&x) && (dest_y0..dest_y1).contains(&y);
                if in_dest {
                    let sx = (x - dx) as usize;
                    let sy = (y - dy) as usize;
                    assert_eq!(p, base[sy * w + sx], "({dx},{dy}) at ({x},{y})");
                } else {
                    assert_eq!(p, base[y as usize * w + x as usize], "untouched ({x},{y})");
                }
            }
        }
    }
}

#[test]
fn limited_canvas_prevents_writes_outside_region() {
    let (w, h) = (40usize, 30usize);
    let bg = 0xff22_3344u32;
    let region = IRect::new(8, 6, 16, 14);
    let full_area = IRect::new(0, 0, w as i32, h as i32);
    let layer = vec![0xffff_0000u32; w * h];

    let mut px = vec![bg; w * h];
    {
        let mut canvas = Canvas::new(&mut px, w, h, w);
        let mut sub = canvas.limited(region);
        sub.rect(full_area, 0xff11_2233, full_area, None);
        sub.paste_tinted(full_area, &layer, 0x8000_ff00);
        sub.blend_layer(full_area, &layer, 0.5, 0.9, 6.0);
        sub.blend_layer_at(
            full_area,
            &layer,
            (20.0, 15.0),
            (1.0, 1.0),
            1.0,
            4.0,
            0.5,
            full_area,
        );
        sub.window_frame(8.0, 1.0, 0x80ff_ffff, true);
    }

    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let inside = (region.x0..region.x1).contains(&x) && (region.y0..region.y1).contains(&y);
            if !inside {
                assert_eq!(
                    px[y as usize * w + x as usize],
                    bg,
                    "pixel outside region modified at ({x}, {y})"
                );
            }
        }
    }
}

#[test]
fn finish_card_matches_shadow_under_opaque_rounded_card() {
    let outer_bg = 0xfff3_f3f4u32;
    let card_bg = 0xffff_ffffu32;
    let specs = [
        (
            240usize,
            200usize,
            IRect::new(20, 16, 200, 160),
            12.0_f32,
            IRect::new(0, 0, 240, 200),
        ),
        (
            240,
            200,
            IRect::new(20, 16, 200, 160),
            12.0,
            IRect::new(10, 8, 120, 120),
        ),
        (
            48,
            48,
            IRect::new(14, 12, 18, 18),
            10.0,
            IRect::new(0, 0, 48, 48),
        ),
    ];
    let shadows = [
        RawShadow {
            blur: 4.0,
            offset_x: 0.0,
            offset_y: 1.0,
            color: 0x0d00_0000,
            alpha: 13.0,
        },
        RawShadow {
            blur: 14.0,
            offset_x: 0.0,
            offset_y: 4.0,
            color: 0x1600_0000,
            alpha: 22.0,
        },
    ];
    for (w, h, card, radius, clip) in specs {
        let mut ref_px = vec![outer_bg; w * h];
        {
            let mut c = canvas(&mut ref_px, w, h);
            for s in &shadows {
                let shifted = IRect {
                    x0: card.x0,
                    y0: card.y0 + s.offset_y as i32,
                    x1: card.x1,
                    y1: card.y1 + s.offset_y as i32,
                };
                c.shadow(shifted, radius, s.blur, s.color, clip, None);
            }
            c.rounded_rect(card, [radius; 4], card_bg, clip, None);
        }

        let mut got_px = vec![outer_bg; w * h];
        {
            let mut c = canvas(&mut got_px, w, h);
            c.rect(card, card_bg, clip, None);
            c.finish_card(card, radius, outer_bg, None, &shadows, clip);
        }

        let r = radius.min((card.x1 - card.x0).min(card.y1 - card.y0) as f32 / 2.0);
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                let idx = y as usize * w + x as usize;
                let (a, b) = (ref_px[idx], got_px[idx]);
                if (clip.x0..clip.x1).contains(&x)
                    && (clip.y0..clip.y1).contains(&y)
                    && rounded_distance(card, r, x as f32 + 0.5, y as f32 + 0.5) <= -0.5
                {
                    assert_eq!(b, card_bg, "corner interior darkened at ({x}, {y})");
                }
                for shift in [16, 8, 0] {
                    let diff = (((a >> shift) & 0xff) as i32 - ((b >> shift) & 0xff) as i32).abs();
                    assert!(
                        diff <= 1,
                        "mismatch at ({x}, {y}) on ({w}x{h}): ref={a:08x} got={b:08x}"
                    );
                }
            }
        }
    }
}

#[test]
fn joined_tab_shadow_matches_full_width_drawing_through_clips() {
    let (w, h) = (460, 180);
    let background = 0xfff3_f3f4;
    let card = IRect::new(12, 88, 430, 70);
    let shadow = RawShadow {
        blur: 9.5,
        offset_x: 0.0,
        offset_y: -2.5,
        color: 0x9000_0000,
        alpha: 144.0,
    };
    // 透明层把卡片上缘的计算范围扩到整幅图，作为逐像素的全宽对照。
    let reference = RawShadow {
        offset_y: -(h as f32),
        alpha: 0.0,
        ..shadow
    };
    for x0 in [card.x0, 180, card.x1 - 100] {
        let tab = RawJoinedTab {
            x0,
            x1: x0 + 100,
            y0: 16,
            top_r: 8.0,
            flare_r: 18.5,
        };
        let render = |layers: &[RawShadow], clip| {
            let mut pixels = vec![background; w * h];
            canvas(&mut pixels, w, h).finish_card(card, 12.0, background, Some(tab), layers, clip);
            pixels
        };
        for clip in [
            ALL,
            IRect::new(120, 5, 80, 130),
            IRect::new(400, 10, 37, 40),
        ] {
            let expected = render(&[shadow, reference], clip);
            let actual = render(&[shadow], clip);
            assert!(actual == expected, "tab x={x0}, clip={clip:?}");
        }
    }
}

#[test]
fn finish_card_with_joined_tab_keeps_tab_and_flares_clean() {
    let (w, h) = (180usize, 140usize);
    let outer_bg = 0xfff3_f3f4u32;
    let card_bg = 0xffff_ffffu32;
    let card = IRect::new(24, 48, 130, 76);
    let shadows = [RawShadow {
        blur: 14.0,
        offset_x: 0.0,
        offset_y: 3.0,
        color: 0x2000_0000,
        alpha: 32.0,
    }];
    let render_joined = |x0: i32, x1: i32| {
        let tab = RawJoinedTab {
            x0,
            y0: 16,
            x1,
            top_r: 8.0,
            flare_r: 7.0,
        };
        let mut px = vec![outer_bg; w * h];
        let mut c = canvas(&mut px, w, h);
        c.rect(card, card_bg, ALL, None);
        c.rounded_rect(
            IRect::new(tab.x0, tab.y0, tab.x1 - tab.x0, card.y0 - tab.y0),
            [tab.top_r, tab.top_r, 0.0, 0.0],
            card_bg,
            ALL,
            None,
        );
        let f = tab.flare_r as i32;
        if tab.x0 > card.x0 + 1 {
            c.round_corners(
                IRect::new(tab.x0 - 2 * f, card.y0 - 2 * f, 2 * f, 2 * f),
                tab.flare_r,
                card_bg,
                IRect::new(tab.x0 - f, card.y0 - f, f, f),
            );
        }
        c.round_corners(
            IRect::new(tab.x1, card.y0 - 2 * f, 2 * f, 2 * f),
            tab.flare_r,
            card_bg,
            IRect::new(tab.x1, card.y0 - f, f, f),
        );
        c.finish_card(card, 12.0, outer_bg, Some(tab), &shadows, ALL);
        px
    };

    // Centered joined tab: pure white card/tab/flares inside and exterior shadow outside.
    let centered = render_joined(56, 104);
    for (x, y) in [
        (card.x0 + 4, card.y0 + 4),
        (card.x1 - 5, card.y0 + 4),
        (card.x1 - 5, card.y1 - 5),
        (card.x0 + 4, card.y1 - 5),
        (80, 32),
        (60, 20),
        (80, card.y0),
        (55, card.y0 - 1),
        (104, card.y0 - 1),
    ] {
        assert_eq!(centered[y as usize * w + x as usize], card_bg);
    }
    let luma = |argb: u32| (argb >> 8) & 0xff;
    let outer_luma = luma(outer_bg);
    for (x, y) in [
        (card.x0 - 2, card.y0 + 38),
        (card.x1 + 1, card.y0 + 38),
        (card.x0 + 65, card.y1 + 2),
        (124, card.y0 - 2),
        (80, 14),
    ] {
        assert!(luma(centered[y as usize * w + x as usize]) < outer_luma);
    }

    // Flush-left joined tab: straight continuous left wall, rounded tab top-left, intact card bottom-left.
    let flush = render_joined(card.x0, 88);
    assert_eq!(
        flush[(card.y0 + 1) as usize * w + (card.x0 + 1) as usize],
        card_bg
    );
    assert_ne!(flush[16usize * w + card.x0 as usize], card_bg);
    assert_ne!(
        flush[(card.y1 - 1) as usize * w + card.x0 as usize],
        card_bg
    );
    assert_eq!(flush[(card.y0 - 1) as usize * w + 88usize], card_bg);
}

#[test]
fn premultiplied_mix_blend_replace_and_paste_tinted_preserve_alpha() {
    let assert_premul = |p: u32| {
        let a = (p >> 24) & 0xff;
        assert!(((p >> 16) & 0xff) <= a, "{p:08x}");
        assert!(((p >> 8) & 0xff) <= a, "{p:08x}");
        assert!((p & 0xff) <= a, "{p:08x}");
    };

    // Opaque dst remains bit-for-bit opaque.
    let opaque_dst = 0xff30_6090;
    let src = 0x80c0_4020;
    let mixed = mix(opaque_dst, src, 128);
    assert_eq!(mixed >> 24, 0xff);
    for shift in [16, 8, 0] {
        let s = (src >> shift) & 0xff;
        let d = (opaque_dst >> shift) & 0xff;
        assert_eq!((mixed >> shift) & 0xff, div255(s * 128 + d * (255 - 128)));
    }

    // Translucent premultiplied dst follows Porter-Duff source-over across all channels.
    let dst_premul = premultiply_argb(0x4020_4080);
    let over = blend(dst_premul, src, 255);
    assert_premul(over);
    let sa = div255(0x80 * 255);
    let da = 255 - sa;
    let want_a = div255(255 * sa + ((dst_premul >> 24) & 0xff) * da);
    assert_eq!((over >> 24) & 0xff, want_a);
    for shift in [16, 8, 0] {
        let s = (src >> shift) & 0xff;
        let d = (dst_premul >> shift) & 0xff;
        assert_eq!((over >> shift) & 0xff, div255(s * sa + d * da));
    }

    // Blending onto fully transparent dst produces premultiplied src.
    let on_clear = blend(0, 0x80ff_8040, 255);
    assert_premul(on_clear);
    assert_eq!(on_clear, premultiply_argb(0x80ff_8040));

    // `replace_rect` writes premultiplied alpha directly without blending or forcing 0xff.
    let mut px = vec![0xffff_ffffu32; 4 * 4];
    let tint = premultiply_argb(0x241e_2228);
    let mut c = canvas(&mut px, 4, 4);
    c.replace_rect(IRect::new(1, 1, 2, 2), tint, ALL, None);
    assert_eq!(px[0], 0xffff_ffff);
    assert_eq!(px[4 + 1], tint);
    assert_eq!(px[2 * 4 + 2], tint);
    assert_premul(tint);

    // `paste_tinted` preserves alpha on translucent pixels and matches `mix`.
    let src_buf = vec![tint, 0xff10_2030, tint, 0xff40_5060];
    let mut pasted = vec![0u32; 4];
    let mut c = canvas(&mut pasted, 2, 2);
    c.paste_tinted(IRect::new(0, 0, 2, 2), &src_buf, 0x8000_0000);
    for (&got, &orig) in pasted.iter().zip(&src_buf) {
        assert_premul(got);
        assert_eq!(got, mix(orig, 0x8000_0000, 0x80));
    }
    assert!((pasted[0] >> 24) < 0xff);
    assert_eq!(pasted[1] >> 24, 0xff);
}

#[test]
fn finish_card_with_translucent_outer_bg_preserves_premultiplied_corners_and_opaque_interior() {
    let (w, h) = (80usize, 60usize);
    let card = IRect::new(16, 12, 48, 36);
    let card_bg = 0xffff_ffffu32;
    let outer_bg = 0x241e_2228u32;
    let outer_premul = premultiply_argb(outer_bg);
    let shadows = [RawShadow {
        blur: 4.0,
        offset_x: 0.0,
        offset_y: 1.0,
        color: 0x3000_0000,
        alpha: 0x30 as f32,
    }];
    let mut px = vec![outer_premul; w * h];
    let mut c = canvas(&mut px, w, h);
    c.rect(card, card_bg, ALL, None);
    c.finish_card(card, 8.0, outer_bg, None, &shadows, ALL);

    // Interior remains completely opaque card color.
    assert_eq!(px[30 * w + 40], card_bg);
    // Exterior corners remain translucent and every pixel satisfies premultiplied invariant.
    assert!((px[0] >> 24) < 0xff);
    assert_eq!(px[0], outer_premul);
    assert!((px[card.y0 as usize * w + card.x0 as usize] >> 24) < 0xff);
    for &p in &px {
        let a = (p >> 24) & 0xff;
        assert!(((p >> 16) & 0xff) <= a, "{p:08x}");
        assert!(((p >> 8) & 0xff) <= a, "{p:08x}");
        assert!((p & 0xff) <= a, "{p:08x}");
    }
}

#[test]
fn clipped_rgba_rows_match_blending_inside_a_band() {
    let (width, height, stride) = (117, 19, 123);
    let mut data = Vec::new();
    for y in 0..4 {
        for x in 0..97 {
            let alpha = if y == 1 && x == 22 { 128 } else { 255 };
            data.extend_from_slice(&[x, 17 * y, 231 - x, alpha]);
        }
    }
    // 行带从非零位置开始，头尾都被裁剪，底色每行不同，透明行不能直接复制。
    for factor in [1, 3] {
        for opacity in [255, 180] {
            let mut buf: Vec<_> = (0..height * stride)
                .map(|i| 0xff003300 + i as u32)
                .collect();
            let mut expected = buf.clone();
            let mut canvas = Canvas::band(
                &mut buf[3 * stride..15 * stride],
                3,
                (width, height, stride),
            );
            let area = IRect::new(-3, 3, 97 * factor, 4 * factor);
            let clip = IRect::new(6, 3, 85, 11);
            if factor == 1 {
                canvas.rgba(area, &data, opacity, clip);
            } else {
                canvas.rgba_scaled(area, (97, 4), &data, opacity, clip);
            }
            for y in 3..(3 + 4 * factor).min(14) {
                for x in 6..91 {
                    let i = (((y - 3) / factor * 97 + (x + 3) / factor) * 4) as usize;
                    let src = u32::from_be_bytes([data[i + 3], data[i], data[i + 1], data[i + 2]]);
                    let pixel = &mut expected[y as usize * stride + x as usize];
                    *pixel = blend(*pixel, src, opacity);
                }
            }
            assert_eq!(buf, expected);
        }
    }
}

#[test]
fn downscaled_solid_areas_preserve_alpha_and_edges() {
    let blue = [10, 20, 230, 255];
    let clear = [5, 50, 100, 0];
    let row = [blue, blue, clear, clear, blue, clear];
    let rgba = row.repeat(2);
    let mut buf = [0xff454545; 3];
    for opacity in [255, 127] {
        buf.fill(0xff454545);
        canvas(&mut buf, 3, 1).rgba_scaled(
            IRect::new(0, 0, 3, 1),
            (6, 2),
            rgba.as_flattened(),
            opacity,
            ALL,
        );
        assert_eq!(
            buf,
            [
                blend(0xff454545, 0xff0a14e6, opacity),
                0xff454545,
                blend(0xff454545, 0x800a14e6, opacity)
            ]
        );
    }
}

#[test]
fn finish_card_renders_hard_offset_shadow_without_touching_interior() {
    let (w, h) = (80usize, 60usize);
    let outer_bg = 0xfff3_f3f4u32;
    let card_bg = 0xffff_ffffu32;
    let card = IRect::new(16, 12, 48, 36);
    let shadows = [RawShadow {
        blur: 0.0,
        offset_x: 4.0,
        offset_y: 4.0,
        color: 0xff00_0000,
        alpha: 255.0,
    }];
    let mut px = vec![outer_bg; w * h];
    let mut c = canvas(&mut px, w, h);
    c.rect(card, card_bg, ALL, None);
    c.finish_card(card, 0.0, outer_bg, None, &shadows, ALL);

    // Interior remains untouched card_bg.
    assert_eq!(px[card.y0 as usize * w + card.x0 as usize], card_bg);
    assert_eq!(
        px[(card.y1 - 1) as usize * w + (card.x1 - 1) as usize],
        card_bg
    );
    assert_eq!(px[30 * w + 40], card_bg);
    // Offset shadow appears strictly at bottom-right.
    assert_eq!(
        px[(card.y0 + 10) as usize * w + (card.x1 + 2) as usize],
        0xff00_0000
    );
    assert_eq!(
        px[(card.y1 + 2) as usize * w + (card.x0 + 10) as usize],
        0xff00_0000
    );
    // Opposite sides stay outer_bg.
    assert_eq!(
        px[(card.y0 + 10) as usize * w + (card.x0 - 2) as usize],
        outer_bg
    );
    assert_eq!(
        px[(card.y0 - 2) as usize * w + (card.x0 + 10) as usize],
        outer_bg
    );
}

#[test]
fn opaque_glyph_matches_scalar_blend_for_every_tail_and_coverage() {
    let color = 0xff13_87e9;
    let mask: Vec<_> = (0..=255u8).cycle().take(37 * 32).collect();
    let background: Vec<_> = (0..41u32 * 32)
        .map(|i| i.wrapping_mul(0x9e37_79b9))
        .collect();
    for width in 1..=32 {
        let mut got = background.clone();
        let mut want = background.clone();
        for y in 0..32 {
            for x in 0..width {
                let pixel = &mut want[1 + y * 41 + x];
                *pixel = mix(*pixel, color, u32::from(mask[3 + y * 37 + x]));
            }
        }
        wide::coverage_opaque(&mut got[1..], &mask[3..], (41, 37), (width, 32), color);
        assert_eq!(got, want, "width = {width}");
    }
}
