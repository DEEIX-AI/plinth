//! 图层、像素快照与滚动区域搬运绘制，严格遵循 [`Canvas::region`] 裁剪范围。

use super::*;

impl Canvas<'_> {
    /// 把 `rect` 内的像素平移 `(dx, dy)`（物理像素）；移出 `rect` 边界的像素丢弃，
    /// 原先腾出的位置保留旧像素等待调用方重绘。
    pub(crate) fn move_rect(&mut self, rect: IRect, (dx, dy): (i32, i32), seam: &mut Vec<u32>) {
        debug_assert_eq!(self.top, 0);
        let rect = rect.intersect(self.region);
        // `rect` 内像素移动后的落点区间。
        let to = IRect {
            x0: rect.x0 + dx.max(0),
            y0: rect.y0 + dy.max(0),
            x1: rect.x1 + dx.min(0),
            y1: rect.y1 + dy.min(0),
        };
        if to.is_empty() || (dx, dy) == (0, 0) {
            return;
        }
        let (stride, x0, width) = (self.stride, to.x0 as usize, to.width());
        let rows = to.y0 as usize..to.y1 as usize;
        if dx == 0 {
            let columns = (x0, width);
            if crate::parallel::move_rows(
                self.px,
                stride,
                self.threads,
                columns,
                rows.clone(),
                dy,
                seam,
            ) {
                return;
            }
        }
        let from_x = (to.x0 - dx) as usize;
        let mut copy = |y: usize| {
            let from = (y as isize - dy as isize) as usize * stride + from_x;
            self.px.copy_within(from..from + width, y * stride + x0);
        };
        // 后读取的行必须后覆写，避免同缓冲覆盖未读源行。
        if dy > 0 {
            rows.rev().for_each(&mut copy);
        } else {
            rows.for_each(&mut copy);
        }
    }

    /// 复制 `area` 中的像素（物理像素，先裁剪到画布之内），返回实际裁剪到的范围和按行排列的像素。
    ///
    /// 超出画布的部分丢弃；全在画布之外时返回空范围和空 `Vec`。
    pub fn copy(&self, area: IRect) -> (IRect, Vec<u32>) {
        let mut out = Vec::new();
        let area = self.copy_into(area, &mut out);
        (area, out)
    }

    /// 与 [`Self::copy`] 相同，但复制到 `out`（先清空，保留已有容量），返回裁剪后的 `area`。
    ///
    /// 用于每帧都要复制的场景：避免每帧分配并释放数 MB 内存。
    pub fn copy_into(&self, area: IRect, out: &mut Vec<u32>) -> IRect {
        out.clear();
        let area = area.intersect(IRect::new(0, 0, self.width as i32, self.height as i32));
        if area.is_empty() {
            return area;
        }
        let w = area.width();
        out.reserve(w * (area.y1 - area.y0) as usize);
        for y in area.y0..area.y1 {
            let start = (y as usize - self.top) * self.stride + area.x0 as usize;
            out.extend_from_slice(&self.px[start..start + w]);
        }
        area
    }

    /// 把 [`Canvas::copy`] 取出的像素 `px` 写回 `area`；超出 [`Self::region`] 的部分忽略。
    pub fn paste(&mut self, area: IRect, px: &[u32]) {
        for (dst, src) in self.paste_rows(area, px) {
            self.px[dst.clone()].copy_from_slice(&px[src]);
        }
    }

    /// 返回写回 `area`（`px` 按 `area` 的宽排列）时每一行的下标范围：画布中的范围与 `px` 中的范围。
    ///
    /// 两个范围都已裁剪到 [`Self::region`] 内；`px` 的长度与 `area` 不符时不返回任何行。
    fn paste_rows(
        &self,
        area: IRect,
        px: &[u32],
    ) -> impl Iterator<Item = (Range<usize>, Range<usize>)> + use<> {
        let w = area.width();
        let clipped = area.intersect(self.region);
        let valid =
            !area.is_empty() && !clipped.is_empty() && px.len() == w * (area.y1 - area.y0) as usize;
        let rows = if valid { clipped.y0..clipped.y1 } else { 0..0 };
        let (stride, top, cw) = (self.stride, self.top, clipped.width());
        let dx = (clipped.x0 - area.x0).max(0) as usize;
        rows.map(move |y| {
            let dst = (y as usize - top) * stride + clipped.x0 as usize;
            let src = (y - area.y0) as usize * w + dx;
            (dst..dst + cw, src..src + cw)
        })
    }

    /// 与 [`Canvas::paste`] 相同，写回时按 `tint`（非预乘的 `0xAARRGGBB`）的 alpha 叠加一层颜色。
    ///
    /// 一次遍历同时完成写回与压暗，无需写回后再整块绘制一层半透明遮罩。
    pub fn paste_tinted(&mut self, area: IRect, px: &[u32], tint: u32) {
        let sa = tint >> 24;
        if sa == 0 {
            self.paste(area, px);
            return;
        }
        for (dst, src) in self.paste_rows(area, px) {
            wide::mix_from(&mut self.px[dst], &px[src], tint, sa);
        }
    }

    /// 把图层 `layer`（`area` 大小的像素，按行排列）叠加到画布现有的像素上（裁剪到 [`Self::region`]）。
    ///
    /// 图层是 `area` 中圆角半径为 `radius`（物理像素）的圆角矩形，以中心为原点缩放 `scale`，再按
    /// 不透明度 `opacity`（0–1）叠加。
    pub fn blend_layer(
        &mut self,
        area: IRect,
        layer: &[u32],
        opacity: f32,
        scale: f32,
        radius: f32,
    ) {
        let (w, h) = (area.width(), area.height());
        if area.is_empty() || layer.len() != w * h {
            return;
        }
        let vis = area.intersect(self.region);
        if vis.is_empty() {
            return;
        }
        let opacity = opacity.clamp(0.0, 1.0);
        let scale = scale.max(0.01);
        let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
        let (hw, hh, r) = (cx * scale, cy * scale, radius * scale);
        let samples = |n: usize, c: f32| -> Vec<(usize, usize, u32)> {
            (0..n)
                .map(|i| {
                    let s = (c + (i as f32 + 0.5 - c) / scale - 0.5).clamp(0.0, (n - 1) as f32);
                    let i0 = s.floor() as usize;
                    (i0, (i0 + 1).min(n - 1), ((s - i0 as f32) * 256.0) as u32)
                })
                .collect()
        };
        let (xs, ys) = (samples(w, cx), samples(h, cy));
        let scaled = (scale - 1.0).abs() >= 1e-4;
        let full = (opacity * 256.0).round() as u32;
        if full == 0 {
            return;
        }
        let edge = |px: f32, py: f32| {
            let qx = px - (hw - r);
            let qy = py - (hh - r);
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r;
            (opacity * (0.5 - d).clamp(0.0, 1.0) * 256.0).round() as u32
        };
        let columns = if scaled { w } else { 0 };
        let (mut blended, mut before, mut after) = (
            vec![0u32; columns],
            vec![0u32; columns],
            vec![0u32; columns],
        );
        let weights: Vec<u32> = xs.iter().map(|&(_, _, fx)| fx).collect();
        let (x_lo, x_hi) = ((vis.x0 - area.x0) as usize, (vis.x1 - area.x0) as usize);
        let (y_lo, y_hi) = ((vis.y0 - area.y0) as usize, (vis.y1 - area.y0) as usize);

        for (y, &(y0, y1, fy)) in ys.iter().enumerate().skip(y_lo).take(y_hi - y_lo) {
            let py = (y as f32 + 0.5 - cy).abs();
            if py > hh + 1.0 {
                continue;
            }
            let half = if py >= hh - 1.0 {
                0.0
            } else if py < hh - r - 1.0 {
                hw - 1.0
            } else {
                hw - r - 1.0
            };
            let inner = if half > 0.0 {
                let from = ((cx - half - 0.5).floor() as isize + 1).clamp(0, w as isize) as usize;
                let to = ((cx + half - 0.5).ceil() as isize).clamp(0, w as isize) as usize;
                (from, to.max(from))
            } else {
                (w, w)
            };
            let source: &[u32] = if scaled {
                let (top, bottom) = (&layer[y0 * w..][..w], &layer[y1 * w..][..w]);
                wide::lerp_rows(&mut blended, top, bottom, fy);
                &blended
            } else {
                &layer[y * w..][..w]
            };
            let sample = |x: usize| {
                if scaled {
                    let (x0, x1, fx) = xs[x];
                    lerp(source[x0], source[x1], fx)
                } else {
                    source[x]
                }
            };
            let i0 = inner.0.clamp(x_lo, x_hi);
            let i1 = inner.1.clamp(i0, x_hi);
            let row = self.span(area.y0 + y as i32, vis.x0, vis.x1);
            let (left, rest) = row.split_at_mut(i0 - x_lo);
            let (middle, right) = rest.split_at_mut(i1 - i0);

            if !middle.is_empty() {
                if scaled {
                    let (span, fxs) = (&xs[i0..i1], &weights[i0..i1]);
                    let (first, second) = (&mut before[..span.len()], &mut after[..span.len()]);
                    for ((a, b), &(sx0, sx1, _)) in first.iter_mut().zip(&mut *second).zip(span) {
                        (*a, *b) = (source[sx0], source[sx1]);
                    }
                    wide::lerp_pairs_onto(middle, first, second, fxs, full);
                } else {
                    wide::lerp_onto(middle, &source[i0..i1], full);
                }
            }
            for (part, start) in [(left, x_lo), (right, i1)] {
                for (p, x) in part.iter_mut().zip(start..) {
                    let px = (x as f32 + 0.5 - cx).abs();
                    if px > hw + 1.0 {
                        continue;
                    }
                    let a = edge(px, py);
                    if a > 0 {
                        *p = lerp(*p, sample(x), a);
                    }
                }
            }
        }
    }

    /// 把图层 `layer`（`area` 大小的物理像素，按行排列）绕物理坐标锚点 `pivot` 缩放 `scale`、
    /// 平移 `offset` 后，以圆角 `radius`（物理像素）和整体不透明度 `opacity`（0–1）叠加到 `clip` 区域内。
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    pub fn blend_layer_at(
        &mut self,
        area: IRect,
        layer: &[u32],
        pivot: (f32, f32),
        offset: (f32, f32),
        scale: f32,
        radius: f32,
        opacity: f32,
        clip: IRect,
    ) {
        let (w, h) = (area.width(), area.height());
        if area.is_empty() || layer.len() != w * h {
            return;
        }
        let opacity = opacity.clamp(0.0, 1.0);
        let full = (opacity * 256.0).round() as u32;
        if full == 0 {
            return;
        }
        let clip = clip.intersect(self.region);
        if clip.is_empty() {
            return;
        }
        let scale = scale.max(0.01);
        let inv_scale = 1.0 / scale;
        let (dst_x0, dst_x1) = (
            pivot.0 + (area.x0 as f32 - pivot.0) * scale + offset.0,
            pivot.0 + (area.x1 as f32 - pivot.0) * scale + offset.0,
        );
        let (dst_y0, dst_y1) = (
            pivot.1 + (area.y0 as f32 - pivot.1) * scale + offset.1,
            pivot.1 + (area.y1 as f32 - pivot.1) * scale + offset.1,
        );
        let x_start = (dst_x0.floor() as i32 - 1).max(clip.x0);
        let x_end = (dst_x1.ceil() as i32 + 1).min(clip.x1);
        let y_start = (dst_y0.floor() as i32 - 1).max(clip.y0);
        let y_end = (dst_y1.ceil() as i32 + 1).min(clip.y1);
        if x_start >= x_end || y_start >= y_end {
            return;
        }

        let (dcx, dcy) = ((dst_x0 + dst_x1) * 0.5, (dst_y0 + dst_y1) * 0.5);
        let (hw, hh) = ((dst_x1 - dst_x0) * 0.5, (dst_y1 - dst_y0) * 0.5);
        let r = (radius * scale).clamp(0.0, hw.min(hh));
        let scaled = (scale - 1.0).abs() >= 1e-4
            || (offset.0 - offset.0.round()).abs() >= 1e-4
            || (offset.1 - offset.1.round()).abs() >= 1e-4;

        let cols = (x_end - x_start) as usize;
        let mut xs: Vec<(usize, usize, u32)> = Vec::with_capacity(cols);
        let mut weights: Vec<u32> = Vec::with_capacity(cols);
        let max_x = (w - 1) as f32;
        let max_y = (h - 1) as f32;
        for x in x_start..x_end {
            let sx = (pivot.0 + (x as f32 + 0.5 - offset.0 - pivot.0) * inv_scale
                - area.x0 as f32
                - 0.5)
                .clamp(0.0, max_x);
            let x0 = sx.floor() as usize;
            let x1 = (x0 + 1).min(w - 1);
            let fx = ((sx - x0 as f32) * 256.0) as u32;
            xs.push((x0, x1, fx));
            weights.push(fx);
        }

        let edge = |px: f32, py: f32| {
            let qx = px - (hw - r);
            let qy = py - (hh - r);
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r;
            (opacity * (0.5 - d).clamp(0.0, 1.0) * 256.0).round() as u32
        };

        let stride = self.stride;
        let xs_ref = &xs;
        let weights_ref = &weights;
        let process_band = |dst_band: &mut [u32], band_y0: i32| {
            let band_rows = dst_band.len() / stride;
            let mut blended = vec![0u32; if scaled { w } else { 0 }];
            let mut before = vec![0u32; if scaled { cols } else { 0 }];
            let mut after = vec![0u32; if scaled { cols } else { 0 }];

            for local_y in 0..band_rows {
                let y = band_y0 + local_y as i32;
                let py = (y as f32 + 0.5 - dcy).abs();
                if py > hh + 1.0 {
                    continue;
                }
                let sy = (pivot.1 + (y as f32 + 0.5 - offset.1 - pivot.1) * inv_scale
                    - area.y0 as f32
                    - 0.5)
                    .clamp(0.0, max_y);
                let y0 = sy.floor() as usize;
                let y1 = (y0 + 1).min(h - 1);
                let fy = ((sy - y0 as f32) * 256.0) as u32;

                let half = if py >= hh - 1.0 {
                    0.0
                } else if py < hh - r - 1.0 {
                    hw - 1.0
                } else {
                    hw - r - 1.0
                };
                let inner = if half > 0.0 {
                    let from = ((dcx - half - 0.5).floor() as i32 + 1).clamp(x_start, x_end);
                    let to = ((dcx + half - 0.5).ceil() as i32).clamp(from, x_end);
                    ((from - x_start) as usize, (to - x_start) as usize)
                } else {
                    (cols, cols)
                };

                let source: &[u32] = if scaled {
                    if fy == 0 || y0 == y1 {
                        &layer[y0 * w..][..w]
                    } else {
                        let (top, bottom) = (&layer[y0 * w..][..w], &layer[y1 * w..][..w]);
                        wide::lerp_rows(&mut blended, top, bottom, fy);
                        &blended
                    }
                } else {
                    &layer[y0 * w..][..w]
                };

                let row = &mut dst_band[local_y * stride + x_start as usize..][..cols];
                let (left, rest) = row.split_at_mut(inner.0);
                let (middle, right) = rest.split_at_mut(inner.1 - inner.0);

                if !middle.is_empty() {
                    if !scaled && xs_ref[inner.0].0 + middle.len() <= w {
                        let sx0 = xs_ref[inner.0].0;
                        if full == 256 {
                            middle.copy_from_slice(&source[sx0..sx0 + middle.len()]);
                        } else {
                            wide::lerp_onto(middle, &source[sx0..sx0 + middle.len()], full);
                        }
                    } else {
                        let (span, fxs) =
                            (&xs_ref[inner.0..inner.1], &weights_ref[inner.0..inner.1]);
                        if before.len() < span.len() {
                            before.resize(span.len(), 0);
                            after.resize(span.len(), 0);
                        }
                        let (first, second) = (&mut before[..span.len()], &mut after[..span.len()]);
                        for ((a, b), &(x0, x1, _)) in first.iter_mut().zip(&mut *second).zip(span) {
                            (*a, *b) = (source[x0], source[x1]);
                        }
                        if full == 256 {
                            wide::lerp_pairs(middle, first, second, fxs);
                        } else {
                            wide::lerp_pairs_onto(middle, first, second, fxs, full);
                        }
                    }
                }

                for (part, base_idx) in [(left, 0), (right, inner.1)] {
                    for (p, idx) in part.iter_mut().zip(base_idx..) {
                        let x = x_start + idx as i32;
                        let px = (x as f32 + 0.5 - dcx).abs();
                        if px > hw + 1.0 {
                            continue;
                        }
                        let a = edge(px, py);
                        if a > 0 {
                            let c = if scaled {
                                let (x0, x1, fx) = xs_ref[idx];
                                lerp(source[x0], source[x1], fx)
                            } else {
                                source[xs_ref[idx].0]
                            };
                            *p = if a == 256 { c } else { lerp(*p, c, a) };
                        }
                    }
                }
            }
        };

        let threads = self.threads;
        let total_rows = (y_end - y_start) as usize;
        let dst_all = self.lines(y_start, y_end);
        let pixels = total_rows * cols;
        if threads > 1 && total_rows >= 32 && pixels >= 200_000 {
            crate::parallel::bands(
                dst_all,
                stride,
                threads,
                pixels * BLEND_COST,
                |first, dst_band| process_band(dst_band, y_start + first as i32),
            );
            return;
        }
        process_band(dst_all, y_start);
    }
}
