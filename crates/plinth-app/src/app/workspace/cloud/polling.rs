//! Sample the visible files on changes. The only timed recheck is for one reported upload error.
use std::sync::{Arc, mpsc};

use super::*;

const RECHECK: Duration = Duration::from_secs(60);
const MIN_INTERVAL: Duration = Duration::from_millis(200);

struct UploadIssue {
    path: PathBuf,
    check_at: Instant,
    confirmed: bool,
}

#[derive(Default)]
struct Sample {
    cloud: bool,
    placeholders: Option<HashSet<PathBuf>>,
    upload_error: Option<PathBuf>,
}

impl Sample {
    fn read(
        paths: Option<&[PathBuf]>,
        previous: Option<&Path>,
        inspect: impl Fn(&Path) -> crate::macos::ICloudFile,
    ) -> Self {
        let mut sample = Self {
            cloud: true,
            placeholders: paths.map(|_| HashSet::new()),
            upload_error: None,
        };
        // Check the same file first, even if it scrolled away. A timed check reads only this path.
        for path in previous.into_iter().chain(
            paths
                .unwrap_or_default()
                .iter()
                .map(PathBuf::as_path)
                .filter(|&path| Some(path) != previous),
        ) {
            let file = inspect(path);
            if file.online_only
                && let Some(placeholders) = &mut sample.placeholders
            {
                placeholders.insert(path.to_owned());
            }
            if file.upload_error && sample.upload_error.is_none() {
                sample.upload_error = Some(path.to_owned());
            }
        }
        sample
    }
}

#[derive(Default)]
pub(super) struct Probe {
    root: PathBuf,
    cloud: Option<bool>,
    paths: Option<Arc<[PathBuf]>>,
    running: Option<mpsc::Receiver<Sample>>,
    earliest: Option<Instant>,
    issue: Option<UploadIssue>,
}

impl Probe {
    fn warning(&self) -> Option<&Path> {
        self.issue
            .as_ref()
            .filter(|issue| issue.confirmed)
            .map(|issue| issue.path.as_path())
    }

    fn observe_upload(&mut self, path: Option<PathBuf>, now: Instant) {
        if let Some(issue) = &mut self.issue
            && path.as_ref() == Some(&issue.path)
        {
            if now >= issue.check_at {
                issue.confirmed = true;
                issue.check_at = now + RECHECK;
            }
            return;
        }
        self.issue = path.map(|path| UploadIssue {
            path,
            check_at: now + RECHECK,
            confirmed: false,
        });
    }
}

impl CloudRows {
    /// A watch event or a completed read can change availability without changing any row names.
    pub(in crate::app) fn invalidate(&mut self, changed: Option<&[PathBuf]>) {
        let probe = &mut self.probe;
        if probe.cloud != Some(false)
            && let Some(paths) = &probe.paths
            && changed.is_none_or(|changes| {
                changes.iter().any(|path| {
                    paths.contains(path) || probe.issue.as_ref().is_some_and(|i| i.path == *path)
                })
            })
        {
            probe.paths = None;
        }
    }
}

impl App {
    pub(crate) fn cloud_upload_issue(&self) -> Option<&Path> {
        let probe = &self.panels.tree.cloud.probe;
        if self.editor.root()? != probe.root {
            return None;
        }
        let path = probe.warning()?;
        self.editor.workspace.as_ref()?.folder_of(path)?;
        Some(path)
    }

    fn visible_cloud_files(&self) -> impl Iterator<Item = &PathBuf> {
        let height = self.tree_row_height();
        let first = (self.panels.tree.scroll / height).floor() as usize;
        let count = (self.layout.tree.h / height).ceil() as usize + 2;
        self.editor
            .workspace
            .as_ref()
            .map_or(&[][..], |ws| ws.rows())
            .iter()
            .skip(first)
            .take(count)
            .filter(|entry| entry.kind == plinth_editor::EntryKind::File && !entry.symlink)
            .map(|entry| &entry.path)
    }

    fn cloud_view_current(&self) -> bool {
        self.panels
            .tree
            .cloud
            .probe
            .paths
            .as_ref()
            .is_some_and(|paths| {
                self.visible_cloud_files()
                    .map(|p| p.as_os_str())
                    .eq(paths.iter().map(|p| p.as_os_str()))
            })
    }

    pub(in crate::app) fn cloud_rows_tick(&mut self, now: Instant) -> Option<Instant> {
        if !self.cloud_rows_active() {
            self.panels.tree.cloud.probe.paths = None;
            return None;
        }
        let ws = self.editor.workspace.as_ref()?;
        let root = &ws.root;
        if self.panels.tree.cloud.probe.root != *root {
            // Dropping the receiver keeps a late reply from a previous workspace out of this one.
            self.panels.tree.cloud = CloudRows::default();
            self.panels.tree.cloud.probe.root = root.to_owned();
        }
        let probe = &mut self.panels.tree.cloud.probe;
        if probe
            .issue
            .as_ref()
            .is_some_and(|i| ws.folder_of(&i.path).is_none())
        {
            probe.issue = None;
            probe.paths = None;
        }
        if probe.running.is_some() || probe.cloud == Some(false) {
            return None;
        }
        let refresh = !self.cloud_view_current();
        let probe = &self.panels.tree.cloud.probe;
        if !refresh {
            let due = probe.issue.as_ref()?.check_at;
            if now < due {
                return Some(due);
            }
        }
        // Coalesce rapid scrolling. Do not schedule a wake for a stationary, healthy tree.
        if let Some(due) = probe.earliest.filter(|due| now < *due) {
            return Some(due);
        }
        let paths: Option<Arc<[PathBuf]>> =
            refresh.then(|| self.visible_cloud_files().cloned().collect());
        let probe = &mut self.panels.tree.cloud.probe;
        if refresh {
            probe.paths.clone_from(&paths);
        }
        let root = root.to_owned();
        let cloud = probe.cloud;
        let previous = probe.issue.as_ref().map(|issue| issue.path.clone());
        let (sender, receiver) = mpsc::channel();
        probe.running = Some(receiver);
        probe.earliest = Some(now + MIN_INTERVAL);
        self.spawn_blocking_then(BackgroundJob::CloudRows, move || {
            let cloud = cloud.unwrap_or_else(|| {
                crate::system::is_icloud_folder(&root) || crate::macos::is_icloud_item(&root)
            });
            let sample = if cloud {
                Sample::read(
                    paths.as_deref(),
                    previous.as_deref(),
                    crate::macos::icloud_file_status,
                )
            } else {
                Sample::default()
            };
            let _ = sender.send(sample);
        });
        None
    }

    pub(in crate::app) fn poll_cloud_rows(&mut self) {
        let probe = &mut self.panels.tree.cloud.probe;
        let Some(sample) = probe.running.as_ref().and_then(|rx| rx.try_recv().ok()) else {
            return;
        };
        probe.running = None;
        if self.editor.root() != Some(&probe.root)
            || !self.cloud_rows_active()
            || !self.cloud_view_current()
        {
            self.panels.tree.cloud.probe.paths = None;
            return;
        }
        let rows = &mut self.panels.tree.cloud;
        let probe = &mut rows.probe;
        probe.cloud = Some(sample.cloud);
        if !sample.cloud {
            probe.paths = None;
            return;
        }
        let warning = probe.warning().is_some();
        probe.observe_upload(sample.upload_error, Instant::now());
        let mut changed = warning != probe.warning().is_some();
        if let Some(placeholders) = sample.placeholders {
            if rows.placeholders != placeholders {
                rows.placeholders = placeholders;
                changed = true;
            }
        } else if probe.issue.is_none() {
            // The one tracked file recovered. Refresh once to pick up any other visible issue.
            probe.paths = None;
        }
        if changed {
            self.request_redraw();
        }
    }
}

#[cfg(test)]
mod tests;
