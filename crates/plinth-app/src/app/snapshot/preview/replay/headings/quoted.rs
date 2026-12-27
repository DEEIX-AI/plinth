use super::*;
use winit::keyboard::KeyCode;

const SPACE: Action = Character(" ", KeyCode::Space);
const HASH: Action = Character("#", KeyCode::Digit3);

fn quoted(source: &str, anchor: &str) -> (App, std::path::PathBuf) {
    live_editing_doc("md-quote-heading", source, anchor, |app| {
        app.config.ui_animations = Some(false);
        app.window.focused = true;
    })
}

fn steps(app: &mut App, keys: &[Action]) {
    for key in keys {
        key.apply(app);
        settle(app);
    }
}

#[test]
fn quoted_heading_waits_for_enter_and_leaves_no_trailing_quote() {
    for prefix in ["> ", "> > ", "> > > "] {
        for eol in ["\n", "\r\n"] {
            let suffix = format!("{eol}{eol}后文");
            let (mut app, dir) = quoted(&format!("{prefix}{suffix}"), prefix);
            steps(&mut app, &[HASH]);
            let h = app.ime.cursor.unwrap().h;
            for (key, shown) in [(SPACE, "# "), (Type("6"), "# 6")] {
                key.apply(&mut app);
                paint_once(&mut app);
                for _ in 0..2 {
                    assert!(
                        visible(&app).starts_with(shown.trim_end()),
                        "{:?} {:?}",
                        visible(&app),
                        with_caret(&app)
                    );
                    assert_eq!(app.ime.cursor.unwrap().h, h);
                    settle(&mut app);
                }
            }
            let head = format!("{prefix}# 6{eol}{}{eol}{prefix}7", prefix.trim_end());
            steps(&mut app, &[ENTER, Type("7")]);
            assert_eq!(with_caret(&app), format!("{head}|{suffix}"));
            assert!(!visible(&app).contains('#'));
            steps(&mut app, &[ENTER]);
            let pending = with_caret(&app);
            steps(&mut app, &[ENTER]);
            let outer = &prefix[2..];
            let exited = format!("{head}{eol}{}{eol}{outer}|{suffix}", outer.trim_end());
            assert_eq!(with_caret(&app), exited);
            steps(&mut app, &[Undo]);
            assert_eq!(with_caret(&app), pending);
            steps(&mut app, &[Redo]);
            assert_eq!(with_caret(&app), exited);
            Type("8").apply(&mut app);
            app.save_active();
            app.wait_for_saves();
            assert_eq!(
                std::fs::read_to_string(dir.join("LIVE.md")).unwrap(),
                exited.replace('|', "8")
            );
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn quote_backspace_only_retracts_the_typed_separator() {
    for prefix in ["> ", "> > ", "> 旧文\n> ", "> # 同名\n>\n> "] {
        let (mut app, dir) = quoted(prefix, prefix);
        steps(&mut app, &[HASH, SPACE, BACK, Type("7")]);
        assert_eq!(with_caret(&app), format!("{prefix}#7|"));
        steps(&mut app, &[LEFT, SPACE]);
        assert!(visible(&app).contains("# 7"));
        assert_eq!(visible(&app).matches('#').count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn empty_quote_exits_one_level_and_keeps_handwritten_gaps() {
    let mark = Character(">", KeyCode::Period);
    for (source, keys, expected) in [
        ("", &[mark, SPACE, ENTER, Type("8")][..], "8|"),
        ("> ", &[ENTER, Type("8")], "8|"),
        ("> > ", &[ENTER, Type("8")], "> 8|"),
        (
            "> > ",
            &[Type("6"), ENTER, ENTER, Type("8")],
            "> > 6\n>\n> 8|",
        ),
        (
            "> > ",
            &[Type("6"), ENTER, ENTER, ENTER, Type("8")],
            "> > 6\n\n8|",
        ),
        ("> 旧文\n>\n> ", &[ENTER, Type("8")], "> 旧文\n>\n\n8|"),
        (
            "> 旧文\n>\n> ",
            &[Type("6"), ENTER, ENTER, Type("8")],
            "> 旧文\n>\n> 6\n\n8|",
        ),
    ] {
        let (mut app, dir) = quoted(source, source);
        steps(&mut app, keys);
        assert_eq!(with_caret(&app), expected, "{source:?}");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn quoted_heading_burst_and_composition_preserve_siblings() {
    let prefix = "> # 同名\n>\n> > ";
    let (mut app, dir) = quoted(&format!("{prefix}\n> > ## 下文\n\n末行"), prefix);
    app.preview.markdown.cost = Some(std::time::Duration::from_millis(25));
    for key in [HASH, SPACE, Type("6")] {
        key.apply(&mut app);
    }
    paint_once(&mut app);
    for _ in 0..2 {
        let shown = visible(&app);
        assert!(
            shown.contains("# 6")
                && shown.matches('#').count() == 1
                && shown.contains("同名")
                && shown.contains("下文")
                && shown.contains("末行"),
            "{shown:?}"
        );
        settle(&mut app);
    }
    app.on_ime(Ime::Preedit("wen".into(), Some((3, 3))));
    settle(&mut app);
    assert!(visible(&app).contains("# 6wen"));
    app.on_ime(Ime::Preedit(String::new(), None));
    steps(&mut app, &[Commit("文")]);
    assert!(visible(&app).contains("# 6文"));
    let end = doc_text(&app).len();
    click_at(&mut app, end);
    assert!(!visible(&app).contains('#'));
    assert_eq!(
        doc_text(&app),
        format!("{prefix}# 6文\n> > ## 下文\n\n末行")
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn arrows_confirm_the_quoted_heading_before_composing_in_another_leaf() {
    let (mut app, dir) = quoted("> \n>\n> 下文", "> ");
    steps(
        &mut app,
        &[HASH, SPACE, Type("6"), Key(NamedKey::ArrowDown)],
    );
    assert!(!visible(&app).contains('#'));
    assert!(
        app.live_caret_source().unwrap() >= "> # 6\n>\n> ".len(),
        "{:?}",
        with_caret(&app)
    );
    app.on_ime(Ime::Preedit("wen".into(), Some((3, 3))));
    settle(&mut app);
    let shown = visible(&app);
    assert!(
        shown.contains("wen") && shown.starts_with("6\n"),
        "{shown:?}"
    );
    app.on_ime(Ime::Preedit(String::new(), None));
    steps(&mut app, &[Commit("文")]);
    assert!(!visible(&app).contains('#'));
    std::fs::remove_dir_all(dir).unwrap();
}
