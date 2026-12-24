//! 实时 Markdown 左侧块级手柄、临时块选区高亮、弹簧让位占位槽、悬浮卡片与边缘框选绘制。

use std::ops::Range;

use plinth_preview::markdown::blocks::{BlockUnitKind, scan_block_units};
use plinth_preview::markdown::{Block, Markdown};
use plinth_render::{Color, FontKind, Frame, Metrics, Rect, Stroke, rounded_outline};
use plinth_typeset::Item;

use super::decorations::draw_plain;
use super::items::draw_check;
use super::line_numbers::number_room;
use crate::app::App;
use crate::app::preview::markdown::BlockMotion;
use crate::app::preview::markdown::block_drag_fx::CARD_MAX_HEIGHT;
use crate::app::preview::markdown::block_ops::BlockHit;
use crate::app::preview::markdown::laid::Laid;
use crate::theme::Palette;

const BAR_W_START: f32 = 2.5;
const BAR_W_END: f32 = 1.8;
const HANDLE_TEXT_SAFE_GAP: f32 = 6.0;
const TOP_HANDLE_W: f32 = 16.0;
const NESTED_HANDLE_W: f32 = 12.0;
const CARD_PAD_X: f32 = 8.0;
const CARD_PAD_Y: f32 = 6.0;
const CARD_RADIUS: f32 = 8.0;

/// 拖拽或归位阶段单个单元在块绘制期间的显隐与位移计划。
#[derive(Clone, Debug)]
pub(super) struct DragUnitPaint {
    pub(super) block_index: usize,
    pub(super) range: Range<usize>,
    pub(super) rect: Rect,
    pub(super) top_block: bool,
    pub(super) hidden: bool,
    pub(super) offset: (f32, f32),
}

/// 传给 [`super::items::draw_blocks`] 的按单元位移与隐藏清单。
#[derive(Default)]
pub(super) struct DragPaintPlan {
    units: Vec<DragUnitPaint>,
}

impl DragPaintPlan {
    pub(super) fn units_for_block(
        &self,
        block_index: usize,
    ) -> impl Iterator<Item = &DragUnitPaint> {
        self.units
            .iter()
            .filter(move |u| u.block_index == block_index)
    }

    pub(super) fn max_abs_dy(&self, block_index: usize) -> f32 {
        self.units_for_block(block_index)
            .map(|u| u.offset.1.abs())
            .fold(0.0_f32, f32::max)
    }
}

/// 确定块内单个 `Item` 归属的单元（优先原文偏移，其次未偏移屏幕纵坐标中心；嵌套时取最小范围）。
pub(super) fn item_unit_index(
    item: &Item,
    block_start: usize,
    block_top: f32,
    units: &[&DragUnitPaint],
) -> Option<usize> {
    if units.is_empty() {
        return None;
    }
    if units.len() == 1 && units[0].top_block {
        return Some(0);
    }

    if let Some(rel) = item_source_offset(item) {
        let abs = block_start.saturating_add(rel);
        let mut best: Option<(usize, usize)> = None;
        for (idx, u) in units.iter().enumerate() {
            if u.range.start <= abs && abs < u.range.end {
                let len = u.range.len();
                if best.is_none_or(|(_, best_len)| len < best_len) {
                    best = Some((idx, len));
                }
            }
        }
        if let Some((idx, _)) = best {
            return Some(idx);
        }
    }

    let cy = block_top + item_local_center_y(item)?;
    let mut best_inside: Option<(usize, usize)> = None;
    for (idx, u) in units.iter().enumerate() {
        if cy >= u.rect.y - 4.0 && cy <= u.rect.bottom() + 4.0 {
            let len = u.range.len();
            if best_inside.is_none_or(|(_, best_len)| len < best_len) {
                best_inside = Some((idx, len));
            }
        }
    }
    if let Some((idx, _)) = best_inside {
        return Some(idx);
    }

    units
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            let da = (cy - (a.rect.y + a.rect.h * 0.5)).abs();
            let db = (cy - (b.rect.y + b.rect.h * 0.5)).abs();
            da.total_cmp(&db)
        })
        .map(|(idx, _)| idx)
}

fn item_source_offset(item: &Item) -> Option<usize> {
    match item {
        Item::Text {
            span: Some(span), ..
        } => span.source.map(|s| s as usize),
        Item::Check { source, .. } => Some(*source as usize),
        Item::Spot {
            at: (_, source), ..
        } => Some(*source as usize),
        Item::Image {
            at: Some((_, source)),
            ..
        } => Some(*source as usize),
        _ => None,
    }
}

fn item_local_center_y(item: &Item) -> Option<f32> {
    match item {
        Item::Text { baseline, size, .. } => Some(baseline - size * 0.36),
        Item::Fill { rect, .. }
        | Item::Corners { rect, .. }
        | Item::Image { rect, .. }
        | Item::RemoteImage { rect, .. }
        | Item::Control { rect, .. }
        | Item::Link { rect, .. }
        | Item::Check { rect, .. }
        | Item::Table { rect, .. }
        | Item::Spot { rect, .. }
        | Item::Code { rect, .. } => Some(rect.y + rect.h * 0.5),
        Item::Path { strokes, .. } => {
            let mut min_y = f32::INFINITY;
            let mut max_y = f32::NEG_INFINITY;
            for s in strokes.iter() {
                match *s {
                    Stroke::Line(_, y0, _, y1) => {
                        min_y = min_y.min(y0.min(y1));
                        max_y = max_y.max(y0.max(y1));
                    }
                    Stroke::Circle(_, y, r) | Stroke::Arc(_, y, r, _, _) => {
                        min_y = min_y.min(y - r);
                        max_y = max_y.max(y + r);
                    }
                }
            }
            min_y.is_finite().then_some((min_y + max_y) * 0.5)
        }
        Item::Polygon { points, .. } => {
            let mut min_y = f32::INFINITY;
            let mut max_y = f32::NEG_INFINITY;
            for &(_, y) in points.iter() {
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
            min_y.is_finite().then_some((min_y + max_y) * 0.5)
        }
    }
}

pub(super) struct PrepareDragInput<'a> {
    pub parsed: &'a Markdown,
    pub laid: &'a Laid,
    pub motion: Option<&'a BlockMotion>,
    pub area: Rect,
    pub left: f32,
    pub origin_y: f32,
    pub live_caret: Option<usize>,
    pub live_selection: Option<(usize, usize)>,
}

/// 在块绘制之前收集块/列表项命中框、推进拖拽与归位弹簧，并在正文底层绘制等高灰色占位槽。
pub(super) fn prepare(
    app: &mut App,
    frame: &mut Frame<'_>,
    input: PrepareDragInput<'_>,
) -> Option<DragPaintPlan> {
    let PrepareDragInput {
        parsed,
        laid,
        motion,
        area,
        left,
        origin_y,
        live_caret,
        live_selection,
    } = input;
    if !app.markdown_live() {
        app.preview.markdown.blocks.hits.clear();
        app.preview.markdown.blocks.body_x = None;
        return None;
    }

    let Some(doc) = app.editor.active() else {
        app.preview.markdown.blocks.hits.clear();
        app.preview.markdown.blocks.body_x = None;
        return None;
    };
    let rope = doc.text().rope()?;
    if !app.preview.markdown.is_checked(doc) || parsed.len != rope.len_bytes() {
        // 解析与原文版本追平前先保持已有命中框或等待下一帧，防止偏移错乱。
        return None;
    }

    let (doc_id, doc_rev) = (doc.id, doc.revision);
    let body_w = laid.key.width;
    let body_left = left;
    let reserved = if app.markdown_line_numbers_on() {
        number_room(app, frame)
    } else {
        0.0
    };
    let outline_right = app.outline_left_exclusion_x();

    let mut hits = Vec::new();
    let first_vis = laid.first_visible_block(origin_y, area.y).saturating_sub(2);
    let max_bottom = area.bottom() + 180.0;
    let skip_first = parsed.properties.is_some();
    let base = app.markdown_base_size();
    let line_height = app.markdown_line_height();
    let body_metrics = frame.metrics(FontKind::Body, base);
    let fallback_offset = base * 0.7;
    let list_indent = base * app.theme_variant().style.list_indent.unwrap_or(1.5);
    let eff_gap = base
        * app
            .theme_variant()
            .style
            .list_gap
            .unwrap_or(0.5)
            .min(app.markdown_paragraph_gap());
    let sel_pad_y = ((eff_gap - 3.0) * 0.5).clamp(1.0, 2.5);

    for b in first_vis..laid.block_count().min(parsed.blocks.len()) {
        if skip_first && b == 0 {
            continue;
        }
        let Some(block_range) = parsed.ranges.get(b) else {
            continue;
        };
        if block_range.is_empty() || block_range.end > rope.len_bytes() {
            continue;
        }
        let motion_offset = motion.map_or(0.0, |m| m.offset(b));
        let block_top = origin_y + laid.top(b) + motion_offset;
        if block_top > max_bottom {
            break;
        }
        let Some(lb) = laid.block_at(b) else {
            continue;
        };
        let is_rule = matches!(parsed.blocks[b], Block::Rule(_));
        let block_h = lb.height.max(base * 1.4);

        let line_idx = rope.byte_to_line(block_range.start);
        let slice_base = rope.line_to_byte(line_idx);
        let slice_end = rope.byte_to_char(block_range.end);
        let slice_end_byte = rope.char_to_byte(slice_end);
        let slice = rope.byte_slice(slice_base..slice_end_byte).to_string();

        let units = scan_block_units(&slice, slice_base, b, &parsed.blocks[b], block_range);
        let has_list_items = units
            .iter()
            .any(|u| matches!(u.kind, BlockUnitKind::ListItem { .. }));
        let item_index =
            has_list_items.then(|| BlockItemIndex::build(lb.items(), base, list_indent));

        for unit in units {
            let (rect, _first_center_y, visual_left) = compute_unit_box(
                &unit,
                block_range.start,
                lb.items(),
                item_index.as_ref(),
                frame,
                UnitBoxLayout {
                    body_left,
                    body_w,
                    block_top,
                    block_h,
                    raw_h: lb.height,
                    fallback_offset,
                    list_indent,
                    base,
                    line_height,
                    body_metrics,
                    is_rule,
                },
            );
            if rect.bottom() < area.y - 60.0 || rect.y > max_bottom {
                continue;
            }
            let (hit_left, hit_right) = if unit.list_depth > 0 {
                let ideal_right = visual_left - HANDLE_TEXT_SAFE_GAP;
                let ideal_left = ideal_right - NESTED_HANDLE_W;
                let parent_safe_left = (visual_left - list_indent + 2.0).max(area.x + 1.0);
                let hit_left = ideal_left.max(parent_safe_left).min(ideal_right - 4.0);
                let hit_right = (hit_left + NESTED_HANDLE_W)
                    .min(visual_left - 2.0)
                    .max(hit_left + 4.0);
                (hit_left, hit_right)
            } else {
                let content_left = visual_left - reserved;
                let ideal_right = content_left - HANDLE_TEXT_SAFE_GAP;
                let ideal_left = ideal_right - TOP_HANDLE_W;
                let min_left = (area.x + 1.0).max(outline_right);
                if ideal_left >= min_left {
                    (ideal_left, ideal_right)
                } else {
                    let hit_left = min_left.min(ideal_right - 4.0).max(area.x + 1.0);
                    let hit_right = (hit_left + TOP_HANDLE_W)
                        .min(content_left - 2.0)
                        .max(hit_left + 4.0);
                    (hit_left, hit_right)
                }
            };
            let bar_cx = ((hit_left + hit_right) * 0.5).round();
            let handle = Rect::new(
                hit_left,
                rect.y,
                (hit_right - hit_left).max(4.0),
                rect.h.max(20.0),
            );
            hits.push(BlockHit {
                unit,
                rect,
                handle,
                bar_x: bar_cx,
            });
        }
    }

    let _ = (live_caret, live_selection);
    let animate = app.motion_on(plinth_config::Motion::Reorder);
    let palette = app.palette.clone();
    let sel = app.active_block_selection();
    let state = &mut app.preview.markdown.blocks;
    state.body_x = Some((body_left, body_left + body_w));
    state.hits = hits;
    state.fx.step(
        state.drag.as_ref(),
        &state.hits,
        (doc_id, doc_rev, body_left, body_w, animate),
    );
    let dragging_now = state.drag.as_ref().is_some_and(|d| d.dragging);
    if state.handle_hover_ready() {
        state.hover_shown = true;
    }
    let active_handle = state
        .handle_hover_ready()
        .then(|| state.hover_unit.clone())
        .flatten();
    state.fx.step_handle_reveals(
        active_handle.as_ref(),
        crate::app::preview::markdown::block_drag_fx::HandleRevealStep {
            dragging: dragging_now,
            animate,
        },
    );
    // 1. 临时块选区柔和圆角底色（画在正文下方，不画外框和左竖条）。
    if let Some(sel) = &sel {
        let tint = palette.accent.alpha(if palette.dark { 0.17 } else { 0.12 });
        for hit in &state.hits {
            let hidden_by_drag = dragging_now
                && state
                    .drag
                    .as_ref()
                    .is_some_and(|d| d.ranges.contains(&hit.unit.range));
            if sel.contains(&hit.unit.range) && !hidden_by_drag {
                let r = hit.rect.inset(-6.0, -sel_pad_y);
                frame.rect_clipped(r, tint, 6.0, area);
            }
        }
    }

    // 2. 拖拽进行中在正文下方绘制等高灰色占位槽。
    if dragging_now && let Some(slot_rect) = state.fx.slot_rect() {
        let slot_fill = palette.text.alpha(if palette.dark { 0.08 } else { 0.055 });
        let slot_box = slot_rect.inset(-4.0, -2.0);
        frame.rect_clipped(slot_box, slot_fill, 6.0, area);
    }

    let mut paint_units = Vec::new();
    let mut any_effect = false;
    for hit in &state.hits {
        let (hidden, offset) = state
            .fx
            .unit_paint_state(state.drag.as_ref(), &hit.unit.range);
        if hidden || offset.0.abs() > 0.05 || offset.1.abs() > 0.05 {
            any_effect = true;
        }
        paint_units.push(DragUnitPaint {
            block_index: hit.unit.block_index,
            range: hit.unit.range.clone(),
            rect: hit.rect,
            top_block: matches!(hit.unit.kind, BlockUnitKind::TopBlock),
            hidden,
            offset,
        });
    }

    any_effect.then_some(DragPaintPlan { units: paint_units })
}

struct BlockItemIndex<'a> {
    sourced: Vec<(usize, &'a Item)>,
    containers: Vec<Rect>,
}

impl<'a> BlockItemIndex<'a> {
    fn build(items: &'a [Item], base: f32, list_indent: f32) -> Self {
        let mut sourced = Vec::new();
        let mut containers = Vec::new();
        for item in items {
            if let Some(src) = item_source_offset(item) {
                sourced.push((src, item));
            }
            match item {
                Item::Fill { rect, .. }
                | Item::Corners { rect, .. }
                | Item::Code { rect, .. }
                | Item::Table { rect, .. }
                    if rect.h >= base * 0.8 && rect.x >= list_indent * 0.5 =>
                {
                    containers.push(*rect);
                }
                _ => {}
            }
        }
        sourced.sort_unstable_by_key(|&(src, _)| src);
        Self {
            sourced,
            containers,
        }
    }
}

#[derive(Clone, Copy)]
struct UnitBoxLayout {
    body_left: f32,
    body_w: f32,
    block_top: f32,
    block_h: f32,
    raw_h: f32,
    fallback_offset: f32,
    list_indent: f32,
    base: f32,
    line_height: f32,
    body_metrics: Metrics,
    is_rule: bool,
}

fn compute_unit_box(
    unit: &plinth_preview::markdown::blocks::BlockUnit,
    block_start: usize,
    items: &[Item],
    item_index: Option<&BlockItemIndex<'_>>,
    frame: &Frame<'_>,
    layout: UnitBoxLayout,
) -> (Rect, f32, f32) {
    let UnitBoxLayout {
        body_left,
        body_w,
        block_top,
        block_h,
        raw_h,
        fallback_offset,
        list_indent,
        base,
        line_height,
        body_metrics,
        is_rule,
    } = layout;
    let first_top_center = || -> f32 {
        items
            .iter()
            .find_map(|item| match item {
                Item::Text { baseline, size, .. } => Some(block_top + baseline - size * 0.36),
                Item::Check { rect, .. } => Some(block_top + rect.y + rect.h * 0.5),
                _ => None,
            })
            .unwrap_or(block_top + fallback_offset)
    };

    if matches!(unit.kind, BlockUnitKind::TopBlock) {
        if is_rule {
            let cy = block_top + raw_h * 0.5;
            return (Rect::new(body_left, cy - 5.0, body_w, 10.0), cy, body_left);
        }
        return (
            Rect::new(body_left, block_top, body_w, block_h),
            first_top_center(),
            body_left,
        );
    }

    let rel_start = unit.range.start.saturating_sub(block_start);
    let rel_end = unit
        .range
        .end
        .saturating_sub(block_start)
        .max(rel_start + 1);
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut first_center = None;

    if let Some(index) = item_index {
        let start_idx = index.sourced.partition_point(|&(src, _)| src < rel_start);
        for &(src, item) in &index.sourced[start_idx..] {
            if src >= rel_end {
                break;
            }
            let (top, bottom, center) = match item {
                Item::Text {
                    baseline,
                    font,
                    size,
                    ..
                } => {
                    let m = if *font == FontKind::Body && (*size - base).abs() <= 0.01 {
                        body_metrics
                    } else {
                        frame.metrics(*font, *size)
                    };
                    let line_h = (*size * line_height).max(m.ascent + m.descent);
                    let half = ((line_h - m.ascent - m.descent) / 2.0).max(0.0);
                    let t = block_top + baseline - (m.ascent + half);
                    let b = block_top + baseline + (m.descent + half);
                    let c = block_top + baseline - size * 0.36;
                    (t, b, c)
                }
                Item::Check { rect, .. } => (
                    block_top + rect.y - 2.0,
                    block_top + rect.bottom() + 2.0,
                    block_top + rect.y + rect.h * 0.5,
                ),
                Item::Spot { rect, .. } | Item::Image { rect, .. } => (
                    block_top + rect.y,
                    block_top + rect.bottom(),
                    block_top + rect.y + rect.h * 0.5,
                ),
                _ => continue,
            };
            min_y = min_y.min(top);
            max_y = max_y.max(bottom);
            if first_center.is_none() {
                first_center = Some(center);
            }
        }
    }

    if min_y.is_finite() && max_y > min_y {
        let indent_x = (unit.list_depth as f32 * list_indent).min(body_w * 0.35);
        let visual_left = body_left + indent_x;
        let container_min_x = indent_x + list_indent * 0.5;
        if let Some(index) = item_index {
            for rect in &index.containers {
                if rect.x < container_min_x {
                    continue;
                }
                let item_top = block_top + rect.y;
                let item_bottom = block_top + rect.bottom();
                if item_bottom >= min_y - 2.0 && item_top <= max_y + 2.0 {
                    min_y = min_y.min(item_top);
                    max_y = max_y.max(item_bottom);
                }
            }
        }
        min_y = min_y.max(block_top);
        max_y = max_y.min(block_top + block_h);
        (
            Rect::new(
                visual_left,
                min_y,
                (body_w - indent_x).max(20.0),
                (max_y - min_y).max(1.0),
            ),
            first_center.unwrap_or(min_y + fallback_offset * 0.6),
            visual_left,
        )
    } else {
        (
            Rect::new(body_left, block_top, body_w, block_h),
            first_top_center(),
            body_left,
        )
    }
}

/// 在块绘制之后叠加悬浮卡片、响应式胶囊手柄与边距框选。
pub(super) fn draw_overlays(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    left: f32,
    origin_y: f32,
) {
    if !app.markdown_live() {
        return;
    }

    let p = app.palette.clone();
    let sel = app.active_block_selection();
    let dragging_now = app
        .preview
        .markdown
        .blocks
        .drag
        .as_ref()
        .is_some_and(|d| d.dragging);

    // 1. 拖动时绘出跟手悬浮卡片（使用原排好版的 Item，带阴影与圆角边框）。
    if dragging_now {
        draw_floating_drag_card(app, frame, &p, area, left, origin_y);
    } else {
        app.preview.markdown.blocks.fx.card_rect = None;
    }

    // 2. 仅在鼠标悬停到左侧拖拽区域时，从顶部零高度平滑向下伸展并略微收细，离开则平滑收回。
    let state = &app.preview.markdown.blocks;
    if !dragging_now {
        for hit in &state.hits {
            let t = state.fx.handle_reveal(&hit.unit.range);
            if t <= 0.002 {
                continue;
            }
            let t = t.clamp(0.0, 1.0);
            let top = (hit.rect.y + 2.0).round();
            let bottom = (hit.rect.bottom() - 2.0).round();
            let full_h = (bottom - top).max(16.0);
            let w = BAR_W_START + (BAR_W_END - BAR_W_START) * t;
            let h = (full_h * t).max(w);
            let bar_cx = hit.bar_x;
            let bar = Rect::new(bar_cx - w * 0.5, top, w, h);
            if bar.bottom() < area.y || bar.y > area.bottom() {
                continue;
            }
            let alpha_scale = (t / 0.30).clamp(0.0, 1.0);
            let is_selected = sel.as_ref().is_some_and(|s| s.contains(&hit.unit.range));
            let base_color = if is_selected {
                p.accent.alpha(if p.dark { 0.85 } else { 0.78 })
            } else {
                p.text_muted.alpha(if p.dark { 0.76 } else { 0.66 })
            };
            let color = base_color.alpha(base_color.a * alpha_scale);
            frame.rect_clipped(bar, color, w * 0.5, area);
        }
    }

    // 3. 空白边距拖选矩形框。
    if let Some(marquee) = &state.marquee
        && marquee.active
    {
        let rect = marquee.rect(origin_y);
        let fill = p.accent.alpha(if p.dark { 0.14 } else { 0.08 });
        let border = p.accent.alpha(0.45);
        frame.rect_clipped(rect, fill, 3.0, area);
        frame.stroke(
            &[
                Stroke::Line(rect.x, rect.y, rect.right(), rect.y),
                Stroke::Line(rect.right(), rect.y, rect.right(), rect.bottom()),
                Stroke::Line(rect.right(), rect.bottom(), rect.x, rect.bottom()),
                Stroke::Line(rect.x, rect.bottom(), rect.x, rect.y),
            ],
            1.0,
            border,
            area,
        );
    }
}

fn draw_floating_drag_card(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &Palette,
    area: Rect,
    left: f32,
    origin_y: f32,
) {
    let md = &app.preview.markdown;
    let Some(drag) = md.blocks.drag.as_ref().filter(|d| d.dragging) else {
        return;
    };
    let Some(src_rect) = md.blocks.fx.src_rect else {
        return;
    };
    let (grab_dx, grab_dy) = md.blocks.fx.grab_offset.unwrap_or((16.0, 14.0));
    let content_x = drag.current.0 - grab_dx;
    let content_y = drag.current.1 - grab_dy;
    let card_h = (src_rect.h + CARD_PAD_Y * 2.0).min(CARD_MAX_HEIGHT);
    let card_rect = Rect::new(
        content_x - CARD_PAD_X,
        content_y - CARD_PAD_Y,
        src_rect.w + CARD_PAD_X * 2.0,
        card_h,
    );

    let covered = frame.covered(card_rect, CARD_RADIUS);
    let shadow_color = Color::hex(0x000000).alpha(if p.dark { 0.41 } else { 0.14 });
    frame.shadow(
        card_rect,
        CARD_RADIUS,
        16.0,
        4.0,
        shadow_color,
        Some(covered),
    );

    let card_bg = if p.dark { p.popup_bg } else { p.editor_bg };
    frame.rect_clipped(card_rect, card_bg, CARD_RADIUS, area);
    frame.stroke(
        &rounded_outline(
            card_rect.x,
            card_rect.y,
            card_rect.w,
            card_rect.h,
            CARD_RADIUS,
        ),
        1.0,
        p.text_muted.alpha(if p.dark { 0.30 } else { 0.18 }),
        area,
    );

    let shift_x = content_x - src_rect.x;
    let shift_y = content_y - src_rect.y;
    let content_clip = card_rect.inset(2.0, 2.0).intersect(area);

    if let Some(laid) = md.session.layout.as_ref() {
        let mut block_units: Vec<DragUnitPaint> = Vec::new();
        for hit in &md.blocks.hits {
            let is_dragged = drag
                .ranges
                .iter()
                .any(|dr| dr.start <= hit.unit.range.start && hit.unit.range.end <= dr.end);
            block_units.push(DragUnitPaint {
                block_index: hit.unit.block_index,
                range: hit.unit.range.clone(),
                rect: hit.rect,
                top_block: matches!(hit.unit.kind, BlockUnitKind::TopBlock),
                hidden: is_dragged,
                offset: (0.0, 0.0),
            });
        }

        let motion = md.motion.as_ref();
        for (i, laid_top, block) in laid.iter_blocks() {
            let units_for_b: Vec<&DragUnitPaint> =
                block_units.iter().filter(|u| u.block_index == i).collect();
            if units_for_b.is_empty() || !units_for_b.iter().any(|u| u.hidden) {
                continue;
            }
            let motion_offset = motion.map_or(0.0, |m| m.offset(i));
            let block_top = origin_y + laid_top + motion_offset;
            let block_start = laid.block_range(i).map_or(0, |r| r.start);
            let draw_left = left + shift_x;
            let draw_top = block_top + shift_y;

            let mut owned_items = Vec::new();
            for item in block.items() {
                let belongs = item_unit_index(item, block_start, block_top, &units_for_b)
                    .is_some_and(|idx| units_for_b[idx].hidden);
                if !belongs {
                    continue;
                }
                match item {
                    Item::Check { rect, checked, .. } => {
                        let r = Rect::new(draw_left + rect.x, draw_top + rect.y, rect.w, rect.h);
                        draw_check(frame, p, r, *checked, content_clip);
                    }
                    Item::Path {
                        strokes,
                        width,
                        color,
                        ..
                    } => {
                        let moved: Vec<Stroke> = strokes
                            .iter()
                            .map(|&s| plinth_typeset::shift(s, draw_left, draw_top))
                            .collect();
                        frame.stroke(&moved, *width, *color, content_clip);
                    }
                    Item::Polygon { points, color, .. } => {
                        let moved: Vec<(f32, f32)> = points
                            .iter()
                            .map(|&(x, y)| (x + draw_left, y + draw_top))
                            .collect();
                        frame.polygon(&moved, *color, content_clip);
                    }
                    Item::RemoteImage { rect, state, alt } => {
                        let r = Rect::new(draw_left + rect.x, draw_top + rect.y, rect.w, rect.h);
                        super::remote_image::draw(frame, p, r, content_clip, state, alt, false);
                    }
                    Item::Image { rect, path, .. } => {
                        let r = Rect::new(draw_left + rect.x, draw_top + rect.y, rect.w, rect.h);
                        super::items::draw_cached_image(frame, md, path, r, content_clip, true);
                    }
                    Item::Text { .. } | Item::Fill { .. } | Item::Corners { .. } => {
                        owned_items.push(item.clone());
                    }
                    _ => {}
                }
            }
            if !owned_items.is_empty() {
                draw_plain(frame, &owned_items, (draw_left, draw_top), content_clip);
            }
        }
    }

    if drag.ranges.len() > 1 {
        let badge = format!("{}", drag.ranges.len());
        let label_size = (app.fonts.ui_small - 0.5).max(10.0);
        let tw = frame.measure(FontKind::Ui, label_size, &badge);
        let pill_w = (tw + 12.0).max(20.0);
        let pill_h = 18.0;
        let pill = Rect::new(
            card_rect.right() - pill_w - 6.0,
            card_rect.y + 6.0,
            pill_w,
            pill_h,
        );
        frame.rect_clipped(pill, p.accent, pill_h * 0.5, area);
        let tx = pill.x + (pill.w - tw) * 0.5;
        let ty = crate::view::ui_baseline(app, pill, label_size);
        frame.text(
            FontKind::Ui,
            label_size,
            tx,
            ty,
            &badge,
            p.text_on_accent,
            area,
        );
    }

    app.preview.markdown.blocks.fx.card_rect = Some(card_rect);
}
