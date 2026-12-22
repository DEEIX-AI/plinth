//! Web 构建使用内存文件系统，无需原生文件句柄和远端连接。
use super::Metadata;
use std::io::{self, Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// 返回 `path` 的文件信息，跟随符号链接。
///
/// # Errors
///
/// 与 `std::fs::metadata` 相同。
pub fn metadata(path: impl AsRef<Path>) -> io::Result<Metadata> {
    crate::vfs::metadata(path.as_ref())
}

/// 返回 `path` 的文件信息，不跟随符号链接。
///
/// # Errors
///
/// 与 `std::fs::symlink_metadata` 相同。
pub fn symlink_metadata(path: impl AsRef<Path>) -> io::Result<Metadata> {
    crate::vfs::metadata(path.as_ref())
}

/// 对若干路径逐个取文件信息（跟随符号链接），结果与 `paths` 的顺序一一对应。
pub fn metadata_many<P: AsRef<Path>>(paths: &[P]) -> Vec<io::Result<Metadata>> {
    paths.iter().map(metadata).collect()
}

/// 虚拟文件系统没有符号链接。
pub use metadata_many as symlink_metadata_many;

/// 读取 `path` 的全部内容。
///
/// # Errors
///
/// 与 `std::fs::read` 相同。
pub fn read(path: impl AsRef<Path>) -> io::Result<Vec<u8>> {
    crate::vfs::read(path.as_ref())
}

/// 读取 `path` 的全部内容并按 UTF-8 解码。
///
/// # Errors
///
/// 与 `std::fs::read_to_string` 相同。
pub fn read_to_string(path: impl AsRef<Path>) -> io::Result<String> {
    crate::vfs::read_to_string(path.as_ref())
}

/// 返回符号链接 `path` 指向的目标。
///
/// # Errors
///
/// 与 `std::fs::read_link` 相同。
pub fn read_link(path: impl AsRef<Path>) -> io::Result<PathBuf> {
    let _ = path;
    Err(io::Error::from(io::ErrorKind::Unsupported))
}

/// 创建目录 `path`；上级目录必须已存在。
///
/// # Errors
///
/// 与 `std::fs::create_dir` 相同。
pub fn create_dir(path: impl AsRef<Path>) -> io::Result<()> {
    crate::vfs::create_dir(path.as_ref())
}

/// 创建目录 `path` 及其不存在的各级上级目录；目录已存在时成功。
///
/// # Errors
///
/// 与 `std::fs::create_dir_all` 相同。
pub fn create_dir_all(path: impl AsRef<Path>) -> io::Result<()> {
    crate::vfs::create_dir_all(path.as_ref())
}

/// 新建文件 `path` 并写入 `contents`；`path` 上已有任何条目时不覆盖。
///
/// 写入失败时删除写了一部分的文件。
///
/// # Errors
///
/// `path` 已存在时返回 [`io::ErrorKind::AlreadyExists`]；其余与创建和写入文件相同。
pub fn create_new(path: impl AsRef<Path>, contents: &[u8]) -> io::Result<()> {
    crate::vfs::create_new(path.as_ref(), contents)
}

/// 把 `contents` 写入 `path`，文件已存在时覆盖全部内容。
///
/// 不经过临时文件，写入中途失败时文件只剩部分内容；文档的保存使用 [`save`](super::save)。
///
/// # Errors
///
/// 与 `std::fs::write` 相同。
pub fn write(path: impl AsRef<Path>, contents: impl AsRef<[u8]>) -> io::Result<()> {
    crate::vfs::write(path.as_ref(), contents.as_ref())
}

/// 把 `from` 改名为 `to`。
///
/// # Errors
///
/// 与 `std::fs::rename` 相同。
pub fn rename(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<()> {
    crate::vfs::rename(from.as_ref(), to.as_ref(), true)
}

/// 移动文件、目录或链接。提交时若目标已存在则保留双方，绝不退回可覆盖的改名。
///
/// # Errors
///
/// 目标已存在、跨卷、平台不支持排他改名或文件系统操作失败。
pub fn rename_no_replace(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<()> {
    crate::vfs::rename(from.as_ref(), to.as_ref(), false)
}

/// 把文件 `from` 的内容和权限复制到 `to`，返回复制的字节数；`to` 已存在时覆盖。
///
/// # Errors
///
/// 与 `std::fs::copy` 相同。
pub fn copy(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<u64> {
    copy_watched(from, to, &|_| true)
}

/// 同 [`copy`]，复制期间把新复制的字节数报告给 `watch`；`watch` 返回假时停止复制。
///
/// 开始之前报告一次（0 字节），完成之后报告一次。
///
/// # Errors
///
/// `watch` 返回假而停止时返回 [`io::ErrorKind::Interrupted`]，其余与 `std::fs::copy` 相同。
pub fn copy_watched(
    from: impl AsRef<Path>,
    to: impl AsRef<Path>,
    watch: &dyn Fn(u64) -> bool,
) -> io::Result<u64> {
    if !watch(0) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    let copied = crate::vfs::copy(from.as_ref(), to.as_ref())?;
    watch(copied);
    Ok(copied)
}

/// 把 `path` 的权限位设为 `mode`（低 12 位）；本机是 Windows 时什么都不做。
///
/// # Errors
///
/// 与 `std::fs::set_permissions` 相同。
pub fn set_mode(path: impl AsRef<Path>, mode: u32) -> io::Result<()> {
    let _ = (path, mode);
    Ok(())
}

/// 把符号链接 `from` 复制为指向同一目标的符号链接 `to`，不复制目标的内容。
///
/// Windows 上链接分为指向目录的和指向文件的两种，按 `from` 此刻指向的目标选择；创建符号链接
/// 需要相应的权限。
///
/// # Errors
///
/// 读取或创建链接失败时返回对应的 `io::Error`。
pub fn copy_symlink(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<()> {
    let _ = (from.as_ref(), to.as_ref());
    Err(io::Error::from(io::ErrorKind::Unsupported))
}

/// 删除文件 `path`（符号链接删除链接本身）。
///
/// # Errors
///
/// 与 `std::fs::remove_file` 相同。
pub fn remove_file(path: impl AsRef<Path>) -> io::Result<()> {
    crate::vfs::remove_file(path.as_ref())
}

/// 删除 `path`：文件和符号链接删除其本身，目录连同其中的全部内容一起删除。不可恢复。
///
/// # Errors
///
/// `path` 不存在，或其中有无法删除的项时返回对应的 `std::io::Error`；后一种情况下已删除的
/// 部分不恢复。
pub fn remove_all(path: impl AsRef<Path>) -> io::Result<()> {
    crate::vfs::remove_all(path.as_ref())
}

/// 打开的文件：文件信息、开头的一段，以及读取全部内容或换成 [`Handle`] 的入口。
///
/// 三者取自同一次打开，其间文件被其他程序改名替换时读到的仍是打开时的那个文件。
pub struct Opened {
    /// 打开时的文件信息。
    pub metadata: Metadata,
    /// 文件开头的若干字节，长度不超过 [`open`] 的 `sniff`；文件更短时是全部内容。
    pub head: Vec<u8>,
    bytes: Arc<Vec<u8>>,
}

impl Opened {
    /// 从文件开头读取打开时的快照。
    ///
    /// # Errors
    ///
    /// 内存文件不需要定位，始终成功。
    pub fn reader(&mut self) -> io::Result<Box<dyn Read + '_>> {
        Ok(Box::new(Cursor::new(self.bytes.as_slice())))
    }

    /// 换成可按偏移读取的句柄。
    pub fn into_handle(self) -> Handle {
        Handle {
            metadata: self.metadata,
            bytes: self.bytes,
        }
    }
}

/// 可按偏移读取的内存文件句柄（`wasm32`）。
#[derive(Debug)]
pub struct Handle {
    metadata: Metadata,
    bytes: Arc<Vec<u8>>,
}

impl Handle {
    /// 返回句柄指向的文件此刻的信息。句柄不经过路径，文件改名后仍是同一个文件。
    ///
    /// # Errors
    ///
    /// 与 `std::fs::File::metadata` 相同。
    pub fn metadata(&self) -> io::Result<Metadata> {
        Ok(self.metadata)
    }

    /// 从字节偏移 `offset` 处读取，至多填满 `buf`，返回读到的字节数；到达文件末尾时返回 0。
    ///
    /// # Errors
    ///
    /// 与系统的按偏移读取（Unix 的 `pread`，Windows 的 `seek_read`）相同，包括被信号中断。
    pub fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
        let start = usize::try_from(offset).unwrap_or(self.bytes.len());
        if start >= self.bytes.len() || buf.is_empty() {
            return Ok(0);
        }
        let n = buf.len().min(self.bytes.len() - start);
        buf[..n].copy_from_slice(&self.bytes[start..start + n]);
        Ok(n)
    }

    /// 从字节偏移 `offset` 处读满 `buf` 或读到文件末尾，返回读到的字节数。
    ///
    /// # Errors
    ///
    /// 与 [`Self::read_at`] 相同；被信号中断时重试。
    pub fn read_full(&self, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
        let mut filled = 0;
        while filled < buf.len() {
            match self.read_at(offset + filled as u64, &mut buf[filled..]) {
                Ok(0) => break,
                Ok(n) => filled += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(filled)
    }

    /// 复制句柄，两个句柄指向同一个文件。
    ///
    /// # Errors
    ///
    /// 与 `std::fs::File::try_clone` 相同。
    pub fn try_clone(&self) -> io::Result<Self> {
        Ok(Self {
            metadata: self.metadata,
            bytes: Arc::clone(&self.bytes),
        })
    }
}

/// 打开 `path` 用于读取，并读出开头至多 `sniff` 字节。
///
/// # Errors
///
/// 与 `std::fs::File::open` 和读取相同。
pub fn open(path: impl AsRef<Path>, sniff: usize) -> io::Result<Opened> {
    let (metadata, bytes) = crate::vfs::open_bytes(path.as_ref())?;
    let head = bytes[..sniff.min(bytes.len())].to_vec();
    Ok(Opened {
        metadata,
        head,
        bytes,
    })
}
