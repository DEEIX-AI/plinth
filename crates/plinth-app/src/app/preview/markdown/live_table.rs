//! 可编辑 Markdown 预览中的表格实时编辑、选区操作、TSV 粘贴与右键菜单适配器。

use plinth_richtext::{TableStep, commands, copy_table_column, copy_table_row, table_cell_at};

use super::*;

fn is_table_col_mutation(op: &str) -> bool {
    matches!(
        op,
        "column"
            | "column-left"
            | "delete-column"
            | "cut-column"
            | "move-col-left"
            | "move-col-right"
    ) || op.starts_with("insert-col:")
        || op.starts_with("move-col-to:")
}

impl App {
    // Reuse the revision-bound selection overlay for visual cells that have no
    // source text yet. A regular single-cell selection still uses normal editing.
    pub(in crate::app) fn selected_missing_cell(&self) -> Option<commands::MissingCell> {
        let sel = self.active_table_selection()?;
        if sel.anchor != sel.focus {
            return None;
        }
        let doc = self.editor.active()?;
        let rope = doc.text().rope()?;
        let cell = commands::missing_table_cell(
            self.markdown_parse_options(),
            rope,
            &sel.range,
            sel.focus,
        )?;
        (doc.selection.is_empty() && self.live_caret_source() == Some(cell.anchor)).then_some(cell)
    }

    pub(in crate::app) fn fill_missing_cell(&mut self, text: &str) -> bool {
        let Some(cell) = self.selected_missing_cell() else {
            return false;
        };
        if text.is_empty() {
            return true;
        }
        let Some(rope) = self.editor.active().and_then(|d| d.text().rope()) else {
            return false;
        };
        let plan = cell.insert(rope, text);
        self.clear_table_selection_overlay();
        self.apply_edit_plan(plan, true);
        self.finish_live_edit();
        true
    }

    /// 执行表格工具栏或右键菜单「表格」中的操作 `op`。
    pub(crate) fn live_table_tool(&mut self, op: &str) -> bool {
        let Some(live) = self.live_leaf().filter(|l| l.table) else {
            return false;
        };
        if op == "reset-widths" {
            return self.reset_table_col_widths(live.block);
        }
        let Some(caret) = self.live_caret_source() else {
            return false;
        };
        let Some(rope) = self.editor.active().and_then(|d| d.text().rope()) else {
            return false;
        };
        let plan = if let Some(cell) = self.selected_missing_cell() {
            let (row, col) = cell.position;
            commands::plan_table_op(live.parse_options, rope, live.leaf.clone(), row, col, op)
        } else {
            commands::plan_table_tool(rope, &live, caret, op)
        };
        let Some(plan) = plan else {
            return false;
        };
        self.apply_edit_plan(plan, true);
        self.finish_live_edit();
        if op == "delete" {
            self.clear_or_shift_table_widths_on_delete(live.block);
        } else if is_table_col_mutation(op) {
            self.reset_table_col_widths(live.block);
        }
        true
    }

    /// 清空当前表格多单元格选区内的文字并把光标放到选区左上角格。
    pub(in crate::app) fn clear_table_selection(&mut self, sel: super::TableSelection) -> bool {
        self.clear_table_selection_overlay();
        let Some(rope) = self.editor.active().and_then(|d| d.text().rope()) else {
            return false;
        };
        let rows = sel.rows();
        let cols = sel.cols();
        let Some(plan) =
            commands::plan_clear_cells(self.markdown_parse_options(), rope, sel.range, rows, cols)
        else {
            return false;
        };
        self.focus = Focus::Editor;
        self.apply_edit_plan(plan, true);
        self.start_live_editing();
        self.finish_live_edit();
        self.reset_blink();
        true
    }

    /// 按悬停手柄或行列菜单指定的坐标对表格执行操作 `op`（含复制、选中整表与结构修改）。
    pub(crate) fn run_table_handle_op(
        &mut self,
        range: std::ops::Range<usize>,
        row: usize,
        col: usize,
        op: &str,
    ) -> bool {
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let readonly = doc.readonly_reason().is_some();
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let end = range.end.min(rope.len_bytes());
        let range = range.start.min(end)..end;
        if range.start >= range.end {
            return false;
        }
        let table_block = self
            .hits
            .markdown_tables
            .iter()
            .find(|t| t.range.start == range.start)
            .map(|t| t.block);
        if op == "reset-widths" {
            return table_block.is_some_and(|block| self.reset_table_col_widths(block));
        }
        let Some(slice) = rope.get_byte_slice(range.clone()) else {
            return false;
        };
        let opts = self.markdown_parse_options();
        let text = slice.to_string();
        match op {
            "copy-table" => {
                let markdown = text.trim_end();
                if self.clipboard.set_text(markdown.to_owned(), false) {
                    self.sync_markdown_copy_source(&[markdown]);
                    self.flash(t!("preview-table-copied"));
                } else {
                    self.link.shared.copied_markdown_source.borrow_mut().take();
                    self.flash(t!("editor-paste-clipboard-unavailable"));
                }
                return true;
            }
            "copy-row" => {
                if let Some(row_text) = copy_table_row(opts, &text, row) {
                    self.set_clipboard(row_text, false);
                    self.flash(t!("preview-table-row-copied"));
                    return true;
                }
                return false;
            }
            "copy-column" => {
                if let Some(col_text) = copy_table_column(opts, &text, col) {
                    self.set_clipboard(col_text, false);
                    self.flash(t!("preview-table-column-copied"));
                    return true;
                }
                return false;
            }
            "cut-row" => {
                if readonly {
                    return false;
                }
                if let Some(row_text) = copy_table_row(opts, &text, row)
                    && let Some(plan) =
                        commands::plan_table_op(opts, rope, range, row, col, "delete-row")
                {
                    self.focus = Focus::Editor;
                    self.apply_edit_plan(plan, true);
                    self.finish_live_edit();
                    self.reset_blink();
                    self.set_clipboard(row_text, false);
                    self.flash(t!("preview-table-row-cut"));
                    return true;
                }
                return false;
            }
            "cut-column" => {
                if readonly {
                    return false;
                }
                if let Some(col_text) = copy_table_column(opts, &text, col)
                    && let Some(plan) =
                        commands::plan_table_op(opts, rope, range, row, col, "delete-column")
                {
                    self.focus = Focus::Editor;
                    self.apply_edit_plan(plan, true);
                    self.finish_live_edit();
                    if let Some(block) = table_block {
                        self.reset_table_col_widths(block);
                    }
                    self.reset_blink();
                    self.set_clipboard(col_text, false);
                    self.flash(t!("preview-table-column-cut"));
                    return true;
                }
                return false;
            }
            "select-table" => {
                let Some(hit) = self
                    .hits
                    .markdown_tables
                    .iter()
                    .find(|t| t.range.start == range.start)
                    .cloned()
                else {
                    return false;
                };
                let caret = plinth_richtext::table_cell_caret_byte(opts, &text, 0, 0)
                    .map_or(range.start, |rel| range.start + rel);
                let pos = rope.byte_to_char(caret.min(range.end));
                let doc_id = doc.id;
                let doc_rev = doc.revision;
                if let Some(doc) = self.editor.active_mut() {
                    doc.goal_cell = None;
                    doc.collapse_selections();
                    doc.selection = plinth_core::Selection::point(pos);
                }
                self.set_table_selection_overlay(super::TableSelection {
                    doc: doc_id,
                    revision: doc_rev,
                    block: hit.block,
                    range,
                    anchor: (0, 0),
                    focus: (
                        hit.rows.len().saturating_sub(1),
                        hit.cols.len().saturating_sub(1),
                    ),
                });
                self.focus = Focus::Editor;
                self.start_live_editing();
                self.reset_blink();
                self.request_redraw();
                return true;
            }
            _ => {}
        }
        if readonly {
            return false;
        }
        let Some(plan) = commands::plan_table_op(opts, rope, range, row, col, op) else {
            return false;
        };
        self.focus = Focus::Editor;
        self.apply_edit_plan(plan, true);
        self.finish_live_edit();
        if let Some(block) = table_block {
            if op == "delete" {
                self.clear_or_shift_table_widths_on_delete(block);
            } else if is_table_col_mutation(op) {
                self.reset_table_col_widths(block);
            }
        }
        self.reset_blink();
        true
    }

    /// 返回光标位于表格中时右键菜单的「表格」子菜单；不在表格中时为 `None`。
    pub(in crate::app) fn live_table_menu(
        &self,
    ) -> Option<Vec<crate::app::input::context_menu::MenuEntry>> {
        use crate::app::input::context_menu::{MenuCommand, MenuEntry};
        let live = self.live_leaf().filter(|l| l.table)?;
        let has_custom = self.table_has_custom_widths(live.block);
        let item = |op| MenuEntry::Item(MenuCommand::Table(op), true);
        Some(vec![
            item("row-above"),
            item("row"),
            item("column-left"),
            item("column"),
            MenuEntry::Separator,
            item("move-row-up"),
            item("move-row-down"),
            item("move-col-left"),
            item("move-col-right"),
            MenuEntry::Separator,
            item("sort-asc"),
            item("sort-desc"),
            MenuEntry::Separator,
            item("left"),
            item("center"),
            item("right"),
            MenuEntry::Separator,
            MenuEntry::Item(MenuCommand::Table("reset-widths"), has_custom),
            MenuEntry::Separator,
            item("delete-row"),
            item("delete-column"),
            item("delete"),
        ])
    }

    /// 光标在表格的单元格中时，按 Tab、⇧Tab、回车切换单元格；若末行全空且按回车则删去空尾行并退出表格。
    pub(super) fn live_table_step(&mut self, step: TableStep) -> bool {
        let Some(live) = self.live_leaf().filter(|l| l.table) else {
            return false;
        };
        let Some(caret) = self.live_caret_source() else {
            return false;
        };
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        if step == TableStep::Down
            && let Some(plan) = commands::plan_table_empty_last_row_exit(
                rope,
                &live,
                caret,
                doc.line_ending == plinth_core::LineEnding::CrLf,
            )
        {
            self.apply_edit_plan(plan, true);
            self.finish_live_edit();
            self.reset_blink();
            self.request_redraw();
            return true;
        }
        let missing_col = self.selected_missing_cell().map(|cell| cell.position.1);
        let Some(plan) = commands::plan_table_step_from(rope, &live, caret, step, missing_col)
        else {
            return false;
        };
        let overlay = plan.missing_cell.map(|cell| super::TableSelection {
            doc: doc.id,
            revision: doc.revision,
            block: live.block,
            range: live.leaf.clone(),
            anchor: cell,
            focus: cell,
        });
        let (tx, target_selection) = plan.into_transaction(rope, doc.selection, doc.line_ending);
        if let Some(tx) = tx {
            let start = tx.changes.first().map_or(0, |c| c.start);
            if !doc.fits_edit(start, start) {
                return true;
            }
            self.commit_live_transaction(tx, true);
        } else if let Some(doc) = self.editor.active_mut() {
            doc.goal_cell = None;
            doc.collapse_selections();
            doc.selection = target_selection;
        }
        self.clear_table_selection_overlay();
        if let Some(sel) = overlay {
            self.set_table_selection_overlay(sel);
        }
        self.finish_live_edit();
        self.reset_blink();
        self.request_redraw();
        true
    }

    /// 将多格或单值 TSV 文本写入表格矩形选区，按需自动扩充行列并保留更新后的表格选区。
    pub(in crate::app) fn paste_into_table_selection(
        &mut self,
        sel: super::TableSelection,
        tsv: &str,
    ) -> bool {
        let Some(rope) = self.editor.active().and_then(|d| d.text().rope()) else {
            return false;
        };
        let Some((plan, rows, cols)) = commands::plan_paste_table_tsv(
            self.markdown_parse_options(),
            rope,
            sel.range.clone(),
            sel.rows(),
            sel.cols(),
            tsv,
        ) else {
            return false;
        };
        let removed_bytes =
            rope.char_to_byte(plan.replace.end) - rope.char_to_byte(plan.replace.start);
        let inserted_bytes = plan.insert.len();
        let block = sel.block;
        let old_range = sel.range;
        self.clear_table_selection_overlay();
        self.focus = Focus::Editor;
        self.apply_edit_plan(plan, true);
        self.start_live_editing();
        self.finish_live_edit();
        if let Some(doc) = self.editor.active()
            && let Some(rope) = doc.text().rope()
        {
            let new_end = self
                .preview
                .markdown
                .session
                .parsed
                .as_ref()
                .and_then(|p| {
                    p.leaves
                        .iter()
                        .find(|l| l.table && l.range.start == old_range.start)
                        .map(|l| l.range.end)
                })
                .unwrap_or_else(|| {
                    (old_range.end + inserted_bytes)
                        .saturating_sub(removed_bytes)
                        .min(rope.len_bytes())
                });
            let doc_id = doc.id;
            self.set_table_selection_overlay(super::TableSelection {
                doc: doc_id,
                revision: doc.revision,
                block,
                range: old_range.start..new_end,
                anchor: (*rows.start(), *cols.start()),
                focus: (*rows.end(), *cols.end()),
            });
        }
        self.reset_blink();
        self.request_redraw();
        true
    }

    /// 光标位于单个表格单元格内时，将含制表符的 TSV 文本从当前单元格起按网格展开粘贴。
    pub(in crate::app) fn paste_tsv_at_table_caret(&mut self, tsv: &str) -> bool {
        if !tsv.contains('\t') {
            return false;
        }
        self.paste_grid_at_table_caret(tsv)
    }

    /// 光标位于单个表格单元格内时，将结构化多格 TSV/换行网格从当前单元格起展开粘贴。
    pub(in crate::app) fn paste_grid_at_table_caret(&mut self, grid: &str) -> bool {
        let Some(live) = self.live_leaf().filter(|l| l.table) else {
            return false;
        };
        let Some(caret) = self.live_caret_source() else {
            return false;
        };
        let Some(rope) = self.editor.active().and_then(|d| d.text().rope()) else {
            return false;
        };
        let range = live.leaf.start..live.leaf.end.min(rope.len_bytes());
        let Some(slice) = rope.get_byte_slice(range.clone()) else {
            return false;
        };
        let text = slice.to_string();
        let Some((r, c)) =
            table_cell_at(live.parse_options, &text, caret.saturating_sub(range.start))
        else {
            return false;
        };
        let Some((plan, _, _)) =
            commands::plan_paste_table_tsv(live.parse_options, rope, range, r..=r, c..=c, grid)
        else {
            return false;
        };
        self.apply_edit_plan(plan, true);
        self.finish_live_edit();
        self.reset_blink();
        self.request_redraw();
        true
    }

    /// 表格单元格中按 ⇧↩ 插入 `<br>` 软换行。
    pub(super) fn live_table_line_break(&mut self) -> bool {
        let leaf = self.live_leaf();
        let Some(doc) = self.editor.active() else {
            return false;
        };
        if !doc.extra_selections().is_empty() {
            return false;
        }
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let Some(plan) = commands::plan_table_line_break(rope, leaf.as_ref(), doc.selection) else {
            return false;
        };
        self.apply_edit_plan(plan, true);
        self.finish_live_edit();
        self.reset_blink();
        self.request_redraw();
        true
    }

    /// 在光标所在的表格之后另起一段（⌘⇧↩）。
    pub(super) fn live_leave_table(&mut self) -> bool {
        let Some(leaf) = self.live_leaf().filter(|l| l.table) else {
            return false;
        };
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let crlf = doc.line_ending == plinth_core::LineEnding::CrLf;
        let Some(plan) = commands::plan_leave_table(rope, &leaf, crlf) else {
            return false;
        };
        self.apply_edit_plan(plan, false);
        self.finish_live_edit();
        true
    }
}
