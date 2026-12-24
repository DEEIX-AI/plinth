//! 本机文件保存：通常改名替换，原地更新前先保存旧正文。

#[cfg(not(target_arch = "wasm32"))]
use std::borrow::Cow;
use std::fmt;
use std::io::{self, Write};
use std::path::Path;

#[cfg(not(target_arch = "wasm32"))]
use super::{create_temporary, replace_file, sync_dir, sync_file};
use crate::meta::Metadata;

/// UTF-8 的字节序标记。
#[cfg(not(target_arch = "wasm32"))]
const UTF8_BOM: [u8; 3] = [0xEF, 0xBB, 0xBF];
/// 写入时的缓冲区大小（字节，1 MiB）：内容按片段写出，缓冲区合并小片段，减少系统调用次数。
#[cfg(not(target_arch = "wasm32"))]
const BUFFER: usize = 1 << 20;

/// 替换已有文件之前的回调，参数依次为目标文件和写好的临时文件。
pub type BeforeReplace<'a> = &'a dyn Fn(&Path, &Path) -> io::Result<()>;

/// A destination check that runs immediately before publishing an atomic save.
pub type BeforePublish<'a> = &'a dyn Fn(&Path) -> io::Result<()>;

/// 保存文件的选项。
#[derive(Clone, Copy, Default)]
pub struct SaveOptions<'a> {
    /// 仅创建新文件，最终发布时仍须拒绝所有已有目录项，包括链接。
    pub create_new: bool,
    /// 远端覆盖所依据的元数据和原始字节 SHA-256。未指定时由服务端在上传前采集。
    /// 本机仍使用发布前的回调复核版本，排他新建不接受已有版本。
    pub remote_version: Option<(Metadata, [u8; 32])>,
    /// 是否先写入 UTF-8 的字节序标记。
    pub bom: bool,
    /// 是否全部内容都在内存中：为真时，改名替换不可行或会改变文件属性的情况改为原地写入；
    /// 为假时内容引用着目标文件本身（大文件的片段），无法原地写入，这些情况返回错误。
    pub in_memory: bool,
    /// 是否在目标已存在且 `in_memory` 为真时直接原地写入：改名替换会丢失文件属性的文件系统使用。
    pub prefer_in_place: bool,
    /// 替换已有文件之前调用，用于把目标文件的属性复制到临时文件；返回错误时放弃保存。
    pub before_replace: Option<BeforeReplace<'a>>,
    /// Validate just before replacement, creation, or the first in-place write.
    pub before_publish: Option<BeforePublish<'a>>,
}

/// 保存文件失败的原因。
#[derive(Debug)]
pub enum SaveError {
    /// 目标文件只读。
    ReadOnly,
    /// 改名替换会改变文件的身份（有多个硬链接，或属主不是当前用户），而内容无法原地写入。
    IdentityWouldChange,
    /// 无法创建临时文件：重试后名字仍被占用。
    TemporaryFile,
    /// 准备写入期间，目标已被修改、移除或替换。
    Changed,
    /// 原地写入和回滚都失败，保留含有旧正文的独立文件。
    Recovery {
        /// 仍然可读的原始副本路径。
        path: std::path::PathBuf,
        /// 首次写入错误。
        error: io::Error,
    },
    /// 已尝试提交远端写入，但没有得到可确认结果的回执。不能据此认定原件未变。
    Unconfirmed(io::Error),
    /// 输入输出错误。
    Io(io::Error),
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReadOnly => f.write_str("the file is read-only"),
            Self::IdentityWouldChange => {
                f.write_str("replacing the file would change its identity")
            }
            Self::TemporaryFile => f.write_str("cannot create a temporary file"),
            Self::Changed => f.write_str("file changed during save"),
            Self::Recovery { path, error } => {
                write!(f, "{error}. Original saved at {}", path.display())
            }
            Self::Unconfirmed(error) => write!(
                f,
                "Remote save unconfirmed. Recheck the file before retrying: {error}"
            ),
            Self::Io(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for SaveError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) | Self::Unconfirmed(error) | Self::Recovery { error, .. } => {
                Some(error)
            }
            _ => None,
        }
    }
}

impl From<io::Error> for SaveError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// 把 `write` 写出的内容保存到本机文件 `path`，返回写入后的文件信息。
///
/// # Errors
///
/// 见 [`SaveError`]。
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn save_local(
    path: &Path,
    options: &SaveOptions<'_>,
    write: impl FnOnce(&mut dyn Write) -> io::Result<()>,
) -> Result<Metadata, SaveError> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .map_or(Cow::Borrowed("file"), |n| n.to_string_lossy());
    // 文件所在的目录可能已被删除（例如在文件树中删除了整个目录，而该文件的标签仍保留）：
    // 重新创建后再保存。
    let existing = if options.create_new {
        // 不跟随同名链接，也不能退回原地写入。最终仍由 rename_no_replace 排他发布。
        match std::fs::symlink_metadata(path) {
            Ok(_) => return Err(io::Error::from(io::ErrorKind::AlreadyExists).into()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        }
    } else {
        std::fs::create_dir_all(dir)?;
        match std::fs::metadata(path) {
            Ok(metadata) => Some(metadata),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        }
    };
    // `rename` 只检查目录的写权限，不检查目标文件的权限；目标文件只读时必须在此拒绝，
    // 否则该文件会被替换。
    if existing
        .as_ref()
        .is_some_and(|m| m.permissions().readonly())
    {
        return Err(SaveError::ReadOnly);
    }
    if let Some(initial) = &existing {
        let keep_identity = rename_changes_identity(initial);
        if options.in_memory && (options.prefer_in_place || keep_identity) {
            return write_in_place(path, initial, options, write);
        }
        if keep_identity {
            return Err(SaveError::IdentityWouldChange);
        }
    }
    // 临时文件名带随机后缀且只新建、不跟随符号链接（`create_new`）：目录其他用户也能写时，
    // 对方预先放一个同名的符号链接就能让保存写进链接指向的文件。
    let (tmp, file) = match create_temporary(dir, &name, existing.is_some()) {
        Ok(created) => created,
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Err(SaveError::TemporaryFile),
        Err(e) => return Err(e.into()),
    };
    let result = (|| -> Result<Metadata, SaveError> {
        let file = write_content(file, options.bom, write)?;
        if let Some(metadata) = &existing {
            // 临时文件新建时只给自己读写，写完再换成原文件的权限，写的过程中其他用户读不到内容。
            file.set_permissions(metadata.permissions())?;
            // 新文件的属组是当前用户的默认组（macOS 上是目录的属组），改回原文件的属组；当前用户
            // 不在该组里时系统拒绝，沿用新文件的属组。
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                let _ = std::os::unix::fs::fchown(&file, None, Some(metadata.gid()));
            }
            #[cfg(target_vendor = "apple")]
            copy_extended_attributes(path, &file);
            if let Some(before_replace) = options.before_replace {
                before_replace(path, &tmp)?;
            }
        }
        // 关闭之后再取文件信息：部分系统在关闭句柄时才更新修改时间。临时文件的名字是随机的，
        // 其他程序不会在此期间修改它；改名不改变文件信息。
        drop(file);
        let written = Metadata::from(&std::fs::metadata(&tmp)?);
        if let Some(before_publish) = options.before_publish {
            before_publish(path)?;
        }
        if let Some(initial) = &existing {
            // 属性复制和调用方的字节校验都可能耗时。最后复核原件和链接数。
            if !same_target(initial, &std::fs::metadata(path)?) {
                return Err(SaveError::Changed);
            }
            replace_file(&tmp, path)?;
        } else {
            // 名称在最后一次检查之后仍可能被占用。
            crate::fs::rename_no_replace(&tmp, path)?;
        }
        sync_dir(dir);
        Ok(written)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

#[cfg(not(target_arch = "wasm32"))]
fn same_target(initial: &std::fs::Metadata, current: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // 修改时间可被恢复，状态变更时间也要一致。
        if (initial.ctime(), initial.ctime_nsec()) != (current.ctime(), current.ctime_nsec()) {
            return false;
        }
    }
    Metadata::from(initial) == Metadata::from(current)
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn save_local(
    path: &Path,
    options: &SaveOptions<'_>,
    write: impl FnOnce(&mut dyn Write) -> io::Result<()>,
) -> Result<Metadata, SaveError> {
    crate::vfs::save(path, options, write)
}

/// 向 `file` 写入字节序标记（`bom` 为真时）和 `write` 写出的内容，同步到磁盘后返回该文件。
#[cfg(not(target_arch = "wasm32"))]
fn write_content(
    file: std::fs::File,
    bom: bool,
    write: impl FnOnce(&mut dyn Write) -> io::Result<()>,
) -> io::Result<std::fs::File> {
    let mut out = io::BufWriter::with_capacity(BUFFER, file);
    if bom {
        out.write_all(&UTF8_BOM)?;
    }
    write(&mut out)?;
    let file = out.into_inner().map_err(io::IntoInnerError::into_error)?;
    sync_file(&file)?;
    Ok(file)
}

/// 保留硬链接和属主。生成内容、建立恢复副本和最终检查均在首次改动原文件前完成。
/// 进程在原地写入期间被终止时，同目录的私有 .bak 仍保有旧正文。
#[cfg(not(target_arch = "wasm32"))]
fn write_in_place(
    path: &Path,
    expected: &std::fs::Metadata,
    options: &SaveOptions<'_>,
    write: impl FnOnce(&mut dyn Write) -> io::Result<()>,
) -> Result<Metadata, SaveError> {
    use std::fs::{self, OpenOptions};
    use std::io::Read;

    let mut staged = Vec::new();
    if options.bom {
        staged.extend_from_slice(&UTF8_BOM);
    }
    write(&mut staged)?;

    let mut target = OpenOptions::new().read(true).write(true).open(path)?;
    // 同一文件的硬链接可能位于两个不同的工作区，不能只依赖目录锁。
    #[cfg(unix)]
    target.try_lock().map_err(io::Error::from)?;
    let initial = target.metadata()?;
    if !same_target(expected, &initial) {
        return Err(SaveError::Changed);
    }
    if !initial.is_file() {
        return Err(io::Error::from(io::ErrorKind::InvalidInput).into());
    }
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let (copy_path, mut copy) = super::temporary_file(
        dir,
        &name,
        true,
        OpenOptions::new().read(true),
        false,
        "bak",
    )?;
    let result = (|| -> Result<Metadata, SaveError> {
        let copied = io::copy(&mut (&mut target).take(initial.len()), &mut copy)?;
        if copied != initial.len() {
            return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
        }
        copy.sync_all()?;
        sync_dir(dir);
        let recovery = copy.metadata()?;
        if let Some(validate) = options.before_publish {
            validate(path)?;
        }
        // 文件名必须仍然指向可读回的旧正文。只持有已被移走的句柄不能保证崩溃后可恢复。
        verify_copy(&mut target, &mut copy, copied)?;
        if !same_target(&recovery, &fs::symlink_metadata(&copy_path)?) {
            return Err(SaveError::Changed);
        }
        let current = fs::metadata(path)?;
        if !same_target(&initial, &current) {
            return Err(SaveError::Changed);
        }

        // 先覆盖，最后才缩短文件。写入或同步失败时，通过同一打开的句柄恢复原文。
        let write_result = target
            .write_all(&staged)
            .and_then(|()| target.set_len(staged.len() as u64))
            .and_then(|()| sync_file(&target));
        if let Err(error) = write_result {
            if !copy.metadata().is_ok_and(|m| same_target(&recovery, &m))
                || restore_original(&mut target, &mut copy, copied).is_err()
            {
                return Err(SaveError::Recovery {
                    path: copy_path.clone(),
                    error,
                });
            }
            return Err(error.into());
        }
        Ok(Metadata::from(&target.metadata()?))
    })();
    // 清理只处理本次独占创建的副本，不能删掉后来占用同一名字的文件。
    if !matches!(result, Err(SaveError::Recovery { .. }))
        && let (Ok(held), Ok(found)) = (copy.metadata(), fs::symlink_metadata(&copy_path))
        && same_target(&held, &found)
    {
        drop(copy);
        let _ = fs::remove_file(copy_path);
    }
    result
}

#[cfg(not(target_arch = "wasm32"))]
fn verify_copy(target: &mut std::fs::File, copy: &mut std::fs::File, len: u64) -> io::Result<()> {
    use std::io::{Read, Seek};
    if target.metadata()?.len() != len || copy.metadata()?.len() != len {
        return Err(io::ErrorKind::InvalidData.into());
    }
    target.rewind()?;
    copy.rewind()?;
    let mut bytes = vec![0; 128 << 10];
    let (a, b) = bytes.split_at_mut(64 << 10);
    let mut left = len;
    while left > 0 {
        let n = left.min(a.len() as u64) as usize;
        target.read_exact(&mut a[..n])?;
        copy.read_exact(&mut b[..n])?;
        if a[..n] != b[..n] {
            return Err(io::ErrorKind::InvalidData.into());
        }
        left -= n as u64;
    }
    target.rewind()?;
    copy.rewind()
}

#[cfg(not(target_arch = "wasm32"))]
fn restore_original(
    file: &mut std::fs::File,
    copy: &mut std::fs::File,
    len: u64,
) -> io::Result<()> {
    use std::io::Seek;
    file.rewind()?;
    if io::copy(copy, file)? != len {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    file.set_len(len)?;
    sync_file(file)?;
    verify_copy(file, copy, len)
}

/// 改名替换是否会改变已有文件 `metadata` 的身份：有多个硬链接（改名只替换一个名字，其他名字
/// 仍指向旧内容），或属主不是当前用户（改名后属主变为当前用户）。
#[cfg(unix)]
// 本函数只有对 `libc::geteuid` 的一次调用需要 `unsafe`，因此只在此处放开 `unsafe_code`。
#[allow(unsafe_code, reason = "calls native platform filesystem FFI")]
fn rename_changes_identity(metadata: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: `geteuid` 没有参数，不访问内存，总是成功。
    let user = unsafe { libc::geteuid() };
    metadata.nlink() > 1 || metadata.uid() != user
}

/// 改名替换是否会改变已有文件 `metadata` 的身份；非 Unix 平台不检查。
#[cfg(all(not(unix), not(target_arch = "wasm32")))]
fn rename_changes_identity(_metadata: &std::fs::Metadata) -> bool {
    false
}

/// 把 `source` 的扩展属性（包括彩色标签）和 ACL 复制到 `target`。
///
/// 尽力而为：读不到原文件或文件系统不支持时不复制，保存本身不受影响。
#[cfg(target_vendor = "apple")]
// 本函数只有对 `libc::fcopyfile` 的一次调用需要 `unsafe`，因此只在此处放开 `unsafe_code`。
#[allow(unsafe_code, reason = "calls native platform filesystem FFI")]
fn copy_extended_attributes(source: &Path, target: &std::fs::File) {
    use std::os::fd::AsRawFd;
    let Ok(source) = std::fs::File::open(source) else {
        return;
    };
    // SAFETY: 两个参数都是调用期间被借用、保持打开的有效文件描述符；状态参数传空指针，
    // `fcopyfile` 允许这样做且不会写入；失败时只返回 -1。
    unsafe {
        libc::fcopyfile(
            source.as_raw_fd(),
            target.as_raw_fd(),
            std::ptr::null_mut(),
            libc::COPYFILE_ACL | libc::COPYFILE_XATTR,
        );
    }
}
