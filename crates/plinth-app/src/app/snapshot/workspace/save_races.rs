//! 保存意图必须与用户确认时的目标一致。使用真实文件，主动控制外部操作顺序。

use super::*;
use std::fs;

fn edited_note(name: &str) -> (App, PathBuf) {
    let dir = plinth_config::files::canonicalize(sample_folder(name)).unwrap();
    let note = dir.join("note.md");
    fs::write(&note, "base\n").unwrap();
    let mut app = app_with(&note, false);
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
    app.run(Command::Insert("local ".into()));
    (app, note)
}

#[test]
fn save_all_skips_a_moved_note_but_saves_the_other_tab() {
    let (mut app, note) = edited_note("batch-missing");
    let moved = note.with_file_name("moved.md");
    let other = note.with_file_name("other.md");
    fs::write(&other, "other\n").unwrap();
    let id = app.editor.active().unwrap().id;
    app.open_path(&other);
    app.run(Command::Insert("ok ".into()));
    fs::rename(&note, &moved).unwrap();
    app.save_all();
    app.wait_for_saves();

    assert_eq!(fs::read_to_string(&other).unwrap(), "ok other\n");
    assert_eq!(fs::read_to_string(&moved).unwrap(), "base\n");
    assert!(!note.exists());
    let doc = app.editor.document(id).unwrap();
    assert!(doc.is_dirty() && doc.is_deleted_on_disk());
    assert_eq!(doc.text_range(0, usize::MAX).unwrap(), "local base\n");
    assert_eq!(app.notice.kind, NoticeKind::Warning);
}

#[test]
fn a_confirmed_overwrite_does_not_authorize_recreation_after_removal() {
    let (mut app, note) = edited_note("confirmed-removed");
    fs::write(&note, "external\n").unwrap();
    app.save_active();
    assert!(app.active_conflict().is_some());
    app.resolve_conflict(ConflictAction::KeepMine);
    assert!(app.active_conflict().is_none());
    fs::remove_file(&note).unwrap();
    app.save_active();
    assert!(!note.exists());
    assert!(app.editor.active().unwrap().is_dirty());
    assert!(app.active_deleted().is_some());
    app.resolve_deleted(DeletedAction::Recreate);
    assert_eq!(fs::read_to_string(&note).unwrap(), "local base\n");
    assert!(!app.editor.active().unwrap().is_dirty());
}

#[test]
fn recreate_requires_an_empty_path_even_if_the_same_file_returned() {
    let (mut app, note) = edited_note("recreate-returned");
    let moved = note.with_file_name("moved.md");
    fs::rename(&note, &moved).unwrap();
    let id = app.editor.active().unwrap().id;
    assert_eq!(
        app.editor
            .document_mut(id)
            .unwrap()
            .sync_with_disk()
            .unwrap(),
        plinth_editor::DiskChange::Deleted
    );
    fs::rename(&moved, &note).unwrap();
    app.resolve_deleted(DeletedAction::Recreate);
    app.wait_for_saves();
    assert_eq!(fs::read_to_string(&note).unwrap(), "base\n");
    assert!(app.editor.active().unwrap().is_dirty());
}

#[test]
fn an_overwrite_prompt_cannot_be_reused_after_another_comparison_or_edit() {
    for edit_local in [true, false] {
        let (mut app, note) = edited_note("stale-overwrite");
        fs::write(&note, "external\n").unwrap();
        let id = app.editor.active().unwrap().id;
        assert!(app.confirm_overwrite(id));
        let answer = UserEvent::Disk(crate::app::DiskEvent::Overwrite(
            app.editor.active().unwrap().save_confirmation().into(),
            OverwriteChoice::Overwrite,
        ));
        if edit_local {
            app.run(Command::Insert("new ".into()));
        } else {
            fs::write(&note, "another\n").unwrap();
            app.editor
                .document_mut(id)
                .unwrap()
                .compare_disk_text()
                .unwrap();
        }
        let external = fs::read(&note).unwrap();
        app.handle_event(answer);
        app.wait_for_saves();
        assert_eq!(fs::read(&note).unwrap(), external);
        assert!(app.editor.active().unwrap().is_dirty());
        assert!(app.active_conflict().is_some());
    }
}

#[test]
fn a_recreate_confirmation_expires_on_further_edits_or_moves() {
    let (mut app, note) = edited_note("stale-recreate");
    fs::remove_file(&note).unwrap();
    app.save_active();
    let doc = app.editor.active().unwrap();
    let id = doc.id;
    let confirmation = doc.save_confirmation();
    assert!(doc.is_deleted_on_disk());
    app.run(Command::Insert("again ".into()));
    app.handle_event(UserEvent::Disk(crate::app::DiskEvent::RecreateDeleted(
        confirmation.into(),
    )));
    assert!(!note.exists());
    let next = note.with_file_name("moved.md");
    let doc = app.editor.document_mut(id).unwrap();
    let confirmation = doc.save_confirmation();
    doc.moved_to(next.clone());
    doc.set_disk_deleted(true);
    app.handle_event(UserEvent::Disk(crate::app::DiskEvent::RecreateDeleted(
        confirmation.into(),
    )));
    assert!(!next.exists() && !note.exists());
    assert!(app.editor.active().unwrap().is_dirty());
}

#[test]
fn a_queued_ordinary_save_cannot_recreate_a_deleted_parent_directory() {
    let (mut app, note) = edited_note("queue-removed");
    let id = app.editor.active().unwrap().id;
    let parent = note.parent().unwrap();
    let moved = parent.join("nested");
    fs::create_dir(&moved).unwrap();
    let nested = moved.join("note.md");
    fs::rename(&note, &nested).unwrap();
    app.editor
        .document_mut(id)
        .unwrap()
        .moved_to(nested.clone());
    fs::rename(&nested, &note).unwrap();
    fs::remove_dir(&moved).unwrap();
    app.save_by_id(id);
    app.wait_for_saves();
    assert!(!moved.exists());
    assert_eq!(fs::read_to_string(&note).unwrap(), "base\n");
    assert!(app.editor.active().unwrap().is_dirty());
}

fn reopen_answer(doc: &plinth_editor::Document) -> UserEvent {
    let encoding = plinth_editor::encoding::CHOICES
        .iter()
        .find(|(_, label)| label.contains("GBK"))
        .unwrap()
        .0;
    UserEvent::Disk(crate::app::DiskEvent::ReopenEncoding(
        doc.save_confirmation().into(),
        encoding,
    ))
}

#[test]
fn an_encoding_reopen_confirmation_expires_on_further_edits() {
    let (mut app, note) = edited_note("stale-encoding-edit");
    let confirmed = reopen_answer(app.editor.active().unwrap());
    app.run(Command::Insert("later ".into()));
    let expected = "local later base\n";
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .text_range(0, usize::MAX)
            .unwrap(),
        expected
    );
    app.handle_event(confirmed);
    let doc = app.editor.active().unwrap();
    assert_eq!(fs::read(&note).unwrap(), b"base\n");
    assert_eq!(doc.text_range(0, usize::MAX).unwrap(), expected);
    assert!(doc.is_dirty());
    assert_eq!(app.notice.kind, NoticeKind::Warning);
    assert_eq!(
        app.notice.text.as_deref(),
        Some(plinth_i18n::t!("workspace-reopen-changed"))
    );
}

#[test]
fn an_encoding_reopen_confirmation_cannot_follow_a_move() {
    let (mut app, note) = edited_note("stale-encoding-move");
    let confirmed = reopen_answer(app.editor.active().unwrap());
    let next = note.with_file_name("moved.md");
    fs::rename(&note, &next).unwrap();
    app.editor.active_mut().unwrap().moved_to(next.clone());
    app.handle_event(confirmed);
    let doc = app.editor.active().unwrap();
    assert!(!note.exists());
    assert_eq!(fs::read(&next).unwrap(), b"base\n");
    assert_eq!(doc.text_range(0, usize::MAX).unwrap(), "local base\n");
    assert!(doc.is_dirty());
    assert_eq!(app.notice.kind, NoticeKind::Warning);
    assert_eq!(
        app.notice.text.as_deref(),
        Some(plinth_i18n::t!("workspace-reopen-changed"))
    );
}

#[test]
fn an_encoding_reopen_confirmation_accepts_the_reviewed_draft() {
    let (mut app, note) = edited_note("approved-encoding");
    let confirmed = reopen_answer(app.editor.active().unwrap());
    app.handle_event(confirmed);
    let doc = app.editor.active().unwrap();
    assert_eq!(fs::read(&note).unwrap(), b"base\n");
    assert_eq!(doc.text_range(0, usize::MAX).unwrap(), "base\n");
    assert!(!doc.is_dirty());
}
