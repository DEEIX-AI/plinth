use super::*;
use plinth_editor::FileRevision;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn copy(root: &Path, kind: &str, text: &str, age: u64) -> PathBuf {
    let owner = FileRevision::of(b"source").hex();
    let hash = FileRevision::of(text.as_bytes()).hex();
    let path = if kind == "sync" {
        root.join("sync-recovery")
            .join(owner)
            .join(hash)
            .join("sub/note.md")
    } else {
        root.join("file-recovery")
            .join(format!("{kind}-{owner}-{hash}-0-note.md"))
    };
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, text).unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(age * 86400))
        .unwrap();
    path
}

fn scan(root: &Path) -> Plan {
    Plan::scan(root.to_owned(), SystemTime::now()).unwrap()
}

#[test]
fn lifecycle_cleanup_only_offers_verified_older_versions_and_keeps_each_latest() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let old = copy(root, "disk", "original", 60);
    let latest = copy(root, "disk", "newer", 40);
    let draft = copy(root, "draft", "only draft", 50);
    let sync = copy(root, "sync", "download", 31);
    let recent = copy(root, "sync", "recent", 29);
    let last = copy(root, "sync", "latest", 2);
    let user = copy(root, "disk", "old", 100);
    fs::write(&user, "edited").unwrap();
    fs::File::options()
        .write(true)
        .open(&user)
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(70 * 86400))
        .unwrap();
    let legacy = root.join("file-recovery/old-note.md");
    fs::write(&legacy, "prior format").unwrap();
    let plan = scan(root);
    assert_eq!(plan.candidates().count(), 2);
    let trash = root.join("trash");
    fs::create_dir(&trash).unwrap();
    let report = plan.apply(&[], |p| fs::rename(p, trash.join(p.file_name().unwrap())));
    assert_eq!((report.moved, report.skipped, report.failed), (2, 0, 0));
    for path in [old, sync] {
        assert!(!path.exists());
        assert!(trash.join(path.file_name().unwrap()).exists());
    }
    for path in [draft, latest, recent, last, user, legacy] {
        assert!(path.exists());
    }
    assert_eq!(scan(root).candidates().count(), 0);
}

#[test]
fn lifecycle_cleanup_rechecks_preview_and_never_falls_back_to_deletion() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let old = copy(root, "draft", "saved", 60);
    let latest = copy(root, "draft", "latest", 1);
    let plan = scan(root);
    let protected = plan.apply(std::slice::from_ref(&old), |_| panic!("open file"));
    assert_eq!(protected.skipped, 1);
    let report = plan.apply(&[], |_| Err(io::ErrorKind::PermissionDenied.into()));
    assert_eq!(report.failed, 1);
    assert_eq!(fs::read(&old).unwrap(), b"saved");
    let stamp = fs::metadata(&old).unwrap().modified().unwrap();
    fs::write(&old, b"other").unwrap();
    fs::File::options()
        .write(true)
        .open(&old)
        .unwrap()
        .set_modified(stamp)
        .unwrap();
    assert_eq!(plan.apply(&[], |_| panic!("changed")).skipped, 1);
    fs::write(&old, b"saved").unwrap();
    fs::File::options()
        .write(true)
        .open(&old)
        .unwrap()
        .set_modified(stamp)
        .unwrap();
    let plan = scan(root);
    fs::remove_file(latest).unwrap();
    assert_eq!(plan.apply(&[], |_| panic!("last version")).skipped, 1);
    assert_eq!(fs::read(&old).unwrap(), b"saved");
}

#[test]
fn lifecycle_cancel_recovery_preview_preserves_all_copies() {
    use winit::keyboard::{Key, NamedKey};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let old = copy(root, "disk", "saved", 60);
    let latest = copy(root, "disk", "latest", 1);
    let mut app = crate::app::snapshot::blank_app(false);
    app.preview_recovery(Ok(scan(root)));
    assert!(app.overlays.alert.is_some());
    assert!(app.alert_key(&Key::Named(NamedKey::Escape), false));
    assert!(app.overlays.alert.is_none() && !app.tasks.cleaning_recovery);
    assert_eq!(fs::read(old).unwrap(), b"saved");
    assert_eq!(fs::read(latest).unwrap(), b"latest");
}

#[cfg(unix)]
#[test]
fn lifecycle_cleanup_rejects_relinked_directory_and_hard_link() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let old = copy(root, "sync", "saved", 60);
    copy(root, "sync", "latest", 1);
    let plan = scan(root);
    fs::hard_link(&old, root.join("alias")).unwrap();
    assert_eq!(scan(root).candidates().count(), 0);
    assert_eq!(plan.apply(&[], |_| panic!("linked")).skipped, 1);
    fs::remove_file(root.join("alias")).unwrap();
    let source = root.join("sync-recovery");
    let other = root.join("other");
    fs::rename(&source, &other).unwrap();
    std::os::unix::fs::symlink(&other, &source).unwrap();
    assert!(Plan::scan(root.to_owned(), SystemTime::now()).is_err());
    assert_eq!(plan.apply(&[], |_| panic!("redirected")).skipped, 1);
    assert_eq!(fs::read(&old).unwrap(), b"saved");
}

fn reused_file_copy() -> (PathBuf, PathBuf, PathBuf, Plan) {
    use plinth_editor::{Command, Document, DocumentId};
    let root = plinth_config::files::state_dir().unwrap();
    let source = tempfile::tempdir().unwrap();
    let note = source.path().join("note.md");
    let overwrite = |bytes: &[u8]| {
        fs::write(&note, b"base").unwrap();
        let mut doc = Document::open(DocumentId(1), note.clone()).unwrap();
        doc.execute(Command::Insert("mine".into()), 10, 4);
        fs::write(&note, bytes).unwrap();
        assert!(doc.check_overwrite() && doc.keep_mine());
        doc.save().unwrap();
        let copy = doc.take_recovery_copy().unwrap();
        copy.verify().unwrap();
        copy.path().to_owned()
    };
    let a = overwrite(b"outside A");
    let b = overwrite(b"outside B");
    for (path, age) in [(&a, 45), (&b, 40)] {
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(age * 86400))
            .unwrap();
    }
    let preview = scan(&root);
    assert_eq!(preview.candidates().collect::<Vec<_>>(), [a.as_path()]);
    assert_eq!(overwrite(b"outside A"), a);
    (root, a, b, preview)
}

#[test]
fn io_policy_reuse_invalidates_existing_cleanup_confirmation() {
    let (_, a, b, preview) = reused_file_copy();
    let report = preview.apply(&[], |_| Ok(()));
    assert_eq!((report.moved, report.skipped), (0, 1));
    assert_eq!(fs::read(a).unwrap(), b"outside A");
    assert_eq!(fs::read(b).unwrap(), b"outside B");
}

#[test]
fn io_policy_reuse_changes_which_version_cleanup_keeps() {
    let (root, a, b, _) = reused_file_copy();
    assert_eq!(scan(&root).candidates().collect::<Vec<_>>(), [b.as_path()]);
    assert_eq!(fs::read(a).unwrap(), b"outside A");
}

#[test]
fn io_policy_cleanup_does_not_move_a_copy_while_being_reused() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let old = copy(root, "disk", "old", 45);
    copy(root, "disk", "latest", 1);
    let preview = scan(root);
    let lock = plinth_config::WorkspaceLayout::new(old.parent().unwrap())
        .try_write_lock()
        .unwrap();
    let report = preview.apply(&[], |_| Ok(()));
    assert_eq!((report.moved, report.skipped), (0, 1));
    drop(lock);
    assert_eq!(preview.apply(&[], |_| Ok(())).moved, 1);
}
