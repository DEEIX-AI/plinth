//! 从实际命中区操作比较页，分别核对原标签、磁盘原件和副本。
use super::*;

fn comparison(tag: &str) -> (App, PathBuf, DocumentId) {
    let (mut app, note) = open_note(tag);
    let source = app.editor.active().unwrap().id;
    conflict(&mut app, &note);
    app.resolve_conflict(ConflictAction::Compare);
    assert!(app.editor.active().unwrap().diff.is_some());
    (app, note, source)
}

// 按视觉顺序检查实际点击路径，按钮不得遮住最后一行或压住滚动条。
fn footer(app: &mut App) -> Vec<Rect> {
    paint(app);
    let body = app.scroll_track();
    let mut buttons: Vec<_> = app
        .hits
        .diff
        .entries()
        .filter(|(_, target)| matches!(target, DiffTarget::Resolve(..)))
        .map(|(rect, _)| rect)
        .collect();
    for rect in &buttons {
        assert!(rect.y >= body.bottom() && rect.bottom() <= app.layout.editor.bottom());
        assert!(rect.x >= body.x && rect.right() <= body.right());
    }
    buttons.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
    buttons
}

fn press(app: &mut App, rect: Rect) {
    click(app, (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0));
}

fn choices(app: &mut App) -> [Rect; 3] {
    footer(app)
        .try_into()
        .expect("比较页应直接提供使用磁盘、保留两份、保留我的修改")
}

#[test]
fn comparison_actions_float_in_the_center_and_collapse_when_outdated() {
    let (mut app, note, _) = comparison("diff-floating");
    for width in [1380.0, 540.0, 300.0] {
        app.frame.renderer =
            Some(Renderer::offscreen(width, 592.0, 1.0, app.palette.frame_bg, None, None).unwrap());
        let [first, middle, last] = choices(&mut app);
        let area = app.layout.editor;
        let left = first.x - area.x;
        let right = area.right() - last.right();
        assert!((left - right).abs() <= 1.0);
        assert!(left >= 16.0 && area.bottom() - last.bottom() >= 14.0);
        assert!(
            last.right() - first.x <= 440.0,
            "操作栏过宽，编辑区宽 {}",
            area.w
        );
        assert!((28.0..=32.0).contains(&first.h));
        if area.w >= 320.0 {
            assert_eq!((first.y, middle.y), (middle.y, last.y));
            assert!(first.right() <= middle.x && middle.right() <= last.x);
            assert!(area.bottom() - app.scroll_track().bottom() <= 72.0);
        } else {
            assert!(first.bottom() <= middle.y && middle.bottom() <= last.y);
        }
    }
    same_stamp(&note, "next");
    signal(&mut app, &note);
    let buttons = footer(&mut app);
    assert_eq!(buttons.len(), 1);
    assert!(app.layout.editor.right() - buttons[0].right() >= 16.0);
}

#[test]
fn comparison_keyboard_requires_explicit_focus_on_the_current_version() {
    use crate::app::input::keyboard::KeyPress;
    use winit::event::ElementState;
    use winit::keyboard::{Key, KeyCode, KeyLocation, ModifiersState, NamedKey, PhysicalKey};

    let (mut app, note, source) = comparison("diff-keys");
    let named = |key, code| KeyPress {
        state: ElementState::Pressed,
        logical_key: Key::Named(key),
        physical_key: PhysicalKey::Code(code),
        location: KeyLocation::Standard,
        text: None,
        repeat: false,
    };
    let tab = named(NamedKey::Tab, KeyCode::Tab);
    let enter = named(NamedKey::Enter, KeyCode::Enter);
    choices(&mut app);
    app.on_key_press(&enter, "", None);
    choices(&mut app);
    app.on_key_press(&tab, "", None);
    same_stamp(&note, "next");
    signal(&mut app, &note);
    assert_eq!(footer(&mut app).len(), 1);
    // 原先的焦点不应自动变成「重新比较」。
    app.on_key_press(&enter, "", None);
    assert_eq!(footer(&mut app).len(), 1);
    app.on_key_press(&tab, "", None);
    app.on_key_press(&enter, "", None);
    choices(&mut app);
    // 重新比较后，连续回车也不能选中任何一份。
    app.on_key_press(&enter, "", None);
    let [_, middle, _] = choices(&mut app);
    // 改用鼠标时不能让回车继续确认之前聚焦的操作。
    app.on_key_press(&tab, "", None);
    app.on_mouse_move(middle.x + 3.0, middle.y + 3.0);
    app.on_key_press(&enter, "", None);
    choices(&mut app);
    app.pointer.modifiers = ModifiersState::SHIFT;
    app.on_key_press(&tab, "", None);
    app.pointer.modifiers = ModifiersState::empty();
    paint(&mut app);
    app.on_key_press(&enter, "", None);
    assert_eq!(app.editor.active().unwrap().id, source);
    assert_eq!(text(&app), "mine base");
    assert!(app.active_conflict().is_none());
    assert_eq!(fs::read(note).unwrap(), b"next");
}

#[test]
fn standalone_comparison_receives_disk_changes_without_refocusing() {
    let dir = plinth_config::files::canonicalize(sample_folder("diff-native")).unwrap();
    let note = dir.join("loose.md");
    fs::write(&note, "base").unwrap();
    let mut app = blank_app(false);
    app.window.standalone_doc = true;
    app.open_path(&note);
    conflict(&mut app, &note);
    app.resolve_conflict(ConflictAction::Compare);
    let (tx, rx) = std::sync::mpsc::channel();
    app.watch_single_file(move || {
        let _ = tx.send(());
    });
    choices(&mut app);
    fs::write(dir.join("other.md"), "unrelated").unwrap();
    same_stamp(&note, "next");
    rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    app.files_changed();
    let now = web_time::Instant::now() + web_time::Duration::from_secs(1);
    app.changes_tick(now);
    let buttons = footer(&mut app);
    assert_eq!(buttons.len(), 1);
    press(&mut app, buttons[0]);
    choices(&mut app);
    assert_eq!(
        app.editor.active().unwrap().diff.as_ref().unwrap().old.text,
        "next"
    );
    assert_eq!(fs::read(&note).unwrap(), b"next");
}

#[test]
fn resolve_each_side_without_leaving_the_comparison_first() {
    for action in 0..3 {
        let (mut app, note, source) = comparison("diff-choose");
        let diff = app.editor.active().unwrap().id;
        let buttons = choices(&mut app);
        press(&mut app, buttons[action]);
        assert_eq!(app.editor.active().unwrap().id, source);
        assert!(app.editor.document(diff).is_none());
        assert!(app.active_conflict().is_none());
        assert_eq!(fs::read(&note).unwrap(), b"disk");
        match action {
            0 => {
                assert_eq!(text(&app), "disk");
                app.run(Command::Undo);
                assert_eq!(text(&app), "mine base");
                assert!(app.active_conflict().is_some());
            }
            1 => {
                assert_eq!(text(&app), "disk");
                app.run_notice_action();
                let path = app.editor.active().unwrap().path.as_ref().unwrap();
                assert_eq!(path.parent(), note.parent());
                assert_eq!(fs::read(path).unwrap(), b"mine base");
            }
            _ => {
                assert_eq!(text(&app), "mine base");
                assert!(app.editor.active().unwrap().is_dirty());
                app.save_active();
                assert_eq!(fs::read(&note).unwrap(), b"mine base");
                app.run_notice_action();
                assert_eq!(text(&app), "disk");
            }
        }
    }
}

#[test]
fn same_stamp_rewrite_disables_old_choices_until_refreshed_in_place() {
    let (mut app, note, source) = comparison("diff-stale");
    let diff = app.editor.active().unwrap().id;
    same_stamp(&note, "next");
    signal(&mut app, &note);
    let buttons = footer(&mut app);
    assert_eq!(buttons.len(), 1, "过期后只有重新比较可点击");
    assert_eq!(
        app.editor.active().unwrap().diff.as_ref().unwrap().old.text,
        "disk"
    );
    press(&mut app, buttons[0]);
    let tab = app.editor.active().unwrap();
    assert_eq!(tab.id, diff);
    assert_eq!(tab.diff.as_ref().unwrap().old.text, "next");
    let buttons = choices(&mut app);
    press(&mut app, buttons[0]);
    assert_eq!(app.editor.active().unwrap().id, source);
    assert_eq!(text(&app), "next");
    assert_eq!(fs::read(note).unwrap(), b"next");
}

#[test]
fn missed_notification_never_authorizes_any_old_choice_or_creates_a_copy() {
    for action in 0..3 {
        let (mut app, note, source) = comparison("diff-missed");
        let buttons = choices(&mut app);
        same_stamp(&note, "next");
        press(&mut app, buttons[action]);
        assert!(app.editor.active().unwrap().diff.is_some());
        let doc = app.editor.document(source).unwrap();
        assert!(doc.in_conflict() && doc.is_dirty());
        assert_eq!(doc.text().rope().unwrap(), "mine base");
        assert_eq!(fs::read(&note).unwrap(), b"next");
        assert!(
            !fs::read_dir(note.parent().unwrap())
                .unwrap()
                .flatten()
                .any(|e| e
                    .file_name()
                    .to_string_lossy()
                    .starts_with("note.conflict-"))
        );
        assert_eq!(footer(&mut app).len(), 1);
    }
}

#[test]
fn a_new_local_revision_also_requires_an_explicit_refresh() {
    let (mut app, note, source) = comparison("diff-local");
    let diff = app.editor.active().unwrap().id;
    app.activate_tab(app.editor.index_of(source).unwrap());
    app.run(Command::Insert("later ".into()));
    let latest = text(&app);
    app.activate_tab(app.editor.index_of(diff).unwrap());
    let buttons = footer(&mut app);
    assert_eq!(buttons.len(), 1);
    press(&mut app, buttons[0]);
    assert_eq!(
        app.editor.active().unwrap().diff.as_ref().unwrap().new.text,
        latest.as_str()
    );
    app.close_tab(app.editor.active.unwrap());
    assert_eq!(text(&app), latest);
    assert!(app.active_conflict().is_some());
    assert_eq!(fs::read(note).unwrap(), b"disk");
}

#[test]
fn refocus_checks_the_compared_source_and_refresh_invalidates_the_previous_buttons() {
    let (mut app, note, source) = comparison("diff-focus");
    app.check_disk();
    choices(&mut app);
    let old = *app
        .hits
        .diff
        .entries()
        .find(|(_, target)| matches!(target, DiffTarget::Resolve(_, ConflictAction::KeepMine)))
        .unwrap()
        .1;
    same_stamp(&note, "next");
    app.check_disk();
    let buttons = footer(&mut app);
    assert_eq!(buttons.len(), 1);
    press(&mut app, buttons[0]);
    app.press_diff(old);
    assert!(app.editor.document(source).unwrap().in_conflict());
    assert_eq!(
        app.editor.active().unwrap().diff.as_ref().unwrap().old.text,
        "next"
    );
    let buttons = choices(&mut app);
    press(&mut app, buttons[2]);
    assert_eq!(app.editor.active().unwrap().id, source);
    assert!(app.active_conflict().is_none());
    same_stamp(&note, "last");
    app.save_active();
    assert!(app.active_conflict().is_some());
    assert_eq!(fs::read(&note).unwrap(), b"last");
    assert_eq!(text(&app), "mine base");
}

#[test]
fn deletion_while_comparing_preserves_the_draft_for_the_recreate_prompt() {
    let (mut app, note, source) = comparison("diff-delete");
    let buttons = choices(&mut app);
    fs::remove_file(&note).unwrap();
    signal(&mut app, &note);
    press(&mut app, buttons[2]);
    assert!(footer(&mut app).is_empty());
    app.diff_key(
        &winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape),
        false,
    );
    assert_eq!(app.editor.active().unwrap().id, source);
    assert!(app.active_deleted().is_some());
    assert_eq!(text(&app), "mine base");
    assert!(!note.exists());
    app.save_active();
    assert!(!note.exists());
    app.resolve_deleted(DeletedAction::Recreate);
    app.wait_for_saves();
    assert_eq!(fs::read(&note).unwrap(), b"mine base");
    assert!(!app.editor.active().unwrap().in_conflict());
}

#[test]
fn double_clicking_refresh_must_not_also_choose_the_new_version() {
    let (mut app, note, source) = comparison("diff-double");
    same_stamp(&note, "next");
    signal(&mut app, &note);
    let refresh = footer(&mut app)[0];
    press(&mut app, refresh);
    choices(&mut app);
    app.on_mouse_down_with_click_count(MouseButton::Left, Some(2));
    app.on_mouse_up(MouseButton::Left);
    assert!(app.editor.active().unwrap().diff.is_some());
    assert!(app.editor.document(source).unwrap().in_conflict());
    assert_eq!(fs::read(note).unwrap(), b"next");
}

#[test]
fn removed_then_replaced_original_rejects_a_late_recreate() {
    let (mut app, note, source) = comparison("diff-reappear");
    fs::remove_file(&note).unwrap();
    signal(&mut app, &note);
    app.close_tab(app.editor.active.unwrap());
    assert!(app.active_deleted().is_some());
    fs::write(&note, "competitor").unwrap();
    app.recreate_deleted(source);
    app.wait_for_saves();
    assert_eq!(fs::read(note).unwrap(), b"competitor");
    assert_eq!(text(&app), "mine base");
    assert!(app.active_conflict().is_some());
}

#[cfg(unix)]
#[test]
fn replacing_a_file_with_identical_bytes_still_invalidates_the_comparison() {
    let (mut app, note, source) = comparison("diff-replacement");
    let buttons = choices(&mut app);
    let other = note.with_extension("replacement");
    fs::write(&other, b"disk").unwrap();
    fs::rename(&other, &note).unwrap();
    press(&mut app, buttons[2]);
    assert_eq!(footer(&mut app).len(), 1);
    assert!(app.editor.document(source).unwrap().in_conflict());
    assert_eq!(fs::read(note).unwrap(), b"disk");
}

#[test]
fn a_second_rewrite_waits_for_review_even_if_it_could_now_auto_merge() {
    let (mut app, note) = open_note("diff-merge");
    fs::write(&note, "a\nb\n").unwrap();
    signal(&mut app, &note);
    app.config.sync_conflict_policy = Some(plinth_config::SyncConflictPolicy::AutoMerge);
    app.select(0, 1);
    app.run(Command::Insert("mine".into()));
    let id = app.editor.active().unwrap().id;
    fs::write(&note, "other\nb\n").unwrap();
    signal(&mut app, &note);
    app.resolve_conflict(ConflictAction::Compare);
    assert!(app.editor.active().unwrap().diff.is_some());
    fs::write(&note, "a\nelsewhere\n").unwrap();
    signal(&mut app, &note);
    let doc = app.editor.document(id).unwrap();
    assert_eq!(doc.text().rope().unwrap(), "mine\nb\n");
    assert!(doc.in_conflict());
    assert_eq!(footer(&mut app).len(), 1);
    assert_eq!(fs::read(note).unwrap(), b"a\nelsewhere\n");
}

#[test]
fn failed_backup_keeps_the_comparison_and_the_original_draft() {
    let (mut app, note) = open_note("diff-backup");
    let source = app.editor.active().unwrap().id;
    app.run(Command::Insert("mine ".into()));
    let external = b"\xef\xbb\xbfnew\xff";
    fs::write(&note, external).unwrap();
    signal(&mut app, &note);
    app.resolve_conflict(ConflictAction::Compare);
    let buttons = choices(&mut app);
    block_file_recovery();
    press(&mut app, buttons[0]);
    assert!(app.editor.active().unwrap().diff.is_some());
    let doc = app.editor.document(source).unwrap();
    assert!(doc.in_conflict() && doc.is_dirty());
    assert_eq!(doc.text().rope().unwrap(), "mine base");
    assert_eq!(fs::read(note).unwrap(), external);
}

#[test]
fn ordinary_diff_and_deferred_review_do_not_change_the_source() {
    let (mut app, note, source) = comparison("diff-later");
    paint(&mut app);
    let later = app
        .hits
        .diff
        .entries()
        .find(|(_, target)| matches!(target, DiffTarget::Later(_)))
        .unwrap()
        .0;
    press(&mut app, later);
    assert_eq!(app.editor.active().unwrap().id, source);
    assert!(app.active_conflict().is_some());
    assert_eq!(text(&app), "mine base");
    app.compare_files(&note, &note.with_file_name("a.txt"));
    assert!(app.editor.active().unwrap().diff.is_some());
    assert!(footer(&mut app).is_empty());
    assert_eq!(app.scroll_track().bottom(), app.layout.editor.bottom());
    assert_eq!(fs::read(note).unwrap(), b"disk");
}

#[test]
fn same_named_files_and_late_clicks_never_retarget_the_choice() {
    let (mut app, note, source) = comparison("diff-names");
    let first = app.editor.active().unwrap().id;
    let other = note.parent().unwrap().join("src/note.md");
    fs::write(&other, b"other").unwrap();
    app.open_path(&other);
    let second = app.editor.active().unwrap().id;
    conflict(&mut app, &other);
    app.resolve_conflict(ConflictAction::Compare);
    assert_ne!(app.editor.active().unwrap().id, first);
    paint(&mut app);
    let target = *app
        .hits
        .diff
        .entries()
        .find(|(_, target)| matches!(target, DiffTarget::Resolve(_, ConflictAction::KeepMine)))
        .unwrap()
        .1;
    app.activate_tab(app.editor.index_of(first).unwrap());
    app.press_diff(target);
    assert!(app.editor.document(second).unwrap().in_conflict());
    assert!(app.editor.document(source).unwrap().in_conflict());
    let buttons = choices(&mut app);
    press(&mut app, buttons[2]);
    assert_eq!(app.editor.active().unwrap().id, source);
    assert!(!app.editor.document(source).unwrap().in_conflict());
    assert!(app.editor.document(second).unwrap().in_conflict());
}

#[test]
fn late_reload_requires_the_original_comparison_and_the_same_disk_bytes() {
    for closed in [false, true] {
        let (mut app, note, source) = comparison("diff-late");
        let doc = app.editor.active().unwrap();
        let tab = crate::app::diff::ReviewTab {
            id: doc.id,
            revision: doc.revision,
        };
        let read = app
            .editor
            .document(source)
            .unwrap()
            .begin_take_disk_version()
            .unwrap()
            .read();
        if closed {
            app.leave_comparison(tab);
        } else {
            same_stamp(&note, "late");
        }
        app.finish_comparison(tab, source, read, None);
        let draft = app.editor.document(source).unwrap();
        assert!(draft.in_conflict());
        assert_eq!(draft.text().rope().unwrap(), "mine base");
        assert_eq!(
            fs::read(&note).unwrap(),
            if closed { b"disk" } else { b"late" }
        );
        if !closed {
            assert_eq!(footer(&mut app).len(), 1);
        }
    }
}

#[test]
fn narrow_unified_comparison_keeps_the_draft_accessible_after_lossy_reload() {
    let (mut app, note) = open_note("diff-narrow");
    app.run(Command::Insert("mine ".into()));
    let external = b"\xef\xbb\xbfoutside\xff\r\n";
    fs::write(&note, external).unwrap();
    signal(&mut app, &note);
    app.editor.diff_unified = true;
    app.answer_overwrite(app.editor.active().unwrap().id, OverwriteChoice::Compare);
    app.frame.renderer =
        Some(Renderer::offscreen(612.0, 490.0, 1.0, app.palette.frame_bg, None, None).unwrap());
    let buttons = choices(&mut app);
    assert_eq!(buttons[0].y, buttons[2].y);
    assert!(buttons[0].right() < buttons[1].x && buttons[1].right() < buttons[2].x);
    press(&mut app, buttons[0]);
    assert!(app.editor.active().unwrap().readonly);
    assert_eq!(fs::read(&note).unwrap(), external);
    app.run_notice_action();
    assert_eq!(text(&app), "mine base");
}
