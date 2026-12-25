//! 无窗口渲染主题的一份标准样张。

use std::{
    collections::{HashMap, HashSet},
    fs,
    io::BufWriter,
    path::Path,
};

use plinth_render::{FontSet, FontSystem, Frame, Image, Rect, Renderer, theme_font_specs};
use plinth_theme::{Palette, Theme, ThemeVariant};
use plinth_typeset::{Colors, Cx, Env, Item, LaidBlock, Memo, themed_margins};

const SAMPLE: &str = r#"# Reading notes · 阅读手记

Clear headings, **bold text**, *balanced emphasis* and a [reference link](https://example.org).
中文长文需要舒展的行距。*这行中文使用强调字族*，标题和正文字体也可分别设置。

## Details · 排版细节

> A quiet quotation lets the text lead. 引文留白与正文边线可独立调整。

> [!NOTE]
> Inspect readable colors in both light and dark appearances.

Inline code looks like `theme.toml`. A reader can also <mark>mark an important passage</mark>.

| Element | Example |
| :--- | :--- |
| Heading | 标题 |
| Emphasis | *斜体字族* |
| Code | `value = 16` |

```rust
fn theme_name() -> &'static str {
    "Plinth"
}
```

---

### Next page · 下一页

List spacing and paragraph rhythm remain visible across blocks.
"#;

const PAD: f32 = 42.0;
const MAX_HEIGHT: f32 = 12_000.0;

pub(super) fn run(args: &[String]) -> Result<(), String> {
    let Some(dir) = args.first() else {
        return Err(usage());
    };
    let mut output = None;
    let mut sample = None;
    let mut colorway = None;
    let mut rhythm = None;
    let mut scale = 1.0_f32;
    let (pairs, remainder) = args[1..].as_chunks::<2>();
    if !remainder.is_empty() {
        return Err(usage());
    }
    for pair in pairs {
        match pair[0].as_str() {
            "--out" if output.is_none() => output = Some(Path::new(&pair[1])),
            "--sample" if sample.is_none() => sample = Some(Path::new(&pair[1])),
            "--colorway" if colorway.is_none() => colorway = Some(pair[1].as_str()),
            "--rhythm" if rhythm.is_none() => rhythm = Some(pair[1].as_str()),
            "--scale" => {
                scale = pair[1]
                    .parse::<f32>()
                    .ok()
                    .filter(|s| s.is_finite() && (0.5..=4.0).contains(s))
                    .ok_or_else(usage)?;
            }
            _ => return Err(usage()),
        }
    }
    let output = output.ok_or_else(usage)?;
    let theme = if let Some(id) = dir.strip_prefix("builtin:") {
        plinth_theme::builtin_themes()
            .iter()
            .find(|theme| theme.meta.id == id)
            .ok_or_else(|| format!("unknown built-in theme {id}"))?
            .clone()
    } else {
        let (theme, diagnostics) = plinth_theme::load_dir(Path::new(dir));
        theme.ok_or_else(|| diagnostics.errors.join("\n"))?.into()
    };
    for (kind, selected) in [
        (plinth_theme::ThemeOption::Colorway, colorway),
        (plinth_theme::ThemeOption::Rhythm, rhythm),
    ] {
        if let Some(id) = selected
            && !theme.options.labels(kind).any(|label| label.id == id)
        {
            return Err(format!(
                "unknown {kind:?} option {id} for {}",
                theme.meta.id
            ));
        }
    }
    let theme = theme.customized(colorway, rhythm);
    let sample = sample
        .map(fs::read_to_string)
        .transpose()
        .map_err(|e| e.to_string())?;
    let markdown = plinth_preview::markdown::parse(sample.as_deref().unwrap_or(SAMPLE));
    let images: Vec<_> = [&theme.light, &theme.dark]
        .into_iter()
        .filter_map(Option::as_ref)
        .map(|variant| render(&theme, variant, &markdown, scale))
        .collect::<Result<_, _>>()?;
    write_png(output, &images)
}

fn usage() -> String {
    "用法：cargo xtask theme-preview DIR|builtin:ID --out PNG [--sample MD] [--colorway ID] [--rhythm ID] [--scale N]".to_owned()
}

fn render(
    theme: &Theme,
    variant: &ThemeVariant,
    markdown: &plinth_preview::markdown::Markdown,
    scale: f32,
) -> Result<Image, String> {
    let p = &variant.palette;
    let style = &variant.style;
    let width = f32::from(style.content_width.unwrap_or(720));
    let specs = |names: &[String], emphasis| theme_font_specs(&theme.fonts, names, emphasis);
    let (mono, body, heading, emphasis) = (
        specs(&theme.fonts.mono, false),
        specs(&theme.fonts.body, false),
        specs(&theme.fonts.heading, false),
        specs(&theme.fonts.emphasis, true),
    );
    let fonts = FontSystem::new(
        FontSet {
            mono: &mono,
            mono_cjk: &specs(&theme.fonts.mono_cjk, false),
            body_cjk: &specs(&theme.fonts.body_cjk, false),
            heading_cjk: &specs(&theme.fonts.heading_cjk, false),
            body: &body,
            heading: &heading,
            emphasis: &emphasis,
            ..FontSet::default()
        },
        400,
    )?;

    let mut blocks = Vec::new();
    let mut height = PAD;
    {
        let mut measurer = fonts.measurer();
        let mut cx = Cx {
            fonts: &mut measurer,
            style,
            base: style.font_size.unwrap_or(16.0),
            line_height: style.line_height,
            paragraph_gap: style.paragraph_gap,
            first_line_indent: 0.0,
            text_direction: plinth_typeset::TextDirection::Auto,
            letter_spacing: style.letter_spacing,
            token: &|kind| token(p, kind),
            token_style: None,
            surface: p.editor_bg,
            accent: p.accent,
            colors: Colors::from_theme(variant),
            dark: p.dark,
            images: &(),
            image_path: &|_| None,
            missing_image: Some("Image"),
            wanted: Vec::new(),
            memo: &mut Memo::default(),
            toggled: &HashSet::new(),
            text: String::new(),
            chars: 0,
            raw: None,
            drawer: None,
            in_property_panel: false,
            cell: None,
            preedit: false,
            line_numbers: false,
            tall: 880.0,
            horizontal_scroll: false,
            repeat: 0,
            table_widths: None,
            toggles: HashMap::new(),
            base_embeds: None,
            mermaid_toggle_override: None,
        };
        let mut prior: Option<f32> = None;
        for block in &markdown.blocks {
            let (before, after) = themed_margins(block, cx.base, cx.paragraph_gap, false, style);
            height += prior.map_or(0.0, |gap| gap.max(before));
            let laid = cx.layout_block(
                block,
                width,
                Env {
                    color: p.text,
                    depth: 0,
                    strike: false,
                    allow_first_line_indent: true,
                    in_list: false,
                },
                None,
            );
            let top = height;
            height += laid.height;
            blocks.push((top, laid));
            prior = Some(after);
            if height + PAD > MAX_HEIGHT {
                break;
            }
        }
    }
    if height + PAD > MAX_HEIGHT {
        return Err(format!("preview exceeds {MAX_HEIGHT} logical pixels"));
    }
    let mut renderer = Renderer::offscreen_with_font_system(
        width + PAD * 2.0,
        (height + PAD).ceil(),
        scale,
        p.editor_bg,
        fonts,
    );
    renderer.draw(|frame| {
        let clip = Rect::new(PAD, 0.0, width, height + PAD);
        for (y, block) in &blocks {
            paint_block(frame, block, *y, clip, style, &variant.colors, p);
        }
    });
    renderer
        .image()
        .map(|image| Image {
            pixels: image.pixels.clone(),
            width: image.width,
            height: image.height,
        })
        .ok_or_else(|| "offscreen renderer returned no image".to_owned())
}

fn paint_block(
    frame: &mut Frame<'_>,
    block: &LaidBlock,
    top: f32,
    clip: Rect,
    style: &plinth_theme::TypesetStyle,
    colors: &plinth_theme::DocColors,
    p: &Palette,
) {
    let shift = |r: &Rect| Rect::new(PAD + r.x, top + r.y, r.w, r.h);
    for item in block.items() {
        match item {
            Item::Check { rect, checked, .. } => {
                let r = shift(rect);
                let radius = style.checkbox.radius;
                if *checked {
                    let fill = colors.checkbox_fill.unwrap_or(p.accent);
                    let mark = colors.checkbox_check.unwrap_or(p.text_on_accent);
                    frame.rect_clipped(r, fill, radius, clip);
                    let s = r.w;
                    let strokes = [
                        plinth_render::Stroke::Line(
                            r.x + s * 0.24,
                            r.y + s * 0.52,
                            r.x + s * 0.43,
                            r.y + s * 0.72,
                        ),
                        plinth_render::Stroke::Line(
                            r.x + s * 0.43,
                            r.y + s * 0.72,
                            r.x + s * 0.76,
                            r.y + s * 0.30,
                        ),
                    ];
                    frame.stroke(&strokes, (s * 0.13).max(1.2), mark, clip);
                } else {
                    let border = colors.checkbox_border.unwrap_or(p.text_muted);
                    frame.rect_clipped(r, border, radius, clip);
                    let inset = 1.25;
                    let inner = Rect::new(
                        r.x + inset,
                        r.y + inset,
                        (r.w - inset * 2.0).max(0.0),
                        (r.h - inset * 2.0).max(0.0),
                    );
                    frame.rect_clipped(inner, p.editor_bg, (radius - inset).max(0.0), clip);
                }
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
            } => {
                if let Some(span) = span {
                    if span.rtl || text.chars().any(plinth_render::needs_shaping) {
                        frame.directional_text(
                            *font,
                            *faux,
                            *size,
                            (PAD + x, top + baseline),
                            text,
                            &span.advances,
                            span.rtl,
                            *color,
                            clip,
                        );
                    } else if let Some(shaped) = span.shaped.as_ref()
                        && frame.paint_shaped_span(
                            *size,
                            (PAD + x, top + baseline),
                            &span.advances,
                            span.lead_shift,
                            shaped,
                            *color,
                            &[],
                            clip,
                        )
                    {
                    } else {
                        frame.text_faux_advances(
                            *font,
                            *faux,
                            *size,
                            PAD + x,
                            top + baseline,
                            text,
                            &span.advances,
                            span.lead_shift,
                            *color,
                            clip,
                        );
                    }
                } else {
                    frame.text_faux(
                        *font,
                        *faux,
                        *size,
                        PAD + x,
                        top + baseline,
                        text,
                        *color,
                        clip,
                    );
                }
            }
            Item::Fill {
                rect,
                color,
                radius,
            } => frame.rect_clipped(shift(rect), *color, *radius, clip),
            Item::Corners { rect, color, radii } => {
                frame.rect_corners(shift(rect), *color, *radii, clip)
            }
            Item::Path {
                strokes,
                width,
                color,
                ..
            } => {
                let strokes: Vec<_> = strokes
                    .iter()
                    .map(|&s| plinth_typeset::shift(s, PAD, top))
                    .collect();
                frame.stroke(&strokes, *width, *color, clip);
            }
            Item::Polygon { points, color, .. } => {
                let points: Vec<_> = points.iter().map(|&(x, y)| (PAD + x, top + y)).collect();
                frame.polygon(&points, *color, clip);
            }
            _ => {}
        }
    }
}

fn token(p: &Palette, kind: plinth_syntax::TokenKind) -> plinth_render::Color {
    use plinth_syntax::TokenKind::*;
    match kind {
        Text => p.syntax_text,
        Keyword | Tag | Strong => p.syntax_keyword,
        Builtin | Type | Emphasis => p.syntax_builtin,
        String | Inserted => p.syntax_string,
        Number | Escape => p.syntax_number,
        Comment => p.syntax_comment,
        Function | Link => p.syntax_function,
        Decorator | Heading => p.syntax_decorator,
        Property | Variable | Attribute => p.syntax_property,
        Deleted => p.error,
        Warning => p.warning,
    }
}

fn write_png(output: &Path, images: &[Image]) -> Result<(), String> {
    let width = images.iter().map(|image| image.width).sum::<u32>();
    let height = images.iter().map(|image| image.height).max().unwrap_or(0);
    let file = fs::File::create(output).map_err(|e| format!("{}: {e}", output.display()))?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    let mut stream = writer.stream_writer().map_err(|e| e.to_string())?;
    use std::io::Write as _;
    let mut row = Vec::with_capacity(width as usize * 3);
    for y in 0..height {
        row.clear();
        for image in images {
            let yy = y.min(image.height - 1);
            let start = (yy * image.width) as usize;
            for &pixel in &image.pixels[start..start + image.width as usize] {
                row.extend_from_slice(&[(pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8]);
            }
        }
        stream.write_all(&row).map_err(|e| e.to_string())?;
    }
    stream.finish().map_err(|e| e.to_string())
}
