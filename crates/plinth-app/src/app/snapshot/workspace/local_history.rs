use super::*;
use crate::keymap::Action;

#[test]
fn local_version_history_records_on_save_and_restores_with_undo() {
    let dir = search_folder("local-history-e2e");
    let history_root = dir.join(".history-store");
    let file = dir.join("draft.md");
    std::fs::write(&file, "first saved revision\nline 2\n").unwrap();

    let mut app = blank_app(false);
    app.history.local_history_root = Some(history_root.clone());

    // Untitled active document cannot open local history yet.
    app.new_file();
    assert!(!app.desktop_menu_state(Action::LocalHistory).enabled);
    assert!(app.run_action(Action::LocalHistory));
    assert!(!app.overlays.picker.open);

    // Open saved file and record two distinct saved revisions.
    app.open_path(&file);
    assert!(app.desktop_menu_state(Action::LocalHistory).enabled);
    let doc_id = app.editor.active().unwrap().id;
    assert_eq!(doc_id, app.editor.active().unwrap().id);
    assert!(app.run_action(Action::Save));

    // Wait >= 2 ms or rely on dedup+bump to store second revision cleanly.
    std::thread::sleep(std::time::Duration::from_millis(5));
    let doc = app.editor.active_mut().unwrap();
    let end = doc.text().end_pos();
    doc.selection = plinth_core::Selection::new(0, end);
    app.run_source_edit(Command::Paste("second saved revision\nupdated".to_string()));
    assert!(app.run_action(Action::Save));

    // Open Local History picker and inspect entries (newest first).
    assert!(app.run_action(Action::LocalHistory));
    assert!(app.overlays.picker.open);
    assert!(app.overlays.picker.local_history);
    assert_eq!(app.overlays.picker.hits.len(), 2);
    paint(&mut app);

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

    let _ = std::fs::remove_dir_all(&dir);
}
