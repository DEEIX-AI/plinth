//! 最后一次编辑的位置、待解析改动的右边界和当前光标可以是三个位置。
use super::*;
use plinth_richtext::ByteOffset;

#[test]
fn only_the_last_change_can_keep_a_short_setext_underline_in_progress() {
    use plinth_preview::markdown::Block;
    for eol in ["\n", "\r\n"] {
        for (schedule, prepare) in [
            (Schedule::Frame, false),
            (Schedule::Burst, false),
            (Schedule::Burst, true),
            (Schedule::Background, false),
            (Schedule::PendingFrame, false),
        ] {
            for underline_last in [true, false] {
                let source = "前\n\n标题\n\n\n尾".replace('\n', eol);
                let middle = format!("标题{eol}");
                let (first, second) = if underline_last {
                    (("尾", "甲"), (middle.as_str(), "--"))
                } else {
                    ((middle.as_str(), "--"), ("前", "乙"))
                };
                let (mut app, dir) = live_editing_doc("md-short-setext", &source, first.0, |app| {
                    app.config.ui_animations = Some(false);
                });
                app.preview.markdown.background_only = schedule != Schedule::Frame;
                Type(first.1).apply(&mut app);
                if schedule == Schedule::Frame {
                    settle(&mut app)
                } else {
                    schedule.refresh(&mut app, 0)
                }
                set_caret(&mut app, second.0, true);
                Type(second.1).apply(&mut app);
                let expected = source
                    .replacen(first.0, &format!("{}{}", first.0, first.1), 1)
                    .replacen(second.0, &format!("{}{}", second.0, second.1), 1);
                let target = expected.find(second.1).unwrap() + second.1.len();
                assert_eq!(doc_text(&app), expected);
                // 在解析请求返回前移动光标。纯移动不能重写上一次内容操作。
                set_caret(&mut app, "标题", false);
                if prepare {
                    app.prepare_markdown_command();
                    assert!(
                        app.preview
                            .markdown
                            .is_checked(app.editor.active().unwrap())
                    );
                }
                settle(&mut app);
                let parsed = assert_parsed_for_editing(&app, ByteOffset(target));
                assert_eq!(
                    matches!(&parsed.blocks[1], Block::Heading(2, _)),
                    !underline_last
                );
                assert_eq!(doc_text(&app), expected);
                std::fs::remove_dir_all(dir).unwrap();
            }
        }
    }
}

#[test]
fn a_partial_underline_retains_its_source_range_after_navigation() {
    use NamedKey::{ArrowLeft, Backspace};
    for eol in ["\n", "\r\n"] {
        for tail in ["", "\n\n尾"] {
            let source = format!("标题\n{tail}").replace('\n', eol);
            let anchor = format!("标题{eol}");
            for (ops, expected) in [
                (&[Type("-"), Type("-"), Key(ArrowLeft)][..], "-|-"),
                (&[Type("---"), Key(Backspace)][..], "--|"),
            ] {
                let trace = compare("刚写到一半的下划线", &source, &anchor, ops);
                let expected = format!("标题\n{expected}{tail}").replace('\n', eol);
                check_state(
                    trace.states.last().unwrap(),
                    &expected,
                    "短下划线原文和位置",
                );
            }
        }
    }
}

#[test]
fn the_first_word_after_clearing_a_note_does_not_touch_properties() {
    use winit::keyboard::KeyCode;
    for eol in ["\n", "\r\n"] {
        let header = "---\nname: 笔记\n---\n\n".replace('\n', eol);
        let source = format!("{header}写作");
        let trace = compare(
            "删光正文再写",
            &source,
            &header,
            &[
                Character(" ", KeyCode::Space),
                Key(NamedKey::Delete),
                Key(NamedKey::Delete),
                Character("[", KeyCode::BracketLeft),
                Commit("新"),
                Undo,
                Redo,
            ],
        );
        for (step, suffix) in [
            (2, " |"),
            (3, " [|]"),
            (4, " [新|]"),
            (5, " [|]"),
            (6, " [新|]"),
        ] {
            check_state(
                &trace.states[step],
                &format!("{header}{suffix}"),
                "文件头后的首段",
            );
        }
    }
}
