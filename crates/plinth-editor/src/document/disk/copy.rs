//! 冲突副本的回执绑定写出的字节和文件身份，不改变文档的保存状态。
use super::*;

/// 独占创建副本时记录的路径、文件身份与编码后的内容摘要。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedCopy {
    path: PathBuf,
    version: DiskVersion,
    len: u64,
    draft: Option<Box<SaveConfirmation>>,
}

impl SavedCopy {
    pub(super) fn verify_draft(&self, doc: &Document) -> io::Result<()> {
        if self.draft.as_deref() != Some(&doc.save_confirmation()) {
            return Err(version::changed());
        }
        self.verify()
    }

    /// 实际发布的副本。
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 核对副本仍为写出的普通文件，包含编码、BOM 和换行。
    ///
    /// # Errors
    ///
    /// 副本不可读、被替换或内容被改写时返回错误。
    pub fn verify(&self) -> io::Result<()> {
        self.version.verify(&self.path, self.len)
    }
}

impl Document {
    /// 排他创建冲突副本。调用方在工作区锁内用回执核对实际落盘的内容。
    ///
    /// # Errors
    ///
    /// 遇到已有的目录项返回 `AlreadyExists`。其他错误同 [`Document::write_copy`]。
    pub fn create_copy(&self, path: &Path) -> io::Result<SavedCopy> {
        let destination = SaveDestination {
            create_new: true,
            preserve: false,
            metadata: None,
            revision: None,
        };
        let (metadata, revision, _) = self.write_to(path, destination)?;
        Ok(SavedCopy {
            path: path.to_owned(),
            version: DiskVersion::new(&metadata, revision),
            len: metadata.len,
            draft: Some(Box::new(self.save_confirmation())),
        })
    }
}

/// 恢复材料放在本机状态目录，避免将私人草稿或外部原件写进项目、同步目录或可清理缓存。
fn recovery_dir() -> io::Result<PathBuf> {
    #[cfg(not(test))]
    let state = plinth_config::files::state_dir().ok_or(io::ErrorKind::NotFound)?;
    #[cfg(test)]
    let state = {
        thread_local! {
            static ROOT: PathBuf = crate::test_util::scratch(&format!("recovery-{:?}", std::thread::current().id()));
        }
        ROOT.with(Clone::clone)
    };
    let dir = state.join("file-recovery");
    if plinth_backend::fs::is_symlink(&dir) {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    plinth_config::files::ensure_private_dir(&dir)?;
    Ok(dir)
}

fn recover(
    source: &Path,
    kind: &str,
    mut create: impl FnMut(&Path) -> io::Result<SavedCopy>,
) -> io::Result<SavedCopy> {
    let dir = recovery_dir()?;
    let stamp = web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let name = source
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("note")
        .chars()
        .filter(|ch| ch.is_alphanumeric() || matches!(ch, '-' | '_'))
        .take(32)
        .collect::<String>();
    let ext = if source
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("md"))
    {
        "md"
    } else {
        "txt"
    };
    for index in 0..100 {
        let path = dir.join(format!("{kind}-{name}-{stamp}-{index}.{ext}"));
        match create(&path) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            result => return result,
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

impl SaveDestination {
    /// 保留用户确认覆盖的原始字节，包括 BOM、旧编码和无法解码的内容。
    pub(super) fn protect(self, source: &Path) -> io::Result<Option<SavedCopy>> {
        if !self.preserve {
            return Ok(None);
        }
        let info = self.metadata.ok_or_else(version::changed)?;
        if info.readonly {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                t!("editor-file-read-only"),
            ));
        }
        let revision = self.revision.ok_or_else(version::changed)?;
        self.check(source)?;
        let copy = recover(source, "disk", |path| {
            let options = SaveOptions {
                create_new: true,
                ..SaveOptions::default()
            };
            let written = write_atomic(path, &options, |out| {
                plinth_backend::fs::read_checked(source, info, out)
            })?;
            Ok(SavedCopy {
                path: path.to_owned(),
                version: DiskVersion::new(&written, revision),
                len: info.len,
                draft: None,
            })
        })?;
        Ok(Some(copy))
    }

    pub(super) fn before_publish(self, path: &Path, copy: Option<&SavedCopy>) -> io::Result<()> {
        if self.preserve {
            copy.ok_or_else(version::changed)?.verify()?;
        }
        self.check(path)
    }
}

impl Document {
    /// 取出最近一次成功覆盖或不可撤销重载时保留的恢复副本。
    pub fn take_recovery_copy(&mut self) -> Option<SavedCopy> {
        self.last_recovery.take()
    }

    pub(super) fn protect_draft(&self, source: &Path) -> io::Result<SavedCopy> {
        let copy = recover(source, "draft", |path| self.create_copy(path))?;
        copy.verify()?;
        Ok(copy)
    }
}
