//! 跟踪列表前后两项的真实位置，覆盖换行、输入法、回退、导航和重排。

use super::*;

#[test]
fn list_middle_exit_accepts_multibyte_input_before_the_next_item() {
    use winit::{event::Ime, keyboard::NamedKey};

    for eol in ["\n", "\r\n"] {
        for (word, ime) in [("文", true), ("文", false), ("🦀", false)] {
            let text = "- 1\n- 2\n- ".replace('\n', eol);
            let (mut app, dir) = live_doc("list-middle-input", &text);
            put_caret(&mut app, "- 1", true);
            app.start_live_editing();
            for _ in 0..2 {
                named_key(&mut app, NamedKey::Enter);
                settle(&mut app);
            }
            let distance = list_distance(&app, '1', '2');
            let top = caret_screen_y(&app);
            let stable = |app: &App| {
                let next = list_distance(app, '1', '2');
                let y = caret_screen_y(app);
                assert!(
                    (next - distance).abs() < 0.5 && (y - top).abs() < 0.5,
                    "{:?} caret {top}->{y} next {distance}->{next}",
                    with_caret(app)
                );
            };
            let empty = "- 1\n\n|\n\n- 2\n- ".replace('\n', eol);
            assert_eq!(with_caret(&app), empty);
            if ime {
                app.on_ime(Ime::Preedit("wen".into(), Some((3, 3))));
                settle(&mut app);
                stable(&app);
                app.on_ime(Ime::Preedit(String::new(), None));
                paint_once(&mut app);
                stable(&app);
                assert_eq!(with_caret(&app), empty);
                app.on_ime(Ime::Commit(word.into()));
            } else {
                app.insert_typed_text(word.into());
            }
            paint_once(&mut app);
            settle(&mut app);
            stable(&app);
            assert_eq!(with_caret(&app), empty.replace('|', &format!("{word}|")));
            named_key(&mut app, NamedKey::Backspace);
            settle(&mut app);
            assert_eq!(with_caret(&app), empty);
            stable(&app);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

/// 用文本标记跟踪同一对相邻内容，列表拆分后块号和项号都会改变。
fn list_distance(app: &App, first: char, second: char) -> f32 {
    let layout = app.preview.markdown.session.layout.as_ref().unwrap();
    let text = doc_text(app);
    let y = |ch| layout.caret_point(text.find(ch).unwrap()).unwrap().1;
    y(second) - y(first)
}

#[test]
fn list_middle_exit_keeps_the_same_row_through_retyping() {
    use winit::keyboard::NamedKey;

    for source in [
        "- 甲\n- 乙\n- ",
        "- 甲\n- 乙",
        "1. 甲\n2. 乙",
        "- [ ] 甲\n- [x] 乙",
    ] {
        let (mut app, dir) = live_doc("list-middle-geometry", source);
        app.config.editor_size = Some(11.0);
        app.apply_font_sizes();
        app.relayout();
        put_caret(&mut app, "甲", true);
        app.start_live_editing();
        settle(&mut app);
        let first = caret_screen_y(&app);
        let step =
            app.markdown_base_size() * (app.markdown_line_height() + app.markdown_paragraph_gap());
        assert!((list_distance(&app, '甲', '乙') - step).abs() < 0.5);
        for action in ["enter", "enter", "a", "backspace", "-", "3", "left", " "] {
            match action {
                "enter" => named_key(&mut app, NamedKey::Enter),
                "backspace" => named_key(&mut app, NamedKey::Backspace),
                "left" => named_key(&mut app, NamedKey::ArrowLeft),
                _ => app.insert_typed_text(action.into()),
            }
            paint_once(&mut app);
            for frame in ["first", "settled"] {
                if frame == "settled" {
                    settle(&mut app);
                }
                let distance = list_distance(&app, '甲', '乙');
                let offset = caret_screen_y(&app) - first;
                assert!(
                    (distance - step * 2.0).abs() < 0.5 && (offset - step).abs() < 0.5,
                    "{source:?} {action} {frame}: {:?}, caret {offset}, next {distance}",
                    with_caret(&app)
                );
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn list_middle_exit_only_session_paragraphs_occupy_space() {
    use winit::keyboard::NamedKey;

    let (mut app, dir) = live_doc("list-middle-session", "- 甲\n- 乙");
    put_caret(&mut app, "甲", true);
    app.start_live_editing();
    settle(&mut app);
    let step = list_distance(&app, '甲', '乙');
    named_key(&mut app, NamedKey::Enter);
    for k in 1..=4 {
        named_key(&mut app, NamedKey::Enter);
        settle(&mut app);
        let actual = list_distance(&app, '甲', '乙');
        assert!(
            (actual - step * (k + 1) as f32).abs() < 0.5,
            "{k} {actual} {:?}",
            with_caret(&app)
        );
    }
    let text = doc_text(&app);
    let (reopened, dir2) = live_doc("list-middle-reopen", &text);
    assert_eq!(doc_text(&reopened), text);
    assert!((list_distance(&reopened, '甲', '乙') - step).abs() < 0.5);
    for k in (1..=4).rev() {
        named_key(&mut app, NamedKey::Backspace);
        settle(&mut app);
        let actual = list_distance(&app, '甲', '乙');
        assert!(
            (actual - step * k as f32).abs() < 0.5,
            "{k} {actual} {:?}",
            with_caret(&app)
        );
    }
    assert_eq!(with_caret(&app), "- 甲|\n- 乙");
    std::fs::remove_dir_all(dir2).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn list_middle_backspace_keeps_a_single_paragraph_until_the_next_backspace() {
    use plinth_editor::Command;
    use winit::keyboard::NamedKey;
    for (before, after) in [
        ("- 甲\n- \n- 乙", "- 甲\n|\n- 乙"),
        ("- 甲\n- \n+ 乙", "- 甲\n|\n+ 乙"),
        ("1. 甲\n2. \n3. 乙", "1. 甲\n|\n2. 乙"),
        ("- 父\n  - 甲\n  - \n  - 乙", "- 父\n  - 甲\n|\n  - 乙"),
    ] {
        let (mut app, dir) = live_doc("list-middle-erase", before);
        put_caret(&mut app, &before[..before.find(" \n").unwrap() + 1], true);
        app.start_live_editing();
        settle(&mut app);
        let original = list_distance(&app, '甲', '乙');
        for action in ["erase", "undo", "redo", "merge", "undo"] {
            match action {
                "undo" => app.run(Command::Undo),
                "redo" => app.run(Command::Redo),
                _ => named_key(&mut app, NamedKey::Backspace),
            }
            settle(&mut app);
            let text = with_caret(&app);
            if action == "erase" || action == "redo" {
                assert_eq!(text, after);
            }
            let expected = if action == "merge" {
                original / 2.0
            } else {
                original
            };
            let actual = list_distance(&app, '甲', '乙');
            assert!(
                (actual - expected).abs() < 0.5,
                "{action} {text:?} {expected} -> {actual}"
            );
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn list_middle_arrows_skip_separators_and_visit_each_editable_paragraph_once() {
    use winit::keyboard::NamedKey;
    for eol in ["\n", "\r\n"] {
        let start = format!("- 甲{eol}- 乙");
        let (mut app, dir) = live_doc("list-blank-arrows", &start);
        put_caret(&mut app, "甲", true);
        app.start_live_editing();
        settle(&mut app);
        let step = list_distance(&app, '甲', '乙');
        for _ in 0..3 {
            named_key(&mut app, NamedKey::Enter);
            settle(&mut app);
        }
        let original = doc_text(&app);
        assert_eq!(original, format!("- 甲{}- 乙", eol.repeat(6)));
        put_caret(&mut app, "甲", true);
        for (key, k) in [
            (NamedKey::ArrowRight, 2),
            (NamedKey::ArrowRight, 4),
            (NamedKey::ArrowUp, 2),
            (NamedKey::ArrowDown, 4),
            (NamedKey::ArrowLeft, 2),
        ] {
            named_key(&mut app, key);
            settle(&mut app);
            let at = "- 甲".len() + k * eol.len();
            assert_eq!(
                app.live_caret_source(),
                Some(at),
                "{key:?}: {:?}",
                with_caret(&app)
            );
            assert_eq!(doc_text(&app), original);
            assert!((list_distance(&app, '甲', '乙') - 3.0 * step).abs() < 0.5);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn identical_list_sources_keep_distinct_geometry_across_repeated_undo() {
    use plinth_editor::Command;
    use winit::keyboard::NamedKey;
    // 两段列表源码完全相同，只有第一段具有会话段首。
    let source = "- 甲\n- 乙\n\n分隔\n\n- 甲\n\n\n\n- 乙";
    let (mut app, dir) = live_doc("list-cache", source);
    put_caret(&mut app, "甲", true);
    app.start_live_editing();
    settle(&mut app);
    let step = list_distance(&app, '甲', '乙');
    for _ in 0..2 {
        named_key(&mut app, NamedKey::Enter);
        settle(&mut app);
    }
    let original = doc_text(&app);
    let selected = app.editor.active().unwrap().selection;
    let check = |app: &App| {
        let laid = app.preview.markdown.session.layout.as_ref().unwrap();
        let active = laid.block_at(0).unwrap();
        let inactive = laid.block_at(2).unwrap();
        assert!((active.height - inactive.height - step).abs() < 0.5);
        assert_eq!(active.blank_slots().len(), 1);
        assert!(inactive.blank_slots().is_empty());
        assert!((list_distance(app, '甲', '乙') - 2. * step).abs() < 0.5);
    };
    check(&app);
    for i in 0..100 {
        // 后半程模拟上一次全文解析超出帧预算，不能依赖它来掩盖撤销时的增量缺口。
        if i >= 50 {
            app.preview.markdown.cost = Some(std::time::Duration::MAX);
        }
        app.insert_typed_text("文".into());
        paint_once(&mut app);
        assert!((list_distance(&app, '甲', '乙') - 2. * step).abs() < 0.5);
        app.run(Command::Undo);
        paint_once(&mut app);
        assert_eq!(doc_text(&app), original);
        assert_eq!(app.editor.active().unwrap().selection, selected);
        combination_matrix::assert_parsed_matches_full(&app);
        check(&app);
    }
    put_caret(&mut app, "分隔", true);
    settle(&mut app);
    check(&app);
    std::fs::remove_dir_all(dir).unwrap();
}
