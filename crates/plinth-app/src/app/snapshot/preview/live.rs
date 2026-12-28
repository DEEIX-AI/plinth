//! Markdown 预览中实时编辑的测试：光标、按键和围栏代码块。

use super::*;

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
fn empty_nested_task_outdents_after_the_existing_siblings() {
    use plinth_editor::Command;
    use winit::keyboard::{Key, NamedKey};

    let enter = Key::Named(NamedKey::Enter);
    for (name, ending) in [("lf", "\n"), ("crlf", "\r\n")] {
        let source = "- [ ] Parent\n  - [ ] First\n  - Existing\n    - Grandchild\n- [ ] Next\n"
            .replace('\n', ending);
        let expected =
            "- [ ] Parent\n  - [ ] First\n  - Existing\n    - Grandchild\n\n  |\n- [ ] Next\n"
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
        with_caret(&app).starts_with("- 甲|乙\n"),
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

/// 删除键：空同级项先变成上一项的独立段，再退格回到上一行末尾。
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
    assert_eq!(with_caret(&app), "- 甲\n  - 乙\n\n    |\n\n后文\n");
    if !app.markdown_key(&back, false) {
        app.run(plinth_editor::Command::Backspace { word: false });
    }
    settle(&mut app);
    assert_eq!(with_caret(&app), "- 甲\n  - 乙|\n\n后文\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn backspace_then_enter_keeps_paragraphs_and_children_in_the_same_item() {
    use plinth_editor::Command;
    use winit::keyboard::{Key, NamedKey};
    let (mut app, dir) = live_doc("md-item-paragraph", "- 计划");
    put_caret(&mut app, "计划", true);
    let enter = Key::Named(NamedKey::Enter);
    assert!(app.markdown_key(&enter, false));
    settle(&mut app);
    assert_eq!(with_caret(&app), "- 计划\n- |");
    assert!(app.markdown_key(&Key::Named(NamedKey::Backspace), false));
    settle(&mut app);
    assert_eq!(with_caret(&app), "- 计划\n\n  |");
    app.run(Command::Insert("第一段".into()));
    settle(&mut app);
    assert!(app.markdown_key(&enter, false));
    settle(&mut app);
    assert_eq!(with_caret(&app), "- 计划\n\n  第一段\n\n  |");
    app.run(Command::Insert("第二段".into()));
    settle(&mut app);
    assert!(app.markdown_key(&enter, false));
    app.run(Command::Insert("- 子项".into()));
    settle(&mut app);
    assert_eq!(
        with_caret(&app),
        "- 计划\n\n  第一段\n\n  第二段\n\n  - 子项|"
    );
    app.run(Command::Undo);
    settle(&mut app);
    assert_eq!(with_caret(&app), "- 计划\n\n  第一段\n\n  第二段\n\n  |");
    std::fs::remove_dir_all(dir).unwrap();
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
fn live_hit_test_click_and_navigation_never_split_zwj_emoji() {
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
fn click_and_end_key_around_trailing_inline_code_respect_folded_vs_revealed() {
    use plinth_editor::Command;
    use winit::keyboard::{Key, NamedKey};

    let source =
        "- 信息/\n  - `信息/待处理/`：`status: Todo`\n  - `信息/已归档/`：`status: Done`\n";
    let (mut app, dir) = live_doc("md-trailing-code", source);
    let screen_of = |app: &App, byte: usize| {
        let laid = app.preview.markdown.session.layout.as_ref().unwrap();
        let (cx, cy, ch) = laid
            .caret_point(byte)
            .unwrap_or_else(|| panic!("no caret_point for byte {byte}"));
        let sx = laid.left() + cx;
        let sy = app.preview.markdown.area.y - app.preview.markdown.scroll() + cy + ch / 2.0;
        (sx, sy)
    };

    // 1. 折叠态单击行尾胶囊右侧空白：光标落在闭合 ` 外侧，按回车不劈开反引号。
    let todo_end_byte = source.find("Todo").unwrap() + "Todo".len();
    let (x, y) = screen_of(&app, todo_end_byte);
    super::click(&mut app, (x + 24.0, y));
    settle(&mut app);
    assert_eq!(
        with_caret(&app),
        "- 信息/\n  - `信息/待处理/`：`status: Todo`|\n  - `信息/已归档/`：`status: Done`\n"
    );
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    settle(&mut app);
    assert_eq!(
        with_caret(&app),
        "- 信息/\n  - `信息/待处理/`：`status: Todo`\n  - |\n  - `信息/已归档/`：`status: Done`\n"
    );
    app.run(Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    // 2. 展开态（闭合 ` 已可见占正向宽度）点击闭合 ` 左侧：保持原落点，不越过闭合 `。
    put_caret(&mut app, "Todo", true);
    settle(&mut app);
    let revealed = app.preview.markdown.full_text().unwrap();
    assert!(
        revealed.contains("`status: Todo`"),
        "expected revealed backticks in layout: {revealed:?}"
    );
    let (before_tick_x, before_tick_y) = screen_of(&app, todo_end_byte);
    let (after_tick_x, _) = screen_of(&app, todo_end_byte + 1);
    assert!(
        after_tick_x > before_tick_x + 0.5,
        "closing backtick should have positive width when revealed: {before_tick_x} vs {after_tick_x}"
    );
    super::click(&mut app, (before_tick_x + 0.5, before_tick_y));
    settle(&mut app);
    assert_eq!(
        with_caret(&app),
        "- 信息/\n  - `信息/待处理/`：`status: Todo|`\n  - `信息/已归档/`：`status: Done`\n"
    );

    // 3. 折叠态按 End 键：落到行尾闭合 ` 外侧。
    put_caret(&mut app, "信息/待处理/", false);
    settle(&mut app);
    assert!(app.markdown_key(&Key::Named(NamedKey::End), false));
    settle(&mut app);
    assert_eq!(
        with_caret(&app),
        "- 信息/\n  - `信息/待处理/`：`status: Todo`|\n  - `信息/已归档/`：`status: Done`\n"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn click_with_drag_wobble_right_of_folded_inline_code_keeps_caret_visible() {
    use plinth_editor::Command;
    use winit::{
        event::MouseButton,
        keyboard::{Key, NamedKey},
    };

    let source =
        "- 信息/\n  - `信息/待处理/`：`status: Todo`\n  - `信息/已归档/`：`status: Done`\n";
    let (mut app, dir) = live_doc("md-trailing-code-wobble", source);
    let done_end_byte = source.find("Done").unwrap() + "Done".len();
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    let (cx, cy, ch) = laid.caret_point(done_end_byte).unwrap();
    let x = laid.left() + cx;
    let y = app.preview.markdown.area.y - app.preview.markdown.scroll() + cy + ch / 2.0;

    // 1. 按下后向右轻微抖动：不得生成覆盖隐藏 ` 的 1 字符不可见选区，回车不得吞掉 `。
    app.on_mouse_move(x + 6.0, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(x + 20.0, y);
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);
    assert!(
        app.editor.active().unwrap().selection.is_empty(),
        "selection must stay empty after click wobble"
    );
    assert_eq!(
        with_caret(&app),
        "- 信息/\n  - `信息/待处理/`：`status: Todo`\n  - `信息/已归档/`：`status: Done`|\n"
    );
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    settle(&mut app);
    assert_eq!(
        with_caret(&app),
        "- 信息/\n  - `信息/待处理/`：`status: Todo`\n  - `信息/已归档/`：`status: Done`\n  - |\n"
    );
    app.run(Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    // 2. 按下后向左抖动跨过 +1.0px 阈值：零宽隐藏闭合 ` 选区收敛为单点光标。
    // 使用另一行 `Todo` 并显式传单次点击计数，避免与上一步落在同一坐标被判为双击选词。
    put_caret(&mut app, "信息/", false);
    settle(&mut app);
    let todo_end_byte = source.find("Todo").unwrap() + "Todo".len();
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    let (cx, cy, ch) = laid.caret_point(todo_end_byte).unwrap();
    let x = laid.left() + cx;
    let y = app.preview.markdown.area.y - app.preview.markdown.scroll() + cy + ch / 2.0;
    app.on_mouse_move(x + 6.0, y);
    app.on_mouse_down_with_click_count(MouseButton::Left, Some(1));
    app.on_mouse_move(x + 0.5, y);
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);
    assert!(
        app.editor.active().unwrap().selection.is_empty(),
        "zero-width hidden closing syntax drag must collapse to a point caret"
    );

    // 3. 折叠态直接点击末字 `e` 右半侧（x - 1.0）：仍落到闭合 ` 外侧，回车不劈开反引号。
    put_caret(&mut app, "信息/", false);
    settle(&mut app);
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    let (cx, cy, ch) = laid.caret_point(done_end_byte).unwrap();
    let x = laid.left() + cx;
    let y = app.preview.markdown.area.y - app.preview.markdown.scroll() + cy + ch / 2.0;
    app.on_mouse_move(x - 1.0, y);
    app.on_mouse_down_with_click_count(MouseButton::Left, Some(1));
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);
    assert!(
        app.editor.active().unwrap().selection.is_empty(),
        "selection must stay empty when clicking right edge of folded pill"
    );
    assert_eq!(
        with_caret(&app),
        "- 信息/\n  - `信息/待处理/`：`status: Todo`\n  - `信息/已归档/`：`status: Done`|\n"
    );
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    settle(&mut app);
    assert_eq!(
        with_caret(&app),
        "- 信息/\n  - `信息/待处理/`：`status: Todo`\n  - `信息/已归档/`：`status: Done`\n  - |\n"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn vertical_move_and_deep_nested_list_snap_folded_trailing_inline_code() {
    use plinth_editor::Command;
    use winit::{
        event::MouseButton,
        keyboard::{Key, NamedKey},
    };

    let source = concat!(
        "- `任务/` — 可执行动作清单（`flow: Task`）\n",
        "  - `任务/` 根目录：仅放 `status: Doing`（用目录高度控制注意力带宽）\n",
        "  - `任务/待处理/`：`status: Todo`\n",
        "  - `任务/已完成/`：`status: Done`\n",
        "  - `任务/已归档/`：`status: Archived`（未完成但搁置/归档）\n",
        "    - `三级`：`status: Deep`\n",
    );
    let (mut app, dir) = live_doc("md-agents-vertical-deep", source);

    // 1. From end of longer upper sibling, ArrowDown lands after closing ` on Todo and Done.
    put_caret(&mut app, "（用目录高度控制注意力带宽）", true);
    settle(&mut app);
    assert!(app.markdown_key(&Key::Named(NamedKey::ArrowDown), false));
    settle(&mut app);
    let after_down_1 = with_caret(&app);
    assert!(
        after_down_1.contains("`status: Todo`|\n"),
        "ArrowDown from longer line should land past closing backtick on Todo: {after_down_1:?}"
    );
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    settle(&mut app);
    assert!(
        with_caret(&app).contains("`status: Todo`\n  - |\n  - `任务/已完成/`"),
        "Enter after ArrowDown should not split closing backtick on Todo: {:?}",
        with_caret(&app)
    );
    app.run(Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    assert!(app.markdown_key(&Key::Named(NamedKey::ArrowDown), false));
    settle(&mut app);
    let after_down_2 = with_caret(&app);
    assert!(
        after_down_2.contains("`status: Done`|\n"),
        "Second ArrowDown should land past closing backtick on Done: {after_down_2:?}"
    );

    // 2. From end of longer lower sibling, ArrowUp lands after closing ` on Done.
    put_caret(&mut app, "（未完成但搁置/归档）", true);
    settle(&mut app);
    assert!(app.markdown_key(&Key::Named(NamedKey::ArrowUp), false));
    settle(&mut app);
    let after_up = with_caret(&app);
    assert!(
        after_up.contains("`status: Done`|\n"),
        "ArrowUp from longer line should land past closing backtick on Done: {after_up:?}"
    );
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    settle(&mut app);
    assert!(
        with_caret(&app).contains("`status: Done`\n  - |\n  - `任务/已归档/`"),
        "Enter after ArrowUp should not split closing backtick on Done: {:?}",
        with_caret(&app)
    );
    app.run(Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    // 3. Clicking right of folded 4-space nested item snaps past closing `.
    put_caret(&mut app, "可执行动作清单", false);
    settle(&mut app);
    let deep_end_byte = source.find("Deep").unwrap() + "Deep".len();
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    let (cx, cy, ch) = laid.caret_point(deep_end_byte).unwrap();
    let sx = laid.left() + cx;
    let sy = app.preview.markdown.area.y - app.preview.markdown.scroll() + cy + ch / 2.0;
    app.on_mouse_move(sx + 18.0, sy);
    app.on_mouse_down_with_click_count(MouseButton::Left, Some(1));
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);
    let after_deep_click = with_caret(&app);
    assert!(
        after_deep_click.contains("`status: Deep`|\n"),
        "Click right of 4-space nested folded pill should land past closing backtick: {after_deep_click:?}"
    );
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    settle(&mut app);
    assert!(
        with_caret(&app).contains("`status: Deep`\n    - |\n"),
        "Enter on 4-space nested item should not split closing backtick: {:?}",
        with_caret(&app)
    );
    app.run(Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    // 4. When Done is already revealed, clicking before closing ` keeps caret before `.
    put_caret(&mut app, "Done", true);
    settle(&mut app);
    let done_end_byte = source.find("Done").unwrap() + "Done".len();
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    let (before_x, before_y, before_h) = laid.caret_point(done_end_byte).unwrap();
    let (after_x, _, _) = laid.caret_point(done_end_byte + 1).unwrap();
    assert!(
        after_x > before_x + 0.5,
        "closing backtick should have positive width when revealed: {before_x} vs {after_x}"
    );
    let click_x = laid.left() + before_x + 0.5;
    let click_y =
        app.preview.markdown.area.y - app.preview.markdown.scroll() + before_y + before_h / 2.0;
    app.on_mouse_move(click_x, click_y);
    app.on_mouse_down_with_click_count(MouseButton::Left, Some(1));
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);
    let after_revealed_click = with_caret(&app);
    assert!(
        after_revealed_click.contains("`status: Done|`\n"),
        "Clicking before revealed closing backtick should keep caret before backtick: {after_revealed_click:?}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn backspace_on_split_trailing_backtick_list_item_restores_clean_source() {
    use winit::keyboard::{Key, NamedKey};

    let source = concat!(
        "- `任务/` — 可执行动作清单\n",
        "  - `任务/待处理/`：`status: Todo`\n",
        "  - `任务/已完成/`：`status: Done`\n",
    );
    let (mut app, dir) = live_doc("md-split-backtick-backspace", source);

    put_caret(&mut app, "status: Todo", true);
    settle(&mut app);
    assert_eq!(
        with_caret(&app),
        concat!(
            "- `任务/` — 可执行动作清单\n",
            "  - `任务/待处理/`：`status: Todo|`\n",
            "  - `任务/已完成/`：`status: Done`\n",
        )
    );

    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    settle(&mut app);
    assert_eq!(
        with_caret(&app),
        concat!(
            "- `任务/` — 可执行动作清单\n",
            "  - `任务/待处理/`：`status: Todo\n",
            "  - |`\n",
            "  - `任务/已完成/`：`status: Done`\n",
        )
    );

    assert!(app.markdown_key(&Key::Named(NamedKey::Backspace), false));
    settle(&mut app);
    assert_eq!(
        with_caret(&app),
        concat!(
            "- `任务/` — 可执行动作清单\n",
            "  - `任务/待处理/`：`status: Todo|`\n",
            "  - `任务/已完成/`：`status: Done`\n",
        )
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn list_triple_click_never_highlights_previous_row_tail() {
    use winit::event::MouseButton;

    let cases = [
        (
            "loose-inline-code",
            "- `⌘P` ：统一命令面板\n\n- `⌘\\` ：收起或展开侧边栏\n",
            "统一命令面板",
            "收起或展开侧边栏",
        ),
        (
            "tight-strong",
            "- first item\n- **second** item\n",
            "first item",
            "second",
        ),
    ];
    for hide_syntax in [false, true] {
        for (label, source, row0_needle, row1_needle) in cases {
            let name = format!("md-list-triple-{label}-{hide_syntax}");
            let (mut app, dir) = live_doc(&name, source);
            app.config.markdown_hide_syntax = Some(hide_syntax);
            app.on_markdown_hide_syntax_changed();
            settle(&mut app);

            let row0_byte = source.find(row0_needle).unwrap();
            let row1_byte = source.find(row1_needle).unwrap();
            let laid = app.preview.markdown.session.layout.as_ref().unwrap();
            let (_, row0_y, row0_h) = laid.caret_point(row0_byte).unwrap();
            let (row1_x, row1_y, row1_h) = laid.caret_point(row1_byte).unwrap();
            let origin_y = app.preview.markdown.area.y - app.preview.markdown.scroll();
            let click_x = laid.left() + row1_x + 4.0;
            let click_y = origin_y + row1_y + row1_h * 0.5;
            let row0_bottom = origin_y + row0_y + row0_h;

            app.on_mouse_move(click_x, click_y);
            for count in [1u8, 2, 3] {
                app.on_mouse_down_with_click_count(MouseButton::Left, Some(count));
                app.on_mouse_up(MouseButton::Left);
                settle(&mut app);
            }

            let doc = app.editor.active().unwrap();
            let rope = doc.text().rope().unwrap();
            let from_byte = rope.char_to_byte(doc.selection.from().min(rope.len_chars()));
            let to_byte = rope.char_to_byte(doc.selection.to().min(rope.len_chars()));
            assert!(
                from_byte < to_byte,
                "{name}: triple-click should select text"
            );
            let selected_text = rope.byte_slice(from_byte..to_byte).to_string();
            assert!(
                selected_text.contains(row1_needle) && !selected_text.contains(row0_needle),
                "{name}: unexpected selection {selected_text:?}"
            );

            let laid = app.preview.markdown.session.layout.as_ref().unwrap();
            let block = 0;
            let top = laid.origin_y(app.preview.markdown.area.y, app.preview.markdown.scroll())
                + laid.top(block);
            let body = plinth_render::Rect::new(
                laid.left(),
                top,
                laid.key.width,
                laid.block_at(block).unwrap().height,
            );
            let rects = crate::view::preview::selection_rects_for_test(
                laid,
                block,
                body,
                (from_byte, to_byte),
                Some(rope),
            );
            assert!(!rects.is_empty(), "{name}: expected selection highlight");
            for rect in &rects {
                assert!(
                    rect.y > row0_bottom - 1.0,
                    "{name}: phantom selection rect on previous row: {rect:?} (row0_bottom={row0_bottom})"
                );
            }

            // A legitimate cross-newline selection starting at the end of row 0 must still
            // draw the trailing break highlight on row 0 extending to body.right().
            let row0_nl = source[row0_byte..].find('\n').unwrap() + row0_byte;
            let cross_rects = crate::view::preview::selection_rects_for_test(
                laid,
                block,
                body,
                (row0_nl, row1_byte + row1_needle.len()),
                Some(rope),
            );
            assert!(
                cross_rects
                    .iter()
                    .any(|r| r.y < row0_bottom && (r.right() - body.right()).abs() < 1.0),
                "{name}: cross-line selection should keep trailing break highlight on row 0: {cross_rects:?}, body={body:?}, row0_bottom={row0_bottom}"
            );

            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

#[test]
fn single_row_selection_unifies_scripts_into_one_rect() {
    let source = "Alpha x^2^ beta H~2~O";
    let (mut app, dir) = live_doc("md-selection-scripts-unified", source);
    app.config.markdown_hide_syntax = Some(true);
    app.on_markdown_hide_syntax_changed();
    settle(&mut app);

    let doc = app.editor.active().unwrap();
    let rope = doc.text().rope().unwrap();
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    let block = 0;
    let top =
        laid.origin_y(app.preview.markdown.area.y, app.preview.markdown.scroll()) + laid.top(block);
    let body = plinth_render::Rect::new(
        laid.left(),
        top,
        laid.key.width,
        laid.block_at(block).unwrap().height,
    );
    let rects = crate::view::preview::selection_rects_for_test(
        laid,
        block,
        body,
        (0, source.len()),
        Some(rope),
    );
    assert_eq!(
        rects.len(),
        1,
        "expected a single unified selection rect across superscript/subscript runs, got {rects:?}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn container_empty_child_survives_reparse_without_reparenting_the_existing_tree() {
    use plinth_preview::markdown::Block;
    use winit::keyboard::NamedKey;
    for eol in ["\n", "\r\n"] {
        let source = "- 计划\n  - 原子项\n    - 孙项\n- 后项\n".replace('\n', eol);
        let (mut app, dir) = live_editing_doc("md-container-owner", &source, "计划", |_| {});
        for key in [NamedKey::Enter, NamedKey::Tab] {
            named_key(&mut app, key);
            settle(&mut app);
        }
        let typed = doc_text(&app);
        let parsed = plinth_preview::markdown::parse(&typed);
        let Block::List(_, items) = &parsed.blocks[0] else {
            panic!("{typed:?}")
        };
        assert!(
            matches!(items[0].blocks.first(), Some(Block::Paragraph(_))),
            "{typed:?}"
        );
        assert!(
            matches!(items[0].blocks.last(),Some(Block::List(_,nested)) if nested.len()==2),
            "{typed:?}"
        );
        named_key(&mut app, NamedKey::Backspace);
        settle(&mut app);
        app.insert_typed_text("说明".into());
        named_key(&mut app, NamedKey::Enter);
        settle(&mut app);
        for text in ["-", " ", "新增项"] {
            app.insert_typed_text(text.into());
        }
        settle(&mut app);
        assert_eq!(
            doc_text(&app),
            "- 计划\n\n  说明\n\n  - 新增项\n  - 原子项\n    - 孙项\n- 后项\n".replace('\n', eol)
        );
        assert_parsed_matches_full(&app);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn end_on_a_folded_reference_link_moves_past_the_entire_label() {
    use winit::keyboard::{Key, NamedKey};
    for body in [
        "[茶][x]",
        "[茶][]",
        "[茶]",
        "前 [茶][x]",
        "前 [**茶**][x]",
        "前 **[茶][x]**",
        "前 [茶][x]  ",
        "前 [茶](./x)",
        "前 [茶][ x ]",
        "> 前 [茶][x]",
        "- 这杯 [茶][x]",
        "1. 这杯 [茶][x]",
    ] {
        let tail = "\n\n[x]: /tea\n[茶]: /tea\n\n结束";
        let text = format!("{body}{tail}");
        let (mut app, dir) = live_doc("md-cold-reference-end", &text);
        let end = Key::Named(NamedKey::End);
        assert!(app.markdown_key(&end, false));
        assert_eq!(with_caret(&app), format!("{body}|{tail}"), "{body}");
        settle(&mut app);
        assert!(app.markdown_key(&end, false));
        assert_eq!(with_caret(&app), format!("{body}|{tail}"));
        app.run(plinth_editor::Command::Insert("7".into()));
        assert_eq!(with_caret(&app), format!("{body}7|{tail}"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn clicking_after_a_folded_reference_does_not_append_to_its_text() {
    let text = "前 [茶][x]\n\n[x]: /tea\n\n结束";
    let (mut app, dir) = live_doc("md-cold-reference-click", text);
    let last = "前 [茶".len();
    let point = |app: &App, offset| {
        let md = &app.preview.markdown;
        let laid = md.session.layout.as_ref().unwrap();
        let (x, y, h) = laid.caret_point(last).unwrap();
        (
            laid.left() + x + offset,
            md.area.y - md.scroll() + y + h * 0.5,
        )
    };
    let after = point(&app, 40.);
    super::click(&mut app, after);
    settle(&mut app);
    assert_eq!(with_caret(&app), "前 [茶][x]|\n\n[x]: /tea\n\n结束");
    let before = point(&app, 0.5);
    super::click(&mut app, before);
    assert_eq!(with_caret(&app), "前 [茶|][x]\n\n[x]: /tea\n\n结束");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn moving_down_to_the_end_of_a_folded_reference_ends_outside_it() {
    use winit::keyboard::{Key, NamedKey};
    let text = "一个比链接长的句子\n\n[茶][x]\n\n[x]: /tea\n\n结束";
    let (mut app, dir) = live_doc("md-cold-reference-down", text);
    put_caret(&mut app, "句子", true);
    settle(&mut app);
    assert!(app.markdown_key(&Key::Named(NamedKey::ArrowDown), false));
    assert_eq!(
        with_caret(&app),
        "一个比链接长的句子\n\n[茶][x]|\n\n[x]: /tea\n\n结束"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_small_drag_at_a_folded_reference_end_cannot_select_the_hidden_label() {
    use winit::event::MouseButton;
    let text = "前 [茶][x]\n\n[x]: /tea\n\n结束";
    for delta in [-0.2, 22.] {
        let (mut app, dir) = live_doc("md-cold-reference-drag", text);
        let md = &app.preview.markdown;
        let laid = md.session.layout.as_ref().unwrap();
        let (cx, cy, h) = laid.caret_point("前 [茶".len()).unwrap();
        let x = laid.left() + cx;
        let y = md.area.y - md.scroll() + cy + h / 2.;
        app.on_mouse_move(x + 12., y);
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_move(x + delta, y);
        app.on_mouse_up(MouseButton::Left);
        settle(&mut app);
        assert_eq!(
            app.editor.active().unwrap().selection,
            plinth_core::Selection::point("前 [茶][x]".chars().count()),
            "{delta}"
        );
        app.run(plinth_editor::Command::Insert("7".into()));
        assert_eq!(with_caret(&app), "前 [茶][x]7|\n\n[x]: /tea\n\n结束");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
