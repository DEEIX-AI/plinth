//! 本机文本历史。基线、里程碑和保存点共享不可变对象。
//! 索引原子替换。所有对象发布、索引修改和 GC 使用同一把进程间锁。
//! 扫描只读工作区。显式首次对账才建立整库基线，单独保存文件不会隐式遍历父目录。

mod baseline;
mod gc;
mod revisions;
mod scan;
mod scope;
mod tracking;
pub use tracking::TrackingRequest;

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{WorkspaceLayout, WorkspaceLock, files, sha256_hex};

pub use baseline::{ChangeKind, ExternalChange, ReviewReport};
pub use gc::{CleanupPlan, Usage};
pub use revisions::{ArchiveSummary, LocalRevision, PreWriteCopy, RevisionKind};
pub use scan::Estimate;

/// Maximum size in bytes for an immutable text object.
pub const TEXT_LIMIT: usize = crate::MAX_HISTORY_BLOB_BYTES;
/// Size above which changes require a whole-file decision.
pub const INLINE_LIMIT: usize = 1 << 20;
/// Default global budget for unique object bytes.
pub const DEFAULT_QUOTA: u64 = 2 << 30;
/// Number of changes above which to suggest a baseline reset.
pub const BULK_THRESHOLD: usize = 100;

// Maintenance hints only. Actual counts are reconstructed under the publication lock.
static NEW_BYTES: AtomicU64 = AtomicU64::new(0);
static NEW_OBJECTS: AtomicU64 = AtomicU64::new(0);

/// Coalesce maintenance requests during extended sessions. The caller runs GC off-thread.
pub fn maintenance_due() -> bool {
    if NEW_OBJECTS.load(Ordering::Relaxed) < 64 && NEW_BYTES.load(Ordering::Relaxed) < 64 << 20 {
        return false;
    }
    NEW_BYTES.store(0, Ordering::Relaxed);
    NEW_OBJECTS.swap(0, Ordering::Relaxed) > 0
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn invalid(msg: &'static str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, msg)
}

fn directory(path: &Path) -> io::Result<()> {
    files::ensure_private_dir(path)?;
    if !path.symlink_metadata()?.is_dir() {
        return Err(invalid("invalid history directory"));
    }
    Ok(())
}

pub(crate) fn publish(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().ok_or(ErrorKind::InvalidInput)?;
    directory(dir)?;
    let (temp, mut file) = files::create_temporary(dir, "history", true)?;
    let result = (|| {
        file.write_all(bytes)?;
        files::sync_file(&file)?;
        drop(file);
        files::replace_file(&temp, path)?;
        files::sync_dir(dir);
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

#[derive(Serialize, Deserialize)]
struct Index<T> {
    version: u32,
    #[serde(flatten)]
    data: T,
}

fn load<T: DeserializeOwned>(path: &Path) -> io::Result<Option<T>> {
    let bytes = match fs::read(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        other => other?,
    };
    let index: Index<T> = serde_json::from_slice(&bytes)?;
    if index.version != 1 {
        return Err(invalid("unsupported history index version"));
    }
    Ok(Some(index.data))
}

fn write<T: Serialize>(path: &Path, data: &T) -> io::Result<()> {
    publish(path, &serde_json::to_vec(&Index { version: 1, data })?)
}

fn entries(dir: &Path) -> io::Result<Vec<PathBuf>> {
    match fs::read_dir(dir) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        other => other?.map(|entry| entry.map(|e| e.path())).collect(),
    }
}

fn read_text(path: &Path) -> io::Result<String> {
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || meta.len() > TEXT_LIMIT as u64 {
        return Err(invalid("not a tracked text file"));
    }
    let mut text = String::new();
    fs::File::open(path)?
        .take(TEXT_LIMIT as u64 + 1)
        .read_to_string(&mut text)?;
    if text.len() > TEXT_LIMIT || text.contains('\0') {
        return Err(invalid("not a tracked text file"));
    }
    Ok(text)
}

fn object_path(root: &Path, hash: &str) -> io::Result<PathBuf> {
    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(invalid("invalid object id"));
    }
    Ok(root.join("objects").join(&hash[..2]).join(&hash[2..]))
}

pub(crate) fn read_object(root: &Path, hash: &str) -> io::Result<String> {
    let text = read_text(&object_path(root, hash)?)?;
    if sha256_hex(text.as_bytes()) != hash {
        return Err(invalid("history object checksum mismatch"));
    }
    Ok(text)
}

#[derive(Serialize, Deserialize)]
struct Workspace {
    root_path: PathBuf,
    folder_name: String,
    device: Option<u64>,
    inode: Option<u64>,
    birthtime: Option<u64>,
    created_at: u64,
    last_opened_at: u64,
}

impl Workspace {
    fn new(root: &Path) -> io::Result<Self> {
        let meta = root.metadata()?;
        if !meta.is_dir() {
            return Err(ErrorKind::NotADirectory.into());
        }
        #[cfg(unix)]
        let (device, inode) = {
            use std::os::unix::fs::MetadataExt;
            (Some(meta.dev()), Some(meta.ino()))
        };
        #[cfg(not(unix))]
        let (device, inode) = (None, None);
        let birthtime = meta
            .created()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos() as u64);
        let ts = now();
        Ok(Self {
            root_path: root.to_owned(),
            folder_name: root
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            device,
            inode,
            birthtime,
            created_at: ts,
            last_opened_at: ts,
        })
    }

    fn identity(&self) -> (Option<u64>, Option<u64>, Option<u64>) {
        (self.device, self.inode, self.birthtime)
    }

    // A reused pathname does not own the directory that previously occupied it.
    fn still_at_home(&self) -> bool {
        match Self::new(&self.root_path) {
            Ok(current) => self.same_directory(&current),
            Err(err) => !matches!(err.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory),
        }
    }

    fn same_directory(&self, other: &Self) -> bool {
        (self.inode.is_some() || self.birthtime.is_some())
            && self.device == other.device
            && self.inode == other.inode
            && self.birthtime == other.birthtime
    }
}

/// A workspace binding in the local content-addressed store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewStore {
    layout: WorkspaceLayout,
    root: PathBuf,
    dir: PathBuf,
    identity: (Option<u64>, Option<u64>, Option<u64>),
    // A live tracking handle must still belong to the same opt-in period under the lock.
    generation: Option<u64>,
    read_only: bool,
}

impl ReviewStore {
    /// Opens the device-local store. This never starts tracking unrelated siblings.
    ///
    /// # Errors
    /// Returns an error for a missing workspace, unavailable data directory or corrupt metadata.
    pub fn open(workspace: &Path) -> io::Result<Self> {
        Self::open_at(&files::history_dir().ok_or(ErrorKind::NotFound)?, workspace)
    }

    /// Same as [`Self::open`] with an explicit, private history root.
    ///
    /// # Errors
    /// Fails on path collisions, inaccessible directories and invalid metadata.
    pub fn open_at(root: &Path, workspace: &Path) -> io::Result<Self> {
        if plinth_backend::is_remote(workspace) || !root.is_absolute() {
            return Err(ErrorKind::Unsupported.into());
        }
        let layout = WorkspaceLayout::new(files::canonicalize(workspace)?);
        let mut meta = Workspace::new(layout.root())?;
        crate::local_history::validate_root(root, layout.root())?;
        directory(root)?;
        let root = files::canonicalize(root)?;
        crate::local_history::validate_root(&root, layout.root())?;
        let spaces = root.join("workspaces");
        let dir = spaces.join(layout.workspace_id());
        let store = Self {
            layout,
            root,
            dir,
            identity: meta.identity(),
            generation: None,
            read_only: false,
        };
        let _lock = store.storage_lock()?;
        directory(&spaces)?;
        directory(&store.root.join("objects"))?;
        let info = store.dir.join("workspace.json");
        if let Some(old) = load::<Workspace>(&info)? {
            if old.root_path != meta.root_path && !meta.same_directory(&old) {
                return Err(invalid("workspace id collision"));
            }
            if old.same_directory(&meta) || (old.inode.is_none() && old.birthtime.is_none()) {
                meta.created_at = old.created_at;
            } else {
                // Park the displaced binding under a fresh key. Keep it inside
                // workspaces so GC sees every reference until the owner reopens.
                for seq in 0_u64.. {
                    let key = WorkspaceLayout::doc_id(&format!(
                        "displaced-{}-{}-{seq}",
                        store.layout.workspace_id(),
                        old.created_at
                    ));
                    let parked = spaces.join(key);
                    if !parked.try_exists()? {
                        fs::rename(&store.dir, parked)?;
                        break;
                    }
                }
            }
        }
        if !store.dir.try_exists()? {
            // The old pathname may already belong to a different folder.
            for other in entries(&spaces)? {
                if other.symlink_metadata()?.is_dir()
                    && let Ok(Some(old)) = load::<Workspace>(&other.join("workspace.json"))
                    && meta.same_directory(&old)
                    && !old.still_at_home()
                {
                    fs::rename(other, &store.dir)?;
                    meta.created_at = old.created_at;
                    break;
                }
            }
        }
        directory(&store.dir)?;
        for sub in ["milestones", "checkpoints"] {
            directory(&store.dir.join(sub))?;
        }
        write(&info, &meta)?;
        Ok(store)
    }

    fn ancestors_of(&self, file: &Path) -> io::Result<Vec<Self>> {
        let mut owners = Vec::new();
        for path in file.ancestors().skip(1) {
            if path == self.workspace() {
                continue;
            }
            let layout = WorkspaceLayout::new(path);
            let dir = self.root.join("workspaces").join(layout.workspace_id());
            if dir == self.dir || !dir.is_dir() {
                continue;
            }
            if let Some(meta) = load::<Workspace>(&dir.join("workspace.json"))?
                && meta.root_path == path
                && meta.still_at_home()
            {
                owners.push(Self {
                    layout,
                    root: self.root.clone(),
                    dir,
                    identity: meta.identity(),
                    generation: None,
                    read_only: false,
                });
            }
        }
        Ok(owners)
    }

    /// Route saves made outside a workspace window to the closest established
    /// baseline. Opening a lone document must never start a scan of its siblings.
    ///
    /// # Errors
    /// Returns a binding or index error if no safe history location is available.
    pub fn for_document(self, file: &Path) -> io::Result<Self> {
        if self.tracking() {
            return Ok(self);
        }
        let _lock = self.lock()?;
        let absolute = self
            .workspace()
            .join(self.relative(file).ok_or(ErrorKind::InvalidInput)?);
        for other in self.ancestors_of(&absolute)? {
            if other.tracking() && other.relative(&absolute).is_some() {
                return Ok(other);
            }
        }
        Ok(self)
    }

    /// Canonical root of the bound workspace.
    pub fn workspace(&self) -> &Path {
        self.layout.root()
    }

    pub(crate) fn lock(&self) -> io::Result<WorkspaceLock> {
        if self.read_only {
            return Err(ErrorKind::PermissionDenied.into());
        }
        let lock = self.read_lock()?;
        self.recover_moves()?;
        Ok(lock)
    }

    fn read_lock(&self) -> io::Result<WorkspaceLock> {
        let lock = self.storage_lock()?;
        // Long-lived watcher jobs must never write through an obsolete binding.
        if Workspace::new(self.workspace())?.identity() != self.identity
            || load::<Workspace>(&self.dir.join("workspace.json"))?
                .is_none_or(|bound| bound.identity() != self.identity)
        {
            return Err(ErrorKind::WouldBlock.into());
        }
        if self.generation.is_some() && !self.is_authorized()? {
            return Err(ErrorKind::PermissionDenied.into());
        }
        Ok(lock)
    }

    fn storage_lock(&self) -> io::Result<WorkspaceLock> {
        let id = WorkspaceLayout::doc_id(&self.root.to_string_lossy());
        let locks = files::locks_dir().ok_or(ErrorKind::NotFound)?;
        files::prepare_locks_dir(&locks)?;
        WorkspaceLayout::acquire_lock_at(&locks.join(format!("history-{id}.lock")))
    }

    pub(crate) fn put(&self, text: &str) -> io::Result<String> {
        self.put_object(text, false)
    }

    fn put_object(&self, text: &str, verify_write: bool) -> io::Result<String> {
        self.put_budgeted(text, verify_write, None)
    }

    fn put_budgeted(
        &self,
        text: &str,
        verify_write: bool,
        budget: Option<&mut gc::ScanBudget>,
    ) -> io::Result<String> {
        if text.len() > TEXT_LIMIT || text.contains('\0') {
            return Err(invalid("untracked content"));
        }
        let hash = sha256_hex(text.as_bytes());
        let path = object_path(&self.root, &hash)?;
        let exists = path.try_exists()?;
        if !exists {
            if let Some(budget) = budget {
                budget.charge(text.len() as u64)?;
            } else {
                self.reserve_object(text.len() as u64, DEFAULT_QUOTA)?;
            }
            publish(&path, text.as_bytes())?;
            NEW_OBJECTS.fetch_add(1, Ordering::Relaxed);
            NEW_BYTES.fetch_add(text.len() as u64, Ordering::Relaxed);
        }
        // The key is the digest of this exact text. Verify existing objects and
        // read back newly published recovery copies before destructive edits.
        if (exists || verify_write) && read_text(&path)? != text {
            return Err(invalid("history object checksum mismatch"));
        }
        Ok(hash)
    }

    /// Reads a verified immutable UTF-8 object.
    ///
    /// # Errors
    /// Missing, corrupt, oversized and binary objects are rejected.
    pub fn text(&self, hash: &str) -> io::Result<String> {
        read_object(&self.root, hash)
    }

    /// Maps a file to its normalized workspace key, applying hard exclusions.
    pub fn relative(&self, file: &Path) -> Option<String> {
        let key = self.layout.normalize_relative(file)?;
        if key.split('/').any(scan::excluded) {
            return None;
        }
        let mut path = self.workspace().to_owned();
        for part in key.split('/') {
            path.push(part);
            if path == self.root || path.is_symlink() {
                return None;
            }
        }
        Some(key)
    }
}

#[cfg(test)]
mod tests;
