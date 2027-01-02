//! 导航不能依赖下一帧。每条回放另外核对手写的原文和光标位置。
use super::*;
use winit::keyboard::{
    KeyCode,
    NamedKey::{ArrowDown, ArrowLeft, ArrowRight, ArrowUp, Backspace, Enter},
};

fn with_endings(mut check: impl FnMut(&str)) {
    for eol in ENDINGS {
        check(eol);
    }
}

#[test]
fn navigating_between_created_rows_keeps_the_current_source_range() {
    with_endings(|eol| {
        let note = "前文\n\n--\n\n后文".replace('\n', eol);
        for (keys, expected) in [
            (
                &[
                    Key(Enter),
                    Key(ArrowLeft),
                    Key(ArrowDown),
                    Key(Enter),
                    Key(ArrowUp),
                ][..],
                "前文\n\n--\n\n|\n\n\n\n后文",
            ),
            (
                &[
                    Commit("测"),
                    Key(ArrowDown),
                    Key(Enter),
                    Character(" ", KeyCode::Space),
                    Clipboard("一\n二"),
                    Undo,
                    Key(ArrowLeft),
                ],
                "前文\n\n--测\n\n后文\n\n| ",
            ),
        ] {
            let state = compare("空行", &note, "--", keys);
            state.expect_final(&expected.replace('\n', eol), "空行之间");
        }
    });
}

#[test]
fn indented_hash_in_a_child_item_survives_a_hard_break() {
    with_endings(|eol| {
        let note = "- 父\n  - 子\n\n    续段\n- 末".replace('\n', eol);
        let state = compare(
            "换行后",
            &note,
            "子",
            &[
                Character("#", KeyCode::Digit3),
                Key(ArrowLeft),
                HardBreak,
                Character(" ", KeyCode::Space),
            ],
        );
        state.expect_final(
            &"- 父\n  - 子  \n     |#\n\n    续段\n- 末".replace('\n', eol),
            "列表内井号",
        );
    });
}

#[test]
fn navigating_across_two_empty_quote_lines_keeps_the_following_list() {
    with_endings(|eol| {
        let note = "> - [ ]\n> - 下一项".replace('\n', eol);
        let state = compare(
            "换行后",
            &note,
            "- [ ]",
            &[
                Key(Enter),
                Character("]", KeyCode::BracketRight),
                Key(Backspace),
                Key(ArrowDown),
            ],
        );
        state.expect_final(&"> \n>|\n> - 下一项".replace('\n', eol), "引用空行");
    });
}

fn expect_next_write(name: &str, source: &str, anchor: &str, actions: &[Action], expected: &str) {
    let mut steps = actions.to_vec();
    steps.extend([Commit("界"), Undo, Redo]);
    with_endings(|eol| {
        let note = source.replace('\n', eol);
        let anchor = anchor.replace('\n', eol);
        let expected = expected.replace('\n', eol);
        let typed = expected.replacen('|', "界|", 1);
        let replay = compare(name, &note, &anchor, &steps);
        for (step, state) in [&expected, &typed, &expected, &typed]
            .into_iter()
            .enumerate()
        {
            check_state(&replay.states[actions.len() - 1 + step], state, name);
        }
    });
}

#[test]
fn home_in_quoted_fences_keeps_the_container_and_literal_code() {
    for (prefix, suffix) in [
        ("> ```text\n>    ", "\n> ```"),
        ("> > ~~~\n> > 甲\n> > ", "\n> > ~~~"),
        ("> 2. 父\n>    - ```\n>        ", "\n>      ```"),
        ("> ```\n>  ", ""),
        ("- 父\n  - > ```text\n    > ", "\n    > ```"),
        ("- 父\n  - 子\n\n    ```\n    ", "\n    ```"),
    ] {
        for literal in ["**茶**", "> 乙"] {
            let row = format!("{literal} 后");
            expect_next_write(
                "围栏内行首",
                &format!("{prefix}{row}{suffix}"),
                "后",
                &[Commit("新"), Key(NamedKey::Home), Key(NamedKey::Home)],
                &format!("{prefix}|{row}新{suffix}"),
            );
        }
    }
}

#[test]
fn home_in_indented_code_keeps_all_four_structural_spaces() {
    for prefix in [
        "> 甲\n>\n>     ",
        "> 甲\n>\n>     第一行\n>       ",
        "> > 甲\n> >\n> >     ",
        "- 父\n\n      ",
        "- 父\n  - 子\n\n        ",
        "- 父\n  - 子\n\n        一\n        ",
        "> 2. 甲\n>\n>        ",
    ] {
        let row = "**茶** 后\n\n下一段";
        expect_next_write(
            "缩进代码行首",
            &format!("{prefix}{row}"),
            "后",
            &[Key(NamedKey::Home), Key(NamedKey::Home)],
            &format!("{prefix}|{row}"),
        );
    }
}

#[test]
fn moving_to_a_different_leaf_before_paint_uses_the_new_reveal_position() {
    expect_next_write(
        "父项与子项之间",
        "- 父\n  - 子\n\n    续段\n- 末",
        "子",
        &[Key(ArrowRight), Key(ArrowUp)],
        "- 父\n  - |子\n\n    续段\n- 末",
    );
    // 离开标题后井号收起。上移时仍沿用粘贴之后、下移之前的横坐标。
    let source = "1. 项\n2. 次\n3. 末";
    let steps = [Clipboard("# 标题"), Key(ArrowDown), Key(ArrowUp)];
    let target = {
        let (mut app, _dir) = checks::open_replay(source, "1. ", None);
        steps[0].apply(&mut app);
        Schedule::Frame.refresh(&mut app, 0);
        check_state(
            &State::read(&app),
            "1. # 标题|项\n2. 次\n3. 末",
            "刚插入标题",
        );
        assert!(app.preview.markdown.full_text().unwrap().contains('#'));
        let goal = caret_column(&app);
        steps[1].apply(&mut app);
        Schedule::Frame.refresh(&mut app, 1);
        check_state(&State::read(&app), "1. # 标题项\n2. 次|\n3. 末", "移出标题");
        assert!(!app.preview.markdown.full_text().unwrap().contains('#'));
        word_at_column(&app, "标题项", goal)
    };
    expect_next_write(
        "项内标题往返",
        source,
        "1. ",
        &steps,
        &format!("1. # {target}\n2. 次\n3. 末"),
    );
    expect_next_write(
        "刚手写的引用前缀",
        "前文\n\n---\n\n后文",
        "后文",
        &[Key(Enter), Character(">", KeyCode::Period), Key(ArrowLeft)],
        "前文\n\n---\n\n后文\n\n|>",
    );
}

#[test]
fn a_new_quote_or_item_is_navigable_before_the_background_result() {
    expect_next_write(
        "新子项向上",
        "> 9. 准备\n>    - 工具\n> 10. 验收\n>     - 原有",
        "工具",
        &[Key(Enter), Key(ArrowUp)],
        "> 9. 准备\n>    - |工具\n>    - \n> 10. 验收\n>     - 原有",
    );
    expect_next_write(
        "新引用向下",
        "> 层\n> 第二段\n\n结束",
        "层",
        &[Key(Enter), Key(ArrowDown)],
        "> 层\n>\n> \n> |第二段\n\n结束",
    );
    expect_next_write(
        "任务退出后，输入中文再进入下一项",
        "- [ ] \n- 后文",
        "- [ ] ",
        &[Key(Enter), Commit("中"), Key(ArrowDown)],
        "中\n\n- |后文",
    );
}

#[test]
fn a_former_table_header_cannot_rewrite_an_ordinary_paste() {
    with_endings(|eol| {
        let table = "| 甲 | 乙 |\n| --- | --- |\n| 左 | 右 |\n\n后".replace('\n', eol);
        let replay = compare(
            "表头不再成立",
            &format!("前{eol}{eol}{table}"),
            "前",
            &[
                Key(ArrowRight),
                Commit("测"),
                Clipboard("一\n二"),
                Undo,
                Redo,
            ],
        );
        let original = format!("前{eol}{eol}测|{table}");
        let pasted = format!("前{eol}{eol}测一{eol}二|{table}");
        for (state, expected) in replay.states[1..5]
            .iter()
            .zip([&original, &pasted, &original, &pasted])
        {
            check_state(state, expected, "粘贴必须保留换行");
        }
    });
}

#[test]
fn queued_navigation_after_a_multi_range_command_uses_the_final_source() {
    expect_next_write(
        "删除空的子项后重新拆段",
        "- 父\n  - 子\n\n    续段\n- 末",
        "续段",
        &[
            Key(ArrowUp),
            Key(Backspace),
            Key(Enter),
            Key(ArrowLeft),
            Key(Enter),
            Key(ArrowUp),
        ],
        "- 父\n\n    |续段\n\n  \n- \n- 末",
    );
    expect_next_write(
        "含子项的列表退出后粘贴",
        "- 一\n- 二\n  - 子\n- 三",
        "二",
        &[
            Key(Backspace),
            Key(Enter),
            Clipboard("一\n二"),
            Key(ArrowDown),
        ],
        "- 一\n  - 子\n\n一\n二\n\n- |三",
    );
}

#[test]
fn shared_parse_must_verify_the_current_table_before_escaping_a_paste() {
    use std::sync::Arc;
    for eol in ENDINGS {
        let table = "| 甲 | 乙 |\n| --- | --- |\n| 左 | 右 |".replace('\n', eol);
        let prefix = format!("前{eol}{eol}");
        let tail = format!("{eol}{eol}后");
        for inside in [false, true] {
            let (mut app, _dir) = open_case(
                "md-shared-table",
                &format!("{prefix}{table}{tail}"),
                if inside { "左" } else { "前" },
                |app| app.config.ui_animations = Some(false),
            );
            let old = app.preview.markdown.session.parsed.clone().unwrap();
            app.preview.markdown.background_only = true;
            if !inside {
                Key(ArrowRight).apply(&mut app);
            }
            Commit("测").apply(&mut app);
            app.advance_markdown();
            let doc = app.replay_doc();
            assert!(!app.preview.markdown.is_checked(doc));
            let before = doc_text(&app);
            Clipboard("一\n二").apply(&mut app);
            let result = if inside {
                format!("{prefix}{}{tail}", table.replace("左", "左测一<br>二"))
            } else {
                format!("{prefix}测一{eol}二{table}{tail}")
            };
            assert_eq!(doc_text(&app), result);
            assert!(Arc::ptr_eq(
                &old,
                app.preview.markdown.session.parsed.as_ref().unwrap()
            ));
            drop(old);
            settle(&mut app);
            assert_parsed_matches_full(&app);
            Undo.apply(&mut app);
            assert_eq!(doc_text(&app), before);
        }
    }
}

#[test]
fn navigation_in_a_long_note_can_use_a_small_window_while_a_parse_is_pending() {
    let tail = format!("{}\n\n", "普通段落".repeat(50)).repeat(230);
    let source = format!("> 9. 准备\n>    - 工具\n> 10. 验收\n>     - 原有\n\n{tail}");
    assert!(source.len() > 128 * 1024);
    let (mut app, _dir) = open_case("md-large-pending", &source, "工具", no_animation);
    app.preview.markdown.background_only = true;
    Key(Enter).apply(&mut app);
    app.advance_markdown();
    let revision = app.replay_doc().revision;
    assert_eq!(app.preview.markdown.pending, Some(revision));
    // 真实后台结果还未收取，按键的紧迫性与测试开关无关。
    app.preview.markdown.background_only = false;
    Key(ArrowUp).apply(&mut app);
    let doc = app.replay_doc();
    assert_eq!(doc.revision, revision);
    assert!(app.preview.markdown.is_checked(doc));
    assert_eq!(
        doc.selection,
        plinth_core::Selection::point("> 9. 准备\n>    - ".chars().count())
    );
    let expected = source.replace("工具", "工具\n>    - ");
    assert_eq!(doc_text(&app), expected);
    Commit("界").apply(&mut app);
    assert_eq!(doc_text(&app), expected.replace("工具", "界工具"));
    Undo.apply(&mut app);
    assert_eq!(doc_text(&app), expected);
    settle(&mut app);
    assert_parsed_matches_full(&app);
}

#[test]
fn replacing_a_wrapped_character_inside_a_multiline_span_preserves_the_next_asterisk() {
    expect_next_write(
        "多行段落的包符",
        "前文\n\n~~\n\n后文",
        "~~",
        &[
            Key(ArrowRight),
            Key(ArrowDown),
            Clipboard("一\n二"),
            Character("*", KeyCode::Digit8),
            Key(ArrowUp),
            Character("*", KeyCode::Digit8),
            ExtendLeft,
            Character("~", KeyCode::Backquote),
            Character("-", KeyCode::Minus),
        ],
        "前文\n\n~~\n\n后-|*文一\n二**",
    );
}

#[test]
fn a_new_table_selection_keeps_the_previous_typing_anchor_before_paint() {
    let table = "前\n\n| 甲 | 乙 |\n| --- | --- |\n| 左 | 右 |\n\n后";
    for (actions, before, after) in [
        (
            &[
                Key(ArrowDown),
                Key(ArrowDown),
                Clipboard("# 标题"),
                Key(ArrowUp),
                Character(" ", KeyCode::Space),
                Key(Enter),
                Key(ArrowUp),
            ][..],
            "前\n\n| 甲 ",
            " | 乙 |\n| --- | --- |\n| # 标题左 | 右 |\n\n后",
        ),
        (
            &[
                Key(NamedKey::Tab),
                Key(ArrowRight),
                Key(ArrowLeft),
                Clipboard("---"),
                Key(ArrowDown),
                Character("~", KeyCode::Backquote),
                Commit("中"),
                Outdent,
                Key(ArrowUp),
            ],
            "前  ---",
            "\n\n| 甲~中~ | 乙 |\n| --- | --- |\n| 左 | 右 |\n\n后",
        ),
    ] {
        with_endings(|eol| {
            let mut steps = actions.to_vec();
            steps.extend([Commit("界"), Undo, Redo]);
            let replay = compare("键盘选中单元格", &table.replace('\n', eol), "前", &steps);
            for (state, inserted) in replay.states[actions.len() - 1..]
                .iter()
                .zip(["", "界", "", "界"])
            {
                let left = format!("{before}{inserted}").replace('\n', eol);
                assert_eq!(
                    state.text.to_string(),
                    format!("{left}{}", after.replace('\n', eol))
                );
                assert_eq!(
                    state.selection,
                    plinth_core::Selection::point(left.chars().count())
                );
            }
        });
    }
}

#[test]
fn a_list_break_then_enter_preserves_each_space_in_the_separator() {
    let path = [
        Clipboard("一\n二"),
        Key(Enter),
        Key(ArrowUp),
        Key(Enter),
        ExtendLeft,
        HardBreak,
        Key(Enter),
    ];
    with_endings(|eol| {
        let src = "1. 项\n2. 次\n3. 末".replace('\n', eol);
        let expected = "1. 一  \n   \n\n|二\n\n项\n2. 次\n3. 末".replace('\n', eol);
        let trace = compare("有序项中的硬换行与空行", &src, "1. ", &path);
        trace.expect_at(6, &expected, "硬换行后空行");
        // 冷热两次排版若同时把缩进吞掉，单靠两者相等无法发现。
        let (mut app, _dir) = open_case("md-row-columns", &src, "1. ", no_animation);
        for action in path {
            action.apply(&mut app);
        }
        assert_live_settled(&mut app);
        let layout = app.preview.markdown.session.layout.as_ref().unwrap();
        let start = "1. 一  ".len() + eol.len();
        let (x, y, h) = layout.blank_point(start).unwrap();
        let width = layout.blank_point(start + 1).unwrap().0 - x;
        assert!(width > 0.5);
        for col in 1..=3 {
            let (a, b, c) = layout.blank_point(start + col).unwrap();
            assert!((a - x - width * col as f32).abs() < 0.5);
            assert_eq!((y, h), (b, c));
        }
    });
}

#[test]
fn a_preview_drawn_before_parsing_does_not_lose_blank_rows_after_undo() {
    let keys = [
        Key(ArrowUp),
        Commit("中"),
        Key(ArrowRight),
        Key(Backspace),
        Character(">", KeyCode::Period),
        Undo,
    ];
    with_endings(|eol| {
        let source = "前文\n\n\n\n后文".replace('\n', eol);
        let anchor = "前文\n\n".replace('\n', eol);
        let expected = "中|文\n\n\n\n后文".replace('\n', eol);
        let trace = compare("输入、空白行和撤销", &source, &anchor, &keys);
        trace.expect_at(5, &expected, "撤销后保留分隔行");
        let (mut app, _dir) = open_case("md-incomplete-blanks", &source, &anchor, no_animation);
        app.preview.markdown.background_only = true;
        for (step, action) in keys.into_iter().enumerate() {
            action.apply(&mut app);
            Schedule::Interrupted.refresh(&mut app, step);
            if step == 4 {
                assert!(!app.parse_is_current());
                assert!(
                    !app.preview
                        .markdown
                        .session
                        .layout
                        .as_ref()
                        .unwrap()
                        .has_source_rows()
                );
            }
        }
        assert_live_settled(&mut app);
        let layout = app.preview.markdown.session.layout.as_ref().unwrap();
        for row in 1..4 {
            let at = "中文".len() + eol.len() * row;
            assert!(
                layout.blank_point(at).is_some(),
                "丢失第 {row} 行 {expected:?}"
            );
        }
    });
}

#[test]
fn a_quote_heading_never_shifts_the_source_of_the_next_line() {
    let note = "> 层\n> 第二段\n\n结束";
    let mut steps = vec![
        Key(ArrowUp),
        Clipboard("# 标题"),
        Key(ArrowRight),
        Character(">", KeyCode::Period),
    ];
    with_endings(|eol| {
        // 在移动前核对完整原文映射。此时输入法框在首行，看不出后文已经挪了一个字节。
        compare("引用里的标题与后文", &note.replace('\n', eol), "层", &steps);
    });
    steps.push(Key(ArrowDown));
    expect_next_write(
        "标题变长后向下",
        note,
        "层",
        &steps,
        "> # 标题层>\n> 第二段|\n\n结束",
    );
}

#[test]
fn a_pending_nested_paragraph_is_measured_once_after_parsing() {
    let note = "> 9. 准备\n>    - 工具\n> 10. 验收\n>     - 原有";
    let expected = "> 9. 准备\n>    - 工~一\n二~\n\n\u{3000}\u{3000}|\n\n> 10. 验收\n>     - 原有";
    with_endings(|eol| {
        let replay = compare(
            "子列表中另起的空段",
            &note.replace('\n', eol),
            "工具",
            &[
                Key(ArrowLeft),
                Character("~", KeyCode::Backquote),
                Clipboard("一\n二"),
                Character("~", KeyCode::Backquote),
                Key(NamedKey::Delete),
                Key(Enter),
                Key(NamedKey::Tab),
            ],
        );
        replay.expect_final(&expected.replace('\n', eol), "只排一次空行");
    });
}

fn long_pending_note() -> (App, CaseDir) {
    let note = format!("{}起点\n\n落点\n\n收尾", "一段文字\n\n".repeat(38));
    let (mut app, dir) = open_case("pending-viewport", &note, "起点", no_animation);
    // 文件中预先放入的分隔行会折叠。实际键入的空段才有独立行高。
    for _ in 0..8 {
        Key(Enter).apply(&mut app);
    }
    assert_live_settled(&mut app);
    put_caret(&mut app, "落点", true);
    app.scroll_markdown_to(0.0);
    app.preview.markdown.background_only = true;
    Type("a").apply(&mut app);
    for i in 0..2 {
        Schedule::PendingFrame.refresh(&mut app, i);
        let md = &app.preview.markdown;
        assert!(!md.is_checked(app.replay_doc()));
        let layout = md.session.layout.as_ref().unwrap();
        let pos = app.live_caret_source().unwrap();
        let (_, y, h) = layout.caret_point(pos).unwrap();
        let scroll = md.drawn.visual_offset();
        assert!(
            scroll > 100.0 && y >= scroll && y + h <= scroll + md.area.h + 0.5,
            "临时画面第 {i} 帧也应看到输入 {y} {h} @{scroll} / {}",
            md.area.h
        );
        assert!((md.scroll() - scroll).abs() < 0.5);
    }
    (app, dir)
}

#[test]
fn a_provisional_view_follows_typing_without_saving_estimated_height() {
    let (mut app, _dir) = long_pending_note();
    let guess = app.preview.markdown.scroll();
    assert_live_settled(&mut app);
    let md = &app.preview.markdown;
    let layout = md.session.layout.as_ref().unwrap();
    let (_, y, h) = layout
        .caret_point(app.live_caret_source().unwrap())
        .unwrap();
    assert!(
        md.scroll() > guess + 100.0,
        "临时帧滚动 {guess}，核对后滚动 {}，光标 {y} 高 {h} 视口 {}",
        md.scroll(),
        md.area.h
    );
    assert!(y >= md.scroll() && y + h <= md.scroll() + md.area.h + 0.5);
    assert!(with_caret(&app).ends_with("落点a|\n\n收尾"));
}

#[test]
fn scrolling_away_cancels_a_provisional_caret_follow() {
    let (mut app, _dir) = long_pending_note();
    let before = app.markdown_point();
    app.scroll_markdown_to(80.0);
    Schedule::PendingFrame.refresh(&mut app, 0);
    assert!((app.preview.markdown.drawn.visual_offset() - 80.0).abs() < 0.5);
    assert_live_settled(&mut app);
    assert_eq!(app.markdown_point(), before);
    assert!((app.preview.markdown.scroll() - 80.0).abs() < 0.5);
}

#[test]
fn moving_onto_a_new_row_does_not_anchor_it_to_the_old_frame() {
    let actions = [
        HardBreak,
        Character("#", KeyCode::Digit3),
        HardBreak,
        Character("[", KeyCode::BracketLeft),
        Key(Enter),
        Clipboard("# 标题"),
        Key(Enter),
        Character("]", KeyCode::BracketRight),
        Key(Enter),
        Clipboard("[ ] "),
    ];
    with_endings(|eol| {
        for tail in ["", &"\n\n下文".repeat(10)] {
            let note = format!("- 父\n  - 子\n\n    续段\n- 末{tail}").replace('\n', eol);
            let prefix =
                "- 父\n  - 子  \n    #  \n    [\n\n    # 标题\n\n    ]\n\n    [ ] \n\n    ";
            for (key, rest) in [(ArrowRight, ""), (Enter, "\n\n    ")] {
                let name = "从项内行尾进入续段或新起一段，页首保持不动";
                let steps = [
                    actions.as_slice(),
                    &[Key(key), Commit("测"), Clipboard("一\n二")],
                ]
                .concat();
                let result = compare(name, &note, "子", &steps);
                for (state, inserted) in
                    result.states[actions.len()..]
                        .iter()
                        .zip(["", "测", "测一\n    二"])
                {
                    let expected = format!("{prefix}{inserted}|{rest}续段\n- 末{tail}");
                    check_state(state, &expected.replace('\n', eol), name);
                }
                assert_eq!(result.view.scroll_y(), 0.0, "{key:?}");
            }
        }
    });
}

#[test]
fn pasting_multiline_prose_inside_a_list_body_keeps_the_next_line_in_the_item() {
    with_endings(|eol| {
        for (head, margin) in [
            ("- 准备", "  "),
            ("> 9. 准备", ">    "),
            ("- 父\n  - [ ] 准备", "    "),
        ] {
            let blank = margin.trim_end();
            let prefix = format!("{head}\n{blank}\n{margin} 写");
            let note = format!("{prefix}作\n\n尾").replace('\n', eol);
            for (input, inserted) in [
                (
                    "甲\n乙\n\n丙",
                    format!("甲\n{margin}乙\n{blank}\n{margin}丙"),
                ),
                ("甲\n", format!("甲\n{margin}")),
            ] {
                let result = compare(&note, &note, "写", &[Clipboard(input), Undo, Redo]);
                let expected = format!("{prefix}{inserted}|作\n\n尾").replace('\n', eol);
                result.expect_at(0, &expected, &note);
                result.expect_at(1, &note.replace('写', "写|"), &note);
                assert_eq!(result.states[0], result.states[2], "{note:?}");
            }
        }
    });
}

#[test]
fn returning_from_a_pasted_paragraph_does_not_lift_the_page() {
    for (paste, continued, gap, indent) in [
        // 原来没有自动缩进的路径仍可通过“粘贴为纯文本”重现。
        (PlainClipboard("一\n二"), "一\n二", "\n\n\n", "　　"),
        (Clipboard("一\n二"), "一\n   二", "\n\n   \n\n   ", "　"),
    ] {
        let actions = [
            HardBreak,
            Clipboard("# 标题"),
            Key(Enter),
            paste,
            Key(Enter),
            Key(Enter),
            Key(NamedKey::Tab),
            Character("#", KeyCode::Digit3),
            Key(ArrowDown),
            Key(Enter),
            HardBreak,
            Clipboard("---"),
            Key(Enter),
            Clipboard("[ ] "),
            Key(ArrowUp),
            Character("~", KeyCode::Backquote),
        ];
        let name = "粘贴后回到上一可见行，再键入波浪号";
        for prefix in ["", &"上文\n\n".repeat(18)] {
            let note = format!("{prefix}1. 项\n2. 次\n3. 末");
            // 先从第八步的画面预测 ↓ 落在“次”的哪一侧。下一次回车
            // 会把光标之后的文字带到新项，所以要一直跟踪这个字。
            let start = format!("{prefix}1. \n   # 标题\n\n   {continued}{gap}{indent}#");
            let word = {
                let (mut app, _dir) = checks::open_replay(&note, "1. ", None);
                for (step, action) in actions[..8].iter().enumerate() {
                    action.apply(&mut app);
                    Schedule::Frame.refresh(&mut app, step);
                }
                check_state(
                    &State::read(&app),
                    &format!("{start}|项\n2. 次\n3. 末"),
                    name,
                );
                word_at_column(&app, "次", caret_column(&app))
            };
            let (left, right) = word.split_once('|').unwrap();
            let before = run(&note, "1. ", &actions[..actions.len() - 2], Schedule::Frame);
            let offset = before.view.scroll_y();
            if prefix.is_empty() {
                assert_eq!(offset, 0.0);
            } else {
                assert!(offset > 0.0, "粘贴处应已越过屏幕下沿");
            }
            let result = compare(name, &note, "1. ", &actions);
            result.expect_at(
                3,
                &format!("{prefix}1. \n   # 标题\n\n   {continued}|项\n2. 次\n3. 末"),
                name,
            );
            result.expect_at(8, &format!("{start}项\n2. {word}\n3. 末"), name);
            result.expect_at(
                9,
                &format!("{start}项\n2. {left}\n3. |{right}\n4. 末"),
                name,
            );
            let final_text = match paste {
                PlainClipboard(_) => {
                    // 行中回车会把“次”带到新段。行尾回车时下一行已是列表，
                    // 新段要多留一个换行，避免与第四项连在一起。
                    let tail = if right.is_empty() { "\n" } else { right };
                    let list = format!("{start}项\n2. {left}\n3. ");
                    result.expect_at(11, &format!("{list}\n   ---|{right}\n4. 末"), name);
                    result.expect_at(12, &format!("{list}\n   ---\n\n|{tail}\n4. 末"), name);
                    format!("{list}~|~\n   ---\n\n[ ] {tail}\n4. 末")
                }
                _ => format!("{start}项\n2. 次\n3. \n   ~|---\n   [ ] \n4. 末"),
            };
            result.expect_final(&final_text, name);
            // 回到上一个仍然可见的行时，不能把整页跟着抬高或拉回。
            assert!((result.view.scroll_y() - offset).abs() < 0.5);
        }
    }
}

fn follow_before_returning(note: &str, anchor: &str, input: Action, back: Action) -> Replay {
    // 独立看一次第一步。原来在页尾，跟随新落点之后，回到前一行仍在可见范围内。
    let original = run(note, anchor, &[input], Schedule::Frame);
    let offset = original.view.scroll_y();
    assert!(offset > 0.0, "输入处应已越过屏幕下沿");
    let result = compare("页尾刚输入就返回", note, anchor, &[input, back]);
    assert!(
        (result.view.scroll_y() - offset).abs() < 0.5,
        "{input:?} {back:?}"
    );
    result
}

#[test]
fn a_line_break_follow_is_independent_of_paint_before_backspace_or_undo() {
    for (input, back) in [
        (Key(Enter), Key(Backspace)),
        (Key(Enter), Undo),
        (Clipboard("第一行\n第二行\n第三行\n第四行"), Undo),
    ] {
        let note = "上文\n\n".repeat(22) + "最后一行";
        let replay = follow_before_returning(&note, "最后一行", input, back);
        replay.expect_final(&format!("{note}|"), "返回行尾");
    }
}

#[test]
fn a_keyboard_move_after_menu_paste_keeps_the_paste_margin() {
    let note = "上文\n\n".repeat(22) + "尾行";
    let replay = follow_before_returning(
        &note,
        "尾行",
        Clipboard("第一行\n第二行\n第三行\n第四行"),
        Key(ArrowUp),
    );
    replay.expect_final(
        &format!("{note}第一行\n第二行\n第三行|\n第四行"),
        "回到第三行",
    );
}

#[test]
fn moving_back_from_a_new_table_row_keeps_the_origin_visible() {
    let note = "上文\n\n".repeat(22) + "| a | b |\n| --- | --- |\n| c | d |";
    let replay = follow_before_returning(&note, "d", Key(NamedKey::Tab), Outdent);
    let first = &replay.states[0];
    let last = replay.states.last().unwrap();
    assert!(first.text.len_lines() > note.lines().count());
    assert_eq!(first.text, last.text);
    assert!(last.selection.head < first.selection.head);
    assert!(last.selection.head >= note.find('d').map(|at| note[..at].chars().count()).unwrap());
}

#[test]
fn manual_scroll_after_input_wins_even_before_the_first_frame() {
    for delayed in [false, true] {
        let note = format!("{}起点", "前文\n\n".repeat(36));
        let (mut app, _dir) = open_case("manual-scroll-before-frame", &note, "起点", no_animation);
        app.preview.markdown.background_only = delayed;
        Key(Enter).apply(&mut app);
        let before = app.markdown_point();
        app.scroll_markdown_to(80.0);
        assert_live_settled(&mut app);
        let offset = app.preview.markdown.scroll();
        assert_eq!(app.markdown_point(), before);
        assert!(
            (offset - 80.0).abs() < 0.5,
            "延迟 {delayed}，手动滚到 80 后又回到 {offset}"
        );
        Commit("新").apply(&mut app);
        assert_live_settled(&mut app);
        assert_eq!(with_caret(&app), format!("{note}\n\n新|"));
        assert!(app.preview.markdown.scroll() > 100.0);
    }
}

#[test]
fn an_opening_fence_moved_down_by_enter_keeps_its_new_leading_row() {
    with_endings(|eol| {
        for marker in ["~~~", "```"] {
            let source = format!("{marker}rust{eol}x{eol}{marker}{eol}{eol}后文");
            for (insert, word) in [
                (Character("7", KeyCode::Digit7), "7"),
                (Commit("测"), "测"),
                (Clipboard("---"), "---"),
            ] {
                let name = "围栏开头上方新增一行，马上改写围栏";
                let replay = compare(
                    name,
                    &source,
                    "x",
                    &[Key(ArrowUp), Key(ArrowUp), Key(Enter), insert],
                );
                replay.expect_at(1, &format!("|{source}"), name);
                replay.expect_at(2, &format!("{eol}|{source}"), name);
                replay.expect_at(3, &format!("{eol}{word}|{source}"), name);
                assert!(replay.view.tops()[0] > 0.0, "第一行可写，正文必须在下方");
            }
        }
    });
}
