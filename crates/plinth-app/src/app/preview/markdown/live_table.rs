//! 可编辑 Markdown 预览中的表格实时编辑、选区操作、TSV 粘贴与右键菜单适配器。

use plinth_richtext::{commands, copy_table_column, copy_table_row, table_cell_at};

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
    pub(super) fn editable_table_leaf(&self) -> Option<plinth_richtext::LiveLeaf> {
        self.live_source()?
            .command_leaf_at(self.live_caret_source()?)
            .filter(|l| l.kind.is_table())
    }

    pub(super) fn apply_table_plan(&mut self, plan: plinth_richtext::EditPlan) -> bool {
        if !self.apply_edit_plan(plan, true) {
            return false;
        }
        self.finish_live_edit();
        true
    }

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
        if self.apply_table_plan(plan) {
            self.clear_table_selection_overlay();
        }
        true
    }

    /// 执行表格工具栏或右键菜单「表格」中的操作 `op`。
    pub(crate) fn live_table_tool(&mut self, op: &str) -> bool {
        let Some(live) = self.editable_table_leaf() else {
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
        if !self.apply_table_plan(plan) {
            return false;
        }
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
        if !self.apply_table_plan(plan) {
            return false;
        }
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
                if self.set_clipboard(markdown.to_owned(), false) {
                    self.sync_markdown_copy_source(&[markdown]);
                    self.flash(t!("preview-table-copied"));
                }
                return true;
            }
            "copy-row" | "copy-column" | "cut-row" | "cut-column" => {
                let cut = matches!(op, "cut-row" | "cut-column");
                if cut && readonly {
                    return false;
                }
                let column = matches!(op, "copy-column" | "cut-column");
                let content = if column {
                    copy_table_column(opts, &text, col)
                } else {
                    copy_table_row(opts, &text, row)
                };
                let Some(content) = content else {
                    return false;
                };
                if !cut {
                    if self.set_clipboard(content, false) {
                        self.flash(if column {
                            t!("preview-table-column-copied")
                        } else {
                            t!("preview-table-row-copied")
                        });
                    }
                    return true;
                }

                // 先验证能删除，再写剪贴板。两步都成功才改动表格、焦点和列宽。
                let delete = if column {
                    "delete-column"
                } else {
                    "delete-row"
                };
                let Some(plan) = commands::plan_table_op(opts, rope, range, row, col, delete)
                else {
                    return false;
                };
                if !self.set_clipboard(content, false) {
                    return true;
                }
                self.focus = Focus::Editor;
                if !self.apply_table_plan(plan) {
                    return false;
                }
                if column && let Some(block) = table_block {
                    self.reset_table_col_widths(block);
                }
                self.reset_blink();
                self.flash(if column {
                    t!("preview-table-column-cut")
                } else {
                    t!("preview-table-row-cut")
                });
                return true;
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
        if !self.apply_table_plan(plan) {
            return false;
        }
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
        let live = self.editable_table_leaf()?;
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

    /// 应用步进及省略格选区，绑定到产生计划的文档版本。
    pub(super) fn apply_table_step(
        &mut self,
        plan: commands::TableStepPlan,
        block: usize,
        range: std::ops::Range<usize>,
    ) {
        let Some(doc) = self.editor.active() else {
            return;
        };
        let Some(rope) = doc.text().rope() else {
            return;
        };
        let overlay = plan.missing_cell.map(|cell| super::TableSelection {
            doc: doc.id,
            revision: doc.revision,
            block,
            range,
            anchor: cell,
            focus: cell,
        });
        let (tx, target_selection) = plan.into_transaction(rope, doc.selection, doc.line_ending);
        if let Some(tx) = tx {
            if !self.commit_live_transaction(tx, true) {
                return;
            }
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
    }

    /// 仅在内容准备好、目标仍是原来的选区时提交整笔替换。
    pub(in crate::app) fn replace_table_selection(
        &mut self,
        sel: super::TableSelection,
        text: &str,
        placeholder: Option<std::ops::Range<usize>>,
    ) -> Option<(DocumentId, usize)> {
        if self.active_table_selection().as_ref() != Some(&sel) {
            return None;
        }
        let rope = self.editor.active()?.text().rope()?;
        let (plan, start) = commands::plan_replace_table_cells(
            self.markdown_parse_options(),
            rope,
            sel.range.clone(),
            sel.rows(),
            sel.cols(),
            text,
            placeholder,
        )?;
        if !self.apply_table_plan(plan) {
            return None;
        }
        self.clear_table_selection_overlay();
        self.reset_blink();
        Some((sel.doc, start))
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
        self.focus = Focus::Editor;
        if !self.apply_table_plan(plan) {
            return false;
        }
        self.clear_table_selection_overlay();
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
                        .find(|l| l.kind.is_table() && l.range.start == old_range.start)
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
        let Some(live) = self.editable_table_leaf() else {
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
        self.apply_table_plan(plan)
    }
}
