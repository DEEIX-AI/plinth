//! 内存虚拟文件系统：在 `wasm32`（以及需要的单元测试）中替代本机磁盘访问。

#![cfg_attr(
    not(target_arch = "wasm32"),
    allow(dead_code, reason = "wasm32-only; not called on desktop")
)]

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use web_time::SystemTime;

use crate::local::save::{SaveError, SaveOptions};
use crate::meta::{Kind, Metadata, Stamp};

const UTF8_BOM: [u8; 3] = [0xEF, 0xBB, 0xBF];

#[derive(Clone)]
enum Entry {
    Dir { modified: Stamp },
    File { data: Arc<Vec<u8>>, modified: Stamp },
}

struct Store {
    entries: BTreeMap<PathBuf, Entry>,
}

fn store() -> &'static Mutex<Store> {
    static VFS: OnceLock<Mutex<Store>> = OnceLock::new();
    VFS.get_or_init(|| {
        let mut entries = BTreeMap::new();
        entries.insert(
            PathBuf::from("/"),
            Entry::Dir {
                modified: now_stamp(),
            },
        );
        Mutex::new(Store { entries })
    })
}

fn now_stamp() -> Stamp {
    Stamp::from(SystemTime::now())
}

/// 将任意路径规范化为以 `/` 开头的逻辑路径。
pub fn normalize_path(path: &Path) -> PathBuf {
    let mut parts: Vec<OsString> = Vec::new();
    for comp in path.components() {
        match comp {
            Component::RootDir | Component::Prefix(_) | Component::CurDir => {}
            Component::ParentDir => {
                parts.pop();
            }
            Component::Normal(seg) => parts.push(seg.to_os_string()),
        }
    }
    if parts.is_empty() {
        return PathBuf::from("/");
    }
    let mut out = PathBuf::from("/");
    for part in parts {
        out.push(part);
    }
    out
}

fn metadata_of(entry: &Entry) -> Metadata {
    match entry {
        Entry::Dir { modified } => Metadata {
            kind: Kind::Dir,
            len: 0,
            modified: Some(*modified),
            created: Some(*modified),
            readonly: false,
            cloud_placeholder: false,
            unix: None,
        },
        Entry::File { data, modified } => Metadata {
            kind: Kind::File,
            len: data.len() as u64,
            modified: Some(*modified),
            created: Some(*modified),
            readonly: false,
            cloud_placeholder: false,
            unix: None,
        },
    }
}

fn ensure_ancestors(entries: &mut BTreeMap<PathBuf, Entry>, path: &Path, now: Stamp) {
    let mut cur = PathBuf::from("/");
    entries
        .entry(cur.clone())
        .or_insert(Entry::Dir { modified: now });
    let Some(parent) = path.parent() else {
        return;
    };
    for comp in parent.components() {
        if let Component::Normal(seg) = comp {
            cur.push(seg);
            entries
                .entry(cur.clone())
                .or_insert(Entry::Dir { modified: now });
        }
    }
}

/// 清空内存文件系统并只保留根目录 `/`。
pub fn reset() {
    let mut guard = store().lock().unwrap_or_else(|e| e.into_inner());
    guard.entries.clear();
    guard.entries.insert(
        PathBuf::from("/"),
        Entry::Dir {
            modified: now_stamp(),
        },
    );
}

/// 在内存文件系统中预先创建目录及其所有上级目录。
pub fn seed_dir(path: impl AsRef<Path>) {
    let path = normalize_path(path.as_ref());
    let now = now_stamp();
    let mut guard = store().lock().unwrap_or_else(|e| e.into_inner());
    ensure_ancestors(&mut guard.entries, &path, now);
    guard
        .entries
        .entry(path)
        .or_insert(Entry::Dir { modified: now });
}

/// 在内存文件系统中预先写入文件（自动创建上级目录）。
pub fn seed_file(path: impl AsRef<Path>, contents: impl AsRef<[u8]>) {
    let path = normalize_path(path.as_ref());
    let now = now_stamp();
    let mut guard = store().lock().unwrap_or_else(|e| e.into_inner());
    ensure_ancestors(&mut guard.entries, &path, now);
    guard.entries.insert(
        path,
        Entry::File {
            data: Arc::new(contents.as_ref().to_vec()),
            modified: now,
        },
    );
}

pub(crate) fn metadata(path: &Path) -> io::Result<Metadata> {
    let path = normalize_path(path);
    let guard = store().lock().unwrap_or_else(|e| e.into_inner());
    guard
        .entries
        .get(&path)
        .map(metadata_of)
        .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
}

pub(crate) fn read(path: &Path) -> io::Result<Vec<u8>> {
    let path = normalize_path(path);
    let guard = store().lock().unwrap_or_else(|e| e.into_inner());
    match guard.entries.get(&path) {
        Some(Entry::File { data, .. }) => Ok(data.as_ref().clone()),
        Some(Entry::Dir { .. }) => Err(io::Error::from(io::ErrorKind::IsADirectory)),
        None => Err(io::Error::from(io::ErrorKind::NotFound)),
    }
}

pub(crate) fn read_to_string(path: &Path) -> io::Result<String> {
    let bytes = read(path)?;
    String::from_utf8(bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

pub(crate) fn open_bytes(path: &Path) -> io::Result<(Metadata, Arc<Vec<u8>>)> {
    let path = normalize_path(path);
    let guard = store().lock().unwrap_or_else(|e| e.into_inner());
    match guard.entries.get(&path) {
        Some(entry @ Entry::File { data, .. }) => Ok((metadata_of(entry), Arc::clone(data))),
        Some(Entry::Dir { .. }) => Err(io::Error::from(io::ErrorKind::IsADirectory)),
        None => Err(io::Error::from(io::ErrorKind::NotFound)),
    }
}

pub(crate) fn create_dir(path: &Path) -> io::Result<()> {
    let path = normalize_path(path);
    let mut guard = store().lock().unwrap_or_else(|e| e.into_inner());
    if guard.entries.contains_key(&path) {
        return Err(io::Error::from(io::ErrorKind::AlreadyExists));
    }
    let parent = path.parent().unwrap_or(Path::new("/"));
    match guard.entries.get(parent) {
        Some(Entry::Dir { .. }) => {}
        Some(Entry::File { .. }) => return Err(io::Error::from(io::ErrorKind::NotADirectory)),
        None => return Err(io::Error::from(io::ErrorKind::NotFound)),
    }
    guard.entries.insert(
        path,
        Entry::Dir {
            modified: now_stamp(),
        },
    );
    Ok(())
}

pub(crate) fn create_dir_all(path: &Path) -> io::Result<()> {
    let path = normalize_path(path);
    let now = now_stamp();
    let mut guard = store().lock().unwrap_or_else(|e| e.into_inner());
    let mut cur = PathBuf::from("/");
    guard
        .entries
        .entry(cur.clone())
        .or_insert(Entry::Dir { modified: now });
    for comp in path.components() {
        if let Component::Normal(seg) = comp {
            cur.push(seg);
            match guard.entries.get(&cur) {
                Some(Entry::File { .. }) => {
                    return Err(io::Error::from(io::ErrorKind::NotADirectory));
                }
                Some(Entry::Dir { .. }) => {}
                None => {
                    guard
                        .entries
                        .insert(cur.clone(), Entry::Dir { modified: now });
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn create_new(path: &Path, contents: &[u8]) -> io::Result<()> {
    let path = normalize_path(path);
    let mut guard = store().lock().unwrap_or_else(|e| e.into_inner());
    if guard.entries.contains_key(&path) {
        return Err(io::Error::from(io::ErrorKind::AlreadyExists));
    }
    let parent = path.parent().unwrap_or(Path::new("/"));
    match guard.entries.get(parent) {
        Some(Entry::Dir { .. }) => {}
        Some(Entry::File { .. }) => return Err(io::Error::from(io::ErrorKind::NotADirectory)),
        None => return Err(io::Error::from(io::ErrorKind::NotFound)),
    }
    guard.entries.insert(
        path,
        Entry::File {
            data: Arc::new(contents.to_vec()),
            modified: now_stamp(),
        },
    );
    Ok(())
}

pub(crate) fn write(path: &Path, contents: &[u8]) -> io::Result<()> {
    let path = normalize_path(path);
    let mut guard = store().lock().unwrap_or_else(|e| e.into_inner());
    let parent = path.parent().unwrap_or(Path::new("/"));
    match guard.entries.get(parent) {
        Some(Entry::Dir { .. }) => {}
        Some(Entry::File { .. }) => return Err(io::Error::from(io::ErrorKind::NotADirectory)),
        None => return Err(io::Error::from(io::ErrorKind::NotFound)),
    }
    if matches!(guard.entries.get(&path), Some(Entry::Dir { .. })) {
        return Err(io::Error::from(io::ErrorKind::IsADirectory));
    }
    guard.entries.insert(
        path,
        Entry::File {
            data: Arc::new(contents.to_vec()),
            modified: now_stamp(),
        },
    );
    Ok(())
}

pub(crate) fn rename(from: &Path, to: &Path, replace: bool) -> io::Result<()> {
    let from = normalize_path(from);
    let to = normalize_path(to);
    if replace && from == to {
        return Ok(());
    }
    let mut guard = store().lock().unwrap_or_else(|e| e.into_inner());
    let Some(src_is_dir) = guard
        .entries
        .get(&from)
        .map(|entry| matches!(entry, Entry::Dir { .. }))
    else {
        return Err(io::Error::from(io::ErrorKind::NotFound));
    };
    if !replace && guard.entries.contains_key(&to) {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    if src_is_dir && to.starts_with(&from) {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    let to_parent = to.parent().unwrap_or(Path::new("/"));
    if !matches!(guard.entries.get(to_parent), Some(Entry::Dir { .. })) {
        return Err(io::Error::from(io::ErrorKind::NotFound));
    }
    if let Some(dst_entry) = guard.entries.get(&to) {
        let dst_is_dir = matches!(dst_entry, Entry::Dir { .. });
        if src_is_dir != dst_is_dir {
            return Err(io::Error::from(if dst_is_dir {
                io::ErrorKind::IsADirectory
            } else {
                io::ErrorKind::NotADirectory
            }));
        }
        if dst_is_dir && guard.entries.keys().any(|k| *k != to && k.starts_with(&to)) {
            return Err(io::Error::from(io::ErrorKind::DirectoryNotEmpty));
        }
    }
    let prefix = from;
    let moved: Vec<(PathBuf, Entry)> = guard
        .entries
        .keys()
        .filter(|k| **k == prefix || k.starts_with(&prefix))
        .cloned()
        .collect::<Vec<_>>()
        .into_iter()
        .filter_map(|k| guard.entries.remove(&k).map(|v| (k, v)))
        .collect();
    for (old, entry) in moved {
        let rel = old.strip_prefix(&prefix).unwrap_or(Path::new(""));
        let next = if rel.as_os_str().is_empty() {
            to.clone()
        } else {
            to.join(rel)
        };
        guard.entries.insert(next, entry);
    }
    Ok(())
}

pub(crate) fn copy(from: &Path, to: &Path) -> io::Result<u64> {
    let data = read(from)?;
    let len = data.len() as u64;
    write(to, &data)?;
    Ok(len)
}

pub(crate) fn remove_file(path: &Path) -> io::Result<()> {
    let path = normalize_path(path);
    let mut guard = store().lock().unwrap_or_else(|e| e.into_inner());
    match guard.entries.get(&path) {
        Some(Entry::File { .. }) => {
            guard.entries.remove(&path);
            Ok(())
        }
        Some(Entry::Dir { .. }) => Err(io::Error::from(io::ErrorKind::IsADirectory)),
        None => Err(io::Error::from(io::ErrorKind::NotFound)),
    }
}

pub(crate) fn remove_all(path: &Path) -> io::Result<()> {
    let path = normalize_path(path);
    if path == Path::new("/") {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    let mut guard = store().lock().unwrap_or_else(|e| e.into_inner());
    if !guard.entries.contains_key(&path) {
        return Err(io::Error::from(io::ErrorKind::NotFound));
    }
    let doomed: Vec<PathBuf> = guard
        .entries
        .keys()
        .filter(|k| **k == path || k.starts_with(&path))
        .cloned()
        .collect();
    for k in doomed {
        guard.entries.remove(&k);
    }
    Ok(())
}

pub(crate) fn list_dir(path: &Path) -> io::Result<Vec<(OsString, Kind)>> {
    let path = normalize_path(path);
    let guard = store().lock().unwrap_or_else(|e| e.into_inner());
    match guard.entries.get(&path) {
        Some(Entry::Dir { .. }) => {}
        Some(Entry::File { .. }) => return Err(io::Error::from(io::ErrorKind::NotADirectory)),
        None => return Err(io::Error::from(io::ErrorKind::NotFound)),
    }
    let mut out = Vec::new();
    for (k, v) in &guard.entries {
        if *k == path {
            continue;
        }
        if k.parent() == Some(path.as_path())
            && let Some(name) = k.file_name()
        {
            let kind = match v {
                Entry::Dir { .. } => Kind::Dir,
                Entry::File { .. } => Kind::File,
            };
            out.push((name.to_os_string(), kind));
        }
    }
    Ok(out)
}

pub(crate) fn save(
    path: &Path,
    options: &SaveOptions<'_>,
    write_fn: impl FnOnce(&mut dyn Write) -> io::Result<()>,
) -> Result<Metadata, SaveError> {
    let mut buf = Vec::new();
    if options.bom {
        buf.extend_from_slice(&UTF8_BOM);
    }
    write_fn(&mut buf)?;
    if let Some(before_publish) = options.before_publish {
        before_publish(path)?;
    }
    let path = normalize_path(path);
    let now = now_stamp();
    let mut guard = store().lock().unwrap_or_else(|e| e.into_inner());
    if options.create_new && guard.entries.contains_key(&path) {
        return Err(io::Error::from(io::ErrorKind::AlreadyExists).into());
    }
    if matches!(guard.entries.get(&path), Some(Entry::Dir { .. })) {
        return Err(SaveError::Io(io::Error::from(io::ErrorKind::IsADirectory)));
    }
    for ancestor in path.ancestors().skip(1) {
        if matches!(guard.entries.get(ancestor), Some(Entry::File { .. })) {
            return Err(SaveError::Io(io::Error::from(io::ErrorKind::NotADirectory)));
        }
    }
    ensure_ancestors(&mut guard.entries, &path, now);
    let entry = Entry::File {
        data: Arc::new(buf),
        modified: now,
    };
    let meta = metadata_of(&entry);
    guard.entries.insert(path, entry);
    Ok(meta)
}
