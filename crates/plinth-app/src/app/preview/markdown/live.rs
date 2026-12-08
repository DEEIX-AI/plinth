//! Markdown 预览中的实时编辑适配器：将窗口按键与菜单操作转发至 `plinth_richtext`。

use plinth_richtext::{
    BackspaceAction, DeleteAction, FenceEnterRule, InputRulePlan, LiveKey, LiveKeyAction,
    LiveKeyModifiers, commands, input_rules,
};

use super::*;

/// 将 `winit` 按键转换为内核平台无关按键表示。
pub(super) fn to_live_key(key: &Key) -> Option<LiveKey> {
    match key {
        Key::Named(NamedKey::ArrowLeft) => Some(LiveKey::ArrowLeft),
        Key::Named(NamedKey::ArrowRight) => Some(LiveKey::ArrowRight),
        Key::Named(NamedKey::ArrowUp) => Some(LiveKey::ArrowUp),
        Key::Named(NamedKey::ArrowDown) => Some(LiveKey::ArrowDown),
        Key::Named(NamedKey::PageUp) => Some(LiveKey::PageUp),
        Key::Named(NamedKey::PageDown) => Some(LiveKey::PageDown),
        Key::Named(NamedKey::Home) => Some(LiveKey::Home),
        Key::Named(NamedKey::End) => Some(LiveKey::End),
        Key::Named(NamedKey::Enter) => Some(LiveKey::Enter),
        Key::Named(NamedKey::Backspace) => Some(LiveKey::Backspace),
        Key::Named(NamedKey::Delete) => Some(LiveKey::Delete),
        Key::Named(NamedKey::Tab) => Some(LiveKey::Tab),
        Key::Named(NamedKey::Escape) => Some(LiveKey::Escape),
        Key::Named(NamedKey::Space) => Some(LiveKey::Space),
        Key::Character(s) => {
            let mut chars = s.chars();
            let ch = chars.next()?;
            chars.next().is_none().then_some(LiveKey::Char(ch))
        }
        _ => None,
    }
}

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
    /// 实时 Markdown 模式下的两段式全选：首次选中当前块（段落、单元格或代码块正文），
    /// 再次触发或无局部选区时选中整篇正文（跳过隐藏的属性头）。
    pub(crate) fn live_select_all(&mut self) -> bool {
        if !self.markdown_live() {
            return false;
        }
        self.parse_markdown_inline();
        let body_start_char = self.property_body_start().unwrap_or(0);
        let leaf = self.live_leaf();
        let Some(doc) = self.editor.active_mut() else {
            return false;
        };
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let next =
            plinth_richtext::plan_select_all(rope, leaf.as_ref(), doc.selection, body_start_char);
        doc.goal_cell = None;
        doc.collapse_selections();
        doc.selection = next;
        self.preview.markdown.table_selection = None;
        self.preview.markdown.selection = None;
        self.reset_blink();
        self.request_redraw();
        true
    }

    /// 可编辑的预览中 ↑↓ 按显示行移动光标（加 ⇧ 扩展选区），`PageUp` / `PageDown` 移动一屏；
    /// 正文里的回车、⇧ 回车见 [`App::live_enter`]。
    pub(super) fn live_key(&mut self, key: &Key, cmd: bool, area: plinth_render::Rect) -> bool {
        if let Some(sel) = self.active_table_selection() {
            match key {
                Key::Named(NamedKey::Escape) => {
                    self.preview.markdown.table_selection = None;
                    self.request_redraw();
                    return true;
                }
                Key::Named(NamedKey::Backspace | NamedKey::Delete) if !cmd => {
                    return self.clear_table_selection(sel);
                }
                Key::Named(
                    NamedKey::ArrowLeft
                    | NamedKey::ArrowRight
                    | NamedKey::ArrowUp
                    | NamedKey::ArrowDown
                    | NamedKey::Tab
                    | NamedKey::Enter
                    | NamedKey::Home
                    | NamedKey::End,
                ) if !cmd => {
                    let (r, c) = match key {
                        Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowUp | NamedKey::Home) => {
                            (*sel.rows().start(), *sel.cols().start())
                        }
                        _ => sel.focus,
                    };
                    self.preview.markdown.table_selection = None;
                    if let Some(doc) = self.editor.active()
                        && let Some(rope) = doc.text().rope()
                    {
                        let end = sel.range.end.min(rope.len_bytes());
                        let text = rope.byte_slice(sel.range.start..end).to_string();
                        if let Some(rel) = plinth_preview::markdown::cells::cell_caret(&text, r, c)
                        {
                            let pos = rope.byte_to_char((sel.range.start + rel).min(end));
                            if let Some(doc) = self.editor.active_mut() {
                                doc.goal_cell = None;
                                doc.collapse_selections();
                                doc.selection = plinth_core::Selection::point(pos);
                            }
                        }
                    }
                    self.focus = Focus::Editor;
                    self.start_live_editing();
                    self.reset_blink();
                    self.request_redraw();
                    return true;
                }
                Key::Character(_)
                    if !cmd
                        && !self.pointer.modifiers.alt_key()
                        && !self.pointer.modifiers.control_key() =>
                {
                    let _ = self.clear_table_selection(sel);
                    return false;
                }
                _ => {}
            }
        }
        if let Some(sel) = self.active_block_selection() {
            match key {
                Key::Named(NamedKey::Escape) => {
                    self.preview.markdown.blocks.clear_selection();
                    self.request_redraw();
                    return true;
                }
                Key::Named(NamedKey::Backspace | NamedKey::Delete) if !cmd => {
                    return self.delete_block_selection();
                }
                Key::Named(
                    NamedKey::ArrowLeft
                    | NamedKey::ArrowRight
                    | NamedKey::ArrowUp
                    | NamedKey::ArrowDown
                    | NamedKey::Home
                    | NamedKey::End
                    | NamedKey::Enter,
                ) if !cmd => {
                    let target_byte = match key {
                        Key::Named(NamedKey::ArrowRight | NamedKey::ArrowDown | NamedKey::End) => {
                            sel.ranges.last().map_or(0, |r| r.end)
                        }
                        _ => sel.ranges.first().map_or(0, |r| r.start),
                    };
                    self.preview.markdown.blocks.clear_selection();
                    if let Some(doc) = self.editor.active_mut()
                        && let Some(rope) = doc.text().rope()
                    {
                        let pos = rope.byte_to_char(target_byte.min(rope.len_bytes()));
                        doc.goal_cell = None;
                        doc.collapse_selections();
                        doc.selection = plinth_core::Selection::point(pos);
                    }
                    self.focus = Focus::Editor;
                    self.reset_blink();
                    self.request_redraw();
                    return true;
                }
                Key::Character(_)
                    if !cmd
                        && !self.pointer.modifiers.alt_key()
                        && !self.pointer.modifiers.control_key() =>
                {
                    self.preview.markdown.blocks.clear_selection();
                    return false;
                }
                _ => {}
            }
        }
        self.parse_markdown_inline();
        let Some(live_key) = to_live_key(key) else {
            return false;
        };
        let mods = LiveKeyModifiers {
            cmd,
            shift: self.pointer.modifiers.shift_key(),
            alt: self.pointer.modifiers.alt_key(),
            macos: cfg!(target_os = "macos"),
        };
        let in_table = self.live_leaf().is_some_and(|l| l.table);
        let Some(plinth_richtext::SessionEffect::LiveKey(action)) = self
            .preview
            .markdown
            .session
            .dispatch(plinth_richtext::SessionInput::Key {
                key: live_key,
                modifiers: mods,
                in_table,
            })
        else {
            return false;
        };
        use plinth_preview::markdown::cells::Step;
        if self.virtual_tail_active() {
            match action {
                LiveKeyAction::Backspace
                | LiveKeyAction::Horizontal { right: false }
                | LiveKeyAction::Vertical {
                    down: false,
                    page: false,
                }
                | LiveKeyAction::LineEdge { .. } => {
                    self.clear_virtual_tail();
                    return true;
                }
                LiveKeyAction::Vertical {
                    down: false,
                    page: true,
                } => {
                    self.clear_virtual_tail();
                    self.live_vertical(false, Some((area.h * 0.9).max(self.fonts.line_height)));
                    return true;
                }
                LiveKeyAction::Horizontal { right: true }
                | LiveKeyAction::Vertical { down: true, .. }
                | LiveKeyAction::Delete => return true,
                LiveKeyAction::SpaceRule | LiveKeyAction::FenceChar(_) => return false,
                LiveKeyAction::Enter { .. } => {
                    self.run(plinth_editor::Command::Insert("\n".to_owned()));
                    return true;
                }
                _ => self.clear_virtual_tail(),
            }
        }
        match action {
            LiveKeyAction::LineEdge { end } => self.live_line_edge(end),
            LiveKeyAction::LeaveFenced => self.live_leave_fenced(),
            LiveKeyAction::LeaveTable => self.live_leave_table(),
            LiveKeyAction::TableTool(op) => self.live_table_tool(op),
            LiveKeyAction::TabOrListShift { reverse } => {
                self.live_table_step(if reverse { Step::Previous } else { Step::Next })
                    || self.live_fenced_indent(reverse)
                    || self.live_list_shift(reverse)
            }
            LiveKeyAction::Enter { shift } => {
                if shift {
                    self.live_table_line_break() || self.live_enter(true)
                } else {
                    self.live_table_step(Step::Down) || self.live_enter(false)
                }
            }
            LiveKeyAction::Backspace => self.live_backspace(),
            LiveKeyAction::Delete => self.live_delete(),
            LiveKeyAction::Horizontal { right } => self.live_horizontal(right),
            LiveKeyAction::SpaceRule => self.live_space(),
            LiveKeyAction::FenceChar(ch) => {
                let mut buf = [0u8; 4];
                self.live_fence_char(ch.encode_utf8(&mut buf))
            }
            LiveKeyAction::Vertical { down, page } => {
                let step = page.then(|| (area.h * 0.9).max(self.fonts.line_height));
                self.live_vertical(down, step);
                true
            }
        }
    }

    /// 按两段式事务应用可单步撤销的输入规则（先原输入，再独立的自动结构转换事务）。
    fn apply_input_rule(&mut self, rule: InputRulePlan) -> bool {
        let Some((start, end)) = rule.raw_range() else {
            return false;
        };
        let Some(doc) = self.editor.active_mut() else {
            return false;
        };
        if !doc.fits_edit(start, end) {
            return true;
        }
        doc.collapse_selections();
        doc.goal_cell = None;
        doc.apply(rule.raw);
        doc.apply(rule.transform);
        self.relayout();
        self.ensure_caret_visible();
        self.finish_live_edit();
        self.reset_blink();
        self.request_redraw();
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
        let Some(plan) = commands::plan_table_tool(rope, &live, caret, op) else {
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
        self.preview.markdown.table_selection = None;
        let Some(rope) = self.editor.active().and_then(|d| d.text().rope()) else {
            return false;
        };
        let rows = sel.rows();
        let cols = sel.cols();
        let Some(plan) = commands::plan_clear_cells(rope, sel.range, rows, cols) else {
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
        let text = slice.to_string();
        match op {
            "copy-table" => {
                self.set_clipboard(text.trim_end().to_owned(), false);
                self.flash(t!("preview-table-copied"));
                return true;
            }
            "copy-row" => {
                if let Some(row_text) = plinth_preview::markdown::cells::copy_row(&text, row) {
                    self.set_clipboard(row_text, false);
                    self.flash(t!("preview-table-row-copied"));
                    return true;
                }
                return false;
            }
            "copy-column" => {
                if let Some(col_text) = plinth_preview::markdown::cells::copy_column(&text, col) {
                    self.set_clipboard(col_text, false);
                    self.flash(t!("preview-table-column-copied"));
                    return true;
                }
                return false;
            }
            "cut-row" => {
                if let Some(row_text) = plinth_preview::markdown::cells::copy_row(&text, row)
                    && let Some(plan) = commands::plan_table_op(rope, range, row, col, "delete-row")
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
                if let Some(col_text) = plinth_preview::markdown::cells::copy_column(&text, col)
                    && let Some(plan) =
                        commands::plan_table_op(rope, range, row, col, "delete-column")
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
                let caret = plinth_preview::markdown::cells::cell_caret(&text, 0, 0)
                    .map_or(range.start, |rel| range.start + rel);
                let pos = rope.byte_to_char(caret.min(range.end));
                let doc_id = doc.id;
                let doc_rev = doc.revision;
                if let Some(doc) = self.editor.active_mut() {
                    doc.goal_cell = None;
                    doc.collapse_selections();
                    doc.selection = plinth_core::Selection::point(pos);
                }
                self.preview.markdown.table_selection = Some(super::TableSelection {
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
        let Some(plan) = commands::plan_table_op(rope, range, row, col, op) else {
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
    pub(super) fn live_table_step(&mut self, step: plinth_preview::markdown::cells::Step) -> bool {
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
        if step == plinth_preview::markdown::cells::Step::Down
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
        let Some(plan) = commands::plan_table_step(rope, &live, caret, step) else {
            return false;
        };
        let (tx, target_selection) = plan.into_transaction(rope, doc.selection, doc.line_ending);
        if let Some(tx) = tx {
            let start = tx.changes.first().map_or(0, |c| c.start);
            if !doc.fits_edit(start, start) {
                return true;
            }
            if let Some(doc) = self.editor.active_mut() {
                doc.collapse_selections();
                doc.goal_cell = None;
                doc.apply(tx);
            }
            self.relayout();
            self.ensure_caret_visible();
        } else if let Some(doc) = self.editor.active_mut() {
            doc.goal_cell = None;
            doc.collapse_selections();
            doc.selection = target_selection;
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
        let Some((plan, rows, cols)) =
            commands::plan_paste_table_tsv(rope, sel.range.clone(), sel.rows(), sel.cols(), tsv)
        else {
            return false;
        };
        let removed_bytes =
            rope.char_to_byte(plan.replace.end) - rope.char_to_byte(plan.replace.start);
        let inserted_bytes = plan.insert.len();
        let block = sel.block;
        let old_range = sel.range;
        self.preview.markdown.table_selection = None;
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
            self.preview.markdown.table_selection = Some(super::TableSelection {
                doc: doc.id,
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
            plinth_preview::markdown::cells::cell_at(&text, caret.saturating_sub(range.start))
        else {
            return false;
        };
        let Some((plan, _, _)) = commands::plan_paste_table_tsv(rope, range, r..=r, c..=c, tsv)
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
    fn live_table_line_break(&mut self) -> bool {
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

    /// 处理正文中的回车：另起一段、列表续一项、空项退出一层；按住 ⇧ 时段内换行。
    pub(super) fn live_enter(&mut self, shift: bool) -> bool {
        if !shift && let Some(handled) = self.live_fence() {
            return handled;
        }
        if self.live_fenced_enter() {
            return true;
        }
        if !shift && (self.live_rule_enter() || self.live_table_header_enter()) {
            return true;
        }
        let leaf = self.live_leaf();
        let operation = self.markdown_operation_range();
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let Some(plan) = commands::plan_enter(
            rope,
            leaf.as_ref(),
            doc.selection,
            operation,
            shift,
            doc.line_ending,
        ) else {
            return false;
        };
        let previous_revision = doc.revision;
        let start = plan.replace.start;
        let opens_empty = plan.opens_empty_paragraph;
        let trailing = plan.trailing_len;
        if plan.explicit_transaction {
            if !doc.fits_edit(plan.replace.start, plan.replace.end)
                || plan
                    .remove_before
                    .as_ref()
                    .is_some_and(|range| !doc.fits_edit(range.start, range.end))
            {
                return true;
            }
            let transaction = plan.into_transaction(rope, doc.selection, doc.line_ending);
            if let Some(doc) = self.editor.active_mut() {
                doc.collapse_selections();
                doc.goal_cell = None;
                doc.apply(transaction);
            }
            self.relayout();
            self.ensure_caret_visible();
            self.reset_blink();
            self.request_redraw();
        } else {
            if let Some(doc) = self.editor.active_mut() {
                doc.collapse_selections();
                doc.selection = plinth_core::Selection::new(plan.replace.start, plan.replace.end);
            }
            self.run_source_edit(plinth_editor::Command::Insert(plan.text));
        }
        if opens_empty {
            self.remember_empty_paragraph(previous_revision, start, trailing);
        }
        self.finish_live_edit();
        true
    }

    /// 补全闭围栏：在围栏行末尾按回车时，先提交换行再提交可独立撤销的闭围栏事务。
    fn live_fence(&mut self) -> Option<bool> {
        let leaf = self.live_leaf();
        let doc = self.editor.active()?;
        let rope = doc.text().rope()?;
        if !doc.selection.is_empty() || !doc.extra_selections().is_empty() {
            return None;
        }
        match input_rules::plan_fence_enter_rule(
            rope,
            leaf.as_ref(),
            doc.selection,
            doc.line_ending,
        )? {
            FenceEnterRule::Closed => Some(false),
            FenceEnterRule::AutoClose(rule) => Some(self.apply_input_rule(*rule)),
        }
    }

    /// 独立分隔线末尾按回车：先提交回车，再提交可独立撤销的空段分隔事务。
    fn live_rule_enter(&mut self) -> bool {
        if !self.preedit_at(Focus::Editor).is_empty() {
            return false;
        }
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
        let Some(rule) =
            input_rules::plan_rule_enter_rule(rope, leaf.as_ref(), doc.selection, doc.line_ending)
        else {
            return false;
        };
        self.apply_input_rule(rule)
    }

    /// 快捷表头行 `| 列1 | 列2 |` 末尾按回车：先提交回车，再生成分隔行与首数据行。
    fn live_table_header_enter(&mut self) -> bool {
        if !self.preedit_at(Focus::Editor).is_empty() {
            return false;
        }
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
        let Some(rule) = input_rules::plan_table_header_enter_rule(
            rope,
            leaf.as_ref(),
            doc.selection,
            doc.line_ending,
        ) else {
            return false;
        };
        self.apply_input_rule(rule)
    }

    /// 按 Tab、⇧Tab 调整列表项的层级：缩进为上一项的子项，或退出一层。
    pub(super) fn live_list_shift(&mut self, outdent: bool) -> bool {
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
        let Some(plan) = commands::plan_list_shift(rope, doc.selection, leaf.as_ref(), outdent)
        else {
            return false;
        };
        if let Some(plan) = plan {
            self.apply_edit_plan(plan, false);
            self.finish_live_edit();
        }
        true
    }

    /// 处理正文中的删除键。
    pub(super) fn live_backspace(&mut self) -> bool {
        if let Some(start) = self.property_body_start()
            && self
                .editor
                .active()
                .is_some_and(|doc| doc.selection.is_empty() && doc.selection.head <= start)
        {
            return true;
        }
        if self.backspace_empty_paragraph() {
            return true;
        }
        if let Some(done) = self.live_fenced_backspace() {
            return done;
        }
        let leaf = self.live_leaf();
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        if !doc.selection.is_empty() || !doc.extra_selections().is_empty() {
            return false;
        }
        let checked = self
            .preview
            .markdown
            .checked
            .filter(|_| self.preview.markdown.doc == Some(doc.id));
        let Some(action) = commands::plan_backspace(
            rope,
            self.preview.markdown.session.parsed.as_deref(),
            leaf.as_ref(),
            doc.selection.head,
            doc.revision,
            checked,
        ) else {
            return false;
        };
        self.apply_backspace_action(action);
        true
    }

    fn apply_backspace_action(&mut self, action: BackspaceAction) {
        match action {
            BackspaceAction::Consume => {}
            BackspaceAction::MoveCaret(pos) => {
                if let Some(doc) = self.editor.active_mut() {
                    doc.selection = plinth_core::Selection::point(pos);
                }
                self.finish_live_edit();
                self.request_redraw();
            }
            BackspaceAction::Replace {
                range,
                insert,
                caret,
            } => {
                if let Some(doc) = self.editor.active_mut() {
                    doc.collapse_selections();
                    doc.selection = plinth_core::Selection::new(range.start, range.end);
                }
                self.run_source_edit(plinth_editor::Command::Insert(insert));
                if let Some(pos) = caret
                    && let Some(doc) = self.editor.active_mut()
                {
                    doc.selection = plinth_core::Selection::point(pos);
                }
                self.finish_live_edit();
                self.request_redraw();
            }
        }
    }

    fn backspace_empty_paragraph(&mut self) -> bool {
        let Some(doc) = self.editor.active_mut() else {
            return false;
        };
        let Some((start, end, caret)) = self
            .preview
            .markdown
            .session
            .live
            .matching_empty_paragraph(doc.id, doc.revision, doc.selection, doc.has_cursors())
        else {
            return false;
        };
        let Some(removed) = doc.text_range(start, end) else {
            return false;
        };
        if !doc.apply_changes(
            vec![plinth_core::Change {
                start,
                removed,
                inserted: String::new(),
            }],
            caret,
            start,
        ) {
            return false;
        }
        let doc_id = doc.id;
        self.preview
            .markdown
            .session
            .live
            .finish_empty_paragraph_backspace(Some(doc_id));
        self.relayout();
        self.ensure_caret_visible();
        self.reset_blink();
        self.request_redraw();
        true
    }

    /// 处理正文末尾的向前删除键。
    pub(super) fn live_delete(&mut self) -> bool {
        if self.live_fenced_delete() {
            return true;
        }
        let leaf = self.live_leaf();
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        if !doc.selection.is_empty() || !doc.extra_selections().is_empty() {
            return false;
        }
        let checked = self
            .preview
            .markdown
            .checked
            .filter(|_| self.preview.markdown.doc == Some(doc.id));
        let Some(action) = commands::plan_delete(
            rope,
            self.preview.markdown.session.parsed.as_deref(),
            leaf.as_ref(),
            doc.selection.head,
            doc.revision,
            checked,
        ) else {
            return false;
        };
        match action {
            DeleteAction::Consume => {}
            DeleteAction::MoveCaret(pos) => {
                if let Some(doc) = self.editor.active_mut() {
                    doc.selection = plinth_core::Selection::point(pos);
                }
                self.finish_live_edit();
                self.request_redraw();
            }
            DeleteAction::Delete(range) => {
                if let Some(doc) = self.editor.active_mut() {
                    doc.selection = plinth_core::Selection::new(range.start, range.end);
                }
                self.run_source_edit(plinth_editor::Command::Insert(String::new()));
                self.finish_live_edit();
                self.request_redraw();
            }
        }
        true
    }

    /// 处理正文中输入的空格（任务框简写转换为 `- [ ] `，转换本身可单步撤销）。
    pub(super) fn live_space(&mut self) -> bool {
        if !self.preedit_at(Focus::Editor).is_empty() {
            return false;
        }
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
        let Some(rule) =
            input_rules::plan_space_input_rule(rope, doc.selection, leaf.as_ref(), doc.line_ending)
        else {
            return false;
        };
        self.apply_input_rule(rule)
    }

    /// 处理正文中输入的 `` ` ``、`~`：自动补全闭围栏（自动补全可单步撤销）。
    pub(super) fn live_fence_char(&mut self, mark: &str) -> bool {
        if !self.preedit_at(Focus::Editor).is_empty() {
            return false;
        }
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
        let Some(rule) = input_rules::plan_fence_char_rule(
            rope,
            doc.selection,
            leaf.as_ref(),
            mark,
            doc.line_ending,
        ) else {
            return false;
        };
        self.apply_input_rule(rule)
    }

    /// 围栏代码块/公式块内容区内的 `Tab` / `⇧Tab` 缩进调整。
    fn live_fenced_indent(&mut self, outdent: bool) -> bool {
        let Some(fenced) = self.live_fenced() else {
            return false;
        };
        let tab_width = self.editor.active_tab_width();
        let Some(doc) = self.editor.active() else {
            return false;
        };
        if !doc.extra_selections().is_empty() {
            return false;
        }
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let crlf = doc.line_ending == plinth_core::LineEnding::CrLf;
        let indent_unit = doc.indent().unit();
        let Some(plan) = commands::plan_fenced_indent(
            rope,
            &fenced,
            doc.selection,
            outdent,
            indent_unit,
            tab_width,
            crlf,
        ) else {
            return false;
        };
        if let Some(plan) = plan {
            self.apply_edit_plan(plan, false);
            self.finish_live_edit();
        }
        true
    }

    /// 围栏代码块/公式块内容区内的回车自动继承当前行缩进。
    fn live_fenced_enter(&mut self) -> bool {
        let Some(fenced) = self.live_fenced() else {
            return false;
        };
        let Some(doc) = self.editor.active() else {
            return false;
        };
        if !doc.extra_selections().is_empty() {
            return false;
        }
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let crlf = doc.line_ending == plinth_core::LineEnding::CrLf;
        let Some(plan) = commands::plan_fenced_enter(rope, &fenced, doc.selection, crlf) else {
            return false;
        };
        self.apply_edit_plan(plan, false);
        self.finish_live_edit();
        true
    }

    /// 处理围栏代码块、公式中的删除键。
    pub(super) fn live_fenced_backspace(&mut self) -> Option<bool> {
        let fenced = self.live_fenced()?;
        let doc = self.editor.active()?;
        let rope = doc.text().rope()?;
        if !doc.selection.is_empty() || !doc.extra_selections().is_empty() {
            return None;
        }
        let action = commands::plan_fenced_backspace(rope, &fenced, doc.selection.head)?;
        self.apply_backspace_action(action);
        Some(true)
    }

    /// 处理围栏代码块、公式中的向前删除键。
    pub(super) fn live_fenced_delete(&mut self) -> bool {
        let Some(fenced) = self.live_fenced() else {
            return false;
        };
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        if !doc.selection.is_empty() || !doc.extra_selections().is_empty() {
            return false;
        }
        commands::fenced_delete_blocked(rope, &fenced, doc.selection.head)
    }

    /// 在光标所在的围栏代码块、公式之后另起一段。
    pub(super) fn live_leave_fenced(&mut self) -> bool {
        let Some(fenced) = self.live_fenced() else {
            return false;
        };
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let crlf = doc.line_ending == plinth_core::LineEnding::CrLf;
        let Some(plan) = commands::plan_leave_fenced(rope, &fenced, crlf) else {
            return false;
        };
        self.apply_edit_plan(plan, false);
        self.finish_live_edit();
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

    /// 行内格式只作用于正文或表格的单个单元格内，不改动代码块等非正文块。
    pub(in crate::app) fn inline_format_available(&self) -> bool {
        let Some(doc) = self
            .editor
            .active()
            .filter(|d| !d.has_cursors() && d.readonly_reason().is_none())
        else {
            return false;
        };
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let leaf = self.markdown_live().then(|| self.live_leaf()).flatten();
        let parsed = self
            .preview
            .markdown
            .doc
            .filter(|&id| id == doc.id)
            .and(self.preview.markdown.session.parsed.as_deref());
        commands::inline_format_available_in(rope, doc.selection, parsed, leaf.as_ref())
    }

    /// 对选区切换行内格式的标记 `mark`（`**`、`*`、`` ` ``、`~~`、`==`）。
    pub(in crate::app) fn live_format(&mut self, mark: &str) {
        self.parse_markdown_inline();
        if !self.inline_format_available() {
            return;
        }
        let leaf = self.markdown_live().then(|| self.live_leaf()).flatten();
        let Some(doc) = self.editor.active() else {
            return;
        };
        if !doc.extra_selections().is_empty() {
            return;
        }
        let Some(rope) = doc.text().rope() else {
            return;
        };
        let crlf = doc.line_ending == plinth_core::LineEnding::CrLf;
        let parsed = self
            .preview
            .markdown
            .doc
            .filter(|&id| id == doc.id)
            .and(self.preview.markdown.session.parsed.as_deref());
        let Some(plan) =
            commands::plan_inline_format_in(rope, doc.selection, parsed, leaf.as_ref(), mark, crlf)
        else {
            return;
        };
        self.apply_edit_plan(plan, false);
        self.parse_markdown_inline();
        self.finish_live_edit_reset_line();
        self.reset_blink();
        self.request_redraw();
    }
}
