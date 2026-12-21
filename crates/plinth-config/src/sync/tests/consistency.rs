//! 两个隔离的工作区共用内存远端。把竞争固定在请求边界，无需依赖线程调度。
use super::*;
use crate::sync::{MemoryStore, RemoteStore, SyncSummary};
use std::cell::RefCell;
use std::fs;
use std::path::Path;

struct Interleave<'a> {
    remote: &'a MemoryStore,
    trigger: &'a str,
    action: RefCell<Option<Box<dyn FnOnce() + 'a>>>,
}

impl RemoteStore for Interleave<'_> {
    fn get_object(&self, key: &str) -> Result<Option<(Vec<u8>, Option<String>)>, String> {
        let value = self.remote.get_object(key)?;
        if key.starts_with(self.trigger)
            && let Some(action) = self.action.borrow_mut().take()
        {
            action();
        }
        Ok(value)
    }

    fn put_object(
        &self,
        key: &str,
        data: &[u8],
        expected: Option<&str>,
    ) -> Result<Option<String>, String> {
        self.remote.put_object(key, data, expected)
    }

    fn delete_object(&self, key: &str) -> Result<(), String> {
        self.remote.delete_object(key)
    }
}

const BASE: &[u8] = b"one\ntwo\nthree\n";
const REMOTE: &[u8] = b"one\ntwo\nthird\n";
const LATE: &[u8] = b"one\nnew\nthree\n";
const MANIFEST: &str = "manifest.json";

struct Pair {
    dir: PathBuf,
    a: PathBuf,
    b: PathBuf,
    store: MemoryStore,
}

impl Drop for Pair {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Pair {
    fn new() -> Self {
        let dir = temp_dir("consistency");
        let a = dir.join("a");
        let b = dir.join("b");
        fs::create_dir_all(&a).unwrap();
        fs::create_dir_all(&b).unwrap();
        let pair = Self {
            dir,
            a,
            b,
            store: MemoryStore::default(),
        };
        fs::write(pair.a.join("note.md"), BASE).unwrap();
        assert_eq!(pair.sync(&pair.a).unwrap().uploaded, 1);
        assert_eq!(pair.sync(&pair.b).unwrap().downloaded, 1);
        pair
    }

    fn sync(&self, root: &Path) -> Result<SyncSummary, String> {
        sync_workspace(
            root,
            &self.dir.join("state"),
            &self.store,
            None,
            SyncConflictPolicy::AutoMerge,
        )
    }

    fn during(&self, trigger: &str, action: impl FnOnce()) -> Result<SyncSummary, String> {
        let remote = Interleave {
            remote: &self.store,
            trigger,
            action: RefCell::new(Some(Box::new(action))),
        };
        sync_workspace(
            &self.b,
            &self.dir.join("state"),
            &remote,
            None,
            SyncConflictPolicy::AutoMerge,
        )
    }

    fn baseline(&self) -> PathBuf {
        self.dir.join("state/sync-state").join(format!(
            "{}.json",
            sha256_hex(self.b.to_string_lossy().as_bytes())
        ))
    }

    fn publish(&self, bytes: Option<&[u8]>) {
        let path = self.a.join("note.md");
        if let Some(bytes) = bytes {
            fs::write(&path, bytes).unwrap();
        } else {
            fs::remove_file(&path).unwrap();
        }
        self.sync(&self.a).unwrap();
    }

    fn manifest(&self) -> Vec<u8> {
        self.store.get_object(MANIFEST).unwrap().unwrap().0
    }
}

#[test]
fn download_preserves_equal_length_edit_during_scan_and_retry_merges_it() {
    let pair = Pair::new();
    pair.publish(Some(REMOTE));
    let path = pair.b.join("note.md");
    let before = fs::read(pair.baseline()).unwrap();
    let stamp = path.metadata().unwrap().modified().unwrap();
    let result = pair.during(MANIFEST, || {
        fs::write(&path, LATE).unwrap();
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(stamp)
            .unwrap();
    });
    assert_eq!(fs::read(&path).unwrap(), LATE);
    assert_eq!(fs::read(pair.baseline()).unwrap(), before);
    assert!(result.is_err() || result.unwrap().downloaded == 0);
    assert_eq!(pair.sync(&pair.b).unwrap().merged, 1);
    assert_eq!(fs::read(path).unwrap(), b"one\nnew\nthird\n");
}

#[test]
fn remote_delete_never_removes_a_newer_local_draft() {
    let pair = Pair::new();
    pair.publish(None);
    let path = pair.b.join("note.md");
    let before = fs::read(pair.baseline()).unwrap();
    let result = pair.during(MANIFEST, || fs::write(&path, LATE).unwrap());
    assert_eq!(fs::read(&path).unwrap(), LATE);
    assert_eq!(fs::read(pair.baseline()).unwrap(), before);
    assert!(result.is_err() || result.unwrap().deleted_local == 0);
    assert_eq!(pair.sync(&pair.b).unwrap().uploaded, 1);
    pair.sync(&pair.a).unwrap();
    assert_eq!(fs::read(pair.a.join("note.md")).unwrap(), LATE);
}

#[test]
fn failed_local_delete_is_not_counted_or_acknowledged() {
    let pair = Pair::new();
    pair.publish(None);
    let path = pair.b.join("note.md");
    let before = fs::read(pair.baseline()).unwrap();
    let result = pair.during(MANIFEST, || {
        fs::rename(&path, pair.b.join("saved")).unwrap();
        fs::create_dir(&path).unwrap();
    });
    assert!(result.is_err() || result.unwrap().deleted_local == 0);
    assert_eq!(fs::read(pair.baseline()).unwrap(), before);
    assert!(path.is_dir());
    fs::remove_dir(&path).unwrap();
    fs::rename(pair.b.join("saved"), &path).unwrap();
    assert_eq!(pair.sync(&pair.b).unwrap().deleted_local, 1);
    assert!(!path.exists());
}

#[test]
fn a_file_created_while_downloading_cannot_be_overwritten() {
    let pair = Pair::new();
    fs::write(pair.a.join("fresh.md"), REMOTE).unwrap();
    pair.sync(&pair.a).unwrap();
    let path = pair.b.join("fresh.md");
    let before = fs::read(pair.baseline()).unwrap();
    let _ = pair.during("objects/", || fs::write(&path, LATE).unwrap());
    assert_eq!(fs::read(path).unwrap(), LATE);
    assert_eq!(fs::read(pair.baseline()).unwrap(), before);
}

#[test]
fn local_deletion_is_rechecked_before_publishing_the_manifest() {
    let pair = Pair::new();
    let path = pair.b.join("note.md");
    fs::remove_file(&path).unwrap();
    let before = pair.manifest();
    let baseline = fs::read(pair.baseline()).unwrap();
    let _ = pair.during(MANIFEST, || fs::write(&path, LATE).unwrap());
    assert_eq!(pair.manifest(), before);
    assert_eq!(fs::read(pair.baseline()).unwrap(), baseline);
    assert_eq!(pair.sync(&pair.b).unwrap().uploaded, 1);
}

#[test]
fn upload_cannot_commit_an_obsolete_snapshot() {
    let pair = Pair::new();
    let path = pair.b.join("note.md");
    fs::write(&path, REMOTE).unwrap();
    let before = pair.manifest();
    let baseline = fs::read(pair.baseline()).unwrap();
    let _ = pair.during("objects/", || fs::write(&path, LATE).unwrap());
    assert_eq!(pair.manifest(), before);
    assert_eq!(fs::read(pair.baseline()).unwrap(), baseline);
    assert_eq!(fs::read(path).unwrap(), LATE);
}

#[test]
fn merge_does_not_publish_over_an_edit_during_blob_fetch() {
    let pair = Pair::new();
    pair.publish(Some(REMOTE));
    let path = pair.b.join("note.md");
    fs::write(&path, b"first\ntwo\nthree\n").unwrap();
    let before = pair.manifest();
    let baseline = fs::read(pair.baseline()).unwrap();
    let _ = pair.during("objects/", || fs::write(&path, LATE).unwrap());
    assert_eq!(fs::read(path).unwrap(), LATE);
    assert_eq!(pair.manifest(), before);
    assert_eq!(fs::read(pair.baseline()).unwrap(), baseline);
}

#[test]
fn manifest_change_during_fetch_expires_the_download() {
    let pair = Pair::new();
    pair.publish(Some(REMOTE));
    let baseline = fs::read(pair.baseline()).unwrap();
    let _ = pair.during("objects/", || pair.publish(Some(LATE)));
    assert_eq!(fs::read(pair.b.join("note.md")).unwrap(), BASE);
    assert_eq!(fs::read(pair.baseline()).unwrap(), baseline);
    assert_eq!(pair.sync(&pair.b).unwrap().downloaded, 1);
    assert_eq!(fs::read(pair.b.join("note.md")).unwrap(), LATE);
}

#[test]
fn corrupted_remote_content_must_not_be_accepted_as_the_requested_version() {
    let pair = Pair::new();
    pair.publish(Some(REMOTE));
    let object = format!("objects/{}.bin", sha256_hex(REMOTE));
    pair.store
        .put_object(&object, LATE, Some(&sha256_hex(REMOTE)))
        .unwrap();
    let before = fs::read(pair.baseline()).unwrap();
    let result = pair.sync(&pair.b);
    assert_eq!(fs::read(pair.b.join("note.md")).unwrap(), BASE);
    assert_eq!(fs::read(pair.baseline()).unwrap(), before);
    assert!(result.is_err());
}

#[test]
fn malformed_or_missing_remote_manifest_is_not_a_delete_command() {
    for bad in [
        Some(b"{}".as_slice()),
        Some(br#"{"version":1,"files":{"note.md":{}}}"#),
        None,
    ] {
        let pair = Pair::new();
        if let Some(bytes) = bad {
            pair.store
                .put_object(MANIFEST, bytes, Some(&sha256_hex(&pair.manifest())))
                .unwrap();
        } else {
            pair.store.delete_object(MANIFEST).unwrap();
        }
        let before = fs::read(pair.baseline()).unwrap();
        let result = pair.sync(&pair.b);
        assert_eq!(fs::read(pair.b.join("note.md")).unwrap(), BASE);
        assert_eq!(fs::read(pair.baseline()).unwrap(), before);
        assert!(result.is_err());
    }
}

#[test]
fn a_corrupt_baseline_does_not_authorize_an_unrelated_first_sync() {
    let pair = Pair::new();
    fs::write(pair.baseline(), b"{bad").unwrap();
    fs::write(pair.b.join("note.md"), LATE).unwrap();
    let result = pair.sync(&pair.b);
    assert_eq!(fs::read(pair.b.join("note.md")).unwrap(), LATE);
    assert_eq!(fs::read(pair.baseline()).unwrap(), b"{bad");
    assert!(result.is_err());
}

#[cfg(unix)]
#[test]
fn a_skipped_link_is_not_a_deletion_on_the_other_device() {
    let pair = Pair::new();
    let path = pair.b.join("note.md");
    fs::remove_file(&path).unwrap();
    let other = pair.dir.join("outside.md");
    fs::write(&other, LATE).unwrap();
    std::os::unix::fs::symlink(&other, &path).unwrap();
    let before = pair.manifest();
    let _ = pair.sync(&pair.b);
    assert_eq!(pair.manifest(), before);
    pair.sync(&pair.a).unwrap();
    assert_eq!(fs::read(pair.a.join("note.md")).unwrap(), BASE);
    assert_eq!(fs::read(other).unwrap(), LATE);
}

#[test]
fn held_workspace_lock_blocks_remote_writes_and_baseline_updates() {
    let pair = Pair::new();
    pair.publish(Some(REMOTE));
    let before = fs::read(pair.baseline()).unwrap();
    let lock = crate::WorkspaceLayout::new(&pair.b)
        .try_acquire_lock()
        .unwrap()
        .unwrap();
    let result = pair.sync(&pair.b);
    assert_eq!(fs::read(pair.b.join("note.md")).unwrap(), BASE);
    assert_eq!(fs::read(pair.baseline()).unwrap(), before);
    assert!(result.is_err());
    drop(lock);
    assert_eq!(pair.sync(&pair.b).unwrap().downloaded, 1);
}

#[test]
fn manifest_creation_cannot_replace_another_devices_first_snapshot() {
    let dir = temp_dir("sync-create");
    let disk = crate::sync::LocalDirStore::new(dir.join("objects"));
    let memory = MemoryStore::default();
    for store in [&memory as &dyn RemoteStore, &disk] {
        let tag = store.put_object(MANIFEST, BASE, None).unwrap().unwrap();
        assert!(store.put_object(MANIFEST, LATE, None).is_err());
        assert_eq!(store.get_object(MANIFEST).unwrap().unwrap().0, BASE);
        store.put_object(MANIFEST, REMOTE, Some(&tag)).unwrap();
        assert!(store.put_object(MANIFEST, LATE, Some(&tag)).is_err());
        assert_eq!(store.get_object(MANIFEST).unwrap().unwrap().0, REMOTE);
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_pending_download_does_not_advance_its_baseline_or_block_its_sibling() {
    let pair = Pair::new();
    fs::write(pair.a.join("safe.md"), REMOTE).unwrap();
    pair.publish(Some(REMOTE));
    let result = pair
        .during(MANIFEST, || {
            fs::write(pair.b.join("note.md"), LATE).unwrap()
        })
        .unwrap();
    assert_eq!(result.downloaded, 1);
    assert_eq!(fs::read(pair.b.join("safe.md")).unwrap(), REMOTE);
    assert_eq!(fs::read(pair.b.join("note.md")).unwrap(), LATE);
    assert_eq!(pair.sync(&pair.b).unwrap().merged, 1);
}

#[test]
fn local_delete_requires_a_verified_recovery_copy() {
    let pair = Pair::new();
    pair.publish(None);
    let recovery = pair.dir.join("state/sync-recovery");
    assert!(!recovery.exists());
    fs::write(&recovery, b"blocked").unwrap();
    let before = fs::read(pair.baseline()).unwrap();
    let _ = pair.sync(&pair.b);
    assert_eq!(fs::read(pair.b.join("note.md")).unwrap(), BASE);
    assert_eq!(fs::read(pair.baseline()).unwrap(), before);
    fs::remove_file(recovery).unwrap();
    assert_eq!(pair.sync(&pair.b).unwrap().deleted_local, 1);
}

#[cfg(unix)]
#[test]
fn a_link_disappearing_after_scan_is_still_a_scan_gap() {
    let pair = Pair::new();
    let note = pair.b.join("note.md");
    fs::remove_file(&note).unwrap();
    std::os::unix::fs::symlink(pair.dir.join("missing"), &note).unwrap();
    let before = pair.manifest();
    let baseline = fs::read(pair.baseline()).unwrap();
    let result = pair
        .during(MANIFEST, || fs::remove_file(&note).unwrap())
        .unwrap();
    assert_eq!(pair.manifest(), before);
    assert_eq!(fs::read(pair.baseline()).unwrap(), baseline);
    assert_eq!(result.deleted_remote, 0);
    assert!(!result.complete());
}

#[test]
fn replaced_workspace_root_expires_a_download_to_a_missing_path() {
    let pair = Pair::new();
    fs::write(pair.a.join("fresh.md"), REMOTE).unwrap();
    pair.sync(&pair.a).unwrap();
    let before = fs::read(pair.baseline()).unwrap();
    let _ = pair.during("objects/", || {
        fs::rename(&pair.b, pair.dir.join("prior")).unwrap();
        fs::create_dir(&pair.b).unwrap();
    });
    assert!(!pair.b.join("fresh.md").exists());
    assert_eq!(fs::read(pair.baseline()).unwrap(), before);
}

#[test]
fn merged_manifest_waits_for_a_local_recovery_copy() {
    let pair = Pair::new();
    pair.publish(Some(REMOTE));
    fs::write(pair.b.join("note.md"), LATE).unwrap();
    let before = pair.manifest();
    let baseline = fs::read(pair.baseline()).unwrap();
    fs::write(pair.dir.join("state/sync-recovery"), b"blocked").unwrap();
    let result = pair.sync(&pair.b).unwrap();
    assert_eq!(pair.manifest(), before);
    assert_eq!(fs::read(pair.baseline()).unwrap(), baseline);
    assert_eq!(result.merged, 0);
    assert!(!result.complete());
    assert_eq!(fs::read(pair.b.join("note.md")).unwrap(), LATE);
}

#[test]
fn actual_recovery_paths_contain_exact_original_bytes_and_remain_private() {
    let pair = Pair::new();
    pair.publish(Some(REMOTE));
    let result = pair.sync(&pair.b).unwrap();
    assert!(result.complete());
    let [copy] = result.recovery.as_slice() else {
        panic!("missing recovery path")
    };
    assert!(copy.starts_with(pair.dir.join("state/sync-recovery")));
    assert_eq!(fs::read(copy).unwrap(), BASE);
    pair.publish(None);
    let result = pair.sync(&pair.b).unwrap();
    let [copy] = result.recovery.as_slice() else {
        panic!("missing recovery path")
    };
    assert_eq!(fs::read(copy).unwrap(), REMOTE);
    assert_eq!(result.deleted_local, 1);
    assert!(fs::read_dir(&pair.b).unwrap().next().is_none());
}
