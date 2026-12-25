//! iCloud status for the visible file tree. File metadata is read on a worker.

use std::collections::HashSet;
use web_time::{Duration, Instant};

use plinth_i18n::t;

use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(
    not(target_os = "macos"),
    allow(dead_code, reason = "iCloud statuses come from macOS")
)]
pub(crate) enum CloudStatus {
    OnlineOnly,
    Downloading,
}

impl CloudStatus {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::OnlineOnly => t!("workspace-icloud-online-only"),
            Self::Downloading => t!("workspace-icloud-downloading"),
        }
    }
}

#[derive(Default)]
pub(crate) struct CloudRows {
    placeholders: HashSet<PathBuf>,
    next_badge_frame: Option<Instant>,
    #[cfg(target_os = "macos")]
    probe: Probe,
}

impl App {
    fn cloud_rows_active(&self) -> bool {
        self.window.focused
            && !self.unseen()
            && (self.sidebar_open() || self.panels.sidebar.peek)
            && self.panels.sidebar.view == crate::layout::SidebarView::Files
            && self.notebook_sidebar()
            && self.editor.root().is_some()
            && !self.sidebar_flat_list()
    }

    /// 只在主动打开云端文件时刷新可见的进度环，窗口失焦时暂停。
    pub(in crate::app) fn cloud_badge_tick(&mut self, now: Instant) -> Option<Instant> {
        const INTERVAL: Duration = Duration::from_millis(50);
        let transferring = |&(badge, status): &(Rect, &CloudStatus)| {
            badge.w > 0.0 && badge.h > 0.0 && *status == CloudStatus::Downloading
        };
        if !self
            .hits
            .cloud_badges
            .entries()
            .any(|entry| transferring(&entry))
            || !self.cloud_rows_active()
            || !self.animations_on()
        {
            self.panels.tree.cloud.next_badge_frame = None;
            return None;
        }

        let due = self
            .panels
            .tree
            .cloud
            .next_badge_frame
            .get_or_insert(now + INTERVAL);
        if now < *due {
            return Some(*due);
        }
        *due = now + INTERVAL;
        // 其他动画已安排整帧时，不用局部重绘覆盖它。
        if !self.frame.dirty && !self.animating() {
            let rects: Vec<Rect> = self
                .hits
                .cloud_badges
                .entries()
                .filter(transferring)
                .map(|(badge, _)| badge)
                .collect();
            for badge in rects {
                self.request_damage_redraw(badge);
            }
        }
        Some(now + INTERVAL)
    }

    pub(crate) fn cloud_status(&self, path: &Path) -> Option<CloudStatus> {
        if !self.panels.tree.cloud.placeholders.contains(path) {
            return None;
        }
        if self.editor.active().is_some_and(|doc| {
            doc.path.as_deref() == Some(path)
                && doc.is_pending()
                && self.disk.loads.tickets.is_waiting(&doc.id)
        }) {
            return Some(CloudStatus::Downloading);
        }
        Some(CloudStatus::OnlineOnly)
    }
}

#[cfg(target_os = "macos")]
mod polling;
#[cfg(target_os = "macos")]
use polling::Probe;

#[cfg(not(target_os = "macos"))]
impl App {
    pub(crate) fn cloud_upload_issue(&self) -> Option<&Path> {
        None
    }

    pub(in crate::app) fn cloud_rows_tick(&mut self, _: Instant) -> Option<Instant> {
        None
    }
}
