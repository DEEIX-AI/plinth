//! 通知丢失、替换中间态和冲突副本。检查标签里的正文以及两个路径的实际字节。
use super::*;
use plinth_editor::{Changes, Command};
use std::fs;

mod comparison;

fn open_note(tag: &str) -> (App, PathBuf) {
    let dir = plinth_config::files::canonicalize(sample_folder(tag)).unwrap();
    let note = dir.join("note.md");
    fs::write(&note, "base").unwrap();
    let mut app = app_with(&note, false);
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
    app.config.sync_conflict_policy = Some(plinth_config::SyncConflictPolicy::AlwaysAsk);
    (app, note)
}

fn signal(app: &mut App, path: &Path) {
    app.apply_changes(Changes {
        paths: vec![path.to_owned()],
        rescan: false,
    });
}

fn same_stamp(path: &Path, text: &str) {
    let stamp = path.metadata().unwrap().modified().unwrap();
    fs::write(path, text).unwrap();
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(stamp)
        .unwrap();
}

fn text(app: &App) -> String {
    app.editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string()
}

fn conflict(app: &mut App, note: &Path) {
    app.config.sync_conflict_policy = Some(plinth_config::SyncConflictPolicy::AlwaysAsk);
    app.run(Command::Insert("mine ".into()));
    fs::write(note, "disk").unwrap();
    signal(app, note);
    assert!(app.active_conflict().is_some());
}

#[test]
fn directory_only_notification_observes_last_rewrite_and_protects_draft() {
    let (mut app, note) = open_note("io-parent-event");
    let dir = note.parent().unwrap();
    same_stamp(&note, "temp");
    same_stamp(&note, "last");
    signal(&mut app, dir);
    assert_eq!(text(&app), "last");
    app.run(Command::Insert("mine ".into()));
    same_stamp(&note, "next");
    signal(&mut app, dir);
    assert!(app.active_conflict().is_some());
    assert_eq!(text(&app), "mine last");
    assert_eq!(fs::read(&note).unwrap(), b"next");
}

#[test]
fn missed_background_rewrite_is_checked_when_switching_back() {
    let (mut app, note) = open_note("io-switch-back");
    let id = app.editor.active().unwrap().id;
    let other = note.with_file_name("other.md");
    fs::write(&other, "other").unwrap();
    app.open_path(&other);
    same_stamp(&note, "disk");
    app.check_disk();
    assert_eq!(text(&app), "other");
    app.activate_tab(app.editor.index_of(id).unwrap());
    assert_eq!(text(&app), "disk");
}

#[test]
fn opening_an_existing_background_tab_also_refreshes_its_bytes() {
    let (mut app, note) = open_note("io-reopen-background");
    let other = note.with_file_name("other.md");
    fs::write(&other, "other").unwrap();
    app.open_path(&other);
    same_stamp(&note, "disk");
    app.open_path(&note);
    assert_eq!(text(&app), "disk");
}

#[cfg(unix)]
#[test]
fn a_link_replacing_the_open_file_cannot_redirect_the_editor() {
    let (mut app, note) = open_note("io-replaced-link");
    let away = note.with_extension("away");
    let other = note.with_file_name("outside.md");
    fs::write(&other, "unrelated").unwrap();
    fs::rename(&note, &away).unwrap();
    std::os::unix::fs::symlink(&other, &note).unwrap();
    signal(&mut app, &note);
    assert_eq!(text(&app), "base");
    assert!(app.notice.action.is_some() && app.active_deleted().is_none());
    fs::remove_file(&note).unwrap();
    fs::rename(&away, &note).unwrap();
    app.run_notice_action();
    assert_eq!(text(&app), "base");
    assert_eq!(fs::read(&other).unwrap(), b"unrelated");
}

#[test]
fn a_superseded_reload_still_identifies_the_saved_copy() {
    use crate::app::workspace::watch::DiskBack;
    let (mut app, note) = open_note("io-reload-superseded");
    conflict(&mut app, &note);
    let doc = app.editor.active().unwrap();
    let id = doc.id;
    let copy = note.with_file_name("note.conflict-superseded.md");
    let receipt = doc.create_copy(&copy).unwrap();
    let read = doc.begin_take_disk_version().unwrap().read();
    let ticket = app.disk.rereads.reencodes.issue(id);
    app.disk.rereads.reencodes.issue(id);
    app.disk
        .rereads
        .results
        .0
        .send((id, ticket, DiskBack::Taken(read, Some(receipt), None)))
        .unwrap();
    app.poll_rereads();
    assert!(app.active_conflict().is_some());
    assert_eq!(text(&app), "mine base");
    assert_eq!(fs::read(&copy).unwrap(), b"mine base");
    assert!(
        app.notice
            .text
            .as_deref()
            .is_some_and(|s| s.contains("note.conflict-superseded.md"))
    );
    assert!(app.notice.action.is_some());
}

#[test]
fn disappearance_then_regular_replacement_clears_deleted_and_accepts_stable_empty() {
    let (mut app, note) = open_note("io-reappeared");
    let away = note.with_extension("away");
    fs::rename(&note, &away).unwrap();
    signal(&mut app, &note);
    assert!(app.active_deleted().is_some());
    assert_eq!(text(&app), "base");
    fs::rename(&away, &note).unwrap();
    signal(&mut app, note.parent().unwrap());
    assert!(app.active_deleted().is_none());
    fs::write(&away, "").unwrap();
    fs::rename(&away, &note).unwrap();
    signal(&mut app, &note);
    assert_eq!(text(&app), "");
    assert!(!app.editor.active().unwrap().is_dirty());
}

#[cfg(unix)]
#[test]
fn inaccessible_after_disappearance_has_retry_instead_of_recreate() {
    let (mut app, note) = open_note("io-retry-loop");
    app.run(Command::Insert("mine ".into()));
    fs::remove_file(&note).unwrap();
    signal(&mut app, &note);
    assert!(app.active_deleted().is_some());
    std::os::unix::fs::symlink(&note, &note).unwrap();
    signal(&mut app, &note);
    assert!(app.active_deleted().is_none());
    assert!(app.notice.text.as_deref().unwrap().contains("note.md"));
    assert!(app.notice.action.is_some());
    assert_eq!(text(&app), "mine base");
    fs::remove_file(&note).unwrap();
    fs::write(&note, "external").unwrap();
    app.run_notice_action();
    assert!(app.active_conflict().is_some());
    assert_eq!(text(&app), "mine base");
    assert_eq!(fs::read(&note).unwrap(), b"external");
}

#[test]
fn binary_reread_reports_failure_and_retries_without_losing_clean_text() {
    let (mut app, note) = open_note("io-retry-binary");
    fs::write(&note, [0, 1, 2]).unwrap();
    signal(&mut app, &note);
    assert_eq!(text(&app), "base");
    assert!(app.notice.action.is_some(), "read failure was ignored");
    assert!(app.notice.text.as_deref().unwrap().contains("note.md"));
    assert!(app.active_deleted().is_none());
    fs::write(&note, "back online").unwrap();
    app.run_notice_action();
    assert_eq!(text(&app), "back online");
}

#[test]
fn keep_both_honors_the_attached_owner_lock_and_links_the_verified_copy() {
    let (mut app, a, b) = attached_workspace("io-conflict-owner");
    let note = b.join("note.md");
    app.open_path(&note);
    conflict(&mut app, &note);
    let copies = || {
        fs::read_dir(&b)
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .filter(|p| {
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("note.conflict-")
            })
            .collect::<Vec<_>>()
    };
    let lock = plinth_config::WorkspaceLayout::new(&b)
        .try_acquire_lock()
        .unwrap()
        .unwrap();
    app.resolve_conflict(ConflictAction::KeepBoth);
    assert!(copies().is_empty());
    assert!(app.active_conflict().is_some());
    assert_eq!(text(&app), "mine p1needle\n");
    drop(lock);
    let _other = plinth_config::WorkspaceLayout::new(&a)
        .try_acquire_lock()
        .unwrap()
        .unwrap();
    app.resolve_conflict(ConflictAction::KeepBoth);
    assert_eq!(text(&app), "disk");
    assert_eq!(fs::read(&note).unwrap(), b"disk");
    let files = copies();
    assert_eq!(files.len(), 1);
    assert_eq!(fs::read(&files[0]).unwrap(), b"mine p1needle\n");
    assert!(
        app.notice
            .text
            .as_deref()
            .unwrap()
            .contains(&*files[0].to_string_lossy())
    );
    app.run_notice_action();
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&files[0]));
    assert_eq!(text(&app), "mine p1needle\n");
}

#[test]
fn keep_both_rechecks_disk_after_the_background_read() {
    let (mut app, note) = open_note("io-disk-changed-again");
    conflict(&mut app, &note);
    let doc = app.editor.active().unwrap();
    let id = doc.id;
    let copy = note.with_file_name("note.conflict-recheck.md");
    let receipt = doc.create_copy(&copy).unwrap();
    let read = doc.begin_take_disk_version().unwrap().read();
    same_stamp(&note, "next");
    app.finish_take_disk_version(id, read, Some(receipt));
    assert_eq!(text(&app), "mine base");
    assert!(app.active_conflict().is_some());
    assert_eq!(fs::read(&note).unwrap(), b"next");
    assert_eq!(fs::read(&copy).unwrap(), b"mine base");
    assert!(
        app.notice
            .text
            .as_deref()
            .unwrap()
            .contains("note.conflict-recheck.md")
    );
}

#[test]
fn keep_both_rechecks_copy_before_discarding_the_local_draft() {
    let (mut app, note) = open_note("io-copy-changed-again");
    conflict(&mut app, &note);
    let doc = app.editor.active().unwrap();
    let id = doc.id;
    let copy = note.with_file_name("note.conflict-recheck.md");
    let receipt = doc.create_copy(&copy).unwrap();
    let read = doc.begin_take_disk_version().unwrap().read();
    same_stamp(&copy, "substitute");
    app.finish_take_disk_version(id, read, Some(receipt));
    assert_eq!(text(&app), "mine base");
    assert!(app.active_conflict().is_some());
    assert_eq!(fs::read(&copy).unwrap(), b"substitute");
    assert_eq!(fs::read(&note).unwrap(), b"disk");
}

#[test]
fn review_batch_overwrite_keeps_the_actual_external_bytes() {
    let (mut app, note) = open_note("review-overwrite");
    app.run(Command::Insert("mine ".into()));
    let external = b"\xef\xbb\xbfoutside\xff\r\n";
    fs::write(&note, external).unwrap();
    signal(&mut app, &note);
    assert!(app.active_conflict().is_some());
    let id = app.editor.active().unwrap().id;
    app.answer_overwrite(id, crate::app::OverwriteChoice::Overwrite);
    app.wait_for_saves();
    assert_eq!(fs::read(&note).unwrap(), b"mine base");
    assert!(app.notice.action.is_some(), "missing recovery action");
    app.run_notice_action();
    let copy = app.editor.active().unwrap().path.as_ref().unwrap();
    assert_ne!(copy, &note);
    assert_eq!(fs::read(copy).unwrap(), external);
}

#[test]
fn review_batch_take_lossy_disk_provides_a_recoverable_draft() {
    let (mut app, note) = open_note("review-take-disk");
    app.run(Command::Insert("mine ".into()));
    let external = b"\xef\xbb\xbfoutside\xff\r\n";
    fs::write(&note, external).unwrap();
    signal(&mut app, &note);
    assert!(app.active_conflict().is_some());
    app.resolve_conflict(ConflictAction::TakeDisk);
    assert!(app.editor.active().unwrap().readonly);
    assert_eq!(fs::read(&note).unwrap(), external);
    assert!(app.notice.action.is_some(), "no undo and no draft");
    app.run_notice_action();
    let copy = app.editor.active().unwrap().path.as_ref().unwrap();
    assert_ne!(copy, &note);
    assert_eq!(fs::read(copy).unwrap(), b"mine base");
}

#[test]
fn review_batch_workspace_lock_failure_expires_the_confirmation() {
    let (mut app, note) = open_note("review-lock");
    conflict(&mut app, &note);
    let id = app.editor.active().unwrap().id;
    let held = plinth_config::WorkspaceLayout::new(app.workspace_folder_of(&note).unwrap())
        .try_write_lock()
        .unwrap();
    app.answer_overwrite(id, crate::app::OverwriteChoice::Overwrite);
    drop(held);
    app.config.auto_save = Some(plinth_config::AutoSave::AfterDelay);
    app.auto_save(&[id]);
    assert_eq!(fs::read(&note).unwrap(), b"disk");
    assert!(app.active_conflict().is_some());
    assert_eq!(text(&app), "mine base");
}

fn block_file_recovery() {
    // App 测试的状态目录按测试线程隔离。
    let state = plinth_config::files::state_dir().unwrap();
    fs::create_dir_all(&state).unwrap();
    fs::write(state.join("file-recovery"), b"blocked").unwrap();
}

#[test]
fn review_batch_unavailable_recovery_stops_overwrite() {
    let (mut app, note) = open_note("review-no-overwrite-copy");
    conflict(&mut app, &note);
    block_file_recovery();
    let id = app.editor.active().unwrap().id;
    app.answer_overwrite(id, crate::app::OverwriteChoice::Overwrite);
    app.wait_for_saves();
    assert_eq!(fs::read(note).unwrap(), b"disk");
    assert_eq!(text(&app), "mine base");
    assert!(app.active_conflict().is_some());
}

#[test]
fn review_batch_unavailable_recovery_stops_nonundoable_reload() {
    let (mut app, note) = open_note("review-no-draft-copy");
    app.run(Command::Insert("mine ".into()));
    let external = b"\xef\xbb\xbfoutside\xff\r\n";
    fs::write(&note, external).unwrap();
    signal(&mut app, &note);
    block_file_recovery();
    app.resolve_conflict(ConflictAction::TakeDisk);
    assert_eq!(text(&app), "mine base");
    assert_eq!(fs::read(note).unwrap(), external);
    assert!(app.active_conflict().is_some());
    assert!(app.editor.active().unwrap().is_dirty());
}

#[cfg(any(unix, windows))]
#[test]
fn review_batch_save_as_respects_another_tabs_dirty_hard_link() {
    let (mut app, note) = open_note("review-other-tab");
    let alias = note.with_extension("alias");
    fs::hard_link(&note, &alias).unwrap();
    app.run(Command::Insert("mine ".into()));
    let other = note.with_file_name("other.md");
    fs::write(&other, b"other").unwrap();
    app.open_path(&other);
    let id = app.editor.active().unwrap().id;
    assert!(!app.save_document(id, Some(alias)));
    assert_eq!(fs::read(note).unwrap(), b"base");
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&other));
}

#[test]
fn review_batch_keep_both_reuses_its_verified_copy_for_a_lossy_reload() {
    let (mut app, note) = open_note("review-keep-both");
    app.run(Command::Insert("mine ".into()));
    let external = b"\xef\xbb\xbfoutside\xff\r\n";
    fs::write(&note, external).unwrap();
    signal(&mut app, &note);
    // 该操作已有用户可见的副本，不依赖第二份私有副本。
    block_file_recovery();
    app.resolve_conflict(ConflictAction::KeepBoth);
    assert!(app.editor.active().unwrap().readonly);
    assert_eq!(fs::read(&note).unwrap(), external);
    app.run_notice_action();
    let copy = app.editor.active().unwrap().path.as_ref().unwrap();
    assert_eq!(copy.parent(), note.parent());
    assert_eq!(fs::read(copy).unwrap(), b"mine base");
}

#[test]
fn review_batch_undoable_reload_does_not_require_a_private_copy() {
    let (mut app, note) = open_note("review-undo");
    conflict(&mut app, &note);
    block_file_recovery();
    app.resolve_conflict(ConflictAction::TakeDisk);
    assert_eq!(text(&app), "disk");
    assert!(!app.editor.active().unwrap().is_dirty());
    app.run(Command::Undo);
    assert_eq!(text(&app), "mine base");
    assert!(app.active_conflict().is_some());
    assert_eq!(fs::read(note).unwrap(), b"disk");
}
