//! 单文档本地版本历史：保存时记录轻量快照，并在快速打开卡片中浏览与按撤销栈恢复。

use std::io;
use std::path::{Path, PathBuf};

use super::*;
use crate::app::input::palette::{matched, needle, rate};
use plinth_config::recovery::RecoveryCopy;
use plinth_editor::FileRevision;

/// 每个文档最多保留的本地历史快照数量。
pub(crate) const MAX_SNAPSHOTS: usize = 30;
/// 日常保存的快照上限。批量修改前的恢复副本另受编辑器文件上限约束。
pub(crate) const MAX_SNAPSHOT_BYTES: usize = 2 * 1024 * 1024;
const SNAPSHOT_EXT: &str = "snap";
const AUTO_SNAPSHOT_INTERVAL: web_time::Duration = web_time::Duration::from_secs(5 * 60);

/// 本地版本历史列表中的单条快照记录（按时间从新到旧排列）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HistorySnapshot {
    pub(crate) timestamp_ms: u64,
    pub(crate) size_bytes: u64,
    pub(crate) path: PathBuf,
    pub(crate) time_label: String,
    pub(crate) size_label: String,
    pub(crate) preview: String,
    /// 工作区 `history/` 来源的作者/模型展示标签（如「你」「claude-code · claude-sonnet-4-5」）。
    pub(crate) author_label: Option<String>,
    source: SnapshotSource,
}

// Opening a review object or workspace event must never read the live file
// in its place when the underlying history has been pruned or moved.
#[derive(Debug, Clone, PartialEq, Eq)]
enum SnapshotSource {
    Local {
        document: PathBuf,
        revision: FileRevision,
    },
    Workspace {
        root: PathBuf,
        hash: String,
    },
    #[cfg(not(target_arch = "wasm32"))]
    Review {
        store: plinth_config::review::ReviewStore,
        hash: String,
    },
}

/// 将 Unix 毫秒时间戳格式化为可读的本地时间字符串（`YYYY-MM-DD HH:MM:SS`）。
pub(crate) fn format_timestamp(timestamp_ms: u64) -> String {
    let secs = i64::try_from(timestamp_ms / 1000).unwrap_or(i64::MAX);
    crate::system::format_local_datetime_secs(secs)
}

pub(crate) fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn preview_snippet(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let first = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    let mut chars = first.chars();
    let snippet: String = chars.by_ref().take(72).collect();
    if chars.next().is_some() {
        format!("{snippet}…")
    } else {
        snippet
    }
}

#[derive(Default)]
struct HistoryFiles {
    snaps: Vec<(u64, PathBuf)>,
    originals: Vec<(u64, PathBuf)>,
}

fn collect_snap_files(dir: &Path) -> io::Result<HistoryFiles> {
    let mut files = HistoryFiles::default();
    for entry in plinth_backend::fs::read_dir(dir)? {
        let entry = entry?;
        if !entry.kind.is_file() {
            continue;
        }
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "original") {
            if let Some((ts, hash)) = path
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(|name| name.split_once('.'))
                && let Ok(ts) = ts.parse::<u64>()
                && hash.len() == 64
                && hash.bytes().all(|b| b.is_ascii_hexdigit())
            {
                files.originals.push((ts, path));
            }
            continue;
        }
        if path.extension().and_then(|s| s.to_str()) != Some(SNAPSHOT_EXT) {
            continue;
        }
        let Some(ts) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.parse::<u64>().ok())
        else {
            continue;
        };
        files.snaps.push((ts, path));
    }
    files.snaps.sort_by_key(|a| std::cmp::Reverse(a.0));
    Ok(files)
}

/// 若内容与最新快照不同且不超过 [`MAX_SNAPSHOT_BYTES`]，为 `doc_path` 写入一条新快照并裁剪旧记录。
pub(crate) fn record_snapshot(root: &Path, doc_path: &Path, content: &[u8], now_ms: u64) -> bool {
    content.len() <= MAX_SNAPSHOT_BYTES
        && ensure_snapshot(root, doc_path, content, now_ms).unwrap_or(false)
}

fn ensure_snapshot(root: &Path, doc_path: &Path, content: &[u8], now_ms: u64) -> io::Result<bool> {
    store_snapshot(root, doc_path, content, None, now_ms).map(|s| s.created)
}

/// 旧的 .snap 仍供历史面板直接读取。原始字节不同时，保留同时间戳的独立原件。
pub(super) struct Snapshot {
    created: bool,
    text: RecoveryCopy,
    original: Option<RecoveryCopy>,
}

impl Snapshot {
    pub(super) fn verify(&self) -> io::Result<()> {
        self.text.verify()?;
        if let Some(copy) = &self.original {
            copy.verify()?;
        }
        Ok(())
    }
}

pub(super) fn store_snapshot(
    root: &Path,
    doc_path: &Path,
    content: &[u8],
    original: Option<(&[u8], FileRevision)>,
    now_ms: u64,
) -> io::Result<Snapshot> {
    if content.len() as u64 > plinth_editor::LARGE_FILE {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    write_snapshot(root, doc_path, content, original, now_ms)
}

fn write_snapshot(
    root: &Path,
    doc_path: &Path,
    content: &[u8],
    original: Option<(&[u8], FileRevision)>,
    mut now_ms: u64,
) -> io::Result<Snapshot> {
    use plinth_backend::fs;
    let dir = plinth_config::local_history::snapshot_dir(root, doc_path);
    for parent in [root, &dir] {
        plinth_config::files::ensure_private_dir(parent)?;
        if !fs::symlink_metadata(parent)?.is_dir() {
            return Err(io::ErrorKind::NotADirectory.into());
        }
    }
    let files = collect_snap_files(&dir)?;
    let original_path =
        |ts: u64, revision: FileRevision| dir.join(format!("{ts}.{}.original", revision.hex()));
    if let Some((latest, path)) = files.snaps.first() {
        if let Ok(text) = RecoveryCopy::capture(root, path, content) {
            match original {
                None => {
                    return Ok(Snapshot {
                        created: false,
                        text,
                        original: None,
                    });
                }
                Some((bytes, revision)) => {
                    if let Ok(copy) =
                        RecoveryCopy::capture(root, &original_path(*latest, revision), bytes)
                    {
                        return Ok(Snapshot {
                            created: false,
                            text,
                            original: Some(copy),
                        });
                    }
                }
            }
        }
        now_ms = now_ms.max(latest.saturating_add(1));
    }
    let snap_path = loop {
        let path = dir.join(format!("{now_ms}.{SNAPSHOT_EXT}"));
        match plinth_config::local_history::create_snapshot(&path, content) {
            Ok(()) => break path,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && now_ms < u64::MAX => {
                now_ms += 1
            }
            Err(error) => return Err(error),
        }
    };
    let text = RecoveryCopy::capture(root, &snap_path, content)?;
    let original = if let Some((bytes, revision)) = original {
        let path = original_path(now_ms, revision);
        plinth_config::local_history::create_snapshot(&path, bytes)?;
        Some(RecoveryCopy::capture(root, &path, bytes)?)
    } else {
        None
    };
    // 仅在新副本完整后裁剪，保留同名的未知文件和已经改变的原件。
    for (ts, old_path) in files.snaps.into_iter().skip(MAX_SNAPSHOTS - 1) {
        if fs::remove_file(old_path).is_ok() {
            for (_, path) in files.originals.iter().filter(|(stamp, _)| *stamp == ts) {
                if let Ok(hash) = FileRevision::read(path, plinth_editor::LARGE_FILE)
                    && original_path(ts, hash) == *path
                {
                    let _ = fs::remove_file(path);
                }
            }
        }
    }
    Ok(Snapshot {
        created: true,
        text,
        original,
    })
}

pub(super) fn snapshot_time() -> u64 {
    web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Explicit restores may replace a streamed draft larger than the save checkpoint limit.
#[cfg(not(target_arch = "wasm32"))]
pub(in crate::app) fn protect_snapshot(
    root: &Path,
    workspace: Option<&Path>,
    doc_path: &Path,
    draft: &str,
) -> io::Result<()> {
    if draft.len() > plinth_config::MAX_HISTORY_BLOB_BYTES {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    if let Some(workspace) = workspace {
        plinth_config::local_history::validate_root(root, workspace)?;
    }
    write_snapshot(root, doc_path, draft.as_bytes(), None, snapshot_time())?.verify()
}

pub(in crate::app) fn snapshot_files(root: &Path, doc_path: &Path) -> Vec<(u64, PathBuf)> {
    let dir = plinth_config::local_history::snapshot_dir(root, doc_path);
    collect_snap_files(&dir).unwrap_or_default().snaps
}

fn read_local_snapshot(path: &Path) -> Option<Vec<u8>> {
    let info = plinth_backend::fs::symlink_metadata(path).ok()?;
    if !info.is_file()
        || info.cloud_placeholder
        || info.len > plinth_config::MAX_HISTORY_BLOB_BYTES as u64
    {
        return None;
    }
    let mut bytes = Vec::with_capacity(info.len as usize);
    plinth_backend::fs::read_checked(path, info, &mut bytes).ok()?;
    Some(bytes)
}

/// 返回 `doc_path` 已保存的全部本地历史快照（最新在前）。
pub(crate) fn list_snapshots(root: &Path, doc_path: &Path) -> Vec<HistorySnapshot> {
    snapshot_files(root, doc_path)
        .into_iter()
        .filter_map(|(timestamp_ms, path)| {
            let bytes = read_local_snapshot(&path)?;
            Some(HistorySnapshot {
                timestamp_ms,
                size_bytes: bytes.len() as u64,
                path,
                time_label: format_timestamp(timestamp_ms),
                size_label: format_size(bytes.len() as u64),
                preview: preview_snippet(&bytes),
                author_label: None,
                source: SnapshotSource::Local {
                    document: doc_path.to_owned(),
                    revision: FileRevision::of(&bytes),
                },
            })
        })
        .collect()
}

/// 读取快照的文本内容；文件不可读或非有效 UTF-8 时返回 `None`。
pub(crate) fn read_snapshot(entry: &HistorySnapshot) -> Option<String> {
    match &entry.source {
        SnapshotSource::Local {
            revision: expected, ..
        } => {
            let bytes = read_local_snapshot(&entry.path)?;
            if FileRevision::of(&bytes) != *expected {
                return None;
            }
            String::from_utf8(bytes).ok()
        }
        SnapshotSource::Workspace { root, hash } => {
            let layout = plinth_config::WorkspaceLayout::new(root);
            plinth_config::WorkspaceHistory::read_blob(&layout, hash)
        }
        #[cfg(not(target_arch = "wasm32"))]
        SnapshotSource::Review { store, hash } => {
            let mut text = store.text(hash).ok()?;
            // Saved objects retain the disk BOM. The editor handles it as encoding metadata.
            if text.starts_with('\u{feff}') {
                text.remove(0);
            }
            Some(text)
        }
    }
}

fn history_rank(needle: &[char], entry: &HistorySnapshot) -> Option<u32> {
    [
        Some(entry.time_label.as_str()),
        entry.author_label.as_deref(),
        Some(entry.preview.as_str()),
    ]
    .into_iter()
    .flatten()
    .filter_map(|text| rate(needle, text))
    .min()
}

/// Read-only lookup for a document timeline. Standalone windows can still see
/// earlier saves from a parent workspace without opting into its tracking.
#[cfg(not(target_arch = "wasm32"))]
pub(in crate::app) fn existing_history_store(
    root: Option<&Path>,
    workspace: &Path,
    standalone: bool,
) -> io::Result<Option<plinth_config::review::ReviewStore>> {
    use plinth_config::review::ReviewStore;
    let existing = |dir: &Path| match root {
        Some(data) => ReviewStore::open_existing_at(data, dir),
        None => ReviewStore::open_existing(dir),
    };
    let store = existing(workspace)?;
    if store.is_some() || !standalone {
        return Ok(store);
    }
    Ok(workspace
        .ancestors()
        .skip(1)
        .find_map(|dir| existing(dir).ok().flatten()))
}

pub(super) use imp::HistoryTarget;

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use super::*;

    pub(in crate::app) struct HistoryTarget {
        file: PathBuf,
        store: plinth_config::review::ReviewStore,
    }

    impl HistoryTarget {
        pub(in crate::app) fn record_whole_with_checkpoint(
            &self,
            prior: Option<&str>,
            expected: &str,
            record_checkpoint: bool,
        ) {
            let _ = self.store.saved_whole_with_checkpoint(
                &self.file,
                prior,
                expected,
                record_checkpoint,
            );
            schedule_gc(&self.store);
        }
    }

    fn schedule_gc(store: &plinth_config::review::ReviewStore) {
        if plinth_config::review::maintenance_due() {
            let store = store.clone();
            plinth_editor::background::spawn(move || {
                let _ = store.gc(plinth_config::review::DEFAULT_QUOTA);
            });
        }
    }

    impl App {
        /// Throttle routine automatic save checkpoints while keeping explicit saves immediate.
        pub(in crate::app) fn take_save_checkpoint_budget(
            &mut self,
            id: DocumentId,
            automatic: bool,
        ) -> bool {
            let Some(path) = self
                .editor
                .document(id)
                .and_then(|d| d.path.as_deref())
                .map(Path::to_path_buf)
            else {
                return !automatic;
            };
            let now = web_time::Instant::now();
            let recent = &mut self.history.recent_snapshots;
            recent.retain(|_, at| now.duration_since(*at) < AUTO_SNAPSHOT_INTERVAL);
            if automatic && recent.contains_key(&path) {
                return false;
            }
            recent.insert(path, now);
            true
        }

        pub(in crate::app) fn review_document_store(
            &self,
            path: &Path,
        ) -> Option<&plinth_config::review::ReviewStore> {
            self.review_tracking_store(path)
                .filter(|store| store.includes_document(path))
        }

        pub(in crate::app) fn history_target(&self, path: &Path) -> Option<HistoryTarget> {
            let store = self.review_document_store(path)?;
            Some(HistoryTarget {
                file: path.to_owned(),
                store: store.clone(),
            })
        }

        /// Only call after an exclusive create, with the exact bytes Plinth wrote.
        pub(in crate::app) fn note_internal_create(&self, path: &Path, bytes: &[u8]) {
            if let Some(store) = self.review_document_store(path) {
                let _ = store.created(path, bytes);
            }
        }

        /// Capture the immutable rope published by this save. Later edits must
        /// never be attributed to this checkpoint while its worker waits for GC.
        pub(in crate::app) fn record_local_history(
            &mut self,
            id: DocumentId,
            target: HistoryTarget,
            prior: Option<String>,
            record_checkpoint: bool,
            mode: crate::app::workspace::files::SaveMode,
        ) {
            let Some(doc) = self.editor.document(id) else {
                return;
            };
            let Some(rope) = doc.text().rope() else {
                return;
            };
            let Some(path) = doc.path.as_deref() else {
                return;
            };
            let encoding = doc.encoding;
            if doc.is_dirty()
                || rope.len_bytes() > plinth_config::MAX_HISTORY_BLOB_BYTES
                || !matches!(
                    encoding,
                    plinth_editor::Encoding::Utf8 | plinth_editor::Encoding::Utf8Bom
                )
                || plinth_backend::is_remote(path)
            {
                return;
            }
            if path != target.file {
                return;
            }
            let rope = rope.clone();
            let checkpoint = move || {
                use crate::app::workspace::note_io::with_bom;
                let store = target.store;
                if store.relative(&target.file).is_none() {
                    return Ok(());
                }
                let saved = rope.to_string();
                let bytes = with_bom(&saved, encoding);
                let prior = prior.as_deref().map(|s| with_bom(s, encoding));
                store.saved_with_checkpoint(
                    &target.file,
                    prior.as_deref(),
                    &bytes,
                    record_checkpoint,
                )?;
                schedule_gc(&store);
                Ok(())
            };
            if mode == crate::app::workspace::files::SaveMode::Background
                && self.link.proxy.is_some()
            {
                self.checkpoint_in_background(id, checkpoint);
            } else if let Err(error) = checkpoint() {
                self.notify(
                    NoticeKind::Warning,
                    plinth_i18n::t!("workspace-review-error", error = error.to_string()),
                );
            }
        }

        pub(super) fn collect_review_store_snapshots(
            &self,
            path: &Path,
            seen_hashes: &mut std::collections::HashSet<String>,
            entries: &mut Vec<HistorySnapshot>,
        ) {
            use plinth_config::review::RevisionKind;
            let owner = self.workspace_folder_of(path);
            let Some(workspace) = owner.as_deref().or_else(|| path.parent()) else {
                return;
            };
            let Ok(Some(store)) = existing_history_store(
                self.history.local_history_root.as_deref(),
                workspace,
                owner.is_none(),
            ) else {
                return;
            };
            for rev in store.revisions(path).unwrap_or_default() {
                if !matches!(
                    rev.kind,
                    RevisionKind::Save | RevisionKind::Imported | RevisionKind::BeforeRestore
                ) || seen_hashes.contains(&rev.hash)
                {
                    continue;
                }
                let Ok(text) = store.text(&rev.hash) else {
                    continue;
                };
                // A retained .snap is still available to older clients. Show its
                // verified import only once in the local picker.
                if rev.kind == RevisionKind::Imported {
                    seen_hashes.insert(rev.hash.clone());
                }
                entries.push(HistorySnapshot {
                    timestamp_ms: rev.timestamp_ms,
                    size_bytes: text.len() as u64,
                    path: path.to_path_buf(),
                    time_label: format_timestamp(rev.timestamp_ms),
                    size_label: format_size(text.len() as u64),
                    preview: preview_snippet(text.as_bytes()),
                    author_label: None,
                    source: SnapshotSource::Review {
                        store: store.clone(),
                        hash: rev.hash,
                    },
                });
            }
        }

        pub(super) fn protect_draft_before_restore(
            &self,
            doc: &plinth_editor::Document,
            draft: &str,
        ) -> bool {
            let Some(path) = doc.path.as_deref() else {
                return false;
            };
            if let Some(store) = self.review_document_store(path) {
                return store.protect_document(path, draft).is_ok();
            }
            self.local_history_root().is_some_and(|root| {
                protect_snapshot(
                    &root,
                    self.workspace_folder_of(path).as_deref(),
                    path,
                    draft,
                )
                .is_ok()
            })
        }

        pub(in crate::app) fn relocate_review_store(
            &self,
            source: &Path,
            dest: &Path,
        ) -> io::Result<()> {
            if let Some(store) = self.review_tracking_store(dest)
                && self.workspace_folder_of(source).as_deref() == Some(store.workspace())
            {
                store.relocated(source, dest)?;
            }
            Ok(())
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use super::*;

    pub(in crate::app) struct HistoryTarget;

    impl HistoryTarget {
        pub(in crate::app) fn record_whole_with_checkpoint(
            &self,
            _prior: Option<&str>,
            _expected: &str,
            _record_checkpoint: bool,
        ) {
        }
    }

    impl App {
        pub(in crate::app) fn take_save_checkpoint_budget(
            &mut self,
            _id: DocumentId,
            _automatic: bool,
        ) -> bool {
            false
        }
        pub(in crate::app) fn history_target(&self, _path: &Path) -> Option<HistoryTarget> {
            None
        }
        pub(in crate::app) fn note_internal_create(&self, _path: &Path, _bytes: &[u8]) {}
        pub(in crate::app) fn record_local_history(
            &mut self,
            _id: DocumentId,
            _target: HistoryTarget,
            _prior: Option<String>,
            _record_checkpoint: bool,
            _mode: crate::app::workspace::files::SaveMode,
        ) {
        }
        pub(super) fn collect_review_store_snapshots(
            &self,
            _path: &Path,
            _seen_hashes: &mut std::collections::HashSet<String>,
            _entries: &mut Vec<HistorySnapshot>,
        ) {
        }
        pub(super) fn protect_draft_before_restore(
            &self,
            _doc: &plinth_editor::Document,
            _draft: &str,
        ) -> bool {
            true
        }
        pub(in crate::app) fn relocate_review_store(
            &self,
            _source: &Path,
            _dest: &Path,
        ) -> io::Result<()> {
            Ok(())
        }
    }
}

impl App {
    pub(in crate::app) fn local_history_root(&self) -> Option<PathBuf> {
        self.history
            .local_history_root
            .clone()
            .or_else(plinth_config::files::local_history_dir)
    }

    /// 在文档保存完成后，为其写入一条本地版本历史快照。
    pub(in crate::app) fn record_untracked_history(&mut self, id: DocumentId, automatic: bool) {
        let Some(doc) = self.editor.document(id) else {
            return;
        };
        let Some(path) = doc.path.as_deref() else {
            return;
        };
        let Some(rope) = doc.text().rope() else {
            return;
        };
        if rope.len_bytes() > MAX_SNAPSHOT_BYTES || plinth_backend::is_remote(path) {
            return;
        }
        if cfg!(target_arch = "wasm32") && self.history.local_history_root.is_none() {
            return;
        }
        // Throttle only routine history. Explicit saves and pre-write recovery copies
        // still record changed bytes immediately. Avoid materializing the rope when skipped.
        let now = web_time::Instant::now();
        let recent = &mut self.history.recent_snapshots;
        recent.retain(|_, at| now.duration_since(*at) < AUTO_SNAPSHOT_INTERVAL);
        if automatic && recent.contains_key(path) {
            return;
        }
        let Some(root) = self.local_history_root() else {
            return;
        };
        if let Some(workspace) = self.workspace_folder_of(path)
            && plinth_config::local_history::validate_root(&root, &workspace).is_err()
        {
            return;
        }
        let text = rope.to_string();
        if record_snapshot(&root, path, text.as_bytes(), snapshot_time()) {
            self.history.recent_snapshots.insert(path.to_owned(), now);
        }
    }

    /// 命令「本地版本历史…」：在快速打开面板中列出当前文档的所有本地与工作区历史版本。
    pub(in crate::app) fn open_local_history(&mut self) {
        let Some(doc) = self.editor.active() else {
            self.flash(plinth_i18n::t!("workspace-local-history-no-file"));
            return;
        };
        let Some(path) = doc.path.clone() else {
            self.flash(plinth_i18n::t!("workspace-local-history-no-file"));
            return;
        };
        let mut entries = Vec::new();
        let mut seen_hashes = std::collections::HashSet::new();

        if let Some(ws_root) = self.workspace_folder_of(&path).as_deref() {
            let layout = plinth_config::WorkspaceLayout::new(ws_root);
            if let Some(rel) = layout.normalize_relative(&path) {
                let human_label = plinth_i18n::t!("workspace-history-author-human");
                let ext_label = plinth_i18n::t!("workspace-history-author-external");
                for ev in plinth_config::WorkspaceHistory::file_events(&layout, &rel) {
                    let Some(hash) = ev.after_blob.clone() else {
                        continue;
                    };
                    let Some(text) = plinth_config::WorkspaceHistory::read_blob(&layout, &hash)
                    else {
                        continue;
                    };
                    seen_hashes.insert(hash.clone());
                    let bytes = text.as_bytes();
                    entries.push(HistorySnapshot {
                        timestamp_ms: ev.ts,
                        size_bytes: bytes.len() as u64,
                        path: path.clone(),
                        time_label: format_timestamp(ev.ts),
                        size_label: format_size(bytes.len() as u64),
                        preview: preview_snippet(bytes),
                        author_label: Some(ev.display_author(human_label, ext_label)),
                        source: SnapshotSource::Workspace {
                            root: ws_root.to_owned(),
                            hash,
                        },
                    });
                }
            }
        }

        self.collect_review_store_snapshots(&path, &mut seen_hashes, &mut entries);
        let legacy = self
            .local_history_root()
            .map_or_else(Vec::new, |root| list_snapshots(&root, &path));
        for item in legacy {
            if !seen_hashes.is_empty()
                && let SnapshotSource::Local { revision: hash, .. } = &item.source
                && seen_hashes.contains(&hash.hex())
            {
                continue;
            }
            entries.push(item);
        }
        entries.sort_by_key(|e| std::cmp::Reverse(e.timestamp_ms));

        self.enter_picker(crate::app::workspace::picker::PickerMode::History(entries));
        self.picker_refresh();
        self.relayout();
        self.reset_blink();
        self.request_redraw();
    }

    pub(in crate::app) fn local_history_picker_refresh(&mut self) {
        let needle = needle(self.overlays.picker.input.text());
        let entries = self.overlays.picker.history_entries();
        if needle.is_empty() {
            self.overlays.picker.hits = (0..entries.len()).collect();
            return;
        }
        let mut ranked: Vec<(u32, usize)> = entries
            .iter()
            .enumerate()
            .filter_map(|(i, entry)| history_rank(&needle, entry).map(|rank| (rank, i)))
            .collect();
        ranked.sort();
        self.overlays.picker.hits = ranked.into_iter().map(|(_, i)| i).collect();
    }

    pub(crate) fn local_history_matched(&self, row: usize) -> (Vec<usize>, Vec<usize>) {
        let needle = needle(self.overlays.picker.input.text());
        let Some(entry) = self
            .overlays
            .picker
            .hits
            .get(row)
            .and_then(|&i| self.overlays.picker.history_entries().get(i))
            .filter(|_| !needle.is_empty())
        else {
            return (Vec::new(), Vec::new());
        };
        let in_time = matched(&needle, &entry.time_label);
        if in_time.is_empty() {
            (Vec::new(), matched(&needle, &entry.preview))
        } else {
            (in_time, Vec::new())
        }
    }

    pub(in crate::app) fn local_history_picker_accept(&mut self) {
        let Some(&idx) = self.overlays.picker.hits.get(self.overlays.picker.selected) else {
            return;
        };
        let Some(entry) = self.overlays.picker.history_entries().get(idx).cloned() else {
            return;
        };
        let Some(doc) = self.editor.active() else {
            return;
        };
        let document = match &entry.source {
            SnapshotSource::Local { document, .. } => document,
            _ => &entry.path,
        };
        if doc.path.as_ref() != Some(document)
            || !doc.edits_text()
            || !doc.text_editable()
            || doc.readonly_reason().is_some()
            || doc.is_pending()
            || doc.in_conflict()
            || self.saving(doc.id)
        {
            self.notify(NoticeKind::Warning, plinth_i18n::t!("history-unavailable"));
            return;
        }
        let Some(content) = read_snapshot(&entry)
            .filter(|text| text.len() <= plinth_config::MAX_HISTORY_BLOB_BYTES)
        else {
            self.notify(NoticeKind::Warning, plinth_i18n::t!("history-unavailable"));
            return;
        };
        let Some(draft) = Self::history_draft(doc.text())
            .filter(|draft| self.protect_draft_before_restore(doc, draft))
        else {
            self.notify(NoticeKind::Warning, plinth_i18n::t!("history-unavailable"));
            return;
        };
        self.close_picker();
        self.apply_history_restore(draft, content, entry.time_label);
    }

    pub(in crate::app) fn history_draft(text: &plinth_editor::Content) -> Option<String> {
        let limit = plinth_config::MAX_HISTORY_BLOB_BYTES;
        let size = text.byte_len(0, text.end_pos());
        if size > limit as u64 {
            return None;
        }
        // Materialise at most one bounded draft. LargeText::write_to also
        // rejects changes to the original file underneath the piece table.
        let draft = match text {
            plinth_editor::Content::Rope(rope) => rope.to_string(),
            plinth_editor::Content::Large(large) => {
                let mut bytes = Vec::with_capacity(size as usize);
                if large.write_to(&mut bytes).is_err() || bytes.len() != size as usize {
                    return None;
                }
                let Ok(text) = String::from_utf8(bytes) else {
                    return None;
                };
                text
            }
        };
        Some(draft)
    }

    pub(in crate::app) fn apply_history_restore(
        &mut self,
        draft: String,
        content: String,
        time_label: String,
    ) {
        let Some(doc) = self.editor.active_mut() else {
            return;
        };
        // A restore is one bounded transaction. Interactive paste has a smaller
        // selection limit and normalises newlines, neither applies to a snapshot.
        use plinth_core::{Change, EditKind, Selection, Transaction};
        doc.collapse_selections();
        doc.history.seal();
        let after = Selection::point(content.chars().count());
        doc.apply(Transaction::new(
            vec![Change {
                start: 0,
                removed: draft,
                inserted: content,
            }],
            doc.selection,
            after,
            EditKind::Other,
        ));
        self.relayout();
        self.ensure_caret_visible();
        self.reset_blink();
        self.request_redraw();
        self.flash(plinth_i18n::t!(
            "workspace-local-history-restored",
            time = time_label
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "plinth-local-history-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn moving_a_folder_preserves_both_sets_of_snapshots_separately() {
        let dir = plinth_config::files::canonicalize(temp_root("move")).unwrap();
        let root = dir.join("history");
        let old = dir.join("old");
        let new = dir.join("new");
        std::fs::create_dir_all(old.join("nested")).unwrap();
        let file = "nested/note.md";
        std::fs::write(old.join(file), "draft").unwrap();
        assert!(record_snapshot(&root, &old.join(file), b"draft", 10));
        assert!(record_snapshot(
            &root,
            &new.join(file),
            b"previous owner",
            10
        ));
        std::fs::rename(&old, &new).unwrap();
        plinth_config::local_history::relocate(&root, &old, &new).unwrap();
        assert!(list_snapshots(&root, &old.join(file)).is_empty());
        let entries = list_snapshots(&root, &new.join(file));
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].preview, "draft");
        let archive = std::fs::read_dir(&root)
            .unwrap()
            .flatten()
            .find(|e| e.file_name().to_string_lossy().starts_with("archive-"))
            .unwrap();
        assert_eq!(
            std::fs::read(archive.path().join("snapshots/10.snap")).unwrap(),
            b"previous owner"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn required_snapshots_reject_oversize_and_only_reuse_equal_regular_files() {
        let root = temp_root("required");
        let file = root.join("note.md");
        std::fs::write(&file, "body").unwrap();
        let large = vec![b'a'; MAX_SNAPSHOT_BYTES + 1];
        assert!(!record_snapshot(&root, &file, &large, 10));
        assert!(ensure_snapshot(&root, &file, &large, 11).unwrap());
        assert!(!ensure_snapshot(&root, &file, &large, 12).unwrap());
        let dir = plinth_config::local_history::snapshot_dir(&root, &file);
        let latest = dir.join("11.snap");
        std::fs::write(&latest, vec![b'b'; large.len()]).unwrap();
        assert!(ensure_snapshot(&root, &file, &large, 13).unwrap());
        assert_eq!(std::fs::read(dir.join("13.snap")).unwrap(), large);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&file, dir.join("14.snap")).unwrap();
            assert!(ensure_snapshot(&root, &file, b"body", 15).unwrap());
            assert!(dir.join("15.snap").is_file());
        }
        let oversized = vec![0; plinth_editor::LARGE_FILE as usize + 1];
        assert_eq!(
            ensure_snapshot(&root, &file, &oversized, 16)
                .unwrap_err()
                .kind(),
            io::ErrorKind::FileTooLarge
        );
        assert!(!dir.join("16.snap").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn acceptance_original_follows_snapshot_reuse_relocation_and_retention() {
        let dir = plinth_config::files::canonicalize(temp_root("original-retention")).unwrap();
        let root = dir.join("history");
        let file = dir.join("note.md");
        let moved = dir.join("moved.md");
        let original = b"\xef\xbb\xbfhello\r\n";
        std::fs::write(&file, original).unwrap();
        let bytes = Some((&original[..], FileRevision::of(original)));
        let first = store_snapshot(&root, &file, b"hello\r\n", bytes, 1).unwrap();
        let again = store_snapshot(&root, &file, b"hello\r\n", bytes, 2).unwrap();
        assert!(first.created && !again.created);
        again.verify().unwrap();
        let name = first.original.as_ref().unwrap().path().file_name().unwrap();
        std::fs::rename(&file, &moved).unwrap();
        plinth_config::local_history::relocate(&root, &file, &moved).unwrap();
        assert!(first.verify().is_err());
        let bucket = plinth_config::local_history::snapshot_dir(&root, &moved);
        let raw = bucket.join(name);
        assert_eq!(std::fs::read(&raw).unwrap(), original);
        let other = bucket.join(format!("1.{}.original", "0".repeat(64)));
        std::fs::write(&other, b"unrelated").unwrap();
        for ts in 2..=MAX_SNAPSHOTS as u64 {
            assert!(record_snapshot(
                &root,
                &moved,
                ts.to_string().as_bytes(),
                ts
            ));
        }
        assert!(raw.exists());
        assert!(record_snapshot(&root, &moved, b"next", 100));
        assert_eq!(list_snapshots(&root, &moved).len(), MAX_SNAPSHOTS);
        assert!(!raw.exists() && !bucket.join("1.snap").exists());
        assert_eq!(std::fs::read(&other).unwrap(), b"unrelated");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn deduplicates_identical_saves_and_enforces_snapshot_cap() {
        let root = temp_root("cap");
        let file = root.join("note.md");
        std::fs::write(&file, "v0").unwrap();

        assert!(record_snapshot(&root, &file, b"alpha\nbeta", 1_000));
        assert!(!record_snapshot(&root, &file, b"alpha\nbeta", 2_000));

        for i in 1..=(MAX_SNAPSHOTS + 5) {
            let body = format!("revision-{i}\nsecond line");
            assert!(record_snapshot(
                &root,
                &file,
                body.as_bytes(),
                10_000 + i as u64 * 1000
            ));
        }
        let list = list_snapshots(&root, &file);
        assert_eq!(list.len(), MAX_SNAPSHOTS);
        assert!(list[0].timestamp_ms > list[1].timestamp_ms);
        assert!(list[0].preview.starts_with("revision-35"));
        assert_eq!(
            read_snapshot(&list[0]).as_deref(),
            Some("revision-35\nsecond line")
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn changed_snapshot_is_never_restored_using_a_stale_preview() {
        let root = temp_root("replacement");
        let file = root.join("note.md");
        assert!(record_snapshot(&root, &file, b"older", 1));
        let snapshot = list_snapshots(&root, &file).pop().unwrap();
        std::fs::write(&snapshot.path, b"newer").unwrap();
        assert!(read_snapshot(&snapshot).is_none());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn explicit_recovery_copies_support_streamed_drafts_but_never_write_into_the_workspace() {
        let parent = temp_root("restore-draft");
        let workspace = parent.join("workspace");
        std::fs::create_dir(&workspace).unwrap();
        let file = workspace.join("note.md");
        let invalid = workspace.join("history");
        assert!(protect_snapshot(&invalid, Some(&workspace), &file, "draft").is_err());
        assert!(!invalid.exists());

        let root = parent.join("history");
        let draft = "x".repeat(plinth_editor::LARGE_FILE as usize + 1);
        protect_snapshot(&root, Some(&workspace), &file, &draft).unwrap();
        let entry = list_snapshots(&root, &file).pop().unwrap();
        assert_eq!(read_snapshot(&entry).unwrap(), draft);
        std::fs::remove_dir_all(parent).unwrap();
    }
}
