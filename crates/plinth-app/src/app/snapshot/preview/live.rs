//! Markdown 预览中实时编辑的测试：光标、按键和围栏代码块。

use super::*;

#[test]
fn split_preview_follows_edits_and_scrolls() {
    let (mut app, dir) = readme("md-edit", false, PreviewMode::Split);
    let before = app.preview.markdown.height;
    // 在文末追加两段：预览变高。
    app.run(plinth_editor::Command::DocEnd { extend: false });
    app.run(plinth_editor::Command::Insert(
        "\n\n多一段\n\n再多一段\n".into(),
    ));
    settle(&mut app);
    assert!(app.preview.markdown.height > before);

    // 滚轮滚动预览。
    let area = app.preview.markdown.area;
    app.pointer.mouse = (area.x + 50.0, area.y + 50.0);
    app.preview.markdown.scroll_to(0.0);
    app.on_wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(
        0.0, -120.0,
    )));
    assert!(app.preview.markdown.scroll() > 0.0);
    // 不会滚动超过底部。
    app.on_wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(
        0.0, -100_000.0,
    )));
    paint(&mut app);
    let max = app.preview.markdown.height - area.h;
    assert!((app.preview.markdown.scroll() - max).abs() < 0.5);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_full_preview_edits_the_document() {
    let (mut app, dir) = readme("md-live", false, PreviewMode::Preview);
    // 刚打开时整篇按排版显示。
    let shown = app.preview.markdown.full_text().unwrap();
    assert!(!shown.contains("**Rust**"));
    // 点击「启动快」：光标移到原文中对应的位置，被点击的文字位置不变。该段落仍按排版显示，
    // 只显示光标接触到的标记，即「启动快」两侧的 `*`；未接触的 `**Rust**` 不显示标记。
    let at = shown[..shown.find("启动快").unwrap()].chars().count();
    let (x, y) = point_of(&app, at);
    super::click(&mut app, (x, y));
    assert_eq!(after_caret(&app, 3), "启动快");
    let before = caret_screen_y(&app);
    paint(&mut app);
    let shown = app.preview.markdown.full_text().unwrap();
    assert!(
        shown.contains("一个用 Rust 写的") && shown.contains("*启动快*"),
        "{shown}"
    );
    assert!(!shown.contains("# plinth"));
    assert!((caret_screen_y(&app) - before).abs() < 1.0);

    // 输入修改的是文档；重新解析之前，预览已显示刚输入的文字。
    app.run(plinth_editor::Command::Insert("很".into()));
    paint(&mut app);
    assert!(
        app.preview
            .markdown
            .full_text()
            .unwrap()
            .contains("很启动快")
    );
    settle(&mut app);
    assert!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string()
            .contains("*很启动快*")
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn enter_after_a_fence_closes_the_block() {
    use winit::keyboard::{Key, NamedKey};
    let enter = Key::Named(NamedKey::Enter);

    let (mut app, dir) = live_doc("md-fence", "前文\n\n后文\n");
    put_caret(&mut app, "前文", true);
    for text in ["\n\n", "```rust"] {
        app.run(plinth_editor::Command::Insert(text.into()));
    }
    // 尚未解析（仍为正文段落）时同样补全闭围栏，光标位于两行围栏之间；后文不会变为代码。
    assert!(app.markdown_key(&enter, false));
    assert_eq!(with_caret(&app), "前文\n\n```rust\n|\n```\n\n后文\n");
    settle(&mut app);
    app.run(plinth_editor::Command::Insert("fn x() {}".into()));
    settle(&mut app);
    let shown = app.preview.markdown.full_text().unwrap();
    assert!(
        shown.contains("fn x() {}") && shown.contains("后文"),
        "{shown}"
    );
    // 在已闭合的围栏上按回车：按普通换行处理。
    put_caret(&mut app, "```rust", true);
    let _ = app.markdown_key(&enter, false);
    assert_eq!(doc_text(&app).matches("```").count(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn task_marker_stays_rendered_when_a_loose_list_item_is_focused() {
    for (name, source) in [
        ("plain", "- [ ] First\n\n- [x] **Following**\n  - Child\n"),
        (
            "quote",
            "> - [ ] First\n>\n> - [x] **Following**\n>   - Child\n",
        ),
    ] {
        let (mut app, dir) = live_doc(&format!("md-live-loose-tasks-{name}"), source);
        app.start_live_editing();
        for (text, after) in [
            ("First", true),
            ("Following", true),
            ("[ ]", false),
            ("[x]", false),
        ] {
            put_caret(&mut app, text, after);
            assert_rendered_tasks(&app, 2);
        }
        assert_eq!(doc_text(&app), source);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn task_marker_stays_rendered_when_the_caret_leaves_a_list() {
    use winit::keyboard::{Key, NamedKey};

    let enter = Key::Named(NamedKey::Enter);
    for (name, source, expected) in [
        (
            "plain",
            "- [ ] First\n- [ ] Following\n  - Child\n\nEnd\n",
            "- [ ] First\n\n|\n- [ ] Following\n  - Child\n\nEnd\n",
        ),
        (
            "quote",
            "> - [ ] First\n> - [ ] Following\n>   - Child\n\nEnd\n",
            "> - [ ] First\n>\n> |\n> - [ ] Following\n>   - Child\n\nEnd\n",
        ),
    ] {
        let (mut app, dir) = live_doc(&format!("md-live-task-gap-{name}"), source);
        put_caret(&mut app, "First", true);
        app.start_live_editing();
        assert!(app.markdown_key(&enter, false));
        settle(&mut app);
        assert_rendered_tasks(&app, 3);
        assert!(app.markdown_key(&enter, false));
        paint(&mut app);
        assert_rendered_tasks(&app, 2);
        settle(&mut app);
        assert_rendered_tasks(&app, 2);
        assert_eq!(with_caret(&app), expected, "{name}");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

fn assert_rendered_tasks(app: &App, count: usize) {
    use plinth_typeset::Item;

    let layout = app.preview.markdown.session.layout.as_ref().unwrap();
    let items = (0..layout.block_count())
        .filter_map(|block| layout.block_at(block))
        .flat_map(|block| block.items());
    assert_eq!(
        items
            .filter(|item| matches!(item, Item::Check { .. }))
            .count(),
        count
    );
    let shown = layout.full_text();
    assert!(
        !shown.contains("[ ]") && !shown.contains("[x]"),
        "{shown:?}"
    );
    assert!(
        ["First", "Following", "Child"]
            .into_iter()
            .all(|text| shown.contains(text)),
        "{shown:?}"
    );
}

#[test]
fn empty_nested_task_outdents_after_the_existing_siblings() {
    use plinth_editor::Command;
    use winit::keyboard::{Key, NamedKey};

    let enter = Key::Named(NamedKey::Enter);
    for (name, ending) in [("lf", "\n"), ("crlf", "\r\n")] {
        let source = "- [ ] Parent\n  - [ ] First\n  - Existing\n    - Grandchild\n- [ ] Next\n"
            .replace('\n', ending);
        let expected =
            "- [ ] Parent\n  - [ ] First\n  - Existing\n    - Grandchild\n- [ ] |\n- [ ] Next\n"
                .replace('\n', ending);
        let (mut app, dir) = live_doc(&format!("md-task-outdent-{name}"), &source);
        put_caret(&mut app, "First", true);
        app.start_live_editing();
        assert!(app.markdown_key(&enter, false));
        let after_first_enter = with_caret(&app);
        settle(&mut app);
        assert!(app.markdown_key(&enter, false));
        assert_eq!(with_caret(&app), expected);
        app.run(Command::Undo);
        assert_eq!(with_caret(&app), after_first_enter);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn task_exit_caret_uses_the_new_paragraph_origin() {
    use winit::event::Ime;
    use winit::keyboard::{Key, NamedKey};

    for (name, source, expected) in [
        (
            "top",
            "- [x] First\n  - Child\n- [ ] Following\n\nEnd\n",
            "- [x] First\n\n|\n  - Child\n- [ ] Following\n\nEnd\n",
        ),
        (
            "quoted",
            "> > - [ ] First\n> > - [ ] Following\n> >   - Child\n\nEnd\n",
            "> > - [ ] First\n> >\n> > |\n> > - [ ] Following\n> >   - Child\n\nEnd\n",
        ),
    ] {
        let (mut app, dir) = live_doc(&format!("md-task-exit-origin-{name}"), source);
        put_caret(&mut app, "First", true);
        app.start_live_editing();
        let enter = Key::Named(NamedKey::Enter);
        assert!(app.markdown_key(&enter, false));
        settle(&mut app);
        assert!(app.markdown_key(&enter, false));
        assert_eq!(with_caret(&app), expected);
        for after_parse in [false, true] {
            if after_parse {
                settle(&mut app);
            } else {
                paint(&mut app);
            }
            let before = doc_text(&app);
            let layout = app.preview.markdown.session.layout.as_ref().unwrap();
            let caret = app.live_caret_source().unwrap();
            let (x, y, h) = layout.caret_point(caret).unwrap();
            let (prior_x, prior_y, _) = layout.caret_point(before.find("First").unwrap()).unwrap();
            let next = if name == "top" { "Child" } else { "Following" };
            let (_, next_y, _) = layout.caret_point(before.find(next).unwrap()).unwrap();
            assert!(
                prior_y < y && y < next_y,
                "{name} {after_parse}: {prior_y} < {y} < {next_y}"
            );
            if name == "top" {
                assert!(x.abs() < 1.0, "{name} {after_parse}: x={x}");
            } else {
                assert!(
                    0.0 < x && x < prior_x,
                    "{name} {after_parse}: x={x}, item={prior_x}"
                );
            }
            let area_y = app.preview.markdown.area.y;
            let scroll = app.preview.markdown.scroll();
            let left = layout.column_bounds().0;
            assert_eq!(
                layout.source_at(area_y, scroll, left + x, area_y - scroll + y + h / 2.0),
                Some(caret)
            );
        }
        let blank = app.ime.cursor.expect("blank row caret");
        app.on_ime(Ime::Preedit("ni".into(), Some((2, 2))));
        paint(&mut app);
        let composing = app.ime.cursor.expect("IME candidate position");
        assert!((composing.y - blank.y).abs() < 0.5, "{name}");
        assert!(composing.x > blank.x, "{name}");
        assert_eq!(with_caret(&app), expected);
        app.on_ime(Ime::Commit("你".into()));
        assert_eq!(with_caret(&app), expected.replace('|', "你|"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn enter_after_a_task_with_children_inserts_directly_below_the_task() {
    use plinth_editor::Command;
    use winit::keyboard::{Key, NamedKey};

    let source = "- [ ] First\n  - See [[Target|reference]]\n- [ ] Following\n";
    let (mut app, dir) = live_doc("md-live-task-with-child", source);
    let shown = app
        .preview
        .markdown
        .session
        .layout
        .as_ref()
        .unwrap()
        .full_text();
    let first = shown.find("First").unwrap();
    let point = point_of(&app, shown[..first].chars().count() + 2);
    super::click(&mut app, point);
    let end = if cfg!(target_os = "macos") {
        NamedKey::ArrowRight
    } else {
        NamedKey::End
    };
    assert!(app.markdown_key(&Key::Named(end), cfg!(target_os = "macos")));
    assert_eq!(with_caret(&app), source.replacen("First", "First|", 1));
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    assert_eq!(
        with_caret(&app),
        "- [ ] First\n- [ ] |\n  - See [[Target|reference]]\n- [ ] Following\n"
    );
    for after_parse in [false, true] {
        if after_parse {
            settle(&mut app);
        } else {
            paint(&mut app);
        }
        let shown = app
            .preview
            .markdown
            .session
            .layout
            .as_ref()
            .unwrap()
            .full_text();
        assert_eq!(shown.matches("reference").count(), 1, "{shown:?}");
        assert!(!shown.contains("[[Target"), "{shown:?}");
    }
    app.run(Command::Undo);
    assert_eq!(doc_text(&app), source);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn enter_on_task_before_indented_table_inserts_before_table() {
    use plinth_editor::Command;
    use winit::keyboard::{Key, NamedKey};

    let source = "- [ ] Task\n  | A | B |\n  | --- | --- |\n  | 1 | 2 |\n";
    let (mut app, dir) = live_doc("md-live-task-before-table", source);
    put_caret(&mut app, "Task", true);
    app.start_live_editing();
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    assert_eq!(
        with_caret(&app),
        "- [ ] Task\n- [ ] |\n  | A | B |\n  | --- | --- |\n  | 1 | 2 |\n"
    );
    settle(&mut app);
    let shown = app
        .preview
        .markdown
        .session
        .layout
        .as_ref()
        .unwrap()
        .full_text();
    assert!(shown.contains('A') && shown.contains('1'), "{shown:?}");
    app.run(Command::Undo);
    assert_eq!(doc_text(&app), source);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn backspace_after_enter_removes_an_empty_task_and_preserves_its_indent() {
    use plinth_editor::Command;
    use winit::keyboard::{Key, NamedKey};

    for (name, before, after, indent) in [
        ("top", "- [ ] First", "- [ ] Next\n", ""),
        ("nested", "- Parent\n  - [ ] First", "  - [ ] Next\n", "  "),
        ("tab", "- Parent\n\t- [ ] First", "\t- [ ] Next\n", "\t"),
        ("quoted", "> - [ ] First", "> - [ ] Next\n", "> "),
    ] {
        let source = format!("{before}\n{after}");
        let (mut app, dir) = live_doc(&format!("md-empty-task-backspace-{name}"), &source);
        put_caret(&mut app, "First", true);
        app.start_live_editing();

        assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
        let new_task = format!("{before}\n{indent}- [ ] |\n{after}");
        assert_eq!(with_caret(&app), new_task, "{name}");

        assert!(app.markdown_key(&Key::Named(NamedKey::Backspace), false));
        settle(&mut app);
        assert_eq!(
            with_caret(&app),
            format!("{before}\n{indent}|\n{after}"),
            "{name}"
        );

        app.run(Command::Undo);
        assert_eq!(doc_text(&app), new_task.replace('|', ""), "{name}");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn backspace_after_a_marker_removes_it() {
    use winit::keyboard::{Key, NamedKey};
    let backspace = Key::Named(NamedKey::Backspace);

    let (mut app, dir) = live_doc(
        "md-backspace",
        "- [ ] 甲\n- 乙\n\n> 引\n\n```\n- x\n```\n\n## 题\n",
    );
    put_caret(&mut app, "甲", false);
    // 逐层移除任务框和列表记号；「乙」成为上一项中的另一段。
    assert!(app.markdown_key(&backspace, false));
    assert!(
        with_caret(&app).starts_with("- |甲\n"),
        "{}",
        with_caret(&app)
    );
    settle(&mut app);
    put_caret(&mut app, "乙", false);
    assert!(app.markdown_key(&backspace, false));
    assert!(
        with_caret(&app).contains("\n  |乙\n"),
        "{}",
        with_caret(&app)
    );
    settle(&mut app);
    put_caret(&mut app, "引", false);
    assert!(app.markdown_key(&backspace, false));
    assert!(with_caret(&app).contains("\n|引\n"), "{}", with_caret(&app));
    settle(&mut app);
    // 标题的 `#` 全部移除，成为段落。
    put_caret(&mut app, "题", false);
    assert!(app.markdown_key(&backspace, false));
    assert!(
        with_caret(&app).ends_with("\n|题\n"),
        "{}",
        with_caret(&app)
    );
    settle(&mut app);
    // 光标前还有文字或位于代码块中时，按普通删除处理，删除一个字符。
    put_caret(&mut app, "引", true);
    assert!(!app.markdown_key(&backspace, false));
    put_caret(&mut app, "x", false);
    assert!(!app.markdown_key(&backspace, false));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn enter_in_the_preview_continues_lists_and_splits_paragraphs() {
    use winit::keyboard::{Key, NamedKey};
    let enter = Key::Named(NamedKey::Enter);

    let (mut app, dir) = live_doc("md-enter", "- 一\n- 二\n\n段落一\n\n```\ncode\n```\n");
    put_caret(&mut app, "二", true);
    // 列表里回车续一项，空项再回车结束列表、另起一段。
    assert!(app.markdown_key(&enter, false));
    assert_eq!(
        with_caret(&app),
        "- 一\n- 二\n- |\n\n段落一\n\n```\ncode\n```\n"
    );
    settle(&mut app);
    assert!(app.markdown_key(&enter, false));
    app.run(plinth_editor::Command::Insert("新".into()));
    assert_eq!(
        with_caret(&app),
        "- 一\n- 二\n\n新|\n\n段落一\n\n```\ncode\n```\n"
    );
    // 段落中回车另起一段，⇧ 回车段内换行。
    put_caret(&mut app, "段落", true);
    assert!(app.markdown_key(&enter, false));
    assert!(with_caret(&app).contains("段落\n\n|一"));
    settle(&mut app);
    app.pointer.modifiers = winit::keyboard::ModifiersState::SHIFT;
    assert!(app.markdown_key(&enter, false));
    app.pointer.modifiers = winit::keyboard::ModifiersState::empty();
    assert!(
        with_caret(&app).contains("段落\n\n\n|一"),
        "{}",
        with_caret(&app)
    );
    // 代码块中回车由围栏缩进命令接管并保持普通换行与缩进继承。
    put_caret(&mut app, "code", true);
    assert!(app.markdown_key(&enter, false));
    settle(&mut app);
    assert!(with_caret(&app).contains("```\ncode\n|\n```\n"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn enter_before_an_adjacent_block_leaves_room_for_a_paragraph() {
    use plinth_editor::Command;
    use winit::keyboard::{Key, NamedKey};

    for (name, source, before, after) in [
        ("ordered-list", "## 标题\n2. 保留\n", "## 标题", "2. 保留\n"),
        ("rule", "## 标题\r\n---\r\n", "## 标题", "---\r\n"),
        (
            "fence",
            "正文\n```\n保留\n```\n",
            "正文",
            "```\n保留\n```\n",
        ),
    ] {
        let (mut app, dir) = live_doc(&format!("md-enter-before-{name}"), source);
        let eol = if source.contains('\r') { "\r\n" } else { "\n" };
        put_caret(&mut app, before.trim_start_matches("## "), true);
        assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
        settle(&mut app);
        let empty_paragraph = format!("{before}{eol}{eol}|{eol}{eol}{after}");
        assert_eq!(with_caret(&app), empty_paragraph, "{name}");
        app.run(Command::Insert("新段落".into()));
        settle(&mut app);
        assert_eq!(
            doc_text(&app),
            format!("{before}{eol}{eol}新段落{eol}{eol}{after}"),
            "{name}"
        );
        app.run(Command::Undo);
        app.run(Command::Undo);
        assert_eq!(doc_text(&app), source, "{name}");
        app.run(Command::Redo);
        assert_eq!(with_caret(&app), empty_paragraph, "{name}");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn leaving_a_task_list_and_joining_paragraphs_preserves_the_crlf_note() {
    use plinth_editor::Command;
    use winit::keyboard::{Key, NamedKey};
    let source = "- [x] 已做\r\n- [ ] ";
    let (mut app, dir) = live_doc("md-task-exit-join", source);
    put_caret(&mut app, "- [ ] ", true);
    let enter = Key::Named(NamedKey::Enter);
    assert!(app.markdown_key(&enter, false));
    app.run(Command::Insert("第一段".into()));
    settle(&mut app);
    assert!(app.markdown_key(&enter, false));
    app.run(Command::Insert("第二段".into()));
    let split = "- [x] 已做\r\n\r\n第一段\r\n\r\n第二段";
    assert_eq!(doc_text(&app), split);
    put_caret(&mut app, "第二段", false);
    assert!(app.markdown_key(&Key::Named(NamedKey::Backspace), false));
    assert_eq!(with_caret(&app), "- [x] 已做\r\n\r\n第一段|第二段");
    app.run(Command::Undo);
    assert_eq!(doc_text(&app), split);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn one_backspace_removes_the_empty_paragraph_created_after_a_heading() {
    use plinth_editor::Command;
    use winit::keyboard::{Key, NamedKey};

    let enter = Key::Named(NamedKey::Enter);
    let backspace = Key::Named(NamedKey::Backspace);
    for (name, source) in [
        ("list", "# Skills\n\n- 第一项\n"),
        ("adjacent-crlf", "# Skills\r\n2. 第一项\r\n"),
        ("end", "# Skills"),
    ] {
        let (mut app, dir) = live_doc(&format!("md-enter-backspace-{name}"), source);
        put_caret(&mut app, "Skills", true);
        assert!(app.markdown_key(&enter, false));
        settle(&mut app);
        let empty_paragraph = with_caret(&app);
        if !app.markdown_key(&backspace, false) {
            app.run(Command::Backspace { word: false });
        }
        settle(&mut app);
        assert_eq!(doc_text(&app), source, "{name}");
        assert_eq!(app.live_caret_source(), Some("# Skills".len()), "{name}");
        app.run(Command::Undo);
        assert_eq!(with_caret(&app), empty_paragraph, "{name}");
        app.run(Command::Redo);
        assert_eq!(doc_text(&app), source, "{name}");
        assert_eq!(app.live_caret_source(), Some("# Skills".len()), "{name}");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn shift_enter_keeps_a_visible_line_break_when_the_note_is_reopened() {
    use plinth_editor::Command;
    use winit::keyboard::{Key, ModifiersState, NamedKey};
    let enter = Key::Named(NamedKey::Enter);
    for (name, prefix, continuation) in [
        ("paragraph", "", ""),
        ("list", "- ", "  "),
        ("quote", "> ", "> "),
        ("nested-continuation", "- 先写一行\n  ", "  "),
    ] {
        let source = format!("{prefix}甲乙\n");
        let (mut app, dir) = live_doc(&format!("md-hard-break-{name}"), &source);
        put_caret(&mut app, "甲", true);
        app.pointer.modifiers = ModifiersState::SHIFT;
        assert!(app.markdown_key(&enter, false));
        app.pointer.modifiers = ModifiersState::empty();
        let expected = format!("{prefix}甲  \n{continuation}乙\n");
        assert_eq!(doc_text(&app), expected, "{name}");
        assert!(with_caret(&app).contains(&format!("{continuation}|乙")));
        app.run(Command::Undo);
        assert_eq!(doc_text(&app), source, "{name}");
        app.run(Command::Redo);
        assert_eq!(doc_text(&app), expected, "{name}");
        let id = app.editor.active().unwrap().id;
        assert!(app.save_document(id, None));
        let path = dir.join("LIVE.md");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), expected);
        let mut reopened = app_with(&path, false);
        paint(&mut reopened);
        reopened.set_preview_mode(PreviewMode::Preview);
        settle(&mut reopened);
        let shown = reopened.preview.markdown.full_text().unwrap();
        assert!(shown.contains("甲\n乙"), "{name}: {shown:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn enter_at_an_existing_crlf_break_splits_the_paragraph_without_a_stray_lf() {
    use winit::keyboard::{Key, NamedKey};
    let (mut app, dir) = live_doc("md-enter-crlf", "第一行\r\n第二行\r\n");
    put_caret(&mut app, "第一行", true);
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    assert_eq!(with_caret(&app), "第一行\r\n\r\n|第二行\r\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn code_fences_show_only_with_the_caret_on_them() {
    let (mut app, dir) = live_doc("md-fences", "前\n\n```rust\nfn x() {}\n```\n");
    put_caret(&mut app, "fn x", false);
    let shown = app.preview.markdown.full_text().unwrap();
    assert!(shown.contains("fn x") && !shown.contains("```"), "{shown}");
    // 按 ← 移到围栏行：显示围栏，可以修改语言标识。
    app.run(plinth_editor::Command::MoveLeft {
        extend: false,
        word: false,
    });
    settle(&mut app);
    let shown = app.preview.markdown.full_text().unwrap();
    assert!(shown.contains("```rust\nfn x"), "{shown}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回车续出的空项：光标停在新项的记号之后，不归到下一项；下一项照常按排版显示。
#[test]
fn enter_in_a_list_puts_the_caret_in_the_new_empty_item() {
    use winit::keyboard::{Key, NamedKey};
    let (mut app, dir) = live_doc("md-empty-item", "1. 一\n2. 二\n3. 三\n\n后文\n");
    put_caret(&mut app, "二", true);
    let before = caret_screen_y(&app);
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    settle(&mut app);
    assert_eq!(with_caret(&app), "1. 一\n2. 二\n3. |\n4. 三\n\n后文\n");
    assert!(caret_screen_y(&app) > before + 10.0);
    let shown = app.preview.markdown.full_text().unwrap();
    assert!(shown.contains("\n三\n") && !shown.contains("3."), "{shown}");
    // 在空项上输入的文字排在这一项里。
    app.run(plinth_editor::Command::Insert("新".into()));
    settle(&mut app);
    let shown = app.preview.markdown.full_text().unwrap();
    assert!(shown.contains("二\n新\n三"), "{shown}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 删除键：嵌套空项上先退出一级缩进，再移除记号且不残留空格，最后回到上一行末尾。
#[test]
fn backspace_on_an_empty_item_removes_it_in_two_steps() {
    use winit::keyboard::{Key, NamedKey};
    let back = Key::Named(NamedKey::Backspace);
    let (mut app, dir) = live_doc("md-back-item", "- 甲\n  - 乙\n  - \n\n后文\n");
    put_caret(&mut app, "  - \n", true);
    let doc = app.editor.active_mut().unwrap();
    doc.selection = plinth_core::Selection::point(doc.selection.head - 1);
    settle(&mut app);
    assert!(app.markdown_key(&back, false));
    settle(&mut app);
    assert_eq!(with_caret(&app), "- 甲\n  - 乙\n- |\n\n后文\n");
    assert!(app.markdown_key(&back, false));
    settle(&mut app);
    assert_eq!(with_caret(&app), "- 甲\n  - 乙\n|\n\n后文\n");
    if !app.markdown_key(&back, false) {
        app.run(plinth_editor::Command::Backspace { word: false });
    }
    settle(&mut app);
    assert_eq!(with_caret(&app), "- 甲\n  - 乙|\n\n后文\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 有序列表中间回车续出一项：其后各项的序号顺延，光标停在新的一项里，撤销一步恢复原文。
#[test]
fn enter_in_an_ordered_list_renumbers_the_items_below() {
    use winit::keyboard::{Key, NamedKey};
    let text = "1. 一\n2. 二\n   - 子项\n3. 三\n\n后文\n";
    let (mut app, dir) = live_doc("md-renumber", text);
    put_caret(&mut app, "一", true);
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    settle(&mut app);
    assert_eq!(
        with_caret(&app),
        "1. 一\n2. |\n3. 二\n   - 子项\n4. 三\n\n后文\n"
    );
    app.run(plinth_editor::Command::Undo);
    assert_eq!(doc_text(&app), text);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 行内格式的命令只在可编辑的预览中可用：选中的文字加上、去掉标记，没有选区时插入一对标记；
/// 代码块中不修改。
#[test]
fn format_commands_toggle_inline_marks_in_the_live_preview() {
    use crate::keymap::Action;
    let (mut app, dir) = live_doc("md-format", "正文 粗体 字\n\n```\ncode\n```\n");
    let select = |app: &mut App, needle: &str| {
        let at = doc_text(app).find(needle).unwrap();
        let doc = app.editor.active_mut().unwrap();
        let rope = doc.text().rope().unwrap();
        let (a, b) = (rope.byte_to_char(at), rope.byte_to_char(at + needle.len()));
        doc.selection = plinth_core::Selection::new(a, b);
        settle(app);
    };
    select(&mut app, "粗体");
    assert!(app.run_action(Action::MarkdownBold));
    settle(&mut app);
    assert!(doc_text(&app).starts_with("正文 **粗体** 字\n"));
    let sel = app.editor.active().unwrap().selection;
    assert_eq!(sel.to() - sel.from(), 2);
    assert!(app.run_action(Action::MarkdownBold));
    settle(&mut app);
    assert!(doc_text(&app).starts_with("正文 粗体 字\n"));
    // 高亮同样是行内格式：选中的文字加上 `==`，再来一次去掉。
    select(&mut app, "字");
    assert!(app.run_action(Action::MarkdownHighlight));
    settle(&mut app);
    assert!(doc_text(&app).starts_with("正文 粗体 ==字==\n"));
    assert!(app.run_action(Action::MarkdownHighlight));
    settle(&mut app);
    assert!(doc_text(&app).starts_with("正文 粗体 字\n"));
    put_caret(&mut app, "字", true);
    assert!(app.run_action(Action::MarkdownCode));
    assert_eq!(with_caret(&app), "正文 粗体 字`|`\n\n```\ncode\n```\n");
    app.run(plinth_editor::Command::Undo);
    put_caret(&mut app, "code", false);
    let before = doc_text(&app);
    assert!(!app.run_action(Action::MarkdownItalic));
    assert_eq!(doc_text(&app), before);
    // 源代码中同样可用（`markdown.shortcuts` 默认开着），关闭后同一个键执行其他命令。
    app.set_preview_mode(PreviewMode::Source);
    paint(&mut app);
    assert!(app.action_available(Action::MarkdownBold));
    app.config.markdown_shortcuts = Some(false);
    assert!(!app.action_available(Action::MarkdownBold));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 任务列表可以逐字输入：`- [` 之后括号配对补上 `]`，再输入空格即成为任务项；`[]`、`-[]`
/// 加空格是同样的简写。
#[test]
fn task_items_can_be_typed() {
    use winit::keyboard::Key;
    let space = Key::Character(" ".into());
    for typed in [&["-", " ", "["][..], &["[", "]"], &["-", "[", "]"]] {
        let (mut app, dir) = live_doc("md-typed-task", "前文\n\n\n\n后文\n");
        let doc = app.editor.active_mut().unwrap();
        doc.selection = plinth_core::Selection::point(4);
        settle(&mut app);
        for key in typed {
            app.run(plinth_editor::Command::Insert((*key).into()));
            paint(&mut app);
        }
        assert!(app.markdown_key(&space, false), "{typed:?}");
        paint(&mut app);
        assert_eq!(with_caret(&app), "前文\n\n- [ ] |\n\n后文\n", "{typed:?}");
        app.run(plinth_editor::Command::Insert("任务".into()));
        settle(&mut app);
        let parsed = app.preview.markdown.session.parsed.clone().unwrap();
        let task = parsed.blocks.iter().find_map(|b| match b {
            plinth_preview::markdown::Block::List(_, items) => items[0].task,
            _ => None,
        });
        assert_eq!(task, Some(false), "{typed:?}");
        let shown = app.preview.markdown.full_text().unwrap();
        assert!(shown.contains("前文\n任务\n后文"), "{shown}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// 输入规则（任务框简写、第三个围栏字符自动闭合、围栏开行回车自动闭合）必须支持单步撤销：
/// 第 1 次撤销仅退回自动转换并保留用户原始输入，第 2 次撤销才撤回原始输入；组字期间不触发。
#[test]
fn input_rules_support_single_step_undo_and_respect_ime_preedit() {
    use plinth_editor::Command;
    use winit::keyboard::{Key, NamedKey};

    let space = Key::Character(" ".into());
    let tick = Key::Character("`".into());
    let enter = Key::Named(NamedKey::Enter);

    // 1. 空格任务框规则：`[]` + 空格 -> `- [ ] ` -> 1 次 Undo -> `[] ` -> 2 次 Undo -> `[]`。
    {
        let (mut app, dir) = live_doc("md-rule-undo-task", "前文\n\n\n\n后文\n");
        let doc = app.editor.active_mut().unwrap();
        doc.selection = plinth_core::Selection::point(4);
        settle(&mut app);
        app.run(Command::Insert("[]".into()));
        paint(&mut app);
        assert!(app.markdown_key(&space, false));
        assert_eq!(with_caret(&app), "前文\n\n- [ ] |\n\n后文\n");

        app.run(Command::Undo);
        assert_eq!(with_caret(&app), "前文\n\n[] |\n\n后文\n");
        app.run(Command::Undo);
        assert_eq!(with_caret(&app), "前文\n\n[]|\n\n后文\n");
        app.run(Command::Redo);
        assert_eq!(with_caret(&app), "前文\n\n[] |\n\n后文\n");
        app.run(Command::Redo);
        assert_eq!(with_caret(&app), "前文\n\n- [ ] |\n\n后文\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // 2. 第三个反引号自动闭围栏：`` + ` -> ```|\n``` -> 1 次 Undo -> ```| -> 2 次 Undo -> ``|。
    {
        let (mut app, dir) = live_doc("md-rule-undo-fence-char", "前文\n\n\n\n后文\n");
        let doc = app.editor.active_mut().unwrap();
        doc.selection = plinth_core::Selection::point(4);
        settle(&mut app);
        app.run(Command::Insert("``".into()));
        paint(&mut app);
        assert!(app.markdown_key(&tick, false));
        assert_eq!(with_caret(&app), "前文\n\n```|\n```\n\n后文\n");

        app.run(Command::Undo);
        assert_eq!(with_caret(&app), "前文\n\n```|\n\n后文\n");
        app.run(Command::Undo);
        assert_eq!(with_caret(&app), "前文\n\n``|\n\n后文\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // 3. 围栏开行回车自动闭围栏：```rust + Enter -> ```rust\n|\n``` -> 1 次 Undo -> ```rust\n| -> 2 次 Undo -> ```rust|。
    {
        let (mut app, dir) = live_doc("md-rule-undo-fence-enter", "前文\n\n```rust\n\n后文\n");
        put_caret(&mut app, "```rust", true);
        assert!(app.markdown_key(&enter, false));
        assert_eq!(with_caret(&app), "前文\n\n```rust\n|\n```\n\n后文\n");

        app.run(Command::Undo);
        assert_eq!(with_caret(&app), "前文\n\n```rust\n|\n\n后文\n");
        app.run(Command::Undo);
        assert_eq!(with_caret(&app), "前文\n\n```rust|\n\n后文\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // 4. IME 组字期间不得触发空格任务框或围栏输入规则。
    {
        let (mut app, dir) = live_doc("md-rule-ime-guard", "前文\n\n[]\n\n后文\n");
        put_caret(&mut app, "[]", true);
        app.ime.preedit = "kong".into();
        assert!(!app.markdown_key(&space, false));
        assert_eq!(doc_text(&app), "前文\n\n[]\n\n后文\n");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn multiple_enters_then_backspaces_return_cleanly_without_phantom_separator() {
    use plinth_editor::Command;
    use winit::keyboard::{Key, NamedKey};

    let enter = Key::Named(NamedKey::Enter);
    let backspace = Key::Named(NamedKey::Backspace);
    let press_backspace = |app: &mut App| {
        if !app.markdown_key(&backspace, false) {
            app.run(Command::Backspace { word: false });
        }
        settle(app);
    };

    for (name, source, anchor) in [
        ("between-paragraphs", "第一段。\n\n第二段。\n", "第一段。"),
        (
            "between-paragraphs-crlf",
            "第一段。\r\n\r\n第二段。\r\n",
            "第一段。",
        ),
        ("after-heading", "# 标题\n\n正文。\n", "标题"),
        ("at-eof-no-newline", "最后一段。", "最后一段。"),
        ("at-eof-trailing-newline", "最后一段。\n", "最后一段。"),
    ] {
        for enters in [2usize, 3] {
            let (mut app, dir) = live_doc(&format!("md-multi-enter-{name}-{enters}"), source);
            put_caret(&mut app, anchor, true);
            let initial = with_caret(&app);

            for _ in 0..enters {
                assert!(app.markdown_key(&enter, false), "{name}/{enters}");
                settle(&mut app);
            }
            for step in 0..enters {
                press_backspace(&mut app);
                if step + 1 < enters {
                    assert_ne!(
                        doc_text(&app),
                        source,
                        "{name}/{enters}: step {step} returned too early"
                    );
                }
            }
            // 回车 N 次后退格 N 次，恰好回到原段末尾且保留原有段落分隔，不落入分隔空行。
            assert_eq!(with_caret(&app), initial, "{name}/{enters}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

#[test]
fn markdown_source_mode_wraps_long_lines_by_default() {
    let long = "这是一段在源码模式下应该按编辑区宽度自动折行显示的长文本。".repeat(8);
    let source = format!("# 标题\n\n{long}\n\n尾段。\n");
    let (mut app, dir) = live_doc("md-source-default-wrap", &source);
    assert_eq!(app.config.word_wrap, None);

    app.set_preview_mode(PreviewMode::Source);
    paint(&mut app);
    let doc = app.editor.active().unwrap();
    assert!(doc.is_wrapping(), "Markdown 源码模式默认应自动换行");
    assert!(doc.rows_of(2) > 1, "长段落在源码模式下应折为多行");

    // 显式关闭 word_wrap 时仍尊重用户配置。
    app.config.word_wrap = Some(false);
    app.word_wrap_changed();
    paint(&mut app);
    let doc = app.editor.active().unwrap();
    assert!(!doc.is_wrapping());
    assert_eq!(doc.rows_of(2), 1);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn b_class_live_workflows_cover_table_escape_input_rules_and_renumber_backspace() {
    use plinth_editor::Command;
    use winit::keyboard::{Key, ModifiersState, NamedKey};

    let space = Key::Character(" ".into());
    let enter = Key::Named(NamedKey::Enter);
    let backspace = Key::Named(NamedKey::Backspace);

    // 1. B-03: 表格内按 ⌘⇧Enter 从表格下方跳出到新空段。
    {
        let (mut app, dir) = live_doc(
            "md-b03-leave-table",
            "| 列1 | 列2 |\n| --- | --- |\n| 甲 | 乙 |\n\n下段。\n",
        );
        put_caret(&mut app, "乙", true);
        app.pointer.modifiers = command_modifiers() | ModifiersState::SHIFT;
        let handled = app.markdown_key(&enter, true);
        app.pointer.modifiers = ModifiersState::empty();
        assert!(handled);
        settle(&mut app);
        assert_eq!(
            with_caret(&app),
            "| 列1 | 列2 |\n| --- | --- |\n| 甲 | 乙 |\n\n|\n\n下段。\n"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    // 2. B-06: 中文全角块前缀 + 空格规则，支持 2 步 Undo 与 IME 组字保护。
    {
        let (mut app, dir) = live_doc("md-b06-fullwidth-space", "前文\n\n＃＃\n\n后文\n");
        put_caret(&mut app, "＃＃", true);
        app.ime.preedit = "kong".into();
        assert!(!app.markdown_key(&space, false));
        app.ime.preedit.clear();

        assert!(app.markdown_key(&space, false));
        assert_eq!(with_caret(&app), "前文\n\n## |\n\n后文\n");

        app.run(Command::Undo);
        assert_eq!(with_caret(&app), "前文\n\n＃＃ |\n\n后文\n");
        app.run(Command::Undo);
        assert_eq!(with_caret(&app), "前文\n\n＃＃|\n\n后文\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // 3. B-06: 独立分隔线 `---` 末尾按回车打开空段并支持 2 步 Undo。
    {
        let (mut app, dir) = live_doc("md-b06-rule-enter", "前文\n\n---");
        put_caret(&mut app, "---", true);
        assert!(app.markdown_key(&enter, false));
        assert_eq!(with_caret(&app), "前文\n\n---\n\n|");

        app.run(Command::Undo);
        assert_eq!(with_caret(&app), "前文\n\n---\n|");
        app.run(Command::Undo);
        assert_eq!(with_caret(&app), "前文\n\n---|");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // 4. B-09: 空有序列表项 `2. ` 退格同步重排后续编号且不残留空格，支持单步 Undo。
    {
        let (mut app, dir) = live_doc("md-b09-backspace-renumber", "1. 一\n2. \n3. 二\n4. 三\n");
        put_caret(&mut app, "2. ", true);
        assert!(app.markdown_key(&backspace, false));
        settle(&mut app);
        assert_eq!(with_caret(&app), "1. 一\n|\n2. 二\n3. 三\n");

        app.run(Command::Undo);
        settle(&mut app);
        assert_eq!(doc_text(&app), "1. 一\n2. \n3. 二\n4. 三\n");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn m7_table_quick_create_code_pipe_br_boundary_guard_and_undo_workflow() {
    use plinth_editor::Command;
    use winit::keyboard::{Key, ModifiersState, NamedKey};

    let enter = Key::Named(NamedKey::Enter);
    let tab = Key::Named(NamedKey::Tab);
    let backspace = Key::Named(NamedKey::Backspace);
    let delete = Key::Named(NamedKey::Delete);

    let (mut app, dir) = live_doc("md-m7-table-workflow", "| 列1 | 列2 |\n\n后文\n");
    put_caret(&mut app, "| 列1 | 列2 |", true);

    // 1. 表头末尾按 Enter 快捷建表并进入第 1 数据格
    assert!(app.markdown_key(&enter, false));
    settle(&mut app);
    assert_eq!(
        with_caret(&app),
        "| 列1 | 列2 |\n| --- | --- |\n| | |  |\n\n后文\n"
    );

    // 2. 在第 1 格输入含竖线的行内代码 "`x | y`"，按 Tab 应精准落入第 2 格
    app.run(Command::Insert("`x | y`".into()));
    settle(&mut app);
    assert!(app.markdown_key(&tab, false));
    settle(&mut app);
    assert_eq!(
        with_caret(&app),
        "| 列1 | 列2 |\n| --- | --- |\n| `x | y` | | |\n\n后文\n"
    );

    // 3. 在第 2 格边界按 Backspace 跳回第 1 格末尾而不删穿 `|`，按 Delete 不删穿末尾 `|`
    assert!(app.markdown_key(&backspace, false));
    settle(&mut app);
    assert_eq!(
        with_caret(&app),
        "| 列1 | 列2 |\n| --- | --- |\n| `x | y`| |  |\n\n后文\n"
    );

    assert!(app.markdown_key(&tab, false));
    settle(&mut app);
    assert!(app.markdown_key(&delete, false));
    settle(&mut app);
    assert_eq!(
        doc_text(&app),
        "| 列1 | 列2 |\n| --- | --- |\n| `x | y` |  |\n\n后文\n"
    );

    // 4. 在第 2 格按 Shift+Enter 插入 `<br>`，随后 Enter 在末行新增一行，再 ⌘⇧Enter 跳出表格
    app.pointer.modifiers = ModifiersState::SHIFT;
    assert!(app.markdown_key(&enter, false));
    app.pointer.modifiers = ModifiersState::empty();
    settle(&mut app);
    assert_eq!(
        with_caret(&app),
        "| 列1 | 列2 |\n| --- | --- |\n| `x | y` | <br>| |\n\n后文\n"
    );

    assert!(app.markdown_key(&enter, false));
    settle(&mut app);
    assert_eq!(
        with_caret(&app),
        "| 列1 | 列2 |\n| --- | --- |\n| `x | y` | <br> |\n|  | | |\n\n后文\n"
    );

    app.pointer.modifiers = command_modifiers() | ModifiersState::SHIFT;
    assert!(app.markdown_key(&enter, true));
    app.pointer.modifiers = ModifiersState::empty();
    settle(&mut app);
    assert_eq!(
        with_caret(&app),
        "| 列1 | 列2 |\n| --- | --- |\n| `x | y` | <br> |\n|  |  |\n\n|\n\n后文\n"
    );

    // 5. 连续 Undo 完整还原至初始输入状态
    for _ in 0..8 {
        app.run(Command::Undo);
    }
    settle(&mut app);
    assert_eq!(doc_text(&app), "| 列1 | 列2 |\n\n后文\n");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn select_all_in_live_markdown_selects_block_then_body_excluding_frontmatter() {
    let source = "---\ntitle: note\n---\n\nFirst paragraph\n\n| A | B |\n| --- | --- |\n| cell one | cell two |\n\n```rust\nlet x = 1;\n```\n";
    let (mut app, dir) = live_doc("md-live-select-all-two-stage", source);
    let selected = |app: &App| -> String {
        let doc = app.editor.active().unwrap();
        let rope = doc.text().rope().unwrap();
        rope.slice(doc.selection.range()).to_string()
    };
    let body = source.strip_prefix("---\ntitle: note\n---\n\n").unwrap();

    // 1. 段落内：第一次 ⌘A 选段落，第二次 ⌘A 选整篇正文（不含 frontmatter）
    put_caret(&mut app, "paragraph", false);
    app.start_live_editing();
    app.run_action(crate::keymap::Action::SelectAll);
    assert_eq!(selected(&app), "First paragraph");
    app.run_action(crate::keymap::Action::SelectAll);
    assert_eq!(selected(&app), body);

    // 2. 表格单元格内：第一次 ⌘A 选单元格内容，第二次 ⌘A 选整篇正文
    put_caret(&mut app, "cell one", false);
    app.start_live_editing();
    app.run_action(crate::keymap::Action::SelectAll);
    assert_eq!(selected(&app), "cell one");
    app.run_action(crate::keymap::Action::SelectAll);
    assert_eq!(selected(&app), body);

    // 3. 代码块内：第一次 ⌘A 选代码正文，第二次 ⌘A 选整篇正文
    put_caret(&mut app, "let x = 1;", false);
    app.start_live_editing();
    app.run_action(crate::keymap::Action::SelectAll);
    assert_eq!(selected(&app), "let x = 1;");
    app.run_action(crate::keymap::Action::SelectAll);
    assert_eq!(selected(&app), body);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn double_click_on_revealed_bold_keeps_word_selection_instead_of_markers() {
    let source = "prefix **important** suffix\n";
    let (mut app, dir) = live_doc("md-live-dblclick-bold", source);
    let shown = app
        .preview
        .markdown
        .session
        .layout
        .as_ref()
        .unwrap()
        .full_text();
    let word = "important";
    let word_start = source.find(word).unwrap();
    let word_char = shown[..shown.find(word).unwrap()].chars().count();
    // 取词内第一个插入点，避开隐藏标记与正文交界处的原文偏移歧义。
    let (x, y) = point_of(&app, word_char + 1);

    // 第一次点击显露 `**`，会引发水平位移并重绘，使原坐标落到新显露的 `**` 上。
    super::click(&mut app, (x, y));
    assert_eq!(app.live_caret_source(), Some(word_start + 1));
    paint(&mut app);
    assert!(app.preview.markdown.source_at(x, y).unwrap() < word_start);
    // 原地双击（第二次点击）不应因为横向显露偏移而改成选中 `*`。
    super::click(&mut app, (x, y));

    let doc = app.editor.active().unwrap();
    let selected = doc
        .text()
        .rope()
        .unwrap()
        .slice(doc.selection.range())
        .to_string();
    assert_eq!(selected, word);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn m6_1_live_hit_test_click_and_navigation_never_split_zwj_emoji() {
    use plinth_core::movement;
    use plinth_editor::Command;
    use winit::keyboard::{Key, NamedKey};

    let source = "甲👨‍👩‍👧‍👦乙👩‍💻🇨🇳👍🏽\n";
    let (mut app, dir) = live_doc("md-zwj-grapheme", source);
    let rope = ropey::Rope::from_str(source);
    let mut expected = vec![0usize];
    let mut acc = 0usize;
    for (_, g) in movement::grapheme_indices(source) {
        acc += g.chars().count();
        expected.push(acc);
    }

    // 扫描整行横向屏幕坐标：每次 source_at 命中换算为字符偏移后必须严格落在字素簇边界。
    let (click_pt, family_end) = {
        let laid = app.preview.markdown.session.layout.as_ref().unwrap();
        let area = app.preview.markdown.area;
        let scroll = app.preview.markdown.scroll();
        let (left, right) = laid.column_bounds();
        let (_, y, h) = laid.caret_point(0).unwrap();
        let probe_y = area.y - scroll + y + h / 2.0;
        let mut step_x = left - 4.0;
        while step_x <= right + 4.0 {
            if let Some(byte_at) = laid.source_at(area.y, scroll, step_x, probe_y) {
                let char_at = rope.byte_to_char(byte_at.min(rope.len_bytes()));
                assert!(
                    expected.contains(&char_at),
                    "x={step_x} landed mid-grapheme at char={char_at} (byte={byte_at}), valid={expected:?}"
                );
            }
            step_x += 1.5;
        }

        let family_start = expected[1];
        let family_end = expected[2];
        let (lx, _, _) = laid.caret_point(rope.char_to_byte(family_start)).unwrap();
        let (rx, _, _) = laid.caret_point(rope.char_to_byte(family_end)).unwrap();
        let screen_lx = area.x + (lx - laid.column_bounds().0);
        let screen_rx = area.x + (rx - laid.column_bounds().0);
        (((screen_lx * 0.25 + screen_rx * 0.75), probe_y), family_end)
    };

    // 点击 👨‍👩‍👧‍👦 右半部分应定位在字素簇边界，BackSpace 整簇删除。
    super::click(&mut app, click_pt);
    paint(&mut app);
    let head = app.editor.active().unwrap().selection.head;
    assert!(
        expected.contains(&head),
        "click landed mid-grapheme at {head}, expected one of {expected:?}"
    );
    app.run(Command::MoveLeft {
        word: false,
        extend: false,
    });
    app.run(Command::MoveRight {
        word: false,
        extend: false,
    });
    let doc_ref = app.editor.active().unwrap();
    let head_after = doc_ref.selection.head;
    assert!(expected.contains(&head_after));

    // 光标停在 `👨‍👩‍👧‍👦` 之后按退格：整组家庭 Emoji 一次删除。
    {
        let doc = app.editor.active_mut().unwrap();
        doc.selection = plinth_core::Selection::point(family_end);
    }
    let backspace = Key::Named(NamedKey::Backspace);
    if !app.markdown_key(&backspace, false) {
        app.run(Command::Backspace { word: false });
    }
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲乙👩‍💻🇨🇳👍🏽\n");
    app.run(Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fenced_code_block_enter_inherits_indent_and_tab_indents_lines_in_live_preview() {
    use plinth_editor::Command;
    use winit::keyboard::{Key, ModifiersState, NamedKey};

    let enter = Key::Named(NamedKey::Enter);
    let tab = Key::Named(NamedKey::Tab);
    let source = "```rust\n    let a = 1;\n    let b = 2;\n```\n";
    let (mut app, dir) = live_doc("md-fenced-indent", source);

    // 1. 内容行末尾按 Enter 继承当前 4 空格缩进。
    put_caret(&mut app, "let a = 1;", true);
    assert!(app.markdown_key(&enter, false));
    settle(&mut app);
    assert_eq!(
        with_caret(&app),
        "```rust\n    let a = 1;\n    |\n    let b = 2;\n```\n"
    );
    app.run(Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    // 2. 多行选区 Tab 缩进两行，⇧Tab 还原，开闭围栏行不受影响。
    let a = doc_text(&app).find("let a").unwrap();
    let b = doc_text(&app).find("let b = 2;").unwrap() + "let b = 2;".len();
    {
        let doc = app.editor.active_mut().unwrap();
        let rope = doc.text().rope().unwrap();
        doc.selection = plinth_core::Selection::new(rope.byte_to_char(a), rope.byte_to_char(b));
    }
    settle(&mut app);
    assert!(app.markdown_key(&tab, false));
    settle(&mut app);
    assert_eq!(
        doc_text(&app),
        "```rust\n        let a = 1;\n        let b = 2;\n```\n"
    );

    app.pointer.modifiers = ModifiersState::SHIFT;
    assert!(app.markdown_key(&tab, false));
    app.pointer.modifiers = ModifiersState::empty();
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    // 闭合围栏行按 Tab 被消费且不缩进 ```。
    put_caret(&mut app, "```\n", false);
    assert!(app.markdown_key(&tab, false));
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn inline_format_word_caret_partial_split_and_cjk_punct_in_live_preview() {
    use crate::keymap::Action;

    let (mut app, dir) = live_doc(
        "md-inline-upgrade",
        "say hello **alpha beta** **中文（括号）**后续\n",
    );

    // 1. 英文词内部无选区切换粗体：自动选词并保持字内相对光标。
    put_caret(&mut app, "hel", true);
    assert!(app.run_action(Action::MarkdownBold));
    settle(&mut app);
    assert_eq!(
        with_caret(&app),
        "say **hel|lo** **alpha beta** **中文（括号）**后续\n"
    );
    assert!(app.run_action(Action::MarkdownBold));
    settle(&mut app);
    assert_eq!(
        with_caret(&app),
        "say hel|lo **alpha beta** **中文（括号）**后续\n"
    );

    // 2. 已加粗跨度内选中部分文字触发精准拆分并即时重绘生效。
    {
        let text = doc_text(&app);
        let at = text.find("alpha").unwrap();
        let doc = app.editor.active_mut().unwrap();
        let rope = doc.text().rope().unwrap();
        doc.selection =
            plinth_core::Selection::new(rope.byte_to_char(at), rope.byte_to_char(at + 5));
    }
    settle(&mut app);
    assert!(app.run_action(Action::MarkdownBold));
    paint(&mut app);
    assert_eq!(
        doc_text(&app),
        "say hello alpha **beta** **中文（括号）**后续\n"
    );

    // 3. 中日韩标点紧邻粗体离焦时正常渲染，不漏出字面量 `**`。
    put_caret(&mut app, "say", false);
    paint(&mut app);
    let shown = app.preview.markdown.full_text().unwrap();
    assert!(
        shown.contains("中文（括号）后续") && !shown.contains("**中文"),
        "{shown}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tab_escapes_inline_formatting_and_paired_delimiters_in_live_preview() {
    use winit::keyboard::{Key, ModifiersState, NamedKey};

    let (mut app, dir) = live_doc(
        "md-tab-escape",
        "text **bold** and `code` and $x$ and [link](https://a.dev) end\n",
    );
    let press_tab = |app: &mut App, shift: bool| -> bool {
        app.pointer.modifiers = if shift {
            ModifiersState::SHIFT
        } else {
            ModifiersState::empty()
        };
        let handled = app.markdown_key(&Key::Named(NamedKey::Tab), false);
        app.pointer.modifiers = ModifiersState::empty();
        handled
    };

    // Bold: Tab jumps past closing `**`, Shift+Tab right after opening `**` jumps before it.
    put_caret(&mut app, "bold", true);
    assert!(press_tab(&mut app, false));
    assert_eq!(
        with_caret(&app),
        "text **bold**| and `code` and $x$ and [link](https://a.dev) end\n"
    );
    put_caret(&mut app, "**bold", false);
    if let Some(doc) = app.editor.active_mut() {
        doc.selection = plinth_core::Selection::point(doc.selection.head + 2);
    }
    assert!(press_tab(&mut app, true));
    assert_eq!(
        with_caret(&app),
        "text |**bold** and `code` and $x$ and [link](https://a.dev) end\n"
    );

    // Inline code & math & Markdown link label `[link|](url)`.
    put_caret(&mut app, "code", true);
    assert!(press_tab(&mut app, false));
    assert_eq!(
        with_caret(&app),
        "text **bold** and `code`| and $x$ and [link](https://a.dev) end\n"
    );

    put_caret(&mut app, "$x", true);
    assert!(press_tab(&mut app, false));
    assert_eq!(
        with_caret(&app),
        "text **bold** and `code` and $x$| and [link](https://a.dev) end\n"
    );

    put_caret(&mut app, "link", true);
    assert!(press_tab(&mut app, false));
    assert_eq!(
        with_caret(&app),
        "text **bold** and `code` and $x$ and [link](https://a.dev)| end\n"
    );

    // Setting `markdown_tab_escape = Some(false)` disables inline escape.
    app.config.markdown_tab_escape = Some(false);
    put_caret(&mut app, "bold", true);
    assert!(!press_tab(&mut app, false));

    let _ = std::fs::remove_dir_all(&dir);
}
