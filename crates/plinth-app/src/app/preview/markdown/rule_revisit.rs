//! A horizontal rule can be typed as characters or selected as one object.
//! The selection owns one verified source line, never its line ending.
//! Never install a handle selection: its delete target may be a whole container.
use super::{App, DocumentId, Focus, markdown};
use plinth_core::Selection;
use plinth_editor::Command;
use plinth_richtext::lifecycle::HistoryMarks;
use plinth_richtext::{ByteOffset, CharOffset, EnterPlan, LiveKey, lifecycle::EditPoint};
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
    /// 选中的分隔线不绘制文字光标。只为导航测量可编辑行，确认移动前不清除选择。
    pub(super) fn prepare_rule_navigation(&mut self) {
        let Some(doc) = self.editor.active() else {
            return;
        };
        if doc.has_cursors() {
            return;
        }
        let md = &self.preview.markdown;
        let measure = if doc.selection.is_empty() {
            md.is_checked(doc)
                && self.rule_at(doc.selection.head).is_some_and(|rule| {
                    md.session
                        .layout
                        .as_ref()
                        .is_some_and(|layout| layout.caret_point(rule.bytes.start).is_none())
                })
        } else {
            self.selected_rule_identity().is_some()
        };
        if measure && let Some(renderer) = self.frame.renderer.as_ref() {
            self.layout_markdown_for_navigation(&renderer.font_system());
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

    /// 高亮中心相对预览顶部的纵坐标（含上留白，未减滚动量），绘制和跟随共用。
    /// 与普通文字光标一样，返回值已经包含排版上留白。解析落后时，只有
    /// 相邻两段间有足够空间才使用它们的中点。
    pub(crate) fn selected_rule_y(&self, laid: &super::laid::Laid) -> Option<f32> {
        if let Some(next) = self.selected_rule_gap() {
            let parsed = self.preview.markdown.session.parsed.as_ref()?;
            let previous = parsed
                .ranges
                .get(next.checked_sub(1)?)?
                .end
                .checked_sub(1)?;
            let following = parsed.ranges.get(next)?.start;
            let (_, y, h) = laid.caret_point(previous)?;
            let (_, bottom, _) = laid.caret_point(following)?;
            return (bottom - y - h >= 4.).then_some((y + h + bottom) * 0.5);
        }
        let range = self.selected_rule_layout()?;
        let i = laid.block_at_source(range.end.checked_sub(1)?)?;
        let block = laid.block_range(i)?;
        (range.contains(&block.start) && block.end >= range.end)
            .then(|| laid.origin_y(0., 0.) + laid.top(i))
    }

    /// With block selection the layout uses the parsed tree's coordinates.
    /// The selection itself always stays in the current source.
    fn selected_rule_layout(&self) -> Option<Range<usize>> {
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

    // 旧画面中的 parsed_start、gap_before 仍属于解析时的坐标，只有当前原文随前缀移动。
    pub(super) fn shift(
        &mut self,
        bytes: &plinth_richtext::ByteChangeMap,
        chars: &plinth_richtext::CharChangeMap,
    ) {
        let (Phase::Selected(rule) | Phase::Away(rule)) = &mut self.phase else {
            return;
        };
        let (Some(start), Some(anchor), Some(head)) = (
            bytes.map_suffix(ByteOffset(rule.bytes.start)),
            chars.map_suffix(CharOffset(rule.selection.anchor)),
            chars.map_suffix(CharOffset(rule.selection.head)),
        ) else {
            self.reset_view();
            return;
        };
        rule.bytes = start.0..start.0 + rule.bytes.len();
        rule.selection = Selection::new(anchor.0, head.0);
    }

    /// Only keep an existing object on the same source selection, after
    /// projecting a prefix edit if needed. Never promote plain text here.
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
            Command::Newline => {
                // 原文里连续的换行也可以只是分隔。登记正在写的新段落，
                // 避免第一笔组字和后文共用同一行。
                if self.preedit_at(Focus::Editor).is_empty()
                    && let Some(doc) = self.editor.active()
                {
                    let crlf = doc.line_ending == plinth_core::LineEnding::CrLf;
                    self.apply_enter_plan(EnterPlan::after_block(CharOffset(range.end), crlf));
                }
                return true;
            }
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
