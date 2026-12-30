//! 列表的结构缩进、续段正文缩进和块内操作需要分开判断。
use super::*;
use plinth_core::Selection;

const ENTER: Action = Key(NamedKey::Enter);

fn span(text: &str, first: &str, last: &str, backward: bool) -> Selection {
    let a = text[..text.find(first).unwrap()].chars().count();
    let b = text[..text.find(last).unwrap() + last.len()]
        .chars()
        .count();
    if backward {
        Selection::new(b, a)
    } else {
        Selection::new(a, b)
    }
}

#[test]
fn tab_across_a_list_and_its_fence_or_table_moves_the_same_subtree_both_ways() {
    for block in [
        "```rs\n>      - 示例\n>      ```",
        "~~~\n>      > 示例\n>      ~~~",
        "| 标题 |\n>      |---|\n>      | 示例 |",
    ] {
        let before = "> 9. 准备\n>    - 已有\n";
        let item = format!(">    - 工具\n>\n>      {block}\n>      - 孩子");
        let after = "\n>    - 邻项\n> 10. 验收\n>     - 原有";
        // 仅给“工具”这棵子树整体多加两格，保留空引用行以及代码内的相对缩进。
        let moved = item.replace(">    ", ">      ");
        for eol in ENDINGS {
            let source = format!("{before}{item}{after}").replace('\n', eol);
            let expected = format!("{before}{moved}{after}").replace('\n', eol);
            for backward in [false, true] {
                let selection = |s: &str| span(s, "工具", "示例", backward);
                let (mut app, _dir) = open_case("md-tab-subtree", &source, "工具", |_| {});
                app.editor.active_mut().unwrap().selection = selection(&source);
                for (key, want) in [
                    (TAB, &expected),
                    (Undo, &source),
                    (Redo, &expected),
                    (Outdent, &source),
                ] {
                    key.apply(&mut app);
                    settle(&mut app);
                    assert_eq!(doc_text(&app), *want, "{key:?} {backward} {eol:?}");
                    assert_eq!(app.replay_doc().selection, selection(want));
                    assert_parsed_matches_full(&app);
                }
            }
        }
    }
}

#[test]
fn tab_in_a_list_continuation_preserves_the_owner_during_late_parsing() {
    for (item, margin, tail) in [
        ("- 工具", "  ", "\n- 邻项"),
        ("> - 工具", ">   ", "\n> - 邻项"),
        ("10. 工具", "    ", "\n11. 邻项"),
        (
            "> 9. 准备\n>    - 工具",
            ">      ",
            "\n> 10. 验收\n>     - 原有",
        ),
    ] {
        let gap = format!("\n{}\n{margin}", margin.trim_end());
        let body = format!("{item}{gap}说明");
        for eol in ENDINGS {
            let source = format!("{body}{tail}").replace('\n', eol);
            let name = format!("{item} {eol:?}");
            let replay = compare(
                &name,
                &source,
                &body.replace('\n', eol),
                &[
                    ENTER,
                    Outdent,
                    TAB,
                    Outdent,
                    Type(" "),
                    Outdent,
                    Type("新"),
                    Undo,
                    Redo,
                ],
            );
            for (step, text) in [
                (0, ""),
                (1, ""),
                (2, "　"),
                (3, ""),
                (4, " "),
                (5, ""),
                (6, "新"),
                (7, ""),
                (8, "新"),
            ] {
                let want = format!("{body}{gap}{text}|{tail}").replace('\n', eol);
                replay.expect_at(step, &want, &name);
            }
        }
    }
}

#[test]
fn selected_item_paragraphs_indent_only_prose_and_preserve_blank_quote_lines() {
    for (last, moved) in [
        ("行二", "　行二"),
        ("# 行二", "#   行二"),
        ("```rs\n- 行二\n```", "```rs\n- 行二\n```"),
        ("| 标题 |\n| --- |\n| 行二 |", "| 标题 |\n| --- |\n| 行二 |"),
    ] {
        for background in [false, true] {
            for backward in [false, true] {
                let note = |first: &str, body: &str| {
                    let lines = body.replace('\n', "\n>      ");
                    format!(
                        "> 9. 准备\n>    - 工具\n>\n>      {first}\n>\n>      {lines}\n> 10. 验收\n>     - 原有"
                    )
                };
                let (mut app, _dir) = open_case("md-tab-para", &note("说明", last), "说明", |_| {});
                app.preview.markdown.background_only = background;
                Type("甲").apply(&mut app);
                if background {
                    app.advance_markdown();
                } else {
                    settle(&mut app);
                }
                let before = note("说明甲", last);
                let after = note("　说明甲", moved);
                let sel = span(&before, "说明", "行二", backward);
                app.editor.active_mut().unwrap().selection = sel;
                TAB.apply(&mut app);
                let current = app.replay_doc().selection;
                assert_eq!(doc_text(&app), after, "{last} {background} {backward}");
                assert_eq!(current, span(&after, "　说明", "行二", backward));
                Undo.apply(&mut app);
                assert_eq!(doc_text(&app), before);
                assert_eq!(app.replay_doc().selection, sel);
            }
        }
    }
}

#[test]
fn outdenting_an_empty_child_keeps_following_siblings_with_their_parent() {
    for (head, rest, tail, promoted) in [
        (
            "> 9. 准备\n>    - 工具",
            "\n>    - 邻项\n>      - 孩子",
            "\n> 10. 验收\n>     - 原有",
            "\n> 10. |\n> 11. 验收\n>     - 原有",
        ),
        (
            "8. 准备\n   1. 工具",
            "\n   2. 邻项\n      - 孩子",
            "\n9. 验收\n   - 原有",
            "\n9. |\n10. 验收\n    - 原有",
        ),
        (
            "- 准备\n  - 工具",
            "\n  - 邻项\n    - 孩子",
            "\n- 验收",
            "\n- |\n- 验收",
        ),
    ] {
        for eol in ENDINGS {
            let source = format!("{head}{rest}{tail}").replace('\n', eol);
            let want = format!("{head}{rest}{promoted}").replace('\n', eol);
            let result = compare(
                head,
                &source,
                "工具",
                &[ENTER, Outdent, Undo, Redo, Type("新")],
            );
            let states = &result.states;
            assert_eq!(states[0], states[2]);
            assert_eq!(states[1], states[3]);
            check_state(&states[1], &want, head);
            check_state(&states[4], &want.replace('|', "新|"), head);
        }
    }
}

#[test]
fn markdown_four_space_indent_setting_applies_despite_two_space_frontmatter() {
    let source = "---\ntags:\n  - a\n---\n\n- 父\n- 子\n\n```rust\nlet x = 1;\n```\n";
    let (mut app, _dir) = open_case("md-indent-four", source, "子", |app| {
        app.set_segmented_choice(crate::layout::Setting::MarkdownIndentSize, 1);
    });
    assert_eq!(
        app.editor.active().unwrap().indent(),
        plinth_core::Indent::Spaces(4)
    );
    TAB.apply(&mut app);
    settle(&mut app);
    assert!(
        doc_text(&app).contains("- 父\n    - 子\n"),
        "{}",
        doc_text(&app)
    );
    Undo.apply(&mut app);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    // Move caret into fenced code block and verify Tab inserts 4 spaces.
    let at = doc_text(&app).find("let x").unwrap();
    let char_at = doc_text(&app)[..at].chars().count();
    app.editor.active_mut().unwrap().selection = Selection::point(char_at);
    TAB.apply(&mut app);
    settle(&mut app);
    assert!(
        doc_text(&app).contains("```rust\n    let x = 1;\n```"),
        "{}",
        doc_text(&app)
    );
    Outdent.apply(&mut app);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);
}
