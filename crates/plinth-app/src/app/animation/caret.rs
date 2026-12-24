//! 点击只改变插入光标的绘制位置，选区和输入法候选框始终使用真实落点。

use super::*;
use plinth_config::Motion;
use plinth_editor::panes::PaneId;

pub(crate) const DURATION: Duration = Duration::from_millis(130);

#[derive(Clone, Copy, PartialEq)]
pub(in crate::app) struct CaretContext {
    pane: PaneId,
    doc: DocumentId,
    revision: u64,
    live: bool,
    head: usize,
}

pub(in crate::app) struct CaretGlide {
    from: Rect,
    target: CaretContext,
    pub(in crate::app) clock: Clock,
}

impl App {
    fn caret_context(&self) -> Option<CaretContext> {
        let doc = self.editor.active()?;
        if !self.window.focused
            || self.focus != Focus::Editor
            || !self.ime.preedit.is_empty()
            || !doc.selection.is_empty()
            || doc.has_cursors()
        {
            return None;
        }
        Some(CaretContext {
            pane: self.editor.panes.focused,
            doc: doc.id,
            revision: doc.revision,
            live: self.markdown_live(),
            head: doc.selection.head,
        })
    }

    pub(in crate::app) fn caret_click_origin(&self) -> Option<(CaretContext, Rect)> {
        if !self.motion_on(Motion::CaretGlide) {
            return None;
        }
        Some((self.caret_context()?, self.drawn_caret(self.ime.cursor?)))
    }

    pub(in crate::app) fn start_caret_glide(&mut self, (before, from): (CaretContext, Rect)) {
        if !matches!(
            self.pointer.drag,
            Drag::Editor(EditorDrag::Select { by_word: false, .. })
                | Drag::Markdown(MarkdownDrag::Text)
        ) {
            return;
        }
        let Some(target) = self.caret_context() else {
            return;
        };
        if before.head == target.head
            || before.pane != target.pane
            || before.doc != target.doc
            || before.revision != target.revision
            || before.live != target.live
        {
            return;
        }
        self.motion.caret_glide = Some(CaretGlide {
            from,
            target,
            clock: Clock::new(DURATION),
        });
    }

    pub(crate) fn drawn_caret(&self, target: Rect) -> Rect {
        let Some(glide) = &self.motion.caret_glide else {
            return target;
        };
        let from = glide.from;
        if self.caret_context() != Some(glide.target)
            || (target.x - from.x).hypot(target.y - from.y) > 640.0
        {
            return target;
        }
        let t = glide.clock.progress();
        Rect::new(
            from.x + (target.x - from.x) * t,
            from.y + (target.y - from.y) * t,
            target.w,
            from.h + (target.h - from.h) * t,
        )
    }
}
