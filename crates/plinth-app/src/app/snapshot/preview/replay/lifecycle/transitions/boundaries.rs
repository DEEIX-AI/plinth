//! 同一撤销位置上的系统空行，下一键仍可收回。用户手写的同文不具有这个资格。
use super::*;

const TAB: Action = Key(NamedKey::Tab);

#[test]
fn restored_child_can_drop_only_its_generated_separator() {
    for eol in ["\n", "\r\n"] {
        for (source, anchor, original) in [
            ("- 计划\n- 后续", "计划", "- 计划\n- |\n- 后续"),
            ("> - 计划\n> - 后续", "计划", "> - 计划\n> - |\n> - 后续"),
            (
                "> > - 计划\n> > - 后续",
                "计划",
                "> > - 计划\n> > - |\n> > - 后续",
            ),
            (
                "- 父\n  - 计划\n  - 后续",
                "计划",
                "- 父\n  - 计划\n  - |\n  - 后续",
            ),
            ("- 计划\n\n- 后续", "计划", "- 计划\n- |\n\n- 后续"),
        ] {
            let src = source.replace('\n', eol);
            let expected = original.replace('\n', eol);
            for (a, b) in [(Undo, Redo), (BACK, Undo), (Type("x"), Undo)] {
                let trace = compare(
                    "回到空子项",
                    &src,
                    anchor,
                    &[ENTER, TAB, a, b, Outdent, Undo, Redo, Commit("新")],
                );
                let s = &trace.states;
                check_state(&s[0], &expected, "新同级项");
                assert_eq!(s[1], s[3]);
                check_state(&s[4], &expected, "反向缩进");
                assert_eq!(s[5], s[1]);
                assert_eq!(s[6], s[4]);
                check_state(&s[7], &expected.replace('|', "新|"), "编辑提升后的项");
            }
        }
    }
}

#[test]
fn restored_empty_paragraph_retracts_to_its_exact_origin() {
    for eol in ["\n", "\r\n"] {
        for (source, anchor) in [
            ("# 计划\n- 后续", "计划"),
            ("# 计划\n\n- 后续", "计划"),
            ("- 一\n\n  # 计划\n\n  正文\n- 二", "计划"),
            ("- 一\n\n  计划\n- 二", "计划"),
            ("前文\n\n计划\n\n后续", "计划"),
        ] {
            let src = source.replace('\n', eol);
            let expected = src.replace(anchor, "计划|");
            for (a, b) in [(Undo, Redo), (BACK, Undo), (Type("x"), Undo)] {
                let trace = compare(
                    "回到回车产生的空段",
                    &src,
                    anchor,
                    &[ENTER, a, b, BACK, Undo, Redo, Commit("新")],
                );
                let s = &trace.states;
                assert_eq!(s[0], s[2]);
                check_state(&s[3], &expected, "收回空段");
                assert_eq!(s[4], s[0]);
                assert_eq!(s[5], s[3]);
                check_state(&s[6], &expected.replace('|', "新|"), "从原来的位置继续");
            }
        }
    }
}

#[test]
fn selection_or_a_new_branch_cannot_revive_an_old_separator() {
    for eol in ["\n", "\r\n"] {
        let src = format!("- 计划{eol}- 后续");
        for fork in [false, true] {
            let (mut app, dir) = live_editing_doc("empty-boundary-lifetime", &src, "计划", setup);
            ENTER.apply(&mut app);
            TAB.apply(&mut app);
            let original = stamp(&app);
            assert!(can_reverse_tab(&app));
            let nested = with_caret(&app);
            if fork {
                Undo.apply(&mut app);
                let at = "- 计划".chars().count() + eol.chars().count();
                app.select(at, at);
                app.run(plinth_editor::Command::Paste(format!("{eol}  ")));
                let at = at + eol.chars().count() + 4;
                app.select(at, at);
                assert_ne!(stamp(&app).2, original.2);
            } else {
                let at = app.editor.active().unwrap().selection.head;
                app.select(at - 1, at);
                app.select(at, at);
                assert_eq!(stamp(&app), original);
            }
            point(&app, &nested);
            assert!(!can_reverse_tab(&app));
            Type("x").apply(&mut app);
            Undo.apply(&mut app);
            point(&app, &nested);
            assert!(!can_reverse_tab(&app));
            Outdent.apply(&mut app);
            point(&app, &format!("- 计划{eol}{eol}- |{eol}- 后续"));
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

/// 同一份空白可能来自上一步，也可能早已写在文件里。外观相同不代表
/// 有权多删一个换行。历史返回到刚回车的位置时，才一起恢复这次收回权限。
#[test]
fn moving_a_paragraph_uses_its_history_not_the_shape_of_the_blank_line() {
    const SOURCE: &str = "- 甲\n\n  前\n\n  后\n- 乙";
    const OPEN: &str = "- 甲\n\n  前\n\n  |\n\n  后\n- 乙";
    const CREATED: &str = "- 甲\n\n  前\n\n  后\n- |\n- 乙";
    const EXISTING: &str = "- 甲\n\n  前\n\n\n  后\n- |\n- 乙";
    for eol in ["\n", "\r\n"] {
        let open = OPEN.replace('\n', eol);
        for (name, actions, expected) in [
            ("刚生成", [ENTER, Undo, Redo, ENTER], CREATED),
            ("写过又撤销", [ENTER, Type("7"), Undo, ENTER], CREATED),
            (
                "离开又回来",
                [ENTER, ExtendLeft, Key(NamedKey::ArrowRight), ENTER],
                EXISTING,
            ),
        ] {
            let replay = compare(name, &SOURCE.replace('\n', eol), "前", &actions);
            check_state(&replay.states[2], &open, name);
            check_state(&replay.states[3], &expected.replace('\n', eol), name);
        }
        let reopened = compare(
            "重新打开",
            &open.replace('|', ""),
            open.split_once('|').unwrap().0,
            &[ENTER],
        );
        check_state(
            &reopened.states[0],
            &EXISTING.replace('\n', eol),
            "原稿中的空白",
        );
    }
}
