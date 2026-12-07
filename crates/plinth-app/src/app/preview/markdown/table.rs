//! 可编辑 Markdown 表格的绘制几何和鼠标命中。

use plinth_render::Rect;

use crate::app::hits::TableHit;

use super::{App, DocumentId};

const INTERIOR_BAND: f32 = 6.0;
const BOUNDARY_SNAP: f32 = 7.0;
const PLUS_RADIUS: f32 = 9.0;
const COL_RESIZE_SNAP: f32 = 5.0;

/// 鼠标在可编辑 Markdown 表格边缘或角落控件上的悬停状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TableHover {
    InsertCol { block: usize, at: usize },
    InsertRow { block: usize, at: usize },
    ColHandle { block: usize, col: usize },
    RowHandle { block: usize, row: usize },
    TableCorner { block: usize, over_button: bool },
}

/// 实时表格的矩形多单元格选区（从锚点格到焦点格，行号均按视觉行计）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TableSelection {
    pub(crate) doc: DocumentId,
    pub(crate) revision: u64,
    pub(crate) block: usize,
    pub(crate) range: std::ops::Range<usize>,
    pub(crate) anchor: (usize, usize),
    pub(crate) focus: (usize, usize),
}

impl TableSelection {
    pub(crate) fn rows(&self) -> std::ops::RangeInclusive<usize> {
        let (r0, r1) = (
            self.anchor.0.min(self.focus.0),
            self.anchor.0.max(self.focus.0),
        );
        r0..=r1
    }

    pub(crate) fn cols(&self) -> std::ops::RangeInclusive<usize> {
        let (c0, c1) = (
            self.anchor.1.min(self.focus.1),
            self.anchor.1.max(self.focus.1),
        );
        c0..=c1
    }

    pub(crate) fn matches(&self, doc: DocumentId, revision: u64) -> bool {
        self.doc == doc && self.revision == revision
    }
}

/// 可横向滚动的表格的滚动条，见 [`super::MarkdownPreview::table_bar`]。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TableBar {
    /// 表格：（顶层块序号，块中表格的序号）。
    pub key: (usize, usize),
    /// 滚动条的轨道（窗口坐标）：表格的显示区域，滑块位于其底部。
    pub track: plinth_render::Rect,
    /// 表格的总宽度（逻辑像素）。
    pub content: f32,
}

/// 正在进行的表格列宽拖拽状态。
#[derive(Clone, Debug)]
pub(crate) struct TableColResize {
    pub(crate) doc: super::DocumentId,
    pub(crate) block: usize,
    pub(crate) col: usize,
    pub(crate) start_x: f32,
    pub(crate) start_width: f32,
    pub(crate) widths: Vec<f32>,
}

/// 命中表格某一列的右边界分隔线（避开顶边 `+` 插入热区），返回列序号 `0..cols`。
pub(crate) fn col_resize_at(hit: &TableHit, x: f32, y: f32) -> Option<usize> {
    if hit.cols.is_empty()
        || y <= hit.rect.y + INTERIOR_BAND
        || y < hit.visible.y
        || y > hit.visible.bottom()
    {
        return None;
    }
    let xs = col_boundaries(hit);
    let mut best: Option<(usize, f32)> = None;
    for (col, &bx) in xs.iter().skip(1).enumerate() {
        if bx < hit.visible.x - COL_RESIZE_SNAP || bx > hit.visible.right() + COL_RESIZE_SNAP {
            continue;
        }
        let dist = (x - bx).abs();
        if dist <= COL_RESIZE_SNAP && best.is_none_or(|(_, d)| dist < d) {
            best = Some((col, dist));
        }
    }
    best.map(|(col, _)| col)
}

pub(crate) fn col_boundaries(hit: &TableHit) -> Vec<f32> {
    let mut xs = Vec::with_capacity(hit.cols.len() + 1);
    let mut x = hit.rect.x;
    xs.push(x);
    for &w in hit.cols.iter() {
        x += w;
        xs.push(x);
    }
    xs
}

pub(crate) fn row_boundaries(hit: &TableHit) -> Vec<f32> {
    let mut ys = Vec::with_capacity(hit.rows.len() + 1);
    let mut y = hit.rect.y;
    ys.push(y);
    for &h in hit.rows.iter() {
        y += h;
        ys.push(y);
    }
    ys
}

pub(crate) fn corner_button_rect(hit: &TableHit, area: Rect) -> Rect {
    let w = 18.0;
    let h = 22.0;
    let x = (hit.visible.x - w - 10.0).max(area.x + 2.0);
    let y = hit.visible.y.max(area.y + 2.0);
    Rect::new(x, y, w, h)
}

pub(crate) fn col_pill_rect(cx: f32, table_top: f32, area: Rect) -> Rect {
    let (w, h) = (24.0, 12.0);
    let x = (cx - w / 2.0).clamp(area.x + 2.0, (area.right() - w - 2.0).max(area.x + 2.0));
    let y = (table_top - h / 2.0).max(area.y + 1.0);
    Rect::new(x, y, w, h)
}

pub(crate) fn row_pill_rect(table_left: f32, cy: f32, area: Rect) -> Rect {
    let (w, h) = (12.0, 24.0);
    let x = (table_left - w / 2.0).max(area.x + 1.0);
    let y = (cy - h / 2.0).clamp(area.y + 2.0, (area.bottom() - h - 2.0).max(area.y + 2.0));
    Rect::new(x, y, w, h)
}

pub(crate) fn col_plus_rect(bx: f32, table_top: f32, area: Rect) -> Rect {
    let d = PLUS_RADIUS * 2.0;
    let x = (bx - PLUS_RADIUS).clamp(area.x + 2.0, (area.right() - d - 2.0).max(area.x + 2.0));
    let y = (table_top - PLUS_RADIUS).max(area.y + 2.0);
    Rect::new(x, y, d, d)
}

pub(crate) fn row_plus_rect(table_left: f32, by: f32, area: Rect) -> Rect {
    let d = PLUS_RADIUS * 2.0;
    let x = (table_left - PLUS_RADIUS).max(area.x + 2.0);
    let y = (by - PLUS_RADIUS).clamp(area.y + 2.0, (area.bottom() - d - 2.0).max(area.y + 2.0));
    Rect::new(x, y, d, d)
}

/// 根据鼠标位置 `(x, y)` 返回当前悬停的表格边缘插入/行列菜单控件。
pub(crate) fn hover_at(tables: &[TableHit], area: Rect, x: f32, y: f32) -> Option<TableHover> {
    if !area.contains(x, y) {
        return None;
    }
    for hit in tables {
        let reach = Rect::new(
            hit.visible.x - 34.0,
            hit.visible.y - 24.0,
            hit.visible.w + 50.0,
            hit.visible.h + 42.0,
        )
        .intersect(area);
        if !reach.contains(x, y) {
            continue;
        }
        let block = hit.block;
        let corner = corner_button_rect(hit, area);
        if corner.inset(-2.0, -2.0).contains(x, y) {
            return Some(TableHover::TableCorner {
                block,
                over_button: true,
            });
        }

        let top_band = y >= (hit.rect.y - 18.0).max(area.y) && y <= hit.rect.y + INTERIOR_BAND;
        let left_band =
            x >= (hit.visible.x - 18.0).max(area.x) && x <= hit.visible.x + INTERIOR_BAND;
        let xs = top_band.then(|| col_boundaries(hit));
        let ys = left_band.then(|| row_boundaries(hit));

        if let Some(xs) = &xs {
            let mut best: Option<(usize, f32)> = None;
            for (at, &bx) in xs.iter().enumerate() {
                if bx < hit.visible.x - 4.0 || bx > hit.visible.right() + 4.0 {
                    continue;
                }
                let dist = (x - bx).abs();
                if dist <= BOUNDARY_SNAP && best.is_none_or(|(_, d)| dist < d) {
                    best = Some((at, dist));
                }
            }
            if let Some((at, _)) = best {
                return Some(TableHover::InsertCol { block, at });
            }
        }

        if let Some(ys) = &ys {
            let mut best: Option<(usize, f32)> = None;
            for (at, &by) in ys.iter().enumerate().skip(1) {
                if by < hit.visible.y - 4.0 || by > hit.visible.bottom() + 4.0 {
                    continue;
                }
                let dist = (y - by).abs();
                if dist <= BOUNDARY_SNAP && best.is_none_or(|(_, d)| dist < d) {
                    best = Some((at, dist));
                }
            }
            if let Some((at, _)) = best {
                return Some(TableHover::InsertRow { block, at });
            }
        }

        if let Some(xs) = &xs {
            for (col, w) in xs.windows(2).enumerate() {
                if x >= w[0] && x <= w[1] {
                    return Some(TableHover::ColHandle { block, col });
                }
            }
        }

        if let Some(ys) = &ys {
            for (row, h) in ys.windows(2).enumerate() {
                if y >= h[0] && y <= h[1] {
                    return Some(TableHover::RowHandle { block, row });
                }
            }
        }

        if hit.visible.contains(x, y) {
            return Some(TableHover::TableCorner {
                block,
                over_button: false,
            });
        }
    }
    None
}

impl App {
    /// 当前激活且与文档版本一致的可编辑表格矩形选区。
    pub(crate) fn active_table_selection(&self) -> Option<TableSelection> {
        let sel = self.preview.markdown.table_selection.as_ref()?;
        let doc = self.editor.active()?;
        sel.matches(doc.id, doc.revision).then(|| sel.clone())
    }

    /// 返回窗口坐标 `(x, y)` 命中的可编辑表格及单元格 `(hit, row, col)`。
    pub(crate) fn table_cell_at(
        &self,
        x: f32,
        y: f32,
    ) -> Option<(crate::app::hits::TableHit, usize, usize)> {
        let hit = self
            .hits
            .markdown_tables
            .iter()
            .find(|hit| hit.visible.contains(x, y))?;
        Self::table_cell_coords(hit, x, y)
    }

    /// 将 `(x, y)` 夹紧到指定块 `block` 表格的可见区域后，返回命中的单元格 `(hit, row, col)`。
    pub(crate) fn table_cell_in(
        &self,
        block: usize,
        x: f32,
        y: f32,
    ) -> Option<(crate::app::hits::TableHit, usize, usize)> {
        let hit = self
            .hits
            .markdown_tables
            .iter()
            .find(|hit| hit.block == block)?;
        if hit.visible.w <= 0.0 || hit.visible.h <= 0.0 {
            return None;
        }
        let cx = x.clamp(
            hit.visible.x,
            (hit.visible.right() - 0.5).max(hit.visible.x),
        );
        let cy = y.clamp(
            hit.visible.y,
            (hit.visible.bottom() - 0.5).max(hit.visible.y),
        );
        Self::table_cell_coords(hit, cx, cy)
    }

    fn table_cell_coords(
        hit: &crate::app::hits::TableHit,
        x: f32,
        y: f32,
    ) -> Option<(crate::app::hits::TableHit, usize, usize)> {
        if hit.cols.is_empty() || hit.rows.is_empty() {
            return None;
        }
        let mut right = hit.rect.x;
        let col = hit
            .cols
            .iter()
            .position(|&w| {
                right += w;
                x < right
            })
            .unwrap_or(hit.cols.len() - 1);
        let mut bottom = hit.rect.y;
        let row = hit
            .rows
            .iter()
            .position(|&h| {
                bottom += h;
                y < bottom
            })
            .unwrap_or(hit.rows.len() - 1);
        Some((hit.clone(), row, col))
    }
}

/// 拖动表格行或列手柄调整顺序时的状态。
#[derive(Debug, Clone)]
pub(crate) struct TableHandleDrag {
    pub(crate) block: usize,
    pub(crate) range: std::ops::Range<usize>,
    pub(crate) is_row: bool,
    pub(crate) from: usize,
    pub(crate) start: (f32, f32),
    pub(crate) dragging: bool,
    pub(crate) drop_boundary: usize,
    pub(crate) dest: usize,
    pub(crate) link_index: usize,
}

impl App {
    pub(super) fn press_table_control(
        &mut self,
        block: usize,
        action: plinth_richtext::overlay::TableControl,
        rect: Rect,
    ) {
        use crate::app::input::context_menu::{MenuTarget, TableMenuKind};
        use plinth_richtext::overlay::TableControl;
        let Some(hit) = self
            .hits
            .markdown_tables
            .iter()
            .find(|hit| hit.block == block)
            .cloned()
        else {
            return;
        };
        let (kind, position) = match action {
            TableControl::InsertColumn(at) => {
                self.run_table_handle_op(hit.range, 0, 0, &format!("insert-col:{at}"));
                return;
            }
            TableControl::InsertRow(at) => {
                self.run_table_handle_op(hit.range, 0, 0, &format!("insert-row:{at}"));
                return;
            }
            TableControl::Menu => (TableMenuKind::Table, (rect.x, rect.bottom() + 4.0)),
            TableControl::Column(col) => (
                TableMenuKind::Column {
                    col,
                    cols: hit.cols.len(),
                    align: hit.aligns.get(col).copied().unwrap_or_default(),
                },
                (rect.x, rect.bottom() + 6.0),
            ),
            TableControl::Row(row) => (
                TableMenuKind::Row {
                    row,
                    rows: hit.rows.len(),
                },
                (rect.right() + 6.0, rect.y),
            ),
        };
        self.open_context_menu(
            MenuTarget::TableHandle {
                block,
                range: hit.range,
                kind,
            },
            position,
        );
    }

    /// 若点中了可拖拽的表格行手柄（数据行 `row >= 1`）或列手柄，进入 `Drag::TableHandle` 准备状态。
    pub(in crate::app) fn start_table_handle_drag(
        &mut self,
        link_index: usize,
        start: (f32, f32),
    ) -> bool {
        use plinth_richtext::overlay::{ControlHandle, TableControl};
        let Some(ControlHandle::Table { block, action }) =
            self.hits.markdown_controls.get(&link_index)
        else {
            return false;
        };
        let block = *block;
        let (is_row, from) = match *action {
            TableControl::Column(col) => (false, col),
            TableControl::Row(row) if row >= 1 => (true, row),
            _ => return false,
        };
        let Some(hit) = self
            .hits
            .markdown_tables
            .iter()
            .find(|t| t.block == block)
            .cloned()
        else {
            return false;
        };
        if (is_row && hit.rows.len() <= 2) || (!is_row && hit.cols.len() <= 1) {
            return false;
        }
        self.preview.markdown.table_drag = Some(TableHandleDrag {
            block,
            range: hit.range,
            is_row,
            from,
            start,
            dragging: false,
            drop_boundary: from,
            dest: from,
            link_index,
        });
        self.pointer.drag = crate::app::Drag::TableHandle;
        true
    }

    /// 更新表格行或列拖拽的落点指示线与目标下标。
    pub(in crate::app) fn drag_table_handle(&mut self, x: f32, y: f32) {
        let Some(mut drag) = self.preview.markdown.table_drag.take() else {
            return;
        };
        if !drag.dragging && (x - drag.start.0).hypot(y - drag.start.1) > 4.0 {
            drag.dragging = true;
        }
        if drag.dragging
            && let Some(hit) = self
                .hits
                .markdown_tables
                .iter()
                .find(|t| t.block == drag.block)
        {
            if drag.is_row {
                let ys = row_boundaries(hit);
                let rows = hit.rows.len();
                let mut best = (1usize, f32::INFINITY);
                for (b, &by) in ys.iter().enumerate().skip(1) {
                    let dist = (y - by).abs();
                    if dist < best.1 {
                        best = (b, dist);
                    }
                }
                let b = best.0;
                drag.drop_boundary = b;
                drag.dest = if b > drag.from { b - 1 } else { b }.clamp(1, rows - 1);
            } else {
                let xs = col_boundaries(hit);
                let cols = hit.cols.len();
                let mut best = (0usize, f32::INFINITY);
                for (b, &bx) in xs.iter().enumerate() {
                    let dist = (x - bx).abs();
                    if dist < best.1 {
                        best = (b, dist);
                    }
                }
                let b = best.0;
                drag.drop_boundary = b;
                drag.dest = if b > drag.from { b - 1 } else { b }.clamp(0, cols - 1);
            }
        }
        self.preview.markdown.table_drag = Some(drag);
        self.request_redraw();
    }

    /// 松开鼠标完成表格手柄拖拽：未超过拖拽阈值时按常规点击弹出菜单，否则执行重排。
    pub(in crate::app) fn finish_table_handle_drag(&mut self) {
        let Some(drag) = self.preview.markdown.table_drag.take() else {
            return;
        };
        if !drag.dragging {
            self.open_markdown_link(drag.link_index);
            return;
        }
        if drag.dest != drag.from {
            let (row, col, op) = if drag.is_row {
                (drag.from, 0, format!("move-row-to:{}", drag.dest))
            } else {
                (0, drag.from, format!("move-col-to:{}", drag.dest))
            };
            self.run_table_handle_op(drag.range, row, col, &op);
        }
        self.request_redraw();
    }

    /// 查找点 `(x, y)` 命中的表格列右边界分隔线：`(顶层块序号, 列序号)`。
    pub(in crate::app) fn table_col_resize_at(&self, x: f32, y: f32) -> Option<(usize, usize)> {
        self.hits
            .markdown_tables
            .iter()
            .rev()
            .find_map(|hit| col_resize_at(hit, x, y).map(|col| (hit.block, col)))
    }

    /// 判断当前文档的第 `block` 块表格是否已设置自定义列宽。
    pub(in crate::app) fn table_has_custom_widths(&self, block: usize) -> bool {
        let Some(doc) = self.editor.active().map(|d| d.id) else {
            return false;
        };
        self.preview
            .markdown
            .table_col_widths
            .get(&doc)
            .is_some_and(|m| m.contains_key(&block))
    }

    /// 开始拖动第 `block` 块表格第 `col` 列的右边界以调整列宽。
    pub(in crate::app) fn start_table_col_resize(
        &mut self,
        block: usize,
        col: usize,
        x: f32,
    ) -> bool {
        let Some(doc) = self.editor.active().map(|d| d.id) else {
            return false;
        };
        let Some(hit) = self.hits.markdown_tables.iter().find(|t| t.block == block) else {
            return false;
        };
        if col >= hit.cols.len() {
            return false;
        }
        let widths: Vec<f32> = hit
            .cols
            .iter()
            .map(|&w| w.max(plinth_typeset::MIN_TABLE_COL_WIDTH))
            .collect();
        let start_width = widths[col];
        self.preview.markdown.table_col_resize = Some(TableColResize {
            doc,
            block,
            col,
            start_x: x,
            start_width,
            widths,
        });
        self.preview.markdown.table_hover = None;
        self.request_redraw();
        true
    }

    /// 拖动表格列边界更新列宽（不低于 [`plinth_typeset::MIN_TABLE_COL_WIDTH`]），超宽时自动触发横向滚动。
    pub(in crate::app) fn drag_table_col_resize(&mut self, x: f32) {
        let Some(mut drag) = self.preview.markdown.table_col_resize.take() else {
            return;
        };
        let new_w = (drag.start_width + (x - drag.start_x))
            .max(plinth_typeset::MIN_TABLE_COL_WIDTH)
            .round();
        if (drag.widths[drag.col] - new_w).abs() >= 0.5 {
            drag.widths[drag.col] = new_w;
            self.preview
                .markdown
                .table_col_widths
                .entry(drag.doc)
                .or_default()
                .insert(drag.block, drag.widths.clone());
            self.preview.markdown.table_widths_rev =
                self.preview.markdown.table_widths_rev.wrapping_add(1);
            self.request_redraw();
        }
        self.preview.markdown.table_col_resize = Some(drag);
    }

    /// 结束表格列宽拖拽。
    pub(in crate::app) fn finish_table_col_resize(&mut self) {
        if self.preview.markdown.table_col_resize.take().is_some() {
            self.request_redraw();
        }
    }

    /// 清除当前文档第 `block` 块表格的自定义列宽，使其恢复默认满宽度布局。
    pub(in crate::app) fn reset_table_col_widths(&mut self, block: usize) -> bool {
        let Some(doc) = self.editor.active().map(|d| d.id) else {
            return false;
        };
        let removed = self
            .preview
            .markdown
            .table_col_widths
            .get_mut(&doc)
            .is_some_and(|m| m.remove(&block).is_some());
        if self
            .preview
            .markdown
            .table_col_widths
            .get(&doc)
            .is_some_and(std::collections::HashMap::is_empty)
        {
            self.preview.markdown.table_col_widths.remove(&doc);
        }
        if let Some(laid) = self.preview.markdown.session.layout.as_mut() {
            laid.set_hscroll((block, 0), 0.0);
        }
        if removed {
            self.preview.markdown.table_widths_rev =
                self.preview.markdown.table_widths_rev.wrapping_add(1);
            self.request_redraw();
        }
        removed
    }

    /// 删除第 `block` 块表格后，清除其自定义列宽并将后续块序号前移一位。
    pub(in crate::app) fn clear_or_shift_table_widths_on_delete(&mut self, block: usize) {
        let Some(doc) = self.editor.active().map(|d| d.id) else {
            return;
        };
        let mut changed = false;
        if let Some(map) = self.preview.markdown.table_col_widths.get_mut(&doc) {
            changed |= map.remove(&block).is_some();
            let shifted: Vec<(usize, Vec<f32>)> = map
                .keys()
                .copied()
                .filter(|&k| k > block)
                .collect::<Vec<_>>()
                .into_iter()
                .filter_map(|k| map.remove(&k).map(|v| (k - 1, v)))
                .collect();
            if !shifted.is_empty() {
                changed = true;
                for (k, v) in shifted {
                    map.insert(k, v);
                }
            }
            if map.is_empty() {
                self.preview.markdown.table_col_widths.remove(&doc);
            }
        }
        if let Some(laid) = self.preview.markdown.session.layout.as_mut() {
            laid.set_hscroll((block, 0), 0.0);
        }
        if changed {
            self.preview.markdown.table_widths_rev =
                self.preview.markdown.table_widths_rev.wrapping_add(1);
            self.request_redraw();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use plinth_preview::markdown::Align;

    use super::*;

    fn sample_hit() -> TableHit {
        TableHit {
            block: 0,
            range: 0..10,
            rect: Rect::new(100.0, 50.0, 300.0, 120.0),
            visible: Rect::new(100.0, 50.0, 300.0, 120.0),
            cols: Arc::from([100.0, 100.0, 100.0]),
            rows: Arc::from([40.0, 40.0, 40.0]),
            aligns: Arc::from([Align::None, Align::None, Align::None]),
        }
    }

    #[test]
    fn col_resize_hits_interior_and_right_borders_below_top_band() {
        let hit = sample_hit();
        assert_eq!(col_resize_at(&hit, 200.0, 54.0), None);
        assert_eq!(col_resize_at(&hit, 198.0, 80.0), Some(0));
        assert_eq!(col_resize_at(&hit, 302.0, 90.0), Some(1));
        assert_eq!(col_resize_at(&hit, 400.0, 100.0), Some(2));
        assert_eq!(col_resize_at(&hit, 100.0, 100.0), None);
    }

    #[test]
    fn col_resize_respects_visible_horizontal_clip() {
        let mut hit = sample_hit();
        hit.rect.x = -50.0;
        hit.visible = Rect::new(100.0, 50.0, 150.0, 120.0);
        assert_eq!(col_resize_at(&hit, 50.0, 80.0), None);
        assert_eq!(col_resize_at(&hit, 150.0, 80.0), Some(1));
        assert_eq!(col_resize_at(&hit, 250.0, 80.0), Some(2));
    }
}
