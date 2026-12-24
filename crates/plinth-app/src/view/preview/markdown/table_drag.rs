//! Markdown 表格行/列拖拽的占位灰槽绘制、单元格弹簧让位归类与抬起浮卡渲染。

use plinth_render::{Color, Frame, Rect, Stroke};
use plinth_typeset::Item;

use super::decorations::draw_plain;
use super::items::draw_check;
use super::table::{draw_dots, draw_row_col_pill_handle};
use crate::app::App;
use crate::app::preview::markdown::laid::Laid;
use crate::app::preview::markdown::table::{col_pill_rect, row_pill_rect};
use crate::app::preview::markdown::table_drag_fx::{
    COL_CARD_PAD, ROW_CARD_PAD, TableLayoutGeometry,
};
use crate::app::preview::markdown::{BlockMotion, MarkdownPreview};
use crate::theme::Palette;

const SLOT_RADIUS: f32 = 4.0;
const CARD_RADIUS: f32 = 8.0;

#[derive(Clone, Copy, Debug)]
pub(super) enum TableItemRole {
    Static,
    SkipDivider,
    Hidden,
    Glide,
    Shift(f32, f32),
}

#[derive(Clone, Debug)]
pub(super) struct TableDragPaintPlan {
    pub(super) block_index: usize,
    pub(super) is_row: bool,
    pub(super) hidden_index: Option<usize>,
    pub(super) glide_index: Option<usize>,
    pub(super) glide_offset: (f32, f32),
    pub(super) table_local: Rect,
    pub(super) row_ys: Vec<f32>,
    pub(super) col_xs: Vec<f32>,
    pub(super) shifts: Vec<f32>,
    pub(super) line_color: Option<Color>,
    pub(super) has_grid_cols: bool,
    pub(super) header_color: Option<Color>,
    /// 拖动中的占位灰槽（窗口坐标）；归位阶段为 `None`。
    pub(super) slot: Option<Rect>,
}

struct TableLayoutInfo {
    table_local: Rect,
    cols: Vec<f32>,
    rows: Vec<f32>,
    row_ys: Vec<f32>,
    col_xs: Vec<f32>,
    scroll_off: f32,
    strip_local: Option<Rect>,
    line_color: Option<Color>,
    has_grid_cols: bool,
    header_color: Option<Color>,
}

fn find_table_info(laid: &Laid, block_index: usize) -> Option<TableLayoutInfo> {
    let block = laid.block_at(block_index)?;
    let items = block.items();
    let (table_item_idx, table_local, cols, rows) =
        items.iter().enumerate().find_map(|(k, item)| match item {
            Item::Table {
                rect, cols, rows, ..
            } => Some((k, *rect, cols.to_vec(), rows.to_vec())),
            _ => None,
        })?;

    let row_ys = local_boundaries(table_local.y, &rows);
    let col_xs = local_boundaries(table_local.x, &cols);
    let (scroll_off, strip_local) = laid.shift(block_index, table_item_idx);

    let mut line_color = None;
    let mut has_grid_cols = false;
    let mut header_color = None;
    for item in items {
        match item {
            Item::Fill { rect, color, .. } if rect.w >= table_local.w - 4.0 && rect.h <= 1.5 => {
                if line_color.is_none() {
                    line_color = Some(*color);
                }
            }
            Item::Fill { rect, color, .. } if rect.h >= table_local.h - 4.0 && rect.w <= 1.5 => {
                has_grid_cols = true;
                if line_color.is_none() {
                    line_color = Some(*color);
                }
            }
            Item::Corners { rect, color, .. } if rect.w >= table_local.w - 4.0 => {
                header_color = Some(*color);
            }
            _ => {}
        }
    }

    Some(TableLayoutInfo {
        table_local,
        cols,
        rows,
        row_ys,
        col_xs,
        scroll_off,
        strip_local,
        line_color,
        has_grid_cols,
        header_color,
    })
}

fn local_boundaries(start: f32, sizes: &[f32]) -> Vec<f32> {
    let mut out = Vec::with_capacity(sizes.len() + 1);
    let mut cur = start;
    out.push(cur);
    for &s in sizes {
        cur += s;
        out.push(cur);
    }
    out
}

fn cell_index(center: f32, bounds: &[f32]) -> usize {
    let count = bounds.len().saturating_sub(1);
    if count == 0 {
        return 0;
    }
    for i in 0..count {
        if center <= bounds[i + 1] {
            return i;
        }
    }
    count - 1
}

fn item_local_center(item: &Item) -> Option<(f32, f32)> {
    match item {
        Item::Text {
            x,
            baseline,
            size,
            span,
            ..
        } => {
            let w = span
                .as_ref()
                .map_or(*size * 0.5, |s| s.advances.iter().sum::<f32>());
            Some((*x + w * 0.5, baseline - size * 0.36))
        }
        Item::Fill { rect, .. }
        | Item::Corners { rect, .. }
        | Item::Image { rect, .. }
        | Item::RemoteImage { rect, .. }
        | Item::Control { rect, .. }
        | Item::Link { rect, .. }
        | Item::Check { rect, .. }
        | Item::Spot { rect, .. }
        | Item::Code { rect, .. }
        | Item::Table { rect, .. } => Some((rect.x + rect.w * 0.5, rect.y + rect.h * 0.5)),
        Item::Path { rect, .. } | Item::Polygon { rect, .. } => {
            Some((rect.x + rect.w * 0.5, rect.y + rect.h * 0.5))
        }
    }
}

/// 在块绘制之前推进表格拖拽与归位弹簧，返回本帧表格内各行（列）的位移与占位灰槽计划。
pub(super) fn prepare(
    app: &mut App,
    laid: &Laid,
    motion: Option<&BlockMotion>,
    left: f32,
    origin_y: f32,
) -> Option<TableDragPaintPlan> {
    if !app.markdown_live() {
        app.preview.markdown.table_drag_fx.clear();
        return None;
    }
    let Some(doc) = app.editor.active() else {
        app.preview.markdown.table_drag_fx.clear();
        return None;
    };
    let (doc_id, revision) = (doc.id, doc.revision);
    let animate = app.motion_on(plinth_config::Motion::TableDrag);
    if !app.preview.markdown.is_checked(doc) {
        return None;
    }

    let md = &mut app.preview.markdown;
    let active_block = md
        .table_drag
        .as_ref()
        .filter(|d| d.dragging)
        .map(|d| d.block)
        .or_else(|| md.table_drag_fx.drop_glide.as_ref().map(|g| g.block));

    let Some(block_index) = active_block else {
        md.table_drag_fx.step(None, None, animate);
        return None;
    };
    let Some(info) = find_table_info(laid, block_index) else {
        md.table_drag_fx.step(md.table_drag.as_ref(), None, animate);
        return None;
    };

    let motion_offset = motion.map_or(0.0, |m| m.offset(block_index));
    let block_top = origin_y + laid.top(block_index) + motion_offset;
    let table_screen = Rect::new(
        left - info.scroll_off + info.table_local.x,
        block_top + info.table_local.y,
        info.table_local.w,
        info.table_local.h,
    );

    md.table_drag_fx.step(
        md.table_drag.as_ref(),
        Some(TableLayoutGeometry {
            doc: doc_id,
            revision,
            block: block_index,
            rect: table_screen,
            cols: &info.cols,
            rows: &info.rows,
        }),
        animate,
    );

    if let Some(drag) = md.table_drag.as_ref().filter(|d| d.dragging) {
        return Some(TableDragPaintPlan {
            block_index,
            is_row: drag.is_row,
            hidden_index: Some(drag.from),
            glide_index: None,
            glide_offset: (0.0, 0.0),
            table_local: info.table_local,
            row_ys: info.row_ys,
            col_xs: info.col_xs,
            shifts: md.table_drag_fx.shifts.iter().map(|s| s.pos).collect(),
            line_color: info.line_color,
            has_grid_cols: info.has_grid_cols,
            header_color: info.header_color,
            slot: md.table_drag_fx.slot_rect(),
        });
    }

    if let Some(glide) = md.table_drag_fx.drop_glide.as_ref().filter(|g| {
        g.doc == doc_id
            && g.revision == revision
            && g.block == block_index
            && g.from_origin.is_none()
    }) {
        return Some(TableDragPaintPlan {
            block_index,
            is_row: glide.is_row,
            hidden_index: None,
            glide_index: Some(glide.dest_index),
            glide_offset: (glide.dx.pos, glide.dy.pos),
            table_local: info.table_local,
            row_ys: info.row_ys,
            col_xs: info.col_xs,
            shifts: vec![
                0.0;
                if glide.is_row {
                    info.rows.len()
                } else {
                    info.cols.len()
                }
            ],
            line_color: info.line_color,
            has_grid_cols: info.has_grid_cols,
            header_color: info.header_color,
            slot: None,
        });
    }

    None
}

pub(super) fn classify_item(item: &Item, plan: &TableDragPaintPlan) -> TableItemRole {
    let tw = plan.table_local.w;
    let th = plan.table_local.h;
    match item {
        Item::Table { .. } => return TableItemRole::Static,
        Item::Path { rect, .. } if (rect.w - tw).abs() <= 2.5 && (rect.h - th).abs() <= 2.5 => {
            return TableItemRole::Static;
        }
        Item::Fill { rect, .. } if rect.w >= tw - 4.0 && rect.h <= 1.5 => {
            if plan.is_row {
                let first_y = plan.row_ys.first().copied().unwrap_or(0.0);
                let last_y = plan.row_ys.last().copied().unwrap_or(0.0);
                if (rect.y - first_y).abs() <= 1.5 || (rect.y - last_y).abs() <= 1.5 {
                    return TableItemRole::Static;
                }
                return TableItemRole::SkipDivider;
            }
            return TableItemRole::Static;
        }
        Item::Fill { rect, .. } if rect.h >= th - 4.0 && rect.w <= 1.5 => {
            if plan.is_row {
                return TableItemRole::Static;
            }
            return TableItemRole::SkipDivider;
        }
        Item::Fill { rect, .. } | Item::Corners { rect, .. }
            if rect.w >= tw - 4.0 && rect.h > 4.0 && !plan.is_row =>
        {
            return TableItemRole::Static;
        }
        _ => {}
    }

    let Some((cx, cy)) = item_local_center(item) else {
        return TableItemRole::Static;
    };
    let idx = if plan.is_row {
        cell_index(cy, &plan.row_ys)
    } else {
        cell_index(cx, &plan.col_xs)
    };
    if plan.hidden_index == Some(idx) {
        return TableItemRole::Hidden;
    }
    if plan.glide_index == Some(idx) {
        return TableItemRole::Glide;
    }
    let delta = plan.shifts.get(idx).copied().unwrap_or(0.0);
    if plan.is_row {
        TableItemRole::Shift(0.0, delta)
    } else {
        TableItemRole::Shift(delta, 0.0)
    }
}

/// 在表格内部分隔线被跳过后：先画不透明的内缩占位灰槽（盖住穿过它的静态网格线与表头底色），
/// 再按当前弹簧位移重绘各行（列）的起始分隔线与灰槽两侧边线，使网格始终闭合。
pub(super) fn draw_displaced_dividers(
    frame: &mut Frame<'_>,
    p: &Palette,
    plan: &TableDragPaintPlan,
    table_left: f32,
    block_top: f32,
    clip: Rect,
) {
    let table = Rect::new(
        table_left + plan.table_local.x,
        block_top + plan.table_local.y,
        plan.table_local.w,
        plan.table_local.h,
    );
    if let Some(slot) = plan.slot {
        let inner = slot.intersect(table.inset(1.0, 1.0)).inset(2.0, 2.0);
        if inner.w > 0.0 && inner.h > 0.0 {
            let fill = crate::view::workspace::over(p.editor_bg, crate::view::drag_slot_fill(p));
            frame.rect_clipped(inner, fill, SLOT_RADIUS, clip);
        }
    }
    let Some(color) = plan.line_color else {
        return;
    };
    if plan.is_row {
        let x = table.x + 1.0;
        let w = (table.w - 2.0).max(0.0);
        let inside = |y: f32| y > table.y + 1.5 && y < table.bottom() - 1.5;
        let line = |frame: &mut Frame<'_>, y: f32| {
            if inside(y) {
                frame.rect_clipped(Rect::new(x, y.round(), w, 1.0), color, 0.0, clip);
            }
        };
        for r in 1..plan.row_ys.len().saturating_sub(1) {
            if plan.hidden_index == Some(r) {
                continue;
            }
            let dy = plan.shifts.get(r).copied().unwrap_or(0.0);
            line(frame, block_top + plan.row_ys[r] + dy);
        }
        if let Some(slot) = plan.slot {
            line(frame, slot.y);
            line(frame, slot.bottom());
        }
    } else if plan.has_grid_cols {
        let y = table.y + 1.0;
        let h = (table.h - 1.0).max(0.0);
        let inside = |x: f32| x > table.x + 1.5 && x < table.right() - 1.5;
        let line = |frame: &mut Frame<'_>, x: f32| {
            if inside(x) {
                frame.rect_clipped(Rect::new(x.round(), y, 1.0, h), color, 0.0, clip);
            }
        };
        for c in 0..plan.col_xs.len().saturating_sub(1) {
            if plan.hidden_index == Some(c) {
                continue;
            }
            let dx = plan.shifts.get(c).copied().unwrap_or(0.0);
            line(frame, table_left + plan.col_xs[c] + dx);
        }
        if let Some(slot) = plan.slot {
            line(frame, slot.x);
            line(frame, slot.right());
        }
    }
}

/// 拖动表格行或列时，绘制跟手浮起的真实内容卡片（带阴影、圆角边框与附着手柄）。
pub(super) fn draw_floating_card(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    left: f32,
    origin_y: f32,
) {
    let Some(drag) = app
        .preview
        .markdown
        .table_drag
        .as_ref()
        .filter(|d| d.dragging)
    else {
        app.preview.markdown.table_drag_fx.card_rect = None;
        return;
    };
    let Some(laid) = app.preview.markdown.session.layout.as_ref() else {
        return;
    };
    let Some(info) = find_table_info(laid, drag.block) else {
        return;
    };
    let Some(block) = laid.block_at(drag.block) else {
        return;
    };

    let p = app.palette.clone();
    let md = &app.preview.markdown;
    let motion_offset = md.motion.as_ref().map_or(0.0, |m| m.offset(drag.block));
    let block_top = origin_y + laid.top(drag.block) + motion_offset;
    let table_x = left - info.scroll_off + info.table_local.x;
    let table_y = block_top + info.table_local.y;
    let table_screen = Rect::new(table_x, table_y, info.table_local.w, info.table_local.h);
    let table_visible = info
        .strip_local
        .map_or(area, |s| {
            area.intersect(Rect::new(left + s.x, block_top + s.y, s.w, s.h))
        })
        .intersect(table_screen);
    if table_visible.w <= 0.0 || table_visible.h <= 0.0 {
        return;
    }

    let fx = &md.table_drag_fx;
    let (card_rect, draw_left, draw_top, pill_rect) = if drag.is_row {
        let Some(&row_h) = info.rows.get(drag.from) else {
            return;
        };
        let row_y0 = block_top + info.row_ys[drag.from];
        let grab = fx.grab_offset.unwrap_or((16.0, row_h * 0.5));
        let drift_x = ((fx.pointer.0 - drag.start.0) * 0.16).clamp(-18.0, 18.0);
        let content_x = table_visible.x + drift_x;
        let content_y = (fx.pointer.1 - grab.1).clamp(
            area.y + 4.0,
            (area.bottom() - row_h - 4.0).max(area.y + 4.0),
        );
        let card = Rect::new(
            content_x - ROW_CARD_PAD.0,
            content_y - ROW_CARD_PAD.1,
            table_visible.w + ROW_CARD_PAD.0 * 2.0,
            row_h + ROW_CARD_PAD.1 * 2.0,
        );
        let draw_left = (content_x - table_visible.x) + (left - info.scroll_off);
        let draw_top = (content_y - row_y0) + block_top;
        let pill = row_pill_rect(card.x, card.y + card.h * 0.5, area);
        (card, draw_left, draw_top, pill)
    } else {
        let Some(&col_w) = info.cols.get(drag.from) else {
            return;
        };
        let col_x0 = left - info.scroll_off + info.col_xs[drag.from];
        let grab = fx.grab_offset.unwrap_or((col_w * 0.5, 16.0));
        let drift_y = ((fx.pointer.1 - drag.start.1) * 0.12).clamp(-14.0, 14.0);
        let card_h = (table_visible.h + COL_CARD_PAD.1 * 2.0).min(area.h.min(520.0));
        let content_x = (fx.pointer.0 - grab.0)
            .clamp(area.x + 4.0, (area.right() - col_w - 4.0).max(area.x + 4.0));
        let content_y = (table_visible.y + drift_y).clamp(
            area.y + 4.0,
            (area.bottom() - card_h + COL_CARD_PAD.1).max(area.y + 4.0),
        );
        let card = Rect::new(
            content_x - COL_CARD_PAD.0,
            content_y - COL_CARD_PAD.1,
            col_w + COL_CARD_PAD.0 * 2.0,
            card_h,
        );
        let draw_left = (content_x - col_x0) + (left - info.scroll_off);
        let draw_top = (content_y - table_visible.y) + block_top;
        let pill = col_pill_rect(card.x + card.w * 0.5, card.y, area);
        (card, draw_left, draw_top, pill)
    };

    crate::view::draw_elevated_drag_card(frame, &p, card_rect, CARD_RADIUS, 16.0, 4.0, area);
    let content_clip = card_rect.inset(1.0, 1.0).intersect(area);

    if !drag.is_row
        && let Some(header_bg) = info.header_color
        && let (Some(&y0), Some(&h0)) = (info.row_ys.first(), info.rows.first())
    {
        let h_rect = Rect::new(
            card_rect.x + COL_CARD_PAD.0,
            draw_top + y0,
            info.cols[drag.from],
            h0,
        );
        frame.rect_clipped(h_rect, header_bg, 0.0, content_clip);
    }

    if let Some(line_color) = info.line_color {
        if drag.is_row && info.has_grid_cols {
            let line_y = card_rect.y + ROW_CARD_PAD.1;
            let line_h = card_rect.h - ROW_CARD_PAD.1 * 2.0;
            for &cx in info
                .col_xs
                .iter()
                .skip(1)
                .take(info.col_xs.len().saturating_sub(2))
            {
                frame.rect_clipped(
                    Rect::new(draw_left + cx, line_y, 1.0, line_h),
                    line_color,
                    0.0,
                    content_clip,
                );
            }
        } else if !drag.is_row {
            let line_x = card_rect.x + COL_CARD_PAD.0;
            let line_w = card_rect.w - COL_CARD_PAD.0 * 2.0;
            for &ry in info
                .row_ys
                .iter()
                .skip(1)
                .take(info.row_ys.len().saturating_sub(2))
            {
                frame.rect_clipped(
                    Rect::new(line_x, draw_top + ry, line_w, 1.0),
                    line_color,
                    0.0,
                    content_clip,
                );
            }
        }
    }

    let mut owned_items = Vec::new();
    for item in block.items() {
        let belongs = match item {
            Item::Table { .. } => false,
            Item::Path { rect, .. }
                if (rect.w - info.table_local.w).abs() <= 2.5
                    && (rect.h - info.table_local.h).abs() <= 2.5 =>
            {
                false
            }
            Item::Fill { rect, .. }
                if (rect.w >= info.table_local.w - 4.0 && rect.h <= 1.5)
                    || (rect.h >= info.table_local.h - 4.0 && rect.w <= 1.5) =>
            {
                false
            }
            Item::Corners { rect, .. } if rect.w >= info.table_local.w - 4.0 => false,
            Item::Fill { rect, .. } if !drag.is_row && rect.w >= info.table_local.w - 4.0 => false,
            _ => item_local_center(item).is_some_and(|(cx, cy)| {
                if drag.is_row {
                    cell_index(cy, &info.row_ys) == drag.from
                } else {
                    cell_index(cx, &info.col_xs) == drag.from
                }
            }),
        };
        if belongs {
            owned_items.push(item);
        }
    }
    replay_table_items(
        frame,
        &p,
        md,
        &owned_items,
        (draw_left, draw_top),
        content_clip,
    );

    draw_row_col_pill_handle(frame, &p, pill_rect, drag.is_row, area);
    draw_dots(frame, pill_rect, p.text_on_accent, drag.is_row, area);

    app.preview.markdown.table_drag_fx.card_rect = Some(card_rect);
}

#[derive(Clone, Copy)]
pub(super) struct TableGlideBounds {
    pub table_left: f32,
    pub block_top: f32,
    pub clip: Rect,
}

/// 松手归位期间在表格上层绘制带渐消浮影的目标行或目标列。
pub(super) fn draw_gliding_row_or_col(
    frame: &mut Frame<'_>,
    p: &Palette,
    md: &MarkdownPreview,
    plan: &TableDragPaintPlan,
    items: &[Item],
    bounds: TableGlideBounds,
) {
    let TableGlideBounds {
        table_left,
        block_top,
        clip,
    } = bounds;
    let Some(glide_idx) = plan.glide_index else {
        return;
    };
    let (dx, dy) = plan.glide_offset;
    let draw_left = table_left + dx;
    let draw_top = block_top + dy;
    let lift = (dx.hypot(dy) / 22.0).clamp(0.0, 1.0);
    if lift > 0.01 {
        let card = if plan.is_row {
            let y0 = plan.row_ys[glide_idx];
            let h = plan.row_ys[glide_idx + 1] - y0;
            Rect::new(
                draw_left + plan.table_local.x - ROW_CARD_PAD.0,
                draw_top + y0 - ROW_CARD_PAD.1,
                plan.table_local.w + ROW_CARD_PAD.0 * 2.0,
                h + ROW_CARD_PAD.1 * 2.0,
            )
        } else {
            let x0 = plan.col_xs[glide_idx];
            let w = plan.col_xs[glide_idx + 1] - x0;
            Rect::new(
                draw_left + x0 - COL_CARD_PAD.0,
                draw_top + plan.table_local.y - COL_CARD_PAD.1,
                w + COL_CARD_PAD.0 * 2.0,
                plan.table_local.h + COL_CARD_PAD.1 * 2.0,
            )
        };
        frame.with_opacity(lift, |frame| {
            crate::view::draw_elevated_drag_card(frame, p, card, CARD_RADIUS, 14.0, 3.0, clip);
        });
    }

    if !plan.is_row
        && let Some(header_bg) = plan.header_color
        && let (Some(&y0), Some(&y1)) = (plan.row_ys.first(), plan.row_ys.get(1))
    {
        let x0 = plan.col_xs[glide_idx];
        let w = plan.col_xs[glide_idx + 1] - x0;
        let h_rect = Rect::new(draw_left + x0, draw_top + y0, w, y1 - y0);
        frame.rect_clipped(h_rect, header_bg, 0.0, clip);
    }

    let owned_items: Vec<&Item> = items
        .iter()
        .filter(|item| matches!(classify_item(item, plan), TableItemRole::Glide))
        .collect();
    replay_table_items(frame, p, md, &owned_items, (draw_left, draw_top), clip);
}

fn replay_table_items(
    frame: &mut Frame<'_>,
    p: &Palette,
    md: &MarkdownPreview,
    items: &[&Item],
    (draw_left, draw_top): (f32, f32),
    clip: Rect,
) {
    let mut plain = Vec::new();
    for &item in items {
        match item {
            Item::Check { rect, checked, .. } => {
                let r = Rect::new(draw_left + rect.x, draw_top + rect.y, rect.w, rect.h);
                draw_check(frame, p, r, *checked, clip);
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
                frame.stroke(&moved, *width, *color, clip);
            }
            Item::Polygon { points, color, .. } => {
                let moved: Vec<(f32, f32)> = points
                    .iter()
                    .map(|&(x, y)| (x + draw_left, y + draw_top))
                    .collect();
                frame.polygon(&moved, *color, clip);
            }
            Item::RemoteImage { rect, state, alt } => {
                let r = Rect::new(draw_left + rect.x, draw_top + rect.y, rect.w, rect.h);
                super::remote_image::draw(frame, p, r, clip, state, alt, false);
            }
            Item::Image { rect, path, .. } => {
                let r = Rect::new(draw_left + rect.x, draw_top + rect.y, rect.w, rect.h);
                super::items::draw_cached_image(frame, md, path, r, clip, true);
            }
            Item::Text { .. } | Item::Fill { .. } | Item::Corners { .. } => {
                plain.push((*item).clone());
            }
            _ => {}
        }
    }
    if !plain.is_empty() {
        draw_plain(frame, &plain, (draw_left, draw_top), clip);
    }
}
