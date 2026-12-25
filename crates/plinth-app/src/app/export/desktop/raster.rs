//! 离屏排版与光栅化导出：分页 PDF（含 `/Outlines` 书签与页码）及高清 PNG 长图。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use plinth_config::PdfPageSize;
use plinth_editor::paste::encode_png;
use plinth_preview::export::pdf::{PdfOutlineEntry, PdfPage, write_pdf};
use plinth_preview::image::{self, Picture};
use plinth_preview::markdown::{self, Block, Markdown};
use plinth_render::{Color, FontKind, Frame, Rect, Renderer, Stroke};
use plinth_richtext::layout::{Key, Laid, LayoutInput};
use plinth_typeset::{Colors, ImageStatus, Item, LaidBlock, Memo};

use crate::app::export::ExportSnapshot;
use crate::theme::Palette;

const PNG_HORIZONTAL_PAD: f32 = 36.0;
const PNG_VERTICAL_PAD: f32 = 32.0;
const MAX_PNG_PHYSICAL_HEIGHT: u32 = 16_384;
const PDF_SCALE: f32 = 2.0;
const PDF_MARGIN_MM: f32 = 18.0;
const PDF_LAYOUT_WIDTH: f32 = 640.0;
const ORPHAN_HEADING_THRESHOLD: f32 = 42.0;

struct OffscreenDoc {
    parsed: Markdown,
    blocks: Vec<(u64, Arc<LaidBlock>)>,
    tops: Vec<f32>,
    height: f32,
    pictures: HashMap<PathBuf, Arc<Picture>>,
    glyphs: plinth_render::SharedGlyphs,
}

#[derive(Debug, Clone, Copy)]
struct PageBand {
    y_start: f32,
    y_end: f32,
}

/// 将当前文档渲染为高清 PNG 长图并写入 `snapshot.target`。
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn export_png(snapshot: &ExportSnapshot) -> Result<(), String> {
    let layout_w = snapshot.content_width.clamp(360.0, 960.0);
    let doc = layout_offscreen(snapshot, layout_w)?;
    let scale = snapshot.options.image_scale.clamp(1.0, 3.0);
    let logical_w = layout_w + PNG_HORIZONTAL_PAD * 2.0;
    let raw_logical_h = (doc.height + PNG_VERTICAL_PAD * 2.0).max(240.0);
    let max_logical_h = (MAX_PNG_PHYSICAL_HEIGHT as f32 / scale).floor().max(240.0);
    let logical_h = raw_logical_h.min(max_logical_h);

    let bg = snapshot.palette.editor_bg;
    let mut renderer = Renderer::offscreen(logical_w, logical_h, scale, bg, None, None)
        .map_err(|e| format!("offscreen renderer failed: {e}"))?;
    renderer.use_glyphs(doc.glyphs.clone());
    renderer.draw(|frame| {
        let clip = Rect::new(0.0, 0.0, logical_w, logical_h);
        frame.rect(clip, bg);
        draw_slice(
            frame,
            &doc,
            &snapshot.palette,
            SliceViewport {
                left: PNG_HORIZONTAL_PAD,
                origin_y: PNG_VERTICAL_PAD,
                y0: 0.0,
                y1: logical_h - PNG_VERTICAL_PAD,
                clip,
            },
        );
    });

    let image = renderer
        .image()
        .ok_or_else(|| "missing offscreen rendered image".to_owned())?;
    let mut rgba = Vec::new();
    image.write_rgba(&mut rgba);
    let encoded = encode_png(image.width as usize, image.height as usize, &rgba)
        .ok_or_else(|| "failed to encode PNG output".to_owned())?;
    write_output_file(&snapshot.target, &encoded)
}

/// 将当前文档分页渲染为标准 PDF 1.4（含 `/Outlines` 书签大纲与可选页脚页码）并写入 `snapshot.target`。
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn export_pdf(snapshot: &ExportSnapshot) -> Result<(), String> {
    let options = &snapshot.options;
    let (page_w_pt, page_h_pt) = page_dimensions_pt(options.pdf_page_size);
    let margin_pt = PDF_MARGIN_MM * 72.0 / 25.4;
    let content_w_pt = (page_w_pt - margin_pt * 2.0).max(120.0);
    let content_h_pt = (page_h_pt - margin_pt * 2.0).max(120.0);

    let doc = layout_offscreen(snapshot, PDF_LAYOUT_WIDTH)?;
    let logical_per_pt = PDF_LAYOUT_WIDTH / content_w_pt;
    let margin_logical = margin_pt * logical_per_pt;
    let page_logical_w = page_w_pt * logical_per_pt;
    let page_logical_h = page_h_pt * logical_per_pt;
    let content_logical_h = content_h_pt * logical_per_pt;

    let bands = paginate_blocks(
        &doc.parsed.blocks,
        &doc.tops,
        &doc.blocks,
        doc.height,
        content_logical_h,
    );
    let outlines = if options.pdf_include_outline {
        extract_outlines(&doc, &bands, margin_logical, page_logical_h, page_h_pt)
    } else {
        Vec::new()
    };

    let bg = snapshot.palette.editor_bg;
    let total_pages = bands.len();
    let mut pages = Vec::with_capacity(total_pages);

    for (page_idx, band) in bands.iter().enumerate() {
        let mut renderer =
            Renderer::offscreen(page_logical_w, page_logical_h, PDF_SCALE, bg, None, None)
                .map_err(|e| format!("offscreen PDF renderer failed: {e}"))?;
        renderer.use_glyphs(doc.glyphs.clone());
        let visible_h = (band.y_end - band.y_start).clamp(0.0, content_logical_h);
        renderer.draw(|frame| {
            let full = Rect::new(0.0, 0.0, page_logical_w, page_logical_h);
            frame.rect(full, bg);
            let content_clip =
                Rect::new(margin_logical, margin_logical, PDF_LAYOUT_WIDTH, visible_h);
            draw_slice(
                frame,
                &doc,
                &snapshot.palette,
                SliceViewport {
                    left: margin_logical,
                    origin_y: margin_logical - band.y_start,
                    y0: band.y_start,
                    y1: band.y_end,
                    clip: content_clip,
                },
            );
            if options.pdf_header_footer {
                let label = format!("{} / {}", page_idx + 1, total_pages);
                let size = 10.5;
                let w = frame.measure(FontKind::Ui, size, &label);
                let x = (page_logical_w - w) * 0.5;
                let y = page_logical_h - margin_logical * 0.42;
                frame.text_faux(
                    FontKind::Ui,
                    Default::default(),
                    size,
                    x,
                    y,
                    &label,
                    snapshot.palette.text_muted,
                    full,
                );
            }
        });
        let img = renderer
            .image()
            .ok_or_else(|| "missing offscreen rendered PDF page".to_owned())?;
        pages.push(PdfPage {
            width_pt: page_w_pt,
            height_pt: page_h_pt,
            pixel_width: img.width,
            pixel_height: img.height,
            rgb: image_to_rgb8(img),
        });
    }

    let bytes = write_pdf(&snapshot.default_title, &pages, &outlines);
    write_output_file(&snapshot.target, &bytes)
}

fn page_dimensions_pt(size: PdfPageSize) -> (f32, f32) {
    match size {
        PdfPageSize::A4 => (595.28, 841.89),
        PdfPageSize::Letter => (612.0, 792.0),
        PdfPageSize::A5 => (419.53, 595.28),
    }
}

fn image_to_rgb8(image: &plinth_render::Image) -> Vec<u8> {
    let mut rgb = Vec::with_capacity(image.pixels.len() * 3);
    for &px in &image.pixels {
        rgb.push(((px >> 16) & 0xff) as u8);
        rgb.push(((px >> 8) & 0xff) as u8);
        rgb.push((px & 0xff) as u8);
    }
    rgb
}

fn write_output_file(target: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = target.parent()
        && !parent.as_os_str().is_empty()
    {
        plinth_backend::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    plinth_backend::fs::write(target, bytes).map_err(|e| e.to_string())
}

fn layout_offscreen(snapshot: &ExportSnapshot, width: f32) -> Result<OffscreenDoc, String> {
    let parsed = markdown::parse_with_options(&snapshot.source, snapshot.parse_options);
    let p = snapshot.palette.clone();
    let variant = &snapshot.theme_variant;
    let style = variant.style;
    let colors = Colors::from_theme(variant);
    let base = snapshot.base_size;
    let line_height = snapshot.line_height;
    let paragraph_gap = snapshot.paragraph_gap;
    let letter_spacing = snapshot.letter_spacing;
    let numbers = snapshot.code_line_numbers;

    let mut measure = Renderer::offscreen(width.max(64.0), 64.0, 2.0, p.editor_bg, None, None)
        .map_err(|e| format!("offscreen measurement renderer failed: {e}"))?;

    let mut images: HashMap<PathBuf, ImageStatus> = HashMap::new();
    let mut pictures: HashMap<PathBuf, Arc<Picture>> = HashMap::new();
    let mut memo = Memo::default();
    let toggled = HashSet::new();
    let doc_path_owned = snapshot.doc_path.clone();

    let key = |version: u64| Key {
        theme_rev: snapshot.theme_rev,
        width,
        base,
        line_height,
        paragraph_gap,
        first_line_indent: snapshot.first_line_indent,
        letter_spacing,
        text_direction: crate::app::to_typeset_text_direction(snapshot.text_direction),
        fonts: snapshot.font_rev,
        text: p.text,
        background: p.editor_bg,
        images: version,
        numbers,
        tall: f32::INFINITY,
        horizontal_scroll: false,
        code_toolbar: false,
        code_word_wrap: snapshot.code_word_wrap,
        table_horizontal_scroll: false,
        task_strikethrough: snapshot.task_strikethrough,
        mermaid_enabled: snapshot.mermaid_enabled,
        math_left_align: snapshot.math_left_align,
        hide_front_matter: snapshot.hide_front_matter,
        hide_syntax: false,
        base_embeds_rev: u64::from(snapshot.base_resolver.is_some()),
    };

    // Pass 1: discover all local images and decode synchronously so Pass 2 gets exact heights.
    let mut wanted = Vec::new();
    measure.draw(|frame| {
        let image_path = |url: &str| {
            crate::app::preview::markdown::image_path(
                doc_path_owned.as_deref(),
                url,
                snapshot.remote_images,
            )
        };
        let token = |kind| p.token(kind);
        let token_style = |kind| p.token_style(kind);
        let input = LayoutInput {
            paragraph_starts: &[],
            rope: None,
            preedit: "",
            surface: p.editor_bg,
            accent: p.accent,
            colors,
            style: &style,
            dark: p.dark,
            token: &token,
            token_style: Some(&token_style),
            images: &images,
            image_path: &image_path,
            memo: &mut memo,
            toggled: &toggled,
            editable: false,
            checked: false,
            properties: None,
            decorations: None,
            table_widths: None,
            table_widths_rev: 0,
            base_embeds: snapshot
                .base_resolver
                .as_ref()
                .map(|r| r as &dyn plinth_typeset::BaseEmbedResolver),
            base_embeds_rev: u64::from(snapshot.base_resolver.is_some()),
            source_drawer: None,
            hidden_blocks: &[],
            hidden_blocks_rev: 0,
        };
        let (_, need) = Laid::build(
            input,
            frame,
            &parsed,
            key(0),
            1,
            None,
            Vec::new(),
            None,
            None,
        );
        wanted = need;
    });

    for (path, _) in wanted {
        if images.contains_key(&path) {
            continue;
        }
        match image::load(&path) {
            Ok(pic) => {
                let pic = Arc::new(pic);
                images.insert(
                    path.clone(),
                    ImageStatus::Ready {
                        width: pic.width,
                        height: pic.height,
                        density: pic.density,
                    },
                );
                pictures.insert(path, pic);
            }
            Err(_) => {
                images.insert(path, ImageStatus::Failed);
            }
        }
    }

    // Pass 2: final full-document layout with accurate image dimensions and shared glyphs.
    let mut built = None;
    measure.draw(|frame| {
        let image_path = |url: &str| {
            crate::app::preview::markdown::image_path(
                doc_path_owned.as_deref(),
                url,
                snapshot.remote_images,
            )
        };
        let token = |kind| p.token(kind);
        let token_style = |kind| p.token_style(kind);
        let input = LayoutInput {
            paragraph_starts: &[],
            rope: None,
            preedit: "",
            surface: p.editor_bg,
            accent: p.accent,
            colors,
            style: &style,
            dark: p.dark,
            token: &token,
            token_style: Some(&token_style),
            images: &images,
            image_path: &image_path,
            memo: &mut memo,
            toggled: &toggled,
            editable: false,
            checked: false,
            properties: None,
            decorations: None,
            table_widths: None,
            table_widths_rev: 0,
            base_embeds: snapshot
                .base_resolver
                .as_ref()
                .map(|r| r as &dyn plinth_typeset::BaseEmbedResolver),
            base_embeds_rev: u64::from(snapshot.base_resolver.is_some()),
            source_drawer: None,
            hidden_blocks: &[],
            hidden_blocks_rev: 0,
        };
        let (laid, _) = Laid::build(
            input,
            frame,
            &parsed,
            key(1),
            2,
            None,
            Vec::new(),
            None,
            None,
        );
        built = Some(laid);
    });

    let laid = built.ok_or_else(|| "failed to build offscreen layout".to_owned())?;
    let tops = laid.tops().to_vec();
    let height = laid.height;
    let blocks = laid.into_blocks();

    Ok(OffscreenDoc {
        parsed,
        blocks,
        tops,
        height,
        pictures,
        glyphs: measure.shared_glyphs(),
    })
}

fn paginate_blocks(
    parsed_blocks: &[Block],
    tops: &[f32],
    blocks: &[(u64, Arc<LaidBlock>)],
    total_height: f32,
    page_h: f32,
) -> Vec<PageBand> {
    if blocks.is_empty() || page_h <= 1.0 {
        return vec![PageBand {
            y_start: 0.0,
            y_end: total_height.max(1.0),
        }];
    }
    let mut pages = Vec::new();
    let mut page_start = 0.0_f32;
    let mut i = 0usize;

    while i < blocks.len() {
        let top = tops[i];
        let block_h = blocks[i].1.height.max(1.0);
        let bottom = tops
            .get(i + 1)
            .copied()
            .unwrap_or(total_height)
            .max(top + block_h);
        let remaining = page_h - (top - page_start);

        // Single oversized block: slice across pages cleanly.
        if top <= page_start + 0.5 && bottom - page_start > page_h {
            let mut slice_y = page_start;
            while slice_y < bottom - 0.5 {
                let end = (slice_y + page_h).min(bottom);
                pages.push(PageBand {
                    y_start: slice_y,
                    y_end: end,
                });
                slice_y = end;
            }
            page_start = bottom;
            i += 1;
            continue;
        }

        // Break before a heading near the bottom so headings stay attached to following content.
        let is_heading = matches!(parsed_blocks.get(i), Some(Block::Heading(..)));
        let next_bottom = tops.get(i + 2).copied().unwrap_or(total_height);
        let orphan_heading = is_heading
            && i + 1 < blocks.len()
            && top > page_start + 0.5
            && (remaining < block_h + ORPHAN_HEADING_THRESHOLD
                || next_bottom - page_start > page_h);

        if (bottom - page_start > page_h && top > page_start + 0.5) || orphan_heading {
            pages.push(PageBand {
                y_start: page_start,
                y_end: top,
            });
            page_start = top;
            continue;
        }
        i += 1;
    }

    if pages.is_empty() || page_start < total_height - 0.5 {
        pages.push(PageBand {
            y_start: page_start,
            y_end: total_height.max(page_start + 1.0),
        });
    }
    pages
}

fn extract_outlines(
    doc: &OffscreenDoc,
    bands: &[PageBand],
    margin_logical: f32,
    page_logical_h: f32,
    page_h_pt: f32,
) -> Vec<PdfOutlineEntry> {
    let mut entries = Vec::new();
    for (idx, block) in doc.parsed.blocks.iter().enumerate() {
        let Block::Heading(_, inline) = block else {
            continue;
        };
        let title = inline.text.trim();
        if title.is_empty() {
            continue;
        }
        let Some(&y) = doc.tops.get(idx) else {
            continue;
        };
        let page_index = bands
            .iter()
            .position(|b| y >= b.y_start - 0.5 && y < b.y_end - 0.1)
            .unwrap_or_else(|| bands.len().saturating_sub(1));
        let band = bands[page_index];
        let page_y = margin_logical + (y - band.y_start).max(0.0);
        let top_pt = (page_h_pt - page_y * (page_h_pt / page_logical_h)).clamp(0.0, page_h_pt);
        entries.push(PdfOutlineEntry {
            title: title.to_owned(),
            page_index,
            top_pt,
        });
    }
    entries
}

struct SliceViewport {
    left: f32,
    origin_y: f32,
    y0: f32,
    y1: f32,
    clip: Rect,
}

fn draw_slice(frame: &mut Frame<'_>, doc: &OffscreenDoc, p: &Palette, view: SliceViewport) {
    let SliceViewport {
        left,
        origin_y,
        y0: slice_y0,
        y1: slice_y1,
        clip,
    } = view;
    let scale = frame.scale();
    for (i, (_, block)) in doc.blocks.iter().enumerate() {
        let block_y0 = doc.tops[i];
        let block_y1 = doc
            .tops
            .get(i + 1)
            .copied()
            .unwrap_or(doc.height)
            .max(block_y0 + block.height);
        if block_y1 < slice_y0 || block_y0 > slice_y1 {
            continue;
        }
        let top = origin_y + block_y0;
        let at = |r: &Rect| Rect::new(left + r.x, top + r.y, r.w, r.h);

        for item in block.items() {
            let (y0, y1) = item.span_y();
            if block_y0 + y1 < slice_y0 - 2.0 || block_y0 + y0 > slice_y1 + 2.0 {
                continue;
            }
            match item.unwrapped() {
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
                                (left + x, top + baseline),
                                text,
                                &span.advances,
                                span.rtl,
                                *color,
                                clip,
                            );
                        } else if let Some(shaped) = span.shaped.as_ref()
                            && frame.paint_shaped_span(
                                *size,
                                (left + x, top + baseline),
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
                                left + x,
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
                            left + x,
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
                } => frame.rect_clipped(at(rect), *color, *radius, clip),
                Item::Corners { rect, color, radii } => {
                    frame.rect_corners(at(rect), *color, *radii, clip);
                }
                Item::Image { rect, path, .. } => {
                    if let Some(pic) = doc.pictures.get(path) {
                        let r = at(rect);
                        let pw = (r.w * scale).round().max(1.0) as u32;
                        let ph = (r.h * scale).round().max(1.0) as u32;
                        let px = pic.render(pw, ph);
                        frame.pixels((r.x, r.y), px.width, px.height, &px.rgba, clip);
                    }
                }
                Item::Check { rect, checked, .. } => {
                    draw_check(frame, p, at(rect), *checked, clip);
                }
                Item::Path {
                    strokes,
                    width,
                    color,
                    ..
                } => {
                    let moved: Vec<Stroke> = strokes
                        .iter()
                        .map(|&s| plinth_typeset::shift(s, left, top))
                        .collect();
                    frame.stroke(&moved, *width, *color, clip);
                }
                Item::Polygon { points, color, .. } => {
                    let moved: Vec<(f32, f32)> =
                        points.iter().map(|&(x, y)| (x + left, y + top)).collect();
                    frame.polygon(&moved, *color, clip);
                }
                Item::Link { .. }
                | Item::RemoteImage { .. }
                | Item::Control { .. }
                | Item::Spot { .. }
                | Item::Table { .. }
                | Item::Code { .. }
                | Item::Marker { .. } => {}
            }
        }
    }
}

fn draw_check(frame: &mut Frame<'_>, p: &Palette, r: Rect, checked: bool, clip: Rect) {
    let radius = p.checkbox_style.radius.min(r.w * 0.5);
    let (border, fill, check) = p.checkbox_colors;
    if checked {
        frame.rect_clipped(r, fill.unwrap_or(p.accent), radius, clip);
        let (x, y, w, h) = (r.x, r.y, r.w, r.h);
        let mark = [
            Stroke::Line(x + w * 0.26, y + h * 0.52, x + w * 0.43, y + h * 0.69),
            Stroke::Line(x + w * 0.43, y + h * 0.69, x + w * 0.75, y + h * 0.33),
        ];
        frame.stroke(&mark, 1.5, check.unwrap_or(p.text_on_accent), clip);
    } else {
        let stroke_c = border.unwrap_or(Color {
            a: 0.6,
            ..p.text_muted
        });
        frame.rect_clipped(r, stroke_c, radius, clip);
        frame.rect_clipped(
            r.inset(1.0, 1.0),
            p.editor_bg,
            (radius - 1.0).max(0.0),
            clip,
        );
    }
}
