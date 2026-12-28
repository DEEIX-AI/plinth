//! 引用定义可在编辑窗口之外。分别核对首帧的解析版本和追平后的链接。
use super::*;
use plinth_core::Selection;
use plinth_preview::note_links::LinkTarget;

fn check_frame(app: &App, text: &str, caret: usize, settled: bool) {
    let doc = app.editor.active().unwrap();
    assert_eq!(doc_text(app), text);
    assert_eq!(doc.selection, Selection::point(caret));
    if !app.preview.markdown.is_checked(doc) {
        assert!(!settled, "修订 {:?} 未追平", doc.revision);
        assert!(!app.markdown_hits_current() || app.hits.markdown_links.is_empty());
        return;
    }
    let parsed = app.preview.markdown.session.parsed.as_deref().unwrap();
    // links_with_text 返回可见文字的原文范围，不含两侧方括号。
    let label = if text.starts_with('中') { 4..7 } else { 1..4 };
    assert_eq!(
        parsed.links_with_text(),
        [(label, LinkTarget::LocalPath("/url".into()), "foo")],
        "修订 {:?} 已追平，{text:?}, settled={settled}",
        doc.revision
    );
    assert_parsed_matches_full(app);
}

#[test]
fn quoted_reference_survives_typing_commit_undo_and_redo() {
    for eol in ["\n", "\r\n"] {
        for prefix in [
            "", "> ", "> - ", "- ", "- > ", "> 10. ", "> > ", ">>", ">\t", "   > ", ">",
        ] {
            let source = format!("[foo]{eol}{eol}{prefix}[foo]: /url{eol}");
            for anchor in ["", "[foo]"] {
                let at = anchor.len();
                let mut edited = source.clone();
                edited.insert(at, '中');
                for input in [Type("中"), Commit("中")] {
                    let (mut app, dir) = live_editing_doc("md-ref", &source, anchor, |app| {
                        app.config.ui_animations = Some(false);
                    });
                    check_frame(&app, &source, at, true);
                    for (action, text, caret) in [
                        (input, &edited, at + 1),
                        (Undo, &source, at),
                        (Redo, &edited, at + 1),
                    ] {
                        let before = app.editor.active().unwrap().revision;
                        action.apply(&mut app);
                        paint_once(&mut app);
                        let revision = app.editor.active().unwrap().revision;
                        assert_ne!(revision, before, "{action:?}");
                        check_frame(&app, text, caret, false);
                        assert_live_settled(&mut app);
                        assert_eq!(app.editor.active().unwrap().revision, revision);
                        check_frame(&app, text, caret, true);
                    }
                    std::fs::remove_dir_all(dir).unwrap();
                }
            }
        }
    }
}

#[test]
fn quoted_reference_tracks_definition_edits() {
    let source = "[foo]\n\n> [foo]: /url\n";
    for (old, new, target) in [("foo", "bar", None), ("/url", "/new", Some("/new"))] {
        let (mut app, dir) = live_editing_doc("md-ref-def", source, "", |_| {});
        let at = source.rfind(old).unwrap();
        app.editor.active_mut().unwrap().selection = Selection::new(at, at + old.len());
        Type(new).apply(&mut app);
        assert_live_settled(&mut app);
        assert_eq!(
            doc_text(&app),
            format!("{}{}{}", &source[..at], new, &source[at + old.len()..])
        );
        let full = assert_parsed_matches_full(&app);
        let expected = target.map(|url| (1..4, LinkTarget::LocalPath(url.into()), "foo"));
        assert_eq!(full.links_with_text(), expected.as_slice());
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn quoted_reference_click_opens_the_local_note_after_typing() {
    for background in [false, true] {
        let (mut app, dir) = live_editing_doc(
            "md-ref-click",
            "[foo]\n\n> [foo]: target.md\n",
            "target.md",
            |app| {
                app.config.markdown_link_click = Some(plinth_config::LinkClickBehavior::Open);
            },
        );
        std::fs::write(dir.join("target.md"), "目标笔记").unwrap();
        let original = app.editor.active().unwrap().id;
        let rect = app.hits.markdown_links[0].0;
        set_caret(&mut app, "", false);
        app.preview.markdown.background_only = background;
        Type("中").apply(&mut app);
        paint_once(&mut app);
        if background {
            assert!(
                !app.preview
                    .markdown
                    .is_checked(app.editor.active().unwrap())
            );
            click(&mut app, (rect.x + rect.w / 2., rect.y + rect.h / 2.));
            assert_eq!(app.editor.active().unwrap().id, original);
        }
        put_caret(&mut app, "target.md", true);
        assert_parsed_matches_full(&app);
        // 按新原文的字节位置点击 foo 中间，避免沿用旧帧矩形。
        click_at(&mut app, "中[f".len());
        assert_eq!(doc_text(&app), "目标笔记");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn quoted_reference_still_points_across_a_half_typed_fence() {
    for eol in ["\n", "\r\n"] {
        for mark in ["```", "~~~"] {
            let original = format!("文中 [Foo]{eol}{eol}{eol}{eol}> - [foo]: /url{eol}");
            let prefix = format!("文中 [Foo]{eol}{eol}");
            let at = prefix.len();
            let mut draft = original.clone();
            draft.insert_str(at, mark);
            for background in [false, true] {
                let (mut app, dir) = live_editing_doc("md-ref-fence", &original, &prefix, |app| {
                    app.config.ui_animations = Some(false);
                });
                app.preview.markdown.background_only = background;
                let label = "文中 [".len();
                for (action, open) in [(Type(mark), true), (Undo, false), (Redo, true)] {
                    action.apply(&mut app);
                    paint_once(&mut app);
                    let expected = if open { &draft } else { &original };
                    assert_eq!(&doc_text(&app), expected);
                    let end = if open { at + mark.len() } else { at };
                    assert_eq!(
                        app.editor.active().unwrap().selection,
                        Selection::point(expected[..end].chars().count())
                    );
                    assert_live_settled(&mut app);
                    let full = assert_parsed_for_editing(&app, plinth_richtext::ByteOffset(end));
                    assert_eq!(full.has_transient_blocks, open);
                    assert_eq!(
                        full.links_with_text(),
                        [(
                            label..label + 3,
                            LinkTarget::LocalPath("/url".into()),
                            "Foo"
                        )]
                    );
                }
                std::fs::remove_dir_all(dir).unwrap();
            }
        }
    }
}

#[test]
fn leaving_a_resolved_reference_skips_the_label_even_after_editing_its_text() {
    let right = Key(NamedKey::ArrowRight);
    for eol in ["\n", "\r\n"] {
        let gap = eol.repeat(2);
        let long = format!("{}{gap}", "下午的记录放在第二行。 ".repeat(8)).repeat(63);
        for (before, after) in [
            (String::new(), format!("{gap}[Name]: /abc")),
            (long.clone(), format!("{gap}> [name]: /abc")),
            (format!("[NAME]: /abc{gap}{long}"), String::new()),
        ] {
            let line = |body: &str| format!("{before}{body} 来了{after}");
            for exit in [right, TAB] {
                let trace = compare(
                    "引用定义与光标不在同一段",
                    &line("[茶][Name]"),
                    "[茶",
                    &[
                        Character("7", KeyCode::Digit7),
                        exit,
                        Commit("外"),
                        Undo,
                        Redo,
                    ],
                );
                check_state(&trace.states[0], &line("[茶7|][Name]"), "仍在可见文字中");
                for index in [1, 3] {
                    check_state(&trace.states[index], &line("[茶7][Name]|"), "在标签之后");
                }
                for index in [2, 4] {
                    check_state(
                        &trace.states[index],
                        &line("[茶7][Name]外|"),
                        "正文不改标签",
                    );
                }
            }
        }
    }
}

#[test]
fn only_resolved_labels_can_be_crossed_as_a_unit() {
    for (source, expected) in [
        ("[茶][] 后\n\n[茶]: /url", "[茶][]| 后\n\n[茶]: /url"),
        ("[茶][名] 后", "[茶]|[名] 后"),
        ("[茶][名] 后\n\n[名] /url", "[茶]|[名] 后\n\n[名] /url"),
        (
            "`[茶][名]` 后\n\n[名]: /url",
            "`[茶]|[名]` 后\n\n[名]: /url",
        ),
        (
            "\\[茶][名] 后\n\n[名]: /url",
            "\\[茶]|[名] 后\n\n[名]: /url",
        ),
    ] {
        for exit in [Key(NamedKey::ArrowRight), TAB] {
            let trace = compare("由解析器确认引用", source, "[茶", &[exit]);
            check_state(&trace.states[0], expected, &format!("{exit:?} {source}"));
        }
    }
    let trace = compare(
        "向右扩选不跳过标签",
        "[茶][名] 后\n\n[名]: /url",
        "[茶",
        &[ExtendRight],
    );
    assert_eq!(trace.states[0].selection, Selection::new(2, 3));
}

#[test]
fn the_reference_exit_depends_on_the_changed_span_not_the_input_alphabet() {
    let prefix = format!("{}\n\n", "下午的记录放在第二行。 ".repeat(8)).repeat(63);
    assert!(prefix.len() > plinth_richtext::mapping::COMMAND_PARSE_BYTES);
    let note = |body: &str| format!("{prefix}{body} 后\n\n[名]: /url");
    for (action, text) in [
        (Commit("，"), "茶单，"),
        (Commit("🧋"), "茶单🧋"),
        (Commit("e\u{301}"), "茶单e\u{301}"),
        (Key(NamedKey::Backspace), "茶"),
        (PlainClipboard(" 新版"), "茶单 新版"),
        (Commit("**新**"), "茶单**新**"),
    ] {
        for exit in [Key(NamedKey::ArrowRight), TAB] {
            let trace = compare(
                "改动可见文字，定义未变",
                &note("[茶单][名]"),
                "茶单",
                &[action, exit],
            );
            check_state(&trace.states[0], &note(&format!("[{text}|][名]")), "改文字");
            check_state(
                &trace.states[1],
                &note(&format!("[{text}][名]|")),
                "越过标签",
            );
        }
    }
}

#[test]
fn completing_a_split_reference_with_a_paste_uses_the_current_paragraph() {
    let prefix = format!("{}\n\n", "一天写很久。".repeat(15)).repeat(63);
    assert!(prefix.len() > plinth_richtext::mapping::COMMAND_PARSE_BYTES);
    let note = |line: &str| format!("{prefix}{line} 后\n\n[x]: /tea");
    for exit in [Key(NamedKey::ArrowRight), TAB] {
        let trace = compare(
            "补齐链接开头后立即离开",
            &note("][x]"),
            &prefix,
            &[Clipboard("新 [茶"), exit, Commit("外"), Undo, Redo],
        );
        for (i, line) in [
            "新 [茶|][x]",
            "新 [茶][x]|",
            "新 [茶][x]外|",
            "新 [茶][x]|",
            "新 [茶][x]外|",
        ]
        .iter()
        .enumerate()
        {
            check_state(&trace.states[i], &note(line), line);
        }
    }
}

#[test]
fn pasting_a_literal_opening_bracket_does_not_create_a_reference_exit() {
    for (exit, expected) in [
        (Key(NamedKey::ArrowRight), "&#91;茶]|[x]"),
        (TAB, "&#91;茶 |][x]"),
    ] {
        let trace = compare(
            "要求粘贴纯文本时，左括号仍是正文",
            "][x] 后\n\n[x]: /tea",
            "",
            &[PlainClipboard("[茶"), exit],
        );
        check_state(
            &trace.states[0],
            "&#91;茶|][x] 后\n\n[x]: /tea",
            "左括号转义",
        );
        check_state(
            &trace.states[1],
            &format!("{expected} 后\n\n[x]: /tea"),
            "按普通正文移动或缩进",
        );
    }
}

#[test]
fn a_link_in_one_long_paragraph_keeps_its_label_after_the_next_write() {
    let long = "字".repeat(plinth_richtext::mapping::COMMAND_PARSE_BYTES / 3 + 1);
    for (start, tail, input, added, movement) in [
        (
            format!("{long} "),
            " 后".to_owned(),
            Character("7", KeyCode::Digit7),
            "7",
            Key(NamedKey::ArrowRight),
        ),
        (
            "> 前 ".to_owned(),
            format!(" 后\r\n> {long}"),
            Commit("，🧋"),
            "，🧋",
            TAB,
        ),
        (
            format!("> {long} "),
            " 后".to_owned(),
            PlainClipboard(" 新版"),
            " 新版",
            Key(NamedKey::ArrowRight),
        ),
    ] {
        let note = |line: &str| format!("{start}{line}{tail}\r\n\r\n[x]: /tea");
        let initial = note("[茶][x]");
        let moved = note(&format!("[茶{added}][x]|"));
        let typed = note(&format!("[茶{added}][x]外|"));
        let trace = compare(
            "同一段落超过局部解析预算",
            &initial,
            "[茶",
            &[input, movement, Commit("外"), Undo, Redo],
        );
        for (i, expected) in [(1, &moved), (2, &typed), (3, &moved), (4, &typed)] {
            check_state(&trace.states[i], expected, "落点与下一键");
        }
    }
}

#[test]
fn returning_to_inline_markup_after_a_neighbor_edit_keeps_the_next_character_outside() {
    let long = "字".repeat(5_500);
    let note = |text: &str| format!("{long} 上 {text} 后\n\n[x]: /tea");
    let right = Key(NamedKey::ArrowRight);
    let enter = Commit("7");
    let cases: &[(&str, &str, &[Action], &str)] = &[
        (
            "甲[茶][x]",
            "甲[茶][x]",
            &[enter, LEFT, LEFT, LEFT, LEFT, LEFT, right],
            "甲[茶][x]|7",
        ),
        (
            "甲[茶][x]",
            "甲",
            &[enter, right, right, right],
            "甲7[茶][x]|",
        ),
        (
            "甲**茶**",
            "甲",
            &[enter, right, right, right, right],
            "甲7**茶**|",
        ),
        (
            "甲",
            "甲",
            &[Clipboard("[茶][x]"), LEFT, LEFT, LEFT, LEFT, right],
            "甲[茶][x]|",
        ),
        (
            "甲[茶][x]",
            "甲[茶",
            &[Commit("🍵"), Commit("新"), LEFT, right, TAB],
            "甲[茶🍵新][x]|",
        ),
    ];
    for &(body, anchor, moves, expected) in cases {
        let mut actions = moves.to_vec();
        actions.extend([Commit("外"), Undo, Redo]);
        let trace = compare(
            "改完相邻正文，进入标记，再离开",
            &note(body),
            anchor,
            &actions,
        );
        let outside = note(expected);
        let typed = outside.replace('|', "外|");
        for (i, text) in [&outside, &typed, &outside, &typed].iter().enumerate() {
            check_state(
                &trace.states[moves.len() - 1 + i],
                text,
                "离开、续写、撤销和重做",
            );
        }
    }
}
