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
        app.insert_plugin_template("追问🙂{{cursor}}答");
        verify_edit(
            &mut app,
            &source,
            &format!("{source}{eol}{eol}追问🙂答"),
            "答",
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
fn plugin_template_in_existing_cell_preserves_table_and_yaml_in_one_edit() {
    let source = "| A | B |\n|---|---|\n| 甲 | 乙 |";
    let (mut app, _) = live_doc("template-cell", source);
    put_caret(&mut app, "甲", true);
    app.insert_plugin_template("---\ntitle: Test\n---\n\n问|答{{cursor}}\n下");
    let expected = "---\ntitle: Test\n---\n\n| A | B |\n|---|---|\n| 甲问\\|答<br>下 | 乙 |";
    verify_edit(&mut app, source, expected, "<br>");
}
