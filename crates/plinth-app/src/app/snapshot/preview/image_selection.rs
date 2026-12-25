//! 可编辑预览中的图片选区、光标和输入法。
use super::*;
use plinth_core::Selection;
use plinth_editor::Command;
use winit::event::Ime;
use winit::keyboard::{ModifiersState, NamedKey};

const IMAGE: &str = "![主图](logo.svg)";

fn open(name: &str, source: &str) -> (App, PathBuf) {
    let dir = sample_folder(name);
    std::fs::write(dir.join("logo.svg"), LOGO).unwrap();
    let path = dir.join("LIVE.md");
    std::fs::write(&path, source).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    app.focus = Focus::Editor;
    app.window.focused = true;
    settle(&mut app);
    (app, dir)
}

fn center(r: Rect) -> (f32, f32) {
    (r.x + r.w * 0.5, r.y + r.h * 0.5)
}

fn edge(app: &App, right: bool) {
    let r = app.hits.markdown_images[0].rect;
    let caret = app.ime.cursor.unwrap();
    let x = if right { r.right() } else { r.x };
    assert!(
        (caret.x - x).abs() <= 3.0 && (caret.y - r.y).abs() <= 1.0 && (caret.h - r.h).abs() <= 1.0,
        "right={right} {caret:?} {r:?}"
    );
}

#[test]
fn click_selects_only_the_image_and_arrows_land_on_its_edges() {
    for (prefix, suffix) in [
        ("", ""),
        ("甲", "乙"),
        ("1. 项目\n   ", "\n2. 下一项"),
        ("> - [ ] ", "\r\n"),
    ] {
        let source = format!("{prefix}{IMAGE}{suffix}");
        let (mut app, dir) = open("md-image-click", &source);
        let start = prefix.chars().count();
        let end = start + IMAGE.chars().count();
        let at = center(app.hits.markdown_images[0].rect);
        super::click(&mut app, at);
        paint(&mut app);
        assert_eq!(
            app.editor.active().unwrap().selection,
            Selection::new(start, end),
            "{source:?}"
        );
        assert!(app.preview.markdown.session.drawer.open.is_none());
        assert!(app.preview.markdown.diagram.is_none());
        named_key(&mut app, NamedKey::ArrowLeft);
        settle(&mut app);
        assert_eq!(
            app.editor.active().unwrap().selection,
            Selection::point(start)
        );
        edge(&app, false);
        named_key(&mut app, NamedKey::ArrowRight);
        settle(&mut app);
        assert_eq!(
            app.editor.active().unwrap().selection,
            Selection::point(end)
        );
        edge(&app, true);
        app.pointer.modifiers = ModifiersState::SHIFT;
        named_key(&mut app, NamedKey::ArrowLeft);
        app.pointer.modifiers = ModifiersState::empty();
        assert_eq!(
            app.editor.active().unwrap().selection,
            Selection::new(end, start)
        );
        named_key(&mut app, NamedKey::Delete);
        assert_eq!(doc_text(&app), format!("{prefix}{suffix}"));
        app.run(Command::Undo);
        assert_eq!(doc_text(&app), source);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn image_row_accepts_clicks_on_both_sides() {
    let (mut app, dir) = open("md-image-edges", &format!("前文\n\n- {IMAGE}\n- 后文"));
    let r = app.hits.markdown_images[0].rect;
    super::click(&mut app, center(r));
    shoot(&mut app, "image-selected");
    assert!(app.selection_toolbar().is_none());
    super::click(&mut app, (r.right() + 10.0, center(r).1));
    settle(&mut app);
    shoot(&mut app, "image-right");
    assert_eq!(with_caret(&app), format!("前文\n\n- {IMAGE}|\n- 后文"));
    edge(&app, true);
    super::click(&mut app, (r.x - 3.0, center(r).1));
    settle(&mut app);
    shoot(&mut app, "image-left");
    assert_eq!(with_caret(&app), format!("前文\n\n- |{IMAGE}\n- 后文"));
    edge(&app, false);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn list_preedit_before_a_wrapped_image_stays_on_the_text_row() {
    let image = "![主图|900](logo.svg)";
    let source = format!("1. 第一项\n2. 文字{image}\n3. 下一项");
    let (mut app, dir) = open("md-image-ime", &source);
    let md = &app.preview.markdown;
    let laid = md.session.layout.as_ref().unwrap();
    let (x, y, h) = laid
        .caret_point_with_affinity(source.find(image).unwrap(), true)
        .unwrap();
    let at = (laid.left() + x + 4., md.area.y - md.scroll() + y + h * 0.5);
    super::click(&mut app, at);
    settle(&mut app);
    assert_eq!(with_caret(&app), source.replace("文字", "文字|"));
    assert!(app.ime.cursor.unwrap().y < app.hits.markdown_images[0].rect.y);
    app.on_ime(Ime::Preedit("pin".into(), Some((3, 3))));
    settle(&mut app);
    shoot(&mut app, "image-ime");
    let r = app.hits.markdown_images[0].rect;
    let caret = app.ime.cursor.unwrap();
    assert!(caret.y < r.y, "{caret:?} {r:?}");
    assert_eq!(doc_text(&app), source);
    app.on_ime(Ime::Preedit(String::new(), None));
    settle(&mut app);
    assert_eq!(doc_text(&app), source);
    app.on_ime(Ime::Commit("拼".into()));
    settle(&mut app);
    assert_eq!(with_caret(&app), source.replace("文字", "文字拼|"));
    assert!(app.ime.cursor.unwrap().y < app.hits.markdown_images[0].rect.y);
    app.run(Command::Undo);
    assert_eq!(doc_text(&app), source);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn list_image_preserves_its_marker_in_both_writing_modes() {
    for hide in [false, true] {
        let source = format!("1. 甲\r\n2. {IMAGE}\r\n3. 乙");
        let (mut app, _dir) = open("md-image-list", &source);
        if hide {
            app.run_action(crate::keymap::Action::ToggleHideMarkdownSyntax);
            settle(&mut app);
        }
        let at = center(app.hits.markdown_images[0].rect);
        super::click(&mut app, at);
        settle(&mut app);
        assert!(app.selection_toolbar().is_none());
        let selection = app.editor.active().unwrap().selection;
        assert_eq!(app.markdown_operation_range(), Some(selection.range()));
        named_key(&mut app, NamedKey::Backspace);
        assert_eq!(doc_text(&app), source.replace(IMAGE, ""), "hide={hide}");
        app.run(Command::Undo);
        settle(&mut app);
        assert_eq!(doc_text(&app), source);
        assert_eq!(app.editor.active().unwrap().selection, selection);
        named_key(&mut app, NamedKey::ArrowRight);
        settle(&mut app);
        edge(&app, true);
        named_key(&mut app, NamedKey::ArrowLeft);
        settle(&mut app);
        edge(&app, false);
        app.insert_typed_text("新".into());
        assert_eq!(
            with_caret(&app),
            source.replace(IMAGE, &format!("新|{IMAGE}"))
        );
    }
}

#[test]
fn arrows_cross_the_image_between_two_text_rows_in_both_directions() {
    for (prefix, suffix) in [("上文\n\n", "\n\n下文"), ("1. 上文\r\n2. ", "\r\n3. 下文")] {
        let source = format!("{prefix}{IMAGE}{suffix}");
        let (mut app, _dir) = open("md-image-walk", &source);
        app.start_live_editing();
        put_caret(&mut app, "上文", true);
        let stops = [
            source.replace("上文", "上文|"),
            format!("{prefix}|{IMAGE}{suffix}"),
            format!("{prefix}{IMAGE}|{suffix}"),
            source.replace("下文", "|下文"),
        ];
        for (step, stop) in [1, 2, 3, 2, 1, 0].into_iter().enumerate() {
            named_key(
                &mut app,
                if step < 3 {
                    NamedKey::ArrowRight
                } else {
                    NamedKey::ArrowLeft
                },
            );
            settle(&mut app);
            assert_eq!(with_caret(&app), stops[stop], "step={step}");
            if stop == 1 || stop == 2 {
                edge(&app, stop == 2);
            }
        }
    }
}

#[test]
fn tall_image_does_not_skip_adjacent_rows() {
    let source = "1. 第一行\n2. 上一行\n3. ![主图|200](logo.svg)\n4. 下一行\n5. 最后一行";
    let (mut app, _dir) = open("md-image-vertical", source);
    app.start_live_editing();
    for (key, text) in [
        (NamedKey::ArrowUp, "上一行"),
        (NamedKey::ArrowDown, "下一行"),
    ] {
        put_caret(&mut app, "![", false);
        edge(&app, false);
        named_key(&mut app, key);
        settle(&mut app);
        assert_eq!(with_caret(&app), source.replace(text, &format!("|{text}")));
    }
}

#[test]
fn neighboring_images_keep_separate_selections() {
    let wiki = "![[logo.svg|80]]";
    let source = format!("开头{IMAGE}{wiki}结尾");
    let (mut app, _dir) = open("md-image-neighbors", &source);
    let a = center(app.hits.markdown_images[0].rect);
    let b = center(app.hits.markdown_images[1].rect);
    let pixel = |app: &App, (x, y): (f32, f32)| {
        let img = app.frame.renderer.as_ref().unwrap().image().unwrap();
        img.pixels[(y * SCALE) as usize * img.width as usize + (x * SCALE) as usize]
    };
    let original = (pixel(&app, a), pixel(&app, b));
    super::click(&mut app, b);
    settle(&mut app);
    assert_eq!(original.0, pixel(&app, a));
    assert_ne!(original.1, pixel(&app, b));
    assert_eq!(with_caret(&app), format!("开头{IMAGE}{wiki}|结尾"));
    app.insert_typed_text("新".into());
    assert_eq!(with_caret(&app), format!("开头{IMAGE}新|结尾"));
    app.run(Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);
    app.on_mouse_move(b.0, b.1);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(a.0 - 10., a.1);
    app.on_mouse_up(MouseButton::Left);
    let selection = app.editor.active().unwrap().selection;
    assert_eq!(selection, Selection::new(source.chars().count() - 2, 2));
}

#[test]
fn enter_splits_the_list_on_the_chosen_side_of_the_image() {
    for newline in ["\n", "\r\n"] {
        for right in [false, true] {
            let source = format!("1. 文字{IMAGE}{newline}2. 下文");
            let (mut app, _dir) = open("md-image-enter", &source);
            let at = center(app.hits.markdown_images[0].rect);
            super::click(&mut app, at);
            named_key(
                &mut app,
                if right {
                    NamedKey::ArrowRight
                } else {
                    NamedKey::ArrowLeft
                },
            );
            named_key(&mut app, NamedKey::Enter);
            let expected = if right {
                format!("1. 文字{IMAGE}{newline}2. |{newline}3. 下文")
            } else {
                format!("1. 文字{newline}2. |{IMAGE}{newline}3. 下文")
            };
            assert_eq!(with_caret(&app), expected);
            app.run(Command::Undo);
            assert_eq!(doc_text(&app), source);
        }
    }
}

#[test]
fn table_html_and_reference_images_have_two_caret_stops() {
    for (prefix, image, suffix) in [
        ("| 左 | 右 |\n| --- | --- |\n| 内容 | ", IMAGE, " |\n"),
        ("- ", "![主图][logo]", "\n\n[logo]: logo.svg\n"),
        (
            "",
            r#"<img src="logo.svg" alt="示意" width="90">"#,
            "\n\n后文",
        ),
    ] {
        let source = format!("{prefix}{image}{suffix}");
        let (mut app, _dir) = open("md-image-containers", &source);
        let at = center(app.hits.markdown_images[0].rect);
        super::click(&mut app, at);
        let start = prefix.chars().count();
        assert_eq!(
            app.editor.active().unwrap().selection,
            Selection::new(start, start + image.chars().count()),
            "{source:?}"
        );
        named_key(&mut app, NamedKey::ArrowRight);
        settle(&mut app);
        assert_eq!(with_caret(&app), format!("{prefix}{image}|{suffix}"));
        edge(&app, true);
        named_key(&mut app, NamedKey::ArrowLeft);
        settle(&mut app);
        assert_eq!(with_caret(&app), format!("{prefix}|{image}{suffix}"));
        edge(&app, false);
    }
}

#[test]
fn shift_click_extends_to_the_far_edge_and_stale_hits_do_not_select() {
    let source = format!("前文{IMAGE}后文");
    let (mut app, _dir) = open("md-image-shift", &source);
    let at = center(app.hits.markdown_images[0].rect);
    let len = source.chars().count();
    for selection in [Selection::new(0, len - 2), Selection::new(len, 2)] {
        app.editor.active_mut().unwrap().selection = Selection::point(selection.anchor);
        app.pointer.modifiers = ModifiersState::SHIFT;
        super::click(&mut app, at);
        app.pointer.modifiers = ModifiersState::empty();
        assert_eq!(app.editor.active().unwrap().selection, selection);
    }

    app.editor.active_mut().unwrap().selection = Selection::point(0);
    app.run(Command::Paste("新段落\n\n".into()));
    assert!(app.parse_markdown_inline());
    let before = app.editor.active().unwrap().selection;
    super::click(&mut app, at);
    assert_eq!(app.editor.active().unwrap().selection, before);
}

#[test]
fn moving_across_an_oversized_image_does_not_pan_the_viewport() {
    let source = "前文\n\n![长图|200x1600](logo.svg)\n\n后文";
    let (mut app, _dir) = open("md-image-scroll", source);
    let r = app.hits.markdown_images[0].rect;
    assert!(r.h > app.preview.markdown.area.h);
    app.scroll_markdown_to(420.0);
    settle(&mut app);
    let scroll = app.preview.markdown.scroll();
    let at = center(app.hits.markdown_images[0].rect);
    super::click(&mut app, at);
    settle(&mut app);
    for key in [NamedKey::ArrowLeft, NamedKey::ArrowRight] {
        named_key(&mut app, key);
        settle(&mut app);
        edge(&app, key == NamedKey::ArrowRight);
        assert!((app.preview.markdown.scroll() - scroll).abs() < 1.0);
    }
}
