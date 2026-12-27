//! 实际字符按键、粘贴和组字是三条不同路径。每一步都要验证定界符两侧的落点。
mod references;
mod visual;
use super::*;
use winit::keyboard::KeyCode;

const LEFT: Action = Key(NamedKey::ArrowLeft);
const TAB: Action = Key(NamedKey::Tab);
const STAR: Action = Character("*", KeyCode::Digit8);
const TILDE: Action = Character("~", KeyCode::Backquote);
const TICK: Action = Character("`", KeyCode::Backquote);

fn sequence(name: &str, steps: &[(Action, &str)]) {
    let keys: Vec<_> = steps.iter().map(|&(key, _)| key).collect();
    for eol in ["\n", "\r\n"] {
        let prefix = format!("前文{eol}{eol}9 ");
        let suffix = format!("{eol}{eol}后文");
        let trace = compare(name, &format!("{prefix}{suffix}"), &prefix, &keys);
        for (i, (key, body)) in steps.iter().enumerate() {
            check_state(
                &trace.states[i],
                &format!("{prefix}{body}{suffix}"),
                &format!("{name} {eol:?} step {} {key:?}", i + 1),
            );
        }
    }
}

#[test]
fn typed_delimiters_close_once_and_reenter_at_the_inner_edge() {
    for (name, key, mark) in [("I01–I02", STAR, "*"), ("删除线", TILDE, "~")] {
        let steps = [
            (key, "*|*"),
            (key, "**|"),
            (Type("1"), "**1|"),
            (key, "**1*|*"),
            (key, "**1**|"),
            (Type("2"), "**1**2|"),
            (LEFT, "**1**|2"),
            (LEFT, "**1*|*2"),
            (LEFT, "**1|**2"),
            (Type("7"), "**17|**2"),
            (TAB, "**17**|2"),
        ];
        let expected = steps.map(|(_, want)| want.replace('*', mark));
        let replay = steps
            .iter()
            .zip(&expected)
            .map(|(&(key, _), want)| (key, want.as_str()))
            .collect::<Vec<_>>();
        sequence(name, &replay);
    }
}

#[test]
fn pasted_code_and_typed_pairs_keep_following_text_outside() {
    sequence(
        "I03",
        &[
            (Clipboard("`1`"), "`1`|"),
            (Type("2"), "`1`2|"),
            (LEFT, "`1`|2"),
            (LEFT, "`1|`2"),
            (Type("7"), "`17|`2"),
        ],
    );
    sequence(
        "中文行内代码",
        &[
            (TICK, "`|`"),
            (Commit("文"), "`文|`"),
            (TICK, "`文`|"),
            (Type("2"), "`文`2|"),
            (LEFT, "`文`|2"),
            (LEFT, "`文|`2"),
            (TAB, "`文`|2"),
            (Commit("外"), "`文`外|2"),
        ],
    );
}

#[test]
fn tab_exits_the_entire_link_before_typing() {
    for target in ["笔记.md", "文(一).md", r"文\)稿.md", r#"a.md "注)释""#] {
        let link = format!("[中]({target})");
        let source = format!("前文\n\n{link}尾");
        let trace = compare(target, &source, "[中", &[TAB, Type("7"), Undo, Redo]);
        for (i, body) in ["|", "7|", "|", "7|"].iter().enumerate() {
            check_state(&trace.states[i], &format!("前文\n\n{link}{body}尾"), target);
        }
    }
}

#[test]
fn replacing_a_link_label_follows_the_reveal_before_preedit() {
    let source = "前文 [名字](https://a.example) 后文\r\n";
    let start = "前文 [".chars().count();
    for (origin, expected) in [
        ("前文", "前文 替换 后文\r\n"),
        ("前文 [名", "前文 [替换](https://a.example) 后文\r\n"),
    ] {
        for frames in [0, 1, 3] {
            let (mut app, dir) = live_editing_doc("link-composition", source, origin, |app| {
                app.config.ui_animations = Some(false)
            });
            app.select(start + 2, start);
            let selection = app.editor.active().unwrap().selection;
            let before = app.markdown_operation_range().unwrap();
            app.on_ime(Ime::Preedit("替".into(), Some((3, 3))));
            for _ in 0..frames {
                paint_once(&mut app);
                assert_eq!(app.markdown_operation_range(), Some(before.clone()));
            }
            app.on_ime(Ime::Commit("替换".into()));
            assert_eq!(doc_text(&app), expected, "{origin:?} {frames}");
            Undo.apply(&mut app);
            assert_eq!(doc_text(&app), source);
            assert_eq!(app.editor.active().unwrap().selection, selection);
            Redo.apply(&mut app);
            assert_eq!(doc_text(&app), expected);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}
