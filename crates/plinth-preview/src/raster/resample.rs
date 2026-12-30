//! 轻度缩放时使用的可分离 Catmull–Rom 滤波（预乘 Alpha，无透明边缘黑边）。
//!
//! 在半倍至原尺寸之间缩小、原尺寸至两倍之间放大时启用。原尺寸、两倍及更极端的缩放使用
//! 现有快速路径。整图 [`filtered`] 与分区 [`filtered_region`] 复用同一套全局采样轴，
//! 确保相邻分块与整图结果逐字节一致、无接缝。

use std::ops::Range;
use std::thread;

use super::{PARALLEL_MIN, Pixels};

/// 滤波核的半宽（单位为新像素间距）。
const REACH: f64 = 2.0;

/// 一个新像素在单条轴上用到的原像素窗口（起点与个数），权重保存在 [`Axis::weights`]。
#[derive(Clone, Copy)]
struct Tap {
    start: usize,
    len: usize,
}

/// 一条轴上全部新像素的采样权重表。
struct Axis {
    taps: Vec<Tap>,
    stride: usize,
    weights: Vec<f32>,
}

/// Catmull–Rom 核（`a = -0.5`）。
fn kernel(x: f64) -> f64 {
    let x = x.abs();
    if x < 1.0 {
        (1.5 * x - 2.5) * x * x + 1.0
    } else if x < 2.0 {
        ((-0.5 * x + 2.5) * x - 4.0) * x + 2.0
    } else {
        0.0
    }
}

impl Axis {
    /// 构建将 `from` 个原像素重采样为 `to` 个新像素的归一化权重表。
    fn new(from: usize, to: usize) -> Self {
        if from == to {
            return Self {
                taps: (0..to).map(|i| Tap { start: i, len: 1 }).collect(),
                stride: 1,
                weights: vec![1.0; to],
            };
        }
        let scale = from as f64 / to as f64;
        let reach = REACH * scale.max(1.0);
        let window = |i: usize| {
            let center = (i as f64 + 0.5) * scale - 0.5;
            let lo = (center - reach).ceil().max(0.0) as usize;
            let hi = ((center + reach).floor() as usize).min(from - 1);
            (center, lo, hi)
        };
        let taps: Vec<Tap> = (0..to)
            .map(|i| {
                let (_, lo, hi) = window(i);
                Tap {
                    start: lo,
                    len: hi + 1 - lo,
                }
            })
            .collect();
        let stride = taps.iter().map(|t| t.len).max().unwrap_or(1);
        let mut weights = vec![0.0; to * stride];
        let mut raw = Vec::with_capacity(stride);
        for (i, (tap, row)) in taps
            .iter()
            .zip(weights.chunks_exact_mut(stride))
            .enumerate()
        {
            let (center, ..) = window(i);
            raw.clear();
            let mut sum = 0.0;
            for k in 0..tap.len {
                let v = kernel((tap.start as f64 + k as f64 - center) / scale.max(1.0));
                raw.push(v);
                sum += v;
            }
            let inv = 1.0 / sum;
            for (&v, w) in raw.iter().zip(&mut row[..tap.len]) {
                *w = (v * inv) as f32;
            }
        }
        Self {
            taps,
            stride,
            weights,
        }
    }

    #[inline]
    fn weights(&self, i: usize) -> &[f32] {
        &self.weights[i * self.stride..i * self.stride + self.taps[i].len]
    }

    /// 沿当前轴滤波预乘像素 `line`，仅写入 `cols` 对应的输出列。
    fn filter_range(&self, line: &[[f32; 4]], cols: Range<usize>, out: &mut [[f32; 4]]) {
        for (dst, i) in out.iter_mut().zip(cols) {
            let tap = self.taps[i];
            let mut sum = [0.0f32; 4];
            for (&w, p) in self
                .weights(i)
                .iter()
                .zip(&line[tap.start..tap.start + tap.len])
            {
                sum[0] += w * p[0];
                sum[1] += w * p[1];
                sum[2] += w * p[2];
                sum[3] += w * p[3];
            }
            *dst = sum;
        }
    }
}

fn needs_filter(sw: usize, sh: usize, w: usize, h: usize) -> bool {
    if (w, h) == (sw, sh) {
        return false;
    }
    if w <= sw && h <= sh {
        return w.saturating_mul(2) > sw && h.saturating_mul(2) > sh;
    }
    let double = (sw.saturating_mul(2), sh.saturating_mul(2));
    (sw..=double.0).contains(&w) && (sh..=double.1).contains(&h) && (w, h) != double
}

/// 轻度缩放时使用 Catmull–Rom 滤波返回整张结果；不符合区间条件时返回 `None`。
pub(crate) fn filtered(src: &Pixels, width: u32, height: u32) -> Option<Pixels> {
    let (w, h) = (width.max(1) as usize, height.max(1) as usize);
    let (sw, sh) = (src.width as usize, src.height as usize);
    if !needs_filter(sw, sh, w, h) {
        return None;
    }
    let (columns, lines) = (Axis::new(sw, w), Axis::new(sh, h));
    let mut rgba = vec![0u8; w * h * 4];
    let threads = if sw * sh < PARALLEL_MIN {
        1
    } else {
        thread::available_parallelism().map_or(1, |n| n.get().min(4))
    };
    let rows_each = h.div_ceil(threads);
    thread::scope(|scope| {
        for (i, chunk) in rgba.chunks_mut(rows_each * w * 4).enumerate() {
            let (columns, lines) = (&columns, &lines);
            let first = i * rows_each;
            let mut job = move || render_rows(src, (columns, lines), 0..w, first, chunk);
            if threads == 1 {
                job();
            } else {
                scope.spawn(job);
            }
        }
    });
    Some(Pixels {
        width: w as u32,
        height: h as u32,
        rgba,
    })
}

/// 按全局采样轴渲染目标尺寸 `size` 内的子区域 `region = [x, y, w, h]`，与整图裁剪逐字节一致。
pub(crate) fn filtered_region(src: &Pixels, size: (u32, u32), region: [u32; 4]) -> Option<Pixels> {
    let (tw, th) = (size.0.max(1) as usize, size.1.max(1) as usize);
    let (sw, sh) = (src.width as usize, src.height as usize);
    if !needs_filter(sw, sh, tw, th) {
        return None;
    }
    let x0 = (region[0] as usize).min(tw);
    let y0 = (region[1] as usize).min(th);
    let rw = (region[2] as usize).min(tw - x0);
    let rh = (region[3] as usize).min(th - y0);
    let mut rgba = vec![0u8; rw * rh * 4];
    if rw > 0 && rh > 0 {
        let (columns, lines) = (Axis::new(sw, tw), Axis::new(sh, th));
        render_rows(src, (&columns, &lines), x0..x0 + rw, y0, &mut rgba);
    }
    Some(Pixels {
        width: rw as u32,
        height: rh as u32,
        rgba,
    })
}

fn render_rows(
    src: &Pixels,
    (columns, lines): (&Axis, &Axis),
    cols: Range<usize>,
    first: usize,
    out: &mut [u8],
) {
    let sw = src.width as usize;
    let rw = cols.len();
    let mut premultiplied = vec![[0.0f32; 4]; sw];
    let mut ring = vec![[0.0f32; 4]; lines.stride * rw];
    let mut sum = vec![[0.0f32; 4]; rw];
    let mut next = lines.taps[first].start;
    for (row, line) in out.chunks_exact_mut(rw * 4).enumerate() {
        let tap = lines.taps[first + row];
        for r in next.max(tap.start)..tap.start + tap.len {
            let source = &src.rgba[r * sw * 4..(r + 1) * sw * 4];
            for (p, q) in premultiplied.iter_mut().zip(source.as_chunks::<4>().0) {
                let a = f32::from(q[3]);
                let k = a / 255.0;
                *p = [
                    f32::from(q[0]) * k,
                    f32::from(q[1]) * k,
                    f32::from(q[2]) * k,
                    a,
                ];
            }
            let slot = r % lines.stride;
            columns.filter_range(
                &premultiplied,
                cols.clone(),
                &mut ring[slot * rw..(slot + 1) * rw],
            );
        }
        next = tap.start + tap.len;
        sum.fill([0.0; 4]);
        for (k, &weight) in lines.weights(first + row).iter().enumerate() {
            let slot = (tap.start + k) % lines.stride;
            for (s, p) in sum.iter_mut().zip(&ring[slot * rw..(slot + 1) * rw]) {
                s[0] += weight * p[0];
                s[1] += weight * p[1];
                s[2] += weight * p[2];
                s[3] += weight * p[3];
            }
        }
        for (px, s) in line.as_chunks_mut::<4>().0.iter_mut().zip(&sum) {
            *px = encode(*s);
        }
    }
}

/// 还原预乘 RGBA8，限制 alpha 在 `0..=255` 且 RGB 不超过 alpha 以避免透明边振铃黑边。
fn encode([r, g, b, a]: [f32; 4]) -> [u8; 4] {
    let alpha = a.clamp(0.0, 255.0);
    let a8 = alpha.round() as u8;
    if a8 == 0 {
        return [0; 4];
    }
    let ch = |c: f32| (c.clamp(0.0, alpha) * 255.0 / alpha).round().min(255.0) as u8;
    [ch(r), ch(g), ch(b), a8]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::raster::resize;

    fn sample_grid(w: u32, h: u32) -> Pixels {
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                // Left area: opaque white with 1px dark grid and 1px diagonal line.
                if x < w * 3 / 4 {
                    let dark = x % 8 == 0 || y % 8 == 0 || x == y;
                    let v = if dark { 24 } else { 248 };
                    rgba[i..i + 4].copy_from_slice(&[v, v, v, 255]);
                } else if x >= w * 3 / 4 + 8 && x < w - 10 && y >= 20 && y < h - 20 {
                    // Colored box over transparent background to check premultiplied edge halos.
                    rgba[i..i + 4].copy_from_slice(&[220, 60, 40, 255]);
                }
            }
        }
        Pixels {
            width: w,
            height: h,
            rgba,
        }
    }

    #[test]
    fn filtered_guards_mild_range_only() {
        let src = sample_grid(200, 120);
        assert!(filtered(&src, 200, 120).is_none());
        assert!(filtered(&src, 220, 132).is_some());
        assert!(filtered(&src, 400, 240).is_none());
        assert!(filtered(&src, 500, 300).is_none());
        assert!(filtered(&src, 100, 60).is_none());
        assert!(filtered(&src, 50, 30).is_none());
        assert!(filtered(&src, 180, 108).is_some());
        assert!(filtered(&src, 150, 90).is_some());
        assert!(filtered(&src, 120, 72).is_some());
    }

    #[test]
    fn thin_grid_uniformity_and_transparent_edges_hold() {
        let src = sample_grid(200, 120);
        for (w, h) in [(180, 108), (150, 90), (120, 72)] {
            let cat = filtered(&src, w, h).unwrap();
            let box_px = resize(&src, w, h);

            let line_variance = |img: &Pixels| -> f64 {
                let mut peaks = Vec::new();
                let y = h / 2;
                let max_x = w * 3 / 4 - 4;
                for k in 1u32.. {
                    let src_x = k * 8;
                    if src_x + 4 >= 200 * 3 / 4 {
                        break;
                    }
                    let center = (f64::from(src_x) * f64::from(w) / 200.0).round() as u32;
                    let lo = center.saturating_sub(1);
                    let hi = (center + 1).min(max_x - 1);
                    let peak = (lo..=hi)
                        .map(|x| img.rgba[((y * w + x) * 4) as usize])
                        .min()
                        .unwrap();
                    peaks.push(f64::from(peak));
                }
                let mean = peaks.iter().sum::<f64>() / peaks.len().max(1) as f64;
                peaks.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / peaks.len().max(1) as f64
            };
            assert!(
                line_variance(&cat) <= line_variance(&box_px),
                "{w}x{h}: cat variance {} > box variance {}",
                line_variance(&cat),
                line_variance(&box_px)
            );

            // Far transparent pixels remain fully transparent, and semi-transparent edges near the
            // red box stay reddish rather than acquiring a black halo.
            for y in 0..h {
                for x in 0..w {
                    let i = ((y * w + x) * 4) as usize;
                    let [r, g, b, a] = [
                        cat.rgba[i],
                        cat.rgba[i + 1],
                        cat.rgba[i + 2],
                        cat.rgba[i + 3],
                    ];
                    if a == 0 {
                        assert_eq!([r, g, b, a], [0, 0, 0, 0]);
                    } else if x >= w * 3 / 4 + 4 && a < 250 {
                        assert!(
                            r > 180 && g < 100 && b < 80,
                            "edge halo at ({x},{y}): {r},{g},{b},{a}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn filtered_region_matches_full_image_byte_for_byte() {
        let src = sample_grid(200, 120);
        let (w, h) = (150, 90);
        let full = filtered(&src, w, h).unwrap();
        let mid = 43;
        let top = filtered_region(&src, (w, h), [0, 0, w, mid]).unwrap();
        let bot = filtered_region(&src, (w, h), [0, mid, w, h - mid]).unwrap();
        let mut joined = Vec::with_capacity(full.rgba.len());
        joined.extend_from_slice(&top.rgba);
        joined.extend_from_slice(&bot.rgba);
        assert_eq!(joined, full.rgba);

        let crop = filtered_region(&src, (w, h), [37, 19, 61, 47]).unwrap();
        for y in 0..47u32 {
            let src_start = (((19 + y) * w + 37) * 4) as usize;
            let dst_start = (y * 61 * 4) as usize;
            assert_eq!(
                &crop.rgba[dst_start..dst_start + 61 * 4],
                &full.rgba[src_start..src_start + 61 * 4]
            );
        }
    }
}
