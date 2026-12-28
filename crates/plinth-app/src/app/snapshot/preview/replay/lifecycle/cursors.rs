//! 中文输入要留在开始组字时的全部选区，不能只核对主光标。
use super::*;
use plinth_core::Selection;

fn note(live: bool) -> (App, PathBuf) {
    let (mut app, dir) = live_editing_doc("ime-cursors", "甲乙丙丁", "甲乙丙", |app| {
        app.config.ui_animations = Some(false);
        app.window.focused = true;
    });
    if !live {
        app.set_preview_mode(PreviewMode::Source);
    }
    app.editor
        .active_mut()
        .unwrap()
        .set_selections(vec![Selection::point(1), Selection::point(3)], 1);
    (app, dir)
}

#[test]
fn changing_only_secondary_cursors_rejects_the_old_composition() {
    for live in [false, true] {
        for clear in [false, true] {
            let (mut app, dir) = note(live);
            let primary = app.editor.active().unwrap().selection;
            let revision = app.editor.active().unwrap().revision;
            Preedit("pin").apply(&mut app);
            if clear {
                Preedit("").apply(&mut app);
            }
            assert!(app.remove_secondary_cursors());
            assert_eq!(app.editor.active().unwrap().selection, primary);
            ImeCommit("拼").apply(&mut app);
            assert_eq!(doc_text(&app), "甲乙丙丁");
            assert_eq!(app.editor.active().unwrap().revision, revision);
            Commit("新").apply(&mut app);
            assert_eq!(with_caret(&app), "甲乙丙新|丁");
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn unchanged_secondary_cursors_receive_one_commit_and_undo_together() {
    for live in [false, true] {
        let (mut app, dir) = note(live);
        Preedit("pin").apply(&mut app);
        Preedit("").apply(&mut app);
        ImeCommit("拼").apply(&mut app);
        assert_eq!(doc_text(&app), "甲拼乙丙拼丁");
        Undo.apply(&mut app);
        assert_eq!(doc_text(&app), "甲乙丙丁");
        let doc = app.editor.active().unwrap();
        assert_eq!(doc.selection, Selection::point(3));
        assert_eq!(doc.extra_selections(), &[Selection::point(1)]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn toggling_a_secondary_caret_off_and_back_does_not_restore_a_candidate() {
    for live in [false, true] {
        let (mut app, dir) = note(live);
        let original = app.editor.active().unwrap().selections();
        Preedit("pin").apply(&mut app);
        Preedit("").apply(&mut app);
        app.toggle_cursor(1);
        assert!(!app.editor.active().unwrap().has_cursors());
        app.step_cursors(false);
        assert_eq!(app.editor.active().unwrap().selections(), original);
        ImeCommit("拼").apply(&mut app);
        assert_eq!(doc_text(&app), "甲乙丙丁");
        Commit("新").apply(&mut app);
        assert_eq!(doc_text(&app), "甲新乙丙新丁");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn changing_one_range_with_the_same_number_of_cursors_cannot_take_a_commit() {
    for live in [false, true] {
        let (mut app, dir) = note(live);
        Preedit("pin").apply(&mut app);
        Preedit("").apply(&mut app);
        // 宿主换了副选区，未另行通知输入法，写入之前也要再次核对。
        app.editor
            .active_mut()
            .unwrap()
            .set_selections(vec![Selection::new(2, 0), Selection::point(3)], 1);
        ImeCommit("拼").apply(&mut app);
        assert_eq!(doc_text(&app), "甲乙丙丁");
        assert_eq!(
            app.editor.active().unwrap().extra_selections(),
            &[Selection::new(2, 0)]
        );
        Commit("新").apply(&mut app);
        assert_eq!(doc_text(&app), "新丙新丁");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn explicit_save_can_map_all_composing_carets_past_trimmed_whitespace() {
    for live in [false, true] {
        let (mut app, dir) =
            live_editing_doc("ime-save-cursors", "甲 \n乙丙", "甲 \n乙", |app| {
                app.window.focused = true;
                app.config.ui_animations = Some(false);
                app.config.trim_trailing_whitespace = Some(true);
                app.config.insert_final_newline = Some(true);
            });
        if !live {
            app.set_preview_mode(PreviewMode::Source);
        }
        app.editor
            .active_mut()
            .unwrap()
            .set_selections(vec![Selection::point(1), Selection::point(4)], 1);
        Preedit("pin").apply(&mut app);
        app.save_active();
        app.wait_for_saves();
        assert_eq!(doc_text(&app), "甲\n乙丙\n");
        assert_eq!(app.ime.preedit, "pin");
        Preedit("").apply(&mut app);
        ImeCommit("拼").apply(&mut app);
        assert_eq!(doc_text(&app), "甲拼\n乙拼丙\n");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
