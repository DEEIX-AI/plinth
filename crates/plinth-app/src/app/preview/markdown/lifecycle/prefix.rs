//! 文档属性修改。只迁移已经存在的正文锚点。字节坐标给 Markdown，字符坐标给选区与历史。

use super::{App, BeforeCommit, CommitEffect, HistoryStep, Point};
use plinth_core::{Change, Selection};
use plinth_richtext::{ByteChangeMap, ByteOffset, CharChangeMap, CharOffset};
use ropey::Rope;

pub(super) struct Prefix {
    bytes: ByteChangeMap,
    chars: CharChangeMap,
}

impl Prefix {
    fn from_step(rope: &Rope, change: &Change, step: HistoryStep) -> Option<Self> {
        let (old, new) = if step == HistoryStep::Undo {
            (&change.inserted, &change.removed)
        } else {
            (&change.removed, &change.inserted)
        };
        let start = rope.try_char_to_byte(change.start).ok()?;
        Some(Self {
            bytes: ByteChangeMap::single(ByteOffset(start), old.len(), new.len()),
            chars: CharChangeMap::single(
                CharOffset(change.start),
                old.chars().count(),
                new.chars().count(),
            ),
        })
    }

    fn projects(&self, before: Selection, after: Selection) -> bool {
        self.chars.map_suffix(CharOffset(before.anchor)) == Some(CharOffset(after.anchor))
            && self.chars.map_suffix(CharOffset(before.head)) == Some(CharOffset(after.head))
    }
}

impl App {
    pub(in crate::app) fn before_property_patch(&self, change: &Change) -> Option<BeforeCommit> {
        self.before_prefix(change, HistoryStep::Edit)
    }

    pub(super) fn before_prefix(
        &self,
        change: &Change,
        history: HistoryStep,
    ) -> Option<BeforeCommit> {
        Some(BeforeCommit {
            point: self.markdown_point()?,
            history,
            effect: CommitEffect::Prefix(Prefix::from_step(
                self.editor.active()?.text().rope()?,
                change,
                history,
            )?),
        })
    }

    pub(super) fn after_prefix(
        &mut self,
        old: Point,
        now: Point,
        history: HistoryStep,
        map: Prefix,
    ) {
        let Some(doc) = self.editor.active() else {
            return;
        };
        let md = &mut self.preview.markdown;
        let writing = &mut md.editing;
        let new_edit = history == HistoryStep::Edit;
        // 标题是一段连续起草的经历。撤销、重做只迁移仍然活着的起点。
        if let Some(mut heading) = writing.heading_draft.take()
            && heading.shift(&map.bytes)
        {
            if new_edit {
                heading.keep_in_place(doc, old.history);
            }
            writing.heading_draft = Some(heading);
        }
        // 任务与引用则按确切的历史版本查找。历史回退不能创造新证据。
        if new_edit {
            if let Some(task) = writing
                .tasks
                .at(old.document, old.history)
                .and_then(|task| task.shifted(&map.bytes))
            {
                writing
                    .tasks
                    .record(now.document, old.history, now.history, task);
            }
            if let Some(gap) = writing
                .quote_gaps
                .at(old.document, old.history)
                .and_then(|gap| gap.shifted(&map.chars))
            {
                writing
                    .quote_gaps
                    .record(now.document, old.history, now.history, gap);
            }
        }
        if !doc.has_cursors() {
            md.session
                .live
                .keep_boundary_in_place(old, now, &doc.history, new_edit);
        }
        if !map.projects(old.selection, now.selection) {
            // 改属性后移到了别处，随后撤销。历史带回的选区不能继承刚才的对象。
            writing.revisit.reset_view();
            writing.typed_rule = None;
            self.confirm_heading_if_left();
            return;
        }
        if let Some((id, revision, at)) = &mut writing.typed_rule
            && (*id, *revision, *at) == (old.document, old.revision, old.selection.head)
        {
            *at = now.selection.head;
        }
        writing.revisit.shift(&map.bytes, &map.chars);
        if let Some(sel) = md
            .table_selection
            .as_mut()
            .filter(|s| s.matches(old.document, old.revision))
        {
            if map.bytes.map_suffix(ByteOffset(sel.range.start)).is_some() {
                sel.range = ByteOffset::raw_range(
                    &map.bytes.map_range(ByteOffset::range(sel.range.clone())),
                );
            } else {
                md.table_selection = None;
            }
        }
        self.sync_unchanged_markdown_caret(old.revision);
    }
}
