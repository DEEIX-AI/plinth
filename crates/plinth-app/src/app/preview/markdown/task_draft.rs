//! 列表中刚输入的方括号可以继续写成普通文字。仅编辑时显露这三个字符，
//! 已有任务、菜单命令和导出使用原有的语法树。

use crate::app::App;
use plinth_core::Selection;
use plinth_editor::{Command, DocumentId};
use plinth_preview::markdown::list_syntax::parse_list_line;
use plinth_richtext::EditPlan;
use std::borrow::Cow;
use std::ops::RangeInclusive;

/// One marker per exact history position. Never infer a hand-confirmed
/// action from an identical line loaded from disk or a discarded branch.
#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
pub(super) enum TaskDraft {
    Pending(usize),
    Confirmed(usize),
}

impl TaskDraft {
    pub(super) fn shifted(self, map: &plinth_richtext::ByteChangeMap) -> Option<Self> {
        let at = |offset| {
            map.map_suffix(plinth_richtext::ByteOffset(offset))
                .map(|x| x.0)
        };
        Some(match self {
            Self::Pending(start) => Self::Pending(at(start)?),
            Self::Confirmed(start) => Self::Confirmed(at(start)?),
        })
    }

    /// An explicit click on this checkbox ends its shorthand. Checking
    /// a different task does not change what Backspace here will do.
    pub(super) fn unchanged(self, doc: &plinth_editor::Document, previous: u64) -> bool {
        let (Self::Pending(start) | Self::Confirmed(start)) = self;
        doc.byte_changes_since(previous).is_some_and(|changes| {
            changes
                .iter()
                .all(|&(at, _, _)| !(start..start + 3).contains(&at))
        })
    }
}

impl App {
    pub(super) fn may_edit_task(&self, command: &Command) -> bool {
        let (Command::Insert(text) | Command::Paste(text)) = command else {
            return false;
        };
        if !text.ends_with([']', 'x', 'X', ' '])
            || text.contains(['\n', '\r'])
            || !self.markdown_live()
        {
            return false;
        }
        let Some(doc) = self.editor.active() else {
            return false;
        };
        if doc.has_cursors() {
            return false;
        }
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        // 手打右括号、在自动配对内填字，或给刚写完的括号补分隔空格。
        let before_close = rope.get_byte(rope.char_to_byte(doc.selection.head)) == Some(b']');
        let confirming = text == " "
            && doc.selection.is_empty()
            && self
                .pending_task()
                .is_some_and(|marker| Some(*marker.end()) == self.live_caret_source());
        text.ends_with(']') || before_close || confirming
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
            || !plinth_richtext::commands::item_path_at(rope, at, self.live_leaf_at(at).as_ref())
                .is_ok_and(|path| {
                    path.item.line == row && path.item.marker_byte == list.marker_start
                })
        {
            return;
        }
        let tasks = &mut self.preview.markdown.editing.tasks;
        let draft = if task.len == 3 {
            TaskDraft::Pending(start)
        } else if at == start + 4 && tasks.at(id, previous) == Some(&TaskDraft::Pending(start)) {
            TaskDraft::Confirmed(start)
        } else {
            return;
        };
        tasks.record(id, previous, doc.history.version(), draft);
    }

    fn current_task(&self) -> Option<TaskDraft> {
        let doc = self.editor.active()?;
        self.preview
            .markdown
            .editing
            .tasks
            .at(doc.id, doc.history.version())
            .copied()
    }

    pub(super) fn pending_task(&self) -> Option<RangeInclusive<usize>> {
        let TaskDraft::Pending(start) = self.current_task()? else {
            return None;
        };
        Some(start..=start + 3)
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
    pub(super) fn confirm_fullwidth_task(&mut self, previous: u64) {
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
        self.preview.markdown.editing.tasks.record(
            doc.id,
            previous,
            doc.history.version(),
            TaskDraft::Confirmed(rope.char_to_byte(head - 4)),
        );
    }

    pub(super) fn retract_just_confirmed_task(&self) -> Option<EditPlan> {
        let TaskDraft::Confirmed(start) = self.current_task()? else {
            return None;
        };
        let doc = self.editor.active()?;
        if doc.has_cursors() || !doc.selection.is_empty() || self.live_caret_source()? != start + 4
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
