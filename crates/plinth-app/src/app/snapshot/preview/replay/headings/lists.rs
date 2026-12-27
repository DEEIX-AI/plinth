//! 从空项退格进入上一项，在该项中写标题、多个说明段，最后才新增同级项。
use super::*;
use winit::keyboard::KeyCode;

const HASH: Action = Character("#", KeyCode::Digit3);
const SPACE: Action = Character(" ", KeyCode::Space);

fn item(source: &str, anchor: &str) -> (App, std::path::PathBuf) {
    live_editing_doc("md-item-heading", source, anchor, |app| {
        app.config.ui_animations = Some(false);
        app.window.focused = true;
    })
}

fn steps(app: &mut App, actions: &[Action]) {
    for action in actions {
        action.apply(app);
        settle(app);
    }
}

#[test]
fn list_heading_keeps_following_paragraphs_until_empty_enter() {
    for (head, margin, next) in [
        ("- 甲", "  ", "- "),
        ("9. 甲", "   ", "10. "),
        ("- [x] 甲", "  ", "- [ ] "),
        ("1. 父\n   - 甲", "     ", "   - "),
        ("> > 1. 甲", "> >    ", "> > 2. "),
    ] {
        let gap = format!("\n{}\n{margin}", margin.trim_end());
        let title = format!("{head}{gap}# 标题");
        let first = format!("{title}{gap}甲段");
        let last = format!("{first}{gap}乙段");
        let pending = format!("{last}{gap}|");
        let sibling = format!("{last}\n{}\n{next}|", margin.trim_end());
        let result = compare(
            head,
            head,
            "甲",
            &[
                ENTER,
                BACK,
                HASH,
                SPACE,
                Commit("标题"),
                ENTER,
                Type("甲段"),
                ENTER,
                Type("乙段"),
                ENTER,
                ENTER,
                Undo,
                Redo,
                Type("7"),
            ],
        );
        for (at, expected) in [
            (1, format!("{head}{gap}|")),
            (4, format!("{title}|")),
            (5, format!("{title}{gap}|")),
            (7, format!("{first}{gap}|")),
            (9, pending.clone()),
            (10, sibling.clone()),
            (11, pending),
            (12, sibling.clone()),
            (13, sibling.replace('|', "7|")),
        ] {
            check_state(&result.states[at], &expected, head);
        }
    }
}

#[test]
fn list_heading_draft_keeps_the_item_row_through_ime_and_undo() {
    for level in 1..=6 {
        let (mut app, dir) = item("- 甲", "甲");
        for action in [ENTER, BACK] {
            action.apply(&mut app);
            settle(&mut app);
        }
        let body = app.ime.cursor.unwrap();
        let marks = "#".repeat(level);
        for action in std::iter::repeat_n(HASH, level).chain([SPACE]) {
            action.apply(&mut app);
            paint_once(&mut app);
            for _ in 0..2 {
                let rect = app.ime.cursor.unwrap();
                let text = visible(&app);
                assert!(text.contains('#'), "{level}: {text:?}");
                assert_eq!(rect.h, body.h, "{level}: {text:?}");
                assert!(
                    (rect.y - body.y).abs() < 0.5,
                    "{level}: {} -> {}",
                    body.y,
                    rect.y
                );
                settle(&mut app);
            }
        }
        app.on_ime(Ime::Preedit("pin".into(), Some((3, 3))));
        settle(&mut app);
        assert!(visible(&app).contains(&format!("{marks} pin")));
        app.on_ime(Ime::Preedit(String::new(), None));
        assert_eq!(with_caret(&app), format!("- 甲\n\n  {marks} |"));
        Commit("标题").apply(&mut app);
        settle(&mut app);
        let title = format!("- 甲\n\n  {marks} 标题");
        assert!(visible(&app).contains(&format!("{marks} 标题")));
        for action in [ENTER, Undo, Redo] {
            action.apply(&mut app);
            settle(&mut app);
            if action == Undo {
                assert_eq!(with_caret(&app), format!("{title}|"));
                assert!(visible(&app).contains(&format!("{marks} 标题")));
            } else {
                assert_eq!(with_caret(&app), format!("{title}\n\n  |"));
                assert!(!visible(&app).contains('#'));
                assert!((app.ime.cursor.unwrap().x - body.x).abs() < 0.5);
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn saved_heading_and_body_stay_with_their_numbered_parent() {
    use plinth_preview::markdown::Block;
    for eol in ["\n", "\r\n"] {
        let source = "> 9. 准备\n> 10. 验收\n>     - 原有".replace('\n', eol);
        let (mut app, dir) = item(&source, "准备");
        steps(&mut app, &[ENTER, BACK, Clipboard("## 标题")]);
        assert!(visible(&app).contains("## 标题"), "{:?}", visible(&app));
        steps(&mut app, &[ENTER, Type("3"), ENTER, Type("4"), ENTER]);
        let head = "> 9. 准备\n>\n>    ## 标题\n>\n>    3\n>\n>    4\n>\n";
        let pending = format!("{head}>    |\n> 10. 验收\n>     - 原有").replace('\n', eol);
        let sibling = format!("{head}> 10. |\n> 11. 验收\n>     - 原有").replace('\n', eol);
        assert_eq!(with_caret(&app), pending);
        steps(&mut app, &[ENTER]);
        assert_eq!(with_caret(&app), sibling);
        steps(&mut app, &[Undo]);
        assert_eq!(with_caret(&app), pending);
        steps(&mut app, &[Redo, Type("新")]);
        app.save_active();
        app.wait_for_saves();
        let path = dir.join("LIVE.md");
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            sibling.replace('|', "新")
        );
        let mut reopened = app_with(&path, false);
        reopened.set_preview_mode(PreviewMode::Preview);
        settle(&mut reopened);
        let parsed = assert_parsed_matches_full(&reopened);
        let [Block::Quote(_, blocks)] = &parsed.blocks[..] else {
            panic!("{:?}", parsed.blocks)
        };
        let [Block::List(Some(9), items)] = &blocks[..] else {
            panic!("{blocks:?}")
        };
        assert_eq!(items.len(), 3);
        assert!(matches!(&items[0].blocks[..],
            [Block::Paragraph(p), Block::Heading(2, h), Block::Paragraph(a), Block::Paragraph(b)]
            if p.text == "准备" && h.text == "标题" && a.text == "3" && b.text == "4"));
        assert!(matches!(&items[2].blocks[..],
            [Block::Paragraph(p), Block::List(None, children)] if p.text == "验收" && children.len() == 1));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn first_line_heading_is_a_draft_but_enter_still_continues_the_list() {
    for (marker, next) in [("- ", "- "), ("9. ", "10. "), ("1. 父\n   - ", "   - ")] {
        let (mut app, dir) = item(marker, marker);
        steps(&mut app, &[HASH, SPACE, BACK, Type("7")]);
        assert_eq!(with_caret(&app), format!("{marker}#7|"));
        steps(&mut app, &[LEFT, SPACE]);
        assert!(
            visible(&app).contains("# 7"),
            "{marker} {:?}",
            visible(&app)
        );
        steps(&mut app, &[Key(NamedKey::ArrowRight), ENTER, Type("8")]);
        assert_eq!(with_caret(&app), format!("{marker}# 7\n{next}8|"));
        assert!(!visible(&app).contains('#'));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn crossing_a_list_heading_confirms_only_the_edited_row() {
    let prefix = "1. 父\n   - # 同名\n\n     ";
    let tail = "\n\n     后文\n2. 尾";
    let (mut app, dir) = item(&format!("{prefix}{tail}"), prefix);
    steps(&mut app, &[HASH, SPACE, Type("同名")]);
    assert_eq!(visible(&app).matches('#').count(), 1, "{:?}", visible(&app));
    assert_eq!(visible(&app).matches("同名").count(), 2);
    Key(NamedKey::ArrowDown).apply(&mut app);
    paint_once(&mut app);
    assert!(!visible(&app).contains('#'), "{:?}", with_caret(&app));
    steps(&mut app, &[Key(NamedKey::ArrowUp)]);
    assert!(!visible(&app).contains('#'));
    assert_eq!(doc_text(&app), format!("{prefix}# 同名{tail}"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_hard_break_does_not_create_an_independent_list_paragraph() {
    let actions = [
        HardBreak,
        Type("3"),
        ENTER,
        Type("4"),
        ENTER,
        BACK,
        Type("5"),
        HardBreak,
        Type("6"),
        ENTER,
        Type("7"),
    ];
    let result = compare("首段和说明段内的换行", "- 甲", "甲", &actions);
    check_state(&result.states[2], "- 甲  \n  3\n- |", "首段");
    check_state(
        &result.states[10],
        "- 甲  \n  3\n- 4\n\n  5  \n  6\n\n  7|",
        "说明段",
    );
}

#[test]
fn split_at_the_start_or_middle_keeps_the_parent_and_selection() {
    for eol in ["\n", "\r\n"] {
        let gap = format!("{eol}{eol}  ");
        let prefix = format!("- 甲{gap}");
        let tail = format!("{eol}{eol}- 乙");
        let source = format!("{prefix}说明{tail}");
        for (left, right) in [("", "说明"), ("说", "明")] {
            let first = format!("{prefix}{left}");
            let (mut app, dir) = item(&source, &first);
            steps(&mut app, &[ENTER]);
            let split = format!("{first}{gap}|{right}{tail}");
            assert_eq!(with_caret(&app), split);
            steps(&mut app, &[Undo]);
            assert_eq!(with_caret(&app), format!("{first}|{right}{tail}"));
            steps(&mut app, &[Redo, Type("7")]);
            assert_eq!(with_caret(&app), split.replace('|', "7|"));
            std::fs::remove_dir_all(dir).unwrap();
        }
        let (mut app, dir) = item(&source, "说明");
        steps(&mut app, &[ExtendLeft]);
        let selection = app.editor.active().unwrap().selection;
        assert_eq!(selection.range().len(), 1);
        steps(&mut app, &[ENTER]);
        assert_eq!(with_caret(&app), format!("{prefix}说{gap}|{tail}"));
        steps(&mut app, &[Undo]);
        assert_eq!(doc_text(&app), source);
        assert_eq!(app.editor.active().unwrap().selection, selection);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn list_heading_burst_keeps_nearby_headings_and_the_caret() {
    for margin in ["  ", ">    "] {
        let head = if margin.starts_with('>') {
            "> 1. "
        } else {
            "- "
        };
        let gap = format!("\n{}\n{margin}", margin.trim_end());
        let prefix = format!("{head}## 原有{gap}");
        let tail = format!("{gap}## 后文\n\n末行");
        let (mut app, dir) = item(&format!("{prefix}{tail}"), &prefix);
        app.preview.markdown.cost = Some(std::time::Duration::from_millis(25));
        for key in [HASH, HASH, SPACE, Type("新")] {
            key.apply(&mut app);
        }
        paint_once(&mut app);
        for _ in 0..2 {
            assert_eq!(with_caret(&app), format!("{prefix}## 新|{tail}"));
            let shown = visible(&app);
            assert!(
                shown.contains("## 新")
                    && shown.matches('#').count() == 2
                    && ["原有", "后文", "末行"].iter().all(|s| shown.contains(s)),
                "{shown:?}"
            );
            settle(&mut app);
        }
        let end = doc_text(&app).len();
        click_at(&mut app, end);
        assert!(!visible(&app).contains('#'));
        steps(&mut app, &[Type("7")]);
        assert_eq!(with_caret(&app), format!("{prefix}## 新{tail}7|"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
