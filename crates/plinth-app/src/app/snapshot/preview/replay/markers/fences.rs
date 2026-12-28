//! 围栏尚未完成时切走，再在后文编辑。
use super::*;

fn setup(app: &mut App) {
    app.config.ui_animations = Some(false);
    app.window.focused = true;
}

fn click_end(app: &mut App) {
    let layout = app.preview.markdown.session.layout.as_ref().unwrap();
    let (x, y, h) = layout.caret_point(doc_text(app).len()).unwrap();
    let pt = (
        layout.left() + x + 1.,
        app.preview.markdown.area.y - app.preview.markdown.scroll() + y + h / 2.,
    );
    click(app, pt);
    settle(app);
}

#[test]
fn leaving_a_partial_or_paired_fence_keeps_the_following_paragraph() {
    for mark in ["`", "~"] {
        for taps in 1..=4 {
            for eol in ["\n", "\r\n"] {
                let rest = format!("{eol}{eol}后文");
                let (mut app, dir) = live_editing_doc("md-fence-focus", &rest, "", setup);
                for _ in 0..taps.min(3) {
                    Character(mark, KeyCode::Backquote).apply(&mut app);
                    settle(&mut app);
                }
                let prefix = match taps {
                    1 => format!("{mark}|{mark}"),
                    2 => format!("{mark}{mark}|"),
                    _ => {
                        let fence = mark.repeat(3);
                        let lang = if taps == 4 {
                            Character("j", KeyCode::KeyJ).apply(&mut app);
                            settle(&mut app);
                            "j"
                        } else {
                            ""
                        };
                        format!("{fence}{lang}|{eol}{fence}")
                    }
                };
                assert_eq!(with_caret(&app), format!("{prefix}{rest}"));
                Key(NamedKey::Escape).apply(&mut app);
                settle(&mut app);
                click_end(&mut app);
                let source = format!("{}{rest}", prefix.replace('|', ""));
                assert_eq!(with_caret(&app), format!("{source}|"));
                Type("7").apply(&mut app);
                settle(&mut app);
                assert_eq!(with_caret(&app), format!("{source}7|"));
                assert!(app.live_leaf().is_some_and(|l| l.kind.is_prose()));
                assert!(
                    app.preview
                        .markdown
                        .session
                        .layout
                        .as_ref()
                        .unwrap()
                        .full_text()
                        .contains("后文7")
                );
                Undo.apply(&mut app);
                assert_eq!(doc_text(&app), source);
                std::fs::remove_dir_all(dir).unwrap();
            }
        }
    }
}

#[test]
fn pasted_opener_then_enter_closes_before_existing_prose() {
    for opener in ["```j", "~~~j", "```", "~~~"] {
        let (mut app, dir) = live_editing_doc("md-fence-paste", "\n\n后文", "", setup);
        Clipboard(opener).apply(&mut app);
        settle(&mut app);
        Key(NamedKey::Enter).apply(&mut app);
        settle(&mut app);
        let close = &opener[..3];
        assert_eq!(with_caret(&app), format!("{opener}\n|\n{close}\n\n后文"));
        click_end(&mut app);
        Type("7").apply(&mut app);
        settle(&mut app);
        assert_eq!(with_caret(&app), format!("{opener}\n\n{close}\n\n后文7|"));
        assert!(app.live_leaf().is_some_and(|l| l.kind.is_prose()));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn paste_then_click_away_keeps_following_text_outside_code() {
    for (open, close) in [
        ("```j", "```"),
        ("~~~js", "~~~"),
        ("````中文", "````"),
        ("~~~", "~~~"),
    ] {
        for eol in ["\n", "\r\n"] {
            let rest = format!("{eol}{eol}后文");
            let (mut app, dir) = live_editing_doc("md-pasted-fence-focus", &rest, "", setup);
            Clipboard(open).apply(&mut app);
            settle(&mut app);
            let paired = format!("{open}{eol}{close}{rest}");
            assert_eq!(with_caret(&app), format!("{open}|{eol}{close}{rest}"));
            Key(NamedKey::Escape).apply(&mut app);
            settle(&mut app);
            click_end(&mut app);
            Type("7").apply(&mut app);
            settle(&mut app);
            assert_eq!(with_caret(&app), format!("{paired}7|"));
            assert!(app.live_leaf().is_some_and(|l| l.kind.is_prose()));
            app.save_active();
            app.wait_for_saves();
            let path = dir.join("LIVE.md");
            assert_eq!(
                std::fs::read_to_string(&path).unwrap(),
                format!("{paired}7")
            );
            let mut reopened = app_with(&path, false);
            reopened.set_preview_mode(PreviewMode::Preview);
            settle(&mut reopened);
            click_end(&mut reopened);
            assert!(reopened.live_leaf().is_some_and(|l| l.kind.is_prose()));
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn paste_leaves_existing_fences_tables_and_literal_text_alone() {
    for (source, anchor, insert) in [
        ("\n代码\n```\n\n后文", "", "```j"),
        ("\n代码\n~~~~   \n\n后文", "", "~~~js"),
        ("```sh\n\n```\n\n后文", "```sh\n", "~~~js"),
        ("~~~\n\n~~~\n\n后文", "~~~\n", "```j"),
        ("\n\n后文", "", "```js\n原文\n```"),
        ("\n\n后文", "", "~~~js\n原文"),
        ("\n\n后文", "", "```a```"),
        ("首行\n\n后文", "首行", "```j"),
        ("首行\n\n后文", "", "~~~js"),
        ("\n\n", "", "~~~js"),
        ("", "", "```j"),
        ("| a | b |\n| --- | --- |\n| 1 | 2 |\n\n后文", "| a", "```j"),
    ] {
        let (mut app, dir) = live_editing_doc("md-fence-literal", source, anchor, setup);
        Clipboard(insert).apply(&mut app);
        settle(&mut app);
        assert_eq!(
            doc_text(&app),
            format!("{anchor}{insert}{}", &source[anchor.len()..]),
            "{source:?}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn source_mode_pastes_an_opener_literally() {
    let (mut app, dir) = live_editing_doc("md-fence-source", "\n\n后文", "", setup);
    app.set_preview_mode(PreviewMode::Source);
    settle(&mut app);
    Clipboard("```j").apply(&mut app);
    assert_eq!(doc_text(&app), "```j\n\n后文");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn paired_paste_in_the_middle_undoes_in_one_step() {
    for eol in ["\n", "\r\n"] {
        let prefix = format!("前文{eol}{eol}");
        let rest = format!("{eol}{eol}后文");
        let (mut app, dir) = live_editing_doc(
            "md-pasted-fence-undo",
            &format!("{prefix}{rest}"),
            &prefix,
            setup,
        );
        Clipboard("~~~js").apply(&mut app);
        settle(&mut app);
        let paired = format!("{prefix}~~~js|{eol}~~~{rest}");
        assert_eq!(with_caret(&app), paired);
        Undo.apply(&mut app);
        settle(&mut app);
        assert_eq!(with_caret(&app), format!("{prefix}|{rest}"));
        Redo.apply(&mut app);
        settle(&mut app);
        assert_eq!(with_caret(&app), paired);
        Type("x").apply(&mut app);
        assert_eq!(with_caret(&app), format!("{prefix}~~~jsx|{eol}~~~{rest}"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
