//! 行首、行尾、竖直移动和点击对同一段折叠文字的解释。
use super::*;
use winit::{
    event::MouseButton,
    keyboard::{Key, ModifiersState, NamedKey},
};

#[test]
fn end_on_a_folded_reference_link_moves_past_the_entire_label() {
    for body in [
        "[茶][x]",
        "[茶][]",
        "[茶]",
        "前 [茶][x]",
        "前 [**茶**][x]",
        "前 **[茶][x]**",
        "前 [茶][x]  ",
        "前 [茶](./x)",
        "前 [茶][ x ]",
        "> 前 [茶][x]",
        "- 这杯 [茶][x]",
        "1. 这杯 [茶][x]",
    ] {
        let tail = "\n\n[x]: /tea\n[茶]: /tea\n\n结束";
        let text = format!("{body}{tail}");
        let (mut app, dir) = live_doc("md-cold-reference-end", &text);
        let end = Key::Named(NamedKey::End);
        assert!(app.markdown_key(&end, false));
        assert_eq!(with_caret(&app), format!("{body}|{tail}"), "{body}");
        settle(&mut app);
        assert!(app.markdown_key(&end, false));
        assert_eq!(with_caret(&app), format!("{body}|{tail}"));
        app.run(plinth_editor::Command::Insert("7".into()));
        assert_eq!(with_caret(&app), format!("{body}7|{tail}"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn end_protects_the_empty_reference_label_in_a_tight_item() {
    for eol in ["\n", "\r\n"] {
        for prefix in ["- ", "1. ", "> - ", "- [ ] ", "- [x] "] {
            let text = format!("{prefix}前 [茶][]{eol}{eol}[茶]: /hot{eol}{eol}结束");
            let (mut app, dir) = live_editing_doc("md-item-collapsed-link", &text, "前", |_| {});
            assert!(app.markdown_key(&Key::Named(NamedKey::End), false));
            let expected = text.replacen("[]", "[]|", 1);
            assert_eq!(with_caret(&app), expected);
            app.run(plinth_editor::Command::Insert("7".into()));
            assert_eq!(with_caret(&app), expected.replace('|', "7|"));
            app.run(plinth_editor::Command::Undo);
            assert_eq!(with_caret(&app), expected);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn clicking_after_a_folded_reference_does_not_append_to_its_text() {
    let text = "前 [茶][x]\n\n[x]: /tea\n\n结束";
    let (mut app, dir) = live_doc("md-cold-reference-click", text);
    let last = "前 [茶".len();
    let point = |app: &App, offset| {
        let md = &app.preview.markdown;
        let laid = md.session.layout.as_ref().unwrap();
        let (x, y, h) = laid.caret_point(last).unwrap();
        (
            laid.left() + x + offset,
            md.area.y - md.scroll() + y + h * 0.5,
        )
    };
    let after = point(&app, 40.);
    super::click(&mut app, after);
    settle(&mut app);
    assert_eq!(with_caret(&app), "前 [茶][x]|\n\n[x]: /tea\n\n结束");
    let before = point(&app, 0.5);
    super::click(&mut app, before);
    assert_eq!(with_caret(&app), "前 [茶|][x]\n\n[x]: /tea\n\n结束");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn moving_down_to_the_end_of_a_folded_reference_ends_outside_it() {
    let text = "一个比链接长的句子\n\n[茶][x]\n\n[x]: /tea\n\n结束";
    let (mut app, dir) = live_doc("md-cold-reference-down", text);
    put_caret(&mut app, "句子", true);
    settle(&mut app);
    assert!(app.markdown_key(&Key::Named(NamedKey::ArrowDown), false));
    assert_eq!(
        with_caret(&app),
        "一个比链接长的句子\n\n[茶][x]|\n\n[x]: /tea\n\n结束"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_small_drag_at_a_folded_reference_end_cannot_select_the_hidden_label() {
    let text = "前 [茶][x]\n\n[x]: /tea\n\n结束";
    for delta in [-0.2, 22.] {
        let (mut app, dir) = live_doc("md-cold-reference-drag", text);
        let md = &app.preview.markdown;
        let laid = md.session.layout.as_ref().unwrap();
        let (cx, cy, h) = laid.caret_point("前 [茶".len()).unwrap();
        let x = laid.left() + cx;
        let y = md.area.y - md.scroll() + cy + h / 2.;
        app.on_mouse_move(x + 12., y);
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_move(x + delta, y);
        app.on_mouse_up(MouseButton::Left);
        settle(&mut app);
        assert_eq!(
            app.editor.active().unwrap().selection,
            plinth_core::Selection::point("前 [茶][x]".chars().count()),
            "{delta}"
        );
        app.run(plinth_editor::Command::Insert("7".into()));
        assert_eq!(with_caret(&app), "前 [茶][x]7|\n\n[x]: /tea\n\n结束");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn home_at_the_first_visible_word_stops_outside_inline_markers() {
    for body in [
        "[茶][x]",
        "[茶][]",
        "[茶]",
        "[茶](./x)",
        "**[茶][x]**",
        "[**茶**][x]",
        "**茶**",
        "`茶`",
        "~~茶~~",
        "==茶==",
        "***茶***",
        "[茶][unknown]",
        "茶",
    ] {
        let tail = "\n\n[x]: /tea\n[茶]: /tea\n\n结束";
        let text = format!("{body}{tail}");
        let (mut app, dir) = live_doc("md-home-markers", &text);
        assert!(app.markdown_key(&Key::Named(NamedKey::Home), false));
        assert_eq!(with_caret(&app), format!("|{text}"), "{body}");
        settle(&mut app);
        assert!(app.markdown_key(&Key::Named(NamedKey::Home), false));
        assert_eq!(with_caret(&app), format!("|{text}"), "{body}");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn home_keeps_the_heading_quote_and_list_margins_before_inline_syntax() {
    for margin in ["- ", "1. ", "> ", "# ", "> - "] {
        let line = "[茶][x]\n\n[x]: /tea\n\n结束";
        let text = format!("{margin}{line}");
        let (mut app, dir) = live_doc("md-home-margin", &text);
        assert!(app.markdown_key(&Key::Named(NamedKey::Home), false));
        assert_eq!(with_caret(&app), format!("{margin}|{line}"));
        settle(&mut app);
        app.run(plinth_editor::Command::Insert("7".into()));
        assert_eq!(with_caret(&app), format!("{margin}7|{line}"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn home_in_a_nested_item_stays_in_front_of_its_hidden_inline_markers() {
    for margin in [
        "甲  \n",
        "> 甲\n> ",
        "- 甲\n  - ",
        "- 甲\n  - # ",
        "1. 甲\n\n   ",
        "- 甲\n  - 乙  \n    ",
        "> 9. 甲\n>    - 乙\n>      ",
        "> 1. 甲\n>\n>    ",
        "- 甲\n  - 乙\n\n    ",
        "> 1. 甲\n>    - 乙\n>\n>      ",
    ] {
        for inline in ["**茶**", "[茶](./x)", "`茶`", "~~[茶][x]~~", "***茶***"] {
            let text = format!("{margin}{inline} 后\n\n[x]: /tea");
            let (mut app, dir) = live_editing_doc("md-home-child-format", &text, "后", |_| {});
            let before = caret_screen_y(&app);
            let home = Key::Named(NamedKey::Home);
            assert!(app.markdown_key(&home, false));
            let mut target = text.clone();
            target.insert(margin.len(), '|');
            assert_eq!(with_caret(&app), target);
            settle(&mut app);
            assert!((caret_screen_y(&app) - before).abs() < 1., "{text}");
            assert!(app.markdown_key(&home, false));
            assert_eq!(with_caret(&app), target);
            app.run(plinth_editor::Command::Insert("7".into()));
            assert_eq!(with_caret(&app), target.replace('|', "7|"));
            app.run(plinth_editor::Command::Undo);
            assert_eq!(with_caret(&app), target);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn end_after_deeply_indented_list_prose_respects_the_actual_paragraph() {
    for margin in [
        "- 甲\n  - 乙\n\n    ",
        "- 甲\n  - 乙  \n    ",
        "> 9. 甲\n>    - 乙\n>      ",
        "> 1. 甲\n>    - 乙\n>\n>      ",
    ] {
        for inline in ["**茶**", "[茶](./x)", "`茶`", "~~[茶][x]~~"] {
            let line = format!("{margin}前 {inline}");
            let tail = "\n\n[x]: /tea\n\n结束";
            let (mut app, dir) =
                live_editing_doc("md-end-deep-prose", &format!("{line}{tail}"), "前", |_| {});
            assert!(app.markdown_key(&Key::Named(NamedKey::End), false));
            assert_eq!(with_caret(&app), format!("{line}|{tail}"));
            app.run(plinth_editor::Command::Insert("7".into()));
            assert_eq!(with_caret(&app), format!("{line}7|{tail}"));
            app.run(plinth_editor::Command::Undo);
            assert_eq!(with_caret(&app), format!("{line}|{tail}"));
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn shift_home_preserves_the_anchor_and_selects_the_whole_link() {
    let text = "- [茶][x] 后\n\n[x]: /tea";
    let (mut app, dir) = live_doc("md-home-select", text);
    put_caret(&mut app, " 后", false);
    let pos = "- [茶][x]".chars().count();
    app.pointer.modifiers = ModifiersState::SHIFT;
    assert!(app.markdown_key(&Key::Named(NamedKey::Home), false));
    app.pointer.modifiers = ModifiersState::empty();
    let selected = plinth_core::Selection::new(pos, 2);
    assert_eq!(app.editor.active().unwrap().selection, selected);
    app.run(plinth_editor::Command::Insert("7".into()));
    assert_eq!(with_caret(&app), "- 7| 后\n\n[x]: /tea");
    app.run(plinth_editor::Command::Undo);
    assert_eq!(doc_text(&app), text);
    assert_eq!(app.editor.active().unwrap().selection, selected);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn home_stays_on_the_current_display_row_inside_a_long_span() {
    let text = format!("**{}**", "甲".repeat(180));
    let (mut app, dir) = live_doc("md-home-wrapped", &text);
    app.start_live_editing();
    settle(&mut app);
    let second = {
        let laid = app.preview.markdown.session.layout.as_ref().unwrap();
        let mut spans = laid.spans(0..1);
        let (_, _, _, first, ..) = spans.next().unwrap();
        let (_, _, _, _, _, span, _, _) = spans
            .find(|&(_, _, _, y, ..)| y > first)
            .expect("第二显示行");
        span.source.unwrap() as usize
    };
    assert!(second > 2 && text.is_char_boundary(second));
    put_caret(&mut app, &text[..second + "甲甲".len()], true);
    assert!(app.markdown_key(&Key::Named(NamedKey::Home), false));
    assert_eq!(app.live_caret_source(), Some(second));
    app.run(plinth_editor::Command::Insert("7".into()));
    assert_eq!(
        with_caret(&app),
        format!("{}7|{}", &text[..second], &text[second..])
    );
    std::fs::remove_dir_all(dir).unwrap();
}
