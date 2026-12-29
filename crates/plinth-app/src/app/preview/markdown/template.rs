//! 先在旧原文中验证选区和表格归属，成功后才把属性与正文作为一个事务提交。
//! 模板光标在展开时用字节计数，表格转义、行尾与属性都处理完才换成字符位置。

use super::App;
use crate::app::Focus;
use plinth_core::{Change, EditKind, Selection, Transaction};
use plinth_i18n::t;
use plinth_richtext::commands;
use std::ops::Range;

type Header = (Range<usize>, Option<String>);

impl App {
    pub(in crate::app) fn insert_template_body(
        &mut self,
        header: Option<Header>,
        text: String,
        cursor: Option<usize>,
    ) -> bool {
        self.prepare_markdown_command();
        let Some((tx, table)) = self.template_transaction(header, text, cursor) else {
            self.flash(t!("workspace-template-invalid-position"));
            return false;
        };
        if !self.commit_live_transaction(tx, table) {
            return false;
        }
        if self.markdown_live() {
            self.finish_live_edit();
            if table {
                self.clear_table_selection_overlay();
            }
        }
        self.focus = Focus::Editor;
        true
    }

    fn template_transaction(
        &self,
        header: Option<Header>,
        text: String,
        cursor: Option<usize>,
    ) -> Option<(Transaction, bool)> {
        let doc = self.editor.active()?;
        let rope = doc.text().rope()?;
        // 一个占位光标不能代替多个彼此独立的选区。
        if doc.has_cursors() || doc.selection.to() > rope.len_chars() {
            return None;
        }
        let mut changes = Vec::with_capacity(2);
        let protected = self.property_body_start();
        let mut start = protected.unwrap_or(0);
        let mut tail = self.virtual_tail_active() || protected == Some(rope.len_chars());
        let mut delta = 0;
        if let Some((span, replacement)) = header {
            let to = rope.try_byte_to_char(span.end).ok()?;
            start = start.max(to);
            if let Some(mut inserted) = replacement {
                let from = rope.try_byte_to_char(span.start).ok()?;
                let removed = rope.get_byte_slice(span)?.to_string();
                if tail && to == rope.len_chars() {
                    // 合并本身已补齐关闭标记的行尾。这里只补与新正文相隔的空行，
                    // 不能再按旧文末缺少的换行数补一次。
                    let eol = doc.line_ending.as_str();
                    if inserted
                        .strip_suffix(eol)
                        .is_some_and(|s| !s.ends_with(eol))
                    {
                        inserted.push_str(eol);
                    }
                    tail = false;
                }
                delta = inserted.chars().count() as isize - (to - from) as isize;
                changes.push(Change {
                    start: from,
                    removed,
                    inserted,
                });
            }
        }
        let selection = Selection::new(
            doc.selection.anchor.max(start),
            doc.selection.head.max(start),
        );
        let cursor = cursor.unwrap_or(text.len());
        let (inserted, offset, table) = self.template_placement(selection, text, cursor, tail)?;
        let at = selection.from().checked_add_signed(delta)?;
        changes.push(Change {
            start: at,
            removed: rope.get_slice(selection.range())?.to_string(),
            inserted,
        });
        let tx = Transaction::new(
            changes,
            doc.selection,
            Selection::point(at + offset),
            EditKind::Other,
        );
        Some((tx, table))
    }

    fn template_placement(
        &self,
        selection: Selection,
        mut text: String,
        cursor: usize,
        tail: bool,
    ) -> Option<(String, usize, bool)> {
        let mut offset = text.get(..cursor)?.chars().count();
        if !self.markdown_live() {
            return Some((text, offset, false));
        }
        let doc = self.editor.active()?;
        let rope = doc.text().rope()?;
        if tail && let Some((_, gap)) = commands::plan_open_paragraph_below_body(rope, selection) {
            let gap = gap.replace('\n', doc.line_ending.as_str());
            offset += gap.chars().count();
            text.insert_str(0, &gap);
            return Some((text, offset, false));
        }
        let overlay = self.active_table_selection();
        if overlay.as_ref().is_some_and(|s| s.anchor != s.focus) {
            return None;
        }
        if let Some(cell) = self.selected_missing_cell() {
            let plan = cell.insert_at(rope, &text, cursor);
            return Some((plan.insert, plan.selection.head - plan.replace.start, true));
        }
        if let Some(source) = self.live_source() {
            for at in [selection.head, selection.anchor] {
                let caret = rope.char_to_byte(at);
                if let Some(leaf) = source.command_leaf_at(caret).filter(|l| l.kind.is_table()) {
                    let (encoded, end) =
                        commands::plan_table_paste_at(rope, Some(&leaf), selection, &text, cursor)?;
                    let chars = encoded[..end].chars().count();
                    return Some((encoded, chars, true));
                }
                if selection.is_empty() {
                    break;
                }
            }
        }
        overlay.is_none().then_some((text, offset, false))
    }
}
