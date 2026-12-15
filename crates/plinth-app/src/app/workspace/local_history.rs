//! 单文档本地版本历史：保存时记录轻量快照，并在快速打开卡片中浏览与按撤销栈恢复。

use std::path::{Path, PathBuf};

use super::*;
use crate::app::input::palette::{matched, needle, rate};

/// 每个文档最多保留的本地历史快照数量。
pub(crate) const MAX_SNAPSHOTS: usize = 30;
/// 单个快照允许写入的最大字节数（2 MB），避免大文件频繁保存占满磁盘。
pub(crate) const MAX_SNAPSHOT_BYTES: usize = 2 * 1024 * 1024;
const SNAPSHOT_EXT: &str = "snap";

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

/// 将 Unix 毫秒时间戳格式化为可读的 UTC 时间字符串（`YYYY-MM-DD HH:MM:SS`）。
pub(crate) fn format_timestamp(timestamp_ms: u64) -> String {
    let total_secs = timestamp_ms / 1000;
    let days = (total_secs / 86_400) as i64;
    let secs_of_day = total_secs % 86_400;
    let hour = secs_of_day / 3_600;
    let minute = (secs_of_day % 3_600) / 60;
    let second = secs_of_day % 60;

    // Howard Hinnant civil_from_days: 1970-01-01 corresponds to days == 0.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(month <= 2);

    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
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

fn collect_snap_files(dir: &Path) -> Vec<(u64, PathBuf)> {
    let Ok(entries) = plinth_backend::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut snaps = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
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
        snaps.push((ts, path));
    }
    snaps.sort_by_key(|a| std::cmp::Reverse(a.0));
    snaps
}

/// 若内容与最新快照不同且不超过 [`MAX_SNAPSHOT_BYTES`]，为 `doc_path` 写入一条新快照并裁剪旧记录。
pub(crate) fn record_snapshot(
    root: &Path,
    doc_path: &Path,
    content: &[u8],
    mut now_ms: u64,
) -> bool {
    if content.len() > MAX_SNAPSHOT_BYTES {
        return false;
    }
    let dir = plinth_config::local_history::snapshot_dir(root, doc_path);
    let mut existing = collect_snap_files(&dir);
    if let Some((_, latest_path)) = existing.first()
        && plinth_backend::fs::read(latest_path).ok().as_deref() == Some(content)
    {
        return false;
    }
    if plinth_backend::fs::create_dir_all(&dir).is_err() {
        return false;
    }
    if let Some((latest, _)) = existing.first() {
        now_ms = now_ms.max(latest.saturating_add(1));
    }
    let snap_path = loop {
        let path = dir.join(format!("{now_ms}.{SNAPSHOT_EXT}"));
        match plinth_backend::fs::create_new(&path, content) {
            Ok(()) => break path,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && now_ms < u64::MAX => {
                now_ms += 1
            }
            Err(_) => return false,
        }
    };
    existing.insert(0, (now_ms, snap_path));
    for (_, old_path) in existing.into_iter().skip(MAX_SNAPSHOTS) {
        let _ = plinth_backend::fs::remove_file(old_path);
    }
    true
}

/// 返回 `doc_path` 已保存的全部本地历史快照（最新在前）。
pub(crate) fn list_snapshots(root: &Path, doc_path: &Path) -> Vec<HistorySnapshot> {
    let dir = plinth_config::local_history::snapshot_dir(root, doc_path);
    collect_snap_files(&dir)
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
    pub(super) fn local_history_root(&self) -> Option<PathBuf> {
        self.history
            .local_history_root
            .clone()
            .or_else(plinth_config::files::local_history_dir)
    }

    /// 在文档保存完成后，为其写入一条本地版本历史快照（同时写入工作区 `.plinth/history/` 人类记录）。
    pub(in crate::app) fn record_local_history(&self, id: DocumentId) {
        let Some(doc) = self.editor.document(id) else {
            return;
        };
        let Some(path) = doc.path.as_deref() else {
            return;
        };
        let Some(rope) = doc.text().rope() else {
            return;
        };
        if rope.len_bytes() > MAX_SNAPSHOT_BYTES.max(plinth_config::MAX_HISTORY_BLOB_BYTES) {
            return;
        }
        let text = rope.to_string();

        if let Some(ws_root) = self.editor.root()
            && self.agent_enabled()
            && self.attribution_enabled()
        {
            let layout = plinth_config::WorkspaceLayout::new(ws_root);
            if let Some(rel) = layout.normalize_relative(path) {
                let before_text = plinth_config::WorkspaceHistory::latest_after_blob(&layout, &rel)
                    .and_then(|hash| plinth_config::WorkspaceHistory::read_blob(&layout, &hash));
                let _ = plinth_config::WorkspaceHistory::record_edit(
                    &layout,
                    &rel,
                    before_text.as_deref(),
                    Some(&text),
                    plinth_config::HistoryMeta::human(),
                );
            }
        }

        if cfg!(target_arch = "wasm32") && self.history.local_history_root.is_none() {
            return;
        }
        let Some(root) = self.local_history_root() else {
            return;
        };
        let now_ms = web_time::SystemTime::now()
            .duration_since(web_time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        record_snapshot(&root, path, text.as_bytes(), now_ms);
    }

    /// 检测到工作区文档在磁盘上被外部程序修改并重载后，若内容尚未被 Hook/CLI 记入 `.plinth/history/`，
    /// 则诚实补记一条 `external` 历史事件。
    pub(in crate::app) fn record_external_workspace_history(
        &self,
        id: DocumentId,
        before_text: Option<&str>,
    ) {
        if !self.agent_enabled() || !self.attribution_enabled() {
            return;
        }
        let Some(ws_root) = self.editor.root() else {
            return;
        };
        let Some(doc) = self.editor.document(id) else {
            return;
        };
        let Some(path) = doc.path.as_deref() else {
            return;
        };
        let Some(rope) = doc.text().rope() else {
            return;
        };
        let after_text = rope.to_string();
        let layout = plinth_config::WorkspaceLayout::new(ws_root);
        let Some(rel) = layout.normalize_relative(path) else {
            return;
        };
        let after_hash = plinth_config::sha256_hex(after_text.as_bytes());
        if plinth_config::WorkspaceHistory::latest_after_blob(&layout, &rel).as_deref()
            == Some(after_hash.as_str())
        {
            return;
        }
        let prev = before_text.map(str::to_owned).or_else(|| {
            plinth_config::WorkspaceHistory::latest_after_blob(&layout, &rel)
                .and_then(|hash| plinth_config::WorkspaceHistory::read_blob(&layout, &hash))
        });
        let _ = plinth_config::WorkspaceHistory::record_edit(
            &layout,
            &rel,
            prev.as_deref(),
            Some(&after_text),
            plinth_config::HistoryMeta::external(),
        );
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
        let doc_id = doc.id;
        let mut entries = Vec::new();
        let mut seen_hashes = std::collections::HashSet::new();

        if let Some(ws_root) = self.editor.root() {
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
                    });
                }
            }
        }

        let legacy = self
            .local_history_root()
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

        self.finish_name_input();
        self.overlays.picker.places = None;
        self.overlays.picker.notebook = None;
        self.overlays.picker.property = None;
        self.overlays.picker.folders = false;
        self.overlays.picker.languages = false;
        self.overlays.picker.themes = false;
        self.overlays.picker.theme_rows.clear();
        self.overlays.picker.recent_only = false;
        self.overlays.picker.templates = false;
        self.overlays.picker.template_entries.clear();
        self.overlays.picker.local_history = true;
        self.overlays.picker.history_entries = entries;
        self.overlays.picker.open = true;
        self.overlays.picker.doc = Some(doc_id);
        self.overlays.picker.input.set_text("");
        self.focus = Focus::Picker;
        self.picker_refresh();
        self.relayout();
        self.reset_blink();
        self.request_redraw();
    }

    pub(in crate::app) fn local_history_picker_refresh(&mut self) {
        let needle = needle(self.overlays.picker.input.text());
        let entries = &self.overlays.picker.history_entries;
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
            .and_then(|&i| self.overlays.picker.history_entries.get(i))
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
        let Some(entry) = self.overlays.picker.history_entries.get(idx).cloned() else {
            return;
        };
        let Some(content) = read_snapshot(&entry) else {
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
