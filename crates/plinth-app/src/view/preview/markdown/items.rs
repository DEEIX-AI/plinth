//! Markdown 预览可见顶层块与各 `Item`（文字、控件、链接、勾选框、图形、表格、代码块）的绘制与命中收集。

use std::path::PathBuf;

use plinth_i18n::t;
use plinth_preview::markdown::properties::control::{NestedAction, PropertyControl, RowAction};
use plinth_render::{Color, Faux, FontKind, Frame, Rect, Stroke};
use plinth_richtext::{ByteOffset, overlay::ControlHandle};
use plinth_typeset::{Item, Span};

use crate::app::hits::Hits;
use crate::app::preview::markdown::resize::ImageAt;
use crate::app::preview::markdown::{BlockMotion, MarkdownPreview};
use crate::icons;
use crate::theme::Palette;

use super::decorations::{
    draw_decoration_gaps, draw_dimmed_directional, draw_dimmed_text_slices, draw_mark_overlay,
    draw_plain,
};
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
pub(super) type WantedImage = (PathBuf, (u32, u32));

pub(super) struct BlockDrawCtx<'a> {
    pub(super) palette: &'a Palette,
    pub(super) laid: &'a Laid,
    pub(super) md: &'a MarkdownPreview,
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
    pub(super) can_pick_code_lang: bool,
    pub(super) label_size: f32,
    pub(super) key_width: f32,
    pub(super) left: f32,
    pub(super) origin_y: f32,
    pub(super) area: Rect,
    pub(super) mouse: (f32, f32),
    pub(super) editing_yaml: bool,
    pub(super) property_hover: bool,
    pub(super) active_property: Option<usize>,
}

pub(super) struct DrawnBlocks {
    pub(super) wanted: Vec<WantedImage>,
    pub(super) images: Vec<PathBuf>,
    pub(super) bars: Vec<TableBarEntry>,
}

pub(super) fn draw_blocks(
    frame: &mut Frame<'_>,
    ctx: &BlockDrawCtx<'_>,
    hits: &mut Hits,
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
        let opacity = if ctx.focus_active {
            if ctx.focused == Some(i) {
                1.0
            } else {
                crate::theme::FOCUS_DIM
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
        let is_toc_block = || {
            md.session.parsed.as_ref().is_some_and(|parsed| {
                parsed.has_toc
                    && matches!(
                        parsed.blocks.get(i),
                        Some(plinth_preview::markdown::Block::List(None, items))
                            if items.first().is_some_and(|it| matches!(
                                it.blocks.first(),
                                Some(plinth_preview::markdown::Block::Paragraph(inline))
                                    if inline.map.is_empty() && !inline.links.is_empty()
                            ))
                    )
            })
        };
        frame.with_fade(p.editor_bg, opacity, |frame| {
            let items = block.items();
            let row_selection = if block_in_damage {
                ctx.live_selection.filter(|_| {
                    inner.is_none()
                        && motion.is_none_or(|m| !m.moving())
                        && !shown.iter().any(|&k| {
                            matches!(items[k as usize], Item::Code { .. } | Item::Table { .. })
                        })
                })
            } else {
                None
            };
            if let Some(range) = row_selection {
                selection::draw(
                    frame,
                    laid,
                    i,
                    &shown,
                    Rect::new(left, top, ctx.key_width, block.height),
                    area,
                    range,
                    ctx.selection_color,
                );
            }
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
            for (k, item) in shown.iter().map(|&k| (k as usize, &items[k as usize])) {
                let mut drag_shift = if drag_units.is_empty() {
                    (0.0, 0.0)
                } else {
                    let unit =
                        super::block_handles::item_unit_index(item, block_start, top, &drag_units)
                            .map(|idx| drag_units[idx]);
                    if unit.is_some_and(|u| u.hidden) {
                        continue;
                    }
                    unit.map_or((0.0, 0.0), |u| u.offset)
                };
                if let Some(tp) = table_plan {
                    match super::table_drag::classify_item(item, tp) {
                        super::table_drag::TableItemRole::Hidden
                        | super::table_drag::TableItemRole::SkipDivider
                        | super::table_drag::TableItemRole::Glide => continue,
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
                let at = |r: &Rect| Rect::new(left + r.x, top + r.y, r.w, r.h);
                match item {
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
                        if !block_in_damage {
                            continue;
                        }
                        let ty = top + baseline;
                        let pad_y = size * 1.8 + 4.0;
                        if ty + pad_y < damage.y || ty - pad_y > damage.bottom() {
                            continue;
                        }
                        let pad_x = size * 1.8 + 4.0;
                        let tx = left + *x;
                        if tx - pad_x > damage.right() {
                            continue;
                        }
                        if let Some(span) = span.as_ref() {
                            let span_w: f32 = span.advances.iter().sum();
                            if tx + span_w + pad_x < damage.x {
                                continue;
                            }
                        } else if tx + (text.len() as f32) * size * 2.5 + pad_x < damage.x {
                            continue;
                        }
                        if yaml_editor.is_some_and(|(y, h)| (y..y + h).contains(baseline)) {
                            continue;
                        }
                        let fade_alpha = fading.contains(&k).then_some(fade);
                        draw_text_item(
                            frame,
                            ctx,
                            i,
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
                            (left, top),
                            area,
                            row_selection.is_some(),
                            fade_alpha,
                        );
                    }
                    Item::Fill {
                        rect,
                        color,
                        radius,
                    } => {
                        let r = at(rect);
                        if block_in_damage && frame.intersects_damage(r) {
                            frame.rect_clipped(r, *color, *radius, area);
                        }
                    }
                    Item::Corners { rect, color, radii } => {
                        let r = at(rect);
                        if block_in_damage && frame.intersects_damage(r) {
                            frame.rect_corners(r, *color, *radii, area);
                        }
                    }
                    Item::Image {
                        rect,
                        path,
                        at: spot,
                    } => {
                        let r = at(rect);
                        let image = ImageAt {
                            rect: r,
                            block: i,
                            item: k,
                            editable: spot.is_some() && ctx.live,
                        };
                        hits.markdown_images.push(image);
                        let scale = frame.scale();
                        let size = ((r.w * scale).round() as u32, (r.h * scale).round() as u32);
                        let drawn = md.images.pixels_for(path, size);
                        match drawn {
                            Some(px) => {
                                if block_in_damage && frame.intersects_damage(r) {
                                    frame.pixels((r.x, r.y), px.width, px.height, &px.rgba, area);
                                }
                            }
                            None => {
                                wanted.push((path.clone(), size));
                                if block_in_damage
                                    && frame.intersects_damage(r)
                                    && r.w >= 2.0
                                    && r.h >= 2.0
                                {
                                    let placeholder = p
                                        .text_muted
                                        .mix(p.editor_bg, if p.dark { 0.08 } else { 0.045 });
                                    frame.rect_clipped(
                                        r,
                                        placeholder,
                                        6.0_f32.min(r.w * 0.5).min(r.h * 0.5),
                                        area,
                                    );
                                }
                            }
                        }
                        images.push(path.clone());
                        // 本地图片可从右键菜单在新标签中打开。
                        if md.images.is_local(path) {
                            hits.markdown_pictures.push((r, path.clone()));
                        }
                    }
                    Item::Control { rect, handle } => {
                        let r = at(rect).intersect(area);
                        if r.w <= 0.0 || r.h <= 0.0 {
                            continue;
                        }
                        if matches!(handle, PropertyControl::Row(_, RowAction::Highlight)) {
                            hits.markdown_property_rows.push(r);
                            if block_in_damage && frame.intersects_damage(r) {
                                draw_control_item(
                                    frame,
                                    p,
                                    r,
                                    handle,
                                    ctx.property_hover,
                                    hovered_property,
                                    ctx.active_property,
                                    mouse,
                                    area,
                                    hits,
                                );
                            }
                        } else if block_in_damage && frame.intersects_damage(r) {
                            draw_control_item(
                                frame,
                                p,
                                r,
                                handle,
                                ctx.property_hover,
                                hovered_property,
                                ctx.active_property,
                                mouse,
                                area,
                                hits,
                            );
                        } else {
                            hits.push_control(r, ControlHandle::Property(handle.clone()));
                        }
                    }
                    Item::Link {
                        rect,
                        url,
                        underline,
                    } => {
                        let r = at(rect).intersect(area);
                        if r.w > 0.0 && r.h > 0.0 {
                            if block_in_damage
                                && frame.intersects_damage(r)
                                && let Some((line, color)) = underline
                                && r.contains(mouse.0, mouse.1)
                            {
                                frame.rect_clipped(at(line), *color, 0.0, area);
                            }
                            if let Some(rel) = url.strip_prefix(CALLOUT)
                                && let Ok(rel) = rel.parse::<usize>()
                            {
                                if block_in_damage
                                    && frame.intersects_damage(r)
                                    && ctx.live
                                    && r.contains(mouse.0, mouse.1)
                                {
                                    frame.rect_clipped(r, p.hover_fill(), 5.0, area);
                                }
                                let start = laid.block_range(i).map_or(0, |br| br.start);
                                let abs = start.saturating_add(rel);
                                hits.push_control(
                                    r,
                                    ControlHandle::CalloutKindBadge(ByteOffset::range(abs..abs)),
                                );
                                continue;
                            }
                            let idx = hits.markdown_links.len();
                            hits.markdown_links.push((r, url.to_string()));
                            if is_toc_block() && url.starts_with('#') {
                                hits.markdown_direct_links.push(idx);
                            }
                        }
                    }
                    Item::Check {
                        rect,
                        checked,
                        source,
                    } => {
                        let r = at(rect);
                        if block_in_damage && frame.intersects_damage(r) {
                            draw_check(frame, p, r, *checked, area);
                        }
                        // 可点击范围比框向外扩展一圈，较小的框也易于点中。
                        let hit = r.inset(-3.0, -3.0).intersect(area);
                        if hit.w > 0.0 && hit.h > 0.0 {
                            let start = laid.block_range(i).map_or(0, |r| r.start);
                            let at = start.saturating_add(*source as usize);
                            hits.markdown_links.push((hit, format!("{TASK}{at}")));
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
                        if !block_in_damage || !frame.intersects_damage(at(rect).inset(-pad, -pad))
                        {
                            continue;
                        }
                        let moved: Vec<Stroke> = strokes
                            .iter()
                            .map(|&s| plinth_typeset::shift(s, left, top))
                            .collect();
                        frame.stroke(&moved, *width, *color, area);
                    }
                    Item::Polygon {
                        rect,
                        points,
                        color,
                        ..
                    } => {
                        if !block_in_damage || !frame.intersects_damage(at(rect).inset(-2.0, -2.0))
                        {
                            continue;
                        }
                        let moved: Vec<(f32, f32)> =
                            points.iter().map(|&(x, y)| (x + left, y + top)).collect();
                        frame.polygon(&moved, *color, area);
                    }
                    Item::Table {
                        rect,
                        aligns,
                        cols,
                        rows,
                        ..
                    } => {
                        let r = at(rect);
                        let visible = r.intersect(area);
                        if visible.w > 0.0 && visible.h > 0.0 {
                            let range = laid.block_range(i).cloned().unwrap_or(0..0);
                            hits.markdown_tables.push(crate::app::hits::TableHit {
                                block: i,
                                range,
                                rect: r,
                                visible,
                                cols: cols.clone(),
                                rows: rows.clone(),
                                aligns: aligns.clone(),
                            });
                        }
                    }
                    Item::Spot { .. } => {}
                    Item::Code {
                        rect,
                        text,
                        lang,
                        fence,
                        diagram,
                    } => {
                        let r = at(rect);
                        if block_in_damage && frame.intersects_damage(r) {
                            draw_code_item(
                                frame,
                                ctx,
                                i,
                                (r, text, lang, *fence, *diagram),
                                area,
                                hits,
                            );
                        } else {
                            hits.markdown_codes.push(r);
                        }
                    }
                }
            }
            if block_in_damage && let Some(tp) = table_plan {
                let table_k = items
                    .iter()
                    .position(|it| matches!(it, Item::Table { .. }))
                    .unwrap_or(0);
                let (off, strip) = laid.shift(i, table_k);
                let table_clip = strip.map_or(area, |s| area.intersect(fixed(&s)));
                let glide_clip = strip.map_or(whole, |s| whole.intersect(fixed(&s)));
                let table_left = left - off;
                super::table_drag::draw_displaced_dividers(
                    frame, p, tp, table_left, top, table_clip,
                );
                super::table_drag::draw_gliding_row_or_col(
                    frame, p, md, tp, items, table_left, top, glide_clip,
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

#[allow(clippy::too_many_arguments)]
fn draw_text_item(
    frame: &mut Frame<'_>,
    ctx: &BlockDrawCtx<'_>,
    block_idx: usize,
    item: (f32, f32, &str, FontKind, Faux, f32, Color, Option<&Span>),
    (left, top): (f32, f32),
    area: Rect,
    has_row_selection: bool,
    fade_alpha: Option<f32>,
) {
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
                dimmed_ranges.push((0, a, crate::theme::FOCUS_DIM));
            }
            if b < span.advances.len() {
                dimmed_ranges.push((b, span.advances.len(), crate::theme::FOCUS_DIM));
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
    if let Some(span) = span {
        if span.rtl || text.chars().any(plinth_render::needs_shaping) {
            if dimmed_ranges.is_empty() {
                frame.directional_text(
                    font,
                    faux,
                    size,
                    (left + x, top + baseline),
                    text,
                    &span.advances,
                    span.rtl,
                    draw_color,
                    area,
                );
            } else {
                draw_dimmed_directional(
                    frame,
                    (font, faux, size),
                    (left + x, top + baseline),
                    text,
                    span,
                    (draw_color, &dimmed_ranges),
                    area,
                );
            }
        } else if dimmed_ranges.is_empty() {
            frame.text_faux_advances(
                font,
                faux,
                size,
                left + x,
                top + baseline,
                text,
                &span.advances,
                span.lead_shift,
                draw_color,
                area,
            );
        } else {
            draw_dimmed_text_slices(
                frame,
                (font, faux, size),
                (left + x, top + baseline),
                text,
                (&span.advances, span.lead_shift),
                (draw_color, &dimmed_ranges),
                area,
            );
        }
    } else {
        frame.text_faux(
            font,
            faux,
            size,
            left + x,
            top + baseline,
            text,
            draw_color,
            area,
        );
    }
    for (r, style) in span_overlays {
        draw_mark_overlay(frame, r, style, area);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_control_item(
    frame: &mut Frame<'_>,
    p: &Palette,
    r: Rect,
    handle: &PropertyControl,
    property_hover: bool,
    hovered_property: Option<usize>,
    active_property: Option<usize>,
    mouse: (f32, f32),
    area: Rect,
    hits: &mut Hits,
) {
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
    code: (Rect, &std::sync::Arc<str>, &str, Option<u32>, bool),
    area: Rect,
    hits: &mut Hits,
) {
    let (r, text, lang, fence, diagram) = code;
    let p = ctx.palette;
    let mouse = ctx.mouse;
    hits.markdown_codes.push(r);
    let start = ctx.laid.block_range(block_idx).map_or(0, |br| br.start);
    let source = start + fence.unwrap_or_default() as usize;
    let can_pick = fence.is_some() && ctx.can_pick_code_lang;
    let open = can_pick && ctx.md.suggest.code_badge == Some(source);
    let copied = ctx.md.copied_code.is_some_and(|(key, _)| key == source);
    let button = plinth_typeset::code_copy_button(r);
    let over = |rect: Rect| rect.contains(mouse.0, mouse.1) && area.contains(mouse.0, mouse.1);
    // 悬浮条跨过上边缘，指针移到外侧半段时仍需保持可见。
    if !open && !copied && !over(r) && !over(Rect::new(r.x, button.y, r.w, button.h)) {
        return;
    }
    if button.x < r.x || button.bottom() <= area.y {
        return;
    }
    let expand = Rect {
        x: button.x - button.w,
        ..button
    };
    let show_expand = diagram && expand.x >= r.x;
    let left = if show_expand { expand.x } else { button.x };
    let label = if lang.is_empty() {
        t!("preview-markdown-code-plain")
    } else if lang.eq_ignore_ascii_case("mermaid") {
        "Mermaid"
    } else {
        plinth_syntax::resolve_fence(lang).map_or(lang, |l| l.name)
    };
    let size = ctx.label_size;
    let padding = if can_pick { 28.0 } else { 16.0 };
    let room = (left - r.x - 11.0 - padding).min(160.0);
    let label = crate::view::ellipsize(frame, label, size, room.max(0.0));
    let width = (frame.measure(FontKind::Ui, size, &label) + padding).ceil();
    let badge = (room >= size && (can_pick || !lang.is_empty()))
        .then(|| Rect::new(left - width - 3.0, button.y, width, button.h));
    let x = badge.map_or(left, |b| b.x);
    let strip = Rect::new(x, button.y, button.right() - x, button.h);
    super::draw_capsule(frame, p, strip.inset(-2.0, -2.0), 9.0, area);
    let cy = button.y + button.h * 0.5;
    let ink = |frame: &mut Frame<'_>, rect: Rect, active: bool| {
        if active {
            let hover = &p.popup_ui.controls.ghost.hover;
            frame.rect_clipped(rect, hover.background, 6.0, area);
            hover.foreground
        } else {
            p.text_muted
        }
    };
    if let Some(b) = badge {
        let color = ink(frame, b, can_pick && (open || over(b)));
        frame.text(
            FontKind::Ui,
            size,
            b.x + 8.0,
            cy + size * 0.35,
            &label,
            color,
            area,
        );
        frame.rect_clipped(
            Rect::new(left - 2.0, cy - 6.0, 1.0, 12.0),
            p.separator,
            0.0,
            area,
        );
        if can_pick {
            icons::chevron(
                frame,
                (b.right() - 10.0, cy),
                7.0,
                icons::Direction::Down,
                color,
                area,
            );
            hits.push_control(
                b,
                ControlHandle::CodeLanguageBadge(ByteOffset::range(source..source)),
            );
        }
    }
    let center = (button.x + button.w * 0.5, cy);
    let color = ink(frame, button, over(button));
    if copied {
        icons::check(frame, center, 12.0, p.accent, area);
    } else {
        icons::copy(frame, center, color, area);
    }
    hits.markdown_copy.insert(
        hits.markdown_links.len(),
        (source, std::sync::Arc::clone(text)),
    );
    hits.markdown_links.push((button, COPY.to_owned()));
    if show_expand {
        let color = ink(frame, expand, over(expand));
        icons::expand(frame, (expand.x + expand.w * 0.5, cy), color, area);
        hits.markdown_links.push((expand, EXPAND.to_owned()));
        hits.markdown_expand = Some(std::sync::Arc::clone(text));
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
    if checked {
        frame.rect_clipped(r, p.accent, 3.0, clip);
        let (x, y, w, h) = (r.x, r.y, r.w, r.h);
        let mark = [
            Stroke::Line(x + w * 0.26, y + h * 0.52, x + w * 0.43, y + h * 0.69),
            Stroke::Line(x + w * 0.43, y + h * 0.69, x + w * 0.75, y + h * 0.33),
        ];
        frame.stroke(&mark, 1.5, p.text_on_accent, clip);
    } else {
        frame.rect_clipped(r, p.text_muted.alpha(0.6), 3.0, clip);
        frame.rect_clipped(r.inset(1.0, 1.0), p.editor_bg, 2.0, clip);
    }
}
