//! 跨卷无法原子改名。先核对完整副本，再复查原件，最后将原件交给系统回收站。

use super::{Copying, copy_checked};
use crate::FileRevision;
use plinth_backend::fs::{self, Metadata};
use plinth_i18n::t;
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

#[derive(PartialEq, Eq)]
enum Content {
    File(FileRevision),
    Link(PathBuf),
    Directory,
}

type Manifest = BTreeMap<PathBuf, (Metadata, Content)>;

fn changed() -> io::Error {
    io::Error::other(t!("editor-original-changed"))
}

impl Copying {
    fn manifest(&self, root: &Path) -> io::Result<Manifest> {
        let mut items = BTreeMap::new();
        let mut pending = vec![root.to_owned()];
        while let Some(path) = pending.pop() {
            self.check_cancelled()?;
            let meta = fs::symlink_metadata(&path)?;
            if meta.cloud_placeholder {
                return Err(io::ErrorKind::Unsupported.into());
            }
            let content = match meta.kind {
                fs::Kind::File => Content::File(FileRevision::read_at(&path, meta)?),
                fs::Kind::Symlink => Content::Link(fs::read_link(&path)?),
                fs::Kind::Dir => {
                    for entry in fs::read_dir(&path)? {
                        pending.push(entry?.path());
                    }
                    Content::Directory
                }
                fs::Kind::Other => return Err(io::ErrorKind::Unsupported.into()),
            };
            if !meta.is_file() && fs::symlink_metadata(&path)? != meta {
                return Err(changed());
            }
            items.insert(
                path.strip_prefix(root)
                    .map_err(io::Error::other)?
                    .to_owned(),
                (meta, content),
            );
        }
        Ok(items)
    }

    /// 用于本机排他改名返回跨卷错误时。核对每条相对路径、文件原始字节和链接目标。
    /// 最终核对后仍可能有其他写入者，因此只允许把原件送入系统回收站。
    ///
    /// # Errors
    ///
    /// 目标已存在、复制取消、内容不一致或原件无法回收时返回错误。已发布的副本保留。
    pub fn move_across_volumes(
        &self,
        from: &Path,
        to: &Path,
        trash: impl FnOnce(&Path) -> io::Result<()>,
    ) -> io::Result<()> {
        if plinth_backend::is_remote(from) || plinth_backend::is_remote(to) {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let original = self.manifest(from)?;
        let links = |source: &Path, dest: &Path| fs::copy_symlink(source, dest);
        copy_checked(from, to, links, self, |staged| {
            self.verify_copy(&original, staged)
        })?;
        self.finish_move(from, to, &original, trash).map_err(|e| {
            io::Error::new(
                e.kind(),
                t!(
                    "workspace-tree-copy-retained",
                    path = to.display().to_string(),
                    error = e.to_string()
                ),
            )
        })
    }

    fn verify_copy(&self, original: &Manifest, copy: &Path) -> io::Result<()> {
        let copied = self.manifest(copy)?;
        // 不同卷上 inode、修改时间和目录大小不同。路径、种类和内容须完全一致。
        if original
            .iter()
            .map(|(p, (_, c))| (p, c))
            .ne(copied.iter().map(|(p, (_, c))| (p, c)))
        {
            return Err(changed());
        }
        Ok(())
    }

    fn finish_move(
        &self,
        from: &Path,
        to: &Path,
        original: &Manifest,
        trash: impl FnOnce(&Path) -> io::Result<()>,
    ) -> io::Result<()> {
        self.verify_copy(original, to)?;
        if &self.manifest(from)? != original {
            return Err(changed());
        }
        self.check_cancelled()?;
        trash(from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::scratch;
    use std::fs;

    #[test]
    fn cross_volume_rechecks_both_trees_before_retiring_source() {
        for case in ["source", "added", "target", "missing", "cancel"] {
            let dir = scratch(case);
            let from = dir.join("from");
            let to = dir.join("to");
            fs::create_dir_all(from.join("nested")).unwrap();
            fs::write(from.join("nested/note"), "old").unwrap();
            let copying = Copying::default();
            let before = copying.manifest(&from).unwrap();
            super::super::copy_item(&from, &to, super::super::copy_symlink, &copying).unwrap();
            match case {
                "source" => fs::write(from.join("nested/note"), "new").unwrap(),
                "added" => fs::write(from.join("nested/new"), "late").unwrap(),
                "target" => fs::write(to.join("nested/note"), "bad").unwrap(),
                "missing" => fs::remove_file(to.join("nested/note")).unwrap(),
                _ => copying.cancel(),
            }
            assert!(
                copying
                    .finish_move(&from, &to, &before, |_| panic!("must retain source"))
                    .is_err()
            );
            assert!(from.join("nested/note").exists());
            assert_eq!(from.join("nested/new").exists(), case == "added");
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn cross_volume_move_only_retires_verified_originals() {
        let dir = scratch("verified");
        let from = dir.join("from");
        let to = dir.join("to");
        let trash = dir.join("trash");
        fs::create_dir_all(&from).unwrap();
        fs::write(from.join("note"), "ok").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("note", from.join("link")).unwrap();
        let copying = Copying::default();
        let error = copying
            .move_across_volumes(&from, &to, |_| Err(io::ErrorKind::PermissionDenied.into()))
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert!(from.exists() && to.exists());
        fs::remove_dir_all(&to).unwrap();
        copying
            .move_across_volumes(&from, &to, |path| fs::rename(path, &trash))
            .unwrap();
        assert!(!from.exists() && trash.exists());
        assert_eq!(fs::read(to.join("note")).unwrap(), b"ok");
        #[cfg(unix)]
        assert_eq!(fs::read_link(to.join("link")).unwrap(), Path::new("note"));
        fs::remove_dir_all(dir).unwrap();
    }
}
