//! A prepared action can only acknowledge its own version of a single path.
use super::*;

pub(super) enum Action<'a> {
    Agree,
    Upload(&'a LocalScanned),
    DeleteRemote,
    Download(Vec<u8>),
    DeleteLocal,
    Merge(ManifestEntry, Vec<u8>),
    Conflict(Vec<u8>),
}

impl<'a> Action<'a> {
    pub(super) fn prepare(
        local: Option<&'a LocalScanned>,
        other: Option<&ManifestEntry>,
        base: Option<&ManifestEntry>,
        remote: &dyn RemoteStore,
        key: Option<&[u8; 32]>,
        policy: SyncConflictPolicy,
    ) -> Result<Self, String> {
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
        let incoming = fetch_remote_blob(remote, key, entry)?;
        let Some(local) = local.filter(|_| ours != original) else {
            return Ok(Self::Download(incoming));
        };
        if policy == SyncConflictPolicy::AutoMerge
            && let Some(base) = base
        {
            let original = fetch_remote_blob(remote, key, base)?;
            if let (Some(old), Some(left), Some(right)) =
                (text(&original), text(&local.bytes), text(&incoming))
                && let Merge3Result::Clean(merged) = merge3(old, left, right)
            {
                let entry = build_local_entry(key, merged.as_bytes(), entry.modified_unix);
                return Ok(Self::Merge(entry, merged.into_bytes()));
            }
        }
        Ok(Self::Conflict(incoming))
    }

    pub(super) fn upload(&self) -> Option<(&ManifestEntry, &[u8])> {
        match self {
            Self::Upload(f) => Some((&f.entry, &f.bytes)),
            Self::Merge(entry, bytes) => Some((entry, bytes)),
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
    root_meta: fs::Metadata,
    pub(super) rel: &'a str,
    path: PathBuf,
    local: Option<&'a LocalScanned>,
    allowed: &'a dyn Fn(&Path) -> bool,
}

impl<'a> Target<'a> {
    pub(super) fn new(
        root: &'a Path,
        root_meta: fs::Metadata,
        rel: &'a str,
        local: Option<&'a LocalScanned>,
        allowed: &'a dyn Fn(&Path) -> bool,
    ) -> Self {
        let path = local.map_or_else(|| root.join(rel), |f| f.abs_path.clone());
        Self {
            root,
            root_meta,
            rel,
            path,
            local,
            allowed,
        }
    }

    pub(super) fn check(&self) -> io::Result<()> {
        if !(self.allowed)(&self.path) {
            return Err(io::Error::other("Unsaved document or expired sync request"));
        }
        let current = fs::symlink_metadata(self.root)?;
        if !current.is_dir()
            || current.cloud_placeholder
            || current.created != self.root_meta.created
            || current.unix.map(|m| (m.dev, m.ino)) != self.root_meta.unix.map(|m| (m.dev, m.ino))
        {
            return Err(io::Error::other("Workspace directory changed"));
        }
        // An unscanned path is absent only if the directory entry really is missing.
        let mut dir = self.root.to_path_buf();
        let parent = self
            .path
            .parent()
            .and_then(|p| p.strip_prefix(self.root).ok())
            .ok_or_else(|| io::Error::other("Invalid sync parent"))?;
        for component in parent {
            dir.push(component);
            match fs::symlink_metadata(&dir) {
                Ok(m) if m.is_dir() && !m.cloud_placeholder => {}
                Ok(_) => return Err(io::Error::other("Sync parent changed or unavailable")),
                Err(e) if self.local.is_none() && e.kind() == io::ErrorKind::NotFound => {
                    return Ok(());
                }
                Err(e) => return Err(e),
            }
        }
        match (self.local, fs::symlink_metadata(&self.path)) {
            (None, Err(e)) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            (Some(f), Ok(meta)) if meta == f.meta && fs::read(&self.path)? == f.bytes => Ok(()),
            (_, Err(e)) => Err(e),
            _ => Err(io::Error::other("Local version changed or unavailable")),
        }
    }

    fn preserve(
        &self,
        local: &LocalScanned,
        baseline: &Path,
        recovery: &Path,
        conflict: bool,
    ) -> io::Result<PathBuf> {
        if conflict {
            if let Some((dir, file)) = self.rel.rsplit_once('/')
                && dir
                    .rsplit('/')
                    .next()
                    .is_some_and(|name| name.eq_ignore_ascii_case(".plinth"))
            {
                let dir = baseline
                    .with_extension("conflicts")
                    .join(Path::new(dir).parent().unwrap_or(Path::new("")));
                ensure_private_dir(&dir)?;
                return write_sync_conflict_copy(&dir, file, &local.bytes);
            }
            return write_sync_conflict_copy(self.root, self.rel, &local.bytes);
        }
        self.backup(local, recovery)
    }

    fn backup(&self, local: &LocalScanned, recovery: &Path) -> io::Result<PathBuf> {
        let dir = recovery.join(&local.entry.blob_hash);
        ensure_private_dir(&dir)?;
        let copy = dir.join(self.rel);
        if !fs::exists(&copy) {
            save_checked(&copy, &local.bytes, true, &|_| Ok(()))?;
        } else if !fs::symlink_metadata(&copy)?.is_file() || fs::read(&copy)? != local.bytes {
            return Err(io::Error::other("Invalid sync recovery copy"));
        }
        Ok(copy)
    }

    pub(super) fn preflight(
        &self,
        action: &Action<'_>,
        recovery: &Path,
        summary: &mut SyncSummary,
    ) -> io::Result<()> {
        self.check()?;
        // 合并会同时改变两端。先确认能恢复本地原稿，再让其他设备看到合并版本。
        if matches!(action, Action::Merge(..))
            && let Some(local) = self.local
        {
            summary.recovery.push(self.backup(local, recovery)?);
            self.check()?;
        }
        Ok(())
    }

    pub(super) fn apply(
        &self,
        action: Action<'_>,
        baseline: &Path,
        recovery: &Path,
        summary: &mut SyncSummary,
    ) -> io::Result<()> {
        self.check()?;
        if matches!(
            action,
            Action::Download(_) | Action::DeleteLocal | Action::Merge(..) | Action::Conflict(_)
        ) && let Some(local) = self.local
        {
            let saved = self.preserve(
                local,
                baseline,
                recovery,
                matches!(action, Action::Conflict(_)),
            )?;
            if !matches!(action, Action::Merge(..)) {
                summary.recovery.push(saved);
            }
            self.check()?;
        }
        let write =
            |bytes: &[u8]| save_checked(&self.path, bytes, self.local.is_none(), &|_| self.check());
        match action {
            Action::Agree => {}
            Action::Upload(_) => summary.uploaded += 1,
            Action::DeleteRemote => summary.deleted_remote += 1,
            Action::DeleteLocal => {
                fs::remove_file(&self.path)?;
                summary.deleted_local += 1;
            }
            Action::Download(bytes) => {
                write(&bytes)?;
                summary.downloaded += 1;
            }
            Action::Merge(_, bytes) => {
                write(&bytes)?;
                summary.merged += 1;
            }
            Action::Conflict(bytes) => {
                write(&bytes)?;
                summary.conflicts += 1;
            }
        }
        Ok(())
    }
}
