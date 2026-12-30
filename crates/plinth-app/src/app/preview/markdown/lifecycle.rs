//! User actions enter here, after the visible hit has been resolved and
//! before the next layout. Session decisions must never depend on painting.
use super::{App, heading_draft::HeadingDraft, live_edit::QuoteGap, task_draft::TaskDraft};
use plinth_editor::{Command, DocumentId};
use plinth_richtext::lifecycle::{Change, EditPoint, HistoryMarks};

mod prefix;

type Point = EditPoint<DocumentId>;

/// The open writing gesture belongs to this view. Undo identities can live
/// longer than the gesture, but may only be used in the originating document.
#[derive(Default)]
pub(in crate::app) struct Editing {
    // 只在派发编辑区按键的同步调用内存在。内层命令交出最终落点，
    // 外层按键完成标记吸附后，才用真正的选择结果结束移动。
    key_origin: Option<Point>,
    pub(super) heading_draft: Option<HeadingDraft>,
    pub(super) tasks: HistoryMarks<DocumentId, TaskDraft>,
    pub(super) quote_gaps: HistoryMarks<DocumentId, QuoteGap>,
    pub(in crate::app) typed_rule: Option<(DocumentId, u64, usize)>,
    pub(super) revisit: super::rule_revisit::Revisit,
    pub(super) trace: super::trace::Trace,
    #[cfg(test)]
    pub(super) settlements: super::test_evidence::Settlements,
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
        self.key_origin = None;
        self.heading_draft = None;
        self.tasks.clear();
        self.quote_gaps.clear();
        self.typed_rule = None;
        self.revisit.reset_view();
        self.trace.clear();
    }
}

impl App {
    /// 后台定位和首帧定位都应让位给当前窗格里更新的操作。开始组字、
    /// 滚动、回到相同落点时，文档版本和主选区可能完全没变。
    pub(in crate::app) fn cancel_pending_text_jump(&mut self) {
        self.overlays
            .picker
            .cancel_passage_jump(self.editor.panes.focused);
        let md = &mut self.preview.markdown;
        md.cancel_source_heading();
        md.pending_anchor = None;
        md.pending_source_jump = None;
    }

    /// Notify only after an actual document change. A parked pane can be
    /// visited temporarily by layout. Never call this from a paint callback.
    pub(in crate::app) fn finish_document_switch(&mut self, previous: Option<DocumentId>) {
        // 同一篇笔记也可能刚从另一个窗格切回。临时绘制其他窗格不走这里。
        self.cancel_pending_text_jump();
        let Some(previous) = previous else { return };
        if self.editor.active().is_some_and(|doc| doc.id == previous) {
            return;
        }
        if let Some(index) = self.editor.index_of(previous) {
            self.editor.documents[index].history.seal();
        }
        let md = &mut self.preview.markdown;
        md.editing.leave();
        md.preview_follow = None;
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

    /// 一次按键可能触发只移动选区的编辑计划，也可能回退到普通命令。
    /// 统一在最外层确认键盘落点。独立的粘贴、输入法和鼠标操作不等下一键。
    pub(in crate::app) fn with_markdown_key(&mut self, handle: impl FnOnce(&mut Self)) {
        if self.preview.markdown.editing.key_origin.is_some() {
            return handle(self);
        }
        // 下一键也许只收起选择（例如在整线高亮时按 Esc），不会产生编辑计划。
        // 在改变选区前兑现上一次不能合并的跟随，连打普通文字仍然共用最后一帧。
        if self
            .preview
            .markdown
            .preview_follow
            .as_ref()
            .is_some_and(|p| p.from != super::FollowFrom::Typing)
        {
            self.prepare_previous_follow();
        }
        self.preview.markdown.editing.key_origin = self.markdown_point();
        handle(self);
        if let Some(point) = self.preview.markdown.editing.key_origin.take() {
            self.finish_markdown_key(point);
        }
    }

    /// 键盘首次扩选或选中单元格时，在同一版原文中保留选取前的位置。
    /// 不读旧帧，也不把按键后才生成的选区套回编辑前的修订号。
    fn finish_markdown_key(&mut self, point: Point) {
        if point.selection.is_empty()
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
        if self.finish_markdown_navigation(Some(point)) {
            self.record_follow(super::FollowFrom::Command);
        }
    }

    fn record_follow(&mut self, from: super::FollowFrom) {
        let Some(doc) = self.editor.active() else {
            return;
        };
        self.preview.markdown.preview_follow = Some(super::PreviewFollow {
            document: doc.id,
            revision: doc.revision,
            head: plinth_richtext::CharOffset(doc.selection.head),
            from,
            provisional: None,
        });
    }

    /// 查找和目录定位也能直接改变选区。源码视图没有 Markdown 起点，
    /// 但同样必须让离开的候选失效。键盘路径则等外层落点确定后统一处理。
    pub(in crate::app) fn finish_document_navigation(&mut self, before: Option<Point>) {
        // 主动跳转到原位置也取代尚未完成的跳转。
        self.cancel_pending_text_jump();
        if self.preview.markdown.editing.key_origin.is_some() {
            return;
        }
        self.finish_markdown_navigation(before);
        self.discard_displaced_composition();
    }

    /// Navigation has no text transaction. Seal typing only after a real
    /// crossing, without updating the saved version or adding an undo entry.
    fn finish_markdown_navigation(&mut self, before: Option<Point>) -> bool {
        let Some(before) = before else { return false };
        let Some(now) = self.markdown_point() else {
            return false;
        };
        let Some(doc) = self.editor.active_mut() else {
            return false;
        };
        let Some(text) = doc.text().rope() else {
            return false;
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
            Change::Unchanged | Change::Content | Change::SwitchDocument => return false,
        }
        #[cfg(test)]
        {
            self.preview.markdown.editing.settlements.movement += 1;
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
        true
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
    history: HistoryStep,
    effect: CommitEffect,
}

enum CommitEffect {
    // 原地勾选及其撤销、重做不把输入焦点移到框上，也不触发正文跟随。
    InPlace,
    // 属性与正文分开编辑。只映射这次实际改变的前缀，不重放正文手势。
    Prefix(prefix::Prefix),
    AtCaret {
        follow: super::FollowFrom,
        heading: Option<HeadingDraft>,
        task: bool,
        generated: Generated,
        typed_rule: bool,
        selected_rule: bool,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HistoryStep {
    Edit,
    Undo,
    Redo,
}

impl HistoryStep {
    fn for_command(command: Option<&Command>) -> Self {
        match command {
            Some(Command::Undo) => Self::Undo,
            Some(Command::Redo) => Self::Redo,
            _ => Self::Edit,
        }
    }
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

    /// 连打正文只需最后一次跟随。井号或 Setext 下划线可能在下一键前
    /// 短暂增高当前行或上一行，不能跳过那一步的可见边距。
    /// 这里只决定跟随时机。标记能否成为标题仍由解析和草稿规则决定。
    fn mergeable_typing(&self, command: Option<&Command>, point: Point) -> bool {
        let Some(Command::Insert(text)) = command else {
            return false;
        };
        if !point.selection.is_empty() || text.is_empty() || text.contains(['\r', '\n']) {
            return false;
        }
        if !text.contains(['#', '=', '-']) {
            return true;
        }
        let previous = point
            .selection
            .head
            .checked_sub(1)
            .and_then(|i| self.editor.active()?.text().rope()?.get_char(i));
        !matches!(
            previous,
            None | Some('\r' | '\n' | ' ' | '\t' | '>' | '#' | '=' | '-')
        )
    }

    /// 只有保留选区的操作使用这个入口。新勾选可以延续现有草稿，
    /// 历史回退或前进只能查找已有证据。
    pub(in crate::app) fn before_markdown_in_place(
        &self,
        command: Option<&Command>,
    ) -> Option<BeforeCommit> {
        Some(BeforeCommit {
            point: self.markdown_point()?,
            history: HistoryStep::for_command(command),
            effect: CommitEffect::InPlace,
        })
    }

    pub(in crate::app) fn before_markdown_command(
        &mut self,
        command: &Command,
    ) -> Option<BeforeCommit> {
        let history = HistoryStep::for_command(Some(command));
        if history != HistoryStep::Edit
            && let Some(change) = self
                .editor
                .active()?
                .history
                .prefix_change(history == HistoryStep::Redo)
        {
            return self.before_prefix(change, history);
        }
        self.before_caret_commit(Some(command), Generated::None)
    }

    pub(super) fn before_markdown_plan(&mut self, generated: Generated) -> Option<BeforeCommit> {
        self.before_caret_commit(None, generated)
    }

    /// A planned edit (None) can extend a heading, but never invents a
    /// handwritten marker. Undo observes the actual history edge afterwards.
    fn before_caret_commit(
        &mut self,
        command: Option<&Command>,
        generated: Generated,
    ) -> Option<BeforeCommit> {
        let point = self.markdown_point()?;
        let follow = if self.scroll.keyed && self.mergeable_typing(command, point) {
            super::FollowFrom::Typing
        } else {
            super::FollowFrom::input(self.scroll.keyed)
        };
        // 选区可能马上被覆盖，刚换出的空行可能变成更矮的分隔线。
        // 只有连续的行内键入共用最后一次跟随，中途不强制排版。
        if let Some(previous) = &self.preview.markdown.preview_follow
            && (previous.from != super::FollowFrom::Typing || follow != super::FollowFrom::Typing)
        {
            self.prepare_previous_follow();
        }
        let history = HistoryStep::for_command(command);
        Some(BeforeCommit {
            point,
            history,
            effect: CommitEffect::AtCaret {
                follow,
                heading: self.heading_before_edit(command),
                generated,
                task: command.is_some_and(|cmd| self.may_edit_task(cmd)),
                typed_rule: command.is_some_and(|cmd| self.typing_rule(cmd, point)),
                selected_rule: history == HistoryStep::Edit && self.selected_rule().is_some(),
            },
        })
    }

    pub(in crate::app) fn after_markdown_commit(&mut self, before: Option<BeforeCommit>) {
        let Some(before) = before else { return };
        let Some(now) = self.markdown_point() else {
            return;
        };
        if now.document != before.point.document {
            return;
        }
        if now.revision == before.point.revision {
            // 替换成完全相同的内容也可能收起选区。这里没有新的撤销记录。
            if now != before.point {
                self.finish_document_navigation(Some(before.point));
            }
            return;
        }
        #[cfg(test)]
        {
            self.preview.markdown.editing.settlements.commits += 1;
        }
        if let CommitEffect::Prefix(map) = before.effect {
            self.after_prefix(before.point, now, before.history, map);
            return;
        }
        let CommitEffect::AtCaret {
            follow,
            heading,
            task,
            generated,
            typed_rule,
            selected_rule,
        } = before.effect
        else {
            if let Some(doc) = self.editor.active() {
                let md = &mut self.preview.markdown;
                let new_edit = before.history == HistoryStep::Edit;
                if new_edit {
                    md.editing
                        .in_place(doc, before.point.history, before.point.revision);
                }
                if !doc.has_cursors() {
                    md.session.live.keep_boundary_in_place(
                        before.point,
                        now,
                        &doc.history,
                        new_edit,
                    );
                }
            }
            self.sync_unchanged_markdown_caret(before.point.revision);
            return;
        };
        self.preview.markdown.session.live.note_input(now.document);
        self.record_follow(follow);
        if before.history != HistoryStep::Edit
            && let Some(doc) = self.editor.active().filter(|d| !d.has_cursors())
        {
            self.preview
                .markdown
                .session
                .live
                .restore_boundary(now, &doc.history);
        }
        let typed = typed_rule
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
        if selected_rule {
            state.revisit.record_edit(before.point.history, now.history);
        }
        state.revisit.finish_command(
            now,
            (before.history == HistoryStep::Undo).then_some(before.point.history),
        );
        self.heading_after_edit(heading);
        match generated {
            Generated::Quote(gap) => self.preview.markdown.editing.quote_gaps.record(
                now.document,
                before.point.history,
                now.history,
                gap,
            ),
            Generated::FullwidthTask => self.confirm_fullwidth_task(before.point.history),
            Generated::None if task => {
                self.record_task_input((before.point.document, before.point.history));
            }
            Generated::None => {}
        }
    }
}
