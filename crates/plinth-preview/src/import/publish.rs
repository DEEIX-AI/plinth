//! Local-only staged publication. A failed stage is never merged into a retry.
use super::{PreparedImport, foundation, source::SourceTree};
use plinth_backend::fs;
use std::{
    collections::BTreeSet,
    io::{self, ErrorKind},
    path::{Path, PathBuf},
};

// Preview cannot depend on config. Compare only local canonical paths with
// one another, including any Windows verbatim prefix.
#[allow(
    clippy::disallowed_methods,
    reason = "internal local-only scope check; canonical paths are never exported"
)]
fn physical(path: &Path) -> Result<PathBuf, String> {
    std::fs::canonicalize(path).map_err(|e| e.to_string())
}

fn existing_parent(path: &Path) -> Result<PathBuf, String> {
    let mut ancestor = path;
    loop {
        match fs::symlink_metadata(ancestor) {
            Ok(m) if m.is_dir() && !m.cloud_placeholder => {
                return Ok(physical(ancestor)?
                    .join(path.strip_prefix(ancestor).map_err(|e| e.to_string())?));
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {
                ancestor = ancestor.parent().ok_or("No local parent")?
            }
            _ => {
                return Err(
                    "Destination parent must be a local directory, not a link or placeholder"
                        .into(),
                );
            }
        }
    }
}

pub(super) fn target(source: &Path, dest: &Path) -> Result<PathBuf, String> {
    if plinth_backend::is_remote(source)
        || plinth_backend::is_remote(dest)
        || fs::is_symlink(source)
    {
        return Err("Import requires local paths without source symlinks".into());
    }
    let source = physical(source)?;
    let dest = std::path::absolute(dest).map_err(|e| e.to_string())?;
    let name = dest
        .file_name()
        .and_then(|p| p.to_str())
        .ok_or("Expected a destination name")?;
    let parent = dest.parent().ok_or("Missing destination parent")?;
    if parent
        .components()
        .any(|c| c == std::path::Component::ParentDir)
    {
        return Err("Resolve .. in the destination first".into());
    }
    let base = existing_parent(parent)?;
    if plinth_backend::is_workspace_metadata(&base.join(name)) {
        return Err("Cannot import into private workspace metadata".into());
    }
    if base.starts_with(&source) || base.join(name) == source {
        return Err("Cannot import into the source".into());
    }
    for n in 1..=10000 {
        let candidate = if n == 1 {
            dest.clone()
        } else {
            parent.join(format!("{name}-{n}"))
        };
        match fs::symlink_metadata(&candidate) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(candidate),
            Err(e) => return Err(format!("Cannot inspect destination: {e}")),
            Ok(_) => continue,
        }
    }
    Err("No unused destination name".into())
}

pub(super) fn scope(output: &Path) -> Result<PathBuf, String> {
    existing_parent(output.parent().ok_or("Missing output parent")?)
}

fn private_dir(path: &Path) -> io::Result<()> {
    // Backend create_dir has no mode argument. Set 0700 at creation, before
    // any untrusted sibling process can put links inside the stage.
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new().mode(0o700).create(path)
    }
    #[cfg(not(unix))]
    fs::create_dir(path)
}

fn stage_dir(parent: &Path) -> io::Result<PathBuf> {
    for n in 1..=10000 {
        let path = parent.join(format!(".plinth-import-{}-{n}", std::process::id()));
        match private_dir(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(ErrorKind::AlreadyExists.into())
}

impl PreparedImport {
    fn recheck(&self) -> Result<(), String> {
        if target(&self.source, &self.destination)? != self.report.output_dir
            || scope(&self.report.output_dir)? != self.parent_scope
        {
            return Err("Destination changed; rerun preflight".into());
        }
        let current = SourceTree::load(&self.source)?;
        if foundation::revision(&current) != self.revision {
            return Err("Source changed; rerun preflight".into());
        }
        Ok(())
    }

    /// Publish after the caller acquires the destination workspace lock.
    ///
    /// # Errors
    /// Returns the recovery directory on any failure after staging begins.
    pub fn publish(self) -> Result<super::ImportReport, String> {
        self.publish_cancellable(|| false)
    }

    #[cfg(test)]
    pub(super) fn publish_with(
        self,
        before: impl FnMut(&Path) -> io::Result<()>,
    ) -> Result<super::ImportReport, String> {
        self.publish_checked(before, || false)
    }

    /// Check for cancellation before staging each file and before publication.
    ///
    /// # Errors
    /// A cancelled stage is retained with the same recovery guarantees as a failed write.
    pub fn publish_cancellable(
        self,
        cancelled: impl Fn() -> bool,
    ) -> Result<super::ImportReport, String> {
        self.publish_checked(|_| Ok(()), cancelled)
    }

    fn publish_checked(
        self,
        mut before: impl FnMut(&Path) -> io::Result<()>,
        cancelled: impl Fn() -> bool,
    ) -> Result<super::ImportReport, String> {
        let check_cancel = || {
            if cancelled() {
                Err("Import cancelled".to_owned())
            } else {
                Ok(())
            }
        };
        check_cancel()?;
        self.recheck()?;
        check_cancel()?;

        let parent = self.report.output_dir.parent().ok_or("No output parent")?;
        let mut missing = Vec::new();
        for dir in parent.ancestors() {
            if fs::is_dir(dir) {
                break;
            }
            missing.push(dir);
        }
        for dir in missing.into_iter().rev() {
            private_dir(dir).map_err(|e| format!("Failed to create output parent: {e}"))?;
        }
        let stage = stage_dir(parent).map_err(|e| format!("Cannot create private stage: {e}"))?;
        let mut write = || -> Result<(), String> {
            let identity = fs::symlink_metadata(&stage).map_err(|e| e.to_string())?;
            let check_stage = || -> Result<(), String> {
                let current = fs::symlink_metadata(&stage).map_err(|e| e.to_string())?;
                if !current.is_dir()
                    || current.created != identity.created
                    || current.unix.map(|v| (v.dev, v.ino)) != identity.unix.map(|v| (v.dev, v.ino))
                {
                    return Err("Stage directory replaced".into());
                }
                Ok(())
            };
            let mut directories = BTreeSet::new();
            for (rel, bytes) in self.files() {
                check_cancel()?;
                let path = stage.join(rel);
                before(&path).map_err(|e| e.to_string())?;
                check_stage()?;
                let mut dir = stage.clone();
                for part in Path::new(rel).parent().into_iter().flat_map(Path::iter) {
                    dir.push(part);
                    if directories.insert(dir.clone()) {
                        private_dir(&dir)
                            .map_err(|e| format!("Cannot create directory for {rel}: {e}"))?;
                    } else if fs::is_symlink(&dir) {
                        return Err(format!("Link in stage: {rel}"));
                    }
                }
                fs::create_new(&path, bytes)
                    .and_then(|()| fs::set_mode(&path, 0o600))
                    .map_err(|e| format!("Cannot stage {rel}: {e}"))?;
            }
            self.recheck()?;
            check_stage()?;
            let mut count = 0;
            for dir in std::iter::once(&stage).chain(&directories) {
                if fs::is_symlink(dir) {
                    return Err("Directory replaced by link in stage".into());
                }
                for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
                    entry.map_err(|e| e.to_string())?;
                    count += 1;
                }
            }
            if count != directories.len() + self.files().count() {
                return Err("Unexpected stage contents".into());
            }
            for (rel, bytes) in self.files() {
                check_cancel()?;
                let path = stage.join(rel);
                let meta = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
                let mut data = Vec::new();
                if meta.unix.is_some_and(|m| m.nlink != 1)
                    || meta.len != bytes.len() as u64
                    || fs::read_checked(&path, meta, &mut data).is_err()
                    || data != bytes
                {
                    return Err(format!("Verification failed: {rel}"));
                }
            }
            check_stage()?;
            check_cancel()?;
            fs::rename_no_replace(&stage, &self.report.output_dir)
                .map_err(|e| format!("Cannot publish: {e}"))
        };

        write().map_err(|e| {
            format!(
                "{e}. Unpublished recovery files retained at {}",
                stage.display()
            )
        })?;
        Ok(self.report)
    }
}
