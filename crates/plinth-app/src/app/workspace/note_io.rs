//! 工作区笔记的统一安全读守卫与批量写回守卫。
//!
//! 后台索引、双链改写与全局替换都经由本模块读写磁盘笔记，确保：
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
    /// 仅磁盘扫描可以授权关闭文件的写回。内存稿件关闭后必须重新扫描。
    pub(super) source: Option<plinth_backend::fs::Metadata>,
}

impl LoadedNote {
    /// 是否存在无法无损解码的字节（只读，不得用于写回）。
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
        let validate_source = |path: &Path| {
            let info = plinth_backend::fs::symlink_metadata(path)?;
            if Some(info) != self.source {
                return Err(io::Error::other(t!("editor-original-changed")));
            }
            self.revision.verify_at(path, info)
        };
        check_path(path)?;
        validate_source(path)?;
        let snapshot = record_pre_write_snapshot(history_root, path, &self.text, self.revision)?;
        let options = SaveOptions {
            remote_version: self
                .source
                .map(|metadata| (metadata, self.revision.sha256())),
            before_publish: Some(&|path| {
                check_path(path)?;
                snapshot.verify().map_err(history_error)?;
                validate_source(path)
            }),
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
    let mut bytes = Vec::with_capacity(meta.len.min(max_bytes) as usize);
    plinth_backend::fs::read_checked(path, meta, &mut bytes).map_err(NoteReadError::Io)?;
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
        source: Some(meta),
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
    lock_for_save(workspace_root, None).map_err(lock_message)
}

/// 后台传输等待工作区写锁的上限与轮询间隔。
const TRANSFER_LOCK_WAIT: std::time::Duration = std::time::Duration::from_secs(5);
const TRANSFER_LOCK_POLL: std::time::Duration = std::time::Duration::from_millis(20);

/// 为后台复制/传输获取工作区写入锁；若暂时被占用则带可取消退避重试。
pub(crate) fn acquire_workspace_write_lock_wait(
    workspace_root: Option<&Path>,
    copying: &plinth_editor::Copying,
) -> Result<Option<plinth_config::WorkspaceLock>, String> {
    acquire_workspace_write_lock_with_wait(
        workspace_root,
        copying,
        TRANSFER_LOCK_WAIT,
        TRANSFER_LOCK_POLL,
    )
}

fn acquire_workspace_write_lock_with_wait(
    workspace_root: Option<&Path>,
    copying: &plinth_editor::Copying,
    timeout: std::time::Duration,
    poll: std::time::Duration,
) -> Result<Option<plinth_config::WorkspaceLock>, String> {
    let deadline = web_time::Instant::now() + timeout;
    loop {
        match lock_for_save(workspace_root, None) {
            Ok(lock) => return Ok(lock),
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                if copying.is_cancelled() || web_time::Instant::now() >= deadline {
                    return Err(lock_message(err));
                }
                std::thread::sleep(poll);
            }
            Err(err) => return Err(lock_message(err)),
        }
    }
}

fn lock_message(error: io::Error) -> String {
    if error.kind() == io::ErrorKind::WouldBlock {
        t!("workspace-save-locked").to_owned()
    } else {
        error.to_string()
    }
}

/// 没有所属工作区或调用方持有对应的写锁时，无须重复加锁。
pub(super) fn lock_for_save(
    root: Option<&Path>,
    held: Option<&plinth_config::WorkspaceLock>,
) -> io::Result<Option<plinth_config::WorkspaceLock>> {
    let Some(root) = root else { return Ok(None) };
    let layout = plinth_config::WorkspaceLayout::new(root);
    if held.is_some_and(|lock| layout.lock_path().as_deref() == Some(lock.path())) {
        return Ok(None);
    }
    layout.try_write_lock().map(Some)
}

/// 文件树操作只在持锁期间触碰磁盘，返回后可安全进入改链等后续操作。
/// 跨目录移动先按固定顺序取得所有相关锁，同一目录只加一次。
pub(in crate::app) fn with_write_locks<'a, T>(
    roots: impl IntoIterator<Item = &'a Path>,
    write: impl FnOnce() -> io::Result<T>,
) -> io::Result<T> {
    let _locks = plinth_config::WorkspaceLayout::try_write_locks(roots)
        .map_err(|e| io::Error::other(lock_message(e)))?;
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
    layout.try_write_lock().map(Some).map_err(lock_message)
}

fn history_error(error: io::Error) -> io::Error {
    io::Error::new(
        error.kind(),
        t!("workspace-history-required", error = error.to_string()),
    )
}

/// 直接保存磁盘字节。旧编码可能存在多种等价表示，重新编码无法保证还原原件。
fn record_pre_write_snapshot(
    history_root: Option<&Path>,
    path: &Path,
    before: &str,
    revision: FileRevision,
) -> io::Result<super::local_history::Snapshot> {
    use plinth_backend::fs;
    let root = history_root.ok_or_else(|| io::Error::other(t!("workspace-history-unavailable")))?;
    let now_ms = web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    let text = before.as_bytes();
    let mut bytes = Vec::new();
    let original = if FileRevision::of(text) == revision {
        None
    } else {
        let info = fs::symlink_metadata(path).map_err(history_error)?;
        if info.len > plinth_editor::LARGE_FILE {
            return Err(history_error(io::ErrorKind::FileTooLarge.into()));
        }
        fs::read_checked(path, info, &mut bytes).map_err(history_error)?;
        if FileRevision::of(&bytes) != revision {
            return Err(io::Error::other(t!("editor-original-changed")));
        }
        Some((bytes.as_slice(), revision))
    };
    super::local_history::store_snapshot(root, path, text, original, now_ms).map_err(history_error)
}

/// 替换未打开文件中的匹配：在真正落盘前写入本地版本历史快照，并在最终发布时复核副本。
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
    if plinth_backend::is_workspace_metadata(path)
        || plinth_backend::fs::is_symlink(path)
        || plinth_editor::canonical_path(path) != path
    {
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
        let revision = doc
            .disk_revision()
            .ok_or_else(|| t!("workspace-replace-stale").to_owned())?;
        let snapshot = record_pre_write_snapshot(history_root, path, &before.to_string(), revision)
            .map_err(|e| e.to_string())?;
        publish_closed_replacement(&mut doc, path, &snapshot).map_err(|e| e.to_string())?;
    }

    Ok(count)
}

fn publish_closed_replacement(
    doc: &mut Document,
    path: &Path,
    snapshot: &super::local_history::Snapshot,
) -> io::Result<()> {
    doc.save_with_check(|target| {
        if target != path {
            return Err(io::Error::other(t!("editor-original-changed")));
        }
        snapshot.verify().map_err(history_error)
    })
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

    #[cfg(unix)]
    #[test]
    fn convergence_aliases_share_one_lock_and_release_it_after_a_failed_operation() {
        let parent = temp_dir("alias");
        let root = parent.join("real");
        let alias = parent.join("alias");
        std::fs::create_dir(&root).unwrap();
        std::os::unix::fs::symlink(&root, &alias).unwrap();
        let held = plinth_config::WorkspaceLayout::new(&root);
        let result = with_write_locks([root.as_path(), alias.as_path()], || {
            assert!(held.try_acquire_lock()?.is_none());
            Err::<(), _>(io::Error::other("operation failed"))
        });
        assert_eq!(result.unwrap_err().to_string(), "operation failed");
        assert!(held.try_acquire_lock().unwrap().is_some());
        std::fs::remove_dir_all(parent).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn convergence_rewrite_rejects_same_bytes_on_a_replaced_file() {
        let root = temp_dir("replace-identity");
        let path = root.join("note.md");
        std::fs::write(&path, "before").unwrap();
        let note = read_complete_note(&path).unwrap();
        std::fs::rename(&path, root.join("earlier.md")).unwrap();
        std::fs::write(&path, "before").unwrap();
        let result =
            note.write_if_unchanged(&path, "after", Some(&root.join("history")), |_| Ok(()));
        assert_eq!(std::fs::read(&path).unwrap(), b"before");
        assert!(result.is_err());
        assert!(!root.join("history").exists());
        std::fs::remove_dir_all(root).unwrap();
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

    fn has_original(bucket: &Path, bytes: &[u8]) -> bool {
        std::fs::read_dir(bucket)
            .unwrap()
            .any(|entry| std::fs::read(entry.unwrap().path()).is_ok_and(|copy| copy == bytes))
    }

    #[test]
    fn acceptance_batch_keeps_identical_text_with_distinct_disk_encodings() {
        let dir = temp_dir("batch-encodings");
        let root = dir.join("history");
        let note = dir.join("note.md");
        let text = "hello\r\n中文正文引用与上下文，确保编码探测器准确识别中文编码\n";
        let mut versions = Vec::new();
        for encoding in [
            Encoding::Utf8,
            Encoding::Utf8Bom,
            Encoding::Utf16Le,
            plinth_editor::encoding::CHOICES[5].0,
        ] {
            let original = plinth_editor::encoding::encode(text, encoding).unwrap();
            std::fs::write(&note, &original).unwrap();
            let loaded = read_complete_note(&note).unwrap();
            assert_eq!(loaded.text, text);
            loaded
                .write_if_unchanged(&note, "edited\n", Some(&root), |_| Ok(()))
                .unwrap();
            assert_eq!(
                std::fs::read(&note).unwrap(),
                plinth_editor::encoding::encode("edited\n", encoding).unwrap()
            );
            let snaps = super::super::local_history::list_snapshots(&root, &note);
            assert_eq!(
                super::super::local_history::read_snapshot(&snaps[0]).as_deref(),
                Some(text)
            );
            versions.push(original);
            let bucket = plinth_config::local_history::snapshot_dir(&root, &note);
            assert!(
                versions.iter().all(|v| has_original(&bucket, v)),
                "missing original for {encoding:?}"
            );
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn acceptance_batch_refuses_a_damaged_reused_snapshot_at_publish() {
        let dir = temp_dir("batch-invalid");
        let root = dir.join("history");
        let note = dir.join("note.md");
        let original = b"hello\r\nworld\n";
        std::fs::write(&note, original).unwrap();
        assert!(super::super::local_history::record_snapshot(
            &root, &note, original, 12
        ));
        let path = super::super::local_history::list_snapshots(&root, &note)[0]
            .path
            .clone();
        let loaded = read_complete_note(&note).unwrap();
        let prepared = std::cell::Cell::new(false);
        let result = loaded.write_if_unchanged(&note, "edited", Some(&root), |_| {
            if prepared.replace(true) {
                let stamp = path.metadata()?.modified()?;
                std::fs::write(&path, vec![b'!'; original.len()])?;
                std::fs::File::options()
                    .write(true)
                    .open(&path)?
                    .set_modified(stamp)?;
            }
            Ok(())
        });
        assert_eq!(std::fs::read(path).unwrap(), vec![b'!'; original.len()]);
        assert!(result.is_err());
        assert_eq!(std::fs::read(&note).unwrap(), original);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn acceptance_batch_refuses_a_missing_original_even_when_text_history_survives() {
        let dir = temp_dir("batch-missing");
        let root = dir.join("history");
        let note = dir.join("note.md");
        let text = "hello\r\n你好\n";
        let original = plinth_editor::encoding::encode(text, Encoding::Utf16Le).unwrap();
        std::fs::write(&note, &original).unwrap();
        let bucket = plinth_config::local_history::snapshot_dir(&root, &note);
        let loaded = read_complete_note(&note).unwrap();
        let result = loaded.write_if_unchanged(&note, "edited", Some(&root), |_| {
            if bucket.is_dir() {
                for entry in std::fs::read_dir(&bucket)? {
                    let path = entry?.path();
                    if std::fs::read(&path)? == original {
                        std::fs::rename(path, dir.join("moved"))?;
                    }
                }
            }
            Ok(())
        });
        assert!(has_original(&bucket, text.as_bytes()));
        assert!(result.is_err());
        assert_eq!(std::fs::read(&note).unwrap(), original);
        assert_eq!(std::fs::read(dir.join("moved")).unwrap(), original);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn acceptance_closed_replacement_rejects_replaced_original_and_keeps_the_edit() {
        let dir = temp_dir("closed-replacement-identity");
        let root = dir.join("history");
        let note = dir.join("note.md");
        let text = "hello\r\n";
        let original = plinth_editor::encoding::encode(text, Encoding::Utf8Bom).unwrap();
        std::fs::write(&note, &original).unwrap();
        let mut doc = Document::open(DocumentId(1), note.clone()).unwrap();
        doc.execute(plinth_editor::Command::Insert("edited ".into()), 10, 4);
        let snapshot =
            record_pre_write_snapshot(Some(&root), &note, text, doc.disk_revision().unwrap())
                .unwrap();
        let bucket = plinth_config::local_history::snapshot_dir(&root, &note);
        let raw = std::fs::read_dir(&bucket)
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| std::fs::read(p).unwrap() == original)
            .unwrap();
        let stamp = raw.metadata().unwrap().modified().unwrap();
        std::fs::rename(&raw, dir.join("old")).unwrap();
        std::fs::write(&raw, &original).unwrap();
        std::fs::File::options()
            .write(true)
            .open(&raw)
            .unwrap()
            .set_modified(stamp)
            .unwrap();
        assert!(publish_closed_replacement(&mut doc, &note, &snapshot).is_err());
        assert!(doc.is_dirty() && !doc.in_conflict());
        assert_eq!(std::fs::read(&note).unwrap(), original);
        let fresh =
            record_pre_write_snapshot(Some(&root), &note, text, doc.disk_revision().unwrap())
                .unwrap();
        publish_closed_replacement(&mut doc, &note, &fresh).unwrap();
        assert!(!doc.is_dirty());
        assert_eq!(
            std::fs::read(&note).unwrap(),
            b"\xef\xbb\xbfedited hello\r\n"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn acceptance_closed_replace_keeps_large_and_non_utf8_originals_recoverable() {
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
            ("bom", Encoding::Utf8Bom, "你好".to_string()),
            ("utf16", Encoding::Utf16Le, "你好".to_string()),
            (
                "gbk",
                plinth_editor::encoding::CHOICES[5].0,
                "中文正文引用与上下文，确保编码探测器准确识别中文编码".to_string(),
            ),
        ] {
            let note = dir.join(format!("{name}.md"));
            let before = format!("hello\r\n{body}\n");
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
            let bucket = plinth_config::local_history::snapshot_dir(&history, &note);
            assert!(
                has_original(
                    &bucket,
                    &plinth_editor::encoding::encode(&before, encoding).unwrap()
                ),
                "missing original for {name}"
            );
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

        record_pre_write_snapshot(
            Some(&history),
            &note,
            "hello world\n",
            FileRevision::of(b"hello world\n"),
        )
        .unwrap();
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

    #[test]
    fn acquire_workspace_write_lock_wait_retries_cancels_and_times_out() {
        let dir = std::env::temp_dir().join(format!(
            "plinth-note-io-lock-wait-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let layout = plinth_config::WorkspaceLayout::new(&dir);

        // 1. Lock released after ~40ms succeeds.
        let held = layout.try_write_lock().unwrap();
        let releaser = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(40));
            drop(held);
        });
        let copying = plinth_editor::Copying::default();
        let acquired = acquire_workspace_write_lock_with_wait(
            Some(&dir),
            &copying,
            std::time::Duration::from_millis(500),
            std::time::Duration::from_millis(10),
        );
        releaser.join().unwrap();
        assert!(acquired.unwrap().is_some());

        // 2. Cancelled while lock is held exits promptly with Err.
        let held = layout.try_write_lock().unwrap();
        let copying = std::sync::Arc::new(plinth_editor::Copying::default());
        let cancel_handle = std::sync::Arc::clone(&copying);
        let canceller = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(25));
            cancel_handle.cancel();
        });
        let start = web_time::Instant::now();
        let err = acquire_workspace_write_lock_with_wait(
            Some(&dir),
            &copying,
            std::time::Duration::from_secs(2),
            std::time::Duration::from_millis(10),
        );
        canceller.join().unwrap();
        assert!(err.is_err());
        assert!(copying.is_cancelled());
        assert!(start.elapsed() < std::time::Duration::from_millis(500));

        // 3. Timeout returns lock error message.
        let copying = plinth_editor::Copying::default();
        let err = acquire_workspace_write_lock_with_wait(
            Some(&dir),
            &copying,
            std::time::Duration::from_millis(60),
            std::time::Duration::from_millis(10),
        )
        .unwrap_err();
        assert_eq!(err, t!("workspace-save-locked"));
        drop(held);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
