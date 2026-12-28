//! 实际字符按键、粘贴和组字是三条不同路径。每一步都要验证定界符两侧的落点。
mod edges;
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

#[test]
fn replacing_across_indented_paragraphs_closes_emphasis_before_the_new_word() {
    for eol in ["\n", "\r\n"] {
        for mark in ["**", "*", "~~"] {
            let first = format!("{mark}甲乙{mark}");
            let start = format!("{mark}甲");
            let source = format!("{first}{eol}{eol}丁");
            let result = compare(
                "跨段扩选后缩进，立刻输入中文",
                &source,
                &start,
                &[ExtendDown, TAB, Commit("中"), Undo, Redo],
            );
            let indented = format!("\u{3000}{first}{eol}{eol}\u{3000}丁");
            let expected = format!("\u{3000}{mark}甲{mark}中|");
            assert_eq!(result.states[1].text, indented);
            check_state(&result.states[2], &expected, "中文不继承左边的格式");
            assert_eq!(result.states[3].text, indented);
            assert_eq!(result.states[3].selection, result.states[1].selection);
            check_state(&result.states[4], &expected, "重做只覆盖同一选区");
        }
    }
}

#[test]
fn replacing_across_indented_paragraphs_respects_both_edges_in_long_notes() {
    let body = "~~甲乙~~\n\n**后文**";
    for (before, after) in [
        (String::new(), "远处的文字\n\n".repeat(1200)),
        ("远处的文字\n\n".repeat(1200), String::new()),
    ] {
        let note = format!("{before}{body}\n\n{after}");
        assert!(note.len() > plinth_richtext::mapping::COMMAND_PARSE_BYTES);
        for slow in [false, true] {
            let (mut app, dir) = live_editing_doc("replace-after-tab", &note, "~~甲", |app| {
                app.config.ui_animations = Some(false)
            });
            app.preview.markdown.background_only = slow;
            let start = before.chars().count() + "~~甲".chars().count();
            let end = start + "乙~~\n\n**后".chars().count();
            app.select(end, start);
            TAB.apply(&mut app);
            let selection = app.editor.active().unwrap().selection;
            if !slow {
                settle(&mut app);
            }
            Commit("中").apply(&mut app);
            let expected = format!("{before}\u{3000}~~甲~~中|**文**\n\n{after}");
            assert!(
                with_caret(&app) == expected,
                "两端都应保留各自的格式，慢解析 {slow}"
            );
            Undo.apply(&mut app);
            assert_eq!(app.editor.active().unwrap().selection, selection);
            assert!(
                doc_text(&app)
                    == format!("{before}\u{3000}~~甲乙~~\n\n\u{3000}**后文**\n\n{after}")
            );
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}
