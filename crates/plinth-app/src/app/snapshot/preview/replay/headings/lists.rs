//! 从空项退格进入上一项，在该项中写标题、多个说明段，最后才新增同级项。
use super::*;
use winit::keyboard::KeyCode;

const HASH: Action = Character("#", KeyCode::Digit3);
const SPACE: Action = Character(" ", KeyCode::Space);

fn item(source: &str, anchor: &str) -> (App, CaseDir) {
    open_case("md-item-heading", source, anchor, focused_editor)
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
            result.expect_at(at, &expected, head);
        }
    }
}

#[test]
fn list_heading_draft_keeps_the_item_row_through_ime_and_undo() {
    for level in 1..=6 {
        let (mut app, _dir) = item("- 甲", "甲");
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
    }
}

#[test]
fn saved_heading_and_body_stay_with_their_numbered_parent() {
    use plinth_preview::markdown::Block;
    for eol in ENDINGS {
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
        let path = dir.file("LIVE.md");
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
    }
}

#[test]
fn first_line_heading_is_a_draft_but_enter_still_continues_the_list() {
    for (marker, next) in [("- ", "- "), ("9. ", "10. "), ("1. 父\n   - ", "   - ")] {
        let (mut app, _dir) = item(marker, marker);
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
    }
}

#[test]
fn crossing_a_list_heading_confirms_only_the_edited_row() {
    let prefix = "1. 父\n   - # 同名\n\n     ";
    let tail = "\n\n     后文\n2. 尾";
    let (mut app, _dir) = item(&format!("{prefix}{tail}"), prefix);
    steps(&mut app, &[HASH, SPACE, Type("同名")]);
    assert_eq!(visible(&app).matches('#').count(), 1, "{:?}", visible(&app));
    assert_eq!(visible(&app).matches("同名").count(), 2);
    Key(NamedKey::ArrowDown).apply(&mut app);
    paint_once(&mut app);
    assert!(!visible(&app).contains('#'), "{:?}", with_caret(&app));
    steps(&mut app, &[Key(NamedKey::ArrowUp)]);
    assert!(!visible(&app).contains('#'));
    assert_eq!(doc_text(&app), format!("{prefix}# 同名{tail}"));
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
    result.expect_at(2, "- 甲  \n  3\n- |", "首段");
    result.expect_at(10, "- 甲  \n  3\n- 4\n\n  5  \n  6\n\n  7|", "说明段");
}

#[test]
fn split_at_the_start_or_middle_keeps_the_parent_and_selection() {
    for eol in ENDINGS {
        let gap = format!("{eol}{eol}  ");
        let prefix = format!("- 甲{gap}");
        let tail = format!("{eol}{eol}- 乙");
        let source = format!("{prefix}说明{tail}");
        for (left, right) in [("", "说明"), ("说", "明")] {
            let first = format!("{prefix}{left}");
            let (mut app, _dir) = item(&source, &first);
            steps(&mut app, &[ENTER]);
            let split = format!("{first}{gap}|{right}{tail}");
            assert_eq!(with_caret(&app), split);
            steps(&mut app, &[Undo]);
            assert_eq!(with_caret(&app), format!("{first}|{right}{tail}"));
            steps(&mut app, &[Redo, Type("7")]);
            assert_eq!(with_caret(&app), split.replace('|', "7|"));
        }
        let (mut app, _dir) = item(&source, "说明");
        steps(&mut app, &[ExtendLeft]);
        let selection = app.replay_doc().selection;
        assert_eq!(selection.range().len(), 1);
        steps(&mut app, &[ENTER]);
        assert_eq!(with_caret(&app), format!("{prefix}说{gap}|{tail}"));
        steps(&mut app, &[Undo]);
        assert_eq!(doc_text(&app), source);
        assert_eq!(app.replay_doc().selection, selection);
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
        let (mut app, _dir) = item(&format!("{prefix}{tail}"), &prefix);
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
    }
}

#[test]
fn nested_heading_opens_a_child_peer_without_renumbering_the_next_parent() {
    let head = "> 9. 准备\n>    - 工具";
    let tail = "\n> 10. 验收\n>     - 原有";
    let body = format!("{head}\n>\n>      # 清单\n>\n>      带伞\n>\n>      带水");
    for eol in ENDINGS {
        let source = format!("{head}{tail}").replace('\n', eol);
        let pending = format!("{body}\n>\n>      |{tail}").replace('\n', eol);
        let peer = format!("{body}\n>\n>    - |{tail}").replace('\n', eol);
        for heading in [&[HASH, SPACE, Commit("清单")][..], &[Clipboard("# 清单")]] {
            let mut actions = vec![ENTER, BACK];
            actions.extend_from_slice(heading);
            actions.extend([ENTER, Type("带伞"), ENTER, Type("带水"), ENTER]);
            let blank = actions.len() - 1;
            actions.extend([ENTER, Undo, Redo, Type("新")]);
            let name = format!("{eol:?} {heading:?}");
            let replay = compare(&name, &source, "工具", &actions);
            for (state, expected) in replay.states[blank..]
                .iter()
                .zip([&pending, &peer, &pending, &peer])
            {
                check_state(state, expected, &name);
            }
            // 只改变两次回车之间的绘制，避免一次额外的重排改变新项的层级。
            for between in [None, Some(paint_once as fn(&mut App)), Some(settle)] {
                let (mut app, dir) = item(&source, "工具");
                steps(&mut app, &actions[..blank]);
                ENTER.apply(&mut app);
                if let Some(draw) = between {
                    draw(&mut app);
                }
                assert_eq!(with_caret(&app), pending, "{name}");
                for (&key, expected) in actions[blank + 1..].iter().zip(&replay.states[blank + 1..])
                {
                    steps(&mut app, &[key]);
                    let doc = app.replay_doc();
                    assert_eq!(doc.text().rope().unwrap(), &expected.text, "{name} {key:?}");
                    assert_eq!(doc.selection, expected.selection, "{name} {key:?}");
                }
                assert_eq!(with_caret(&app), peer.replace('|', "新|"));
                app.save_active();
                app.wait_for_saves();
                let path = dir.file("LIVE.md");
                assert_eq!(
                    std::fs::read_to_string(&path).unwrap(),
                    peer.replace('|', "新")
                );
                let mut reopened = app_with(&path, false);
                reopened.set_preview_mode(PreviewMode::Preview);
                settle(&mut reopened);
                assert_nested_children(&reopened);
            }
        }
    }
}

fn assert_nested_children(app: &App) {
    use plinth_preview::markdown::Block;
    let parsed = assert_parsed_matches_full(app);
    let [Block::Quote(_, blocks)] = &parsed.blocks[..] else {
        panic!("{:?}", parsed.blocks);
    };
    let [Block::List(Some(9), parents)] = &blocks[..] else {
        panic!("{blocks:?}");
    };
    assert_eq!(parents.len(), 2);
    let [Block::Paragraph(first), Block::List(None, children)] = &parents[0].blocks[..] else {
        panic!("{parents:?}");
    };
    assert_eq!(first.text, "准备");
    assert_eq!(children.len(), 2);
    assert!(matches!(&children[0].blocks[..],
        [Block::Paragraph(p), Block::Heading(1, h), Block::Paragraph(a), Block::Paragraph(b)]
        if p.text == "工具" && h.text == "清单" && a.text == "带伞" && b.text == "带水"));
    assert!(matches!(&children[1].blocks[..], [Block::Paragraph(p)] if p.text == "新"));
    let [Block::Paragraph(last), Block::List(None, rest)] = &parents[1].blocks[..] else {
        panic!("{parents:?}");
    };
    assert_eq!(last.text, "验收");
    assert_eq!(rest.len(), 1);
    assert!(matches!(&rest[0].blocks[..], [Block::Paragraph(p)] if p.text == "原有"));
}

#[test]
fn a_quoted_item_can_start_a_heading_before_an_inner_block() {
    for eol in ENDINGS {
        for inner in [">     - 原有", ">     原有", "> ---"] {
            let anchor = "> 10. 验收";
            let text = format!("{anchor}{eol}{inner}");
            let prefix = format!("{anchor}  {eol}>     ");
            for (newline, continuation) in [(HardBreak, "  \n>     "), (ENTER, "\n> 11. ")] {
                let trace = compare(
                    "引用项内的内容列在子块之前",
                    &text,
                    anchor,
                    &[
                        Key(NamedKey::Delete),
                        HardBreak,
                        HASH,
                        newline,
                        Undo,
                        Redo,
                        Commit("中"),
                    ],
                );
                let heading = format!("{prefix}#{}", continuation.replace('\n', eol));
                for (i, want, draft) in [
                    (0, format!("{anchor}|{inner}"), false),
                    (1, format!("{prefix}|{inner}"), false),
                    (2, format!("{prefix}#|{inner}"), false),
                    (3, format!("{heading}|{inner}"), true),
                    (4, format!("{prefix}#|{inner}"), false),
                    (5, format!("{heading}|{inner}"), true),
                    (6, format!("{heading}中|{inner}"), true),
                ] {
                    trace.expect_at(i, &want, inner);
                    assert_eq!(
                        trace.evidence[i].drafting_heading(),
                        draft,
                        "{text:?} {newline:?} step={}",
                        i + 1
                    );
                }
            }
        }
    }
}

#[test]
fn starting_a_heading_before_a_quoted_rule_keeps_the_same_draft() {
    for eol in ENDINGS {
        for mark in ["---", "* * *", "___"] {
            let source = format!("前文{eol}{eol}{mark}{eol}{eol}后文");
            let keys = [
                ExtendLeft,
                Key(NamedKey::ArrowDown),
                Character(">", KeyCode::Period),
                HASH,
                SPACE,
                Commit("中"),
                Undo,
                Redo,
            ];
            let result = compare("在引用内的横线前起草", &source, "前文", &keys);
            for (i, middle, draft) in [
                (2, ">|", false),
                (3, ">#|", false),
                (4, "># |", true),
                (5, "># 中|", true),
                // 相邻键入按词合并，空格开始新词，紧跟的单字属于同一撤销单元。
                (6, ">#|", false),
                (7, "># 中|", true),
            ] {
                let expected = format!("前文{eol}{eol}{middle}{mark}{eol}{eol}后文");
                result.expect_at(i, &expected, &format!("{mark} step={}", i + 1));
                assert_eq!(
                    result.evidence[i].drafting_heading(),
                    draft,
                    "{mark} step={}",
                    i + 1
                );
            }
        }
    }
}

/// 在标题与原有说明之间插空段时，两个字节的列表缩进不能再变成两个可见空格。
/// 比较同一段填字前后的位置，并从屏幕反查空段的原文落点。
#[test]
fn an_empty_continuation_before_existing_text_starts_where_its_first_character_will_go() {
    for (head, body, next) in [
        ("- 准备", "  ", "- 验收"),
        ("- [x] 准备", "  ", "- 验收"),
        ("9. 准备", "   ", "10. 验收"),
        ("- 父\n  - 准备", "    ", "- 验收"),
        ("> 9. 准备", ">    ", "> 10. 验收"),
    ] {
        for eol in ENDINGS {
            let gap = format!("\n{}\n{body}", body.trim_end());
            for title in ["# 标题", "正文"] {
                let src = format!("{head}{gap}{title}{gap}说明\n{next}").replace('\n', eol);
                let (mut app, _dir) = item(&src, title);
                let column = |app: &App, byte| {
                    app.preview
                        .markdown
                        .session
                        .layout
                        .as_ref()
                        .unwrap()
                        .caret_point(byte)
                        .unwrap()
                        .0
                };
                let expected = column(&app, src.find('说').unwrap());
                ENTER.apply(&mut app);
                paint_once(&mut app);
                let first = app.ime.cursor.unwrap();
                let current = list_caret(&mut app);
                let at = app.live_caret_source().unwrap();
                let layout = app.preview.markdown.session.layout.as_ref().unwrap();
                let (x, y, h) = layout.caret_point(at).unwrap();
                assert!(
                    (x - expected).abs() < 0.5,
                    "{src:?} 空段 {x}，原有说明 {expected}"
                );
                assert_eq!(
                    layout.source_at(0., 0., x + layout.left(), y + h / 2.),
                    Some(at),
                    "{src:?}"
                );
                assert!(
                    (current.0 - first.x).abs() < 0.5,
                    "{src:?} 首帧 {first:?}，稳定后 {current:?}"
                );
                Commit("字").apply(&mut app);
                settle(&mut app);
                let written = column(&app, at);
                assert!(
                    (written - x).abs() < 0.5,
                    "{src:?} 空段 {x}，填字后 {written}"
                );
                Undo.apply(&mut app);
                let reopened = list_caret(&mut app);
                assert!(
                    (reopened.0 - current.0).abs() < 0.5,
                    "{src:?} 撤销后 {reopened:?}"
                );
            }
        }
    }
}

/// 结构缩进只算一次。作者随后补的空格在解析追平前后都应有宽度，每格都能点回原文。
#[test]
fn continuation_spaces_stay_visible_and_clickable_while_parsing() {
    for (head, body) in [
        ("- 准备", "  "),
        ("- 父\n  - 准备", "    "),
        ("> 9. 准备", ">    "),
    ] {
        let gap = format!("\n{}\n{body}", body.trim_end());
        let src = format!("{head}{gap}# 标题{gap}说明");
        for delayed in [false, true] {
            let (mut app, _dir) = item(&src, "标题");
            app.preview.markdown.background_only = delayed;
            ENTER.apply(&mut app);
            let at = app.live_caret_source().unwrap();
            let mut previous = None;
            for extra in 0..=3 {
                if extra > 0 {
                    SPACE.apply(&mut app);
                }
                paint_once(&mut app);
                let first = app.ime.cursor.unwrap();
                let (x, _) = list_caret(&mut app);
                assert!((x - first.x).abs() < 0.5, "{src:?} {extra} {x} {first:?}");
                if let Some(last) = previous {
                    assert!(x > last + 1., "{src:?} {extra} {last} → {x}");
                }
                previous = Some(x);
                assert_eq!(app.live_caret_source(), Some(at + extra));
                let layout = app.preview.markdown.session.layout.as_ref().unwrap();
                for byte in at..=at + extra {
                    let (left, y, h) = layout.caret_point(byte).unwrap();
                    assert_eq!(
                        layout.source_at(0., 0., layout.left() + left, y + h / 2.),
                        Some(byte),
                        "{src:?} {extra}"
                    );
                }
            }
        }
    }
}

/// 换段后光标只应停在能打字的位置。返回空段以后，由用户补的空格可以单独移动。
#[test]
fn horizontal_keys_cross_automatic_list_indent_but_keep_typed_spaces() {
    let right = Key(NamedKey::ArrowRight);
    for (head, body, next) in [
        ("- 准备", "  ", "- 验收"),
        ("- [x] 准备", "  ", "- 验收"),
        ("- 父\n  - 准备", "    ", "- 验收"),
        ("> 9. 准备", ">    ", "> 10. 验收"),
    ] {
        for eol in ENDINGS {
            let gap = format!("{eol}{}{eol}{body}", body.trim_end());
            let title = format!("{}{gap}# 标题", head.replace('\n', eol));
            let start = format!("{title}{gap}");
            for tail in [format!("{gap}说明{eol}{next}"), format!("{eol}{next}")] {
                let label = format!("{title}{tail}");
                let replay = compare(
                    &label,
                    &label,
                    "标题",
                    &[
                        ENTER,
                        LEFT,
                        right,
                        ExtendLeft,
                        ExtendRight,
                        SPACE,
                        LEFT,
                        right,
                        // 过一遍真正的行界，让 D12 的撤销分组不依赖打字用时。
                        LEFT,
                        LEFT,
                        right,
                        right,
                        Type("7"),
                        Undo,
                        Redo,
                    ],
                );
                let states = &replay.states;
                let end = title.chars().count();
                let empty = start.chars().count();
                check_state(&states[0], &format!("{start}|{tail}"), &label);
                check_state(&states[1], &format!("{title}|{gap}{tail}"), &label);
                assert_eq!(states[2], states[0], "{label:?}");
                assert_eq!(
                    states[3].selection,
                    plinth_core::Selection::new(empty, end),
                    "{label:?}"
                );
                assert_eq!(states[4], states[0], "{label:?}");
                check_state(&states[6], &format!("{start}| {tail}"), &label);
                check_state(&states[7], &format!("{start} |{tail}"), &label);
                check_state(&states[9], &format!("{title}|{gap} {tail}"), &label);
                assert_eq!(states[10], states[6], "{label:?}");
                assert_eq!(states[11], states[7], "{label:?}");
                check_state(&states[12], &format!("{start} 7|{tail}"), &label);
                assert_eq!(states[13], states[7], "{label:?}");
                assert_eq!(states[14], states[12], "{label:?}");
            }
        }
    }
}

/// 填入正文后和重新打开同一份文件时，分隔行仍不是额外的停靠点。
#[test]
fn entering_a_list_continuation_has_the_same_stops_after_filling_and_reopening() {
    let right = Key(NamedKey::ArrowRight);
    for (head, body, next) in [
        ("- 准备", "  ", "- 验收"),
        ("- 父\n  - 准备", "    ", "- 验收"),
        ("> 9. 准备", ">    ", "> 10. 验收"),
        ("> > - 准备", "> >   ", "> > - 验收"),
    ] {
        for eol in ENDINGS {
            let gap = format!("{eol}{}{eol}{body}", body.trim_end());
            let title = format!("{}{gap}# 标题", head.replace('\n', eol));
            let tail = format!("{gap}说明{eol}{next}");
            let start = format!("{title}{gap}");
            for typed in ["7", " 7"] {
                let written = format!("{start}{typed}{tail}");
                let mut actions = vec![ENTER, Type(typed)];
                actions.extend(std::iter::repeat_n(LEFT, typed.chars().count() + 1));
                actions.push(right);
                let fresh = compare(&written, &format!("{title}{tail}"), "标题", &actions);
                let reopened = compare(&written, &written, "标题", &[right, LEFT, right]);
                let at_title = format!("{title}|{gap}{typed}{tail}");
                let at_start = format!("{start}|{typed}{tail}");
                check_state(&fresh.states[actions.len() - 2], &at_title, &written);
                fresh.expect_final(&at_start, &written);
                reopened.expect_at(0, &at_start, &written);
                reopened.expect_at(1, &at_title, &written);
                reopened.expect_at(2, &at_start, &written);
            }
        }
    }
}

#[test]
fn leaving_a_new_paragraph_inside_a_list_keeps_it_reachable() {
    let up = Key(NamedKey::ArrowUp);
    let down = Key(NamedKey::ArrowDown);
    let end = Key(NamedKey::End);
    for (before, indent, following) in [
        ("- 父\n  - 子\n\n    ## 甲", "    ", "\n\n    乙"),
        ("- 父\n    - 子\n\n      ## 甲", "      ", "\n\n      乙"),
        ("1. 父\n   1. 子\n\n      ## 甲", "      ", "\n\n      乙"),
        ("- 子\n\n  甲", "  ", "\n\n  ### 乙"),
        ("- 子\n\n  ## 甲", "  ", "\n  - 乙"),
        (
            "> 1. 父\n>    - 子\n>\n>      甲",
            ">      ",
            "\n>\n>      乙",
        ),
    ] {
        for eol in ENDINGS {
            let gap = format!("{eol}{}{eol}{indent}", indent.trim_end());
            let head = before.replace('\n', eol);
            let tail = following.replace('\n', eol);
            let source = format!("{head}{tail}");
            let actions = [ENTER, up, end, ENTER, up, down, down, Type("x"), Undo, Redo];
            let replay = compare("重访项内空段", &source, "甲", &actions);
            replay.expect_at(5, &format!("{head}{gap}|{gap}{tail}"), "第一空段");
            let second = format!("{head}{gap}{gap}|{tail}");
            replay.expect_at(6, &second, "第二空段");
            replay.expect_at(8, &second, "撤销填字");
            replay.expect_final(&format!("{head}{gap}{gap}x|{tail}"), "填字后重做");

            // 各种时序可能一起折叠空段。另查正文位置，以及返回空段后实际交给输入法的光标。
            let (mut app, _dir) = item(&source, "甲");
            let distance = |app: &App| list_geometry::list_distance(app, '甲', '乙');
            let start = distance(&app);
            steps(&mut app, &[ENTER]);
            let after = distance(&app);
            let origin = list_caret(&mut app);
            assert!(after > start, "{source:?}");
            steps(&mut app, &[up]);
            let away = distance(&app);
            assert!((away - after).abs() < 0.5, "{source:?} {after} -> {away}");
            steps(&mut app, &[down]);
            let returned = list_caret(&mut app);
            assert!(
                (returned.0 - origin.0).abs() < 0.5 && (returned.1 - origin.1).abs() < 0.5,
                "{source:?} {origin:?} -> {returned:?}"
            );
            steps(&mut app, &[Type("x")]);
            let written = list_caret(&mut app);
            assert!(
                (written.1 - returned.1).abs() < 0.5,
                "{source:?} {returned:?} -> {written:?}"
            );
        }
    }
}

#[test]
fn a_list_paragraph_can_have_a_blank_before_and_a_hard_break_after() {
    for eol in ENDINGS {
        let source = "- 父\n  - 子\n\n    ## 甲\n\n    乙".replace('\n', eol);
        let up = Key(NamedKey::ArrowUp);
        let result = compare(
            "项内段前空段与段末续行",
            &source,
            "甲",
            &[
                ENTER,
                Key(NamedKey::ArrowDown),
                Key(NamedKey::End),
                HardBreak,
                up,
                up,
                Type("x"),
                Undo,
                Redo,
            ],
        );
        let row = "- 父\n  - 子\n\n    ## 甲\n\n    |\n\n    乙  \n    ".replace('\n', eol);
        result.expect_at(5, &row, "两次上移回到空段");
        result.expect_at(7, &row, "撤销后保留续行");
        result.expect_final(&row.replace('|', "x|"), "填字后重做");
    }
}
