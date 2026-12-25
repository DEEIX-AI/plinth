//! 静态排版项（[`Item`]）到绘制帧（[`Frame`]）的统一落笔原语。
//!
//! 主预览、拖拽浮层、设置样张、独立查看器、离屏 PNG/PDF 导出以及主题样张工具均复用本模块，
//! 避免各处各自维护 `match item` 导致复杂文本整形（`needs_shaping`）或复选框几何出现分叉。

use std::path::Path;

use plinth_render::{Color, Faux, FontKind, Frame, Rect, Stroke};

use crate::{Item, Span, shift};

/// 任务列表复选框的绘制样式与配色。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CheckboxPaint {
    /// 复选框圆角半径（逻辑像素），绘制时会夹取到 `rect.w * 0.5`。
    pub radius: f32,
    /// 已勾选时的填充底色。
    pub fill: Color,
    /// 已勾选时的对勾颜色。
    pub mark: Color,
    /// 未勾选时的外框颜色。
    pub border: Color,
    /// 未勾选时的内部背景色。
    pub background: Color,
}

impl CheckboxPaint {
    /// 由主题排版样式、文档配色与基础调色板构建任务列表复选框绘制样式。
    pub fn from_theme(
        style: &plinth_theme::TypesetStyle,
        colors: &plinth_theme::DocColors,
        palette: &plinth_theme::Palette,
    ) -> Self {
        Self {
            radius: style.checkbox.radius,
            fill: colors.checkbox_fill.unwrap_or(palette.accent),
            mark: colors.checkbox_check.unwrap_or(palette.text_on_accent),
            border: colors
                .checkbox_border
                .unwrap_or_else(|| palette.text_muted.alpha(0.6)),
            background: palette.editor_bg,
        }
    }
}

/// 静态绘制 [`paint_static_item`] / [`paint_static_items`] 的可选开关。
#[derive(Clone, Copy, Debug)]
pub struct StaticPaintOptions {
    /// 是否按 `clip` 的纵坐标范围剔除完全不可见的项。
    pub cull_y: bool,
    /// 纵坐标剔除时在 `clip` 上下各额外保留的边距（逻辑像素）。
    pub cull_pad: f32,
    /// 是否绘制 [`Item::Path`] 与 [`Item::Polygon`] 矢量图元。
    pub draw_vectors: bool,
    /// 为 `Some` 时绘制 [`Item::Check`] 复选框；为 `None` 时跳过。
    pub checkbox: Option<CheckboxPaint>,
}

/// 单个 [`Item::Text`] 的绘制参数。
#[derive(Clone, Copy)]
pub struct TextPaint<'a> {
    /// 文字起点相对画布的坐标 `(x, baseline)`（逻辑像素）。
    pub origin: (f32, f32),
    /// 待绘制的逻辑文本内容。
    pub text: &'a str,
    /// 字体类别。
    pub font: FontKind,
    /// 模拟粗体与斜体标记。
    pub faux: Faux,
    /// 字号（逻辑像素）。
    pub size: f32,
    /// 文字基础颜色。
    pub color: Color,
    /// 可选的排版字距与预整形元数据；列表记号等不可选文本为 `None`。
    pub span: Option<&'a Span>,
    /// 可选的字符级弱化区间 `(start_char, end_char, opacity)`。
    pub dimmed: &'a [(usize, usize, f32)],
}

/// 按统一规则绘制一段 [`Item::Text`]。
///
/// 只要 `span.rtl` 为真或文本包含需要整形的字符（[`plinth_render::needs_shaping`]），
/// 均走 `directional_text` 分支；其余情况优先复用预整形结果 `paint_shaped_span`，
/// 版本过期或无预整形缓存时回退到 `text_faux_advances`。
pub fn paint_text_item(frame: &mut Frame<'_>, item: TextPaint<'_>, clip: Rect) {
    let TextPaint {
        origin: (x, baseline),
        text,
        font,
        faux,
        size,
        color,
        span,
        dimmed,
    } = item;
    if let Some(span) = span {
        if span.rtl || text.chars().any(plinth_render::needs_shaping) {
            if dimmed.is_empty() {
                frame.directional_text(
                    font,
                    faux,
                    size,
                    (x, baseline),
                    text,
                    &span.advances,
                    span.rtl,
                    color,
                    clip,
                );
            } else {
                draw_dimmed_directional(
                    frame,
                    (font, faux, size),
                    (x, baseline),
                    text,
                    span,
                    (color, dimmed),
                    clip,
                );
            }
        } else if let Some(shaped) = span.shaped.as_ref()
            && frame.paint_shaped_span(
                size,
                (x, baseline),
                &span.advances,
                span.lead_shift,
                shaped,
                color,
                dimmed,
                clip,
            )
        {
        } else if dimmed.is_empty() {
            frame.text_faux_advances(
                font,
                faux,
                size,
                x,
                baseline,
                text,
                &span.advances,
                span.lead_shift,
                color,
                clip,
            );
        } else {
            draw_dimmed_text_slices(
                frame,
                (font, faux, size),
                (x, baseline),
                text,
                (&span.advances, span.lead_shift),
                (color, dimmed),
                clip,
            );
        }
    } else {
        frame.text_faux(font, faux, size, x, baseline, text, color, clip);
    }
}

/// 在矩形 `rect`（画布逻辑坐标）内绘制任务列表复选框。
pub fn paint_check_item(
    frame: &mut Frame<'_>,
    rect: Rect,
    checked: bool,
    style: CheckboxPaint,
    clip: Rect,
) {
    let radius = style.radius.min(rect.w * 0.5);
    if checked {
        frame.rect_clipped(rect, style.fill, radius, clip);
        let (x, y, w, h) = (rect.x, rect.y, rect.w, rect.h);
        let mark = [
            Stroke::Line(x + w * 0.26, y + h * 0.52, x + w * 0.43, y + h * 0.69),
            Stroke::Line(x + w * 0.43, y + h * 0.69, x + w * 0.75, y + h * 0.33),
        ];
        frame.stroke(&mark, 1.5, style.mark, clip);
    } else {
        frame.rect_clipped(rect, style.border, radius, clip);
        frame.rect_clipped(
            rect.inset(1.0, 1.0),
            style.background,
            (radius - 1.0).max(0.0),
            clip,
        );
    }
}

/// 以 `origin` 为块左上角平移并绘制 [`Item::Path`] 的线段与圆弧。
pub fn paint_path_item(
    frame: &mut Frame<'_>,
    (left, top): (f32, f32),
    strokes: &[Stroke],
    width: f32,
    color: Color,
    clip: Rect,
) {
    let moved: Vec<Stroke> = strokes.iter().map(|&s| shift(s, left, top)).collect();
    frame.stroke(&moved, width, color, clip);
}

/// 以 `origin` 为块左上角平移并绘制 [`Item::Polygon`] 的填充多边形。
pub fn paint_polygon_item(
    frame: &mut Frame<'_>,
    (left, top): (f32, f32),
    points: &[(f32, f32)],
    color: Color,
    clip: Rect,
) {
    let moved: Vec<(f32, f32)> = points.iter().map(|&(x, y)| (x + left, y + top)).collect();
    frame.polygon(&moved, color, clip);
}

/// 以 `origin` 为块左上角绘制单个静态 [`Item`]。
///
/// [`Item::Image`] 交由调用方提供的 `draw_image` 回调处理；交互命中类项目（链接、控件、表格、代码块）
/// 在本函数中静默跳过。
pub fn paint_static_item(
    frame: &mut Frame<'_>,
    item: &Item,
    (left, top): (f32, f32),
    clip: Rect,
    options: StaticPaintOptions,
    mut draw_image: impl FnMut(&mut Frame<'_>, Rect, &Path, Rect),
) {
    if options.cull_y {
        let (y0, y1) = item.span_y();
        if top + y1 < clip.y - options.cull_pad || top + y0 > clip.bottom() + options.cull_pad {
            return;
        }
    }
    let item = item.unwrapped();
    let at = |r: &Rect| Rect::new(left + r.x, top + r.y, r.w, r.h);
    match item {
        Item::Fill {
            rect,
            color,
            radius,
        } => frame.rect_clipped(at(rect), *color, *radius, clip),
        Item::Corners { rect, color, radii } => {
            frame.rect_corners(at(rect), *color, *radii, clip);
        }
        Item::Text {
            x,
            baseline,
            text,
            font,
            faux,
            size,
            color,
            span,
        } => paint_text_item(
            frame,
            TextPaint {
                origin: (left + x, top + baseline),
                text,
                font: *font,
                faux: *faux,
                size: *size,
                color: *color,
                span: span.as_ref(),
                dimmed: &[],
            },
            clip,
        ),
        Item::Check { rect, checked, .. } => {
            if let Some(style) = options.checkbox {
                paint_check_item(frame, at(rect), *checked, style, clip);
            }
        }
        Item::Path {
            strokes,
            width,
            color,
            ..
        } if options.draw_vectors => {
            paint_path_item(frame, (left, top), strokes, *width, *color, clip);
        }
        Item::Polygon { points, color, .. } if options.draw_vectors => {
            paint_polygon_item(frame, (left, top), points, *color, clip);
        }
        Item::Image { rect, path, .. } => {
            draw_image(frame, at(rect), path, clip);
        }
        Item::RemoteImage { .. }
        | Item::Control { .. }
        | Item::Link { .. }
        | Item::Action { .. }
        | Item::Spot { .. }
        | Item::Code { .. }
        | Item::Table { .. }
        | Item::Path { .. }
        | Item::Polygon { .. }
        | Item::Marker { .. } => {}
    }
}

/// 按切片顺序以 `origin` 为块左上角绘制一组静态 [`Item`]。
pub fn paint_static_items(
    frame: &mut Frame<'_>,
    items: &[Item],
    origin: (f32, f32),
    clip: Rect,
    options: StaticPaintOptions,
    mut draw_image: impl FnMut(&mut Frame<'_>, Rect, &Path, Rect),
) {
    for item in items {
        paint_static_item(frame, item, origin, clip, options, &mut draw_image);
    }
}

/// 按字符级弱化系数分段绘制文字，保持与整段绘制完全相同的字距与字形对齐。
fn draw_dimmed_text_slices(
    frame: &mut Frame<'_>,
    (font, faux, size): (FontKind, Faux, f32),
    (origin_x, baseline): (f32, f32),
    text: &str,
    (advances, lead_shift): (&[f32], f32),
    (base_color, dimmed): (Color, &[(usize, usize, f32)]),
    clip: Rect,
) {
    let char_count = advances.len();
    if char_count == 0 {
        return;
    }
    let mut byte_offsets: Vec<usize> = text.char_indices().map(|(b, _)| b).collect();
    byte_offsets.push(text.len());
    let usable = char_count.min(byte_offsets.len().saturating_sub(1));
    if usable == 0 {
        return;
    }

    let factor_at = |idx: usize| -> f32 {
        let mut factor = 1.0_f32;
        for &(s, e, f) in dimmed {
            if idx >= s && idx < e {
                factor = factor.min(f);
            }
        }
        factor
    };

    let mut dx = 0.0_f32;
    let mut i = 0;
    while i < usable {
        let f = factor_at(i);
        let mut j = i + 1;
        while j < usable && (factor_at(j) - f).abs() < f32::EPSILON {
            j += 1;
        }
        let slice_w: f32 = advances[i..j].iter().sum();
        let (b0, b1) = (byte_offsets[i], byte_offsets[j]);
        let color = if f < 1.0 {
            base_color.alpha(base_color.a * f)
        } else {
            base_color
        };
        let shift = if i == 0 { lead_shift } else { 0.0 };
        frame.text_faux_advances(
            font,
            faux,
            size,
            origin_x + dx,
            baseline,
            &text[b0..b1],
            &advances[i..j],
            shift,
            color,
            clip,
        );
        dx += slice_w;
        i = j;
    }
}

/// 连写和组合字需要整段整形，因此先确定弱化区间，再裁剪同一排版结果。
fn draw_dimmed_directional(
    frame: &mut Frame<'_>,
    (font, faux, size): (FontKind, Faux, f32),
    (x, baseline): (f32, f32),
    text: &str,
    span: &Span,
    (color, dimmed): (Color, &[(usize, usize, f32)]),
    clip: Rect,
) {
    let end = span.advances.len();
    let mut bounds = vec![0, end];
    bounds.extend(
        dimmed
            .iter()
            .flat_map(|&(a, b, _)| [a.min(end), b.min(end)]),
    );
    bounds.sort_unstable();
    bounds.dedup();
    for pair in bounds.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let alpha = dimmed
            .iter()
            .filter(|&&(from, to, _)| a >= from && a < to)
            .fold(1.0_f32, |f, &(_, _, opacity)| f.min(opacity));
        let (left, right) = span.visual_range(a, b);
        let left = if left == 0.0 { clip.x } else { x + left };
        let right = if (right - span.x_at(if span.rtl { 0 } else { end })).abs() < 0.001 {
            clip.right()
        } else {
            x + right
        };
        let strip = Rect::new(left, clip.y, (right - left).max(0.0), clip.h).intersect(clip);
        frame.directional_text(
            font,
            faux,
            size,
            (x, baseline),
            text,
            &span.advances,
            span.rtl,
            color.alpha(color.a * alpha),
            strip,
        );
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use plinth_render::Renderer;

    use super::*;

    fn test_checkbox() -> CheckboxPaint {
        CheckboxPaint {
            radius: 4.0,
            fill: Color::hex(0x3574f0),
            mark: Color::hex(0xffffff),
            border: Color::hex(0x666666),
            background: Color::hex(0xffffff),
        }
    }

    #[test]
    fn non_rtl_combining_text_matches_between_static_and_direct_paint() {
        let text = "e\u{0301} cafe\u{0301}";
        assert!(text.chars().any(plinth_render::needs_shaping));
        let bg = Color::hex(0xffffff);
        let fg = Color::hex(0x111111);
        let clip = Rect::new(0.0, 0.0, 200.0, 64.0);
        let size = 18.0;

        let mut direct = Renderer::offscreen(200.0, 64.0, 1.0, bg, None, None).unwrap();
        let fonts = direct.font_system();
        let advances =
            fonts
                .measurer()
                .shaped_advances(FontKind::Body, Faux::default(), size, text, false);
        let span = Span {
            line: crate::TextLine {
                above: size,
                below: size * 0.25,
            },
            rise: 0.0,
            row_size: size,
            start: 0,
            advances: Arc::from(advances),
            lead_shift: 0.0,
            rtl: false,
            preedit: false,
            source: Some(0),
            jumps: None,
            shaped: None,
        };
        let item = Item::Text {
            x: 12.0,
            baseline: 36.0,
            text: Arc::from(text),
            font: FontKind::Body,
            faux: Faux::default(),
            size,
            color: fg,
            span: Some(span.clone()),
        };

        direct.draw(|frame| {
            frame.rect(clip, bg);
            paint_text_item(
                frame,
                TextPaint {
                    origin: (12.0, 36.0),
                    text,
                    font: FontKind::Body,
                    faux: Faux::default(),
                    size,
                    color: fg,
                    span: Some(&span),
                    dimmed: &[],
                },
                clip,
            );
        });

        let mut via_static = Renderer::offscreen_with_font_system(200.0, 64.0, 1.0, bg, fonts);
        via_static.draw(|frame| {
            frame.rect(clip, bg);
            paint_static_items(
                frame,
                std::slice::from_ref(&item),
                (0.0, 0.0),
                clip,
                StaticPaintOptions {
                    cull_y: false,
                    cull_pad: 0.0,
                    draw_vectors: true,
                    checkbox: None,
                },
                |_, _, _, _| {},
            );
        });

        assert_eq!(
            direct.image().unwrap().pixels,
            via_static.image().unwrap().pixels
        );
    }

    #[test]
    fn static_items_respect_checkbox_option() {
        let bg = Color::hex(0xffffff);
        let clip = Rect::new(0.0, 0.0, 64.0, 64.0);
        let item = Item::Check {
            rect: Rect::new(16.0, 16.0, 16.0, 16.0),
            checked: true,
            source: 0,
        };

        let mut skipped = Renderer::offscreen(64.0, 64.0, 1.0, bg, None, None).unwrap();
        let fonts = skipped.font_system();
        skipped.draw(|frame| {
            frame.rect(clip, bg);
            paint_static_items(
                frame,
                std::slice::from_ref(&item),
                (0.0, 0.0),
                clip,
                StaticPaintOptions {
                    cull_y: false,
                    cull_pad: 0.0,
                    draw_vectors: true,
                    checkbox: None,
                },
                |_, _, _, _| {},
            );
        });

        let mut drawn = Renderer::offscreen_with_font_system(64.0, 64.0, 1.0, bg, fonts);
        drawn.draw(|frame| {
            frame.rect(clip, bg);
            paint_static_items(
                frame,
                std::slice::from_ref(&item),
                (0.0, 0.0),
                clip,
                StaticPaintOptions {
                    cull_y: false,
                    cull_pad: 0.0,
                    draw_vectors: true,
                    checkbox: Some(test_checkbox()),
                },
                |_, _, _, _| {},
            );
        });

        assert!(
            skipped
                .image()
                .unwrap()
                .pixels
                .iter()
                .all(|&px| px == 0xffffffff),
            "checkbox should be skipped when checkbox option is None"
        );
        assert!(
            drawn
                .image()
                .unwrap()
                .pixels
                .iter()
                .any(|&px| px != 0xffffffff),
            "checkbox should be drawn when checkbox option is Some"
        );
    }

    #[test]
    fn static_items_unwrap_marker_wrappers() {
        let bg = Color::hex(0xffffff);
        let clip = Rect::new(0.0, 0.0, 64.0, 64.0);
        let plain = Item::Check {
            rect: Rect::new(16.0, 16.0, 16.0, 16.0),
            checked: true,
            source: 0,
        };
        let wrapped = Item::Marker {
            source: 0,
            inner: Box::new(plain.clone()),
        };
        let opts = StaticPaintOptions {
            cull_y: false,
            cull_pad: 0.0,
            draw_vectors: true,
            checkbox: Some(test_checkbox()),
        };

        let mut a = Renderer::offscreen(64.0, 64.0, 1.0, bg, None, None).unwrap();
        let fonts = a.font_system();
        a.draw(|frame| {
            frame.rect(clip, bg);
            paint_static_items(
                frame,
                std::slice::from_ref(&plain),
                (0.0, 0.0),
                clip,
                opts,
                |_, _, _, _| {},
            );
        });

        let mut b = Renderer::offscreen_with_font_system(64.0, 64.0, 1.0, bg, fonts);
        b.draw(|frame| {
            frame.rect(clip, bg);
            paint_static_items(
                frame,
                std::slice::from_ref(&wrapped),
                (0.0, 0.0),
                clip,
                opts,
                |_, _, _, _| {},
            );
        });

        assert_eq!(a.image().unwrap().pixels, b.image().unwrap().pixels);
    }
}
