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
