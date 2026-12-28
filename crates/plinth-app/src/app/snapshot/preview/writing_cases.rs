//! 回放连续写作操作，同时检查源码、选区与历史。
use super::*;
use crate::keymap::Action;
use plinth_editor::Command;
use winit::{event::Ime, keyboard::NamedKey};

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

#[test]
fn preedit_cancel_and_commit_at_markdown_prefixes() {
    for (prefix, pinyin, word) in [
        ("# ", "biaoti", "标题"),
        ("- ", "liebiao", "列表"),
        ("**《", "ceshi", "测试"),
        ("[[", "shuanglian", "双链"),
    ] {
        let source = format!("前文\n\n{prefix}\n");
        let (mut app, dir) = live_doc("md-prefix-ime", &source);
        put_caret(&mut app, prefix, true);
        let caret = app.editor.active().unwrap().selection;
        for cancel in [true, false] {
            for n in 1..=pinyin.len() {
                app.on_ime(Ime::Preedit(pinyin[..n].into(), Some((n, n))));
                paint(&mut app);
                assert_eq!(doc_text(&app), source);
                assert_eq!(app.editor.active().unwrap().selection, caret);
            }
            app.on_ime(Ime::Preedit(String::new(), None));
            assert_eq!(doc_text(&app), source);
            assert!(app.ime.preedit.is_empty());
            if !cancel {
                app.on_ime(Ime::Commit(word.into()));
                assert_eq!(doc_text(&app), format!("前文\n\n{prefix}{word}\n"));
                undo(&mut app, &source);
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}

fn point(app: &App, byte: usize) -> (f32, f32) {
    let md = &app.preview.markdown;
    let laid = md.session.layout.as_ref().unwrap();
    let (x, y, h) = laid.caret_point(byte).unwrap();
    (laid.left() + x + 0.5, md.area.y - md.scroll() + y + h / 2.)
}

fn drag(app: &mut App, from: usize, to: usize) {
    use winit::event::MouseButton;
    let (x, y) = point(app, from);
    let (tx, ty) = point(app, to);
    app.on_mouse_move(x, y);
    app.on_mouse_down_with_click_count(MouseButton::Left, Some(1));
    app.on_mouse_move(tx, ty);
    app.on_mouse_up(MouseButton::Left);
}

#[test]
fn cross_list_format_and_delete_restore_direction() {
    for eol in ["\n", "\r\n"] {
        let source="第一段从这里开始。\n\n第二段有**已被加粗的文字**。\n\n- 列表第一项\n- 列表第二项终点\n- 保留这一项\n".replace('\n',eol);
        let (mut app, dir) = live_doc("md-cross-list", &source);
        let end = source[..source.find(&format!("{eol}- 保留")).unwrap()]
            .chars()
            .count();
        for (a, b) in [(1, end), (end, 1)] {
            for bold in [false, true] {
                let rope = ropey::Rope::from_str(&source);
                drag(&mut app, rope.char_to_byte(a), rope.char_to_byte(b));
                assert_eq!(
                    app.editor.active().unwrap().selection,
                    plinth_core::Selection::new(a, b)
                );
                settle(&mut app);
                let before = app.editor.active().unwrap().selection;
                if bold {
                    assert!(app.run_action(Action::MarkdownBold));
                    assert_eq!(doc_text(&app),"第**一段从这里开始。**\n\n**第二段有已被加粗的文字。**\n\n- **列表第一项**\n- **列表第二项终点**\n- 保留这一项\n".replace('\n',eol));
                } else {
                    named_key(&mut app, NamedKey::Backspace);
                    assert_eq!(doc_text(&app), format!("第{eol}- 保留这一项{eol}"));
                }
                undo(&mut app, &source);
                assert_eq!(app.editor.active().unwrap().selection, before);
            }
        }
        let start = source[..source.find("已被").unwrap()].chars().count();
        app.select(start, start + "已被加粗的文字".chars().count());
        assert!(app.run_action(Action::MarkdownBold));
        assert_eq!(doc_text(&app), source.replace("**", ""));
        undo(&mut app, &source);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
