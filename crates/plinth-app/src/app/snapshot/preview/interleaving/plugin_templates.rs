//! Visual carets can share a source offset. Check the resulting Markdown as well as undo.
use super::*;
use crate::keymap::Action;
use plinth_core::Selection;

fn verify_edit(app: &mut App, original: &str, expected: &str, marker: &str) {
    let caret = Selection::point(expected[..expected.find(marker).unwrap()].chars().count());
    assert_eq!(doc_text(app), expected);
    assert_eq!(app.editor.active().unwrap().selection, caret);
    assert!(app.run_action(Action::Undo));
    assert_eq!(doc_text(app), original);
    assert!(app.run_action(Action::Redo));
    assert_eq!(doc_text(app), expected);
    assert_eq!(app.editor.active().unwrap().selection, caret);
}

#[test]
fn plugin_template_materializes_a_virtual_paragraph_in_one_edit() {
    for eol in ["\n", "\r\n"] {
        let source = format!("正文{eol}{eol}上段");
        let (mut app, _) = live_doc("template-tail", &source);
        let laid = app.preview.markdown.session.layout.as_ref().unwrap();
        let below = (
            laid.column_bounds().0 + 10.,
            app.preview.markdown.area.y + laid.height() + 20.,
        );
        super::click(&mut app, below);
        settle(&mut app);
        assert!(app.virtual_tail_active());
        app.insert_plugin_template("内容🙂{{cursor}}尾");
        verify_edit(
            &mut app,
            &source,
            &format!("{source}{eol}{eol}内容🙂尾"),
            "尾",
        );
    }
}

#[test]
fn plugin_template_fills_the_chosen_missing_column_and_escapes_cell_text() {
    for eol in ["\n", "\r\n"] {
        let source = format!("| A | B | C |{eol}|---|---|---|{eol}| 雨棚 |");
        let (mut app, _) = live_doc("template-column", &source);
        put_caret(&mut app, "雨棚", false);
        named_key(&mut app, NamedKey::Tab);
        settle(&mut app);
        let second = app.plugin_template_target();
        named_key(&mut app, NamedKey::Tab);
        settle(&mut app);
        assert_eq!(app.selected_missing_cell().unwrap().position, (1, 2));
        let third = app.plugin_template_target();
        app.insert_plugin_template("问|答\n🙂{{cursor}}结束");
        verify_edit(
            &mut app,
            &source,
            &format!("{source}  | 问\\|答<br>🙂结束 |"),
            "结束",
        );
        assert_ne!(second, third);
    }
}

#[test]
fn plugin_template_cannot_partially_apply_yaml_across_two_cells() {
    let source = "| A | B |\n|---|---|\n| 甲 | 乙 |";
    let (mut app, _dir) = live_doc("template-range", source);
    let from = source.chars().position(|ch| ch == '甲').unwrap();
    app.editor.active_mut().unwrap().selection = Selection::new(from, from + 5);
    settle(&mut app);
    let before = app.plugin_template_target();
    app.insert_plugin_template("---\ntitle: Test\n---\n\n问|答");
    assert_eq!(doc_text(&app), source);
    assert_eq!(app.plugin_template_target(), before);
}

#[test]
fn plugin_template_preserves_two_cells_while_an_earlier_edit_is_unparsed() {
    // A change above the table puts its ownership outside the local parse budget.
    let tail = "长文".repeat(3_000);
    let source = format!("引言\n\n| A | B |\n|---|---|\n| 甲 | 乙 |\n\n{tail}");
    let (mut app, _dir) = live_editing_doc("template-late-table", &source, "引言", |_| {});
    let _held = app.preview.markdown.session.parsed.clone().unwrap();
    app.preview.markdown.background_only = true;
    app.on_ime(Ime::Commit("新".into()));
    app.advance_markdown();
    let before = doc_text(&app);
    assert!(before.starts_with("引言新\n"));
    let from = before.chars().position(|ch| ch == '甲').unwrap();
    app.editor.active_mut().unwrap().selection = Selection::new(from, from + 5);
    let doc = app.editor.active().unwrap();
    assert!(!app.preview.markdown.is_checked(doc));
    assert!(app.live_leaf().unwrap().kind.is_table());
    let version = doc.history.version();
    let target = app.plugin_template_target().unwrap();
    assert!(app.can_insert_plugin_template());
    app.insert_plugin_template("---\ntitle: Test\n---\n\n替换");
    let after = doc_text(&app);
    assert!(after.contains("| 甲 | 乙 |"));
    assert!(after == before);
    assert!(
        !app.preview
            .markdown
            .is_checked(app.editor.active().unwrap())
    );
    app.insert_plugin_template("替换");
    assert!(doc_text(&app) == before);
    assert_eq!(app.plugin_template_target().unwrap(), target);
    assert_eq!(app.editor.active().unwrap().history.version(), version);
}

#[test]
fn plugin_template_in_existing_cell_preserves_table_and_yaml_in_one_edit() {
    let source = "| A | B |\n|---|---|\n| 甲 | 乙 |";
    let (mut app, _) = live_doc("template-cell", source);
    put_caret(&mut app, "甲", true);
    app.insert_plugin_template("---\ntitle: Test\n---\n\n问|答{{cursor}}\n下");
    let expected = "---\ntitle: Test\n---\n\n| A | B |\n|---|---|\n| 甲问\\|答<br>下 | 乙 |";
    verify_edit(&mut app, source, expected, "<br>");
}

#[test]
fn plugin_template_keeps_identical_yaml_across_a_reverse_source_selection() {
    for eol in ["\n", "\r\n"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("note.md");
        let header = format!("---{eol}title: 笔记{eol}---{eol}");
        let original = format!("{header}正文");
        std::fs::write(&path, &original).unwrap();
        let mut app = blank_app(false);
        app.open_path(&path);
        app.set_preview_mode(PreviewMode::Source);
        let start = header.chars().count();
        let reverse = Selection::new(start + 1, 2);
        app.editor.active_mut().unwrap().selection = reverse;

        let before = app.plugin_template_target().unwrap();
        let version = app.editor.active().unwrap().history.version();
        app.insert_plugin_template("---\ntitle: 笔记\n---\n\n{{cursor}}");
        assert_eq!(doc_text(&app), original);
        assert_eq!(app.plugin_template_target().unwrap(), before);
        assert_eq!(app.editor.active().unwrap().history.version(), version);

        app.insert_plugin_template("---\ntitle: 笔记\n---\n\n甲🙂{{cursor}}乙");
        let expected = format!("{header}甲🙂乙文");
        let caret = Selection::point(start + 2);
        assert_eq!(doc_text(&app), expected);
        assert_eq!(app.editor.active().unwrap().selection, caret);
        assert!(app.run_action(Action::Undo));
        assert_eq!(doc_text(&app), original);
        assert_eq!(app.editor.active().unwrap().selection, reverse);
        assert!(app.run_action(Action::Redo));
        assert_eq!(doc_text(&app), expected);
        assert_eq!(app.editor.active().unwrap().selection, caret);

        assert!(app.run_action(Action::Undo));
        let before = app.plugin_template_target().unwrap();
        app.insert_plugin_template("---\ntags: [broken\n---\n\n不应插入");
        assert_eq!(doc_text(&app), original);
        assert_eq!(app.plugin_template_target().unwrap(), before);
        assert_eq!(app.editor.active().unwrap().history.version(), version);
    }
}

#[test]
fn plugin_template_preserves_unchanged_yaml_across_a_source_selection() {
    for eol in ["\n", "\r\n"] {
        let header = format!("---{eol}title: 笔记{eol}---{eol}");
        let original = format!("{header}正文");
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("note.md");
        std::fs::write(&path, &original).unwrap();
        let body = header.chars().count();
        for (anchor, rest) in [(3, "正文"), (body + 1, "文")] {
            let mut app = blank_app(false);
            app.open_path(&path);
            app.set_preview_mode(PreviewMode::Source);
            let selection = Selection::new(anchor, 0);
            app.editor.active_mut().unwrap().selection = selection;
            app.insert_plugin_template("---\ntitle: 笔记\n---\n\n甲🙂{{cursor}}乙");
            let expected = format!("{header}甲🙂乙{rest}");
            let caret = Selection::point(body + 2);
            assert_eq!(doc_text(&app), expected);
            assert_eq!(app.editor.active().unwrap().selection, caret);

            assert!(app.run_action(Action::Undo));
            assert_eq!(doc_text(&app), original);
            assert_eq!(app.editor.active().unwrap().selection, selection);
            let before = app.plugin_template_target().unwrap();
            app.insert_plugin_template("---\ntitle: 笔记\n---\n\n{{cursor}}");
            assert_eq!(app.plugin_template_target().unwrap(), before);
            assert_eq!(doc_text(&app), original);
            assert!(app.run_action(Action::Redo));
            assert_eq!(doc_text(&app), expected);
            assert_eq!(app.editor.active().unwrap().selection, caret);
        }
    }
}
