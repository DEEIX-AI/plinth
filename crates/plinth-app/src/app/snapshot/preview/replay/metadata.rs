//! 正文以外的操作也要核对原文、选区方向、下一键和历史边界。

use super::*;
use crate::app::workspace::templates::TemplateEntry;
use plinth_core::Selection;

mod fields;

fn setup(app: &mut App) {
    app.window.focused = true;
    app.config.ui_animations = Some(false);
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
}

fn template(source: &str, body: &str) -> (App, PathBuf, TemplateEntry) {
    let root = empty_folder("writing-from-template");
    let note = root.join("LIVE.md");
    let rel_path = ".templates/例子.md";
    let path = root.join(rel_path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, body).unwrap();
    std::fs::write(&note, source).unwrap();
    let mut app = blank_app(false);
    setup(&mut app);
    app.open_path(&root);
    app.open_path(&note);
    app.set_preview_mode(PreviewMode::Preview);
    app.start_live_editing();
    settle(&mut app);
    assert!(app.markdown_live());
    (
        app,
        root,
        TemplateEntry {
            name: "例子".into(),
            rel_path: rel_path.into(),
            path,
        },
    )
}

const FRONT: &str = "---\n作者: 茶\n语言: 中文\n---\n\n正文\n\n";
const TAB: Action = Key(NamedKey::Tab);
const TABLE: &str = "| A | B | C |\n|---|---|---|\n| 雨棚 |\n| 灯架 | 10 | 小宁 |\n";

#[test]
fn empty_template_preserves_revision_history_and_selection() {
    let (mut app, dir, entry) = template("甲乙丙", "{{cursor}}");
    let selected = Selection::new(2, 1);
    app.editor.active_mut().unwrap().selection = selected;
    let before = app.edit_evidence();
    let applied = app.insert_template_into_active(&entry);
    assert_eq!(doc_text(&app), "甲乙丙");
    assert!(!applied);
    assert_eq!(app.editor.active().unwrap().selection, selected);
    assert_eq!(app.edit_evidence(), before);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn template_with_only_properties_preserves_selected_prose() {
    let original = "甲乙丙";
    let (mut app, dir, entry) = template(original, "---\n作者: 甲\n---\n");
    let selected = Selection::new(2, 1);
    app.editor.active_mut().unwrap().selection = selected;
    assert!(app.insert_template_into_active(&entry));
    let text = doc_text(&app);
    assert!(text.contains("作者:"), "{text:?}");
    assert!(text.ends_with(original), "{text:?}");
    let start = text.chars().count() - 3;
    assert_eq!(
        app.editor.active().unwrap().selection,
        Selection::new(start + 2, start + 1)
    );
    Undo.apply(&mut app);
    assert_eq!(doc_text(&app), original);
    assert_eq!(app.editor.active().unwrap().selection, selected);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn template_with_text_undo_restores_a_reverse_selection() {
    for front in ["", "---\n作者: 茶\n---\n\n"] {
        let (mut app, dir, entry) = template("甲乙丙丁", &format!("{front}中{{{{cursor}}}}文"));
        let selected = Selection::new(3, 1);
        app.editor.active_mut().unwrap().selection = selected;
        assert!(app.insert_template_into_active(&entry));
        let after = with_caret(&app);
        assert!(after.ends_with("甲中|文丁"), "{after:?}");
        Undo.apply(&mut app);
        assert_eq!(doc_text(&app), "甲乙丙丁");
        assert_eq!(app.editor.active().unwrap().selection, selected);
        Redo.apply(&mut app);
        assert_eq!(with_caret(&app), after);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn template_replaces_a_selected_rule_once_and_undo_recovers_the_kind() {
    let (mut app, dir, entry) = template("甲\n\n---\n\n乙", "丙");
    set_caret(&mut app, "甲", true);
    Key(NamedKey::ArrowDown).apply(&mut app);
    assert!(
        app.edit_evidence().rule_selected(),
        "{:?}",
        app.edit_evidence()
    );
    let before = app.settlements();
    assert!(app.insert_template_into_active(&entry));
    assert_eq!(doc_text(&app), "甲\n\n丙\n\n乙");
    assert_eq!(app.settlements().commits, before.commits + 1);
    Undo.apply(&mut app);
    assert!(app.edit_evidence().rule_selected());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn template_never_pastes_a_body_into_folded_yaml() {
    let (mut app, dir, entry) = template(FRONT, "文{{cursor}}本");
    let selection = Selection::point(8);
    app.editor.active_mut().unwrap().selection = selection;
    assert!(app.property_body_start().is_some());
    assert!(app.insert_template_into_active(&entry));
    assert_eq!(with_caret(&app), FRONT.replace("正文", "文|本正文"));
    Undo.apply(&mut app);
    assert_eq!(doc_text(&app), FRONT);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_template_in_a_properties_only_note_starts_a_real_body() {
    for head in [
        "---\n语言: 中文\n---",
        "---\n语言: 中文\n---\n",
        "---\n语言: 中文\n---\n\n",
    ] {
        for eol in ["\n", "\r\n"] {
            let original = head.replace('\n', eol);
            for add in [false, true] {
                let header = if add { "---\n作者: 茶\n---\n\n" } else { "" };
                let (mut app, dir, entry) =
                    template(&original, &format!("{header}甲{{{{cursor}}}}乙"));
                app.editor.active_mut().unwrap().selection = Selection::point(0);
                assert!(app.insert_template_into_active(&entry));
                let after = with_caret(&app);
                assert!(
                    after.ends_with(&"---\n\n甲|乙".replace('\n', eol)),
                    "{after:?}"
                );
                assert!(after.contains("语言: 中文"));
                assert_eq!(after.contains("作者: 茶"), add);
                Undo.apply(&mut app);
                assert_eq!(doc_text(&app), original);
                std::fs::remove_dir_all(dir).unwrap();
            }
        }
    }
}

#[test]
fn template_in_a_table_encodes_the_cell_and_relocates_the_unicode_cursor() {
    let source = "| 名 | 称 |\r\n| --- | --- |\r\n| 甲 | 乙 |\r\n";
    let (mut app, dir, entry) = template(source, "茶|叶\n{{cursor}}汁");
    set_caret(&mut app, "| 甲", true);
    assert!(app.insert_template_into_active(&entry));
    let expected = source.replace('甲', "甲茶\\|叶<br>|汁");
    assert_eq!(with_caret(&app), expected);
    Undo.apply(&mut app);
    assert_eq!(doc_text(&app), source);
    Redo.apply(&mut app);
    assert_eq!(with_caret(&app), expected);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_template_in_a_missing_cell_fills_once_and_undo_restores_the_row() {
    let (mut app, dir, entry) = template(TABLE, "---\n语言: 中文\n---\n\n甲|{{cursor}}乙");
    set_caret(&mut app, "雨棚", true);
    TAB.apply(&mut app);
    settle(&mut app);
    assert!(app.selected_missing_cell().is_some());
    assert!(app.insert_template_into_active(&entry));
    let expected =
        format!("---\n语言: 中文\n---\n\n{TABLE}").replace("| 雨棚 |", "| 雨棚 | 甲\\||乙 |");
    assert_eq!(with_caret(&app), expected);
    assert!(app.active_table_selection().is_none());
    Undo.apply(&mut app);
    assert_eq!(doc_text(&app), TABLE);
    Redo.apply(&mut app);
    assert_eq!(with_caret(&app), expected);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn template_cannot_overwrite_two_cells_and_change_the_header_on_failure() {
    let source = "| 名 | 称 |\n| --- | --- |\n| 甲 | 乙 |\n";
    let (mut app, dir, entry) = template(source, "---\n作者: 茶\n---\n\n一");
    let from = source[..source.find('甲').unwrap()].chars().count();
    let sel = Selection::new(from + 5, from);
    app.editor.active_mut().unwrap().selection = sel;
    let before = app.edit_evidence();
    let applied = app.insert_template_into_active(&entry);
    assert_eq!(doc_text(&app), source);
    assert!(!applied);
    assert_eq!(app.editor.active().unwrap().selection, sel);
    assert_eq!(app.edit_evidence(), before);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_template_with_one_cursor_must_not_drop_another_selection() {
    let (mut app, dir, entry) = template("甲乙丙丁戊", "---\n作者: 茶\n---\n\n字{{cursor}}");
    app.editor
        .active_mut()
        .unwrap()
        .set_selections(vec![Selection::new(2, 1), Selection::point(4)], 0);
    let saved = app.editor.active().unwrap().selections();
    let before = app.edit_evidence();
    assert!(!app.insert_template_into_active(&entry));
    assert_eq!(doc_text(&app), "甲乙丙丁戊");
    assert_eq!(app.editor.active().unwrap().selections(), saved);
    assert_eq!(app.edit_evidence(), before);
    std::fs::remove_dir_all(dir).unwrap();
}
