use super::*;
use crate::keymap::Action;

#[test]
fn local_version_history_records_on_save_and_restores_with_undo() {
    let dir = plinth_config::files::canonicalize(search_folder("local-history-e2e")).unwrap();
    let history_root = dir.join(".history-store");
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
    let snapshots = crate::app::workspace::local_history::list_snapshots;
    assert_eq!(snapshots(&history_root, &renamed).len(), 2);
    assert!(snapshots(&history_root, &file).is_empty());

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
    assert!(!metadata.join(".gitignore").exists());
    assert_eq!(app.notice.kind, NoticeKind::Warning);
    assert_eq!(
        app.notice.text.as_deref(),
        Some(plinth_i18n::t!("workspace-legacy-history-incomplete"))
    );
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

    // Single Undo brings back the second revision cleanly.
    assert!(app.run_action(Action::Undo));
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string(),
        "second saved revision\nupdated"
    );

    std::fs::write(&file, "unrelated").unwrap();
    app.open_path(&file);
    assert!(app.run_action(Action::LocalHistory));
    assert!(app.overlays.picker.hits.is_empty());

    app.close_picker();
    let id = app.editor.active().unwrap().id;
    app.run_source_edit(Command::Paste("unsaved".into()));
    assert!(!app.save_document(id, Some(dir.clone())));
    assert!(snapshots(&history_root, &file).is_empty());

    // A broken snapshot store must not turn a successful file move into silent history loss.
    let offline = dir.join(".offline");
    std::fs::rename(&history_root, &offline).unwrap();
    std::fs::write(&history_root, "not a directory").unwrap();
    app.notice.text = None;
    app.submit_rename(&renamed, "final.md");
    assert!(dir.join("final.md").is_file());
    assert!(app.notice.text.is_some());
    assert_eq!(snapshots(&offline, &renamed).len(), 2);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn legacy_history_rechecks_the_object_at_restore_time() {
    use std::fs;
    let root = empty_folder("legacy-history-restore");
    let note = root.join("note.md");
    fs::write(&note, "current").unwrap();
    let layout = plinth_config::WorkspaceLayout::new(&root);
    let hash = plinth_config::sha256_hex(b"previous");
    let blob = layout
        .history_objects_dir()
        .join(&hash[..2])
        .join(format!("{}.txt", &hash[2..]));
    fs::create_dir_all(blob.parent().unwrap()).unwrap();
    fs::write(&blob, "previous").unwrap();
    fs::create_dir_all(layout.history_events_dir()).unwrap();
    fs::write(
        layout.history_events_dir().join("device.jsonl"),
        format!(
            r#"{{"v":1,"id":"1","ts":1,"at":"date","device":"d","file":"note.md","op":"edit","afterBlob":"{hash}"}}"#
        ),
    )
    .unwrap();

    let mut app = app_with(&note, false);
    assert!(app.run_action(Action::LocalHistory));
    assert_eq!(app.overlays.picker.hits.len(), 1);
    fs::write(&blob, "replaced").unwrap();
    app.picker_accept();
    assert!(app.overlays.picker.open);
    assert_eq!(app.notice.kind, NoticeKind::Warning);
    assert_eq!(
        app.notice.text.as_deref(),
        Some(plinth_i18n::t!("workspace-local-history-read-failed"))
    );
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .text_range(0, usize::MAX)
            .unwrap(),
        "current"
    );
    assert_eq!(fs::read_to_string(&note).unwrap(), "current");
    assert_eq!(fs::read_to_string(&blob).unwrap(), "replaced");
}
