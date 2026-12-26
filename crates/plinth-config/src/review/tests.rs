use super::*;
use tempfile::{TempDir, tempdir};

fn fixture() -> (TempDir, ReviewStore) {
    let tmp = tempdir().unwrap();
    let ws = tmp.path().join("notes");
    fs::create_dir(&ws).unwrap();
    let store = ReviewStore::open_at(&tmp.path().join("history"), &ws).unwrap();
    (tmp, store)
}

fn save(store: &ReviewStore, name: &str, before: Option<&str>, text: &str) {
    let path = store.workspace().join(name);
    fs::write(&path, text).unwrap();
    store.saved(&path, before, text).unwrap();
}

#[test]
fn review_uses_the_data_layer_and_only_reaps_idle_runtime_locks() {
    let ws = tempfile::tempdir().unwrap();
    let store = ReviewStore::open(ws.path()).unwrap();
    let root = files::data_dir().unwrap().join("history");
    assert_eq!(store.root, files::canonicalize(&root).unwrap());
    assert!(!files::local_history_dir().unwrap().exists());
    assert!(!ws.path().join(".plinth").exists());
    let active = store.lock().unwrap();
    let lock_path = active.path().to_owned();
    assert!(lock_path.starts_with(files::locks_dir().unwrap()));
    files::maintain_storage();
    assert!(lock_path.exists());
    drop(active);
    files::maintain_storage();
    assert!(!lock_path.exists());
    assert!(store.dir.join("workspace.json").is_file());
}

#[test]
fn cold_start_detects_offline_changes_and_keeps_them_across_scans() {
    let (_tmp, store) = fixture();
    let ws = store.workspace();
    for (file, text) in [("a.md", "move me"), ("b.md", "remove"), ("c.md", "old")] {
        fs::write(ws.join(file), text).unwrap();
    }
    let first = store.reconcile(None).unwrap();
    assert!(first.initialized && first.changes.is_empty());
    fs::rename(ws.join("a.md"), ws.join("renamed.md")).unwrap();
    fs::remove_file(ws.join("b.md")).unwrap();
    fs::write(ws.join("c.md"), "changed").unwrap();
    fs::write(ws.join("d.md"), "added").unwrap();
    let reopened = ReviewStore::open_at(&store.root, ws).unwrap();
    let changes = reopened.reconcile(None).unwrap().changes;
    assert_eq!(
        changes.iter().map(|c| c.kind.clone()).collect::<Vec<_>>(),
        [
            ChangeKind::Deleted,
            ChangeKind::Modified,
            ChangeKind::Added,
            ChangeKind::Renamed {
                from: "a.md".into()
            }
        ]
    );
    assert_eq!(reopened.reconcile(None).unwrap().changes, changes);
    for change in changes {
        reopened.keep(&change).unwrap();
    }
    assert!(reopened.reconcile(None).unwrap().changes.is_empty());
    assert_eq!(fs::read_to_string(ws.join("c.md")).unwrap(), "changed");
    assert!(!ws.join(".plinth").exists());
}

#[test]
fn save_projects_only_authored_ranges_and_rejects_stale_approval() {
    let (_tmp, store) = fixture();
    let file = store.workspace().join("a.md");
    let start = "---\ntitle: 中文\n---\nfirst\n";
    fs::write(&file, start).unwrap();
    store.reconcile(None).unwrap();
    let ai = "---\ntitle: AI\n---\nfirst\n";
    let saved = "---\ntitle: AI\n---\nsecond\n";
    save(&store, "a.md", Some(ai), saved);
    let report = store.reconcile(None).unwrap();
    let change = &report.changes[0];
    assert_eq!(
        store.text(change.before.as_ref().unwrap()).unwrap(),
        start.replace("first", "second")
    );
    assert_eq!(store.text(change.after.as_ref().unwrap()).unwrap(), saved);
    save(&store, "a.md", Some(saved), saved);
    let stamp = file.metadata().unwrap().modified().unwrap();
    fs::write(&file, saved.replace("AI", "xx")).unwrap();
    fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(stamp)
        .unwrap();
    assert_eq!(
        store.keep(change).unwrap_err().kind(),
        ErrorKind::WouldBlock
    );
    assert!(store.saved(&file, Some(ai), saved).is_err());
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        saved.replace("AI", "xx")
    );
}

#[test]
fn excludes_secrets_build_products_links_and_binary_objects() {
    let (_tmp, store) = fixture();
    let ws = store.workspace();
    for dir in [
        ".git",
        ".obsidian",
        ".plinth",
        ".trash",
        "target",
        "node_modules",
    ] {
        fs::create_dir(ws.join(dir)).unwrap();
        fs::write(ws.join(dir).join("secret"), "hidden").unwrap();
    }
    for name in [".env", ".env.local", "x.lock", ".x.md.icloud"] {
        fs::write(ws.join(name), "hidden").unwrap();
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(ws.join(".env"), ws.join("link.md")).unwrap();
    fs::write(ws.join("bad.md"), b"\xff\0").unwrap();
    fs::write(ws.join("photo.jpg"), "image").unwrap();
    fs::File::create(ws.join("large.md"))
        .unwrap()
        .set_len(TEXT_LIMIT as u64 + 1)
        .unwrap();
    store.reconcile(None).unwrap();
    assert!(entries(&store.root.join("objects")).unwrap().is_empty());
    let baseline: baseline::Baseline = load(&store.dir.join("baseline.json")).unwrap().unwrap();
    assert_eq!(baseline.accepted.len(), 3);
    fs::write(ws.join("photo.jpg"), "changed").unwrap();
    assert!(store.reconcile(None).unwrap().changes[0].metadata_only);
    for path in ["../bad", ".env", ".plinth/x", "target/a"] {
        assert!(store.relative(Path::new(path)).is_none());
    }
    assert!(store.text("../../bad").is_err());
}

#[test]
fn quota_counts_references_across_workspaces_and_pins_drafts() {
    let (tmp, store) = fixture();
    store.reconcile(None).unwrap();
    save(&store, "a", None, "shared");
    let other = tmp.path().join("folder");
    fs::create_dir(&other).unwrap();
    let second = ReviewStore::open_at(&store.root, &other).unwrap();
    save(&second, "b", None, "shared");
    save(&second, "b", Some("shared"), "orphan");
    second
        .archive(None, Some((Path::new("b"), "draft")))
        .unwrap();
    let usage = store.gc(0).unwrap();
    assert_eq!(usage.bytes, 11);
    assert!(usage.over_quota);
    assert_eq!(usage.removed, 1);
    assert_eq!(store.text(&sha256_hex(b"shared")).unwrap(), "shared");
    assert_eq!(second.text(&sha256_hex(b"draft")).unwrap(), "draft");
    assert!(store.text(&sha256_hex(b"orphan")).is_err());
}

#[test]
fn migration_preserves_rollback_snapshots_and_rebinding_follows_directory_identity() {
    let (tmp, store) = fixture();
    let name = Path::new("a.md");
    let file = store.workspace().join(name);
    fs::write(&file, "new").unwrap();
    let legacy = tmp.path().join("local-history");
    let bucket = crate::local_history::snapshot_dir(&legacy, &file);
    fs::create_dir_all(&bucket).unwrap();
    fs::write(bucket.join("42.snap"), "previous").unwrap();
    assert_eq!(store.import_legacy(&legacy, &file).unwrap(), 1);
    assert_eq!(fs::read(bucket.join("42.snap")).unwrap(), b"previous");
    assert_eq!(store.import_legacy(&legacy, &file).unwrap(), 0);
    store.reconcile(None).unwrap();
    let to = tmp.path().join("moved");
    fs::rename(store.workspace(), &to).unwrap();
    let rebound = ReviewStore::open_at(&store.root, &to).unwrap();
    assert!(rebound.reconcile(None).unwrap().changes.is_empty());
    let versions = rebound.revisions(name).unwrap();
    assert_eq!(versions.len(), 2);
    assert_eq!(versions[1].timestamp_ms, 42);
    assert_eq!(rebound.text(&versions[1].hash).unwrap(), "previous");
}

#[test]
fn bulk_and_branch_hints_are_sticky_without_implicit_approval() {
    let (_tmp, store) = fixture();
    store.reconcile(Some("a".into())).unwrap();
    for n in 0..=BULK_THRESHOLD {
        fs::write(store.workspace().join(n.to_string()), "same").unwrap();
    }
    let report = store.reconcile(Some("b".into())).unwrap();
    assert!(report.bulk_change && report.head_changed);
    assert_eq!(report.changes.len(), BULK_THRESHOLD + 1);
    store.reset(Some("b".into())).unwrap();
    let report = store.reconcile(Some("b".into())).unwrap();
    assert!(report.changes.is_empty() && !report.head_changed);
}

#[test]
fn corrupt_index_blocks_collection_and_never_reinitializes_the_baseline() {
    let (_tmp, store) = fixture();
    save(&store, "a", None, "safe");
    let index = store.dir.join("baseline.json");
    fs::write(&index, r#"{"version":2}"#).unwrap();
    assert!(store.reconcile(None).is_err());
    assert!(store.gc(0).is_err());
    assert_eq!(store.text(&sha256_hex(b"safe")).unwrap(), "safe");
    assert_eq!(fs::read_to_string(index).unwrap(), r#"{"version":2}"#);
}

#[cfg(unix)]
#[test]
fn private_permissions_and_two_level_buckets() {
    use std::os::unix::fs::PermissionsExt;
    let (_tmp, store) = fixture();
    fs::write(store.workspace().join("one.md"), "text").unwrap();
    store.reconcile(None).unwrap();
    let hash = sha256_hex(b"text");
    assert!(
        store
            .root
            .join("objects")
            .join(&hash[..2])
            .join(&hash[2..])
            .is_file()
    );
    let mut dirs = vec![store.root];
    while let Some(dir) = dirs.pop() {
        assert_eq!(dir.metadata().unwrap().permissions().mode() & 0o777, 0o700);
        for p in entries(&dir).unwrap() {
            if p.is_dir() {
                dirs.push(p);
            } else {
                assert_eq!(p.metadata().unwrap().permissions().mode() & 0o777, 0o600);
            }
        }
    }
}

#[test]
fn retention_deduplicates_saves_and_preserves_daily_history() {
    let (_tmp, store) = fixture();
    let date = now();
    let _lock = store.lock().unwrap();
    for n in 0..55 {
        let hash = store.put(&n.to_string()).unwrap();
        store
            .checkpoint("a", &hash, date + n, RevisionKind::Save)
            .unwrap();
        store
            .checkpoint("a", &hash, date + n, RevisionKind::Save)
            .unwrap();
    }
    let old = store.put("yesterday").unwrap();
    store
        .checkpoint("a", &old, date - 86_400_000, RevisionKind::Imported)
        .unwrap();
    drop(_lock);
    let items = store.revisions(Path::new("a")).unwrap();
    assert_eq!(items.len(), 51);
    assert_eq!(items[0].hash, sha256_hex(b"54"));
    assert_eq!(items[50].hash, old);
    assert_eq!(store.gc(DEFAULT_QUOTA).unwrap().removed, 5);
}

#[test]
fn watcher_rehashes_preserved_timestamps_and_ambiguous_renames_stay_separate() {
    let (_tmp, store) = fixture();
    let file = store.workspace().join("note");
    for n in ["a", "b", "note"] {
        fs::write(store.workspace().join(n), "same").unwrap();
    }
    store.reconcile(None).unwrap();
    let ts = file.metadata().unwrap().modified().unwrap();
    fs::write(&file, "diff").unwrap();
    fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(ts)
        .unwrap();
    let report = store.reconcile_paths(None, Some(&[file])).unwrap();
    assert_eq!(report.changes[0].after.as_ref(), Some(&sha256_hex(b"diff")));
    for n in ["a", "b"] {
        fs::rename(
            store.workspace().join(n),
            store.workspace().join(format!("new-{n}")),
        )
        .unwrap();
    }
    let report = store.reconcile(None).unwrap();
    assert_eq!(report.changes.len(), 5);
    assert!(
        report
            .changes
            .iter()
            .all(|c| !matches!(c.kind, ChangeKind::Renamed { .. }))
    );
}

#[test]
fn text_limit_is_inclusive_and_untrusted_paths_are_rejected() {
    let (_tmp, store) = fixture();
    let text = "x".repeat(TEXT_LIMIT);
    let hash = store.put(&text).unwrap();
    assert_eq!(
        object_path(&store.root, &hash)
            .unwrap()
            .metadata()
            .unwrap()
            .len(),
        TEXT_LIMIT as u64
    );
    let mut bigger = text;
    bigger.push('x');
    assert!(store.put(&bigger).is_err());
    assert!(ReviewStore::open_at(&store.workspace().join(".plinth"), store.workspace()).is_err());
    assert!(!store.workspace().join(".plinth").exists());
}

#[test]
fn streamed_saves_never_accept_external_bytes_or_stale_publications() {
    let (_tmp, store) = fixture();
    let file = store.workspace().join("draft");
    fs::write(&file, "original").unwrap();
    store.reconcile(None).unwrap();
    let prior = sha256_hex(b"external");
    let saved = sha256_hex(b"external and human");
    fs::write(&file, "external and human").unwrap();
    store.saved_whole(&file, Some(&prior), &saved).unwrap();
    let report = store.reconcile(None).unwrap();
    assert_eq!(
        report.changes[0].before.as_ref(),
        Some(&sha256_hex(b"original"))
    );
    fs::write(&file, "another writer").unwrap();
    assert_eq!(
        store
            .saved_whole(&file, Some(&prior), &saved)
            .unwrap_err()
            .kind(),
        ErrorKind::WouldBlock
    );
    assert_eq!(store.revisions(&file).unwrap().len(), 2);
}

#[test]
fn path_reuse_does_not_steal_a_moved_workspace_or_revalidate_stale_handles() {
    let (tmp, store) = fixture();
    let file = Path::new("a.md");
    save(&store, "a.md", None, "private");
    store.reconcile(None).unwrap();
    let moved = tmp.path().join("moved");
    fs::rename(store.workspace(), &moved).unwrap();
    fs::create_dir(store.workspace()).unwrap();
    let new = ReviewStore::open_at(&store.root, store.workspace()).unwrap();
    assert!(!new.tracking());
    assert!(new.revisions(file).unwrap().is_empty());
    assert!(store.reconcile(None).is_err());
    save(&new, "a.md", None, "unrelated");
    let restored = ReviewStore::open_at(&store.root, &moved).unwrap();
    assert!(restored.tracking());
    assert!(restored.reconcile(None).unwrap().changes.is_empty());
    let versions = restored.revisions(file).unwrap();
    assert_eq!(versions.len(), 2);
    assert!(versions.iter().all(|r| r.hash == sha256_hex(b"private")));
    assert_eq!(
        new.revisions(file).unwrap()[0].hash,
        sha256_hex(b"unrelated")
    );
}

#[test]
fn milestones_follow_chained_document_and_folder_moves_without_leaking_to_reused_paths() {
    let (_tmp, s) = fixture();
    let a = s.workspace().join("a");
    let folder = s.workspace().join("sub");
    let next = s.workspace().join("moved");
    fs::create_dir(&folder).unwrap();
    save(&s, "a", None, "saved");
    s.reconcile(None).unwrap();
    s.archive(None, Some((&a, "draft"))).unwrap();
    let original = s.revisions(&a).unwrap();
    fs::rename(&a, folder.join("b")).unwrap();
    s.relocated(&a, &folder.join("b")).unwrap();
    fs::rename(&folder, &next).unwrap();
    s.relocated(&folder, &next).unwrap();
    assert_eq!(s.revisions(&next.join("b")).unwrap(), original);
    assert!(s.revisions(&a).unwrap().is_empty());
    save(&s, "a", None, "unrelated");
    s.archive(Some("after".to_string()), None).unwrap();
    assert_eq!(s.revisions(&a).unwrap().len(), 2);
    let target = s.workspace().join("final");
    fs::rename(next.join("b"), &target).unwrap();
    let changes = s.reconcile(None).unwrap().changes;
    s.keep(&changes[0]).unwrap();
    let versions = s.revisions(&target).unwrap();
    assert!(original.iter().all(|r| versions.contains(r)));
    // The only extra milestone is the explicit "after" archive.
    assert_eq!(versions.len(), original.len() + 1);
    assert_eq!(
        versions
            .iter()
            .filter(|r| r.kind == RevisionKind::Archive)
            .count(),
        1
    );
}

#[test]
fn single_file_and_parent_share_legacy_and_new_revisions() {
    let (tmp, parent) = fixture();
    let dir = parent.workspace().join("sub");
    fs::create_dir(&dir).unwrap();
    let file = dir.join("a.md");
    fs::write(&file, "first").unwrap();
    let single = ReviewStore::open_at(&parent.root, &dir).unwrap();
    let legacy = tmp.path().join("local-history");
    let bucket = crate::local_history::snapshot_dir(&legacy, &file);
    fs::create_dir_all(&bucket).unwrap();
    fs::write(bucket.join("12.snap"), "old").unwrap();
    single.import_legacy(&legacy, &file).unwrap();
    assert_eq!(parent.revisions(&file).unwrap().len(), 1);
    parent.reconcile(None).unwrap();
    save(&parent, "sub/a.md", Some("first"), "second");
    assert_eq!(
        single.revisions(&file).unwrap(),
        parent.revisions(&file).unwrap()
    );
    assert_eq!(single.revisions(&file).unwrap().len(), 3);
    assert!(!single.tracking());
    assert_eq!(single.for_document(&file).unwrap(), parent);
}

#[test]
fn rename_survives_mixed_saves_before_and_after_watch_delivery() {
    for watch_first in [true, false] {
        let (_tmp, s) = fixture();
        let old = s.workspace().join("old.md");
        let new = s.workspace().join("new.md");
        save(&s, "old.md", None, "title\nbody\n");
        s.reconcile(None).unwrap();
        fs::rename(&old, &new).unwrap();
        if watch_first {
            assert!(matches!(
                s.reconcile(None).unwrap().changes[0].kind,
                ChangeKind::Renamed { .. }
            ));
        }
        save(&s, "new.md", Some("title\nbody\n"), "title\nhuman\n");
        let reopened = ReviewStore::open_at(&s.root, s.workspace()).unwrap();
        let report = reopened.reconcile(None).unwrap();
        assert_eq!(report.changes.len(), 1);
        assert_eq!(
            report.changes[0].kind,
            ChangeKind::Renamed {
                from: "old.md".into()
            }
        );
        assert_eq!(report.changes[0].before, report.changes[0].after);
        assert_eq!(
            reopened
                .revisions(&new)
                .unwrap()
                .iter()
                .filter(|r| r.kind == RevisionKind::Save)
                .count(),
            2
        );
        save(&reopened, "new.md", Some("AI\nhuman\n"), "AI\nnext\n");
        let report = reopened.reconcile(None).unwrap();
        assert_eq!(report.changes.len(), 1);
        assert_eq!(
            s.text(report.changes[0].before.as_ref().unwrap()).unwrap(),
            "title\nnext\n"
        );
        let versions = reopened.revisions(&new).unwrap();
        reopened.keep(&report.changes[0]).unwrap();
        let pending = reopened.reconcile(None).unwrap().changes;
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].kind, ChangeKind::Modified);
        assert_eq!(pending[0].before, report.changes[0].before);
        assert_eq!(pending[0].after, report.changes[0].after);
        reopened.keep(&pending[0]).unwrap();
        assert!(reopened.reconcile(None).unwrap().changes.is_empty());
        assert_eq!(reopened.revisions(&new).unwrap(), versions);
    }
}

#[test]
fn case_only_rename_accepts_the_real_directory_entry_and_rejects_source_reuse() {
    let (_tmp, s) = fixture();
    let old = s.workspace().join("a.md");
    let new = s.workspace().join("A.md");
    fs::write(&old, "same").unwrap();
    s.reconcile(None).unwrap();
    fs::rename(&old, &new).unwrap();
    let report = s
        .reconcile_paths(None, Some(std::slice::from_ref(&new)))
        .unwrap();
    assert_eq!(report.changes.len(), 1);
    assert_eq!(
        report.changes[0].kind,
        ChangeKind::Renamed {
            from: "a.md".into()
        }
    );
    s.keep(&report.changes[0]).unwrap();
    let next = s.workspace().join("final.md");
    fs::rename(&new, &next).unwrap();
    let report = s.reconcile(None).unwrap();
    fs::write(&new, "reused").unwrap();
    assert_eq!(
        s.keep(&report.changes[0]).unwrap_err().kind(),
        ErrorKind::WouldBlock
    );
}

#[test]
fn directory_or_branch_events_keep_explicit_file_invalidations() {
    let (_tmp, s) = fixture();
    let file = s.workspace().join("file");
    let folder = s.workspace().join("folder");
    fs::create_dir(&folder).unwrap();
    fs::write(&file, "old").unwrap();
    s.reconcile(None).unwrap();
    for (text, head) in [("new", None), ("xyz", Some("branch".to_owned()))] {
        let ts = file.metadata().unwrap().modified().unwrap();
        fs::write(&file, text).unwrap();
        fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(ts)
            .unwrap();
        let report = s
            .reconcile_paths(head, Some(&[file.clone(), folder.clone()]))
            .unwrap();
        assert_eq!(report.changes[0].after, Some(sha256_hex(text.as_bytes())));
    }
}

#[test]
fn internal_creates_and_deletes_verify_the_result_before_advancing() {
    let (_tmp, s) = fixture();
    s.reconcile(None).unwrap();
    let path = s.workspace().join("created.md");
    fs::write(&path, "").unwrap();
    s.reconcile(None).unwrap();
    s.created(&path, b"").unwrap();
    save(&s, "created.md", Some(""), "human");
    assert!(s.reconcile(None).unwrap().changes.is_empty());
    fs::write(&path, "external").unwrap();
    assert_eq!(
        s.created(&path, b"").unwrap_err().kind(),
        ErrorKind::WouldBlock
    );
    assert_eq!(s.deleted(&path).unwrap_err().kind(), ErrorKind::WouldBlock);
    assert_eq!(s.reconcile(None).unwrap().changes.len(), 1);
    fs::remove_file(&path).unwrap();
    s.deleted(&path).unwrap();
    assert!(s.reconcile(None).unwrap().changes.is_empty());
    fs::write(&path, "").unwrap();
    save(&s, "created.md", Some(""), "human");
    assert_eq!(
        s.reconcile(None).unwrap().changes[0].kind,
        ChangeKind::Added
    );
}

#[test]
fn protective_archive_during_pending_rename_survives_reset() {
    let (_tmp, s) = fixture();
    save(&s, "old.md", None, "content");
    s.reconcile(None).unwrap();
    let new = s.workspace().join("new.md");
    fs::rename(s.workspace().join("old.md"), &new).unwrap();
    s.reconcile(None).unwrap();
    s.archive(None, Some((&new, "draft"))).unwrap();
    let versions = s.revisions(&new).unwrap();
    assert_eq!(versions.len(), 3);
    assert!(
        versions
            .iter()
            .any(|r| r.kind == RevisionKind::BeforeRestore && r.hash == sha256_hex(b"draft"))
    );
    s.reset(None).unwrap();
    let after = s.revisions(&new).unwrap();
    assert_eq!(after, versions);
}

#[test]
fn approval_preflights_the_whole_selection_and_reset_cannot_absorb_new_files() {
    let (_tmp, store) = fixture();
    let root = store.workspace();
    for name in ["a.md", "b.md"] {
        fs::write(root.join(name), "draft").unwrap();
    }
    store.reconcile(None).unwrap();
    for name in ["a.md", "b.md"] {
        fs::write(root.join(name), "edited").unwrap();
    }
    let changes = store.reconcile(None).unwrap().changes;
    assert_eq!(changes.len(), 2);
    fs::write(root.join("b.md"), "newest").unwrap();
    assert_eq!(
        store.keep_many(&changes).unwrap_err().kind(),
        ErrorKind::WouldBlock
    );
    assert!(
        store
            .with_restore_guard(&changes, || -> io::Result<()> { panic!("stale selection") })
            .is_err()
    );
    let updated = store.reconcile(None).unwrap().changes;
    assert_eq!(updated.len(), 2);
    assert!(
        store
            .keep_many(&[updated[0].clone(), updated[0].clone()])
            .is_err()
    );
    fs::write(root.join("added.md"), "unexpected").unwrap();
    assert!(store.reset_matching(None, Some(&updated)).is_err());
    store.keep_many(&updated).unwrap();
    let remaining = store.reconcile(None).unwrap().changes;
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].path, "added.md");
    store.reset_matching(None, Some(&remaining)).unwrap();
    assert!(store.reconcile(None).unwrap().changes.is_empty());
}

#[test]
fn restore_rejects_reused_deleted_paths_and_unrecoverable_data() {
    let (_tmp, store) = fixture();
    let file = store.workspace().join("lost.md");
    fs::write(&file, "lost").unwrap();
    store.reconcile(None).unwrap();
    fs::remove_file(&file).unwrap();
    let changes = store.reconcile(None).unwrap().changes;
    fs::create_dir(&file).unwrap();
    assert!(store.verify(&changes[0]).is_err());
    fs::remove_dir(&file).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("absent", &file).unwrap();
        assert!(store.verify(&changes[0]).is_err());
        fs::remove_file(&file).unwrap();
    }
    fs::write(store.workspace().join("image.png"), [0, 1, 2]).unwrap();
    let batch = store.reconcile(None).unwrap().changes;
    assert_eq!(
        store
            .with_restore_guard(&batch, || Ok(()))
            .unwrap_err()
            .kind(),
        ErrorKind::Unsupported
    );
    assert!(!file.exists());
}

#[test]
fn hunk_approval_pins_the_exact_pair_without_touching_other_hunks() {
    let (_tmp, store) = fixture();
    let file = store.workspace().join("hunks.md");
    fs::write(&file, "旧\r\n1\r\n旧\r\n2\r\nend\r\n").unwrap();
    store.reconcile(None).unwrap();
    let disk = "新\r\n1\r\n新\r\n2\r\nend\r\nadded\r\n";
    fs::write(&file, disk).unwrap();
    let first = store.reconcile(None).unwrap().changes.remove(0);
    let hunks =
        plinth_core::diff::line_hunks(&store.text(first.before.as_ref().unwrap()).unwrap(), disk);
    assert_eq!(hunks.len(), 3);
    store.keep_hunk(&first, &hunks[1]).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), disk);
    assert!(store.restore_hunk(&first, &hunks[0]).is_err());
    let next = store.reconcile(None).unwrap().changes.remove(0);
    assert_eq!(
        store.text(next.before.as_ref().unwrap()).unwrap(),
        "旧\r\n1\r\n新\r\n2\r\nend\r\n"
    );
    store.restore_hunk(&next, &hunks[0]).unwrap();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "旧\r\n1\r\n新\r\n2\r\nend\r\nadded\r\n"
    );
    assert!(
        store
            .revisions(&file)
            .unwrap()
            .iter()
            .any(|r| r.kind == RevisionKind::BeforeRestore && store.text(&r.hash).unwrap() == disk)
    );
    let last = store.reconcile(None).unwrap().changes.remove(0);
    fs::write(&file, "replaced").unwrap();
    assert!(store.restore_hunk(&last, &hunks[2]).is_err());
    assert!(store.keep_hunk(&last, &hunks[2]).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), "replaced");
}

#[test]
fn hunk_decisions_settle_changed_line_endings_and_preserve_eof() {
    for (old, disk) in [
        ("a\r\nold\r\nz", "a\nnew\nz"),
        ("a\nz\n", "a\r\nmore\r\nz\r\n"),
        ("a\rold\rz\r", "a\nz\n"),
    ] {
        for keep in [true, false] {
            let (_tmp, store) = fixture();
            let file = store.workspace().join("line.md");
            fs::write(&file, old).unwrap();
            store.reconcile(None).unwrap();
            fs::write(&file, disk).unwrap();
            let change = store.reconcile(None).unwrap().changes.remove(0);
            let h = plinth_core::diff::line_hunks(old, disk).remove(0);
            if keep {
                store.keep_hunk(&change, &h).unwrap();
            } else {
                store.restore_hunk(&change, &h).unwrap();
            }
            assert_eq!(
                fs::read_to_string(&file).unwrap(),
                if keep { disk } else { old }
            );
            assert!(store.reconcile(None).unwrap().changes.is_empty());
        }
    }
}

#[test]
fn partial_hunk_decisions_do_not_create_mixed_line_endings() {
    for keep_first in [true, false] {
        let (_tmp, store) = fixture();
        let file = store.workspace().join("line.md");
        let old = "one\r\nsame\r\ntwo\r\ntail";
        let disk = "ONE\nsame\nTWO\ntail";
        fs::write(&file, old).unwrap();
        store.reconcile(None).unwrap();
        fs::write(&file, disk).unwrap();
        for keep in [keep_first, !keep_first] {
            let change = store.reconcile(None).unwrap().changes.remove(0);
            let before = store.text(change.before.as_ref().unwrap()).unwrap();
            let after = fs::read_to_string(&file).unwrap();
            assert!(!after.contains('\r'));
            let hunks = plinth_core::diff::line_hunks(&before, &after);
            if keep {
                store.keep_hunk(&change, hunks.last().unwrap()).unwrap();
            } else {
                store.restore_hunk(&change, &hunks[0]).unwrap();
            }
        }
        assert_eq!(fs::read_to_string(&file).unwrap(), "one\nsame\nTWO\ntail");
        assert!(store.reconcile(None).unwrap().changes.is_empty());
    }
}

#[test]
fn moving_a_folder_rebases_both_ends_of_a_pending_rename() {
    let (_tmp, s) = fixture();
    let docs = s.workspace().join("docs");
    let guides = s.workspace().join("guides");
    fs::create_dir(&docs).unwrap();
    save(&s, "docs/a.md", None, "base");
    s.reconcile(None).unwrap();
    fs::rename(docs.join("a.md"), docs.join("b.md")).unwrap();
    s.reconcile(None).unwrap();
    fs::write(docs.join("b.md"), "external").unwrap();
    s.reconcile(None).unwrap();
    fs::rename(&docs, &guides).unwrap();
    s.relocated(&docs, &guides).unwrap();
    let pending = s.reconcile(None).unwrap().changes;
    assert_eq!(pending.len(), 1);
    assert_eq!(
        pending[0].kind,
        ChangeKind::Renamed {
            from: "guides/a.md".into()
        }
    );
    assert_eq!(pending[0].path, "guides/b.md");
    let revisions = s.revisions(&guides.join("b.md")).unwrap();
    assert!(revisions.iter().any(|r| r.kind == RevisionKind::Save));
    assert!(revisions.iter().any(|r| r.kind == RevisionKind::Initial));
}

#[test]
fn interrupted_rename_batch_replays_without_retiring_transferred_saves() {
    let (_tmp, s) = fixture();
    save(&s, "old.md", None, "unrelated");
    fs::remove_file(s.workspace().join("old.md")).unwrap();
    save(&s, "a.md", None, "previous");
    save(&s, "a.md", Some("previous"), "first");
    save(&s, "b.md", None, "second");
    s.reconcile(None).unwrap();
    let a = s.workspace().join("new.md");
    let b = s.workspace().join("old.md");
    fs::rename(s.workspace().join("a.md"), &a).unwrap();
    fs::rename(s.workspace().join("b.md"), &b).unwrap();
    let changes = s.reconcile(None).unwrap().changes;
    let moves = s.dir.join("moves.json");
    fs::create_dir(&moves).unwrap();
    assert!(s.keep_many(&changes).is_err());
    fs::remove_dir(&moves).unwrap();
    assert_eq!(s.reconcile(None).unwrap().changes, changes);
    // The first transfer succeeds, but retiring the second target fails.
    let retired = s.dir.join("retired");
    fs::write(&retired, "").unwrap();
    assert!(s.keep_many(&changes).is_err());
    assert!(s.dir.join("pending-moves.json").exists());
    fs::remove_file(retired).unwrap();
    let other = s.workspace().with_file_name("other");
    fs::create_dir(&other).unwrap();
    let collector = ReviewStore::open_at(&s.root, &other).unwrap();
    collector.gc(0).unwrap();
    let reopened = ReviewStore::open_at(&s.root, s.workspace()).unwrap();
    assert!(reopened.reconcile(None).unwrap().changes.is_empty());
    assert!(!s.dir.join("pending-moves.json").exists());
    let saves = |p: &Path| {
        reopened
            .revisions(p)
            .unwrap()
            .into_iter()
            .filter(|r| r.kind == RevisionKind::Save)
            .map(|r| reopened.text(&r.hash).unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(saves(&a), ["first", "previous"]);
    assert_eq!(saves(&b), ["second"]);
    assert_eq!(
        reopened
            .revisions(&a)
            .unwrap()
            .iter()
            .filter(|r| r.kind == RevisionKind::Reviewed)
            .count(),
        0
    );
}

#[test]
fn local_insertions_in_an_external_addition_are_not_sent_to_trash() {
    for (prior, after) in [
        ("AI\n", "AI\nhuman\n"),
        ("AI\nother\n", "AI\nhuman\nother\n"),
        ("AI\n", "human\nAI\n"),
    ] {
        let (_tmp, s) = fixture();
        s.reconcile(None).unwrap();
        let path = s.workspace().join("new.md");
        fs::write(&path, prior).unwrap();
        let added = s.reconcile(None).unwrap().changes.remove(0);
        assert_eq!(added.kind, ChangeKind::Added);
        save(&s, "new.md", Some(prior), after);
        assert!(s.keep(&added).is_err());
        let change = s.reconcile(None).unwrap().changes.remove(0);
        assert_eq!(change.kind, ChangeKind::Modified);
        assert!(!change.protected);
        assert_eq!(s.text(change.before.as_ref().unwrap()).unwrap(), "human\n");
    }
}

#[test]
fn whole_file_review_preserves_disjoint_local_text_even_on_streamed_saves() {
    for streamed in [false, true] {
        let (_tmp, s) = fixture();
        let file = s.workspace().join("draft.md");
        let middle = "中".repeat(INLINE_LIMIT / 3 + 1);
        let base = format!("原文\n{middle}\n旧结尾\n");
        let prior = format!("外部\n{middle}\n旧结尾\n");
        let saved = format!("外部\n{middle}\n新结尾\n");
        fs::write(&file, &base).unwrap();
        s.reconcile(None).unwrap();
        fs::write(&file, &prior).unwrap();
        s.reconcile(None).unwrap();
        if streamed {
            fs::write(&file, &saved).unwrap();
            s.saved_whole(
                &file,
                Some(&sha256_hex(prior.as_bytes())),
                &sha256_hex(saved.as_bytes()),
            )
            .unwrap();
        } else {
            save(&s, "draft.md", Some(&prior), &saved);
        }
        let change = s.reconcile(None).unwrap().changes.remove(0);
        assert!(change.whole_file && !change.protected);
        assert_eq!(
            change.before,
            Some(sha256_hex(base.replace("旧结尾", "新结尾").as_bytes()))
        );
    }
}

#[test]
fn ambiguous_local_changes_disable_restore_across_reopen_until_explicit_acceptance() {
    let (_tmp, s) = fixture();
    s.reconcile(None).unwrap();
    save(
        &s,
        "draft.md",
        Some("external paragraph\n"),
        "external revised paragraph\n",
    );
    let reopened = ReviewStore::open_at(&s.root, s.workspace()).unwrap();
    let changes = reopened.reconcile(None).unwrap().changes;
    assert!(changes[0].protected);
    assert_eq!(
        reopened
            .with_restore_guard(&changes, || -> io::Result<()> { panic!("unsafe restore") })
            .unwrap_err()
            .kind(),
        ErrorKind::Unsupported
    );
    reopened.keep_many(&changes).unwrap();
    fs::write(s.workspace().join("draft.md"), "next external").unwrap();
    assert!(!reopened.reconcile(None).unwrap().changes[0].protected);
}

#[test]
fn workspace_archives_preserve_drafts_and_leave_pending_reviews_alone() {
    let (_tmp, store) = fixture();
    let path = store.workspace().join("Alpha.md");
    fs::write(&path, "initial").unwrap();
    fs::write(store.workspace().join("Beta.md"), "stable").unwrap();
    fs::write(store.workspace().join(".env"), "ignored").unwrap();
    store.reconcile(None).unwrap();
    fs::write(&path, "pending outside change").unwrap();
    let report = store.reconcile(None).unwrap();
    let drafts = vec![(path.clone(), "my unsaved draft".to_string())];
    assert!(
        store
            .archive_workspace(RevisionKind::Idle, None, &drafts)
            .unwrap()
    );
    assert!(
        !store
            .archive_workspace(RevisionKind::Closed, None, &drafts)
            .unwrap()
    );
    assert!(
        store
            .archive_workspace(RevisionKind::Archive, Some("Named Draft".into()), &drafts)
            .unwrap()
    );
    let results = store.archives("named").unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].count, 2);
    let files = store.archive_files(results[0].timestamp_ms).unwrap();
    assert_eq!(files[0].0, "Alpha.md");
    assert_eq!(store.text(&files[0].1).unwrap(), "my unsaved draft");
    assert_eq!(store.text(&files[1].1).unwrap(), "stable");
    assert_eq!(store.archives("ALPHA.md").unwrap().len(), 3);
    assert!(store.archives(".env").unwrap().is_empty());
    assert_eq!(store.reconcile(None).unwrap().changes, report.changes);
    assert_eq!(fs::read_to_string(&path).unwrap(), "pending outside change");
    assert!(
        store
            .archive_workspace(RevisionKind::BeforeRestore, None, &[])
            .is_err()
    );
    assert!(
        store
            .archive_workspace(
                RevisionKind::Archive,
                None,
                &[(store.workspace().join(".env"), "secret".into())]
            )
            .is_err()
    );
    assert_eq!(store.archives("").unwrap().len(), 3);
}

#[test]
fn workspace_history_rejects_mismatched_or_escaping_archive_keys() {
    let (_tmp, store) = fixture();
    fs::write(store.workspace().join("a.md"), "a").unwrap();
    store.reconcile(None).unwrap();
    let ts = store.archives("").unwrap()[0].timestamp_ms;
    let path = store.dir.join("milestones").join(format!("{ts}.json"));
    let mut manifest = load::<revisions::Manifest>(&path).unwrap().unwrap();
    let hash = manifest.files["a.md"].clone();
    for key in [
        "../outside.md",
        ".git/HEAD",
        "/outside.md",
        ".plinth/notes.md",
    ] {
        manifest.files.insert(key.to_owned(), hash.clone());
    }
    write(&path, &manifest).unwrap();
    assert_eq!(
        store.archive_files(ts).unwrap(),
        vec![("a.md".into(), hash)]
    );
    manifest.timestamp_ms += 1;
    write(&path, &manifest).unwrap();
    assert!(store.archive_files(ts).is_err());
}

#[test]
fn manual_archives_see_rewrites_before_watcher_delivery() {
    let (_tmp, store) = fixture();
    let file = store.workspace().join("draft.md");
    fs::write(&file, "late").unwrap();
    store.reconcile(None).unwrap();
    let stamp = file.metadata().unwrap().modified().unwrap();
    fs::write(&file, "edit").unwrap();
    fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(stamp)
        .unwrap();
    store
        .archive_workspace(RevisionKind::Archive, Some("manual".into()), &[])
        .unwrap();
    store.archive(Some("manual".into()), None).unwrap();
    let results = store.archives("manual").unwrap();
    assert_eq!(results.len(), 2);
    for result in results {
        let files = store.archive_files(result.timestamp_ms).unwrap();
        assert_eq!(store.text(&files[0].1).unwrap(), "edit");
    }
    let pending = store.reconcile_paths(None, Some(&[file])).unwrap();
    assert_eq!(pending.changes.len(), 1);
    assert_eq!(pending.changes[0].before, Some(sha256_hex(b"late")));
}

#[test]
fn restoring_one_draft_and_one_review_never_pins_unrelated_notes() {
    let (_tmp, store) = fixture();
    let a = store.workspace().join("a.md");
    let b = store.workspace().join("b.md");
    fs::write(&a, "original").unwrap();
    fs::write(&b, "unrelated").unwrap();
    store.reconcile(None).unwrap();
    let prior = store.revisions(&b).unwrap();
    store.archive(None, Some((&a, "draft"))).unwrap();
    assert_eq!(store.revisions(&b).unwrap(), prior);
    fs::write(&a, "changed").unwrap();
    let changes = store.reconcile(None).unwrap().changes;
    store.with_restore_guard(&changes, || Ok(())).unwrap();
    assert_eq!(store.revisions(&b).unwrap(), prior);
    assert_eq!(store.archives("").unwrap()[0].count, 1);
}

#[test]
fn quota_never_evicts_a_named_workspace_archive() {
    let (_tmp, store) = fixture();
    let file = store.workspace().join("named.md");
    fs::write(&file, "keep this").unwrap();
    store.reconcile(None).unwrap();
    store.archive(Some("manual".into()), None).unwrap();
    save(&store, "named.md", Some("keep this"), "new");
    assert!(store.gc(1).unwrap().over_quota);
    assert_eq!(store.archives("manual").unwrap().len(), 1);
    assert_eq!(store.text(&sha256_hex(b"keep this")).unwrap(), "keep this");
}

#[test]
fn only_explicit_consent_starts_tracking_and_old_jobs_cannot_resume_it() {
    let tmp = tempdir().unwrap();
    let ws = tmp.path().join("Notes");
    let data = tmp.path().join("history");
    fs::create_dir(&ws).unwrap();
    let file = ws.join("A.md");
    fs::write(&file, "old").unwrap();
    let req = TrackingRequest::new(&ws).unwrap();
    let ws = req.workspace();
    assert!(ReviewStore::open_tracked_at(&data, ws).unwrap().is_none());
    assert!(ReviewStore::open_existing_at(&data, ws).unwrap().is_none());
    assert!(!data.exists());
    let legacy = ReviewStore::open_at(&data, ws).unwrap();
    legacy.reconcile(None).unwrap();
    fs::write(&file, "pre-existing changes").unwrap();
    assert!(ReviewStore::open_tracked_at(&data, ws).unwrap().is_none());
    let reader = ReviewStore::open_existing_at(&data, ws).unwrap().unwrap();
    assert!(reader.reconcile(None).is_err());
    assert!(reader.archives("").is_ok());

    let active = req.confirm(Some(&data), None).unwrap();
    assert!(active.reconcile(None).unwrap().changes.is_empty());
    assert_eq!(
        ReviewStore::open_tracked_at(&data, ws).unwrap(),
        Some(active.clone())
    );
    fs::write(&file, "external").unwrap();
    assert_eq!(active.reconcile(None).unwrap().changes.len(), 1);
    active.stop_tracking().unwrap();
    fs::write(&file, "written while off").unwrap();
    assert!(ReviewStore::open_tracked_at(&data, ws).unwrap().is_none());
    assert!(active.reconcile(None).is_err());
    let restarted = req.confirm(Some(&data), None).unwrap();
    assert!(restarted.reconcile(None).unwrap().changes.is_empty());
    assert!(active.reconcile(None).is_err());
    assert!(active.stop_tracking().is_err());
    assert!(restarted.is_authorized().unwrap());
}

#[test]
fn tracking_refuses_replaced_root_and_does_not_follow_a_moved_directory() {
    let tmp = tempdir().unwrap();
    let ws = tmp.path().join("Notes");
    let data = tmp.path().join("history");
    fs::create_dir(&ws).unwrap();
    let req = TrackingRequest::new(&ws).unwrap();
    fs::rename(&ws, tmp.path().join("other")).unwrap();
    fs::create_dir(&ws).unwrap();
    assert!(req.confirm(Some(&data), None).is_err());
    assert!(!data.exists());
    let active = TrackingRequest::new(&ws)
        .unwrap()
        .confirm(Some(&data), None)
        .unwrap();
    fs::rename(&ws, tmp.path().join("moved")).unwrap();
    fs::create_dir(&ws).unwrap();
    assert!(
        ReviewStore::open_tracked_at(&data, req.workspace())
            .unwrap()
            .is_none()
    );
    assert!(active.reconcile(None).is_err());
}

#[test]
fn tracking_limits_both_first_scan_and_later_events_to_visible_notes() {
    let (_tmp, store) = fixture();
    let root = store.workspace();
    fs::create_dir_all(root.join("nested/.git")).unwrap();
    fs::create_dir_all(root.join(".private")).unwrap();
    fs::create_dir_all(root.join("sub")).unwrap();
    fs::create_dir_all(root.join("ignored")).unwrap();
    fs::write(root.join(".gitignore"), "ignored/\n").unwrap();
    fs::write(root.join("sub/.ignore"), "omit.md\n").unwrap();
    let excluded = [
        ".hidden.md",
        ".private/note.md",
        "ignored/a.md",
        "nested/b.md",
        "sub/omit.md",
        "public.txt",
    ];
    let paths: Vec<_> = excluded.iter().map(|p| root.join(p)).collect();
    for path in &paths {
        fs::write(path, "private").unwrap();
    }
    let note = root.join("sub/Real.MD");
    fs::write(&note, "public").unwrap();
    let active = store.start_tracking(None).unwrap();
    assert_eq!(active.baseline().unwrap().unwrap().accepted.len(), 1);
    assert!(active.archives("").unwrap().is_empty());
    assert!(active.includes_document(&note));
    for path in &paths {
        assert!(!active.includes_document(path), "{path:?}");
        fs::write(path, "other").unwrap();
        active.saved(path, Some("private"), "other").unwrap();
    }
    assert!(
        active
            .reconcile_paths(None, Some(&paths))
            .unwrap()
            .changes
            .is_empty()
    );
    for text in ["private", "other"] {
        assert!(
            !object_path(&store.root, &sha256_hex(text.as_bytes()))
                .unwrap()
                .exists()
        );
    }
    fs::write(&note, "modified").unwrap();
    let report = active.reconcile(None).unwrap();
    fs::write(root.join("sub/.ignore"), "omit.md\nReal.MD\n").unwrap();
    assert!(active.verify(&report.changes[0]).is_err());
    assert!(active.reconcile(None).unwrap().changes.is_empty());
}

#[test]
fn finishing_reviews_never_archives_the_whole_workspace() {
    let (_tmp, store) = fixture();
    let file = store.workspace().join("note.md");
    fs::write(&file, "before").unwrap();
    fs::write(store.workspace().join("untouched.md"), "private").unwrap();
    let store = store.start_tracking(None).unwrap();
    fs::write(&file, "after").unwrap();
    let change = store.reconcile(None).unwrap().changes.pop().unwrap();
    store.keep(&change).unwrap();
    store.reset(None).unwrap();
    assert!(store.archives("").unwrap().is_empty());
    assert!(
        store
            .revisions(Path::new("untouched.md"))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn oversized_tracking_request_fails_before_the_first_blob() {
    let (_tmp, store) = fixture();
    // Sparse files intentionally exceed the proposed 256 MiB working set.
    for i in 0..257 {
        let p = store.workspace().join(format!("note-{i}.md"));
        fs::File::create(p).unwrap().set_len(1 << 20).unwrap();
    }
    fs::write(store.workspace().join("ordinary.md"), "visible").unwrap();
    assert!(store.start_tracking(None).is_err());
    assert_eq!(fs::read_dir(store.root.join("objects")).unwrap().count(), 0);
    assert!(!store.tracking());
    assert!(!store.dir.join("tracking.json").exists());
}

#[test]
fn estimate_never_creates_history_and_excludes_ignored_content() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("folder");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("note.md"), "1234").unwrap();
    fs::write(root.join(".gitignore"), "secret.md").unwrap();
    fs::write(root.join("secret.md"), "invisible").unwrap();
    let request = TrackingRequest::new(&root).unwrap();
    assert_eq!(request.estimate().unwrap(), Estimate { files: 1, bytes: 4 });
    assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
}

#[test]
fn cleanup_rechecks_stop_period_and_retains_shared_and_archived_content() {
    let (tmp, binding) = fixture();
    let root = binding.workspace();
    let path = root.join("note.md");
    fs::write(&path, "archive").unwrap();
    let active = binding.start_tracking(None).unwrap();
    active.archive(Some("pinned".into()), None).unwrap();
    fs::write(&path, "shared").unwrap();
    active.reconcile(None).unwrap();
    let other = tmp.path().join("more");
    fs::create_dir(&other).unwrap();
    fs::write(other.join("second.md"), "shared").unwrap();
    let second = ReviewStore::open_at(&binding.root, &other)
        .unwrap()
        .start_tracking(None)
        .unwrap();
    fs::write(root.join("new.md"), "unique").unwrap();
    active.reconcile(None).unwrap();
    active.stop_tracking().unwrap();
    let reader = ReviewStore::open_existing_at(&binding.root, root)
        .unwrap()
        .unwrap();
    let stale = reader.cleanup_plan().unwrap().unwrap();
    assert_eq!(
        stale.bytes(),
        6 + reader.dir.join("baseline.json").metadata().unwrap().len()
    );
    let resumed = binding.start_tracking(None).unwrap();
    assert!(stale.apply().is_err());
    resumed.stop_tracking().unwrap();
    assert!(stale.apply().is_err());
    reader.cleanup_plan().unwrap().unwrap().apply().unwrap();
    assert!(reader.cleanup_plan().unwrap().is_none());
    assert!(reader.text(&sha256_hex(b"unique")).is_err());
    assert_eq!(reader.text(&sha256_hex(b"archive")).unwrap(), "archive");
    assert_eq!(second.text(&sha256_hex(b"shared")).unwrap(), "shared");
    assert_eq!(fs::read_to_string(&path).unwrap(), "shared");
    assert_eq!(fs::read_to_string(root.join("new.md")).unwrap(), "unique");
}

#[test]
fn tracked_objects_cannot_overrun_the_shared_text_budget() {
    let (_tmp, binding) = fixture();
    fs::write(binding.workspace().join("one.md"), "four").unwrap();
    let active = binding.start_tracking(None).unwrap();
    let _lock = active.lock().unwrap();
    assert_eq!(
        active.reserve_object(1, 4).unwrap_err().kind(),
        ErrorKind::StorageFull
    );
    assert_eq!(active.put("four").unwrap(), sha256_hex(b"four"));
    active.reserve_object(1, 5).unwrap();
}

#[test]
fn tracking_rechecks_the_estimate_before_copying() {
    let (_tmp, store) = fixture();
    let request = TrackingRequest::new(store.workspace()).unwrap();
    let shown = request.estimate().unwrap();
    fs::write(store.workspace().join("late.md"), "not in estimate").unwrap();
    assert!(
        request
            .with_estimate(shown)
            .confirm(Some(&store.root), None)
            .is_err()
    );
    assert!(!store.tracking());
    assert_eq!(fs::read_dir(store.root.join("objects")).unwrap().count(), 0);
}

#[test]
fn scan_refunds_duplicates_and_refuses_an_oversized_watcher_batch() {
    let (_tmp, binding) = fixture();
    let root = binding.workspace();
    for i in 0..64 {
        fs::write(root.join(format!("{i}.md")), "same").unwrap();
    }
    let active = binding.start_tracking(None).unwrap();
    let meter = || fs::read_to_string(binding.root.join("object-bytes.json")).unwrap();
    let before = meter();
    assert!(before.contains("\"bytes\":4}"));
    let small = root.join("also.md");
    let big = root.join("huge.md");
    fs::write(&small, "should not be copied").unwrap();
    fs::File::create(&big).unwrap().set_len(256 << 20).unwrap();
    assert_eq!(
        active
            .reconcile_paths(None, Some(&[small, big]))
            .unwrap_err()
            .kind(),
        ErrorKind::FileTooLarge
    );
    assert_eq!(meter(), before);
    assert!(active.text(&sha256_hex(b"should not be copied")).is_err());
}

#[test]
fn first_download_seeds_the_missing_text_without_reporting_an_addition() {
    let (_tmp, binding) = fixture();
    let file = binding.workspace().join("cloud.md");
    fs::write(&file, "downloaded").unwrap();
    let active = binding.start_tracking(None).unwrap();
    let mut state = active.baseline().unwrap().unwrap();
    for tree in [&mut state.accepted, &mut state.observed] {
        let mut stub = scan::FileState::draft(String::new(), 0);
        stub.hash = None;
        stub.placeholder = true;
        tree.insert("cloud.md".to_owned(), stub);
    }
    active.publish_baseline(&state).unwrap();
    assert!(active.reconcile(None).unwrap().changes.is_empty());
    fs::write(&file, "external").unwrap();
    let changes = active.reconcile(None).unwrap().changes;
    assert_eq!(changes[0].kind, ChangeKind::Modified);
    assert_eq!(changes[0].before, Some(sha256_hex(b"downloaded")));
}
