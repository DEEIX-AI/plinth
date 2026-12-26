//! 外部改写与本地编辑并发时，分别核对编辑区、原始文件和热退出恢复的稿件。

use super::*;
use plinth_config::{AutoSave, State};
use plinth_editor::{Changes, Encoding};
use std::fs;
use web_time::Instant;

const BASE: &str = "Monday\nAgenda\nShanghai\n";
const LOCAL: &str = "Tuesday\nAgenda\nShanghai\n";
const DISK: &str = "Monday\nAgenda\nHangzhou\n";
const MERGED: &str = "Tuesday\nAgenda\nHangzhou\n";
const DAMAGED: &[u8] = b"\xef\xbb\xbfMonday\nAgenda\nHangzhou\xff\n";

fn text(app: &App) -> String {
    app.editor
        .active()
        .unwrap()
        .text_range(0, usize::MAX)
        .unwrap()
}

fn edit_date(original: &[u8]) -> (App, PathBuf) {
    let dir = plinth_config::files::canonicalize(sample_folder("file-io")).unwrap();
    let note = dir.join("meeting.md");
    fs::write(&note, original).unwrap();
    let mut app = app_with(&note, false);
    app.config.auto_save = Some(AutoSave::AfterDelay);
    app.backup.root = plinth_config::files::backups_dir();
    app.select(0, "Monday".len());
    app.run(Command::Insert("Tuesday".into()));
    assert_eq!(text(&app).replace("\r\n", "\n"), LOCAL);
    assert!(app.editor.active().unwrap().is_dirty());
    (app, note)
}

fn edited_note() -> (App, PathBuf) {
    edit_date(BASE.as_bytes())
}

fn external_edit(app: &mut App, note: &Path, bytes: &[u8]) {
    fs::write(note, bytes).unwrap();
    app.apply_changes(Changes {
        paths: vec![note.to_owned()],
        rescan: false,
    });
}

fn merged_note() -> (App, PathBuf) {
    let (mut app, note) = edited_note();
    external_edit(&mut app, &note, DISK.as_bytes());
    assert_eq!(text(&app), MERGED);
    assert!(app.active_conflict().is_none());
    assert!(app.editor.active().unwrap().is_dirty());
    assert_eq!(fs::read_to_string(&note).unwrap(), DISK);
    (app, note)
}

fn idle(app: &mut App) {
    if let Some(due) = app.auto_save_tick(Instant::now()) {
        app.auto_save_tick(due);
    }
    app.wait_for_saves();
}

// 只把文件路径交给新实例，现场和草稿都必须能从隔离目录读回。
fn restart(mut app: App, note: &Path) -> App {
    let before_quit = fs::read(note).unwrap();
    let auto_save = app.config.auto_save;
    let policy = app.config.sync_conflict_policy;
    let state_path = plinth_config::state_path().unwrap();
    let backups = app.backup.root.clone().unwrap();
    app.request_quit();
    assert!(app.closing.quit_requested && app.closing.prompt.is_none());
    app.save_session();
    app.state.save_to(&state_path).unwrap();
    drop(app);
    assert_eq!(fs::read(note).unwrap(), before_quit, "退出时改写了文件");

    let state = State::load_from(&state_path);
    let session = state.last_session().unwrap();
    let mut editor = Editor::default();
    assert!(crate::open_session_folder(&mut editor, session));
    let restored = crate::app::restore_at_launch(&mut editor, Some(session), Some(&backups));
    let mut next = blank_app(false);
    next.editor = editor;
    next.state = state;
    next.config.auto_save = auto_save;
    next.config.sync_conflict_policy = policy;
    next.backup.root = Some(backups);
    next.adopt_restored(restored);
    assert_eq!(fs::read(note).unwrap(), before_quit, "恢复时改写了文件");
    next
}

fn assert_saved(app: App, note: &Path, expected: &str) {
    assert_eq!(fs::read(note).unwrap(), expected.as_bytes());
    assert!(!app.editor.active().unwrap().is_dirty());
    let next = restart(app, note);
    assert_eq!(text(&next), expected);
    assert_eq!(next.editor.active().unwrap().path.as_deref(), Some(note));
    assert!(!next.editor.active().unwrap().is_dirty());
    assert!(next.active_conflict().is_none());
}

fn assert_preserved(app: App, note: &Path, original: &[u8], draft: &str) {
    let after_save = fs::read(note).unwrap();
    let before_quit = text(&app);
    let mut next = restart(app, note);
    let restored = text(&next);
    idle(&mut next);
    let after_restart = fs::read(note).unwrap();
    assert_eq!(
        after_save, original,
        "退出前磁盘已变，重开后编辑区为 {restored:?}，磁盘为 {after_restart:02x?}"
    );
    assert_eq!(
        after_restart, original,
        "重开后自动保存覆盖了外部版本，恢复稿为 {restored:?}"
    );
    assert_eq!(before_quit, draft, "退出前本地稿已变");
    assert_eq!(restored, draft, "热退出未恢复原来的本地稿");
    let doc = next.editor.active().unwrap();
    assert!(doc.is_dirty());
    assert!(!doc.can_save_quietly());
}

#[test]
fn disjoint_edits_survive_autosave_and_restart() {
    let (mut app, note) = merged_note();
    idle(&mut app);
    assert_saved(app, &note, MERGED);
}

#[test]
fn review_auto_merge_shows_only_external_changes_and_undo_restores_the_draft() {
    let (mut app, note) = merged_note();
    use crate::app::hits::NoticeHit;
    let source = app.editor.active().unwrap().id;
    let click_notice = |app: &mut App| {
        paint(app);
        let button = app.hits.notice.rect_of(&NoticeHit::Button).unwrap();
        let card = app.hits.notice.rect_of(&NoticeHit::Card).unwrap();
        let center = (button.x + button.w / 2.0, button.y + button.h / 2.0);
        assert!(card.contains(center.0, center.1));
        click(app, center);
    };
    click_notice(&mut app);
    let view = app.editor.active().unwrap().diff.as_ref().unwrap();
    assert_eq!(view.old.text, LOCAL);
    assert_eq!(view.new.text, MERGED);
    assert!(view.old.path.is_none() && view.new.path.is_none());
    assert!(view.conflict.is_none());
    assert_eq!(fs::read_to_string(&note).unwrap(), DISK);
    click_notice(&mut app);
    assert_eq!(app.editor.active().unwrap().id, source);
    assert_eq!(text(&app), LOCAL);
    assert!(app.active_conflict().is_some());
    idle(&mut app);
    assert_eq!(fs::read_to_string(&note).unwrap(), DISK);
    app.run(Command::Redo);
    assert_eq!(text(&app), MERGED);
}

#[test]
fn stale_merge_notice_cannot_undo_further_typing_or_another_document() {
    let (mut app, note) = merged_note();
    let source = app.editor.active().unwrap().id;
    app.run_notice_action();
    let review = app.editor.active().unwrap().id;
    let undo = app.notice.action.clone().unwrap();
    app.activate_tab(app.editor.index_of(source).unwrap());
    app.run(Command::Insert("new".into()));
    let latest = text(&app);
    assert_ne!(latest, MERGED);
    app.activate_tab(app.editor.index_of(review).unwrap());
    app.notice.action = Some(undo.clone());
    app.run_notice_action();
    assert_eq!(app.editor.active().unwrap().id, review);
    app.activate_tab(app.editor.index_of(source).unwrap());
    assert_eq!(text(&app), latest);
    app.new_file();
    app.run(Command::Insert("other".into()));
    app.notice.action = Some(undo);
    app.run_notice_action();
    assert_eq!(text(&app), "other");
    assert_eq!(fs::read_to_string(&note).unwrap(), DISK);
}

#[test]
fn a_new_external_edit_replaces_the_previous_merge_preview() {
    let (mut app, note) = merged_note();
    let later = "Monday\nAgenda\nSuzhou\n";
    external_edit(&mut app, &note, later.as_bytes());
    let latest = "Tuesday\nAgenda\nSuzhou\n";
    assert_eq!(text(&app), latest);
    app.run_notice_action();
    let view = app.editor.active().unwrap().diff.as_ref().unwrap();
    assert_eq!(view.old.text, MERGED);
    assert_eq!(view.new.text, latest);
    app.run_notice_action();
    assert_eq!(text(&app), MERGED);
    assert_eq!(fs::read_to_string(&note).unwrap(), later);
}

#[test]
fn merge_review_preserves_the_snapshot_while_the_writer_keeps_typing() {
    let (mut app, note) = merged_note();
    app.run(Command::Insert("new".into()));
    let latest = text(&app);
    assert_ne!(latest, MERGED);
    app.run_notice_action();
    let view = app.editor.active().unwrap().diff.as_ref().unwrap();
    assert_eq!(view.old.text, LOCAL);
    assert_eq!(view.new.text, MERGED);
    assert!(app.notice.action.is_none());
    assert_eq!(fs::read_to_string(&note).unwrap(), DISK);
}

#[test]
fn an_idle_save_during_review_invalidates_the_merge_undo_button() {
    let (mut app, note) = merged_note();
    let source = app.editor.active().unwrap().id;
    app.run_notice_action();
    let review = app.editor.active().unwrap().id;
    let undo = app.notice.action.clone().unwrap();
    idle(&mut app);
    assert_eq!(fs::read_to_string(&note).unwrap(), MERGED);
    app.notice.action = Some(undo);
    app.run_notice_action();
    assert_eq!(app.editor.active().unwrap().id, review);
    assert!(!app.editor.document(source).unwrap().is_dirty());
}

#[test]
fn redoing_the_merge_restores_normal_autosave() {
    let (mut app, note) = merged_note();
    app.run(Command::Undo);
    assert_eq!(text(&app), LOCAL);
    app.run(Command::Redo);
    assert_eq!(text(&app), MERGED);
    idle(&mut app);
    assert_saved(app, &note, MERGED);
}

#[test]
fn undoing_the_merge_blocks_focus_save() {
    let (mut app, note) = merged_note();
    app.run(Command::Undo);
    assert_eq!(text(&app), LOCAL);
    app.config.auto_save = Some(AutoSave::OnFocusChange);
    app.focus = Focus::Editor;
    app.auto_save_tick(Instant::now());
    app.focus = Focus::Terminal;
    app.auto_save_tick(Instant::now());
    app.wait_for_saves();
    assert_preserved(app, &note, DISK.as_bytes(), LOCAL);
}

#[test]
fn save_all_skips_a_reverted_merge() {
    let (mut app, note) = merged_note();
    app.run(Command::Undo);
    assert_eq!(text(&app), LOCAL);
    app.save_all();
    app.wait_for_saves();
    assert_preserved(app, &note, DISK.as_bytes(), LOCAL);
}

fn undo_to_old_base() -> (App, PathBuf) {
    let (mut app, note) = merged_note();
    app.run(Command::Undo);
    app.run(Command::Undo);
    assert_eq!(text(&app), BASE);
    (app, note)
}

#[test]
fn old_undo_position_is_not_the_new_saved_version() {
    let (app, note) = undo_to_old_base();
    let doc = app.editor.active().unwrap();
    assert_eq!(fs::read_to_string(note).unwrap(), DISK);
    assert!(doc.is_dirty(), "编辑区仍是 Shanghai，磁盘已是 Hangzhou");
    assert!(!doc.can_save_quietly());
}

#[test]
fn manual_save_after_two_undos_requires_review() {
    let (mut app, note) = undo_to_old_base();
    app.save_active();
    app.wait_for_saves();
    assert_preserved(app, &note, DISK.as_bytes(), BASE);
}

#[test]
fn editing_another_line_after_two_undos_keeps_external_changes() {
    let (mut app, note) = undo_to_old_base();
    let agenda = BASE.find("Agenda").unwrap();
    app.select(agenda, agenda + "Agenda".len());
    app.run(Command::Insert("Budget".into()));
    let draft = "Monday\nBudget\nShanghai\n";
    assert_eq!(text(&app), draft);
    idle(&mut app);
    assert_preserved(app, &note, DISK.as_bytes(), draft);
}

#[test]
fn hot_exit_keeps_the_unsaved_old_base_even_without_new_input() {
    let (app, note) = undo_to_old_base();
    assert_preserved(app, &note, DISK.as_bytes(), BASE);
}

#[test]
fn restored_undo_does_not_resume_autosave_without_review() {
    let (mut app, note) = merged_note();
    app.run(Command::Undo);
    assert_eq!(text(&app), LOCAL);
    assert_preserved(app, &note, DISK.as_bytes(), LOCAL);
}

#[test]
fn always_ask_keeps_both_versions_across_restart() {
    let (mut app, note) = edited_note();
    app.config.sync_conflict_policy = Some(plinth_config::SyncConflictPolicy::AlwaysAsk);
    external_edit(&mut app, &note, DISK.as_bytes());
    assert_eq!(app.active_conflict().as_deref(), Some("meeting.md"));
    idle(&mut app);
    assert_preserved(app, &note, DISK.as_bytes(), LOCAL);
}

#[test]
fn lossy_external_text_cannot_enter_a_writable_merge() {
    let (mut app, note) = edited_note();
    external_edit(&mut app, &note, DAMAGED);
    let opened = plinth_editor::Document::open(DocumentId(999), note.clone()).unwrap();
    assert_eq!(opened.encoding, Encoding::Lossy);
    assert!(opened.unwritable_reason().is_some());
    assert_eq!(text(&app), LOCAL);
    assert_eq!(app.active_conflict().as_deref(), Some("meeting.md"));
    assert_eq!(fs::read(note).unwrap(), DAMAGED);
}

#[test]
fn autosave_preserves_the_external_bom_and_invalid_byte() {
    let (mut app, note) = edited_note();
    external_edit(&mut app, &note, DAMAGED);
    idle(&mut app);
    assert_preserved(app, &note, DAMAGED, LOCAL);
}

#[test]
fn hot_exit_before_the_timer_recovers_the_draft_without_lossy_text() {
    let (mut app, note) = edited_note();
    external_edit(&mut app, &note, DAMAGED);
    assert_preserved(app, &note, DAMAGED, LOCAL);
}

#[test]
fn saving_before_the_watch_event_keeps_the_lossy_file_and_local_draft() {
    let (mut app, note) = edited_note();
    fs::write(&note, DAMAGED).unwrap();
    app.save_active();
    assert_eq!(app.active_conflict().as_deref(), Some("meeting.md"));
    app.resolve_conflict(ConflictAction::Compare);
    app.open_path(&note);
    assert_eq!(text(&app), LOCAL);
    idle(&mut app);
    assert_preserved(app, &note, DAMAGED, LOCAL);
}

#[test]
fn a_literal_replacement_character_is_valid_utf8() {
    let (mut app, note) = edited_note();
    external_edit(
        &mut app,
        &note,
        "Monday\nAgenda\nHangzhou\u{fffd}\n".as_bytes(),
    );
    idle(&mut app);
    assert_saved(app, &note, "Tuesday\nAgenda\nHangzhou\u{fffd}\n");
}

#[test]
fn an_external_bom_change_alone_requires_review() {
    let (mut app, note) = edited_note();
    let disk = Encoding::Utf8Bom.encode(BASE).unwrap();
    external_edit(&mut app, &note, &disk);
    idle(&mut app);
    assert_preserved(app, &note, &disk, LOCAL);
}

#[test]
fn an_external_utf16_byte_order_change_requires_review() {
    let (mut app, note) = edit_date(&Encoding::Utf16Le.encode(BASE).unwrap());
    let disk = Encoding::Utf16Be.encode(BASE).unwrap();
    external_edit(&mut app, &note, &disk);
    idle(&mut app);
    assert_preserved(app, &note, &disk, LOCAL);
}

#[test]
fn disjoint_edits_preserve_crlf() {
    let crlf = |s: &str| s.replace('\n', "\r\n");
    let (mut app, note) = edit_date(crlf(BASE).as_bytes());
    external_edit(&mut app, &note, crlf(DISK).as_bytes());
    idle(&mut app);
    assert_saved(app, &note, &crlf(MERGED));
}

#[test]
fn saving_the_merge_as_gbk_rejects_unrepresentable_text() {
    use plinth_editor::encoding::CHOICES;

    let (mut app, note) = merged_note();
    app.select(0, 0);
    app.run(Command::Insert("😀".into()));
    let gbk = CHOICES
        .iter()
        .position(|(e, _)| e.label() == "GBK")
        .unwrap();
    let id = app.editor.active().unwrap().id;
    app.run_status_command(MenuCommand::SaveEncoding(gbk), id);
    assert_eq!(app.notice.kind, NoticeKind::Error);
    assert_eq!(fs::read_to_string(&note).unwrap(), DISK);
    let mut next = restart(app, &note);
    idle(&mut next);
    assert_eq!(text(&next), format!("😀{MERGED}"));
    assert!(next.editor.active().unwrap().is_dirty());
    assert_eq!(fs::read_to_string(note).unwrap(), DISK);
}

/// 只测向应用交付事件后的耗时。测试运行器同步收取任务，不包含系统监听的等待时间。
#[test]
#[ignore = "local I/O timings; run alone with --ignored --nocapture"]
fn document_io_timings() {
    use super::session::back_up_now;

    for kib in [32, 512, 2048] {
        let body = "A line of text.\n".repeat(kib * 64);
        let mut samples = [Vec::new(), Vec::new(), Vec::new()];
        for trial in 0..=7 {
            let dir = sample_folder(&format!("io-timings-{kib}-{trial}"));
            let dir = plinth_config::files::canonicalize(dir).unwrap();
            let note = dir.join("timings.md");
            fs::write(&note, format!("Monday\n{body}Shanghai\n")).unwrap();
            let mut app = app_with(&note, false);
            app.config.auto_save = Some(AutoSave::Off);
            app.backup.root = Some(dir.join("backups"));
            app.select(0, "Monday".len());
            app.run(Command::Insert("Tuesday".into()));

            let start = Instant::now();
            back_up_now(&mut app);
            let backup = start.elapsed();
            assert!(app.draft_backed_up(app.editor.active().unwrap()));

            fs::write(&note, format!("Monday\n{body}Hangzhou Bay\n")).unwrap();
            let start = Instant::now();
            app.apply_changes(Changes {
                paths: vec![note.clone()],
                rescan: false,
            });
            let merge = start.elapsed();
            let expected = format!("Tuesday\n{body}Hangzhou Bay\n");
            assert_eq!(text(&app), expected);

            let start = Instant::now();
            app.save_active();
            app.wait_for_saves();
            let save = start.elapsed();
            assert_eq!(fs::read_to_string(&note).unwrap(), expected);
            drop(app);
            fs::remove_dir_all(dir).unwrap();
            if trial > 0 {
                for (times, elapsed) in samples.iter_mut().zip([backup, merge, save]) {
                    times.push(elapsed);
                }
            }
        }
        for (label, mut times) in ["backup", "merge", "save"].into_iter().zip(samples) {
            times.sort_unstable();
            eprintln!("{kib} KiB {label} median={:?} max={:?}", times[3], times[6]);
        }
    }
}

#[test]
fn replace_all_skips_a_file_that_became_lossy_after_preview() {
    use winit::keyboard::{Key, NamedKey};

    let dir = sample_folder("file-io-replace");
    let note = dir.join("meeting.md");
    let control = dir.join("other.md");
    fs::write(&note, BASE).unwrap();
    fs::write(&control, BASE).unwrap();
    let mut app = app_with(&dir, false);
    app.focus_global_search(true, Some("Monday".into()));
    app.panels.global.replace.set_text("Tuesday");
    app.run_global_search();
    finish_search(&mut app);
    assert_eq!(app.panels.global.engine.total(), 2);
    app.ask_replace_all();

    // 预览的首行仍然匹配，只有末行出现了无法解码的字节。
    fs::write(&note, DAMAGED).unwrap();
    assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
    app.poll_replace_all();
    finish_search(&mut app);
    assert_eq!(fs::read_to_string(control).unwrap(), LOCAL);
    assert_eq!(fs::read(note).unwrap(), DAMAGED);
}
