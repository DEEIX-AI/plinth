//! 将恢复副本绑定到原始字节和具体文件。复核只读，不得重新创建或重新认领同名文件。

use std::io;
use std::path::{Path, PathBuf};

use plinth_backend::fs;
use sha2::{Digest, Sha256};

const DISK: &str = "disk";
const DRAFT: &str = "draft";
const MAX_COPIES: u8 = 100;
const MAX_STEM: usize = 20;

fn stem_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '-' | '_')
}

/// 文件冲突时保留的内容。两类副本分组，清理时各自保留最新版本。
#[derive(Clone, Copy, Debug)]
pub enum FileCopyKind {
    /// 即将被覆盖的磁盘原件。
    Disk,
    /// 即将被替换的本地草稿。
    Draft,
}

impl FileCopyKind {
    /// 依次尝试同一版本的候选文件名。名字只用于查找，复用前仍要验证实际内容。
    pub fn names(self, source: &Path, revision: [u8; 32]) -> impl Iterator<Item = String> {
        use crate::sync::e2ee::hex_encode;

        let kind = match self {
            Self::Disk => DISK,
            Self::Draft => DRAFT,
        };
        let owner = hex_encode(&Sha256::digest(source.as_os_str().as_encoded_bytes()));
        let hash = hex_encode(&revision);
        let stem: String = source
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("note")
            .chars()
            .filter(|&c| stem_char(c))
            .take(MAX_STEM)
            .collect();
        let ext = if source
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("md"))
        {
            "md"
        } else {
            "txt"
        };
        (0..MAX_COPIES).map(move |index| format!("{kind}-{owner}-{hash}-{index}-{stem}.{ext}"))
    }
}

fn digest(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

/// 文件副本按类型和原路径摘要分组，同步副本按工作区和相对路径分组。
/// 旧命名、临时文件及未知布局一律不参与。
pub fn identify_copy(relative: &Path) -> Option<(PathBuf, String)> {
    use crate::files::{FILE_RECOVERY, SYNC_RECOVERY};

    let mut parts = relative.iter();
    match parts.next()?.to_str()? {
        FILE_RECOVERY => {
            let mut fields = parts.next()?.to_str()?.splitn(5, '-');
            let (kind, owner, hash, index, name) = (
                fields.next()?,
                fields.next()?,
                fields.next()?,
                fields.next()?,
                fields.next()?,
            );
            let stem = name
                .strip_suffix(".md")
                .or_else(|| name.strip_suffix(".txt"))?;
            (parts.next().is_none()
                && matches!(kind, DISK | DRAFT)
                && digest(owner)
                && digest(hash)
                && index
                    .parse::<u8>()
                    .is_ok_and(|n| n < MAX_COPIES && n.to_string() == index)
                && stem.chars().count() <= MAX_STEM
                && stem.chars().all(stem_char))
            .then(|| (Path::new(kind).join(owner), hash.to_owned()))
        }
        SYNC_RECOVERY => {
            let workspace = parts.next()?.to_str()?;
            let hash = parts.next()?.to_str()?;
            let path = parts.as_path();
            (digest(workspace) && digest(hash) && !path.as_os_str().is_empty())
                .then(|| (Path::new(workspace).join(path), hash.to_owned()))
        }
        _ => None,
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::FILE_RECOVERY;

    #[test]
    fn generated_names_keep_the_existing_cleanup_format() {
        let hash = "0a".repeat(32);
        for (kind, tag, source, name) in [
            (FileCopyKind::Disk, "disk", "第一 章-a.MD", "第一章-a.md"),
            (FileCopyKind::Draft, "draft", "⚡.log", ".txt"),
            (
                FileCopyKind::Draft,
                "draft",
                "12345678901234567890多.md",
                "12345678901234567890.md",
            ),
        ] {
            let source = Path::new(source);
            let owner = crate::sha256_hex(source.as_os_str().as_encoded_bytes());
            let mut names = kind.names(source, [0x0a; 32]);
            for index in 0..100 {
                let expected = format!("{tag}-{owner}-{hash}-{index}-{name}");
                assert_eq!(names.next().as_deref(), Some(expected.as_str()));
                assert_eq!(
                    identify_copy(&Path::new(FILE_RECOVERY).join(expected)),
                    Some((Path::new(tag).join(&owner), hash.clone()))
                );
            }
            assert!(names.next().is_none());
        }
    }

    #[test]
    fn cleanup_does_not_claim_lookalike_files() {
        let digest = "a".repeat(64);
        let prefix = format!("disk-{digest}-{digest}");
        for name in [
            format!("{prefix}-00-note.md"),
            format!("{prefix}-100-note.md"),
            format!("{prefix}-0-note.md.tmp"),
            format!("{prefix}-0-{}.txt", "字".repeat(21)),
            format!("{prefix}-0-invalid!.md"),
            format!("other-{digest}-{digest}-0-note.md"),
            format!("disk-{digest}-bad-0-note.md"),
            format!("nested/{prefix}-0-note.md"),
        ] {
            assert!(
                identify_copy(&Path::new(FILE_RECOVERY).join(&name)).is_none(),
                "{name}"
            );
        }
    }
}
