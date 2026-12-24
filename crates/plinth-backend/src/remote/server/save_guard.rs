//! 预检与最终写入共用同一个目标版本。客户端不知道基线时，在允许上传前取样。
use super::{Reader, save_target, wire};
use crate::fs::{self, Metadata};
use sha2::{Digest, Sha256};
use std::io;
use std::path::{Path, PathBuf};

pub(super) struct Guard {
    pub target: PathBuf,
    pub version: Option<(Metadata, [u8; 32])>,
    #[cfg(windows)]
    instance: Option<String>,
    // 通用保存允许连同缺失的上级目录一起创建。已存在的父目录不能被换掉。
    parent: Option<String>,
}

impl Guard {
    pub fn prepare(path: &Path, input: &mut Reader<'_>) -> io::Result<Self> {
        let target = save_target(path.to_owned())?;
        let version = match input.u8()? {
            0 => metadata(&target)?
                .map(|meta| digest(&target, meta).map(|hash| (meta, hash)))
                .transpose()?,
            1 => {
                let meta = wire::read_metadata(input)?;
                let hash = input
                    .bytes()?
                    .try_into()
                    .map_err(|_| wire::invalid("invalid save digest"))?;
                if !meta.is_file() || meta.cloud_placeholder {
                    return Err(wire::invalid("invalid save source"));
                }
                Some((meta, hash))
            }
            _ => return Err(wire::invalid("unknown save version")),
        };
        let parent = match crate::local::instance_id(parent(&target)?) {
            Err(e) if version.is_none() && e.kind() == io::ErrorKind::NotFound => None,
            result => result?,
        };
        Ok(Self {
            #[cfg(windows)]
            instance: if version.is_some() {
                crate::local::instance_id(&target)?
            } else {
                None
            },
            target,
            version,
            parent,
        })
    }

    pub fn matches(&self, path: &Path, verify_bytes: bool) -> io::Result<bool> {
        if save_target(path.to_owned())? != self.target
            || metadata(&self.target)? != self.version.map(|v| v.0)
        {
            return Ok(false);
        }
        if self.parent.is_some() && crate::local::instance_id(parent(&self.target)?)? != self.parent
        {
            return Ok(false);
        }
        if let Some((meta, expected)) = self.version {
            #[cfg(windows)]
            if crate::local::instance_id(&self.target)? != self.instance {
                return Ok(false);
            }
            if verify_bytes && digest(&self.target, meta)? != expected {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub fn ensure_parent(&self) -> io::Result<()> {
        if self.version.is_none() && self.parent.is_none() {
            std::fs::create_dir_all(parent(&self.target)?)?;
        }
        Ok(())
    }
}

fn parent(target: &Path) -> io::Result<&Path> {
    target
        .parent()
        .ok_or_else(|| io::ErrorKind::InvalidInput.into())
}

fn metadata(path: &Path) -> io::Result<Option<Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) => Ok(Some(meta)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn digest(path: &Path, meta: Metadata) -> io::Result<[u8; 32]> {
    let mut hash = Sha256::new();
    fs::read_checked(path, meta, &mut hash)?;
    Ok(hash.finalize().into())
}

/// 不创建旁路锁文件。锁定的句柄保留到改名或原地写入结束，拿锁后仍须复核路径和字节。
#[cfg(unix)]
pub(super) fn lock_original(path: &Path) -> io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    let file = std::fs::File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    file.try_lock().map_err(io::Error::from)?;
    Ok(file)
}

#[cfg(windows)]
#[allow(unsafe_code, reason = "calls native platform filesystem FFI")]
pub(super) fn lock_original(path: &Path) -> io::Result<std::fs::File> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::LockFile;
    let file = std::fs::File::open(path)?;
    // Windows 的整文件锁也会禁止本进程通过其他句柄复核正文。各服务进程约定使用
    // i64::MAX 处的一个字节互斥，位于文件内容之外，不改变文件长度，关闭句柄时释放。
    // SAFETY: file 在调用期间持有有效的读取句柄，其余参数是偏移量和长度。
    if unsafe { LockFile(file.as_raw_handle(), u32::MAX, 0x7fff_ffff, 1, 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(file)
}
