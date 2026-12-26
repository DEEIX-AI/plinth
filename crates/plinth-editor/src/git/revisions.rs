//! Single file timeline. Local reconciliation does not launch Git. Only explicit
//! history queries consult the existing read-only log and object readers.

use super::{Cancel, Git, LogQuery, VersionContent, find_root, git_dir};
use plinth_config::review::{
    ExternalChange, INLINE_LIMIT, ReviewReport, ReviewStore, RevisionKind, TEXT_LIMIT,
};
use plinth_core::diff::{LineHunk, line_hunks};
use std::io;
use std::path::{Path, PathBuf};

pub(crate) fn head_path(workspace: &Path) -> Option<PathBuf> {
    let root = find_root(workspace)?;
    Some(git_dir(&root)?.join("HEAD"))
}

/// Fingerprint of symbolic HEAD or detached commit. Ordinary commits on the same
/// branch leave the symbolic reference untouched. Includes linked worktrees.
pub fn head_fingerprint(workspace: &Path) -> Option<String> {
    let path = head_path(workspace)?;
    let meta = plinth_backend::fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() || meta.len > 4096 {
        return None;
    }
    Some(plinth_config::sha256_hex(
        &plinth_backend::fs::read(path).ok()?,
    ))
}

pub(crate) fn common_dir(workspace: &Path) -> Option<PathBuf> {
    super::git_common_dir(&find_root(workspace)?)
}

/// A comparison must also expire after a commit on the *same* branch. Keep this
/// token separate from the symbolic HEAD used for review reset suggestions.
/// Resolve loose refs locally, using packed-refs metadata when a ref is packed.
pub fn comparison_head(workspace: &Path) -> Option<String> {
    let head = head_path(workspace)?;
    let read = |p: &Path| {
        let meta = plinth_backend::fs::symlink_metadata(p).ok()?;
        (meta.is_file() && meta.len <= 4096)
            .then(|| plinth_backend::fs::read_to_string(p).ok())
            .flatten()
    };
    let value = read(&head)?;
    let Some(name) = value.trim().strip_prefix("ref: ") else {
        return Some(value);
    };
    let reference = Path::new(name);
    if !reference.starts_with("refs")
        || !reference
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
    {
        return None;
    }
    let dir = common_dir(workspace)?;
    if let Some(oid) = read(&dir.join(reference)) {
        return Some(format!("{value}{oid}"));
    }
    let packed = plinth_backend::fs::symlink_metadata(dir.join("packed-refs")).ok();
    Some(format!("{value}{:?}", packed.map(|m| (m.len, m.modified))))
}

/// Perform a local cold or warm scan even when Git is not installed.
///
/// # Errors
/// Returns the underlying scan or index error.
pub fn reconcile(store: &ReviewStore) -> io::Result<ReviewReport> {
    store.reconcile(head_fingerprint(store.workspace()))
}

/// An immutable source in the file timeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// Shared SHA-256 object and reason for recording it.
    Local(RevisionKind, String),
    /// Verified on read from the legacy workspace history.
    Legacy(PathBuf, String),
    /// An explicit in-memory comparison point owned by an open tab.
    Temporary(std::sync::Arc<str>),
    /// A standalone local save. Read its bytes only when selected.
    Snapshot(PathBuf, plinth_backend::fs::Metadata),
    /// Repository root, full commit id and file path.
    Git(PathBuf, String, PathBuf),
}

/// One item on the time-ordered local and Git timeline.
#[derive(Debug, Clone)]
pub struct RevisionEntry {
    /// Unix milliseconds.
    pub timestamp_ms: u64,
    /// Object location.
    pub source: Source,
    /// Archive note or commit subject.
    pub note: Option<String>,
    /// Git author, if any.
    pub author: Option<String>,
}

/// Both missing sides and empty files are meaningful.
#[derive(Debug)]
pub struct FileDiff {
    /// Earlier UTF-8 text, absent when newly created.
    pub before: Option<String>,
    /// Later UTF-8 text, absent when deleted.
    pub after: Option<String>,
    /// No line hunks for whole-file comparisons.
    pub hunks: Vec<LineHunk>,
    /// Inline rendering is disabled above the budget.
    pub whole_file: bool,
}

impl FileDiff {
    /// Diff two text snapshots, enforcing the inline budget before allocating lines.
    pub fn between(before: Option<String>, after: Option<String>) -> Self {
        let old = before.as_deref().unwrap_or_default();
        let new = after.as_deref().unwrap_or_default();
        let whole_file = old.len().max(new.len()) > INLINE_LIMIT;
        let hunks = if whole_file {
            Vec::new()
        } else {
            line_hunks(old, new)
        };
        Self {
            before,
            after,
            hunks,
            whole_file,
        }
    }

    /// Default review comparison, independent of the Git index and HEAD.
    ///
    /// # Errors
    /// Missing/corrupt objects and metadata-only changes cannot be rendered as text.
    pub fn external(store: &ReviewStore, change: &ExternalChange) -> io::Result<Self> {
        if change.metadata_only {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let read = |hash: &String| store.text(hash);
        Ok(Self::between(
            change.before.as_ref().map(read).transpose()?,
            change.after.as_ref().map(read).transpose()?,
        ))
    }

    /// Locate the local Git executable and compare on a worker thread.
    ///
    /// # Errors
    /// Returns an error if Git or the selected revision is unavailable.
    pub fn local_head(file: &Path, current: Option<String>) -> Result<Self, String> {
        let shell = crate::shell::Shell::with_vars(std::env::vars_os().collect());
        let git = Git::find(&shell).map_err(|_| "Git unavailable")?;
        Self::head(&git, file, current, &Cancel::default())
    }

    /// Read-only cumulative comparison with HEAD. Does not advance a review baseline.
    ///
    /// # Errors
    /// Fails if Git cannot read the version or the blob is untrackable.
    pub fn head(
        git: &Git,
        file: &Path,
        current: Option<String>,
        cancel: &Cancel,
    ) -> Result<Self, String> {
        let root = file
            .parent()
            .and_then(find_root)
            .ok_or("outside repository")?;
        let old = git
            .head_content(&root, file, cancel)?
            .map(decode)
            .transpose()?;
        Ok(Self::between(old, current))
    }
}

fn decode(bytes: Vec<u8>) -> Result<String, String> {
    if bytes.len() > TEXT_LIMIT || bytes.contains(&0) {
        return Err("untracked content".into());
    }
    String::from_utf8(bytes).map_err(|e| e.to_string())
}

impl RevisionEntry {
    /// Check a standalone snapshot without importing or reading its contents.
    pub fn snapshot(timestamp_ms: u64, path: PathBuf) -> Option<Self> {
        let meta = plinth_backend::fs::symlink_metadata(&path).ok()?;
        if !meta.is_file() || meta.len > TEXT_LIMIT as u64 || meta.cloud_placeholder {
            return None;
        }
        Some(Self {
            timestamp_ms,
            source: Source::Snapshot(path, meta),
            note: None,
            author: None,
        })
    }

    /// Lazy preview. A missing file at a deletion commit is represented by None.
    ///
    /// # Errors
    /// Returns an error for missing objects, unavailable Git or non-text contents.
    pub fn preview<'a>(
        &self,
        store: impl Into<Option<&'a ReviewStore>>,
        git: Option<&Git>,
        cancel: &Cancel,
    ) -> Result<Option<String>, String> {
        match &self.source {
            Source::Local(_, hash) => store
                .into()
                .ok_or(plinth_i18n::t!("history-unavailable"))?
                .text(hash)
                .map(Some)
                .map_err(|e| e.to_string()),
            Source::Temporary(text) => Ok(Some(text.to_string())),
            Source::Snapshot(path, meta) => {
                if meta.len > TEXT_LIMIT as u64 {
                    return Err(plinth_i18n::t!("history-unavailable").to_owned());
                }
                let mut bytes = Vec::new();
                plinth_backend::fs::read_checked(path, *meta, &mut bytes)
                    .map_err(|e| e.to_string())?;
                decode(bytes).map(Some)
            }
            Source::Legacy(workspace, hash) => {
                let layout = plinth_config::WorkspaceLayout::new(workspace);
                plinth_config::WorkspaceHistory::read_blob(&layout, hash)
                    .map(Some)
                    .ok_or_else(|| plinth_i18n::t!("history-unavailable").to_owned())
            }
            Source::Git(root, oid, path) => {
                let git = git.ok_or("Git unavailable")?;
                match git
                    .contents_at(root, &[(oid, path)], TEXT_LIMIT as u64, cancel)?
                    .pop()
                {
                    Some(VersionContent::Absent) => Ok(None),
                    Some(VersionContent::Bytes(b)) => decode(b).map(Some),
                    _ => Err("untracked content".into()),
                }
            }
        }
    }
}

/// Local revisions plus the latest file commits. The local timeline remains usable
/// in an unborn repository or when the optional Git executable is unavailable.
///
/// # Errors
/// Returns errors for invalid local indexes or a failed Git query.
pub fn timeline(
    store: &ReviewStore,
    file: &Path,
    git: Option<&Git>,
    limit: usize,
    cancel: &Cancel,
) -> Result<Vec<RevisionEntry>, String> {
    timeline_for(store.workspace(), Some(store), file, git, limit, cancel)
}

/// Read a file's versions even if workspace tracking has never been enabled.
/// The optional store can belong to an ancestor of a separately opened file.
///
/// # Errors
/// Returns errors for invalid local indexes or a failed Git query.
pub fn timeline_for(
    workspace: &Path,
    store: Option<&ReviewStore>,
    file: &Path,
    git: Option<&Git>,
    limit: usize,
    cancel: &Cancel,
) -> Result<Vec<RevisionEntry>, String> {
    let mut items: Vec<_> = store
        .filter(|s| s.relative(file).is_some())
        .map(|s| s.revisions(file))
        .transpose()
        .map_err(|e| e.to_string())?
        .unwrap_or_default()
        .into_iter()
        .map(|r| RevisionEntry {
            timestamp_ms: r.timestamp_ms,
            source: Source::Local(r.kind, r.hash),
            note: r.note,
            author: None,
        })
        .collect();
    let layout = plinth_config::WorkspaceLayout::new(workspace);
    if let Some(rel) = layout.normalize_relative(file) {
        for event in plinth_config::WorkspaceHistory::file_events(&layout, &rel) {
            if let Some(hash) = event.after_blob {
                items.push(RevisionEntry {
                    timestamp_ms: event.ts,
                    source: Source::Legacy(workspace.to_owned(), hash),
                    note: None,
                    author: None,
                });
            }
        }
    }
    let file = workspace.join(file);
    if limit > 0
        && let Some(git) = git
        && let Some(root) = file.parent().and_then(find_root)
        && git.resolve_revision(&root, "HEAD", cancel).is_ok()
    {
        let query = LogQuery {
            path: Some(file.clone()),
            ..Default::default()
        };
        let mut log = git.log_stream_cancellable(&root, &query, cancel)?;
        let commits = log.next(limit)?;
        let mut name = file;
        for commit in commits {
            items.push(RevisionEntry {
                timestamp_ms: (commit.time.max(0) as u64).saturating_mul(1000),
                source: Source::Git(root.clone(), commit.oid.clone(), name.clone()),
                note: Some(commit.subject),
                author: Some(commit.author),
            });
            if let Some(parent) = commit.parents.first()
                && let Some(from) = git
                    .commit_files(&root, Some(parent), &commit.oid, cancel)?
                    .into_iter()
                    .find(|f| f.path == name)
                    .and_then(|f| f.from)
            {
                name = from;
            }
        }
    }
    items.sort_by_key(|i| std::cmp::Reverse(i.timestamp_ms));
    Ok(items)
}
