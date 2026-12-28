//! 改属性不会制造新的书写经历。撤销和重做沿用原来的事务。
use super::*;
use crate::app::preview::markdown::test_evidence::TaskStage;
use winit::keyboard::KeyCode;

const SHORT: &str = "---\n语言: 中文\n---\n\n正文\n\n";
const ENTER: Action = Key(NamedKey::Enter);
const BACK: Action = Key(NamedKey::Backspace);

#[test]
fn editing_a_field_keeps_a_second_caret_and_both_directions() {
    let (mut app, dir) = live_editing_doc("property-cursors", FRONT, FRONT, setup);
    let carets = |at: usize| vec![Selection::new(at - 3, at - 4), Selection::point(at)];
    app.editor
        .active_mut()
        .unwrap()
        .set_selections(carets(FRONT.chars().count()), 1);
    let first = app.editor.active().unwrap().selections();
    assert_eq!(first.0.len(), 2);
    app.remove_note_property(0);
    assert_eq!(doc_text(&app), SHORT);
    let second = app.editor.active().unwrap().selections();
    assert_eq!(second.0, carets(SHORT.chars().count()));
    assert_eq!(second.1, first.1);
    Undo.apply(&mut app);
    assert_eq!(app.editor.active().unwrap().selections(), first);
    Redo.apply(&mut app);
    assert_eq!(app.editor.active().unwrap().selections(), second);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn editing_metadata_preserves_the_current_heading_draft() {
    let (mut app, dir) = live_editing_doc("property-heading", FRONT, FRONT, setup);
    Paste("## 标题").apply(&mut app);
    settle(&mut app);
    assert_eq!(app.draft_heading_start(), Some(FRONT.len()));
    app.remove_note_property(0);
    assert_eq!(with_caret(&app), format!("{SHORT}## 标题|"));
    assert_eq!(app.draft_heading_start(), Some(SHORT.len()));
    Undo.apply(&mut app);
    assert_eq!(app.draft_heading_start(), Some(FRONT.len()));
    Redo.apply(&mut app);
    assert_eq!(app.draft_heading_start(), Some(SHORT.len()));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn editing_metadata_preserves_task_stage_and_next_backspace() {
    let initial = format!("{FRONT}- ");
    let (mut app, dir) = live_editing_doc("property-task", &initial, &initial, setup);
    Clipboard("[ ]").apply(&mut app);
    Character(" ", KeyCode::Space).apply(&mut app);
    settle(&mut app);
    assert_eq!(app.edit_evidence().task_stage(), TaskStage::Confirmed);
    app.remove_note_property(0);
    assert_eq!(with_caret(&app), format!("{SHORT}- [ ] |"));
    assert_eq!(app.edit_evidence().task_stage(), TaskStage::Confirmed);
    Key(NamedKey::Backspace).apply(&mut app);
    assert_eq!(with_caret(&app), format!("{SHORT}- |"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_prefix_edit_does_not_confirm_pending_tasks_or_reopen_old_headings() {
    let initial = format!("{FRONT}- ");
    let (mut app, dir) = live_editing_doc("meta-pending", &initial, &initial, setup);
    Clipboard("[ ]").apply(&mut app);
    assert_eq!(app.edit_evidence().task_stage(), TaskStage::Pending);
    app.remove_note_property(0);
    Undo.apply(&mut app);
    Redo.apply(&mut app);
    assert_eq!(app.edit_evidence().task_stage(), TaskStage::Pending);
    Character(" ", KeyCode::Space).apply(&mut app);
    assert_eq!(app.edit_evidence().task_stage(), TaskStage::Confirmed);
    BACK.apply(&mut app);
    assert_eq!(with_caret(&app), format!("{SHORT}- |"));
    std::fs::remove_dir_all(dir).unwrap();

    let (mut app, dir) = live_editing_doc("meta-closed", FRONT, FRONT, setup);
    Paste("## 手写").apply(&mut app);
    app.remove_note_property(0);
    settle(&mut app);
    Key(NamedKey::ArrowUp).apply(&mut app);
    assert_eq!(app.draft_heading_start(), None);
    Undo.apply(&mut app);
    Redo.apply(&mut app);
    assert_eq!(app.draft_heading_start(), None);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn editing_a_longer_field_does_not_consume_a_paragraph_or_empty_child() {
    for eol in ["\n", "\r\n"] {
        let h = SHORT.replace('\n', eol);
        let longer = "静静写作📝";
        let projected = h.replace("中文", longer);
        let start = h.find("中文").unwrap();
        for (body, extra, last, expected) in [
            ("计划\n\n后续", None, BACK, "计划|\n\n后续"),
            ("- 计划\n- 后续", Some(TAB), Outdent, "- 计划\n- |\n- 后续"),
            ("> 计划", None, ENTER, "> 计划\n\n|"),
        ] {
            for steps in [&[][..], &[Undo, Redo], &[Type("字"), Undo]] {
                let original = format!("{h}{}", body.replace('\n', eol));
                let (mut app, dir) = live_editing_doc("meta-separators", &original, "计划", setup);
                ENTER.apply(&mut app);
                if let Some(action) = extra {
                    action.apply(&mut app);
                }
                let before = with_caret(&app);
                let count = app.settlements().commits;
                assert!(app.apply_property_patch(start..start + "中文".len(), longer.into()));
                assert_eq!(app.settlements().commits, count + 1);
                for action in steps {
                    action.apply(&mut app);
                }
                assert_eq!(with_caret(&app), before.replace("中文", longer));
                last.apply(&mut app);
                assert_eq!(
                    with_caret(&app),
                    format!("{projected}{}", expected.replace('\n', eol)),
                    "{steps:?}"
                );
                Undo.apply(&mut app);
                assert_eq!(with_caret(&app), before.replace("中文", longer));
                std::fs::remove_dir_all(dir).unwrap();
            }
        }
    }
}

#[test]
fn a_shifted_rule_is_still_a_rule_but_a_matching_text_selection_is_not() {
    for object in [true, false] {
        let source = format!("{FRONT}---\n\n尾段");
        let (mut app, dir) = live_editing_doc("meta-rule", &source, "正文", setup);
        if object {
            Key(NamedKey::ArrowDown).apply(&mut app);
        } else {
            let at = FRONT.chars().count();
            app.select(at, at + 3);
        }
        assert_eq!(app.edit_evidence().rule_selected(), object);
        app.remove_note_property(0);
        for previous in [None, Some(Undo), Some(Redo)] {
            if let Some(action) = previous {
                action.apply(&mut app);
            }
            assert_eq!(app.edit_evidence().rule_selected(), object);
            settle(&mut app);
            assert_eq!(app.edit_evidence().rule_selected(), object);
        }
        Type("字").apply(&mut app);
        assert_eq!(with_caret(&app), format!("{SHORT}字|\n\n尾段"));
        Undo.apply(&mut app);
        assert_eq!(app.edit_evidence().rule_selected(), object);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn a_missing_cell_is_preserved_across_property_history_and_filled_only_on_input() {
    let source = format!("{FRONT}{TABLE}");
    let (mut app, dir) = live_editing_doc("meta-missing", &source, "雨棚", setup);
    TAB.apply(&mut app);
    settle(&mut app);
    assert!(app.selected_missing_cell().is_some());
    app.remove_note_property(0);
    for previous in [None, Some(Undo), Some(Redo)] {
        if let Some(action) = previous {
            action.apply(&mut app);
        }
        assert!(app.selected_missing_cell().is_some());
        settle(&mut app);
        assert!(app.selected_missing_cell().is_some());
    }
    Commit("字").apply(&mut app);
    assert_eq!(
        doc_text(&app),
        format!("{SHORT}{TABLE}").replace("| 雨棚 |", "| 雨棚 | 字 |")
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_typed_rule_keeps_its_own_height_after_changing_a_field() {
    let (mut app, dir) = live_editing_doc("meta-typed-rule", FRONT, FRONT, setup);
    for _ in 0..3 {
        Character("-", KeyCode::Minus).apply(&mut app);
    }
    assert!(app.preview.markdown.editing.typed_rule.is_some());
    app.remove_note_property(0);
    for previous in [None, Some(Undo), Some(Redo)] {
        if let Some(action) = previous {
            action.apply(&mut app);
        }
        let d = app.editor.active().unwrap();
        assert_eq!(
            app.preview.markdown.editing.typed_rule,
            Some((d.id, d.revision, d.selection.head))
        );
        settle(&mut app);
    }
    BACK.apply(&mut app);
    assert_eq!(with_caret(&app), format!("{SHORT}--|"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn adding_attributes_above_a_heading_moves_the_first_hash_even_at_byte_zero() {
    let (mut app, dir, entry) = template("", "---\n作者: 言\n---\n");
    Paste("## 计划").apply(&mut app);
    assert_eq!(app.draft_heading_start(), Some(0));
    assert!(app.insert_template_into_active(&entry));
    let text = "---\n作者: 言\n---\n\n";
    assert_eq!(with_caret(&app), format!("{text}## 计划|"));
    assert_eq!(app.draft_heading_start(), Some(text.len()));
    Undo.apply(&mut app);
    assert_eq!(app.draft_heading_start(), Some(0));
    Redo.apply(&mut app);
    assert_eq!(app.draft_heading_start(), Some(text.len()));
    Type("书").apply(&mut app);
    assert_eq!(with_caret(&app), format!("{text}## 计划书|"));
    std::fs::remove_dir_all(dir).unwrap();
}
