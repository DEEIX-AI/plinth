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
        usage.over_quota = usage.bytes > quota;
        Ok(usage)
    }
}
