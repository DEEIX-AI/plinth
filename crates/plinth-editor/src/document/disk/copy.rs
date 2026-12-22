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
        create(path, &self.text, self.encoding, &self.save_confirmation())
    }
}

fn create(
    path: &Path,
    text: &Content,
    encoding: Encoding,
    origin: &SaveConfirmation,
) -> io::Result<SavedCopy> {
    let destination = SaveDestination {
        extra_check: None,
        create_new: true,
        preserve: false,
        metadata: None,
        revision: None,
    };
    let (metadata, revision, _) = Document::write_snapshot(text, encoding, path, destination)?;
    Ok(SavedCopy {
        path: path.to_owned(),
        version: DiskVersion::new(&metadata, revision),
        len: metadata.len,
        draft: Some(Box::new(origin.clone())),
    })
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
    let dir = state.join(plinth_config::files::FILE_RECOVERY);
    if plinth_backend::fs::is_symlink(&dir) {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    plinth_config::files::ensure_private_dir(&dir)?;
    Ok(dir)
}

fn recover(
    source: &Path,
    kind: &str,
    revision: FileRevision,
    mut create: impl FnMut(&Path) -> io::Result<SavedCopy>,
) -> io::Result<SavedCopy> {
    let dir = recovery_dir()?;
    let owner = FileRevision::of(source.as_os_str().as_encoded_bytes()).hex();
    let hash = revision.hex();
    let name = source
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("note")
        .chars()
        .filter(|ch| ch.is_alphanumeric() || matches!(ch, '-' | '_'))
        .take(20)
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
        let path = dir.join(format!("{kind}-{owner}-{hash}-{index}-{name}.{ext}"));
        // 名称仅用于查找。已编辑、已替换为链接或不可读的副本原样保留，另选新位置。
        match plinth_backend::fs::symlink_metadata(&path) {
            Ok(info) => {
                if info.is_file()
                    && !info.cloud_placeholder
                    && info.unix.is_none_or(|m| m.nlink == 1)
                    && revision.verify_at(&path, info).is_ok()
                    && let Ok(info) = plinth_config::recovery::record_reuse(&path, info)
                {
                    return Ok(SavedCopy {
                        path,
                        version: DiskVersion::new(&info, revision),
                        len: info.len,
                        draft: None,
                    });
                }
                continue;
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        match create(&path) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            result => return result,
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

impl SaveDestination<'_> {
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
        let copy = recover(source, "disk", revision, |path| {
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
        if let Some(check) = self.extra_check {
            check(path)?;
        }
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
}

/// 与后台保存相同，复制片段表和文件句柄。只有不可撤销的重载才需要落盘。
pub(super) struct Draft {
    text: io::Result<Content>,
    origin: SaveConfirmation,
}

impl Draft {
    pub(super) fn capture(doc: &Document) -> Self {
        let text = match &doc.text {
            Content::Rope(rope) => Ok(Content::Rope(rope.clone())),
            Content::Large(large) => large
                .try_clone()
                .map(|value| Content::Large(Box::new(value))),
        };
        Self {
            text,
            origin: doc.save_confirmation(),
        }
    }

    pub(super) fn protect(self, source: &Path, encoding: Encoding) -> io::Result<SavedCopy> {
        let text = self.text?;
        // 在后台按实际保存编码流式求摘要。已有可用副本时，重试无需再次写满临时文件。
        let revision = match &text {
            Content::Rope(rope) if matches!(encoding, Encoding::Utf8 | Encoding::Utf8Bom) => {
                FileRevision::utf8(rope, encoding == Encoding::Utf8Bom)
            }
            Content::Rope(rope) => FileRevision::of(&encoding.encode_for_save(&rope.to_string())?),
            Content::Large(large) => {
                let mut hash = sha2::Sha256::default();
                if encoding == Encoding::Utf8Bom {
                    hash.write_all(&UTF8_BOM)?;
                }
                write_large_body(large, encoding, &mut hash)?;
                FileRevision::from_digest(hash)
            }
        };
        let mut copy = recover(source, "draft", revision, |path| {
            create(path, &text, encoding, &self.origin)
        })?;
        if copy.version.revision != revision {
            return Err(version::changed());
        }
        copy.draft = Some(Box::new(self.origin));
        Ok(copy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Command;
    use std::fs;

    fn prepare(path: &Path) -> Document {
        fs::write(path, b"initial").unwrap();
        let mut doc = Document::open(DocumentId(1), path.to_owned()).unwrap();
        doc.execute(Command::Insert("新稿".into()), 10, 4);
        fs::write(path, b"\xef\xbb\xbfother\xff\r\n").unwrap();
        assert!(doc.check_overwrite());
        doc
    }

    fn overwrite(path: &Path) -> SavedCopy {
        let mut doc = prepare(path);
        assert!(doc.keep_mine());
        doc.save().unwrap();
        let copy = doc.take_recovery_copy().unwrap();
        copy.verify().unwrap();
        assert_eq!(fs::read(copy.path()).unwrap(), b"\xef\xbb\xbfother\xff\r\n");
        copy
    }

    fn draft(path: &Path) -> SavedCopy {
        let mut doc = prepare(path);
        assert!(!doc.take_disk_version().unwrap());
        let copy = doc.take_recovery_copy().unwrap();
        assert_eq!(fs::read_to_string(copy.path()).unwrap(), "新稿initial");
        copy
    }

    #[test]
    fn lifecycle_repeated_overwrite_reuses_only_its_own_verified_original() {
        let dir = crate::test_util::scratch("reuse-overwrite");
        let file = dir.join("note.md");
        let first = overwrite(&file);
        assert_eq!(overwrite(&file).path(), first.path());
        let other = dir.join("other/note.md");
        fs::create_dir_all(other.parent().unwrap()).unwrap();
        assert_ne!(overwrite(&other).path(), first.path());
        fs::write(first.path(), b"edited by user").unwrap();
        let next = overwrite(&file);
        assert_ne!(next.path(), first.path());
        assert_eq!(fs::read(first.path()).unwrap(), b"edited by user");
        assert_eq!(overwrite(&file).path(), next.path());
    }

    #[cfg(unix)]
    #[test]
    fn lifecycle_reuse_rejects_linked_originals_even_when_bytes_match() {
        let dir = crate::test_util::scratch("reuse-link");
        let file = dir.join("note.md");
        let first = overwrite(&file);
        let alias = dir.join("other");
        fs::hard_link(first.path(), &alias).unwrap();
        let second = overwrite(&file);
        assert_ne!(second.path(), first.path());
        fs::remove_file(second.path()).unwrap();
        std::os::unix::fs::symlink(&alias, second.path()).unwrap();
        let third = overwrite(&file);
        assert_ne!(third.path(), first.path());
        assert_ne!(third.path(), second.path());
        assert!(second.path().is_symlink());
        assert_eq!(fs::read(alias).unwrap(), fs::read(third.path()).unwrap());
    }

    #[test]
    fn lifecycle_repeated_nonundoable_reload_reuses_its_verified_draft() {
        let file = crate::test_util::scratch("reuse-draft").join("note.md");
        let first = draft(&file);
        assert_eq!(draft(&file).path(), first.path());
        assert_ne!(overwrite(&file).path(), first.path());
        first.verify().unwrap();
    }

    #[test]
    fn lifecycle_failed_encoding_does_not_accumulate_unneeded_copies() {
        let file = crate::test_util::scratch("failed-encoding").join("note.md");
        let mut doc = prepare(&file);
        doc.encoding = Encoding::Legacy(encoding_rs::WINDOWS_1252);
        let dir = recovery_dir().unwrap();
        let legacy = dir.join("disk-legacy-1-0.txt");
        fs::write(&legacy, b"only copy").unwrap();
        for _ in 0..2 {
            assert!(doc.keep_mine());
            assert!(doc.save().is_err());
        }
        assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
        assert_eq!(fs::read(legacy).unwrap(), b"only copy");
        assert_eq!(fs::read(file).unwrap(), b"\xef\xbb\xbfother\xff\r\n");
        assert!(doc.is_dirty() && doc.in_conflict());
    }

    #[cfg(unix)]
    #[test]
    fn lifecycle_retrying_a_large_draft_does_not_stage_another_full_copy() {
        let root = crate::test_util::scratch("retry-take");
        let file = root.join("note.md");
        fs::write(&file, b"original\n".repeat(2_000_000)).unwrap();
        let mut doc = Document::open(DocumentId(1), file.clone()).unwrap();
        assert!(doc.is_large());
        doc.execute(Command::Insert("ours ".into()), 10, 4);
        let next = root.join("new");
        fs::write(&next, b"new").unwrap();
        fs::rename(next, &file).unwrap();
        assert!(doc.check_overwrite());
        // 模拟读取完成、回执尚未消费时重试。临时文件即使已清除也会改变目录的 mtime。
        drop(doc.begin_take_disk_version().unwrap().read());
        let dir = recovery_dir().unwrap();
        let stamp = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        fs::File::open(&dir).unwrap().set_modified(stamp).unwrap();
        let before = fs::metadata(&dir).unwrap().modified().unwrap();
        assert!(!doc.take_disk_version().unwrap());
        let copy = doc.take_recovery_copy().unwrap();
        copy.verify().unwrap();
        assert_eq!(fs::metadata(&dir).unwrap().modified().unwrap(), before);
    }

    #[test]
    fn lifecycle_large_draft_is_written_in_the_read_job_and_verified_before_switching() {
        let root = crate::test_util::scratch("large-take");
        let file = root.join("note.md");
        fs::write(&file, b"original\n".repeat(2_000_000)).unwrap();
        let mut doc = Document::open(DocumentId(1), file.clone()).unwrap();
        assert!(doc.is_large());
        doc.execute(Command::Insert("ours ".into()), 10, 4);
        let next = root.join("new");
        fs::write(&next, b"new").unwrap();
        fs::rename(next, &file).unwrap();
        assert!(doc.check_overwrite());
        let job = doc.begin_take_disk_version().unwrap();
        let read = job.read();
        let dir = recovery_dir().unwrap();
        let copy = fs::read_dir(dir)
            .unwrap()
            .next()
            .expect("backup still deferred to the UI")
            .unwrap()
            .path();
        assert!(fs::read(&copy).unwrap().starts_with(b"ours original"));
        fs::write(&copy, b"replaced").unwrap();
        assert!(doc.finish_take_disk_version(read).is_err());
        assert!(doc.is_dirty() && doc.in_conflict());
        assert_eq!(doc.text_range(0, 5).unwrap(), "ours ");
        assert_eq!(fs::read(file).unwrap(), b"new");
    }
}
