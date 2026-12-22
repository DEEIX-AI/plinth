//! A prepared action can only acknowledge its own version of a single path.
use super::*;

/// 本地变更只推迟当前文件，远端对象不可信时不能发布整份清单。
pub(super) enum PrepareError {
    Local(io::Error),
    Remote(String),
}

pub(super) enum Action<'a> {
    Agree,
    Upload(&'a LocalScanned),
    DeleteRemote,
    Download(Payload),
    DeleteLocal,
    Merge(ManifestEntry, Payload),
    Conflict(Payload),
}

impl<'a> Action<'a> {
    pub(super) fn prepare(
        local: Option<&'a LocalScanned>,
        other: Option<&ManifestEntry>,
        base: Option<&ManifestEntry>,
        remote: &dyn RemoteStore,
        key: Option<&[u8; 32]>,
        policy: SyncConflictPolicy,
        transfers: &mut Transfers,
    ) -> Result<Self, PrepareError> {
        let ours = local.map(|f| &f.entry.blob_hash);
        let theirs = other.map(|e| &e.blob_hash);
        let original = base.map(|e| &e.blob_hash);
        if ours == theirs {
            return Ok(Self::Agree);
        }
        if theirs == original {
            return Ok(local.map_or(Self::DeleteRemote, Self::Upload));
        }
        let Some(entry) = other else {
            return Ok(match local {
                Some(f) if ours != original => Self::Upload(f),
                _ => Self::DeleteLocal,
            });
        };
        let incoming = transfers.fetch(remote, key, entry)?;
        let Some(local) = local.filter(|_| ours != original) else {
            return Ok(Self::Download(incoming));
        };
        if policy == SyncConflictPolicy::AutoMerge
            && let Some(base) = base
        {
            let original = transfers.fetch(remote, key, base)?;
            let original = original.bytes().map_err(PrepareError::Local)?;
            let incoming = incoming.bytes().map_err(PrepareError::Local)?;
            let ours = local.read().map_err(PrepareError::Local)?;
            if let (Some(old), Some(left), Some(right)) =
                (text(&original), text(&ours), text(&incoming))
                && let Merge3Result::Clean(merged) = merge3(old, left, right)
            {
                let entry = build_local_entry(key, merged.as_bytes(), entry.modified_unix);
                return Ok(Self::Merge(
                    entry,
                    transfers
                        .store(merged.into_bytes())
                        .map_err(PrepareError::Local)?,
                ));
            }
        }
        Ok(Self::Conflict(incoming))
    }

    pub(super) fn upload(&self) -> Option<&ManifestEntry> {
        match self {
            Self::Upload(f) => Some(&f.entry),
            Self::Merge(entry, _) => Some(entry),
            _ => None,
        }
    }
}

fn text(bytes: &[u8]) -> Option<&str> {
    std::str::from_utf8(bytes)
        .ok()
        .filter(|s| !s.contains('\0'))
}

pub(super) struct Target<'a> {
    root: &'a Path,
    scan: &'a ScannedWorkspace,
    pub(super) rel: &'a str,
    path: PathBuf,
    local: Option<&'a LocalScanned>,
    // 发布合并结果和本地落盘必须依赖同一份副本。
    merge_backup: Option<Box<RecoveryCopy>>,
    allowed: &'a dyn Fn(&Path) -> bool,
}

impl<'a> Target<'a> {
    pub(super) fn new(
        root: &'a Path,
        scan: &'a ScannedWorkspace,
        rel: &'a str,
        allowed: &'a dyn Fn(&Path) -> bool,
    ) -> Self {
        let local = scan.files.get(rel);
        let path = local.map_or_else(|| root.join(rel), |f| f.abs_path.clone());
        Self {
            root,
            scan,
            rel,
            path,
            local,
            merge_backup: None,
            allowed,
        }
    }

    pub(super) fn upload_bytes<'b>(
        &self,
        action: &'b Action<'_>,
    ) -> io::Result<std::borrow::Cow<'b, [u8]>> {
        match action {
            Action::Upload(local) => {
                self.check_path()?;
                local.read().map(std::borrow::Cow::Owned)
            }
            Action::Merge(_, bytes) => {
                self.check()?;
                bytes.bytes()
            }
            _ => Err(io::ErrorKind::InvalidInput.into()),
        }
    }

    pub(super) fn check(&self) -> io::Result<()> {
        self.check_with_recovery(None)
    }

    fn check_with_recovery(&self, copy: Option<&RecoveryCopy>) -> io::Result<()> {
        self.check_path()?;
        if let Some(copy) = copy {
            copy.verify()?;
        }
        if let Some(f) = self.local {
            f.version.verify(&self.path)?;
        }
        Ok(())
    }

    fn check_path(&self) -> io::Result<()> {
        if !(self.allowed)(&self.path) {
            return Err(io::Error::other("Unsaved document or expired sync request"));
        }
        self.scan.check_directory(self.root)?;
        // An unscanned path is absent only if the directory entry really is missing.
        let mut dir = self.root.to_path_buf();
        let parent = self
            .path
            .parent()
            .and_then(|p| p.strip_prefix(self.root).ok())
            .ok_or_else(|| io::Error::other("Invalid sync parent"))?;
        for component in parent {
            dir.push(component);
            if !self.scan.check_directory(&dir)? {
                return if self.local.is_none() {
                    Ok(())
                } else {
                    Err(io::ErrorKind::NotFound.into())
                };
            }
        }
        match (self.local, fs::symlink_metadata(&self.path)) {
            (None, Err(e)) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            (Some(f), Ok(meta)) if meta == f.version.meta => Ok(()),
            (_, Err(e)) => Err(e),
            _ => Err(io::Error::other("Local version changed or unavailable")),
        }
    }

    fn backup(&self, local: &LocalScanned, recovery: &Path) -> io::Result<RecoveryCopy> {
        let copy = recovery.join(&local.entry.blob_hash).join(self.rel);
        let root = recovery.parent().ok_or(io::ErrorKind::InvalidInput)?;
        private_parents(root, copy.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        let capture =
            || RecoveryCopy::from_digest(root, &copy, local.version.meta.len, local.version.digest);
        match fs::symlink_metadata(&copy) {
            Ok(_) => capture()?.reused(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                crate::local_history::create_snapshot(&copy, &local.read()?)?;
                capture()
            }
            Err(e) => Err(e),
        }
    }

    fn conflict_copy(&self, local: &LocalScanned, baseline: &Path) -> io::Result<RecoveryCopy> {
        let private = baseline.with_extension("conflicts");
        let (root, copy) = if let Some((dir, file)) = self.rel.rsplit_once('/')
            && dir
                .rsplit('/')
                .next()
                .is_some_and(|name| name.eq_ignore_ascii_case(".plinth"))
        {
            let dir = private.join(Path::new(dir).parent().unwrap_or(Path::new("")));
            private_parents(&private, &dir)?;
            (
                private.as_path(),
                write_sync_conflict_copy(&dir, file, &local.read()?)?,
            )
        } else {
            (
                self.root,
                write_sync_conflict_copy(self.root, self.rel, &local.read()?)?,
            )
        };
        RecoveryCopy::from_digest(root, &copy, local.version.meta.len, local.version.digest)
    }

    pub(super) fn preflight(&mut self, action: &Action<'_>, recovery: &Path) -> io::Result<()> {
        self.check_path()?;
        if matches!(action, Action::Merge(..)) {
            let local = self.local.ok_or(io::ErrorKind::InvalidInput)?;
            self.merge_backup = Some(Box::new(self.backup(local, recovery)?));
        }
        Ok(())
    }

    /// 最后一次远端读取后，重新确认能恢复合并原稿，且仍可发布这一版文件或删除。
    pub(super) fn before_publish(&self, action: &Action<'_>) -> io::Result<()> {
        match action {
            Action::Merge(..) => self.check_with_recovery(Some(self.merge_copy()?)),
            Action::Upload(_) | Action::DeleteRemote => self.check(),
            _ => Ok(()), // 只影响本地的操作由 apply 在落盘时核对。
        }
    }

    fn merge_copy(&self) -> io::Result<&RecoveryCopy> {
        self.merge_backup
            .as_deref()
            .ok_or_else(|| io::ErrorKind::InvalidInput.into())
    }

    pub(super) fn apply(
        &self,
        action: Action<'_>,
        baseline: &Path,
        recovery: &Path,
        summary: &mut SyncSummary,
    ) -> io::Result<()> {
        self.check()?;
        let saved;
        let copy = match (&action, self.local) {
            (Action::Merge(..), _) => Some(self.merge_copy()?),
            (Action::Download(_) | Action::DeleteLocal | Action::Conflict(_), Some(local)) => {
                saved = if matches!(action, Action::Conflict(_)) {
                    self.conflict_copy(local, baseline)?
                } else {
                    self.backup(local, recovery)?
                };
                Some(&saved)
            }
            _ => None,
        };
        let result = self.commit_local(action, copy, summary);
        if let Some(copy) = copy
            && (result.is_ok() || copy.verify().is_ok())
        {
            summary.recovery.push(copy.path().to_owned());
        }
        result
    }

    fn commit_local(
        &self,
        action: Action<'_>,
        copy: Option<&RecoveryCopy>,
        summary: &mut SyncSummary,
    ) -> io::Result<()> {
        let validate = || self.check_with_recovery(copy);
        let write = |bytes: &[u8]| {
            if copy.is_some() {
                self.check()?;
            }
            save_checked(&self.path, bytes, self.local.is_none(), &|_| validate())
        };
        match action {
            Action::Agree => {}
            Action::Upload(_) => summary.uploaded += 1,
            Action::DeleteRemote => summary.deleted_remote += 1,
            Action::DeleteLocal => {
                validate()?;
                fs::remove_file(&self.path)?;
                summary.deleted_local += 1;
            }
            Action::Download(bytes) => {
                write(&bytes.bytes()?)?;
                summary.downloaded += 1;
            }
            Action::Merge(_, bytes) => {
                write(&bytes.bytes()?)?;
                summary.merged += 1;
            }
            Action::Conflict(bytes) => {
                write(&bytes.bytes()?)?;
                summary.conflicts += 1;
            }
        }
        Ok(())
    }
}

/// 每一层都必须是本机私有目录，不能借用中间目录的链接写到其他位置。
fn private_parents(base: &Path, dir: &Path) -> io::Result<()> {
    let relative = dir.strip_prefix(base).map_err(io::Error::other)?;
    private_dir(base)?;
    let mut parent = base.to_path_buf();
    for name in relative {
        parent.push(name);
        private_dir(&parent)?;
    }
    Ok(())
}
