//! User actions enter here, after the visible hit has been resolved and
//! before the next layout. Session decisions must never depend on painting.
use super::{App, heading_draft::HeadingDraft, live_edit::QuoteGap, task_draft::TaskDraft};
use plinth_editor::DocumentId;
use plinth_richtext::lifecycle::{Change, EditPoint};

type Point = EditPoint<DocumentId>;

/// The open writing gesture belongs to this view. Undo identities can live
/// longer than the gesture, but may only be used in the originating document.
#[derive(Default)]
pub(in crate::app) struct Editing {
    pub(super) heading_draft: Option<HeadingDraft>,
    pub(super) task_draft: Option<TaskDraft>,
    pub(super) quote_gap: Option<QuoteGap>,
    pub(in crate::app) typed_rule: Option<(DocumentId, u64, usize)>,
    #[cfg(test)]
    pub(in crate::app) revisit: Option<super::rule_revisit::Revisit>,
}

impl Editing {
    pub(super) fn leave(&mut self) {
        self.heading_draft = None;
        self.task_draft = None;
        self.quote_gap = None;
        self.typed_rule = None;
        #[cfg(test)]
        if let Some(state) = &mut self.revisit {
            state.reset_view();
        }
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
        Some(Point {
            document: doc.id,
            revision: doc.revision,
            history: doc.history.version(),
            selection: doc.selection,
            virtual_tail: self.virtual_tail_active(),
        })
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
            }
            Change::Selection => {}
            Change::Unchanged | Change::Content | Change::SwitchDocument => return,
        }
        self.confirm_heading_if_left();
    }
}
