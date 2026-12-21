//! 工作区笔记的统一安全读守卫与批量写回守卫。
//!
//! 后台索引、双链改写、未引用图片扫描与全局替换都经由本模块读写磁盘笔记，确保：
//! 1. 读取前经 `symlink_metadata` 拒绝符号链接、云端占位文件与超大文件，并按统一编码探测解码；
//! 2. 批量修改未打开文件前获取工作区写入锁并写入本地版本历史快照，再通过原子写回落盘。

use std::io;
use std::path::Path;

use plinth_editor::{
    Document, DocumentId, Encoding, FileRevision, LineMatch, Query, SearchVersion, Unsupported,
};
use plinth_i18n::t;

/// 后台扫描与批量处理单篇笔记的默认大小上限（4 MiB）。
pub(crate) const MAX_NOTE_SCAN_BYTES: u64 = 4 << 20;

/// 经统一守卫读取并解码完成的磁盘笔记。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LoadedNote {
    pub(crate) text: String,
    pub(crate) encoding: Encoding,
    /// 磁盘原始字节（包含原编码与 BOM）的版本摘要。
    pub(crate) revision: FileRevision,
}

impl LoadedNote {
    /// 是否存在无法无损解码的字节（只读，不得用于写回或破坏性清理判断）。
    pub(crate) fn is_lossy(&self) -> bool {
        self.encoding == Encoding::Lossy
    }

    /// 调用方持有目标目录的锁。先验证原始字节并备份，原子发布前再验证一次。
    pub(crate) fn write_if_unchanged(
        &self,
        path: &Path,
        next_text: &str,
        history_root: Option<&Path>,
        check_path: impl Fn(&Path) -> io::Result<()>,
    ) -> io::Result<()> {
        use plinth_backend::fs::{self, SaveOptions};
        if matches!(
            self.encoding,
            plinth_editor::Encoding::Lossy | plinth_editor::Encoding::Binary
        ) {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        let encoded = plinth_editor::encoding::encode(next_text, self.encoding).map_err(|ch| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("encoding cannot represent {ch:?}"),
            )
        })?;
        let validate = |path: &Path| {
            check_path(path)?;
            if !plinth_backend::fs::symlink_metadata(path)?.is_file() {
                return Err(io::Error::other(t!("editor-original-changed")));
            }
            if FileRevision::read(path, plinth_editor::LARGE_FILE)? != self.revision {
                return Err(std::io::Error::other(t!("editor-original-changed")));
            }
            Ok(())
        };
        validate(path)?;
        record_pre_write_snapshot(history_root, path, &self.text)?;
        let options = SaveOptions {
            before_publish: Some(&validate),
            ..SaveOptions::default()
        };
        fs::save(path, &options, |out| out.write_all(&encoded))
            .map(drop)
            .map_err(std::io::Error::other)
    }
}

/// 统一笔记读守卫拒绝读取或底层 I/O 失败的原因。
#[derive(Debug)]
pub(crate) enum NoteReadError {
    NotFile,
    CloudPlaceholder,
    TooLarge,
    Binary,
    Lossy,
    Io(io::Error),
}

/// 在不跟随符号链接、不触发云端占位文件下载的前提下读取并解码一篇磁盘笔记。
///
/// 拒绝符号链接、目录、云端占位文件、超过 `max_bytes` 的文件以及二进制文件。
/// 保留原文件的 `Encoding` 与基于原始字节的 `FileRevision`，供写回时无损编码与冲突校验。
pub(crate) fn read_note_file(path: &Path, max_bytes: u64) -> Result<LoadedNote, NoteReadError> {
    let meta = plinth_backend::fs::symlink_metadata(path).map_err(NoteReadError::Io)?;
    if meta.is_symlink() || !meta.is_file() {
        return Err(NoteReadError::NotFile);
    }
    if meta.cloud_placeholder {
        return Err(NoteReadError::CloudPlaceholder);
    }
    if meta.len > max_bytes {
        return Err(NoteReadError::TooLarge);
    }
    let bytes = plinth_backend::fs::read(path).map_err(NoteReadError::Io)?;
    if bytes.len() as u64 > max_bytes {
        return Err(NoteReadError::TooLarge);
    }
    if plinth_editor::looks_binary(&bytes) {
        return Err(NoteReadError::Binary);
    }
    let (text, encoding) = plinth_editor::encoding::decode_unknown(&bytes);
    if encoding == Encoding::Binary {
        return Err(NoteReadError::Binary);
    }
    Ok(LoadedNote {
        text,
        encoding,
        revision: FileRevision::of(&bytes),
    })
}

/// 扫描引用和结构化字段时，替代字符会掩盖真实内容。
pub(crate) fn read_complete_note(path: &Path) -> Result<LoadedNote, NoteReadError> {
    let note = read_note_file(path, MAX_NOTE_SCAN_BYTES)?;
    if note.is_lossy() {
        Err(NoteReadError::Lossy)
    } else {
        Ok(note)
    }
}

/// 若 `workspace_root` 存在，为批量写入获取工作区写入锁；若锁已被占用则返回带文案的错误。
pub(crate) fn acquire_workspace_write_lock(
    workspace_root: Option<&Path>,
) -> Result<Option<plinth_config::WorkspaceLock>, String> {
    let Some(root) = workspace_root else {
        return Ok(None);
    };
    let layout = plinth_config::WorkspaceLayout::new(root);
    match layout.try_acquire_lock() {
        Ok(Some(lock)) => Ok(Some(lock)),
        Ok(None) => Err(t!("workspace-save-locked").to_owned()),
        Err(error) => Err(error.to_string()),
    }
}

/// 文件树操作只在持锁期间触碰磁盘，返回后可安全进入改链等后续操作。
/// 跨目录移动先按固定顺序取得所有相关锁，同一目录只加一次。
pub(in crate::app) fn with_write_locks<'a, T>(
    roots: impl IntoIterator<Item = &'a Path>,
    write: impl FnOnce() -> io::Result<T>,
) -> io::Result<T> {
    let roots: std::collections::BTreeSet<_> = roots.into_iter().collect();
    let _locks = roots
        .into_iter()
        .map(|root| acquire_workspace_write_lock(Some(root)).map_err(io::Error::other))
        .collect::<io::Result<Vec<_>>>()?;
    write()
}

/// 已指定工作区时，路径不属于该目录必须报错，不能退回无锁写入。
pub(crate) fn acquire_path_write_lock(
    workspace_root: Option<&Path>,
    path: &Path,
) -> Result<Option<plinth_config::WorkspaceLock>, String> {
    let Some(root) = workspace_root else {
        return Ok(None);
    };
    let layout = plinth_config::WorkspaceLayout::new(root);
    if layout.normalize_relative(path).is_none() {
        return Err(t!("workspace-replace-all-changed").to_owned());
    }
    acquire_workspace_write_lock(Some(root))
}

/// 覆盖未打开的笔记前必须能从本机历史读回原文。
pub(crate) fn record_pre_write_snapshot(
    history_root: Option<&Path>,
    path: &Path,
    before: &str,
) -> io::Result<()> {
    let root = history_root.ok_or_else(|| io::Error::other(t!("workspace-history-unavailable")))?;
    let now_ms = web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    super::local_history::ensure_snapshot(root, path, before.as_bytes(), now_ms)
        .map(drop)
        .map_err(|e| {
            io::Error::new(
                e.kind(),
                t!("workspace-history-required", error = e.to_string()),
            )
        })
}

/// 替换未打开文件中的匹配：在真正落盘前写入本地版本历史快照，并经 `Document::save` 原子写回。
///
/// 调用方应已为所属工作区持有写入锁（单文件调用请用 [`replace_in_closed_file_locked`]）。
pub(crate) fn replace_in_closed_file(
    path: &Path,
    history_root: Option<&Path>,
    query: &Query,
    replacement: &str,
    matches: &[LineMatch],
    source: SearchVersion,
) -> Result<usize, String> {
    // 搜索允许浏览文件链接，批量写回不能借链接越过原搜索目录和锁。
    if plinth_backend::fs::is_symlink(path) || plinth_editor::canonical_path(path) != path {
        return Err(t!("editor-original-changed").to_owned());
    }
    let mut doc = Document::open(DocumentId(u64::MAX), path.to_path_buf())
        .map_err(|e| Into::<Unsupported>::into(e).to_string())?;
    if matches!(source, SearchVersion::Buffer(_)) || !source.matches(&doc) {
        return Err(t!("workspace-replace-stale").to_owned());
    }
    let before_rope = doc.text().rope().cloned();
    let count = plinth_editor::replace_in_document(&mut doc, query, replacement, matches)
        .map_err(str::to_owned)?;

    if count > 0 {
        let before = before_rope.ok_or_else(|| t!("workspace-history-unavailable").to_owned())?;
        record_pre_write_snapshot(history_root, path, &before.to_string())
            .map_err(|e| e.to_string())?;
        doc.save().map_err(|e| e.to_string())?;
    }

    Ok(count)
}

/// 获取工作区写入锁后替换单个未打开文件中的匹配，并记录替换前本地历史快照。
pub(crate) fn replace_in_closed_file_locked(
    path: &Path,
    workspace_root: Option<&Path>,
    history_root: Option<&Path>,
    query: &Query,
    replacement: &str,
    matches: &[LineMatch],
    source: SearchVersion,
) -> Result<usize, String> {
    let _lock = acquire_path_write_lock(workspace_root, path)?;
    replace_in_closed_file(path, history_root, query, replacement, matches, source)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("plinth-note-io-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        plinth_config::files::canonicalize(dir).unwrap()
    }

    #[test]
    fn read_note_file_decodes_gbk_and_utf16_and_rejects_oversized_or_binary() {
        let dir = temp_dir("decode");

        let gbk = plinth_editor::encoding::CHOICES[5].0;
        let gbk_path = dir.join("gbk.md");
        let gbk_text = "中文双链 [[Old]] 与笔记内容，用于可靠触发编码探测\n";
        let gbk_bytes = plinth_editor::encoding::encode(gbk_text, gbk).unwrap();
        std::fs::write(&gbk_path, &gbk_bytes).unwrap();
        let gbk_note = read_note_file(&gbk_path, MAX_NOTE_SCAN_BYTES).unwrap();
        assert_eq!(gbk_note.text, gbk_text);
        assert!(matches!(gbk_note.encoding, Encoding::Legacy(_)));
        assert_eq!(gbk_note.revision, FileRevision::of(&gbk_bytes));

        let utf16_path = dir.join("utf16.md");
        let utf16_text = "# 标题\nSee [[Old]]\n";
        let utf16_bytes = plinth_editor::encoding::encode(utf16_text, Encoding::Utf16Le).unwrap();
        std::fs::write(&utf16_path, &utf16_bytes).unwrap();
        let utf16_note = read_note_file(&utf16_path, MAX_NOTE_SCAN_BYTES).unwrap();
        assert_eq!(utf16_note.text, utf16_text);
        assert_eq!(utf16_note.encoding, Encoding::Utf16Le);
        assert_eq!(utf16_note.revision, FileRevision::of(&utf16_bytes));

        let big_path = dir.join("big.md");
        std::fs::write(&big_path, "abcdef").unwrap();
        assert!(matches!(
            read_note_file(&big_path, 4),
            Err(NoteReadError::TooLarge)
        ));

        let bin_path = dir.join("bin.md");
        std::fs::write(&bin_path, b"\x00\x01\x02\x03\x00\x04\x05\x00").unwrap();
        assert!(matches!(
            read_note_file(&bin_path, MAX_NOTE_SCAN_BYTES),
            Err(NoteReadError::Binary)
        ));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn closed_replace_keeps_large_and_non_utf8_originals_recoverable() {
        let dir = temp_dir("large-replace");
        let history = dir.join("history");
        let query = Query {
            text: "hello".into(),
            case_sensitive: true,
            ..Query::default()
        };
        let hit = LineMatch {
            line: 0,
            cols: 0..5,
            preview: "hello".into(),
            highlight: 0..5,
            multiline_digest: None,
        };
        for (name, encoding, body) in [
            ("large", Encoding::Utf8, "x".repeat(2 << 20)),
            ("utf16", Encoding::Utf16Le, "你好".to_string()),
            (
                "gbk",
                plinth_editor::encoding::CHOICES[5].0,
                "中文正文引用与上下文，确保编码探测器准确识别中文编码".to_string(),
            ),
        ] {
            let note = dir.join(format!("{name}.md"));
            let before = format!("hello\n{body}\n");
            std::fs::write(
                &note,
                plinth_editor::encoding::encode(&before, encoding).unwrap(),
            )
            .unwrap();
            assert_eq!(
                replace_in_closed_file(
                    &note,
                    Some(&history),
                    &query,
                    "hi",
                    std::slice::from_ref(&hit),
                    SearchVersion::Disk(FileRevision::of(&std::fs::read(&note).unwrap())),
                ),
                Ok(1)
            );
            let snaps = super::super::local_history::list_snapshots(&history, &note);
            assert_eq!(snaps.len(), 1);
            assert_eq!(std::fs::read_to_string(&snaps[0].path).unwrap(), before);
            assert_eq!(
                std::fs::read(&note).unwrap(),
                plinth_editor::encoding::encode(&before.replace("hello", "hi"), encoding).unwrap()
            );
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn replace_in_closed_file_records_pre_write_history_and_respects_workspace_lock() {
        let dir = temp_dir("replace-guard");
        let ws = dir.join("ws");
        let history = dir.join("history");
        std::fs::create_dir_all(&ws).unwrap();
        let note = ws.join("note.md");
        std::fs::write(&note, "hello world\n").unwrap();

        let query = Query {
            text: "hello".into(),
            case_sensitive: true,
            ..Query::default()
        };
        let matches = vec![LineMatch {
            line: 0,
            cols: 0..5,
            preview: "hello world".into(),
            highlight: 0..5,
            multiline_digest: None,
        }];

        let source = SearchVersion::Disk(FileRevision::of(b"hello world\n"));
        let layout = plinth_config::WorkspaceLayout::new(&ws);
        let held = layout.try_acquire_lock().unwrap().unwrap();
        let locked_err = replace_in_closed_file_locked(
            &note,
            Some(&ws),
            Some(&history),
            &query,
            "hi",
            &matches,
            source,
        )
        .unwrap_err();
        assert!(!locked_err.is_empty());
        assert_eq!(std::fs::read_to_string(&note).unwrap(), "hello world\n");
        assert!(super::super::local_history::list_snapshots(&history, &note).is_empty());
        drop(held);

        let bucket = plinth_config::local_history::snapshot_dir(&history, &note);
        std::fs::create_dir_all(&history).unwrap();
        std::fs::write(&bucket, "blocked").unwrap();
        for root in [None, Some(history.as_path())] {
            assert!(replace_in_closed_file(&note, root, &query, "hi", &matches, source).is_err());
            assert_eq!(std::fs::read_to_string(&note).unwrap(), "hello world\n");
        }
        std::fs::remove_file(&bucket).unwrap();

        record_pre_write_snapshot(Some(&history), &note, "hello world\n").unwrap();
        let replaced = replace_in_closed_file_locked(
            &note,
            Some(&ws),
            Some(&history),
            &query,
            "hi",
            &matches,
            source,
        )
        .unwrap();
        assert_eq!(replaced, 1);
        assert_eq!(std::fs::read_to_string(&note).unwrap(), "hi world\n");

        let snaps = super::super::local_history::list_snapshots(&history, &note);
        assert_eq!(snaps.len(), 1);
        assert_eq!(
            super::super::local_history::read_snapshot(&snaps[0]).as_deref(),
            Some("hello world\n")
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
