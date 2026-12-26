//! 导出只覆盖用户选中的主文件。资源先在私有目录准备，确认不会覆盖其他文件后
//! 排他创建，最后复核所有依赖和主文件版本。失败时不删除可能已被其他文档引用的资源。

use std::io;
use std::path::{Path, PathBuf};

use plinth_backend::fs::{self, Metadata, SaveOptions};
use plinth_editor::FileRevision;
use plinth_i18n::t;

use super::ExportSnapshot;
use crate::app::workspace::note_io;

pub(super) fn version(path: &Path) -> io::Result<Option<Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) => Ok(Some(meta)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn save(
    snapshot: &ExportSnapshot,
    assets: &[Asset],
    write: impl FnOnce(&mut dyn io::Write) -> io::Result<()>,
) -> io::Result<()> {
    let target = &snapshot.target;
    let expected = snapshot
        .target_version
        .as_ref()
        .map_err(|e| io::Error::new(e.kind(), e.to_string()))?;
    let _lock = note_io::acquire_workspace_write_lock(snapshot.target_workspace.as_deref())
        .map_err(io::Error::other)?;
    if version(target)? != *expected {
        return Err(io::Error::other(t!("editor-original-changed")));
    }
    let revision = expected
        .map(|meta| FileRevision::read_at(target, meta))
        .transpose()?;
    if let Some(parent) = target.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    // 主文件通过权限、链接身份检查且写完临时文件后，才发布新增资源。
    let options = SaveOptions {
        create_new: expected.is_none(),
        remote_version: expected
            .zip(revision)
            .map(|(meta, rev)| (meta, rev.sha256())),
        before_publish: Some(&|path| {
            for asset in assets {
                asset.publish()?;
            }
            if let (Some(meta), Some(revision)) = (*expected, revision) {
                revision.verify_at(path, meta)?;
            }
            Ok(())
        }),
        ..SaveOptions::default()
    };
    fs::save(target, &options, write)
        .map(drop)
        .map_err(io::Error::other)
}

pub(super) fn bytes(snapshot: &ExportSnapshot, bytes: &[u8]) -> Result<(), String> {
    save(snapshot, &[], |out| out.write_all(bytes)).map_err(|e| e.to_string())
}

pub(super) fn bundle(
    snapshot: &ExportSnapshot,
    render: impl FnOnce(&Path) -> io::Result<()>,
) -> Result<(), String> {
    stage(snapshot, render).map_err(|e| e.to_string())
}

fn stage(
    snapshot: &ExportSnapshot,
    render: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    let target = &snapshot.target;
    let parent = target.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let mut stage = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        stage.permissions(std::fs::Permissions::from_mode(0o700));
    }
    let stage = stage.prefix("plinth-export-").tempdir()?;
    let document = stage
        .path()
        .join(target.file_name().ok_or(io::ErrorKind::InvalidInput)?);
    render(&document)?;
    let mut assets = Vec::new();
    for item in fs::read_dir(stage.path())? {
        let item = item?;
        if item.path() == document {
            continue;
        }
        if !item.kind.is_dir() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let dir = parent.join(&item.name);
        if version(&dir)?.is_some_and(|meta| !meta.is_dir()) {
            return Err(occupied(&dir));
        }
        for entry in fs::read_dir(item.path())? {
            let entry = entry?;
            assets.push(Asset::prepare(entry.path(), dir.join(entry.name))?);
        }
    }
    let metadata = fs::symlink_metadata(&document)?;
    save(snapshot, &assets, |out| {
        fs::read_checked(&document, metadata, out)
    })
}

fn occupied(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::AlreadyExists,
        t!("export-asset-occupied", path = path.display().to_string()),
    )
}

struct Asset {
    staged: PathBuf,
    output: PathBuf,
    metadata: Metadata,
    existing: Option<(Metadata, FileRevision)>,
}

impl Asset {
    fn prepare(staged: PathBuf, output: PathBuf) -> io::Result<Self> {
        let metadata = fs::symlink_metadata(&staged)?;
        if !metadata.is_file() || metadata.cloud_placeholder {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let existing = if let Some(meta) = version(&output)? {
            let revision = FileRevision::read_at(&staged, metadata)?;
            if !meta.is_file()
                || meta.len != metadata.len
                || revision.verify_at(&output, meta).is_err()
            {
                return Err(occupied(&output));
            }
            Some((meta, revision))
        } else {
            None
        };
        Ok(Self {
            staged,
            output,
            metadata,
            existing,
        })
    }

    fn publish(&self) -> io::Result<()> {
        let directory = self.output.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let check = |_: &Path| {
            if !fs::symlink_metadata(directory)?.is_dir() {
                return Err(occupied(directory));
            }
            Ok(())
        };
        if let Some((meta, revision)) = self.existing {
            check(&self.output)?;
            return revision.verify_at(&self.output, meta);
        }
        fs::create_dir_all(directory)?;
        check(&self.output)?;
        let options = SaveOptions {
            create_new: true,
            before_publish: Some(&check),
            ..SaveOptions::default()
        };
        fs::save(&self.output, &options, |out| {
            fs::read_checked(&self.staged, self.metadata, out)
        })
        .map(drop)
        .map_err(io::Error::other)
    }
}
