//! 仅手动扫描恢复目录。按来源保留较新版本，不根据文件年龄直接删除。
use std::collections::{BTreeMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use plinth_backend::fs::{self, Metadata, Stamp};
use plinth_config::files::{FILE_RECOVERY, SYNC_RECOVERY, instance_id};
use plinth_editor::FileRevision;

#[derive(Debug)]
struct CopyInfo {
    path: PathBuf,
    hash: String,
    info: Metadata,
    time: Stamp,
    id: String,
}

fn digest(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

// 文件副本按类型和原路径摘要分组，同步副本按工作区和相对路径分组。
// 旧命名、临时文件及未知布局一律不参与。
fn identify(relative: &Path) -> Option<(PathBuf, String)> {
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
                && matches!(kind, "disk" | "draft")
                && digest(owner)
                && digest(hash)
                && index
                    .parse::<u8>()
                    .is_ok_and(|n| n < 100 && n.to_string() == index)
                && stem.chars().count() <= 20
                && stem
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_')))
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

impl CopyInfo {
    fn unchanged(&self, state: &Path) -> io::Result<bool> {
        for dir in self.path.ancestors().skip(1).take_while(|p| *p != state) {
            let info = fs::symlink_metadata(dir)?;
            if !info.is_dir() || info.cloud_placeholder {
                return Ok(false);
            }
        }
        Ok(fs::symlink_metadata(&self.path)? == self.info
            && instance_id(&self.path)?.as_ref() == Some(&self.id))
    }

    fn verify(&self, state: &Path) -> io::Result<bool> {
        // 加密对象的名称是带密钥摘要，不能仅凭本机明文认领。
        Ok(self.unchanged(state)?
            && FileRevision::read_at(&self.path, self.info)?.hex() == self.hash
            && self.unchanged(state)?)
    }
}

#[derive(Debug)]
struct Group {
    keep: CopyInfo,
    old: Vec<CopyInfo>,
}

#[derive(Debug)]
pub(crate) struct Plan {
    pub(super) state: PathBuf,
    groups: Vec<Group>,
}

#[derive(Debug, Default)]
pub(crate) struct Report {
    pub(super) moved: usize,
    pub(super) skipped: usize,
    pub(super) failed: usize,
    pub(super) error: Option<String>,
}

impl Plan {
    pub(super) fn scan(state: PathBuf, now: SystemTime) -> io::Result<Self> {
        let cutoff = Stamp::from(
            now.checked_sub(super::super::discarded::DISCARDED_RETENTION)
                .ok_or(io::ErrorKind::InvalidInput)?,
        );
        let mut copies: BTreeMap<PathBuf, Vec<CopyInfo>> = BTreeMap::new();
        let mut dirs = vec![state.join(FILE_RECOVERY), state.join(SYNC_RECOVERY)];
        while let Some(dir) = dirs.pop() {
            match fs::symlink_metadata(&dir) {
                Err(e) if e.kind() == io::ErrorKind::NotFound && dir.parent() == Some(&state) => {
                    continue;
                }
                Ok(m) if m.is_dir() && !m.cloud_placeholder => {}
                Ok(_) => return Err(io::ErrorKind::NotADirectory.into()),
                Err(e) => return Err(e),
            }
            for entry in fs::read_dir(&dir)? {
                let path = entry?.path();
                let info = fs::symlink_metadata(&path)?;
                if info.cloud_placeholder {
                    continue;
                }
                if info.is_dir() && dir.starts_with(state.join(SYNC_RECOVERY)) {
                    dirs.push(path);
                    continue;
                }
                if !info.is_file() || info.unix.is_some_and(|u| u.nlink != 1) {
                    continue;
                }
                let rel = path.strip_prefix(&state).map_err(io::Error::other)?;
                let Some((owner, hash)) = identify(rel) else {
                    continue;
                };
                let Some(time) = info.modified else { continue };
                let Some(id) = instance_id(&path)? else {
                    continue;
                };
                copies.entry(owner).or_default().push(CopyInfo {
                    path,
                    hash,
                    info,
                    time,
                    id,
                });
            }
        }
        let mut groups = Vec::new();
        for mut old in copies.into_values() {
            if old.len() < 2 {
                continue;
            }
            old.sort_by_key(|c| c.time);
            let Some(keep) = old.pop() else { continue };
            old.retain(|c| c.time < cutoff && c.time < keep.time);
            if old.is_empty() || !keep.verify(&state)? {
                continue;
            }
            let mut verified = Vec::new();
            for copy in old {
                if copy.verify(&state)? {
                    verified.push(copy);
                }
            }
            if !verified.is_empty() {
                groups.push(Group {
                    keep,
                    old: verified,
                });
            }
        }
        Ok(Self { state, groups })
    }

    pub(super) fn candidates(&self) -> impl Iterator<Item = &Path> {
        self.groups
            .iter()
            .flat_map(|g| g.old.iter().map(|c| c.path.as_path()))
    }

    pub(super) fn apply(
        &self,
        open: &[PathBuf],
        trash: impl Fn(&Path) -> io::Result<()>,
    ) -> Report {
        let mut report = Report::default();
        let open_ids: HashSet<_> = open
            .iter()
            .filter_map(|p| instance_id(p).ok().flatten())
            .collect();
        let open: HashSet<_> = open.iter().collect();
        for group in &self.groups {
            if !group.keep.verify(&self.state).unwrap_or(false) {
                report.skipped += group.old.len();
                continue;
            }
            for copy in &group.old {
                if open.contains(&copy.path)
                    || open_ids.contains(&copy.id)
                    || !copy.verify(&self.state).unwrap_or(false)
                {
                    report.skipped += 1;
                    continue;
                }
                let Ok(_lock) = plinth_config::recovery::lock_copy_directory(&copy.path) else {
                    report.skipped += 1;
                    continue;
                };
                if !copy.unchanged(&self.state).unwrap_or(false)
                    || !group.keep.unchanged(&self.state).unwrap_or(false)
                {
                    report.skipped += 1;
                    continue;
                }
                match trash(&copy.path) {
                    Ok(()) => report.moved += 1,
                    Err(e) => {
                        report.failed += 1;
                        report
                            .error
                            .get_or_insert_with(|| format!("{} ({e})", copy.path.display()));
                    }
                }
            }
        }
        report
    }
}
