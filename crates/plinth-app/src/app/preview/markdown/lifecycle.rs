//! User actions enter here, after the visible hit has been resolved and
//! before the next layout. Session decisions must never depend on painting.
use super::{App, heading_draft::HeadingDraft, live_edit::QuoteGap, task_draft::TaskDraft};
use plinth_editor::{Command, DocumentId};
use plinth_richtext::lifecycle::{Change, EditPoint, HistoryMarks};

type Point = EditPoint<DocumentId>;

/// The open writing gesture belongs to this view. Undo identities can live
/// longer than the gesture, but may only be used in the originating document.
#[derive(Default)]
pub(in crate::app) struct Editing {
    pub(super) heading_draft: Option<HeadingDraft>,
    pub(super) tasks: HistoryMarks<DocumentId, TaskDraft>,
    pub(super) quote_gaps: HistoryMarks<DocumentId, QuoteGap>,
    pub(in crate::app) typed_rule: Option<(DocumentId, u64, usize)>,
    pub(super) revisit: super::rule_revisit::Revisit,
    pub(super) trace: super::trace::Trace,
}

impl Editing {
    /// Toggling a checkbox changes no source width or line break. Carry only
    /// the evidence that was valid before this new edit. A history traversal
    /// looks up the original versions instead of creating any new marks.
    pub(super) fn in_place(&mut self, doc: &plinth_editor::Document, previous: u64, revision: u64) {
        if let Some(heading) = &mut self.heading_draft {
            heading.keep_in_place(doc, previous);
        }
        if let Some(task) = self.tasks.at(doc.id, previous).copied()
            && task.unchanged(doc, revision)
        {
            self.tasks
                .record(doc.id, previous, doc.history.version(), task);
        }
        if let Some(gap) = self.quote_gaps.at(doc.id, previous).copied() {
            self.quote_gaps
                .record(doc.id, previous, doc.history.version(), gap);
        }
    }

    pub(super) fn leave(&mut self) {
        self.heading_draft = None;
        self.tasks.clear();
        self.quote_gaps.clear();
        self.typed_rule = None;
        self.revisit.reset_view();
        self.trace.clear();
    }
}

impl App {
    /// Notify only after an actual document change. A parked pane can be
    /// visited temporarily by layout. Never call this from a paint callback.
    pub(in crate::app) fn finish_document_switch(&mut self, previous: Option<DocumentId>) {
        let Some(previous) = previous else { return };
        if self.editor.active().is_some_and(|doc| doc.id == previous) {
            return;
        }
        if let Some(index) = self.editor.index_of(previous) {
            self.editor.documents[index].history.seal();
        }
        let md = &mut self.preview.markdown;
        md.editing.leave();
        md.session.live.reset_doc();
        self.cancel_document_composition();
    }

    pub(in crate::app) fn markdown_point(&self) -> Option<Point> {
        let doc = self.editor.active()?;
        if !self.markdown_live() {
            return None;
        }
        Some(crate::app::editor::edit_point(
            doc,
            self.virtual_tail_active(),
        ))
    }

    /// 键盘首次扩选或选中单元格时，在同一版原文中保留选取前的位置。
    /// 不读旧帧，也不把按键后才生成的选区套回编辑前的修订号。
    pub(in crate::app) fn finish_markdown_key(&mut self, before: Option<Point>) {
        if let Some(point) = before
            && point.selection.is_empty()
            && self.markdown_live()
            && let Some(doc) = self.editor.active()
            && doc.id == point.document
            && doc.revision == point.revision
            && !doc.selection.is_empty()
            && let Some(rope) = doc.text().rope()
        {
            let at = rope.char_to_byte(point.selection.head.min(rope.len_chars()));
            let reveal = (!point.virtual_tail && self.live_leaf_at(at).is_some())
                .then_some(plinth_richtext::ByteOffset(at));
            self.preview
                .markdown
                .session
                .live
                .begin_key_selection(doc.id, doc.revision, reveal);
        }
        self.finish_markdown_navigation(before);
    }

    /// Navigation has no text transaction. Seal typing only after a real
    /// crossing, without updating the saved version or adding an undo entry.
    pub(in crate::app) fn finish_markdown_navigation(&mut self, before: Option<Point>) {
        let Some(before) = before else { return };
        let Some(now) = self.markdown_point() else {
            return;
        };
        let Some(doc) = self.editor.active_mut() else {
            return;
        };
        let Some(text) = doc.text().rope() else {
            return;
        };
        match before.change_to(&now, text) {
            Change::LeaveLine => {
                doc.history.seal();
                self.preview.markdown.editing.typed_rule = None;
            }
            Change::Selection => {
                let typed = &mut self.preview.markdown.editing.typed_rule;
                if let Some((id, revision, head)) = typed
                    && (*id, *revision) == (now.document, now.revision)
                    && *head == before.selection.head
                {
                    *head = now.selection.head;
                }
            }
            Change::Unchanged | Change::Content | Change::SwitchDocument => return,
        }
        self.preview.markdown.session.live.leave_boundary(before);
        self.preview.markdown.session.live.note_input(now.document);
        if now.selection.is_empty()
            && !before.selection.is_empty()
            && self.preview.markdown.live_drag.is_none()
        {
            self.preview.markdown.session.live.end_reveal_gesture();
        }
        self.preview
            .markdown
            .editing
            .revisit
            .invalidate_selection(now);
        self.confirm_heading_if_left();
    }
}

/// A plan may generate a reversible shortcut that cannot be reconstructed
/// from Markdown alone. Record it only after the transaction really ran.
#[derive(Default)]
pub(super) enum Generated {
    #[default]
    None,
    FullwidthTask,
    Quote(QuoteGap),
}

/// One speculative start for one actual commit. Neither failed writes nor
/// nested adapters get an opportunity to promote a draft.
pub(in crate::app) struct BeforeCommit {
    point: Point,
    heading: Option<HeadingDraft>,
    task: bool,
    generated: Generated,
    typed_rule: bool,
    selected_rule: bool,
    history: HistoryStep,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HistoryStep {
    Edit,
    Undo,
    Redo,
}

impl App {
    /// 从普通字打出横线，或在未离开的手写横线上改符号与空白。
    /// 已存横线的一次改写不能取得手写行高。提交后再看它是否仍是完整标记。
    fn typing_rule(&self, command: &Command, point: Point) -> bool {
        use plinth_richtext::{CharOffset, commands::has_rule_marker};
        let marker = matches!(command, Command::Insert(s) if matches!(s.as_str(), "-" | "*" | "_"));
        let editing = self.preview.markdown.editing.typed_rule
            == Some((point.document, point.revision, point.selection.head));
        if !(marker || editing) || !point.selection.is_empty() {
            return false;
        }
        let Some(doc) = self.editor.active().filter(|doc| !doc.has_cursors()) else {
            return false;
        };
        if editing {
            return match command {
                Command::Insert(s) | Command::Paste(s) => !s.contains(['\n', '\r']),
                Command::Backspace { .. } | Command::Delete { .. } => true,
                _ => false,
            };
        }
        doc.text()
            .rope()
            .is_some_and(|rope| !has_rule_marker(rope, CharOffset(point.selection.head)))
    }

    /// A planned edit (None) can extend a heading, but never invents a
    /// handwritten marker. Undo observes the actual history edge afterwards.
    pub(in crate::app) fn before_markdown_commit(
        &self,
        command: Option<&Command>,
    ) -> Option<BeforeCommit> {
        let point = self.markdown_point()?;
        Some(BeforeCommit {
            point,
            heading: self.heading_before_edit(command),
            generated: Generated::None,
            task: command.is_some_and(|cmd| self.may_edit_task(cmd)),
            typed_rule: command.is_some_and(|cmd| self.typing_rule(cmd, point)),
            selected_rule: self.selected_rule().is_some()
                && !matches!(command, Some(Command::Undo | Command::Redo)),
            history: match command {
                Some(Command::Undo) => HistoryStep::Undo,
                Some(Command::Redo) => HistoryStep::Redo,
                _ => HistoryStep::Edit,
            },
        })
    }

    pub(super) fn before_markdown_plan(&self, generated: Generated) -> Option<BeforeCommit> {
        Some(BeforeCommit {
            generated,
            ..self.before_markdown_commit(None)?
        })
    }

    pub(in crate::app) fn after_markdown_commit(&mut self, before: Option<BeforeCommit>) {
        let Some(before) = before else { return };
        let Some(now) = self.markdown_point() else {
            return;
        };
        if now.document != before.point.document || now.revision == before.point.revision {
            return;
        }
        self.preview.markdown.session.live.note_input(now.document);
        self.preview.markdown.preview_follow = Some(super::PreviewFollow {
            document: now.document,
            revision: now.revision,
            head: plinth_richtext::CharOffset(now.selection.head),
            keyed: self.scroll.keyed,
            provisional: None,
        });
        if before.history != HistoryStep::Edit
            && let Some(doc) = self.editor.active().filter(|d| !d.has_cursors())
        {
            self.preview
                .markdown
                .session
                .live
                .restore_boundary(now, &doc.history);
        }
        let typed = before.typed_rule
            && now.selection.is_empty()
            && self
                .editor
                .active()
                .and_then(|d| d.text().rope())
                .is_some_and(|rope| {
                    plinth_richtext::commands::has_rule_marker(
                        rope,
                        plinth_richtext::CharOffset(now.selection.head),
                    )
                });
        let state = &mut self.preview.markdown.editing;
        state.typed_rule = typed.then_some((now.document, now.revision, now.selection.head));
        if before.selected_rule {
            state.revisit.record_edit(before.point.history, now.history);
        }
        state.revisit.finish_command(
            now,
            (before.history == HistoryStep::Undo).then_some(before.point.history),
        );
        self.heading_after_edit(before.heading);
        match before.generated {
            Generated::Quote(gap) => self.preview.markdown.editing.quote_gaps.record(
                now.document,
                before.point.history,
                now.history,
                gap,
            ),
            Generated::FullwidthTask => self.confirm_fullwidth_task(before.point.history),
            Generated::None if before.task => {
                self.record_task_input((before.point.document, before.point.history));
            }
            Generated::None => {}
        }
    }
}
