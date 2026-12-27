//! A horizontal rule can be typed as characters or selected as one object.
//! The selection owns one verified source line, never its line ending.
//! Never install a handle selection: its delete target may be a whole container.
use super::{App, DocumentId, Focus, markdown};
use plinth_core::Selection;
use plinth_editor::{Command, markdown_budget};
use plinth_richtext::lifecycle::HistoryMarks;
use plinth_richtext::{ByteOffset, CharOffset, LiveKey, lifecycle::EditPoint};
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Rule {
    id: DocumentId,
    revision: u64,
    parsed_revision: u64,
    parsed_start: ByteOffset,
    gap_before: Option<usize>,
    options: markdown::ParseOptions,
    bytes: Range<usize>,
    selection: Selection,
}

#[derive(Default)]
pub(super) struct Revisit {
    phase: Phase,
    edits: HistoryMarks<DocumentId, RuleEdit>,
}

struct RuleEdit {
    before: u64,
    rule: Rule,
}

#[derive(Default)]
enum Phase {
    #[default]
    Idle,
    Away(Rule),
    Selected(Rule),
}

impl App {
    // A stale layout can skip the newly typed row entirely. Try only an existing
    // bounded incremental parse, without waiting for a worker or parsing the file.
    pub(super) fn prepare_rule_navigation(&mut self) {
        let Some(doc) = self.editor.active() else {
            return;
        };
        let md = &self.preview.markdown;
        if doc.has_cursors() {
            return;
        }
        if !doc.selection.is_empty() {
            // A selected divider is rendered without a text caret. Measure the
            // editable line only for navigation, keeping the actual selection
            // until the move succeeds.
            if let Some(rule) = self.selected_rule_identity()
                && let Some(renderer) = self.frame.renderer.as_ref()
            {
                let fonts = renderer.font_system();
                // Undo can leave the layout showing the intervening edit.
                if !md.is_checked(doc)
                    && md.checked_revision_for(doc.id) != Some(rule.parsed_revision)
                {
                    self.reparse_rule_window();
                }
                self.layout_markdown_for_navigation(&fonts);
            }
            return;
        }
        if md.is_checked(doc) {
            // A just-entered collapsed rule may still have no caret geometry.
            if let Some(rule) = self.rule_at(doc.selection.head)
                && let Some(layout) = md.session.layout.as_ref()
                && layout.caret_point(rule.bytes.start).is_none()
                && let Some(renderer) = self.frame.renderer.as_ref()
            {
                self.layout_markdown_for_navigation(&renderer.font_system());
            }
            return;
        }
        if md
            .editing
            .typed_rule
            .is_none_or(|(id, rev, _)| (id, rev) != (doc.id, doc.revision))
        {
            return;
        }
        let Some(rope) = doc.text().rope() else {
            return;
        };
        let line = rope.char_to_line(doc.selection.head);
        let start = rope.line_to_char(line);
        let marker = (start..=start + 3).find(|&at| rope.get_char(at) != Some(' '));
        if !matches!(
            marker.and_then(|at| rope.get_char(at)),
            Some('-' | '*' | '_')
        ) || plinth_richtext::line_end(rope, line) < start + 3
        {
            return;
        }
        self.reparse_rule_window();
    }

    fn reparse_rule_window(&mut self) {
        const LIMIT: usize = 16 * 1024;
        let Some(doc) = self.editor.active() else {
            return;
        };
        let md = &mut self.preview.markdown;
        let Some(rope) = doc.text().rope() else {
            return;
        };
        if rope.len_lines() > markdown_budget::MAX_LINES
            || markdown_budget::disk_bytes(rope.len_bytes(), doc.encoding) as u64
                > plinth_editor::LARGE_FILE
        {
            return;
        }
        let Some((old, new)) = md
            .checked_revision_for(doc.id)
            .and_then(|rev| doc.byte_edit_since(rev))
        else {
            return;
        };
        // Bound the parse window, not the document. Never clone a large shared
        // tree or fall back to a full parse. Keep index updates within the host budget.
        let Some(parsed) = md.session.parsed.as_ref() else {
            return;
        };

        if parsed.blocks.len() <= markdown_budget::MAX_BLOCKS
            && parsed.leaves.len() <= markdown_budget::MAX_LINES
            && md.session.reparse(
                rope,
                ByteOffset::range(old),
                ByteOffset::range(new),
                LIMIT,
                false,
            )
        {
            md.commit_reparse(doc.revision);
        }
    }

    // An in-use tree or oversized neighbor can prevent a local reparse.
    fn inserted_rule(&self, head: usize) -> Option<Rule> {
        let doc = self.editor.active()?;
        let md = &self.preview.markdown;
        if md.is_checked(doc)
            || !self.markdown_live()
            || md.editing.typed_rule != Some((doc.id, doc.revision, head))
        {
            return None;
        }
        let parsed = md.parsed_for(doc.id)?;
        if parsed.parse_options != md.session.parse_options() {
            return None;
        }
        let parsed_revision = md.checked_revision_for(doc.id)?;
        let (old, new) = doc.byte_edit_since(parsed_revision)?;
        let (selection, next) = self.live_source()?.inserted_rule_in_gap(
            CharOffset(head),
            ByteOffset::range(old),
            ByteOffset::range(new),
        )?;
        let rope = doc.text().rope()?;
        Some(Rule {
            id: doc.id,
            revision: doc.revision,
            parsed_revision,
            parsed_start: ByteOffset(rope.char_to_byte(selection.anchor)),
            gap_before: Some(next),
            options: parsed.parse_options,
            bytes: rope.char_to_byte(selection.anchor)..rope.char_to_byte(selection.head),
            selection,
        })
    }

    fn rule_at(&self, head: usize) -> Option<Rule> {
        let doc = self.editor.active()?;
        let md = &self.preview.markdown;
        if !self.markdown_live() || doc.has_cursors() {
            return None;
        }
        let rope = doc.text().rope()?;
        let parsed = md.parsed_for(doc.id)?;
        if parsed.parse_options != md.session.parse_options() {
            return None;
        }
        let parsed_revision = md.checked_revision_for(doc.id)?;
        let source = self.live_source()?;
        let (selection, parsed_start) = if source.is_fresh() {
            let selection = source.top_level_rule_at(CharOffset(head))?;
            (selection, ByteOffset(rope.char_to_byte(selection.anchor)))
        } else {
            let (old, new) = doc.byte_edit_since(parsed_revision)?;
            source.retained_rule_at(
                CharOffset(head),
                ByteOffset::range(old),
                ByteOffset::range(new),
            )?
        };
        let bytes = rope.char_to_byte(selection.anchor)..rope.char_to_byte(selection.head);
        Some(Rule {
            id: doc.id,
            revision: doc.revision,
            parsed_revision,
            parsed_start,
            gap_before: None,
            options: parsed.parse_options,
            bytes,
            selection,
        })
    }

    // A rule restored through an exact undo edge remains authoritative for
    // this revision. When parsing catches up, check the actual block again.
    fn current_rule(&self, rule: &Rule) -> bool {
        let md = &self.preview.markdown;
        self.editor.active().is_some_and(|doc| {
            (doc.id, doc.revision) == (rule.id, rule.revision)
                && !doc.has_cursors()
                && self.markdown_live()
                && md.session.doc_id == Some(doc.id)
                && md.session.parse_options() == rule.options
                && (!md.is_checked(doc)
                    || self.rule_at(rule.selection.head).is_some_and(|current| {
                        current.bytes == rule.bytes && current.selection == rule.selection
                    }))
        })
    }

    pub(crate) fn selected_rule(&self) -> Option<Range<usize>> {
        self.selected_rule_identity().map(|rule| rule.bytes.clone())
    }

    /// With block selection the layout uses the parsed tree's coordinates.
    /// The selection itself always stays in the current source.
    pub(crate) fn selected_rule_layout(&self) -> Option<Range<usize>> {
        let rule = self.selected_rule_identity()?;
        let md = &self.preview.markdown;
        let revision = md.checked_revision_for(rule.id)?;
        if revision == rule.revision {
            return Some(rule.bytes.clone());
        }
        (revision == rule.parsed_revision && rule.gap_before.is_none())
            .then(|| rule.parsed_start.0..rule.parsed_start.0 + rule.bytes.len())
    }

    pub(crate) fn selected_rule_gap(&self) -> Option<usize> {
        let rule = self.selected_rule_identity()?;
        (self.preview.markdown.checked_revision_for(rule.id) == Some(rule.parsed_revision))
            .then_some(rule.gap_before)
            .flatten()
    }

    fn selected_rule_identity(&self) -> Option<&Rule> {
        let Phase::Selected(rule) = &self.preview.markdown.editing.revisit.phase else {
            return None;
        };
        (self.editor.active()?.selection == rule.selection && self.current_rule(rule))
            .then_some(rule)
    }

    // A collapsed rule is thinner than one probe step. A move between two
    // adjacent rules can hit the same row or jump over its neighbor. Only
    // correct this when both source lines are verified top-level rules.
    fn adjacent_rule(&self, from: &Rule, down: bool) -> Option<usize> {
        let rope = self.editor.active()?.text().rope()?;
        let line = rope.char_to_line(from.selection.head);
        let step = |i: usize| {
            if down {
                i.checked_add(1)
            } else {
                i.checked_sub(1)
            }
        };
        let mut next = step(line)?;
        if rope.get_line(next)?.len_chars() <= 2
            && plinth_richtext::line_end(rope, next) == rope.line_to_char(next)
        {
            next = step(next)?;
        }
        if next >= rope.len_lines() {
            return None;
        }
        let at = rope.line_to_char(next);
        self.rule_at(at).map(|_| at)
    }

    /// A single click on a formed rule targets the line. A double click
    /// reopens the source. While the source is already open a click places
    /// the caret normally, including inside a handwritten marker.
    pub(super) fn rule_click(
        &mut self,
        byte: usize,
        clicks: u8,
        hit: &super::presented::FrameHit,
    ) -> Option<Selection> {
        if !matches!(clicks, 1 | 2)
            || self.hits.markdown_version? != self.preview.markdown.parsed_version()?
        {
            return None;
        }
        let doc = self.editor.active()?;
        let pos = doc.text().rope()?.try_byte_to_char(byte).ok()?;
        let rule = self.rule_at(pos)?;
        if !hit.accepts(self, rule.selection) {
            return None;
        }
        if clicks == 2 {
            return Some(Selection::point(rule.selection.head));
        }
        if doc.selection.is_empty()
            && (rule.selection.anchor..=rule.selection.head).contains(&doc.selection.head)
            && !self.virtual_tail_active()
        {
            return None;
        }
        let selection = rule.selection;
        self.preview.markdown.editing.revisit.phase = Phase::Selected(rule);
        Some(selection)
    }

    // Run once after navigation resolves a destination, before publishing
    // the selection and the goal column. A frame never advances this state.
    pub(super) fn rule_move(&mut self, proposed: usize, down: bool) -> Option<Selection> {
        let doc = self.editor.active()?;
        let phase = &self.preview.markdown.editing.revisit.phase;
        let from = doc.selection.head;
        let departure = match phase {
            Phase::Selected(_) => Some(self.selected_rule_identity()?.clone()),
            _ if doc.selection.is_empty() && !doc.has_cursors() => {
                self.rule_at(from).or_else(|| self.inserted_rule(from))
            }
            _ => return None,
        };
        let to = departure
            .as_ref()
            .and_then(|rule| self.adjacent_rule(rule, down))
            .unwrap_or(proposed);
        let rope = doc.text().rope()?;
        if rope.char_to_line(from) == rope.char_to_line(to) {
            return None;
        }
        let previous = std::mem::take(&mut self.preview.markdown.editing.revisit.phase);
        self.preview.markdown.editing.typed_rule = None;
        // The departure belongs to the rule, not the intermediate caret.
        // Check the return before recording departure from an adjacent rule.
        let away = match previous {
            Phase::Away(rule) if self.current_rule(&rule) => Some(rule),
            _ => None,
        };
        // A stale layout may skip the formerly blank row. Only intercept
        // crossing that exact row from its neighboring paragraph.
        let crossed = |rule: &Rule| {
            rule.gap_before.is_some()
                && self.preview.markdown.checked_revision_for(doc.id) == Some(rule.parsed_revision)
                && rope
                    .char_to_line(from)
                    .abs_diff(rope.char_to_line(rule.selection.head))
                    == 2
                && if down {
                    from < rule.selection.anchor && to > rule.selection.head
                } else {
                    from > rule.selection.head && to < rule.selection.anchor
                }
        };
        if let Some(rule) = &away
            && ((rule.selection.anchor..=rule.selection.head).contains(&to) || crossed(rule))
        {
            let selection = rule.selection;
            self.preview.markdown.editing.revisit.phase = Phase::Selected(rule.clone());
            return Some(selection);
        }
        // A verified top-level rule can also be entered for the first time
        // from an adjacent paragraph, including one reopened from disk.
        if let Some(rule) = self.rule_at(to) {
            let selection = rule.selection;
            self.preview.markdown.editing.revisit.phase = Phase::Selected(rule);
            return Some(selection);
        }
        if let Some(rule) = departure.or(away) {
            self.preview.markdown.editing.revisit.phase = Phase::Away(rule);
        }
        (to != proposed).then(|| Selection::point(to))
    }
}

impl Revisit {
    pub(super) fn reset_view(&mut self) {
        self.phase = Phase::Idle;
    }

    // This is only an identity hint for recent undo edges, never another
    // text history. Versions are unique across branches of the same document.
    pub(super) fn record_edit(&mut self, before: u64, after: u64) {
        if before == after {
            return;
        }
        let Phase::Selected(rule) = std::mem::take(&mut self.phase) else {
            return;
        };
        self.edits
            .record(rule.id, before, after, RuleEdit { before, rule });
    }

    pub(super) fn forget(&mut self, doc: DocumentId) {
        self.edits.forget(doc);
        if matches!(&self.phase, Phase::Selected(r) | Phase::Away(r) if r.id == doc) {
            self.reset_view();
        }
    }

    /// The only in-place edit is a same-width task check, including its
    /// history traversal. A task marker cannot overlap a top-level divider.
    /// Never promote a matching plain selection to an object here.
    pub(super) fn keep_selection(&mut self, doc: &plinth_editor::Document, previous: u64) {
        let rule = match &mut self.phase {
            Phase::Selected(rule) if rule.selection == doc.selection => rule,
            Phase::Away(rule) => rule,
            _ => return,
        };
        if (rule.id, rule.revision) == (doc.id, previous) {
            rule.revision = doc.revision;
        }
    }

    pub(super) fn invalidate_selection(&mut self, now: EditPoint<DocumentId>) {
        if let Phase::Selected(rule) = &self.phase
            && (now.document, now.revision, now.selection)
                != (rule.id, rule.revision, rule.selection)
        {
            self.reset_view();
        }
    }

    pub(super) fn finish_command(&mut self, now: EditPoint<DocumentId>, undo_from: Option<u64>) {
        self.reset_view();
        if let Some(after) = undo_from
            && let Some(edit) = self.edits.at(now.document, after)
            && edit.before == now.history
            && edit.rule.selection == now.selection
        {
            self.phase = Phase::Selected(Rule {
                revision: now.revision,
                ..edit.rule.clone()
            });
        }
    }
}

impl App {
    pub(in crate::app) fn clear_rule_target(&mut self) {
        self.preview.markdown.editing.revisit.reset_view();
    }

    // None continues Markdown navigation. Some(false) lets the ordinary
    // keyboard adapter deliver the actual text, including dead keys.
    pub(super) fn selected_rule_key(&mut self, key: Option<LiveKey>, cmd: bool) -> Option<bool> {
        let key = key?;
        match key {
            LiveKey::Backspace | LiveKey::Delete => {
                self.edit_selected_rule(&Command::Delete { word: false });
            }
            LiveKey::Enter if !cmd => {
                self.edit_selected_rule(&Command::Newline);
            }
            LiveKey::Escape
            | LiveKey::ArrowLeft
            | LiveKey::ArrowRight
            | LiveKey::Home
            | LiveKey::End
                if !self.pointer.modifiers.shift_key() =>
            {
                let doc = self.editor.active_mut()?;
                let at = if matches!(key, LiveKey::ArrowLeft | LiveKey::Home) {
                    doc.selection.from()
                } else {
                    doc.selection.to()
                };
                doc.selection = Selection::point(at);
                doc.goal_cell = None;
                self.clear_rule_target();
                self.finish_live_edit();
                self.reset_blink();
                self.request_redraw();
            }
            LiveKey::Char(_) | LiveKey::Space if !cmd => return Some(false),
            _ => return None,
        }
        Some(true)
    }

    pub(in crate::app) fn edit_selected_rule(&mut self, command: &Command) -> bool {
        if self.focus != Focus::Editor {
            return false;
        }
        let Some(rule) = self.selected_rule_identity() else {
            return false;
        };
        let range = rule.selection.range();
        let (replace, insert) = match command {
            Command::Insert(text) | Command::Paste(text) if !text.is_empty() => {
                (range, text.as_str())
            }
            Command::Newline => (range.end..range.end, "\n\n"),
            Command::Delete { .. } | Command::Backspace { .. } | Command::DeleteToLineStart => {
                (range, "")
            }
            _ => return false,
        };
        if !self.preedit_at(Focus::Editor).is_empty() {
            // Composition owns key events until commit. An explicit paste,
            // unlike a candidate key, replaces the pending composition.
            if !matches!(command, Command::Paste(_)) {
                return true;
            }
            self.cancel_document_composition();
        }
        if self.replace_markdown_source(CharOffset::range(replace), insert, None, false) {
            self.finish_live_edit();
        }
        true
    }
}
