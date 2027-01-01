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
    /// 工作区 `.plinth/history/` 来源的作者/模型展示标签（如「你」「claude-code · claude-sonnet-4-5」）。
    pub(crate) author_label: Option<String>,
    /// 若来自工作区 `.plinth/history/`，记录对应的内容对象 SHA-256。
    pub(crate) blob_hash: Option<String>,
    /// 若来自工作区 `.plinth/history/`，记录所属工作区根目录。
    pub(crate) workspace_root: Option<PathBuf>,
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
    mut now_ms: u64,
) -> io::Result<Snapshot> {
    use plinth_backend::fs;
    if content.len() as u64 > plinth_editor::LARGE_FILE {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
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

/// 侧栏只需要时间和路径。用户打开历史选择器时才读取正文。
pub(super) fn snapshot_paths(root: &Path, doc_path: &Path) -> Vec<(u64, PathBuf)> {
    let dir = plinth_config::local_history::snapshot_dir(root, doc_path);
    collect_snap_files(&dir).unwrap_or_default().snaps
}

/// 返回 `doc_path` 已保存的全部本地历史快照（最新在前）。
#[cfg(test)]
pub(crate) fn list_snapshots(root: &Path, doc_path: &Path) -> Vec<HistorySnapshot> {
    local_snapshots(root, doc_path, &Default::default(), None)
}

fn local_snapshots(
    root: &Path,
    doc_path: &Path,
    seen_hashes: &std::collections::HashSet<String>,
    selected: Option<&Path>,
) -> Vec<HistorySnapshot> {
    snapshot_paths(root, doc_path)
        .into_iter()
        .filter_map(|(timestamp_ms, path)| {
            let bytes = plinth_backend::fs::read(&path).ok()?;
            if Some(path.as_path()) != selected
                && !seen_hashes.is_empty()
                && seen_hashes.contains(&plinth_config::sha256_hex(&bytes))
            {
                return None;
            }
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
            })
        })
        .collect()
}

/// 读取快照的文本内容；文件不可读或非有效 UTF-8 时返回 `None`。
pub(crate) fn read_snapshot(entry: &HistorySnapshot) -> Option<String> {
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

impl App {
    pub(in crate::app) fn local_history_root(&self) -> Option<PathBuf> {
        self.history
            .local_history_root
            .clone()
            .or_else(plinth_config::files::local_history_dir)
    }

    /// 在文档保存完成后，为其写入一条本地版本历史快照。
    pub(in crate::app) fn record_local_history(&mut self, id: DocumentId, automatic: bool) {
        let Some(doc) = self.editor.document(id) else {
            return;
        };
        let Some(path) = doc.path.as_deref() else {
            return;
        };
        let Some(rope) = doc.text().rope() else {
            return;
        };
        if rope.len_bytes() > MAX_SNAPSHOT_BYTES {
            return;
        }
        if cfg!(target_arch = "wasm32") && self.history.local_history_root.is_none() {
            return;
        }
        let Some(root) = self.local_history_root() else {
            return;
        };
        // Throttle only routine history. Explicit saves and pre-write recovery copies
        // still record changed bytes immediately. Avoid materializing the rope when skipped.
        let now = web_time::Instant::now();
        let recent = &mut self.history.recent_snapshots;
        recent.retain(|_, at| now.duration_since(*at) < AUTO_SNAPSHOT_INTERVAL);
        if automatic && recent.contains_key(path) {
            return;
        }
        let text = rope.to_string();
        let now_ms = web_time::SystemTime::now()
            .duration_since(web_time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        if record_snapshot(&root, path, text.as_bytes(), now_ms) {
            recent.insert(path.to_owned(), now);
            if self.sidebar_tool() == super::right_sidebar::tools::Tool::History {
                self.panels.right_sidebar.tools.invalidate();
                self.request_redraw();
            }
        }
    }

    /// 命令「本地版本历史…」：在快速打开面板中列出当前文档的所有本地与工作区历史版本。
    pub(in crate::app) fn open_local_history(&mut self) {
        self.open_local_history_at(None);
    }

    pub(super) fn open_local_history_at(&mut self, selected: Option<&Path>) {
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

        let mut incomplete = false;
        if let Some(ws_root) = self.workspace_folder_of(&path) {
            let layout = plinth_config::WorkspaceLayout::new(&ws_root);
            if let Some(rel) = layout.normalize_relative(&path) {
                let human_label = plinth_i18n::t!("workspace-history-author-human");
                let ext_label = plinth_i18n::t!("workspace-history-author-external");
                incomplete = plinth_config::WorkspaceHistory::visit_file_versions(
                    &layout,
                    &rel,
                    |ev, text| {
                        seen_hashes.extend(ev.after_blob.clone());
                        entries.push(HistorySnapshot {
                            timestamp_ms: ev.ts,
                            size_bytes: text.len() as u64,
                            path: path.clone(),
                            time_label: format_timestamp(ev.ts),
                            size_label: format_size(text.len() as u64),
                            preview: preview_snippet(text.as_bytes()),
                            author_label: Some(ev.display_author(human_label, ext_label)),
                            blob_hash: ev.after_blob.clone(),
                            workspace_root: Some(ws_root.clone()),
                        });
                    },
                )
                .is_err();
            }
        }

        if let Some(root) = self.local_history_root() {
            entries.extend(local_snapshots(&root, &path, &seen_hashes, selected));
        }
        entries.sort_by_key(|e| std::cmp::Reverse(e.timestamp_ms));

        // 列表显示后快照可能已被清理，不能默认选中最新版本。
        let selection = if let Some(target) = selected {
            let Some(index) = entries.iter().position(|entry| entry.path == target) else {
                self.notify(
                    NoticeKind::Warning,
                    plinth_i18n::t!("workspace-local-history-read-failed"),
                );
                self.panels.right_sidebar.tools.invalidate();
                return;
            };
            Some(index)
        } else {
            None
        };
        self.enter_picker(crate::app::workspace::picker::PickerMode::History(entries));
        self.picker_refresh();
        if let Some(index) = selection {
            self.overlays.picker.selected = index;
            self.picker_reveal();
        }
        if incomplete {
            self.notify(
                NoticeKind::Warning,
                plinth_i18n::t!("workspace-legacy-history-incomplete"),
            );
        }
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
        if self.editor.all_locked() {
            self.flash(plinth_i18n::t!("editor-readonly-all"));
            return;
        }
        let Some(&idx) = self.overlays.picker.hits.get(self.overlays.picker.selected) else {
            return;
        };
        let Some(entry) = self.overlays.picker.history_entries().get(idx).cloned() else {
            return;
        };
        let Some(content) = read_snapshot(&entry) else {
            self.notify(
                NoticeKind::Warning,
                plinth_i18n::t!("workspace-local-history-read-failed"),
            );
            return;
        };
        self.close_picker();
        let Some(doc) = self.editor.active_mut() else {
            return;
        };
        if !doc.edits_text() || !doc.text_editable() || doc.is_locked() {
            return;
        }
        let end = doc.text().end_pos();
        doc.collapse_selections();
        doc.selection = plinth_core::Selection::new(0, end);
        self.run_source_edit(Command::Paste(content));
        self.flash(plinth_i18n::t!(
            "workspace-local-history-restored",
            time = entry.time_label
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
}
