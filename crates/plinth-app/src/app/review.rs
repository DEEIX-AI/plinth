//! External review is independent of the Git index. The tree and the active
//! document share immutable scan tokens, including while a dialog is open.

#[cfg_attr(
    target_arch = "wasm32",
    allow(dead_code, reason = "desktop-only; unused on wasm32")
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    KeepHunk,
    RestoreHunk,
    ToggleInline,
    PrevHunk,
    NextHunk,
    Locate(usize),
    Collapse,
    ScopeAll,
    Fold(usize),
    Select(usize),
    Open(usize),
    Compare,
    Article,
    Head,
    External,
    Keep,
    Restore,
    KeepScope,
    RestoreScope,
    Reset,
}

/// A scroll may reuse article pixels only while the *same* capsule is
/// attached to the same piece of content, pinned, or absent on both frames.
#[cfg_attr(
    target_arch = "wasm32",
    allow(dead_code, reason = "desktop-only; unused on wasm32")
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) struct ReviewScroll {
    pub(in crate::app) active: Option<usize>,
    pub(in crate::app) anchor: Option<u32>,
    pub(in crate::app) pinned: bool,
}

#[cfg(not(target_arch = "wasm32"))]
#[path = "review/desktop.rs"]
mod imp;

#[cfg(target_arch = "wasm32")]
mod imp {
    use super::{Action, ReviewScroll};
    use crate::app::App;
    use plinth_editor::DocumentId;
    use plinth_render::Rect;
    use std::path::Path;

    #[derive(Clone, Debug)]
    pub struct Ticket;

    pub(crate) mod inline {
        use plinth_render::Rect;

        pub(crate) type Geometry = (Option<Rect>, Option<(f32, f32)>);

        #[derive(Default)]
        pub(crate) struct Card;
        pub(crate) struct Data;
        pub(crate) struct OverlayOutput;
        pub(crate) struct NavOutput;

        #[derive(Default)]
        pub(crate) struct Inline {
            pub geometry: Vec<Geometry>,
        }
    }

    #[derive(Default)]
    pub(crate) struct ReviewState {
        pub inline: inline::Inline,
        pub(in crate::app) held_review_key: Option<winit::keyboard::NamedKey>,
    }

    impl ReviewState {
        pub(in crate::app) fn clear_panel(&mut self) {}
        pub(in crate::app) fn hit(&self, _x: f32, _y: f32) -> Option<Option<Action>> {
            None
        }
        pub(in crate::app) fn wheel(&mut self, _at: (f32, f32), _dy: f32) -> bool {
            false
        }
        pub(in crate::app) fn place_sidebar(
            &mut self,
            _area: Rect,
            _active: Option<DocumentId>,
            _size: f32,
        ) -> f32 {
            0.0
        }
    }

    impl App {
        pub(crate) fn review_enabled_for(&self, _path: &Path) -> bool {
            false
        }
        pub(in crate::app) fn reset_review_for_root(&mut self, _root: Option<&Path>) {}
        pub(in crate::app) fn poll_review(&mut self) {}
        pub(in crate::app) fn press_review(&mut self, _action: Action) {}
        pub(in crate::app) fn place_review_bar(&mut self) {}
        pub(in crate::app) fn execute_decision(&mut self, _ticket: &Ticket) {}
        pub(in crate::app) fn attach_review_undo(&mut self, _index: usize) {}
        pub(in crate::app) fn leave_article_review(&mut self) -> bool {
            false
        }
        pub(in crate::app) fn select_review_band(&mut self, _x: f32, _y: f32) {}
        pub(in crate::app) fn review_shortcut(&mut self, _action: Action, _repeat: bool) -> bool {
            false
        }
        pub(crate) fn take_review_cards_build(
            &mut self,
            _key: plinth_richtext::layout::Key,
        ) -> Option<(plinth_richtext::layout::Key, inline::Data)> {
            None
        }
        pub(crate) fn finish_review_cards_build(
            &mut self,
            _key: plinth_richtext::layout::Key,
            _data: inline::Data,
            _cards: Vec<inline::Card>,
            _decorations: Vec<plinth_richtext::Decoration>,
        ) {
        }
        pub(crate) fn apply_review_overlay(&mut self, _out: Option<inline::OverlayOutput>) {}
        pub(crate) fn apply_review_nav(&mut self, _out: Option<inline::NavOutput>) {}
        pub(in crate::app) fn markdown_review_scroll(
            &self,
            _area: Rect,
            _origin_y: f32,
            _base: f32,
        ) -> Result<Option<ReviewScroll>, ()> {
            Ok(None)
        }
    }
}

pub use imp::*;
