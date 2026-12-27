use super::*;
use plinth_editor::DocumentId;
use winit::keyboard::KeyCode;

fn switch(app: &mut App, id: DocumentId) {
    let index = app.editor.index_of(id).unwrap();
    app.activate_tab(index);
    assert_eq!(app.editor.active().unwrap().id, id);
}

fn pair(eol: &str, markdown: bool) -> (App, PathBuf, DocumentId, DocumentId) {
    let src = format!("前文{eol}{eol}");
    let (mut app, dir) = live_editing_doc("audit-switch", &src, &src, |app| {
        app.window.focused = true;
        app.config.ui_animations = Some(false);
        app.config.auto_save = Some(plinth_config::AutoSave::Off);
    });
    let a = app.editor.active().unwrap().id;
    // Make A non-replaceable before opening B, then undo the setup edit.
    Paste("保留").apply(&mut app);
    let path = dir.join(if markdown { "B.md" } else { "B.txt" });
    std::fs::write(&path, &src).unwrap();
    app.open_path(&path);
    paint(&mut app);
    if markdown {
        app.set_preview_mode(PreviewMode::Preview);
        app.start_live_editing();
    }
    settle(&mut app);
    let b = app.editor.active().unwrap().id;
    assert_ne!(a, b);
    assert_eq!(doc_text(&app), src);
    switch(&mut app, a);
    Undo.apply(&mut app);
    settle(&mut app);
    assert_eq!(doc_text(&app), src);
    put_caret(&mut app, &src, true);
    assert!(app.markdown_live());
    (app, dir, a, b)
}

#[test]
fn d10_switch_to_source_and_back_without_frame_ends_heading() {
    for eol in ["\n", "\r\n"] {
        for draw in [true, false] {
            let (mut app, dir, a, b) = pair(eol, false);
            let prefix = format!("前文{eol}{eol}");
            Paste("# 标题").apply(&mut app);
            settle(&mut app);
            assert_eq!(app.draft_heading_start(), Some(prefix.len()));
            let v = app.editor.active().unwrap().history.version();
            switch(&mut app, b);
            assert!(!app.markdown_live());
            assert_eq!(app.draft_heading_start(), None);
            if draw {
                settle(&mut app);
            }
            switch(&mut app, a);
            assert!(app.markdown_live());
            assert_eq!(app.draft_heading_start(), None, "intervening frame={draw}");
            assert_eq!(app.editor.active().unwrap().history.version(), v);
            assert_eq!(doc_text(&app), format!("{prefix}# 标题"));
            Commit("新").apply(&mut app);
            assert_eq!(with_caret(&app), format!("{prefix}# 标题新|"));
            assert_eq!(app.draft_heading_start(), None);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn d10_switch_between_two_editable_notes_cancels_the_old_preedit() {
    for eol in ["\n", "\r\n"] {
        let (mut app, dir, a, b) = pair(eol, true);
        let prefix = format!("前文{eol}{eol}");
        Paste("# 标题").apply(&mut app);
        let version = app.editor.active().unwrap().history.version();
        app.on_ime(Ime::Preedit("pin".into(), Some((3, 3))));
        assert_eq!(app.preedit_at(crate::app::Focus::Editor), "pin");
        switch(&mut app, b);
        assert!(app.markdown_live());
        assert_eq!(app.preedit_at(crate::app::Focus::Editor), "");
        assert_eq!(doc_text(&app), prefix);
        assert_eq!(app.draft_heading_start(), None);
        put_caret(&mut app, &prefix, true);
        Commit("乙").apply(&mut app);
        assert_eq!(with_caret(&app), format!("{prefix}乙|"));
        switch(&mut app, a);
        assert_eq!(doc_text(&app), format!("{prefix}# 标题"));
        assert_eq!(app.editor.active().unwrap().history.version(), version);
        assert_eq!(app.draft_heading_start(), None);
        assert_eq!(app.preedit_at(crate::app::Focus::Editor), "");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn d10_switch_to_source_and_back_does_not_extend_prior_typing() {
    // A slow switch can cross the existing merge timeout. A pass alone
    // does not establish that a document transition sealed the transaction.
    for eol in ["\n", "\r\n"] {
        let (mut app, dir, a, b) = pair(eol, false);
        let prefix = format!("前文{eol}{eol}");
        Character("a", KeyCode::KeyA).apply(&mut app);
        let v = app.editor.active().unwrap().history.version();
        switch(&mut app, b);
        switch(&mut app, a);
        Character("b", KeyCode::KeyB).apply(&mut app);
        assert_eq!(with_caret(&app), format!("{prefix}ab|"));
        Undo.apply(&mut app);
        assert_eq!(with_caret(&app), format!("{prefix}a|"));
        assert_eq!(app.editor.active().unwrap().history.version(), v);
        Redo.apply(&mut app);
        assert_eq!(with_caret(&app), format!("{prefix}ab|"));
        switch(&mut app, b);
        assert_eq!(doc_text(&app), prefix);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn stale_commit_cannot_cross_a_document_and_fresh_input_still_works() {
    for eol in ["\n", "\r\n"] {
        let (mut app, dir, a, b) = pair(eol, true);
        app.on_ime(Ime::Preedit("pin".into(), Some((3, 3))));
        switch(&mut app, a);
        assert_eq!(app.ime.preedit, "pin");
        switch(&mut app, b);
        let rev = app.editor.active().unwrap().revision;
        app.on_ime(Ime::Preedit(String::new(), None));
        app.on_ime(Ime::Commit("拼".into()));
        assert_eq!(app.editor.active().unwrap().revision, rev);
        let prefix = format!("前文{eol}{eol}");
        assert_eq!(doc_text(&app), prefix);
        put_caret(&mut app, &prefix, true);
        app.on_ime(Ime::Commit("好".into()));
        assert_eq!(with_caret(&app), format!("{prefix}好|"));
        switch(&mut app, a);
        assert_eq!(doc_text(&app), prefix);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn leaving_live_preview_cannot_reactivate_a_draft_or_old_composition() {
    let (mut app, dir, _, _) = pair("\n", true);
    Type("# 草稿").apply(&mut app);
    let version = app.editor.active().unwrap().history.version();
    app.on_ime(Ime::Preedit("pin".into(), Some((3, 3))));
    app.set_preview_mode(PreviewMode::Source);
    assert_eq!(app.ime.preedit, "");
    app.set_preview_mode(PreviewMode::Preview);
    app.start_live_editing();
    assert_eq!(app.draft_heading_start(), None);
    assert_eq!(doc_text(&app), "前文\n\n# 草稿");
    assert_eq!(app.editor.active().unwrap().history.version(), version);
    app.on_ime(Ime::Disabled);
    app.on_ime(Ime::Enabled);
    app.on_ime(Ime::Commit("文".into()));
    assert_eq!(doc_text(&app), "前文\n\n# 草稿文");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_new_note_never_receives_an_old_composition() {
    let (mut app, dir, a, _) = pair("\n", true);
    app.on_ime(Ime::Preedit("pin".into(), Some((3, 3))));
    app.new_file();
    assert_ne!(app.editor.active().unwrap().id, a);
    assert_eq!(app.ime.preedit, "");
    let original = doc_text(&app);
    app.on_ime(Ime::Commit("拼".into()));
    assert_eq!(doc_text(&app), original);
    Commit("新").apply(&mut app);
    assert!(doc_text(&app).ends_with('新'));
    switch(&mut app, a);
    assert_eq!(doc_text(&app), "前文\n\n");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn cleared_preedit_cannot_send_the_next_commit_to_another_note() {
    for eol in ["\n", "\r\n"] {
        let prefix = format!("前文{eol}{eol}");
        for draw in [false, true] {
            let (mut app, dir, a, b) = pair(eol, true);
            app.on_ime(Ime::Preedit("pin".into(), Some((3, 3))));
            // winit can clear the visible preedit just before Commit.
            app.on_ime(Ime::Preedit(String::new(), None));
            if draw {
                paint_once(&mut app);
            }
            switch(&mut app, b);
            let d = app.editor.active().unwrap();
            let before = (d.revision, d.history.version(), d.selection);
            app.on_ime(Ime::Commit("拼".into()));
            let d = app.editor.active().unwrap();
            assert_eq!(doc_text(&app), prefix);
            assert_eq!((d.revision, d.history.version(), d.selection), before);
            put_caret(&mut app, &prefix, true);
            app.on_ime(Ime::Commit("新".into()));
            assert_eq!(with_caret(&app), format!("{prefix}新|"));
            switch(&mut app, a);
            assert_eq!(doc_text(&app), prefix);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn source_shortcut_discards_only_the_old_composition_in_both_directions() {
    let (mut app, dir, _, _) = pair("\n", true);
    for mode in [PreviewMode::Source, PreviewMode::Preview] {
        app.on_ime(Ime::Preedit("pin".into(), Some((3, 3))));
        app.run_action(crate::keymap::Action::MarkdownSourceMode);
        assert_eq!(app.editor.active().unwrap().preview_mode(), mode);
        let d = app.editor.active().unwrap();
        let before = (d.revision, d.history.version(), d.selection);
        app.on_ime(Ime::Preedit(String::new(), None));
        app.on_ime(Ime::Commit("拼".into()));
        let d = app.editor.active().unwrap();
        assert_eq!(doc_text(&app), "前文\n\n");
        assert_eq!((d.revision, d.history.version(), d.selection), before);
        Commit("新").apply(&mut app);
        assert!(doc_text(&app).contains('新'));
        Undo.apply(&mut app);
        assert_eq!(doc_text(&app), "前文\n\n");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn clearing_a_candidate_alone_is_not_a_document_switch() {
    let (mut app, dir, a, b) = pair("\n", true);
    app.on_ime(Ime::Preedit("pin".into(), Some((3, 3))));
    app.on_ime(Ime::Preedit(String::new(), None));
    switch(&mut app, a);
    settle(&mut app);
    app.on_ime(Ime::Commit("拼".into()));
    assert_eq!(with_caret(&app), "前文\n\n拼|");
    // A subsequent switch must not consume fresh direct input.
    switch(&mut app, b);
    put_caret(&mut app, "前文\n\n", true);
    app.on_ime(Ime::Commit("乙".into()));
    assert_eq!(with_caret(&app), "前文\n\n乙|");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_candidate_cannot_move_between_the_find_field_and_a_note() {
    use crate::app::Focus;
    let (mut app, dir, _, _) = pair("\n", true);
    for (from, to) in [
        (Focus::Search, Focus::Editor),
        (Focus::Editor, Focus::Search),
    ] {
        app.focus = from;
        app.on_ime(Ime::Preedit("pin".into(), Some((3, 3))));
        app.on_ime(Ime::Preedit(String::new(), None));
        app.focus = to;
        app.on_ime(Ime::Commit("拼".into()));
        assert_eq!(doc_text(&app), "前文\n\n");
        assert_eq!(app.bars.find.input.text(), "");
    }
    app.on_ime(Ime::Preedit("xin".into(), Some((3, 3))));
    app.on_ime(Ime::Preedit(String::new(), None));
    app.on_ime(Ime::Commit("新".into()));
    assert_eq!(app.bars.find.input.text(), "新");
    assert_eq!(doc_text(&app), "前文\n\n");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn returning_to_the_same_text_after_a_replacement_does_not_reuse_a_candidate() {
    let (mut app, dir, _, _) = pair("\n", true);
    let original = with_caret(&app);
    let first = app.editor.active().unwrap().revision;
    app.on_ime(Ime::Preedit("pin".into(), Some((3, 3))));
    app.on_ime(Ime::Preedit(String::new(), None));
    Paste("改").apply(&mut app);
    Undo.apply(&mut app);
    assert_eq!(with_caret(&app), original);
    let later = app.editor.active().unwrap().revision;
    assert_ne!(later, first);
    app.on_ime(Ime::Commit("拼".into()));
    assert_eq!(with_caret(&app), original);
    assert_eq!(app.editor.active().unwrap().revision, later);
    app.on_ime(Ime::Commit("新".into()));
    assert_eq!(with_caret(&app), "前文\n\n新|");
    std::fs::remove_dir_all(dir).unwrap();
}
