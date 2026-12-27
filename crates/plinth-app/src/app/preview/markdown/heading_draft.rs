//! 手写标题的确认时机属于编辑会话。解析、保存和导出始终使用原文。

use crate::app::App;
use plinth_editor::{Command, Document, DocumentId};
use plinth_preview::markdown::line_prefix::{atx_heading_prefix_len, quote_prefix_bytes};
use ropey::Rope;

#[derive(Clone, Copy)]
pub(in crate::app) struct HeadingDraft {
    doc: DocumentId,
    // 第一个井号的位置，前面可以有多层引用。
    start: usize,
    // 历史版本随撤销恢复，文档 revision 则只增不减。
    first: u64,
    last: u64,
}

fn prefix_len(rope: &Rope, start: usize) -> Option<usize> {
    if rope.get_byte(start) != Some(b'#') {
        return None;
    }
    let end = (start + 7).min(rope.len_bytes());
    let end = rope.char_to_byte(rope.byte_to_char(end));
    atx_heading_prefix_len(&std::borrow::Cow::<str>::from(rope.byte_slice(start..end)))
}

impl HeadingDraft {
    fn current(self, doc: &Document) -> bool {
        self.doc == doc.id && (self.first..=self.last).contains(&doc.history.version())
    }

    fn on_row(self, rope: &Rope, at: usize) -> bool {
        at >= self.start
            && at <= rope.len_bytes()
            && rope.byte_to_line(at) == rope.byte_to_line(self.start)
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
    pub(crate) fn draft_heading_start(&self) -> Option<usize> {
        let draft = self.preview.markdown.heading_draft?;
        let doc = self.editor.active()?;
        if !draft.current(doc) || !self.markdown_live() || self.markdown_hide_syntax() {
            return None;
        }
        let rope = doc.text().rope()?;
        prefix_len(rope, draft.start)?;
        Some(draft.start)
    }

    /// 只有手写或单行粘贴才能开始草稿。打开文件、移入既有标题和格式命令不触发。
    pub(in crate::app) fn heading_before_edit(
        &self,
        command: Option<&Command>,
    ) -> Option<HeadingDraft> {
        if command.is_some_and(|c| !c.is_edit() || matches!(c, Command::Undo | Command::Redo)) {
            return None;
        }
        let starts_heading = match command {
            Some(Command::Insert(s) | Command::Paste(s)) => {
                s.starts_with(['#', ' ', '\t']) && !s.contains(['\n', '\r'])
            }
            _ => false,
        };
        if (!starts_heading && self.preview.markdown.heading_draft.is_none())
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
        let row = rope.line_to_byte(rope.byte_to_line(at));
        if let Some(draft) = self
            .preview
            .markdown
            .heading_draft
            .filter(|d| d.current(doc))
            && (draft.on_row(rope, at)
                || (at > draft.start
                    && draft.empty(rope)
                    && !matches!(command,Some(Command::Insert(s) | Command::Paste(s)) if s.starts_with('#'))))
        {
            return Some(draft);
        }
        if !starts_heading {
            return None;
        }
        let start = if matches!(rope.get_byte(row), Some(b'>' | b' ')) {
            let before = std::borrow::Cow::<str>::from(rope.byte_slice(row..at));
            row + quote_prefix_bytes(&before, usize::MAX)
        } else {
            row
        };
        if at - start > 6
            || !rope.byte_slice(start..at).bytes().all(|b| b == b'#')
            || prefix_len(rope, start).is_some()
            || self.live_fenced().is_some()
        {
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
        // 回车或在别段落笔确认非空标题。空标题保留可返回的井号。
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
        self.preview.markdown.heading_draft = Some(draft);
    }

    pub(super) fn confirm_heading_on_click(&mut self, source: usize) {
        if let Some(draft) = self.preview.markdown.heading_draft
            && let Some(doc) = self.editor.active()
            && draft.current(doc)
            && let Some(rope) = doc.text().rope()
            && !draft.on_row(rope, source)
            && !draft.empty(rope)
        {
            self.preview.markdown.heading_draft = None;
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
