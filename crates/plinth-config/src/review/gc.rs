//! Rebuild counts from committed indexes under the publication lock. A crash can leave
//! an orphan, never a live index pointing at an object already reclaimed by this pass.

use super::baseline::Baseline;
use super::revisions::{Checkpoints, Manifest};
use super::*;
use std::collections::HashMap;

/// Object inventory after a collection pass.
#[derive(Debug, Default)]
pub struct Usage {
    /// Unique referenced bytes.
    pub bytes: u64,
    /// Number of unreferenced objects removed.
    pub removed: usize,
    /// The quota is soft only when the remaining bytes are protected.
    pub over_quota: bool,
}

#[derive(Default)]
struct Object {
    refs: usize,
    size: u64,
}

struct Candidate {
    opened: u64,
    ts: u64,
    path: PathBuf,
    hashes: Vec<String>,
    checkpoint: bool,
}

#[derive(Default)]
struct Inventory {
    objects: HashMap<String, Object>,
    evict: Vec<Candidate>,
}

impl Inventory {
    fn retain(&mut self, hash: &str) {
        self.objects.entry(hash.to_owned()).or_default().refs += 1;
    }

    fn collect(&mut self, dir: &Path, may_evict: bool) -> io::Result<()> {
        let checkpoint = self.evict.len();
        let pending = revisions::pin_pending_moves(dir, |hash| self.retain(hash))?;
        let opened =
            load::<Workspace>(&dir.join("workspace.json"))?.map_or(0, |meta| meta.last_opened_at);
        if let Some(state) = load::<Baseline>(&dir.join("baseline.json"))? {
            for file in state.accepted.values().chain(state.observed.values()) {
                if let Some(hash) = &file.hash {
                    self.retain(hash);
                }
            }
        }
        for sub in ["checkpoints", "retired"] {
            for path in entries(&dir.join(sub))? {
                if !path.extension().is_some_and(|e| e == "json") {
                    continue;
                }
                let index: Checkpoints = load(&path)?.ok_or(ErrorKind::NotFound)?;
                for item in index.items {
                    self.retain(&item.hash);
                    self.evict.push(Candidate {
                        opened,
                        ts: item.timestamp_ms,
                        path: path.clone(),
                        hashes: vec![item.hash],
                        checkpoint: true,
                    });
                }
            }
        }
        for path in entries(&dir.join("milestones"))? {
            if !path.extension().is_some_and(|e| e == "json") {
                continue;
            }
            let m: Manifest = load(&path)?.ok_or(ErrorKind::NotFound)?;
            for hash in m.files.values() {
                self.retain(hash);
            }
            if !matches!(m.kind, RevisionKind::BeforeRestore | RevisionKind::Archive) {
                self.evict.push(Candidate {
                    opened,
                    ts: m.timestamp_ms,
                    path,
                    hashes: m.files.into_values().collect(),
                    checkpoint: false,
                });
            }
        }
        if pending || !may_evict {
            // Never edit partially published shards. Other workspaces still
            // participate in quota enforcement.
            self.evict.truncate(checkpoint);
        }
        // Preserve objects referenced by older local event logs. New saves never append to them.
        for path in entries(&dir.join("events"))? {
            if !path.extension().is_some_and(|e| e == "jsonl") {
                continue;
            }
            for line in fs::read_to_string(path)?.lines().filter(|s| !s.is_empty()) {
                let ev = crate::Json::parse(line)
                    .and_then(|v| crate::history::HistoryEvent::from_json(&v))
                    .ok_or_else(|| invalid("corrupt history event"))?;
                for hash in ev.before_blob.iter().chain(ev.after_blob.iter()) {
                    self.retain(hash);
                }
            }
        }
        Ok(())
    }
}

impl ReviewStore {
    /// Trim the least recently opened workspaces first, oldest versions first within
    /// one workspace. A tracking session can only evict versions in its own workspace.
    /// Live review states, audit records, manual and pre-restore archives are pinned.
    ///
    /// # Errors
    /// A corrupt index aborts counting before any object is unlinked.
    pub fn gc(&self, quota: u64) -> io::Result<Usage> {
        let _lock = self.lock()?;
        let mut catalog = Inventory::default();
        for dir in entries(&self.root.join("workspaces"))? {
            if dir.symlink_metadata()?.is_dir() {
                catalog.collect(&dir, self.generation.is_none() || self.dir == dir)?;
            }
        }
        let mut usage = Usage::default();
        for bucket in entries(&self.root.join("objects"))? {
            if !bucket.symlink_metadata()?.is_dir() {
                continue;
            }
            for path in entries(&bucket)? {
                let Some(id) = bucket
                    .file_name()
                    .and_then(|v| v.to_str())
                    .zip(path.file_name().and_then(|v| v.to_str()))
                    .map(|(a, b)| format!("{a}{b}"))
                else {
                    continue;
                };
                if object_path(&self.root, &id).as_ref().ok() != Some(&path) {
                    continue;
                }
                let meta = path.symlink_metadata()?;
                if !meta.is_file() {
                    continue;
                }
                let obj = catalog.objects.entry(id).or_default();
                obj.size = meta.len();
                if obj.refs > 0 {
                    usage.bytes += obj.size;
                }
            }
        }
        catalog.evict.sort_by_key(|item| (item.opened, item.ts));
        for item in catalog.evict {
            if usage.bytes <= quota {
                break;
            }
            if item.checkpoint {
                let mut index: Checkpoints = load(&item.path)?.ok_or(ErrorKind::NotFound)?;
                let pos = index
                    .items
                    .iter()
                    .position(|r| r.timestamp_ms == item.ts && r.hash == item.hashes[0])
                    .ok_or_else(|| invalid("checkpoint changed during GC"))?;
                index.items.remove(pos);
                write(&item.path, &index)?;
            } else {
                fs::remove_file(item.path)?;
            }
            for hash in item.hashes {
                let obj = catalog
                    .objects
                    .get_mut(&hash)
                    .ok_or(ErrorKind::InvalidData)?;
                obj.refs -= 1;
                if obj.refs == 0 {
                    usage.bytes -= obj.size;
                }
            }
        }
        for (id, obj) in catalog.objects {
            if obj.refs == 0 {
                fs::remove_file(object_path(&self.root, &id)?)?;
                usage.removed += 1;
            }
        }
        if self.generation.is_some() {
            write(&self.meter(), &Meter { bytes: usage.bytes })?;
        }
        usage.over_quota = usage.bytes > quota;
        Ok(usage)
    }
}

#[derive(Serialize, Deserialize)]
struct Meter {
    bytes: u64,
}

// A first scan holds the common lock throughout. Reserve once before the
// first copy, then refund duplicates and files that only carry metadata.
pub(super) struct ScanBudget {
    reserved_total: u64,
    remaining: u64,
}

impl ScanBudget {
    pub(super) fn charge(&mut self, bytes: u64) -> io::Result<()> {
        self.remaining = self
            .remaining
            .checked_sub(bytes)
            .ok_or(ErrorKind::WouldBlock)?;
        Ok(())
    }
}

/// A preview of the unshared objects belonging only to a stopped review.
/// Applying it requires the same workspace, stop event and live references.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CleanupPlan {
    store: ReviewStore,
    stopped: u64,
    baseline: String,
    objects: Vec<String>,
    bytes: u64,
}

impl CleanupPlan {
    /// The directory the user must confirm.
    pub fn workspace(&self) -> &Path {
        self.store.workspace()
    }

    /// Bytes in the baseline index and in objects exclusive to this baseline.
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// Discard only this stopped comparison point. All safety copies,
    /// checkpoints, user archives and shared objects remain reachable.
    ///
    /// # Errors
    /// Refuses a stale preview or incomplete inventory. A failed unlink can
    /// leave garbage for the next collection but never a dangling reference.
    pub fn apply(&self) -> io::Result<()> {
        let store = &self.store;
        let _guard = store.read_lock()?;
        if store.cleanup_locked()?.as_ref() != Some(self) {
            return Err(ErrorKind::WouldBlock.into());
        }
        fs::remove_file(store.dir.join("baseline.json"))?;
        for hash in &self.objects {
            fs::remove_file(object_path(&store.root, hash)?)?;
        }
        store.recount_objects().map(drop)
    }
}

impl ReviewStore {
    // Called under the common publication lock. A missing counter (upgrades)
    // or a previous interrupted write can only cause a conservative recount.
    fn meter(&self) -> PathBuf {
        self.root.join("object-bytes.json")
    }

    pub(super) fn recount_objects(&self) -> io::Result<u64> {
        let mut bytes = 0_u64;
        for bucket in entries(&self.root.join("objects"))? {
            if !bucket.symlink_metadata()?.is_dir() {
                continue;
            }
            for path in entries(&bucket)? {
                let meta = path.symlink_metadata()?;
                if meta.is_file() {
                    bytes = bytes.saturating_add(meta.len());
                }
            }
        }
        write(&self.meter(), &Meter { bytes })?;
        Ok(bytes)
    }

    pub(super) fn reserve_scan(&self, size: u64) -> io::Result<ScanBudget> {
        Ok(ScanBudget {
            reserved_total: self.reserve_object(size, DEFAULT_QUOTA)?,
            remaining: size,
        })
    }

    pub(super) fn finish_scan(&self, budget: ScanBudget) -> io::Result<()> {
        if budget.remaining > 0 {
            write(
                &self.meter(),
                &Meter {
                    bytes: budget.reserved_total - budget.remaining,
                },
            )?;
        }
        Ok(())
    }

    pub(super) fn reserve_object(&self, size: u64, limit: u64) -> io::Result<u64> {
        if self.generation.is_none() {
            return Ok(0);
        }
        let used = match load::<Meter>(&self.meter())? {
            Some(old) if old.bytes.saturating_add(size) <= limit => old.bytes,
            _ => self.recount_objects()?,
        };
        let bytes = used
            .checked_add(size)
            .filter(|&n| n <= limit)
            .ok_or(ErrorKind::StorageFull)?;
        // Reserve before publishing. A crash or failed write may overcount
        // until a recount, never grant another writer those same bytes.
        write(&self.meter(), &Meter { bytes })?;
        Ok(bytes)
    }

    /// Inspect a stopped comparison point without touching the notes.
    ///
    /// # Errors
    /// A corrupt index, pending move or inaccessible object prevents cleanup.
    pub fn cleanup_plan(&self) -> io::Result<Option<CleanupPlan>> {
        let _guard = self.read_lock()?;
        self.cleanup_locked()
    }

    fn cleanup_locked(&self) -> io::Result<Option<CleanupPlan>> {
        let Some(stopped) = self.stopped_period()? else {
            return Ok(None);
        };
        if self.dir.join("pending-moves.json").try_exists()? {
            return Err(ErrorKind::WouldBlock.into());
        }
        let Some(state) = self.baseline()? else {
            return Ok(None);
        };
        let mut catalog = Inventory::default();
        let spaces = self.root.join("workspaces");
        if !spaces.symlink_metadata()?.is_dir() {
            return Err(ErrorKind::InvalidData.into());
        }
        for dir in entries(&spaces)? {
            if dir.symlink_metadata()?.is_symlink() {
                return Err(ErrorKind::InvalidData.into());
            }
            if dir.is_dir() {
                catalog.collect(&dir, false)?;
            }
        }
        let mut objects = Vec::new();
        let index = self.dir.join("baseline.json").symlink_metadata()?;
        if !index.is_file() {
            return Err(ErrorKind::InvalidData.into());
        }
        let mut bytes = index.len();
        for hash in state
            .accepted
            .values()
            .chain(state.observed.values())
            .filter_map(|file| file.hash.as_ref())
        {
            let object = catalog
                .objects
                .get_mut(hash)
                .ok_or(ErrorKind::InvalidData)?;
            object.refs = object.refs.checked_sub(1).ok_or(ErrorKind::InvalidData)?;
            if object.refs == 0 {
                let path = object_path(&self.root, hash)?;
                if !self.root.join("objects").symlink_metadata()?.is_dir()
                    || !path
                        .parent()
                        .ok_or(ErrorKind::InvalidData)?
                        .symlink_metadata()?
                        .is_dir()
                {
                    return Err(ErrorKind::InvalidData.into());
                }
                let meta = path.symlink_metadata()?;
                if !meta.is_file() {
                    return Err(ErrorKind::InvalidData.into());
                }
                bytes += meta.len();
                objects.push(hash.clone());
            }
        }
        Ok(Some(CleanupPlan {
            store: self.clone(),
            stopped,
            baseline: sha256_hex(&serde_json::to_vec(&state)?),
            objects,
            bytes,
        }))
    }
}
