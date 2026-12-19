//! Top-bar back/forward navigation wired to the shared [`crate::app::editor::navigation::Navigation`] stack.

use super::*;

impl App {
    pub(crate) fn can_step_workspace_path(&self, forward: bool) -> bool {
        self.jumps.navigation.can_go(forward)
    }

    pub(in crate::app) fn step_workspace_path(&mut self, forward: bool) {
        self.navigate(forward);
        self.request_redraw();
    }
}
