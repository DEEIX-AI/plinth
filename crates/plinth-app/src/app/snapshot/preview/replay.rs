//! 同一串真实按键在不同的解析与绘制时序下，原文、选区和主动段首逐步一致，追平后再比较排版。
use super::*;
use crate::app::preview::markdown::test_evidence::EditEvidence;
use winit::event::Ime;
use winit::keyboard::{ModifiersState, NamedKey};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Key(NamedKey),
    ExtendLeft,
    HardBreak,
    Outdent,
    Undo,
    Redo,
    // KeyPress 先走 Markdown 按键规则。Type 仅用于已经交给文本输入层的内容。
    Character(&'static str, winit::keyboard::KeyCode),
    Type(&'static str),
    Paste(&'static str),
    Clipboard(&'static str),
    Commit(&'static str),
}

use Action::*;

impl Action {
    pub(super) fn apply(self, app: &mut App) {
        match self {
            Key(key) => named_key(app, key),
            Undo => app.run(plinth_editor::Command::Undo),
            Redo => app.run(plinth_editor::Command::Redo),
            Outdent => {
                app.pointer.modifiers = ModifiersState::SHIFT;
                named_key(app, NamedKey::Tab);
                app.pointer.modifiers = ModifiersState::empty();
            }
            HardBreak => {
                app.pointer.modifiers = ModifiersState::SHIFT;
                named_key(app, NamedKey::Enter);
                app.pointer.modifiers = ModifiersState::empty();
            }
            ExtendLeft => {
                app.pointer.modifiers = ModifiersState::SHIFT;
                named_key(app, NamedKey::ArrowLeft);
                app.pointer.modifiers = ModifiersState::empty();
            }
            Character(text, code) => super::interleaving::character_key(app, text, code, false),
            Type(s) => app.insert_typed_text(s.into()),
            Clipboard(s) => {
                app.clipboard.copied = Some(s.into());
                app.paste();
            }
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
    PendingFrame,
    Interrupted,
}

impl Schedule {
    fn delayed(self) -> bool {
        matches!(
            self,
            Self::Background | Self::PendingFrame | Self::Interrupted
        )
    }

    // 只调整真实输入之间的工作，不设置光标或解析结果。停顿按键数
    // 决定，避免在测试中 sleep 或依赖本机处理后台消息的快慢。
    fn refresh(self, app: &mut App, step: usize) {
        match self {
            Self::Frame => {
                app.wait_for_markdown();
                paint_once(app);
            }
            Self::Burst => {}
            Self::Background => app.advance_markdown(),
            Self::PendingFrame => {
                app.advance_markdown();
                paint_once(app);
            }
            Self::Interrupted => match step % 4 {
                0 => Self::PendingFrame.refresh(app, step),
                1 => (),
                2 => app.advance_markdown(),
                _ => {
                    app.wait_for_markdown();
                    paint_once(app);
                    paint_once(app);
                }
            },
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct State {
    text: ropey::Rope,
    selection: plinth_core::Selection,
    paragraph_starts: Vec<usize>,
}

fn check_state(state: &State, expected: &str, name: &str) {
    let (left, right) = expected.split_once('|').unwrap();
    assert_eq!(state.text.to_string(), format!("{left}{right}"), "{name}");
    assert_eq!(
        state.selection,
        plinth_core::Selection::point(left.chars().count()),
        "{name}"
    );
}

fn click_at(app: &mut App, byte: usize) {
    let layout = app.preview.markdown.session.layout.as_ref().unwrap();
    let (x, y, h) = layout.caret_point(byte).unwrap();
    let point = (
        layout.left() + x + 0.5,
        app.preview.markdown.area.y - app.preview.markdown.scroll() + y + h / 2.,
    );
    click(app, point);
    settle(app);
}

struct Replay {
    states: Vec<State>,
    // 撤销可恢复选区和文字，修订号仍会增长。只有在对比不同调度下
    // 的同一步时才要求历史位置和当前可用操作也逐项相同。
    evidence: Vec<EditEvidence>,
    view: settlement::Observation,
}

impl Replay {
    fn assert_layout(&self, other: &Self, name: &str, schedule: Schedule) {
        self.view
            .assert_same_view(&other.view, format_args!("{name} {schedule:?}"));
    }
}

// 只在回放结束后重建，避免清空中途的缓存，让真实的连续编辑走完增量路径。
// 不重开文件，保留同一选区、会话段首、视口和输入法状态。
fn assert_fresh_layout(
    app: &mut App,
    state: &State,
    initial_revision: u64,
    view: &settlement::Observation,
) {
    // 从实际提交日志独立重建最后一次单处替换的终点。不能读待验树的
    // 临时标记，也不能用导航后的光标替代当时的输入位置。
    let doc = app.editor.active().unwrap();
    let last = doc
        .revision
        .checked_sub(1)
        .filter(|&revision| revision >= initial_revision)
        .and_then(|v| doc.byte_changes_since(v));
    let parsed = match last.as_deref() {
        Some(&[(start, _, added)]) => {
            assert_parsed_for_editing(app, plinth_richtext::ByteOffset(start + added))
        }
        _ => assert_parsed_matches_full(app),
    };
    let evidence = app.edit_evidence();
    let md = &mut app.preview.markdown;
    let warm = md.session.unmount_view().unwrap();
    md.memo = Default::default();
    md.session.parsed = Some(std::sync::Arc::new(parsed));
    let rebuilt = assert_live_settled(app);
    view.assert_same_view(&rebuilt, "重新排版");
    let fresh = app.preview.markdown.session.layout.as_ref().unwrap();
    let doc = app.editor.active().unwrap();
    assert_eq!(
        app.edit_evidence(),
        evidence,
        "重建布局不能改变下一步可用的操作"
    );
    assert_eq!(doc.selection, state.selection);
    assert_eq!(doc.paragraph_starts(), state.paragraph_starts);
    assert_eq!(doc.text().rope().unwrap(), &state.text);
    assert!(!warm.pending() && !fresh.pending());
    assert_eq!(warm.full_text(), fresh.full_text());
    assert_eq!(warm.block_count(), fresh.block_count());
    assert!((warm.height() - fresh.height()).abs() < 0.5);
    for (i, top, block) in warm.iter_blocks() {
        assert_eq!(warm.block_range(i), fresh.block_range(i), "块 {i} 原文范围");
        assert_eq!(warm.block_start(i), fresh.block_start(i), "块 {i} 可见起点");
        assert!((top - fresh.tops()[i]).abs() < 0.5, "块 {i} 顶部");
        assert!(
            (block.height - fresh.block_at(i).unwrap().height).abs() < 0.5,
            "块 {i} 高度"
        );
    }
    let point = |a: Option<(f32, f32, f32)>, b: Option<(f32, f32, f32)>, at| match (a, b) {
        (Some((x, y, h)), Some((u, v, k)))
            if (x - u).abs() < 0.5 && (y - v).abs() < 0.5 && (h - k).abs() < 0.5 => {}
        (None, None) => (),
        _ => panic!(
            "原文位置 {at} 增量 {a:?} 全量 {b:?}，空行 {:?} vs {:?}，段首 {:?}，原文 {:?}",
            warm.blank_point(at),
            fresh.blank_point(at),
            state.paragraph_starts,
            state.text
        ),
    };
    // 遍历合法字符边界，包括被折叠的标记、空行和文末。
    for c in 0..=state.text.len_chars() {
        let at = state.text.char_to_byte(c);
        point(warm.blank_point(at), fresh.blank_point(at), at);
        for upstream in [false, true] {
            point(
                warm.caret_point_with_affinity(at, upstream),
                fresh.caret_point_with_affinity(at, upstream),
                at,
            );
        }
    }
}

fn run(source: &str, anchor: &str, actions: &[Action], schedule: Schedule) -> Replay {
    let (mut app, dir) = live_editing_doc("md-replay", source, anchor, |app| {
        app.config.ui_animations = Some(false);
    });
    app.preview.markdown.background_only = schedule.delayed();
    let initial_revision = app.editor.active().unwrap().revision;
    let mut states = Vec::new();
    let mut evidence = Vec::new();
    let mut record = |app: &App| {
        let doc = app.editor.active().unwrap();
        states.push(State {
            text: doc.text().rope().unwrap().clone(),
            selection: doc.selection,
            paragraph_starts: doc.paragraph_starts().to_vec(),
        });
        evidence.push(app.edit_evidence());
    };
    for (step, action) in actions.iter().enumerate() {
        action.apply(&mut app);
        let point = app.markdown_point();
        let evidence = app.edit_evidence();
        schedule.refresh(&mut app, step);
        assert_eq!(
            app.markdown_point(),
            point,
            "{schedule:?} {action:?} 后续刷新改变选区或历史"
        );
        assert_eq!(
            app.edit_evidence(),
            evidence,
            "{schedule:?} {action:?} 后续刷新改变编辑经历"
        );
        record(&app);
    }
    // 保留按实际节奏执行后、清空缓存重排前的测量。
    let view = assert_live_settled(&mut app);
    record(&app);
    assert_fresh_layout(&mut app, states.last().unwrap(), initial_revision, &view);
    std::fs::remove_dir_all(dir).unwrap();
    Replay {
        states,
        evidence,
        view,
    }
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

fn compare(name: &str, source: &str, anchor: &str, actions: &[Action]) -> Replay {
    let reference = run(source, anchor, actions, Schedule::Frame);
    for schedule in [
        Schedule::Burst,
        Schedule::Background,
        Schedule::PendingFrame,
        Schedule::Interrupted,
    ] {
        let observed = run(source, anchor, actions, schedule);
        let diff = |a: &Replay, b: &Replay| {
            assert_eq!(a.states.len(), b.states.len());
            (0..a.states.len())
                .find(|&i| a.states[i] != b.states[i] || a.evidence[i] != b.evidence[i])
        };
        if let Some(index) = diff(&reference, &observed) {
            let signature = |i: usize, ops: &[Action], a: &Replay, b: &Replay| {
                (
                    ops.get(i).copied(),
                    a.states[i].text != b.states[i].text,
                    a.states[i].selection != b.states[i].selection,
                    a.states[i].paragraph_starts != b.states[i].paragraph_starts,
                    a.evidence[i] != b.evidence[i],
                )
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
                "{name} {schedule:?} step={} ops={minimal:?} reduced_step={}\nexpected={:?}\nactual={:?}\nexpected_input={:?}\nactual_input={:?}",
                index + 1,
                at + 1,
                a.states[at],
                b.states[at],
                a.evidence[at],
                b.evidence[at]
            );
        }
        reference.assert_layout(&observed, name, schedule);
    }
    reference
}

#[test]
fn continuations_and_retraction_survive_burst_input_and_late_parsing() {
    for source in [
        "- 甲\n- 乙",
        "甲\r\n\r\n乙",
        "> 甲\n> 乙",
        "- [ ] 甲\n- [ ] 乙",
    ] {
        let actions = [
            HardBreak,
            HardBreak,
            Commit("字"),
            Key(NamedKey::Backspace),
            Undo,
            Redo,
        ];
        let empty = compare("续行", source, "甲", &actions[..2]);
        let typed = compare("填字", source, "甲", &actions[..3]);
        let restored = compare("删空", source, "甲", &actions);
        for result in [typed, restored] {
            assert!(
                (result.view.ime_y().unwrap() - empty.view.ime_y().unwrap()).abs() < 0.5,
                "{source:?}"
            );
        }
    }
    compare(
        "收回标题后的空段",
        "甲\n===\n\n乙",
        "甲",
        &[
            Key(NamedKey::Enter),
            Key(NamedKey::Backspace),
            Type("字"),
            Undo,
            Redo,
        ],
    );
}

#[test]
fn exiting_a_list_and_typing_keep_the_reserved_row_across_schedules() {
    let enter = Key(NamedKey::Enter);
    let actions = [
        enter,
        enter,
        Commit("字"),
        Key(NamedKey::Backspace),
        Undo,
        Redo,
    ];
    for eol in ["\n", "\r\n"] {
        let head = format!("- 甲{eol}- 乙{eol}- 丙");
        let source = format!("{head}{eol}{eol}正文");
        let start = head.len() + 2 * eol.len();
        // 分别回放前缀，给每个检查点保留完整的连按时序。
        let item = compare("续项", &source, &head, &actions[..1]);
        let y = item.view.ime_y().unwrap();
        let top = item.view.tops().last().unwrap();
        for end in 2..=actions.len() {
            let trace = compare("退出列表", &source, &head, &actions[..end]);
            let state = &trace.states[end - 1];
            let word = if matches!(end, 3 | 5) { "字" } else { "" };
            assert_eq!(state.text, format!("{head}{eol}{eol}{word}{eol}{eol}正文"));
            assert_eq!(state.paragraph_starts, [start]);
            let caret = trace.view.ime_y().unwrap();
            let next = trace.view.tops().last().unwrap();
            assert!((caret - y).abs() < 0.5, "step={end} caret={y} -> {caret}");
            assert!((next - top).abs() < 0.5, "step={end} top={top} -> {next}");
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
            let states = run(&source, "甲 ", &actions, schedule).states;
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
                let states = run(&source, &anchor, &[Key(key), Undo, Redo], Schedule::Burst).states;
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
fn backspace_on_the_first_child_opens_the_parent_paragraph() {
    let enter = Key(NamedKey::Enter);
    let actions = [
        enter,
        Key(NamedKey::Tab),
        Key(NamedKey::Backspace),
        Undo,
        Redo,
        Commit("说明"),
        enter,
        enter,
    ];
    for eol in ["\n", "\r\n"] {
        let source = format!("- 计划{eol}- 后续");
        let paragraph = format!("- 计划{eol}{eol}  ");
        for schedule in [Schedule::Frame, Schedule::Burst, Schedule::Background] {
            let states = run(&source, "计划", &actions, schedule).states;
            assert_eq!(states[1].text, format!("- 计划{eol}{eol}  - {eol}- 后续"));
            assert_eq!(states[2].text, format!("{paragraph}{eol}- 后续"));
            assert_eq!(
                states[2].selection,
                plinth_core::Selection::point(paragraph.chars().count())
            );
            assert_eq!(states[3], states[1]);
            assert_eq!(states[4], states[2]);
            assert_eq!(
                states[6].text,
                format!("{paragraph}说明{eol}{eol}  {eol}- 后续")
            );
            assert_eq!(
                states[7].text,
                format!("{paragraph}说明{eol}{eol}- {eol}- 后续")
            );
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
        )
        .states;
        assert_eq!(states[1].text, source);
        assert_eq!(
            states[1].selection,
            plinth_core::Selection::point(anchor.chars().count())
        );
        assert_eq!(states[0], states[2]);
        assert_eq!(states[0].text, format!("1. 甲{eol}{eol}   {eol}2. 乙{eol}"));
        assert_eq!(
            states[0].selection,
            plinth_core::Selection::point(format!("1. 甲{eol}{eol}   ").chars().count())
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
    use plinth_core::Selection;

    for eol in ["\n", "\r\n"] {
        let table = format!("| 甲 | 乙 |{eol}| --- | --- |{eol}| 一 | 二 |{eol}");
        let source = format!("起点{eol}{eol}{table}");
        let typed = format!("起点中{eol}{eol}{table}");
        let first = typed.split_once('甲').unwrap().0.chars().count();
        let result = compare(
            "table below",
            &source,
            "起点",
            &[Commit("中"), Key(NamedKey::Delete), Type("x"), Undo, Redo],
        );
        let states = &result.states;
        assert_eq!(states[0].selection, Selection::point(3));
        // The first Delete only enters the cell. It does not remove a pipe, a
        // separator, or the first glyph. Undoing the next write leaves us there.
        for i in [0, 1, 3] {
            assert_eq!(states[i].text, typed.as_str());
        }
        for i in [1, 3] {
            assert_eq!(states[i].selection, Selection::point(first));
        }
        for i in [2, 4] {
            assert_eq!(states[i].text, typed.replace('甲', "x甲").as_str());
            assert_eq!(states[i].selection, Selection::point(first + 1));
        }
        let prefix = format!("~~~md{eol}正文");
        let suffix = format!("{eol}~~~{eol}{eol}");
        let source = format!("{prefix}{suffix}起点");
        let result = compare(
            "fence above",
            &source,
            &format!("~~~{eol}{eol}"),
            &[
                Commit("中"),
                Key(NamedKey::ArrowLeft),
                Key(NamedKey::Backspace),
                Type("x"),
                Undo,
                Redo,
            ],
        );
        for (state, expected) in result.states.iter().zip([
            format!("{prefix}{suffix}中|起点"),
            format!("{prefix}{suffix}|中起点"),
            format!("{prefix}|{suffix}中起点"),
            format!("{prefix}x|{suffix}中起点"),
            format!("{prefix}|{suffix}中起点"),
            format!("{prefix}x|{suffix}中起点"),
        ]) {
            check_state(
                state,
                &expected,
                "first Backspace moves to the code, never into the fence",
            );
        }
    }
}

#[test]
fn editing_next_to_an_image_deletes_one_object_and_undo_restores_the_original_edge() {
    let image = "![图](missing.png)";
    for eol in ["\n", "\r\n"] {
        let left = format!("开头{eol}{eol}段落 ");
        let right = format!(" 结尾{eol}{eol}后文");
        let source = format!("{left}{image}{right}");
        for (anchor, key, edge) in [
            ("段落 ", NamedKey::Delete, format!("|{image}")),
            ("(missing.png)", NamedKey::Backspace, format!("{image}|")),
        ] {
            let result = compare(
                "image edge",
                &source,
                anchor,
                &[Key(key), Type("x"), Undo, Undo, Redo, Redo],
            );
            let deleted = format!("{left}|{right}");
            let typed = format!("{left}x|{right}");
            let restored = format!("{left}{edge}{right}");
            for (state, expected) in result
                .states
                .iter()
                .zip([&deleted, &typed, &deleted, &restored, &deleted, &typed])
            {
                check_state(state, expected, "image edge");
            }
        }
    }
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
            )
            .states;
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

#[test]
fn list_middle_ime_and_history_agree_across_schedules() {
    let enter = Key(NamedKey::Enter);
    let erase = Key(NamedKey::Backspace);
    for eol in ["\n", "\r\n"] {
        let source = "- 甲\n- 乙\n- ".replace('\n', eol);
        for actions in [
            [enter, enter, Commit("拼"), erase, Undo, Redo],
            [enter, enter, enter, erase, Undo, Redo],
            [enter, erase, Undo, Redo, erase, Undo],
        ] {
            compare("list-middle-ime", &source, "甲", &actions);
        }
    }
}

#[test]
fn multibyte_edits_preserve_geometry_in_prose_and_structured_blocks() {
    for eol in ["\n", "\r\n"] {
        for body in [
            "正文 **混排** 定位和后文",
            "1. 上层\n   1. 定位\n   2. 末项\n2. 下层",
            "| 甲 | 乙 |\n| --- | --- |\n| 定位 | 文 |",
            "```shell\napt 定位\n```",
            "> 引用\n> 定位",
        ] {
            let text = format!("# 标题\n\n{body}\n\n下段").replace('\n', eol);
            compare(
                body,
                &text,
                "定位",
                &[
                    Type(" "),
                    Commit("字"),
                    Type("👩‍💻"),
                    Type("e\u{301}"),
                    Undo,
                    Redo,
                ],
            );
        }
        let text = "# 标题🚀\n- 列表".replace('\n', eol);
        let trace = compare(
            "标题后收回空段",
            &text,
            "🚀",
            &[Key(NamedKey::Enter), Key(NamedKey::Backspace), Undo, Redo],
        );
        assert_eq!(trace.states.last().unwrap().text, text);
    }
}

fn list_caret(app: &mut App) -> (f32, f32) {
    settle(app);
    let rect = app.ime.cursor.expect("当前输入位置");
    (rect.x, rect.y)
}

#[test]
fn replacing_a_selected_list_space_keeps_the_marker_across_schedules() {
    for eol in ["\n", "\r\n"] {
        for marker in ["- ", "1. ", "- [ ] ", "> - "] {
            let source = format!("{marker}{eol}{eol}结尾");
            let actions = [Type(" "), ExtendLeft, Commit("拼"), Undo, Redo];
            let replay = compare("替换空格", &source, marker, &actions);
            let states = &replay.states;
            assert_eq!(states[1].selection.range(), marker.len()..marker.len() + 1);
            assert_eq!(states[2].text, format!("{marker}拼{eol}{eol}结尾"));
            assert_eq!(states[3].text, states[1].text);
            assert_eq!(states[4], states[2]);
        }
    }
}

#[test]
fn spaces_after_a_list_marker_advance_before_the_first_character() {
    for prefix in [
        "1. ",
        "- ",
        "- [ ] ",
        "1. 外层\n\n   - ",
        "# 1\n\n- sa \n- ",
        "> - ",
    ] {
        let initial = if prefix == "1. " { "" } else { prefix };
        let (mut app, dir) = live_editing_doc("md-list-typed-spaces", initial, initial, |app| {
            app.window.focused = true;
            app.config.ui_animations = Some(false);
        });
        if initial.is_empty() {
            for key in ["1", ".", " "] {
                Type(key).apply(&mut app);
                settle(&mut app);
            }
        }
        let mut stops = vec![list_caret(&mut app)];
        let height = app.ime.cursor.unwrap().h;
        for n in 1..=9 {
            Type(" ").apply(&mut app);
            paint_once(&mut app);
            let first = app.ime.cursor.unwrap();
            let pos = list_caret(&mut app);
            assert!(
                (first.x - pos.0).abs() < 0.5 && (first.y - pos.1).abs() < 0.5,
                "{prefix:?} 第 {n} 个空格首帧 {first:?} -> {pos:?}"
            );
            let previous = *stops.last().unwrap();
            assert_eq!(doc_text(&app), format!("{prefix}{}", " ".repeat(n)));
            assert!(
                pos.0 > previous.0 && (pos.1 - previous.1).abs() < 0.5,
                "{prefix:?} 第 {n} 个空格 {previous:?} -> {pos:?}"
            );
            stops.push(pos);
            if matches!(n, 1 | 3 | 4 | 9) {
                let original = doc_text(&app);
                let at = original.len();
                app.on_ime(Ime::Preedit("ni".into(), Some((2, 2))));
                paint_once(&mut app);
                assert_eq!(doc_text(&app), original);
                app.on_ime(Ime::Preedit(String::new(), None));
                assert_eq!(list_caret(&mut app), pos);
                Commit("你").apply(&mut app);
                paint_once(&mut app);
                let first = app.ime.cursor.unwrap();
                let end = list_caret(&mut app);
                assert!(
                    (first.x - end.0).abs() < 0.5 && (first.y - end.1).abs() < 0.5,
                    "{original:?} 填字首帧 {first:?} -> {end:?}"
                );
                assert_eq!(doc_text(&app), format!("{original}你"));
                assert_eq!(app.ime.cursor.unwrap().h, height);
                assert!(end.0 > pos.0 && (end.1 - pos.1).abs() < 0.5);
                let layout = app.preview.markdown.session.layout.as_ref().unwrap();
                let left = layout.caret_point(at).unwrap();
                let base = layout.caret_point(prefix.len()).unwrap();
                assert!((left.0 - base.0 - (pos.0 - stops[0].0)).abs() < 0.5);
                if n == 9 {
                    app.set_preview_mode(PreviewMode::Source);
                    paint_once(&mut app);
                    app.set_preview_mode(PreviewMode::Preview);
                    app.start_live_editing();
                    assert_eq!(list_caret(&mut app), end);
                    assert_eq!(doc_text(&app), format!("{original}你"));
                }
                Key(NamedKey::Backspace).apply(&mut app);
                assert_eq!(list_caret(&mut app), pos);
            }
        }
        for n in (0..9).rev() {
            Key(NamedKey::Backspace).apply(&mut app);
            assert_eq!(list_caret(&mut app), stops[n]);
            assert_eq!(doc_text(&app), format!("{prefix}{}", " ".repeat(n)));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn backspace_keeps_an_empty_paragraph_in_the_list_text_column() {
    for (source, suffix, tab) in [
        ("# 1\n\n- sa ", "\n\n  ", false),
        ("1. 你好", "\n\n   ", false),
        ("- 甲", "\n\n  ", true),
        ("1. 甲\n   - 乙", "\n\n     ", false),
        ("> 1. 甲", "\n>\n>    ", false),
        ("> - 甲", "\n>\n>   ", true),
        ("> 外层\r\n>\r\n> 1. 甲", "\r\n>\r\n>    ", false),
        ("> 1. 甲\n>    - 乙", "\n>\n>      ", false),
    ] {
        let (mut app, dir) = live_editing_doc("md-list-paragraph-x", source, source, |app| {
            app.window.focused = true;
            app.config.ui_animations = Some(false);
        });
        Key(NamedKey::Enter).apply(&mut app);
        let item = list_caret(&mut app);
        if tab {
            Key(NamedKey::Tab).apply(&mut app);
            settle(&mut app);
        }
        Key(NamedKey::Backspace).apply(&mut app);
        paint_once(&mut app);
        let first = app.ime.cursor.unwrap();
        let body = list_caret(&mut app);
        assert!(
            (first.x - body.0).abs() < 0.5 && (first.y - body.1).abs() < 0.5,
            "{source:?} 退格首帧 {first:?} -> {body:?}"
        );
        let text = format!("{source}{suffix}");
        assert_eq!(doc_text(&app), text);
        assert!(
            (body.0 - item.0).abs() < 0.5,
            "{source:?} {item:?} -> {body:?}"
        );
        let layout = app.preview.markdown.session.layout.as_ref().unwrap();
        let (x, y, h) = layout.caret_point(text.len()).unwrap();
        assert_eq!(
            layout.source_at(0., 0., x + layout.left(), y + h / 2.),
            Some(text.len()),
            "{text:?}"
        );
        Commit("你").apply(&mut app);
        settle(&mut app);
        let layout = app.preview.markdown.session.layout.as_ref().unwrap();
        assert!((layout.caret_point(text.len()).unwrap().0 - x).abs() < 0.5);
        Key(NamedKey::Backspace).apply(&mut app);
        assert_eq!(list_caret(&mut app), body);
        Type(" ").apply(&mut app);
        let extra = list_caret(&mut app);
        assert!(extra.0 > body.0);
        Commit("字").apply(&mut app);
        settle(&mut app);
        let layout = app.preview.markdown.session.layout.as_ref().unwrap();
        let left = layout.caret_point(text.len() + 1).unwrap().0;
        assert!(
            (left - x - (extra.0 - body.0)).abs() < 0.5,
            "{source:?} 空行 {body:?} -> {extra:?}，填字后 {x} -> {left}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn a_list_marker_stays_literal_until_its_separator_is_typed() {
    for marker in ["-", "+", "*", "1.", "2)"] {
        let source = "# # biaoti";
        let (mut app, dir) = live_editing_doc("md-list-separator", source, source, |app| {
            app.window.focused = true;
            app.config.ui_animations = Some(false);
        });
        Key(NamedKey::Enter).apply(&mut app);
        let origin = list_caret(&mut app);
        for i in 0..marker.len() {
            Type(&marker[i..=i]).apply(&mut app);
            paint_once(&mut app);
        }
        let first = app.ime.cursor.unwrap();
        let literal = list_caret(&mut app);
        assert!(
            (first.x - literal.0).abs() < 0.5,
            "{marker} 首帧 {first:?} -> {literal:?}"
        );
        let text = format!("{source}\n\n{marker}");
        assert_eq!(doc_text(&app), text);
        let layout = app.preview.markdown.session.layout.as_ref().unwrap();
        let shown = layout.full_text();
        assert!(
            shown.trim_end().ends_with(marker),
            "{text:?} -> {shown:?} {origin:?} {literal:?}"
        );
        assert!(literal.0 > origin.0);
        app.set_preview_mode(PreviewMode::Source);
        paint_once(&mut app);
        app.set_preview_mode(PreviewMode::Preview);
        app.start_live_editing();
        assert_eq!(list_caret(&mut app), literal);
        Type("?").apply(&mut app);
        paint_once(&mut app);
        let shown = app.preview.markdown.full_text().unwrap();
        assert!(
            shown.trim_end().ends_with(&format!("{marker}?")),
            "{marker} 首帧 {shown:?}"
        );
        Commit("为什么").apply(&mut app);
        settle(&mut app);
        assert_eq!(doc_text(&app), format!("{text}?为什么"));
        let layout = app.preview.markdown.session.layout.as_ref().unwrap();
        assert!(
            layout
                .full_text()
                .trim_end()
                .ends_with(&format!("{marker}?为什么"))
        );
        let x = layout.caret_point(text.len()).unwrap().0;
        let left = layout.caret_point(text.len() - marker.len()).unwrap().0;
        assert!(
            (literal.0 - origin.0 - (x - left)).abs() < 0.5,
            "{marker:?} {origin:?} {literal:?} {x} {left}"
        );
        for _ in 0..4 {
            Key(NamedKey::ArrowLeft).apply(&mut app);
        }
        Type(" ").apply(&mut app);
        settle(&mut app);
        assert_eq!(doc_text(&app), format!("{text} ?为什么"));
        let shown = app.preview.markdown.full_text().unwrap();
        assert!(
            shown.trim_end().ends_with("?为什么") && !shown.contains(&format!("{marker}?")),
            "{shown:?}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn the_first_space_turns_a_literal_marker_into_a_list() {
    for (prefix, marker, suffix) in [
        ("", "-", ""),
        ("# 标题\r\n\r\n", "-", "\r\n"),
        ("- 上一项\n", "-", ""),
        ("1. 上一项\n", "2.", ""),
        ("- 父项\n  ", "-", ""),
        ("> ", "-", ""),
    ] {
        let before = format!("{prefix}{marker}");
        let source = format!("{before}{suffix}");
        let (mut app, dir) = live_editing_doc("md-marker-space", &source, &before, |app| {
            app.window.focused = true;
            app.config.ui_animations = Some(false);
        });
        for hide in [false, true] {
            if hide {
                app.run_action(crate::keymap::Action::ToggleHideMarkdownSyntax);
                settle(&mut app);
            }
            let pos = list_caret(&mut app);
            let shown = app.preview.markdown.full_text().unwrap();
            assert!(
                shown.trim_end().ends_with(marker),
                "{source:?} hide={hide} -> {shown:?}"
            );
            Type(" ").apply(&mut app);
            let body = list_caret(&mut app);
            let shown = app.preview.markdown.full_text().unwrap();
            assert!(
                !shown.trim_end().ends_with(marker),
                "{source:?} hide={hide} -> {shown:?}"
            );
            assert_eq!(doc_text(&app), format!("{before} {suffix}"));
            assert!(body.0 > pos.0, "{source:?} {pos:?} -> {body:?}");
            Undo.apply(&mut app);
            assert_eq!(doc_text(&app), source);
            assert_eq!(list_caret(&mut app), pos);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}

mod active_edit;
mod containers;
mod headings;
mod inline;
mod input_trace;
mod lifecycle;
mod markers;
mod navigation;
mod paths;
mod prior_hits;
mod properties;
mod rule_revisit;
mod tables;
mod tabs;

mod ownership;
