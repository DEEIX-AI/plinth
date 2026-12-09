//! 可编辑 Markdown 表格的几何计算、悬停控件定位与单元格选区/夹紧工具。
//!
//! 本模块不依赖顶层 `App` 或窗口系统，直接对 [`TableHit`]、[`Rope`] 与逻辑像素坐标进行运算，
//! 供宿主应用转发鼠标事件并在无界面环境下完整单测。

use std::ops::{Range, RangeInclusive};
use std::sync::Arc;

use plinth_core::Selection;
use plinth_markdown::{Align, cells};
use plinth_render::Rect;
use ropey::Rope;

use crate::{LiveKey, overlay::TableControl};

const INTERIOR_BAND: f32 = 6.0;
const BOUNDARY_SNAP: f32 = 7.0;
const PLUS_RADIUS: f32 = 9.0;
const COL_RESIZE_SNAP: f32 = 5.0;
const HANDLE_DRAG_THRESHOLD: f32 = 4.0;

/// 单帧绘制输出的可编辑表格几何信息，供边缘悬停控件、列宽拖拽与命中计算使用。
#[derive(Debug, Clone)]
pub struct TableHit {
    /// 表格所在的顶层块序号。
    pub block: usize,
    /// 表格在原文中的 UTF-8 字节范围。
    pub range: Range<usize>,
    /// 表格整体在内容区里的逻辑像素矩形（可能宽于可见区域）。
    pub rect: Rect,
    /// 表格实际可见裁剪区域（窗口坐标）。
    pub visible: Rect,
    /// 各列宽度（逻辑像素）。
    pub cols: Arc<[f32]>,
    /// 各行高度（逻辑像素）。
    pub rows: Arc<[f32]>,
    /// 各列对齐方式。
    pub aligns: Arc<[Align]>,
}

/// 鼠标在可编辑 Markdown 表格边缘或角落控件上的悬停目标。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableHover {
    /// 顶部边界两列之间的插入列 `+` 热区。
    InsertCol {
        /// 顶层块序号。
        block: usize,
        /// 插入列的边界下标 `0..=cols`。
        at: usize,
    },
    /// 左侧边界两行之间的插入行 `+` 热区。
    InsertRow {
        /// 顶层块序号。
        block: usize,
        /// 插入行的边界下标 `1..=rows`。
        at: usize,
    },
    /// 列顶部胶囊手柄。
    ColHandle {
        /// 顶层块序号。
        block: usize,
        /// 列序号。
        col: usize,
    },
    /// 行左侧胶囊手柄。
    RowHandle {
        /// 顶层块序号。
        block: usize,
        /// 行序号。
        row: usize,
    },
    /// 表格左上角整体菜单按钮（或鼠标处于表体内）。
    TableCorner {
        /// 顶层块序号。
        block: usize,
        /// 鼠标是否直接悬停在角落菜单按钮上。
        over_button: bool,
    },
}

/// 实时表格的矩形多单元格选区（从锚点格到焦点格，行号与列号均按视觉索引计）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableSelection<D> {
    /// 所属文档标识。
    pub doc: D,
    /// 创建该选区时的文档版本号。
    pub revision: u64,
    /// 表格所在的顶层块序号。
    pub block: usize,
    /// 表格在原文中的 UTF-8 字节范围。
    pub range: Range<usize>,
    /// 选区锚点单元格 `(row, col)`。
    pub anchor: (usize, usize),
    /// 选区焦点单元格 `(row, col)`。
    pub focus: (usize, usize),
}

impl<D: Copy + Eq> TableSelection<D> {
    /// 归一化后的覆盖行区间（包含表头或数据行序号）。
    pub fn rows(&self) -> RangeInclusive<usize> {
        let (r0, r1) = (
            self.anchor.0.min(self.focus.0),
            self.anchor.0.max(self.focus.0),
        );
        r0..=r1
    }

    /// 归一化后的覆盖列区间。
    pub fn cols(&self) -> RangeInclusive<usize> {
        let (c0, c1) = (
            self.anchor.1.min(self.focus.1),
            self.anchor.1.max(self.focus.1),
        );
        c0..=c1
    }

    /// 该选区是否仍然匹配当前活动文档与版本号。
    pub fn matches(&self, doc: D, revision: u64) -> bool {
        self.doc == doc && self.revision == revision
    }
}

/// 计算表格内 Shift+单击产生的跨单元格矩形选区（或扩展已有表格选区）。
///
/// 若已存在同表格的活跃选区，直接更新其焦点格；否则从当前正文光标所在单元格扩展到目标格
/// （同一单元格时返回 `None`，交回格内文本选区处理）。
pub fn shift_click_table_selection<D: Copy + Eq>(
    doc: D,
    revision: u64,
    rope: &Rope,
    hit: &TableHit,
    clicked_cell: (usize, usize),
    active: Option<&TableSelection<D>>,
    caret_source: Option<usize>,
) -> Option<TableSelection<D>> {
    if let Some(sel) = active.filter(|s| s.block == hit.block) {
        let mut next = sel.clone();
        next.focus = clicked_cell;
        return Some(next);
    }
    let caret = caret_source?;
    if !hit.range.contains(&caret) {
        return None;
    }
    let end = hit.range.end.min(rope.len_bytes());
    let text = rope.get_byte_slice(hit.range.start..end)?.to_string();
    let origin = cells::cell_at(&text, caret - hit.range.start)?;
    (origin != clicked_cell).then(|| TableSelection {
        doc,
        revision,
        block: hit.block,
        range: hit.range.clone(),
        anchor: origin,
        focus: clicked_cell,
    })
}

/// 可横向滚动的表格对应的底部滚动条轨道与总宽信息。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TableBar {
    /// 表格标识：`(顶层块序号, 块中表格序号)`。
    pub key: (usize, usize),
    /// 滚动条的轨道矩形（窗口坐标）：表格显示区域，滑块位于其底部。
    pub track: Rect,
    /// 表格内容的总宽度（逻辑像素）。
    pub content: f32,
}

/// 正在进行的表格列宽拖拽状态。
#[derive(Clone, Debug)]
pub struct TableColResize<D> {
    /// 所属文档标识。
    pub doc: D,
    /// 表格所在顶层块序号。
    pub block: usize,
    /// 被调整右边界的列序号。
    pub col: usize,
    /// 拖拽起始横坐标。
    pub start_x: f32,
    /// 开始拖拽时该列的初始宽度。
    pub start_width: f32,
    /// 实时更新后的整张表列宽列表。
    pub widths: Vec<f32>,
}

impl<D> TableColResize<D> {
    /// 根据命中的表格与列序号初始化列宽拖拽状态；列越界时返回 `None`。
    pub fn start(doc: D, hit: &TableHit, col: usize, x: f32) -> Option<Self> {
        if col >= hit.cols.len() {
            return None;
        }
        let widths: Vec<f32> = hit
            .cols
            .iter()
            .map(|&w| w.max(plinth_typeset::MIN_TABLE_COL_WIDTH))
            .collect();
        let start_width = widths[col];
        Some(Self {
            doc,
            block: hit.block,
            col,
            start_x: x,
            start_width,
            widths,
        })
    }

    /// 按当前指针横坐标更新列宽（不低于 [`plinth_typeset::MIN_TABLE_COL_WIDTH`]），有实质变化时返回 `true`。
    pub fn update(&mut self, x: f32) -> bool {
        let new_w = (self.start_width + (x - self.start_x))
            .max(plinth_typeset::MIN_TABLE_COL_WIDTH)
            .round();
        if (self.widths[self.col] - new_w).abs() >= 0.5 {
            self.widths[self.col] = new_w;
            true
        } else {
            false
        }
    }
}

/// 拖动表格行或列手柄调整顺序时的状态。
#[derive(Debug, Clone)]
pub struct TableHandleDrag<D> {
    /// 所属文档标识。
    pub doc: D,
    /// 创建拖拽句柄时的文档版本号。
    pub revision: u64,
    /// 表格所在顶层块序号。
    pub block: usize,
    /// 表格在原文中的 UTF-8 字节范围。
    pub range: Range<usize>,
    /// 为 `true` 表示行拖拽，为 `false` 表示列拖拽。
    pub is_row: bool,
    /// 源行号或源列号。
    pub from: usize,
    /// 按下起点坐标 `(x, y)`。
    pub start: (f32, f32),
    /// 鼠标移动超过拖拽阈值后变为 `true`。
    pub dragging: bool,
    /// 最近命中的插入分隔线位置（用于绘制指示线）。
    pub drop_boundary: usize,
    /// 对应的目标插入下标。
    pub dest: usize,
    /// 原控件链接索引，用于未达到拖拽阈值时回落为常规点击打开菜单。
    pub link_index: usize,
}

impl<D> TableHandleDrag<D> {
    /// 判断句柄是否仍属于当前文档及版本号。
    pub fn matches(&self, doc: D, revision: u64) -> bool
    where
        D: Eq,
    {
        self.doc == doc && self.revision == revision
    }

    /// 若点中的是可拖拽的数据行手柄（`row >= 1`）或列手柄且行/列数允许重排，创建拖拽状态。
    pub fn start_for_control(
        doc: D,
        revision: u64,
        hit: &TableHit,
        action: TableControl,
        start: (f32, f32),
        link_index: usize,
    ) -> Option<Self> {
        let (is_row, from) = match action {
            TableControl::Column(col) => (false, col),
            TableControl::Row(row) if row >= 1 => (true, row),
            _ => return None,
        };
        if (is_row && hit.rows.len() <= 2) || (!is_row && hit.cols.len() <= 1) {
            return None;
        }
        Some(Self {
            doc,
            revision,
            block: hit.block,
            range: hit.range.clone(),
            is_row,
            from,
            start,
            dragging: false,
            drop_boundary: from,
            dest: from,
            link_index,
        })
    }

    /// 根据当前指针位置更新拖拽状态、落点边界线与目标序号。
    pub fn update(&mut self, hit: Option<&TableHit>, x: f32, y: f32) {
        if !self.dragging && (x - self.start.0).hypot(y - self.start.1) > HANDLE_DRAG_THRESHOLD {
            self.dragging = true;
        }
        let Some(hit) = hit.filter(|_| self.dragging) else {
            return;
        };
        if self.is_row {
            let ys = row_boundaries(hit);
            let rows = hit.rows.len();
            if rows <= 1 {
                return;
            }
            let mut best = (1usize, f32::INFINITY);
            for (b, &by) in ys.iter().enumerate().skip(1) {
                let dist = (y - by).abs();
                if dist < best.1 {
                    best = (b, dist);
                }
            }
            let b = best.0;
            self.drop_boundary = b;
            self.dest = if b > self.from { b - 1 } else { b }.clamp(1, rows - 1);
        } else {
            let xs = col_boundaries(hit);
            let cols = hit.cols.len();
            if cols == 0 {
                return;
            }
            let mut best = (0usize, f32::INFINITY);
            for (b, &bx) in xs.iter().enumerate() {
                let dist = (x - bx).abs();
                if dist < best.1 {
                    best = (b, dist);
                }
            }
            let b = best.0;
            self.drop_boundary = b;
            self.dest = if b > self.from { b - 1 } else { b }.clamp(0, cols - 1);
        }
    }
}

/// 命中表格某一列的右边界分隔线（避开顶边 `+` 插入热区），返回列序号 `0..cols`。
pub fn col_resize_at(hit: &TableHit, x: f32, y: f32) -> Option<usize> {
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

/// 返回表格所有列边界的逻辑横坐标列表（长度 `cols + 1`）。
pub fn col_boundaries(hit: &TableHit) -> Vec<f32> {
    let mut xs = Vec::with_capacity(hit.cols.len() + 1);
    let mut x = hit.rect.x;
    xs.push(x);
    for &w in hit.cols.iter() {
        x += w;
        xs.push(x);
    }
    xs
}

/// 返回表格所有行边界的逻辑纵坐标列表（长度 `rows + 1`）。
pub fn row_boundaries(hit: &TableHit) -> Vec<f32> {
    let mut ys = Vec::with_capacity(hit.rows.len() + 1);
    let mut y = hit.rect.y;
    ys.push(y);
    for &h in hit.rows.iter() {
        y += h;
        ys.push(y);
    }
    ys
}

/// 表格左上角整体菜单按钮的矩形区域。
pub fn corner_button_rect(hit: &TableHit, area: Rect) -> Rect {
    let w = 18.0;
    let h = 22.0;
    let x = (hit.visible.x - w - 10.0).max(area.x + 2.0);
    let y = hit.visible.y.max(area.y + 2.0);
    Rect::new(x, y, w, h)
}

/// 列顶部悬停手柄的矩形区域。
pub fn col_pill_rect(cx: f32, table_top: f32, area: Rect) -> Rect {
    let (w, h) = (24.0, 12.0);
    let x = (cx - w / 2.0).clamp(area.x + 2.0, (area.right() - w - 2.0).max(area.x + 2.0));
    let y = (table_top - h / 2.0).max(area.y + 1.0);
    Rect::new(x, y, w, h)
}

/// 行左侧悬停手柄的矩形区域。
pub fn row_pill_rect(table_left: f32, cy: f32, area: Rect) -> Rect {
    let (w, h) = (12.0, 24.0);
    let x = (table_left - w / 2.0).max(area.x + 1.0);
    let y = (cy - h / 2.0).clamp(area.y + 2.0, (area.bottom() - h - 2.0).max(area.y + 2.0));
    Rect::new(x, y, w, h)
}

/// 列边界顶部插入 `+` 按钮的矩形区域。
pub fn col_plus_rect(bx: f32, table_top: f32, area: Rect) -> Rect {
    let d = PLUS_RADIUS * 2.0;
    let x = (bx - PLUS_RADIUS).clamp(area.x + 2.0, (area.right() - d - 2.0).max(area.x + 2.0));
    let y = (table_top - PLUS_RADIUS).max(area.y + 2.0);
    Rect::new(x, y, d, d)
}

/// 行边界左侧插入 `+` 按钮的矩形区域。
pub fn row_plus_rect(table_left: f32, by: f32, area: Rect) -> Rect {
    let d = PLUS_RADIUS * 2.0;
    let x = (table_left - PLUS_RADIUS).max(area.x + 2.0);
    let y = (by - PLUS_RADIUS).clamp(area.y + 2.0, (area.bottom() - d - 2.0).max(area.y + 2.0));
    Rect::new(x, y, d, d)
}

/// 根据鼠标位置 `(x, y)` 返回当前悬停的表格边缘插入/行列菜单控件。
pub fn hover_at(tables: &[TableHit], area: Rect, x: f32, y: f32) -> Option<TableHover> {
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

/// 根据窗口坐标 `(x, y)` 返回命中的单元格 `(row, col)`。
pub fn cell_coords(hit: &TableHit, x: f32, y: f32) -> Option<(usize, usize)> {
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
    Some((row, col))
}

/// 将坐标 `(x, y)` 夹紧到表格可见区域内并解析命中的单元格 `(row, col)`。
pub fn cell_in_visible(hit: &TableHit, x: f32, y: f32) -> Option<(usize, usize)> {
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
    cell_coords(hit, cx, cy)
}

/// 单击单元格空白处时，将命中的原文偏移落定到 `(row, col)` 的默认光标处；命中已在格内时原样保留。
pub fn snap_click_byte_to_cell(
    rope: &Rope,
    table_range: &Range<usize>,
    row: usize,
    col: usize,
    hit_byte: Option<usize>,
) -> Option<usize> {
    let end = table_range.end.min(rope.len_bytes());
    if table_range.start < end
        && let Some(slice) = rope.get_byte_slice(table_range.start..end)
    {
        let text = slice.to_string();
        if let Some(bounds) = cells::cell_bounds(&text, row, col) {
            let abs = (table_range.start + bounds.start)..=(table_range.start + bounds.end);
            if hit_byte.is_none_or(|s| !abs.contains(&s))
                && let Some(caret) = cells::cell_caret(&text, row, col)
            {
                return Some(table_range.start + caret);
            }
        }
    }
    hit_byte
}

/// 同一单元格内拖动选区时，将命中字节偏移夹紧在 `(row, col)` 边界内；无法解析表格切片时返回 `None`。
pub fn clamp_drag_byte_to_cell(
    rope: &Rope,
    table_range: &Range<usize>,
    row: usize,
    col: usize,
    hit_byte: Option<usize>,
) -> Option<usize> {
    let end = table_range.end.min(rope.len_bytes());
    let slice = rope.get_byte_slice(table_range.start..end)?;
    let text = slice.to_string();
    let bounds = cells::cell_bounds(&text, row, col)?;
    let min_byte = table_range.start + bounds.start;
    let max_byte = table_range.start + bounds.end;
    let fallback = table_range.start + cells::cell_caret(&text, row, col).unwrap_or(bounds.start);
    Some(hit_byte.map_or(fallback, |s| s.clamp(min_byte, max_byte)))
}

/// 将点击选出的字符选区与落点位置限制在指定单元格内容范围内（如双击选词不跨出 `|` 边界）。
pub fn clamp_selection_to_cell(
    rope: &Rope,
    table_range: &Range<usize>,
    row: usize,
    col: usize,
    selection: Selection,
    position: usize,
) -> Option<(Selection, usize)> {
    let end = table_range.end.min(rope.len_bytes());
    if table_range.start >= end {
        return None;
    }
    let slice = rope.get_byte_slice(table_range.start..end)?;
    let text = slice.to_string();
    let content = cells::cell_content_bounds(&text, row, col)?;
    let lo = rope.byte_to_char((table_range.start + content.start).min(end));
    let hi = rope.byte_to_char((table_range.start + content.end).min(end));
    Some((
        Selection::new(selection.anchor.clamp(lo, hi), selection.head.clamp(lo, hi)),
        position.clamp(lo, hi),
    ))
}

pub use plinth_markdown::cells::Step as TableStep;

/// 查询表格第 `(row, col)` 个单元格的建议光标相对字节偏移。
pub fn table_cell_caret_byte(table_text: &str, row: usize, col: usize) -> Option<usize> {
    cells::cell_caret(table_text, row, col)
}

/// 根据相对表格文本起点的字节偏移，定位所在的单元格 `(row, col)`。
pub fn table_cell_at(table_text: &str, rel_byte: usize) -> Option<(usize, usize)> {
    cells::cell_at(table_text, rel_byte)
}

/// 将表格第 `row` 行格式化为制表符分隔的剪贴板文本。
pub fn copy_table_row(table_text: &str, row: usize) -> Option<String> {
    cells::copy_row(table_text, row)
}

/// 将表格第 `col` 列格式化为按行分隔的剪贴板文本。
pub fn copy_table_column(table_text: &str, col: usize) -> Option<String> {
    cells::copy_column(table_text, col)
}

/// 表格矩形多单元格选区激活时对按键的语义路由结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableSelectionKeyAction {
    /// 按 Esc 取消表格矩形选区。
    Dismiss,
    /// 按 Backspace / Delete 清空选区内各单元格文字。
    ClearCells,
    /// 退化为单格光标并跳至选区左上角（`start = true`）或焦点格。
    MoveToCell {
        /// 为真时跳到选区起始单元格，否则跳到焦点单元格。
        start: bool,
    },
    /// 直接输入字符时先清空选中单元格再透传字符输入。
    ClearAndPassThrough,
}

/// 将窗口按键路由为表格矩形选区操作（不涉及修改正文以外的快捷键时不接管）。
pub fn route_table_selection_key(
    key: Option<LiveKey>,
    is_character: bool,
    cmd: bool,
    alt: bool,
    ctrl: bool,
) -> Option<TableSelectionKeyAction> {
    match key {
        Some(LiveKey::Escape) => Some(TableSelectionKeyAction::Dismiss),
        Some(LiveKey::Backspace | LiveKey::Delete) if !cmd => {
            Some(TableSelectionKeyAction::ClearCells)
        }
        Some(LiveKey::ArrowLeft | LiveKey::ArrowUp | LiveKey::Home) if !cmd => {
            Some(TableSelectionKeyAction::MoveToCell { start: true })
        }
        Some(
            LiveKey::ArrowRight | LiveKey::ArrowDown | LiveKey::Tab | LiveKey::Enter | LiveKey::End,
        ) if !cmd => Some(TableSelectionKeyAction::MoveToCell { start: false }),
        _ if (is_character || matches!(key, Some(LiveKey::Char(_)))) && !cmd && !alt && !ctrl => {
            Some(TableSelectionKeyAction::ClearAndPassThrough)
        }
        _ => None,
    }
}

/// 块多选状态激活时对按键的语义路由结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockSelectionKeyAction {
    /// 按 Esc 取消块选区。
    Dismiss,
    /// 按 Backspace / Delete 删除选中的顶层块。
    DeleteBlocks,
    /// 收起块选区并将光标置于首块开头或末块末尾。
    MoveToEdge {
        /// 为真时移到末块末尾，否则移到首块开头。
        end: bool,
    },
    /// 直接输入字符时先清除块选区再透传字符输入。
    ClearAndPassThrough,
}

/// 将窗口按键路由为块级选区操作。
pub fn route_block_selection_key(
    key: Option<LiveKey>,
    is_character: bool,
    cmd: bool,
    alt: bool,
    ctrl: bool,
) -> Option<BlockSelectionKeyAction> {
    match key {
        Some(LiveKey::Escape) => Some(BlockSelectionKeyAction::Dismiss),
        Some(LiveKey::Backspace | LiveKey::Delete) if !cmd => {
            Some(BlockSelectionKeyAction::DeleteBlocks)
        }
        Some(LiveKey::ArrowRight | LiveKey::ArrowDown | LiveKey::End) if !cmd => {
            Some(BlockSelectionKeyAction::MoveToEdge { end: true })
        }
        Some(LiveKey::ArrowLeft | LiveKey::ArrowUp | LiveKey::Home | LiveKey::Enter) if !cmd => {
            Some(BlockSelectionKeyAction::MoveToEdge { end: false })
        }
        _ if (is_character || matches!(key, Some(LiveKey::Char(_)))) && !cmd && !alt && !ctrl => {
            Some(BlockSelectionKeyAction::ClearAndPassThrough)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_hit() -> TableHit {
        TableHit {
            block: 0,
            range: 0..40,
            rect: Rect::new(100.0, 50.0, 300.0, 120.0),
            visible: Rect::new(100.0, 50.0, 300.0, 120.0),
            cols: Arc::from([100.0, 100.0, 100.0]),
            rows: Arc::from([40.0, 40.0, 40.0]),
            aligns: Arc::from([Align::None, Align::None, Align::None]),
        }
    }

    #[test]
    fn col_resize_and_hover_priorities_behave_accurately() {
        let hit = sample_hit();
        let area = Rect::new(0.0, 0.0, 800.0, 600.0);
        // Top band yields to insert-col instead of resize.
        assert_eq!(col_resize_at(&hit, 200.0, 54.0), None);
        assert_eq!(col_resize_at(&hit, 198.0, 80.0), Some(0));
        assert_eq!(col_resize_at(&hit, 302.0, 90.0), Some(1));
        assert_eq!(col_resize_at(&hit, 400.0, 100.0), Some(2));

        let corner = corner_button_rect(&hit, area);
        let tables = [hit];
        assert_eq!(
            hover_at(&tables, area, corner.x + 2.0, corner.y + 2.0),
            Some(TableHover::TableCorner {
                block: 0,
                over_button: true
            })
        );
        assert_eq!(
            hover_at(&tables, area, 200.0, 50.0),
            Some(TableHover::InsertCol { block: 0, at: 1 })
        );
        assert_eq!(
            hover_at(&tables, area, 250.0, 50.0),
            Some(TableHover::ColHandle { block: 0, col: 1 })
        );
        assert_eq!(
            hover_at(&tables, area, 100.0, 90.0),
            Some(TableHover::InsertRow { block: 0, at: 1 })
        );
        assert_eq!(
            hover_at(&tables, area, 100.0, 110.0),
            Some(TableHover::RowHandle { block: 0, row: 1 })
        );
    }

    #[test]
    fn cell_hit_selection_resize_and_drag_computations() {
        let hit = sample_hit();
        assert_eq!(cell_coords(&hit, 250.0, 110.0), Some((1, 1)));
        assert_eq!(cell_in_visible(&hit, 999.0, 999.0), Some((2, 2)));

        let mut resize = TableColResize::start(1u64, &hit, 0, 200.0).unwrap();
        assert!(!resize.update(200.1));
        assert!(resize.update(110.0));
        assert_eq!(resize.widths[0], plinth_typeset::MIN_TABLE_COL_WIDTH);

        let sel = TableSelection {
            doc: 7u64,
            revision: 3,
            block: 0,
            range: 0..40,
            anchor: (2, 2),
            focus: (0, 1),
        };
        assert_eq!(sel.rows(), 0..=2);
        assert_eq!(sel.cols(), 1..=2);
        assert!(sel.matches(7, 3));
        assert!(!sel.matches(7, 4));

        let mut row_drag = TableHandleDrag::start_for_control(
            7u64,
            3,
            &hit,
            TableControl::Row(1),
            (100.0, 110.0),
            0,
        )
        .unwrap();
        assert!(row_drag.matches(7, 3));
        assert!(!row_drag.matches(7, 4));
        row_drag.update(Some(&hit), 100.0, 111.0);
        assert!(!row_drag.dragging);
        row_drag.update(Some(&hit), 100.0, 168.0);
        assert!(row_drag.dragging);
        assert_eq!(row_drag.drop_boundary, 3);
        assert_eq!(row_drag.dest, 2);
    }

    #[test]
    fn clamping_preserves_cell_boundaries_for_cjk_and_table_math() {
        let md = "| 术语 | 公式 |\n| --- | --- |\n| 中文 | $|x|$ |\n";
        let rope = Rope::from_str(md);
        let range = 0..md.len();

        let snapped = snap_click_byte_to_cell(&rope, &range, 1, 0, Some(0)).unwrap();
        assert_eq!(&md[snapped..snapped + "中文".len()], "中文");

        let dragged = clamp_drag_byte_to_cell(&rope, &range, 1, 1, Some(0)).unwrap();
        assert!(&md[dragged..].starts_with(" $|x|$"));

        let word_full = Selection::new(0, rope.len_chars());
        let (clamped, pos) = clamp_selection_to_cell(&rope, &range, 1, 1, word_full, 0).unwrap();
        let selected_bytes = rope.char_to_byte(clamped.anchor)..rope.char_to_byte(clamped.head);
        assert_eq!(&md[selected_bytes], "$|x|$");
        assert_eq!(pos, clamped.anchor);
    }

    #[test]
    fn table_cell_helpers_and_selection_key_routes_behave_accurately() {
        let md = "| 标题 | 备注 |\n| --- | --- |\n| 一 | 二 |\n";
        let caret = table_cell_caret_byte(md, 1, 1).unwrap();
        assert_eq!(&md[caret..caret + "二".len()], "二");
        assert_eq!(copy_table_row(md, 1).as_deref(), Some("一\t二"));
        assert_eq!(copy_table_column(md, 0).as_deref(), Some("标题\n一"));

        assert_eq!(
            route_table_selection_key(Some(LiveKey::Escape), false, false, false, false),
            Some(TableSelectionKeyAction::Dismiss)
        );
        assert_eq!(
            route_table_selection_key(Some(LiveKey::Backspace), false, false, false, false),
            Some(TableSelectionKeyAction::ClearCells)
        );
        assert_eq!(
            route_table_selection_key(Some(LiveKey::ArrowUp), false, false, false, false),
            Some(TableSelectionKeyAction::MoveToCell { start: true })
        );
        assert_eq!(
            route_table_selection_key(Some(LiveKey::Tab), false, false, false, false),
            Some(TableSelectionKeyAction::MoveToCell { start: false })
        );
        assert_eq!(
            route_table_selection_key(Some(LiveKey::Char('x')), true, false, false, false),
            Some(TableSelectionKeyAction::ClearAndPassThrough)
        );
        assert_eq!(
            route_table_selection_key(Some(LiveKey::Char('c')), true, true, false, false),
            None
        );

        assert_eq!(
            route_block_selection_key(Some(LiveKey::Escape), false, false, false, false),
            Some(BlockSelectionKeyAction::Dismiss)
        );
        assert_eq!(
            route_block_selection_key(Some(LiveKey::Delete), false, false, false, false),
            Some(BlockSelectionKeyAction::DeleteBlocks)
        );
        assert_eq!(
            route_block_selection_key(Some(LiveKey::End), false, false, false, false),
            Some(BlockSelectionKeyAction::MoveToEdge { end: true })
        );
        assert_eq!(
            route_block_selection_key(Some(LiveKey::Enter), false, false, false, false),
            Some(BlockSelectionKeyAction::MoveToEdge { end: false })
        );
        assert_eq!(
            route_block_selection_key(None, true, false, false, false),
            Some(BlockSelectionKeyAction::ClearAndPassThrough)
        );
    }

    #[test]
    fn shift_click_table_selection_starts_extends_and_skips_same_cell() {
        let md = "| A | B |\n| --- | --- |\n| c1 | c2 |\n";
        let rope = Rope::from_str(md);
        let mut hit = sample_hit();
        hit.range = 0..md.len();
        let caret_in_a = md.find('A').unwrap();

        // 同单元格不建矩形选区。
        assert!(
            shift_click_table_selection(1u64, 1, &rope, &hit, (0, 0), None, Some(caret_in_a))
                .is_none()
        );

        // 跨单元格从 A(0,0) 扩到 c2(1,1)。
        let created =
            shift_click_table_selection(1u64, 1, &rope, &hit, (1, 1), None, Some(caret_in_a))
                .expect("table selection");
        assert_eq!(created.anchor, (0, 0));
        assert_eq!(created.focus, (1, 1));

        // 已有活跃表格选区时继续移动 focus。
        let extended =
            shift_click_table_selection(1u64, 1, &rope, &hit, (1, 0), Some(&created), None)
                .expect("extended selection");
        assert_eq!(extended.anchor, (0, 0));
        assert_eq!(extended.focus, (1, 0));
    }
}
