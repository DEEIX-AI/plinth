//! 从文档刚打开、光标还没有接触到行尾的状态起步。
use super::*;

pub(super) fn line_end(app: &mut App, extend: bool) {
    app.pointer.modifiers = if extend {
        ModifiersState::SHIFT
    } else {
        ModifiersState::empty()
    };
    let key = if cfg!(target_os = "macos") {
        app.pointer.modifiers |= command_modifiers();
        NamedKey::ArrowRight
    } else {
        NamedKey::End
    };
    named_key(app, key);
    app.pointer.modifiers = ModifiersState::empty();
}

fn setup(app: &mut App) {
    app.window.focused = true;
    app.config.ui_animations = Some(false);
}

#[test]
fn newly_opened_trailing_space_precedes_typed_bold_and_pasted_code() {
    let star = Character("*", KeyCode::Digit8);
    let left = Key(NamedKey::ArrowLeft);
    for (keys, expected) in [
        (&[Type("7")][..], "9 7"),
        (
            &[
                star,
                star,
                Type("1"),
                star,
                star,
                Type("2"),
                left,
                left,
                left,
                Type("7"),
            ][..],
            "9 **17**2",
        ),
        (
            &[Clipboard("`1`"), Type("2"), left, left, Type("7")][..],
            "9 `17`2",
        ),
    ] {
        let (mut app, dir) = live_editing_doc("md-open-end", "9 ", "", setup);
        line_end(&mut app, false);
        assert_eq!(with_caret(&app), "9 |");
        for key in keys {
            key.apply(&mut app);
            settle(&mut app);
        }
        assert_eq!(doc_text(&app), expected);
        app.save_active();
        app.wait_for_saves();
        assert_eq!(
            std::fs::read_to_string(dir.join("LIVE.md")).unwrap(),
            expected
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn keyboard_end_includes_horizontal_whitespace_only_on_the_current_line() {
    let mut errors = vec![];
    for eol in ["\n", "\r\n"] {
        for row in [
            "前文   ",
            "前文\t",
            "- 内容  ",
            "> 正文  ",
            "## 标题 ",
            "前文 **粗体**  ",
            "文字 `代码` ",
            "文 [链接](a.md) ",
            "尾　",
        ] {
            let src = format!("{row}{eol}{eol}结尾");
            let anchor = if row.starts_with("##") {
                "## "
            } else if row.starts_with(['-', '>']) {
                &row[..2]
            } else {
                ""
            };
            let (mut app, dir) = live_editing_doc("md-end-row", &src, anchor, setup);
            line_end(&mut app, true);
            let sel = app.editor.active().unwrap().selection;
            if sel.head != row.chars().count() || sel.anchor != anchor.chars().count() {
                errors.push(format!("{eol:?} {row:?} {sel:?}, {:?}", frame(&app, 0)));
            }
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
    assert!(errors.is_empty(), "{errors:#?}");
}

#[test]
fn click_at_right_edge_of_inactive_row_reaches_its_trailing_space() {
    for row in ["9  ", "前文   ", "文 **强调** ", "文 `代码` ", "- 列表项  "] {
        let src = format!("{row}\n\n末行");
        let (mut app, dir) = live_editing_doc("md-end-click", &src, "末行", setup);
        let layout = app.preview.markdown.session.layout.as_ref().unwrap();
        let (_, y, h) = layout.caret_point(row.trim_end().len()).unwrap();
        let point = (
            layout.left() + 280.,
            app.preview.markdown.area.y - app.preview.markdown.scroll() + y + h / 2.,
        );
        click(&mut app, point);
        settle(&mut app);
        assert_eq!(with_caret(&app), format!("{row}|\n\n末行"));
        Type("7").apply(&mut app);
        assert_eq!(doc_text(&app), format!("{row}7\n\n末行"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn active_spaces_keep_distinct_click_positions_before_moving_to_the_end() {
    let (mut app, dir) = live_editing_doc("md-end-stops", "9   ", "", setup);
    let layout = app.preview.markdown.session.layout.as_ref().unwrap();
    let mut prev = 0.;
    for at in 1..=4 {
        let (x, _, _) = layout.caret_point(at).unwrap();
        assert!(x > prev, "{at}, prev={prev}, x={x}, {:?}", frame(&app, 0));
        prev = x;
    }
    let (x, y, h) = layout.caret_point(2).unwrap();
    let point = (
        layout.left() + x,
        app.preview.markdown.area.y - app.preview.markdown.scroll() + y + h / 2.,
    );
    click(&mut app, point);
    assert_eq!(with_caret(&app), "9 |  ");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn end_on_a_wrapped_row_stays_at_the_visual_boundary() {
    let text = "Writing a note in Plinth should keep each word near its neighbours. ".repeat(4);
    let (mut app, dir) = live_editing_doc("md-end-wrap", &text, "Writing", |app| {
        setup(app);
        app.config.markdown_content_width = Some(420);
    });
    let layout = app.preview.markdown.session.layout.as_ref().unwrap();
    let at = layout.block_at(0).unwrap().lines()[0].chars.end;
    assert!(at < text.len() && text[..at].ends_with(' '));
    line_end(&mut app, false);
    assert_eq!(app.live_caret_source(), Some(at));
    Type("7").apply(&mut app);
    assert_eq!(doc_text(&app), format!("{}7{}", &text[..at], &text[at..]));
    std::fs::remove_dir_all(dir).unwrap();
}
