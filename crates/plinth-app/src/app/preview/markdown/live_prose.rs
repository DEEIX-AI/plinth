//! 可编辑 Markdown 预览中的正文回车、列表缩进、删除、输入规则与行内格式切换适配器。

use plinth_richtext::{BackspaceAction, DeleteAction, commands, input_rules};

use super::*;

impl App {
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
        // 闭围栏末尾已经是正文边界，块内及开围栏仍走围栏编辑规则。
        let after_fence = !shift
            && doc.selection.is_empty()
            && leaf.as_ref().is_some_and(|l| !l.prose)
            && self.live_fenced().is_some_and(|f| {
                f.closed && doc.selection.head == plinth_richtext::line_end(rope, f.last)
            });
        let Some(plan) = commands::plan_enter(
            rope,
            leaf.as_ref().filter(|_| !after_fence),
            doc.selection,
            operation,
            shift,
            doc.line_ending,
        ) else {
            return false;
        };
        self.apply_enter_plan(plan)
    }

    /// 正文回车和退出结构共享同一条提交路径，避免丢失空段或修改撤销前的选区。
    pub(super) fn apply_enter_plan(&mut self, mut plan: commands::EnterPlan) -> bool {
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let previous_revision = doc.revision;
        let start = plan.replace.start;
        let opens_empty = plan.opens_empty_paragraph;
        let trailing = plan.trailing_len;
        let paragraph_starts = std::mem::take(&mut plan.paragraph_starts);
        if plan.explicit_transaction {
            if !doc.fits_edit(plan.replace.start, plan.replace.end)
                || plan
                    .remove_before
                    .as_ref()
                    .is_some_and(|range| !doc.fits_edit(range.start, range.end))
            {
                return true;
            }
            let Some(rope) = doc.text().rope() else {
                return false;
            };
            let transaction = plan.into_transaction(rope, doc.selection, doc.line_ending);
            self.commit_live_transaction(transaction, false);
            self.reset_blink();
            self.request_redraw();
        } else {
            if let Some(doc) = self.editor.active_mut() {
                doc.collapse_selections();
                doc.selection = plinth_core::Selection::new(plan.replace.start, plan.replace.end);
            }
            self.run_source_edit(plinth_editor::Command::Insert(plan.text));
        }
        for pos in paragraph_starts {
            self.record_paragraph(previous_revision, pos);
        }
        if opens_empty {
            self.remember_empty_paragraph(previous_revision, start, trailing);
        }
        self.finish_live_edit();
        true
    }

    fn record_paragraph(&mut self, previous_revision: u64, pos: usize) {
        if let Some(doc) = self.editor.active_mut()
            && doc.revision != previous_revision
        {
            doc.remember_paragraph_start(pos);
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
        let revision = doc.revision;
        let pos = rule.transform.after.head;
        let handled = self.apply_input_rule(rule);
        self.record_paragraph(revision, pos);
        handled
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

    /// 图片源码未展开时，退格和向前删除均以整张图片为单位。
    fn delete_adjacent_image(&mut self, forward: bool) -> bool {
        let Some(doc) = self.editor.active() else {
            return false;
        };
        if !doc.selection.is_empty() || doc.has_cursors() {
            return false;
        }
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let at = rope.char_to_byte(doc.selection.head);
        let probe = if forward {
            at
        } else {
            rope.char_to_byte(doc.selection.head.saturating_sub(1))
        };
        if !matches!(
            (forward, rope.get_byte(probe)),
            (true, Some(b'!' | b'<')) | (false, Some(b')' | b']' | b'>'))
        ) {
            return false;
        }
        let Some(image) = self
            .live_source()
            .and_then(|bridge| bridge.image_range_at(&bridge.leaf_at(probe)?, probe))
        else {
            return false;
        };
        if (forward && image.start != at) || (!forward && image.end != at) {
            return false;
        }
        self.apply_backspace_action(BackspaceAction::Replace {
            range: rope.byte_to_char(image.start)..rope.byte_to_char(image.end),
            insert: String::new(),
            caret: None,
        });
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
        if self.backspace_empty_paragraph() || self.delete_paragraph_break(false) {
            return true;
        }
        if let Some(done) = self.live_fenced_backspace() {
            return done;
        }
        if self.seamless_backspace() || self.delete_adjacent_image(false) {
            return true;
        }
        if self.live_inline_pair_backspace() {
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

    pub(super) fn apply_backspace_action(&mut self, action: BackspaceAction) {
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
                // 结构删除可能跨过隐藏标记或整对 CRLF。用原选区记录撤销位置，替换范围单独传入。
                let Some(doc) = self.editor.active() else {
                    return;
                };
                let mut tx = match doc.literal_replacement(range, &insert) {
                    Ok(tx) => tx,
                    Err(reason) => {
                        self.flash(reason);
                        return;
                    }
                };
                if let Some(pos) = caret {
                    tx.after = plinth_core::Selection::point(pos);
                }
                self.commit_live_transaction(tx, false);
                self.reset_blink();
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

    /// 移动光标或重做之后，仍能按原来的正文回车单位退格和向前删除。
    fn delete_paragraph_break(&mut self, forward: bool) -> bool {
        let Some(doc) = self.editor.active().filter(|doc| {
            doc.selection.is_empty() && !doc.has_cursors() && !doc.paragraph_starts().is_empty()
        }) else {
            return false;
        };
        let Some(bridge) = self.live_source() else {
            return false;
        };
        let Some(action) =
            commands::plan_delete_paragraph_break(&bridge, doc.selection.head, forward)
        else {
            return false;
        };
        self.apply_backspace_action(action);
        true
    }

    /// 处理正文末尾的向前删除键。
    pub(super) fn live_delete(&mut self) -> bool {
        if self.delete_paragraph_break(true) || self.live_fenced_delete() {
            return true;
        }
        if self.seamless_delete() || self.delete_adjacent_image(true) {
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
        self.apply_backspace_action(match action {
            DeleteAction::Consume => BackspaceAction::Consume,
            DeleteAction::MoveCaret(pos) => BackspaceAction::MoveCaret(pos),
            DeleteAction::Delete(range) => BackspaceAction::Replace {
                range,
                insert: String::new(),
                caret: None,
            },
        });
        true
    }

    /// 处理正文中输入的空格（任务框简写转换为 `- [ ] `，转换本身可单步撤销）。
    pub(super) fn live_space(&mut self) -> bool {
        if !self.preedit_at(Focus::Editor).is_empty() {
            return false;
        }
        let cjk_shortcuts = self.config.markdown_cjk_shortcuts != Some(false);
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
        let Some(rule) = input_rules::plan_space_input_rule_with(
            rope,
            doc.selection,
            leaf.as_ref(),
            doc.line_ending,
            cjk_shortcuts,
        ) else {
            return false;
        };
        self.apply_input_rule(rule)
    }

    /// 处理行内定界符（`*` / `_` / `` ` `` / `~` / `$`）的跳过或自动配对。
    pub(super) fn live_inline_pair(&mut self, ch: char) -> bool {
        if self.markdown_hide_syntax()
            || !self.markdown_auto_pair()
            || !self.preedit_at(Focus::Editor).is_empty()
        {
            return false;
        }
        let leaf = self.live_leaf();
        let Some(doc) = self.editor.active() else {
            return false;
        };
        if !doc.selection.is_empty() || !doc.extra_selections().is_empty() {
            return false;
        }
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        if let Some(next_sel) =
            input_rules::plan_inline_pair_skip(rope, doc.selection, leaf.as_ref(), ch, true)
        {
            if let Some(doc) = self.editor.active_mut() {
                doc.selection = next_sel;
            }
            self.finish_live_edit();
            self.reset_blink();
            self.request_redraw();
            return true;
        }
        let Some(rule) =
            input_rules::plan_inline_pair_rule(rope, doc.selection, leaf.as_ref(), ch, true)
        else {
            return false;
        };
        self.apply_input_rule(rule)
    }

    /// 当光标位于空的自动配对定界符之间（如 `*|`*、`（|）`）按退格时，成对删除左右符号。
    fn live_inline_pair_backspace(&mut self) -> bool {
        let md_pair = self.markdown_auto_pair();
        let cjk_pair = self.config.markdown_auto_pair_cjk != Some(false);
        if (!md_pair && !cjk_pair) || !self.preedit_at(Focus::Editor).is_empty() {
            return false;
        }
        let leaf = self.live_leaf();
        let Some(doc) = self.editor.active() else {
            return false;
        };
        if !doc.selection.is_empty() || !doc.extra_selections().is_empty() {
            return false;
        }
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let Some(tx) =
            input_rules::plan_inline_pair_backspace(rope, doc.selection, leaf.as_ref(), md_pair)
                .or_else(|| {
                    plinth_richtext::plan_cjk_pair_backspace(
                        rope,
                        doc.selection,
                        leaf.as_ref(),
                        cjk_pair,
                    )
                })
        else {
            return false;
        };
        let Some(change) = tx.changes.first() else {
            return false;
        };
        if !doc.fits_edit(change.start, change.start + change.removed.chars().count()) {
            return true;
        }
        self.commit_live_transaction(tx, false);
        self.finish_live_edit();
        self.reset_blink();
        self.request_redraw();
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

    /// 对选区切换行内格式的标记 `mark`（`**`、`*`、`` ` ``、`~~`、`==`、`$`）。
    pub(in crate::app) fn live_format(&mut self, mark: &str) {
        self.parse_markdown_inline();
        if !self.inline_format_available() || self.seamless_format(mark) {
            return;
        }
        self.live_format_with(|rope, selection, parsed, leaf, crlf| {
            commands::plan_inline_format_in(rope, selection, parsed, leaf, mark, crlf)
        });
    }

    /// 对选区切换非对称成对标签（如 `<u>` 与 `</u>`）。
    pub(in crate::app) fn live_format_pair(&mut self, open: &str, close: &str) {
        self.live_format_with(|rope, selection, parsed, leaf, crlf| {
            commands::plan_inline_format_pair_in(rope, selection, parsed, leaf, open, close, crlf)
        });
    }

    fn live_format_with(
        &mut self,
        plan_fn: impl FnOnce(
            &ropey::Rope,
            plinth_core::Selection,
            Option<&markdown::Markdown>,
            Option<&LiveLeaf>,
            bool,
        ) -> Option<plinth_richtext::EditPlan>,
    ) {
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
        let Some(plan) = plan_fn(rope, doc.selection, parsed, leaf.as_ref(), crlf) else {
            return;
        };
        self.apply_edit_plan(plan, false);
        self.parse_markdown_inline();
        self.finish_live_edit_reset_line();
        self.reset_blink();
        self.request_redraw();
    }
}
