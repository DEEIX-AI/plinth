//! 检查真实绘制项和输入位置。即使不同解析时序一致，也必须满足逐键的显示约定。
use super::*;
use plinth_typeset::Item;
use winit::keyboard::KeyCode;

mod line_end;

#[derive(Debug, PartialEq)]
struct Frame {
    marker: bool,
    text: String,
    x: f32,
    y: f32,
    height: f32,
}

fn frame(app: &App, start: usize) -> Frame {
    let layout = app.preview.markdown.session.layout.as_ref().unwrap();
    let marker = layout.iter_blocks().any(|(index, _, block)| {
        let base = layout.block_range(index).unwrap().start;
        block.items().iter().any(
            |item| matches!(item, Item::Marker { source, .. } if base + *source as usize == start),
        )
    });
    let rect = app.ime.cursor.unwrap();
    Frame {
        marker,
        text: layout.full_text(),
        x: rect.x,
        y: rect.y,
        height: rect.h,
    }
}

fn check(
    app: &mut App,
    start: usize,
    source: &str,
    literal: &str,
    marker: bool,
    errors: &mut Vec<String>,
) -> Frame {
    paint_once(app);
    let first = frame(app, start);
    settle(app);
    let last = frame(app, start);
    if doc_text(app) != source
        || app.live_caret_source() != Some(source.len())
        || last.marker != marker
        || (!literal.is_empty() && !last.text.trim_end().ends_with(literal))
        || first != last
    {
        errors.push(format!(
            "{source:?} -> {:?} {first:?} -> {last:?}",
            with_caret(app)
        ));
    }
    last
}

#[test]
fn list_marker_transitions() {
    let mut errors = vec![];
    for prefix in [
        "",
        "# 标题\n\n",
        "段落\r\n\r\n",
        "> ",
        "- 父\n  ",
        "1. 父\r\n   ",
        "- 父\n\n  ",
        "1. 父\r\n\r\n   ",
    ] {
        for marker in ["-", "*", "+", "1.", "9)", "10.", "123456789)"] {
            for hide in [false, true] {
                let (mut app, dir) =
                    live_editing_doc("md-marker-transitions", prefix, prefix, |app| {
                        app.window.focused = true;
                        app.config.ui_animations = Some(false);
                    });
                if hide {
                    app.run_action(crate::keymap::Action::ToggleHideMarkdownSyntax);
                    settle(&mut app);
                }
                let mut source = prefix.to_owned();
                let start = prefix.len();
                for i in 0..marker.len() {
                    Type(&marker[i..=i]).apply(&mut app);
                    source.push_str(&marker[i..=i]);
                    check(
                        &mut app,
                        start,
                        &source,
                        &source[start..],
                        false,
                        &mut errors,
                    );
                }
                // 未空行分段时，非 1 起始的有序标记不能打断父项的正文。
                let nested_continuation = matches!(prefix, "- 父\n  " | "1. 父\r\n   ")
                    && matches!(marker, "9)" | "10." | "123456789)");
                let list = !nested_continuation;
                let mut stops: Vec<Frame> = vec![];
                for _ in 0..=5 {
                    Type(" ").apply(&mut app);
                    source.push(' ');
                    let now = check(
                        &mut app,
                        start,
                        &source,
                        if list { "" } else { marker },
                        list,
                        &mut errors,
                    );
                    if let Some(prev) = stops.last()
                        && (now.x <= prev.x || now.y != prev.y || now.height != prev.height)
                    {
                        errors.push(format!("{source:?} space {prev:?} -> {now:?}"));
                    }
                    stops.push(now);
                }
                let end = stops.last().unwrap();
                app.on_ime(Ime::Preedit("ni".into(), Some((2, 2))));
                paint_once(&mut app);
                let composing = frame(&app, start);
                if doc_text(&app) != source
                    || composing.marker != list
                    || composing.x <= end.x
                    || composing.y != end.y
                    || !composing.text.trim_end().ends_with("ni")
                {
                    errors.push(format!("{source:?} preedit {end:?} -> {composing:?}"));
                }
                app.on_ime(Ime::Preedit(String::new(), None));
                paint_once(&mut app);
                assert_eq!(frame(&app, start), *end, "{source:?} 取消组字");
                Commit("你").apply(&mut app);
                source.push('你');
                let filled = check(&mut app, start, &source, "你", list, &mut errors);
                if filled.x <= end.x || filled.height != end.height || filled.y != end.y {
                    errors.push(format!("{source:?} commit {end:?} -> {filled:?}"));
                }
                for prev in stops.iter().rev() {
                    Key(NamedKey::Backspace).apply(&mut app);
                    source.pop();
                    let now = check(
                        &mut app,
                        start,
                        &source,
                        if list { "" } else { marker },
                        list,
                        &mut errors,
                    );
                    if now != *prev {
                        errors.push(format!("{source:?} delete {prev:?} -> {now:?}"));
                    }
                }
                std::fs::remove_dir_all(dir).unwrap();
            }
        }
    }
    assert!(
        errors.is_empty(),
        "{} 个异常，前 10 个如下\n{}",
        errors.len(),
        errors[..errors.len().min(10)].join("\n")
    );
}

#[test]
fn neighboring_bare_block_markers() {
    for marker in ["#", "##", "######", ">", ">>"] {
        let (mut app, dir) = live_editing_doc("md-adjacent-marker", "", "", |app| {
            app.window.focused = true;
            app.config.ui_animations = Some(false);
        });
        let mut issues = vec![];
        for i in 0..marker.len() {
            Type(&marker[i..=i]).apply(&mut app);
            check(
                &mut app,
                0,
                &marker[..=i],
                &marker[..=i],
                false,
                &mut issues,
            );
        }
        Type(" ").apply(&mut app);
        let spaced = format!("{marker} ");
        check(&mut app, 0, &spaced, "", false, &mut issues);
        Commit("文").apply(&mut app);
        let content = check(
            &mut app,
            0,
            &format!("{spaced}文"),
            "文",
            false,
            &mut issues,
        );
        let expected = if marker.starts_with('#') {
            format!("{spaced}文")
        } else {
            "文".to_owned()
        };
        assert_eq!(content.text.trim(), expected);
        assert!(issues.is_empty(), "{issues:?}");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn first_character_in_an_empty_note_survives_a_slow_initial_parse() {
    for typed in ["1", "-", "字"] {
        let (mut app, dir) = live_editing_doc("md-empty-first-frame", "", "", |app| {
            app.window.focused = true;
            app.config.ui_animations = Some(false);
        });
        app.preview.markdown.cost = Some(std::time::Duration::from_millis(25));
        Type(typed).apply(&mut app);
        let mut issues = vec![];
        check(&mut app, 0, typed, typed, false, &mut issues);
        std::fs::remove_dir_all(dir).unwrap();
        assert!(issues.is_empty(), "{issues:?}");
    }
}

#[test]
fn list_enter_preserves_previous_body_and_resets_separator() {
    fn body(app: &App, at: usize) -> ((f32, f32, f32), bool) {
        let layout = app.preview.markdown.session.layout.as_ref().unwrap();
        let code = layout.iter_blocks().any(|(_, _, block)| {
            block
                .items()
                .iter()
                .any(|item| matches!(item, Item::Code { .. }))
        });
        (layout.caret_point(at).unwrap(), code)
    }
    let mut errors = vec![];
    for (prefix, count, value, next) in [
        ("- ", 8, "123", "- "),
        ("- ", 3, "213123", "- "),
        ("- ", 4, "正文", "- "),
        ("* ", 1, "正文", "* "),
        ("1. ", 3, "正文", "2. "),
        ("> - ", 6, "正文", "> - "),
        ("- 父\n  - ", 3, "正文", "  - "),
        ("- [ ] ", 3, "正文", "- [ ] "),
        ("- ", 3, "", "- "),
    ] {
        let (mut app, dir) = live_editing_doc("md-enter-spaces", prefix, prefix, |app| {
            app.window.focused = true;
            app.config.ui_animations = Some(false);
        });
        let origin = list_caret(&mut app);
        for _ in 0..count {
            Type(" ").apply(&mut app);
        }
        if !value.is_empty() {
            Type(value).apply(&mut app);
        }
        settle(&mut app);
        let at = prefix.len() + count;
        let before = body(&app, at);
        let line = format!("{prefix}{}{value}", " ".repeat(count));
        let expected = format!("{line}\n{next}");
        Key(NamedKey::Enter).apply(&mut app);
        paint_once(&mut app);
        if doc_text(&app) != expected {
            errors.push(format!("{line:?} -> {:?}", doc_text(&app)));
        }
        let first = app.ime.cursor.unwrap();
        let first_body = body(&app, at);
        let caret = list_caret(&mut app);
        assert_eq!(app.live_caret_source(), Some(expected.len()), "{line:?}");
        assert!(
            (caret.0 - origin.0).abs() < 0.5
                && caret.1 > origin.1
                && (first.x - caret.0).abs() < 0.5
                && (first.y - caret.1).abs() < 0.5,
            "{line:?} 新项起点 {origin:?} -> {first:?} -> {caret:?}"
        );
        assert_eq!(first_body, before, "{line:?} 首帧");
        if !value.is_empty() {
            let mut check = |app: &App, stage: &str| {
                let after = body(app, at);
                if before != after || after.1 {
                    errors.push(format!("{line:?} {stage} {before:?} -> {after:?}"));
                }
            };
            check(&app, "解析完成");
            app.set_preview_mode(PreviewMode::Source);
            paint_once(&mut app);
            app.set_preview_mode(PreviewMode::Preview);
            app.start_live_editing();
            settle(&mut app);
            check(&app, "切回预览");
            let id = app.editor.active().unwrap().id;
            assert!(app.save_document(id, None));
            let path = dir.join("LIVE.md");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), expected);
            let mut reopened = app_with(&path, false);
            reopened.set_preview_mode(PreviewMode::Preview);
            settle(&mut reopened);
            check(&reopened, "重开");
            Key(NamedKey::ArrowUp).apply(&mut app);
            settle(&mut app);
            check(&app, "移回上一项");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}

#[test]
fn list_enter_spacing_survives_burst_input_and_late_parsing() {
    for eol in ["\n", "\r\n"] {
        for (marker, next) in [
            ("- ", "- "),
            ("9) ", "10) "),
            ("> - ", "> - "),
            ("- [x] ", "- [ ] "),
        ] {
            let source = format!("前文{eol}{eol}{marker}");
            let mut actions = vec![];
            for n in 1..=8 {
                actions.push(Type(" "));
                if !matches!(n, 1 | 3 | 4 | 8) {
                    continue;
                }
                let mut keys = actions.clone();
                keys.extend([Commit("字"), Key(NamedKey::Enter), Undo, Redo, Type("a")]);
                let trace = compare("空格后续项", &source, &source, &keys);
                let line = format!("{source}{}字", " ".repeat(n));
                let split = format!("{line}{eol}{next}");
                let states = &trace.states[n..];
                assert_eq!(states[0].text, line);
                assert_eq!(states[1].text, split);
                assert_eq!(states[2].text, line);
                assert_eq!(states[3], states[1]);
                assert_eq!(states[4].text, format!("{split}a"));
            }
        }
    }
}

fn task_checks(app: &App) -> Vec<bool> {
    app.preview
        .markdown
        .session
        .layout
        .as_ref()
        .unwrap()
        .iter_blocks()
        .flat_map(|(_, _, b)| b.items())
        .filter_map(|item| match item {
            Item::Check { checked, .. } => Some(*checked),
            _ => None,
        })
        .collect()
}

fn task_frame(app: &mut App, source: &str, literal: &str, checks: &[bool]) {
    paint_once(app);
    let first = frame(app, 0);
    for _ in 0..2 {
        assert_eq!(with_caret(app), source);
        let now = frame(app, 0);
        assert_eq!(
            task_checks(app),
            checks,
            "{source} {now:?} leaf {:?}",
            app.live_leaf()
        );
        assert_eq!(now.marker, checks.is_empty(), "{source} {now:?}");
        assert_eq!(now.text.trim_end(), literal, "{source} {now:?}");
        assert_eq!(now, first, "{source}");
        settle(app);
    }
}

#[test]
fn task_pasted_brackets_need_a_separator_before_conversion() {
    for (mark, checked) in [("[ ]", false), ("[x]", true), ("[X]", true)] {
        let (mut app, dir) = live_editing_doc("md-pending-task", "", "", |app| {
            app.window.focused = true;
            app.config.ui_animations = Some(false);
        });
        for key in [
            Character("-", KeyCode::Minus),
            Character(" ", KeyCode::Space),
            Clipboard(mark),
        ] {
            key.apply(&mut app);
        }
        task_frame(&mut app, &format!("- {mark}|"), mark, &[]);
        Type("7").apply(&mut app);
        task_frame(&mut app, &format!("- {mark}7|"), &format!("{mark}7"), &[]);
        Key(NamedKey::ArrowLeft).apply(&mut app);
        Character(" ", KeyCode::Space).apply(&mut app);
        task_frame(&mut app, &format!("- {mark} |7"), "7", &[checked]);
        Key(NamedKey::Backspace).apply(&mut app);
        task_frame(&mut app, "- |7", "7", &[]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn task_typing_and_backspace_edit_literal_brackets() {
    for (mark, mid) in [("[ ]", " "), ("[x]", "x"), ("[X]", "X")] {
        let (mut app, dir) = live_editing_doc("md-type-task", "- ", "- ", |app| {
            app.window.focused = true;
            app.config.ui_animations = Some(false);
        });
        for key in [
            Character("[", KeyCode::BracketLeft),
            Character(
                mid,
                if mid == " " {
                    KeyCode::Space
                } else {
                    KeyCode::KeyX
                },
            ),
            Character("]", KeyCode::BracketRight),
        ] {
            key.apply(&mut app);
            settle(&mut app);
        }
        task_frame(&mut app, &format!("- {mark}|"), mark, &[]);
        Key(NamedKey::Backspace).apply(&mut app);
        task_frame(&mut app, &format!("- [{mid}|"), mark[..2].trim_end(), &[]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn task_space_confirms_an_empty_box_and_undo_restores_the_brackets() {
    let (mut app, dir) = live_editing_doc("md-confirm-task", "- ", "- ", |app| {
        app.window.focused = true;
        app.config.ui_animations = Some(false);
    });
    Paste("[ ]").apply(&mut app);
    settle(&mut app);
    Character(" ", KeyCode::Space).apply(&mut app);
    task_frame(&mut app, "- [ ] |", "", &[false]);
    Undo.apply(&mut app);
    task_frame(&mut app, "- [ ]|", "[ ]", &[]);
    Redo.apply(&mut app);
    task_frame(&mut app, "- [ ] |", "", &[false]);
    Key(NamedKey::Backspace).apply(&mut app);
    task_frame(&mut app, "- |", "", &[]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn task_opened_or_created_by_command_is_already_confirmed() {
    for existing in [true, false] {
        let s = if existing { "- [ ]" } else { "" };
        let (mut app, dir) = live_editing_doc("md-task-existing", s, s, |app| {
            app.window.focused = true;
            app.config.ui_animations = Some(false);
        });
        if !existing {
            app.run_action(crate::keymap::Action::MarkdownTaskList);
            settle(&mut app);
        }
        assert_eq!(task_checks(&app), [false], "{:?}", with_caret(&app));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn task_history_branch_at_the_same_position_cannot_reuse_confirmation() {
    let (mut app, dir) = live_editing_doc("md-task-branch", "- ", "- ", |app| {
        app.window.focused = true;
        app.config.ui_animations = Some(false);
    });
    Clipboard("[ ]").apply(&mut app);
    task_frame(&mut app, "- [ ]|", "[ ]", &[]);
    Character(" ", KeyCode::Space).apply(&mut app);
    task_frame(&mut app, "- [ ] |", "", &[false]);
    for action in [Undo, Undo, Clipboard("[x] ")] {
        action.apply(&mut app);
        settle(&mut app);
    }
    task_frame(&mut app, "- [x] |", "", &[true]);
    Key(NamedKey::Backspace).apply(&mut app);
    assert_eq!(with_caret(&app), "|");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn task_draft_only_affects_the_active_item_and_preserves_neighbors() {
    for (prefix, suffix) in [
        ("- [x] 已有\n- ", "\n- 保留"),
        ("- [x] 已有\r\n  - ", "\r\n- 保留"),
        ("> - [x] 已有\n> - ", "\n> - 保留"),
        ("1. [x] 已有\n2. ", "\n3. 保留"),
    ] {
        let source = format!("{prefix}{suffix}");
        let (mut app, dir) = live_editing_doc("md-task-neighbors", &source, prefix, |app| {
            app.config.ui_animations = Some(false);
            app.window.focused = true;
        });
        Clipboard("[X]").apply(&mut app);
        paint_once(&mut app);
        for _ in 0..2 {
            assert_eq!(with_caret(&app), format!("{prefix}[X]|{suffix}"));
            assert_eq!(task_checks(&app), [true], "{prefix:?}");
            assert!(frame(&app, 0).text.contains("[X]"), "{prefix:?}");
            settle(&mut app);
        }
        Key(NamedKey::ArrowLeft).apply(&mut app);
        assert_eq!(with_caret(&app), format!("{prefix}[X|]{suffix}"));
        Key(NamedKey::ArrowRight).apply(&mut app);
        Character(" ", KeyCode::Space).apply(&mut app);
        settle(&mut app);
        assert_eq!(with_caret(&app), format!("{prefix}[X] |{suffix}"));
        assert_eq!(task_checks(&app), [true, true]);
        Key(NamedKey::Backspace).apply(&mut app);
        assert_eq!(with_caret(&app), format!("{prefix}|{suffix}"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn task_composition_before_confirmation_does_not_toggle_or_change_saved_bytes() {
    let (mut app, dir) = live_editing_doc("md-task-ime", "- ", "- ", |app| {
        app.window.focused = true;
        app.config.ui_animations = Some(false);
    });
    Clipboard("[x]").apply(&mut app);
    task_frame(&mut app, "- [x]|", "[x]", &[]);
    app.on_ime(Ime::Preedit("wen".into(), Some((3, 3))));
    task_frame(&mut app, "- [x]|", "[x]wen", &[]);
    app.on_ime(Ime::Preedit(String::new(), None));
    app.save_active();
    app.wait_for_saves();
    task_frame(&mut app, "- [x]|", "[x]", &[]);
    let path = dir.join("LIVE.md");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "- [x]");
    let mut reopened = app_with(&path, false);
    reopened.set_preview_mode(PreviewMode::Preview);
    settle(&mut reopened);
    assert_eq!(task_checks(&reopened), [true]);
    Commit("文").apply(&mut app);
    task_frame(&mut app, "- [x]文|", "[x]文", &[]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn task_typing_without_pairing_still_waits_for_a_separator() {
    let (mut app, dir) = live_editing_doc("md-task-no-pair", "- ", "- ", |app| {
        app.window.focused = true;
        app.config.ui_animations = Some(false);
        app.config.markdown_auto_pair = Some(false);
    });
    for key in [
        Character("[", KeyCode::BracketLeft),
        Character("x", KeyCode::KeyX),
        Character("]", KeyCode::BracketRight),
    ] {
        key.apply(&mut app);
    }
    task_frame(&mut app, "- [x]|", "[x]", &[]);
    Character(" ", KeyCode::Space).apply(&mut app);
    task_frame(&mut app, "- [x] |", "", &[true]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn task_fullwidth_pair_waits_for_the_outer_space_and_respects_settings() {
    for pair in [true, false] {
        for shortcuts in [true, false] {
            let (mut app, dir) = live_editing_doc("md-task-fullwidth", "- ", "- ", |app| {
                app.window.focused = true;
                app.config.ui_animations = Some(false);
                app.config.markdown_auto_pair_cjk = Some(pair);
                app.config.markdown_cjk_shortcuts = Some(shortcuts);
            });
            Character("【", KeyCode::BracketLeft).apply(&mut app);
            assert_eq!(with_caret(&app), if pair { "- 【|】" } else { "- 【|" });
            Character(" ", KeyCode::Space).apply(&mut app);
            if pair {
                task_frame(&mut app, "- 【 |】", "【 】", &[]);
            }
            Character("】", KeyCode::BracketRight).apply(&mut app);
            task_frame(&mut app, "- 【 】|", "【 】", &[]);
            app.save_active();
            app.wait_for_saves();
            assert_eq!(
                std::fs::read_to_string(dir.join("LIVE.md")).unwrap(),
                "- 【 】"
            );
            let before = app.settlements();
            Character(" ", KeyCode::Space).apply(&mut app);
            let after = app.settlements();
            assert_eq!(after.commits, before.commits + 1);
            assert_eq!(after.movement, before.movement);
            if shortcuts {
                task_frame(&mut app, "- [ ] |", "", &[false]);
                Key(NamedKey::Backspace).apply(&mut app);
                task_frame(&mut app, "- |", "", &[]);
                Undo.apply(&mut app);
                task_frame(&mut app, "- [ ] |", "", &[false]);
                Undo.apply(&mut app);
                task_frame(&mut app, "- 【 】 |", "【 】", &[]);
            } else {
                task_frame(&mut app, "- 【 】 |", "【 】", &[]);
            }
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn task_closed_shorthands_keep_their_space_shortcut() {
    for (start, mark) in [
        ("", "【】"),
        ("", "【 】"),
        ("- ", "【】"),
        ("- ", "[]"),
        ("", "[]"),
    ] {
        let (mut app, dir) = live_editing_doc("md-task-shortcuts", start, start, |app| {
            app.window.focused = true;
            app.config.ui_animations = Some(false);
        });
        Clipboard(mark).apply(&mut app);
        Character(" ", KeyCode::Space).apply(&mut app);
        task_frame(&mut app, "- [ ] |", "", &[false]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

mod fences;

#[test]
fn clicking_an_existing_rule_keeps_following_prose_in_place() {
    for eol in ["\n", "\r\n"] {
        let src = format!("前文{eol}{eol}---{eol}{eol}后文");
        let (mut app, dir) = live_editing_doc("md-existing-rule", &src, "前文", |app| {
            app.config.ui_animations = Some(false);
            app.window.focused = true;
        });
        let position = |app: &App| {
            let md = &app.preview.markdown;
            let layout = md.session.layout.as_ref().unwrap();
            let (x, y, h) = layout.caret_point(doc_text(app).len()).unwrap();
            (layout.left() + x, md.area.y - md.scroll() + y + h / 2.)
        };
        let end = position(&app);
        let md = &app.preview.markdown;
        let layout = md.session.layout.as_ref().unwrap();
        let point = layout
            .iter_blocks()
            .find_map(|(_, top, block)| {
                block.items().iter().find_map(|item| match item {
                    Item::Fill { rect, .. } if rect.w > 100. && rect.h < 10. => Some((
                        layout.left() + rect.x + rect.w / 2.,
                        layout.origin_y(md.area.y, md.scroll()) + top + rect.y + rect.h / 2.,
                    )),
                    _ => None,
                })
            })
            .unwrap();
        click(&mut app, point);
        settle(&mut app);
        let at = app.live_caret_source().unwrap();
        let offset = src.find("---").unwrap();
        assert!(
            (offset..=offset + 3).contains(&at),
            "{point:?} {end:?} {:?} {:?}",
            with_caret(&app),
            position(&app)
        );
        assert!(
            (position(&app).1 - end.1).abs() < 1.,
            "{end:?} -> {:?}",
            position(&app)
        );
        line_end::line_end(&mut app, false);
        settle(&mut app);
        for key in [Character("-", KeyCode::Minus), Key(NamedKey::Backspace)] {
            key.apply(&mut app);
            settle(&mut app);
            assert!(
                (position(&app).1 - end.1).abs() < 1.,
                "{key:?} {end:?} -> {:?}",
                position(&app)
            );
        }
        assert_eq!(doc_text(&app), src);
        click(&mut app, end);
        settle(&mut app);
        assert!((position(&app).1 - end.1).abs() < 1.);
        assert_eq!(with_caret(&app), format!("{src}|"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn rule_fourth_dash_and_backspace_keep_the_same_row() {
    for saved in [false, true] {
        let initial = if saved { "----" } else { "" };
        let prefix = format!("前文\n\n{initial}");
        let source = format!("{prefix}\n\n后文");
        let (mut app, dir) = live_editing_doc("md-rule-fourth", &source, &prefix, |app| {
            app.config.ui_animations = Some(false);
            app.window.focused = true;
        });
        let dash = Character("-", KeyCode::Minus);
        if !saved {
            for _ in 0..3 {
                dash.apply(&mut app);
                settle(&mut app);
            }
        }
        let positions = |app: &App| {
            let layout = app.preview.markdown.session.layout.as_ref().unwrap();
            let (_, y, _) = layout.caret_point(doc_text(app).len()).unwrap();
            let rect = app.ime.cursor.unwrap();
            (rect.y + rect.h / 2., y)
        };
        let before = positions(&app);
        let back = Key(NamedKey::Backspace);
        let keys = if saved { vec![back] } else { vec![dash, back] };
        for key in keys {
            key.apply(&mut app);
            settle(&mut app);
            let after = positions(&app);
            assert!(
                (after.0 - before.0).abs() < 2. && (after.1 - before.1).abs() < 1.,
                "saved={saved} {key:?} {before:?} -> {after:?}"
            );
        }
        assert_eq!(with_caret(&app), "前文\n\n---|\n\n后文");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn pending_task_after_prose_stays_on_the_marker_row() {
    for prefix in ["上文\n\n- ", "上文\r\n\r\n> - ", "上文\n\n1. "] {
        for (mid, code) in [(" ", KeyCode::Space), ("x", KeyCode::KeyX)] {
            let (mut app, dir) = live_editing_doc("task-last", prefix, prefix, |app| {
                app.window.focused = true;
                app.config.ui_animations = Some(false);
            });
            Character("[", KeyCode::BracketLeft).apply(&mut app);
            settle(&mut app);
            let y = app.ime.cursor.unwrap().y;
            Character(mid, code).apply(&mut app);
            for _ in 0..2 {
                settle(&mut app);
                assert_eq!(with_caret(&app), format!("{prefix}[{mid}|]"));
                let now = frame(&app, 0);
                assert_eq!(now.text.trim_end(), format!("上文\n[{mid}]"), "{prefix}");
                assert!(task_checks(&app).is_empty());
                assert_eq!(now.y, y, "{prefix}");
            }
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}
