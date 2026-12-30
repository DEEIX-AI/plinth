//! 笔记遍历与完整性。策略排除的路径不计入错误，缺失的内容不能证明没有引用。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use plinth_backend::fs::{self, Kind};
use plinth_i18n::t;

use super::note_io::NoteReadError;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Reason {
    TooLarge,
    Cloud,
    Decode,
    Read,
    Permission,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ScanReport {
    pub(crate) ignored: usize,
    pub(crate) truncated_at: Option<usize>,
    omissions: BTreeMap<PathBuf, Reason>,
}

impl ScanReport {
    pub(crate) fn complete(&self) -> bool {
        self.truncated_at.is_none() && self.omissions.is_empty()
    }

    pub(super) fn omitted_under(&self, path: &Path) -> bool {
        self.omissions.keys().any(|item| item.starts_with(path))
    }

    pub(crate) fn forget(&mut self, path: &Path) {
        self.omissions.retain(|item, _| !item.starts_with(path));
    }

    pub(crate) fn record(&mut self, path: &Path, error: NoteReadError) {
        let reason = match error {
            NoteReadError::TooLarge => Reason::TooLarge,
            NoteReadError::CloudPlaceholder => Reason::Cloud,
            NoteReadError::Binary | NoteReadError::Lossy => Reason::Decode,
            NoteReadError::Io(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
                Reason::Permission
            }
            NoteReadError::Io(_) | NoteReadError::NotFile => Reason::Read,
        };
        self.omissions.insert(path.to_path_buf(), reason);
    }

    pub(crate) fn warning(&self, title: &str) -> Option<String> {
        (!self.complete()).then(|| format!("{title}\n{}", self.details()))
    }

    pub(crate) fn details(&self) -> String {
        let mut lines = Vec::new();
        if let Some(limit) = self.truncated_at {
            lines.push(t!("workspace-scan-limit", limit = limit));
        }
        let mut groups = BTreeMap::new();
        for (path, reason) in &self.omissions {
            groups.entry(*reason).or_insert((0usize, path)).0 += 1;
        }
        for (reason, (count, path)) in groups {
            let path = path.display().to_string();
            lines.push(match reason {
                Reason::TooLarge => t!("workspace-scan-large", count = count, path = path),
                Reason::Cloud => t!("workspace-scan-cloud", count = count, path = path),
                Reason::Decode => t!("workspace-scan-decode", count = count, path = path),
                Reason::Permission => t!("workspace-scan-permission", count = count, path = path),
                Reason::Read => t!("workspace-scan-read", count = count, path = path),
            });
        }
        lines.join("\n")
    }
}

/// 反向链接和移动改写共用同一组笔记名消歧。能否读取或改写正文由各自的策略决定。
pub(in crate::app) fn visible_note_paths(root: &Path, report: &mut ScanReport) -> Vec<PathBuf> {
    markdown_paths(
        root,
        None,
        &[],
        plinth_preview::markdown::is_markdown,
        report,
    )
}

/// 按路径顺序深度优先。只有见到第 N+1 个有效候选才报告截断，随即结束整棵树的遍历。
pub(crate) fn markdown_paths(
    root: &Path,
    limit: Option<usize>,
    skip_dirs: &[&str],
    accepts: impl Fn(&Path) -> bool,
    report: &mut ScanReport,
) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let mut stack = vec![(root.to_path_buf(), Kind::Dir)];
    while let Some((path, kind)) = stack.pop() {
        if kind == Kind::File {
            if Some(paths.len()) == limit {
                report.truncated_at = limit;
                break;
            }
            paths.push(path);
            continue;
        }
        let entries = match fs::read_dir(&path) {
            Ok(entries) => entries,
            Err(error) => {
                report.record(&path, NoteReadError::Io(error));
                continue;
            }
        };
        let start = stack.len();
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    report.record(&path, NoteReadError::Io(error));
                    continue;
                }
            };
            let name = entry.name.to_string_lossy();
            if name.starts_with('.')
                || entry.kind == Kind::Symlink
                || (entry.kind == Kind::Dir && skip_dirs.contains(&name.as_ref()))
            {
                report.ignored += 1;
                continue;
            }
            let child = entry.path();
            if entry.kind == Kind::Dir || (entry.kind == Kind::File && accepts(&child)) {
                stack.push((child, entry.kind));
            }
        }
        stack[start..].sort_unstable_by(|a, b| b.0.cmp(&a.0));
    }
    paths
}

#[test]
fn scan_issues_distinguish_ignored_entries_and_unavailable_notes() {
    let mut report = ScanReport {
        ignored: 2,
        ..ScanReport::default()
    };
    assert!(report.complete());
    for (file, error) in [
        ("cloud.md", NoteReadError::CloudPlaceholder),
        ("big.md", NoteReadError::TooLarge),
        ("decode.md", NoteReadError::Lossy),
        (
            "missing.md",
            NoteReadError::Io(std::io::ErrorKind::NotFound.into()),
        ),
    ] {
        report.record(Path::new(file), error);
    }
    let warning = report.warning("scan").unwrap();
    for file in ["cloud.md", "big.md", "decode.md", "missing.md"] {
        assert!(warning.contains(file), "{warning}");
        report.forget(Path::new(file));
    }
    assert!(report.complete());
}
