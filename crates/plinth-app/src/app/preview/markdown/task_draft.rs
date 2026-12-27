//! 列表中刚输入的方括号可以继续写成普通文字。仅编辑时显露这三个字符，
//! 已有任务、菜单命令和导出使用原有的语法树。

use crate::app::App;
use plinth_core::Selection;
use plinth_editor::{Command, DocumentId};
use plinth_preview::markdown::list_syntax::parse_list_line;
use plinth_richtext::EditPlan;
use std::borrow::Cow;
use std::ops::RangeInclusive;

#[derive(Clone, Copy)]
pub(super) struct TaskDraft {
    doc: DocumentId,
    start: usize,
    // 全角简写本身是普通文字，只有转成 Markdown 后的确认版本。
    pending: Option<u64>,
    confirmed: Option<u64>,
}

impl App {
    pub(in crate::app) fn task_input_version(
        &self,
        command: &Command,
    ) -> Option<(DocumentId, u64)> {
        let (Command::Insert(text) | Command::Paste(text)) = command else {
            return None;
        };
        if !text.ends_with([']', 'x', 'X', ' '])
            || text.contains(['\n', '\r'])
            || !self.markdown_live()
        {
            return None;
        }
        let doc = self.editor.active()?;
        if doc.has_cursors() {
            return None;
        }
        let version = doc.history.version();
        let rope = doc.text().rope()?;
        // 手打右括号、在自动配对内填字，或给刚写完的括号补分隔空格。
        let before_close = rope.get_byte(rope.char_to_byte(doc.selection.head)) == Some(b']');
        let confirming = text == " "
            && doc.selection.is_empty()
            && self
                .pending_task()
                .is_some_and(|marker| Some(*marker.end()) == self.live_caret_source());
        (text.ends_with(']') || before_close || confirming).then_some((doc.id, version))
    }

    pub(in crate::app) fn record_task_input(&mut self, (id, previous): (DocumentId, u64)) {
        let Some(doc) = self
            .editor
            .active()
            .filter(|d| d.id == id && d.history.version() != previous)
        else {
            return;
        };
        let Some(rope) = doc.text().rope() else {
            return;
        };
        let at = rope.char_to_byte(doc.selection.head);
        let row = rope.byte_to_line(at);
        let text = Cow::<str>::from(rope.line(row));
        let line = text.trim_end_matches(['\r', '\n']);
        let Some(list) = parse_list_line(line) else {
            return;
        };
        let Some(task) = list.task else { return };
        let start = rope.line_to_byte(row) + list.marker_end();
        if list.body_start() != line.len()
            || !(start + 2..=start + task.len).contains(&at)
            || self.live_fenced().is_some()
        {
            return;
        }
        let version = doc.history.version();
        if task.len == 3 {
            self.preview.markdown.editing.task_draft = Some(TaskDraft {
                doc: doc.id,
                start,
                pending: Some(version),
                confirmed: None,
            });
        } else if let Some(draft) = self.preview.markdown.editing.task_draft.as_mut()
            && draft.doc == doc.id
            && draft.start == start
            && draft.pending == Some(previous)
            && at == start + 4
        {
            draft.confirmed = Some(version);
        }
    }

    pub(super) fn pending_task(&self) -> Option<RangeInclusive<usize>> {
        let draft = self.preview.markdown.editing.task_draft?;
        let doc = self.editor.active()?;
        (draft.doc == doc.id && draft.pending == Some(doc.history.version()))
            .then_some(draft.start..=draft.start + 3)
    }

    pub(super) fn in_visible_prefix(&self, forward: bool) -> bool {
        self.in_draft_prefix(forward)
            || self.pending_task().is_some_and(|marker| {
                self.live_caret_source().is_some_and(|at| {
                    let (start, end) = marker.into_inner();
                    if forward {
                        (start..end).contains(&at)
                    } else {
                        (start + 1..=end).contains(&at)
                    }
                })
            })
    }

    /// 在列表中，配对补出的右括号之前输入空格仍是手写的一部分。
    pub(super) fn inside_list_brackets(&self) -> bool {
        let Some(doc) = self.editor.active().filter(|d| d.selection.is_empty()) else {
            return false;
        };
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let Some(close @ (']' | '】')) = rope.get_char(doc.selection.head) else {
            return false;
        };
        let at = rope.char_to_byte(doc.selection.head);
        let row = rope.byte_to_line(at);
        let text = Cow::<str>::from(rope.line(row));
        let before = &text[..at - rope.line_to_byte(row)];
        parse_list_line(before).is_some_and(|list| {
            matches!((list.rest, close), ("[" | "[x" | "[X", ']') | ("【", '】'))
        })
    }

    /// 全角简写在外侧空格处经输入规则转换，不经过普通 Insert 的确认分支。
    pub(super) fn confirm_fullwidth_task(&mut self) {
        let Some(doc) = self.editor.active() else {
            return;
        };
        let Some(rope) = doc.text().rope() else {
            return;
        };
        let head = doc.selection.head;
        if !matches!(rope.get_char(head), None | Some('\r' | '\n'))
            || head < 4
            || rope.slice(head - 4..head) != "[ ] "
        {
            return;
        }
        self.preview.markdown.editing.task_draft = Some(TaskDraft {
            doc: doc.id,
            start: rope.char_to_byte(head - 4),
            pending: None,
            confirmed: Some(doc.history.version()),
        });
    }

    pub(super) fn retract_just_confirmed_task(&self) -> Option<EditPlan> {
        let draft = self.preview.markdown.editing.task_draft?;
        let doc = self.editor.active()?;
        if draft.doc != doc.id
            || draft.confirmed != Some(doc.history.version())
            || doc.has_cursors()
            || !doc.selection.is_empty()
            || self.live_caret_source()? != draft.start + 4
        {
            return None;
        }
        let head = doc.selection.head;
        Some(EditPlan {
            replace: head - 4..head,
            insert: String::new(),
            selection: Selection::point(head - 4),
            paste: false,
            slide: false,
        })
    }
}
