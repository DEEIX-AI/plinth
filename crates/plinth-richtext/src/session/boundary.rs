//! Remember who inserted a separator. Never infer its ownership from a
//! similar-looking line, a cursor drawn last frame, or a revision number.

use super::{CharOffset, CharRange, EditPlan, EditTransient, LiveState, ParagraphRetraction};
use crate::lifecycle::EditPoint;
use plinth_core::History;

/// Range of a system-generated separator in the *committed* character space.
/// The original text and both selections stay in the document's undo unit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GeneratedBoundary {
    /// The first Backspace can retract the whole empty paragraph.
    Paragraph(CharRange),
    /// Shift+Tab can also drop the separator that prevented a Setext heading.
    Child(CharRange),
}

impl<D: Copy + Eq> LiveState<D> {
    /// Call once after a successful write. Other hosts can keep using
    /// `remember_empty` and `remember_nested_empty` without undo support.
    pub fn record_boundary(
        &mut self,
        previous: u64,
        point: EditPoint<D>,
        history: &History,
        boundary: GeneratedBoundary,
    ) {
        if previous < point.history && self.activate_boundary(point, history, &boundary) {
            self.boundaries
                .record(point.document, previous, point.history, boundary);
        }
    }

    /// Only a real history traversal can open a gesture from an earlier
    /// revision. A new branch with identical text has a different version.
    pub fn restore_boundary(&mut self, point: EditPoint<D>, history: &History) {
        if let Some(boundary) = self.boundaries.at(point.document, point.history).cloned() {
            self.activate_boundary(point, history, &boundary);
        }
    }

    /// A genuine caret move or selection change ends the immediate shortcut,
    /// even if the user later returns to exactly the same source offset.
    pub fn leave_boundary(&mut self, point: EditPoint<D>) {
        self.boundaries.discard(point.document, point.history);
        if matches!(
            self.transient,
            EditTransient::EmptyParagraph {document,revision,..} | EditTransient::NestedEmpty {document,revision,..}
                if (document,revision) == (point.document, point.revision)
        ) {
            self.transient = EditTransient::None;
        }
    }

    fn activate_boundary(
        &mut self,
        point: EditPoint<D>,
        history: &History,
        boundary: &GeneratedBoundary,
    ) -> bool {
        let Some(tx) = history.current_transaction() else {
            return false;
        };
        let [change] = tx.changes.as_slice() else {
            return false;
        };
        let (GeneratedBoundary::Paragraph(range) | GeneratedBoundary::Child(range)) = boundary;
        let prefix = |c: char| c.is_whitespace() || c == '>';
        if history.version() != point.history
            || point.virtual_tail
            || !point.selection.is_empty()
            || tx.after != point.selection
            || !tx.before.is_empty()
            || !tx.extra_before.is_empty()
            || !tx.extra_after.is_empty()
            || change.start != range.start.0
            || !change.inserted.contains('\n')
            || !change.inserted.chars().all(prefix)
            || range.is_empty()
            || change.inserted.chars().count() != CharOffset::raw_range(range).len()
        {
            return false;
        }
        match boundary {
            GeneratedBoundary::Paragraph(_) if change.removed.is_empty() => {
                self.remember_empty(
                    point.document,
                    point.revision,
                    ParagraphRetraction {
                        inserted: range.clone(),
                        restore: tx.before,
                    },
                    tx.after.head,
                );
            }
            GeneratedBoundary::Child(_)
                if !change.removed.contains(['\n', '\r']) && change.removed.chars().all(prefix) =>
            {
                self.remember_nested_empty(
                    point.document,
                    point.revision,
                    tx.after,
                    Box::new(EditPlan {
                        replace: CharOffset::raw_range(range),
                        insert: change.removed.clone(),
                        selection: tx.before,
                        paste: false,
                        slide: false,
                    }),
                );
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plinth_core::{Change, EditKind, Selection, Transaction};
    use ropey::Rope;

    type Point = EditPoint<u8>;

    fn insert(history: &mut History, text: &mut Rope, s: &str) -> Point {
        let at = text.len_chars();
        let selection = Selection::point(at + s.chars().count());
        let tx = Transaction::new(
            vec![Change {
                start: at,
                removed: String::new(),
                inserted: s.into(),
            }],
            Selection::point(at),
            selection,
            EditKind::Other,
        );
        tx.apply(text);
        history.push(tx);
        Point {
            document: 1,
            history: history.version(),
            revision: history.version() + 10,
            selection,
            virtual_tail: false,
        }
    }

    fn active(live: &LiveState<u8>, point: Point) -> bool {
        live.matching_empty_paragraph(point.document, point.revision, point.selection, false)
            .is_some()
    }

    #[test]
    fn boundary_lifetime_stops_at_navigation_removal_or_history_eviction() {
        let mut h = History::default();
        let mut text = Rope::new();
        let mut live = LiveState::default();
        for _ in 0..33 {
            let pos = text.len_chars();
            let previous = h.version();
            let p = insert(&mut h, &mut text, "\n\n");
            live.record_boundary(
                previous,
                p,
                &h,
                GeneratedBoundary::Paragraph(CharOffset::range(pos..pos + 2)),
            );
            assert!(active(&live, p));
        }
        for i in 1..=32 {
            let restored = h.undo(&mut text).unwrap();
            let p = Point {
                document: 1,
                history: h.version(),
                revision: 100 + i,
                selection: restored.selection,
                virtual_tail: false,
            };
            live.restore_boundary(p, &h);
            assert_eq!(active(&live, p), i < 32);
        }
        for i in 1..=2 {
            let restored = h.redo(&mut text).unwrap();
            let p = Point {
                document: 1,
                history: h.version(),
                revision: 200 + i,
                selection: restored.selection,
                virtual_tail: false,
            };
            live.restore_boundary(p, &h);
            assert!(active(&live, p));
            live.forget_doc(2);
            assert!(active(&live, p));
            if i == 1 {
                live.leave_boundary(p);
            } else {
                live.forget_doc(1);
            }
            assert!(!active(&live, p));
            live.restore_boundary(p, &h);
            assert!(!active(&live, p));
        }
    }

    #[test]
    fn boundary_requires_a_single_matching_generation_step() {
        let mut live = LiveState::default();
        for text in ["\n\n", "\n甲", "\n>"] {
            let mut h = History::default();
            let mut source = Rope::new();
            let p = insert(&mut h, &mut source, text);
            let bound = GeneratedBoundary::Paragraph(CharOffset::range(0..2));
            for bad in [
                Point { history: 0, ..p },
                Point {
                    virtual_tail: true,
                    ..p
                },
                Point {
                    selection: Selection::point(1),
                    ..p
                },
            ] {
                live.record_boundary(0, bad, &h, bound.clone());
                assert!(!active(&live, bad));
            }
            live.record_boundary(
                0,
                p,
                &h,
                GeneratedBoundary::Paragraph(CharOffset::range(0..1)),
            );
            assert!(!active(&live, p));
            live.record_boundary(0, p, &h, bound);
            assert_eq!(active(&live, p), text != "\n甲");
            live.reset_doc();
            live.restore_boundary(p, &h);
            assert!(!active(&live, p));
        }
    }
}
