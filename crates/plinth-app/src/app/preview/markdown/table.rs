//! 可编辑 Markdown 表格的绘制几何和鼠标命中。

use plinth_render::Rect;
pub(crate) use plinth_richtext::table::{
    TableBar, TableHover, col_boundaries, col_pill_rect, col_plus_rect, col_resize_at,
    corner_button_rect, hover_at, row_boundaries, row_pill_rect, row_plus_rect,
};

use super::{App, DocumentId};
use crate::app::MarkdownDrag;

/// 实时表格的矩形多单元格选区（从锚点格到焦点格，行号均按视觉行计）。
pub(crate) type TableSelection = plinth_richtext::TableSelection<DocumentId>;

/// 正在进行的表格列宽拖拽状态。
pub(crate) type TableColResize = plinth_richtext::TableColResize<super::MarkdownVersion>;

/// 正在进行的表格行或列手柄拖拽状态。
pub(crate) type TableHandleDrag = plinth_richtext::TableHandleDrag<DocumentId>;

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
        if !self.markdown_hits_current() {
            return None;
        }
        let hit = self
            .hits
            .markdown_tables
            .iter()
            .find(|hit| hit.visible.contains(x, y))?;
        let (row, col) = plinth_richtext::table::cell_coords(hit, x, y)?;
        Some((hit.clone(), row, col))
    }

    /// 拖选时纵坐标已按自动滚动后的视口夹紧，不能再截到上一帧可见的行。
    pub(super) fn table_cell_in(&self, start: usize, x: f32, y: f32) -> Option<(usize, usize)> {
        if !self.markdown_hits_current() {
            return None;
        }
        let hit = self
            .hits
            .markdown_tables
            .iter()
            .find(|hit| hit.range.start == start)?;
        let mut hit = hit.clone();
        hit.visible.y = hit.rect.y;
        hit.visible.h = hit.rect.h;
        plinth_richtext::table::cell_in_visible(&hit, x, y)
    }
}

impl App {
    pub(super) fn press_table_control(
        &mut self,
        start: usize,
        action: plinth_richtext::overlay::TableControl,
        rect: Rect,
    ) {
        use crate::app::input::context_menu::{MenuTarget, TableMenuKind};
        use plinth_richtext::overlay::TableControl;
        let Some(version) = self
            .hits
            .markdown_version
            .filter(|_| self.markdown_hits_current())
        else {
            return;
        };
        let readonly = self
            .editor
            .active()
            .is_none_or(|doc| doc.readonly_reason().is_some());
        let Some(hit) = self
            .hits
            .markdown_tables
            .iter()
            .find(|hit| hit.range.start == start)
            .cloned()
        else {
            return;
        };
        let (kind, position) = match action {
            TableControl::InsertColumn(at) => {
                if !readonly {
                    self.run_table_handle_op(hit.range, 0, 0, &format!("insert-col:{at}"));
                }
                return;
            }
            TableControl::InsertRow(at) => {
                if !readonly {
                    self.run_table_handle_op(hit.range, 0, 0, &format!("insert-row:{at}"));
                }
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
                version,
                block: hit.block,
                range: hit.range,
                kind,
            },
            position,
        );
    }

    /// 若点中了可拖拽的表格行手柄（数据行 `row >= 1`）或列手柄，进入 `Drag::Markdown(MarkdownDrag::TableHandle)` 准备状态。
    pub(in crate::app) fn start_table_handle_drag(
        &mut self,
        link_index: usize,
        start: (f32, f32),
    ) -> bool {
        use plinth_richtext::overlay::ControlHandle;
        if !self.markdown_hits_current() {
            return false;
        }
        let Some((doc_id, revision)) = self
            .editor
            .active()
            .filter(|doc| doc.readonly_reason().is_none())
            .map(|doc| (doc.id, doc.revision))
        else {
            return false;
        };
        let Some(ControlHandle::Table {
            start: byte,
            action,
        }) = self.hits.control(link_index)
        else {
            return false;
        };
        let byte = *byte;
        let action = *action;
        let Some(hit) = self
            .hits
            .markdown_tables
            .iter()
            .find(|t| t.range.start == byte)
            .cloned()
        else {
            return false;
        };
        let Some(drag) =
            TableHandleDrag::start_for_control(doc_id, revision, &hit, action, start, link_index)
        else {
            return false;
        };
        self.preview.markdown.table_drag_fx.clear();
        self.preview.markdown.table_drag_fx.pointer = start;
        self.preview.markdown.table_drag = Some(drag);
        self.pointer.drag = crate::app::Drag::Markdown(MarkdownDrag::TableHandle);
        true
    }

    /// 更新表格行或列拖拽的落点指示线与目标下标。
    pub(in crate::app) fn drag_table_handle(&mut self, x: f32, y: f32) {
        self.preview.markdown.table_drag_fx.pointer = (x, y);
        let Some(mut drag) = self.preview.markdown.table_drag.take() else {
            return;
        };
        if !self
            .editor
            .active()
            .is_some_and(|doc| drag.matches(doc.id, doc.revision))
        {
            self.preview.markdown.table_drag_fx.cancel_drag();
            self.request_redraw();
            return;
        }
        let hit = self
            .hits
            .markdown_tables
            .iter()
            .find(|t| t.range == drag.range);
        drag.update(hit, x, y);
        self.preview.markdown.table_drag = Some(drag);
        self.request_redraw();
    }

    /// 取消进行中的表格行/列手柄拖拽（不修改文档内容），返回是否确实取消了拖拽。
    pub(in crate::app) fn cancel_table_drag(&mut self) -> bool {
        let is_table_drag = matches!(
            self.pointer.drag,
            crate::app::Drag::Markdown(MarkdownDrag::TableHandle)
        );
        if !is_table_drag && self.preview.markdown.table_drag.is_none() {
            return false;
        }
        self.preview.markdown.table_drag = None;
        self.preview.markdown.table_drag_fx.cancel_drag();
        if is_table_drag {
            self.pointer.drag = crate::app::Drag::None;
        }
        self.refresh_pointer_hover();
        self.update_cursor_icon();
        self.request_redraw();
        true
    }

    /// 松开鼠标完成表格手柄拖拽：未超过拖拽阈值时按常规点击弹出菜单，否则执行重排。
    pub(in crate::app) fn finish_table_handle_drag(&mut self) {
        let Some(drag) = self.preview.markdown.table_drag.take() else {
            return;
        };
        if !self
            .editor
            .active()
            .is_some_and(|doc| drag.matches(doc.id, doc.revision))
        {
            self.preview.markdown.table_drag_fx.cancel_drag();
            return;
        }
        if !drag.dragging {
            self.preview.markdown.table_drag_fx.cancel_drag();
            // 悬停后重绘会改变控件列表，即便文档没变，旧索引也可能指向插入按钮。
            use plinth_richtext::overlay::{ControlHandle, TableControl};
            let action = if drag.is_row {
                TableControl::Row(drag.from)
            } else {
                TableControl::Column(drag.from)
            };
            if self.hits.control(drag.link_index)
                == Some(&ControlHandle::Table {
                    start: drag.range.start,
                    action,
                })
            {
                self.open_markdown_link(drag.link_index);
            }
            return;
        }
        let card_origin = self.preview.markdown.table_drag_fx.card_origin(drag.is_row);
        let animate = self.motion_on(plinth_config::Motion::TableDrag);
        let table_start = drag.range.start;
        let moved = if drag.dest != drag.from {
            let (row, col, op) = if drag.is_row {
                (drag.from, 0, format!("move-row-to:{}", drag.dest))
            } else {
                (0, drag.from, format!("move-col-to:{}", drag.dest))
            };
            self.run_table_handle_op(drag.range, row, col, &op)
        } else {
            false
        };
        if moved {
            if let Some(doc) = self.editor.active() {
                let target = super::table_drag_fx::TableDropTarget {
                    doc: doc.id,
                    revision: doc.revision,
                    block: drag.block,
                    table_start,
                    is_row: drag.is_row,
                    dest_index: drag.dest,
                };
                self.preview
                    .markdown
                    .table_drag_fx
                    .start_drop_glide(target, card_origin, animate);
            } else {
                self.preview.markdown.table_drag_fx.cancel_drag();
            }
        } else {
            self.preview.markdown.table_drag_fx.start_drop_glide(
                super::table_drag_fx::TableDropTarget {
                    doc: drag.doc,
                    revision: drag.revision,
                    block: drag.block,
                    table_start,
                    is_row: drag.is_row,
                    dest_index: drag.from,
                },
                card_origin,
                animate,
            );
        }
        self.request_redraw();
    }

    /// 查找点 `(x, y)` 命中的表格列右边界分隔线：`(顶层块序号, 列序号)`。
    pub(in crate::app) fn table_col_resize_at(&self, x: f32, y: f32) -> Option<(usize, usize)> {
        if !self.markdown_hits_current() {
            return None;
        }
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
        let Some(version) = self
            .hits
            .markdown_version
            .filter(|_| self.markdown_hits_current())
        else {
            return false;
        };
        let Some(hit) = self.hits.markdown_tables.iter().find(|t| t.block == block) else {
            return false;
        };
        let Some(resize) = TableColResize::start(version, hit, col, x) else {
            return false;
        };
        self.preview.markdown.table_col_resize = Some(resize);
        self.preview.markdown.table_hover = None;
        self.request_redraw();
        true
    }

    /// 拖动表格列边界更新列宽（不低于 [`plinth_typeset::MIN_TABLE_COL_WIDTH`]），超宽时自动触发横向滚动。
    pub(in crate::app) fn drag_table_col_resize(&mut self, x: f32) {
        let Some(mut drag) = self.preview.markdown.table_col_resize.take() else {
            return;
        };
        let version = drag.doc;
        if !self.markdown_version_matches(Some(version)) {
            self.request_redraw();
            return;
        }
        if drag.update(x) {
            self.preview
                .markdown
                .table_col_widths
                .entry(version.doc)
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
