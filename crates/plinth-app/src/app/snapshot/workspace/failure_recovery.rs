//! 使用独立备份目录，在保存、退出或恢复的边界制造故障，重开时只使用磁盘上的内容。
use super::session::{back_up_now, folderless_draft};
use super::*;
use plinth_editor::backup::Backups;
use std::fs;

fn note_and_root(name: &str) -> (PathBuf, PathBuf) {
    let dir = plinth_config::files::canonicalize(sample_folder(name)).unwrap();
    let note = dir.join("note.md");
    fs::write(&note, "base\n").unwrap();
    (note, dir.join("backups"))
}

fn recover(root: &Path) -> App {
    let mut app = blank_app(false);
    app.backup.root = Some(root.to_path_buf());
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
    let restored = crate::app::restore_at_launch(&mut app.editor, None, Some(root));
    app.adopt_restored(restored);
    app
}

fn drafts(app: &App) -> Vec<String> {
    let mut texts: Vec<_> = app
        .editor
        .documents
        .iter()
        .filter(|doc| doc.is_dirty())
        .map(|doc| doc.text_range(0, usize::MAX).unwrap())
        .collect();
    texts.sort();
    texts
}

#[test]
fn final_exit_recovers_a_damaged_cached_body_without_an_interactive_prompt() {
    let (note, root) = note_and_root("final-backup");
    let mut app = folderless_draft(&root, &note, "draft ");
    assert!(!app.asks_before_quit());
    let file = Backups::folderless(&root, 0).file_for_path(&note);
    let mut damaged = fs::read(&file).unwrap();
    damaged.pop();
    fs::write(&file, &damaged).unwrap();
    app.prepare_exit();
    drop(app);
    let next = recover(&root);
    assert_eq!(drafts(&next), ["draft base\n"]);
    assert_eq!(fs::read(note).unwrap(), b"base\n");
}

#[test]
fn workspace_lock_failure_also_protects_the_unsaved_edit() {
    let (note, root) = note_and_root("locked-manual-save");
    let mut app = app_with(&note, false);
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
    app.backup.root = Some(root.clone());
    let folder = app.editor.root().unwrap().to_path_buf();
    let held = plinth_config::WorkspaceLayout::new(&folder)
        .acquire_lock()
        .unwrap();
    app.run(Command::Insert("just typed ".into()));
    app.save_active();
    assert_eq!(app.notice.kind, NoticeKind::Warning);
    assert_eq!(fs::read(&note).unwrap(), b"base\n");
    drop((app, held));
    let mut next = app_with(&folder, false);
    let restored = crate::app::restore_at_launch(&mut next.editor, None, Some(&root));
    next.adopt_restored(restored);
    assert_eq!(drafts(&next), ["just typed base\n"]);
}

#[test]
fn a_quit_prompt_does_not_discard_a_new_tab_opened_while_waiting() {
    let (note, root) = note_and_root("quit-created-tab");
    let mut app = folderless_draft(&root, &note, "draft ");
    app.config.hot_exit = Some(false);
    app.request_quit();
    assert!(app.closing.prompt.is_some());
    app.new_file();
    app.run(Command::Insert("new".into()));
    app.answer_save_prompt(SaveChoice::Discard);
    assert!(!app.closing.quit_requested);
    assert_eq!(drafts(&app), ["draft base\n", "new"]);
}

#[test]
fn an_older_backup_cannot_vouch_for_an_unwritten_edit() {
    let (note, root) = note_and_root("stale-backup");
    let mut app = folderless_draft(&root, &note, "draft ");
    assert!(!app.asks_before_quit());
    app.run(Command::Insert("again ".into()));
    assert!(app.asks_before_quit());
    app.request_quit();
    assert!(app.closing.quit_requested && app.closing.prompt.is_none());
    drop(app);
    assert_eq!(drafts(&recover(&root)), ["draft again base\n"]);
    assert_eq!(fs::read(note).unwrap(), b"base\n");
}

#[test]
fn quit_replaces_a_missing_cached_backup_before_skipping_the_prompt() {
    let (note, root) = note_and_root("cached-backup-missing");
    let mut app = folderless_draft(&root, &note, "draft ");
    let folder = Backups::folderless(&root, 0);
    fs::remove_file(folder.file_for_path(&note)).unwrap();
    app.request_quit();
    assert!(app.closing.quit_requested && app.closing.prompt.is_none());
    drop(app);
    assert_eq!(drafts(&recover(&root)), ["draft base\n"]);
    assert_eq!(fs::read(note).unwrap(), b"base\n");
}

#[test]
fn quit_checks_cached_body_and_header_before_trusting_a_backup() {
    for header in [false, true] {
        let (note, root) = note_and_root("cached-damaged");
        let mut app = folderless_draft(&root, &note, "draft ");
        let file = Backups::folderless(&root, 0).file_for_path(&note);
        let mut bytes = fs::read(&file).unwrap();
        let offset = if header {
            bytes.windows(7).position(|s| s == b"note.md").unwrap()
        } else {
            bytes.len() - 2
        };
        bytes[offset] ^= 1;
        fs::write(&file, &bytes).unwrap();
        app.request_quit();
        if app.closing.quit_requested {
            drop(app);
            assert_eq!(drafts(&recover(&root)), ["draft base\n"]);
        } else {
            assert!(app.closing.prompt.is_some());
            assert_eq!(app.notice.kind, NoticeKind::Error);
            assert_eq!(drafts(&app), ["draft base\n"]);
            assert_eq!(fs::read(file).unwrap(), bytes);
        }
        assert_eq!(fs::read(note).unwrap(), b"base\n");
    }
}

#[test]
fn unreadable_headers_are_reported_and_preserved_across_another_backup() {
    let (note, root) = note_and_root("bad-recovery-header");
    drop(folderless_draft(&root, &note, "draft "));
    let slot = Backups::folderless(&root, 0);
    let bad = b"plinth-backup 1 {bad\ndraft base\n";
    fs::write(slot.file_for_path(&note), bad).unwrap();
    let mut next = recover(&root);
    assert!(drafts(&next).is_empty());
    assert_eq!(next.notice.kind, NoticeKind::Warning);
    let notice = next.notice.text.clone().unwrap();
    next.open_path(&note);
    next.run(Command::Insert("later ".into()));
    back_up_now(&mut next);
    let kept = fs::read_dir(slot.dir().join("damaged"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert!(notice.contains(kept.to_str().unwrap()));
    assert_eq!(fs::read(kept).unwrap(), bad);
    drop(next);
    assert_eq!(drafts(&recover(&root)), ["later base\n"]);
}

#[test]
fn failed_slot_migration_keeps_the_old_copy_until_a_successful_retry() {
    let (note, root) = note_and_root("slot-retry");
    let primary = Backups::folderless(&root, 0);
    let other = Backups::folderless(&root, 1);
    let guard = primary.lock().unwrap();
    drop(folderless_draft(&root, &note, "draft "));
    drop(guard);
    let mut app = recover(&root);
    assert_eq!(drafts(&app), ["draft base\n"]);
    assert!(other.lock().is_none());
    fs::write(primary.dir(), b"unavailable").unwrap();
    back_up_now(&mut app);
    assert_eq!(other.read_all()[0].text().unwrap(), "draft base\n");
    assert!(other.lock().is_none());
    assert!(!app.kept_on_quit(app.editor.active().unwrap()));
    fs::remove_file(primary.dir()).unwrap();
    app.run(Command::Insert("retry ".into()));
    back_up_now(&mut app);
    assert_eq!(primary.read_all()[0].text().unwrap(), "draft retry base\n");
    assert!(other.lock().is_some());
    assert!(other.read_all().is_empty());
    drop(app);
    assert_eq!(drafts(&recover(&root)), ["draft retry base\n"]);
}

#[test]
fn a_stale_discard_answer_cannot_close_a_newer_draft() {
    let (note, root) = note_and_root("stale-discard");
    let mut app = folderless_draft(&root, &note, "draft ");
    app.config.hot_exit = Some(false);
    app.request_quit();
    assert!(app.closing.prompt.is_some());
    app.run(Command::Insert("later ".into()));
    app.answer_save_prompt(SaveChoice::Discard);
    assert!(!app.closing.quit_requested);
    assert_eq!(drafts(&app), ["draft later base\n"]);
    back_up_now(&mut app);
    drop(app);
    assert_eq!(drafts(&recover(&root)), ["draft later base\n"]);
    assert_eq!(fs::read(note).unwrap(), b"base\n");
}

#[test]
fn failed_save_keeps_the_latest_draft_even_before_the_next_timer() {
    let (note, root) = note_and_root("failure-crash");
    let mut app = folderless_draft(&root, &note, "draft ");
    app.config.hot_exit = Some(false);
    app.run(Command::Insert("latest ".into()));
    let original = fs::metadata(&note).unwrap().permissions();
    let mut readonly = original.clone();
    readonly.set_readonly(true);
    fs::set_permissions(&note, readonly).unwrap();
    app.request_quit();
    app.answer_save_prompt(SaveChoice::Save);
    assert!(!app.closing.quit_requested);
    assert_eq!(app.notice.kind, NoticeKind::Error);
    assert_eq!(drafts(&app), ["draft latest base\n"]);
    assert_eq!(fs::read(&note).unwrap(), b"base\n");
    drop(app);
    fs::set_permissions(&note, original).unwrap();
    fs::write(&note, "external\n").unwrap();
    let mut next = recover(&root);
    assert_eq!(drafts(&next), ["draft latest base\n"]);
    assert!(next.active_conflict().is_some());
    next.save_active();
    assert_eq!(fs::read(note).unwrap(), b"external\n");
}

#[test]
fn a_valid_json_header_cannot_redirect_a_draft_to_another_note() {
    let (note, root) = note_and_root("bad-link");
    drop(folderless_draft(&root, &note, "draft "));
    let other = note.with_file_name("vote.md");
    fs::write(&other, "base\n").unwrap();
    let file = Backups::folderless(&root, 0).file_for_path(&note);
    let contents = fs::read_to_string(&file)
        .unwrap()
        .replace("note.md", "vote.md");
    fs::write(file, contents).unwrap();
    let app = recover(&root);
    assert!(drafts(&app).is_empty());
    assert_eq!(app.notice.kind, NoticeKind::Warning);
    assert!(app.notice.text.as_ref().unwrap().contains("damaged"));
    assert_eq!(fs::read(other).unwrap(), b"base\n");
}

#[test]
fn an_unclaimed_draft_is_not_overwritten_by_the_next_slot_owner() {
    let (note, root) = note_and_root("unclaimed");
    drop(folderless_draft(&root, &note, "first "));
    // 新窗口先接管了空闲锁，尚未恢复原窗口的草稿。
    drop(folderless_draft(&root, &note, "second "));
    for _ in 0..2 {
        let mut app = recover(&root);
        assert_eq!(drafts(&app), ["first base\n", "second base\n"]);
        back_up_now(&mut app);
    }
    assert_eq!(fs::read(note).unwrap(), b"base\n");
}

#[test]
fn an_empty_draft_survives_the_removal_of_the_original() {
    let (note, root) = note_and_root("draft-cleared");
    let mut app = folderless_draft(&root, &note, "draft ");
    app.select(0, "draft base\n".len());
    app.run(Command::Insert(String::new()));
    assert_eq!(drafts(&app), [""]);
    back_up_now(&mut app);
    drop(app);
    fs::remove_file(&note).unwrap();
    for _ in 0..2 {
        let mut app = recover(&root);
        assert_eq!(drafts(&app), [""]);
        app.save_active();
        assert!(!note.exists());
        back_up_now(&mut app);
    }
}

#[test]
fn an_unavailable_backup_directory_does_not_turn_discard_into_recovery() {
    let (note, root) = note_and_root("discard-retry");
    let mut app = folderless_draft(&root, &note, "old ");
    app.run(Command::Insert("new ".into()));
    let slot = Backups::folderless(&root, 0);
    let moved = root.join("moved");
    fs::rename(slot.dir(), &moved).unwrap();
    fs::write(slot.dir(), b"unavailable").unwrap();
    app.request_quit();
    assert!(app.closing.prompt.is_some() && !app.closing.quit_requested);
    assert_eq!(app.notice.kind, NoticeKind::Error);
    fs::remove_file(slot.dir()).unwrap();
    fs::rename(moved, slot.dir()).unwrap();
    app.answer_save_prompt(SaveChoice::Discard);
    assert!(app.closing.quit_requested);
    app.prepare_exit();
    drop(app);
    assert!(drafts(&recover(&root)).is_empty());
    assert_eq!(fs::read(note).unwrap(), b"base\n");
}

#[test]
fn failure_to_quarantine_must_not_allow_a_later_backup_to_destroy_the_only_copy() {
    let (note, root) = note_and_root("failed-quarantine");
    drop(folderless_draft(&root, &note, "draft "));
    let slot = Backups::folderless(&root, 0);
    let file = slot.file_for_path(&note);
    let mut bytes = fs::read(&file).unwrap();
    bytes.pop();
    fs::write(&file, &bytes).unwrap();
    fs::write(slot.dir().join("damaged"), b"blocked").unwrap();
    let mut app = recover(&root);
    assert!(drafts(&app).is_empty());
    assert!(
        app.notice
            .text
            .as_ref()
            .unwrap()
            .contains(file.to_str().unwrap())
    );
    app.open_path(&note);
    app.run(Command::Insert("later ".into()));
    back_up_now(&mut app);
    assert_eq!(fs::read(&file).unwrap(), bytes);
    app.request_quit();
    if app.closing.quit_requested {
        drop(app);
        assert_eq!(drafts(&recover(&root)), ["later base\n"]);
    } else {
        assert!(app.closing.prompt.is_some());
    }
    assert_eq!(fs::read(&file).unwrap(), bytes);
}

#[test]
fn io_policy_failed_format_only_save_survives_exit_and_retry() {
    use plinth_editor::Encoding;
    let (note, root) = note_and_root("format-failure");
    let mut app = blank_app(false);
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
    app.backup.root = Some(root.clone());
    app.open_path(&note);
    let doc = app.editor.active_mut().unwrap();
    assert!(doc.set_save_encoding(Encoding::Utf8Bom));
    let job = doc.begin_handed_save(&note.with_extension("copy")).unwrap();
    assert!(
        doc.finish_save(job.finish(Err(std::io::ErrorKind::PermissionDenied.into())))
            .is_err()
    );
    assert!(doc.is_dirty());
    app.prepare_exit();
    drop(app);
    assert_eq!(fs::read(&note).unwrap(), b"base\n");
    let mut next = recover(&root);
    let doc = next.editor.active_mut().unwrap();
    assert_eq!(doc.encoding, Encoding::Utf8Bom);
    assert!(doc.is_dirty());
    doc.save().unwrap();
    assert_eq!(fs::read(note).unwrap(), b"\xef\xbb\xbfbase\n");
    assert!(!doc.is_dirty());
}

#[test]
fn save_status_distinguishes_a_confirmed_draft_from_the_original() {
    use crate::app::input::context_menu::MenuCommand;
    use plinth_editor::Encoding;
    use plinth_i18n::t;
    let (note, root) = note_and_root("save-status");
    let mut app = folderless_draft(&root, &note, "mine ");
    let title = |app: &App| {
        app.status_menu_label(MenuCommand::StatusInfo(5))
            .unwrap()
            .title
    };
    app.config.hot_exit = Some(false);
    assert_eq!(title(&app), t!("workspace-status-save-backed-up"));
    assert!(app.asks_before_quit());
    app.run(Command::Insert("again ".into()));
    assert_eq!(title(&app), t!("workspace-status-save-unsaved-title"));
    back_up_now(&mut app);
    assert_eq!(title(&app), t!("workspace-status-save-backed-up"));
    assert!(
        app.editor
            .active_mut()
            .unwrap()
            .set_save_encoding(Encoding::Utf8Bom)
    );
    assert_eq!(title(&app), t!("workspace-status-save-unsaved-title"));
    assert_eq!(fs::read(&note).unwrap(), b"base\n");
    app.save_active();
    app.wait_for_saves();
    assert_eq!(title(&app), t!("workspace-status-save-saved-title"));
    app.new_file();
    app.run(Command::Insert("scratch".into()));
    assert_eq!(title(&app), t!("workspace-status-save-unsaved-local"));
    back_up_now(&mut app);
    assert_eq!(title(&app), t!("workspace-status-save-backed-up-local"));
}

#[test]
fn io_policy_backup_refreshes_encoding_when_text_did_not_change() {
    use plinth_editor::Encoding;
    let (note, root) = note_and_root("format-backup");
    let mut app = folderless_draft(&root, &note, "mine ");
    assert!(
        app.editor
            .active_mut()
            .unwrap()
            .set_save_encoding(Encoding::Utf8Bom)
    );
    back_up_now(&mut app);
    drop(app);
    let next = recover(&root);
    assert_eq!(drafts(&next), ["mine base\n"]);
    assert_eq!(next.editor.active().unwrap().encoding, Encoding::Utf8Bom);
}

#[test]
fn recovery_guard_follows_a_draft_to_another_window() {
    let (note, root) = note_and_root("transfer-recovery");
    drop(folderless_draft(&root, &note, "draft "));
    let mut source = recover(&root);
    let id = source.editor.active().unwrap().id;
    let moved = source.take_or_copy_tab_for_window(id, false).unwrap();
    let mut target = blank_app(false);
    target.config.auto_save = Some(plinth_config::AutoSave::AfterDelay);
    target.config.save_on_switch = Some(true);
    let new_id = target.receive_transferred_tab(moved).unwrap();
    assert!(!target.auto_save_enabled_for(target.editor.document(new_id).unwrap()));
    let now = web_time::Instant::now();
    target.auto_save_tick(now);
    target.auto_save_tick(now + std::time::Duration::from_secs(90));
    target.new_tab();
    target.wait_for_saves();
    assert_eq!(fs::read(&note).unwrap(), b"base\n");
    assert!(target.editor.document(new_id).unwrap().is_dirty());
    target.save_by_id(new_id);
    target.wait_for_saves();
    assert_eq!(fs::read(note).unwrap(), b"draft base\n");
}

#[test]
fn closing_save_rechecks_edits_before_writing_the_original() {
    let (note, root) = note_and_root("stale-save");
    let mut app = folderless_draft(&root, &note, "before ");
    app.config.hot_exit = Some(false);
    app.request_quit();
    assert!(app.closing.prompt.is_some());
    app.run(Command::Insert("after ".into()));
    app.answer_save_prompt(SaveChoice::Save);
    assert_eq!(fs::read(&note).unwrap(), b"base\n");
    assert!(!app.closing.quit_requested && app.closing.prompt.is_some());
    app.answer_save_prompt(SaveChoice::Save);
    assert_eq!(fs::read(note).unwrap(), b"before after base\n");
    assert!(app.closing.quit_requested);
}

#[test]
fn closing_save_as_rechecks_the_draft_before_creating_a_file() {
    let (note, _) = note_and_root("save-as-changed");
    let dest = note.with_file_name("draft.md");
    let mut app = blank_app(false);
    app.new_file();
    app.run(Command::Insert("before".into()));
    let id = app.editor.active().unwrap().id;
    app.close_tabs(vec![id]);
    app.answer_save_prompt(SaveChoice::Save);
    assert!(app.closing.continuation.is_some());
    app.run(Command::Insert(" after".into()));
    app.on_picked(Pick::SaveAs(id), Some(dest.clone()));
    assert!(!dest.exists());
    assert!(app.closing.prompt.is_some());
    assert_eq!(drafts(&app), ["before after"]);
    app.answer_save_prompt(SaveChoice::Save);
    app.on_picked(Pick::SaveAs(id), Some(dest.clone()));
    assert_eq!(fs::read_to_string(dest).unwrap(), "before after");
    assert!(app.editor.document(id).is_none());
}

#[test]
fn closing_discard_rechecks_a_pending_encoding_change() {
    let (note, root) = note_and_root("stale-discard-encoding");
    let mut app = folderless_draft(&root, &note, "draft ");
    app.config.hot_exit = Some(false);
    app.request_quit();
    assert!(app.closing.prompt.is_some());
    assert!(
        app.editor
            .active_mut()
            .unwrap()
            .set_save_encoding(plinth_editor::Encoding::Utf8Bom)
    );
    app.answer_save_prompt(SaveChoice::Discard);
    assert!(!app.closing.quit_requested && app.closing.prompt.is_some());
    assert_eq!(drafts(&app), ["draft base\n"]);
    assert_eq!(fs::read(note).unwrap(), b"base\n");
}

#[test]
fn unrelated_save_as_cannot_consume_a_pending_close() {
    let (note, _) = note_and_root("unrelated-save-as");
    let mut app = blank_app(false);
    app.open_path(&note);
    let other = app.editor.active().unwrap().id;
    app.new_file();
    app.run(Command::Insert("draft".into()));
    let id = app.editor.active().unwrap().id;
    app.close_tabs(vec![id]);
    app.answer_save_prompt(SaveChoice::Save);
    assert!(app.closing.continuation.is_some());
    app.on_picked(Pick::SaveAs(other), None);
    assert!(app.closing.continuation.is_some());
    app.on_picked(Pick::SaveAs(id), None);
    assert!(app.closing.continuation.is_none());
    assert!(app.editor.document(id).unwrap().is_dirty());
}

#[test]
fn closing_save_as_does_not_publish_a_draft_undone_while_choosing_a_path() {
    let (note, _) = note_and_root("undo-save-as");
    let dest = note.with_file_name("draft.md");
    let mut app = blank_app(false);
    app.new_file();
    app.run(Command::Insert("draft".into()));
    let id = app.editor.active().unwrap().id;
    app.close_tabs(vec![id]);
    app.answer_save_prompt(SaveChoice::Save);
    app.run(Command::Undo);
    assert!(!app.editor.document(id).unwrap().is_dirty());
    app.on_picked(Pick::SaveAs(id), Some(dest.clone()));
    assert!(!dest.exists());
}
