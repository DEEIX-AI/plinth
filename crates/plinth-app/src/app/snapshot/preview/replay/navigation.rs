//! 导航不能依赖下一帧。每条回放另外核对手写的原文和光标位置。
use super::*;
use winit::keyboard::{
    KeyCode,
    NamedKey::{ArrowDown, ArrowLeft, ArrowUp, Backspace, Enter},
};

fn with_endings(mut check: impl FnMut(&str)) {
    for eol in ["\n", "\r\n"] {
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
            let state = run(&note, "--", keys, Schedule::Frame);
            check_state(
                state.states.last().unwrap(),
                &expected.replace('\n', eol),
                "空行之间",
            );
        }
    });
}

#[test]
fn indented_hash_in_a_child_item_survives_a_hard_break() {
    with_endings(|eol| {
        let note = "- 父\n  - 子\n\n    续段\n- 末".replace('\n', eol);
        let state = run(
            &note,
            "子",
            &[
                Character("#", KeyCode::Digit3),
                Key(ArrowLeft),
                HardBreak,
                Character(" ", KeyCode::Space),
            ],
            Schedule::Frame,
        );
        check_state(
            state.states.last().unwrap(),
            &"- 父\n  - 子  \n     |#\n\n    续段\n- 末".replace('\n', eol),
            "列表内井号",
        );
    });
}

#[test]
fn navigating_across_two_empty_quote_lines_keeps_the_following_list() {
    with_endings(|eol| {
        let note = "> - [ ]\n> - 下一项".replace('\n', eol);
        let state = run(
            &note,
            "- [ ]",
            &[
                Key(Enter),
                Character("]", KeyCode::BracketRight),
                Key(Backspace),
                Key(ArrowDown),
            ],
            Schedule::Frame,
        );
        check_state(
            state.states.last().unwrap(),
            &"> \n>|\n> - 下一项".replace('\n', eol),
            "引用空行",
        );
    });
}
