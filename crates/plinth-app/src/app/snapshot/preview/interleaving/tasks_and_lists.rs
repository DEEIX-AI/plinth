//! 任务列表与嵌套列表交错编辑及历史恢复。

use super::*;

#[test]
fn task_undo_keeps_the_same_row_in_the_viewport() {
    let prefix = "上方正文\n\n".repeat(40);
    let text = format!("{prefix}- [ ] 待办\n\n{}", "下方正文\n\n".repeat(40));
    let (mut app, dir) = live_doc("md-task-undo-view", &text);
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    let top = laid.top(laid.block_at_source(prefix.len() + 2).unwrap());
    app.scroll_markdown_to(top - app.preview.markdown.area.h / 2.0);
    settle(&mut app);
    let before = app.preview.markdown.scroll();
    assert!(before > 0.0 && before < app.preview.markdown.max_scroll());
    let at = first_task(&app);
    for repaint in [false, true] {
        super::click(&mut app, at);
        assert_eq!(doc_text(&app), text.replacen("[ ]", "[x]", 1));
        if repaint {
            settle(&mut app);
        }
        app.run(Command::Undo);
        settle(&mut app);
        assert_eq!(doc_text(&app), text);
        assert!(
            (app.preview.markdown.scroll() - before).abs() <= 1.0,
            "scroll {before} -> {}",
            app.preview.markdown.scroll()
        );
        assert!((first_task(&app).1 - at.1).abs() <= 1.0);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn task_click_and_history_keep_the_real_caret_and_scroll() {
    let prefix = format!("开头\n\n{}", "上方正文\n\n".repeat(50));
    for mark in [" ", "x", "X"] {
        let text = format!("{prefix}- [{mark}] 待办\n\n{}", "下方正文\n\n".repeat(40));
        let (mut app, _dir) = live_doc("task-history-caret", &text);
        put_caret(&mut app, "开头", true);
        let caret = app.editor.active().unwrap().selection;
        let laid = app.preview.markdown.session.layout.as_ref().unwrap();
        let top = laid.top(laid.block_at_source(prefix.len() + 2).unwrap());
        app.scroll_markdown_to(top - app.preview.markdown.area.h / 2.0);
        settle(&mut app);
        let y = app.preview.markdown.scroll();
        assert!(y > app.preview.markdown.area.h);
        let at = first_task(&app);
        super::click(&mut app, at);
        let toggled = text.replacen(
            &format!("[{mark}]"),
            if mark == " " { "[x]" } else { "[ ]" },
            1,
        );
        for (cmd, expected) in [
            (None, &toggled),
            (Some(Command::Undo), &text),
            (Some(Command::Redo), &toggled),
            (Some(Command::Undo), &text),
        ] {
            if let Some(cmd) = cmd {
                if cmd == Command::Undo {
                    character_key(&mut app, "z", winit::keyboard::KeyCode::KeyZ, true);
                } else {
                    app.run(cmd);
                }
            }
            settle(&mut app);
            assert_eq!(doc_text(&app), *expected);
            assert_eq!(app.editor.active().unwrap().selection, caret);
            assert!((app.preview.markdown.scroll() - y).abs() <= 1.0);
        }
        character_key(&mut app, "g", winit::keyboard::KeyCode::KeyG, false);
        app.on_ime(Ime::Commit("续写".into()));
        assert_eq!(doc_text(&app), text.replacen("开头", "开头g续写", 1));
    }
}

#[test]
fn removing_an_empty_sibling_keeps_children_nested_on_the_next_enter() {
    for gap in ["", "\n"] {
        let text = format!("- Parent\n{gap}  - Child\n  - Second\n- Other\n");
        let (mut app, _dir) = live_doc("list-backspace-caret", &text);
        put_caret(&mut app, "Parent", true);
        let child_x = |app: &App| {
            let shown = app.preview.markdown.full_text().unwrap();
            point_of(app, shown.find("Child").unwrap() + 1).0
        };
        let x = child_x(&app);
        for _ in 0..2 {
            named_key(&mut app, NamedKey::Enter);
            settle(&mut app);
            assert_eq!(child_x(&app), x);
            for _ in 0..2 {
                named_key(&mut app, NamedKey::Backspace);
                settle(&mut app);
            }
            assert_eq!(
                with_caret(&app),
                "- Parent|\n  - Child\n  - Second\n- Other\n"
            );
        }
    }
}

#[test]
fn task_history_does_not_resurrect_a_dismissed_selection() {
    let text = "保留这段\n\n- [ ] 待办\n\n继续";
    let (mut app, _dir) = live_doc("task-history-moved", text);
    app.select(4, 0);
    settle(&mut app);
    let at = first_task(&app);
    super::click(&mut app, at);
    assert_eq!(doc_text(&app), text.replace("[ ]", "[x]"));
    put_caret(&mut app, "继续", true);
    character_key(&mut app, "z", winit::keyboard::KeyCode::KeyZ, true);
    settle(&mut app);
    assert_eq!(doc_text(&app), text);
    app.on_ime(Ime::Commit("输入".into()));
    assert_eq!(doc_text(&app), format!("{text}输入"));
}

#[test]
fn task_undo_keeps_typing_on_the_empty_line_below_the_document() {
    let text = "- [ ] 待办\n\n上段";
    let (mut app, _dir) = live_doc("task-virtual-tail", text);
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    let below = (
        laid.column_bounds().0 + 10.0,
        app.preview.markdown.area.y + laid.height() + 20.0,
    );
    super::click(&mut app, below);
    settle(&mut app);
    assert!(app.virtual_tail_active());
    let at = first_task(&app);
    super::click(&mut app, at);
    assert_eq!(doc_text(&app), text.replace("[ ]", "[x]"));
    settle(&mut app);
    character_key(&mut app, "z", winit::keyboard::KeyCode::KeyZ, true);
    settle(&mut app);
    assert_eq!(doc_text(&app), text);
    character_key(&mut app, "g", winit::keyboard::KeyCode::KeyG, false);
    assert_eq!(doc_text(&app), format!("{text}\n\ng"));
}

#[test]
fn task_undo_keeps_typing_in_a_table_cell_without_source_yet() {
    let text = "- [ ] 待办\n\n| A | B | C |\n|---|---|---|\n| 雨棚 |\n| 灯架 | 10 | 小宁 |\n";
    let (mut app, _dir) = live_doc("task-missing-cell", text);
    put_caret(&mut app, "雨棚", false);
    named_key(&mut app, NamedKey::Tab);
    settle(&mut app);
    assert!(app.selected_missing_cell().is_some());
    let at = first_task(&app);
    super::click(&mut app, at);
    assert_eq!(doc_text(&app), text.replace("[ ]", "[x]"));
    character_key(&mut app, "z", winit::keyboard::KeyCode::KeyZ, true);
    settle(&mut app);
    assert!(app.selected_missing_cell().is_some());
    app.on_ime(Ime::Commit("文字".into()));
    assert_eq!(doc_text(&app), text.replace("| 雨棚 |", "| 雨棚 | 文字 |"));
}

#[test]
fn task_shortcut_preserves_current_cursors_across_undo_and_redo() {
    use plinth_core::Selection;
    let text = "- [ ] 甲\r\n- [X] 乙\r\n";
    let (mut app, _dir) = live_doc("task-cursors", text);
    let original = vec![Selection::new(7, 6), Selection::point(16)];
    app.editor
        .active_mut()
        .unwrap()
        .set_selections(original.clone(), 1);
    app.toggle_selected_markdown_tasks();
    let changed = "- [x] 甲\r\n- [ ] 乙\r\n";
    assert_eq!(doc_text(&app), changed);
    assert_eq!(app.editor.active().unwrap().selections(), (original, 1));
    let current = vec![Selection::point(6), Selection::new(16, 15)];
    app.editor
        .active_mut()
        .unwrap()
        .set_selections(current.clone(), 0);
    app.run(Command::Undo);
    assert_eq!(doc_text(&app), text);
    assert_eq!(
        app.editor.active().unwrap().selections(),
        (current.clone(), 0)
    );
    app.run(Command::Redo);
    assert_eq!(doc_text(&app), changed);
    assert_eq!(app.editor.active().unwrap().selections(), (current, 0));
    app.editor.active_mut().unwrap().selection = Selection::point(7);
    app.run(Command::Undo);
    assert_eq!(
        app.editor.active().unwrap().selections(),
        (vec![Selection::point(7)], 0)
    );
}

#[test]
fn nested_ordered_items_after_blank_lines_remain_nested_when_numbers_grow() {
    let text = "9. 甲\r\n\r\n   - 乙\r\n10. 丙\r\n";
    let (mut app, _dir) = live_doc("ordered-list-gap", text);
    put_caret(&mut app, "甲", true);
    named_key(&mut app, NamedKey::Enter);
    settle(&mut app);
    assert_eq!(with_caret(&app), "9. 甲\r\n10. |\r\n    - 乙\r\n11. 丙\r\n");
    app.run(Command::Undo);
    assert_eq!(doc_text(&app), text);
}

#[test]
fn enter_keeps_the_gap_before_a_slightly_indented_peer() {
    let text = "- 甲\n\n - 同级\n";
    let (mut app, _dir) = live_doc("list-peer-gap", text);
    put_caret(&mut app, "甲", true);
    named_key(&mut app, NamedKey::Enter);
    assert_eq!(doc_text(&app), "- 甲\n- \n\n - 同级\n");
}

#[test]
fn task_hit_cannot_toggle_a_new_task_at_the_same_offset() {
    let (mut app, dir) = live_doc("md-late-task", "- [ ] 旧任务\n");
    let old = first_task(&app);
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(0);
    app.run(Command::Paste("- [ ] 新任务\n".into()));
    // 解析已经追平，命中区尚未重绘，两项恰好都在字节 2 有合法复选框。
    assert!(app.parse_markdown_inline());
    super::click(&mut app, old);
    assert_eq!(doc_text(&app), "- [ ] 新任务\n- [ ] 旧任务\n");
    settle(&mut app);
    let current = first_task(&app);
    super::click(&mut app, current);
    assert_eq!(doc_text(&app), "- [x] 新任务\n- [ ] 旧任务\n");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn typing_heading_then_toggling_task_has_ordered_history() {
    for eol in ["\n", "\r\n"] {
        for mouse in [true, false] {
            let prefix = "上文保持原样。\n\n".repeat(32);
            let text = format!(
                "{prefix}\n\n- [ ] 复核样稿\n\n{}",
                "下文保持原样。\n\n".repeat(32)
            )
            .replace('\n', eol);
            let (mut app, dir) = live_doc("md-task-heading-history", &text);
            let start = text.find("- [ ]").unwrap() - 2 * eol.len();
            let laid = app.preview.markdown.session.layout.as_ref().unwrap();
            let top = laid.top(laid.block_at_source(start + 2 * eol.len()).unwrap());
            app.scroll_markdown_to(top - app.preview.markdown.area.h / 2.);
            let at = text[..start].chars().count();
            app.select(at, at);
            settle(&mut app);
            app.insert_typed_text("#".into());
            app.insert_typed_text(" ".into());
            let mut heading = text.clone();
            heading.insert_str(start, "# ");
            assert_eq!(doc_text(&app), heading);
            app.on_ime(Ime::Commit("测试".into()));
            settle(&mut app);
            let typed = heading.replace("# ", "# 测试");
            assert_eq!(doc_text(&app), typed);
            if mouse {
                let pt = first_task(&app);
                super::click(&mut app, pt);
            } else {
                put_caret(&mut app, "复核", true);
                assert!(app.run_action(crate::keymap::Action::MarkdownToggleTask));
            }
            let checked = typed.replace("[ ]", "[x]");
            assert_eq!(doc_text(&app), checked);
            for expected in [&typed, &heading] {
                app.run(Command::Undo);
                settle(&mut app);
                assert_eq!(&doc_text(&app), expected);
                first_task(&app);
            }
            let mut states = vec![heading.clone()];
            for _ in 0..2 {
                app.run(Command::Undo);
                let current = doc_text(&app);
                if current == text {
                    break;
                }
                states.push(current);
            }
            assert_eq!(doc_text(&app), text);
            assert_eq!(app.editor.active().unwrap().selection.head, at);
            for expected in states.iter().rev().chain([&typed, &checked]) {
                app.run(Command::Redo);
                settle(&mut app);
                assert_eq!(&doc_text(&app), expected);
                first_task(&app);
            }
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}
