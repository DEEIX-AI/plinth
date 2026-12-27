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

#[cfg(test)]
mod tests {
    use super::*;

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
