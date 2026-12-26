//! 光标、空行和可编辑位置。

use super::*;

fn last_top(app: &App) -> f32 {
    *app.preview
        .markdown
        .session
        .layout
        .as_ref()
        .unwrap()
        .tops()
        .last()
        .unwrap()
}

#[test]
fn session_paragraph_enter_adds_one_row_and_reopen_folds_only_the_view() {
    use plinth_editor::Command;
    use winit::keyboard::NamedKey;
    for eol in ["\n", "\r\n"] {
        let source = format!("甲{eol}{eol}乙");
        let (mut app, dir) = live_doc("session-paragraphs", &source);
        put_caret(&mut app, "甲", true);
        app.start_live_editing();
        let step = last_top(&app);
        for n in 1..=6 {
            named_key(&mut app, NamedKey::Enter);
            paint_once(&mut app);
            let first_frame = (last_top(&app), caret_screen_y(&app));
            settle(&mut app);
            assert!(
                (first_frame.0 - last_top(&app)).abs() < 0.5
                    && (first_frame.1 - caret_screen_y(&app)).abs() < 0.5,
                "Enter {n}: {first_frame:?} -> {:?}",
                (last_top(&app), caret_screen_y(&app))
            );
            assert!(
                (last_top(&app) - step * (n + 1) as f32).abs() < 0.5,
                "Enter {n}: step {step}, got {}",
                last_top(&app)
            );
            assert_eq!(
                with_caret(&app),
                format!("甲{}|{eol}{eol}乙", eol.repeat(2 * n))
            );
        }
        let expanded = doc_text(&app);
        app.set_preview_mode(PreviewMode::Source);
        paint_once(&mut app);
        app.set_preview_mode(PreviewMode::Preview);
        settle(&mut app);
        assert!((last_top(&app) - step * 7.0).abs() < 0.5);
        assert_eq!(doc_text(&app), expanded);
        app.run(Command::Undo);
        settle(&mut app);
        assert!((last_top(&app) - step * 6.0).abs() < 0.5);
        app.run(Command::Redo);
        settle(&mut app);
        assert!((last_top(&app) - step * 7.0).abs() < 0.5);
        assert_eq!(doc_text(&app), expanded);
        for n in (0..6).rev() {
            named_key(&mut app, NamedKey::Backspace);
            settle(&mut app);
            assert_eq!(
                with_caret(&app),
                format!("甲{}|{eol}{eol}乙", eol.repeat(2 * n))
            );
            assert!((last_top(&app) - step * (n + 1) as f32).abs() < 0.5);
        }
        assert_eq!(doc_text(&app), source);
        for _ in 0..6 {
            app.run(Command::Undo);
        }
        settle(&mut app);
        assert_eq!(doc_text(&app), expanded);
        app.save_active();
        settle(&mut app);
        let path = dir.join("LIVE.md");
        assert_eq!(std::fs::read(&path).unwrap(), expanded.as_bytes());
        let other = dir.join("other.md");
        std::fs::write(&other, "另一篇").unwrap();
        app.open_path(&other);
        settle(&mut app);
        app.open_path(&path);
        app.set_preview_mode(PreviewMode::Preview);
        settle(&mut app);
        assert!((last_top(&app) - step * 7.0).abs() < 0.5);
        app.close_tab(app.editor.active.unwrap());
        app.open_path(&path);
        app.set_preview_mode(PreviewMode::Preview);
        settle(&mut app);
        assert_eq!(doc_text(&app), expanded);
        assert!((last_top(&app) - step).abs() < 0.5);
        assert_eq!(std::fs::read(&path).unwrap(), expanded.as_bytes());
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn session_paragraph_exit_list_reserves_the_row_until_reopen() {
    use plinth_editor::Command;
    use winit::{event::Ime, keyboard::NamedKey};

    for (list, marker) in [
        ("- 1\n- 2\n- 3", "- "),
        ("1. 1\n2. 2\n3. 3", "4. "),
        ("- [x] 3", "- [ ] "),
    ] {
        for eol in ["\n", "\r\n"] {
            let list = list.replace('\n', eol);
            let suffix = format!("{eol}{eol}正文");
            let (mut app, dir) = live_doc("paragraph-list", &format!("{list}{suffix}"));
            put_caret(&mut app, &list, true);
            app.start_live_editing();
            let initial_top = last_top(&app);
            named_key(&mut app, NamedKey::Enter);
            settle(&mut app);
            let top = last_top(&app);
            assert!(top > initial_top);
            let empty_item = format!("{list}{eol}{marker}|{suffix}");
            assert_eq!(with_caret(&app), empty_item);
            named_key(&mut app, NamedKey::Enter);
            paint_once(&mut app);
            let first = last_top(&app);
            settle(&mut app);
            let exit = format!("{list}{eol}{eol}|{suffix}");
            assert_eq!(with_caret(&app), exit);
            assert!(
                (last_top(&app) - top).abs() < 0.5 && (first - top).abs() < 0.5,
                "{list:?} next block: {top} -> {first} -> {}",
                last_top(&app)
            );
            let y = caret_screen_y(&app);
            app.run(Command::Undo);
            settle(&mut app);
            assert_eq!(with_caret(&app), empty_item);
            app.run(Command::Redo);
            settle(&mut app);
            assert_eq!(with_caret(&app), exit);
            assert!((last_top(&app) - top).abs() < 0.5);
            app.on_ime(Ime::Preedit("zi".into(), Some((2, 2))));
            paint_once(&mut app);
            assert!((last_top(&app) - top).abs() < 0.5);
            app.on_ime(Ime::Preedit(String::new(), None));
            app.on_ime(Ime::Commit("字".into()));
            settle(&mut app);
            assert_eq!(with_caret(&app), exit.replace('|', "字|"));
            assert!((last_top(&app) - top).abs() < 0.5);
            named_key(&mut app, NamedKey::Backspace);
            settle(&mut app);
            assert_eq!(with_caret(&app), exit);
            assert!((last_top(&app) - top).abs() < 0.5);
            named_key(&mut app, NamedKey::Enter);
            settle(&mut app);
            let step = top - initial_top;
            assert!((caret_screen_y(&app) - y - step).abs() < 0.5);
            assert!((last_top(&app) - top - step).abs() < 0.5);
            named_key(&mut app, NamedKey::Backspace);
            settle(&mut app);
            assert_eq!(with_caret(&app), exit);
            assert!((last_top(&app) - top).abs() < 0.5);
            app.save_active();
            settle(&mut app);
            let path = dir.join("LIVE.md");
            app.close_tab(app.editor.active.unwrap());
            app.open_path(&path);
            app.set_preview_mode(PreviewMode::Preview);
            settle(&mut app);
            assert_eq!(doc_text(&app), exit.replace('|', ""));
            assert!((last_top(&app) - initial_top).abs() < 0.5);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn session_paragraph_exit_at_eof_keeps_moving_on_each_prose_enter() {
    use winit::keyboard::NamedKey;
    for source in ["- 1\n- 2\n- 3", "> 引用", "- [x] 任务", "1. 编号"] {
        let (mut app, dir) = live_doc("paragraph-list-tail", source);
        put_caret(&mut app, source, true);
        app.start_live_editing();
        for _ in 0..2 {
            named_key(&mut app, NamedKey::Enter);
        }
        settle(&mut app);
        let start = caret_screen_y(&app);
        named_key(&mut app, NamedKey::Enter);
        settle(&mut app);
        let step = caret_screen_y(&app) - start;
        assert!(step > 1., "{source}: {:?}", with_caret(&app));
        named_key(&mut app, NamedKey::Enter);
        settle(&mut app);
        assert!((caret_screen_y(&app) - start - 2. * step).abs() < 0.5);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn session_paragraph_exit_in_middle_of_list_keeps_structural_backspace() {
    use winit::keyboard::NamedKey;
    let (mut app, dir) = live_doc("exit-middle", "- 甲\n- 乙");
    put_caret(&mut app, "甲", true);
    app.start_live_editing();
    for _ in 0..2 {
        named_key(&mut app, NamedKey::Enter);
    }
    settle(&mut app);
    assert_eq!(with_caret(&app), "- 甲\n\n|\n\n- 乙");
    named_key(&mut app, NamedKey::Backspace);
    settle(&mut app);
    assert_eq!(with_caret(&app), "- 甲|\n- 乙");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn session_paragraph_exit_block_stays_above_following_text() {
    use winit::keyboard::{Key, ModifiersState, NamedKey};
    for (block, anchor, cmd, shift) in [
        ("> 引用\n> ", "\n> ", false, false),
        ("~~~sh\napt\n~~~", "apt", true, false),
        ("| A | B |\n| --- | --- |\n| cell | x |", "cell", true, true),
        ("***", "***", false, false),
    ] {
        let (mut app, dir) = live_doc("paragraph-exit", &format!("{block}\n\n正文"));
        put_caret(&mut app, anchor, true);
        app.start_live_editing();
        let top = last_top(&app);
        app.pointer.modifiers.set(ModifiersState::SHIFT, shift);
        assert!(
            app.markdown_key(&Key::Named(NamedKey::Enter), cmd),
            "{block}"
        );
        app.pointer.modifiers = ModifiersState::empty();
        settle(&mut app);
        let new_top = last_top(&app);
        let exit = with_caret(&app);
        app.run(plinth_editor::Command::Insert("字".into()));
        settle(&mut app);
        assert!(
            (last_top(&app) - new_top).abs() < 0.5,
            "{exit:?}: {top} -> {new_top} -> {}",
            last_top(&app)
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn session_paragraph_exit_virtual_tail_reserves_both_rows() {
    use winit::keyboard::NamedKey;
    let (mut app, dir) = live_doc("paragraph-tail-enter", "正文");
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    let x = laid.column_bounds().0 + 10.;
    let y = app.preview.markdown.area.y + laid.height() - app.preview.markdown.scroll() + 20.;
    app.on_mouse_move(x, y);
    app.on_mouse_down_with_click_count(MouseButton::Left, Some(1));
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);
    assert!(app.virtual_tail_active());
    let start = app.ime.cursor.unwrap().y;
    named_key(&mut app, NamedKey::Enter);
    settle(&mut app);
    let next = app.ime.cursor.unwrap().y;
    assert!(
        next > start + 1.,
        "{start} -> {next}, {:?}",
        with_caret(&app)
    );
    named_key(&mut app, NamedKey::Enter);
    settle(&mut app);
    assert!((app.ime.cursor.unwrap().y - next - (next - start)).abs() < 0.5);
    for expected in ["正文\n\n\n|", "正文\n\n|", "正文|"] {
        named_key(&mut app, NamedKey::Backspace);
        settle(&mut app);
        assert_eq!(with_caret(&app), expected);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn session_paragraph_exit_rule_can_undo_and_redo_the_empty_paragraph() {
    use plinth_editor::Command;
    use winit::keyboard::NamedKey;
    let (mut app, dir) = live_doc("paragraph-rule", "前文\n\n***");
    put_caret(&mut app, "***", true);
    app.start_live_editing();
    named_key(&mut app, NamedKey::Enter);
    settle(&mut app);
    assert_eq!(with_caret(&app), "前文\n\n***\n\n|");
    app.run(Command::Undo);
    settle(&mut app);
    assert_eq!(with_caret(&app), "前文\n\n***\n|");
    app.run(Command::Redo);
    settle(&mut app);
    let y = caret_screen_y(&app);
    named_key(&mut app, NamedKey::Enter);
    settle(&mut app);
    assert!(caret_screen_y(&app) > y + 1.);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn session_paragraph_at_document_start_and_empty_file() {
    use winit::keyboard::NamedKey;
    for custom in [false, true] {
        for source in ["", "乙", "甲\n\n乙", "甲"] {
            let (mut app, dir) = live_doc("session-edges", source);
            if custom {
                app.config.markdown_custom_font_size = Some(true);
                app.config.markdown_font_size = Some(20.0);
                app.config.markdown_line_height = Some(1.8);
                app.config.markdown_paragraph_spacing = Some(0.6);
                settle(&mut app);
            }
            if source.contains('乙') {
                put_caret(&mut app, "乙", false);
            } else if source == "甲" {
                put_caret(&mut app, "甲", true);
            }
            app.start_live_editing();
            settle(&mut app);
            let initial = caret_screen_y(&app);
            let step = app.markdown_base_size()
                * (app.markdown_line_height() + app.markdown_paragraph_gap());
            for n in 1..=4 {
                named_key(&mut app, NamedKey::Enter);
                settle(&mut app);
                let dy = caret_screen_y(&app) - initial;
                assert!(
                    (dy - step * n as f32).abs() < 1.0,
                    "{source:?} n={n} dy={dy} step={step}, {:?}",
                    with_caret(&app)
                );
            }
            let y = app.ime.cursor.unwrap().y;
            app.run(plinth_editor::Command::Insert("开".into()));
            settle(&mut app);
            assert!(
                (app.ime.cursor.unwrap().y - y).abs() < 1.0,
                "{source:?} {}",
                with_caret(&app)
            );
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn session_paragraph_forward_delete_retracts_one_row_at_a_time() {
    use winit::keyboard::NamedKey;
    let (mut app, dir) = live_doc("session-delete", "甲\n\n乙");
    put_caret(&mut app, "甲", true);
    app.start_live_editing();
    let step = last_top(&app);
    for _ in 0..4 {
        named_key(&mut app, NamedKey::Enter);
    }
    settle(&mut app);
    assert!((last_top(&app) - step * 5.).abs() < 0.5);
    put_caret(&mut app, "甲", true);
    for n in (0..4).rev() {
        named_key(&mut app, NamedKey::Delete);
        settle(&mut app);
        assert_eq!(
            with_caret(&app),
            format!("甲|{}乙", "\n".repeat((n + 1) * 2))
        );
        assert!((last_top(&app) - step * (n + 1) as f32).abs() < 0.5);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn session_paragraph_first_character_keeps_heading_and_fence_spacing() {
    use winit::{event::Ime, keyboard::NamedKey};
    for (prefix, anchor) in [
        ("# 标题", "标题"),
        ("## 标题", "标题"),
        ("###### 标题", "标题"),
        ("~~~sh\napt\n~~~", "\n~~~"),
    ] {
        for n in [2, 3, 7] {
            let source = format!("{prefix}{}下一段", "\n".repeat(n));
            let (mut app, dir) = live_doc("session-heading", &source);
            put_caret(&mut app, anchor, true);
            app.start_live_editing();
            let before = last_top(&app);
            named_key(&mut app, NamedKey::Enter);
            settle(&mut app);
            let y = last_top(&app);
            assert!(
                y > before,
                "{prefix} n={n} {before} -> {y}, {:?}",
                with_caret(&app)
            );
            let caret = app.ime.cursor.unwrap().y;
            app.on_ime(Ime::Preedit("shi".into(), Some((3, 3))));
            paint_once(&mut app);
            assert!((last_top(&app) - y).abs() < 0.5);
            app.on_ime(Ime::Preedit(String::new(), None));
            app.on_ime(Ime::Commit("是".into()));
            paint_once(&mut app);
            assert!(
                (last_top(&app) - y).abs() < 0.5,
                "first frame {prefix} n={n}, {y} -> {}",
                last_top(&app)
            );
            settle(&mut app);
            assert_eq!(
                doc_text(&app),
                format!("{prefix}\n\n是{}下一段", "\n".repeat(n))
            );
            assert!(
                (last_top(&app) - y).abs() < 0.5,
                "{prefix} n={n}, {y} -> {}",
                last_top(&app)
            );
            assert!((app.ime.cursor.unwrap().y - caret).abs() < 1.);
            named_key(&mut app, NamedKey::Backspace);
            settle(&mut app);
            assert!((last_top(&app) - y).abs() < 0.5);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn a_single_line_break_keeps_the_live_caret_on_the_typed_row() {
    use winit::{event::Ime, keyboard::NamedKey};

    for (name, keep, prefix, suffix) in [
        ("keep", true, "正文\n", ""),
        ("join", false, "正文\n", ""),
        ("keep-mid", true, "正文\r\n", "\r\n\r\n下段"),
        ("join-mid", false, "正文\r\n", "\r\n\r\n下段"),
        ("hard", false, "正文  \n", ""),
    ] {
        let source = format!("{prefix}{suffix}");
        let (mut app, dir) = live_doc(&format!("single-break-{name}"), &source);
        app.config.markdown_custom_font_size = Some(true);
        app.config.markdown_font_size = Some(20.0);
        app.config.markdown_line_height = Some(1.8);
        app.config.markdown_first_line_indent = Some(2);
        app.config.markdown_typewriter = Some(true);
        if app.markdown_preserve_line_breaks() != keep {
            app.settings_toggle(crate::layout::Setting::MarkdownPreserveLineBreaks);
        }
        put_caret(&mut app, prefix, true);
        app.start_live_editing();
        settle(&mut app);
        let empty = app.ime.cursor.unwrap();
        assert_eq!(with_caret(&app), format!("{prefix}|{suffix}"));
        app.on_ime(Ime::Preedit("ni".into(), Some((2, 2))));
        paint_once(&mut app);
        let preedit = app.ime.cursor.unwrap();
        app.on_ime(Ime::Preedit(String::new(), None));
        app.on_ime(Ime::Commit("你".into()));
        paint_once(&mut app);
        let first = app.ime.cursor.unwrap();
        settle(&mut app);
        let typed = app.ime.cursor.unwrap();
        assert_eq!(with_caret(&app), format!("{prefix}你|{suffix}"));
        assert_parsed_matches_full(&app);
        put_caret(&mut app, "你", false);
        let start = app.ime.cursor.unwrap();
        named_key(&mut app, NamedKey::ArrowRight);
        named_key(&mut app, NamedKey::Backspace);
        paint_once(&mut app);
        let removed = app.ime.cursor.unwrap();
        settle(&mut app);
        let deleted = app.ime.cursor.unwrap();
        assert_eq!(doc_text(&app), source);
        assert_parsed_matches_full(&app);
        for rect in [empty, preedit, first, start, removed, deleted] {
            assert!(
                (rect.y - typed.y).abs() < 1.0,
                "{name}: {rect:?} -> {typed:?}"
            );
        }
        assert!(
            (empty.x - start.x).abs() < 1.0,
            "{name}: {empty:?} vs {start:?}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn a_new_paragraph_before_existing_breaks_keeps_its_indent_and_baseline() {
    use winit::{event::Ime, keyboard::NamedKey};

    for (ending, eol) in [("lf", "\n"), ("crlf", "\r\n")] {
        for (name, suffix) in [
            ("one", eol.to_owned()),
            ("tail", eol.repeat(2)),
            ("between", format!("{eol}{eol}下一段")),
        ] {
            let source = format!("正文{suffix}");
            let (mut app, dir) = live_doc(&format!("new-paragraph-{ending}-{name}"), &source);
            app.config.markdown_custom_font_size = Some(true);
            app.config.markdown_font_size = Some(20.0);
            app.config.markdown_line_height = Some(1.8);
            app.config.markdown_first_line_indent = Some(2);
            app.config.markdown_typewriter = Some(true);
            put_caret(&mut app, "正文", true);
            app.start_live_editing();
            let next_y = |app: &App| {
                let laid = app.preview.markdown.session.layout.as_ref().unwrap();
                *laid.tops().last().unwrap()
            };
            let previous = next_y(&app);
            let step = previous - app.preview.markdown.session.layout.as_ref().unwrap().tops()[0];
            named_key(&mut app, NamedKey::Enter);
            settle(&mut app);
            let empty = app.ime.cursor.unwrap();
            let next_empty = next_y(&app);
            let line = format!("正文{eol}{eol}");
            assert_eq!(with_caret(&app), format!("{line}|{suffix}"));
            app.on_ime(Ime::Preedit("ni".into(), Some((2, 2))));
            paint_once(&mut app);
            let composing = app.ime.cursor.unwrap();
            let next_composing = next_y(&app);
            app.on_ime(Ime::Preedit(String::new(), None));
            app.on_ime(Ime::Commit("你".into()));
            paint_once(&mut app);
            let initial = app.ime.cursor.unwrap();
            settle(&mut app);
            assert_eq!(with_caret(&app), format!("{line}你|{suffix}"));
            let typed = app.ime.cursor.unwrap();
            let next_typed = next_y(&app);
            named_key(&mut app, NamedKey::ArrowLeft);
            settle(&mut app);
            let start = app.ime.cursor.unwrap();
            named_key(&mut app, NamedKey::ArrowRight);
            named_key(&mut app, NamedKey::Backspace);
            settle(&mut app);
            assert_eq!(with_caret(&app), format!("{line}|{suffix}"));
            let deleted = app.ime.cursor.unwrap();
            if name == "between" {
                for y in [next_empty, next_composing, next_typed, next_y(&app)] {
                    assert!(
                        (y - previous - step).abs() < 1.0,
                        "{ending}: next paragraph {previous} -> {y}, expected one step of {step}, typed {next_typed}"
                    );
                }
            }
            for rect in [empty, composing, initial, start, deleted] {
                assert!(
                    (rect.y - typed.y).abs() < 1.0,
                    "{name} {ending}: {rect:?} -> {typed:?}"
                );
            }
            for rect in [empty, deleted] {
                assert!(
                    (rect.x - start.x).abs() < 1.0,
                    "{name} {ending}: {rect:?} -> {start:?}"
                );
            }
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn empty_paragraph_navigation_and_composition_share_the_same_rows() {
    use winit::{event::Ime, keyboard::NamedKey};

    for (ending, eol) in [("lf", "\n"), ("crlf", "\r\n")] {
        let source = format!("正文{}下一段", eol.repeat(6));
        let (mut app, dir) = live_doc(
            &format!("paragraph-navigation-{ending}"),
            &format!("正文{eol}{eol}下一段"),
        );
        app.config.markdown_custom_font_size = Some(true);
        app.config.markdown_font_size = Some(20.0);
        app.config.markdown_line_height = Some(1.8);
        app.config.markdown_paragraph_spacing = Some(0.5);
        app.config.markdown_first_line_indent = Some(2);
        put_caret(&mut app, "正文", true);
        app.start_live_editing();
        settle(&mut app);
        let geometry = |app: &App| {
            let laid = app.preview.markdown.session.layout.as_ref().unwrap();
            (*laid.tops().last().unwrap(), laid.body_bottom())
        };
        for _ in 0..2 {
            named_key(&mut app, NamedKey::Enter);
            settle(&mut app);
        }
        put_caret(&mut app, "正文", true);
        settle(&mut app);
        let initial = geometry(&app);
        assert!((initial.0 - 138.0).abs() < 0.5, "{ending}: {initial:?}");
        for (key, k) in [
            (NamedKey::ArrowRight, 2),
            (NamedKey::ArrowRight, 4),
            (NamedKey::ArrowRight, 6),
            (NamedKey::ArrowLeft, 4),
            (NamedKey::ArrowUp, 2),
            (NamedKey::ArrowDown, 4),
        ] {
            named_key(&mut app, key);
            settle(&mut app);
            assert_eq!(
                app.live_caret_source(),
                Some("正文".len() + k * eol.len()),
                "{ending}, {key:?}, {k}"
            );
            assert_eq!(geometry(&app), initial);
            assert_eq!(doc_text(&app), source);
        }
        let empty = app.ime.cursor.unwrap();
        for mark in ["ni", "", "ni", ""] {
            app.on_ime(Ime::Preedit(
                mark.into(),
                (!mark.is_empty()).then_some((2, 2)),
            ));
            paint_once(&mut app);
            assert_eq!(geometry(&app), initial);
            assert!((app.ime.cursor.unwrap().y - empty.y).abs() < 1.0);
            assert_eq!(doc_text(&app), source);
        }
        app.on_ime(Ime::Commit("你".into()));
        settle(&mut app);
        assert_eq!(
            with_caret(&app),
            format!("正文{}你|{}下一段", eol.repeat(4), eol.repeat(2))
        );
        assert!((geometry(&app).0 - initial.0).abs() < 0.5);
        assert!((app.ime.cursor.unwrap().y - empty.y).abs() < 1.0);
        named_key(&mut app, NamedKey::Backspace);
        settle(&mut app);
        assert_eq!(doc_text(&app), source);
        assert_eq!(geometry(&app), initial);
        assert!((app.ime.cursor.unwrap().y - empty.y).abs() < 1.0);
        assert_parsed_matches_full(&app);
        // 从源码恢复到折叠的分隔符上仍须原地插入，不能写入相邻的可见空段。
        put_caret(&mut app, &format!("正文{}", eol.repeat(3)), true);
        settle(&mut app);
        assert_eq!(geometry(&app), initial);
        app.clipboard.copied = Some("字".into());
        app.paste();
        settle(&mut app);
        assert_eq!(
            doc_text(&app),
            format!("正文{}字{}下一段", eol.repeat(3), eol.repeat(3))
        );
        assert!(
            (geometry(&app).0 - 184.0).abs() < 0.5,
            "{:?}",
            geometry(&app)
        );
        app.run(plinth_editor::Command::Undo);
        settle(&mut app);
        assert_eq!(doc_text(&app), source);
        assert_eq!(geometry(&app), initial);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn typing_after_enter_at_eof_keeps_the_preview_caret_on_its_row() {
    use plinth_editor::Command;
    use winit::keyboard::NamedKey;

    for (name, eol) in [("lf", "\n"), ("crlf", "\r\n")] {
        for (kind, prefix, breaks) in [("prose", "正文", 2), ("code", "```shell", 1)] {
            let source = format!("{prefix}{eol}apt");
            let (mut app, dir) = live_doc(&format!("eof-{kind}-{name}"), &source);
            app.config.markdown_first_line_indent = Some(2);
            app.config.markdown_code_line_numbers = Some(true);
            put_caret(&mut app, "apt", true);
            app.start_live_editing();
            let original = caret_screen_y(&app);
            named_key(&mut app, NamedKey::Enter);
            paint_once(&mut app);
            let initial = caret_screen_y(&app);
            settle(&mut app);
            let empty = caret_screen_y(&app);
            assert_eq!(with_caret(&app), format!("{source}{}|", eol.repeat(breaks)));
            assert!(empty > original);
            app.run(Command::Insert("1".into()));
            paint_once(&mut app);
            let first = caret_screen_y(&app);
            settle(&mut app);
            let typed = caret_screen_y(&app);
            assert_eq!(
                with_caret(&app),
                format!("{source}{}1|", eol.repeat(breaks))
            );
            for y in [initial, empty, first] {
                assert!(
                    (y - typed).abs() < 1.0,
                    "{name} {kind}: {initial} {empty} {first} {typed}"
                );
            }
            app.run(Command::Undo);
            settle(&mut app);
            // 普通换行可能和紧随其后的输入合并成一次撤销，另起段落则可单独撤销。
            if with_caret(&app) == format!("{source}{}|", eol.repeat(breaks)) {
                assert!((caret_screen_y(&app) - empty).abs() < 1.0);
                app.run(Command::Undo);
            }
            assert_eq!(with_caret(&app), format!("{source}|"));
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn editor_caret_is_drawn_at_its_target_on_the_first_frame() {
    let (mut app, _dir) = live_doc("caret-first-frame", "第一段正文\n\n第二段正文\n");
    app.config.ui_animations = Some(true);
    app.window.focused = true;
    app.focus = Focus::Editor;
    let mut base = app.palette.base;
    base.caret = plinth_render::Color::hex(0xff00ff);
    app.palette =
        crate::theme::Palette::resolve(base, app.theme_variant(), &app.theme.active.layout);

    for mode in [PreviewMode::Preview, PreviewMode::Source] {
        app.set_preview_mode(mode);
        settle(&mut app);
        for pos in [3, 11, 1] {
            app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(pos);
            app.blink.visible = true;
            paint_once(&mut app);

            // 第一帧画出的光标应与输入法候选框锚点重合，不能还在旧位置与目标之间。
            let caret = app.ime.cursor.unwrap();
            let x = (caret.x.round() * SCALE) as usize;
            let y = ((caret.y + caret.h / 2.0) * SCALE) as usize;
            let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
            assert_eq!(
                image.pixels[y * image.width as usize + x],
                0xffff00ff,
                "{mode:?} {pos}"
            );
        }
    }
}

#[test]
fn click_glides_only_the_visible_caret_and_typing_interrupts_it() {
    use crate::app::animation::caret::DURATION;
    use plinth_config::Motion;
    let (mut app, _dir) = live_doc("caret-click", "Today we set off at dawn.\n");
    app.config.ui_motion.set(Motion::CaretGlide, Some(true));
    app.window.focused = true;
    app.focus = Focus::Editor;
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(1);
    paint_once(&mut app);
    let from = app.ime.cursor.unwrap();
    let point = super::point_of(&app, 12);
    click(&mut app, point);
    let glide = app.motion.caret_glide.as_mut().unwrap();
    glide.clock = Clock::frozen(Duration::from_millis(30), DURATION);
    paint_once(&mut app);
    let anchor = app.ime.cursor.unwrap();
    let drawn = app.drawn_caret(anchor);
    assert!(from.x < drawn.x && drawn.x < anchor.x);
    assert_eq!(app.editor.active().unwrap().selection.head, 12);
    app.on_ime(winit::event::Ime::Preedit("z".into(), Some((1, 1))));
    assert!(app.motion.caret_glide.is_none());
}

#[test]
fn the_caret_paragraph_keeps_its_look() {
    use winit::keyboard::{Key, NamedKey};

    let (mut app, dir) = live_doc(
        "md-reveal",
        "第一段 **粗** 和 [链接](https://a.dev)。\n\n第二段\n",
    );
    let laid = app.preview.markdown.full_text().unwrap();
    // 光标未接触标记时保持排版后的外观，不显示原文。
    put_caret(&mut app, "第一段", true);
    assert_eq!(app.preview.markdown.full_text().unwrap(), laid);
    // 只显示光标所接触元素的标记。
    put_caret(&mut app, "粗", false);
    let shown = app.preview.markdown.full_text().unwrap();
    assert!(
        shown.contains("**粗**") && !shown.contains("](https"),
        "{shown}"
    );
    put_caret(&mut app, "链接", true);
    let shown = app.preview.markdown.full_text().unwrap();
    assert!(
        shown.contains("[链接](https://a.dev)") && !shown.contains("**"),
        "{shown}"
    );
    // 段落末尾回车：光标落在下方单独的一行上。
    put_caret(&mut app, "第二段", true);
    let line = caret_screen_y(&app);
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    settle(&mut app);
    assert!(caret_screen_y(&app) > line + 10.0);
    // 输入法组字排入光标所在的行，其后的文字向后移动，不被组字覆盖。
    put_caret(&mut app, "粗", true);
    app.ime.preedit = "中文".into();
    paint(&mut app);
    let shown = app.preview.markdown.full_text().unwrap();
    assert!(shown.contains("粗中文** 和"), "{shown}");
    // 焦点移到终端后组字文字属于终端：预览不再显示，也不绘制光标、不占用候选窗的位置。
    app.focus = Focus::Terminal;
    app.ime.cursor = None;
    paint(&mut app);
    let shown = app.preview.markdown.full_text().unwrap();
    assert!(!shown.contains("中文"), "{shown}");
    assert!(app.ime.cursor.is_none());
    app.focus = Focus::Editor;
    paint(&mut app);
    assert!(
        app.preview
            .markdown
            .full_text()
            .unwrap()
            .contains("粗中文** 和")
    );
    assert!(app.ime.cursor.is_some());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn block_separators_are_spacing_in_the_editable_preview() {
    use crate::keymap::Action;
    use winit::keyboard::{Key, ModifiersState, NamedKey};

    for (name, source, first, second, eol) in [
        (
            "paragraph-list",
            "技巧类\n\n- 第一条\n",
            "技巧类",
            "第一条",
            "\n",
        ),
        ("paragraphs", "甲\r\n \t\r\n乙", "甲", "乙", "\r\n"),
    ] {
        let (mut app, dir) = live_doc(&format!("md-block-separator-{name}"), source);
        let first_end = source.find(first).unwrap() + first.len();
        let second_start = source.find(second).unwrap();
        let blank = first_end + eol.len();
        let (x, y) = {
            let laid = app.preview.markdown.session.layout.as_ref().unwrap();
            let gap_top = laid.tops()[0] + laid.block_at(0).unwrap().height;
            let gap_bottom = laid.tops()[1];
            (
                laid.column_bounds().0 + 15.0,
                laid.origin_y(app.preview.markdown.area.y, app.preview.markdown.scroll())
                    + (gap_top + gap_bottom) / 2.0,
            )
        };
        super::click(&mut app, (x, y));
        settle(&mut app);
        let clicked = app.live_caret_source().unwrap();
        assert!(
            clicked < blank || clicked >= second_start,
            "{name}: {clicked}"
        );

        put_caret(&mut app, first, true);
        assert!(app.markdown_key(&Key::Named(NamedKey::ArrowRight), false));
        assert_eq!(app.live_caret_source(), Some(second_start));
        settle(&mut app);
        assert!(app.markdown_key(&Key::Named(NamedKey::ArrowLeft), false));
        assert_eq!(app.live_caret_source(), Some(first_end));

        put_caret(&mut app, first, false);
        assert!(app.markdown_key(&Key::Named(NamedKey::ArrowDown), false));
        assert!(app.live_caret_source().unwrap() >= second_start, "{name}");
        settle(&mut app);
        assert!(app.markdown_key(&Key::Named(NamedKey::ArrowUp), false));
        assert!(app.live_caret_source().unwrap() <= first_end, "{name}");

        put_caret(&mut app, first, true);
        app.pointer.modifiers = ModifiersState::SHIFT;
        assert!(app.markdown_key(&Key::Named(NamedKey::ArrowRight), false));
        app.pointer.modifiers = ModifiersState::empty();
        assert!(app.run_action(Action::MarkdownCopy));
        assert_eq!(
            app.clipboard.copied.as_deref(),
            Some(&source[first_end..second_start])
        );
        assert_eq!(doc_text(&app), source);
        let id = app.editor.active().unwrap().id;
        assert!(app.save_document(id, None));
        assert_eq!(
            std::fs::read_to_string(dir.join("LIVE.md")).unwrap(),
            source
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn a_click_below_the_body_opens_one_empty_paragraph() {
    use plinth_editor::Command;

    for (name, source, extra) in [
        ("lf", "正文", "\n\n"),
        ("crlf-list", "# 标题\r\n\r\n- 最后一项\r\n", "\r\n"),
    ] {
        let (mut app, dir) = live_doc(&format!("md-click-below-{name}"), source);
        app.config.markdown_first_line_indent = Some(2);
        app.config.markdown_line_height = Some(1.8);
        settle(&mut app);
        let below = |app: &App| {
            let laid = app.preview.markdown.session.layout.as_ref().unwrap();
            (
                laid.column_bounds().0 + 10.0,
                app.preview.markdown.area.y + laid.height() - app.preview.markdown.scroll() + 20.0,
            )
        };
        let (x, y) = below(&app);
        app.on_mouse_move(x, y);
        app.on_mouse_down_with_click_count(MouseButton::Left, Some(1));
        settle(&mut app);
        assert!(
            app.virtual_tail_active(),
            "{name}: virtual tail must enter on mouse_down"
        );
        assert_eq!(doc_text(&app), source);
        assert!(!app.editor.active().unwrap().is_dirty(), "{name}");
        let down_cursor = app.ime.cursor.unwrap();
        app.on_mouse_up(MouseButton::Left);
        settle(&mut app);

        // Clicking below body enters virtual trailing blank line without mutating Rope or dirtying doc.
        assert_eq!(doc_text(&app), source, "{name}");
        assert!(!app.editor.active().unwrap().is_dirty(), "{name}");
        assert!(app.virtual_tail_active(), "{name}");
        assert_eq!(
            app.ime.cursor.unwrap().y,
            down_cursor.y,
            "{name}: cursor y must not jump between mouse_down and mouse_up"
        );

        let single_click = |app: &mut App, (px, py): (f32, f32)| {
            app.on_mouse_move(px, py);
            app.on_mouse_down_with_click_count(MouseButton::Left, Some(1));
            app.on_mouse_up(MouseButton::Left);
        };
        let at = below(&app);
        app.on_mouse_move(at.0, at.1);
        app.on_mouse_down_with_click_count(MouseButton::Left, Some(1));
        assert!(
            app.virtual_tail_active(),
            "{name}: re-click below body must stay in virtual tail on mouse_down"
        );
        app.on_mouse_up(MouseButton::Left);
        assert_eq!(doc_text(&app), source, "{name}");
        assert!(!app.editor.active().unwrap().is_dirty(), "{name}");

        // Pressing Esc dismisses the virtual trailing line cleanly without dirtying.
        app.on_key_editor(
            &crate::app::input::keyboard::KeyPress {
                state: winit::event::ElementState::Pressed,
                logical_key: winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape),
                physical_key: winit::keyboard::PhysicalKey::Code(winit::keyboard::KeyCode::Escape),
                location: winit::keyboard::KeyLocation::Standard,
                text: None,
                repeat: false,
            },
            false,
        );
        assert!(!app.virtual_tail_active(), "{name}");
        assert_eq!(doc_text(&app), source, "{name}");
        assert!(!app.editor.active().unwrap().is_dirty(), "{name}");

        // Re-click below body and type text: separator + text materialize in a single undo group.
        let pt = below(&app);
        single_click(&mut app, pt);
        assert!(app.virtual_tail_active(), "{name}");
        app.run(Command::Insert("新段落".into()));
        let expected = format!("{source}{extra}新段落");
        assert_eq!(doc_text(&app), expected, "{name}");
        assert!(!app.virtual_tail_active(), "{name}");
        assert!(app.editor.active().unwrap().is_dirty(), "{name}");
        settle(&mut app);
        put_caret(&mut app, "新段落", false);
        let start = app.ime.cursor.unwrap();
        assert!(
            (start.x - down_cursor.x).abs() < 1.0,
            "{name}: {start:?} vs {down_cursor:?}"
        );
        assert!(
            (start.y - down_cursor.y).abs() < 1.0,
            "{name}: {start:?} vs {down_cursor:?}"
        );

        // One Cmd+Z undoes both separator and text, returning doc to clean state.
        app.run(Command::Undo);
        assert_eq!(doc_text(&app), source, "{name}");
        assert!(!app.editor.active().unwrap().is_dirty(), "{name}");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn source_lookup_finds_footnotes_in_display_order() {
    let source = "ref[^a]\n\n[^a]: note\n\nnext\n\nlast\n";
    let (app, dir) = live_doc("md-focus-footnote-source", source);
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    let footnote = laid.block_at_source(source.find("note").unwrap());
    assert_eq!(footnote, Some(laid.block_count() - 1));
    assert_eq!(laid.block_at_source(source.find("next").unwrap()), Some(1));
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn vertical_arrows_follow_wrapped_rows_in_one_source_line() {
    use winit::keyboard::{Key, NamedKey};

    let source = "甲".repeat(100);
    let (mut app, dir) = live_doc("md-arrow-wrapped-row", &source);
    app.start_live_editing();
    paint(&mut app);
    let second_row = {
        let laid = app.preview.markdown.session.layout.as_ref().unwrap();
        let mut spans = laid.spans(0..1);
        let (_, _, _, first_baseline, ..) = spans.next().expect("first display row");
        let (_, _, _, _, _, span, _, _) = spans
            .find(|&(_, _, _, baseline, ..)| baseline > first_baseline)
            .expect("the paragraph wraps within one source line");
        span.source.expect("the wrapped row maps to the source") as usize
    };
    assert!(second_row > 0 && source.is_char_boundary(second_row));

    assert_eq!(app.live_caret_source(), Some(0));
    assert!(app.markdown_key(&Key::Named(NamedKey::ArrowDown), false));
    paint(&mut app);
    assert_eq!(app.live_caret_source(), Some(second_row));
    assert!(app.markdown_key(&Key::Named(NamedKey::ArrowUp), false));
    paint(&mut app);
    assert_eq!(app.live_caret_source(), Some(0));

    // Horizontal movement and typing still reach the regular editing commands.
    assert!(!app.markdown_key(&Key::Named(NamedKey::ArrowLeft), false));
    assert!(!app.markdown_key(&Key::Character("x".into()), false));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn shift_up_preserves_the_anchor_across_a_displayed_line_break() {
    use winit::keyboard::{Key, ModifiersState, NamedKey};

    let first = "甲甲  \n";
    let (mut app, dir) = live_doc("md-shift-up-hard-break", &format!("{first}乙乙"));
    put_caret(&mut app, "乙", true);
    let anchor = first.chars().count() + 1;
    assert_eq!(
        app.editor.active().unwrap().selection,
        plinth_core::Selection::point(anchor)
    );

    app.pointer.modifiers = ModifiersState::SHIFT;
    assert!(app.markdown_key(&Key::Named(NamedKey::ArrowUp), false));
    app.pointer.modifiers = ModifiersState::empty();
    paint(&mut app);
    assert_eq!(
        app.editor.active().unwrap().selection,
        plinth_core::Selection::new(anchor, 1)
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn wrapped_edge_click_and_ime_replacement_keep_the_same_source_range() {
    use plinth_core::Selection;
    use winit::event::Ime;
    use winit::keyboard::{ModifiersState, NamedKey};
    let paragraph =
        "Writing a note in Plinth should keep each word near its neighbours. ".repeat(4);
    for eol in ["\n", "\r\n"] {
        let source = format!("{paragraph}{eol}{eol}下一段");
        let (mut app, dir) = live_editing_doc("wrapped-edge-ime", &source, "Writing", |app| {
            app.config.markdown_content_width = Some(420);
            app.config.ui_animations = Some(false);
            app.window.focused = true;
            app.focus = Focus::Editor;
        });
        let md = &app.preview.markdown;
        let laid = md.session.layout.as_ref().unwrap();
        let at = laid.block_at(0).unwrap().lines()[0].chars.end;
        assert!(source[..at].ends_with(' '));
        let (x, y, h) = laid.caret_point_with_affinity(at, true).unwrap();
        let (left, right) = laid.column_bounds();
        assert!(x + left <= right + 1.01);
        let top = md.area.y - md.scroll() + y;
        click(&mut app, (left + x, top + h / 2.));
        settle(&mut app);
        assert_eq!(app.live_caret_source(), Some(at));
        assert!((app.ime.cursor.unwrap().y - top).abs() < 1.);
        for _ in 0..2 {
            app.pointer.modifiers = ModifiersState::SHIFT;
            named_key(&mut app, NamedKey::ArrowRight);
        }
        app.pointer.modifiers = ModifiersState::empty();
        let selected = Selection::new(at, at + 2);
        assert_eq!(app.editor.active().unwrap().selection, selected);
        for preedit in ["zh", "zhong", "", "中文"] {
            app.on_ime(Ime::Preedit(
                preedit.into(),
                (!preedit.is_empty()).then_some((preedit.len(), preedit.len())),
            ));
            paint_once(&mut app);
            assert_eq!(doc_text(&app), source);
            assert_eq!(app.editor.active().unwrap().selection, selected);
            if !preedit.is_empty() {
                let caret = app.ime.cursor.unwrap();
                assert!(
                    (left..=right + 1.).contains(&caret.x) && caret.y >= top - 1.,
                    "{caret:?}"
                );
            }
        }
        app.on_ime(Ime::Preedit(String::new(), None));
        app.on_ime(Ime::Commit("中文".into()));
        paint_once(&mut app);
        let first = app.ime.cursor.unwrap();
        settle(&mut app);
        let last = app.ime.cursor.unwrap();
        assert!((last.x - first.x).hypot(last.y - first.y) < 1.);
        assert_eq!(
            doc_text(&app),
            format!("{}中文{}", &source[..at], &source[at + 2..])
        );
        app.run(plinth_editor::Command::Undo);
        settle(&mut app);
        assert_eq!(doc_text(&app), source);
        assert_eq!(app.editor.active().unwrap().selection, selected);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn preedit_temporarily_replaces_wrapped_prose_in_either_direction() {
    use plinth_core::Selection;
    use winit::event::Ime;
    let prefix = "中文段落".repeat(6);
    let source = format!("{prefix}输入法光标应该跟着拼音。");
    let (mut app, dir) = live_editing_doc("ime-replace-prose", &source, "光标", |app| {
        app.config.markdown_content_width = Some(420);
        app.config.ui_animations = Some(false);
        app.window.focused = true;
        app.focus = Focus::Editor;
    });
    let from = prefix.chars().count();
    for sel in [
        Selection::new(from, from + 5),
        Selection::new(from + 5, from),
    ] {
        app.editor.active_mut().unwrap().selection = sel;
        settle(&mut app);
        app.on_ime(Ime::Preedit("zhong".into(), Some((5, 5))));
        paint_once(&mut app);
        assert_eq!(
            app.preview.markdown.full_text().unwrap().trim(),
            format!("{prefix}zhong应该跟着拼音。")
        );
        assert_eq!(doc_text(&app), source);
        app.on_ime(Ime::Preedit(String::new(), None));
        settle(&mut app);
        assert_eq!(app.editor.active().unwrap().selection, sel);
        assert_eq!(app.preview.markdown.full_text().unwrap().trim(), source);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn scrolled_table_click_and_composition_stay_in_the_clicked_cell() {
    use winit::event::Ime;
    let source = format!(
        "|{}\n|{}\n|{}\n",
        " column |".repeat(24),
        " - |".repeat(24),
        (0..24).map(|i| format!(" 格{i:02} |")).collect::<String>()
    );
    let (mut app, dir) = live_doc("scrolled-ime-cell", &source);
    app.window.focused = true;
    app.focus = Focus::Editor;
    app.config.ui_animations = Some(false);
    app.config.markdown_content_width = Some(420);
    settle(&mut app);
    let rect = app.hits.markdown_tables[0].rect;
    app.on_mouse_move(rect.x + 100., rect.y + 20.);
    paint(&mut app);
    let bar = app.hits.markdown_table_bar.unwrap();
    app.on_wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(
        -160., 0.,
    )));
    paint(&mut app);
    assert!(app.markdown_table_scroll(bar.key) > 0.);
    let at = source.find("格04").unwrap() + "格".len();
    let md = &app.preview.markdown;
    let laid = md.session.layout.as_ref().unwrap();
    let (x, y, h) = laid.caret_point(at).unwrap();
    let point = (
        laid.column_bounds().0 + x + 1.,
        md.area.y - md.scroll() + y + h / 2.,
    );
    click(&mut app, point);
    settle(&mut app);
    assert_eq!(app.live_caret_source(), Some(at));
    app.on_ime(Ime::Preedit("ni".into(), Some((2, 2))));
    paint(&mut app);
    assert!(app.preview.markdown.full_text().unwrap().contains("格ni04"));
    assert_eq!(doc_text(&app), source);
    app.on_ime(Ime::Commit("你".into()));
    settle(&mut app);
    assert_eq!(doc_text(&app), source.replace("格04", "格你04"));
    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);
    std::fs::remove_dir_all(dir).unwrap();
}
