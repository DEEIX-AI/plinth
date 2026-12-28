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
            // 回放用原文里的首次换行设定文档风格。单行和空文件没有 CRLF 证据，
            // 手选 CRLF 的无换行文件由内核的显式设置用例覆盖。
            if eol == "\r\n" && !initial.contains('\n') {
                continue;
            }
            let text = initial.replace('\n', eol);
            let n = if initial.contains("[^2]") { 3 } else { 1 };
            let marker = format!("[^{n}]");
            let joined = format!("{text}{marker}{eol}{eol}{marker}: ");
            let result = compare(
                "文末脚注",
                &text,
                &text,
                &[InsertFootnote, Commit("茶"), Undo, Undo],
            );
            check_state(&result.states[0], &format!("{joined}|"), &text);
            check_state(&result.states[1], &format!("{joined}茶|"), &text);
            assert_eq!(result.states[0], result.states[2]);
            check_state(&result.states[3], &format!("{text}|"), &text);
        }
    }
}
