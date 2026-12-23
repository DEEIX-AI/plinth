//! Top-bar back/forward navigation wired to the shared [`crate::app::editor::navigation::Navigation`] stack.

use super::*;

impl App {
    pub(crate) fn can_step_workspace_path(&self, step: crate::app::HistoryStep) -> bool {
        self.jumps.navigation.can_step(step)
    }

    pub(in crate::app) fn step_workspace_path(&mut self, step: crate::app::HistoryStep) {
        self.navigate(step.is_forward());
        self.request_redraw();
    }
}
