//! 脚注定义在原文里可以位于两段正文之间。用画面上下键找位置，
//! 用原文判断按删除键会跨过谁，插入命令的两处写入必须共同撤销。
use super::*;

#[test]
fn adding_a_footnote_preserves_selected_words_and_undo_restores_direction() {
    for eol in ["\n", "\r\n"] {
        let tail = format!("{eol}{eol}后文{eol}");
        let note = format!("甲乙丙{tail}");
        let after = format!("甲乙[^1]丙{tail}{eol}[^1]: ");
        for (start, extend, anchor, head) in [("甲", ExtendRight, 1, 2), ("甲乙", ExtendLeft, 2, 1)]
        {
            let result = compare(
                &note,
                &note,
                start,
                &[
                    extend,
                    InsertFootnote,
                    Commit("说明"),
                    Undo,
                    Undo,
                    Redo,
                    Redo,
                ],
            );
            let states = &result.states;
            assert_eq!(
                states[0].selection,
                plinth_core::Selection::new(anchor, head)
            );
            for i in [1, 3, 5] {
                check_state(&states[i], &format!("{after}|"), &note);
            }
            for i in [2, 6] {
                check_state(&states[i], &format!("{after}说明|"), &note);
            }
            assert_eq!(states[4], states[0]);
        }
    }
}

#[test]
fn inserting_a_footnote_at_the_end_leaves_a_writable_definition() {
    for eol in ["\n", "\r\n"] {
        for initial in ["", "甲", "甲\n", "甲\n\n", "甲[^2]\n\n[^2]: 旧\n\n"] {
            let ending = if eol == "\r\n" {
                plinth_core::LineEnding::CrLf
            } else {
                plinth_core::LineEnding::Lf
            };
            let text = initial.replace('\n', eol);
            let n = if initial.contains("[^2]") { 3 } else { 1 };
            let marker = format!("[^{n}]");
            let joined = format!("{text}{marker}{eol}{eol}{marker}: ");
            let result = checks::compare_with_ending(
                "文末脚注",
                &text,
                &text,
                &[InsertFootnote, Commit("茶"), Undo, Undo],
                Some(ending),
            );
            check_state(&result.states[0], &format!("{joined}|"), &text);
            check_state(&result.states[1], &format!("{joined}茶|"), &text);
            assert_eq!(result.states[0], result.states[2]);
            check_state(&result.states[3], &format!("{text}|"), &text);
        }
    }
}

const BACK: Action = Key(NamedKey::Backspace);
const DEL: Action = Key(NamedKey::Delete);

fn check_boundary(left: &str, gap: &str, right: &str) {
    for eol in ["\n", "\r\n"] {
        let text = format!("{left}{gap}{right}").replace('\n', eol);
        let before = left.replace('\n', eol);
        let after = format!("{left}{gap}").replace('\n', eol);
        for (anchor, key) in [(&before, DEL), (&after, BACK)] {
            let result = compare(&text, &text, anchor, &[key, Type("7"), Undo]);
            let expected = text.replacen(anchor, &format!("{anchor}|"), 1);
            check_state(&result.states[0], &expected, &text);
            check_state(&result.states[1], &expected.replace('|', "7|"), &text);
            check_state(&result.states[2], &expected, &text);
        }
    }
}

#[test]
fn deleting_at_a_footnote_boundary_cannot_move_its_content_into_the_body() {
    for (left, gap, right) in [
        ("茶[^茶]正文", "\n\n", "[^茶]: 说明\n\n后文"),
        ("茶[^茶]正文", "\n", "[^茶]: 说明"),
        ("茶[^茶]正文\n\n[^茶]: 说明", "\n\n", "后文"),
        ("茶[^茶]\n\n[^茶]: 说明\n\n    第二段", "\n\n", "后文"),
        ("茶[^1]和酒[^2]\n\n[^2]: 酒", "\n\n", "[^1]: 茶"),
        ("甲", "\n\n", "   [^有 空]: 说明\n\n尾"),
        ("甲", "\n\n", "[^1]:\n    内容\n\n尾"),
        ("- 准备", "\n\n", "  [^a]: 说明\n\n  后文"),
        ("甲", "\n\n", "> [^引]: 内容\n\n尾"),
    ] {
        check_boundary(left, gap, right);
    }
}

#[test]
fn editing_before_a_footnote_then_deleting_uses_the_current_document() {
    for eol in ["\n", "\r\n"] {
        let text = "茶[^a]正文\n\n[^a]: 解释\n\n尾".replace('\n', eol);
        let typed = text.replace("正文", "正文新|");
        let result = compare(
            &text,
            &text,
            "正文",
            &[Commit("新"), DEL, Type("7"), Undo, Redo],
        );
        check_state(&result.states[0], &typed, &text);
        check_state(&result.states[1], &typed, &text);
        check_state(&result.states[2], &typed.replace('|', "7|"), &text);
        // Delete 没有改字或移动光标。「新7」仍然是同一组连续输入。
        check_state(&result.states[3], &text.replace("正文", "正文|"), &text);
        assert_eq!(result.states[4], result.states[2]);
    }
}

#[test]
fn an_internal_footnote_paragraph_and_a_literal_marker_remain_editable() {
    for (first, margin, second) in [
        ("茶[^a]\n\n[^a]: 说明", "    ", "续行"),
        ("茶", "", "\\[^a]: 普通"),
        ("茶", "", "[^尚未闭合"),
    ] {
        for eol in ["\n", "\r\n"] {
            let left = first.replace('\n', eol);
            let text = format!("{left}{eol}{eol}{margin}{second}");
            let replay = compare(&text, &text, &left, &[DEL, Undo]);
            check_state(&replay.states[0], &format!("{left}|{second}"), &text);
            check_state(
                &replay.states[1],
                &text.replacen(&left, &format!("{left}|"), 1),
                &text,
            );
        }
    }
}

#[test]
fn deleting_across_a_reference_cannot_detach_its_target() {
    for (left, right) in [
        ("甲[茶]前", "[茶]: a.md\n\n末"),
        ("甲[茶]前", "[茶]:\n   <a.md>\n\n末"),
        ("甲[茶]前", "> - [茶]: a.md\n\n末"),
        ("甲[茶]前\n\n[茶]: a.md", "末"),
        ("甲[茶]前\n\n[茶]: a.md", "[饭]: b.md\n\n末"),
    ] {
        check_boundary(left, "\n\n", right);
    }
}

#[test]
fn extra_blank_lines_can_be_removed_without_joining_a_definition() {
    for right in ["[^A]: 注", "[A]: url"] {
        for eol in ["\n", "\r\n"] {
            let before = format!("甲{eol}{eol}{eol}");
            let text = format!("{before}{right}");
            for (anchor, key) in [("甲", DEL), (before.as_str(), BACK)] {
                let replay = compare(&text, &text, anchor, &[key, key, Undo, Redo]);
                let original = text.replacen(anchor, &format!("{anchor}|"), 1);
                let expected = original.replacen(eol, "", 1);
                for i in [0, 1, 3] {
                    check_state(&replay.states[i], &expected, &text);
                }
                check_state(&replay.states[2], &original, &text);
            }
        }
    }
}

#[test]
fn inserting_a_footnote_requires_an_editable_reference_and_a_reachable_definition() {
    for (text, at) in [
        ("甲\n\n```\n代码", "甲"),
        ("甲\n\n~~~\n代码\n", "甲"),
        ("甲\n\n<!-- 还没闭合\n", "甲"),
        ("甲 `code` 后\n\n尾", "cod"),
        ("[甲](a.md) 后\n\n尾", "a."),
        ("甲\n\n[资]: a.md\n\n乙", "[资]: a."),
        ("甲[^名字]后\n\n[^名字]: 说明", "甲[^名"),
        ("甲[^茶]后\n\n[^茶]: 说明", "甲["),
        ("甲[^茶]后\n\n[^茶]: 说明", "后\n\n[^茶]"),
        ("甲[茶]后\n\n[茶]: /tea", "后\n\n[茶]"),
        ("甲\n\n  \\乙", "  \\"),
        ("甲\n\n---\n\n乙", "---"),
        ("甲\n\n```\n代码\n```", "代码"),
        ("甲\n\n| 甲 | 乙 |\n| --- | --- |\n| 1 | 2 |", "| 甲"),
    ] {
        for eol in ["\n", "\r\n"] {
            let text = text.replace('\n', eol);
            let at = at.replace('\n', eol);
            let at = at.as_str();
            let result = compare(&text, &text, at, &[InsertFootnote]);
            assert_eq!(result.states[0].text.to_string(), text, "{text}");
            let end = text.find(at).unwrap() + at.len();
            assert_eq!(
                result.states[0].selection,
                plinth_core::Selection::point(text[..end].chars().count()),
                "{text}"
            );
        }
    }
}

#[test]
fn a_fresh_rule_in_a_note_or_quote_cannot_take_a_second_reference() {
    for eol in ["\n", "\r\n"] {
        let text = "甲文[^茶]之后\n\n[^茶]: 一杯茶\n\n乙文".replace('\n', eol);
        let result = compare(
            "脚注里的横线",
            &text,
            "乙文",
            &[
                InsertFootnote,
                Clipboard("---"),
                InsertFootnote,
                Type("c"),
                InsertFootnote,
            ],
        );
        let first = format!("{text}[^1]{eol}{eol}[^1]: ---");
        check_state(&result.states[1], &format!("{first}|"), &text);
        assert_eq!(result.states[1], result.states[2]);
        check_state(
            &result.states[4],
            &format!("{first}c[^2]{eol}{eol}[^2]: |"),
            &text,
        );

        let text = "[茶]\n\n> - [茶]: a.md\n\n尾".replace('\n', eol);
        let result = compare(
            "引用里的横线",
            &text,
            "[茶]",
            &[
                HardBreak,
                Character(">", winit::keyboard::KeyCode::Period),
                Clipboard("---"),
                InsertFootnote,
            ],
        );
        check_state(
            &result.states[2],
            &text.replacen("[茶]", &format!("[茶]  {eol}>---|"), 1),
            &text,
        );
        assert_eq!(result.states[2], result.states[3]);
    }
}

#[test]
fn a_closed_example_leaves_room_for_a_definition_in_the_body() {
    for ending in ["```\n代码\n```\n", "<!-- 已经闭合 -->\n", "> ```\n> 示例\n"] {
        let text = format!("甲\n\n{ending}");
        let result = compare(
            &text,
            &text,
            "甲",
            &[InsertFootnote, Commit("正文注"), Undo, Undo],
        );
        check_state(
            &result.states[1],
            &format!("甲[^1]\n\n{ending}\n[^1]: 正文注|"),
            &text,
        );
        check_state(&result.states[3], &format!("甲|\n\n{ending}"), &text);
    }
}

// 新脚注还没有内容时，排版也必须能找到定义。只比对原文与选区，
// 会漏掉画面上同时出现 [^1]:、空脚注和首段开头光标的情况。
fn empty_definition_point(app: &App, at: usize, why: &str) -> (f32, f32) {
    let layout = app.preview.markdown.session.layout.as_ref().unwrap();
    let visible = layout.full_text();
    let caret = app.ime.cursor.expect("输入法光标");
    let before = doc_text(app);
    assert_eq!(app.live_caret_source(), Some(at), "{why}: {before:?}");
    assert!(
        !visible.contains("[^1]:"),
        "{why} {before:?} 显示了重复定义 {visible:?} 光标 {caret:?}"
    );
    let (x, y, h) = layout
        .caret_point(at)
        .unwrap_or_else(|| panic!("{why} 空脚注应能接着写字 {before:?} {visible:?}"));
    assert_eq!(
        layout.block_at_source(at),
        Some(layout.block_count() - 1),
        "{why}"
    );
    assert_eq!(
        layout.source_at(0., 0., x + layout.left(), y + h / 2.),
        Some(at),
        "{why} {visible:?}"
    );
    let following = layout
        .caret_point(before.find("后文").unwrap())
        .expect("后文位置");
    assert!(y > following.1, "{why} 空脚注不在后文下方 {visible:?}");
    assert!(
        (caret.x - (x + layout.left())).abs() < 1.,
        "{why} {x} {caret:?}"
    );
    assert!(
        (caret.y + caret.h / 2.
            - (app.preview.markdown.area.y - app.preview.markdown.scroll() + y + h / 2.))
            .abs()
            < 1.,
        "{why} {y} {caret:?}"
    );
    (x, y + h / 2.)
}

#[test]
fn an_empty_definition_and_its_first_character_share_one_visible_line() {
    for eol in ["\n", "\r\n"] {
        let text = format!("甲乙丙{eol}{eol}后文{eol}");
        let (mut app, dir) = live_editing_doc("md-empty-footnote-frame", &text, "甲乙", |app| {
            app.window.focused = true;
            app.config.ui_animations = Some(false);
        });
        ExtendLeft.apply(&mut app);
        InsertFootnote.apply(&mut app);
        let inserted = format!("甲乙[^1]丙{eol}{eol}后文{eol}{eol}[^1]: ");
        assert_eq!(doc_text(&app), inserted);
        let at = inserted.len();
        paint_once(&mut app);
        let first = empty_definition_point(&app, at, "插入后首帧");
        settle(&mut app);
        let empty = empty_definition_point(&app, at, "解析追平");
        assert_eq!(first, empty);
        for action in [Type("7"), Redo] {
            action.apply(&mut app);
            settle(&mut app);
            let layout = app.preview.markdown.session.layout.as_ref().unwrap();
            let (x, y, h) = layout.caret_point(at).unwrap();
            assert!(
                (x - empty.0).abs() < 0.5 && (y + h / 2. - empty.1).abs() < 0.5,
                "首字位置 {x} {y} {h}，之前 {empty:?}"
            );
            assert_eq!(doc_text(&app), format!("{inserted}7"));
            Undo.apply(&mut app);
            settle(&mut app);
            assert_eq!(empty_definition_point(&app, at, "撤销解释"), empty);
        }
        Undo.apply(&mut app);
        assert_eq!(doc_text(&app), text);
        assert_eq!(
            app.editor.active().unwrap().selection,
            plinth_core::Selection::new(2, 1)
        );
        Redo.apply(&mut app);
        settle(&mut app);
        assert_eq!(empty_definition_point(&app, at, "重做插入"), empty);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
