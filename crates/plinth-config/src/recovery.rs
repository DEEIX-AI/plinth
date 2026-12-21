//! 将恢复副本绑定到原始字节和具体文件。复核只读，不得重新创建或重新认领同名文件。

use std::io;
use std::path::{Path, PathBuf};

use plinth_backend::fs;
use sha2::{Digest, Sha256};

// Unix 文件身份已随 Metadata 传入 read_checked。Windows 还要核对卷和文件索引。
#[cfg(windows)]
pub(crate) fn windows_instance(path: &Path) -> io::Result<Option<String>> {
    if plinth_backend::is_remote(path) {
        return Ok(None);
    }
    crate::files::instance_id(path)
}

pub(crate) struct LocalVersion {
    pub(crate) meta: fs::Metadata,
    #[cfg(windows)]
    pub(crate) instance: Option<String>,
    // 本地复核只需要固定长度的指纹。加密工作区的远端清单仍使用原有的带密钥地址。
    pub(crate) digest: [u8; 32],
}

impl LocalVersion {
    pub(crate) fn verify(&self, path: &Path) -> io::Result<()> {
        #[cfg(windows)]
        if self.instance != windows_instance(path)? {
            return Err(io::Error::other("Local file replaced"));
        }
        if local_digest(path, self.meta)? != self.digest {
            return Err(io::Error::other("Local content changed"));
        }
        Ok(())
    }
}

pub(crate) fn local_digest(path: &Path, meta: fs::Metadata) -> io::Result<[u8; 32]> {
    let mut hash = Sha256::new();
    fs::read_checked(path, meta, &mut hash)?;
    Ok(hash.finalize().into())
}

/// 复用和移入废纸篓共用副本所在目录的锁。正文摘要可提前计算，
/// 持锁后仍须核对同一版本，直到刷新时间或移动操作结束。
///
/// # Errors
/// 目录无效、无法加锁或已有操作进行时返回错误。
pub fn lock_copy_directory(path: &Path) -> io::Result<crate::WorkspaceLock> {
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    crate::WorkspaceLayout::new(parent).try_write_lock()
}

/// 仅在已核验副本的原始字节后调用。私有副本的修改时间也记录最近一次复用，
/// 使旧的清理预览失效，不改写正文或创建旁路文件。
///
/// # Errors
/// 副本被替换、链接、无法更新或无法重新核对时返回错误。
pub fn record_reuse(path: &Path, expected: fs::Metadata) -> io::Result<fs::Metadata> {
    let _lock = lock_copy_directory(path)?;
    if !expected.is_file()
        || expected.cloud_placeholder
        || expected.unix.is_some_and(|u| u.nlink > 1)
        || fs::symlink_metadata(path)? != expected
    {
        return Err(io::Error::other("Recovery copy changed before reuse"));
    }
    // 浏览器虚拟文件系统没有系统废纸篓或本机清理计划。
    #[cfg(target_arch = "wasm32")]
    return Ok(expected);

    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut options = std::fs::File::options();
        options.read(true);
        #[cfg(unix)]
        {
            use rustix::fs::OFlags;
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // 只读写属性，打开重解析点本身，持有句柄期间不共享删除权限。
            options
                .access_mode(0x80 | 0x100)
                .custom_flags(0x0020_0000)
                .share_mode(0x1 | 0x2);
        }
        let file = options.open(path)?;
        if fs::Metadata::from(&file.metadata()?) != expected {
            return Err(io::Error::other("Recovery copy replaced before reuse"));
        }
        file.set_modified(std::time::SystemTime::now())?;
        let updated = fs::Metadata::from(&file.metadata()?);
        drop(file);
        if updated
            != (fs::Metadata {
                modified: updated.modified,
                ..expected
            })
            || fs::symlink_metadata(path)? != updated
        {
            return Err(io::Error::other("Recovery copy changed during reuse"));
        }
        Ok(updated)
    }
}

/// 已核验的独立副本。写入之前必须再调用 [`Self::verify`]。
pub struct RecoveryCopy {
    root: PathBuf,
    path: PathBuf,
    version: LocalVersion,
}

impl RecoveryCopy {
    /// 确认路径指向原始字节的完整副本。
    ///
    /// # Errors
    /// 路径、文件类型、长度或内容不符时拒绝使用该副本。
    pub fn capture(root: &Path, path: &Path, bytes: &[u8]) -> io::Result<Self> {
        Self::from_digest(root, path, bytes.len() as u64, Sha256::digest(bytes).into())
    }

    pub(crate) fn from_digest(
        root: &Path,
        path: &Path,
        len: u64,
        digest: [u8; 32],
    ) -> io::Result<Self> {
        check_parents(root, path)?;
        let meta = fs::symlink_metadata(path)?;
        if !meta.is_file()
            || meta.cloud_placeholder
            || meta.len != len
            || meta.unix.is_some_and(|u| u.nlink > 1)
        {
            return Err(io::Error::other("Invalid recovery copy"));
        }
        let version = LocalVersion {
            meta,
            digest,
            #[cfg(windows)]
            instance: windows_instance(path)?,
        };
        version.verify(path)?;
        Ok(Self {
            root: root.into(),
            path: path.into(),
            version,
        })
    }

    pub(crate) fn reused(mut self) -> io::Result<Self> {
        self.version.meta = record_reuse(&self.path, self.version.meta)?;
        Ok(self)
    }

    /// 供用户找回原稿的实际位置。
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 在删除或发布替换之前复核副本，避免将同名文件当作原副本。
    ///
    /// # Errors
    /// 父目录被重定向、文件被替换或字节不一致时返回错误。
    pub fn verify(&self) -> io::Result<()> {
        check_parents(&self.root, &self.path)
            .and_then(|()| {
                if fs::symlink_metadata(&self.path)? != self.version.meta {
                    return Err(io::Error::other("Recovery copy changed"));
                }
                self.version.verify(&self.path)
            })
            .map_err(|e| {
                io::Error::new(
                    e.kind(),
                    format!("Recovery copy unavailable ({}): {e}", self.path.display()),
                )
            })
    }
}

fn check_parents(root: &Path, path: &Path) -> io::Result<()> {
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let relative = parent.strip_prefix(root).map_err(io::Error::other)?;
    let mut dir = root.to_path_buf();
    let check = |p: &Path| -> io::Result<()> {
        let meta = fs::symlink_metadata(p)?;
        if meta.is_dir() && !meta.cloud_placeholder {
            Ok(())
        } else {
            Err(io::ErrorKind::NotADirectory.into())
        }
    };
    check(&dir)?;
    for component in relative.components() {
        let std::path::Component::Normal(name) = component else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        dir.push(name);
        check(&dir)?;
    }
    Ok(())
}
