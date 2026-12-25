//! 圆角形状、裁切和阴影。

use super::*;

/// [`Canvas::finish_card`] 使用的一层外侧阴影参数（物理像素）。
#[derive(Clone, Copy)]
pub(crate) struct RawShadow {
    pub blur: f32,
    pub offset_x: f32,
    pub offset_y: f32,
    pub color: u32,
    pub alpha: f32,
}

/// [`Canvas::finish_card`] 使用的连通活页标签参数（物理像素）。
#[derive(Clone, Copy)]
pub(crate) struct RawJoinedTab {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub top_r: f32,
    pub flare_r: f32,
}

/// [`Canvas::finish_card`] 内部使用的卡片与可选连通标签几何（物理像素）。
#[derive(Clone, Copy)]
struct CardShape {
    card: IRect,
    radius: f32,
    joined: Option<RawJoinedTab>,
}

#[inline(always)]
fn shadow_opacity(distance: f32, blur: f32, alpha: f32) -> u32 {
    if blur <= 0.5 {
        let cov = (0.5 - distance).clamp(0.0, 1.0);
        (alpha * cov) as u32
    } else {
        let u = ((distance / blur + 1.0) / 2.0).clamp(0.0, 1.0);
        (alpha * (1.0 - u * u * (3.0 - 2.0 * u))) as u32
    }
}

#[inline(always)]
fn tab_distance(tab: RawJoinedTab, card: IRect, card_radius: f32, px: f32, py: f32) -> f32 {
    let half_y = card.y0 + ((card.y1 - card.y0) / 2).max(1);
    let join_limit = (card.y1 - card_radius.ceil() as i32 - 2).max(card.y0 + 1);
    let join_y1 = (card.y0 + (card_radius + tab.flare_r).ceil() as i32 + 4)
        .min(join_limit)
        .min(half_y)
        .max(card.y0 + 1);
    let area = IRect {
        x0: tab.x0,
        y0: tab.y0,
        x1: tab.x1,
        y1: join_y1,
    };
    let r = if py <= (tab.y0 as f32 + tab.top_r + 1.0).min(card.y0 as f32) {
        tab.top_r
    } else {
        0.0
    };
    rounded_distance(area, r, px, py)
}

#[inline(always)]
fn card_union_distance(shape: CardShape, px: f32, py: f32) -> f32 {
    let dc = rounded_distance(shape.card, shape.radius, px, py);
    let Some(tab) = shape.joined else {
        return dc;
    };
    let dt = tab_distance(tab, shape.card, shape.radius, px, py);
    let mid_x = (tab.x0 + tab.x1) as f32 * 0.5;
    let flush_left = tab.x0 <= shape.card.x0 + 1 && px <= mid_x;
    let flush_right = tab.x1 >= shape.card.x1 - 1 && px >= mid_x;
    if tab.flare_r > 0.0 && !flush_left && !flush_right {
        let f = tab.flare_r;
        dc.min(dt).max(f) - (f - dc).max(0.0).hypot((f - dt).max(0.0))
    } else {
        dc.min(dt)
    }
}

#[inline(always)]
fn composite_shadows(
    mut dst: u32,
    shape: CardShape,
    shadows: &[RawShadow],
    px: f32,
    py: f32,
    edge_cov: u32,
) -> u32 {
    for &s in shadows {
        let d = card_union_distance(shape, px - s.offset_x, py - s.offset_y);
        let op = shadow_opacity(d, s.blur, s.alpha);
        let op = if edge_cov >= 255 {
            op
        } else {
            div255(op * edge_cov)
        };
        if op > 0 {
            dst = mix(dst, s.color, op);
        }
    }
    dst
}

impl Canvas<'_> {
    /// 绘制圆角矩形，四个角的半径依次是左上、右上、右下、左下。
    ///
    /// 半径超过短边的一半时按一半计。圆角边缘按像素中心到圆弧的距离做抗锯齿。
    /// 跳过 `covered` 中的像素。
    pub fn rounded_rect(
        &mut self,
        area: IRect,
        radii: [f32; 4],
        color: u32,
        clip: IRect,
        covered: Option<Covered>,
    ) {
        let limit = ((area.x1 - area.x0).min(area.y1 - area.y0) as f32 / 2.0).max(0.0);
        let radii = radii.map(|r| r.clamp(0.0, limit));

        if radii.iter().all(|&r| r <= 0.5) {
            self.rect(area, color, clip, covered);
            return;
        }

        let Some(v) = self.visible(area, clip) else {
            return;
        };
        let center = (
            (area.x0 + area.x1) as f32 / 2.0,
            (area.y0 + area.y1) as f32 / 2.0,
        );
        let opaque = color >> 24 == 0xff;
        // 距上下边都不小于最大半径的行整行为实心，其余行中距左右边都不小于最大半径的像素也为
        // 实心；只有四个角需要计算到圆弧的距离。
        let r_max = radii.iter().copied().fold(0.0, f32::max).ceil() as i32;

        for y in v.y0..v.y1 {
            let py = y as f32 + 0.5;
            let (solid0, solid1) = if y >= area.y0 + r_max && y < area.y1 - r_max {
                (i32::MIN, i32::MAX)
            } else {
                (area.x0 + r_max, area.x1 - r_max)
            };

            for (a, b) in uncovered(v, covered, y) {
                // 每段分为三部分：左角、实心部分、右角。矩形宽度小于两个半径之和时实心部分为空。
                let mid0 = solid0.clamp(a, b);
                let mid1 = solid1.clamp(mid0, b);
                let row = self.span(y, a, b);
                let (left, rest) = row.split_at_mut((mid0 - a) as usize);
                let (mid, right) = rest.split_at_mut((mid1 - mid0) as usize);

                if opaque {
                    mid.fill(color);
                } else {
                    wide::mix_span(mid, color, color >> 24);
                }

                for (start, part) in [(a, left), (mid1, right)] {
                    for (i, p) in part.iter_mut().enumerate() {
                        let px = (start + i as i32) as f32 + 0.5;
                        let r = corner_radius(radii, px < center.0, py < center.1);
                        let d = rounded_distance(area, r, px, py);
                        let cov = ((0.5 - d).clamp(0.0, 1.0) * 255.0) as u32;

                        if cov > 0 {
                            *p = blend(*p, color, cov);
                        }
                    }
                }
            }
        }
    }

    /// 为整块画布应用窗口外框效果：按 `radius` 裁出预乘透明圆角（`transparent_corners` 为真时），
    /// 并沿窗口外缘内侧绘制宽 `border_width`、颜色为 `border_color` 的描边。
    ///
    /// 外边缘分成互不重叠的四个角区和四条直边带，避免交界处像素被重复混合。
    pub fn window_frame(
        &mut self,
        radius: f32,
        border_width: f32,
        border_color: u32,
        transparent_corners: bool,
    ) {
        let area = IRect::new(0, 0, self.width as i32, self.height as i32);
        if area.is_empty() {
            return;
        }
        let limit = ((area.x1 - area.x0).min(area.y1 - area.y0) as f32 / 2.0).max(0.0);
        let r = if transparent_corners {
            radius.clamp(0.0, limit)
        } else {
            0.0
        };
        let w = border_width.max(0.0);
        let has_border = w > 0.0 && (border_color >> 24) != 0;
        if r <= 0.5 && !has_border {
            return;
        }

        let corner_n = ((r + w).ceil() as i32 + 1)
            .min(area.x1 / 2)
            .min(area.y1 / 2);
        let band = (w + 0.5).ceil() as i32;
        let band = band.min(corner_n);

        // 四个角区彼此完全不相交，也与下方四条直边带完全不相交。
        let corners = [
            IRect::new(0, 0, corner_n, corner_n),
            IRect::new(area.x1 - corner_n, 0, corner_n, corner_n),
            IRect::new(area.x1 - corner_n, area.y1 - corner_n, corner_n, corner_n),
            IRect::new(0, area.y1 - corner_n, corner_n, corner_n),
        ];
        for corner in corners {
            let Some(v) = self.visible(corner, self.region) else {
                continue;
            };
            for y in v.y0..v.y1 {
                let py = y as f32 + 0.5;
                for (i, p) in self.span(y, v.x0, v.x1).iter_mut().enumerate() {
                    let px = (v.x0 + i as i32) as f32 + 0.5;
                    let d = rounded_distance(area, r, px, py);
                    let outer_cov = if r > 0.5 {
                        (0.5 - d).clamp(0.0, 1.0)
                    } else {
                        1.0
                    };
                    if outer_cov <= 0.0 {
                        *p = 0;
                        continue;
                    }
                    if has_border {
                        let border_cov = ((d + w + 0.5).clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
                        if border_cov > 0 {
                            *p = blend(*p, border_color, border_cov);
                        }
                    }
                    if r > 0.5 {
                        let alpha = (outer_cov * 255.0 + 0.5) as u32;
                        if alpha == 0 {
                            *p = 0;
                        } else if alpha < 255 {
                            *p = premultiply(*p, alpha);
                        }
                    }
                }
            }
        }

        if !has_border {
            return;
        }

        let inner_x0 = corner_n;
        let inner_x1 = area.x1 - corner_n;
        if inner_x0 < inner_x1 && band > 0 {
            if let Some(v) = self.visible(
                IRect::new(inner_x0, 0, inner_x1 - inner_x0, band),
                self.region,
            ) {
                for y in v.y0..v.y1 {
                    let d = -(y as f32 + 0.5);
                    let border_cov = ((d + w + 0.5).clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
                    if border_cov > 0 {
                        for p in self.span(y, v.x0, v.x1) {
                            *p = blend(*p, border_color, border_cov);
                        }
                    }
                }
            }
            if let Some(v) = self.visible(
                IRect::new(inner_x0, area.y1 - band, inner_x1 - inner_x0, band),
                self.region,
            ) {
                for y in v.y0..v.y1 {
                    let d = (y as f32 + 0.5) - area.y1 as f32;
                    let border_cov = ((d + w + 0.5).clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
                    if border_cov > 0 {
                        for p in self.span(y, v.x0, v.x1) {
                            *p = blend(*p, border_color, border_cov);
                        }
                    }
                }
            }
        }

        let inner_y0 = corner_n;
        let inner_y1 = area.y1 - corner_n;
        if inner_y0 < inner_y1 && band > 0 {
            if let Some(v) = self.visible(
                IRect::new(0, inner_y0, band, inner_y1 - inner_y0),
                self.region,
            ) {
                for y in v.y0..v.y1 {
                    for (i, p) in self.span(y, v.x0, v.x1).iter_mut().enumerate() {
                        let d = -((v.x0 + i as i32) as f32 + 0.5);
                        let border_cov = ((d + w + 0.5).clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
                        if border_cov > 0 {
                            *p = blend(*p, border_color, border_cov);
                        }
                    }
                }
            }
            if let Some(v) = self.visible(
                IRect::new(area.x1 - band, inner_y0, band, inner_y1 - inner_y0),
                self.region,
            ) {
                for y in v.y0..v.y1 {
                    for (i, p) in self.span(y, v.x0, v.x1).iter_mut().enumerate() {
                        let d = ((v.x0 + i as i32) as f32 + 0.5) - area.x1 as f32;
                        let border_cov = ((d + w + 0.5).clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
                        if border_cov > 0 {
                            *p = blend(*p, border_color, border_cov);
                        }
                    }
                }
            }
        }
    }

    /// 把圆角矩形 `area` 四个角圆弧外侧的像素填充为 `color`，圆弧上的像素按覆盖比例混合。
    ///
    /// 半径超过短边的一半时按一半计。区域内的内容先按直角矩形绘制，再由本方法修整为圆角，
    /// 内容无需各自按圆角裁剪。
    pub fn round_corners(&mut self, area: IRect, radius: f32, color: u32, clip: IRect) {
        let limit = ((area.x1 - area.x0).min(area.y1 - area.y0) as f32 / 2.0).max(0.0);
        let r = radius.clamp(0.0, limit);
        if r <= 0.5 {
            return;
        }

        let n = r.ceil() as i32;
        let corners = [
            IRect::new(area.x0, area.y0, n, n),
            IRect::new(area.x1 - n, area.y0, n, n),
            IRect::new(area.x1 - n, area.y1 - n, n, n),
            IRect::new(area.x0, area.y1 - n, n, n),
        ];

        for corner in corners {
            let Some(v) = self.visible(corner, clip) else {
                continue;
            };

            for y in v.y0..v.y1 {
                let py = y as f32 + 0.5;

                for (i, p) in self.span(y, v.x0, v.x1).iter_mut().enumerate() {
                    let px = (v.x0 + i as i32) as f32 + 0.5;
                    let d = rounded_distance(area, r, px, py);
                    let cov = ((0.5 + d).clamp(0.0, 1.0) * 255.0) as u32;

                    if cov > 0 {
                        *p = blend(*p, color, cov);
                    }
                }
            }
        }
    }

    /// 绘制圆角矩形的柔和阴影：边缘内外各 `blur` 像素按平滑曲线过渡，近似高斯模糊。
    ///
    /// 跳过 `covered` 中的像素。
    pub fn shadow(
        &mut self,
        area: IRect,
        radius: f32,
        blur: f32,
        color: u32,
        clip: IRect,
        covered: Option<Covered>,
    ) {
        let blur = blur.max(f32::EPSILON);
        let spread = blur.ceil() as i32;
        let outer = IRect {
            x0: area.x0 - spread,
            y0: area.y0 - spread,
            x1: area.x1 + spread,
            y1: area.y1 + spread,
        };
        let Some(v) = self.visible(outer, clip) else {
            return;
        };
        let r = radius
            .min((area.x1 - area.x0).min(area.y1 - area.y0) as f32 / 2.0)
            .max(0.0);
        let alpha = ((color >> 24) & 0xff) as f32;

        let half_w = (area.x1 - area.x0) as f32 / 2.0;
        let half_h = (area.y1 - area.y0) as f32 / 2.0;
        let (cx, cy) = (area.x0 as f32 + half_w, area.y0 as f32 + half_h);
        let opacity = |distance: f32| {
            let u = ((distance / blur + 1.0) / 2.0).clamp(0.0, 1.0);
            (alpha * (1.0 - u * u * (3.0 - 2.0 * u))) as u32
        };
        for y in v.y0..v.y1 {
            let py = y as f32 + 0.5;
            // The nearest edge across the middle of a row is horizontal, so these pixels
            // share one opacity. Only the shorter side spans need per-pixel distance.
            let qy = (py - cy).abs() - (half_h - r);
            let middle = (half_w - r) + qy.min(0.0);
            let left = (cx - middle - 0.5).ceil() as i32;
            let right = (cx + middle + 0.5).floor() as i32;
            let middle_alpha = opacity(qy - r);
            for (start, end) in uncovered(v, covered, y) {
                let left = left.clamp(start, end);
                let right = right.clamp(left, end);
                if middle_alpha != 0 {
                    wide::mix_span(self.span(y, left, right), color, middle_alpha);
                }
                for (start, end) in [(start, left), (right, end)] {
                    for (i, pixel) in self.span(y, start, end).iter_mut().enumerate() {
                        let px = (start + i as i32) as f32 + 0.5;
                        let qx = (px - cx).abs() - (half_w - r);
                        let distance = if qy <= 0.0 {
                            qx.max(qy)
                        } else {
                            let qx = qx.max(0.0);
                            (qx * qx + qy * qy).sqrt()
                        } - r;
                        *pixel = mix(*pixel, color, opacity(distance));
                    }
                }
            }
        }
    }

    /// 在卡片及内容绘制完毕后一次性修整卡片四角为圆角（外侧填 `outer_bg`），并在卡片（及可选的
    /// 连体活页标签）外侧叠加柔和阴影；卡片内部（除四个 `r × r` 圆角像素外）完全不被改写。
    pub(crate) fn finish_card(
        &mut self,
        card: IRect,
        radius: f32,
        outer_bg: u32,
        joined: Option<RawJoinedTab>,
        shadows: &[RawShadow],
        clip: IRect,
    ) {
        if card.is_empty() {
            return;
        }
        let limit = ((card.x1 - card.x0).min(card.y1 - card.y0) as f32 / 2.0).max(0.0);
        let r = radius.clamp(0.0, limit);
        let n = if r > 0.5 { r.ceil() as i32 } else { 0 };
        let left_spread = shadows
            .iter()
            .map(|s| (s.blur - s.offset_x).max(0.0).ceil() as i32)
            .max()
            .unwrap_or(0)
            + 1;
        let right_spread = shadows
            .iter()
            .map(|s| (s.blur + s.offset_x).max(0.0).ceil() as i32)
            .max()
            .unwrap_or(0)
            + 1;
        let top_spread = shadows
            .iter()
            .map(|s| (s.blur - s.offset_y).max(0.0).ceil() as i32)
            .max()
            .unwrap_or(0)
            + 1;
        let bottom_spread = shadows
            .iter()
            .map(|s| (s.blur + s.offset_y).max(0.0).ceil() as i32)
            .max()
            .unwrap_or(0)
            + 1;
        let shape_x0 = joined.map_or(card.x0, |t| t.x0.min(card.x0));
        let shape_x1 = joined.map_or(card.x1, |t| t.x1.max(card.x1));
        let shape_top = joined.map_or(card.y0, |t| t.y0.min(card.y0));
        let outer = IRect {
            x0: shape_x0 - left_spread,
            y0: shape_top - top_spread,
            x1: shape_x1 + right_spread,
            y1: card.y1 + bottom_spread,
        };
        let Some(v) = self.visible(outer, clip) else {
            return;
        };

        let shape = CardShape {
            card,
            radius: r,
            joined,
        };
        let outer_premul = premultiply_argb(outer_bg);
        let side_spread = left_spread.max(right_spread);
        let max_abs_x = shadows
            .iter()
            .map(|s| (s.offset_x.abs() + s.blur).ceil() as i32)
            .max()
            .unwrap_or(0)
            + 1;
        let flat_inset = n + max_abs_x;
        let max_offset = shadows.iter().map(|s| s.offset_y).fold(0.0_f32, f32::max);
        let max_blur = shadows.iter().map(|s| s.blur).fold(0.0_f32, f32::max);
        let tab_bottom_clear =
            card.y0 as f32 + max_blur + r + joined.map_or(0.0, |t| t.flare_r) + 2.0;

        for y in v.y0..v.y1 {
            let py = y as f32 + 0.5;
            if y >= card.y0 + n && y < card.y1 - n {
                for (start, end) in [(v.x0, card.x0.min(v.x1)), (card.x1.max(v.x0), v.x1)] {
                    if start >= end {
                        continue;
                    }
                    for (i, p) in self.span(y, start, end).iter_mut().enumerate() {
                        let px = (start + i as i32) as f32 + 0.5;
                        let cov = ((0.5 + card_union_distance(shape, px, py)).clamp(0.0, 1.0)
                            * 255.0) as u32;
                        if cov > 0 {
                            *p = composite_shadows(*p, shape, shadows, px, py, cov);
                        }
                    }
                }
            } else if y >= card.y0 && y < card.y1 {
                let spans = if card.x0 + 2 * n >= card.x1 {
                    [(v.x0, v.x1), (v.x1, v.x1)]
                } else {
                    [
                        (v.x0, (card.x0 + n).clamp(v.x0, v.x1)),
                        ((card.x1 - n).clamp(v.x0, v.x1), v.x1),
                    ]
                };
                for (start, end) in spans {
                    if start >= end {
                        continue;
                    }
                    for (i, p) in self.span(y, start, end).iter_mut().enumerate() {
                        let x = start + i as i32;
                        let px = x as f32 + 0.5;
                        if x >= card.x0 && x < card.x1 {
                            let dc = rounded_distance(card, r, px, py);
                            let card_out = ((0.5 + dc).clamp(0.0, 1.0) * 255.0) as u32;
                            let cov = if shape.joined.is_some() {
                                card_out.min(
                                    ((0.5 + card_union_distance(shape, px, py)).clamp(0.0, 1.0)
                                        * 255.0) as u32,
                                )
                            } else {
                                card_out
                            };
                            if cov > 0 {
                                let ext =
                                    composite_shadows(outer_premul, shape, shadows, px, py, 255);
                                *p = mix_premul(*p, ext, cov);
                            }
                        } else {
                            let cov = ((0.5 + card_union_distance(shape, px, py)).clamp(0.0, 1.0)
                                * 255.0) as u32;
                            if cov > 0 {
                                *p = composite_shadows(*p, shape, shadows, px, py, cov);
                            }
                        }
                    }
                }
            } else if y < card.y0
                && let Some(tab) = shape.joined
            {
                // 高于卡片阴影的行只可能受到标签及其反圆角的影响，跳过顶栏其余像素。
                let (start, end) = if y < card.y0 - top_spread {
                    let margin = side_spread.max(tab.flare_r.ceil() as i32 + 1);
                    (v.x0.max(tab.x0 - margin), v.x1.min(tab.x1 + margin))
                } else {
                    (v.x0, v.x1)
                };
                if start >= end {
                    continue;
                }
                for (i, p) in self.span(y, start, end).iter_mut().enumerate() {
                    let px = (start + i as i32) as f32 + 0.5;
                    let cov =
                        ((0.5 + card_union_distance(shape, px, py)).clamp(0.0, 1.0) * 255.0) as u32;
                    if cov > 0 {
                        *p = composite_shadows(*p, shape, shadows, px, py, cov);
                    }
                }
            } else {
                let can_flat = shape.joined.is_none() || (py - max_offset) > tab_bottom_clear;
                let (mid0, mid1) = if can_flat {
                    let mid0 = (card.x0 + flat_inset).clamp(v.x0, v.x1);
                    let mid1 = (card.x1 - flat_inset).clamp(mid0, v.x1);
                    (mid0, mid1)
                } else {
                    (v.x1, v.x1)
                };
                if mid0 < mid1 {
                    let mid_px = (mid0 + mid1) as f32 * 0.5;
                    for &s in shadows {
                        let d = rounded_distance(card, r, mid_px, py - s.offset_y);
                        let op = shadow_opacity(d, s.blur, s.alpha);
                        if op > 0 {
                            wide::mix_span(self.span(y, mid0, mid1), s.color, op);
                        }
                    }
                }
                for (start, end) in [(v.x0, mid0), (mid1, v.x1)] {
                    if start >= end {
                        continue;
                    }
                    for (i, p) in self.span(y, start, end).iter_mut().enumerate() {
                        let px = (start + i as i32) as f32 + 0.5;
                        *p = composite_shadows(*p, shape, shadows, px, py, 255);
                    }
                }
            }
        }
    }
}

/// 按覆盖率 `alpha`（0–255）把不透明像素 `pixel`（`0xffRRGGBB`）转为预乘透明度像素。
#[inline(always)]
fn premultiply(pixel: u32, alpha: u32) -> u32 {
    let r = div255(((pixel >> 16) & 0xff) * alpha);
    let g = div255(((pixel >> 8) & 0xff) * alpha);
    let b = div255((pixel & 0xff) * alpha);
    (alpha << 24) | (r << 16) | (g << 8) | b
}
