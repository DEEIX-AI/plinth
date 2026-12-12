//! 通用矢量图形、独立四角圆角矩形与渐变填充的帧绘制接口。

use std::mem::take;

use super::Frame;
use crate::draw::canvas::{IRect, Ink, Shade};
use crate::draw::gradient::{self, ColorStop, GradientShape, Layout, is_ramp_clear};
use crate::draw::vector::{
    Corners, FillRule, Paint, Path, StrokeStyle, push_rounded_rect, raster_bounds,
    rasterize_to_canvas, with_dots,
};
use crate::{CanvasColor, Color, Rect};

impl Frame<'_> {
    /// 绘制带独立四角圆角 `radius` 的矩形，用 `color` 填充，裁剪于本帧的 `limit`。
    pub fn rounded_corners(&mut self, rect: Rect, radius: impl Into<Corners>, color: Color) {
        let color = self.faded(color);
        if color.a <= 0.0 || rect.w <= 0.0 || rect.h <= 0.0 {
            return;
        }
        let area = rect.to_pixels(self.scale);
        let clip = self.limit.to_pixels_outer(self.scale);
        let radii = radius.into().map(|r| r * self.scale).to_array();
        self.settle(area.intersect(clip));
        self.canvas
            .rounded_rect(area, radii, color.argb(), clip, None);
    }

    /// 按填充规则 `rule` 在 `clip` 内用纯色 `color` 填充矢量路径 `path`（逻辑像素）。
    pub fn fill_path(&mut self, path: &Path, rule: FillRule, color: Color, clip: Rect) {
        let color = self.faded(color);
        if color.a > 0.0 {
            self.raster_path(
                path.data(),
                Paint::Fill(rule),
                Ink::Color(color.argb()),
                clip,
            );
        }
    }

    /// 按描边样式 `style` 在 `clip` 内用纯色 `color` 描边矢量路径 `path`（逻辑像素）。
    pub fn stroke_path(&mut self, path: &Path, style: StrokeStyle<'_>, color: Color, clip: Rect) {
        let color = self.faded(color);
        if color.a > 0.0 {
            self.raster_path(
                path.data(),
                Paint::Stroke(style),
                Ink::Color(color.argb()),
                clip,
            );
        }
    }

    /// 沿带独立四角圆角 `radius` 的矩形轮廓做闭合矢量描边（支持虚线连续绕过圆角）。
    pub fn stroke_rounded(
        &mut self,
        rect: Rect,
        radius: impl Into<Corners>,
        style: StrokeStyle<'_>,
        color: Color,
        clip: Rect,
    ) {
        let color = self.faded(color);
        if color.a <= 0.0 || rect.w < 0.0 || rect.h < 0.0 {
            return;
        }
        let (mut verbs, mut points) = (take(&mut self.vector.verbs), take(&mut self.vector.points));
        verbs.clear();
        points.clear();
        push_rounded_rect(rect, radius.into(), &mut verbs, &mut points);
        self.raster_path(
            (points.as_slice(), verbs.as_slice()),
            Paint::Stroke(style),
            Ink::Color(color.argb()),
            clip,
        );
        (self.vector.verbs, self.vector.points) = (verbs, points);
    }

    /// 在 `clip` 内以叠加于区域 `area` 上的 `shape` 渐变填充矢量路径 `path`。
    pub fn fill_path_gradient(
        &mut self,
        path: &Path,
        rule: FillRule,
        shape: GradientShape,
        stops: &[ColorStop],
        area: Rect,
        clip: Rect,
    ) {
        let mut ramp = take(&mut self.vector.ramp);
        gradient::ramp(stops, |c| self.faded(c), &mut ramp);
        if !is_ramp_clear(&ramp) {
            let area_px = area.to_pixels(self.scale);
            let s = self.scale;
            let exact = Rect::new(area.x * s, area.y * s, area.w * s, area.h * s);
            let shade = Shade {
                ramp: &ramp,
                layout: Layout::new(shape, exact),
                origin: (area_px.x0, area_px.y0),
            };
            self.raster_path(path.data(), Paint::Fill(rule), Ink::Shade(shade), clip);
        }
        self.vector.ramp = ramp;
    }

    /// 在 `clip` 内用覆盖 `rect`、带独立四角圆角 `radius` 的 `shape` 渐变填充矩形。
    pub fn fill_gradient(
        &mut self,
        rect: Rect,
        radius: impl Into<Corners>,
        shape: GradientShape,
        stops: &[ColorStop],
        clip: Rect,
    ) {
        if rect.w <= 0.0 || rect.h <= 0.0 {
            return;
        }
        let mut ramp = take(&mut self.vector.ramp);
        gradient::ramp(stops, |c| self.faded(c), &mut ramp);
        if !is_ramp_clear(&ramp) {
            let area = rect.to_pixels(self.scale);
            let clip_px = clip.intersect(self.limit).to_pixels_outer(self.scale);
            self.settle(area.intersect(clip_px));
            let radii = radius.into().map(|r| r * self.scale).to_array();
            let s = self.scale;
            let exact = Rect::new(rect.x * s, rect.y * s, rect.w * s, rect.h * s);
            let shade = Shade {
                ramp: &ramp,
                layout: Layout::new(shape, exact),
                origin: (area.x0, area.y0),
            };
            self.canvas.shade_rect(area, radii, shade, clip_px);
        }
        self.vector.ramp = ramp;
    }

    fn raster_path(
        &mut self,
        data: (&[zeno::Point], &[zeno::Verb]),
        paint: Paint<'_>,
        ink: Ink<'_>,
        clip: Rect,
    ) {
        let thin = |s: StrokeStyle<'_>| s.width().is_nan() || s.width() <= 0.0;
        if matches!(paint, Paint::Stroke(s) if thin(s)) {
            return;
        }
        let s = self.scale;
        let (mut verbs, mut points) = (take(&mut self.vector.verbs), take(&mut self.vector.points));
        let dotted =
            matches!(paint, Paint::Stroke(_)) && with_dots(data, s, &mut verbs, &mut points);
        let data = if dotted {
            (points.as_slice(), verbs.as_slice())
        } else {
            data
        };
        let clip_px = clip.intersect(self.limit).to_pixels_outer(self.scale);
        let transform = zeno::Transform::new(s, 0.0, 0.0, s, 0.0, 0.0);
        let style = paint.to_zeno(s, &mut self.vector.dashes, data.0);
        if let Some(bounds) = raster_bounds(data, style, transform, &mut self.vector.zeno)
            && let Some(visible) = bounds
                .intersect(clip_px)
                .intersect(self.canvas.region)
                .non_empty()
        {
            self.settle(visible);
            let style = paint.to_zeno(s, &mut self.vector.dashes, data.0);
            rasterize_to_canvas(
                &mut self.canvas,
                data,
                style,
                transform,
                ink,
                visible,
                &mut self.vector.zeno,
                &mut self.vector.mask,
            );
        }
        (self.vector.verbs, self.vector.points) = (verbs, points);
    }
}

trait IRectNonEmpty {
    fn non_empty(self) -> Option<IRect>;
}

impl IRectNonEmpty for IRect {
    fn non_empty(self) -> Option<IRect> {
        (!self.is_empty()).then_some(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LineCap, LineJoin, Renderer};

    fn px_at(renderer: &Renderer, x: usize, y: usize) -> u32 {
        let img = renderer.image().expect("offscreen image");
        img.pixels[y * img.width as usize + x]
    }

    fn channel(px: u32, shift: u32) -> u8 {
        ((px >> shift) & 0xff) as u8
    }

    #[test]
    fn rounded_corners_supports_asymmetric_radii() {
        let mut renderer = Renderer::offscreen(60.0, 40.0, 1.0, Color::hex(0x000000), None, None)
            .expect("offscreen");
        renderer.draw(|frame| {
            frame.rounded_corners(
                Rect::new(10.0, 10.0, 40.0, 20.0),
                [12.0, 0.0, 0.0, 0.0],
                Color::hex(0xffffff),
            );
        });
        // 左上角 (10, 10) 被圆角裁掉（保持黑色），而右上角 (49, 10) 与右下角 (49, 29) 保持直角（白色）。
        assert_eq!(px_at(&renderer, 10, 10), 0xff00_0000);
        assert_eq!(px_at(&renderer, 49, 10), 0xffff_ffff);
        assert_eq!(px_at(&renderer, 49, 29), 0xffff_ffff);
        assert_eq!(px_at(&renderer, 10, 29), 0xffff_ffff);
    }

    #[test]
    fn fill_path_distinguishes_nonzero_and_evenodd_rules() {
        let concentric = || {
            let mut path = Path::new();
            // 外顺时针矩形 [10, 50] × [10, 50]
            path.move_to(10.0, 10.0)
                .line_to(50.0, 10.0)
                .line_to(50.0, 50.0)
                .line_to(10.0, 50.0)
                .close();
            // 内同向顺时针矩形 [20, 40] × [20, 40]
            path.move_to(20.0, 20.0)
                .line_to(40.0, 20.0)
                .line_to(40.0, 40.0)
                .line_to(20.0, 40.0)
                .close();
            path
        };

        let mut nonzero = Renderer::offscreen(60.0, 60.0, 1.0, Color::hex(0x000000), None, None)
            .expect("offscreen");
        let path = concentric();
        nonzero.draw(|frame| {
            frame.fill_path(
                &path,
                FillRule::NonZero,
                Color::hex(0xff0000),
                frame.bounds(),
            );
        });
        assert_eq!(px_at(&nonzero, 15, 30), 0xffff_0000);
        assert_eq!(px_at(&nonzero, 30, 30), 0xffff_0000);

        let mut evenodd = Renderer::offscreen(60.0, 60.0, 1.0, Color::hex(0x000000), None, None)
            .expect("offscreen");
        evenodd.draw(|frame| {
            frame.fill_path(
                &path,
                FillRule::EvenOdd,
                Color::hex(0xff0000),
                frame.bounds(),
            );
        });
        assert_eq!(px_at(&evenodd, 15, 30), 0xffff_0000);
        assert_eq!(px_at(&evenodd, 30, 30), 0xff00_0000);
    }

    #[test]
    fn stroke_path_renders_dashes_round_dots_and_rounded_outlines() {
        let mut renderer = Renderer::offscreen(80.0, 60.0, 1.0, Color::hex(0x000000), None, None)
            .expect("offscreen");
        renderer.draw(|frame| {
            let clip = frame.bounds();
            let mut dashed = Path::new();
            dashed.move_to(10.0, 10.0).line_to(70.0, 10.0);
            let dashes = [8.0, 8.0];
            frame.stroke_path(
                &dashed,
                StrokeStyle::new(4.0)
                    .cap(LineCap::Butt)
                    .join(LineJoin::Round)
                    .dash(&dashes, 0.0),
                Color::hex(0x00ff00),
                clip,
            );

            // 零长度子路径配合圆头线帽应绘制为一个圆点。
            let mut dot = Path::new();
            dot.move_to(20.0, 30.0).line_to(20.0, 30.0);
            frame.stroke_path(
                &dot,
                StrokeStyle::new(6.0).cap(LineCap::Round),
                Color::hex(0xff0000),
                clip,
            );

            // `stroke_rounded` 描边保留内部透明。
            frame.stroke_rounded(
                Rect::new(40.0, 24.0, 30.0, 24.0),
                6.0,
                StrokeStyle::new(2.0),
                Color::hex(0x0000ff),
                clip,
            );
        });

        // 虚线首段 x=12 有颜色，间隙 x=21 保持背景黑。
        assert!(channel(px_at(&renderer, 12, 10), 8) > 200);
        assert_eq!(px_at(&renderer, 21, 10), 0xff00_0000);
        // 圆点中心 (20, 30) 呈红色。
        assert!(channel(px_at(&renderer, 20, 30), 16) > 200);
        // 圆角矩形描边顶边中点 (55, 24) 呈蓝色，中心 (55, 36) 保持黑色。
        assert!(channel(px_at(&renderer, 55, 24), 0) > 150);
        assert_eq!(px_at(&renderer, 55, 36), 0xff00_0000);
    }

    #[test]
    fn gradients_fill_rects_and_paths_respecting_clip_opacity_and_damage() {
        let stops = [
            ColorStop::new(Color::hex(0xff0000), 0.0),
            ColorStop::new(Color::hex(0x0000ff), 1.0),
        ];

        let mut renderer = Renderer::offscreen(100.0, 80.0, 1.0, Color::hex(0x000000), None, None)
            .expect("offscreen");
        renderer.draw(|frame| {
            frame.fill_gradient(
                Rect::new(0.0, 0.0, 100.0, 40.0),
                Corners::all(0.0),
                GradientShape::Linear(90.0),
                &stops,
                frame.bounds(),
            );

            // 局部三角路径配合 `within` + `with_opacity`。
            let mut tri = Path::new();
            tri.move_to(10.0, 45.0)
                .line_to(90.0, 45.0)
                .line_to(90.0, 75.0)
                .close();
            frame.within(Rect::new(0.0, 40.0, 60.0, 40.0), |frame| {
                frame.with_opacity(0.5, |frame| {
                    frame.fill_path_gradient(
                        &tri,
                        FillRule::NonZero,
                        GradientShape::Radial,
                        &stops,
                        Rect::new(10.0, 45.0, 80.0, 30.0),
                        frame.bounds(),
                    );
                });
            });
        });

        // 线性渐变左偏红、右偏蓝。
        let left = px_at(&renderer, 2, 20);
        let right = px_at(&renderer, 97, 20);
        assert!(channel(left, 16) > channel(left, 0));
        assert!(channel(right, 0) > channel(right, 16));
        // `within` 裁剪线右侧 (70, 55) 保持黑色；内部受 0.5 不透明度影响。
        assert_eq!(px_at(&renderer, 70, 55), 0xff00_0000);
        let inside = px_at(&renderer, 50, 55);
        assert!(channel(inside, 16) > 0 || channel(inside, 0) > 0);
        assert!(channel(inside, 16) <= 140 && channel(inside, 0) <= 140);

        // 验证脏区增量绘制仅更新脏区内像素，不触及脏区外已存在像素。
        renderer.damage_next_frame(Rect::new(0.0, 0.0, 20.0, 20.0));
        renderer.draw(|frame| {
            frame.fill_gradient(
                Rect::new(0.0, 0.0, 100.0, 40.0),
                Corners::all(0.0),
                GradientShape::Linear(90.0),
                &[
                    ColorStop::new(Color::hex(0x00ff00), 0.0),
                    ColorStop::new(Color::hex(0x00ff00), 1.0),
                ],
                frame.bounds(),
            );
        });
        assert!(channel(px_at(&renderer, 10, 10), 8) > 200);
        assert_eq!(px_at(&renderer, 97, 20), right);
    }
}
