//! 同一串真实按键在不同的解析与绘制时序下，原文和选区应逐步相同。
use super::*;
use winit::event::Ime;
use winit::keyboard::{ModifiersState, NamedKey};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Key(NamedKey),
    ExtendLeft,
    Undo,
    Redo,
    Type(&'static str),
    Paste(&'static str),
    Commit(&'static str),
}

use Action::*;

impl Action {
    pub(super) fn apply(self, app: &mut App) {
        match self {
            Key(key) => named_key(app, key),
            Undo => app.run(plinth_editor::Command::Undo),
            Redo => app.run(plinth_editor::Command::Redo),
            ExtendLeft => {
                app.pointer.modifiers = ModifiersState::SHIFT;
                named_key(app, NamedKey::ArrowLeft);
                app.pointer.modifiers = ModifiersState::empty();
            }
            Type(s) => app.insert_typed_text(s.into()),
            Paste(s) => app.paste_text(s.into()),
            Commit(s) => {
                let before = app.editor.active().unwrap().revision;
                app.on_ime(Ime::Preedit("pin".into(), Some((3, 3))));
                assert_eq!(
                    app.editor.active().unwrap().revision,
                    before,
                    "组字期间不能改写原文"
                );
                app.on_ime(Ime::Commit(s.into()));
            }
        }
    }
}

pub(super) fn generated(mut state: u64) -> impl Iterator<Item = Action> {
    std::iter::repeat_with(move || {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        match state >> 60 {
            0 => Key(NamedKey::ArrowLeft),
            1 => Key(NamedKey::ArrowRight),
            2 => Key(NamedKey::Backspace),
            3 => Key(NamedKey::Delete),
            4 => Key(NamedKey::Enter),
            5 => ExtendLeft,
            6 => Paste("**中**\n- e\u{301}"),
            7 => Commit("拼"),
            n => Type(["a", "中", "👩‍💻", " ", "*", "$", "（", "。"][n as usize - 8]),
        }
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Schedule {
    Frame,
    Burst,
    Background,
}

#[derive(Debug, PartialEq, Eq)]
struct State {
    text: ropey::Rope,
    selection: plinth_core::Selection,
}

fn run(source: &str, anchor: &str, actions: &[Action], schedule: Schedule) -> Vec<State> {
    let (mut app, dir) = live_doc("md-replay", source);
    put_caret(&mut app, anchor, true);
    app.start_live_editing();
    app.preview.markdown.background_only = schedule == Schedule::Background;
    let mut states = Vec::new();
    let mut record = |app: &App| {
        let doc = app.editor.active().unwrap();
        states.push(State {
            text: doc.text().rope().unwrap().clone(),
            selection: doc.selection,
        })
    };
    for action in actions {
        action.apply(&mut app);
        match schedule {
            Schedule::Frame => {
                app.wait_for_markdown();
                paint_once(&mut app);
            }
            Schedule::Burst => {}
            Schedule::Background => app.advance_markdown(),
        }
        record(&app);
    }
    settle(&mut app);
    record(&app);
    combination_matrix::assert_parsed_matches_full(&app);
    std::fs::remove_dir_all(dir).unwrap();
    states
}

/// 先尝试删大段，再逐渐缩小粒度。只有同一种偏差仍能复现时才保留删除。
fn shrink<T: Copy>(trace: &[T], mut fails: impl FnMut(&[T]) -> bool) -> Vec<T> {
    let mut kept = trace.to_vec();
    let mut width = kept.len().div_ceil(2);
    while width > 0 {
        let mut start = 0;
        while start < kept.len() {
            let mut candidate = kept.clone();
            candidate.drain(start..(start + width).min(kept.len()));
            if !candidate.is_empty() && fails(&candidate) {
                kept = candidate;
                start = 0;
            } else {
                start += width;
            }
        }
        width /= 2;
    }
    kept
}

#[test]
fn shrinks_a_500_step_repro_to_the_two_required_events() {
    let mut actions = vec![Type("a"); 500];
    actions[104] = Commit("中");
    actions[499] = Key(NamedKey::Delete);
    let reproduces =
        |ops: &[Action]| ops.contains(&Commit("中")) && ops.last() == Some(&Key(NamedKey::Delete));
    assert!(reproduces(&actions));
    let result = shrink(&actions, reproduces);
    assert_eq!(result, [Commit("中"), Key(NamedKey::Delete)]);
}

fn compare(name: &str, source: &str, anchor: &str, actions: &[Action]) {
    let reference = run(source, anchor, actions, Schedule::Frame);
    for schedule in [Schedule::Burst, Schedule::Background] {
        let observed = run(source, anchor, actions, schedule);
        let diff = |a: &[State], b: &[State]| a.iter().zip(b).position(|(x, y)| x != y);
        if let Some(index) = diff(&reference, &observed) {
            let signature = |i: usize, ops: &[Action], a: &[State], b: &[State]| {
                (ops.get(i).copied(), a[i].text != b[i].text)
            };
            let cause = signature(index, actions, &reference, &observed);
            eprintln!("{name} {schedule:?} step={} cause={cause:?}", index + 1);
            let minimal = shrink(&actions[..(index + 1).min(actions.len())], |ops| {
                let a = run(source, anchor, ops, Schedule::Frame);
                let b = run(source, anchor, ops, schedule);
                diff(&a, &b).is_some_and(|i| signature(i, ops, &a, &b) == cause)
            });
            let a = run(source, anchor, &minimal, Schedule::Frame);
            let b = run(source, anchor, &minimal, schedule);
            let at = diff(&a, &b).expect("缩减结果必须仍可复现");
            panic!(
                "{name} {schedule:?} step={} ops={minimal:?} reduced_step={}\nexpected={:?}\nactual={:?}",
                index + 1,
                at + 1,
                a[at],
                b[at]
            );
        }
    }
}

#[test]
fn paragraph_breaks_undo_and_redo_one_keystroke_at_a_time() {
    let enter = Key(NamedKey::Enter);
    let backspace = Key(NamedKey::Backspace);
    let actions = [
        enter, enter, backspace, backspace, Undo, Undo, Undo, Undo, Redo, Redo, Redo, Redo,
    ];
    for eol in ["\n", "\r\n"] {
        // 保留末尾换行，让编辑器识别原文件的换行格式。
        let source = format!("甲 乙{eol}");
        for schedule in [Schedule::Frame, Schedule::Burst, Schedule::Background] {
            let states = run(&source, "甲 ", &actions, schedule);
            let breaks = [2, 3, 2, 0, 2, 3, 2, 0, 2, 3, 2, 0, 0];
            assert_eq!(states.len(), breaks.len());
            for (state, count) in states.iter().zip(breaks) {
                let prefix = format!("甲 {}", eol.repeat(count));
                assert_eq!(state.text, format!("{prefix}乙{eol}"));
                assert_eq!(
                    state.selection,
                    plinth_core::Selection::point(prefix.chars().count())
                );
            }
        }
    }
}

#[test]
fn undo_restores_the_caret_on_the_original_side_of_a_structural_deletion() {
    for eol in ["\n", "\r\n"] {
        for boundary in [eol.repeat(2), "![图](missing.png)".to_owned()] {
            let source = format!("甲{boundary}乙{eol}");
            for (key, anchor) in [
                (NamedKey::Delete, "甲".to_owned()),
                (NamedKey::Backspace, format!("甲{boundary}")),
            ] {
                let states = run(&source, &anchor, &[Key(key), Undo, Redo], Schedule::Burst);
                assert_eq!(states[0].text, format!("甲乙{eol}"));
                assert_eq!(states[0].selection, plinth_core::Selection::point(1));
                assert_eq!(states[1].text, source);
                assert_eq!(
                    states[1].selection,
                    plinth_core::Selection::point(anchor.chars().count())
                );
                assert_eq!(states[2], states[0]);
            }
        }
    }
}

#[test]
fn removing_an_ordered_marker_keeps_the_caret_before_the_renumbered_items() {
    for eol in ["\n", "\r\n"] {
        let source = format!("1. 甲{eol}2. {eol}3. 乙{eol}");
        let anchor = format!("1. 甲{eol}2. ");
        let states = run(
            &source,
            &anchor,
            &[Key(NamedKey::Backspace), Undo, Redo],
            Schedule::Frame,
        );
        assert_eq!(states[1].text, source);
        assert_eq!(
            states[1].selection,
            plinth_core::Selection::point(anchor.chars().count())
        );
        assert_eq!(states[0], states[2]);
        assert_eq!(states[0].text, format!("1. 甲{eol}{eol}2. 乙{eol}"));
        assert_eq!(
            states[0].selection,
            plinth_core::Selection::point(anchor.chars().count() - 3)
        );
    }
}

#[test]
fn image_boundary() {
    for key in [NamedKey::ArrowRight, NamedKey::Delete] {
        compare(
            "image",
            "段落 ![图](missing.png) 结尾",
            "段落 ",
            &[Type("a"), Commit("输入"), Key(key), Type("x")],
        );
    }
}

#[test]
fn table_step() {
    compare(
        "table",
        "| 甲 | 乙 |\n| --- | --- |\n| 左 | 右 |\n\n结尾",
        "左",
        &[
            Commit("中"),
            Key(NamedKey::Tab),
            Type("a"),
            Key(NamedKey::Enter),
            Type("b"),
        ],
    );
}

#[test]
fn list_split() {
    compare(
        "list",
        "前言\r\n\r\n- 甲\r\n- 乙\r\n\r\n结尾",
        "甲",
        &[
            Commit("拼"),
            Key(NamedKey::Enter),
            Type("a"),
            Key(NamedKey::Tab),
            Key(NamedKey::Backspace),
            Type("b"),
        ],
    );
}

#[test]
fn line_edge() {
    compare(
        "edge",
        "首行\n\n段落内容\n\n尾段",
        "段",
        &[Commit("输入"), Key(NamedKey::End), Type("x")],
    );
}

#[test]
fn paragraph_down() {
    compare(
        "vertical",
        "首行\n\n中文段落\n\n下一段文字末尾",
        "中",
        &[Commit("输入"), Key(NamedKey::ArrowDown), Type("x")],
    );
}

#[test]
fn mixed_keys() {
    for seed in [0xd119_1357_u64, 0x7025_abcd, 0x594b_2468] {
        compare(
            &format!("seed={seed:#x}"),
            "开头\r\n\r\n起点**粗体**👩‍💻尾\r\n\r\n结尾",
            "起点",
            &generated(seed).take(192).collect::<Vec<_>>(),
        );
    }
}

#[test]
fn after_a_closed_fence() {
    compare(
        "after fence",
        "~~~md\n示例\n~~~\n\n段落 ![图](missing.png) 尾",
        "段落 ",
        &[
            Commit("中"),
            Key(NamedKey::ArrowRight),
            Key(NamedKey::Backspace),
            Undo,
            Redo,
        ],
    );
}

#[test]
fn code_sample_is_not_an_image() {
    compare(
        "code",
        "~~~md\n段落 ![图](missing.png) 尾\n~~~",
        "段落 ",
        &[
            Commit("拼"),
            Key(NamedKey::ArrowRight),
            Key(NamedKey::Backspace),
            Type("x"),
        ],
    );
}

#[test]
fn crossing_wrapped_lines() {
    let source = format!("首行\n\n{}起点{}\n\n末行", "中".repeat(36), "测".repeat(98));
    compare(
        "wrap",
        &source,
        "起点",
        &[
            Commit("输入"),
            Key(NamedKey::ArrowDown),
            Type("a"),
            Key(NamedKey::ArrowUp),
            Key(NamedKey::Home),
        ],
    );
}

#[test]
fn shift_left_over_inserted_separator() {
    compare(
        "CRLF",
        "前言\r\n\r\n起点**后文**",
        "起点",
        &[Key(NamedKey::Enter), ExtendLeft, Type("中"), Undo, Redo],
    );
}

#[test]
fn deleting_across_a_paragraph_separator() {
    for newline in ["\n", "\r\n"] {
        let source = format!("开头{newline}{newline}正文{newline}{newline}尾段");
        compare(
            "forward",
            &source,
            "正文",
            &[Commit("中"), Key(NamedKey::Delete), Undo, Redo],
        );
        compare(
            "backward",
            &source,
            "正文",
            &[
                Commit("中"),
                Key(NamedKey::ArrowRight),
                Key(NamedKey::Backspace),
                Undo,
                Redo,
            ],
        );
    }
}

#[test]
fn delete_stops_at_a_table_and_backspace_stops_at_code() {
    compare(
        "table below",
        "起点\n\n| 甲 | 乙 |\n| --- | --- |\n| 一 | 二 |\n",
        "起点",
        &[Commit("中"), Key(NamedKey::Delete), Type("x")],
    );
    compare(
        "fence above",
        "~~~md\n正文\n~~~\n\n起点",
        "~~~\n\n",
        &[
            Commit("中"),
            Key(NamedKey::ArrowLeft),
            Key(NamedKey::Backspace),
            Type("x"),
        ],
    );
}

#[test]
fn unwrapping_a_fence_keeps_literal_content_and_restores_the_caret() {
    for eol in ["\n", "\r\n"] {
        for content in ["(", "[", "\"", "  x\n    y"] {
            let content = content.replace('\n', eol);
            let source = format!("~~~{eol}{content}{eol}~~~");
            let states = run(
                &source,
                "~~~",
                &[Key(NamedKey::Backspace), Undo, Redo],
                Schedule::Frame,
            );
            assert_eq!(states[0].text, content.as_str());
            assert_eq!(states[0].selection, plinth_core::Selection::point(0));
            assert_eq!(states[1].text, source.as_str());
            assert_eq!(states[1].selection, plinth_core::Selection::point(3));
            assert_eq!(states[2], states[0]);
        }
    }
}

#[test]
fn selection_inside_a_newly_exposed_list_marker() {
    compare(
        "marker",
        "开头\r\n\r\n起点**粗体**👩‍💻尾\r\n\r\n结尾",
        "起点",
        &[
            Commit("拼"),
            Paste("**中**\n- e\u{301}"),
            Type(" "),
            Key(NamedKey::ArrowLeft),
            Key(NamedKey::Backspace),
            ExtendLeft,
        ],
    );
}
