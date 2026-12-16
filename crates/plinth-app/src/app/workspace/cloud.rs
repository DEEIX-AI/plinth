//! iCloud status for the visible file tree. File metadata is read on a worker.

use std::collections::HashMap;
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
    Uploading,
    Failed,
}

impl CloudStatus {
    pub(crate) fn transferring(self) -> bool {
        matches!(self, Self::Downloading | Self::Uploading)
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::OnlineOnly => t!("workspace-icloud-online-only"),
            Self::Downloading => t!("workspace-icloud-downloading"),
            Self::Uploading => t!("workspace-icloud-uploading"),
            Self::Failed => t!("workspace-icloud-error"),
        }
    }
}

#[derive(Default)]
pub(crate) struct CloudRows {
    statuses: HashMap<PathBuf, CloudStatus>,
    next_badge_frame: Option<Instant>,
    #[cfg(target_os = "macos")]
    probe: Probe,
}

impl App {
    fn cloud_rows_active(&self) -> bool {
        self.window.focused
            && !self.unseen()
            && self.sidebar_open()
            && self.panels.sidebar.view == crate::layout::SidebarView::Files
            && self.notebook_sidebar()
    }

    /// 传输可能持续数分钟。只刷新可见的进度环，失焦暂停轮询时也暂停动画。
    pub(in crate::app) fn cloud_badge_tick(&mut self, now: Instant) -> Option<Instant> {
        const INTERVAL: Duration = Duration::from_millis(50);
        let transferring = |(badge, status): &(Rect, CloudStatus)| {
            badge.w > 0.0 && badge.h > 0.0 && status.transferring()
        };
        if !self.hits.cloud_badges.iter().any(transferring)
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
            for i in 0..self.hits.cloud_badges.len() {
                let badge = self.hits.cloud_badges[i];
                if transferring(&badge) {
                    self.request_damage_redraw(badge.0);
                }
            }
        }
        Some(now + INTERVAL)
    }

    pub(crate) fn cloud_status(&self, path: &Path) -> Option<CloudStatus> {
        let status = *self.panels.tree.cloud.statuses.get(path)?;
        if status == CloudStatus::OnlineOnly
            && self
                .editor
                .active()
                .is_some_and(|doc| doc.path.as_deref() == Some(path) && doc.is_pending())
        {
            return Some(CloudStatus::Downloading);
        }
        Some(status)
    }
}

#[cfg(target_os = "macos")]
mod polling;
#[cfg(target_os = "macos")]
use polling::Probe;

#[cfg(not(target_os = "macos"))]
impl App {
    pub(in crate::app) fn cloud_rows_tick(&mut self, _: Instant) -> Option<Instant> {
        None
    }
}
