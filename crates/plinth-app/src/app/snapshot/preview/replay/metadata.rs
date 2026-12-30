//! 正文以外的操作也要核对原文、选区方向、下一键和历史边界。

use super::*;
use crate::app::workspace::templates::TemplateEntry;
use plinth_core::Selection;

mod fields;

fn template(source: &str, body: &str) -> (App, CaseDir, TemplateEntry) {
    let root = CaseDir::empty("writing-from-template");
    let note = root.file("LIVE.md");
    let rel_path = ".templates/例子.md";
    let path = root.file(rel_path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, body).unwrap();
    std::fs::write(&note, source).unwrap();
    let mut app = blank_app(false);
    manual_save(&mut app);
    app.open_path(root.path());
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
    let (mut app, _dir, entry) = template("甲乙丙", "{{cursor}}");
    let selected = Selection::new(2, 1);
    app.editor.active_mut().unwrap().selection = selected;
    let before = app.edit_evidence();
    let applied = app.insert_template_into_active(&entry);
    assert_eq!(doc_text(&app), "甲乙丙");
    assert!(!applied);
    assert_eq!(app.replay_doc().selection, selected);
    assert_eq!(app.edit_evidence(), before);
}

#[test]
fn template_with_only_properties_preserves_selected_prose() {
    let original = "甲乙丙";
    let (mut app, _dir, entry) = template(original, "---\n作者: 甲\n---\n");
    let selected = Selection::new(2, 1);
    app.editor.active_mut().unwrap().selection = selected;
    assert!(app.insert_template_into_active(&entry));
    let text = doc_text(&app);
    assert!(text.contains("作者:"), "{text:?}");
    assert!(text.ends_with(original), "{text:?}");
    let start = text.chars().count() - 3;
    assert_eq!(
        app.replay_doc().selection,
        Selection::new(start + 2, start + 1)
    );
    Undo.apply(&mut app);
    assert_eq!(doc_text(&app), original);
    assert_eq!(app.replay_doc().selection, selected);
}

#[test]
fn template_with_text_undo_restores_a_reverse_selection() {
    for front in ["", "---\n作者: 茶\n---\n\n"] {
        let (mut app, _dir, entry) = template("甲乙丙丁", &format!("{front}中{{{{cursor}}}}文"));
        let selected = Selection::new(3, 1);
        app.editor.active_mut().unwrap().selection = selected;
        assert!(app.insert_template_into_active(&entry));
        let after = with_caret(&app);
        assert!(after.ends_with("甲中|文丁"), "{after:?}");
        Undo.apply(&mut app);
        assert_eq!(doc_text(&app), "甲乙丙丁");
        assert_eq!(app.replay_doc().selection, selected);
        Redo.apply(&mut app);
        assert_eq!(with_caret(&app), after);
    }
}

#[test]
fn template_replaces_a_selected_rule_once_and_undo_recovers_the_kind() {
    let (mut app, _dir, entry) = template("甲\n\n---\n\n乙", "丙");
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
}

#[test]
fn template_never_pastes_a_body_into_folded_yaml() {
    let (mut app, _dir, entry) = template(FRONT, "文{{cursor}}本");
    let selection = Selection::point(8);
    app.editor.active_mut().unwrap().selection = selection;
    assert!(app.property_body_start().is_some());
    assert!(app.insert_template_into_active(&entry));
    assert_eq!(with_caret(&app), FRONT.replace("正文", "文|本正文"));
    Undo.apply(&mut app);
    assert_eq!(doc_text(&app), FRONT);
}

#[test]
fn a_template_in_a_properties_only_note_starts_a_real_body() {
    for head in [
        "---\n语言: 中文\n---",
        "---\n语言: 中文\n---\n",
        "---\n语言: 中文\n---\n\n",
    ] {
        for eol in ENDINGS {
            let original = head.replace('\n', eol);
            for add in [false, true] {
                let header = if add { "---\n作者: 茶\n---\n\n" } else { "" };
                let (mut app, _dir, entry) =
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
            }
        }
    }
}

#[test]
fn template_in_a_table_encodes_the_cell_and_relocates_the_unicode_cursor() {
    let source = "| 名 | 称 |\r\n| --- | --- |\r\n| 甲 | 乙 |\r\n";
    let (mut app, _dir, entry) = template(source, "茶|叶\n{{cursor}}汁");
    set_caret(&mut app, "| 甲", true);
    assert!(app.insert_template_into_active(&entry));
    let expected = source.replace('甲', "甲茶\\|叶<br>|汁");
    assert_eq!(with_caret(&app), expected);
    Undo.apply(&mut app);
    assert_eq!(doc_text(&app), source);
    Redo.apply(&mut app);
    assert_eq!(with_caret(&app), expected);
}

#[test]
fn a_template_in_a_missing_cell_fills_once_and_undo_restores_the_row() {
    let (mut app, _dir, entry) = template(TABLE, "---\n语言: 中文\n---\n\n甲|{{cursor}}乙");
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
}

#[test]
fn template_cannot_overwrite_two_cells_and_change_the_header_on_failure() {
    let source = "| 名 | 称 |\n| --- | --- |\n| 甲 | 乙 |\n";
    let (mut app, _dir, entry) = template(source, "---\n作者: 茶\n---\n\n一");
    let from = source[..source.find('甲').unwrap()].chars().count();
    let sel = Selection::new(from + 5, from);
    app.editor.active_mut().unwrap().selection = sel;
    let before = app.edit_evidence();
    let applied = app.insert_template_into_active(&entry);
    assert_eq!(doc_text(&app), source);
    assert!(!applied);
    assert_eq!(app.replay_doc().selection, sel);
    assert_eq!(app.edit_evidence(), before);
}

#[test]
fn a_template_with_one_cursor_must_not_drop_another_selection() {
    let (mut app, _dir, entry) = template("甲乙丙丁戊", "---\n作者: 茶\n---\n\n字{{cursor}}");
    app.editor
        .active_mut()
        .unwrap()
        .set_selections(vec![Selection::new(2, 1), Selection::point(4)], 0);
    let saved = app.replay_doc().selections();
    let before = app.edit_evidence();
    assert!(!app.insert_template_into_active(&entry));
    assert_eq!(doc_text(&app), "甲乙丙丁戊");
    assert_eq!(app.replay_doc().selections(), saved);
    assert_eq!(app.edit_evidence(), before);
}

#[test]
fn a_just_added_header_is_protected_before_the_parser_returns() {
    for eol in ENDINGS {
        let original = format!("写作{eol}");
        let (mut app, _dir, entry) = template(&original, "---\n作者: 茶\n---\n");
        app.editor.active_mut().unwrap().selection = Selection::point(0);
        let old = app.preview.markdown.session.parsed.clone().unwrap();
        app.preview.markdown.background_only = true;
        assert!(app.insert_template_into_active(&entry));
        let prefix = "---\n作者: 茶\n---\n\n".replace('\n', eol);
        assert_eq!(with_caret(&app), format!("{prefix}|{original}"));
        app.advance_markdown();
        assert!(!app.parse_is_current());
        let revision = app.replay_doc().revision;
        Key(NamedKey::Backspace).apply(&mut app);
        let after_backspace = with_caret(&app);
        let unchanged = app.replay_doc().revision;
        Type("字").apply(&mut app);
        assert_eq!(with_caret(&app), format!("{prefix}字|{original}"));
        Undo.apply(&mut app);
        assert_eq!(after_backspace, format!("{prefix}|{original}"));
        assert_eq!(unchanged, revision);
        assert_eq!(with_caret(&app), format!("{prefix}|{original}"));
        assert_eq!(app.property_body_start(), Some(prefix.chars().count()));
        Undo.apply(&mut app);
        assert_eq!(doc_text(&app), original);
        assert_eq!(app.property_body_start(), None);
        Redo.apply(&mut app);
        assert_eq!(app.property_body_start(), Some(prefix.chars().count()));
        drop(old);
        settle(&mut app);
        assert_parsed_matches_full(&app);
    }
}

#[test]
fn a_template_checks_the_current_table_even_without_a_painted_table() {
    let long = "正文".repeat(plinth_richtext::mapping::COMMAND_PARSE_BYTES / 4);
    let prefix = format!("{long}\n\n");
    let suffix = format!("\n{long}\n");
    for (before, after) in [("", ""), ("", suffix.as_str()), (prefix.as_str(), "")] {
        for row in ["| 甲 | 乙 |", "甲"] {
            let source = format!("{before}| 名 | 称 |\n| --- | ---x |\n{row}\n{after}");
            let original = source.as_str();
            let (mut app, _dir, entry) = template(original, "茶|{{cursor}}叶");
            let old = app.preview.markdown.session.parsed.clone().unwrap();
            app.preview.markdown.background_only = true;
            set_caret(&mut app, "---x", true);
            Key(NamedKey::Backspace).apply(&mut app);
            assert_eq!(doc_text(&app), original.replace("---x", "---"));
            app.advance_markdown();
            set_caret(&mut app, "甲", true);
            assert!(app.insert_template_into_active(&entry));
            assert_eq!(
                with_caret(&app),
                original.replace("---x", "---").replace("甲", "甲茶\\||叶")
            );
            drop(old);
            settle(&mut app);
            assert_parsed_matches_full(&app);
            Undo.apply(&mut app);
            assert_eq!(doc_text(&app), original.replace("---x", "---"));
            Redo.apply(&mut app);
            assert_eq!(
                with_caret(&app),
                original.replace("---x", "---").replace('甲', "甲茶\\||叶")
            );
        }
    }
}

#[test]
fn a_template_after_typing_in_a_long_table_keeps_the_same_cell_while_parsing() {
    let row = format!("| {} | 0 |\n", "字".repeat(20));
    let rows = 1 + plinth_richtext::mapping::COMMAND_PARSE_BYTES / row.len();
    let prefix = format!("| A | B |\n|---|---|\n{}", row.repeat(rows));
    let original = format!("{prefix}| 甲 | 乙 |\n");
    for delayed in [false, true] {
        let (mut app, _dir, entry) = template(&original, "茶|{{cursor}}叶\n末");
        set_caret(&mut app, "甲", true);
        let old = delayed.then(|| app.preview.markdown.session.parsed.clone().unwrap());
        app.preview.markdown.background_only = delayed;
        Commit("新").apply(&mut app);
        if delayed {
            app.advance_markdown();
        } else {
            settle(&mut app);
        }
        assert_eq!(app.parse_is_current(), !delayed);
        let last_row = |app: &App| with_caret(app).strip_prefix(&prefix).unwrap().to_owned();
        assert_eq!(last_row(&app), "| 甲新| | 乙 |\n");
        assert!(app.insert_template_into_active(&entry));
        let expected = "| 甲新茶\\||叶<br>末 | 乙 |\n";
        assert_eq!(last_row(&app), expected, "delayed={delayed}");
        Undo.apply(&mut app);
        assert_eq!(last_row(&app), "| 甲新| | 乙 |\n");
        Redo.apply(&mut app);
        assert_eq!(last_row(&app), expected);
        drop(old);
    }
}

#[test]
fn a_template_leaves_both_yaml_and_cells_alone_when_table_ownership_is_unknown() {
    let row = "| 左 | 右 |\n";
    let rows = 1 + plinth_richtext::mapping::COMMAND_PARSE_BYTES / row.len();
    let source = format!("| A | B |\n|---|---|\n{}| 甲 | 乙 |\n", row.repeat(rows));
    let (mut app, _dir, entry) = template(&source, "---\ntitle: T\n---\n\n茶|叶");
    set_caret(&mut app, "甲", true);
    let old = app.preview.markdown.session.parsed.clone().unwrap();
    app.preview.markdown.background_only = true;
    Commit("新").apply(&mut app);
    app.advance_markdown();
    assert!(!app.parse_is_current());
    // 另一格也有尚未核对的修改，先保留原稿和选区，不能单独写入属性。
    set_caret(&mut app, "乙", true);
    Commit("二").apply(&mut app);
    app.advance_markdown();
    let before = app.edit_evidence();
    assert!(!app.insert_template_into_active(&entry));
    assert_eq!(app.edit_evidence(), before);
    let text = "茶|叶\n末";
    Clipboard(text).apply(&mut app);
    assert_eq!(app.edit_evidence(), before);
    assert!(doc_text(&app).ends_with("| 甲新 | 乙二 |\n"));
    drop(old);
    settle(&mut app);
    assert!(app.insert_template_into_active(&entry));
    assert!(doc_text(&app).ends_with("| 甲新 | 乙二茶\\|叶 |\n"));
    Undo.apply(&mut app);
    let typed = source.replace("甲 | 乙", "甲新 | 乙二");
    assert_eq!(doc_text(&app), typed);

    settle(&mut app);
    Clipboard(text).apply(&mut app);
    assert!(doc_text(&app).ends_with("| 甲新 | 乙二茶\\|叶<br>末 |\n"));
    Undo.apply(&mut app);
    assert_eq!(doc_text(&app), typed);
}

#[test]
fn delayed_headers_follow_the_same_delimiters_and_limit_as_a_full_read() {
    for eol in ENDINGS {
        let prefix = format!("---{eol}author: ");
        let end = format!("{eol}---{eol}");
        let fill =
            "z".repeat(plinth_preview::markdown::properties::LIMIT - prefix.len() - end.len());
        let near = format!("{prefix}{fill}{end}{eol}");
        for (i, (added, protects)) in [
            ("---\n\n".replace('\n', eol), false),
            ("---\n---\n\n".replace('\n', eol), false),
            ("---\n\nname: 旧\n---\n\n".replace('\n', eol), false),
            ("---\nname: 手写\n".replace('\n', eol), false),
            ("---\n{}\n---\n\n".replace('\n', eol), true),
            (near, true),
            (format!("{prefix}{fill}x{end}{eol}"), false),
        ]
        .into_iter()
        .enumerate()
        {
            let (mut app, _dir) =
                open_case("current-header", &format!("正文{eol}"), "", manual_save);
            let old = app.preview.markdown.session.parsed.clone().unwrap();
            app.preview.markdown.background_only = true;
            assert!(app.apply_property_patch(0..0, added.clone()));
            assert_eq!(doc_text(&app), format!("{added}正文{eol}"));
            app.advance_markdown();
            assert!(!app.parse_is_current());
            let during = app.property_body_start();
            drop(old);
            settle(&mut app);
            let after = app.property_body_start();
            assert_eq!(
                after,
                protects.then_some(added.chars().count()),
                "full {i} {eol:?}"
            );
            assert_eq!(during, after, "delayed {i} {eol:?}");
        }
    }
}

#[test]
fn a_template_keeps_an_escaped_pipe_and_its_neighbor_in_their_cells() {
    let source = "| A | B |\n| --- | --- |\n|甲\\|乙|丙|\n";
    for select in [false, true] {
        let (mut app, _dir, entry) = template(source, "---\n作者: 茶\n---\n\n茶{{cursor}}叶");
        set_caret(&mut app, "甲\\", true);
        let at = app.replay_doc().selection.head;
        let sel = Selection::new(at, at - usize::from(select));
        app.editor.active_mut().unwrap().selection = sel;
        let before = app.edit_evidence();
        let applied = app.insert_template_into_active(&entry);
        assert_eq!(doc_text(&app), source);
        assert!(!applied);
        assert_eq!(app.replay_doc().selection, sel);
        assert_eq!(app.edit_evidence(), before);
        set_caret(&mut app, "乙", true);
        assert!(app.insert_template_into_active(&entry));
        let expected = format!("---\n作者: 茶\n---\n\n{source}").replace('乙', "乙茶|叶");
        assert_eq!(with_caret(&app), expected);
        Undo.apply(&mut app);
        assert_eq!(doc_text(&app), source);
        Redo.apply(&mut app);
        assert_eq!(with_caret(&app), expected);
    }
}

#[test]
fn a_template_cannot_turn_an_unframed_cell_into_a_heading() {
    let source = "名 | 称\n--- | ---\n甲 | 乙\n";
    let (mut app, _dir, entry) = template(source, "# 茶{{cursor}}叶");
    set_caret(&mut app, "甲", false);
    let before = app.edit_evidence();
    let applied = app.insert_template_into_active(&entry);
    assert_eq!(doc_text(&app), source);
    assert!(!applied);
    assert_eq!(app.edit_evidence(), before);
}

#[test]
fn a_cell_paste_cannot_change_the_neighbor_or_detach_its_row() {
    for (source, at, after, text) in [
        ("| A | B |\n|---|---|\n|甲\\|乙|丙|\n", "甲\\", true, "茶"),
        ("名 | 称\n--- | ---\n甲 | 乙\n", "甲", false, "# 标题"),
    ] {
        let (mut app, _dir, _) = template(source, "茶");
        set_caret(&mut app, at, after);
        let before = app.edit_evidence();
        Clipboard(text).apply(&mut app);
        assert_eq!(doc_text(&app), source);
        assert_eq!(app.edit_evidence(), before);
    }
}

#[test]
fn a_template_cannot_close_code_that_changes_a_table_header() {
    let row = "| 示例 | 2 |\n";
    for count in [
        1,
        1 + plinth_richtext::mapping::COMMAND_PARSE_BYTES / row.len(),
    ] {
        let source = format!(
            "| A` $x|y$ | B |\n|---|---|\n{}| 甲 | 乙 |\n",
            row.repeat(count)
        );
        let (mut app, _dir, entry) = template(&source, "`{{cursor}}");
        set_caret(&mut app, "乙", false);
        let before = app.edit_evidence();
        assert!(!app.insert_template_into_active(&entry));
        assert_eq!(app.edit_evidence(), before);
    }
}

#[test]
fn a_template_allows_outer_spacing_in_a_table_without_borders() {
    let source = "名 | 称\n--- | ---\n甲 | 乙\n";
    for (at, after, text, row) in [
        ("甲", false, " 茶{{cursor}}", " 茶|甲 | 乙"),
        ("乙", true, "茶{{cursor}} ", "甲 | 乙茶| "),
    ] {
        let (mut app, _dir, entry) = template(source, text);
        set_caret(&mut app, at, after);
        assert!(app.insert_template_into_active(&entry));
        assert_eq!(with_caret(&app), source.replace("甲 | 乙", row));
    }
}
