use super::*;
use crate::keymap::Action;

#[test]
fn local_version_history_records_on_save_and_restores_with_undo() {
    let parent = plinth_config::files::canonicalize(search_folder("local-history-e2e")).unwrap();
    let dir = parent.join("notes");
    std::fs::create_dir(&dir).unwrap();
    let history_root = parent.join("history");
    let file = dir.join("draft.md");
    std::fs::write(&file, "first saved revision\nline 2\n").unwrap();

    let metadata = dir.join(".plinth");
    let old = r#"{"attribution":{"enabled":true,"showHighlights":true},"markdown":{"imageFolder":"assets"}}"#;
    for folder in ["history/events", "cache/baselines", "attribution"] {
        let path = metadata.join(folder);
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("legacy.jsonl"), "invalid").unwrap();
    }
    std::fs::write(metadata.join("config.json"), old).unwrap();
    let mut app = blank_app(false);
    app.history.local_history_root = Some(history_root.clone());

    // Untitled active document cannot open local history yet.
    app.new_file();
    assert!(!app.desktop_menu_state(Action::LocalHistory).enabled);
    assert!(app.run_action(Action::LocalHistory));
    assert!(!app.overlays.picker.open);

    // Open saved file and record two distinct saved revisions.
    app.open_path(&dir);
    app.enable_review_for_test(&dir);
    app.open_path(&file);
    assert!(app.desktop_menu_state(Action::LocalHistory).enabled);
    app.config.status_bar = Some(false);
    assert!(app.run_action(Action::Save));

    let doc = app.editor.active_mut().unwrap();
    let end = doc.text().end_pos();
    doc.selection = plinth_core::Selection::new(0, end);
    app.run_source_edit(Command::Paste("second saved revision\nupdated".to_string()));
    assert!(app.run_action(Action::Save));

    // Renaming must retain both revisions, even with status feedback hidden.
    assert!(app.run_action(Action::Save));
    app.submit_rename(&file, "Draft.md");
    app.submit_rename(&dir.join("Draft.md"), "renamed.md");
    let renamed = dir.join("renamed.md");
    assert!(renamed.is_file());
    let snapshots = |root: &std::path::Path, file: &std::path::Path| {
        plinth_config::review::ReviewStore::open_at(root, &dir)
            .unwrap()
            .revisions(file)
            .unwrap()
    };
    assert_eq!(snapshots(&history_root, &renamed).len(), 2);
    assert!(snapshots(&history_root, &file).is_empty());

    // Include a dirty draft that never reached the disk in the protection archive.
    let doc = app.editor.active_mut().unwrap();
    let end = doc.text().end_pos();
    doc.selection = plinth_core::Selection::new(end, end);
    app.run_source_edit(Command::Paste(" unsaved".to_owned()));

    // Open Local History picker and inspect entries (newest first).
    assert!(app.run_action(Action::LocalHistory));
    assert!(app.overlays.picker.open);
    assert!(app.overlays.picker.is_local_history());
    assert_eq!(app.overlays.picker.hits.len(), 2);
    paint(&mut app);

    assert_eq!(app.panels.project_image_folder.as_deref(), Some("assets"));
    assert_eq!(
        std::fs::read_to_string(metadata.join("config.json")).unwrap(),
        old
    );
    assert!(metadata.join(".gitignore").is_file());
    for folder in ["history/events", "cache/baselines", "attribution"] {
        let path = metadata.join(folder);
        assert_eq!(std::fs::read_dir(&path).unwrap().count(), 1);
        assert_eq!(
            std::fs::read_to_string(path.join("legacy.jsonl")).unwrap(),
            "invalid"
        );
    }

    // Select older revision (index 1, newest is 0) and restore.
    app.overlays.picker.selected = 1;
    app.picker_accept();
    assert!(!app.overlays.picker.open);
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string(),
        "first saved revision\nline 2\n"
    );

    let protected = snapshots(&history_root, &renamed);
    assert_eq!(protected.len(), 3);
    let protection = protected
        .iter()
        .find(|r| r.kind == plinth_config::review::RevisionKind::BeforeRestore)
        .unwrap();
    let store = plinth_config::review::ReviewStore::open_at(&history_root, &dir).unwrap();
    assert_eq!(
        store.text(&protection.hash).unwrap(),
        "second saved revision\nupdated unsaved"
    );
    assert_eq!(
        std::fs::read_to_string(&renamed).unwrap(),
        "second saved revision\nupdated"
    );
    // Single Undo brings back the unsaved draft cleanly.
    assert!(app.run_action(Action::Undo));
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string(),
        "second saved revision\nupdated unsaved"
    );

    std::fs::write(&file, "unrelated").unwrap();
    app.config.save_on_switch = Some(true);
    app.open_path(&file);
    assert!(app.run_action(Action::LocalHistory));
    assert!(app.overlays.picker.hits.is_empty());

    app.close_picker();
    let id = app.editor.active().unwrap().id;
    app.run_source_edit(Command::Paste("unsaved".into()));
    assert!(!app.save_document(id, Some(dir.clone())));
    assert!(snapshots(&history_root, &file).is_empty());

    // A broken snapshot store must not turn a successful file move into silent history loss.
    // Switching files auto-saved the draft brought back by Undo. The protection
    // archive is still a separate revision even when its object is shared.
    let before_failure = snapshots(&history_root, &renamed);
    assert_eq!(before_failure.len(), 4);
    assert!(before_failure.iter().any(|entry| {
        entry.kind == plinth_config::review::RevisionKind::Save && entry.hash == protection.hash
    }));
    let offline = parent.join(".offline");
    std::fs::rename(&history_root, &offline).unwrap();
    std::fs::write(&history_root, "not a directory").unwrap();
    app.notice.text = None;
    app.submit_rename(&renamed, "final.md");
    assert!(dir.join("final.md").is_file());
    assert!(app.notice.text.is_some());
    assert_eq!(snapshots(&offline, &renamed), before_failure);

    let _ = std::fs::remove_dir_all(&parent);
}

#[test]
fn mixed_authorship_survives_editor_save_and_offline_changes() {
    use plinth_config::review::{ChangeKind, ReviewStore};
    use plinth_editor::git::revisions::{FileDiff, reconcile};
    for git in [false, true] {
        let parent = plinth_config::files::canonicalize(search_folder(if git {
            "review-git"
        } else {
            "review-local"
        }))
        .unwrap();
        let ws = parent.join("notes");
        std::fs::create_dir(&ws).unwrap();
        if git {
            std::fs::create_dir(ws.join(".git")).unwrap();
            std::fs::write(ws.join(".git/HEAD"), "ref: refs/heads/first\n").unwrap();
        }
        let file = ws.join("draft.md");
        std::fs::write(&file, "title\nbody\n").unwrap();
        std::fs::write(ws.join("remove.md"), "delete").unwrap();
        std::fs::write(ws.join("move.md"), "move").unwrap();
        let data = parent.join("private");
        let store = ReviewStore::open_at(&data, &ws).unwrap();
        reconcile(&store).unwrap();
        std::fs::write(&file, "AI title\nbody\n").unwrap();
        {
            let mut app = blank_app(false);
            app.history.local_history_root = Some(data.clone());
            app.open_path(&ws);
            app.enable_review_for_test(&ws);
            app.open_path(&file);
            let doc = app.editor.active_mut().unwrap();
            let end = doc.text().end_pos();
            doc.selection = plinth_core::Selection::new(end, end);
            app.run_source_edit(Command::Paste("human\n".into()));
            assert!(app.run_action(Action::Save));
            paint(&mut app);
        }
        std::fs::rename(ws.join("move.md"), ws.join("moved.md")).unwrap();
        std::fs::remove_file(ws.join("remove.md")).unwrap();
        std::fs::write(ws.join("new.md"), "added").unwrap();
        if git {
            std::fs::write(ws.join(".git/HEAD"), "ref: refs/heads/second\n").unwrap();
        }
        let reopened = ReviewStore::open_at(&data, &ws).unwrap();
        let report = reconcile(&reopened).unwrap();
        assert_eq!(report.head_changed, git);
        assert_eq!(report.changes.len(), 4);
        assert!(matches!(report.changes[1].kind, ChangeKind::Renamed { .. }));
        let diff = FileDiff::external(&reopened, &report.changes[0]).unwrap();
        assert_eq!(diff.before.as_deref(), Some("title\nbody\nhuman\n"));
        assert_eq!(diff.after.as_deref(), Some("AI title\nbody\nhuman\n"));
        assert_eq!(diff.hunks.len(), 1);
        assert!(!ws.join(".plinth").exists());
        let _ = std::fs::remove_dir_all(parent);
    }
}

#[test]
fn ordinary_and_streamed_utf8_saves_preserve_disk_bytes_without_false_reviews() {
    use plinth_config::review::{ReviewStore, RevisionKind};
    let parent = plinth_config::files::canonicalize(search_folder("review-streamed")).unwrap();
    let ws = parent.join("notes");
    std::fs::create_dir(&ws).unwrap();
    let file = ws.join("bom.txt");
    let large = ws.join("streamed.txt");
    std::fs::write(&file, "\u{feff}body\n").unwrap();
    let line = "0123456789abcdef\n";
    std::fs::write(
        &large,
        line.repeat(plinth_editor::LARGE_FILE as usize / line.len() + 1),
    )
    .unwrap();
    let data = parent.join("private");
    let store = ReviewStore::open_at(&data, &ws).unwrap();
    store.reconcile(None).unwrap();

    let mut app = blank_app(false);
    app.history.local_history_root = Some(data);
    app.open_path(&ws);
    app.enable_review_for_test(&ws);
    for (path, streamed) in [(&file, false), (&large, true)] {
        app.open_path(path);
        let doc = app.editor.active().unwrap();
        let id = doc.id;
        assert_eq!(doc.path.as_ref(), Some(path));
        assert_eq!(doc.is_large(), streamed);
        for mode in [
            crate::app::workspace::SaveMode::Background,
            crate::app::workspace::SaveMode::Sync,
        ] {
            app.run_source_edit(Command::Paste("written ".into()));
            assert!(app.write_document_with(id, None, false, mode));
            assert!(store.reconcile(None).unwrap().changes.is_empty());
        }
        let saves: Vec<_> = store
            .revisions(path)
            .unwrap()
            .into_iter()
            .filter(|rev| rev.kind == RevisionKind::Save)
            .collect();
        assert_eq!(saves.len(), 2);
        assert_eq!(
            saves[0].hash,
            plinth_config::sha256_hex(&std::fs::read(path).unwrap())
        );
    }
    let _ = std::fs::remove_dir_all(parent);
}

#[test]
fn internal_note_creation_save_and_trash_are_not_external_edits() {
    use plinth_config::review::ReviewStore;
    let parent = plinth_config::files::canonicalize(search_folder("local-note-lifecycle")).unwrap();
    let ws = parent.join("notes");
    std::fs::create_dir(&ws).unwrap();
    let data = parent.join("private");
    let store = ReviewStore::open_at(&data, &ws).unwrap();
    store.reconcile(None).unwrap();
    let mut app = blank_app(false);
    app.history.local_history_root = Some(data);
    app.open_path(&ws);
    app.enable_review_for_test(&ws);
    assert!(app.create_note_in_dir(ws.clone(), true));
    let path = app.editor.active().unwrap().path.clone().unwrap();
    assert!(store.reconcile(None).unwrap().changes.is_empty());
    app.run_source_edit(Command::Paste("authored".into()));
    assert!(app.run_action(Action::Save));
    assert!(store.reconcile(None).unwrap().changes.is_empty());
    assert_eq!(store.revisions(&path).unwrap().len(), 1);
    app.config.confirm_delete = Some(false);
    app.config.trash_destination = Some(plinth_config::TrashDestination::WorkspaceTrash);
    app.ask_delete(&path);
    assert!(ws.join(".trash").join(path.file_name().unwrap()).is_file());
    assert!(!path.exists());
    assert!(store.reconcile(None).unwrap().changes.is_empty());
    let _ = std::fs::remove_dir_all(parent);
}

#[test]
fn restoring_streamed_content_archives_the_dirty_draft_and_undoes_in_one_step() {
    use plinth_config::review::{ReviewStore, RevisionKind};
    let parent = plinth_config::files::canonicalize(search_folder("large-restore")).unwrap();
    let ws = parent.join("notes");
    std::fs::create_dir(&ws).unwrap();
    let data = parent.join("private");
    let store = ReviewStore::open_at(&data, &ws).unwrap();
    let path = ws.join("streamed.txt");
    // Larger than the normal interactive edit limit. The combined transaction
    // also exceeds the undo budget, which must preserve its newest operation.
    let line = format!("{}\n", "x".repeat(1023));
    let body = line.repeat(33 * 1024);
    std::fs::write(&path, &body).unwrap();
    store.saved(&path, None, &body).unwrap();
    store.reconcile(None).unwrap();
    let mut app = blank_app(false);
    app.history.local_history_root = Some(data);
    app.open_path(&ws);
    app.enable_review_for_test(&ws);
    app.open_path(&path);
    assert!(app.editor.active().unwrap().is_large());
    app.run_source_edit(Command::Paste("draft\n".into()));
    assert!(app.run_action(Action::LocalHistory));
    assert_eq!(app.overlays.picker.hits.len(), 1);
    app.picker_accept();
    assert!(!app.overlays.picker.open);
    let digest = |app: &App| {
        let plinth_editor::Content::Large(large) = app.editor.active().unwrap().text() else {
            panic!()
        };
        let mut bytes = Vec::new();
        large.write_to(&mut bytes).unwrap();
        plinth_config::sha256_hex(&bytes)
    };
    assert_eq!(digest(&app), plinth_config::sha256_hex(body.as_bytes()));
    let protection = store
        .revisions(&path)
        .unwrap()
        .into_iter()
        .find(|r| r.kind == RevisionKind::BeforeRestore)
        .unwrap();
    assert_eq!(
        protection.hash,
        plinth_config::sha256_hex(format!("draft\n{body}").as_bytes())
    );
    assert!(app.run_action(Action::Undo));
    assert_eq!(digest(&app), protection.hash);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), body);
    let _ = std::fs::remove_dir_all(parent);
}

#[test]
fn history_picker_missing_object_never_substitutes_the_live_file() {
    use plinth_config::review::ReviewStore;
    use std::fs;

    let tmp = tempfile::tempdir().unwrap();
    let parent = plinth_config::files::canonicalize(tmp.path()).unwrap();
    let root = parent.join("notes");
    let history = parent.join("history");
    fs::create_dir(&root).unwrap();
    let path = root.join("note.md");
    fs::write(&path, "Current\n").unwrap();
    let store = ReviewStore::open_at(&history, &root).unwrap();
    store.before_edit(&path, "Previous\n").unwrap();

    let mut app = blank_app(false);
    app.history.local_history_root = Some(history.clone());
    app.open_path(&root);
    app.open_path(&path);
    app.run_source_edit(Command::Paste("Unsaved ".into()));
    assert!(app.run_action(Action::LocalHistory));
    assert_eq!(app.overlays.picker.history_entries()[0].preview, "Previous");
    let hash = plinth_config::sha256_hex(b"Previous\n");
    let object = history.join("objects").join(&hash[..2]).join(&hash[2..]);
    fs::rename(object, history.join("offline")).unwrap();
    app.notice.text = None;
    app.picker_accept();
    assert!(app.overlays.picker.open);
    assert_eq!(
        app.notice.text.as_deref(),
        Some(plinth_i18n::t!("history-unavailable"))
    );
    let doc = app.editor.active().unwrap();
    assert!(doc.is_dirty());
    assert_eq!(doc.text().rope().unwrap().to_string(), "Unsaved Current\n");
    assert_eq!(fs::read(&path).unwrap(), b"Current\n");
    assert!(store.archives("").unwrap().is_empty());
}

#[test]
fn default_saves_and_local_history_never_create_a_review_store() {
    use crate::app::workspace::local_history::list_snapshots;
    use std::fs;

    let tmp = tempfile::tempdir().unwrap();
    let parent = plinth_config::files::canonicalize(tmp.path()).unwrap();
    let root = parent.join("notes");
    let history = parent.join("history");
    fs::create_dir(&root).unwrap();
    let path = root.join("report.md");
    fs::write(&path, "First\n").unwrap();
    let mut app = blank_app(false);
    app.history.local_history_root = Some(history.clone());
    app.open_path(&root);
    app.open_path(&path);
    assert!(app.run_action(Action::LocalHistory));
    assert!(app.overlays.picker.hits.is_empty());
    app.close_picker();
    app.close_tab(app.editor.active.unwrap());
    app.wait_for_saves();
    assert!(!history.exists());
    app.open_path(&path);
    assert!(app.run_action(Action::Save));
    app.run_source_edit(Command::Paste("Second ".into()));
    assert!(app.run_action(Action::Save));
    app.wait_for_saves();
    assert_eq!(list_snapshots(&history, &path).len(), 2);
    app.run_source_edit(Command::Paste("Draft ".into()));
    let before = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string();
    assert!(app.run_action(Action::LocalHistory));
    assert_eq!(app.overlays.picker.hits.len(), 2);
    app.overlays.picker.selected = 1;
    app.history.local_history_root = Some(path.clone());
    app.picker_accept();
    assert!(app.overlays.picker.open);
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string(),
        before
    );
    app.history.local_history_root = Some(history.clone());
    app.picker_accept();
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string(),
        "First\n"
    );
    assert_eq!(fs::read(&path).unwrap(), b"Second First\n");
    let protection = list_snapshots(&history, &path);
    assert_eq!(fs::read_to_string(&protection[0].path).unwrap(), before);
    assert!(app.run_action(Action::Undo));
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string(),
        before
    );
    assert!(!history.join("objects").exists());
    assert!(!history.join("workspaces").exists());
}

#[test]
fn disabled_review_does_not_fall_back_to_an_existing_parent_baseline() {
    use crate::app::workspace::local_history::list_snapshots;
    use plinth_config::review::ReviewStore;
    use std::fs;

    let tmp = tempfile::tempdir().unwrap();
    let parent = plinth_config::files::canonicalize(tmp.path()).unwrap();
    let root = parent.join("notes");
    let history = parent.join("history");
    fs::create_dir_all(root.join("nested")).unwrap();
    let path = root.join("nested/report.md");
    fs::write(&path, "Original\n").unwrap();
    let store = ReviewStore::open_at(&history, &root).unwrap();
    store.reconcile(None).unwrap();
    store.before_edit(&path, "Earlier\n").unwrap();
    let meta = fs::read_dir(history.join("workspaces"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let baseline = fs::read(meta.join("baseline.json")).unwrap();
    let revisions = store.revisions(&path).unwrap();
    let mut app = blank_app(false);
    app.history.local_history_root = Some(history.clone());
    app.open_path(&path);
    app.run_source_edit(Command::Paste("More ".into()));
    assert!(app.run_action(Action::Save));
    app.wait_for_saves();
    assert!(app.run_action(Action::LocalHistory));
    let entries = app.overlays.picker.history_entries();
    assert!(entries.iter().any(|e| e.preview == "Earlier"));
    assert!(entries.iter().any(|e| e.preview == "More Original"));
    app.close_picker();
    app.close_tab(app.editor.active.unwrap());
    app.wait_for_saves();
    assert_eq!(fs::read(meta.join("baseline.json")).unwrap(), baseline);
    assert_eq!(fs::read_dir(history.join("workspaces")).unwrap().count(), 1);
    assert_eq!(list_snapshots(&history, &path).len(), 1);
    assert_eq!(store.revisions(&path).unwrap(), revisions);
}
