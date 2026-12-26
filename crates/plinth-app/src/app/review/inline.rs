//! One active, *visible* decision target shared by mouse, toolbar and keyboard.
use super::*;
use crate::app::Focus;
use plinth_core::diff::LineHunk;
use plinth_richtext::review::ReviewHunk;
use std::sync::mpsc;

pub(crate) struct Data {
    pub text: String,
    pub hunks: Vec<ReviewHunk>,
}

/// Widget text is laid out once per document/width/theme. It never gets a
/// document id, editable buffer, link hit boxes, or a place in the selection.
#[derive(Default)]
pub(crate) struct Card {
    pub runs: Vec<plinth_typeset::Item>,
    pub checks: Vec<(Rect, bool)>,
    pub marker_overhang: f32,
    pub background: Vec<(Rect, bool)>,
    pub words: Vec<(Rect, bool)>,
    pub dense_red: bool,
    pub dense_green: bool,
    pub height: f32,
}

/// Old widget and live row bounds in content coordinates, valid until reflow.
pub(crate) type Geometry = (Option<Rect>, Option<(f32, f32)>);

pub(crate) struct OverlayOutput {
    pub geometry: Option<Vec<Geometry>>,
    pub positions: Vec<f32>,
    pub hits: Vec<(Rect, Action)>,
    pub bands: Vec<(Rect, usize)>,
    pub active: Option<usize>,
    pub auto: bool,
    pub visible: Option<usize>,
    pub anchor: Option<Rect>,
    pub painted: (f32, Rect),
}

pub(crate) struct NavOutput {
    pub docked: Option<bool>,
    pub prepended_hits: Vec<(Rect, Action)>,
    pub appended_hits: Vec<(Rect, Action)>,
}

#[derive(Default)]
pub(crate) struct Inline {
    binding: Option<(DocumentId, u64, ExternalChange)>,
    loading: Option<mpsc::Receiver<io::Result<Data>>>,
    pub data: Option<Data>,
    pub layout: Option<plinth_richtext::layout::Key>,
    pub cards: Vec<Card>,
    pub hidden: bool,
    pub active: Option<usize>,
    pub visible: Option<usize>,
    pub anchor: Option<Rect>,
    pub hits: Vec<(Rect, Action)>,
    pub bands: Vec<(Rect, usize)>,
    pub positions: Vec<f32>,
    pub geometry: Vec<Geometry>,
    pub painted: Option<(f32, Rect)>,
    /// Some while this article supports inline review. Control widths must
    /// not decide whether to install decorations or reserve the shortcuts.
    pub nav: Option<Rect>,
    /// Set by the renderer from the measured column margin and labels.
    pub docked: bool,
    pub armed: bool,
    pub auto: bool,
}

// Align the buttons with the last line of the active band. Scroll damage
// and painting must agree on where they stick to the viewport.
pub(crate) const CAPSULE_HEIGHT: f32 = 24.0;
pub(crate) const CAPSULE_BOTTOM: f32 = CAPSULE_HEIGHT + 6.0;

impl Inline {
    pub(in crate::app) fn scroll_state(&self, area: Rect, origin: f32, base: f32) -> ReviewScroll {
        let anchor = self
            .active
            .filter(|_| self.armed)
            .and_then(|i| self.geometry.get(i))
            .and_then(|(widget, live)| {
                // The live row takes priority over the old card, as in draw().
                [*live, widget.map(|r| (r.y, r.bottom()))]
                    .into_iter()
                    .flatten()
                    .find(|&(a, b)| {
                        let visible = (origin + b).min(area.bottom()) - (origin + a).max(area.y);
                        visible >= 1.0 && visible >= base.min(b - a)
                    })
                    .map(|(_, b)| b)
            });
        if self.docked {
            // The toolbar stays outside the scrolled area. Only a visibility
            // transition changes the controls, never the band's position.
            return ReviewScroll {
                active: self.active,
                anchor: anchor.map(|_| 0),
                pinned: false,
            };
        }
        let pinned =
            anchor.is_some_and(|b| origin + b - CAPSULE_HEIGHT >= area.bottom() - CAPSULE_BOTTOM);
        ReviewScroll {
            active: self.active,
            // A last line shorter than the buttons can still be visible at
            // the top edge. Once clamped, its buttons no longer scroll with
            // the text. Compare their effective anchor in content space.
            anchor: anchor
                .filter(|_| !pinned)
                .map(|b| b.max(area.y + CAPSULE_HEIGHT - origin).to_bits()),
            pinned,
        }
    }

    pub(crate) fn clear_frame(&mut self) {
        self.visible = None;
        self.anchor = None;
        self.hits.clear();
        self.bands.clear();
        self.painted = None;
    }

    pub(crate) fn ready(&self) -> bool {
        self.data.as_ref().is_some_and(|d| !d.hunks.is_empty())
    }

    pub(crate) fn hit(&self, x: f32, y: f32) -> Option<Action> {
        self.hits
            .iter()
            .find(|(r, _)| r.contains(x, y))
            .map(|(_, a)| *a)
    }

    fn select(&mut self, index: usize) {
        self.active = Some(index);
        self.auto = false;
        self.armed = true;
        self.visible = None;
        self.anchor = None;
    }
}

impl App {
    fn inline_binding(&self) -> Option<(DocumentId, u64, &ExternalChange)> {
        let s = &self.history.changes;
        let doc = self.editor.active()?;
        if s.refreshing
            || s.bar.h <= 0.0
            || !self.markdown_live()
            || doc.is_dirty()
            || !doc.text_editable()
            || doc.is_pending()
            || doc.in_conflict()
            || doc.diff.is_some()
            || self.preview.markdown.session.doc_id != Some(doc.id)
            || self.saving(doc.id)
        {
            return None;
        }
        let c = s.current(doc)?;
        if c.whole_file
            || c.before.is_none()
            || c.protected
            || s.snapshot.endings_only.contains(&c.path)
            || c.after.is_none()
            || c.before == c.after
        {
            return None;
        }
        Some((doc.id, doc.revision, c))
    }

    pub(crate) fn inline_matches(&self) -> bool {
        self.inline_binding().is_some_and(|(id, rev, c)| {
            self.history
                .changes
                .inline
                .binding
                .as_ref()
                .is_some_and(|(d, v, token)| *d == id && *v == rev && token == c)
        })
    }

    /// Run diff on demand for the active document only. Switching tabs drops
    /// the receiver, so a late answer cannot install an old set of buttons.
    pub(crate) fn prepare_inline_review(&mut self) {
        if self.panes.drawing_background {
            return;
        }
        if self.inline_matches() {
            self.poll_inline();
            return;
        }
        let binding = self
            .inline_binding()
            .map(|(id, rev, c)| (id, rev, c.clone()));
        let previous = &self.history.changes.inline;
        // A scan, save, or a short detour to split view must not silently
        // re-arm the next hunk or undo the user's decision to hide the diff.
        if binding.is_none() {
            let state = &self.history.changes;
            if previous.binding.is_none()
                || self.editor.active().is_some_and(|doc| {
                    previous.binding.as_ref().is_some_and(|b| b.0 == doc.id)
                        && (state.refreshing || state.current(doc).is_some())
                })
            {
                return;
            }
        }
        let same = binding
            .as_ref()
            .is_some_and(|(id, _, _)| previous.binding.as_ref().is_some_and(|b| b.0 == *id));
        let hidden = previous.hidden && same;
        let armed = !same || previous.armed;
        self.history.changes.inline = Inline {
            nav: previous.nav,
            hidden,
            armed,
            auto: armed,
            ..Default::default()
        };
        let Some((id, rev, change)) = binding else {
            return;
        };
        let Some(store) = self.history.changes.snapshot.store.clone() else {
            return;
        };
        let (tx, rx) = mpsc::channel();
        let inline = &mut self.history.changes.inline;
        inline.binding = Some((id, rev, change.clone()));
        inline.loading = Some(rx);
        self.spawn_then(crate::app::BackgroundJob::ReviewReady, move || {
            let data = FileDiff::external(&store, &change).map(|diff| {
                let mut text = diff.after.unwrap_or_default();
                let hunks = ReviewHunk::project(
                    diff.before.as_deref().unwrap_or_default(),
                    &text,
                    &diff.hunks,
                );
                if text.starts_with('\u{feff}') {
                    text.remove(0);
                }
                Data { text, hunks }
            });
            let _ = tx.send(data);
        });
    }

    pub(super) fn poll_inline(&mut self) {
        if !self.inline_matches() {
            return;
        }
        let Some(rx) = self.history.changes.inline.loading.as_ref() else {
            return;
        };
        let result = match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err(io::ErrorKind::Interrupted.into()),
            Ok(result) => result,
        };
        self.history.changes.inline.loading = None;
        match result {
            Ok(data)
                if self.editor.active().and_then(|d| d.loaded_text())
                    == Some(data.text.as_str()) =>
            {
                self.history.changes.inline.data = Some(data);
                self.request_redraw();
            }
            Ok(_) => {}
            Err(e) => self.notify(
                NoticeKind::Warning,
                t!("workspace-review-error", error = e.to_string()),
            ),
        }
    }

    pub(in crate::app) fn leave_article_review(&mut self) -> bool {
        if self.history.changes.bar.h <= 0.
            || self.focus != Focus::Editor
            || !self.preedit_at(Focus::Editor).is_empty()
            || self.bars.find.open
            || !self.pointer.modifiers.is_empty()
        {
            return false;
        }
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let state = &mut self.history.changes;
        if state.preview.as_ref().is_some_and(|p| p.id == doc.id) {
            return false;
        }
        // Clear the selected file, but keep every outstanding change.
        state.scope = None;
        state.needs_scope = true;
        state.dismissed = Some(doc.id);
        state.update_scope();
        self.relayout();
        self.request_redraw();
        true
    }

    pub(in crate::app) fn select_review_band(&mut self, x: f32, y: f32) {
        if self.history.changes.inline.bands.is_empty()
            || self.overlays.alert.is_some()
            || self.overlays.picker.open
            || self.settings.open
            || self.overlays.context_menu.is_some()
        {
            return;
        }
        let s = &mut self.history.changes.inline;
        if s.hidden || matches!(s.hit(x, y), Some(Action::KeepHunk | Action::RestoreHunk)) {
            return;
        }
        if let Some(&(_, i)) = s.bands.iter().find(|(r, _)| r.contains(x, y))
            && (s.active != Some(i) || !s.armed)
        {
            s.select(i);
            self.request_redraw();
        }
    }

    pub(super) fn navigate_hunk(&mut self, action: Action) {
        if !self.inline_matches() {
            return;
        }
        let s = &mut self.history.changes.inline;
        if action == Action::ToggleInline {
            s.hidden = !s.hidden;
            s.layout = None;
            s.clear_frame();
            self.request_redraw();
            return;
        }
        let count = s.positions.len();
        if count == 0 || s.hidden {
            return;
        }
        let index = match action {
            Action::Locate(i) if i < count => i,
            Action::NextHunk => s.active.map_or(0, |i| (i + 1) % count),
            Action::PrevHunk => s.active.map_or(count - 1, |i| (i + count - 1) % count),
            _ => return,
        };
        s.select(index);
        let target = s.positions[index];
        self.focus = Focus::Editor;
        self.settle_glide_of(crate::app::ScrollTarget::Markdown);
        self.scroll_markdown_to(target - self.preview.markdown.area.h * 0.2);
    }

    pub(crate) fn visible_hunk(&self) -> Option<LineHunk> {
        let state = &self.history.changes;
        let s = &state.inline;
        let md = &self.preview.markdown;
        if !self.inline_matches()
            || !s.armed
            || s.hidden
            || md.motion.as_ref().is_some_and(|m| m.moving())
            || state.loading.is_some()
            || !self.preedit_at(Focus::Editor).is_empty()
            || self.overlays.picker.open
            || self.overlays.alert.is_some()
            || self.settings.open
            || s.painted != Some((md.scroll(), md.area))
            || md.area != self.layout.editor
            || s.active != s.visible
        {
            return None;
        }
        Some(s.data.as_ref()?.hunks.get(s.visible?)?.lines.clone())
    }

    pub(in crate::app) fn review_shortcut(&mut self, action: Action, repeat: bool) -> bool {
        // Reserve the chord while this article has a review bar, including
        // the brief interval before the background diff becomes available.
        if self.focus != Focus::Editor
            || self.history.changes.inline.nav.is_none()
            || !self.markdown_live()
        {
            return false;
        }
        // Consume key repeats and off-screen chords, including Backspace,
        // before they can fall through to a destructive editing action.
        if matches!(action, Action::PrevHunk | Action::NextHunk) {
            if !repeat
                && self.preedit_at(Focus::Editor).is_empty()
                && !self.overlays.picker.open
                && !self.history.changes.inline.hidden
            {
                self.navigate_hunk(action);
            }
        } else if !repeat && self.visible_hunk().is_some() {
            self.press_review(action);
        }
        true
    }

    pub(crate) fn take_review_cards_build(
        &mut self,
        key: plinth_richtext::layout::Key,
    ) -> Option<(plinth_richtext::layout::Key, Data)> {
        if self.panes.drawing_background {
            return None;
        }
        self.prepare_inline_review();
        let eligible = self.inline_matches();
        let state = &mut self.history.changes.inline;
        state.clear_frame();
        if !eligible || !state.ready() || state.hidden || state.nav.is_none() {
            if state.layout.take().is_some()
                || self
                    .preview
                    .markdown
                    .session
                    .decorations
                    .layer_len(plinth_richtext::DecorationLayer::Review)
                    > 0
            {
                self.preview
                    .markdown
                    .session
                    .decorations
                    .clear_layer(plinth_richtext::DecorationLayer::Review);
            }
            return None;
        }
        if state.layout == Some(key)
            && self
                .preview
                .markdown
                .session
                .decorations
                .layer_len(plinth_richtext::DecorationLayer::Review)
                > 0
        {
            return None;
        }
        state.data.take().map(|data| (key, data))
    }

    pub(crate) fn finish_review_cards_build(
        &mut self,
        key: plinth_richtext::layout::Key,
        data: Data,
        cards: Vec<Card>,
        decorations: Vec<plinth_richtext::Decoration>,
    ) {
        self.preview
            .markdown
            .session
            .decorations
            .replace_layer(plinth_richtext::DecorationLayer::Review, decorations);
        let state = &mut self.history.changes.inline;
        state.cards = cards;
        state.geometry.clear();
        state.layout = Some(key);
        state.data = Some(data);
    }

    pub(crate) fn apply_review_overlay(&mut self, out: Option<OverlayOutput>) {
        let Some(out) = out else { return };
        let s = &mut self.history.changes.inline;
        if let Some(geometry) = out.geometry {
            s.geometry = geometry;
        }
        s.positions = out.positions;
        s.hits.extend(out.hits);
        s.bands.extend(out.bands);
        s.active = out.active;
        s.auto = out.auto;
        s.visible = out.visible;
        s.anchor = out.anchor;
        s.painted = Some(out.painted);
    }

    pub(crate) fn apply_review_nav(&mut self, out: Option<NavOutput>) {
        let Some(out) = out else { return };
        let s = &mut self.history.changes.inline;
        if let Some(docked) = out.docked {
            s.docked = docked;
        }
        for hit in out.prepended_hits {
            s.hits.insert(0, hit);
        }
        s.hits.extend(out.appended_hits);
    }

    pub(in crate::app) fn markdown_review_scroll(
        &self,
        area: Rect,
        origin_y: f32,
        base: f32,
    ) -> Result<Option<ReviewScroll>, ()> {
        let s = &self.history.changes.inline;
        let shown = !s.hidden && s.nav.is_some() && s.ready() && self.inline_matches();
        if shown != s.layout.is_some() || (shown && (s.geometry.is_empty() || s.auto)) {
            return Err(());
        }
        Ok(shown.then(|| s.scroll_state(area, origin_y, base)))
    }
}
