//! A single document timeline. A preview belongs to the original editor tab,
//! never to whichever tab happens to be active when a worker finishes.

use plinth_render::Rect;

#[cfg_attr(
    target_arch = "wasm32",
    allow(dead_code, reason = "desktop-only; unused on wasm32")
)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Filter {
    #[default]
    All,
    Archives,
    Saves,
    Git,
}

#[cfg_attr(
    target_arch = "wasm32",
    allow(dead_code, reason = "desktop-only; unused on wasm32")
)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Scope {
    #[default]
    File,
    Workspace,
    Files(u64),
    Links(bool),
}

#[cfg_attr(
    target_arch = "wasm32",
    allow(dead_code, reason = "desktop-only; unused on wasm32")
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Toggle,
    Current,
    Switch,
    Filter(Filter),
    Search,
    Clear,
    Add,
    Row(usize),
    Anchor,
    Compare,
    Restore,
    OpenFile,
    Links(bool),
    More,
    Refresh,
}

#[cfg_attr(
    target_arch = "wasm32",
    allow(dead_code, reason = "desktop-only; unused on wasm32")
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Row {
    Version(usize),
    Group(usize, usize),
    Archive(usize),
    File(usize),
    Link(usize),
}

#[cfg_attr(
    target_arch = "wasm32",
    allow(dead_code, reason = "desktop-only; unused on wasm32")
)]
#[derive(Default)]
pub(crate) struct InspectorFrame {
    pub words: Option<usize>,
    pub hits: Vec<(Rect, Action)>,
    pub scroll: f32,
    pub max_scroll: f32,
}

#[cfg(not(target_arch = "wasm32"))]
#[path = "inspector/desktop.rs"]
mod imp;

#[cfg(target_arch = "wasm32")]
mod imp {
    use super::{Action, InspectorFrame};
    use crate::app::App;
    use plinth_editor::DocumentId;
    use plinth_render::Rect;
    use web_time::Instant;

    #[derive(Default)]
    pub(crate) struct Panel {
        pub open: bool,
        pub area: Rect,
        pub button: Rect,
        pub overlay: bool,
    }

    impl Panel {
        pub fn hit(&self, _x: f32, _y: f32) -> Option<Action> {
            None
        }
        pub fn wheel(&mut self, _at: (f32, f32), _dy: f32) -> bool {
            false
        }
    }

    #[derive(Default)]
    pub(crate) struct Inspector {
        pub panel: Panel,
    }

    impl App {
        pub(in crate::app) fn place_history_panel(&mut self) {}
        pub(in crate::app) fn sync_history_inspector_visibility(&mut self) {}
        pub(crate) fn clear_history_inspector_hits(&mut self) {}
        pub(in crate::app) fn refresh_inspector_links(&mut self) {}
        pub(in crate::app) fn press_history(&mut self, action: Action) {
            if matches!(action, Action::Toggle | Action::Refresh) {
                self.open_local_history();
            }
        }
        pub(in crate::app) fn history_saved(&mut self, _id: DocumentId) {}
        pub(in crate::app) fn history_tick(&mut self, _now: Instant) -> Option<Instant> {
            None
        }
        pub(in crate::app) fn finish_history_session(&mut self, _exit: bool) {}
        pub(in crate::app) fn poll_inspector(&mut self) {}
        pub(crate) fn apply_inspector_frame(&mut self, _out: InspectorFrame) {}
    }
}

pub(crate) use imp::*;
