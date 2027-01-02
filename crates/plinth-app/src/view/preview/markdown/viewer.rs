//! 全屏查看 Mermaid 图与图片灯箱的绘制。
//!
//! 覆盖编辑区（分栏时包括右侧的预览）并居中显示。Mermaid 在 1.0x 基准排版结果上等比缩放；图片灯箱
//! 覆盖半透明暗色遮罩，保留原图清晰像素或按目标尺寸现时缩放/光栅化。交互见
//! `app::preview::markdown::viewer`。

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use plinth_preview::image::Source;
use plinth_render::{Color, FontKind, Frame, Rect};

use crate::app::App;
use crate::app::preview::images::Raster;
use crate::app::preview::markdown::{
    DiagramLaid, DiagramTool, DiagramView, FOOTER_H, ImageLightbox, MAX_ZOOM, MIN_ZOOM, THUMB_GAP,
    THUMB_PAD_X, THUMB_PAD_Y, THUMB_RADIUS, THUMB_SIZE, THUMB_STRIP_H, ThumbState, VIEWER_INSET,
    VIEWER_MARGIN, ViewerContent, build_thumbnail_from_picture, build_thumbnail_from_pixels,
    image_stage, reveal_thumb_scroll, thumb_max_scroll,
};
use crate::icons;
use crate::theme::{BUTTON, Palette, RADIUS_ROW, ShadowLevel, VIEWER_GAP};
use crate::view::editor::Placed;
use crate::view::preview::{draw_zoom_group, zoom_group_rect};
use crate::view::{ButtonState, draw_shadow};
use crate::view::{center, draw_toolbar_button};
use plinth_typeset::{Colors, Cx, Env, Item, Memo};

/// 适应查看区域的倍数上限（Mermaid）。
///
/// 取自调参：只有几个节点的小图放大到 2 倍时字号约 28 逻辑像素，继续放大只增加视线移动的
/// 距离，不再提高可读性。
const FIT_MAX: f32 = 2.0;
/// 图片灯箱内部光栅/缩放缓存的单边物理像素上限。
const MAX_VIEWER_EDGE: u32 = 2048;
/// 透明图片灯箱底部的棋盘格边长（逻辑像素）。
const CHECKER: f32 = 8.0;

/// 返回全屏查看的查看区域：编辑区，分栏时包括右侧的预览。
fn view_area(app: &App) -> Rect {
    let l = app.layout;
    if l.split.w > 0.0 {
        Rect::new(
            l.editor.x,
            l.editor.y,
            l.split.right() - l.editor.x,
            l.editor.h,
        )
    } else {
        l.editor
    }
}

/// 绘制全屏查看器；不再显示该文档的预览（切换标签、切回源代码）时关闭。
pub(in crate::view) fn draw_diagram_view(app: &mut App, frame: &mut Frame<'_>) {
    let Some(view) = app.preview.markdown.diagram.as_ref() else {
        return;
    };
    let shown = app
        .editor
        .active()
        .is_some_and(|d| d.id == view.doc && (app.preview.markdown.area.w > 0.0 || d.shows_text()));
    if !shown {
        app.close_diagram_view();
        return;
    }
    let area = view_area(app);
    let p = &app.palette.clone();
    let base = app.markdown_base_size();
    let Some(mut view) = app.preview.markdown.diagram.take() else {
        return;
    };
    view.area = area;

    let mut pending_thumbs = None;
    let view = frame.within(area, |frame| {
        match &view.content {
            ViewerContent::Mermaid { .. } => {
                frame.rect(area, p.editor_bg);
                view = lay_out_mermaid(app, frame, view, base, area);
                if let ViewerContent::Mermaid {
                    laid: Some(laid), ..
                } = &view.content
                {
                    let (w, h) = laid.size;
                    let left = (area.x + (area.w - w) / 2.0 + view.pan.0).round();
                    let top = (area.y + (area.h - h) / 2.0 + view.pan.1).round();
                    super::decorations::draw_items(frame, &laid.items, (left, top), area, true);
                }
                draw_toolbar(app, frame, p, &mut view, area);
            }
            ViewerContent::Image(_) => {
                draw_image_content(app, frame, p, &mut view, area);
                draw_toolbar(app, frame, p, &mut view, area);
                draw_image_footer(app, frame, p, &mut view, area);
                let thumbs = draw_image_thumbnails(app, frame, p, &mut view, area);
                if !thumbs.0.is_empty() {
                    pending_thumbs = Some(thumbs);
                }
            }
        }
        view
    });

    app.preview.markdown.diagram = Some(view);
    if let Some((items, edge, radius_px)) = pending_thumbs {
        app.load_viewer_thumbnails(items, edge, radius_px);
    }
}

/// 在全屏遮罩中居中绘制图片灯箱的主体（含阴影、透明棋盘格和当前缩放像素）。
fn draw_image_content(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &Palette,
    view: &mut DiagramView,
    area: Rect,
) {
    let ViewerContent::Image(img) = &mut view.content else {
        return;
    };
    let stage = image_stage(area, img.gallery.len() > 1);
    let fit_w = (stage.w / img.natural.0.max(1.0)).min(1.0);
    let fit_h = (stage.h / img.natural.1.max(1.0)).min(1.0);
    view.fit = fit_w.min(fit_h);
    if let Some(anchor_v) = img.pending_focus_v.take()
        && stage.w > 1.0
        && stage.h > 1.0
        && img.natural.0 > 0.0
        && img.natural.1 > 0.0
    {
        if img.natural.1 * fit_w > stage.h + 1.0 {
            let s = fit_w;
            let h = (img.natural.1 * s).round().max(1.0);
            let max_pan_y = ((h - stage.h) * 0.5).max(0.0);
            let pan_y = ((0.5 - anchor_v) * h).clamp(-max_pan_y, max_pan_y);
            view.zoom = Some(s);
            view.pan = (0.0, pan_y);
        } else {
            view.zoom = None;
            view.pan = (0.0, 0.0);
        }
    }
    let s = view.zoom.unwrap_or(view.fit);
    let w = (img.natural.0 * s).round().max(1.0);
    let h = (img.natural.1 * s).round().max(1.0);
    let left = (stage.x + (stage.w - w) / 2.0 + view.pan.0).round();
    let top = (stage.y + (stage.h - h) / 2.0 + view.pan.1).round();
    let shown = Rect::new(left, top, w, h);
    img.shown_rect = shown;

    let scrim = Color {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: if p.dark { 0.82 } else { 0.72 },
    };
    // 载入后主图（或其下的棋盘格）会完全盖住底色，无需逐像素计算内部阴影。
    let covered = img.picture.as_ref().map(|_| frame.covered(shown, 0.0));
    if let Some(covered) = covered {
        frame.rect_except(area, scrim, 0.0, covered);
    } else {
        frame.rect(area, scrim);
    }
    let visible = shown.intersect(area);
    if visible.w > 0.0 && visible.h > 0.0 {
        draw_shadow(
            frame,
            p,
            shown,
            p.selection_radius,
            ShadowLevel::Media,
            covered,
        );
    }

    if img.picture.as_ref().is_some_and(|pic| pic.transparent) {
        let (base_c, over) = (p.selected_inactive, p.hover_fill());
        let mix = |b: f32, o: f32| b + (o - b) * over.a;
        let tinted = Color {
            r: mix(base_c.r, over.r),
            g: mix(base_c.g, over.g),
            b: mix(base_c.b, over.b),
            a: base_c.a,
        };
        frame.checker(shown, CHECKER, (tinted, base_c), area);
    }

    draw_lightbox_pixels(app, view.doc, frame, img, shown, area);
}

fn draw_lightbox_pixels(
    app: &mut App,
    id: plinth_editor::DocumentId,
    frame: &mut Frame<'_>,
    img: &mut ImageLightbox,
    shown: Rect,
    area: Rect,
) {
    let scale = frame.scale();
    let target = (
        (shown.w * scale).round().max(1.0) as u32,
        (shown.h * scale).round().max(1.0) as u32,
    );
    if let Some(pic) = img.picture.clone() {
        let placed = Placed::new(shown, scale, area);
        if let Source::Raster(px) = &pic.source {
            if pic.needs_detail(target) {
                let sharp = img.rendered.as_ref();
                placed.draw_region(frame, sharp, Some(px));
                if let Some((size, region)) = placed.missing_detail(&pic, sharp) {
                    app.render_picture(id, &pic, size, region, false);
                }
                return;
            }
            if target.0 >= px.width && target.1 >= px.height {
                frame.pixels_scaled(shown, px.width, px.height, &px.rgba, area);
                return;
            }
        }
        let size = match &pic.source {
            Source::Raster(_) => target,
            Source::Vector(_) => {
                let cap = (MAX_VIEWER_EDGE as f32 / target.0.max(target.1) as f32).min(1.0);
                let side = |s: u32| (s as f32 * cap).round().max(1.0) as u32;
                (side(target.0), side(target.1))
            }
        };
        if !img
            .rendered
            .as_ref()
            .is_some_and(|r| r.covers(size, [0, 0, size.0, size.1]))
        {
            img.rendered = Some(Raster {
                pixels: pic.render(size.0, size.1),
                size,
                origin: (0, 0),
            });
        }
        placed.draw_region(frame, img.rendered.as_ref(), None);
        return;
    }
    if let Some(fb) = &img.fallback {
        frame.pixels_scaled(shown, fb.width, fb.height, &fb.rgba, area);
    }
}

/// 在底部居中绘制图片名称、原始像素尺寸与（多图时）上一张/下一张切换按钮。
fn draw_image_footer(
    app: &App,
    frame: &mut Frame<'_>,
    p: &Palette,
    view: &mut DiagramView,
    area: Rect,
) {
    let (multi, label) = {
        let ViewerContent::Image(img) = &view.content else {
            return;
        };
        let Some(entry) = img.gallery.get(img.index) else {
            return;
        };
        let multi = img.gallery.len() > 1;
        let dims = if img.pixel_size.0 > 0 && img.pixel_size.1 > 0 {
            format!(" · {} × {}", img.pixel_size.0, img.pixel_size.1)
        } else {
            String::new()
        };
        let counter = if multi {
            format!("  ({} / {})", img.index + 1, img.gallery.len())
        } else {
            String::new()
        };
        (multi, format!("{}{dims}{counter}", entry.label))
    };
    let size = app.fonts.ui_small;
    let max_text_w = (area.w - 160.0).max(60.0);
    let label = crate::view::ellipsize(frame, &label, size, max_text_w);
    let text_w = frame.measure(FontKind::Ui, size, &label);
    let arrow_w = if multi { BUTTON } else { 0.0 };
    let text_pad = 10.0;
    let bar_w = text_w + (text_pad + arrow_w) * 2.0;
    let strip_h = if multi { THUMB_STRIP_H } else { 0.0 };
    let bar = Rect::new(
        (area.x + (area.w - bar_w) / 2.0).round(),
        (area.bottom() - strip_h - VIEWER_INSET - FOOTER_H).round(),
        bar_w,
        FOOTER_H,
    );
    if let ViewerContent::Image(img) = &mut view.content {
        img.footer_rect = bar;
    }
    frame.rect_clipped(bar, p.toolbar_bg(false), RADIUS_ROW, area);
    if multi {
        for (tool, x, direction) in [
            (DiagramTool::Prev, bar.x, icons::Direction::Left),
            (
                DiagramTool::Next,
                bar.right() - BUTTON,
                icons::Direction::Right,
            ),
        ] {
            let rect = Rect::new(x, bar.y, BUTTON, bar.h);
            draw_toolbar_button(
                frame,
                p,
                rect,
                area,
                ButtonState::hover(view.hover == Some(tool)),
            );
            icons::chevron(frame, center(rect), 8.0, direction, p.text_muted, area);
            view.buttons.push((rect, tool));
        }
    }

    let text_box = Rect::new(bar.x + arrow_w + text_pad, bar.y, text_w, bar.h);
    let baseline = crate::view::ui_baseline(app, text_box, size);
    frame.text(
        FontKind::Ui,
        size,
        text_box.x,
        baseline,
        &label,
        p.text,
        area,
    );
}

/// 在多图灯箱底部绘制横向缩略图条，并返回视口及邻近范围内需要后台生成缩略图的列表。
fn draw_image_thumbnails(
    app: &App,
    frame: &mut Frame<'_>,
    p: &Palette,
    view: &mut DiagramView,
    area: Rect,
) -> (Vec<(PathBuf, String)>, u32, f32) {
    let hover = view.hover;
    let ViewerContent::Image(img) = &mut view.content else {
        return (Vec::new(), 0, 0.0);
    };
    let count = img.gallery.len();
    if count <= 1 {
        img.strip_rect = Rect::default();
        return (Vec::new(), 0, 0.0);
    }

    let strip = Rect::new(
        area.x,
        (area.bottom() - THUMB_STRIP_H).round(),
        area.w,
        THUMB_STRIP_H,
    );
    img.strip_rect = strip;
    let scale = frame.scale();
    let edge = (THUMB_SIZE * scale).round().max(1.0) as u32;
    let radius_px = THUMB_RADIUS * scale;
    if img.thumb_edge != edge {
        img.thumbs.clear();
        img.thumb_edge = edge;
    }

    let shelf_bg = Color {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: if p.dark { 0.28 } else { 0.22 },
    };
    frame.rect_clipped(strip, shelf_bg, 0.0, area);
    frame.rect_clipped(
        Rect::new(strip.x, strip.y, strip.w, 1.0),
        Color {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.12,
        },
        0.0,
        area,
    );

    let track_x = strip.x + THUMB_PAD_X;
    let track_w = (strip.w - THUMB_PAD_X * 2.0).max(0.0);
    let strip_clip = Rect::new(track_x, strip.y, track_w, strip.h).intersect(area);
    if strip_clip.w <= 0.0 || strip_clip.h <= 0.0 {
        return (Vec::new(), edge, radius_px);
    }

    let max_scroll = thumb_max_scroll(count, strip.w);
    if img.thumb_reveal {
        img.thumb_scroll = reveal_thumb_scroll(img.index, count, strip.w, img.thumb_scroll, false);
        img.thumb_reveal = false;
    }
    img.thumb_scroll = img.thumb_scroll.clamp(0.0, max_scroll);

    let total_w = count as f32 * THUMB_SIZE + count.saturating_sub(1) as f32 * THUMB_GAP;
    let start_x = if max_scroll <= 0.0 {
        (track_x + (track_w - total_w) * 0.5).round()
    } else {
        (track_x - img.thumb_scroll).round()
    };

    let stride = THUMB_SIZE + THUMB_GAP;
    let vis_start = (((strip_clip.x - start_x) / stride).floor().max(0.0) as usize).min(count - 1);
    let vis_end =
        (((strip_clip.right() - start_x) / stride).ceil().max(0.0) as usize).min(count - 1);
    let pref_start = vis_start.saturating_sub(3);
    let pref_end = (vis_end + 3).min(count - 1);

    let mut missing: Vec<(usize, PathBuf, String)> = Vec::new();
    for i in pref_start..=pref_end {
        let entry = &img.gallery[i];
        if img.thumbs.contains_key(&entry.path) {
            continue;
        }
        if let Some((_, _, _, picture, fallback)) =
            app.preview.markdown.images.snapshot_for_viewer(&entry.path)
        {
            if let Some(pic) = picture {
                let thumb = Arc::new(build_thumbnail_from_picture(&pic, edge, radius_px));
                img.thumbs
                    .insert(entry.path.clone(), ThumbState::Ready(thumb));
                continue;
            }
            if let Some(fb) = fallback
                && fb.width.min(fb.height) >= (edge / 2).max(1)
            {
                let thumb = Arc::new(build_thumbnail_from_pixels(&fb, edge, radius_px));
                img.thumbs
                    .insert(entry.path.clone(), ThumbState::Ready(thumb));
                continue;
            }
        }
        missing.push((i.abs_diff(img.index), entry.path.clone(), entry.url.clone()));
    }
    missing.sort_by_key(|(dist, _, _)| *dist);
    let pending: Vec<(PathBuf, String)> = missing
        .into_iter()
        .map(|(_, path, url)| (path, url))
        .collect();

    let item_y = (strip.y + THUMB_PAD_Y).round();
    for i in vis_start..=vis_end {
        let item_x = (start_x + i as f32 * stride).round();
        let rect = Rect::new(item_x, item_y, THUMB_SIZE, THUMB_SIZE);
        let hit = rect.intersect(strip_clip);
        if hit.w <= 0.0 || hit.h <= 0.0 {
            continue;
        }
        let selected = i == img.index;
        let hovered = hover == Some(DiagramTool::Thumb(i));
        let opacity = if selected {
            1.0
        } else if hovered {
            0.94
        } else {
            0.78
        };
        let state = img.thumbs.get(&img.gallery[i].path).cloned();
        frame.with_opacity(opacity, |frame| {
            match state {
                Some(ThumbState::Ready(px)) => {
                    frame.rect_clipped(
                        rect.inset(0.5, 0.5),
                        p.editor_bg,
                        (THUMB_RADIUS - 0.5).max(0.0),
                        strip_clip,
                    );
                    if px.width == edge
                        && px.height == edge
                        && (rect.w * scale).round() as u32 == edge
                    {
                        frame.pixels((rect.x, rect.y), px.width, px.height, &px.rgba, strip_clip);
                    } else {
                        frame.pixels_scaled(rect, px.width, px.height, &px.rgba, strip_clip);
                    }
                }
                _ => {
                    frame.rect_clipped(
                        rect,
                        Color {
                            r: 1.0,
                            g: 1.0,
                            b: 1.0,
                            a: 0.10,
                        },
                        THUMB_RADIUS,
                        strip_clip,
                    );
                }
            }
            if selected {
                let outline = icons::rounded_outline(
                    rect.x + 1.0,
                    rect.y + 1.0,
                    rect.w - 2.0,
                    rect.h - 2.0,
                    (THUMB_RADIUS - 1.0).max(0.0),
                );
                frame.stroke(&outline, 2.0, p.accent, strip_clip);
            } else {
                let outline = icons::rounded_outline(
                    rect.x + 0.5,
                    rect.y + 0.5,
                    rect.w - 1.0,
                    rect.h - 1.0,
                    (THUMB_RADIUS - 0.5).max(0.0),
                );
                let border = Color {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: if hovered { 0.45 } else { 0.20 },
                };
                frame.stroke(&outline, 1.0, border, strip_clip);
            }
        });
        view.buttons.push((hit, DiagramTool::Thumb(i)));
    }

    (pending, edge, radius_px)
}

/// 计算适应查看区域的倍数，并在 1.0x 基准排版结果上等比缩放 Mermaid 图：缩放时不再重新断行，
/// 消除文字折行闪烁与布局跳动。
fn lay_out_mermaid(
    app: &App,
    frame: &mut Frame<'_>,
    mut view: DiagramView,
    base: f32,
    area: Rect,
) -> DiagramView {
    let ViewerContent::Mermaid { source, laid } = &mut view.content else {
        return view;
    };
    let p = &app.palette;
    let room = (
        (area.w - VIEWER_MARGIN * 2.0).max(1.0),
        (area.h - VIEWER_MARGIN * 2.0).max(1.0),
    );
    let fit_of = |(w, h): (f32, f32)| (room.0 / w.max(1.0)).min(room.1 / h.max(1.0));
    let base_key = (base, p.text, p.editor_bg);
    let cache_valid = laid
        .as_ref()
        .is_some_and(|c| c.base_key == base_key && c.room == room);
    if !cache_valid {
        // 两种折行各排版一次，取适应倍数较大的一种；直接复用胜出的 1.0x 结果作为缩放基准。
        let mut build = |narrow| lay_diagram(app, frame, source, 1.0, narrow, base);
        let Some(wide) = build(false) else {
            // 源码无法解析时不绘制图，仍绘制工具栏，以便关闭全屏查看。
            *laid = None;
            return view;
        };
        let chosen = match build(true) {
            Some(narrowed) if fit_of((narrowed.1, narrowed.2)) > fit_of((wide.1, wide.2)) => {
                narrowed
            }
            _ => wide,
        };
        let natural = (chosen.1, chosen.2);
        let fit = fit_of(natural).clamp(MIN_ZOOM, FIT_MAX.min(MAX_ZOOM));
        let scale = view.zoom.unwrap_or(fit);
        let base_items: Arc<[Item]> = chosen.0.into();
        let items = if (scale - 1.0).abs() > 1e-6 {
            base_items.iter().map(|it| it.scaled(scale)).collect()
        } else {
            base_items.to_vec()
        };
        view.fit = fit;
        *laid = Some(DiagramLaid {
            base_key,
            base_items,
            items,
            applied_zoom: scale,
            size: (natural.0 * scale, natural.1 * scale),
            natural,
            room,
        });
        return view;
    }
    if let Some(cached) = laid.as_mut() {
        view.fit = fit_of(cached.natural).clamp(MIN_ZOOM, FIT_MAX.min(MAX_ZOOM));
        let scale = view.zoom.unwrap_or(view.fit);
        if (cached.applied_zoom - scale).abs() > 1e-6 {
            cached.items = if (scale - 1.0).abs() > 1e-6 {
                cached
                    .base_items
                    .iter()
                    .map(|it| it.scaled(scale))
                    .collect()
            } else {
                cached.base_items.to_vec()
            };
            cached.applied_zoom = scale;
            cached.size = (cached.natural.0 * scale, cached.natural.1 * scale);
        }
    }
    view
}

/// 按正文字号 `base` 的 `zoom` 倍排版一张图（`narrow` 见 `Cx::diagram_alone`），返回各项和
/// 宽高；无法识别或不支持绘制时返回 `None`。
///
/// 使用独立的排版缓存：缩放时每个倍数都要重新排版，这些结果对正文的排版没有复用价值。
fn lay_diagram(
    app: &App,
    frame: &mut Frame<'_>,
    source: &str,
    zoom: f32,
    narrow: bool,
    base: f32,
) -> Option<(Vec<Item>, f32, f32)> {
    with_isolated_typesetter(app, &mut frame.measurer(), base, |cx, env| {
        cx.diagram_alone(source, zoom, narrow, env)
    })
}

/// 设置中的示例与独立图表都不需要活动文档、外部图片或编辑器的排版缓存。
pub(in crate::view) fn with_isolated_typesetter<R>(
    app: &App,
    fonts: &mut plinth_render::FontMeasurer<'_>,
    base: f32,
    layout: impl FnOnce(&mut Cx<'_, '_>, Env) -> R,
) -> R {
    let p = &app.palette;
    let images = HashMap::new();
    let toggled = HashSet::new();
    let mut memo = Memo::default();
    let token = |kind| p.token(kind);
    let token_style = |kind| p.token_style(kind);
    let mut cx = Cx {
        fonts,
        base,
        line_height: app.markdown_line_height(),
        paragraph_gap: app.markdown_paragraph_gap(),
        first_line_indent: 0.0,
        letter_spacing: 0.0,
        body_weight: None,
        text_direction: plinth_typeset::TextDirection::Auto,
        token: &token,
        token_style: Some(&token_style),
        surface: p.editor_bg,
        accent: p.accent,
        colors: Colors::from_theme(app.theme_variant()),
        style: &app.theme_variant().style,
        dark: p.dark,
        images: &images,
        image_path: &|_| None,
        missing_image: None,
        wanted: Vec::new(),
        memo: &mut memo,
        toggled: &toggled,
        text: String::new(),
        chars: 0,
        raw: None,
        drawer: None,
        in_property_panel: false,
        cell: None,
        preedit: false,
        line_numbers: false,
        code_tab_width: app.editor.active_tab_width(),
        tall: f32::INFINITY,
        horizontal_scroll: false,
        repeat: 0,
        table_widths: None,
        base_embeds: None,
        toggles: HashMap::new(),
        mermaid_toggle_override: None,
    };
    let env = Env {
        color: cx.colors.text,
        depth: 0,
        strike: false,
        allow_first_line_indent: false,
        in_list: false,
    };
    layout(&mut cx, env)
}

/// 绘制右上角的工具栏：缩小、当前倍数（点击后恢复适应倍数）、放大、关闭；按钮位置记入
/// `view.buttons`。
fn draw_toolbar(app: &App, frame: &mut Frame<'_>, p: &Palette, view: &mut DiagramView, area: Rect) {
    let close = Rect::new(
        (area.right() - VIEWER_INSET - BUTTON).round(),
        (area.y + VIEWER_INSET).round(),
        BUTTON,
        BUTTON,
    );
    let group = zoom_group_rect(frame, app.fonts.ui_small, close.x - VIEWER_GAP, close.y);
    let tools = [DiagramTool::ZoomOut, DiagramTool::Fit, DiagramTool::ZoomIn];
    let buttons = draw_zoom_group(
        app,
        frame,
        group,
        area,
        view.scale(),
        view.zoom_limits(),
        tools.map(|tool| view.hover == Some(tool)),
    );
    let hovered = view.hover == Some(DiagramTool::Close);
    frame.rect_clipped(close, p.toolbar_bg(hovered), RADIUS_ROW, area);
    icons::close(frame, center(close), 9.0, p.text_muted, area);
    view.buttons.clear();
    view.buttons.extend(buttons.into_iter().zip(tools));
    view.buttons.push((close, DiagramTool::Close));
}

pub(in crate::view) fn draw_standalone_mermaid(app: &mut App, frame: &mut Frame<'_>, area: Rect) {
    let Some(doc) = app.editor.active() else {
        return;
    };
    let id = doc.id;
    let revision = doc.revision;
    let previous = app.preview.markdown.standalone_diagram.take();
    let view = match previous {
        Some((shown, cached, view)) if shown == id && cached == revision => view,
        _ => {
            let Some(source) = doc.text().rope().map(ToString::to_string) else {
                return;
            };
            DiagramView::mermaid(id, source.into())
        }
    };
    crate::view::preview::background(app, frame, area);
    let view = lay_out_mermaid(app, frame, view, app.markdown_base_size(), area);
    if let ViewerContent::Mermaid {
        laid: Some(laid), ..
    } = &view.content
    {
        let (w, h) = laid.size;
        let left = (area.x + (area.w - w) / 2.0).round();
        let top = (area.y + (area.h - h) / 2.0).round();
        super::decorations::draw_items(frame, &laid.items, (left, top), area, true);
    } else {
        let label = match &view.content {
            ViewerContent::Mermaid { source, .. } => plinth_typeset::mermaid_error_message(source)
                .unwrap_or_else(|| plinth_i18n::t!("preview-mermaid-unsupported").to_owned()),
            _ => plinth_i18n::t!("preview-mermaid-unsupported").to_owned(),
        };
        let message = Rect::new(area.x + 16.0, area.y + 12.0, (area.w - 32.0).max(0.0), 24.0);
        crate::view::ui_text(
            frame,
            app,
            message.x,
            message,
            &label,
            app.palette.text_muted,
            area,
        );
    }
    app.preview.markdown.standalone_diagram = Some((id, revision, view));
}
