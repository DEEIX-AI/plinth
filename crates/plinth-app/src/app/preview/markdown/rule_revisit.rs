//! D02 pilot. Only replay tests opt in until post-selection editing is decided.
//! Never install a handle selection: its delete target may be a whole container.
use super::{App, DocumentId, Focus, markdown};
use plinth_core::Selection;
use plinth_editor::{Command, markdown_budget};
use std::collections::VecDeque;
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Rule {
    id: DocumentId,
    revision: u64,
    parsed_revision: u64,
    gap_before: Option<usize>,
    options: markdown::ParseOptions,
    bytes: Range<usize>,
    selection: Selection,
}

#[derive(Default)]
pub(in crate::app) struct Revisit {
    phase: Phase,
    pub(in crate::app) trial: Option<Trial>,
    edits: VecDeque<RuleEdit>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Trial {
    Replace,
    KeepBelow,
}

struct RuleEdit {
    before: u64,
    after: u64,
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
        if md.editing.revisit.is_none() || doc.has_cursors() {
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
        use plinth_richtext::ByteOffset;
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

    // A shared tree or an oversized neighbor can prevent local reparse. Only
    // admit an exact insertion into the middle blank row between two known
    // top-level paragraphs. Both separating blank rows must remain intact.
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
        let (old, bytes) = doc.byte_edit_since(md.checked_revision_for(doc.id)?)?;
        let rope = doc.text().rope()?;
        if !old.is_empty()
            || old.start != bytes.start
            || bytes.len() != 3
            || parsed.len.checked_add(3)? != rope.len_bytes()
            || rope.char_to_byte(head) != bytes.end
            || rope.get_byte_slice(bytes.clone())? != "---"
            || parsed.parse_options != md.session.parse_options()
        {
            return None;
        }
        let rows = &parsed.blank_rows;
        let next = parsed.ranges[..rows.before_len()].partition_point(|r| r.start < old.start);
        if next == 0
            || next >= rows.before_len()
            || !matches!(parsed.blocks[next - 1], markdown::Block::Paragraph(_))
            || !matches!(parsed.blocks[next], markdown::Block::Paragraph(_))
        {
            return None;
        }
        let gap = &rows.offsets()[rows.before(next)];
        if gap.len() != 4
            || gap[1] != old.start
            || rope.line_to_char(rope.char_to_line(head)) + 3 != head
            || plinth_richtext::line_end(rope, rope.char_to_line(head)) != head
        {
            return None;
        }
        Some(Rule {
            id: doc.id,
            revision: doc.revision,
            parsed_revision: md.checked_revision_for(doc.id)?,
            gap_before: Some(next),
            options: parsed.parse_options,
            bytes,
            selection: Selection::new(head - 3, head),
        })
    }

    fn rule_at(&self, head: usize) -> Option<Rule> {
        let doc = self.editor.active()?;
        let md = &self.preview.markdown;
        if !self.markdown_live() || !md.is_checked(doc) || doc.has_cursors() {
            return None;
        }
        let rope = doc.text().rope()?;
        let line = rope.char_to_line(head);
        let start = rope.line_to_char(line);
        let byte = rope.char_to_byte(start);
        let parsed = md.session.parsed.as_ref()?;
        // Footnotes are moved to the end and are not ordered by source offset.
        let body = &parsed.ranges[..parsed.blank_rows.before_len()];
        let i = body.partition_point(|r| r.start < byte);
        // The parser excludes indentation from the top-level block. Include
        // up to three leading spaces in the source selection, never a container.
        let marker = body.get(i)?.start;
        if marker - byte > 3
            || !rope
                .get_byte_slice(byte..marker)?
                .bytes()
                .all(|b| b == b' ')
            || !matches!(parsed.blocks.get(i)?, markdown::Block::Rule(Some(_)))
        {
            return None;
        }
        // The checked top-level rule owns the marker line, excluding LF/CRLF.
        let end = plinth_richtext::line_end(rope, line);
        let bytes = byte..rope.char_to_byte(end);
        if head > end || bytes.is_empty() || bytes.end > body[i].end {
            return None;
        }
        Some(Rule {
            id: doc.id,
            revision: doc.revision,
            parsed_revision: doc.revision,
            gap_before: None,
            options: parsed.parse_options,
            bytes,
            selection: Selection::new(start, end),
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

    pub(crate) fn selected_rule_gap(&self) -> Option<usize> {
        let rule = self.selected_rule_identity()?;
        (self.preview.markdown.checked_revision_for(rule.id) == Some(rule.parsed_revision))
            .then_some(rule.gap_before)
            .flatten()
    }

    fn selected_rule_identity(&self) -> Option<&Rule> {
        let Phase::Selected(rule) = &self.preview.markdown.editing.revisit.as_ref()?.phase else {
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

    // Run once after navigation resolves a destination, before publishing
    // the selection and the goal column. A frame never advances this state.
    pub(super) fn rule_move(&mut self, proposed: usize, down: bool) -> Option<Selection> {
        let doc = self.editor.active()?;
        let phase = &self.preview.markdown.editing.revisit.as_ref()?.phase;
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
        let previous = std::mem::take(&mut self.preview.markdown.editing.revisit.as_mut()?.phase);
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
            self.preview.markdown.editing.revisit.as_mut()?.phase = Phase::Selected(rule.clone());
            return Some(selection);
        }
        if let Some(rule) = departure.or(away) {
            self.preview.markdown.editing.revisit.as_mut()?.phase = Phase::Away(rule);
        }
        (to != proposed).then(|| Selection::point(to))
    }
}

impl Revisit {
    pub(super) fn reset_view(&mut self) {
        self.phase = Phase::Idle;
        self.trial = None;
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
            .retain(|e| e.rule.id != rule.id || e.after <= before);
        if self.edits.len() >= 32 {
            self.edits.pop_front();
        }
        self.edits.push_back(RuleEdit {
            before,
            after,
            rule,
        });
    }
}

impl App {
    pub(in crate::app) fn clear_rule_target(&mut self) {
        if let Some(state) = self.preview.markdown.editing.revisit.as_mut() {
            state.phase = Phase::Idle;
        }
    }

    pub(super) fn rule_edit_origin(&self) -> Option<u64> {
        self.selected_rule()?;
        Some(self.editor.active()?.history.version())
    }

    pub(in crate::app) fn finish_rule_command(&mut self, undo_from: Option<u64>) {
        let Some(state) = self.preview.markdown.editing.revisit.as_mut() else {
            return;
        };
        let Some(doc) = self.editor.active() else {
            return;
        };
        if let Phase::Selected(rule) = &state.phase
            && (doc.id, doc.revision, doc.selection) != (rule.id, rule.revision, rule.selection)
        {
            state.phase = Phase::Idle;
        }
        if let Some(after) = undo_from
            && let Some(edit) = state.edits.iter().rev().find(|e| {
                e.after == after
                    && e.before == doc.history.version()
                    && e.rule.id == doc.id
                    && e.rule.selection == doc.selection
            })
        {
            state.phase = Phase::Selected(Rule {
                revision: doc.revision,
                ..edit.rule.clone()
            });
        }
    }

    pub(super) fn trial_rule_key(&mut self, key: Option<plinth_richtext::LiveKey>) -> bool {
        use plinth_richtext::LiveKey;
        match key {
            Some(LiveKey::Backspace | LiveKey::Delete) => {
                self.trial_rule_edit(&Command::Delete { word: false })
            }
            Some(LiveKey::Enter) => self.trial_rule_edit(&Command::Newline),
            _ => false,
        }
    }

    // Both candidates use one literal transaction. Enter opens a paragraph
    // below, and deletion removes only the marker text in this comparison.
    pub(in crate::app) fn trial_rule_edit(&mut self, command: &Command) -> bool {
        let Some(trial) = self
            .preview
            .markdown
            .editing
            .revisit
            .as_ref()
            .and_then(|state| state.trial)
        else {
            return false;
        };
        if self.focus != Focus::Editor || self.selected_rule().is_none() {
            return false;
        }
        let range = self.editor.active().unwrap().selection.range();
        let (replace, insert) = match command {
            Command::Insert(text) | Command::Paste(text) if !text.is_empty() => {
                if trial == Trial::KeepBelow {
                    (range.end..range.end, format!("\n\n{text}"))
                } else {
                    (range, text.clone())
                }
            }
            Command::Newline => (range.end..range.end, "\n\n".to_owned()),
            Command::Delete { word: false } | Command::Backspace { word: false } => {
                (range, String::new())
            }
            _ => return false,
        };
        if self.preedit_at(Focus::Editor).is_empty() {
            self.replace_markdown_source(
                plinth_richtext::CharOffset::range(replace),
                &insert,
                None,
                false,
            );
        }
        true
    }
}
