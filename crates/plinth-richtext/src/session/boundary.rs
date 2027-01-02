//! Remember who inserted a separator. Never infer its ownership from a
//! similar-looking line, a cursor drawn last frame, or a revision number.

use super::{CharOffset, CharRange, EditPlan, EditTransient, LiveState, ParagraphRetraction};
use crate::commands::{KeyPlan, PROSE_TAB};
use crate::lifecycle::EditPoint;
use plinth_core::{History, Selection};

/// Range of a system-generated separator in the *committed* character space.
/// The original text and both selections stay in the document's undo unit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GeneratedBoundary {
    /// The first Backspace can retract the whole empty paragraph.
    Paragraph(CharRange),
    /// Shift+Tab can also drop the separator that prevented a Setext heading.
    Child(CharRange),
}

/// 只记产生这段空白的原始事务版本。勾选不会复制撤销栈中的文字，
/// 也不能凭一个后来碰巧相同的选区重新取得撤回资格。
#[derive(Debug, Clone)]
pub(super) struct Recorded {
    origin: u64,
    // 只有属性单独改动时才累积偏移。生成事务和它的原始范围保持不变。
    shift: isize,
    boundary: GeneratedBoundary,
}

impl Recorded {
    fn range(&self) -> Option<CharRange> {
        let (GeneratedBoundary::Paragraph(range) | GeneratedBoundary::Child(range)) =
            &self.boundary;
        Some(
            CharOffset(range.start.0.checked_add_signed(self.shift)?)
                ..CharOffset(range.end.0.checked_add_signed(self.shift)?),
        )
    }

    fn carry(&mut self, tx: &plinth_core::Transaction) -> bool {
        use plinth_core::EditKind;
        let Some(range) = self.range() else {
            return false;
        };
        match tx.kind {
            EditKind::InPlace => {
                tx.before == tx.after
                    && !tx.changes.is_empty()
                    && tx.changes.iter().all(|change| {
                        !range.contains(&CharOffset(change.start))
                            && matches!(
                                (change.removed.as_str(), change.inserted.as_str()),
                                (" ", "x" | "X") | ("x" | "X", " ")
                            )
                    })
            }
            EditKind::Prefix => {
                let [change] = tx.changes.as_slice() else {
                    return false;
                };
                let old = change.removed.chars().count();
                if change.start.saturating_add(old) > range.start.0 {
                    return false;
                }
                let delta = change.inserted.chars().count() as isize - old as isize;
                let Some(shift) = self.shift.checked_add(delta) else {
                    return false;
                };
                self.shift = shift;
                true
            }
            EditKind::Other | EditKind::Typing => false,
        }
    }
}

impl<D: Copy + Eq> LiveState<D> {
    /// 只记录单光标 Tab 提交的整级缩进。原文中已有的全角空格仍可逐个删除。
    pub fn record_indent(&mut self, point: EditPoint<D>, history: &History) {
        let Some(tx) = history.applied_transaction(point.history) else {
            return;
        };
        if let [change] = tx.changes.as_slice()
            && change.removed.is_empty()
            && change.inserted == PROSE_TAB
            && tx.before == Selection::point(change.start)
            && tx.after == point.selection
            && tx.after.is_empty()
            && tx.after.head == change.start + PROSE_TAB.chars().count()
        {
            self.transient = EditTransient::ProseIndent {
                document: point.document,
                revision: point.revision,
                range: CharOffset::range(change.start..tx.after.head),
            };
        }
    }

    /// 光标离开或文档再次修改后，退格不再收回整级缩进。
    pub fn prose_indent_backspace(&self, point: EditPoint<D>) -> Option<KeyPlan> {
        let EditTransient::ProseIndent {
            document,
            revision,
            range,
        } = &self.transient
        else {
            return None;
        };
        (*document == point.document
            && *revision == point.revision
            && point.selection == Selection::point(range.end.0))
        .then(|| KeyPlan::erase(CharOffset::raw_range(range)))
    }

    /// Call once after a successful write. Other hosts can keep using
    /// `remember_empty` and `remember_nested_empty` without undo support.
    pub fn record_boundary(
        &mut self,
        previous: u64,
        point: EditPoint<D>,
        history: &History,
        boundary: GeneratedBoundary,
    ) {
        let record = Recorded {
            origin: point.history,
            shift: 0,
            boundary,
        };
        if previous < point.history && self.activate_boundary(point, history, &record) {
            self.boundaries
                .record(point.document, previous, point.history, record);
        }
    }

    /// Only a real history traversal can open a gesture from an earlier
    /// revision. A new branch with identical text has a different version.
    pub fn restore_boundary(&mut self, point: EditPoint<D>, history: &History) {
        if let Some(boundary) = self.boundaries.at(point.document, point.history).cloned() {
            self.activate_boundary(point, history, &boundary);
        }
    }

    /// 在别处勾选或编辑属性时，保留当前位置的空段或空子项。历史往返只读原记录。
    pub fn keep_boundary_in_place(
        &mut self,
        before: EditPoint<D>,
        now: EditPoint<D>,
        history: &History,
        new_edit: bool,
    ) {
        if before.document != now.document
            || before.virtual_tail
            || now.virtual_tail
            || before.revision == now.revision
            || !matches!(self.transient,
                EditTransient::EmptyParagraph { document, revision, .. }
                | EditTransient::NestedEmpty { document, revision, .. }
                if (document, revision) == (before.document, before.revision))
        {
            return;
        }
        let Some(mut record) = self.boundaries.at(before.document, before.history).cloned() else {
            return;
        };
        if !new_edit {
            if let Some(target) = self.boundaries.at(now.document, now.history)
                && target.origin == record.origin
            {
                let target = target.clone();
                self.activate_boundary(now, history, &target);
            }
            return;
        }
        let Some(tx) = history.direct_transaction_from(before.history) else {
            return;
        };
        if now.history <= before.history
            || tx.before != before.selection
            || tx.after != now.selection
            || !tx.extra_before.is_empty()
            || !tx.extra_after.is_empty()
            || !record.carry(tx)
        {
            return;
        }
        if self.activate_boundary(now, history, &record) {
            self.boundaries
                .record(now.document, before.history, now.history, record);
        }
    }

    /// A genuine caret move or selection change ends the immediate shortcut,
    /// even if the user later returns to exactly the same source offset.
    pub fn leave_boundary(&mut self, point: EditPoint<D>) {
        self.boundaries.discard(point.document, point.history);
        if matches!(
            self.transient,
            EditTransient::EmptyParagraph { document, revision, .. }
                | EditTransient::ProseIndent { document, revision, .. }
                | EditTransient::NestedEmpty { document, revision, .. }
                if (document, revision) == (point.document, point.revision)
        ) {
            self.transient = EditTransient::None;
        }
    }

    fn activate_boundary(
        &mut self,
        point: EditPoint<D>,
        history: &History,
        record: &Recorded,
    ) -> bool {
        let boundary = &record.boundary;
        let Some(tx) = history.applied_transaction(record.origin) else {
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
            || !tx.after.is_empty()
            || tx.after.head.checked_add_signed(record.shift) != Some(point.selection.head)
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
        let (Some(range), Some(restore)) = (
            record.range(),
            tx.before.head.checked_add_signed(record.shift),
        ) else {
            return false;
        };
        let restore = Selection::point(restore);
        match boundary {
            GeneratedBoundary::Paragraph(_) if change.removed.is_empty() => {
                self.remember_empty(
                    point.document,
                    point.revision,
                    ParagraphRetraction {
                        inserted: range,
                        restore,
                    },
                    point.selection.head,
                );
            }
            GeneratedBoundary::Child(_)
                if !change.removed.contains(['\n', '\r']) && change.removed.chars().all(prefix) =>
            {
                self.remember_nested_empty(
                    point.document,
                    point.revision,
                    point.selection,
                    Box::new(EditPlan {
                        replace: CharOffset::raw_range(&range),
                        insert: change.removed.clone(),
                        selection: restore,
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
    fn only_an_adjacent_checkbox_edit_outside_the_gap_can_preserve_it() {
        for (start, mark, kind, skipped, expect) in [
            (3, "x", EditKind::InPlace, false, true),
            (3, "X", EditKind::InPlace, false, true),
            (3, "x", EditKind::Other, false, false),
            (3, "?", EditKind::InPlace, false, false),
            (9, "x", EditKind::InPlace, false, false),
            (3, "x", EditKind::InPlace, true, false),
        ] {
            let mut h = History::default();
            let mut text = Rope::from_str("- [ ] 任务");
            let mut live = LiveState::default();
            let p = insert(&mut h, &mut text, "\n \n");
            live.record_boundary(
                0,
                p,
                &h,
                GeneratedBoundary::Paragraph(CharOffset::range(8..11)),
            );
            assert!(active(&live, p));
            let mut apply = |start, value: &str, kind| {
                let tx = Transaction::new(
                    vec![Change {
                        start,
                        removed: " ".into(),
                        inserted: value.into(),
                    }],
                    p.selection,
                    p.selection,
                    kind,
                );
                tx.apply(&mut text);
                h.push(tx);
            };
            if skipped {
                // 宿主错过了空段内的一笔普通改写。即使末笔是勾选也不能再认领。
                apply(9, "甲", EditKind::Other);
            }
            apply(start, mark, kind);
            let point = Point {
                history: h.version(),
                revision: p.revision + 1,
                ..p
            };
            live.keep_boundary_in_place(p, point, &h, true);
            assert_eq!(active(&live, point), expect, "{start} / {mark} / {skipped}");
            live.restore_boundary(point, &h);
            assert_eq!(active(&live, point), expect);
        }
    }

    #[test]
    fn a_prefix_must_not_intersect_the_generated_gap_or_steal_the_caret() {
        for (kind, at, caret, expected) in [
            (EditKind::Prefix, 0, 7, true),
            (EditKind::Other, 0, 7, false),
            (EditKind::Prefix, 3, 7, false),
            (EditKind::Prefix, 0, 6, false),
        ] {
            let mut history = History::default();
            let mut text = Rope::from_str("甲乙");
            let mut live = LiveState::default();
            let before = insert(&mut history, &mut text, "\n\n");
            live.record_boundary(
                0,
                before,
                &history,
                GeneratedBoundary::Paragraph(CharOffset::range(2..4)),
            );
            let selection = Selection::point(caret);
            let tx = Transaction::new(
                vec![Change {
                    start: at,
                    removed: String::new(),
                    inserted: "新值\n".into(),
                }],
                before.selection,
                selection,
                kind,
            );
            tx.apply(&mut text);
            history.push(tx);
            let after = Point {
                history: history.version(),
                revision: before.revision + 1,
                selection,
                ..before
            };
            live.keep_boundary_in_place(before, after, &history, true);
            assert_eq!(active(&live, after), expected);
            if expected {
                let gap = live
                    .matching_empty_paragraph(
                        after.document,
                        after.revision,
                        after.selection,
                        false,
                    )
                    .unwrap();
                assert_eq!(gap.inserted, CharOffset::range(5..7));
                assert_eq!(gap.restore, Selection::point(5));
            }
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
