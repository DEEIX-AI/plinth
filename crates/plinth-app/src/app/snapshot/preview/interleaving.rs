//! 在解析、排版、输入不同步的窗口执行真实键盘和指针操作。
use super::*;
use plinth_editor::Command;
use winit::{event::Ime, keyboard::NamedKey};

fn center(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn first_task(app: &App) -> (f32, f32) {
    center(
        app.hits
            .markdown_links
            .iter()
            .find(|(_, url)| url.starts_with(crate::app::preview::markdown::laid::TASK))
            .unwrap()
            .0,
    )
}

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

fn character_key(app: &mut App, text: &str, code: winit::keyboard::KeyCode, command: bool) {
    use crate::app::input::keyboard::KeyPress;
    use winit::keyboard::{Key, KeyLocation, PhysicalKey};
    if command {
        app.pointer.modifiers = command_modifiers();
    }
    let key = KeyPress {
        state: winit::event::ElementState::Pressed,
        logical_key: Key::Character(text.into()),
        physical_key: PhysicalKey::Code(code),
        location: KeyLocation::Standard,
        text: (!command).then(|| text.to_owned()),
        repeat: false,
    };
    app.on_key_press(&key, text, None);
    app.pointer.modifiers = Default::default();
}

#[test]
fn live_input_waits_for_ime_and_preserves_a_concurrent_disk_edit() {
    let (mut app, dir) = live_doc("live-save-concurrent-edit", "起");
    app.panels.sidebar.legacy_chrome = false;
    app.config.auto_save = Some(plinth_config::AutoSave::AfterDelay);
    app.config.insert_final_newline = Some(true);
    app.focus = Focus::Editor;
    put_caret(&mut app, "起", true);
    let path = dir.join("LIVE.md");
    let now = web_time::Instant::now();
    app.on_ime(Ime::Commit("风".into()));
    let due = app.auto_save_tick(now).unwrap();
    app.on_ime(Ime::Preedit("le".into(), Some((2, 2))));
    app.auto_save_tick(due);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "起");
    app.on_ime(Ime::Commit("了".into()));
    let next = app.auto_save_tick(due).unwrap();
    assert!(next > due);
    app.auto_save_tick(next);
    app.wait_for_saves();
    settle(&mut app);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "起风了\n");
    assert_eq!(with_caret(&app), "起风了|\n");
    assert_parsed_matches_full(&app);

    app.on_ime(Ime::Commit("。".into()));
    let due = app.auto_save_tick(next).unwrap();
    std::fs::write(&path, "external change\n").unwrap();
    app.auto_save_tick(due);
    app.wait_for_saves();
    app.save_active();
    app.wait_for_saves();
    assert!(app.active_conflict().is_some());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "external change\n");
    assert_eq!(with_caret(&app), "起风了。|\n");
}

#[test]
fn save_tidy_keeps_live_typing_on_the_same_line_during_ime_composition() {
    use web_time::Instant;
    use winit::keyboard::KeyCode;

    let (mut app, dir) = live_doc("live-save-ime", "按");
    app.panels.sidebar.legacy_chrome = false;
    app.config.insert_final_newline = Some(true);
    app.config.auto_save = Some(plinth_config::AutoSave::AfterDelay);
    app.focus = Focus::Editor;
    put_caret(&mut app, "按", true);
    let read = || std::fs::read_to_string(dir.join("LIVE.md")).unwrap();

    app.on_ime(Ime::Commit("键".into()));
    app.on_ime(Ime::Preedit("hui".into(), Some((3, 3))));
    // Force a save during composition independently of the automatic save policy.
    app.save_active();
    app.wait_for_saves();
    settle(&mut app);
    assert_eq!(read(), "按键\n");
    assert_eq!(app.ime.preedit, "hui");
    assert_eq!(with_caret(&app), "按键|\n");

    app.on_ime(Ime::Preedit(String::new(), None));
    app.on_ime(Ime::Commit("会".into()));
    character_key(&mut app, "a", KeyCode::KeyA, false);
    let due = app.auto_save_tick(Instant::now()).unwrap();
    app.auto_save_tick(due);
    app.wait_for_saves();
    assert_eq!(read(), "按键会a\n");
    assert_eq!(with_caret(&app), "按键会a|\n");

    // 删除末尾换行后再保存，取消的组字不能写入正文，后续按键仍落在上一行。
    app.run(Command::Delete { word: false });
    assert_eq!(doc_text(&app), "按键会a");
    app.on_ime(Ime::Preedit("qu".into(), Some((2, 2))));
    app.save_active();
    app.on_ime(Ime::Preedit(String::new(), None));
    character_key(&mut app, "b", KeyCode::KeyB, false);
    assert_eq!(read(), "按键会a\n");
    assert_eq!(with_caret(&app), "按键会ab|\n");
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
fn source_round_trip_resumes_typing_at_the_source_caret() {
    use winit::keyboard::KeyCode;
    let (mut app, _dir) = live_doc("live-source-focus", "开头\n\n甲乙丙\n");
    app.window.focused = true;
    put_caret(&mut app, "甲", true);
    character_key(&mut app, "/", KeyCode::Slash, true);
    settle(&mut app);
    assert_eq!(
        app.editor.active().unwrap().preview_mode(),
        PreviewMode::Source
    );
    named_key(&mut app, NamedKey::ArrowRight);
    settle(&mut app);
    character_key(&mut app, "/", KeyCode::Slash, true);
    settle(&mut app);
    assert_eq!(app.focus, Focus::Editor);
    assert!(app.live_caret_shown());
    assert!(app.ime.cursor.is_some());
    assert_eq!(with_caret(&app), "开头\n\n甲乙|丙\n");
    app.on_ime(Ime::Preedit("xin".into(), Some((3, 3))));
    app.on_ime(Ime::Commit("新".into()));
    assert_eq!(doc_text(&app), "开头\n\n甲乙新丙\n");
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
fn forward_delete_undo_shows_the_restored_text_after_scrolling_away() {
    let text = format!("开头正文\n\n{}", "下方正文\n\n".repeat(60));
    let (mut app, _dir) = live_doc("undo-delete-in-place", &text);
    put_caret(&mut app, "开头", true);
    named_key(&mut app, NamedKey::Delete);
    settle(&mut app);
    assert_eq!(doc_text(&app), text.replacen("开头正文", "开头文", 1));
    app.scroll_markdown_to(app.preview.markdown.max_scroll());
    settle(&mut app);
    assert!(app.preview.markdown.scroll() > app.preview.markdown.area.h);
    character_key(&mut app, "z", winit::keyboard::KeyCode::KeyZ, true);
    settle(&mut app);
    assert_eq!(doc_text(&app), text);
    assert!(app.preview.markdown.scroll() < app.preview.markdown.area.h);
}

#[test]
fn leaving_split_source_with_escape_preserves_edit_focus() {
    let (mut app, _dir) = live_doc("split-source-focus", "甲乙丙\n");
    app.window.focused = true;
    app.set_preview_mode(PreviewMode::Split);
    settle(&mut app);
    put_caret(&mut app, "甲", true);
    named_key(&mut app, NamedKey::Escape);
    settle(&mut app);
    assert_eq!(
        app.editor.active().unwrap().preview_mode(),
        PreviewMode::Preview
    );
    assert!(app.live_caret_shown());
    assert!(app.ime.cursor.is_some());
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
fn wiki_image_uses_only_an_unambiguous_local_reference_in_this_document() {
    let dir = sample_folder("md-wiki-image");
    let path = dir.join("images.md");
    let name = "attack-rate-heatmap.png";
    let png = plinth_editor::paste::encode_png(40, 20, &[100; 40 * 20 * 4]).unwrap();
    for folder in ["images", "other"] {
        std::fs::create_dir_all(dir.join(folder)).unwrap();
        std::fs::write(dir.join(folder).join(name), &png).unwrap();
    }
    let source = format!(
        "![[{name}|300]]\n\n![热力图](./images/{name})\n\n![](images/{name})\n\n![标准缺图]({name})\n\n![[缺图.png|别名]]\n"
    );
    std::fs::write(&path, &source).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let shown = app.preview.markdown.full_text().unwrap();
    assert!(
        shown.contains("标准缺图") && shown.contains("缺图.png") && shown.contains("别名"),
        "{shown:?}"
    );
    assert_eq!(app.hits.markdown_images.len(), 3, "{shown:?}");
    let rect = app.hits.markdown_images[0].rect;
    assert_eq!((rect.w, rect.h), (300.0, 150.0));
    // 仅在文末新增同名引用，原先命中的首块也必须重新判定。
    app.editor.active_mut().unwrap().selection =
        plinth_core::Selection::point(source.chars().count());
    app.run(Command::Paste(format!("\n![](other/{name})\n")));
    settle(&mut app);
    let shown = app.preview.markdown.full_text().unwrap();
    assert!(shown.contains(name) && !shown.contains("300"), "{shown:?}");
    assert!(app.hits.markdown_images.iter().all(|i| i.rect.w < 300.0));
    app.run(Command::Undo);
    settle(&mut app);
    assert_eq!(app.hits.markdown_images[0].rect.w, 300.0);
    std::fs::remove_dir_all(dir).unwrap();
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
fn link_release_cannot_execute_a_different_control_after_repaint() {
    let (mut app, dir) = live_doc("md-link-release", "[原链接](#标题)\n\n# 标题\n");
    app.config.markdown_link_click = Some(plinth_config::LinkClickBehavior::Open);
    let (x, y) = center(app.hits.markdown_links[0].0);
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    assert!(matches!(
        app.pointer.drag,
        Drag::Markdown(MarkdownDrag::Link { .. })
    ));
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(0);
    app.run(Command::Paste("- [ ] 新任务\n\n".into()));
    settle(&mut app);
    assert!(app.markdown_link_is_control(0));
    app.on_mouse_up(MouseButton::Left);
    assert!(
        doc_text(&app).starts_with("- [ ] 新任务"),
        "{}",
        doc_text(&app)
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn link_release_after_scrolling_cannot_open_a_different_url() {
    let source = format!(
        "[链接](#标题)\n\n正文\n\n[链接](target.md)\n\n{}",
        "后文\n\n".repeat(60)
    );
    let (mut app, dir) = live_doc("md-link-scroll", &source);
    std::fs::write(dir.join("target.md"), "另一个文档").unwrap();
    app.config.markdown_link_click = Some(plinth_config::LinkClickBehavior::Open);
    let id = app.editor.active().unwrap().id;
    let (x, y) = center(app.hits.markdown_links[0].0);
    let dy = center(app.hits.markdown_links[1].0).1 - y;
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    assert!(matches!(
        app.pointer.drag,
        Drag::Markdown(MarkdownDrag::Link { .. })
    ));
    app.preview.markdown.set_scroll(dy);
    paint(&mut app);
    assert_eq!(app.markdown_link_at(x, y), Some(0));
    assert_eq!(app.hits.markdown_links[0].1, "target.md");
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(app.editor.active().unwrap().id, id);
    super::click(&mut app, (x, y));
    assert_ne!(app.editor.active().unwrap().id, id);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn wiki_image_menu_writes_column_pixels_and_keeps_the_local_match() {
    use crate::app::input::context_menu::MenuCommand;
    let dir = sample_folder("md-wiki-image-resize");
    std::fs::create_dir_all(dir.join("images")).unwrap();
    let png = plinth_editor::paste::encode_png(80, 40, &[90; 80 * 40 * 4]).unwrap();
    std::fs::write(dir.join("images/heat.png"), png).unwrap();
    let path = dir.join("images.md");
    let source = "![[heat.png|热力图|300x100]]\n\n![原图](images/heat.png)\n";
    std::fs::write(&path, source).unwrap();
    let mut app = app_with(&path, false);
    app.config.markdown_content_width = Some(501);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    assert_eq!(app.hits.markdown_images[0].rect.w, 300.0);
    for (percent, px) in [(25, 125), (50, 251), (75, 376), (100, 501), (0, 80)] {
        let at = center(app.hits.markdown_images[0].rect);
        right_click(&mut app, at);
        app.run_menu_command(MenuCommand::ImageWidth(percent));
        settle(&mut app);
        let suffix = if percent == 0 {
            String::new()
        } else {
            format!("|{px}")
        };
        assert_eq!(doc_text(&app), source.replace("|300x100", &suffix));
        assert_eq!(app.hits.markdown_images[0].block, 0);
        assert_eq!(app.hits.markdown_images[0].rect.w, px as f32);
        app.run(Command::Undo);
        settle(&mut app);
        assert_eq!(doc_text(&app), source);
        assert_eq!(app.hits.markdown_images[0].rect.h, 100.0);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn pending_resize_cannot_retarget_another_image_after_repaint() {
    let dir = sample_folder("md-late-resize");
    let path = dir.join("images.md");
    let png = plinth_editor::paste::encode_png(48, 40, &[100; 48 * 40 * 4]).unwrap();
    std::fs::write(dir.join("a.png"), png).unwrap();
    std::fs::write(&path, "![旧](a.png)\n").unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let old = app.hits.markdown_images[0];
    app.preview.markdown.menu_image = Some(old);
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(0);
    app.run(Command::Paste("![新](a.png)\n\n".into()));
    settle(&mut app);
    let current = app.hits.markdown_images[0];
    assert_eq!((current.block, current.item), (old.block, old.item));
    let before = doc_text(&app);
    app.resize_image_to(50);
    assert_eq!(doc_text(&app), before);
    app.preview.markdown.menu_image = Some(current);
    app.resize_image_to(50);
    assert!(doc_text(&app).contains("50%"));
    app.run(Command::Undo);
    assert_eq!(doc_text(&app), before);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn ime_before_an_image_does_not_change_arrow_or_delete_semantics() {
    for key in [NamedKey::ArrowRight, NamedKey::Delete] {
        for redraw in [true, false] {
            let (mut app, dir) = live_doc("md-fast-image", "段落 ![图](missing.png) 结尾");
            put_caret(&mut app, "段落 ", true);
            app.start_live_editing();
            app.on_ime(Ime::Commit("输入".into()));
            if redraw {
                settle(&mut app);
            }
            named_key(&mut app, key);
            app.insert_typed_text("x".into());
            settle(&mut app);
            let expected = if key == NamedKey::ArrowRight {
                "段落 输入![图](missing.png)x| 结尾"
            } else {
                "段落 输入x| 结尾"
            };
            assert_eq!(with_caret(&app), expected, "{key:?} redraw={redraw}");
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

/// 不假定一次按键等于一次撤销。按编辑器的实际分组记录每一步，包括替换为相同文本的事务。
fn check_history(app: &mut App, original: &str, seed: u64) {
    let mut states = Vec::new();
    loop {
        let doc = app.editor.active().unwrap();
        let before = doc.text().rope().unwrap().clone();
        let revision = doc.revision;
        app.run(Command::Undo);
        if app.editor.active().unwrap().revision == revision {
            break;
        }
        states.push(before);
        assert!(states.len() < 1024, "撤销未收敛 seed={seed:#x}");
    }
    assert!(!states.is_empty());
    assert_eq!(doc_text(app), original, "撤销 seed={seed:#x}");
    settle(app);
    assert_parsed_matches_full(app);
    for (step, expected) in states.iter().rev().enumerate() {
        app.run(Command::Redo);
        assert_eq!(
            app.editor.active().unwrap().text().rope().unwrap(),
            expected,
            "重做 seed={seed:#x} step={step}"
        );
    }
    assert!(app.editor.active().unwrap().redo_origin().is_none());
    settle(app);
    assert_parsed_matches_full(app);
}

#[test]
fn burst_editing_roundtrips_history_and_matches_full_parse() {
    for (seed, original, anchor) in [
        (
            0xd119_1357_u64,
            "# 标题\r\n\r\n- 起点**粗体**👨‍👩‍👧‍👦\r\n- [ ] 任务\r\n",
            "起点",
        ),
        (
            0x7025_abcd,
            "> 引用\n\n| 左 | 右 |\n| --- | --- |\n| 甲 | 乙 |\n\n尾段\n",
            "甲",
        ),
        (
            0x594b_2468,
            "开头\n\n段落 ![图](missing.png) [链接](#标题)\n\n结尾",
            "段落 ",
        ),
    ] {
        let (mut app, dir) = live_doc(&format!("md-burst-{seed:x}"), original);
        put_caret(&mut app, anchor, true);
        app.start_live_editing();
        for (index, action) in replay::generated(seed).take(192).enumerate() {
            let step = index + 1;
            action.apply(&mut app);
            let doc = app.editor.active().unwrap();
            let len = doc.text().rope().unwrap().len_chars();
            assert!(
                doc.selection.head <= len && doc.selection.anchor <= len,
                "seed={seed:#x} step={step} action={action:?}"
            );
            if step % 32 == 0 {
                settle(&mut app);
                assert_parsed_matches_full(&app);
            } else if step % 7 == 0 {
                paint_once(&mut app);
            }
        }
        check_history(&mut app, original, seed);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn matching_revisions_do_not_make_a_previous_tabs_preview_current() {
    let dir = sample_folder("md-preview-identity");
    let mut app = app_with(&dir, false);
    app.editor.new_untitled_note();
    settle(&mut app);
    let first = app.editor.active().unwrap();
    let (id, revision) = (first.id, first.revision);
    assert!(app.markdown_caret_source().is_some());

    // 只切换编辑器标签，保留上一帧的预览，覆盖调度器尚未运行的间隙。
    app.editor.new_untitled_note();
    let other = app.editor.active().unwrap();
    assert_ne!(other.id, id);
    assert_eq!(other.revision, revision);
    assert_eq!(app.markdown_caret_source(), None);

    settle(&mut app);
    assert_eq!(app.markdown_caret_source(), Some(0));
    assert_parsed_matches_full(&app);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn changing_line_breaks_replaces_the_preview_without_editing_the_document() {
    let (mut app, dir) = live_doc("md-preview-options", "甲\n乙");
    let before = app.preview.markdown.parsed_version().unwrap();
    let revision = app.editor.active().unwrap().revision;
    let keep = app.markdown_preserve_line_breaks();
    app.config.markdown_preserve_line_breaks = Some(!keep);
    settle(&mut app);
    assert_eq!(app.editor.active().unwrap().revision, revision);
    assert_ne!(app.preview.markdown.parsed_version(), Some(before));
    assert_parsed_matches_full(&app);

    let version = app.preview.markdown.parsed_version().unwrap();
    app.preview.markdown.invalidate_math_caches();
    assert!(app.preview.markdown.parsed_version().is_none());
    settle(&mut app);
    assert_ne!(app.preview.markdown.parsed_version(), Some(version));
    assert_parsed_matches_full(&app);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn delayed_parses_cannot_replace_a_newer_result_or_consume_its_request() {
    let (mut app, dir) = live_doc("md-parse-order", "旧版\n");
    let old = app.editor.active().unwrap().revision;
    app.run(Command::Paste("新版".into()));
    let doc = app.editor.active().unwrap();
    let (id, rev) = (doc.id, doc.revision);
    let opts = app.markdown_parse_options();
    let mut other = opts;
    other.strict_mode = !opts.strict_mode;
    let md = &mut app.preview.markdown;
    md.pending = Some(rev);
    let serial = md.session.parse_serial;
    md.queue_parse_result(plinth_editor::DocumentId(id.0 + 1), rev, opts, "其他文档");
    md.queue_parse_result(id, rev, other, "不同选项");
    md.queue_parse_result(id, old, opts, "旧版\n");
    app.poll_markdown();
    assert_eq!(app.preview.markdown.pending, Some(rev));
    assert_eq!(app.preview.markdown.session.parse_serial, serial);

    let md = &app.preview.markdown;
    md.queue_parse_result(id, rev, opts, &doc_text(&app));
    md.queue_parse_result(id, old, opts, "旧版\n");
    app.poll_markdown();
    assert_eq!(app.preview.markdown.pending, None);
    assert_eq!(app.preview.markdown.session.parse_serial, serial + 1);
    assert_parsed_matches_full(&app);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn table_handle_release_cannot_click_an_insert_button_at_the_same_index() {
    use crate::app::preview::markdown::TableHover;
    use plinth_richtext::overlay::{ControlHandle, TableControl};
    let original = "前文\n\n| a | b |\n|---|---|\n| 1 | 2 |\n";
    let (mut app, dir) = live_doc("md-table-release", original);
    let block = app.hits.markdown_tables[0].block;
    app.preview.markdown.table_hover = Some(TableHover::ColHandle { block, col: 0 });
    paint(&mut app);
    let index = app
        .hits
        .markdown_controls
        .iter()
        .find_map(|(&index, handle)| {
            (*handle
                == ControlHandle::Table {
                    block,
                    action: TableControl::Column(0),
                })
            .then_some(index)
        })
        .unwrap();
    assert!(app.start_table_handle_drag(index, center(app.hits.markdown_links[index].0)));
    app.preview.markdown.table_hover = Some(TableHover::InsertCol { block, at: 1 });
    paint(&mut app);
    assert_eq!(
        app.hits.markdown_controls.get(&index),
        Some(&ControlHandle::Table {
            block,
            action: TableControl::InsertColumn(1)
        })
    );
    app.finish_table_handle_drag();
    assert_eq!(doc_text(&app), original);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn column_resize_cannot_follow_a_reused_block_after_an_edit() {
    let table = "| a | b |\n|---|---|\n| 1 | 2 |\n";
    let (mut app, dir) = live_doc("md-resize-repaint", table);
    let block = app.hits.markdown_tables[0].block;
    assert!(app.start_table_col_resize(block, 0, 100.0));
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(0);
    app.run(Command::Paste(format!("{table}\n")));
    settle(&mut app);
    assert_eq!(app.hits.markdown_tables[0].block, block);
    app.drag_table_col_resize(120.0);
    assert!(!app.table_has_custom_widths(block));
    assert!(app.start_table_col_resize(block, 0, 100.0));
    app.drag_table_col_resize(120.0);
    assert!(app.table_has_custom_widths(block));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn left_across_an_image_after_typing_to_its_right_skips_the_whole_image() {
    let image = "![图](a.png)";
    let text = format!("~~~md\n围栏内容示例\n~~~\n\n{image} 尾");
    let (mut app, dir) = live_doc("md-late-image-left", &text);
    put_caret(&mut app, image, true);
    app.start_live_editing();
    app.preview.markdown.background_only = true;
    let commit = "输入一段中文";
    app.on_ime(Ime::Commit(commit.into()));
    for _ in 0..=commit.chars().count() {
        named_key(&mut app, NamedKey::ArrowLeft);
    }
    assert_eq!(
        with_caret(&app),
        format!("~~~md\n围栏内容示例\n~~~\n\n|{image}{commit} 尾")
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn tall_image_scroll_and_lightbox_use_original_pixels_in_bounded_regions() {
    use crate::app::preview::markdown::{ImageSlot, ViewerContent};
    let dir = sample_folder("md-tall-region");
    let path = dir.join("tall.png");
    let doc = dir.join("README.md");
    let (width, height) = (144, 10000);
    let data: Vec<_> = (0..height)
        .flat_map(|y| [if y % 2 == 0 { 255 } else { 0 }, 0, 0, 255].repeat(width))
        .collect();
    std::fs::write(
        &path,
        plinth_editor::paste::encode_png(width, height, &data).unwrap(),
    )
    .unwrap();
    std::fs::write(&doc, "![长图](tall.png)\n").unwrap();
    let mut app = app_with(&doc, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let path = plinth_editor::canonical_path(&path);
    let check = |app: &App| {
        let Some(ImageSlot::Ready {
            pixels, regions, ..
        }) = app.preview.markdown.images.get(&path)
        else {
            panic!("image not loaded")
        };
        assert!(pixels.is_empty());
        assert!(regions.len() <= 2);
        let r = &regions[0];
        assert!(r.pixels.height < r.size.1 / 2);
        assert!(r.pixels.rgba.as_chunks::<4>().0.iter().any(|p| p[0] == 255));
        assert!(r.pixels.rgba.as_chunks::<4>().0.iter().any(|p| p[0] == 0));
        r.origin.1
    };
    assert_eq!(check(&app), 0);
    app.preview.markdown.set_scroll(4200.0);
    settle(&mut app);
    assert!(check(&app) > 0);
    app.open_image_view(app.hits.markdown_images[0]);
    paint(&mut app);
    let view = app.preview.markdown.diagram.as_ref().unwrap();
    assert!(view.fit < 0.1);
    let from = view.fit;
    app.zoom_diagram(1.25, None);
    assert!((app.preview.markdown.diagram.as_ref().unwrap().scale() - from * 1.25).abs() < 0.001);
    app.preview.markdown.diagram.as_mut().unwrap().zoom = Some(1.0);
    app.wait_for_images();
    let ViewerContent::Image(img) = &app.preview.markdown.diagram.as_ref().unwrap().content else {
        panic!("missing lightbox")
    };
    let detail = img.rendered.as_ref().unwrap();
    assert!(detail.origin.1 > 0 && detail.pixels.height < detail.size.1 / 2);
    assert!(
        detail
            .pixels
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[0] == 255)
    );
    // 超出原图分辨率后继续放大仍用同一块原像素。
    let bounds = (
        detail.origin,
        detail.size,
        detail.pixels.width,
        detail.pixels.height,
    );
    assert_eq!(detail.size, (width as u32, height as u32));
    app.zoom_diagram(2.0, None);
    app.wait_for_images();
    let ViewerContent::Image(img) = &app.preview.markdown.diagram.as_ref().unwrap().content else {
        panic!("missing lightbox")
    };
    let zoomed = img.rendered.as_ref().unwrap();
    assert_eq!(
        (
            zoomed.origin,
            zoomed.size,
            zoomed.pixels.width,
            zoomed.pixels.height
        ),
        bounds
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn wiki_root_images_use_exact_directories_after_document_relative_paths() {
    let dir = plinth_editor::canonical_path(&sample_folder("md-embedded-images"));
    let root = dir.join("主库");
    let folder = root.join("笔记");
    let attachments = root.join("附件/It's A B");
    std::fs::create_dir_all(&attachments).unwrap();
    std::fs::create_dir_all(folder.join("附件/It's A B")).unwrap();
    let path = folder.join("正文.md");
    let image = |w: usize| plinth_editor::paste::encode_png(w, 40, &vec![99; w * 40 * 4]).unwrap();
    std::fs::write(attachments.join("图.png"), image(80)).unwrap();
    std::fs::write(attachments.join("优先.png"), image(80)).unwrap();
    std::fs::write(folder.join("附件/It's A B/优先.png"), image(40)).unwrap();
    let src = "![[附件%2FIt%27s%20A%20B%2F图.png|160]]\n\n> ![[附件/It's A B/优先.png]]\n\n![[./附件/It's A B/图.png]]\n\n![相对](附件/It%27s%20A%20B/图.png)\n\n![[其他/图.png|别名]]\n";
    std::fs::write(&path, src).unwrap();
    let mut app = app_with(&root, false);
    app.open_path(&path);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let shown = app.preview.markdown.full_text().unwrap();
    let sizes = app
        .hits
        .markdown_images
        .iter()
        .map(|img| (img.rect.w, img.rect.h))
        .collect::<Vec<_>>();
    assert_eq!(sizes, [(160., 80.), (40., 40.)], "{shown:?}");
    assert!(
        shown.contains("其他/图.png") && shown.contains("别名") && shown.contains("相对"),
        "{shown:?}"
    );
    let hit = app.hits.markdown_images[0];
    let (x, y) = center(hit.rect);
    app.markdown_context_target(x, y);
    let expected = attachments.join("图.png");
    assert_eq!(app.preview.markdown.menu_picture.as_ref(), Some(&expected));
    app.open_image_view(hit);
    let crate::app::preview::markdown::ViewerContent::Image(img) =
        &app.preview.markdown.diagram.as_ref().unwrap().content
    else {
        panic!("missing gallery")
    };
    assert_eq!(img.gallery[img.index].path, expected);
    app.preview.markdown.diagram = None;
    let extra = dir.join("第二库");
    std::fs::create_dir_all(extra.join("附件/It's A B")).unwrap();
    std::fs::create_dir_all(extra.join("笔记")).unwrap();
    let other_image = extra.join("附件/It's A B/图.png");
    std::fs::write(&other_image, image(120)).unwrap();
    let other = extra.join("笔记/正文.md");
    std::fs::write(&other,"- ![[附件/It's A B/图.png]]\n\n| 表格 |\n| --- |\n| ![[附件/It's A B/图.png]] |\n\n![[附件/It's A B/优先.png]]\n").unwrap();
    app.add_folder(&extra);
    app.open_path(&other);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    assert_eq!(app.hits.markdown_pictures.len(), 2);
    assert!(
        app.hits
            .markdown_pictures
            .iter()
            .all(|(_, p)| p == &other_image)
    );
    app.open_path(&path);
    settle(&mut app);
    assert_eq!(app.hits.markdown_pictures[0].1, expected);
    assert_eq!(doc_text(&app), src);
    std::fs::remove_dir_all(dir).unwrap();
}

fn indexed_note_preview(path: &std::path::Path) -> App {
    let mut app = app_with(path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    for _ in 0..200 {
        app.poll_note_links();
        if app.note_links.index.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    settle(&mut app);
    assert!(app.note_links.index.is_some());
    app
}

#[test]
fn wiki_relocation_opens_the_moved_note_from_its_rewritten_embed() {
    use crate::app::workspace::relocate::{disk_note, plan_links};
    use plinth_typeset::NOTE_EMBED_OPEN;
    let dir = plinth_editor::canonical_path(&sample_folder("md-relocated-embed"));
    std::fs::create_dir(dir.join("A")).unwrap();
    let source = dir.join("Home.md");
    let from = dir.join("Draft.md");
    let to = dir.join("A/Plan.v2.md");
    std::fs::write(&source, "![[Draft#章节|计划]]\n").unwrap();
    std::fs::write(&from, "# 章节").unwrap();
    std::fs::write(dir.join("Plan.v2.md"), "# Other").unwrap();
    std::fs::rename(&from, &to).unwrap();
    let (edits, report) = plan_links(&dir, &from, &to, false, |_| true, disk_note);
    assert!(report.complete());
    assert_eq!(edits.len(), 1);
    assert_eq!(edits[0].path, source);
    std::fs::write(&source, &edits[0].next_text).unwrap();
    let mut app = indexed_note_preview(&source);
    let card = app
        .hits
        .markdown_links
        .iter()
        .find(|(_, url)| url.strip_prefix(NOTE_EMBED_OPEN) == Some("A/Plan.v2.md#章节"))
        .expect("rewritten reference should still render as a note card")
        .0;
    super::click(&mut app, center(card));
    settle(&mut app);
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&to));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn wiki_note_embeds_resolve_after_indexing_without_changing_ordinary_links() {
    use plinth_typeset::NOTE_EMBED_OPEN;
    let dir = plinth_editor::canonical_path(&sample_folder("md-embedded-notes"));
    std::fs::create_dir_all(dir.join("资料")).unwrap();
    let target = dir.join("资料/目标.md");
    std::fs::write(&target, "# 章节\n\n![[首页]]\n").unwrap();
    for f in ["同名.md", "资料/同名.md"] {
        std::fs::write(dir.join(f), "# 同名").unwrap();
    }
    let src = "[[目标]] 与 [标准链接](资料/目标.md)\n\n![[目标]]\n\n句中 ![[资料/目标.md#章节|别名]] 继续。\n\n![[同名]]\n\n![[不存在]]\n";
    let path = dir.join("首页.md");
    std::fs::write(&path, src).unwrap();
    let mut app = indexed_note_preview(&path);
    let links = &app.hits.markdown_links;
    let embeds = links
        .iter()
        .filter_map(|(r, url)| Some((center(*r), url.strip_prefix(NOTE_EMBED_OPEN)?)))
        .collect::<Vec<_>>();
    assert_eq!(
        embeds.iter().map(|(_, s)| *s).collect::<Vec<_>>(),
        ["目标", "资料/目标.md#章节", "同名"],
        "{links:?}"
    );
    assert!(
        links
            .iter()
            .any(|(_, u)| u.starts_with(plinth_preview::note_links::WIKI_TARGET))
    );
    assert!(
        links
            .iter()
            .any(|(_, u)| u.ends_with(".md") && !u.starts_with(NOTE_EMBED_OPEN))
    );
    assert!(app.hits.markdown_images.is_empty());
    assert_eq!(doc_text(&app), src);
    let (unique, duplicate) = (embeds[0].0, embeds[2].0);
    super::click(&mut app, duplicate);
    assert!(app.overlays.picker.open);
    paint(&mut app);
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&path));
    app.overlays.picker.open = false;
    settle(&mut app);
    app.track_navigation();
    super::click(&mut app, unique);
    settle(&mut app);
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&target));
    app.navigate(false);
    settle(&mut app);
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&path));
    let back = app
        .hits
        .markdown_links
        .iter()
        .find(|(_, u)| u.strip_prefix(NOTE_EMBED_OPEN) == Some("目标"))
        .unwrap()
        .0;
    assert!((center(back).1 - unique.1).abs() < 2.);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn table_source_does_not_cover_scrolled_headers_and_uses_the_menu_in_narrow_windows() {
    use crate::app::input::context_menu::{MenuCommand, MenuEntry};
    use plinth_typeset::SourceBlockKind;
    use winit::{dpi::PhysicalPosition, event::MouseScrollDelta};
    let src = format!(
        "| A |{}\n| - |{}\n| B |{}\n",
        " column |".repeat(24),
        " - |".repeat(24),
        " cell |".repeat(24)
    );
    let (mut app, dir) = live_doc("md-table-source-menu", &src);
    app.panels.sidebar.visible = false;
    for w in [1280., 600.] {
        app.frame.renderer = Some(Renderer::offscreen_with_glyphs(
            w,
            650.,
            1.,
            Palette::for_dark(false).frame_bg,
            shared_default_glyphs(),
        ));
        app.measure_fonts();
        app.relayout();
        settle(&mut app);
        let visible = app.hits.markdown_tables[0].visible;
        let before = visible.h;
        app.on_mouse_move(visible.x + 20., visible.y + 20.);
        paint(&mut app);
        let bar = app.hits.markdown_table_bar.unwrap();
        app.on_wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(
            -160., 0.,
        )));
        paint(&mut app);
        assert!(app.markdown_table_scroll(bar.key) > 0.);
        let visible = app.hits.markdown_tables[0].visible;
        assert_eq!(visible.h, before);
        app.on_mouse_move(visible.x + 20., visible.y + 20.);
        paint(&mut app);
        let btn = app
            .hits
            .markdown_source_buttons
            .iter()
            .find(|b| b.target.kind == SourceBlockKind::Table);
        if w > 1000. {
            let rect = btn.unwrap().rect;
            assert!(rect.x >= visible.right());
            assert!(app.table_cell_at(rect.x + 5., rect.y + 5.).is_none());
            app.on_mouse_move(rect.x + 3., rect.y + 4.);
            paint(&mut app);
            assert!(
                app.hits
                    .markdown_source_buttons
                    .iter()
                    .any(|b| b.rect == rect)
            );
            super::click(&mut app, center(rect));
            settle(&mut app);
            let (x, y) = center(rect);
            let close = app.source_button_at(x, y).unwrap();
            assert_eq!(close.button, crate::app::hits::SourceButtonKind::Close);
            assert_eq!(close.rect, rect);
            assert!(close.target.rect.y >= visible.bottom());
            super::click(&mut app, center(rect));
            settle(&mut app);
            assert!(app.preview.markdown.source_drawer.is_none());
            let hit = &app.hits.markdown_tables[0];
            let divider = plinth_richtext::table::col_boundaries(hit)
                .into_iter()
                .find(|x| *x > visible.x + 15. && *x < visible.right() - 15.)
                .unwrap();
            let (block, col) = app.table_col_resize_at(divider, visible.y + 16.).unwrap();
            assert!(app.start_table_col_resize(block, col, divider));
            app.drag_table_col_resize(divider + 25.);
            app.finish_table_col_resize();
            assert!(app.table_has_custom_widths(block));
            app.reset_table_col_widths(block);
        } else {
            assert!(btn.is_none(), "{visible:?}");
            let menu = app
                .hits
                .markdown_links
                .iter()
                .find(|(_, u)| u.contains("menu-table:"))
                .unwrap()
                .0;
            super::click(&mut app, center(menu));
            paint(&mut app);
            assert!(
                app.overlays
                    .context_menu
                    .as_ref()
                    .unwrap()
                    .entries
                    .iter()
                    .any(|e| matches!(
                        e,
                        MenuEntry::Item(MenuCommand::Table("source-table"), true)
                    ))
            );
            let delayed = app.overlays.context_menu.clone();
            app.run_menu_command(MenuCommand::Table("source-table"));
            settle(&mut app);
            let open = app
                .hits
                .markdown_source_targets
                .iter()
                .find(|t| t.drawer_open)
                .unwrap();
            assert!(open.rect.y >= visible.bottom());
            assert_eq!(open.preview_rect.unwrap().y, visible.y);
            named_key(&mut app, NamedKey::Escape);
            settle(&mut app);
            assert_eq!(doc_text(&app), src);
            app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(0);
            app.run(Command::Paste("前文\n\n".into()));
            assert!(app.parse_markdown_inline());
            app.overlays.context_menu = delayed;
            app.run_menu_command(MenuCommand::Table("source-table"));
            assert!(app.preview.markdown.source_drawer.is_none());
            app.run(Command::Undo);
            settle(&mut app);
        }
    }
    assert_eq!(doc_text(&app), src);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn inline_format_history_restores_the_original_selection_and_planned_landing() {
    use plinth_core::Selection;
    for eol in ["\n", "\r\n"] {
        for before in [Selection::point(1), Selection::new(2, 0)] {
            let original = format!("甲乙{eol}");
            let (mut app, dir) = live_doc("format-selection-history", &original);
            app.editor.active_mut().unwrap().selection = before;
            app.live_format_pair("<u>", "</u>");
            let formatted = doc_text(&app);
            let after = app.editor.active().unwrap().selection;
            assert!(
                formatted.contains("<u>") && formatted.contains("</u>"),
                "{formatted}"
            );
            app.run(Command::Undo);
            assert_eq!(doc_text(&app), original);
            assert_eq!(app.editor.active().unwrap().selection, before);
            app.run(Command::Redo);
            assert_eq!(doc_text(&app), formatted);
            assert_eq!(app.editor.active().unwrap().selection, after);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn entering_over_a_reversed_selection_restores_its_direction_on_undo() {
    use plinth_core::Selection;
    for eol in ["\n", "\r\n"] {
        let source = format!("甲乙丙丁{eol}");
        let (mut app, dir) = live_doc("enter-direction-history", &source);
        let before = Selection::new(3, 1);
        app.editor.active_mut().unwrap().selection = before;
        named_key(&mut app, NamedKey::Enter);
        let entered = doc_text(&app);
        let doc = app.editor.active().unwrap();
        let after = (doc.selection, doc.paragraph_starts().to_vec());
        assert_ne!(entered, source);
        app.run(Command::Undo);
        assert_eq!(doc_text(&app), source);
        assert_eq!(app.editor.active().unwrap().selection, before);
        app.run(Command::Redo);
        let doc = app.editor.active().unwrap();
        assert_eq!(doc_text(&app), entered);
        assert_eq!(
            (doc.selection, doc.paragraph_starts()),
            (after.0, after.1.as_slice())
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn inline_snippet_replaces_trigger_and_restores_the_placeholder_in_one_step() {
    use plinth_core::Selection;
    for eol in ["\r\n", "\n"] {
        let original = format!("首段{eol}甲/kw乙");
        let (mut app, dir) = live_doc("snippet-history", &original);
        put_caret(&mut app, "/kw", true);
        let before = app.editor.active().unwrap().selection;
        let revision = app.editor.active().unwrap().revision;
        assert!(app.apply_snippet("上\n下$0尾", true, before.head - 3));
        let expected = format!("首段{eol}甲上{eol}下尾乙");
        let after = Selection::point(expected.chars().count() - 2);
        assert_eq!(doc_text(&app), expected);
        assert_eq!(app.editor.active().unwrap().selection, after);
        assert_eq!(app.editor.active().unwrap().revision, revision + 1);
        app.run(Command::Undo);
        assert_eq!(doc_text(&app), original);
        assert_eq!(app.editor.active().unwrap().selection, before);
        app.run(Command::Redo);
        assert_eq!(doc_text(&app), expected);
        assert_eq!(app.editor.active().unwrap().selection, after);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn automatic_separator_owns_only_its_second_undo_step() {
    use plinth_core::Selection;
    for eol in ["\n", "\r\n"] {
        let source = format!("正文{eol}{eol}***");
        let raw = format!("{source}{eol}");
        let transformed = format!("{raw}{eol}");
        let (mut app, dir) = live_doc("rule-paragraph-history", &source);
        put_caret(&mut app, "***", true);
        app.start_live_editing();
        named_key(&mut app, NamedKey::Enter);
        let check = |app: &App, text: &str, starts: &[usize]| {
            let doc = app.editor.active().unwrap();
            assert_eq!(doc_text(app), text);
            assert_eq!(doc.selection, Selection::point(text.chars().count()));
            assert_eq!(doc.paragraph_starts(), starts);
        };
        check(&app, &transformed, &[transformed.len()]);
        for (command, text) in [
            (Command::Undo, &raw),
            (Command::Undo, &source),
            (Command::Redo, &raw),
        ] {
            app.run(command);
            check(&app, text, &[]);
        }
        app.run(Command::Redo);
        check(&app, &transformed, &[transformed.len()]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn ordinary_typing_undo_stops_at_the_paragraph_break() {
    for eol in ["\n", "\r\n"] {
        let source = format!("甲{eol}{eol}乙");
        let (mut app, dir) = live_doc("typing-after-enter", &source);
        put_caret(&mut app, "甲", true);
        named_key(&mut app, NamedKey::Enter);
        let entered = doc_text(&app);
        let doc = app.editor.active().unwrap();
        let caret = doc.selection;
        let starts = doc.paragraph_starts().to_vec();
        assert!(!starts.is_empty());
        for text in ["a", "b"] {
            app.run(Command::Insert(text.into()));
        }
        let typed = doc_text(&app);
        assert!(typed.contains("ab"));
        app.run(Command::Undo);
        assert_eq!(doc_text(&app), entered);
        let doc = app.editor.active().unwrap();
        assert_eq!(doc.selection, caret);
        assert_eq!(doc.paragraph_starts(), starts);
        app.run(Command::Undo);
        assert_eq!(doc_text(&app), source);
        app.run(Command::Redo);
        app.run(Command::Redo);
        assert_eq!(doc_text(&app), typed);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn structural_keys_defer_to_multiple_cursors() {
    use plinth_core::Selection;
    use winit::keyboard::Key;

    let source = "甲\n乙";
    let (mut app, dir) = live_doc("multi-structural-keys", source);
    let cursors = vec![Selection::point(1), Selection::point(3)];
    app.editor
        .active_mut()
        .unwrap()
        .set_selections(cursors.clone(), 0);
    for key in [
        NamedKey::Enter,
        NamedKey::Tab,
        NamedKey::Backspace,
        NamedKey::Delete,
    ] {
        assert!(!app.markdown_key(&Key::Named(key), false), "{key:?}");
        assert_eq!(doc_text(&app), source);
        assert_eq!(
            app.editor.active().unwrap().selections(),
            (cursors.clone(), 0)
        );
    }
    named_key(&mut app, NamedKey::Enter);
    assert_eq!(doc_text(&app), "甲\n\n乙\n");
    assert!(app.editor.active().unwrap().has_cursors());
    app.run(Command::Undo);
    assert_eq!(doc_text(&app), source);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn structural_keys_leave_the_source_intact_until_ime_commit() {
    let source = "前文\n\n```rust\n\n后文\n";
    let (mut app, dir) = live_doc("ime-fence-enter", source);
    put_caret(&mut app, "```rust", true);
    let before = app.editor.active().unwrap().selection;
    app.on_ime(Ime::Preedit("kong".into(), Some((4, 4))));
    for key in [
        NamedKey::Enter,
        NamedKey::Tab,
        NamedKey::Backspace,
        NamedKey::Delete,
    ] {
        named_key(&mut app, key);
        assert_eq!(doc_text(&app), source, "{key:?}");
        assert_eq!(app.editor.active().unwrap().selection, before);
    }
    app.on_ime(Ime::Commit("空".into()));
    assert_eq!(doc_text(&app), source.replace("rust", "rust空"));
    app.run(Command::Undo);
    assert_eq!(doc_text(&app), source);

    // 取消组字后下一个真实回车仍应触发围栏补全。
    app.on_ime(Ime::Preedit("qu".into(), Some((2, 2))));
    app.on_ime(Ime::Preedit(String::new(), None));
    named_key(&mut app, NamedKey::Enter);
    assert_eq!(with_caret(&app), "前文\n\n```rust\n|\n```\n\n后文\n");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn html_image_resize_preserves_unicode_spacing_and_undo_restores_the_caret() {
    let dir = sample_folder("md-resize-unicode");
    let path = dir.join("images.md");
    let png = plinth_editor::paste::encode_png(48, 40, &[100; 48 * 40 * 4]).unwrap();
    std::fs::write(dir.join("a.png"), png).unwrap();
    // A standalone malformed tag is literal Markdown. An HTML block exposes it to the menu.
    let source = "前文\n\n<p><img src=\"a.png\" alt=\"示例\" /　></p>\n\n后文\n";
    std::fs::write(&path, source).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    put_caret(&mut app, "后文", true);
    app.preview.markdown.menu_image = Some(app.hits.markdown_images[0]);
    app.resize_image_to(50);
    assert_eq!(
        doc_text(&app),
        source.replace(" /　>", " width=\"50%\" /　>")
    );
    app.run(Command::Undo);
    assert_eq!(with_caret(&app), source.replace("后文", "后文|"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn cross_container_replace_undo_redo_and_line_breaks_toggle() {
    use plinth_richtext::{ByteOffset, Decoration, DecorationId, DecorationLayer, MarkStyle};

    let initial = "> quote start\n> quote end\n\n- list one\n- list two\n\nTail\n";
    let (mut app, dir) = live_doc("matrix-m5", initial);
    settle(&mut app);

    // Register a persistent decoration on `Tail` and verify it maps + survives line-break toggle.
    let tail_start = initial.find("Tail").unwrap();
    app.preview
        .markdown
        .session
        .decorations
        .upsert(Decoration::mark(
            DecorationId(901),
            DecorationLayer::Annotation,
            ByteOffset::range(tail_start..tail_start + "Tail".len()),
            MarkStyle::SolidUnderline(plinth_render::Color::hex(0x44aa88)),
        ));

    // 1. Cross-container selection replace (from `quote end` across blank gap into `list one`).
    let from = initial.find("quote end").unwrap();
    let to = initial.find("list one").unwrap() + "list one".len();
    {
        let doc = app.editor.active_mut().unwrap();
        let rope = doc.text().rope().unwrap();
        doc.selection = plinth_core::Selection::new(rope.byte_to_char(from), rope.byte_to_char(to));
    }
    app.start_live_editing();
    app.run(plinth_editor::Command::Insert("merged line".into()));
    settle(&mut app);
    assert!(doc_text(&app).contains("merged line"));
    assert_parsed_matches_full(&app);

    let new_tail_start = doc_text(&app).find("Tail").unwrap();
    assert_eq!(
        app.preview
            .markdown
            .session
            .decorations
            .get(DecorationId(901))
            .map(|d| d.range.clone()),
        Some(ByteOffset::range(
            new_tail_start..new_tail_start + "Tail".len()
        ))
    );

    // 2. Toggle MarkdownPreserveLineBreaks off & on while keeping decoration & live editing active.
    app.settings_toggle(crate::layout::Setting::MarkdownPreserveLineBreaks);
    settle(&mut app);
    assert!(!app.markdown_preserve_line_breaks());
    assert!(app.live_editing());
    assert!(
        app.preview
            .markdown
            .session
            .decorations
            .get(DecorationId(901))
            .is_some()
    );
    assert_parsed_matches_full(&app);

    app.settings_toggle(crate::layout::Setting::MarkdownPreserveLineBreaks);
    settle(&mut app);
    assert!(app.markdown_preserve_line_breaks());
    assert_parsed_matches_full(&app);

    // 3. Undo and Redo restore exact cross-container source and decoration anchor.
    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), initial);
    assert_parsed_matches_full(&app);

    app.run(plinth_editor::Command::Redo);
    settle(&mut app);
    assert!(doc_text(&app).contains("merged line"));
    assert_parsed_matches_full(&app);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn badge_triggers_reclaim_overlay_ownership_and_reject_stale_keys() {
    use crate::app::input::context_menu::{
        ContextMenu, MenuCommand, MenuEntry, MenuTarget, TableMenuKind,
    };
    use plinth_richtext::overlay::{ActiveOverlay, ControlOverlay};
    use winit::keyboard::{Key, NamedKey};

    let md = "> [!NOTE]\n> body\n\n| a | b |\n|---|---|\n| c | d |\n\n```rust\nlet x = 1;\n```\n";
    let (mut app, dir) = live_doc("md-badge-overlay-ownership", md);
    paint(&mut app);

    let doc_id = app.editor.active().unwrap().id;
    let doc_rev = app.editor.active().unwrap().revision;
    let table = app.hits.markdown_tables[0].clone();
    app.preview.markdown.table_selection = Some(crate::app::preview::markdown::TableSelection {
        doc: doc_id,
        revision: doc_rev,
        block: table.block,
        range: table.range.clone(),
        anchor: (0, 0),
        focus: (0, 0),
    });
    app.overlays.context_menu = Some(ContextMenu {
        target: MenuTarget::TableHandle {
            version: app.hits.markdown_version.unwrap(),
            block: table.block,
            range: table.range.clone(),
            kind: TableMenuKind::Table,
        },
        entries: vec![MenuEntry::Item(MenuCommand::Table("delete"), true)],
        popup: None,
    });
    app.activate_markdown_control(ControlOverlay::Menu, false);
    app.preview.markdown.toolbar = Some((doc_id, plinth_core::Selection::new(0, 2)));
    assert!(app.selection_toolbar().is_none());

    // 徽标触发（代码块语言）清空之前的菜单、选区浮层与表格选区，并成为单一所有者。
    let fence_byte = md.find("```rust").unwrap();
    app.open_code_language_picker(fence_byte, plinth_render::Rect::new(10.0, 10.0, 40.0, 20.0));
    assert!(app.overlays.context_menu.is_none());
    assert!(app.preview.markdown.table_selection.is_none());
    assert!(app.preview.markdown.toolbar.is_none());
    assert!(matches!(
        app.preview.markdown.session.overlays.active,
        ActiveOverlay::Trigger(_)
    ));

    paint(&mut app);
    assert!(app.hits.suggest_card().is_some());

    // 若文档版本已变化而候选帧未刷新，`suggest_key` 不得盗用旧候选提交。
    app.run(plinth_editor::Command::Insert("!".into()));
    assert!(!app.suggest_key(&Key::Named(NamedKey::Enter)));

    // 若控制浮层接管所有权，即使画面上仍有旧卡片矩形，也不得由 suggest_key 处理按键。
    app.activate_markdown_control(ControlOverlay::Menu, false);
    assert!(!app.suggest_key(&Key::Named(NamedKey::Enter)));
    assert!(app.selection_toolbar().is_none());

    // 撤销测试用插入以恢复合法的 Callout 首行，再验证 Callout 徽标改为打开系统/浮层菜单，
    // 同样清掉旧选区与触发浮层并接管控制所有权。
    app.run(plinth_editor::Command::Undo);
    app.preview.markdown.table_selection = Some(crate::app::preview::markdown::TableSelection {
        doc: doc_id,
        revision: app.editor.active().unwrap().revision,
        block: table.block,
        range: table.range,
        anchor: (0, 0),
        focus: (0, 0),
    });
    app.preview.markdown.toolbar = Some((doc_id, plinth_core::Selection::new(0, 2)));
    app.open_callout_picker(0, plinth_render::Rect::new(10.0, 10.0, 40.0, 20.0));
    assert!(matches!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(MenuTarget::CalloutKind { .. })
    ));
    assert!(app.preview.markdown.table_selection.is_none());
    assert!(app.preview.markdown.toolbar.is_none());
    assert!(app.hits.suggest_card().is_none());
    assert!(matches!(
        app.preview.markdown.session.overlays.active,
        ActiveOverlay::Control(control) if control.kind == ControlOverlay::Menu
    ));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[inline(never)]
fn unmapped_reload_sanitizes_decorations_and_search_hash_tracks_middle_matches() {
    use plinth_richtext::{
        ByteOffset, Decoration, DecorationId, DecorationLayer, MarkStyle, WidgetStyle,
    };

    let md = "xyz AAA xyz BBB xyz\n";
    let (mut app, dir) = live_doc("ch05-08-deco-search", md);
    let pt = point_of(&app, 1);
    super::click(&mut app, pt);
    paint(&mut app);

    // 1. Search decoration key detects changes in middle matches even when endpoints & count match.
    app.open_search(false);
    app.bars.find.input.set_text("xyz");
    app.bars.search.set_query("xyz");
    app.search_changed();
    paint(&mut app);
    let middle_before: Vec<usize> = app
        .preview
        .markdown
        .session
        .decorations
        .in_layer(DecorationLayer::Search)
        .map(|d| d.range.start.0)
        .collect();
    assert_eq!(middle_before.len(), 3);

    // Shift only the middle match ("AAA xyz BBB" -> "AA xyz BBBB"): count, first, last, and current match stay equal.
    let mid_start = md.find("AAA xyz BBB").unwrap();
    let mid_end = mid_start + "AAA xyz BBB".len();
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::new(mid_start, mid_end);
    app.run(plinth_editor::Command::Insert("AA xyz BBBB".into()));
    settle(&mut app);
    app.search_changed();
    paint(&mut app);
    let middle_after: Vec<usize> = app
        .preview
        .markdown
        .session
        .decorations
        .in_layer(DecorationLayer::Search)
        .map(|d| d.range.start.0)
        .collect();
    assert_eq!(middle_after.len(), 3);
    assert_eq!(middle_before[0], middle_after[0]);
    assert_eq!(middle_before[2], middle_after[2]);
    assert_ne!(middle_before[1], middle_after[1]);

    // 2. Unmapped revision jump (> EDIT_LOG sealed edits) clears AiPreview and clamps Annotation.
    app.preview
        .markdown
        .session
        .decorations
        .upsert(Decoration::inline_widget(
            DecorationId(50),
            DecorationLayer::AiPreview,
            ByteOffset(16),
            "ghost",
            WidgetStyle {
                color: plinth_render::Color::hex(0x888888),
                background: None,
                italic: true,
            },
        ));
    let len_now = doc_text(&app).len();
    app.preview
        .markdown
        .session
        .decorations
        .upsert(Decoration::mark(
            DecorationId(51),
            DecorationLayer::Annotation,
            ByteOffset::range(4..len_now - 1),
            MarkStyle::SolidUnderline(plinth_render::Color::hex(0x3366ff)),
        ));
    app.sync_markdown_decorations();

    // Perform 70 sealed edits (> EDIT_LOG=64) so byte_changes_since(prev_rev) returns None.
    for _ in 0..70 {
        app.editor.active_mut().unwrap().history.seal();
        app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(0);
        app.run(plinth_editor::Command::Insert("a".into()));
    }
    app.editor.active_mut().unwrap().history.seal();
    app.run(plinth_editor::Command::SelectAll);
    app.run(plinth_editor::Command::Insert("abc 中文\n".into()));
    settle(&mut app);
    app.sync_markdown_decorations();

    assert_eq!(
        app.preview
            .markdown
            .session
            .decorations
            .layer_len(DecorationLayer::AiPreview),
        0
    );
    let clamped = app
        .preview
        .markdown
        .session
        .decorations
        .get(DecorationId(51))
        .unwrap()
        .range
        .clone();
    let new_text = doc_text(&app);
    assert!(new_text.is_char_boundary(clamped.start.0));
    assert!(new_text.is_char_boundary(clamped.end.0));
    assert!(clamped.end.0 <= new_text.len());

    let _ = std::fs::remove_dir_all(&dir);
}
