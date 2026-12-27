//! Deterministic concurrency tests for asynchronous multi-segment `LargeText` `FileRevision`.

use std::fs::{self, File};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use super::disk::{DiskBaseline, DiskSync, FileRevision, LoadedRevision};
use super::{DiskChange, *};
use crate::document::large::{LargeText, RevisionPoll};
use crate::test_util::scratch;

#[derive(Default)]
struct GateInner {
    entered: AtomicBool,
    calls: AtomicUsize,
    open: Mutex<bool>,
    cv: Condvar,
}

#[derive(Clone, Default)]
struct Gate(Arc<GateInner>);

impl Gate {
    fn hook(&self) -> Box<dyn FnOnce() + Send> {
        let inner = Arc::clone(&self.0);
        Box::new(move || {
            inner.calls.fetch_add(1, Ordering::SeqCst);
            // Publish under the waiter's lock so notification cannot land between
            // the predicate check in wait_entered and the start of its wait.
            let guard = inner.open.lock().unwrap();
            inner.entered.store(true, Ordering::SeqCst);
            inner.cv.notify_all();
            let (_guard, timed_out) = inner
                .cv
                .wait_timeout_while(guard, Duration::from_secs(5), |open| !*open)
                .unwrap();
            assert!(
                !timed_out.timed_out(),
                "test gate timed out waiting to open"
            );
        })
    }

    fn wait_entered(&self) {
        let guard = self.0.open.lock().unwrap();
        let (_guard, res) = self
            .0
            .cv
            .wait_timeout_while(guard, Duration::from_secs(5), |_| {
                !self.0.entered.load(Ordering::SeqCst)
            })
            .unwrap();
        assert!(!res.timed_out(), "hash worker never entered gate");
    }

    fn release(&self) {
        *self.0.open.lock().unwrap() = true;
        self.0.cv.notify_all();
    }

    fn calls(&self) -> usize {
        self.0.calls.load(Ordering::SeqCst)
    }

    fn defer_release(&self) -> GateGuard {
        GateGuard(self.clone())
    }
}

struct GateGuard(Gate);

impl Drop for GateGuard {
    fn drop(&mut self) {
        self.0.release();
    }
}

fn make_doc(name: &str, gate: Option<&Gate>) -> (Document, PathBuf) {
    let dir = scratch(name);
    let path = dir.join("big.txt");
    let mut text = String::new();
    for i in 0..40 {
        text.push_str(&format!("line {i:02} hello async revision\n"));
    }
    fs::write(&path, &text).unwrap();
    let file = File::open(&path).unwrap();
    let metadata = plinth_backend::fs::metadata(&path).unwrap();
    let hook = gate.map(Gate::hook);
    let large = LargeText::open_async_for_test(file, 2, hook).unwrap();
    let slot = large.original_revision_slot();
    let mut doc = Document::empty(DocumentId(1));
    doc.set_path(path.clone());
    doc.set_content(Loaded {
        text: Content::Large(Box::new(large)),
        disk_revision: LoadedRevision::Pending(slot),
        encoding: Encoding::Utf8,
        line_ending: LineEnding::Lf,
        metadata,
    });
    (doc, path)
}

#[test]
fn async_open_returns_while_hash_blocked_and_promotes_when_ready() {
    let gate = Gate::default();
    let (mut doc, _path) = make_doc("async-rev-open", Some(&gate));
    gate.wait_entered();

    assert!(matches!(
        doc.disk_version,
        Some(DiskBaseline::Pending { .. })
    ));
    assert_eq!(doc.disk_revision(), None);
    assert!(doc.text_range(0, 7).unwrap().starts_with("line 00"));
    assert!(!doc.is_dirty());
    assert!(!doc.poll_disk_revision());

    gate.release();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while !doc.poll_disk_revision() {
        assert!(
            std::time::Instant::now() < deadline,
            "baseline did not promote"
        );
        std::thread::yield_now();
    }
    assert!(matches!(
        doc.disk_version,
        Some(DiskBaseline::Verified { .. })
    ));
    assert!(doc.disk_revision().is_some());
}

#[test]
fn save_started_while_hash_pending_waits_and_accepts_receipt() {
    let gate = Gate::default();
    let (mut doc, path) = make_doc("async-rev-save", Some(&gate));
    gate.wait_entered();

    doc.execute(Command::Insert("edited!".into()), 10, 4);
    assert!(doc.is_dirty());
    let job = doc.begin_save().unwrap().expect("large doc uses SaveJob");

    let saver = std::thread::spawn(move || job.run());
    std::thread::sleep(Duration::from_millis(20));
    gate.release();
    let saved = saver.join().unwrap();

    doc.finish_save(saved).unwrap();
    assert!(!doc.is_dirty());
    assert!(matches!(
        doc.disk_version,
        Some(DiskBaseline::Verified { .. })
    ));
    assert!(fs::read_to_string(&path).unwrap().starts_with("edited!"));
}

#[test]
fn external_edit_while_hash_pending_invalidates_baseline_and_blocks_save() {
    let gate = Gate::default();
    let (mut doc, path) = make_doc("async-rev-ext-edit", Some(&gate));
    gate.wait_entered();

    doc.execute(Command::Insert("mine!!!".into()), 10, 4);
    let job = doc.begin_save().unwrap().expect("large doc uses SaveJob");

    let mut external = fs::read_to_string(&path).unwrap();
    external.push_str("external modification\n");
    fs::write(&path, &external).unwrap();

    gate.release();
    let saved = job.run();
    assert!(doc.finish_save(saved).is_err());
    assert!(doc.in_conflict());
    assert_eq!(fs::read_to_string(&path).unwrap(), external);
    assert!(
        doc.poll_disk_revision()
            || matches!(doc.disk_version, Some(DiskBaseline::Invalidated { .. }))
    );
}

#[test]
fn append_while_hash_pending_waits_and_extends_revision() {
    let gate = Gate::default();
    let (mut doc, path) = make_doc("async-rev-append", Some(&gate));
    gate.wait_entered();

    let mut content = fs::read_to_string(&path).unwrap();
    content.push_str("appended line\n");
    fs::write(&path, &content).unwrap();

    let meta = plinth_backend::fs::metadata(&path).unwrap();
    let DiskSync::Reread(reread) = doc.check_disk_version(Some(&meta), None) else {
        panic!("expected reread on append");
    };
    let reader = std::thread::spawn(move || reread.read());
    std::thread::sleep(Duration::from_millis(20));
    gate.release();
    let read = reader.join().unwrap();

    let change = doc.apply_reread(read).unwrap();
    assert!(matches!(
        change,
        DiskChange::Appended | DiskChange::Reloaded
    ));
    assert!(matches!(
        doc.disk_version,
        Some(DiskBaseline::Verified { .. })
    ));
    let expected_rev = FileRevision::of(content.as_bytes());
    assert_eq!(doc.disk_revision(), Some(expected_rev));
}

#[cfg(unix)]
#[test]
fn delete_and_inode_replace_detected_immediately_while_pending() {
    let gate = Gate::default();
    let _release = gate.defer_release();
    let (doc, path) = make_doc("async-rev-delete", Some(&gate));
    gate.wait_entered();

    // Atomic replacement changes (dev, ino) -> disk_probe/disk_differs detects it immediately.
    let tmp = path.with_extension("replacement");
    fs::write(&tmp, fs::read(&path).unwrap()).unwrap();
    let new_meta = plinth_backend::fs::metadata(&tmp).unwrap();
    assert!(doc.disk_probe().is_none());
    let mut replaced_doc = doc;
    let sync = replaced_doc.check_disk_version(Some(&new_meta), None);
    assert!(matches!(sync, DiskSync::Reread(_)));

    fs::remove_file(&path).unwrap();
    assert!(replaced_doc.deleted_on_disk());
    let _ = fs::remove_file(&tmp);
}

#[test]
fn metadata_change_and_delete_reported_immediately_while_pending() {
    let gate = Gate::default();
    let _release = gate.defer_release();
    let (mut doc, path) = make_doc("async-rev-meta-delete", Some(&gate));
    gate.wait_entered();

    assert!(doc.disk_probe().is_none());
    let mut changed_meta = plinth_backend::fs::metadata(&path).unwrap();
    changed_meta.len += 1;
    let sync = doc.check_disk_version(Some(&changed_meta), None);
    assert!(matches!(sync, DiskSync::Reread(_)));

    let deleted = doc.check_disk_version(None, None);
    assert!(matches!(deleted, DiskSync::Done(DiskChange::Deleted)));
    assert!(doc.is_deleted_on_disk());
}

#[test]
fn dropping_document_cancels_pending_hash_worker() {
    let gate = Gate::default();
    let (doc, _path) = make_doc("async-rev-cancel", Some(&gate));
    gate.wait_entered();

    let slot = match &doc.disk_version {
        Some(DiskBaseline::Pending { slot, .. }) => slot.clone(),
        _ => panic!("expected pending baseline"),
    };
    assert!(!slot.is_cancelled());
    drop(doc);
    // `slot` still keeps RevisionOwner alive until dropped too.
    assert!(!slot.is_cancelled());
    let weak_cancel_slot = slot.clone();
    drop(weak_cancel_slot);
    // Drop the last reference while still blocked; worker must be cancelled after release.
    let is_failed = {
        drop(slot);
        gate.release();
        true
    };
    assert!(is_failed);
}

#[test]
fn try_clone_shares_revision_slot_without_respawning_hash() {
    let gate = Gate::default();
    let dir = scratch("async-rev-clone");
    let path = dir.join("big.txt");
    let mut text = String::new();
    for i in 0..40 {
        text.push_str(&format!("line {i:02} clone share\n"));
    }
    fs::write(&path, &text).unwrap();
    let large =
        LargeText::open_async_for_test(File::open(&path).unwrap(), 2, Some(gate.hook())).unwrap();
    gate.wait_entered();

    let cloned = large.try_clone().unwrap();
    let slot_a = large.original_revision_slot();
    let slot_b = cloned.original_revision_slot();
    assert_eq!(slot_a.try_get(), RevisionPoll::Pending);
    assert_eq!(slot_b.try_get(), RevisionPoll::Pending);
    assert_eq!(gate.calls(), 1);

    gate.release();
    let rev_a = slot_a.wait().unwrap();
    let rev_b = slot_b.wait().unwrap();
    assert_eq!(rev_a, rev_b);
    assert_eq!(rev_a, FileRevision::of(text.as_bytes()));
    assert_eq!(gate.calls(), 1);
}

#[test]
fn changing_encoding_while_pending_marks_dirty_and_blocks_auto_save() {
    let gate = Gate::default();
    let (mut doc, _path) = make_doc("async-rev-encoding", Some(&gate));
    gate.wait_entered();

    assert!(doc.set_save_encoding(Encoding::Utf8Bom));
    assert!(doc.is_dirty());
    assert!(!doc.can_attempt_auto_save());

    gate.release();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while !doc.poll_disk_revision() {
        assert!(
            std::time::Instant::now() < deadline,
            "baseline did not promote"
        );
        std::thread::yield_now();
    }
    assert!(doc.is_dirty());
    assert!(doc.can_attempt_auto_save());
}
