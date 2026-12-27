//! Cell navigation wins over an inline escape. Verify the actual key path
//! and the next write, even if a parse still refers to the old cell width.
use super::*;
use winit::keyboard::KeyCode;

#[test]
fn table_tab_after_composing_in_a_link_targets_the_next_cell() {
    for eol in ["\n", "\r\n"] {
        for container in ["", "> "] {
            let source = format!(
                "前文\n\n{container}| 甲 | 乙 |\n{container}| --- | --- |\n{container}| [中](笔记.md) | 右 |\n\n后文"
            ).replace('\n', eol);
            let edited = source.replace("[中]", "[中文]");
            let replaced = edited.replace("右", "7");
            let trace = compare(
                "表格内链接",
                &source,
                "[中",
                &[
                    Commit("文"),
                    Key(NamedKey::Tab),
                    Character("7", KeyCode::Digit7),
                    Undo,
                    Redo,
                ],
            );
            let start = edited.split_once('右').unwrap().0.chars().count();
            for i in [0, 1, 3] {
                assert_eq!(trace.states[i].text, edited.as_str());
            }
            for i in [1, 3] {
                assert_eq!(
                    trace.states[i].selection.range(),
                    start..start + 1,
                    "{container} {eol:?} step={i}"
                );
            }
            for i in [2, 4] {
                assert_eq!(trace.states[i].text, replaced.as_str());
                assert_eq!(
                    trace.states[i].selection,
                    plinth_core::Selection::point(start + 1)
                );
            }
        }
    }
}

#[test]
fn table_last_cell_tab_history_and_first_character_keep_the_container() {
    for eol in ["\n", "\r\n"] {
        for container in ["", "> "] {
            let source = format!(
                "前文\n\n{container}| 甲 | 乙 |\n{container}| --- | --- |\n{container}| 左 | 右 |\n\n后文"
            ).replace('\n', eol);
            let added = source.replace("右 |", &format!("右 |{eol}{container}|  |  |"));
            let trace = compare(
                "末格增行",
                &source,
                "右",
                &[Key(NamedKey::Tab), Undo, Redo, Commit("新"), Undo, Undo],
            );
            let start = added.split_once("|  |  |").unwrap().0.chars().count() + 2;
            for i in [0, 2, 4] {
                assert_eq!(trace.states[i].text, added.as_str());
                assert_eq!(
                    trace.states[i].selection,
                    plinth_core::Selection::point(start)
                );
            }
            assert_eq!(trace.states[3].text, added.replace("|  |  |", "| 新 |  |"));
            for i in [1, 5] {
                assert_eq!(trace.states[i].text, source.as_str());
                assert_eq!(trace.states[i].selection, trace.states[1].selection);
            }
            assert_eq!(
                trace.states[1].selection,
                plinth_core::Selection::point(
                    source.split_once('右').unwrap().0.chars().count() + 1
                )
            );
        }
    }
}
