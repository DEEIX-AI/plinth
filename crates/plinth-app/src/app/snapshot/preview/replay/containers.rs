//! 跨回车、粘贴与撤销的完整输入。不同调度还必须各自符合预期原文和光标。
use super::*;

const ENTER: Action = Key(NamedKey::Enter);
const LIST: &str = "- 甲\n- 乙";

fn paste(name: &str, source: &str, anchor: &str, actions: &[Action], before: &str, after: &str) {
    let mut trace = actions.to_vec();
    trace.extend([Undo, Undo, Redo, Redo]);
    let result = compare(name, source, anchor, &trace);
    let states = &result.states;
    let n = actions.len();
    for i in [n - 2, n, n + 2] {
        check_state(&states[i], before, name);
    }
    for i in [n - 1, n + 3, n + 4] {
        check_state(&states[i], after, name);
    }
    if n == 2 {
        check_state(
            &states[n + 1],
            &source.replacen(anchor, &format!("{anchor}|"), 1),
            name,
        );
    } else {
        assert_eq!(states[n + 1].text, states[n - 3].text, "{name}");
        assert_eq!(states[n + 1].selection, states[n - 3].selection, "{name}");
    }
}

#[test]
fn quote_depth_and_siblings_survive_replacing_an_empty_item() {
    for (name, source, before, after) in [
        (
            "C1",
            "> 准备",
            "> 准备\n>\n> |",
            "> 准备\n>\n> - 甲\n> - 乙|",
        ),
        (
            "C2",
            "> > 准备",
            "> > 准备\n> >\n> > |",
            "> > 准备\n> >\n> > - 甲\n> > - 乙|",
        ),
        (
            "C3",
            "> 1. 准备\n> 2. 验收",
            "> 1. 准备\n> 2. |\n> 3. 验收",
            "> 1. 准备\n> 2. 甲\n> 3. 乙|\n> 4. 验收",
        ),
        (
            "C4",
            "1. 准备\n2. 验收",
            "1. 准备\n2. |\n3. 验收",
            "1. 准备\n2. 甲\n3. 乙|\n4. 验收",
        ),
        (
            "C5",
            "> - 准备\n> - 验收",
            "> - 准备\n> - |\n> - 验收",
            "> - 准备\n> - 甲\n> - 乙|\n> - 验收",
        ),
        (
            "C6",
            "> - [ ] 准备\n> - [x] 验收",
            "> - [ ] 准备\n> - [ ] |\n> - [x] 验收",
            "> - [ ] 准备\n> - 甲\n> - 乙|\n> - [x] 验收",
        ),
    ] {
        paste(
            name,
            source,
            "准备",
            &[ENTER, Clipboard(LIST)],
            before,
            after,
        );
    }
}

#[test]
fn hard_break_keeps_both_pasted_items_inside_the_quote() {
    for (name, marker, margin, tail) in [
        ("E3", "1.", ">    ", "> 2. 验收"),
        ("E4", "-", ">   ", "> - 验收"),
    ] {
        let head = format!("> {marker} 准备");
        paste(
            name,
            &format!("{head}\n{tail}"),
            "准备",
            &[HardBreak, Clipboard(LIST)],
            &format!("{head}  \n{margin}|\n{tail}"),
            &format!("{head}  \n{margin}- 甲\n{margin}- 乙|\n{tail}"),
        );
    }
}

#[test]
fn existing_item_paragraphs_keep_the_parent_content_column() {
    for (name, head, margin, tail) in [
        ("B1", "> 1. 准备", ">    ", "> 2. 验收"),
        ("B2", "> - 准备", ">   ", "> - 验收"),
        ("B3", "- 准备", "  ", "- 验收"),
        ("B4", "> 10. 准备", ">     ", "> 11. 验收"),
        ("B5", "> > 1. 准备", "> >    ", "> > 2. 验收"),
    ] {
        let blank = margin.trim_end();
        let first = format!("{head}\n{blank}\n{margin}   说明");
        paste(
            name,
            &format!("{first}\n{tail}"),
            "说明",
            &[ENTER, Clipboard(LIST)],
            &format!("{first}\n{blank}\n{margin}|\n{tail}"),
            &format!("{first}\n{blank}\n{margin}- 甲\n{margin}- 乙|\n{tail}"),
        );
    }
}

#[test]
fn typed_item_paragraphs_keep_siblings_and_pasted_structure() {
    for (name, spaces, input, output) in [
        ("A1", 0, LIST, "- 甲\n>    - 乙"),
        ("A2", 1, LIST, "- 甲\n>    - 乙"),
        ("A3", 2, LIST, "- 甲\n>    - 乙"),
        ("A4", 3, LIST, "- 甲\n>    - 乙"),
        ("A5", 4, LIST, "- 甲\n>    - 乙"),
        ("D1", 3, "甲\n乙", "甲\n>    乙"),
        ("D2", 3, "甲\n\n乙", "甲\n>\n>    乙"),
        ("D3", 3, "1. 甲\n2. 乙", "1. 甲\n>    2. 乙"),
        ("D4", 3, "- [ ] 甲\n- [x] 乙", "- [ ] 甲\n>    - [x] 乙"),
        ("D5", 3, "- 甲", "- 甲"),
    ] {
        let mut actions = vec![ENTER, Key(NamedKey::Backspace)];
        actions.extend(std::iter::repeat_n(Type(" "), spaces));
        actions.extend([Clipboard("说明"), ENTER, Clipboard(input)]);
        let head = format!("> 1. 准备\n>\n>    {}说明\n>\n>    ", " ".repeat(spaces));
        paste(
            name,
            "> 1. 准备\n> 2. 验收",
            "准备",
            &actions,
            &format!("{head}|\n> 2. 验收"),
            &format!("{head}{output}|\n> 2. 验收"),
        );
    }
}

#[test]
fn nested_item_and_fence_paste_preserve_existing_children() {
    for (name, quote) in [("E1", ""), ("E2", "> ")] {
        let head = format!("{quote}- 父\n{quote}  - 准备");
        let tail = format!("\n{quote}- 验收");
        let margin = format!("\n{}\n{quote}    ", quote.trim_end());
        paste(
            name,
            &format!("{head}{tail}"),
            "准备",
            &[
                ENTER,
                Key(NamedKey::Backspace),
                Commit("说明"),
                ENTER,
                Clipboard(LIST),
            ],
            &format!("{head}{margin}说明{margin}|{tail}"),
            &format!("{head}{margin}说明{margin}- 甲\n{quote}    - 乙|{tail}"),
        );
    }
    let tree = compare(
        "L2",
        "- 项目\n  - 已有\n    - 孙项\n- 后续",
        "项目",
        &[ENTER, Key(NamedKey::Tab), Commit("插入")],
    );
    check_state(
        tree.states.last().unwrap(),
        "- 项目\n\n  - 插入|\n  - 已有\n    - 孙项\n- 后续",
        "L2",
    );
    let head = "- 示例\n\n  ```python\n  if ok:\n      work()";
    let tail = "\n  ```\n\n  说明\n- 后续";
    paste(
        "T3",
        &format!("{head}{tail}"),
        "work()",
        &[ENTER, Clipboard("done()\nnext()")],
        &format!("{head}\n      |{tail}"),
        &format!("{head}\n      done()\n  next()|{tail}"),
    );
}

#[test]
fn ordered_paste_moves_children_when_number_width_changes() {
    paste(
        "跨位数",
        "> 8) 准备\r\n> 9) 验收\r\n>    - 原有",
        "准备",
        &[ENTER, Clipboard("- 甲\n  - 子项\n- [x] 乙\n  - 孙项")],
        "> 8) 准备\r\n> 9) |\r\n> 10) 验收\r\n>     - 原有",
        "> 8) 准备\r\n> 9) 甲\r\n>    - 子项\r\n> 10) [x] 乙\r\n>     - 孙项|\r\n> 11) 验收\r\n>     - 原有",
    );
}

#[test]
fn unquoted_continuation_keeps_its_children() {
    paste(
        "A6",
        "1. 准备\n2. 验收",
        "准备",
        &[
            ENTER,
            Key(NamedKey::Backspace),
            Type(" "),
            Type(" "),
            Type(" "),
            Clipboard("说明"),
            ENTER,
            Clipboard(LIST),
        ],
        "1. 准备\n\n      说明\n\n   |\n2. 验收",
        "1. 准备\n\n      说明\n\n   - 甲\n   - 乙|\n2. 验收",
    );
}

#[test]
fn saved_quote_retains_two_ordered_items_and_their_original_children() {
    use plinth_preview::markdown::Block;
    for (indent, text) in [(3, "甲\n乙"), (3, "甲\n\n乙"), (4, LIST)] {
        let (mut app, dir) = live_editing_doc(
            "quoted-reopen",
            "> 1. 准备\r\n> 2. 验收\r\n",
            "准备",
            |_| {},
        );
        ENTER.apply(&mut app);
        Key(NamedKey::Backspace).apply(&mut app);
        for _ in 0..indent {
            Type(" ").apply(&mut app);
        }
        for action in [Clipboard("说明"), ENTER, Clipboard(text)] {
            action.apply(&mut app);
        }
        settle(&mut app);
        let edited = doc_text(&app);
        app.save_active();
        let path = dir.join("LIVE.md");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), edited);
        let mut reopened = app_with(&path, false);
        reopened.set_preview_mode(PreviewMode::Preview);
        settle(&mut reopened);
        let parsed = assert_parsed_matches_full(&reopened);
        let [Block::Quote(_, blocks)] = &parsed.blocks[..] else {
            panic!("{edited:?}")
        };
        let [Block::List(Some(1), items)] = &blocks[..] else {
            panic!("{edited:?}")
        };
        assert_eq!(items.len(), 2, "{edited:?}");
        assert!(matches!(&items[1].blocks[..],[Block::Paragraph(p)] if p.text=="验收"));
        let children = &items[0].blocks;
        if indent == 4 {
            assert!(
                matches!(&children[..],[Block::Paragraph(_), Block::Code{text,..},Block::List(None, list)] if text=="说明" && list.len()==2),
                "{children:?}"
            );
        } else {
            assert_eq!(children.len(), if text.contains("\n\n") { 4 } else { 3 });
            assert!(children.iter().all(|b| matches!(b, Block::Paragraph(_))));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn multiline_prose_inside_an_empty_item_keeps_its_marker_once() {
    for quote in ["", "> ", "> > "] {
        for (marker, next, last, cols) in [("1.", "2.", "3.", 3), ("- [ ]", "- [ ]", "- [x]", 2)] {
            let head = format!("{quote}{marker} 准备");
            let tail = format!("{quote}{last} 验收");
            let item = format!("{head}\n{quote}{next} ");
            let margin = format!("{quote}{}", " ".repeat(cols));
            let blank = quote.trim_end();
            paste(
                "空项粘贴正文",
                &format!(
                    "{head}\n{quote}{} 验收",
                    if marker == "1." { "2." } else { last }
                ),
                "准备",
                &[ENTER, Clipboard("甲\n乙\n\n丙")],
                &format!("{item}|\n{tail}"),
                &format!("{item}甲\n{margin}乙\n{blank}\n{margin}丙|\n{tail}"),
            );
        }
    }
}

#[test]
fn explicit_hard_break_is_not_incidental_whitespace() {
    paste(
        "非引用硬换行",
        "1. 准备\n2. 验收",
        "准备",
        &[HardBreak, Clipboard(LIST)],
        "1. 准备  \n   |\n2. 验收",
        "1. 准备  \n   - 甲\n   - 乙|\n2. 验收",
    );
}

// L04–L06。缺少分隔空格时先保留原文，补空格后的退格只退出任务层。
#[test]
fn deleting_task_separator_keeps_the_outer_bullet() {
    let keys = [
        Type("-"),
        Type(" "),
        Clipboard("[ ]"),
        Type("7"),
        Key(NamedKey::ArrowLeft),
        Type(" "),
        Key(NamedKey::Backspace),
        Undo,
        Redo,
    ];
    for eol in ["\n", "\r\n"] {
        let prefix = format!("前文{eol}{eol}");
        let suffix = format!("{eol}{eol}后文");
        let replay = compare("L04–L06", &format!("{prefix}{suffix}"), &prefix, &keys);
        let expected = [
            "-|", "- |", "- [ ]|", "- [ ]7|", "- [ ]|7", "- [ ] |7", "- |7", "- [ ] |7", "- |7",
        ];
        for (i, body) in expected.iter().enumerate() {
            check_state(
                &replay.states[i],
                &format!("{prefix}{body}{suffix}"),
                &format!("L04–L06 {eol:?} step {}", i + 1),
            );
        }
    }
}

#[test]
fn undoing_a_marker_space_restores_the_child_before_the_next_enter() {
    let space = Character(" ", winit::keyboard::KeyCode::Space);
    let remove = [Key(NamedKey::ArrowLeft), space, Key(NamedKey::Backspace)];
    for eol in ["\n", "\r\n"] {
        let source = "- 一\n- 二\n  - 子\n- 三".replace('\n', eol);
        let start = "- 一\n- |二\n  - 子\n- 三".replace('\n', eol);
        let wide = "- 一\n-  |二\n  - 子\n- 三".replace('\n', eol);
        let next = "- 一\n- 二\n  - 子\n  - |\n- 三".replace('\n', eol);
        // 中间先核对增量树，避免之后的回车触发重解析、掩盖短暂的错误层级。
        let restored = compare("缩回列表间距", &source, "二", &remove);
        check_state(&restored.states[0], &start, "父项开头");
        check_state(&restored.states[1], &wide, "多一个空格");
        check_state(&restored.states[2], &start, "去掉空格");
        let mut keys = remove.to_vec();
        keys.extend([
            Key(NamedKey::ArrowDown),
            Key(NamedKey::ArrowRight),
            ENTER,
            Undo,
            Redo,
        ]);
        let replay = compare("缩回间距后在子项回车", &source, "二", &keys);
        let before = "- 一\n- 二\n  - 子|\n- 三".replace('\n', eol);
        for i in [4, 6] {
            check_state(&replay.states[i], &before, "子项行尾");
        }
        for i in [5, 7] {
            check_state(&replay.states[i], &next, "增加同级子项");
        }
    }
}

/// 和桌面样稿相同：标题后面已有说明，在标题后写 7，再空回车写 8。
/// 新项要越过同一项的说明，但不能在 7 和说明之间多留一个空行。
#[test]
fn starting_a_sibling_after_existing_body_removes_only_the_generated_gap() {
    for eol in ["\n", "\r\n"] {
        for (head, body, continuation, sibling, tail, renumbered) in [
            ("- 准备", "  ", "\n\n  说明", "- ", "- 验收", "- 验收"),
            ("- 准备", "  ", "\n\n\n  说明", "- ", "- 验收", "- 验收"),
            ("- 准备", "  ", "\n  - 子项", "- ", "- 验收", "- 验收"),
            (
                "> 9. 准备",
                ">    ",
                "\n>\n>    说明",
                "> 10. ",
                "> 10. 验收",
                "> 11. 验收",
            ),
        ] {
            let line = |s: String| s.replace('\n', eol);
            let blank = body.trim_end();
            let title = format!("{head}\n{blank}\n{body}# 标题");
            let written = format!("{title}\n{blank}\n{body}7");
            let source = line(format!("{title}{continuation}\n{blank}\n{tail}\n"));
            let opened = line(format!(
                "{written}\n{blank}\n{body}|{continuation}\n{blank}\n{tail}\n"
            ));
            let moved = |value: &str| {
                line(format!(
                    "{written}{continuation}\n{sibling}{value}|\n{blank}\n{renumbered}\n"
                ))
            };
            let again = [
                ENTER,
                Type("7"),
                ENTER,
                ENTER,
                Type("8"),
                Undo,
                Undo,
                Redo,
                Redo,
            ];
            let replay = compare("项内说明前连按回车", &source, "标题", &again);
            let states = &replay.states;
            for i in [2, 6] {
                check_state(&states[i], &opened, &source);
            }
            for i in [3, 5, 7] {
                check_state(&states[i], &moved(""), &source);
            }
            for i in [4, 8] {
                check_state(&states[i], &moved("8"), &source);
            }
        }
    }
}

/// 引用只改变行前缀。在标题末删除与在续段首退格，都只移走同一个段间分隔。
#[test]
fn joining_list_paragraphs_from_either_side_keeps_the_quotes_and_user_spaces() {
    for (head, prefix) in [
        ("> - 准备", ">   "),
        ("> > 9. 准备", "> >    "),
        ("- 准备", "  "),
        ("- 父\n  - 准备", "    "),
    ] {
        for eol in ["\n", "\r\n"] {
            let gap = format!("{eol}{}{eol}{prefix}", prefix.trim_end());
            let title = format!("{}{gap}# 标题", head.replace('\n', eol));
            let tail = format!("{gap}说明{eol}{eol}- 验收");
            for text in ["7", " 7"] {
                let note = format!("{title}{gap}{text}{tail}");
                let expected = format!("{title}|{text}{tail}");
                for forward in [false, true] {
                    let (actions, before) = if forward {
                        (
                            vec![Key(NamedKey::Delete)],
                            format!("{title}|{gap}{text}{tail}"),
                        )
                    } else {
                        (
                            vec![Key(NamedKey::ArrowRight), Key(NamedKey::Backspace)],
                            format!("{title}{gap}|{text}{tail}"),
                        )
                    };
                    let result = compare(
                        &note,
                        &note,
                        "标题",
                        &[actions.as_slice(), &[Undo, Redo, Type("甲")]].concat(),
                    );
                    let pos = actions.len() - 1;
                    let states = &result.states;
                    check_state(&states[pos], &expected, &note);
                    check_state(&states[pos + 1], &before, &note);
                    assert_eq!(states[pos + 2], states[pos], "{note:?}");
                    check_state(&states[pos + 3], &format!("{title}甲|{text}{tail}"), &note);
                }
            }
        }
    }
}

/// 光标右边有正文或仍在空段时，回退作者输入的空格都不能顺带合段。
#[test]
fn backspace_after_a_typed_space_in_a_list_continuation_never_joins_the_paragraph() {
    let back = Key(NamedKey::Backspace);
    for (head, prefix) in [("- 准备", "  "), ("> - 准备", ">   "), ("9. 准备", "   ")] {
        for eol in ["\n", "\r\n"] {
            let gap = format!("{eol}{}{eol}{prefix}", prefix.trim_end());
            let title = format!("{head}{gap}# 标题");
            let start = format!("{title}{gap}");
            let tail = format!("{gap}说明");
            let note = format!("{title}{tail}");
            let replay = compare(&note, &note, "标题", &[ENTER, Type(" "), back, Undo, Redo]);
            let s = &replay.states;
            check_state(&s[2], &format!("{start}|{tail}"), &note);
            assert_eq!(s[2], s[0]);
            assert_eq!(s[3], s[1]);
            assert_eq!(s[4], s[0]);
            for extra in [" ", "   "] {
                let note = format!("{start}{extra}7{tail}");
                let replay = compare(
                    &note,
                    &note,
                    &format!("{start}{extra}"),
                    &[back, Undo, Redo],
                );
                let s = &replay.states;
                check_state(&s[0], &format!("{start}{}|7{tail}", &extra[1..]), &note);
                check_state(&s[1], &format!("{start}{extra}|7{tail}"), &note);
                assert_eq!(s[2], s[0]);
            }
        }
    }
}

/// 结构检查拒绝合段后，不能回落到原文编辑器删掉一个 > 或列表缩进。
#[test]
fn deleting_across_list_structures_does_not_fall_back_to_plain_erasure() {
    for eol in ["\n", "\r\n"] {
        for (left, gap, right) in [
            ("- 父", "\n\n  ", "# 标题"),
            ("- 父", "\n\n  ", "标题\n  ---"),
            ("- 父", "\n\n  ", "- 子"),
            ("- 父\n  - 子", "\n\n  ", "回到父项"),
            ("- 父", "\n\n  ", "---\n\n  说明"),
            ("- 父\n\n  ---", "\n\n  ", "说明"),
            ("- 父\n\n  标题\n  ---", "\n\n  ", "说明"),
            ("> - 父", "\n>\n>   ", "# 标题"),
            ("> - 父", "\n>\n>   ", "- 子"),
            ("> - 父", "\n>\n>   ", "---\n>\n>   说明"),
            ("> - 父\n>\n>   ---", "\n>\n>   ", "说明"),
            ("> - 父", "\n>\n>   ", "| 标题 |\n>   |---|\n>   | 值 |"),
            ("- 父", "\n\n  ", "```txt\n  字面\n  ```"),
            ("- 父\n\n  ```txt\n  ```", "\n\n  ", "说明"),
            ("- 父", "\n\n  ", "    代码"),
            ("- 父", "\n\n  ", "<pre>\n  字面\n  </pre>"),
            ("- 父", "\n\n  ", "$$\n  x + y\n  $$"),
            ("- 父\n\n  $$\n  x + y\n  $$", "\n\n  ", "说明"),
            ("> - 父", "\n>\n>   ", "$$\n>   x + y\n>   $$"),
        ] {
            let prefix = format!("{left}{gap}").replace('\n', eol);
            let note = format!("{left}{gap}{right}\n\n尾").replace('\n', eol);
            for (anchor, key) in [
                (left.replace('\n', eol), NamedKey::Delete),
                (prefix.clone(), NamedKey::Backspace),
            ] {
                let result = compare(&note, &note, &anchor, &[Key(key)]);
                assert_eq!(result.states[0].text, note.as_str(), "{key:?} in {note:?}");
            }
        }
    }
}

#[test]
fn a_parent_cannot_donate_its_description_to_its_last_child_by_deleting_the_gap() {
    for (head, indent, blank) in [
        ("- 父\n  - 子", "  ", ""),
        ("> - 父\n>   - 子", ">   ", ">"),
    ] {
        for eol in ["\n", "\r\n"] {
            let prefix = format!("{head}\n{blank}\n{indent}");
            let note = format!("{prefix}说明\n\n后文").replace('\n', eol);
            for (key, anchor) in [
                (NamedKey::Delete, head),
                (NamedKey::Backspace, prefix.as_str()),
            ] {
                let anchor = anchor.replace('\n', eol);
                let result = compare(&note, &note, &anchor, &[Key(key), Type("7"), Undo, Redo]);
                let initial = note.replacen(&anchor, &format!("{anchor}|"), 1);
                let typed = initial.replace('|', "7|");
                for (state, expected) in result
                    .states
                    .iter()
                    .zip([&initial, &typed, &initial, &typed])
                {
                    check_state(state, expected, &note);
                }
            }
        }
    }
}

/// 作者多留的空行是可撤销内容。即使两端都在同一列表项中，也只删除紧邻的一行。
#[test]
fn extra_list_separators_disappear_one_at_a_time_in_both_directions() {
    for (upper, margin) in [
        ("- 准备", "  "),
        ("- 准备\n\n  # 标题", "  "),
        ("> - 准备", ">   "),
        ("> > 10. 甲", "> >     "),
        ("- 父\n  - 子", "    "),
        ("- 父\n  - 子", "  "),
    ] {
        for eol in ["\n", "\r\n"] {
            let top = upper.replace('\n', eol);
            let blank = margin.trim_end();
            for n in [2, 3] {
                let prefix = |k| format!("{top}{eol}{}{margin}", format!("{blank}{eol}").repeat(k));
                let old = prefix(n);
                let new = prefix(n - 1);
                let tail = format!("说明{eol}{eol}尾");
                let note = format!("{old}{tail}");
                for (key, anchor, after) in [
                    (NamedKey::Delete, &top, &top),
                    (NamedKey::Backspace, &old, &new),
                ] {
                    let actual = compare(&note, &note, anchor, &[Key(key), Undo, Redo, Type("7")]);
                    let before = note.replacen(anchor, &format!("{anchor}|"), 1);
                    let want = format!("{new}{tail}").replacen(after, &format!("{after}|"), 1);
                    let typed = want.replace('|', "7|");
                    for (state, expected) in
                        actual.states.iter().zip([&want, &before, &want, &typed])
                    {
                        check_state(state, expected, &format!("{note:?} {key:?}"));
                    }
                }
            }
        }
    }
}

#[test]
fn list_separator_with_literal_space_remains_editable() {
    for (head, blank, margin) in [("- 准备", "   ", "  "), ("> - 准备", "> ", ">   ")] {
        for eol in ["\n", "\r\n"] {
            let line = format!("{head}{eol}{blank}");
            let prefix = format!("{line}{eol}{margin}");
            let note = format!("{prefix}说明");
            for (key, anchor) in [
                (NamedKey::Delete, head),
                (NamedKey::Backspace, prefix.as_str()),
            ] {
                let result = compare(&note, &note, anchor, &[Key(key), Type("7"), Undo]);
                let at = note.replacen(&line, &format!("{line}|"), 1);
                check_state(&result.states[0], &at, &note);
                check_state(&result.states[1], &at.replace('|', "7|"), &note);
                check_state(&result.states[2], &at, &note);
            }
        }
    }
}

/// 访问一个可编辑的分隔行，再次退格不能删掉引用符或跨进上一项。
#[test]
fn editing_inside_a_list_separator_keeps_the_neighboring_prefixes_intact() {
    for (head, blank, margin) in [
        ("- 父", "", "  "),
        ("> - 父", ">", ">   "),
        ("> > 10. 父", "> >", "> >     "),
    ] {
        for eol in ["\n", "\r\n"] {
            let line = format!("{head}{eol}{blank}");
            let rest = format!("{eol}{margin}说明{eol}{eol}尾");
            let empty = format!("{line}{rest}");
            let back = Key(NamedKey::Backspace);
            let del = Key(NamedKey::Delete);
            let at = format!("{line} |{rest}");
            let literal = at.replace('|', "");
            let text = compare(&literal, &literal, &format!("{line} "), &[back, Undo, Redo]);
            check_state(&text.states[0], &format!("{line}|{rest}"), &literal);
            check_state(&text.states[1], &at, &literal);
            assert_eq!(text.states[2], text.states[0], "{literal:?}");
            for (key, expected) in [
                (del, empty.replace("说明", "|说明")),
                (back, empty.replacen(head, &format!("{head}|"), 1)),
            ] {
                let kept = compare(&empty, &empty, &line, &[key, Type("7"), Undo]);
                check_state(&kept.states[0], &expected, &empty);
                check_state(&kept.states[1], &expected.replace('|', "7|"), &empty);
                check_state(&kept.states[2], &expected, &empty);
            }
            let extra = format!("{line}{eol}{blank}{rest}");
            let deleted = compare(&extra, &extra, &line, &[del, Undo, Redo]);
            check_state(&deleted.states[0], &format!("{line}|{rest}"), &extra);
            check_state(
                &deleted.states[1],
                &format!("{line}|{eol}{blank}{rest}"),
                &extra,
            );
            assert_eq!(deleted.states[0], deleted.states[2], "{extra:?}");
        }
    }
}

// 只在可编辑预览里完整选中一段代码。第二次全选和部分选区保留 Markdown。
#[test]
fn copying_all_code_uses_the_same_bounds_as_the_first_select_all() {
    for eol in ["\n", "\r\n"] {
        for (open, margin, mark) in [
            ("- 示例\n\n  ", "  ", "```"),
            ("> ", "> ", "~~~"),
            ("> 1. ", ">    ", "```"),
        ] {
            let head = format!("{open}{mark}txt\n").replace('\n', eol);
            let body = format!("{margin}甲{eol}{margin}    乙");
            let source = format!("{head}{body}{eol}{margin}{mark}{eol}{eol}后文{eol}");
            let (mut app, dir) = live_editing_doc("md-copy-contained", &source, "乙", |app| {
                app.config.ui_animations = Some(false);
            });
            let history = app.editor.active().unwrap().history.version();
            assert!(app.live_select_all());
            let selected = app.editor.active().unwrap().selection;
            let from = head.chars().count();
            assert_eq!(selected.range(), from..from + body.chars().count());
            app.copy(false);
            assert_eq!(app.clipboard.copied, Some(format!("甲{eol}    乙")));
            assert_eq!(app.editor.active().unwrap().selection, selected);
            assert!(app.live_select_all());
            app.copy(false);
            assert_eq!(app.clipboard.copied.as_deref(), Some(source.as_str()));
            let partial = plinth_core::Selection::new(selected.to() - 1, selected.from());
            app.editor.active_mut().unwrap().selection = partial;
            app.copy(false);
            assert_eq!(app.clipboard.copied.as_deref(), body.strip_suffix('乙'));
            assert_eq!(app.editor.active().unwrap().selection, partial);
            assert_eq!(doc_text(&app), source);
            assert_eq!(app.editor.active().unwrap().history.version(), history);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}
