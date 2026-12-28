//! 回放连续写作操作，同时检查源码、选区与历史。
use super::*;
use crate::keymap::Action;
use plinth_editor::Command;
use winit::keyboard::NamedKey;

fn undo(app: &mut App, original: &str) {
    app.run(Command::Undo);
    settle(app);
    assert_eq!(doc_text(app), original);
}

#[test]
fn arrows_leave_inline_styles_in_live_view_only() {
    let source = "甲 **粗体** 乙 `code` 丙 [链接](#目标) 丁 $x^2$ 戊\n\n## 目标\n";
    let (mut app, dir) = live_doc("md-inline-exit", source);
    for mode in [PreviewMode::Preview, PreviewMode::Source] {
        app.set_preview_mode(mode);
        settle(&mut app);
        for (span, body) in [
            ("**粗体**", "粗体"),
            ("`code`", "code"),
            ("[链接](#目标)", "链接"),
            ("$x^2$", "x^2"),
        ] {
            for right in [true, false] {
                let edge = source.find(body).unwrap() + if right { body.len() } else { 0 };
                for step in [false, true] {
                    put_caret(&mut app, body, right);
                    let mut index = edge;
                    if step {
                        named_key(
                            &mut app,
                            if right {
                                NamedKey::ArrowRight
                            } else {
                                NamedKey::ArrowLeft
                            },
                        );
                        index = if mode == PreviewMode::Source {
                            if right { edge + 1 } else { edge - 1 }
                        } else {
                            source.find(span).unwrap() + if right { span.len() } else { 0 }
                        };
                    }
                    let mut expected = source.to_owned();
                    expected.insert(index, 'X');
                    app.insert_typed_text("X".into());
                    assert_eq!(doc_text(&app), expected, "{mode:?} {span} {right} {step}");
                    undo(&mut app, source);
                }
            }
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn deleting_inline_contents_keeps_neighbors() {
    let source = "甲 **粗体** 乙 `code` 丙 [链接](#目标) 丁 $x^2$ 戊\n";
    let (mut app, dir) = live_doc("md-inline-delete", source);
    for (span, body) in [
        ("**粗体**", "粗体"),
        ("`code`", "code"),
        ("[链接](#目标)", "链接"),
        ("$x^2$", "x^2"),
    ] {
        let start = source[..source.find(body).unwrap()].chars().count();
        app.select(start, start + body.chars().count());
        settle(&mut app);
        named_key(&mut app, NamedKey::Backspace);
        let after = doc_text(&app);
        assert!(
            after == source.replace(span, "") || after == source.replace(body, ""),
            "{after}"
        );
        undo(&mut app, source);
    }
    std::fs::remove_dir_all(dir).unwrap();
}
