//! 全屏查看 Mermaid 图与图片灯箱的绘制。
//!
//! 覆盖编辑区（分栏时包括右侧的预览）并居中显示。Mermaid 每个缩放倍数都重新排版；图片灯箱
//! 覆盖半透明暗色遮罩，保留原图清晰像素或按目标尺寸现时缩放/光栅化。交互见
//! `app::preview::markdown::viewer`。

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use plinth_preview::image::Source;
use plinth_render::{Color, FontKind, Frame, Rect, Stroke};

use crate::app::App;
use crate::app::preview::markdown::{
    DiagramLaid, DiagramTool, DiagramView, IMAGE_MAX_ZOOM, IMAGE_MIN_ZOOM, ImageLightbox, MAX_ZOOM,
    MIN_ZOOM, THUMB_GAP, THUMB_PAD_X, THUMB_PAD_Y, THUMB_RADIUS, THUMB_SIZE, THUMB_STRIP_H,
    ThumbState, ViewerContent, build_thumbnail_from_picture, build_thumbnail_from_pixels,
    image_stage, reveal_thumb_scroll, thumb_max_scroll,
};
use crate::icons;
use crate::theme::{Palette, RADIUS_POPUP};
use plinth_typeset::{Colors, Cx, Env, Item, Memo};

/// 工具栏按钮的边长（逻辑像素），与预览中代码块的复制按钮相同。
const BUTTON: f32 = 28.0;
/// 工具栏中显示倍数的按钮的宽度（逻辑像素）：界面小字号下可容纳最宽的「800%」。
const PERCENT: f32 = 52.0;
/// 工具栏与查看区域右边、上边的距离（逻辑像素）。
const INSET: f32 = 12.0;
/// 工具栏按钮与工具栏边缘、按钮与分隔线之间的间距（逻辑像素）。
const PAD: f32 = 4.0;
/// 适应查看区域时图四周至少留出的空白（逻辑像素）：等于工具栏底边到查看区域上边的距离，
/// 图按适应倍数居中显示时不被工具栏遮住。
const MARGIN: f32 = INSET + BUTTON + PAD * 2.0;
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
    let shown =
        app.preview.markdown.area.w > 0.0 && app.editor.active().is_some_and(|d| d.id == view.doc);
    if !shown {
        app.close_diagram_view();
        return;
    }
    let area = view_area(app);
    let p = &{ app.palette };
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
                    draw_items(frame, &laid.items, (left, top), area);
                }
                draw_toolbar(app, frame, p, &mut view, area);
            }
            ViewerContent::Image(_) => {
                let scrim = Color {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: if p.dark { 0.82 } else { 0.72 },
                };
                frame.rect(area, scrim);
                draw_image_content(frame, p, &mut view, area);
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
fn draw_image_content(frame: &mut Frame<'_>, p: &Palette, view: &mut DiagramView, area: Rect) {
    let ViewerContent::Image(img) = &mut view.content else {
        return;
    };
    let stage = image_stage(area, img.gallery.len() > 1);
    view.fit = (stage.w / img.natural.0.max(1.0))
        .min(stage.h / img.natural.1.max(1.0))
        .min(1.0)
        .clamp(IMAGE_MIN_ZOOM, IMAGE_MAX_ZOOM);
    let s = view.zoom.unwrap_or(view.fit);
    let w = (img.natural.0 * s).round().max(1.0);
    let h = (img.natural.1 * s).round().max(1.0);
    let left = (stage.x + (stage.w - w) / 2.0 + view.pan.0).round();
    let top = (stage.y + (stage.h - h) / 2.0 + view.pan.1).round();
    let shown = Rect::new(left, top, w, h);
    img.shown_rect = shown;

    let visible = shown.intersect(area);
    if visible.w > 0.0 && visible.h > 0.0 {
        frame.shadow(shown, 4.0, 20.0, 6.0, p.shadow, None);
    }

    if img.picture.as_ref().is_some_and(|pic| pic.transparent) {
        let (base_c, over) = (p.selected_inactive, p.hover);
        let mix = |b: f32, o: f32| b + (o - b) * over.a;
        let tinted = Color {
            r: mix(base_c.r, over.r),
            g: mix(base_c.g, over.g),
            b: mix(base_c.b, over.b),
            a: base_c.a,
        };
        frame.checker(shown, CHECKER, (tinted, base_c), area);
    }

    draw_lightbox_pixels(frame, img, shown, area);
}

fn draw_lightbox_pixels(frame: &mut Frame<'_>, img: &mut ImageLightbox, shown: Rect, area: Rect) {
    let scale = frame.scale();
    let target = (
        (shown.w * scale).round().max(1.0) as u32,
        (shown.h * scale).round().max(1.0) as u32,
    );
    if let Some(pic) = img.picture.clone() {
        if let Source::Raster(px) = &pic.source
            && target.0 >= px.width
            && target.1 >= px.height
        {
            if (px.width, px.height) == target {
                frame.pixels((shown.x, shown.y), px.width, px.height, &px.rgba, area);
            } else {
                frame.pixels_scaled(shown, px.width, px.height, &px.rgba, area);
            }
            return;
        }
        let cap = (MAX_VIEWER_EDGE as f32 / target.0.max(target.1).max(1) as f32).min(1.0);
        let rw = (target.0 as f32 * cap).round().max(1.0) as u32;
        let rh = (target.1 as f32 * cap).round().max(1.0) as u32;
        if img
            .rendered
            .as_ref()
            .is_none_or(|(w, h, _)| *w != rw || *h != rh)
        {
            let pixels = Arc::new(pic.render(rw, rh));
            img.rendered = Some((rw, rh, pixels));
        }
        if let Some((_, _, px)) = &img.rendered {
            if (px.width, px.height) == target {
                frame.pixels((shown.x, shown.y), px.width, px.height, &px.rgba, area);
            } else {
                frame.pixels_scaled(shown, px.width, px.height, &px.rgba, area);
            }
        }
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
    let arrow_w = if multi { 26.0 } else { 0.0 };
    let text_pad = 10.0;
    let inner_w = text_w + text_pad * 2.0 + if multi { arrow_w * 2.0 } else { 0.0 };
    let bar_h = 30.0;
    let bar_w = inner_w + PAD * 2.0;
    let strip_h = if multi { THUMB_STRIP_H } else { 0.0 };
    let bar = Rect::new(
        (area.x + (area.w - bar_w) / 2.0).round(),
        (area.bottom() - strip_h - INSET - bar_h).round(),
        bar_w,
        bar_h,
    );
    if let ViewerContent::Image(img) = &mut view.content {
        img.footer_rect = bar;
    }
    crate::view::preview::draw_floating_bar(frame, p, bar, area);

    let mut x = bar.x + PAD;
    if multi {
        let prev = Rect::new(x, bar.y + PAD, arrow_w, bar_h - PAD * 2.0);
        if view.hover == Some(DiagramTool::Prev) {
            frame.rect_clipped(prev, p.hover, RADIUS_POPUP - PAD, area);
        }
        let c = (prev.x + prev.w / 2.0, prev.y + prev.h / 2.0);
        icons::chevron(frame, c, 8.0, icons::Direction::Left, p.text_muted, area);
        view.buttons.push((prev, DiagramTool::Prev));
        x += arrow_w;
    }

    let text_box = Rect::new(x + text_pad, bar.y, text_w, bar.h);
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
    x += text_w + text_pad * 2.0;

    if multi {
        let next = Rect::new(x, bar.y + PAD, arrow_w, bar_h - PAD * 2.0);
        if view.hover == Some(DiagramTool::Next) {
            frame.rect_clipped(next, p.hover, RADIUS_POPUP - PAD, area);
        }
        let c = (next.x + next.w / 2.0, next.y + next.h / 2.0);
        icons::chevron(frame, c, 8.0, icons::Direction::Right, p.text_muted, area);
        view.buttons.push((next, DiagramTool::Next));
    }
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

/// 计算适应查看区域的倍数，并按当前倍数排版 Mermaid 图；倍数、字号、配色和查看区域都未改变时
/// 沿用上次的结果。
fn lay_out_mermaid(
    app: &mut App,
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
        (area.w - MARGIN * 2.0).max(1.0),
        (area.h - MARGIN * 2.0).max(1.0),
    );
    let fit_of = |(w, h): (f32, f32)| (room.0 / w.max(1.0)).min(room.1 / h.max(1.0));
    let (natural, narrow) = match laid {
        Some(laid)
            if laid.key.1 == base
                && laid.key.2 == p.text
                && laid.key.3 == p.editor_bg
                && laid.room == room =>
        {
            (laid.natural, laid.narrow)
        }
        _ => {
            // 两种折行各排版一次，取适应倍数较大的一种：较宽的图折窄后可以按更大的字号显示。
            let mut size =
                |narrow| lay_diagram(app, frame, source, 1.0, narrow, base).map(|(_, w, h)| (w, h));
            let Some(wide) = size(false) else {
                // 源码无法解析时不绘制图，仍绘制工具栏，以便关闭全屏查看。
                *laid = None;
                return view;
            };
            match size(true) {
                Some(narrowed) if fit_of(narrowed) > fit_of(wide) => (narrowed, true),
                _ => (wide, false),
            }
        }
    };
    view.fit = fit_of(natural).clamp(MIN_ZOOM, FIT_MAX.min(MAX_ZOOM));
    let key = (view.zoom.unwrap_or(view.fit), base, p.text, p.editor_bg);
    let need_relayout = laid
        .as_ref()
        .is_none_or(|laid| laid.key != key || laid.room != room);
    if need_relayout {
        let next =
            lay_diagram(app, frame, source, key.0, narrow, base).map(|(items, w, h)| DiagramLaid {
                key,
                narrow,
                items,
                size: (w, h),
                natural,
                room,
            });
        if let ViewerContent::Mermaid { laid, .. } = &mut view.content {
            *laid = next;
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
    let p = &app.palette;
    let images = HashMap::new();
    let toggled = HashSet::new();
    let mut memo = Memo::default();
    let token = |kind| p.token(kind);
    let mut cx = Cx {
        frame,
        base,
        line_height: app.markdown_line_height(),
        paragraph_gap: app.markdown_paragraph_gap(),
        letter_spacing: 0.0,
        token: &token,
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
        cell: None,
        preedit: false,
        line_numbers: false,
        tall: f32::INFINITY,
        horizontal_scroll: false,
        repeat: 0,
        table_widths: None,
        base_embeds: None,
        toggles: HashMap::new(),
    };
    let env = Env {
        color: cx.colors.text,
        depth: 0,
        strike: false,
    };
    cx.diagram_alone(source, zoom, narrow, env)
}

/// 以 `(left, top)`（窗口坐标）为图的左上角绘制各项，跳过与 `clip` 不相交的项。
pub(in crate::view) fn draw_items(
    frame: &mut Frame<'_>,
    items: &[Item],
    (left, top): (f32, f32),
    clip: Rect,
) {
    for item in items {
        let (y0, y1) = item.span_y();
        if top + y1 < clip.y || top + y0 > clip.bottom() {
            continue;
        }
        match item {
            Item::Text {
                x,
                baseline,
                text,
                font,
                faux,
                size,
                color,
                ..
            } => {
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
            Item::Fill {
                rect,
                color,
                radius,
            } => {
                let r = Rect::new(left + rect.x, top + rect.y, rect.w, rect.h);
                frame.rect_clipped(r, *color, *radius, clip);
            }
            Item::Corners { rect, color, radii } => {
                let r = Rect::new(left + rect.x, top + rect.y, rect.w, rect.h);
                frame.rect_corners(r, *color, *radii, clip);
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
            _ => {}
        }
    }
}

/// 绘制右上角的工具栏：缩小、当前倍数（点击后恢复适应倍数）、放大、关闭；按钮位置记入
/// `view.buttons`。
fn draw_toolbar(app: &App, frame: &mut Frame<'_>, p: &Palette, view: &mut DiagramView, area: Rect) {
    let tools = [
        (DiagramTool::ZoomOut, BUTTON),
        (DiagramTool::Fit, PERCENT),
        (DiagramTool::ZoomIn, BUTTON),
        (DiagramTool::Close, BUTTON),
    ];
    // 关闭按钮与缩放按钮之间以竖线分隔。
    let gap = PAD * 2.0 + 1.0;
    let inner: f32 = tools.iter().map(|&(_, w)| w).sum::<f32>() + gap;
    let bar = Rect::new(
        area.right() - INSET - inner - PAD * 2.0,
        area.y + INSET,
        inner + PAD * 2.0,
        BUTTON + PAD * 2.0,
    );
    crate::view::preview::draw_floating_bar(frame, p, bar, area);

    view.buttons.clear();
    let mut x = bar.x + PAD;
    for (tool, w) in tools {
        if tool == DiagramTool::Close {
            let line = Rect::new(x + PAD, bar.y + PAD * 2.0, 1.0, bar.h - PAD * 4.0);
            frame.rect_clipped(line, p.separator, 0.0, area);
            x += gap;
        }
        let r = Rect::new(x, bar.y + PAD, w, BUTTON);
        if view.hover == Some(tool) {
            frame.rect_clipped(r, p.hover, RADIUS_POPUP - PAD, area);
        }
        let center = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        let color = p.text_muted;
        match tool {
            DiagramTool::ZoomOut => icons::minus(frame, center, 10.0, color, area),
            DiagramTool::ZoomIn => icons::plus(frame, center, 10.0, color, area),
            DiagramTool::Close => icons::close(frame, center, 9.0, color, area),
            DiagramTool::Fit => {
                let size = app.fonts.ui_small;
                let label = format!("{:.0}%", view.scale() * 100.0);
                let tw = frame.measure(FontKind::Ui, size, &label);
                let baseline = crate::view::ui_baseline(app, r, size);
                frame.text(
                    FontKind::Ui,
                    size,
                    (center.0 - tw / 2.0).round(),
                    baseline,
                    &label,
                    p.text,
                    area,
                );
            }
            DiagramTool::Prev | DiagramTool::Next | DiagramTool::Thumb(_) => {}
        }
        view.buttons.push((r, tool));
        x += w;
    }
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
    frame.rect(area, app.palette.editor_bg);
    let view = lay_out_mermaid(app, frame, view, app.markdown_base_size(), area);
    if let ViewerContent::Mermaid {
        laid: Some(laid), ..
    } = &view.content
    {
        let (w, h) = laid.size;
        let left = (area.x + (area.w - w) / 2.0).round();
        let top = (area.y + (area.h - h) / 2.0).round();
        draw_items(frame, &laid.items, (left, top), area);
    } else {
        let label = plinth_i18n::t!("preview-mermaid-unsupported");
        let message = Rect::new(area.x + 16.0, area.y + 12.0, (area.w - 32.0).max(0.0), 24.0);
        crate::view::ui_text(
            frame,
            app,
            message.x,
            message,
            label,
            app.palette.text_muted,
            area,
        );
    }
    app.preview.markdown.standalone_diagram = Some((id, revision, view));
}
