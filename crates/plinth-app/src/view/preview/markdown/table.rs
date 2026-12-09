//! 预览中比正文宽的表格：两侧的渐隐、横向滚动条，以及可编辑预览中表格边缘的悬停增删与菜单控件。

use plinth_render::{FontKind, rounded_outline};
use plinth_richtext::overlay::{ControlHandle, TableControl};

use super::*;
use crate::app::preview::markdown::TableHover;
use crate::app::preview::markdown::table::{
    col_boundaries, col_pill_rect, col_plus_rect, corner_button_rect, row_boundaries,
    row_pill_rect, row_plus_rect,
};
use crate::app::{MenuTarget, TableMenuKind};

/// 画可横向滚动的表格被裁掉一侧的渐隐，提示可以横向滚动：`strip` 是显示区域（窗口坐标），
/// `off` 是滚动位置。渐隐的强度随离该侧尽头的距离在 [`TABLE_FADE`] 内线性变化，裁剪到 `area` 内。
pub(super) fn draw_table_fades(
    frame: &mut Frame<'_>,
    p: &Palette,
    scroller: &plinth_typeset::Scroller,
    strip: Rect,
    off: f32,
    content_left: f32,
    area: Rect,
) {
    let clipped_left = (strip.x - (content_left - off)).max(0.0);
    let clipped_right = ((content_left + scroller.content - off) - strip.right()).max(0.0);
    if clipped_left <= 0.0 && clipped_right <= 0.0 {
        return;
    }
    let table = Rect::new(
        strip.x,
        strip.y,
        strip.w,
        strip.h - plinth_typeset::SCROLL_BAR_ROOM,
    );
    let left = (clipped_left / TABLE_FADE).min(1.0);
    let right = (clipped_right / TABLE_FADE).min(1.0);
    frame.within(table.intersect(area), |frame| {
        if left > 0.0 {
            let edge = Rect::new(table.x, table.y, TABLE_FADE, table.h);
            frame.with_opacity(left, |f| crate::view::fade(f, edge, p.editor_bg, true));
        }
        if right > 0.0 {
            let edge = Rect::new(table.right() - TABLE_FADE, table.y, TABLE_FADE, table.h);
            frame.with_opacity(right, |f| crate::view::fade(f, edge, p.editor_bg, false));
        }
    });
}

/// 画表格 `chosen`（表格、滚动位置、是否因鼠标所在而选中）的水平滚动条，与其他区域的滚动条
/// 一致：平时隐藏，滚动、鼠标移到底边或拖动时显示（见 `App::scrollbar_look`），可以拖动。
pub(super) fn draw_table_scrollbar(
    app: &mut App,
    frame: &mut Frame<'_>,
    chosen: Option<(TableBar, f32, bool)>,
    area: Rect,
) {
    app.hits.markdown_table_bar = chosen.map(|(bar, ..)| bar);
    let Some((bar, off, hovered)) = chosen else {
        return;
    };
    if hovered {
        app.preview.markdown.last_table = Some(bar.key);
    }
    let thumb = crate::layout::hscrollbar_thumb(bar.track, off, bar.content);
    // 滚动条状态的所属对象按表格区分：换到另一个表格时立即隐藏上一个表格的滚动条。
    let owner = ((bar.key.0 as u64) << 32) | bar.key.1 as u64;
    let look = app.scrollbar_look(
        ScrollArea::MarkdownTable,
        owner,
        off,
        thumb.map(|_| bar.track),
    );
    if let Some(thumb) = thumb {
        let p = &app.palette;
        frame.within(area, |frame| crate::view::draw_thumb(frame, p, thumb, look));
    }
}

fn draw_plus_button(frame: &mut Frame<'_>, p: &Palette, rect: Rect, area: Rect) {
    let cx = rect.x + rect.w / 2.0;
    let cy = rect.y + rect.h / 2.0;
    frame.rect_clipped(rect, p.accent, rect.w / 2.0, area);
    frame.rect_clipped(
        Rect::new(cx - 4.5, cy - 0.75, 9.0, 1.5),
        p.text_on_accent,
        0.5,
        area,
    );
    frame.rect_clipped(
        Rect::new(cx - 0.75, cy - 4.5, 1.5, 9.0),
        p.text_on_accent,
        0.5,
        area,
    );
}

fn draw_tooltip(
    frame: &mut Frame<'_>,
    p: &Palette,
    anchor_x: f32,
    bottom_y: f32,
    label: &str,
    area: Rect,
) {
    let size = 11.5;
    let text_w = frame.measure(FontKind::Ui, size, label);
    let pad_x = 8.0;
    let h = 24.0;
    let w = text_w + pad_x * 2.0;
    let x = (anchor_x - w / 2.0).clamp(area.x + 4.0, (area.right() - w - 4.0).max(area.x + 4.0));
    let y = if bottom_y - h - 4.0 >= area.y + 2.0 {
        bottom_y - h - 4.0
    } else {
        bottom_y + 22.0
    };
    let pill = Rect::new(x, y, w, h);
    let bg = if p.dark {
        Color::hex(0x2c2d32).alpha(0.95)
    } else {
        Color::hex(0x242529).alpha(0.94)
    };
    frame.within(area, |frame| {
        frame.shadow(pill, 6.0, 6.0, 2.0, p.shadow, None);
    });
    frame.rect_clipped(pill, bg, 6.0, area);
    let baseline = pill.y + pill.h / 2.0 + size * 0.34;
    frame.text(
        FontKind::Ui,
        size,
        pill.x + pad_x,
        baseline,
        label,
        Color::hex(0xffffff),
        area,
    );
}

fn draw_dots(frame: &mut Frame<'_>, rect: Rect, color: Color, vertical: bool, area: Rect) {
    let cx = rect.x + rect.w / 2.0;
    let cy = rect.y + rect.h / 2.0;
    for d in [-4.0_f32, 0.0, 4.0] {
        let dot = if vertical {
            Rect::new(cx - 1.1, cy + d - 1.1, 2.2, 2.2)
        } else {
            Rect::new(cx + d - 1.1, cy - 1.1, 2.2, 2.2)
        };
        frame.rect_clipped(dot, color, 1.1, area);
    }
}

/// 绘制当前悬停或弹出菜单关联表格的边缘 `+` 插入线、行列菜单胶囊及左上角表菜单按钮。
pub(super) fn draw_table_controls(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    mouse: (f32, f32),
) {
    let p = &app.palette;
    if let Some(drag) = app
        .preview
        .markdown
        .table_drag
        .as_ref()
        .filter(|d| d.dragging)
        && let Some(hit) = app
            .hits
            .markdown_tables
            .iter()
            .find(|t| t.block == drag.block)
            .cloned()
    {
        let xs = col_boundaries(&hit);
        let ys = row_boundaries(&hit);
        if drag.is_row {
            if let (Some(&y0), Some(&y1)) = (ys.get(drag.from), ys.get(drag.from + 1)) {
                let hl =
                    Rect::new(hit.visible.x, y0, hit.visible.w, y1 - y0).intersect(hit.visible);
                if hl.w > 0.0 && hl.h > 0.0 {
                    frame.rect_clipped(hl, p.accent.alpha(0.12), 3.0, area);
                    frame.stroke(
                        &rounded_outline(hl.x, hl.y, hl.w, hl.h, 3.0),
                        1.0,
                        p.accent.alpha(0.7),
                        area,
                    );
                }
                let pill = row_pill_rect(hit.visible.x, (y0 + y1) / 2.0, area);
                frame.rect_clipped(pill, p.accent, pill.w / 2.0, area);
                draw_dots(frame, pill, p.text_on_accent, true, area);
            }
            if let Some(&by) = ys.get(drag.drop_boundary) {
                let y = by.clamp(hit.visible.y, hit.visible.bottom());
                let line = Rect::new(hit.visible.x, y - 1.25, hit.visible.w, 2.5);
                frame.rect_clipped(line, p.accent, 1.25, area);
                frame.rect_clipped(
                    Rect::new(hit.visible.x - 3.5, y - 3.5, 7.0, 7.0),
                    p.accent,
                    3.5,
                    area,
                );
                frame.rect_clipped(
                    Rect::new(hit.visible.right() - 3.5, y - 3.5, 7.0, 7.0),
                    p.accent,
                    3.5,
                    area,
                );
            }
        } else {
            if let (Some(&x0), Some(&x1)) = (xs.get(drag.from), xs.get(drag.from + 1)) {
                let hl =
                    Rect::new(x0, hit.visible.y, x1 - x0, hit.visible.h).intersect(hit.visible);
                if hl.w > 0.0 && hl.h > 0.0 {
                    frame.rect_clipped(hl, p.accent.alpha(0.12), 3.0, area);
                    frame.stroke(
                        &rounded_outline(hl.x, hl.y, hl.w, hl.h, 3.0),
                        1.0,
                        p.accent.alpha(0.7),
                        area,
                    );
                }
                let pill = col_pill_rect((x0 + x1) / 2.0, hit.rect.y, area);
                frame.rect_clipped(pill, p.accent, pill.h / 2.0, area);
                draw_dots(frame, pill, p.text_on_accent, false, area);
            }
            if let Some(&bx) = xs.get(drag.drop_boundary) {
                let x = bx.clamp(hit.visible.x, hit.visible.right());
                let line = Rect::new(x - 1.25, hit.visible.y, 2.5, hit.visible.h);
                frame.rect_clipped(line, p.accent, 1.25, area);
                frame.rect_clipped(
                    Rect::new(x - 3.5, hit.visible.y - 3.5, 7.0, 7.0),
                    p.accent,
                    3.5,
                    area,
                );
                frame.rect_clipped(
                    Rect::new(x - 3.5, hit.visible.bottom() - 3.5, 7.0, 7.0),
                    p.accent,
                    3.5,
                    area,
                );
            }
        }
        return;
    }
    if let Some(sel) = app.active_table_selection()
        && let Some(hit) = app
            .hits
            .markdown_tables
            .iter()
            .find(|t| t.block == sel.block)
            .cloned()
    {
        let xs = col_boundaries(&hit);
        let ys = row_boundaries(&hit);
        let rows = sel.rows();
        let cols = sel.cols();
        if let (Some(&x0), Some(&x1), Some(&y0), Some(&y1)) = (
            xs.get(*cols.start()),
            xs.get(*cols.end() + 1),
            ys.get(*rows.start()),
            ys.get(*rows.end() + 1),
        ) {
            let hl = Rect::new(x0, y0, x1 - x0, y1 - y0).intersect(hit.visible);
            if hl.w > 0.0 && hl.h > 0.0 {
                frame.rect_clipped(hl, p.accent.alpha(0.14), 3.0, area);
                frame.stroke(
                    &rounded_outline(hl.x, hl.y, hl.w, hl.h, 3.0),
                    1.5,
                    p.accent.alpha(0.8),
                    area,
                );
            }
        }
    }
    let active_menu = app.overlays.context_menu.as_ref().and_then(|menu| {
        if let MenuTarget::TableHandle { block, kind, .. } = &menu.target {
            Some((*block, *kind))
        } else {
            None
        }
    });
    let hover = app.preview.markdown.table_hover;
    let active_block = active_menu.map(|(b, _)| b).or_else(|| {
        hover.map(|h| match h {
            TableHover::InsertCol { block, .. }
            | TableHover::InsertRow { block, .. }
            | TableHover::ColHandle { block, .. }
            | TableHover::RowHandle { block, .. }
            | TableHover::TableCorner { block, .. } => block,
        })
    });
    let Some(block_idx) = active_block else {
        return;
    };
    let Some(hit) = app
        .hits
        .markdown_tables
        .iter()
        .find(|t| t.block == block_idx)
        .cloned()
    else {
        return;
    };

    let xs = col_boundaries(&hit);
    let ys = row_boundaries(&hit);

    if let Some((_, kind)) = active_menu {
        let highlight = match kind {
            TableMenuKind::Column { col, .. } => {
                xs.get(col).zip(xs.get(col + 1)).map(|(&x0, &x1)| {
                    Rect::new(x0, hit.rect.y, x1 - x0, hit.rect.h).intersect(hit.visible)
                })
            }
            TableMenuKind::Row { row, .. } => ys
                .get(row)
                .zip(ys.get(row + 1))
                .map(|(&y0, &y1)| Rect::new(hit.visible.x, y0, hit.visible.w, y1 - y0)),
            TableMenuKind::Table => Some(hit.visible),
        };
        if let Some(hl) = highlight.filter(|r| r.w > 0.0 && r.h > 0.0) {
            frame.rect_clipped(hl, p.accent.alpha(0.08), 3.0, area);
            frame.stroke(
                &rounded_outline(hl.x, hl.y, hl.w, hl.h, 3.0),
                1.0,
                p.accent.alpha(0.7),
                area,
            );
        }
    }

    let corner = corner_button_rect(&hit, area);
    let corner_hot = matches!(
        hover,
        Some(TableHover::TableCorner {
            over_button: true,
            ..
        })
    ) || matches!(active_menu, Some((_, TableMenuKind::Table)));
    let corner_bg = if corner_hot {
        p.hover
    } else {
        p.group_bg.alpha(0.85)
    };
    frame.rect_clipped(corner, corner_bg, 4.0, area);
    draw_dots(
        frame,
        corner,
        if corner_hot { p.text } else { p.text_muted },
        true,
        area,
    );
    app.hits.push_control(
        corner,
        ControlHandle::Table {
            block: block_idx,
            action: TableControl::Menu,
        },
    );

    if let Some((_, TableMenuKind::Column { col, .. })) = active_menu
        && let (Some(&x0), Some(&x1)) = (xs.get(col), xs.get(col + 1))
    {
        let pill = col_pill_rect((x0 + x1) / 2.0, hit.rect.y, area);
        frame.rect_clipped(pill, p.accent, pill.h / 2.0, area);
        draw_dots(frame, pill, p.text_on_accent, false, area);
        app.hits.push_control(
            pill,
            ControlHandle::Table {
                block: block_idx,
                action: TableControl::Column(col),
            },
        );
        return;
    }

    if let Some((_, TableMenuKind::Row { row, .. })) = active_menu
        && let (Some(&y0), Some(&y1)) = (ys.get(row), ys.get(row + 1))
    {
        let pill = row_pill_rect(hit.visible.x, (y0 + y1) / 2.0, area);
        frame.rect_clipped(pill, p.accent, pill.w / 2.0, area);
        draw_dots(frame, pill, p.text_on_accent, true, area);
        app.hits.push_control(
            pill,
            ControlHandle::Table {
                block: block_idx,
                action: TableControl::Row(row),
            },
        );
        return;
    }

    match hover {
        Some(TableHover::InsertCol { at, .. }) => {
            if let Some(&bx) = xs.get(at) {
                let line_rect = Rect::new(
                    (bx - 1.0).clamp(hit.visible.x, hit.visible.right()),
                    hit.visible.y,
                    2.0,
                    hit.visible.h,
                );
                frame.rect_clipped(line_rect, p.accent, 0.0, area);
                let plus = col_plus_rect(bx, hit.rect.y, area);
                draw_plus_button(frame, p, plus, area);
                draw_tooltip(
                    frame,
                    p,
                    bx,
                    plus.y,
                    t!("preview-table-insert-column"),
                    area,
                );
                app.hits.push_control(
                    plus,
                    ControlHandle::Table {
                        block: block_idx,
                        action: TableControl::InsertColumn(at),
                    },
                );
            }
        }
        Some(TableHover::InsertRow { at, .. }) => {
            if let Some(&by) = ys.get(at) {
                let line_rect = Rect::new(
                    hit.visible.x,
                    (by - 1.0).clamp(hit.visible.y, hit.visible.bottom()),
                    hit.visible.w,
                    2.0,
                );
                frame.rect_clipped(line_rect, p.accent, 0.0, area);
                let plus = row_plus_rect(hit.visible.x, by, area);
                draw_plus_button(frame, p, plus, area);
                draw_tooltip(
                    frame,
                    p,
                    plus.x + plus.w / 2.0,
                    plus.y,
                    t!("preview-table-insert-row"),
                    area,
                );
                app.hits.push_control(
                    plus,
                    ControlHandle::Table {
                        block: block_idx,
                        action: TableControl::InsertRow(at),
                    },
                );
            }
        }
        Some(TableHover::ColHandle { col, .. }) => {
            if let (Some(&x0), Some(&x1)) = (xs.get(col), xs.get(col + 1)) {
                let pill = col_pill_rect((x0 + x1) / 2.0, hit.rect.y, area);
                let hot = pill.contains(mouse.0, mouse.1);
                frame.rect_clipped(
                    pill,
                    if hot { p.accent } else { p.group_bg },
                    pill.h / 2.0,
                    area,
                );
                frame.stroke(
                    &rounded_outline(pill.x, pill.y, pill.w, pill.h, pill.h / 2.0),
                    1.0,
                    if hot { p.accent } else { p.border },
                    area,
                );
                draw_dots(
                    frame,
                    pill,
                    if hot { p.text_on_accent } else { p.text_muted },
                    false,
                    area,
                );
                app.hits.push_control(
                    pill,
                    ControlHandle::Table {
                        block: block_idx,
                        action: TableControl::Column(col),
                    },
                );
            }
        }
        Some(TableHover::RowHandle { row, .. }) => {
            if let (Some(&y0), Some(&y1)) = (ys.get(row), ys.get(row + 1)) {
                let pill = row_pill_rect(hit.visible.x, (y0 + y1) / 2.0, area);
                let hot = pill.contains(mouse.0, mouse.1);
                frame.rect_clipped(
                    pill,
                    if hot { p.accent } else { p.group_bg },
                    pill.w / 2.0,
                    area,
                );
                frame.stroke(
                    &rounded_outline(pill.x, pill.y, pill.w, pill.h, pill.w / 2.0),
                    1.0,
                    if hot { p.accent } else { p.border },
                    area,
                );
                draw_dots(
                    frame,
                    pill,
                    if hot { p.text_on_accent } else { p.text_muted },
                    true,
                    area,
                );
                app.hits.push_control(
                    pill,
                    ControlHandle::Table {
                        block: block_idx,
                        action: TableControl::Row(row),
                    },
                );
            }
        }
        Some(TableHover::TableCorner { .. }) | None => {}
    }
}

/// 绘制鼠标悬停或拖拽调整表格列宽时的列边界高亮指示线。
pub(super) fn draw_table_col_resize_guide(app: &App, frame: &mut Frame<'_>, area: Rect) {
    let (block, col, dragging) = if let Some(drag) = app.preview.markdown.table_col_resize.as_ref()
    {
        (drag.block, drag.col, true)
    } else if let crate::app::Hover::TableColResize(block, col) = app.pointer.hover {
        (block, col, false)
    } else {
        return;
    };
    let Some(hit) = app.hits.markdown_tables.iter().find(|t| t.block == block) else {
        return;
    };
    let xs = col_boundaries(hit);
    let Some(&bx) = xs.get(col + 1) else {
        return;
    };
    if bx < hit.visible.x - 1.0 || bx > hit.visible.right() + 1.0 {
        return;
    }
    let color = if dragging {
        app.palette.accent
    } else {
        app.palette.accent.alpha(0.55)
    };
    let line = Rect::new(bx - 1.0, hit.visible.y, 2.0, hit.visible.h);
    frame.rect_clipped(line, color, 1.0, area);
}
