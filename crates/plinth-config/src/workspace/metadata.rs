//! Both shared files use the same write lock, revision checks and backend.
//! Reading project preferences never initializes a folder or repairs Git rules.

use std::io::{self, ErrorKind};
use std::path::Path;

use plinth_backend::{fs, is_workspace_metadata};
use sha2::{Digest, Sha256};

use super::{ATTRIBUTION_GITIGNORE, DEFAULT_GITIGNORE, V1_GITIGNORE, WorkspaceLayout};
use crate::recovery::LocalVersion;

pub(crate) const CONFIG_LIMIT: usize = 4 << 20;

fn optional_meta(path: &Path) -> io::Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) => Ok(Some(meta)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

// Child creation changes the directory mtime. Check its identity instead.
#[derive(PartialEq, Eq)]
struct Directory {
    unix: Option<(u64, u64)>,
    #[cfg(windows)]
    instance: Option<String>,
}

impl Directory {
    fn open(path: &Path) -> io::Result<Option<Self>> {
        let Some(meta) = optional_meta(path)? else {
            return Ok(None);
        };
        if !meta.is_dir() || meta.cloud_placeholder {
            return Err(ErrorKind::InvalidInput.into());
        }
        Ok(Some(Self {
            unix: meta.unix.map(|m| (m.dev, m.ino)),
            #[cfg(windows)]
            instance: crate::recovery::windows_instance(path)?,
        }))
    }

    fn check(&self, path: &Path) -> io::Result<()> {
        if Self::open(path)?.as_ref() != Some(self) {
            return Err(ErrorKind::AlreadyExists.into());
        }
        Ok(())
    }

    fn publish(&self, path: &Path, old: Option<&LocalVersion>, bytes: &[u8]) -> io::Result<()> {
        let dir = path.parent().ok_or(ErrorKind::InvalidInput)?;
        self.check(dir)?;
        let validate = |target: &Path| {
            self.check(dir)?;
            if let Some(old) = old {
                old.verify(target)?;
            }
            Ok(())
        };
        let options = fs::SaveOptions {
            create_new: old.is_none(),
            remote_version: old.map(|v| (v.meta, v.digest)),
            before_publish: Some(&validate),
            ..Default::default()
        };
        fs::save(path, &options, |out| out.write_all(bytes))
            .map(drop)
            .map_err(|error| match error {
                fs::SaveError::Io(e) => e,
                fs::SaveError::ReadOnly => ErrorKind::PermissionDenied.into(),
                other => io::Error::other(other),
            })
    }

    fn ensure_gitignore(&self, layout: &WorkspaceLayout) -> io::Result<()> {
        let path = layout.gitignore_path();
        let stock = [ATTRIBUTION_GITIGNORE, V1_GITIGNORE];
        let old = if let Some(meta) = optional_meta(&path)? {
            // Never rewrite user rules, symlinks or unhydrated files.
            if !meta.is_file()
                || meta.cloud_placeholder
                || !stock.iter().any(|s| s.len() as u64 == meta.len)
            {
                return Ok(());
            }
            let (bytes, version) = read_version(&path, meta)?;
            if !stock.iter().any(|s| s.as_bytes() == bytes) {
                return Ok(());
            }
            Some(version)
        } else {
            None
        };
        self.publish(&path, old.as_ref(), DEFAULT_GITIGNORE.as_bytes())
    }
}

fn read_version(path: &Path, meta: fs::Metadata) -> io::Result<(Vec<u8>, LocalVersion)> {
    #[cfg(windows)]
    let instance = crate::recovery::windows_instance(path)?;
    let mut bytes = Vec::new();
    fs::read_checked(path, meta, &mut bytes)?;
    let version = LocalVersion {
        meta,
        digest: Sha256::digest(&bytes).into(),
        #[cfg(windows)]
        instance,
    };
    Ok((bytes, version))
}

impl WorkspaceLayout {
    /// Explicitly create a workspace metadata directory and maintain stock Git rules.
    ///
    /// # Errors
    /// Returns a lock or filesystem error without overwriting customized rules.
    pub fn ensure_initialized(&self) -> io::Result<()> {
        if is_workspace_metadata(self.root()) {
            return Err(ErrorKind::InvalidInput.into());
        }
        let _lock = self.try_write_lock()?;
        fs::create_dir_all(self.root())?;
        self.initialize_metadata()?.ensure_gitignore(self)
    }

    fn initialize_metadata(&self) -> io::Result<Directory> {
        let path = self.plinth_dir();
        if let Some(dir) = Directory::open(&path)? {
            return Ok(dir);
        }
        fs::create_dir(&path)?;
        Directory::open(&path)?.ok_or_else(|| ErrorKind::NotFound.into())
    }

    fn config_meta(&self) -> io::Result<Option<fs::Metadata>> {
        let meta = optional_meta(&self.config_path())?;
        if meta.is_some_and(|m| m.len > CONFIG_LIMIT as u64) {
            return Err(ErrorKind::FileTooLarge.into());
        }
        Ok(meta)
    }

    pub(crate) fn read_config(&self) -> io::Result<Option<String>> {
        if is_workspace_metadata(self.root()) {
            return Ok(None);
        }
        let path = self.plinth_dir();
        let dir = match Directory::open(&path) {
            Ok(Some(dir)) => dir,
            Ok(None) => return Ok(None),
            Err(e) if e.kind() == ErrorKind::InvalidInput => return Ok(None),
            Err(e) => return Err(e),
        };
        let Some(meta) = self.config_meta()? else {
            return Ok(None);
        };
        let mut bytes = Vec::new();
        fs::read_checked(&self.config_path(), meta, &mut bytes)?;
        dir.check(&path)?;
        String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| ErrorKind::InvalidData.into())
    }

    pub(crate) fn update_config(
        &self,
        edit: impl FnOnce(&[u8]) -> io::Result<Option<String>>,
    ) -> io::Result<()> {
        if is_workspace_metadata(self.root()) {
            return Err(ErrorKind::InvalidInput.into());
        }
        let _lock = self.try_write_lock()?;
        let root = Directory::open(self.root())?.ok_or(ErrorKind::NotFound)?;
        let path = self.config_path();
        let dir = Directory::open(&self.plinth_dir())?;
        let (bytes, version) = if let Some(directory) = &dir
            && let Some(meta) = self.config_meta()?
        {
            if meta.unix.is_some_and(|m| m.nlink > 1) {
                return Err(ErrorKind::InvalidInput.into());
            }
            let (bytes, version) = read_version(&path, meta)?;
            directory.check(&self.plinth_dir())?;
            (bytes, Some(version))
        } else {
            (Vec::new(), None)
        };
        let text = edit(&bytes)?;
        if text.is_none() && version.is_none() {
            return Ok(());
        }
        root.check(self.root())?;
        let dir = match dir {
            Some(dir) => dir,
            None => self.initialize_metadata()?,
        };
        dir.check(&self.plinth_dir())?;
        // Never repair Git rules for an edit that failed to publish.
        if let Some(text) = text {
            dir.publish(&path, version.as_ref(), text.as_bytes())?;
            dir.ensure_gitignore(self).map_err(|e| {
                io::Error::new(
                    e.kind(),
                    plinth_i18n::t!("config-project-ignore-failed", error = e.to_string()),
                )
            })
        } else {
            if let Some(old) = version {
                old.verify(&path)?;
            }
            dir.ensure_gitignore(self)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_metadata_itself_never_nests_project_files() {
        let root = tempfile::tempdir().unwrap();
        let private = root.path().join(".PLINTH/history");
        std::fs::create_dir_all(&private).unwrap();
        let layout = WorkspaceLayout::new(private);
        assert!(layout.read_config().unwrap().is_none());
        assert!(layout.ensure_initialized().is_err());
        assert!(layout.update_config(|_| Ok(Some("{}".into()))).is_err());
        assert!(!layout.plinth_dir().exists());
    }

    #[test]
    fn late_edits_and_new_targets_are_preserved() {
        let root = tempfile::tempdir().unwrap();
        let layout = WorkspaceLayout::new(root.path());
        layout.ensure_initialized().unwrap();
        let path = layout.config_path();
        for original in [None, Some("first")] {
            if let Some(old) = original {
                std::fs::write(&path, old).unwrap();
            }
            let result = layout.update_config(|_| {
                std::fs::write(&path, "later").unwrap();
                Ok(Some("stale".into()))
            });
            assert!(result.is_err());
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "later");
        }
    }
}
