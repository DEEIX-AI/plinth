//! 单文档本地版本历史：保存时记录轻量快照，并在快速打开卡片中浏览与按撤销栈恢复。

use std::io;
use std::path::{Path, PathBuf};

use super::*;
use crate::app::input::palette::{matched, needle, rate};

const SNAPSHOT_EXT: &str = "snap";

#[cfg_attr(
    target_arch = "wasm32",
    allow(dead_code, reason = "desktop-only; unused on wasm32")
)]
pub(in crate::app) enum Checkpoint {
    Save {
        prior: Option<String>,
        record_checkpoint: bool,
    },
    Close,
}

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
    /// 若来自工作区 `history/`，记录对应的内容对象 SHA-256。
    pub(crate) blob_hash: Option<String>,
    /// 若来自工作区 `history/`，记录所属工作区根目录。
    pub(crate) workspace_root: Option<PathBuf>,
    store: imp::SnapshotStore,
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

/// 返回 `doc_path` 已保存的全部本地历史快照（最新在前）。
pub(crate) fn list_snapshots(root: &Path, doc_path: &Path) -> Vec<HistorySnapshot> {
    let dir = plinth_config::local_history::snapshot_dir(root, doc_path);
    collect_snap_files(&dir)
        .unwrap_or_default()
        .snaps
        .into_iter()
        .filter_map(|(timestamp_ms, path)| {
            let bytes = plinth_backend::fs::read(&path).ok()?;
            Some(HistorySnapshot {
                timestamp_ms,
                size_bytes: bytes.len() as u64,
                path,
                time_label: format_timestamp(timestamp_ms),
                size_label: format_size(bytes.len() as u64),
                preview: preview_snippet(&bytes),
                author_label: None,
                blob_hash: None,
                workspace_root: None,
                store: imp::SnapshotStore::default(),
            })
        })
        .collect()
}

/// 读取快照的文本内容；文件不可读或非有效 UTF-8 时返回 `None`。
pub(crate) fn read_snapshot(entry: &HistorySnapshot) -> Option<String> {
    if let Some(text) = imp::read_store_snapshot(&entry.store, entry.blob_hash.as_deref()) {
        return Some(text);
    }
    if let (Some(root), Some(hash)) = (&entry.workspace_root, &entry.blob_hash) {
        let layout = plinth_config::WorkspaceLayout::new(root);
        return plinth_config::WorkspaceHistory::read_blob(&layout, hash);
    }
    plinth_backend::fs::read_to_string(&entry.path).ok()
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

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use super::*;

    const AUTO_SNAPSHOT_INTERVAL: web_time::Duration = web_time::Duration::from_secs(5 * 60);

    pub(super) type SnapshotStore = Option<plinth_config::review::ReviewStore>;

    pub(super) fn read_store_snapshot(store: &SnapshotStore, hash: Option<&str>) -> Option<String> {
        let (store, hash) = (store.as_ref()?, hash?);
        let mut text = store.text(hash).ok()?;
        // Saved objects retain the disk BOM. The editor handles it as encoding metadata.
        if text.starts_with('\u{feff}') {
            text.remove(0);
        }
        Some(text)
    }

    pub(in crate::app) struct HistoryTarget {
        file: PathBuf,
        workspace: PathBuf,
        standalone: bool,
        root: Option<PathBuf>,
    }

    impl HistoryTarget {
        pub(in crate::app) fn open(&self) -> std::io::Result<plinth_config::review::ReviewStore> {
            use plinth_config::review::ReviewStore;
            let store = match &self.root {
                Some(root) => ReviewStore::open_at(root, &self.workspace),
                None => ReviewStore::open(&self.workspace),
            }?;
            if self.standalone {
                store.for_document(&self.file)
            } else {
                Ok(store)
            }
        }

        pub(in crate::app) fn record_whole_with_checkpoint(
            &self,
            prior: Option<&str>,
            expected: &str,
            record_checkpoint: bool,
        ) {
            if let Ok(store) = self.open() {
                let _ = store.saved_whole_with_checkpoint(
                    &self.file,
                    prior,
                    expected,
                    record_checkpoint,
                );
                schedule_gc(store);
            }
        }
    }

    fn schedule_gc(store: plinth_config::review::ReviewStore) {
        if plinth_config::review::maintenance_due() {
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

        pub(in crate::app) fn history_target(&self, path: &Path) -> Option<HistoryTarget> {
            let owner = self.workspace_folder_of(path);
            let workspace = owner.as_deref().or_else(|| path.parent())?;
            Some(HistoryTarget {
                file: path.to_owned(),
                workspace: workspace.to_owned(),
                standalone: owner.is_none(),
                root: self.history.local_history_root.clone(),
            })
        }

        pub(in crate::app) fn review_store(
            &self,
            path: &Path,
        ) -> std::io::Result<plinth_config::review::ReviewStore> {
            self.history_target(path)
                .ok_or(std::io::ErrorKind::InvalidInput)?
                .open()
        }

        /// Only call after an exclusive create, with the exact bytes Plinth wrote.
        pub(in crate::app) fn note_internal_create(&self, path: &Path, bytes: &[u8]) {
            if let Ok(store) = self.review_store(path) {
                let _ = store.created(path, bytes);
            }
        }

        pub(in crate::app) fn checkpoint_closing_tab(&mut self, id: DocumentId) {
            if !self.saving(id)
                && self
                    .editor
                    .document(id)
                    .is_some_and(|d| d.holds_file_text() && !d.is_pending() && !d.in_conflict())
            {
                self.record_local_history(id, Checkpoint::Close, true);
            }
        }

        /// Capture the immutable rope published by this save. Later edits must
        /// never be attributed to this checkpoint while its worker waits for GC.
        pub(in crate::app) fn record_local_history(
            &mut self,
            id: DocumentId,
            event: Checkpoint,
            background: bool,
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
            let Some(target) = self.history_target(path) else {
                return;
            };
            let rope = rope.clone();
            let checkpoint = move || {
                use crate::app::workspace::note_io::with_bom;
                let store = target.open()?;
                if store.relative(&target.file).is_none() {
                    return Ok(());
                }
                let saved = rope.to_string();
                let bytes = with_bom(&saved, encoding);
                match event {
                    Checkpoint::Save {
                        prior,
                        record_checkpoint,
                    } => {
                        let prior = prior.as_deref().map(|s| with_bom(s, encoding));
                        store.saved_with_checkpoint(
                            &target.file,
                            prior.as_deref(),
                            &bytes,
                            record_checkpoint,
                        )?;
                    }
                    // Closing a clean tab may checkpoint external content, but it
                    // is never evidence of authorship or an approval decision.
                    Checkpoint::Close => store.before_edit(&target.file, &bytes)?,
                }
                schedule_gc(store);
                Ok(())
            };
            if background && self.link.proxy.is_some() {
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
            let Ok(store) = self.review_store(path) else {
                return;
            };
            use plinth_config::review::RevisionKind;
            if let Some(root) = plinth_config::files::local_history_dir() {
                let _ = store.import_legacy(&root, path);
            }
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
                    blob_hash: Some(rev.hash),
                    workspace_root: None,
                    store: Some(store.clone()),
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
            self.review_store(path)
                .and_then(|s| s.archive(None, Some((path, draft))))
                .is_ok()
        }

        pub(in crate::app) fn relocate_review_store(
            &self,
            source: &Path,
            dest: &Path,
        ) -> io::Result<()> {
            if let Some(owner) = self.workspace_folder_of(dest)
                && self.workspace_folder_of(source).as_ref() == Some(&owner)
            {
                self.review_store(dest)?.relocated(source, dest)?;
            }
            Ok(())
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use super::*;

    pub(super) type SnapshotStore = ();

    pub(super) fn read_store_snapshot(
        _store: &SnapshotStore,
        _hash: Option<&str>,
    ) -> Option<String> {
        None
    }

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
        pub(in crate::app) fn checkpoint_closing_tab(&mut self, _id: DocumentId) {}
        pub(in crate::app) fn record_local_history(
            &mut self,
            _id: DocumentId,
            _event: Checkpoint,
            _background: bool,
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
                        blob_hash: Some(hash),
                        workspace_root: Some(ws_root.to_path_buf()),
                        store: imp::SnapshotStore::default(),
                    });
                }
            }
        }

        self.collect_review_store_snapshots(&path, &mut seen_hashes, &mut entries);
        let legacy = plinth_config::files::local_history_dir()
            .map_or_else(Vec::new, |root| list_snapshots(&root, &path));
        for item in legacy {
            if !seen_hashes.is_empty()
                && let Ok(bytes) = plinth_backend::fs::read(&item.path)
                && seen_hashes.contains(&plinth_config::sha256_hex(&bytes))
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
        let Some(content) = read_snapshot(&entry) else {
            return;
        };
        let Some(doc) = self.editor.active() else {
            return;
        };
        if !doc.edits_text() || !doc.text_editable() || doc.readonly_reason().is_some() {
            return;
        }
        let Some(draft) = Self::history_draft(doc.text()) else {
            return;
        };
        if content.len() > plinth_config::MAX_HISTORY_BLOB_BYTES
            || !self.protect_draft_before_restore(doc, &draft)
        {
            return;
        }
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
        for (path, text) in [
            (old.join(file), "draft"),
            (new.join(file), "previous owner"),
        ] {
            let bucket = plinth_config::local_history::snapshot_dir(&root, &path);
            std::fs::create_dir_all(&bucket).unwrap();
            std::fs::write(bucket.join("10.snap"), text).unwrap();
        }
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
}
