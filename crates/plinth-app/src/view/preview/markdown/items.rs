//! Markdown 预览可见顶层块与各 `Item`（文字、控件、链接、勾选框、图形、表格、代码块）的绘制与命中收集。

use std::path::{Path, PathBuf};

use plinth_preview::markdown::properties::control::{NestedAction, PropertyControl, RowAction};
use plinth_preview::note_links::LinkTarget;
use plinth_render::{Color, Faux, FontKind, Frame, Rect, Stroke};
use plinth_richtext::{ByteOffset, overlay::ControlHandle};
use plinth_typeset::{Item, PreviewAction, Span};

use crate::app::hits::{Hits, MarkdownHit};
use crate::app::preview::markdown::resize::ImageAt;
use crate::app::preview::markdown::{BlockMotion, ImageTarget, MarkdownPreview};
use crate::theme::Palette;
use crate::view::editor::Placed;

use super::decorations::{draw_decoration_gaps, draw_mark_overlay, draw_plain};
use super::selection;
use crate::app::preview::markdown::laid::*;

#[derive(Clone, Copy)]
pub(super) struct TableBarEntry {
    pub(super) block: usize,
    pub(super) scroller: usize,
    pub(super) vis_strip: Rect,
    pub(super) strip: Rect,
    pub(super) track: Rect,
    pub(super) off: f32,
    pub(super) max: f32,
    pub(super) content_left: f32,
}
pub(super) type WantedImage = (PathBuf, ImageTarget);

/// 正文和拖动浮层都从同一份缓存取图。只有正文收集缺失区域并提交后台任务。
pub(super) fn draw_cached_image(
    frame: &mut Frame<'_>,
    md: &MarkdownPreview,
    path: &Path,
    rect: Rect,
    clip: Rect,
    paint: bool,
) -> (bool, Option<ImageTarget>) {
    let placed = Placed::new(rect, frame.scale(), clip);
    let size = placed.size;
    if !ImageTarget::needs_region(size) {
        let cached = md.images.pixels_for(path, size);
        let missing = cached.is_none().then(|| ImageTarget::whole(size));
        let Some(px) = cached else {
            if let Some(px) = md.images.preview_pixels(path) {
                if paint {
                    frame.pixels_scaled(rect, px.width, px.height, &px.rgba, clip);
                }
                return (true, missing);
            }
            return (false, missing);
        };
        if paint {
            frame.pixels((rect.x, rect.y), px.width, px.height, &px.rgba, clip);
        }
        return (true, missing);
    }
    let Some(seen) = placed.seen() else {
        return (false, None);
    };
    let (regions, base) = md.images.regions_for(path);
    let base = base.or_else(|| md.images.preview_pixels(path));
    let sharp = regions.iter().find(|r| r.covers(size, seen));
    let missing = sharp.is_none().then(|| ImageTarget {
        size,
        region: Some(placed.padded(seen)),
    });
    if paint {
        placed.draw_region(frame, sharp.or_else(|| regions.first()), base);
    }
    (!regions.is_empty() || base.is_some(), missing)
}

pub(super) struct BlockDrawCtx<'a> {
    pub(super) palette: &'a Palette,
    pub(super) laid: &'a Laid,
    pub(super) md: &'a MarkdownPreview,
    pub(super) rope: Option<&'a ropey::Rope>,
    pub(super) motion: Option<&'a BlockMotion>,
    pub(super) drag_paint: Option<&'a super::block_handles::DragPaintPlan>,
    pub(super) table_drag_paint: Option<&'a super::table_drag::TableDragPaintPlan>,
    pub(super) search: Option<(&'a plinth_editor::Search, Option<(usize, usize)>)>,
    pub(super) selection: Option<(usize, usize)>,
    pub(super) live_selection: Option<(usize, usize)>,
    pub(super) selection_color: Color,
    pub(super) focused: Option<usize>,
    pub(super) focus_sentence: Option<std::ops::Range<usize>>,
    pub(super) focus_active: bool,
    pub(super) live: bool,
    pub(super) key_width: f32,
    pub(super) left: f32,
    pub(super) origin_y: f32,
    pub(super) area: Rect,
    pub(super) mouse: (f32, f32),
    pub(super) editing_yaml: bool,
    pub(super) property_hover: bool,
    pub(super) active_property: Option<usize>,
    pub(super) wikilink_hover: Option<(Color, f32)>,
}

pub(super) struct DrawnBlocks {
    pub(super) wanted: Vec<WantedImage>,
    pub(super) images: Vec<PathBuf>,
    pub(super) bars: Vec<TableBarEntry>,
}

fn is_toc_block(md: &MarkdownPreview, block_idx: usize) -> bool {
    md.session.parsed.as_ref().is_some_and(|parsed| {
        parsed.has_toc
            && matches!(
                parsed.blocks.get(block_idx),
                Some(plinth_preview::markdown::Block::List(None, items))
                    if items.first().is_some_and(|it| matches!(
                        it.blocks.first(),
                        Some(plinth_preview::markdown::Block::Paragraph(inline))
                            if inline.map.is_empty() && !inline.links.is_empty()
                    ))
            )
    })
}

pub(super) fn draw_blocks(
    frame: &mut Frame<'_>,
    ctx: &BlockDrawCtx<'_>,
    hits: &mut Hits,
    mut guides: Option<&mut super::guides::Guides>,
) -> DrawnBlocks {
    let p = ctx.palette;
    let laid = ctx.laid;
    let md = ctx.md;
    let motion = ctx.motion;
    let area = ctx.area;
    let left = ctx.left;
    let origin_y = ctx.origin_y;
    let mouse = ctx.mouse;

    let mut wanted = Vec::new();
    let mut images = Vec::new();
    let mut shown = Vec::new();
    let mut bars = Vec::new();
    let damage = frame.damage_rect();
    let first = if ctx.drag_paint.is_some() {
        0
    } else {
        laid.first_visible_block(origin_y, area.y)
    };

    if let Some(range) = ctx
        .live_selection
        .filter(|_| motion.is_none_or(|m| !m.moving()))
    {
        selection::draw_gaps(
            frame,
            laid,
            left,
            origin_y,
            area,
            range,
            ctx.selection_color,
        );
    }
    if !md.session.decorations.is_empty() && motion.is_none_or(|m| !m.moving()) {
        draw_decoration_gaps(frame, laid, &md.session.decorations, left, origin_y, area);
    }

    for (i, block_top, block) in laid.iter_blocks().skip(first) {
        if laid.is_block_hidden(i) {
            continue;
        }
        let opacity = if ctx.focus_active {
            if ctx.focused == Some(i) {
                1.0
            } else {
                p.focus_dim
            }
        } else {
            1.0
        };
        let offset = |i: usize| motion.map_or(0.0, |m| m.offset(i));
        let top = origin_y + block_top + offset(i);
        let drag_units: Vec<&super::block_handles::DragUnitPaint> = ctx
            .drag_paint
            .map(|dp| dp.units_for_block(i).collect())
            .unwrap_or_default();
        if drag_units.len() == 1 && drag_units[0].top_block && drag_units[0].hidden {
            continue;
        }
        let drag_reach = ctx.drag_paint.map_or(0.0, |dp| dp.max_abs_dy(i));
        if top - drag_reach > area.bottom() {
            break;
        }
        if top + block.height + drag_reach < area.y {
            continue;
        }
        let whole = area;
        // 滑动过程中每块只绘制到下一块（同样在滑动）的上边缘：变高的块逐渐显露，
        // 变矮的块不与下方滑上来的块重叠。
        let area = match motion {
            Some(m) if m.moving() => {
                let next = laid
                    .tops()
                    .get(i + 1)
                    .map_or(f32::INFINITY, |t| origin_y + t + offset(i + 1));
                let (y0, y1) = (top.max(area.y), next.min(area.bottom()));
                Rect::new(area.x, y0, area.w, (y1 - y0).max(0.0))
            }
            _ => area,
        };
        let mut guide = guides
            .as_deref_mut()
            .and_then(|g| g.block(i, Rect::new(left, top, ctx.key_width, block.height), area));
        let fading = motion.map_or(&[][..], |m| m.fading(i));
        let fade = motion.map_or(1.0, |m| m.clock.progress());
        let fixed = |r: &Rect| Rect::new(left + r.x, top + r.y, r.w, r.h);
        // 刚显示原文的块：渲染结果另有偏移，原文裁剪到渲染结果的上边缘。
        let inner = motion.and_then(|m| m.inner(i));
        let reach = inner.map_or(0.0, |(_, d)| d.abs());
        let block_in_damage = top + block.height + reach + drag_reach >= damage.y - 4.0
            && top - reach - drag_reach <= damage.bottom() + 4.0
            && area.right() >= damage.x
            && area.x <= damage.right();
        block.visible(
            area.y - top - reach - drag_reach,
            area.bottom() - top + reach + drag_reach,
            &mut shown,
        );
        if block_in_damage && let Some(leaving) = motion.and_then(|m| m.leaving(i)) {
            let at = origin_y + laid.top(i) + leaving.offset * (1.0 - fade);
            let clip = Rect::new(whole.x, whole.y, whole.w, (top - whole.y).max(0.0));
            let alpha = 1.0 - motion.map_or(1.0, |m| m.clock.linear());
            let source = &leaving.old.items()[..leaving.items as usize];
            frame.with_opacity(alpha, |frame| draw_plain(frame, source, (left, at), clip));
        }
        // The inline YAML editor paints directly on the panel, replacing the preview text.
        let yaml_editor = (block_in_damage && i == 0 && ctx.editing_yaml)
            .then(|| block.property_control_box(&PropertyControl::Raw))
            .flatten();
        frame.with_fade(p.editor_bg, opacity, |frame| {
            let items = block.items();
            let row_selection = if block_in_damage {
                ctx.live_selection.filter(|&(from, to)| {
                    laid.block_range(i)
                        .is_some_and(|r| r.end >= from && r.start < to)
                        && inner.is_none()
                        && motion.is_none_or(|m| !m.moving())
                        && !shown.iter().any(|&k| {
                            matches!(items[k as usize], Item::Code { .. } | Item::Table { .. })
                        })
                })
            } else {
                None
            };
            let hovered_property = if block_in_damage && i == 0 && ctx.property_hover {
                shown.iter().find_map(|&index| {
                    let Item::Control {
                        rect,
                        handle: PropertyControl::Row(index, RowAction::Highlight),
                    } = &items[index as usize]
                    else {
                        return None;
                    };
                    fixed(rect)
                        .intersect(area)
                        .contains(mouse.0, mouse.1)
                        .then_some(*index)
                })
            } else {
                None
            };
            let block_start = laid.block_range(i).map_or(0, |r| r.start);
            let table_plan = ctx.table_drag_paint.filter(|tp| tp.block_index == i);
            let mut draw_item = |frame: &mut Frame<'_>, k: usize| {
                let item = &items[k];
                let mut drag_shift = if drag_units.is_empty() {
                    (0.0, 0.0)
                } else {
                    let unit =
                        super::block_handles::item_unit_index(item, block_start, top, &drag_units)
                            .map(|idx| drag_units[idx]);
                    if unit.is_some_and(|u| u.hidden) {
                        return;
                    }
                    unit.map_or((0.0, 0.0), |u| u.offset)
                };
                if let Some(tp) = table_plan {
                    match super::table_drag::classify_item(item, tp) {
                        super::table_drag::TableItemRole::Hidden
                        | super::table_drag::TableItemRole::SkipDivider
                        | super::table_drag::TableItemRole::Glide => return,
                        super::table_drag::TableItemRole::Shift(dx, dy) => {
                            drag_shift.0 += dx;
                            drag_shift.1 += dy;
                        }
                        super::table_drag::TableItemRole::Static => {}
                    }
                }
                let (top, area) = match inner {
                    Some((first, d)) if k >= first => (top + d, area),
                    Some((_, d)) => {
                        let edge = (top + block.preview_split().map_or(0.0, |p| p.1) + d)
                            .min(area.bottom());
                        (
                            top,
                            Rect::new(area.x, area.y, area.w, (edge - area.y).max(0.0)),
                        )
                    }
                    None => (top, area),
                };
                let top = top + drag_shift.1;
                // 可横向滚动的表格中的项：按滚动位置左移，裁剪到正文一栏内。
                let (off, strip) = laid.shift(i, k);
                let area = strip.map_or(area, |s| area.intersect(fixed(&s)));
                let left = left - off + drag_shift.0;
                if let Some(g) = guide.as_deref_mut() {
                    g.item(item, left, top, area);
                }
                let mut draw_out = BlockItemOut {
                    hits,
                    wanted: &mut wanted,
                    images: &mut images,
                };
                draw_block_item(
                    frame,
                    ctx,
                    item,
                    &BlockItemState {
                        block_idx: i,
                        item_idx: k,
                        block_start,
                        left,
                        top,
                        area,
                        damage,
                        block_in_damage,
                        fading,
                        fade,
                        yaml_editor,
                        has_row_selection: row_selection.is_some(),
                        hovered_property,
                        is_toc_block: is_toc_block(md, i),
                    },
                    &mut draw_out,
                );
            };
            // Preserve the same clipping, scrolling and drag offsets in both passes.
            // Draw the selection once across each row, above its backgrounds but
            // below the glyphs, even when the selection spans multiple text runs.
            let background =
                |k: usize| matches!(items[k], Item::Fill { .. } | Item::Corners { .. });
            if let Some(range) = row_selection {
                for &k in &shown {
                    if background(k as usize) {
                        draw_item(frame, k as usize);
                    }
                }
                selection::draw(
                    frame,
                    laid,
                    i,
                    &shown,
                    selection::SelectionPaint {
                        body: Rect::new(left, top, ctx.key_width, block.height),
                        clip: area,
                        range,
                        color: ctx.selection_color,
                        rope: ctx.rope,
                    },
                );
            }
            for &k in &shown {
                if row_selection.is_none() || !background(k as usize) {
                    draw_item(frame, k as usize);
                }
            }
            if block_in_damage && let Some(tp) = table_plan {
                let (off, strip) = laid.shift(i, tp.item_index);
                let table_clip = strip.map_or(area, |s| area.intersect(fixed(&s)));
                let glide_clip = strip.map_or(whole, |s| whole.intersect(fixed(&s)));
                let table_left = left - off;
                super::table_drag::draw_displaced_dividers(
                    frame, p, tp, table_left, top, table_clip,
                );
                super::table_drag::draw_gliding_row_or_col(
                    frame,
                    p,
                    md,
                    tp,
                    items,
                    super::table_drag::TableGlideBounds {
                        table_left,
                        block_top: top,
                        clip: glide_clip,
                    },
                );
            }
        });
        for (s, scroller) in block.scrollers().iter().enumerate() {
            let max = laid.scroller_max(scroller);
            if max <= 0.0 {
                continue;
            }
            bars.push(TableBarEntry {
                block: i,
                scroller: s,
                vis_strip: fixed(&laid.scroller_visible_strip(i, s, scroller)),
                strip: fixed(&laid.scroller_strip(scroller)),
                track: fixed(&laid.scroller_track(scroller)),
                off: laid.hscroll_of(i, s),
                max,
                content_left: left + scroller.rect.x,
            });
        }
    }

    DrawnBlocks {
        wanted,
        images,
        bars,
    }
}

struct BlockItemState<'a> {
    block_idx: usize,
    item_idx: usize,
    block_start: usize,
    left: f32,
    top: f32,
    area: Rect,
    damage: Rect,
    block_in_damage: bool,
    fading: &'a [usize],
    fade: f32,
    yaml_editor: Option<(f32, f32)>,
    has_row_selection: bool,
    hovered_property: Option<usize>,
    is_toc_block: bool,
}

struct BlockItemOut<'a> {
    hits: &'a mut Hits,
    wanted: &'a mut Vec<WantedImage>,
    images: &'a mut Vec<PathBuf>,
}

/// Mouse hits and drag overlays must point at the same leaf as the keyboard.
/// A top-level block may contain prose and several independent tables.
pub(super) fn table_range(
    md: &MarkdownPreview,
    block_start: usize,
    source: u32,
) -> Option<std::ops::Range<usize>> {
    let anchor = block_start + source as usize;
    plinth_richtext::leaf_at_or_before(md.session.parsed.as_deref()?, anchor)
        .filter(|leaf| leaf.kind.is_table() && leaf.range.contains(&anchor))
        .map(|leaf| leaf.range.clone())
}

fn draw_block_item(
    frame: &mut Frame<'_>,
    ctx: &BlockDrawCtx<'_>,
    item: &Item,
    st: &BlockItemState<'_>,
    out: &mut BlockItemOut<'_>,
) {
    let p = ctx.palette;
    let laid = ctx.laid;
    let mouse = ctx.mouse;
    let (left, top, area) = (st.left, st.top, st.area);
    let at = |r: &Rect| Rect::new(left + r.x, top + r.y, r.w, r.h);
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
            if !st.block_in_damage {
                return;
            }
            let ty = top + baseline;
            let pad_y = size * 1.8 + 4.0;
            if ty + pad_y < st.damage.y || ty - pad_y > st.damage.bottom() {
                return;
            }
            let pad_x = size * 1.8 + 4.0;
            let tx = left + *x;
            if tx - pad_x > st.damage.right() {
                return;
            }
            if let Some(span) = span.as_ref() {
                let span_w: f32 = span.advances.iter().sum();
                if tx + span_w + pad_x < st.damage.x {
                    return;
                }
            } else if tx + (text.len() as f32) * size * 2.5 + pad_x < st.damage.x {
                return;
            }
            if st
                .yaml_editor
                .is_some_and(|(y, h)| (y..y + h).contains(baseline))
            {
                return;
            }
            let fade_alpha = st.fading.contains(&st.item_idx).then_some(st.fade);
            draw_text_item(
                frame,
                ctx,
                st.block_idx,
                (
                    *x,
                    *baseline,
                    text,
                    *font,
                    *faux,
                    *size,
                    *color,
                    span.as_ref(),
                ),
                TextItemPaint {
                    origin: (left, top),
                    area,
                    has_row_selection: st.has_row_selection,
                    fade_alpha,
                },
            );
        }
        Item::Fill {
            rect,
            color,
            radius,
        } => {
            let r = at(rect);
            if st.block_in_damage && frame.intersects_damage(r) {
                frame.rect_clipped(r, *color, *radius, area);
            }
        }
        Item::Corners { rect, color, radii } => {
            let r = at(rect);
            if st.block_in_damage && frame.intersects_damage(r) {
                frame.rect_corners(r, *color, *radii, area);
            }
        }
        Item::RemoteImage { rect, state, alt } => {
            let r = at(rect);
            let visible = r.intersect(area);
            if visible.w > 0. && visible.h > 0. {
                out.hits
                    .markdown_remote_images
                    .push((visible, state.clone()));
                if st.block_in_damage && frame.intersects_damage(visible) {
                    super::remote_image::draw(
                        frame,
                        p,
                        r,
                        visible,
                        state,
                        alt,
                        visible.contains(mouse.0, mouse.1),
                    );
                }
            }
        }
        Item::Image { .. } => draw_block_image_item(frame, ctx, item, st, out),
        Item::Control { rect, handle } => {
            let r = at(rect).intersect(area);
            if r.w <= 0.0 || r.h <= 0.0 {
                return;
            }
            let paint_hit = st.block_in_damage && frame.intersects_damage(r);
            if matches!(handle, PropertyControl::Row(_, RowAction::Highlight)) {
                out.hits.markdown_property_rows.push(r);
                if paint_hit {
                    draw_control_item(
                        frame,
                        p,
                        r,
                        handle,
                        ControlPaint {
                            area,
                            property_hover: ctx.property_hover,
                            hovered_property: st.hovered_property,
                            active_property: ctx.active_property,
                            mouse,
                        },
                        out.hits,
                    );
                }
            } else if paint_hit {
                draw_control_item(
                    frame,
                    p,
                    r,
                    handle,
                    ControlPaint {
                        area,
                        property_hover: ctx.property_hover,
                        hovered_property: st.hovered_property,
                        active_property: ctx.active_property,
                        mouse,
                    },
                    out.hits,
                );
            } else {
                out.hits
                    .push_control(r, ControlHandle::Property(handle.clone()));
            }
        }
        Item::Link {
            rect,
            target,
            underline,
        } => {
            draw_link_item(frame, ctx, st, out, (*rect, target, *underline));
        }
        Item::Action { rect, action } => {
            draw_action_item(frame, ctx, st, out, (*rect, action));
        }
        Item::Check {
            rect,
            checked,
            source,
        } => {
            let r = at(rect);
            if st.block_in_damage && frame.intersects_damage(r) {
                draw_check(frame, p, r, *checked, area);
            }
            let hit = r.inset(-3.0, -3.0).intersect(area);
            if hit.w > 0.0 && hit.h > 0.0 {
                let start = laid.block_range(st.block_idx).map_or(0, |r| r.start);
                let offset = start.saturating_add(*source as usize);
                out.hits
                    .markdown_links
                    .push((hit, MarkdownHit::Task(offset)));
            }
        }
        Item::Path {
            rect,
            strokes,
            width,
            color,
            ..
        } => {
            let pad = *width + 2.0;
            if !st.block_in_damage || !frame.intersects_damage(at(rect).inset(-pad, -pad)) {
                return;
            }
            plinth_typeset::paint::paint_path_item(
                frame,
                (left, top),
                strokes,
                *width,
                *color,
                area,
            );
        }
        Item::Polygon {
            rect,
            points,
            color,
            ..
        } => {
            if !st.block_in_damage || !frame.intersects_damage(at(rect).inset(-2.0, -2.0)) {
                return;
            }
            plinth_typeset::paint::paint_polygon_item(frame, (left, top), points, *color, area);
        }
        Item::Table {
            source,
            rect,
            aligns,
            cols,
            rows,
            ..
        } => {
            let r = at(rect);
            let visible = r.intersect(area);
            if visible.w > 0.0 && visible.h > 0.0 {
                let Some(range) = table_range(ctx.md, st.block_start, *source) else {
                    return;
                };
                out.hits.markdown_tables.push(crate::app::hits::TableHit {
                    block: st.block_idx,
                    range,
                    rect: r,
                    visible,
                    cols: cols.clone(),
                    rows: rows.clone(),
                    aligns: aligns.clone(),
                });
            }
        }
        Item::Spot { .. } | Item::Marker { .. } => {}
        Item::Code {
            rect,
            text,
            lang,
            fence,
            diagram,
            editing,
            label_width,
            slot_cy,
        } => {
            let r = at(rect);
            let paint = st.block_in_damage && frame.intersects_damage(r);
            draw_code_item(
                frame,
                ctx,
                st.block_idx,
                (
                    r,
                    text,
                    lang,
                    *fence,
                    *diagram,
                    *editing,
                    *label_width,
                    *slot_cy,
                ),
                area,
                paint,
                out.hits,
            );
        }
    }
}

fn draw_link_item(
    frame: &mut Frame<'_>,
    ctx: &BlockDrawCtx<'_>,
    st: &BlockItemState<'_>,
    out: &mut BlockItemOut<'_>,
    (rect, target, underline): (Rect, &LinkTarget, Option<(Rect, Color)>),
) {
    let mouse = ctx.mouse;
    let (left, top, area) = (st.left, st.top, st.area);
    let at = |r: &Rect| Rect::new(left + r.x, top + r.y, r.w, r.h);
    let r = at(&rect).intersect(area);
    if r.w <= 0.0 || r.h <= 0.0 {
        return;
    }
    if st.block_in_damage && frame.intersects_damage(r) && r.contains(mouse.0, mouse.1) {
        if let Some((line, color)) = underline {
            frame.rect_clipped(at(&line), color, 0.0, area);
        } else if target.is_button()
            && let Some((hover_tint, radius)) = ctx.wikilink_hover
        {
            frame.rect_clipped(at(&rect), hover_tint, radius, area);
        }
    }
    let idx = out.hits.markdown_links.len();
    out.hits
        .markdown_links
        .push((r, MarkdownHit::Link(target.clone())));
    if st.is_toc_block && target.is_anchor() {
        out.hits.markdown_direct_links.push(idx);
    }
}

fn draw_action_item(
    frame: &mut Frame<'_>,
    ctx: &BlockDrawCtx<'_>,
    st: &BlockItemState<'_>,
    out: &mut BlockItemOut<'_>,
    (rect, action): (Rect, &PreviewAction),
) {
    let p = ctx.palette;
    let laid = ctx.laid;
    let mouse = ctx.mouse;
    let (left, top, area) = (st.left, st.top, st.area);
    let r = Rect::new(left + rect.x, top + rect.y, rect.w, rect.h).intersect(area);
    if r.w <= 0.0 || r.h <= 0.0 {
        return;
    }
    if let PreviewAction::CalloutKind(rel) = action {
        if st.block_in_damage
            && frame.intersects_damage(r)
            && ctx.live
            && r.contains(mouse.0, mouse.1)
        {
            frame.rect_clipped(r, p.hover_fill(), 5.0, area);
        }
        let start = laid.block_range(st.block_idx).map_or(0, |br| br.start);
        let abs = start.saturating_add(*rel);
        out.hits.push_control(
            r,
            ControlHandle::CalloutKindBadge(ByteOffset::range(abs..abs)),
        );
        return;
    }
    out.hits
        .markdown_links
        .push((r, MarkdownHit::Action(action.clone())));
}

fn draw_block_image_item(
    frame: &mut Frame<'_>,
    ctx: &BlockDrawCtx<'_>,
    item: &Item,
    st: &BlockItemState<'_>,
    out: &mut BlockItemOut<'_>,
) {
    let Item::Image {
        rect,
        path,
        at: spot,
        source_len,
    } = item
    else {
        return;
    };
    let p = ctx.palette;
    let md = ctx.md;
    let r = Rect::new(st.left + rect.x, st.top + rect.y, rect.w, rect.h);
    let image = ImageAt {
        version: out.hits.markdown_version,
        rect: r,
        block: st.block_idx,
        item: st.item_idx,
        source: spot.map(|(_, source)| source),
        editable: spot.is_some() && ctx.live,
    };
    out.hits.markdown_images.push(image);
    let paint = st.block_in_damage && frame.intersects_damage(r);
    let (ready, missing) = draw_cached_image(frame, md, path, r, st.area, paint);
    if let Some(target) = missing {
        out.wanted.push((path.clone(), target));
    }
    if !ready && paint && r.w >= 2.0 && r.h >= 2.0 && !md.images.awaiting_paste(path) {
        let placeholder = p
            .text_muted
            .mix(p.editor_bg, if p.dark { 0.08 } else { 0.045 });
        frame.rect_clipped(
            r,
            placeholder,
            6.0_f32.min(r.w * 0.5).min(r.h * 0.5),
            st.area,
        );
    }
    if paint
        && let Some((_, source)) = spot
        && let Some((from, to)) = ctx.live_selection
        && from <= st.block_start + *source as usize
        && st.block_start + *source as usize + *source_len as usize <= to
    {
        let tint = p.accent.mix(ctx.selection_color, 0.55);
        frame.rect_clipped(r, tint.alpha(0.35), 0.0, st.area);
        let outline = crate::icons::rounded_outline(r.x, r.y, r.w, r.h, 2.0);
        frame.stroke(&outline, 1.5, tint, st.area);
    }
    out.images.push(path.clone());
    // 本地图片可从右键菜单在新标签中打开。
    if md.images.is_local(path) {
        out.hits.markdown_pictures.push((r, path.clone()));
    }
}

struct TextItemPaint {
    origin: (f32, f32),
    area: Rect,
    has_row_selection: bool,
    fade_alpha: Option<f32>,
}

fn draw_text_item(
    frame: &mut Frame<'_>,
    ctx: &BlockDrawCtx<'_>,
    block_idx: usize,
    item: (f32, f32, &str, FontKind, Faux, f32, Color, Option<&Span>),
    paint: TextItemPaint,
) {
    let TextItemPaint {
        origin: (left, top),
        area,
        has_row_selection,
        fade_alpha,
    } = paint;
    let (x, baseline, text, font, faux, size, color, span) = item;
    let p = ctx.palette;
    let laid = ctx.laid;
    let md = ctx.md;
    let mut span_overlays: Vec<(Rect, plinth_richtext::MarkStyle)> = Vec::new();
    let mut dimmed_ranges: Vec<(usize, usize, f32)> = Vec::new();

    if let Some(span) = span {
        let from = laid.block_start(block_idx) + span.start;
        let to = from + span.advances.len();
        let span_rect = |a: usize, b: usize| -> Option<Rect> {
            let (a, b) = (a.max(from), b.min(to));
            if a >= b {
                return None;
            }
            let (a, b) = (a - from, b - from);
            let (x0, x1) = span.visual_range(a, b);
            let (y0, h) = line_box(top + baseline, size);
            Some(Rect::new(left + x + x0, y0, x1 - x0, h))
        };
        let mut mark = |a: usize, b: usize, color: Color| {
            if a == b {
                let (x0, _) = span.visual_range(a - from, a - from);
                let (y0, h) = line_box(top + baseline, size);
                let rect = Rect::new(left + x + x0, y0, 2.0, h);
                frame.rect_clipped(rect, color, 1.0, area);
            } else if let Some(r) = span_rect(a, b) {
                frame.rect_clipped(r, color, 2.0, area);
            }
        };
        if let Some((search, current)) = ctx.search {
            for &(a, b) in search.matches_in(from, to) {
                let color = if current == Some((a, b)) {
                    p.search_current
                } else {
                    p.search_match
                };
                mark(a, b, color);
            }
        }
        if let Some((a, b)) = ctx.selection {
            mark(a, b, p.selection);
        }
        let start = laid.block_range(block_idx).map_or(0, |r| r.start);
        let local = |s: usize| span.chars_before(text, s.saturating_sub(start));
        if !md.session.decorations.is_empty()
            && let Some(first) = span.source_of(text, 0)
            && let Some(last) = span.source_of(text, span.advances.len())
        {
            let (s0, s1) = (start + first, start + last);
            for dec in md
                .session
                .decorations
                .in_range(plinth_richtext::ByteOffset::range(s0..s1.max(s0 + 1)))
            {
                if let plinth_richtext::DecorationKind::Mark { style } = dec.kind {
                    let l0 = local(dec.range.start.0).min(span.advances.len());
                    let l1 = local(dec.range.end.0).min(span.advances.len());
                    let (a, b) = (from + l0, from + l1);
                    match style {
                        plinth_richtext::MarkStyle::Background(bg) => {
                            mark(a, b, bg);
                        }
                        plinth_richtext::MarkStyle::Dimmed(factor) => {
                            if l0 < l1 {
                                dimmed_ranges.push((l0, l1, factor));
                            }
                        }
                        other => {
                            if let Some(r) = span_rect(a, b) {
                                span_overlays.push((r, other));
                            }
                        }
                    }
                }
            }
        }
        if ctx.focus_active
            && ctx.focused == Some(block_idx)
            && let Some(sent) = &ctx.focus_sentence
            && let Some(first) = span.source_of(text, 0)
            && let Some(last) = span.source_of(text, span.advances.len())
        {
            let (s0, s1) = (start + first, start + last);
            let a = local(sent.start.clamp(s0, s1)).min(span.advances.len());
            let b = local(sent.end.clamp(s0, s1)).min(span.advances.len());
            if a > 0 {
                dimmed_ranges.push((0, a, p.focus_dim));
            }
            if b < span.advances.len() {
                dimmed_ranges.push((b, span.advances.len(), p.focus_dim));
            }
        }
        if let Some((a, b)) = ctx.live_selection
            && !has_row_selection
            && span.source.is_some()
        {
            // 选区与片段无交集时两端会重合，不能当作零宽搜索匹配绘制。
            let (a, b) = (local(a), local(b));
            if a < b {
                mark(from + a, from + b, ctx.selection_color);
            }
        }
    }

    let draw_color = match fade_alpha {
        Some(fade) => color.alpha(color.a * fade),
        None => color,
    };
    plinth_typeset::paint::paint_text_item(
        frame,
        plinth_typeset::paint::TextPaint {
            origin: (left + x, top + baseline),
            text,
            font,
            faux,
            size,
            color: draw_color,
            span,
            dimmed: &dimmed_ranges,
        },
        area,
    );
    for (r, style) in span_overlays {
        draw_mark_overlay(frame, r, style, area);
    }
}

#[derive(Clone, Copy)]
struct ControlPaint {
    area: Rect,
    property_hover: bool,
    hovered_property: Option<usize>,
    active_property: Option<usize>,
    mouse: (f32, f32),
}

fn draw_control_item(
    frame: &mut Frame<'_>,
    p: &Palette,
    r: Rect,
    handle: &PropertyControl,
    paint: ControlPaint,
    hits: &mut Hits,
) {
    let ControlPaint {
        area,
        property_hover,
        hovered_property,
        active_property,
        mouse,
    } = paint;
    let hovered = property_hover && r.contains(mouse.0, mouse.1);
    match handle {
        PropertyControl::Row(index, RowAction::Highlight) => {
            if active_property == Some(*index) {
                frame.rect_clipped(r, p.selected_unfocused, 6.0, area);
            } else if hovered_property == Some(*index) {
                frame.rect_clipped(r, p.hover_fill(), 6.0, area);
            }
            return;
        }
        PropertyControl::Row(index, RowAction::Delete) => {
            if hovered_property == Some(*index) || active_property == Some(*index) {
                if hovered {
                    frame.rect_clipped(r.inset(2.0, 3.0), p.error.alpha(0.12), 5.0, area);
                }
                draw_property_delete(frame, r, if hovered { p.error } else { p.text_muted }, area);
            }
        }
        PropertyControl::Row(_, RowAction::RemoveItem(_))
        | PropertyControl::Nested(_, NestedAction::Delete)
            if hovered =>
        {
            let (rx, ry) = (r.x + r.w * 0.48, r.y + r.h * 0.5);
            let d = 2.6;
            frame.rect_clipped(r.inset(1.5, 2.5), p.hover_fill(), 4.0, area);
            frame.stroke(
                &[
                    Stroke::Line(rx - d, ry - d, rx + d, ry + d),
                    Stroke::Line(rx + d, ry - d, rx - d, ry + d),
                ],
                1.1,
                p.text_muted,
                area,
            );
        }
        _ if hovered && property_button(handle) => {
            frame.rect_clipped(r.inset(1.0, 1.0), p.hover_fill(), 6.0, area);
        }
        _ => {}
    }
    hits.push_control(r, ControlHandle::Property(handle.clone()));
}

fn draw_code_item(
    frame: &mut Frame<'_>,
    ctx: &BlockDrawCtx<'_>,
    block_idx: usize,
    code: (
        Rect,
        &std::sync::Arc<str>,
        &str,
        Option<u32>,
        bool,
        bool,
        f32,
        f32,
    ),
    area: Rect,
    paint: bool,
    hits: &mut Hits,
) {
    let (r, text, _lang, fence, diagram, editing, label_width, slot_cy) = code;
    hits.markdown_codes.push(r);
    if diagram {
        return;
    }
    let source_key = ctx
        .laid
        .block_range(block_idx)
        .map_or(0, |br| br.start)
        .saturating_add(fence.unwrap_or(0) as usize);
    let copied = ctx.md.copied_code.is_some_and(|(k, _)| k == source_key);
    let hovered = r.contains(ctx.mouse.0, ctx.mouse.1);
    if !editing && !hovered && !copied {
        return;
    }
    const BTN: f32 = 24.0;
    let pad = ctx.laid.key.base;
    let btn_y = (r.y + slot_cy - BTN * 0.5)
        .round()
        .clamp(r.y + 4.0, (r.bottom() - BTN - 4.0).max(r.y + 4.0));
    let btn_x = if !editing && label_width > 0.0 {
        (r.right() - pad - label_width - 6.0 - BTN).round()
    } else {
        (r.right() - (pad - 4.0).max(8.0) - BTN).round()
    }
    .max(r.x + 6.0);
    let btn = Rect::new(btn_x, btn_y, BTN, BTN);
    if btn.bottom() <= area.y || btn.y >= area.bottom() {
        return;
    }
    let hit = btn.intersect(area);
    if hit.w <= 0.0 || hit.h <= 0.0 {
        return;
    }
    hits.markdown_links.push((
        hit,
        MarkdownHit::CopyCode {
            source: source_key,
            code: std::sync::Arc::clone(text),
        },
    ));
    if !paint {
        return;
    }
    let p = ctx.palette;
    let btn_hover = hit.contains(ctx.mouse.0, ctx.mouse.1);
    if btn_hover {
        frame.rect_clipped(btn, p.hover_fill(), 5.0, area);
    }
    let center = (btn.x + BTN * 0.5, btn.y + BTN * 0.5);
    if copied {
        crate::icons::check(frame, center, 12.0, p.accent, area);
    } else {
        let color = if btn_hover { p.text } else { p.text_muted };
        crate::icons::copy(frame, center, color, area);
    }
}

fn draw_property_delete(frame: &mut Frame<'_>, rect: Rect, color: Color, clip: Rect) {
    let x = rect.x + rect.w * 0.5;
    let y = rect.y + rect.h * 0.5;
    frame.stroke(
        &[
            Stroke::Line(x - 5.0, y - 3.0, x + 5.0, y - 3.0),
            Stroke::Line(x - 1.5, y - 5.0, x + 1.5, y - 5.0),
            Stroke::Line(x - 3.5, y - 3.0, x - 3.0, y + 5.0),
            Stroke::Line(x + 3.5, y - 3.0, x + 3.0, y + 5.0),
            Stroke::Line(x - 3.0, y + 5.0, x + 3.0, y + 5.0),
            Stroke::Line(x - 1.0, y - 0.75, x - 1.0, y + 2.5),
            Stroke::Line(x + 1.0, y - 0.75, x + 1.0, y + 2.5),
        ],
        1.1,
        color,
        clip,
    );
}

fn property_button(handle: &PropertyControl) -> bool {
    matches!(
        handle,
        PropertyControl::Add
            | PropertyControl::Toggle
            | PropertyControl::Fields
            | PropertyControl::Source
            | PropertyControl::Cancel
            | PropertyControl::Row(_, RowAction::Type | RowAction::AddItem)
            | PropertyControl::Nested(
                _,
                NestedAction::Type
                    | NestedAction::Bool
                    | NestedAction::AddKey
                    | NestedAction::AddItem
            )
    )
}

/// 任务列表的勾选框（逻辑像素）：选中时填强调色并画对勾，未选中时只画一个细边框。
pub(in crate::view) fn draw_check(
    frame: &mut Frame<'_>,
    p: &Palette,
    r: Rect,
    checked: bool,
    clip: Rect,
) {
    plinth_typeset::paint::paint_check_item(frame, r, checked, p.checkbox_paint(), clip);
}
