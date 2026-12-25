//! 彩色字形：`COLR` 分层矢量轮廓与 `sbix` / `CBDT` 内嵌彩色位图，输出直通 RGBA8 位图。

use skrifa::font::glyph::bitmap::{BitmapSource, Pixels};
use skrifa::font::glyph::color::{Brush, ColorVersion, CompositeMode, PaintSink};
use skrifa::raw::types::{BoundingBox, GlyphId, Matrix};
use skrifa::{DrawMemory, Font, PathSink, ScalerFont};
use zeno::{Fill, Style, Vector};

use crate::text::face::postscript_name;
use crate::text::glyphs::{Glyph, cap_color_glyph, mask};
use crate::text::system_outline::GlyphPath;

/// 允许解码的内嵌彩色字形位图最大像素数，防止异常畸形表耗尽内存。
const STRIKE_PIXELS: usize = 1024 * 1024;

/// 跟随前景色绘制的图层占位色；同一张彩色缓存由各种前景色共用。
const FOREGROUND: [f32; 4] = [128.0 / 255.0, 128.0 / 255.0, 128.0 / 255.0, 1.0];

/// 按物理像素字号 `size`（横向偏移 `dx`、斜切正切 `slant`）绘制 `font` 中 `glyph` 的彩色形态；
/// 该字形没有彩色轮廓或彩色位图时返回 `None`。
pub(crate) fn glyph(font: &Font, glyph: u16, size: f32, dx: f32, slant: f32) -> Option<Glyph> {
    layered(font, glyph, size, dx, slant).or_else(|| bitmap(font, glyph, size))
}

/// 绘制纯色图层的 `COLR` 字形（优先尝试 v0，必要时回退通用表）。
fn layered(font: &Font, glyph: u16, size: f32, dx: f32, slant: f32) -> Option<Glyph> {
    let glyphs = font.color_glyphs();
    let id = GlyphId::new(u32::from(glyph));
    let color = glyphs
        .get_with_version(id, ColorVersion::V0)
        .or_else(|| glyphs.get(id))?;
    let scale = size / f32::from(font.units_per_em().max(1));
    let mut painter = Painter {
        scaler: ScalerFont::force_unhinted(font.clone(), None),
        palette: font
            .palettes()
            .get(0)
            .map_or(&[], |palette| palette.colors()),
        transforms: vec![Matrix {
            xx: scale,
            yx: 0.0,
            xy: scale * slant,
            yy: scale,
            dx: 0.0,
            dy: 0.0,
        }],
        clips: Vec::new(),
        layers: Vec::new(),
        supported: true,
    };
    color.paint(&mut painter).ok()?;
    if !painter.supported || painter.layers.is_empty() {
        return None;
    }
    let offset = Vector::new(dx, 0.0);
    composite_layers(&painter.layers, offset, size)
}

/// Rasterizes and composites `layers` into a straight RGBA8 `Glyph`, honoring per-layer clip boxes.
fn composite_layers(layers: &[ColorLayer], offset: Vector, size: f32) -> Option<Glyph> {
    let dx = offset.x;
    let masks: Vec<_> = layers
        .iter()
        .filter_map(|layer| {
            let (coverage, at) = mask(&layer.path, Style::Fill(Fill::NonZero), None, offset);
            let mut lx0 = at.left;
            let mut ly0 = at.top;
            let mut lx1 = at.left + at.width as i32;
            let mut ly1 = at.top - at.height as i32;
            if let Some(cb) = layer.clip_box {
                lx0 = lx0.max((cb.x0 + dx).floor() as i32);
                lx1 = lx1.min((cb.x1 + dx).ceil() as i32);
                ly0 = ly0.min(cb.y1.ceil() as i32);
                ly1 = ly1.max(cb.y0.floor() as i32);
            }
            if lx1 <= lx0 || ly0 <= ly1 {
                return None;
            }
            Some((coverage, at, (lx0, ly0, lx1, ly1), layer.color))
        })
        .collect();
    let left = masks.iter().map(|(_, _, b, _)| b.0).min()?;
    let top = masks.iter().map(|(_, _, b, _)| b.1).max()?;
    let right = masks.iter().map(|(_, _, b, _)| b.2).max()?;
    let bottom = masks.iter().map(|(_, _, b, _)| b.3).min()?;
    let (width, height) = ((right - left) as usize, (top - bottom) as usize);
    if width == 0 || height == 0 {
        return None;
    }
    let mut pixels = vec![[0.0_f32; 4]; width * height];
    for (coverage, at, (lx0, ly0, lx1, ly1), color) in &masks {
        let stride = (at.width as usize).max(1);
        for (row, line) in coverage.chunks_exact(stride).enumerate() {
            let py = at.top - row as i32;
            if py > *ly0 || py <= *ly1 {
                continue;
            }
            let dy_out = (top - py) as usize;
            let col_start = (lx0 - at.left).max(0) as usize;
            let col_end = (lx1 - at.left).clamp(0, stride as i32) as usize;
            if col_start >= col_end {
                continue;
            }
            let out_x0 = (at.left + col_start as i32 - left) as usize;
            let target = &mut pixels[dy_out * width + out_x0..][..(col_end - col_start)];
            for (pixel, &cover) in target.iter_mut().zip(&line[col_start..col_end]) {
                let alpha = color[3] * f32::from(cover) / 255.0;
                for channel in 0..3 {
                    pixel[channel] = color[channel] * alpha + pixel[channel] * (1.0 - alpha);
                }
                pixel[3] = alpha + pixel[3] * (1.0 - alpha);
            }
        }
    }
    let data: Vec<u8> = pixels
        .iter()
        .flat_map(|&[r, g, b, a]| straight([r, g, b], a))
        .collect();
    Some(cap_color_glyph(
        width as u32,
        height as u32,
        left,
        top,
        data,
        size,
    ))
}

/// 将预乘分量与 alpha（均在 0..=1）转换为直通 RGBA8。
fn straight(rgb: [f32; 3], a: f32) -> [u8; 4] {
    if a <= 0.0 {
        return [0; 4];
    }
    let byte = |value: f32| (value * 255.0).round().clamp(0.0, 255.0) as u8;
    [
        byte(rgb[0] / a),
        byte(rgb[1] / a),
        byte(rgb[2] / a),
        byte(a),
    ]
}

/// Axis-aligned clip box in physical pixel space (y-up, matching glyph outline coordinates).
#[derive(Debug, Clone, Copy, PartialEq)]
struct ClipRect {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
}

impl ClipRect {
    fn intersect(self, other: Self) -> Self {
        Self {
            x0: self.x0.max(other.x0),
            y0: self.y0.max(other.y0),
            x1: self.x1.min(other.x1),
            y1: self.y1.min(other.y1),
        }
    }
}

enum Clip {
    Glyph(GlyphPath),
    Box(ClipRect),
}

struct ColorLayer {
    path: GlyphPath,
    color: [f32; 4],
    clip_box: Option<ClipRect>,
}

/// 收集纯色 `COLR` 字形各图层转换到物理像素后的轮廓。
struct Painter<'a> {
    scaler: ScalerFont,
    palette: &'a [skrifa::font::glyph::color::Color],
    transforms: Vec<Matrix<f32>>,
    clips: Vec<Clip>,
    layers: Vec<ColorLayer>,
    supported: bool,
}

impl Painter<'_> {
    fn outline(&self, glyph: GlyphId) -> Option<GlyphPath> {
        let mut path = GlyphPath::default();
        let transform = *self.transforms.last()?;
        let mut sink = Transformed {
            path: &mut path,
            transform,
        };
        self.scaler
            .outline(glyph)?
            .draw(DrawMemory::Scratch, &mut sink)
            .ok()?;
        Some(path)
    }

    fn active_clip_box(&self) -> Option<ClipRect> {
        let mut acc: Option<ClipRect> = None;
        for clip in &self.clips {
            if let Clip::Box(rect) = clip {
                acc = Some(acc.map_or(*rect, |cur| cur.intersect(*rect)));
            }
        }
        acc
    }

    fn has_glyph_clip(&self) -> bool {
        self.clips.iter().any(|c| matches!(c, Clip::Glyph(_)))
    }

    fn top_glyph_clip(&self) -> Option<&GlyphPath> {
        match self.clips.last() {
            Some(Clip::Glyph(path)) => Some(path),
            _ => None,
        }
    }

    fn color(&self, palette_index: u16, alpha: f32) -> [f32; 4] {
        let mut color = match self.palette.get(usize::from(palette_index)) {
            Some(c) => [c.red, c.green, c.blue, c.alpha].map(|v| f32::from(v) / 255.0),
            None => FOREGROUND,
        };
        color[3] *= alpha.clamp(0.0, 1.0);
        color
    }
}

impl PaintSink for Painter<'_> {
    fn push_transform(&mut self, t: Matrix<f32>) {
        let Some(&a) = self.transforms.last() else {
            return;
        };
        self.transforms.push(Matrix {
            xx: a.xx * t.xx + a.xy * t.yx,
            yx: a.yx * t.xx + a.yy * t.yx,
            xy: a.xx * t.xy + a.xy * t.yy,
            yy: a.yx * t.xy + a.yy * t.yy,
            dx: a.xx * t.dx + a.xy * t.dy + a.dx,
            dy: a.yx * t.dx + a.yy * t.dy + a.dy,
        });
    }

    fn pop_transform(&mut self) {
        if self.transforms.len() > 1 {
            self.transforms.pop();
        }
    }

    fn push_clip_glyph(&mut self, glyph: GlyphId) {
        if self.has_glyph_clip() {
            self.supported = false;
            return;
        }
        match self.outline(glyph) {
            Some(path) => self.clips.push(Clip::Glyph(path)),
            None => self.supported = false,
        }
    }

    fn push_clip_box(&mut self, clip_box: BoundingBox<f32>) {
        let Some(&t) = self.transforms.last() else {
            self.supported = false;
            return;
        };
        let corners = [
            (clip_box.x_min, clip_box.y_min),
            (clip_box.x_max, clip_box.y_min),
            (clip_box.x_min, clip_box.y_max),
            (clip_box.x_max, clip_box.y_max),
        ];
        let (mut x0, mut y0) = (f32::INFINITY, f32::INFINITY);
        let (mut x1, mut y1) = (f32::NEG_INFINITY, f32::NEG_INFINITY);
        for (cx, cy) in corners {
            let px = t.xx * cx + t.xy * cy + t.dx;
            let py = t.yx * cx + t.yy * cy + t.dy;
            x0 = x0.min(px);
            y0 = y0.min(py);
            x1 = x1.max(px);
            y1 = y1.max(py);
        }
        self.clips.push(Clip::Box(ClipRect { x0, y0, x1, y1 }));
    }

    fn pop_clip(&mut self) {
        self.clips.pop();
    }

    fn fill(&mut self, brush: Brush<'_>) {
        match (brush, self.top_glyph_clip()) {
            (
                Brush::Solid {
                    palette_index,
                    alpha,
                },
                Some(clip),
            ) => {
                let path = clip.clone();
                let color = self.color(palette_index, alpha);
                let clip_box = self.active_clip_box();
                self.layers.push(ColorLayer {
                    path,
                    color,
                    clip_box,
                });
            }
            _ => self.supported = false,
        }
    }

    fn fill_glyph(&mut self, glyph: GlyphId, transform: Option<Matrix<f32>>, brush: Brush<'_>) {
        let Brush::Solid {
            palette_index,
            alpha,
        } = brush
        else {
            self.supported = false;
            return;
        };
        if self.has_glyph_clip() {
            self.supported = false;
            return;
        }
        let pushed = transform.is_some();
        if let Some(t) = transform {
            self.push_transform(t);
        }
        let outline = self.outline(glyph);
        if pushed {
            self.pop_transform();
        }
        match outline {
            Some(path) => {
                let color = self.color(palette_index, alpha);
                let clip_box = self.active_clip_box();
                self.layers.push(ColorLayer {
                    path,
                    color,
                    clip_box,
                });
            }
            None => self.supported = false,
        }
    }

    fn push_layer(&mut self, mode: CompositeMode) {
        if mode != CompositeMode::SrcOver {
            self.supported = false;
        }
    }
}

struct Transformed<'a> {
    path: &'a mut GlyphPath,
    transform: Matrix<f32>,
}

impl Transformed<'_> {
    fn point(&self, x: f32, y: f32) -> (f32, f32) {
        let t = self.transform;
        (t.xx * x + t.xy * y + t.dx, t.yx * x + t.yy * y + t.dy)
    }
}

impl PathSink for Transformed<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.point(x, y);
        self.path.move_to(x, y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.point(x, y);
        self.path.line_to(x, y);
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let ((cx, cy), (x, y)) = (self.point(cx, cy), self.point(x, y));
        self.path.quad_to(cx, cy, x, y);
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let ((cx0, cy0), (cx1, cy1)) = (self.point(cx0, cy0), self.point(cx1, cy1));
        let (x, y) = self.point(x, y);
        self.path.curve_to(cx0, cy0, cx1, cy1, x, y);
    }

    fn close(&mut self) {
        self.path.close();
    }
}

/// 读取 `sbix` 或 `CBDT` 中的内嵌彩色位图并缩放到目标物理像素字号 `size`。
fn bitmap(font: &Font, glyph: u16, size: f32) -> Option<Glyph> {
    let strikes = font.bitmap_strikes();
    if !matches!(
        strikes.source(),
        Some(BitmapSource::Sbix | BitmapSource::Cbdt)
    ) {
        return None;
    }
    let bitmap = strikes.select_bitmap(GlyphId::new(u32::from(glyph)), Some(size))?;
    let (width, height, rgba) = match bitmap.pixels() {
        Pixels::Png(bytes) => decode_png(bytes)?,
        Pixels::Bgra(bgra) => {
            let pixels = bgra
                .data()
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|&[b, g, r, a]| {
                    let a = f32::from(a) / 255.0;
                    straight([r, g, b].map(|c| f32::from(c) / 255.0), a)
                });
            (bgra.width(), bgra.height(), pixels.collect())
        }
        Pixels::Mask(_) => return None,
    };
    if width == 0 || height == 0 {
        return None;
    }
    let units = size / f32::from(font.units_per_em().max(1));
    let extents = bitmap.extents();
    let left = ((bitmap.x_bearing() as f32 + extents.x_bearing) * units).round();
    let mut top = (bitmap.y_bearing() as f32 + extents.y_bearing) * units;
    // Apple Color Emoji 未写纵向偏移时，系统将其下移 100 字体单位（每 em 800 单位）。
    if bitmap.inner_y_bearing() == 0 && postscript_name(font).as_deref() == Some("AppleColorEmoji")
    {
        top -= 100.0 * units;
    }
    let top = top.round();
    let scale = size / f32::from(bitmap.ppem().max(1));
    let target = |pixels: u32| ((pixels as f32 * scale).round() as u32).max(1);
    let (w, h) = (target(width), target(height));
    let data = scale_rgba(&rgba, width, (0, 0, width, height), (w, h));
    Some(cap_color_glyph(w, h, left as i32, top as i32, data, size))
}

/// 用工作区的 `png` 解码 PNG 彩色字形字节为直通 RGBA8。
fn decode_png(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let info = reader.info();
    let pixels = usize::try_from(info.width)
        .ok()?
        .checked_mul(usize::try_from(info.height).ok()?)?;
    if pixels > STRIKE_PIXELS {
        return None;
    }
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut buf).ok()?;
    let raw = &buf[..frame.buffer_size()];
    let rgba = match frame.color_type {
        png::ColorType::Rgba => raw.to_vec(),
        png::ColorType::Rgb => raw
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => raw
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|c| [c[0], c[0], c[0], c[1]])
            .collect(),
        png::ColorType::Grayscale => raw.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return None,
    };
    Some((frame.width, frame.height, rgba))
}

/// 按预乘 alpha 的覆盖面积混合缩小直通 RGBA 位图；放大时取最近像素，避免半透明边缘泛黑。
fn scale_rgba(
    rgba: &[u8],
    stride: u32,
    (x, y, width, height): (u32, u32, u32, u32),
    size: (u32, u32),
) -> Vec<u8> {
    let columns = Spans::new(x, width, size.0);
    let rows = Spans::new(y, height, size.1);
    let pixels = rgba.as_chunks::<4>().0;
    let (mut row, mut row_at) = (vec![[0.0_f32; 4]; size.0 as usize], None);
    let mut premultiplied = Vec::with_capacity(stride as usize);
    let mut sum = vec![[0.0_f32; 4]; size.0 as usize];
    let mut out = Vec::with_capacity(size.0 as usize * size.1 as usize * 4);
    for target in 0..size.1 as usize {
        sum.fill([0.0; 4]);
        let (first, weights) = rows.of(target);
        for (source, &weight) in (first..).zip(weights) {
            if row_at != Some(source) {
                let line = &pixels[source * stride as usize..][..stride as usize];
                premultiplied.clear();
                premultiplied.extend(line.iter().map(|&[r, g, b, a]| {
                    let a = f32::from(a);
                    [f32::from(r) * a, f32::from(g) * a, f32::from(b) * a, a]
                }));
                for (column, pixel) in row.iter_mut().enumerate() {
                    let (first, weights) = columns.of(column);
                    let mut total = [0.0; 4];
                    for (p, weight) in premultiplied[first..].iter().zip(weights) {
                        for (total, channel) in total.iter_mut().zip(p) {
                            *total += channel * weight;
                        }
                    }
                    *pixel = total;
                }
                row_at = Some(source);
            }
            for (total, pixel) in sum.iter_mut().zip(&row) {
                for (total, channel) in total.iter_mut().zip(pixel) {
                    *total += channel * weight;
                }
            }
        }
        for &[r, g, b, a] in &sum {
            let color = |c: f32| if a > 0.0 { (c / a).round() as u8 } else { 0 };
            out.extend([color(r), color(g), color(b), a.round() as u8]);
        }
    }
    out
}

struct Spans {
    spans: Vec<(usize, std::ops::Range<usize>)>,
    weights: Vec<f32>,
}

impl Spans {
    fn new(from: u32, source: u32, target: u32) -> Spans {
        let mut spans = Vec::with_capacity(target as usize);
        let mut weights = Vec::new();
        let step = f64::from(source) / f64::from(target);
        for at in 0..target {
            let start = weights.len();
            if step <= 1.0 {
                let source_at = u64::from(at) * u64::from(source) / u64::from(target);
                spans.push((from as usize + source_at as usize, start..start + 1));
                weights.push(1.0);
                continue;
            }
            let (left, right) = (f64::from(at) * step, f64::from(at + 1) * step);
            let first = left.floor() as u32;
            let last = (right.ceil() as u32).min(source);
            for pixel in first..last {
                let covered = right.min(f64::from(pixel + 1)) - left.max(f64::from(pixel));
                weights.push((covered / step) as f32);
            }
            spans.push(((from + first) as usize, start..weights.len()));
        }
        Spans { spans, weights }
    }

    fn of(&self, at: usize) -> (usize, &[f32]) {
        let (first, ref range) = self.spans[at];
        (first, &self.weights[range.clone()])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skrifa::Font;

    #[test]
    fn colrv1_transform_and_clip_box_crop_solid_layers() {
        let fonts = crate::text::font::Fonts::load(&[], &[], &[], &[], 400).expect("system font");
        let mut fonts = fonts;
        fonts.prepare(crate::FontKind::Mono);
        let face = fonts
            .primary_face(crate::FontKind::Mono)
            .expect("mono face");
        let font: Font = face.font().clone();
        let gid = GlyphId::new(u32::from(face.glyph('H')));
        let scale = 24.0 / face.units_per_em();
        let palette = [skrifa::font::glyph::color::Color {
            red: 255,
            green: 0,
            blue: 0,
            alpha: 255,
        }];
        let make_painter = || Painter {
            scaler: ScalerFont::force_unhinted(font.clone(), None),
            palette: &palette,
            transforms: vec![Matrix {
                xx: scale,
                yx: 0.0,
                xy: 0.0,
                yy: scale,
                dx: 0.0,
                dy: 0.0,
            }],
            clips: Vec::new(),
            layers: Vec::new(),
            supported: true,
        };

        let mut unclipped = make_painter();
        unclipped.fill_glyph(
            gid,
            Some(Matrix {
                xx: 1.0,
                yx: 0.0,
                xy: 0.0,
                yy: 1.0,
                dx: 200.0,
                dy: 0.0,
            }),
            Brush::Solid {
                palette_index: 0,
                alpha: 1.0,
            },
        );
        assert!(unclipped.supported);
        assert_eq!(unclipped.layers.len(), 1);
        let full =
            composite_layers(&unclipped.layers, Vector::new(0.0, 0.0), 24.0).expect("full glyph");

        let mut clipped = make_painter();
        let upem = face.units_per_em();
        clipped.push_clip_box(BoundingBox {
            x_min: 0.0,
            y_min: 0.0,
            x_max: upem * 0.5,
            y_max: upem * 0.5,
        });
        clipped.fill_glyph(
            gid,
            Some(Matrix {
                xx: 1.0,
                yx: 0.0,
                xy: 0.0,
                yy: 1.0,
                dx: 200.0,
                dy: 0.0,
            }),
            Brush::Solid {
                palette_index: 0,
                alpha: 1.0,
            },
        );
        clipped.pop_clip();
        assert!(clipped.supported);
        assert_eq!(clipped.layers.len(), 1);
        let cropped =
            composite_layers(&clipped.layers, Vector::new(0.0, 0.0), 24.0).expect("cropped glyph");

        assert!(cropped.width < full.width || cropped.height < full.height);
        let max_x = (upem * 0.5 * scale).ceil() as i32;
        assert!(i32::from(cropped.left) + i32::from(cropped.width) <= max_x);
        assert!(i32::from(cropped.top) <= (upem * 0.5 * scale).ceil() as i32);
    }
}
