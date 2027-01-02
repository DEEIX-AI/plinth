use super::*;

const TAB: Action = Key(NamedKey::Tab);
const BACK: Action = Key(NamedKey::Backspace);
const LEFT: Action = Key(NamedKey::ArrowLeft);
const RIGHT: Action = Key(NamedKey::ArrowRight);

#[test]
fn prose_tab_preference_changes_only_future_paragraph_edits() {
    use crate::layout::Setting;
    for (prefix, body) in [("", "English"), ("前文\r\n\r\n> ", "正文"), (" ", "Text")] {
        let source = format!("{prefix}{body}");
        let (mut app, dir) = open_case("md-prose-tab", &source, prefix, |_| {});
        let path = dir.file("config.json");
        app.store.config_path = Some(path.clone());
        assert_eq!(app.segmented_index(Setting::ProseTabIndent), 0);
        app.set_segmented_choice(Setting::MarkdownIndentSize, 1);
        app.set_segmented_choice(Setting::ProseTabIndent, 1);
        let (saved, issues) = plinth_config::Config::load_from(&path);
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(saved.markdown_prose_tab_ascii, Some(true));
        assert_eq!(app.segmented_index(Setting::ProseTabIndent), 1);
        for (key, gap) in [
            (TAB, "  "),
            (BACK, ""),
            (Undo, "  "),
            (Redo, ""),
            (TAB, "  "),
            (TAB, "  "),
            (Outdent, ""),
        ] {
            key.apply(&mut app);
            settle(&mut app);
            assert_eq!(with_caret(&app), format!("{prefix}{gap}|{body}"), "{key:?}");
        }
        TAB.apply(&mut app);
        app.set_segmented_choice(Setting::ProseTabIndent, 0);
        let (reset, issues) = plinth_config::Config::load_from(&path);
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(reset.markdown_prose_tab_ascii, None);
        assert_eq!(with_caret(&app), format!("{prefix}  |{body}"));
        TAB.apply(&mut app);
        settle(&mut app);
        assert_eq!(with_caret(&app), format!("{prefix}  　　|{body}"));
    }
}

#[test]
fn ascii_prose_tab_does_not_pair_preexisting_spaces_or_heading_indents() {
    for (prefix, press_tab, left) in [("  ", false, " "), ("# ", true, "#  ")] {
        let source = format!("{prefix}Text");
        let (mut app, _dir) = open_case("md-tab-back", &source, prefix, |app| {
            app.set_segmented_choice(crate::layout::Setting::ProseTabIndent, 1);
        });
        if press_tab {
            TAB.apply(&mut app);
        }
        BACK.apply(&mut app);
        settle(&mut app);
        assert_eq!(with_caret(&app), format!("{left}|Text"));
    }
}

#[test]
fn heading_gap_is_visible_and_navigable() {
    for prefix in ["# ", "## ", "### ", "#### ", "##### ", "###### ", "> ## "] {
        let anchor = format!("上一段\n\n{prefix}");
        let text = format!("{anchor}你好");
        let (mut app, _dir) = open_case("md-tab-h", &text, &anchor, focused_editor);
        let origin = app.ime.cursor.unwrap();
        TAB.apply(&mut app);
        settle(&mut app);
        let pos = app.ime.cursor.unwrap();
        assert!(
            pos.x > origin.x && pos.y == origin.y,
            "{prefix:?} {:?} {origin:?} -> {pos:?}",
            with_caret(&app)
        );
        let gap = app.live_caret_source().unwrap() - anchor.len();
        LEFT.apply(&mut app);
        Type("3").apply(&mut app);
        assert_eq!(
            doc_text(&app),
            format!("{anchor}{}3 你好", " ".repeat(gap - 1))
        );
        Undo.apply(&mut app);
        RIGHT.apply(&mut app);
        Outdent.apply(&mut app);
        assert_eq!(with_caret(&app), format!("{anchor}|你好"));
        Type(" ").apply(&mut app);
        BACK.apply(&mut app);
        assert_eq!(with_caret(&app), format!("{anchor}|你好"));
    }
}

#[test]
fn existing_heading_gap() {
    for (action, left) in [(BACK, 5), (Outdent, 4)] {
        let (mut app, _dir) = open_case("md-tab-before", "##       世界", "##       ", |_| {});
        action.apply(&mut app);
        assert_eq!(with_caret(&app), format!("## {}|世界", " ".repeat(left)));
    }
}

#[test]
fn first_list_item_tab_preserves_children() {
    let (mut app, _dir) = open_case("md-tab-list", "- 甲\n  - 子\n- 乙", "- ", |_| {});
    TAB.apply(&mut app);
    assert_eq!(with_caret(&app), "- 　|甲\n  - 子\n- 乙");
    Outdent.apply(&mut app);
    assert_eq!(with_caret(&app), "- |甲\n  - 子\n- 乙");
    put_caret(&mut app, "甲", true);
    TAB.apply(&mut app);
    assert!(with_caret(&app).starts_with("- 甲 |") || with_caret(&app).starts_with("- 甲  |"));
}

#[test]
fn repeated_indent_keeps_independent_prose() {
    for pre in ["", "- 列表\n\n", "1. 列表\r\n\r\n"] {
        let src = format!("{pre}正文");
        let (mut app, _dir) = open_case("md-tab-prose", &src, pre, |_| {});
        for action in [TAB, TAB, LEFT, Type("中")] {
            action.apply(&mut app);
        }
        settle(&mut app);
        assert_eq!(with_caret(&app), format!("{pre}　　　中|　正文"));
        let parsed = assert_parsed_matches_full(&app);
        assert!(matches!(
            parsed.blocks.last(),
            Some(plinth_preview::markdown::Block::Paragraph(_))
        ));
    }
}

#[test]
fn cross_block_and_delayed_inputs() {
    for (src, anchor, keys, expected) in [
        (
            "## 二级\n\n### 三级",
            "### ",
            &[TAB, LEFT, Type("3")][..],
            "## 二级\n\n###  3| 三级",
        ),
        (
            "##### 五级\n\n###### 六级",
            "###### ",
            &[Type(" "), LEFT, Type("2")],
            "##### 五级\n\n###### 2| 六级",
        ),
        (
            "上一段\n\n##       定位",
            "定位",
            &[LEFT, LEFT, LEFT, Type("1")],
            "上一段\n\n##      1| 定位",
        ),
        ("# ", "# ", &[TAB, Type("1")], "#   1|"),
        ("## \t\t\t标题", "## \t\t\t", &[BACK, Outdent], "## \t|标题"),
        ("- 首项\n- 次项", "次项", &[TAB, Outdent], "- 首项\n- 次项|"),
        (
            "- 首项\n- 次项",
            "- ",
            &[TAB, LEFT, RIGHT, Commit("拼"), Undo, Redo],
            "- 　拼|首项\n- 次项",
        ),
        (
            "- 列表\n\n正文",
            "- 列表\n\n",
            &[TAB, TAB, Outdent, LEFT, RIGHT, BACK],
            "- 列表\n\n　|正文",
        ),
        ("　　English", "　　", &[BACK], "　|English"),
        ("　English", "　", &[Outdent], "|English"),
        ("English", "", &[TAB, BACK, Undo, Redo], "|English"),
        ("中间", "中", &[TAB, LEFT, RIGHT, Outdent], "中|间"),
        (
            "正文",
            "",
            &[TAB, Type(" "), TAB, LEFT, RIGHT, Outdent, BACK, Outdent],
            "|正文",
        ),
        (
            "> ## 引用",
            "> ## ",
            &[TAB, TAB, BACK, LEFT, Commit("字")],
            "> ##   字| 引用",
        ),
    ] {
        let replay = compare(src, src, anchor, keys);
        let (left, right) = expected.split_once('|').unwrap();
        let last = replay.states.last().unwrap();
        assert_eq!(last.text.to_string(), format!("{left}{right}"), "{src:?}");
        assert_eq!(
            last.selection,
            plinth_core::Selection::point(left.chars().count()),
            "{src:?}"
        );
    }
}

#[test]
fn selected_prose_preserves_text_direction_and_structure() {
    use plinth_core::Selection;
    for (src, expected) in [
        ("中文", "　　中文"),
        ("English", "　　English"),
        (
            "甲\r\n\r\n## 乙\r\n\r\n> 丙",
            "　　甲\r\n\r\n##   乙\r\n\r\n> 　　丙",
        ),
        ("- 首项\n\n独立", "- 　首项\n\n　　独立"),
    ] {
        for backward in [true, false] {
            let (mut app, _dir) = open_case("md-tab-select", src, src, |_| {});
            let sel = |s: &str| {
                if backward {
                    Selection::new(s.chars().count(), 0)
                } else {
                    Selection::new(0, s.chars().count())
                }
            };
            app.editor.active_mut().unwrap().selection = sel(src);
            for (key, want) in [
                (TAB, expected),
                (Undo, src),
                (Redo, expected),
                (Outdent, src),
            ] {
                key.apply(&mut app);
                settle(&mut app);
                assert_eq!(doc_text(&app), want, "{key:?}");
                assert_eq!(app.replay_doc().selection, sel(want));
            }
        }
    }
}

#[test]
fn typed_indent_survives_focus_changes_and_reopen() {
    for prefix in [
        "# ",
        "## ",
        "> ## ",
        "- ",
        "1. ",
        "- [ ] ",
        "> - ",
        "- 父\n  - ",
        "> ",
        "> > ",
        "",
        "- 甲\n\n",
    ] {
        let source = format!("{prefix}中文\n\n下一段");
        let (mut app, dir) = open_case("md-tab-persist", &source, prefix, focused_editor);
        let point = |app: &App, at| {
            app.preview
                .markdown
                .session
                .layout
                .as_ref()
                .unwrap()
                .caret_point(at)
                .unwrap()
        };
        let old = point(&app, prefix.len());
        let mut last = old;
        for _ in 0..3 {
            let before = app.live_caret_source().unwrap();
            TAB.apply(&mut app);
            paint_once(&mut app);
            let at = app.live_caret_source().unwrap();
            let first = point(&app, at);
            settle(&mut app);
            let now = point(&app, at);
            assert!(
                now.0 > last.0 && now.1 == old.1,
                "{prefix:?} {last:?} -> {now:?} {:?}",
                with_caret(&app)
            );
            if matches!(prefix, "> " | "> > ") {
                // 引用正文的起点不能因收起前缀而左移，抵消第一格缩进。
                assert_eq!(point(&app, before), last, "{prefix:?} {before}");
                assert_eq!(&doc_text(&app)[before..at], "　　");
            }
            assert_eq!(now, first, "{prefix:?}");
            last = now;
        }
        let at = app.live_caret_source().unwrap();
        put_caret(&mut app, "下一段", true);
        assert_eq!(point(&app, at), last, "{prefix:?}");
        let id = app.replay_doc().id;
        assert!(app.save_document(id, None));
        let path = dir.file("LIVE.md");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), doc_text(&app));
        let mut reopened = app_with(&path, false);
        reopened.set_preview_mode(PreviewMode::Preview);
        settle(&mut reopened);
        assert_eq!(point(&reopened, at), last, "{prefix:?}");
    }
}

#[test]
fn empty_paragraph_tab_and_backspace() {
    for src in ["", "上一段\n\n", "# ", "> ## ", "普通段落\n\n## "] {
        let (mut app, _dir) = open_case("md-tab-blank", src, src, focused_editor);
        let old = app.ime.cursor.unwrap();
        TAB.apply(&mut app);
        paint_once(&mut app);
        let first = app.ime.cursor.unwrap();
        settle(&mut app);
        let after = app.ime.cursor.unwrap();
        assert!(
            first.x > old.x && first.y == old.y && first == after,
            "{src:?} {old:?} -> {first:?} {after:?} {:?}",
            with_caret(&app)
        );
        Outdent.apply(&mut app);
        assert_eq!(with_caret(&app), format!("{src}|"));
        TAB.apply(&mut app);
        Commit("字").apply(&mut app);
        settle(&mut app);
        assert_eq!(
            with_caret(&app),
            format!("{src}{}字|", if src.contains('#') { "  " } else { "　　" })
        );
    }
}

#[test]
fn hidden_syntax_gap_and_arrow_keys() {
    for (prefix, remaining) in [
        ("上一段\n\n# ", " "),
        ("上一段\n\n> ## ", " "),
        ("上一段\n\n- ", ""),
        ("上一段\n\n", "　"),
    ] {
        let src = format!("{prefix}你好");
        let (mut app, _dir) = open_case("md-tab-hide", &src, prefix, |_| {});
        app.run_action(crate::keymap::Action::ToggleHideMarkdownSyntax);
        settle(&mut app);
        for key in [TAB, LEFT, RIGHT, BACK] {
            key.apply(&mut app);
            settle(&mut app);
        }
        assert_eq!(with_caret(&app), format!("{prefix}{remaining}|你好"));
    }
}

#[test]
fn deleting_a_tab_never_deletes_the_paragraph_break() {
    for (prefix, unit) in [
        ("隔开\n\n", "　　"),
        ("- 首项\n\n", "　　"),
        ("- 父\n  - ", "　"),
        ("- 父\n\n  ", "　"),
        ("> 引文\n>\n> ", "　　"),
        ("English\r\n\r\n　", "　　"),
    ] {
        for key in [BACK, Outdent] {
            let source = format!("{prefix}回退");
            let result = compare(prefix, &source, prefix, &[TAB, key, Undo, Redo]);
            let states = &result.states;
            assert_eq!(states[0].text.to_string(), format!("{prefix}{unit}回退"));
            for at in [1, 3] {
                assert_eq!(states[at].text.to_string(), source, "{prefix:?} {key:?}");
                assert_eq!(
                    states[at].selection,
                    plinth_core::Selection::point(prefix.chars().count())
                );
            }
            assert_eq!(states[0].text, states[2].text);
        }
    }
}

// 每次从一个已知段首开始，在空白中来回移动。仅仅比较不同调度会漏掉
// 三种时序都写错段落的情况，逐键断言完整原文及光标。
#[test]
fn leading_space_and_tab_round_trips() {
    let mut errors = Vec::new();
    for marker in [
        "", "> ", "# ", "###### ", "> ### ", "- ", "1. ", "- [ ] ", "> - ",
    ] {
        let prefix = format!("上一段\n\n{marker}");
        let src = format!("{prefix}你👩‍💻好");
        for input in [TAB, Type(" ")] {
            for exit in [BACK, Outdent] {
                for hide in [true, false] {
                    let (mut app, _dir) = open_case("md-space-matrix", &src, &prefix, |_| {});
                    if hide {
                        app.run_action(crate::keymap::Action::ToggleHideMarkdownSyntax);
                        settle(&mut app);
                    }
                    let unit = match input {
                        Type(_) => " ",
                        _ if marker.contains('#') => "  ",
                        _ if matches!(marker, "" | "> ") => "　　",
                        _ => "　",
                    };
                    let mut expected = Vec::new();
                    for i in 1..=3 {
                        let gap = unit.repeat(i);
                        expected.push((input, format!("{prefix}{gap}|你👩‍💻好")));
                        let at = gap.char_indices().next_back().unwrap().0;
                        expected
                            .push((LEFT, format!("{prefix}{}|{}你👩‍💻好", &gap[..at], &gap[at..])));
                        expected.push((RIGHT, format!("{prefix}{gap}|你👩‍💻好")));
                    }
                    let mut gap = unit.repeat(3);
                    while !gap.is_empty() {
                        if matches!(exit, Outdent) && (gap.ends_with("  ") || unit == "　　") {
                            gap.pop();
                        }
                        gap.pop();
                        expected.push((exit, format!("{prefix}{gap}|你👩‍💻好")));
                    }
                    for (key, want) in expected {
                        key.apply(&mut app);
                        settle(&mut app);
                        if with_caret(&app) != want {
                            errors.push(format!(
                                "{input:?} {exit:?} hidden={hide} {key:?} {want:?} -> {:?}",
                                with_caret(&app)
                            ));
                            break;
                        }
                    }
                }
            }
        }
    }
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}

fn screen_point(app: &App, byte: usize) -> (f32, f32) {
    let layout = app.preview.markdown.session.layout.as_ref().unwrap();
    let (x, y, h) = layout.caret_point(byte).unwrap();
    (
        layout.left() + x,
        app.preview.markdown.area.y - app.preview.markdown.scroll() + y + h / 2.,
    )
}

#[test]
fn click_then_tab_inside_indented_code() {
    for ending in ["\n", "\r\n"] {
        let src = "缩进代码\n\n    first()\n    second()\n\n结束".replace('\n', ending);
        for target in ["first()", "second()"] {
            let (mut app, _dir) = preview_case("md-tab-code", &src);
            let at = src.find(target).unwrap();
            let (x, y) = screen_point(&app, at);
            click(&mut app, (x + 1., y));
            settle(&mut app);
            assert_eq!(
                app.live_caret_source(),
                Some(at),
                "{target} {:?}",
                with_caret(&app)
            );
            let unit = app.replay_doc().indent().unit().to_string();
            TAB.apply(&mut app);
            settle(&mut app);
            assert_eq!(
                with_caret(&app),
                src.replace(target, &format!("{unit}|{target}"))
            );
            // 进入编辑态时整块可能重排。按新布局再次命中同一行的文字。
            let (new_x, new_y) = screen_point(&app, at + unit.len());
            click(&mut app, (new_x + 1., new_y));
            assert_eq!(
                app.live_caret_source(),
                Some(at + unit.len()),
                "{target:?} {y} -> {new_y}"
            );
        }
    }
}

#[test]
fn click_then_tab_on_empty_heading() {
    for marker in ["# ", "## ", "###### ", "> # "] {
        let prefix = format!("标题前\n\n{marker}");
        let src = format!("{prefix}\n\n结尾");
        for dx in [0., -6., 12., 120.] {
            let (mut app, _dir) = preview_case("md-tab-click", &src);
            let (x, y) = screen_point(&app, prefix.len());
            // 避开标题右边的折叠按钮，点击可输入区域。
            let px = if app.heading_fold_at(x + dx, y).is_some() {
                x + dx + 24.
            } else {
                x + dx
            };
            assert!(app.heading_fold_at(px, y).is_none());
            click(&mut app, (px, y));
            settle(&mut app);
            let clicked = with_caret(&app);
            TAB.apply(&mut app);
            Type("1").apply(&mut app);
            settle(&mut app);
            assert_eq!(
                with_caret(&app),
                format!("{prefix}  1|\n\n结尾"),
                "click {clicked:?} at {px}, {y} (base {x})"
            );
        }
    }
}

#[test]
fn moving_into_empty_heading_keeps_the_marker() {
    for marker in ["# ", "## ", "### ", "#### ", "##### ", "###### ", "> ## "] {
        for ending in ["\n", "\r\n"] {
            let prefix = format!("段首{ending}{ending}{marker}");
            let src = format!("{prefix}{ending}{ending}结尾");
            for (key, typed) in [(NamedKey::ArrowDown, "1"), (NamedKey::ArrowUp, "2")] {
                let (mut app, _dir) = open_case(
                    "md-heading-move",
                    &src,
                    if key == NamedKey::ArrowDown {
                        "段首"
                    } else {
                        "结尾"
                    },
                    |_| {},
                );
                Key(key).apply(&mut app);
                assert_eq!(
                    app.live_caret_source(),
                    Some(prefix.len()),
                    "{key:?} {:?}",
                    with_caret(&app)
                );
                if key == NamedKey::ArrowDown {
                    TAB.apply(&mut app);
                } else {
                    Type(" ").apply(&mut app);
                }
                Type(typed).apply(&mut app);
                settle(&mut app);
                let gap = if key == NamedKey::ArrowDown {
                    "  "
                } else {
                    " "
                };
                assert_eq!(
                    with_caret(&app),
                    format!("{prefix}{gap}{typed}|{ending}{ending}结尾")
                );
            }
        }
    }
}

#[test]
fn outdent_reverses_only_the_separator_added_by_tab() {
    for ending in ["\n", "\r\n"] {
        for (source, anchor) in [
            ("- 丙\n- 丁", "丙"),
            ("> - 庚\n> - 辛", "庚"),
            ("> > - 甲\n> > - 乙", "甲"),
            ("- 父\n  - 子\n  - 同级", "子"),
            ("- 丙\n\n- 丁", "丙"),
            ("- 丙\n  - 原有\n    - 孙\n- 丁", "丙"),
        ] {
            let text = source.replace('\n', ending);
            let keys = [Key(NamedKey::Enter), TAB, Outdent, Undo, Redo, Type("2")];
            let states = compare(source, &text, anchor, &keys).states;
            assert_eq!(states[0], states[2], "{source:?}");
            assert_eq!(states[1], states[3], "{source:?}");
            assert_eq!(states[0], states[4], "{source:?}");
            let mut expected = states[0].text.clone();
            expected.insert(states[0].selection.head, "2");
            assert_eq!(states[5].text, expected);
        }
        for (src, anchor, expected) in [
            ("- 甲\n\n  - \n- 乙", "  - ", "- 甲\n\n- \n- 乙"),
            (
                "> - 甲\n>\n>   - \n> - 乙",
                ">   - ",
                "> - 甲\n>\n> - \n> - 乙",
            ),
        ] {
            let src = src.replace('\n', ending);
            let states = compare("已有空行", &src, anchor, &[Outdent, Undo, Redo]).states;
            assert_eq!(states[0].text, expected.replace('\n', ending));
            assert_eq!(states[1].text, src);
            assert_eq!(states[2], states[0]);
        }
    }
}

#[test]
fn code_tabs_follow_document_stops_without_expanding_source() {
    for lang in ["python", ""] {
        for eol in ENDINGS {
            let src = format!(
                "开头\n\n```{lang}\nX0\n X1\n\tXT\n\t\tXTT\nab\tXab\nabcd\tXabcd\n中\tX单\n中文\tX双\n中a\tX混\n中\t文\tX复\n```\n\n尾"
            )
            .replace('\n', eol);
            let (mut app, dir) = open_case("md-real-tab", &src, "开头", |app| {
                app.config.ui_animations = Some(false);
                app.editor.active_mut().unwrap().tab_width_override = Some(4);
            });
            let at = src.find("XT").unwrap();
            for width in [4, 2, 8] {
                app.editor.active_mut().unwrap().tab_width_override = Some(width);
                for target in ["开头", "X0"] {
                    put_caret(&mut app, target, true);
                    let x = |s: &str| screen_point(&app, src.find(s).unwrap()).0;
                    let start = x("X0");
                    let space = x("X1") - start;
                    assert!(space > 0.);
                    for (s, col) in [
                        ("XT", width),
                        ("XTT", width * 2),
                        ("Xab", (2 / width + 1) * width),
                        ("Xabcd", (4 / width + 1) * width),
                        ("X单", (2 / width + 1) * width),
                        ("X双", (4 / width + 1) * width),
                        ("X混", (3 / width + 1) * width),
                        ("X复", 2 * (2 / width + 1) * width),
                    ] {
                        let actual = (x(s) - start) / space;
                        assert!(
                            (actual - col as f32).abs() < 0.05,
                            "{lang} {eol:?} {width} {target} {s}: {actual} vs {col}"
                        );
                    }
                }
                for (fraction, expected) in [(0.2, at - 1), (0.8, at)] {
                    let (x, y) = screen_point(&app, at - 1);
                    let end = screen_point(&app, at).0;
                    let hit = x + (end - x) * fraction;
                    let layout = app.preview.markdown.session.layout.as_ref().unwrap();
                    assert_eq!(
                        layout.source_at(
                            app.preview.markdown.area.y,
                            app.preview.markdown.scroll(),
                            hit,
                            y
                        ),
                        Some(expected),
                        "{lang} {eol:?} {width} {fraction} {x} {end} {y}"
                    );
                    app.pointer.last_click = None;
                    click(&mut app, (hit, y));
                    settle(&mut app);
                    assert_eq!(
                        app.live_caret_source(),
                        Some(expected),
                        "{lang} {eol:?} {width} {fraction} {:?}",
                        with_caret(&app)
                    );
                }
                LEFT.apply(&mut app);
                assert_eq!(app.live_caret_source(), Some(at - 1));
                RIGHT.apply(&mut app);
                assert_eq!(app.live_caret_source(), Some(at));
                ExtendLeft.apply(&mut app);
                app.copy(false);
                assert_eq!(app.clipboard.copied.as_deref(), Some("\t"));
            }
            put_caret(&mut app, "尾", true);
            Type("!").apply(&mut app);
            let id = app.replay_doc().id;
            assert!(app.save_document(id, None));
            assert_eq!(
                std::fs::read_to_string(dir.file("LIVE.md")).unwrap(),
                format!("{src}!")
            );
        }
    }
}

#[test]
fn code_tabs_obey_indent_mode_and_round_trip_through_copy_and_save() {
    use crate::app::hits::MarkdownHit;
    for (tabs, expected) in [(true, "\t"), (false, "  ")] {
        let src = "```python\nabX\n```\n";
        let (mut app, dir) = open_case("md-code-insert-tab", src, "ab", |app| {
            let doc = app.editor.active_mut().unwrap();
            doc.use_indent(tabs, 4);
            doc.set_indent_size(4);
        });
        TAB.apply(&mut app);
        settle(&mut app);
        let output = src.replace("abX", &format!("ab{expected}X"));
        assert_eq!(doc_text(&app), output);
        let copy = app
            .hits
            .markdown_links
            .iter()
            .find(|(_, hit)| matches!(hit, MarkdownHit::CopyCode { .. }))
            .unwrap()
            .0;
        click(&mut app, (copy.x + copy.w / 2., copy.y + copy.h / 2.));
        assert_eq!(
            app.clipboard.copied.as_deref(),
            Some(format!("ab{expected}X").as_str())
        );
        let id = app.replay_doc().id;
        assert!(app.save_document(id, None));
        let path = dir.file("LIVE.md");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), output);
        let mut reopened = app_with(&path, false);
        reopened.set_preview_mode(PreviewMode::Preview);
        settle(&mut reopened);
        assert_eq!(doc_text(&reopened), output);
        put_caret(&mut app, "X", false);
        BACK.apply(&mut app);
        assert_eq!(
            doc_text(&app),
            if tabs { src } else { "```python\nab X\n```\n" }
        );
        Undo.apply(&mut app);
        assert_eq!(doc_text(&app), output);
    }
}

// 独立模型只维护段首空白，不能从被测的缩进决策推算答案。
// 混用两种空格、反缩进和组字，逐键检查，避免后续按键把错误抵消。
#[test]
fn seeded_indent_edits_preserve_neighbors_and_caret() {
    for (seed, marker, tail) in [
        (0x1057_u64, "", ""),
        (0x278a, "> ", ""),
        (0x8312, "- ", "  - 子项\n- 同级\n"),
        (0x91b5, "> - ", ">   - 子项\n> - 同级\n"),
    ] {
        for eol in ENDINGS {
            let prefix = format!("前文{eol}{eol}{marker}");
            let suffix = format!("你👩‍💻好\n{tail}\n后文").replace('\n', eol);
            let mut gap = String::new();
            let mut trace = Vec::new();
            let mut expected = Vec::new();
            let prose = matches!(marker, "" | "> ");
            let mut just_indented = false;
            let mut rng = seed;
            for _ in 0..32 {
                rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
                let choice = rng >> 61;
                let action = match choice {
                    0 | 1 => {
                        gap.push_str(if prose { "　　" } else { "　" });
                        TAB
                    }
                    2 | 3 => {
                        gap.push(' ');
                        Type(" ")
                    }
                    4 | 5 if !gap.is_empty() => {
                        let removed = gap.pop().unwrap();
                        if choice == 5 {
                            if gap.ends_with(removed) && (removed == ' ' || prose) {
                                gap.pop();
                            }
                            Outdent
                        } else {
                            if just_indented {
                                gap.pop();
                            }
                            BACK
                        }
                    }
                    6 if !gap.is_empty() => {
                        let last = gap.pop().unwrap();
                        trace.push(LEFT);
                        expected.push(format!("{prefix}{gap}|{last}{suffix}"));
                        gap.push(last);
                        RIGHT
                    }
                    _ => {
                        trace.push(Commit("中"));
                        expected.push(format!("{prefix}{gap}中|{suffix}"));
                        BACK
                    }
                };
                just_indented = prose && choice <= 1;
                trace.push(action);
                expected.push(format!("{prefix}{gap}|{suffix}"));
            }
            let name = format!("seed={seed:#x} eol={eol:?} marker={marker:?}");
            let replay = compare(&name, &format!("{prefix}{suffix}"), &prefix, &trace);
            for (i, want) in expected.iter().enumerate() {
                let state = &replay.states[i];
                let (left, right) = want.split_once('|').unwrap();
                let step = format!("{name} step={} {:?}", i + 1, &trace[..=i]);
                assert_eq!(state.text.to_string(), format!("{left}{right}"), "{step}");
                assert_eq!(
                    state.selection,
                    plinth_core::Selection::point(left.chars().count()),
                    "{step}"
                );
            }
        }
    }
}

#[test]
fn ime_opener_then_keyboard_closer_and_unfinished_metadata_keep_literal_input() {
    use winit::keyboard::KeyCode;
    let (mut app, dir) = open_case("literal-backtick", "Hello", "Hello", |app| {
        app.config.markdown_auto_pair = Some(true);
        app.window.focused = true;
    });
    for action in [Commit("`"), Type("abc"), Character("`", KeyCode::Backquote)] {
        action.apply(&mut app);
        settle(&mut app);
    }
    assert_eq!(doc_text(&app), "Hello`abc`");
    assert_eq!(app.replay_doc().selection.head, 10);
    drop(dir);
    for text in ["---\n[]", "---\ntitle: Demo\n[]", "+++\r\n[]"] {
        let (mut app, _dir) = open_case("literal-property", text, "[]", |app| {
            app.window.focused = true
        });
        Character(" ", KeyCode::Space).apply(&mut app);
        settle(&mut app);
        assert_eq!(doc_text(&app), format!("{text} "));
        Undo.apply(&mut app);
        settle(&mut app);
        assert_eq!(doc_text(&app), text);
    }
}

mod lists;
