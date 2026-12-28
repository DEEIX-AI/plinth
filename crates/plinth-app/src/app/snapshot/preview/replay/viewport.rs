//! 下一键可能把选区覆盖掉或跳回历史位置。原文和选区相同不足以说明滚动正确。
use super::*;
use winit::keyboard::{
    KeyCode,
    NamedKey::{ArrowDown, Enter},
};

fn long_note(body: &str) -> String {
    format!(
        "{}{body}\n\n{}",
        "上文\n\n".repeat(32),
        "尾段\n\n".repeat(14)
    )
}

fn after_move(name: &str, note: &str, anchor: &str, prefix: &[Action], next: Action) -> Replay {
    // 先独立看移动后的视口，再验证新光标仍在视口内时整页不能跳回上一行。
    let shown = run(note, anchor, prefix, Schedule::Frame);
    let scroll = shown.view.scroll_y();
    assert!(scroll > 0.0, "{name}：起点应远离首屏");
    let mut actions = prefix.to_vec();
    actions.push(next);
    let result = compare(name, note, anchor, &actions);
    let offset = result.view.scroll_y();
    assert!(
        (offset - scroll).abs() < 0.5,
        "{name} {next:?}：{scroll} → {offset}"
    );
    result
}

#[test]
fn replacing_a_selection_at_the_bottom_keeps_the_moving_end_in_view() {
    for eol in ["\n", "\r\n"] {
        let note = long_note("甲\n\n乙").replace('\n', eol);
        let head = note.split_once('甲').unwrap().0.chars().count() + 1;
        for next in [
            Character("7", KeyCode::Digit7),
            Commit("中"),
            Clipboard("字"),
        ] {
            let result = after_move("向下选中下一段后立刻覆盖", &note, "甲", &[ExtendDown], next);
            let selection = result.states[0].selection;
            assert_eq!(selection.anchor, head);
            assert_eq!(selection.head, head + 2 * eol.len() + 1);
            let word = match next {
                Character(s, _) | Commit(s) | Clipboard(s) => s,
                _ => unreachable!(),
            };
            check_state(
                &result.states[1],
                &long_note(&format!("甲{word}|")).replace('\n', eol),
                "覆盖跨段选区",
            );
        }
    }
}

#[test]
fn undo_after_moving_down_retains_the_destination_margin() {
    let note = long_note("甲\n\n乙");
    let input = Character("7", KeyCode::Digit7);
    let result = after_move(
        "写完下移再撤销",
        &note,
        "甲",
        &[input, Key(ArrowDown)],
        Undo,
    );
    check_state(&result.states[1], &long_note("甲7\n\n乙|"), "移到第二段");
    check_state(&result.states[2], &long_note("甲|\n\n乙"), "撤销输入");
}

#[test]
fn pasting_a_rule_does_not_forget_the_new_empty_line_height() {
    let note = long_note("--\n\n乙");
    let result = after_move(
        "回车立刻粘贴分隔线",
        &note,
        "--",
        &[Key(Enter)],
        Clipboard("---"),
    );
    check_state(&result.states[0], &long_note("--\n\n|\n\n乙"), "生成新段");
    check_state(
        &result.states[1],
        &long_note("--\n\n---|\n\n乙"),
        "粘贴分隔线",
    );
}

#[test]
fn wrapping_a_paragraph_gap_reveals_the_new_selection_even_after_a_stale_paint() {
    for eol in ["\n", "\r\n"] {
        let note = long_note("前文\n\n---\n\n后文").replace('\n', eol);
        let split = note.find("前文").unwrap() + "前文".len();
        let head = note[..split].chars().count() + 1;
        let input = [ExtendDown, Character("*", KeyCode::Digit8)];
        let between = compare("选中横线前的两个换行并用星号包住", &note, "前文", &input);
        let selected = &between.states[1];
        assert_eq!(
            selected.text.to_string(),
            long_note("前文*\n\n*---\n\n后文").replace('\n', eol)
        );
        assert_eq!(
            selected.selection,
            plinth_core::Selection::new(head, head + 2 * eol.len())
        );
        assert!(!between.evidence[1].rule_selected());
        assert!(between.view.scroll_y() > 0.);
        let result = after_move(
            "覆盖被包住的换行",
            &note,
            "前文",
            &input,
            Character("-", KeyCode::Minus),
        );
        check_state(
            &result.states[2],
            &long_note("前文*-|*---\n\n后文").replace('\n', eol),
            "星号必须保留",
        );
    }
}

#[test]
fn closing_an_empty_list_after_a_multi_line_paste_keeps_the_last_row_visible() {
    let note = long_note("前文 **粗** 和 [链](a.md) 末尾");
    let result = after_move(
        "退格使星号独占行首，再加井号",
        &note,
        "粗",
        &[
            Clipboard("一\n二"),
            Key(NamedKey::Delete),
            Key(NamedKey::Backspace),
        ],
        Character("#", KeyCode::Digit3),
    );
    check_state(
        &result.states[2],
        &long_note("前文 **粗一\n|* 和 [链](a.md) 末尾"),
        "退到星号左边",
    );
    check_state(
        &result.states[3],
        &long_note("前文 **粗一\n#|* 和 [链](a.md) 末尾"),
        "撤去列表",
    );
}

#[test]
fn leaving_an_unpainted_rule_selection_keeps_the_last_visible_margin() {
    let note = long_note("前文\n\n---\n\n后文");
    for (key, cursor) in [
        (NamedKey::Escape, "---|"),
        (NamedKey::ArrowRight, "---|"),
        (NamedKey::ArrowLeft, "|---"),
    ] {
        let result = after_move(
            "选中分隔线后立即进入源码",
            &note,
            "前文",
            &[Key(ArrowDown)],
            Key(key),
        );
        assert!(result.evidence[0].rule_selected());
        assert!(!result.evidence[1].rule_selected());
        check_state(
            &result.states[1],
            &long_note(&format!("前文\n\n{cursor}\n\n后文")),
            "按键决定源码落点",
        );
    }
}

#[test]
fn consecutive_text_input_can_wait_for_a_single_frame() {
    let note = long_note("起点");
    let (mut app, dir) = live_editing_doc("follow-typing", &note, "起点", |app| {
        app.config.ui_animations = Some(false)
    });
    app.scroll_markdown_to(0.);
    let layout_rev = app
        .preview
        .markdown
        .session
        .layout
        .as_ref()
        .unwrap()
        .live_revision();
    for action in [
        Character("7", KeyCode::Digit7),
        Commit("中"),
        Commit("文"),
        Character("a", KeyCode::KeyA),
    ] {
        action.apply(&mut app);
        let md = &app.preview.markdown;
        assert_eq!(md.scroll(), 0.);
        assert_eq!(
            md.session.layout.as_ref().unwrap().live_revision(),
            layout_rev
        );
    }
    assert_live_settled(&mut app);
    assert!(app.preview.markdown.scroll() > 0.);
    assert_eq!(with_caret(&app), long_note("起点7中文a|"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn ending_a_selection_at_a_list_marker_does_not_scroll_a_visible_page() {
    // 尾部星号是空子项。它的右边和上一显示行末可能共用同一个原文位置。
    // 连按时上一行未必画过，收起选择不能把两行的高度差算成前文重排。
    for eol in ["\n", "\r\n"] {
        for lines in [12, 32] {
            let prefix = format!("{}- 甲\n  \n  ", "上文\n\n".repeat(lines)).replace('\n', eol);
            let note = format!("{prefix}*");
            let shown = run(&note, &prefix, &[ExtendRight], Schedule::Frame);
            let scroll = shown.view.scroll_y();
            assert_eq!(scroll > 0.0, lines == 32);

            let result = compare(
                "在列表标记上扩选后收起",
                &note,
                &prefix,
                &[ExtendRight, ExtendUp, Key(ArrowDown)],
            );
            let end = note.chars().count();
            assert_eq!(result.states[0].selection.anchor, end - 1);
            assert_eq!(result.states[0].selection.head, end);
            check_state(&result.states[2], &format!("{note}|"), "光标在星号之后");
            assert!((result.view.scroll_y() - scroll).abs() < 0.5);
        }
    }
}

#[test]
fn typing_through_a_temporary_heading_keeps_the_same_viewport() {
    // 标题的字号变大时刚好越过下沿。后一键插到分隔空格前，标题又变回正文。
    for eol in ["\n", "\r\n"] {
        for left in [" ", "  ", "   ", "#", "##"] {
            let note = |row: &str| long_note(row).replace('\n', eol);
            let anchor = format!("{}{left}", "上文\n\n".repeat(32)).replace('\n', eol);
            let result = after_move(
                "在现有空格前短暂形成标题",
                &note(&format!("{left} ")),
                &anchor,
                &[Character("#", KeyCode::Digit3)],
                Character("a", KeyCode::KeyA),
            );
            check_state(
                &result.states[0],
                &note(&format!("{left}#| ")),
                "井号在分隔空格前",
            );
            check_state(
                &result.states[1],
                &note(&format!("{left}#a| ")),
                "原有空格应保留",
            );
        }
    }
}

#[test]
fn typing_through_a_setext_underline_keeps_the_same_viewport() {
    for eol in ["\n", "\r\n"] {
        for prefix in ["甲\n", "> 甲\n> ", "- 父\n  "] {
            let note = |tail: &str| long_note(&format!("{prefix}{tail}")).replace('\n', eol);
            for (mark, key) in [("=", KeyCode::Equal), ("-", KeyCode::Minus)] {
                let result = after_move(
                    "上一行短暂成为 Setext 标题",
                    &note(""),
                    &prefix.replace('\n', eol),
                    &[Character(mark, key)],
                    Character("a", KeyCode::KeyA),
                );
                check_state(&result.states[0], &note(&format!("{mark}|")), "下划线成形");
                check_state(
                    &result.states[1],
                    &note(&format!("{mark}a|")),
                    "原文只增加输入的字",
                );
            }
        }
    }
}

#[test]
fn typing_inside_the_last_task_marker_never_adds_a_row() {
    for eol in ["\n", "\r\n"] {
        let prefix = "滚动参照。上下移动后继续输入。\n\n"
            .repeat(25)
            .replace('\n', eol);
        let note = format!("{prefix}# 标题{eol}{eol}后文");
        let space = Character(" ", KeyCode::Space);
        let mut keys = vec![
            Key(ArrowDown),
            Key(Enter),
            Character("-", KeyCode::Minus),
            space,
            Character("[", KeyCode::BracketLeft),
        ];
        let before = run(&note, "标题", &keys, Schedule::Frame).view.scroll_y();
        assert!(before > 0.0);
        for tail in ["[ |]", "[  |]"] {
            keys.push(space);
            let replay = compare("在文末列表里填一格再多打一格", &note, "标题", &keys);
            check_state(
                replay.states.last().unwrap(),
                &format!("{note}{eol}{eol}- {tail}"),
                "括号里的空格不创建新行",
            );
            let after = replay.view.scroll_y();
            assert!((after - before).abs() < 0.5, "{tail}: {before} → {after}");
        }
    }
}
