//! 工作区和热退出共用锁协议。回收者持锁 unlink，等待者在取得锁后验证路径。

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::Path;

use super::ensure_private_dir;

fn open(path: &Path, create: bool) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(create);
    #[cfg(unix)]
    {
        use rustix::fs::OFlags;
        use std::os::unix::fs::OpenOptionsExt;
        options
            .mode(0o600)
            .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32);
    }
    #[cfg(windows)]
    if create {
        // 打开到获得锁之间也不允许删除。清理者的句柄保留默认的 FILE_SHARE_DELETE。
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(0x1 | 0x2);
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(file)
}

fn current(file: &File, path: &Path) -> io::Result<bool> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let held = file.metadata()?;
        match path.symlink_metadata() {
            Ok(named) => Ok((held.dev(), held.ino()) == (named.dev(), named.ino())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }
    #[cfg(not(unix))]
    {
        let _ = file;
        if !path.symlink_metadata()?.is_file() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(true)
    }
}

/// 打开并独占锁文件。非阻塞模式下，锁被占用时返回 `Ok(None)`。
///
/// # Errors
///
/// 返回打开文件、加锁或核实锁文件身份时发生的错误。
pub fn lock_file(path: &Path, blocking: bool) -> io::Result<Option<File>> {
    loop {
        let file = open(path, true)?;
        if blocking {
            file.lock()?;
        } else {
            match file.try_lock() {
                Ok(()) => {}
                Err(TryLockError::WouldBlock) => return Ok(None),
                Err(TryLockError::Error(err)) => return Err(err),
            }
        }
        // flock 保护 inode 而非文件名。等待期间若被回收，必须放弃旧句柄重新打开。
        if current(&file, path)? {
            return Ok(Some(file));
        }
    }
}

fn recognized(name: &str) -> bool {
    let Some(key) = name.strip_suffix(".lock") else {
        return false;
    };
    (key.len() == 16 && key.bytes().all(|b| b.is_ascii_hexdigit()))
        || key
            .strip_prefix("history-")
            .is_some_and(|id| id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit()))
        || key == "empty"
        || numbered_slot(key)
}

fn numbered_slot(key: &str) -> bool {
    key.strip_prefix("empty-")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

// 目录不可读或是链接时保留锁。热退出可以留下空锁和包含未保存正文的目录。
fn slot_empty(slot: &Path) -> bool {
    match slot.symlink_metadata() {
        Ok(meta) => meta.is_dir() && fs::read_dir(slot).is_ok_and(|mut it| it.next().is_none()),
        Err(err) => err.kind() == io::ErrorKind::NotFound,
    }
}

fn backup_lock_unused(dir: &Path, path: &Path) -> bool {
    if !slot_empty(&path.with_extension("")) {
        return false;
    }
    // 恢复任何无目录窗口的草稿，都要先取得第 0 个槽位的锁。
    if path.file_name().is_some_and(|name| name == "empty.lock") {
        return fs::read_dir(dir).is_ok_and(|mut entries| {
            entries.all(|entry| {
                entry.is_ok_and(|e| {
                    !e.file_name().to_str().is_some_and(numbered_slot) || slot_empty(&e.path())
                })
            })
        });
    }
    true
}

fn reap(dir: &Path, eligible: impl Fn(&Path) -> bool) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry.file_name().to_str().is_some_and(recognized)
            || !entry.file_type().is_ok_and(|ty| ty.is_file())
        {
            continue;
        }
        let path = entry.path();
        // 探测前就跳过含草稿的槽位，避免恢复者将回收锁误认成其他窗口。
        // 持锁后再次确认，覆盖两次检查之间刚写完并释放的备份。
        if eligible(&path)
            && let Ok(file) = open(&path, false)
            && file.try_lock().is_ok()
            && file.metadata().is_ok_and(|m| m.len() == 0)
            && eligible(&path)
            && current(&file, &path).unwrap_or(false)
        {
            // 绝不能先解锁：另一进程可能已在同一 inode 上开始写入。
            let _ = fs::remove_file(&path);
        }
    }
}

/// 在启动时修正现存敏感目录的权限，并尽力回收空锁。不创建未使用的目录。
pub fn maintain_storage() {
    for dir in [
        super::history_dir(),
        super::local_history_dir(),
        super::discarded_drafts_dir(),
        super::logs_dir(),
    ]
    .into_iter()
    .flatten()
    {
        if dir.is_dir() {
            let _ = ensure_private_dir(&dir);
        }
    }
    if let Some(dir) = super::locks_dir()
        && dir.is_dir()
        && super::prepare_locks_dir(&dir).is_ok()
    {
        reap(&dir, |_| true);
    }
    if let Some(dir) = super::backups_dir()
        && dir.is_dir()
        && ensure_private_dir(&dir).is_ok()
    {
        reap(&dir, |path| backup_lock_unused(&dir, path));
    }
}

#[cfg(test)]
#[test]
fn reaping_rechecks_the_backup_slot_after_locking() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let path = dir.join("1234567890abcdef.lock");
    let slot = path.with_extension("");
    fs::write(&path, []).unwrap();
    reap(dir, |candidate| {
        let unused = backup_lock_unused(dir, candidate);
        if !slot.exists() {
            // 另一个窗口在预检后、加锁前写完备份并释放了锁。
            fs::create_dir(&slot).unwrap();
            fs::write(slot.join("draft"), "draft").unwrap();
        }
        unused
    });
    assert!(path.is_file());
    fs::remove_file(slot.join("draft")).unwrap();
    reap(dir, |candidate| backup_lock_unused(dir, candidate));
    assert!(!path.exists());
}

#[cfg(all(test, unix))]
#[test]
fn waiter_opened_before_reaping_cannot_use_the_unlinked_inode() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("empty-1.lock");
    let old = open(&path, true).unwrap();
    reap(dir.path(), |_| true);
    let owner = lock_file(&path, false).unwrap().unwrap();
    old.try_lock().unwrap();
    assert!(!current(&old, &path).unwrap());
    assert!(current(&owner, &path).unwrap());
    assert!(lock_file(&path, false).unwrap().is_none());
}
