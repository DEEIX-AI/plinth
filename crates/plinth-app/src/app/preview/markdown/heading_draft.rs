//! 手写标题的确认时机属于编辑会话。解析、保存和导出始终使用原文。

use crate::app::App;
use plinth_editor::{Command, Document, DocumentId};
use plinth_preview::markdown::line_prefix::atx_heading_prefix_len;
use plinth_preview::markdown::reveal::bare_heading_marks;
use ropey::Rope;
use std::borrow::Cow;

#[derive(Clone, Copy)]
pub(in crate::app) struct HeadingDraft {
    doc: DocumentId,
    // 第一个井号的位置，前面可以有引用、列表标记或续段缩进。
    start: usize,
    // 历史版本随撤销恢复，文档 revision 则只增不减。
    first: u64,
    last: u64,
}

fn prefix_text(rope: &Rope, start: usize) -> Option<Cow<'_, str>> {
    if rope.get_byte(start) != Some(b'#') {
        return None;
    }
    // 读完整的第七个字符，避免把「######中」截成六个独立井号。
    let from = rope.byte_to_char(start);
    Some(Cow::from(
        rope.slice(from..(from + 7).min(rope.len_chars())),
    ))
}

fn prefix_len(rope: &Rope, start: usize) -> Option<usize> {
    let text = prefix_text(rope, start)?;
    let line = text.split(['\r', '\n']).next()?;
    if bare_heading_marks(line) {
        Some(line.len())
    } else {
        atx_heading_prefix_len(line)
    }
}

impl HeadingDraft {
    pub(super) fn shift(&mut self, map: &plinth_richtext::ByteChangeMap) -> bool {
        let Some(at) = map.map_suffix(plinth_richtext::ByteOffset(self.start)) else {
            return false;
        };
        self.start = at.0;
        true
    }

    // 相同的屏幕文字可能藏着不同的候选记录。下一次退格、拆行或撤销能让它再次生效。
    #[cfg(test)]
    pub(super) fn record(self, doc: &Document) -> Option<(usize, u64, u64)> {
        (self.doc == doc.id).then_some((self.start, self.first, self.last))
    }

    fn current(self, doc: &Document) -> bool {
        self.doc == doc.id && (self.first..=self.last).contains(&doc.history.version())
    }

    /// Extend the same writing gesture over a task toggle. Undo and redo
    /// must only read its existing versions, never recreate a closed draft.
    pub(super) fn keep_in_place(&mut self, doc: &Document, previous: u64) {
        if self.doc == doc.id
            && (self.first..=self.last).contains(&previous)
            && doc.history.version() > previous
        {
            self.last = doc.history.version();
        }
    }

    fn on_row(self, rope: &Rope, at: usize) -> bool {
        at >= self.start
            && at <= rope.len_bytes()
            && rope.byte_to_line(at) == rope.byte_to_line(self.start)
    }

    // Raw programmatic selections can arrive before the navigation callback.
    // A layout may hide an out-of-scope draft, but must never confirm it.
    fn left(self, doc: &Document, rope: &Rope, outside_text: bool) -> bool {
        rope.get_byte(self.start) == Some(b'#')
            && (outside_text
                || (doc.selection.is_empty()
                    && rope.char_to_line(doc.selection.head.min(rope.len_chars()))
                        != rope.byte_to_line(self.start)))
            && !self.empty(rope)
    }

    fn empty(self, rope: &Rope) -> bool {
        prefix_len(rope, self.start).is_some_and(|prefix| {
            let line = rope.byte_to_line(self.start);
            rope.line(line)
                .bytes()
                .skip(self.start - rope.line_to_byte(line) + prefix)
                .all(|b| b.is_ascii_whitespace())
        })
    }
}

impl App {
    // 整线命中是一次明确离开，即使底层用非空选区表示。手动选择同一段
    // 字符或用 Shift 跨行仍是文本扩选，不能按选区形状推断目标身份。
    fn outside_heading_text(&self) -> bool {
        self.virtual_tail_active() || self.selected_rule().is_some()
    }

    pub(crate) fn draft_heading_start(&self) -> Option<usize> {
        let draft = self.preview.markdown.editing.heading_draft?;
        let doc = self.editor.active()?;
        if !draft.current(doc) || !self.markdown_live() || self.markdown_hide_syntax() {
            return None;
        }
        let rope = doc.text().rope()?;
        prefix_len(rope, draft.start)?;
        (!draft.left(doc, rope, self.outside_heading_text())).then_some(draft.start)
    }

    /// 只有手写或单行粘贴才能开始草稿。打开文件、移入既有标题和格式命令不触发。
    pub(in crate::app) fn heading_before_edit(
        &self,
        command: Option<&Command>,
    ) -> Option<HeadingDraft> {
        if command.is_some_and(|c| !c.is_edit() || matches!(c, Command::Undo | Command::Redo)) {
            return None;
        }
        let insertion = match command {
            Some(Command::Insert(s) | Command::Paste(s)) => Some(s.as_str()),
            _ => None,
        };
        let hash = insertion.is_some_and(|s| s.starts_with('#'));
        let starts_heading = insertion
            .is_some_and(|s| (hash || s.starts_with([' ', '\t'])) && !s.contains(['\n', '\r']));
        if (!starts_heading && self.preview.markdown.editing.heading_draft.is_none())
            || !self.markdown_live()
            || self.markdown_hide_syntax()
        {
            return None;
        }
        let doc = self.editor.active()?;
        if doc.has_cursors() {
            return None;
        }
        let rope = doc.text().rope()?;
        let at = rope.char_to_byte(doc.selection.from().min(rope.len_chars()));
        if let Some(draft) = self
            .preview
            .markdown
            .editing
            .heading_draft
            .filter(|d| d.current(doc))
            && (draft.on_row(rope, at) || (at > draft.start && draft.empty(rope) && !hash))
        {
            return Some(draft);
        }
        // 普通空格不必查询上文，只有紧接井号的分隔符才能启动草稿。
        if !starts_heading || (!hash && rope.get_byte(at.checked_sub(1)?) != Some(b'#')) {
            return None;
        }
        let leaf = self.live_source().and_then(|s| s.command_leaf_at(at));
        if leaf.as_ref().is_some_and(|l| l.kind.is_table()) {
            return None;
        }
        let start =
            plinth_richtext::commands::heading_input_start_with_leaf(rope, at, leaf.as_ref())?;
        if prefix_text(rope, start).is_some_and(|s| atx_heading_prefix_len(&s).is_some()) {
            return None;
        }
        Some(HeadingDraft {
            doc: doc.id,
            start,
            first: 0,
            last: 0,
        })
    }

    pub(in crate::app) fn heading_after_edit(&mut self, pending: Option<HeadingDraft>) {
        let Some(mut draft) = pending else { return };
        let Some(doc) = self.editor.active().filter(|d| d.id == draft.doc) else {
            return;
        };
        let Some(rope) = doc.text().rope() else {
            return;
        };
        let at = rope.char_to_byte(doc.selection.head.min(rope.len_chars()));
        // 回车拆开非空标题后保留原版本的草稿，撤销回车时仍可继续编辑。
        if !draft.on_row(rope, at) && !draft.empty(rope) {
            return;
        }
        if rope.get_byte(draft.start) != Some(b'#') {
            return;
        }
        draft.last = doc.history.version();
        if draft.first == 0 {
            draft.first = draft.last;
        }
        self.preview.markdown.editing.heading_draft = Some(draft);
    }

    /// 导航不写历史。按实际落点确认一次，同段折行和文本扩选不改变排版。
    pub(in crate::app) fn confirm_heading_if_left(&mut self) {
        if let Some(draft) = self.preview.markdown.editing.heading_draft
            && let Some(doc) = self.editor.active()
            && draft.current(doc)
            && let Some(rope) = doc.text().rope()
            && draft.left(doc, rope, self.outside_heading_text())
        {
            self.preview.markdown.editing.heading_draft = None;
        }
    }

    /// 可见井号和分隔符走普通字符移动、删除，绕过隐藏块标记的跳转及整段降级。
    pub(super) fn in_draft_prefix(&self, forward: bool) -> bool {
        let Some(start) = self.draft_heading_start() else {
            return false;
        };
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let Some(at) = self.live_caret_source() else {
            return false;
        };
        let end = start + prefix_len(rope, start).unwrap_or_default();
        if forward {
            (start..end).contains(&at)
        } else {
            (start + 1..=end).contains(&at)
        }
    }
}
