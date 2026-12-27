//! Classify the result of one editor action. A paint, a parsing notification
//! and a window focus change are not editor actions. This layer owns no text.
use plinth_core::Selection;
use ropey::Rope;

/// Small enough to take before dispatching a command. Character offsets refer
/// to `revision`. Only `history` can go backwards through an undo operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EditPoint<D> {
    /// Identity of the open document, independent of its path.
    pub document: D,
    /// Monotonic content revision used by parsing and hit tests.
    pub revision: u64,
    /// Version of the current undo position.
    pub history: u64,
    /// Primary source selection in character offsets.
    pub selection: Selection,
    /// The caret is below the last real block.
    pub virtual_tail: bool,
}

/// Observable effect, determined after dispatch and before layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// No movement or committed edit.
    Unchanged,
    /// The selection changed on the current logical line.
    Selection,
    /// The head left its source line or entered or left the virtual tail.
    LeaveLine,
    /// The text or history changed. Never compare offsets across this boundary.
    Content,
    /// The destination belongs to a different document.
    SwitchDocument,
}

impl<D: Eq> EditPoint<D> {
    /// Compare only offsets in the same revision. Visual wrapping never
    /// separates two typing groups, but entering a virtual last paragraph can.
    pub fn change_to(&self, next: &Self, text: &Rope) -> Change {
        if self.document != next.document {
            return Change::SwitchDocument;
        }
        if self.revision != next.revision || self.history != next.history {
            return Change::Content;
        }
        if self.virtual_tail != next.virtual_tail {
            return Change::LeaveLine;
        }
        if self.selection == next.selection {
            return Change::Unchanged;
        }
        let line = |pos: usize| text.char_to_line(pos.min(text.len_chars()));
        if line(self.selection.head) != line(next.selection.head) {
            Change::LeaveLine
        } else {
            Change::Selection
        }
    }
}

/// Recent gesture evidence keyed by the exact undo version. This contains
/// no document text and never creates an undo step. On eviction callers
/// fall back to the ordinary behavior for existing Markdown.
pub struct HistoryMarks<D, T> {
    items: std::collections::VecDeque<(D, u64, T)>,
}

impl<D, T> Default for HistoryMarks<D, T> {
    fn default() -> Self {
        Self {
            items: Default::default(),
        }
    }
}

impl<D: Copy + Eq, T> HistoryMarks<D, T> {
    /// Retrieve only the evidence associated with this document and version.
    pub fn at(&self, document: D, version: u64) -> Option<&T> {
        self.items
            .iter()
            .rev()
            .find_map(|(id, v, item)| (*id == document && *v == version).then_some(item))
    }

    /// Called for a real new edit, never for undo or redo. New history
    /// versions increase even on a fork. Discard unreachable evidence
    /// before charging a new entry against the bounded retention budget.
    pub fn record(&mut self, document: D, previous: u64, next: u64, item: T) {
        const LIMIT: usize = 32;
        if next <= previous {
            return;
        }
        self.items
            .retain(|(id, v, _)| *id != document || *v <= previous);
        if self.items.len() >= LIMIT {
            self.items.pop_front();
        }
        self.items.push_back((document, next, item));
    }

    /// End a position-bound gesture at one history entry without changing
    /// the document or the other entries reachable by Undo and Redo.
    pub fn discard(&mut self, document: D, version: u64) {
        self.items
            .retain(|(id, v, _)| (*id, *v) != (document, version));
    }

    /// Drop the marks of a closed or reloaded document.
    pub fn forget(&mut self, document: D) {
        self.items.retain(|(id, _, _)| *id != document);
    }

    /// End a view-local gesture, including any transient undo evidence.
    pub fn clear(&mut self) {
        self.items.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_track_undo_identity_across_forks_omissions_and_document_boundaries() {
        let mut marks = HistoryMarks::default();
        marks.record('a', 0, 1, "pending");
        marks.record('a', 1, 3, "confirmed");
        marks.record('b', 1, 3, "other");
        for n in 4..70 {
            marks.record('a', 1, n, "branch");
        }
        assert_eq!(marks.at('a', 1), Some(&"pending"));
        assert_eq!(marks.at('a', 3), None);
        assert_eq!(marks.at('a', 68), None);
        assert_eq!(marks.at('a', 69), Some(&"branch"));
        assert_eq!(marks.at('b', 3), Some(&"other"));
        marks.forget('a');
        assert_eq!(marks.at('a', 1), None);
        assert_eq!(marks.at('b', 3), Some(&"other"));
        marks.clear();
        assert!(marks.at('b', 3).is_none());
    }

    #[test]
    fn navigation_compares_character_positions_in_one_revision() {
        let text = Rope::from_str("首😀\r\n次");
        let start = EditPoint {
            document: 1,
            revision: 6,
            history: 3,
            selection: Selection::point(2),
            virtual_tail: false,
        };
        let moved = |new| start.change_to(&new, &text);
        assert_eq!(moved(start), Change::Unchanged);
        assert_eq!(
            moved(EditPoint {
                selection: Selection::new(2, 0),
                ..start
            }),
            Change::Selection
        );
        assert_eq!(
            moved(EditPoint {
                selection: Selection::point(4),
                ..start
            }),
            Change::LeaveLine
        );
        assert_eq!(
            moved(EditPoint {
                virtual_tail: true,
                ..start
            }),
            Change::LeaveLine
        );
        assert_eq!(
            moved(EditPoint {
                history: 2,
                revision: 7,
                ..start
            }),
            Change::Content
        );
        assert_eq!(
            moved(EditPoint {
                revision: 8,
                ..start
            }),
            Change::Content
        );
        assert_eq!(
            moved(EditPoint {
                document: 2,
                ..start
            }),
            Change::SwitchDocument
        );
    }
}
