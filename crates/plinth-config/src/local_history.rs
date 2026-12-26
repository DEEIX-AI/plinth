//! 本机快照目录。旧版本只保存了路径摘要，因此移动目录时要按子文件还原原路径。

use std::io;
use std::path::{Path, PathBuf};

use plinth_backend::fs;

/// 与 v0.0.8 的路径散列保持一致，不能换成通用 FNV 乘数。
fn bucket(path: &Path) -> String {
    let text = path.to_string_lossy();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in text.as_bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x1000_0000_01b3);
    }
    format!("{hash:016x}")
}

/// 历史副本必须保存在工作区之外。首次创建目录前先解析最近的已有祖先，
/// 避免通过父级软链把历史副本放进笔记目录。
///
/// # Errors
///
/// 路径指向工作区内部或不能安全解析时返回错误。
pub fn validate_root(root: &Path, workspace: &Path) -> io::Result<()> {
    let workspace = crate::files::canonicalize(workspace)?;
    let check = |path: &Path| {
        if path.starts_with(&workspace) {
            Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "history must be outside the workspace",
            ))
        } else {
            Ok(())
        }
    };
    check(root)?;
    for ancestor in root.ancestors() {
        match crate::files::canonicalize(ancestor) {
            Ok(path) => return check(&path),
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::NotFound.into())
}

/// 当前文件的本机版本历史目录。
pub fn snapshot_dir(root: &Path, file: &Path) -> PathBuf {
    let normalized: PathBuf =
        crate::files::canonicalize(file).unwrap_or_else(|_| file.components().collect());
    root.join(bucket(&normalized))
}

/// 独占创建本机恢复副本并等待内容落盘。调用方负责保护历史目录。
///
/// # Errors
///
/// 文件已存在、创建、写入或同步失败时返回错误。
pub fn create_snapshot(path: &Path, bytes: &[u8]) -> io::Result<()> {
    #[cfg(target_arch = "wasm32")]
    return fs::create_new(path, bytes);
    #[cfg(not(target_arch = "wasm32"))]
    {
        use io::Write;
        let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let (temp, mut file) = plinth_backend::local::create_temporary(parent, "history", true)?;
        let result = file
            .write_all(bytes)
            .and_then(|()| plinth_backend::local::sync_file(&file));
        drop(file);
        let result = result.and_then(|()| fs::rename_no_replace(&temp, path));
        if result.is_err() {
            let _ = fs::remove_file(temp);
        } else {
            plinth_backend::local::sync_dir(parent);
        }
        result
    }
}

fn present(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if fs::is_absent(&e) => Ok(false),
        Err(e) => Err(e),
    }
}

fn move_bucket(root: &Path, from: &Path, to: &Path) -> io::Result<()> {
    let source = root.join(bucket(from));
    let key = bucket(to);
    let target = root.join(&key);
    if source == target {
        return Ok(());
    }
    let has_source = present(&source)?;
    // 被复用的目标名可能保留另一篇笔记的版本。整目录归档，避免混入或覆盖同毫秒的快照。
    if present(&target)? {
        for seq in 1_u64.. {
            let archive = root.join(format!("archive-{key}-{seq}"));
            match fs::create_dir(&archive) {
                Ok(()) => {
                    fs::rename_no_replace(&target, archive.join("snapshots"))?;
                    break;
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
    }
    if has_source {
        fs::rename_no_replace(source, target)?;
    }
    Ok(())
}

/// 文件系统移动成功后调用一次。传入移动前后的规范路径，原路径不能在改名后重新解析。
/// 只遍历移动后的目录，不跟随符号链接。某个子项失败时仍迁移其余文件。
///
/// # Errors
///
/// 无法列出目录或移动快照时返回首个错误。
pub fn relocate(root: &Path, from: &Path, to: &Path) -> io::Result<()> {
    if from == to {
        return Ok(());
    }
    match fs::metadata(root) {
        Ok(meta) if meta.is_dir() => crate::files::ensure_private_dir(root)?,
        Ok(_) => return Err(io::ErrorKind::NotADirectory.into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    }
    let meta = fs::symlink_metadata(to)?;
    if !meta.is_dir() {
        return if meta.is_file() {
            move_bucket(root, from, to)
        } else {
            Ok(())
        };
    }
    let mut pending = vec![to.to_path_buf()];
    let mut failure = None;
    while let Some(dir) = pending.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) => {
                failure.get_or_insert(e);
                continue;
            }
        };
        for entry in entries {
            let result = entry.and_then(|item| {
                let path = item.path();
                match item.kind {
                    fs::Kind::Dir => pending.push(path),
                    fs::Kind::File => {
                        if let Ok(suffix) = path.strip_prefix(to) {
                            move_bucket(root, &from.join(suffix), &path)?;
                        }
                    }
                    _ => {}
                }
                Ok(())
            });
            if let Err(e) = result {
                failure.get_or_insert(e);
            }
        }
    }
    failure.map_or(Ok(()), Err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_dir_normalizes_separators_when_file_is_absent() {
        let root = Path::new("history-root");
        let joined = Path::new("missing").join("nested").join("note.md");
        assert_eq!(
            snapshot_dir(root, &joined),
            snapshot_dir(root, Path::new("missing/./nested/note.md"))
        );
    }
}
