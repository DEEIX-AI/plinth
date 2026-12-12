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
        clip: None,
        layers: Vec::new(),
        supported: true,
    };
    color.paint(&mut painter).ok()?;
    if !painter.supported || painter.layers.is_empty() {
        return None;
    }
    let offset = Vector::new(dx, 0.0);
    let masks: Vec<_> = painter
        .layers
        .iter()
        .map(|(path, color)| {
            let (coverage, at) = mask(path, Style::Fill(Fill::NonZero), None, offset);
            (coverage, at, color)
        })
        .collect();
    let left = masks.iter().map(|(_, at, _)| at.left).min()?;
    let top = masks.iter().map(|(_, at, _)| at.top).max()?;
    let right = masks
        .iter()
        .map(|(_, at, _)| at.left + at.width as i32)
        .max()?;
    let bottom = masks
        .iter()
        .map(|(_, at, _)| at.top - at.height as i32)
        .min()?;
    let (width, height) = ((right - left) as usize, (top - bottom) as usize);
    if width == 0 || height == 0 {
        return None;
    }
    let mut pixels = vec![[0.0_f32; 4]; width * height];
    for (coverage, at, color) in &masks {
        let (x0, y0) = ((at.left - left) as usize, (top - at.top) as usize);
        for (row, line) in coverage
            .chunks_exact((at.width as usize).max(1))
            .enumerate()
        {
            let target = &mut pixels[(y0 + row) * width + x0..][..line.len()];
            for (pixel, &cover) in target.iter_mut().zip(line) {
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

/// 收集纯色 `COLR` 字形各图层转换到物理像素后的轮廓。
struct Painter<'a> {
    scaler: ScalerFont,
    palette: &'a [skrifa::font::glyph::color::Color],
    transforms: Vec<Matrix<f32>>,
    clip: Option<GlyphPath>,
    layers: Vec<(GlyphPath, [f32; 4])>,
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
        match self.outline(glyph).filter(|_| self.clip.is_none()) {
            Some(path) => self.clip = Some(path),
            None => self.supported = false,
        }
    }

    fn push_clip_box(&mut self, _clip_box: BoundingBox<f32>) {
        self.supported = false;
    }

    fn pop_clip(&mut self) {
        self.clip = None;
    }

    fn fill(&mut self, brush: Brush<'_>) {
        match (brush, &self.clip) {
            (
                Brush::Solid {
                    palette_index,
                    alpha,
                },
                Some(clip),
            ) => {
                let color = self.color(palette_index, alpha);
                self.layers.push((clip.clone(), color));
            }
            _ => self.supported = false,
        }
    }

    fn fill_glyph(&mut self, glyph: GlyphId, transform: Option<Matrix<f32>>, brush: Brush<'_>) {
        match (brush, transform, self.clip.is_none(), self.outline(glyph)) {
            (
                Brush::Solid {
                    palette_index,
                    alpha,
                },
                None,
                true,
                Some(path),
            ) => {
                let color = self.color(palette_index, alpha);
                self.layers.push((path, color));
            }
            _ => self.supported = false,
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
