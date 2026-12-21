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
    fn dataset_id(&self) -> Result<String, String> {
        self.remote.dataset_id()
    }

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
        let result = self.remote.put_object(key, data, expected)?;
        if key == MANIFEST {
            match self.trigger {
                "different-receipt" => return Ok(Some("another-generation".to_owned())),
                "no-receipt" => return Ok(None),
                _ => {}
            }
        }
        if ((self.trigger == "after-manifest-put" && key == MANIFEST)
            || (self.trigger == "after-object-put" && key.starts_with("objects/")))
            && let Some(action) = self.action.borrow_mut().take()
        {
            action();
        }
        Ok(result)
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

    fn baseline_id(&self) -> String {
        crate::sync::engine::baseline_id(&self.b, &self.store, false).unwrap()
    }

    fn baseline(&self) -> PathBuf {
        self.dir
            .join("state/sync-state")
            .join(format!("{}.json", self.baseline_id()))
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

#[cfg(unix)]
#[test]
fn convergence_recovery_rejects_an_indirect_parent_before_deleting() {
    let pair = Pair::new();
    pair.publish(None);
    let outside = pair.dir.join("outside");
    fs::create_dir(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, pair.dir.join("state/sync-recovery")).unwrap();
    let result = pair.sync(&pair.b).unwrap();
    assert_eq!(fs::read(pair.b.join("note.md")).ok().as_deref(), Some(BASE));
    assert!(fs::read_dir(outside).unwrap().next().is_none());
    assert!(!result.complete());
    assert_eq!(result.deleted_local, 0);
}

#[test]
fn convergence_blocked_workspace_does_not_upload_even_an_unreferenced_blob() {
    let pair = Pair::new();
    fs::write(pair.b.join("note.md"), LATE).unwrap();
    let _lock = crate::WorkspaceLayout::new(&pair.b)
        .try_acquire_lock()
        .unwrap()
        .unwrap();
    let before = pair.manifest();
    assert!(pair.sync(&pair.b).is_err());
    assert_eq!(pair.manifest(), before);
    let object = format!("objects/{}.bin", sha256_hex(LATE));
    assert!(pair.store.get_object(&object).unwrap().is_none());
}

#[test]
fn convergence_expired_upload_cannot_transfer_edited_bytes_or_publish() {
    let pair = Pair::new();
    fs::write(pair.b.join("note.md"), LATE).unwrap();
    let before = pair.manifest();
    let remote = Interleave {
        remote: &pair.store,
        trigger: "objects/",
        action: RefCell::new(Some(Box::new(|| {
            fs::write(pair.b.join("note.md"), REMOTE).unwrap()
        }))),
    };
    let summary = sync_workspace(
        &pair.b,
        &pair.dir.join("state"),
        &remote,
        None,
        SyncConflictPolicy::AutoMerge,
    )
    .unwrap();
    assert!(!summary.complete());
    assert_eq!(pair.manifest(), before);
    let object = format!("objects/{}.bin", sha256_hex(LATE));
    assert!(pair.store.get_object(&object).unwrap().is_none());
}

#[test]
fn convergence_unchanged_during_scan_but_edited_during_fetch_is_pending() {
    let pair = Pair::new();
    let before = pair.manifest();
    let summary = pair
        .during(MANIFEST, || {
            fs::write(pair.b.join("note.md"), LATE).unwrap()
        })
        .unwrap();
    assert!(!summary.complete());
    assert_eq!(pair.manifest(), before);
    assert_eq!(fs::read(pair.b.join("note.md")).unwrap(), LATE);
    assert_eq!(pair.sync(&pair.b).unwrap().uploaded, 1);
}

#[test]
fn convergence_merge_edit_during_fetch_does_not_cancel_an_independent_download() {
    let pair = Pair::new();
    fs::write(pair.a.join("sibling.md"), REMOTE).unwrap();
    pair.publish(Some(REMOTE));
    let note = pair.b.join("note.md");
    fs::write(&note, LATE).unwrap();
    let before = pair.manifest();
    let result = pair
        .during("objects/", || fs::write(&note, b"late edit").unwrap())
        .unwrap();
    assert_eq!(result.downloaded, 1);
    assert_eq!(result.pending.len(), 1);
    assert_eq!(fs::read(pair.b.join("sibling.md")).unwrap(), REMOTE);
    assert_eq!(fs::read(note).unwrap(), b"late edit");
    assert_eq!(pair.manifest(), before);
}

#[test]
fn convergence_lock_acquired_during_object_lookup_blocks_the_upload() {
    let pair = Pair::new();
    let mut lock = None;
    fs::write(pair.b.join("note.md"), LATE).unwrap();
    let before = pair.manifest();
    let result = pair.during("objects/", || {
        lock = crate::WorkspaceLayout::new(&pair.b)
            .try_acquire_lock()
            .unwrap();
    });
    assert!(lock.is_some() && result.is_err());
    assert_eq!(pair.manifest(), before);
    let object = format!("objects/{}.bin", sha256_hex(LATE));
    assert!(pair.store.get_object(&object).unwrap().is_none());
}

#[test]
fn convergence_private_recovery_inside_the_selected_root_never_uploads() {
    let pair = Pair::new();
    let state = pair.b.join("local-state");
    let private = state.join("sync-recovery/vault/draft.md");
    fs::create_dir_all(private.parent().unwrap()).unwrap();
    fs::write(&private, b"local-only").unwrap();
    let before = pair.manifest();
    let result = sync_workspace(
        &pair.b,
        &state,
        &pair.store,
        None,
        SyncConflictPolicy::AutoMerge,
    );
    assert!(result.unwrap_err().contains("overlaps"));
    let object = format!("objects/{}.bin", sha256_hex(b"local-only"));
    assert!(pair.store.get_object(&object).unwrap().is_none());
    assert_eq!(pair.manifest(), before);
    assert_eq!(fs::read(private).unwrap(), b"local-only");
}

#[cfg(unix)]
fn check_redirected_baseline(parent: bool) {
    let pair = Pair::new();
    let baseline = pair.baseline();
    let original = fs::read(&baseline).unwrap();
    let redirected = if parent {
        baseline.parent().unwrap()
    } else {
        &baseline
    };
    let outside = pair.dir.join("outside");
    fs::rename(redirected, &outside).unwrap();
    std::os::unix::fs::symlink(&outside, redirected).unwrap();
    fs::write(pair.b.join("note.md"), LATE).unwrap();
    let before = pair.manifest();
    let result = pair.sync(&pair.b);
    assert_eq!(fs::read(&baseline).unwrap(), original);
    assert_eq!(pair.manifest(), before);
    assert!(result.is_err());
}

#[cfg(unix)]
#[test]
fn convergence_baseline_cannot_write_through_a_link() {
    check_redirected_baseline(false);
}

#[cfg(unix)]
#[test]
fn convergence_baseline_cannot_write_through_a_linked_directory() {
    check_redirected_baseline(true);
}

#[test]
fn convergence_post_publish_baseline_change_survives_late_acknowledgement() {
    let pair = Pair::new();
    let note = pair.b.join("note.md");
    fs::write(&note, LATE).unwrap();
    let before = pair.manifest();
    let result = pair.during("after-manifest-put", || {
        fs::write(pair.baseline(), b"concurrent change").unwrap()
    });
    assert_ne!(pair.manifest(), before);
    assert_eq!(fs::read(pair.baseline()).unwrap(), b"concurrent change");
    assert_eq!(fs::read(note).unwrap(), LATE);
    assert!(result.is_err());
}

// 在持锁复核一个仅下载或删除的路径时模拟外部程序。首次规划不持锁。
impl Pair {
    fn before_apply(&self, rel: &str, change: impl FnOnce()) -> Result<SyncSummary, String> {
        let layout = crate::WorkspaceLayout::new(&self.b);
        let change = RefCell::new(Some(change));
        let result = crate::sync::engine::sync_workspace_guarded(
            &self.b,
            &self.dir.join("state"),
            &self.store,
            None,
            SyncConflictPolicy::AutoMerge,
            &|path| {
                if path == self.b.join(rel)
                    && layout.try_acquire_lock().unwrap().is_none()
                    && let Some(change) = change.borrow_mut().take()
                {
                    change();
                }
                true
            },
        );
        assert!(change.into_inner().is_none(), "未触发持锁复核");
        result
    }

    fn remote_note(&self) -> String {
        crate::sync::WorkspaceManifest::from_json_bytes(&self.manifest())
            .unwrap()
            .files["note.md"]
            .blob_hash
            .clone()
    }
}

#[test]
fn publication_rechecks_the_identity_of_an_earlier_upload() {
    let pair = Pair::new();
    fs::write(pair.a.join("z.md"), REMOTE).unwrap();
    pair.sync(&pair.a).unwrap();
    let before = pair.manifest();
    let note = pair.b.join("note.md");
    fs::write(&note, LATE).unwrap();
    let stamp = note.metadata().unwrap().modified().unwrap();
    let result = pair
        .before_apply("z.md", || {
            let other = pair.dir.join("same-bytes");
            fs::write(&other, LATE).unwrap();
            fs::File::options()
                .write(true)
                .open(&other)
                .unwrap()
                .set_modified(stamp)
                .unwrap();
            fs::rename(other, &note).unwrap();
        })
        .unwrap();
    assert_eq!(pair.remote_note(), sha256_hex(BASE));
    assert_eq!(pair.manifest(), before);
    assert_eq!(fs::read(&note).unwrap(), LATE);
    assert_eq!(fs::read(pair.b.join("z.md")).unwrap(), REMOTE);
    assert_eq!((result.uploaded, result.downloaded), (0, 1));
    assert!(result.pending.iter().any(|p| p.contains("note.md")));
    assert_eq!(pair.sync(&pair.b).unwrap().uploaded, 1);
}

#[test]
fn publication_rechecks_an_earlier_delete_if_a_file_returns() {
    let pair = Pair::new();
    fs::write(pair.a.join("z.md"), REMOTE).unwrap();
    pair.sync(&pair.a).unwrap();
    let before = pair.manifest();
    let note = pair.b.join("note.md");
    fs::remove_file(&note).unwrap();
    let result = pair
        .before_apply("z.md", || fs::write(&note, LATE).unwrap())
        .unwrap();
    assert_eq!(pair.manifest(), before);
    assert_eq!((result.deleted_remote, result.downloaded), (0, 1));
    assert!(!result.complete());
    assert_eq!(fs::read(note).unwrap(), LATE);
}

#[test]
fn publication_rechecks_the_local_merge_source_after_sibling_preflight() {
    let pair = Pair::new();
    fs::write(pair.a.join("z.md"), REMOTE).unwrap();
    pair.publish(Some(REMOTE));
    let note = pair.b.join("note.md");
    fs::write(&note, LATE).unwrap();
    let result = pair
        .before_apply("z.md", || fs::write(&note, b"later").unwrap())
        .unwrap();
    assert_eq!(pair.remote_note(), sha256_hex(REMOTE));
    assert_eq!(fs::read(note).unwrap(), b"later");
    assert_eq!((result.merged, result.downloaded), (0, 1));
    assert!(!result.complete());
}

#[test]
fn publication_rejects_a_replaced_parent_of_a_new_download() {
    let pair = Pair::new();
    let dir = pair.b.join("sub");
    fs::create_dir(&dir).unwrap();
    fs::create_dir(pair.a.join("sub")).unwrap();
    fs::write(pair.a.join("sub/new.md"), REMOTE).unwrap();
    pair.sync(&pair.a).unwrap();
    let baseline = fs::read(pair.baseline()).unwrap();
    let result = pair
        .during("objects/", || {
            fs::rename(&dir, pair.dir.join("old")).unwrap();
            fs::create_dir(&dir).unwrap();
        })
        .unwrap();
    assert!(!dir.join("new.md").exists());
    assert_eq!(fs::read(pair.baseline()).unwrap(), baseline);
    assert!(!result.complete());
    assert_eq!(pair.sync(&pair.b).unwrap().downloaded, 1);
}

#[test]
fn publication_remote_recreation_expires_a_prepared_local_delete() {
    let pair = Pair::new();
    pair.publish(None);
    let before = fs::read(pair.baseline()).unwrap();
    let result = pair.before_apply("note.md", || pair.publish(Some(REMOTE)));
    assert_eq!(fs::read(pair.b.join("note.md")).ok().as_deref(), Some(BASE));
    assert_eq!(fs::read(pair.baseline()).unwrap(), before);
    assert!(result.is_err());
    assert_eq!(pair.sync(&pair.b).unwrap().downloaded, 1);
}

#[test]
fn publication_noop_cannot_accept_an_expired_remote_snapshot() {
    let pair = Pair::new();
    let before = fs::read(pair.baseline()).unwrap();
    let result = pair.during(MANIFEST, || pair.publish(Some(REMOTE)));
    assert!(result.is_err());
    assert_eq!(fs::read(pair.baseline()).unwrap(), before);
    assert_eq!(fs::read(pair.b.join("note.md")).unwrap(), BASE);
    assert_eq!(pair.sync(&pair.b).unwrap().downloaded, 1);
}

#[test]
fn publication_does_not_acknowledge_a_different_manifest_receipt() {
    let pair = Pair::new();
    let before = fs::read(pair.baseline()).unwrap();
    fs::write(pair.b.join("note.md"), LATE).unwrap();
    let result = pair.during("different-receipt", || {});
    assert!(result.is_err());
    assert_eq!(fs::read(pair.baseline()).unwrap(), before);
    assert_eq!(pair.remote_note(), sha256_hex(LATE));
    assert!(pair.sync(&pair.b).unwrap().complete());
    assert_ne!(fs::read(pair.baseline()).unwrap(), before);
}

#[test]
fn publication_does_not_point_the_manifest_at_a_lost_upload() {
    let pair = Pair::new();
    let before = fs::read(pair.baseline()).unwrap();
    let remote = pair.manifest();
    fs::write(pair.b.join("note.md"), LATE).unwrap();
    let result = pair.during("after-object-put", || {
        pair.store
            .delete_object(&format!("objects/{}.bin", sha256_hex(LATE)))
            .unwrap();
    });
    assert!(result.is_err());
    assert_eq!(pair.manifest(), remote);
    assert_eq!(fs::read(pair.baseline()).unwrap(), before);
    assert_eq!(pair.sync(&pair.b).unwrap().uploaded, 1);
}

#[test]
fn publication_same_hash_and_inconsistent_size_is_not_agreement() {
    let pair = Pair::new();
    let before = fs::read(pair.baseline()).unwrap();
    let malformed = format!(
        r#"{{"version":1,"files":{{"note.md":{{"blobHash":"{}","size":1,"modifiedUnix":1}}}}}}"#,
        sha256_hex(BASE)
    );
    pair.store
        .put_object(
            MANIFEST,
            malformed.as_bytes(),
            Some(&sha256_hex(&pair.manifest())),
        )
        .unwrap();
    let result = pair.sync(&pair.b);
    assert_eq!(fs::read(pair.baseline()).unwrap(), before);
    assert!(result.is_err());
    assert_eq!(fs::read(pair.b.join("note.md")).unwrap(), BASE);
}

#[test]
fn publication_duplicate_manifest_keys_must_not_imply_a_delete() {
    let pair = Pair::new();
    let before = fs::read(pair.baseline()).unwrap();
    let malformed = format!(
        r#"{{"version":1,"files":{{"note.md":{{"blobHash":"{}","size":{},"modifiedUnix":1}}}},"f\u0069les":{{}}}}"#,
        sha256_hex(BASE),
        BASE.len()
    );
    pair.store
        .put_object(
            MANIFEST,
            malformed.as_bytes(),
            Some(&sha256_hex(&pair.manifest())),
        )
        .unwrap();
    let result = pair.sync(&pair.b);
    assert_eq!(fs::read(pair.b.join("note.md")).ok().as_deref(), Some(BASE));
    assert!(result.is_err());
    assert_eq!(fs::read(pair.baseline()).unwrap(), before);
}

#[test]
fn publication_expired_baseline_cannot_authorize_an_upload() {
    let pair = Pair::new();
    fs::write(pair.a.join("z.md"), REMOTE).unwrap();
    pair.sync(&pair.a).unwrap();
    fs::write(pair.b.join("note.md"), LATE).unwrap();
    let before = pair.manifest();
    let result = pair.before_apply("z.md", || {
        fs::write(pair.baseline(), b"new baseline").unwrap()
    });
    assert_eq!(pair.manifest(), before);
    assert_eq!(fs::read(pair.baseline()).unwrap(), b"new baseline");
    assert!(!pair.b.join("z.md").exists());
    assert!(result.is_err());
}

#[test]
fn publication_agreement_requires_an_available_remote_object() {
    let pair = Pair::new();
    let before = fs::read(pair.baseline()).unwrap();
    pair.publish(Some(REMOTE));
    fs::write(pair.b.join("note.md"), REMOTE).unwrap();
    pair.store
        .delete_object(&format!("objects/{}.bin", sha256_hex(REMOTE)))
        .unwrap();
    assert!(pair.sync(&pair.b).is_err());
    assert_eq!(fs::read(pair.baseline()).unwrap(), before);
    assert_eq!(fs::read(pair.b.join("note.md")).unwrap(), REMOTE);
}

#[test]
fn publication_put_without_response_tag_can_be_confirmed_by_readback() {
    let pair = Pair::new();
    fs::write(pair.b.join("note.md"), LATE).unwrap();
    let result = pair.during("no-receipt", || {}).unwrap();
    assert_eq!(result.uploaded, 1);
    assert_eq!(pair.remote_note(), sha256_hex(LATE));
    assert_eq!(pair.sync(&pair.a).unwrap().downloaded, 1);
    assert_eq!(fs::read(pair.a.join("note.md")).unwrap(), LATE);
}

#[test]
fn publication_merge_requires_the_recovery_bytes_to_still_match() {
    let pair = Pair::new();
    fs::write(pair.a.join("z.md"), REMOTE).unwrap();
    pair.publish(Some(REMOTE));
    fs::write(pair.b.join("note.md"), LATE).unwrap();
    let copy = pair.recovery_path(LATE);
    let result = pair
        .before_apply("z.md", || {
            assert_eq!(fs::read(&copy).unwrap(), LATE);
            fs::write(&copy, b"unrelated").unwrap();
        })
        .unwrap();
    assert_eq!(pair.remote_note(), sha256_hex(REMOTE));
    assert_eq!(fs::read(pair.b.join("note.md")).unwrap(), LATE);
    assert_eq!(fs::read(&copy).unwrap(), b"unrelated");
    assert!(!result.complete() && !result.recovery.contains(&copy));
    assert_eq!((result.downloaded, result.merged), (1, 0));
}

#[test]
fn publication_expired_empty_workspace_cannot_create_the_first_manifest() {
    let dir = temp_dir("sync-empty");
    let root = dir.join("empty");
    fs::create_dir(&root).unwrap();
    let store = MemoryStore::default();
    let result = crate::sync::engine::sync_workspace_guarded(
        &root,
        &dir.join("state"),
        &store,
        None,
        SyncConflictPolicy::AutoMerge,
        &|_| false,
    );
    assert!(store.get_object(MANIFEST).unwrap().is_none());
    assert!(result.is_err() || !result.unwrap().complete());
    assert!(
        sync_workspace(
            &root,
            &dir.join("state"),
            &store,
            None,
            SyncConflictPolicy::AutoMerge
        )
        .unwrap()
        .complete()
    );
    assert!(store.get_object(MANIFEST).unwrap().is_some());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn lifecycle_download_reads_each_distinct_object_once_per_sync() {
    struct Count<'a>(&'a MemoryStore, std::cell::Cell<usize>);
    impl RemoteStore for Count<'_> {
        fn dataset_id(&self) -> Result<String, String> {
            self.0.dataset_id()
        }

        fn get_object(&self, key: &str) -> Result<Option<(Vec<u8>, Option<String>)>, String> {
            if key.starts_with("objects/") {
                self.1.set(self.1.get() + 1);
            }
            self.0.get_object(key)
        }
        fn put_object(&self, _: &str, _: &[u8], _: Option<&str>) -> Result<Option<String>, String> {
            panic!("download only")
        }
        fn delete_object(&self, _: &str) -> Result<(), String> {
            panic!("download only")
        }
    }
    let pair = Pair::new();
    for n in 0..80 {
        fs::write(
            pair.a.join(format!("{n}.md")),
            if n % 2 == 0 { REMOTE } else { LATE },
        )
        .unwrap();
    }
    pair.sync(&pair.a).unwrap();
    let remote = Count(&pair.store, std::cell::Cell::new(0));
    let result = sync_workspace(
        &pair.b,
        &pair.dir.join("state"),
        &remote,
        None,
        SyncConflictPolicy::AutoMerge,
    )
    .unwrap();
    assert_eq!(result.downloaded, 80);
    for n in 0..80 {
        assert_eq!(
            fs::read(pair.b.join(format!("{n}.md"))).unwrap(),
            if n % 2 == 0 { REMOTE } else { LATE }
        );
    }
    assert_eq!(remote.1.get(), 2);
}

impl Pair {
    fn recovery_path(&self, original: &[u8]) -> PathBuf {
        self.dir
            .join("state/sync-recovery")
            .join(self.baseline_id())
            .join(sha256_hex(original))
            .join("note.md")
    }

    fn after_copy(&self, disturb: impl FnMut() -> bool) -> SyncSummary {
        let disturb = RefCell::new(disturb);
        let done = std::cell::Cell::new(false);
        let result = crate::sync::engine::sync_workspace_guarded(
            &self.b,
            &self.dir.join("state"),
            &self.store,
            None,
            SyncConflictPolicy::AutoMerge,
            &|path| {
                if path == self.b.join("note.md") && !done.get() {
                    done.set(disturb.borrow_mut()());
                }
                true
            },
        )
        .unwrap();
        assert!(done.get(), "未在本地落盘前触发副本变化");
        result
    }

    fn assert_deferred(&self, result: &SyncSummary, local: &[u8]) {
        assert_eq!(fs::read(self.b.join("note.md")).unwrap(), local);
        assert!(
            result.pending.iter().any(|p| p.starts_with("note.md:")),
            "{result:?}"
        );
        assert!(result.recovery.is_empty(), "{result:?}");
        assert_eq!(
            (result.deleted_local, result.merged, result.conflicts),
            (0, 0, 0)
        );
        let base =
            crate::sync::WorkspaceManifest::from_json_bytes(&fs::read(self.baseline()).unwrap())
                .unwrap();
        assert_eq!(base.files["note.md"].blob_hash, sha256_hex(BASE));
    }
}

#[test]
fn acceptance_download_rechecks_recovery_at_publish_and_retries_only_that_file() {
    let pair = Pair::new();
    fs::write(pair.a.join("z.md"), b"other").unwrap();
    pair.publish(Some(REMOTE));
    let copy = pair.recovery_path(BASE);
    let mut prepared = false;
    let result = pair.after_copy(|| {
        if !copy.exists() {
            return false;
        }
        // 先让准备阶段的校验成功，在原子替换前的回调才修改副本。
        if !std::mem::replace(&mut prepared, true) {
            return false;
        }
        let stamp = copy.metadata().unwrap().modified().unwrap();
        fs::write(&copy, vec![b'!'; BASE.len()]).unwrap();
        fs::File::options()
            .write(true)
            .open(&copy)
            .unwrap()
            .set_modified(stamp)
            .unwrap();
        true
    });
    pair.assert_deferred(&result, BASE);
    assert_eq!(result.downloaded, 1);
    assert_eq!(fs::read(pair.b.join("z.md")).unwrap(), b"other");
    assert_eq!(fs::read(&copy).unwrap(), vec![b'!'; BASE.len()]);
    fs::rename(&copy, pair.dir.join("damaged")).unwrap();
    let retry = pair.sync(&pair.b).unwrap();
    assert!(retry.complete());
    assert_eq!(retry.downloaded, 1);
    assert_eq!(fs::read(&copy).unwrap(), BASE);
    assert_eq!(fs::read(pair.b.join("note.md")).unwrap(), REMOTE);
}

#[test]
fn acceptance_delete_stops_if_the_recovery_was_moved() {
    let pair = Pair::new();
    pair.publish(None);
    let copy = pair.recovery_path(BASE);
    let result = pair.after_copy(|| {
        if !copy.exists() {
            return false;
        }
        fs::rename(&copy, pair.dir.join("moved")).unwrap();
        true
    });
    pair.assert_deferred(&result, BASE);
    assert_eq!(pair.sync(&pair.b).unwrap().deleted_local, 1);
    assert_eq!(fs::read(copy).unwrap(), BASE);
}

#[test]
fn acceptance_conflict_keeps_local_changes_if_the_conflict_copy_was_corrupted() {
    let pair = Pair::new();
    pair.publish(Some(REMOTE));
    let ours = b"one\ntwo\nours\n";
    fs::write(pair.b.join("note.md"), ours).unwrap();
    let result = pair.after_copy(|| {
        let Some(copy) = fs::read_dir(&pair.b)
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.to_string_lossy().contains(".sync-conflict-"))
        else {
            return false;
        };
        assert_eq!(fs::read(&copy).unwrap(), ours);
        fs::write(copy, vec![b'!'; ours.len()]).unwrap();
        true
    });
    pair.assert_deferred(&result, ours);
    let retry = pair.sync(&pair.b).unwrap();
    assert_eq!(retry.conflicts, 1);
    assert_eq!(fs::read(&retry.recovery[0]).unwrap(), ours);
    assert_eq!(fs::read(pair.b.join("note.md")).unwrap(), REMOTE);
}

#[test]
fn acceptance_merge_keeps_the_same_recovery_identity_through_local_apply() {
    let pair = Pair::new();
    pair.publish(Some(REMOTE));
    fs::write(pair.b.join("note.md"), LATE).unwrap();
    let copy = pair.recovery_path(LATE);
    let result = pair
        .during("after-manifest-put", || {
            let stamp = copy.metadata().unwrap().modified().unwrap();
            fs::rename(&copy, pair.dir.join("old-copy")).unwrap();
            fs::write(&copy, LATE).unwrap();
            fs::File::options()
                .write(true)
                .open(&copy)
                .unwrap()
                .set_modified(stamp)
                .unwrap();
        })
        .unwrap();
    assert!(pair.dir.join("old-copy").exists());
    pair.assert_deferred(&result, LATE);
    let retry = pair.sync(&pair.b).unwrap();
    assert!(retry.complete(), "{retry:?}");
    assert_eq!(retry.conflicts, 1, "{retry:?}");
    assert_eq!(fs::read(&retry.recovery[0]).unwrap(), LATE);
    assert_eq!(
        fs::read(pair.b.join("note.md")).unwrap(),
        b"one\nnew\nthird\n"
    );
}

#[cfg(unix)]
#[test]
fn acceptance_recovery_must_be_independent_of_the_file_being_deleted() {
    let pair = Pair::new();
    pair.publish(None);
    let copy = pair.recovery_path(BASE);
    fs::create_dir_all(copy.parent().unwrap()).unwrap();
    let note = pair.b.join("note.md");
    fs::hard_link(&note, &copy).unwrap();
    let result = pair.sync(&pair.b).unwrap();
    pair.assert_deferred(&result, BASE);
    assert_eq!(fs::read(&copy).unwrap(), BASE);
}

#[cfg(unix)]
#[test]
fn acceptance_recovery_does_not_follow_a_redirected_parent_at_apply() {
    let pair = Pair::new();
    pair.publish(None);
    let copy = pair.recovery_path(BASE);
    let result = pair.after_copy(|| {
        if !copy.exists() {
            return false;
        }
        let parent = copy.parent().unwrap();
        let moved = pair.dir.join("moved");
        fs::rename(parent, &moved).unwrap();
        std::os::unix::fs::symlink(&moved, parent).unwrap();
        true
    });
    pair.assert_deferred(&result, BASE);
    assert_eq!(fs::read(copy).unwrap(), BASE);
}

fn assert_private_root_blocked(pair: &Pair, root: &Path) {
    let store = MemoryStore::default();
    let remote = Interleave {
        remote: &store,
        trigger: "",
        action: RefCell::new(Some(Box::new(|| {}))),
    };
    let result = sync_workspace(
        root,
        &pair.dir.join("state"),
        &remote,
        None,
        SyncConflictPolicy::AutoMerge,
    );
    let key = format!("objects/{}.bin", sha256_hex(b"private bytes"));
    assert!(
        store.get_object(&key).unwrap().is_none(),
        "uploaded private recovery bytes"
    );
    assert!(store.get_object(MANIFEST).unwrap().is_none());
    assert!(
        remote.action.borrow().is_some(),
        "contacted remote before rejecting the root"
    );
    assert!(result.unwrap_err().contains("overlaps"));
}

#[test]
fn io_policy_private_file_recovery_and_children_never_reach_the_remote() {
    let pair = Pair::new();
    let root = pair.dir.join("state/file-recovery");
    let child = root.join("sub");
    fs::create_dir_all(&child).unwrap();
    fs::write(child.join("note.md"), b"private bytes").unwrap();
    assert_private_root_blocked(&pair, &root);
    assert_private_root_blocked(&pair, &child);
    assert_eq!(fs::read(child.join("note.md")).unwrap(), b"private bytes");
}

#[cfg(unix)]
#[test]
fn io_policy_private_recovery_alias_cannot_expose_a_workspace_subtree() {
    let pair = Pair::new();
    let root = pair.dir.join("ordinary");
    let copies = root.join("nested");
    fs::create_dir_all(&copies).unwrap();
    fs::write(copies.join("note.md"), b"private bytes").unwrap();
    std::os::unix::fs::symlink(&copies, pair.dir.join("state/file-recovery")).unwrap();
    assert_private_root_blocked(&pair, &root);
    assert_private_root_blocked(&pair, &copies);
}

#[test]
fn io_policy_reused_sync_copy_is_protected_from_an_older_cleanup() {
    let pair = Pair::new();
    let copy = pair.recovery_path(BASE);
    fs::create_dir_all(copy.parent().unwrap()).unwrap();
    fs::write(&copy, BASE).unwrap();
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(45 * 86400);
    fs::File::options()
        .write(true)
        .open(&copy)
        .unwrap()
        .set_modified(old)
        .unwrap();
    let old = fs::metadata(&copy).unwrap().modified().unwrap();
    pair.publish(Some(REMOTE));
    let result = pair.sync(&pair.b).unwrap();
    assert_eq!(result.downloaded, 1);
    assert_eq!(fs::read(pair.b.join("note.md")).unwrap(), REMOTE);
    assert_eq!(fs::read(&copy).unwrap(), BASE);
    assert!(fs::metadata(&copy).unwrap().modified().unwrap() > old);
}

fn other_sync(pair: &Pair, root: &Path, remote: &dyn RemoteStore) -> SyncSummary {
    sync_workspace(
        root,
        &pair.dir.join("state"),
        remote,
        None,
        SyncConflictPolicy::AutoMerge,
    )
    .unwrap()
}

#[test]
fn io_closeout_switch_does_not_propagate_a_local_deletion_to_another_manifest() {
    let pair = Pair::new();
    let other = MemoryStore::default();
    let seed = pair.dir.join("seed");
    fs::create_dir(&seed).unwrap();
    fs::write(seed.join("note.md"), BASE).unwrap();
    assert_eq!(other_sync(&pair, &seed, &other).uploaded, 1);
    let before = other.get_object(MANIFEST).unwrap();
    let path = pair.b.join("note.md");
    fs::remove_file(&path).unwrap();
    let result = other_sync(&pair, &pair.b, &other);
    assert_eq!(result.deleted_remote, 0);
    assert_eq!(other.get_object(MANIFEST).unwrap(), before);
    assert_eq!(fs::read(&path).unwrap(), BASE);

    // 切回原目标仍要沿用它自己的基线，正常删除不能被当作首次下载。
    fs::remove_file(path).unwrap();
    assert_eq!(pair.sync(&pair.b).unwrap().deleted_remote, 1);
    assert_eq!(other.get_object(MANIFEST).unwrap(), before);
}

#[test]
fn io_closeout_new_target_cannot_delete_local_files_absent_from_its_manifest() {
    let pair = Pair::new();
    let seed = pair.dir.join("seed");
    fs::create_dir(&seed).unwrap();
    fs::write(seed.join("team.md"), REMOTE).unwrap();
    let other = MemoryStore::default();
    assert_eq!(other_sync(&pair, &seed, &other).uploaded, 1);
    let result = other_sync(&pair, &pair.b, &other);
    assert_eq!(result.deleted_local, 0);
    assert_eq!(fs::read(pair.b.join("note.md")).unwrap(), BASE);
    assert_eq!(fs::read(pair.b.join("team.md")).unwrap(), REMOTE);
}

#[test]
fn io_closeout_first_sync_to_empty_target_has_no_foreign_history() {
    let pair = Pair::new();
    let root = pair.dir.join("new-store");
    let result = other_sync(&pair, &pair.b, &LocalDirStore::new(root.clone()));
    assert_eq!(result.uploaded, 1);
    fs::remove_file(pair.b.join("note.md")).unwrap();
    let again = other_sync(&pair, &pair.b, &LocalDirStore::new(root));
    assert_eq!(again.deleted_remote, 1);
}

#[test]
fn io_closeout_unbound_baseline_cannot_authorize_a_deletion() {
    let pair = Pair::new();
    let root = pair.dir.join("legacy");
    fs::create_dir(&root).unwrap();
    let legacy = pair.dir.join("state/sync-state").join(format!(
        "{}.json",
        sha256_hex(root.to_string_lossy().as_bytes())
    ));
    let bytes = fs::read(pair.baseline()).unwrap();
    fs::write(&legacy, &bytes).unwrap();
    let before = pair.manifest();
    assert_eq!(pair.sync(&root).unwrap().deleted_remote, 0);
    assert_eq!(fs::read(root.join("note.md")).unwrap(), BASE);
    assert_eq!(pair.manifest(), before);
    assert_eq!(fs::read(legacy).unwrap(), bytes);
}

#[test]
fn io_closeout_encrypted_and_plain_manifests_have_separate_histories() {
    let pair = Pair::new();
    let result = sync_workspace(
        &pair.b,
        &pair.dir.join("state"),
        &pair.store,
        Some(&[3; 32]),
        SyncConflictPolicy::AutoMerge,
    )
    .unwrap();
    assert_eq!(result.uploaded, 1);
    let encrypted = pair.store.get_object("manifest.enc").unwrap();
    assert!(encrypted.is_some());
    fs::remove_file(pair.b.join("note.md")).unwrap();
    assert_eq!(pair.sync(&pair.b).unwrap().deleted_remote, 1);
    assert_eq!(pair.store.get_object("manifest.enc").unwrap(), encrypted);
}
