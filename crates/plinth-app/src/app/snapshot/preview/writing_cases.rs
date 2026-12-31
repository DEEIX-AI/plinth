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

fn pasteboard_bytes(kind: &str, bytes: &[u8]) -> Vec<u8> {
    #[cfg(target_os = "macos")]
    {
        crate::macos::private_round_trip(kind, bytes)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = kind;
        bytes.to_vec()
    }
}

fn pasteboard_text(kind: &str, text: &str) -> String {
    String::from_utf8(pasteboard_bytes(kind, text.as_bytes())).unwrap()
}

#[test]
fn one_undo_per_url_and_web_fragment() {
    for eol in ["\n", "\r\n"] {
        let title = "粘贴链接到我身上";
        let source = format!("{title}{eol}{eol}![已有图片](images/grid.png){eol}");
        let (mut app, dir) = live_doc("md-url-web-undo", &source);
        app.select(0, title.chars().count());
        let url = "https://example.org";
        app.clipboard.copied = Some(pasteboard_text("public.utf8-plain-text", url));
        app.paste();
        assert_eq!(
            doc_text(&app),
            source.replace(title, &format!("[{title}]({url})"))
        );
        undo(&mut app, &source);
        put_caret(&mut app, &format!("{title}{eol}"), true);
        let html = "<h2>标题</h2><ul><li>甲</li><li>乙</li></ul><table><tr><th>A</th><th>B</th></tr><tr><td>1</td><td>2</td></tr></table>";
        app.clipboard.copied = Some("标题\n甲\n乙\nA\tB\n1\t2".into());
        app.clipboard.copied_html = Some(pasteboard_text("public.html", html));
        app.paste();
        let after = doc_text(&app);
        assert!(
            after.contains(
                &"## 标题\n\n- 甲\n- 乙\n\n| A | B |\n| --- | --- |\n| 1 | 2 |".replace('\n', eol)
            ),
            "{after:?}"
        );
        undo(&mut app, &source);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn pasted_screenshot_survives_undo_redo_and_reopen() {
    use crate::app::preview::markdown::ImageSlot;
    use std::fs;
    let source = "粘贴链接到我身上\n\n![已有图片](images/grid.png)\n";
    let (mut app, dir) = live_doc("md-shared-attachment", source);
    let images = dir.join("images");
    fs::create_dir_all(&images).unwrap();
    let shared = images.join("grid.png");
    let original = plinth_editor::paste::encode_png(1, 1, &[255, 0, 0, 255]).unwrap();
    fs::write(&shared, &original).unwrap();
    fs::write(dir.join("other.md"), "![共享](images/grid.png)").unwrap();
    app.config.markdown_image_folder = Some("images".into());
    app.config.markdown_image_name = Some("grid".into());
    put_caret(&mut app, "身上\n", true);
    let capture = dir.join("capture.png");
    write_png(
        &capture,
        app.frame.renderer.as_ref().unwrap().image().unwrap(),
    )
    .unwrap();
    let png = fs::read(capture).unwrap();
    app.clipboard.copied_image = Some(pasteboard_bytes("public.png", &png));
    app.paste();
    settle(&mut app);
    let after = doc_text(&app);
    assert!(after.contains("(images/grid-1.png)"), "{after}");
    let new = images.join("grid-1.png");
    assert_eq!(fs::read(&new).unwrap(), png);
    undo(&mut app, source);
    assert_eq!(fs::read(&new).unwrap(), png);
    assert_eq!(fs::read(&shared).unwrap(), original);
    app.run(Command::Redo);
    settle(&mut app);
    assert_eq!(doc_text(&app), after);
    app.save_active();
    app.wait_for_saves();
    drop(app);
    let mut reopened = app_with(&dir.join("LIVE.md"), false);
    reopened.set_preview_mode(PreviewMode::Preview);
    settle(&mut reopened);
    assert_eq!(doc_text(&reopened), after);
    assert!(
        matches!(reopened.preview.markdown.images.get(&plinth_editor::canonical_path(&new)),Some(ImageSlot::Ready{pixels,..}) if !pixels.is_empty())
    );
    assert_eq!(fs::read(&shared).unwrap(), original);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn heading_list_and_quote_round_trips() {
    for eol in ["\n", "\r\n"] {
        let source =
            "## 请在这里拆分标题\n\n- 列表\n  - 子项\n- [x] 已完成\n\n> 引用".replace('\n', eol);
        let (mut app, dir) = live_doc("md-return-structure", &source);
        for (needle, second) in [
            ("这里", NamedKey::Backspace),
            ("子项", NamedKey::Enter),
            ("子项", NamedKey::Backspace),
            ("引用", NamedKey::Enter),
        ] {
            put_caret(&mut app, needle, true);
            named_key(&mut app, NamedKey::Enter);
            settle(&mut app);
            let first = doc_text(&app);
            let (before, after) = match (needle, second) {
                ("这里", _) => ("这里\n\n|拆分", "这里|拆分"),
                ("子项", NamedKey::Enter) => ("子项\n  - |", "子项\n\n  |"),
                ("子项", _) => ("子项\n  - |", "子项\n\n    |"),
                _ => ("引用\n>\n> |", "引用\n\n|"),
            };
            assert!(with_caret(&app).contains(&before.replace('\n', eol)));
            named_key(&mut app, second);
            settle(&mut app);
            assert!(with_caret(&app).contains(&after.replace('\n', eol)));
            assert!(doc_text(&app).contains("- [x] 已完成"));
            if needle == "这里" {
                assert_eq!(doc_text(&app), source);
            }
            undo(&mut app, &first);
            undo(&mut app, &source);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn list_fence_copy_preserves_only_relative_indent() {
    for eol in ["\n", "\r\n"] {
        let source = "- 示例\n\n  ```text\n  line_1\n      line_2_indented\n  ```\n\n末段。\n"
            .replace('\n', eol);
        let (mut app, dir) = live_doc("md-list-code-selection", &source);
        put_caret(&mut app, "line_1", false);
        named_key(&mut app, NamedKey::Tab);
        replay::Action::Outdent.apply(&mut app);
        assert_eq!(doc_text(&app), source);
        put_caret(&mut app, "line_2_indented", true);
        named_key(&mut app, NamedKey::Enter);
        assert_eq!(
            doc_text(&app),
            source.replace("indented", &format!("indented{eol}      "))
        );
        undo(&mut app, &source);
        put_caret(&mut app, "line_2", true);
        assert!(app.run_action(Action::SelectAll));
        named_key(&mut app, NamedKey::Tab);
        replay::Action::Outdent.apply(&mut app);
        assert_eq!(doc_text(&app), source);
        put_caret(&mut app, "line_2", true);
        for expected in [format!("line_1{eol}    line_2_indented"), source] {
            assert!(app.run_action(Action::SelectAll));
            assert!(app.run_action(Action::Copy));
            let copied = app.clipboard.copied.as_ref().unwrap();
            assert_eq!(pasteboard_text("public.utf8-plain-text", copied), expected);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn emoji_navigation_deletion_and_undo() {
    let emoji = ["👨‍👩‍👧‍👦", "🧑‍💻", "🇨🇳", "1️⃣", "👍🏽"];
    let source = emoji.map(|s| format!("甲{s}乙")).join("\n\n");
    let (mut app, dir) = live_doc("md-emoji-history", &source);
    for mode in [PreviewMode::Preview, PreviewMode::Source] {
        app.set_preview_mode(mode);
        settle(&mut app);
        for s in emoji {
            put_caret(&mut app, s, false);
            let start = app.editor.active().unwrap().selection.head;
            for (key, at) in [
                (NamedKey::ArrowRight, start + s.chars().count()),
                (NamedKey::ArrowLeft, start),
                (NamedKey::ArrowRight, start + s.chars().count()),
            ] {
                named_key(&mut app, key);
                assert_eq!(
                    app.editor.active().unwrap().selection.head,
                    at,
                    "{mode:?} {s}"
                );
            }
            named_key(&mut app, NamedKey::Backspace);
            assert_eq!(doc_text(&app), source.replace(s, ""));
            undo(&mut app, &source);
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn wrapped_identifier_has_one_continuous_source_range() {
    use winit::event::MouseButton;
    let token =
        "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789abcdefghijklmnopqrstuvwxyz0123456789".repeat(3);
    let source = format!("起点 {token} 终点\n");
    let (mut app, dir) = live_doc("md-soft-wrap-drag", &source);
    let resize = |app: &mut App, width| {
        app.frame
            .renderer
            .as_mut()
            .unwrap()
            .resize_offscreen(width, 900., 1.);
        app.relayout();
        settle(app);
    };
    resize(&mut app, 620.);
    let base = source.find(&token).unwrap();
    let boundaries: Vec<_> = (base + 1..base + token.len())
        .filter(|&i| point(&app, i).1 > point(&app, i - 1).1)
        .collect();
    assert!(boundaries.len() >= 2);
    let a = boundaries[0] - 1;
    let b = boundaries[1] + 3;
    for (from, to) in [(a, b), (b, a)] {
        drag(&mut app, from, to);
        assert!(app.run_action(Action::Copy));
        assert_eq!(app.clipboard.copied.as_deref(), Some(&source[a..b]));
    }
    let at = source.find("no").unwrap();
    let (x, y) = point(&app, at);
    app.on_mouse_move(x, y);
    app.on_mouse_down_with_click_count(MouseButton::Left, Some(1));
    app.on_mouse_up(MouseButton::Left);
    for width in [1000., 620.] {
        resize(&mut app, width);
        assert_eq!(app.live_caret_source(), Some(at));
    }
    app.insert_typed_text("X".into());
    assert_eq!(doc_text(&app), source.replacen("lmno", "lmXno", 1));
    undo(&mut app, &source);
    app.select(source[..a].chars().count(), source[..a].chars().count());
    for byte in a + 1..=a + 2 {
        named_key(&mut app, NamedKey::ArrowRight);
        assert_eq!(app.live_caret_source(), Some(byte));
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[test]
fn pasted_pixels_survive_the_first_frame_and_automatic_upload() {
    use crate::app::image_hosts::{Field, Provider};
    use crate::app::preview::markdown::image_path;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    for (case, auto, w, h) in [
        ("paste-auto", true, 320, 180),
        ("paste-local", false, 320, 180),
        ("paste-large-auto", true, 2816, 1584),
        ("paste-large-local", false, 2816, 1584),
    ] {
        let (mut app, dir) = live_doc(case, "");
        let url = &format!("https://images.invalid/{}/new.png", std::process::id());
        app.config.markdown_image_upload = Some(auto);
        app.config.markdown_remote_images = Some(true);
        let png =
            plinth_editor::paste::encode_png(w, h, &[21, 131, 193, 255].repeat(w * h)).unwrap();
        if auto {
            let script = dir.join("uploader");
            fs::write(&script, format!("#!/bin/sh\necho {url}\n")).unwrap();
            fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
            let i = Provider::ALL
                .iter()
                .position(|&p| p == Provider::Command)
                .unwrap();
            app.choose_host(app.host_menu().1 + i);
            app.set_host_value(Field::Program, script.to_str().unwrap())
                .unwrap();
            app.set_host_auto(true);
            let cache = image_path(None, url, true).unwrap();
            fs::create_dir_all(cache.parent().unwrap()).unwrap();
            fs::write(cache, &png).unwrap();
        }
        app.clipboard.copied_image = Some(pasteboard_bytes("public.png", &png));
        app.paste();
        assert_eq!(doc_text(&app).contains(url.as_str()), auto);
        assert!(app.notice.text.is_none());
        let mut first = None;
        for pass in 0..4 {
            app.redraw();
            let frame = app.frame.renderer.as_ref().unwrap().image().unwrap();
            let rect = app.hits.markdown_images[0].rect;
            assert_eq!(rect, *first.get_or_insert(rect));
            let x = ((rect.x + rect.w * 0.5) * SCALE).round() as usize;
            let y = ((rect.y + rect.h * 0.5) * SCALE).round() as usize;
            let color = frame.pixels[y * frame.width as usize + x] & 0xffffff;
            // A compressed large PNG may still be decoding. Its first paint must
            // reserve the final bounds without introducing a gray placeholder.
            if pass == 0 && w > 2560 && color != 0x1583c1 {
                let outside = (rect.x * SCALE).round() as usize - 8;
                assert_eq!(
                    color,
                    frame.pixels[y * frame.width as usize + outside] & 0xffffff,
                    "{case}"
                );
            } else {
                assert_eq!(color, 0x1583c1, "{case} at frame {pass}");
            }
            // Let the remote probe and rasterization finish between paints.
            app.wait_for_markdown();
        }
        if auto {
            let cache = image_path(None, url, true).unwrap();
            assert!(matches!(
                app.preview.markdown.images.get(&cache),
                Some(crate::app::preview::markdown::ImageSlot::Ready { pixels, .. }) if !pixels.is_empty()
            ));
            fs::remove_file(cache).unwrap();
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
