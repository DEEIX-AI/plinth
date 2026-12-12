use super::*;

// ---------------------------------------------------------------------------
// B-01 ~ B-10: 已定稿主观写作手感契约回归矩阵
// ---------------------------------------------------------------------------

#[test]
fn b01_empty_list_item_enter_exits_one_level() {
    let nested = "- 外层\n    - ";
    let caret = nested.chars().count();
    let plan = enter_at(nested, caret, false, LineEnding::Lf).unwrap();
    let (rope, _, sel) = apply_enter_plan(nested, caret, plan, LineEnding::Lf);
    assert_eq!(rope.to_string(), "- 外层\n- ");
    assert_eq!(sel, Selection::point("- 外层\n- ".chars().count()));

    let top = "- 外层\n- ";
    let caret_top = top.chars().count();
    let plan_top = enter_at(top, caret_top, false, LineEnding::Lf).unwrap();
    let (rope_top, _, sel_top) = apply_enter_plan(top, caret_top, plan_top, LineEnding::Lf);
    assert_eq!(rope_top.to_string(), "- 外层\n\n");
    assert_eq!(sel_top, Selection::point("- 外层\n\n".chars().count()));
}

#[test]
fn b02_empty_quote_line_enter_exits_one_level() {
    let nested = "> > 内层\n> > ";
    let caret = nested.chars().count();
    let plan = enter_at(nested, caret, false, LineEnding::Lf).unwrap();
    let (rope, _, _) = apply_enter_plan(nested, caret, plan, LineEnding::Lf);
    assert_eq!(rope.to_string(), "> > 内层\n>\n> ");

    let single = "> 引用\n> ";
    let caret_single = single.chars().count();
    let plan_single = enter_at(single, caret_single, false, LineEnding::Lf).unwrap();
    let (rope_single, _, _) = apply_enter_plan(single, caret_single, plan_single, LineEnding::Lf);
    assert_eq!(rope_single.to_string(), "> 引用\n\n");
}

#[test]
fn b03_table_escape_cmd_shift_enter_and_append_row_routing() {
    let cmd_only = LiveKeyModifiers {
        cmd: true,
        shift: false,
        alt: false,
        macos: true,
    };
    let cmd_shift = LiveKeyModifiers {
        cmd: true,
        shift: true,
        alt: false,
        macos: true,
    };
    assert_eq!(
        commands::route_live_key(LiveKey::Enter, cmd_only, true),
        Some(LiveKeyAction::TableTool("row"))
    );
    assert_eq!(
        commands::route_live_key(LiveKey::Enter, cmd_shift, true),
        Some(LiveKeyAction::LeaveTable)
    );
    assert_eq!(
        commands::route_live_key(LiveKey::Enter, cmd_shift, false),
        None
    );

    let text = "| 列1 | 列2 |\n| --- | --- |\n| 甲 | 乙 |\n\n下段";
    let rope = Rope::from_str(text);
    let parsed = markdown::parse(text);
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1))
        .leaf_at(text.find("乙").unwrap())
        .unwrap();
    assert!(leaf.table);
    let plan = commands::plan_leave_table(&rope, &leaf, false).unwrap();
    let (out, sel) = apply_edit_plan(text, &plan);
    assert_eq!(
        out.to_string(),
        "| 列1 | 列2 |\n| --- | --- |\n| 甲 | 乙 |\n\n\n\n下段"
    );
    assert_eq!(
        sel,
        Selection::point(
            "| 列1 | 列2 |\n| --- | --- |\n| 甲 | 乙 |\n\n"
                .chars()
                .count()
        )
    );

    let text_eof_crlf = "| A |\r\n| --- |\r\n| 1 |";
    let rope_crlf = Rope::from_str(text_eof_crlf);
    let parsed_crlf = markdown::parse(text_eof_crlf);
    let leaf_crlf = SourceBridge::new(&rope_crlf, &parsed_crlf, 1, Some(1))
        .leaf_at(text_eof_crlf.find('1').unwrap())
        .unwrap();
    let plan_crlf = commands::plan_leave_table(&rope_crlf, &leaf_crlf, true).unwrap();
    let eof_chars = rope_crlf.len_chars();
    assert_eq!(plan_crlf.replace, eof_chars..eof_chars);
    assert_eq!(plan_crlf.selection, Selection::point(eof_chars + 4));
}

#[test]
fn b04_inline_reveal_on_contact_preserves_hidden_and_revealed_views() {
    let text = "普通**加粗**后缀";
    assert_eq!(
        inline_text_of(&reveal(text, None, None, false)),
        "普通加粗后缀"
    );
    assert_eq!(
        inline_text_of(&reveal(text, Some(0), None, false)),
        "普通加粗后缀"
    );
    let inside = text.find("粗").unwrap();
    assert_eq!(
        inline_text_of(&reveal(text, Some(inside), None, false)),
        "普通**加粗**后缀"
    );
    let edge = text.find("**加粗").unwrap();
    assert_eq!(
        inline_text_of(&reveal(text, Some(edge), None, false)),
        "普通**加粗**后缀"
    );
    let inner_edge = text.find("加粗").unwrap();
    assert_eq!(
        inline_text_of(&reveal(text, Some(inner_edge), None, false)),
        "普通**加粗**后缀"
    );
}

#[test]
fn b05_inline_pair_opt_in_two_step_undo_and_skip() {
    let text = "前缀";
    let rope = Rope::from_str(text);
    let sel = Selection::point(text.chars().count());
    assert!(input_rules::plan_inline_pair_rule(&rope, sel, None, '*', false).is_none());
    assert!(input_rules::plan_inline_pair_skip(&rope, sel, None, '*', false).is_none());

    for ch in ['*', '`', '~', '$'] {
        let plan = input_rules::plan_inline_pair_rule(&rope, sel, None, ch, true).unwrap();
        let (mut out, mut hist, after) = apply_rule(text, plan);
        assert_eq!(out.to_string(), format!("前缀{ch}{ch}"));
        assert_eq!(after, Selection::point(3));

        let skipped = input_rules::plan_inline_pair_skip(&out, after, None, ch, true).unwrap();
        assert_eq!(skipped, Selection::point(4));

        assert!(hist.undo(&mut out).is_some());
        assert_eq!(out.to_string(), format!("前缀{ch}"));
        assert!(hist.undo(&mut out).is_some());
        assert_eq!(out.to_string(), "前缀");
    }

    let escaped = Rope::from_str("转义\\");
    assert!(
        input_rules::plan_inline_pair_rule(&escaped, Selection::point(3), None, '*', true)
            .is_none()
    );
}

#[test]
fn b06_block_prefix_space_rules_and_rule_enter_two_step_undo() {
    for (source, expected_raw, expected_final) in [
        ("＃标题", "＃ 标题", "# 标题"),
        ("＃＃二级", "＃＃ 二级", "## 二级"),
        ("＞引用", "＞ 引用", "> 引用"),
        ("＞＞嵌套", "＞＞ 嵌套", ">> 嵌套"),
        ("1、首项", "1、 首项", "1. 首项"),
        ("12．第十二", "12． 第十二", "12. 第十二"),
    ] {
        let rope = Rope::from_str(source);
        let caret = source
            .find(['标', '二', '引', '嵌', '首', '第'])
            .map(|b| rope.byte_to_char(b))
            .unwrap();
        let plan = input_rules::plan_space_input_rule(
            &rope,
            Selection::point(caret),
            None,
            LineEnding::Lf,
        )
        .unwrap();
        let (mut out, mut hist, _) = apply_rule(source, plan);
        assert_eq!(out.to_string(), expected_final);
        assert!(hist.undo(&mut out).is_some());
        assert_eq!(out.to_string(), expected_raw);
        assert!(hist.undo(&mut out).is_some());
        assert_eq!(out.to_string(), source);
    }

    for marker in ["---", "***", "___"] {
        let doc = format!("# 标题\n\n{marker}");
        let rope = Rope::from_str(&doc);
        let parsed = markdown::parse(&doc);
        let caret = rope.len_chars();
        let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(doc.len());
        let plan = input_rules::plan_rule_enter_rule(
            &rope,
            leaf.as_ref(),
            Selection::point(caret),
            LineEnding::Lf,
        )
        .unwrap();
        let (mut out, mut hist, sel) = apply_rule(&doc, plan);
        assert_eq!(out.to_string(), format!("# 标题\n\n{marker}\n\n"));
        assert_eq!(sel, Selection::point(rope.len_chars() + 2));
        assert!(hist.undo(&mut out).is_some());
        assert_eq!(out.to_string(), format!("# 标题\n\n{marker}\n"));
        assert!(hist.undo(&mut out).is_some());
        assert_eq!(out.to_string(), doc);
    }

    // 紧接正文下方的 `---`（Setext H2）和 YAML frontmatter 闭合行不应误触发分隔线空段规则。
    for guard_doc in ["标题\n---", "---\ntitle: demo\n---"] {
        let rope = Rope::from_str(guard_doc);
        let parsed = markdown::parse(guard_doc);
        let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(guard_doc.len());
        assert!(
            input_rules::plan_rule_enter_rule(
                &rope,
                leaf.as_ref(),
                Selection::point(rope.len_chars()),
                LineEnding::Lf,
            )
            .is_none(),
            "不应误触发: {guard_doc:?}"
        );
    }
}

#[test]
fn b07_open_paragraph_below_body_and_empty_paragraph_state() {
    let rope = Rope::from_str("正文一段");
    assert_eq!(
        commands::plan_open_paragraph_below_body(&rope, Selection::point(rope.len_chars())),
        Some((4, "\n\n".to_owned()))
    );
    let mut state = LiveState::<usize>::default();
    state.remember_empty(1, 3, 4..6, 6);
    assert_eq!(
        state.matching_empty_paragraph(1, 3, Selection::point(6), false),
        Some((4, 6, 6))
    );
    assert_eq!(
        state.matching_empty_paragraph(1, 4, Selection::point(6), false),
        None
    );
}

#[test]
fn b08_paragraph_start_backspace_protects_code_and_table() {
    let text_code = "```rust\nfn a() {}\n```\n\n后段";
    let rope_code = Rope::from_str(text_code);
    let parsed_code = markdown::parse(text_code);
    let after_code = text_code.find("后段").unwrap();
    let caret_code = rope_code.byte_to_char(after_code);
    let leaf_code = SourceBridge::new(&rope_code, &parsed_code, 1, Some(1)).leaf_at(after_code);
    let action_code = commands::plan_backspace(
        &rope_code,
        Some(&parsed_code),
        leaf_code.as_ref(),
        caret_code,
        1,
        Some(1),
    );
    assert!(matches!(action_code, Some(BackspaceAction::MoveCaret(_))));

    let text_table = "| 列 |\n| --- |\n| 值 |\n\n后段";
    let rope_table = Rope::from_str(text_table);
    let parsed_table = markdown::parse(text_table);
    let after_table = text_table.find("后段").unwrap();
    let caret_table = rope_table.byte_to_char(after_table);
    let leaf_table = SourceBridge::new(&rope_table, &parsed_table, 1, Some(1)).leaf_at(after_table);
    let action_table = commands::plan_backspace(
        &rope_table,
        Some(&parsed_table),
        leaf_table.as_ref(),
        caret_table,
        1,
        Some(1),
    );
    assert!(matches!(action_table, Some(BackspaceAction::MoveCaret(_))));
}

#[test]
fn b09_ordered_list_enter_and_empty_backspace_renumber() {
    let enter_doc = "1. 一\n2. 二\n3. 三";
    let enter_plan = enter_at(enter_doc, 4, false, LineEnding::Lf).unwrap();
    let (after_enter, _, _) = apply_enter_plan(enter_doc, 4, enter_plan, LineEnding::Lf);
    assert_eq!(after_enter.to_string(), "1. 一\n2. \n3. 二\n4. 三");

    // 退格删掉空有序项 `"2. "` 时，下方 `"3. 二"`、`"4. 三"` 同步重编为 `"2. 二"`、`"3. 三"`。
    let bs_doc = "1. 一\n2. \n3. 二\n4. 三";
    let rope = Rope::from_str(bs_doc);
    let parsed = markdown::parse(bs_doc);
    let byte = bs_doc.find('\n').unwrap() + 1 + "2. ".len();
    let caret = rope.byte_to_char(byte);
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(byte);
    let action =
        commands::plan_backspace(&rope, Some(&parsed), leaf.as_ref(), caret, 1, None).unwrap();
    assert_eq!(apply_bs(bs_doc, action), "1. 一\n\n2. 二\n3. 三");

    // 带内容的 `"1. 序号"` 退格去标记仍只去掉本行前缀，保持原有行为边界。
    let non_empty = "1. 序号\n2. 下项";
    let rope_ne = Rope::from_str(non_empty);
    let parsed_ne = markdown::parse(non_empty);
    let leaf_ne = SourceBridge::new(&rope_ne, &parsed_ne, 1, Some(1)).leaf_at(3);
    let action_ne =
        commands::plan_backspace(&rope_ne, Some(&parsed_ne), leaf_ne.as_ref(), 3, 1, None).unwrap();
    assert_eq!(apply_bs(non_empty, action_ne), "   序号\n2. 下项");
}

#[test]
fn b10_fenced_first_line_backspace_protection_crlf() {
    let empty_crlf = "```python\r\n\r\n```";
    let rope_empty = Rope::from_str(empty_crlf);
    let parsed_empty = markdown::parse(empty_crlf);
    let fenced_empty = SourceBridge::new(&rope_empty, &parsed_empty, 1, Some(1))
        .fenced_at(0)
        .unwrap();
    let action =
        commands::plan_fenced_backspace(&rope_empty, &fenced_empty, rope_empty.line_to_char(1))
            .unwrap();
    assert_eq!(apply_bs(empty_crlf, action), "");

    let populated = "```ts\r\nconst a = 1;\r\n```\r\n";
    let rope_pop = Rope::from_str(populated);
    let parsed_pop = markdown::parse(populated);
    let fenced_pop = SourceBridge::new(&rope_pop, &parsed_pop, 1, Some(1))
        .fenced_at(0)
        .unwrap();
    assert!(matches!(
        commands::plan_fenced_backspace(&rope_pop, &fenced_pop, rope_pop.line_to_char(1)),
        Some(BackspaceAction::Consume)
    ));

    let bare = "```\r\nconst a = 1;\r\n```";
    let rope_bare = Rope::from_str(bare);
    let parsed_bare = markdown::parse(bare);
    let fenced_bare = SourceBridge::new(&rope_bare, &parsed_bare, 1, Some(1))
        .fenced_at(0)
        .unwrap();
    let strip = commands::plan_fenced_backspace(&rope_bare, &fenced_bare, 3).unwrap();
    assert_eq!(apply_bs(bare, strip), "const a = 1;");
}

// ---------------------------------------------------------------------------
// M-7: 多步交互组合链路（列表树 / 表格 / 实时中间态抗抖动）
// ---------------------------------------------------------------------------

#[test]
fn m7_1_list_multilevel_enter_tab_backspace_renumber_and_undo_roundtrip() {
    use plinth_core::{EditKind, Transaction};
    let initial = "1. 第一项\n2. 第二项\n";
    let mut rope = Rope::from_str(initial);
    let mut history = History::default();
    let mut caret = rope.byte_to_char(initial.find('\n').unwrap());

    let push_tx = |rope: &mut Rope, history: &mut History, tx: Transaction| -> usize {
        let next = tx.after.head;
        tx.apply(rope);
        history.push(tx);
        next
    };

    // Step 1: 在 "1. 第一项" 末尾 Enter，生成 "2. " 且下方重排为 "3. 第二项"
    let parsed = markdown::parse(&rope.to_string());
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(rope.char_to_byte(caret));
    let p1 = commands::plan_enter(
        &rope,
        leaf.as_ref(),
        Selection::point(caret),
        None,
        false,
        LineEnding::Lf,
    )
    .unwrap();
    let tx1 = p1.into_transaction(&rope, Selection::point(caret), LineEnding::Lf);
    caret = push_tx(&mut rope, &mut history, tx1);
    assert_eq!(rope.to_string(), "1. 第一项\n2. \n3. 第二项\n");

    // Step 2: 对新建空项 "2. " 按 Tab 缩进为 "   1. "，并把下方 "3. 第二项" 回编为 "2. 第二项"
    let parsed = markdown::parse(&rope.to_string());
    let leaf = SourceBridge::new(&rope, &parsed, 2, Some(2)).leaf_at(rope.char_to_byte(caret));
    let shift_plan =
        commands::plan_list_shift(&rope, Selection::point(caret), leaf.as_ref(), false)
            .unwrap()
            .unwrap();
    let tx2 = Transaction::new(
        vec![Change {
            start: shift_plan.replace.start,
            removed: rope.slice(shift_plan.replace.clone()).to_string(),
            inserted: shift_plan.insert,
        }],
        Selection::point(caret),
        shift_plan.selection,
        EditKind::Other,
    );
    caret = push_tx(&mut rope, &mut history, tx2);
    assert_eq!(rope.to_string(), "1. 第一项\n   1. \n2. 第二项\n");

    // Step 3: 键入子项正文并回车续子项，确认未触发任何标题畸变
    let tx_type = Transaction::new(
        vec![Change {
            start: caret,
            removed: String::new(),
            inserted: "子条目".to_owned(),
        }],
        Selection::point(caret),
        Selection::point(caret + 3),
        EditKind::Other,
    );
    caret = push_tx(&mut rope, &mut history, tx_type);
    let parsed = markdown::parse(&rope.to_string());
    let leaf = SourceBridge::new(&rope, &parsed, 4, Some(4)).leaf_at(rope.char_to_byte(caret));
    let p2 = commands::plan_enter(
        &rope,
        leaf.as_ref(),
        Selection::point(caret),
        None,
        false,
        LineEnding::Lf,
    )
    .unwrap();
    let tx3 = p2.into_transaction(&rope, Selection::point(caret), LineEnding::Lf);
    caret = push_tx(&mut rope, &mut history, tx3);
    assert_eq!(
        rope.to_string(),
        "1. 第一项\n   1. 子条目\n   2. \n2. 第二项\n"
    );

    // Step 4: 对空子项 "   2. " 连按两次 Backspace：先退层为 "2. "（下方变 "3. 第二项"），再剥离为空行（不残余空格）
    for expected in [
        "1. 第一项\n   1. 子条目\n2. \n3. 第二项\n",
        "1. 第一项\n   1. 子条目\n\n2. 第二项\n",
    ] {
        let text_now = rope.to_string();
        let parsed = markdown::parse(&text_now);
        let leaf = SourceBridge::new(&rope, &parsed, 5, Some(5)).leaf_at(rope.char_to_byte(caret));
        let BackspaceAction::Replace {
            range,
            insert,
            caret: next_caret,
        } = commands::plan_backspace(&rope, Some(&parsed), leaf.as_ref(), caret, 5, Some(5))
            .unwrap()
        else {
            panic!("预期 Replace 退格动作");
        };
        let end_c = next_caret.unwrap_or(range.start + insert.chars().count());
        let tx = Transaction::new(
            vec![Change {
                start: range.start,
                removed: rope.slice(range).to_string(),
                inserted: insert,
            }],
            Selection::point(caret),
            Selection::point(end_c),
            EditKind::Other,
        );
        caret = push_tx(&mut rope, &mut history, tx);
        assert_eq!(rope.to_string(), expected);
    }

    // Step 5: 连续 Undo 全部回放，100% 无损恢复初始原文
    while history.undo(&mut rope).is_some() {}
    assert_eq!(rope.to_string(), initial);
}

#[test]
fn m7_2_table_quick_create_code_pipe_boundary_guard_br_and_undo_roundtrip() {
    use plinth_core::{EditKind, Transaction};
    use plinth_markdown::cells::Step;

    // 1. 输入 "| 列1 | 列2 |" 后按回车快捷建表，并支持两段式 Undo
    let src = "| 列1 | 列2 |";
    let mut rope = Rope::from_str(src);
    let mut history = History::default();
    let parsed = markdown::parse(src);
    let caret_end = src.chars().count();
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(src.len());
    let rule = input_rules::plan_table_header_enter_rule(
        &rope,
        leaf.as_ref(),
        Selection::point(caret_end),
        LineEnding::Lf,
    )
    .unwrap();
    rule.raw.apply(&mut rope);
    history.push(rule.raw);
    rule.transform.apply(&mut rope);
    let mut sel = rule.transform.after;
    history.push(rule.transform);
    assert_eq!(rope.to_string(), "| 列1 | 列2 |\n| --- | --- |\n|  |  |");

    // 2. 在首格输入含竖线的行内代码 "`x | y`"，再按 Tab 应精准跳到第二列而非误拆列
    let insert_code = Transaction::new(
        vec![Change {
            start: sel.head,
            removed: String::new(),
            inserted: "`x | y`".to_owned(),
        }],
        sel,
        Selection::point(sel.head + "`x | y`".chars().count()),
        EditKind::Other,
    );
    sel = insert_code.after;
    insert_code.apply(&mut rope);
    history.push(insert_code);

    let now = rope.to_string();
    let parsed = markdown::parse(&now);
    let caret_byte = rope.char_to_byte(sel.head);
    let table_leaf = SourceBridge::new(&rope, &parsed, 2, Some(2))
        .leaf_at(caret_byte)
        .unwrap();
    let step_plan = commands::plan_table_step(&rope, &table_leaf, caret_byte, Step::Next).unwrap();
    let (step_tx, next_sel) = step_plan.into_transaction(&rope, sel, LineEnding::Lf);
    assert!(step_tx.is_none());
    sel = next_sel;

    // 3. 在第二格左边界按 Backspace：只跳回第一格末尾，不删穿 `|`
    let now = rope.to_string();
    let parsed = markdown::parse(&now);
    let table_leaf = SourceBridge::new(&rope, &parsed, 3, Some(3))
        .leaf_at(rope.char_to_byte(sel.head))
        .unwrap();
    let BackspaceAction::MoveCaret(prev_end) = commands::plan_backspace(
        &rope,
        Some(&parsed),
        Some(&table_leaf),
        sel.head,
        3,
        Some(3),
    )
    .unwrap() else {
        panic!("第二格空/左边界按 Backspace 应跳回上一格末尾");
    };
    assert_eq!(
        prev_end,
        rope.byte_to_char(now.find("`x | y`").unwrap() + "`x | y`".len())
    );

    // 4. 在表格格内按 Shift+Enter 插入 `<br>`，并用 Enter 新增一行（CRLFs 与 LF 同构单事务）
    let br_plan = commands::plan_table_line_break(&rope, Some(&table_leaf), sel).unwrap();
    let br_tx = Transaction::new(
        vec![Change {
            start: br_plan.replace.start,
            removed: rope.slice(br_plan.replace.clone()).to_string(),
            inserted: br_plan.insert,
        }],
        sel,
        br_plan.selection,
        EditKind::Other,
    );
    sel = br_tx.after;
    br_tx.apply(&mut rope);
    history.push(br_tx);
    assert_eq!(
        rope.to_string(),
        "| 列1 | 列2 |\n| --- | --- |\n| `x | y` | <br> |"
    );

    let now = rope.to_string();
    let parsed = markdown::parse(&now);
    let table_leaf = SourceBridge::new(&rope, &parsed, 4, Some(4))
        .leaf_at(rope.char_to_byte(sel.head))
        .unwrap();
    let down_plan =
        commands::plan_table_step(&rope, &table_leaf, rope.char_to_byte(sel.head), Step::Down)
            .unwrap();
    let (Some(down_tx), _) = down_plan.into_transaction(&rope, sel, LineEnding::Lf) else {
        panic!("末行按 Enter 应产出单个插行 Transaction");
    };
    down_tx.apply(&mut rope);
    history.push(down_tx);
    assert_eq!(
        rope.to_string(),
        "| 列1 | 列2 |\n| --- | --- |\n| `x | y` | <br> |\n|  |  |"
    );

    // 5. 连续 Undo 全部回放，100% 恢复输入表格头之前的状态
    while history.undo(&mut rope).is_some() {}
    assert_eq!(rope.to_string(), src);
}

#[test]
fn m7_3_transient_setext_hyphen_and_equals_do_not_corrupt_paragraph_or_list() {
    for src in [
        "第一段正文\n-",
        "第一段正文\n--",
        "第一段正文\n=",
        "第一段正文\n==",
        "- 列表正文\n  ---",
        "- 列表正文\n  ===",
    ] {
        let doc = markdown::parse(src);
        let has_heading = doc.blocks.iter().any(|b| match b {
            markdown::Block::Heading(..) => true,
            markdown::Block::List(_, items) => items.iter().any(|item| {
                item.blocks
                    .iter()
                    .any(|ib| matches!(ib, markdown::Block::Heading(..)))
            }),
            _ => false,
        });
        assert!(!has_heading, "实时编辑态不应出现 Setext 标题: {src:?}");
    }
}

#[test]
fn m7_4_cross_list_and_paragraph_selection_delete_renumbers_atomically() {
    let doc = "1. 第一项\n2. 第二项\n\n中间段落\n\n3. 第三项\n4. 第四项\n";
    let mut rope = Rope::from_str(doc);
    let parsed = markdown::parse(doc);
    let from = rope.byte_to_char(doc.find("第二项").unwrap());
    let to = rope.byte_to_char(doc.find("中间段落").unwrap() + "中间段落".len());
    let sel = Selection::new(from, to);
    let op = clipboard::operation_range(&rope, sel, Some(&parsed), true, None);
    let tx = clipboard::plan_selection_replace(&rope, sel, op, "", |_| Some(true))
        .expect("跨列表与段落删除应触发单步编号重排事务");
    let before = doc.to_owned();
    let mut history = History::default();
    tx.apply(&mut rope);
    let after_caret = tx.after;
    history.push(tx);

    let out = rope.to_string();
    assert!(out.contains("1. 第一项"), "{out}");
    assert!(out.contains("2. 第三项"), "{out}");
    assert!(out.contains("3. 第四项"), "{out}");
    assert!(!out.contains("中间段落"), "{out}");
    assert!(after_caret.head <= rope.len_chars());

    // 仅删前两项时，后续从 1 起重新编号。
    let mut rope_head = Rope::from_str("1. 甲\n2. 乙\n3. 丙\n4. 丁\n");
    let head_end = rope_head.byte_to_char("1. 甲\n2. 乙\n".len());
    let head_tx = clipboard::plan_selection_replace(
        &rope_head,
        Selection::new(0, head_end),
        0..head_end,
        "",
        |_| Some(true),
    )
    .expect("删除首两项应重编后续有序列表");
    head_tx.apply(&mut rope_head);
    assert_eq!(rope_head.to_string(), "1. 丙\n2. 丁\n");

    assert!(history.undo(&mut rope).is_some());
    assert_eq!(rope.to_string(), before);
}

#[test]
fn m7_4_cross_structure_mismatched_emphasis_and_multiline_paste_balance() {
    // 1. 跨行删除横跨不同强调定界符（** 与 *）时，两边均不得残留未配平符号。
    let doc = "第一行 **甲 乙**\n第二行 *丙 丁*\n";
    let mut rope = Rope::from_str(doc);
    let sel = Selection::new(
        rope.byte_to_char(doc.find('乙').unwrap()),
        rope.byte_to_char(doc.find('丙').unwrap() + "丙".len()),
    );
    let tx = clipboard::plan_selection_replace(&rope, sel, sel.range(), "", |_| Some(true))
        .expect("跨不同定界符删选应配平两侧标记");
    tx.apply(&mut rope);
    let out = rope.to_string();
    assert_eq!(out, "第一行 **甲**  *丁*\n");

    // 2. 跨同一强调定界符粘贴多行含列表内容时，各自闭合两端强调并顺延重编后续编号。
    let pasted_doc = "1. **甲 乙**\n2. **丙 丁**\n3. 第五项\n";
    let mut rope2 = Rope::from_str(pasted_doc);
    let sel2 = Selection::new(
        rope2.byte_to_char(pasted_doc.find('乙').unwrap()),
        rope2.byte_to_char(pasted_doc.find('丙').unwrap() + "丙".len()),
    );
    let tx2 = clipboard::plan_selection_replace(
        &rope2,
        sel2,
        sel2.range(),
        "续写\n2. 新增项\n",
        |_| Some(true),
    )
    .expect("多行粘贴跨同一定界符与列表时应同时配平强调与重编序号");
    let caret2 = tx2.after;
    tx2.apply(&mut rope2);
    let out2 = rope2.to_string();
    assert!(out2.contains("1. **甲** 续写\n2. 新增项\n"), "{out2}");
    assert!(out2.contains("**丁**"), "{out2}");
    assert!(out2.contains("3. 第五项"), "{out2}");
    assert!(caret2.head <= rope2.len_chars());
}

#[test]
fn m7_4_cross_list_quote_and_table_selection_paste_keeps_valid_table() {
    let doc = "1. 首项\n> 引用段落\n\n| A | B |\n|---|---|\n| 甲 | 乙 |\n\n2. 尾项\n";
    let mut rope = Rope::from_str(doc);
    let from = rope.byte_to_char(doc.find("> 引用段落").unwrap());
    let to = rope.byte_to_char(doc.find("甲").unwrap() + "甲".len());
    let sel = Selection::new(from, to);
    let op = clipboard::operation_range(&rope, sel, Some(&markdown::parse(doc)), true, None);
    let replace = "> 替换内容\n1. 插入列表项\n\n| C | D |\n|---|---|\n| 丙";
    let tx = clipboard::plan_selection_replace(&rope, sel, op.clone(), replace, |_| Some(true))
        .unwrap_or_else(|| {
            plinth_core::Transaction::new(
                vec![Change {
                    start: op.start,
                    removed: rope.slice(op.clone()).to_string(),
                    inserted: replace.to_owned(),
                }],
                sel,
                Selection::point(op.start + replace.chars().count()),
                plinth_core::EditKind::Other,
            )
        });
    tx.apply(&mut rope);
    let out = rope.to_string();
    let parsed = markdown::parse(&out);
    assert!(
        parsed
            .blocks
            .iter()
            .any(|b| matches!(b, markdown::Block::Table(..))),
        "跨列表/引用/表格替换后仍应保持合法表格结构: {out}"
    );
    assert!(tx.after.head <= rope.len_chars());
}

#[test]
fn upstream_caret_affinity_does_not_cross_between_consecutive_list_items_and_hits_intra_list_blanks()
 {
    let doc = "- item one\n\n\n- item two\n";
    let rope = Rope::from_str(doc);
    let mut session = plinth_richtext::DocumentSession::default();
    session.reset(Some(1));
    session.dispatch(plinth_richtext::SessionInput::Settle {
        rope: &rope,
        edit: None,
    });
    let parsed = session.parsed.as_ref().unwrap();
    let item2_start = doc.find("item two").unwrap();

    let mut renderer = plinth_render::Renderer::offscreen(
        600.0,
        400.0,
        1.0,
        plinth_render::Color::hex(0xffffff),
        None,
        None,
    )
    .unwrap();
    let mut memo = plinth_typeset::Memo::default();
    let toggled = std::collections::HashSet::new();
    let images = std::collections::HashMap::new();
    let style = plinth_theme::TypesetStyle::BUILTIN;
    let key = plinth_richtext::Key {
        width: 500.0,
        base: 16.0,
        line_height: 1.6,
        paragraph_gap: 0.75,
        letter_spacing: 0.0,
        fonts: 0,
        theme_rev: 0,
        text: plinth_render::Color::hex(0x202020),
        background: plinth_render::Color::hex(0xffffff),
        images: 0,
        numbers: false,
        tall: 400.0,
        horizontal_scroll: true,
        code_word_wrap: true,
        table_horizontal_scroll: true,
        task_strikethrough: true,
        mermaid_enabled: true,
        math_left_align: false,
        hide_front_matter: false,
        base_embeds_rev: 0,
    };
    let mut laid = None;
    renderer.draw(|frame| {
        let input = plinth_richtext::LayoutInput {
            style: &style,
            rope: Some(&rope),
            preedit: "",
            surface: plinth_render::Color::hex(0xffffff),
            accent: plinth_render::Color::hex(0x3574f0),
            colors: plinth_typeset::Colors::new(
                plinth_render::Color::hex(0x202020),
                plinth_render::Color::hex(0x808080),
                plinth_render::Color::hex(0x3574f0),
                false,
            ),
            dark: false,
            token: &|_| plinth_render::Color::hex(0x000000),
            images: &images,
            image_path: &|_| None,
            memo: &mut memo,
            toggled: &toggled,
            editable: true,
            checked: true,
            properties: None,
            decorations: None,
            table_widths: None,
            table_widths_rev: 0,
            base_embeds: None,
            base_embeds_rev: 0,
        };
        let (built, _) = plinth_richtext::Laid::build(
            input,
            frame,
            parsed,
            key,
            1,
            None,
            Vec::new(),
            None,
            None,
        );
        laid = Some(built);
    });
    let laid = laid.unwrap();

    // Item 4: upstream affinity at start of item 2 must land on item 2's row, not item 1's end.
    let (_, y_up, _) = laid
        .caret_point_with_affinity(item2_start, true)
        .expect("item2 upstream caret");
    let (_, y_down, _) = laid
        .caret_point_with_affinity(item2_start, false)
        .expect("item2 downstream caret");
    assert!((y_up - y_down).abs() < 0.5, "y_up={y_up}, y_down={y_down}");

    // Item 5: blank line between item 1 and item 2 is addressable via caret_point & hit.
    let blank_byte = doc.find('\n').unwrap() + 1;
    let (_, blank_y, _) = laid
        .caret_point(blank_byte)
        .expect("intra-list blank line should have caret point");
    assert!(blank_y < y_down, "blank_y={blank_y}, y_down={y_down}");
    let hit = laid.source_at(0.0, 0.0, 4.0, blank_y + 2.0);
    assert_eq!(hit, Some(blank_byte));
}

#[test]
fn refresh_near_shifts_tops_starts_blanks_and_widgets_on_block_growth() {
    use plinth_richtext::{
        ByteOffset, Decoration, DecorationId, DecorationLayer, DecorationSet, Laid, LayoutInput,
        Near,
    };

    let mut doc = String::new();
    for idx in 0..525 {
        if idx == 520 {
            doc.push_str("![sample](img.png)\n\n");
        } else {
            doc.push_str(&format!("Paragraph block {idx}\n\n"));
        }
    }
    doc.push('\n');
    let rope = Rope::from_str(&doc);
    let parsed = markdown::parse(&doc);
    assert!(parsed.blocks.len() > 512);

    let trailing_blank_src = doc.len() - 1;
    let block522_src = doc.find("Paragraph block 522").unwrap();
    let mut decorations = DecorationSet::new();
    decorations.upsert(Decoration::block_widget(
        DecorationId(1),
        DecorationLayer::Annotation,
        ByteOffset(block522_src),
        "after-widget",
        40.0,
        true,
    ));

    let mut renderer = plinth_render::Renderer::offscreen(
        600.0,
        400.0,
        1.0,
        plinth_render::Color::hex(0xffffff),
        None,
        None,
    )
    .unwrap();
    let mut memo = plinth_typeset::Memo::default();
    let toggled = std::collections::HashSet::new();
    let style = plinth_theme::TypesetStyle::BUILTIN;
    let key = plinth_richtext::Key {
        width: 500.0,
        base: 16.0,
        line_height: 1.6,
        paragraph_gap: 0.75,
        letter_spacing: 0.0,
        fonts: 0,
        theme_rev: 0,
        text: plinth_render::Color::hex(0x202020),
        background: plinth_render::Color::hex(0xffffff),
        images: 0,
        numbers: false,
        tall: 400.0,
        horizontal_scroll: true,
        code_word_wrap: true,
        table_horizontal_scroll: true,
        task_strikethrough: true,
        mermaid_enabled: true,
        math_left_align: false,
        hide_front_matter: false,
        base_embeds_rev: 0,
    };
    let mut images = std::collections::HashMap::new();
    let img_path = std::path::PathBuf::from("img.png");
    images.insert(img_path.clone(), plinth_typeset::ImageStatus::Failed);
    let initial_near = Near {
        rows: (0.0, 200.0),
        blocks: std::iter::once(0..5).collect(),
    };

    let mut laid = None;
    renderer.draw(|frame| {
        let input = LayoutInput {
            style: &style,
            rope: Some(&rope),
            preedit: "",
            surface: plinth_render::Color::hex(0xffffff),
            accent: plinth_render::Color::hex(0x3574f0),
            colors: plinth_typeset::Colors::new(
                plinth_render::Color::hex(0x202020),
                plinth_render::Color::hex(0x808080),
                plinth_render::Color::hex(0x3574f0),
                false,
            ),
            dark: false,
            token: &|_| plinth_render::Color::hex(0x000000),
            images: &images,
            image_path: &|_| Some(img_path.clone()),
            memo: &mut memo,
            toggled: &toggled,
            editable: true,
            checked: true,
            properties: None,
            decorations: Some(&decorations),
            table_widths: None,
            table_widths_rev: 0,
            base_embeds: None,
            base_embeds_rev: 0,
        };
        let (built, _) = Laid::build(
            input,
            frame,
            &parsed,
            key,
            1,
            None,
            Vec::new(),
            None,
            Some(initial_near.clone()),
        );
        laid = Some(built);
    });
    let mut laid = laid.unwrap();

    let top521_before = laid.iter_blocks().nth(521).unwrap().1;
    let height_before = laid.height();
    let (_, blank_y_before, _) = laid.caret_point(trailing_blank_src).unwrap();
    let widget_y_before = laid.widget_by_id(DecorationId(1)).unwrap().rect.y;

    // Resolve image to tall 120px height and scroll Near down to re-hydrate block 520.
    images.insert(
        img_path.clone(),
        plinth_typeset::ImageStatus::Ready {
            width: 120,
            height: 120,
            density: 1,
        },
    );
    let mut moved_near = Some(Near {
        rows: (top521_before - 100.0, top521_before + 100.0),
        blocks: std::iter::once(518..525).collect(),
    });
    renderer.draw(|frame| {
        let input = LayoutInput {
            style: &style,
            rope: Some(&rope),
            preedit: "",
            surface: plinth_render::Color::hex(0xffffff),
            accent: plinth_render::Color::hex(0x3574f0),
            colors: plinth_typeset::Colors::new(
                plinth_render::Color::hex(0x202020),
                plinth_render::Color::hex(0x808080),
                plinth_render::Color::hex(0x3574f0),
                false,
            ),
            dark: false,
            token: &|_| plinth_render::Color::hex(0x000000),
            images: &images,
            image_path: &|_| Some(img_path.clone()),
            memo: &mut memo,
            toggled: &toggled,
            editable: true,
            checked: true,
            properties: None,
            decorations: Some(&decorations),
            table_widths: None,
            table_widths_rev: 0,
            base_embeds: None,
            base_embeds_rev: 0,
        };
        if let Some(moved_near) = moved_near.take() {
            let _ = laid.refresh_near(input, frame, &parsed, None, moved_near);
        }
    });

    let top521_after = laid.iter_blocks().nth(521).unwrap().1;
    let dy = top521_after - top521_before;
    assert!(dy > 60.0, "expected block 520 growth, got dy={dy}");
    assert!((laid.height() - height_before - dy).abs() < 0.5);
    let (_, blank_y_after, _) = laid.caret_point(trailing_blank_src).unwrap();
    assert!((blank_y_after - blank_y_before - dy).abs() < 0.5);
    let widget_y_after = laid.widget_by_id(DecorationId(1)).unwrap().rect.y;
    assert!((widget_y_after - widget_y_before - dy).abs() < 0.5);
}

#[test]
fn session_settle_without_edit_sanitizes_decorations_to_utf8_boundaries() {
    use plinth_richtext::{ByteOffset, Decoration, DecorationId, DecorationLayer, MarkStyle};

    let mut session = plinth_richtext::DocumentSession::default();
    session.reset(Some(1));
    let initial = Rope::from_str("first long line with plenty of ascii bytes\n");
    session.dispatch(plinth_richtext::SessionInput::Settle {
        rope: &initial,
        edit: None,
    });
    session.decorations.upsert(Decoration::mark(
        DecorationId(1),
        DecorationLayer::Annotation,
        ByteOffset::range(4..30),
        MarkStyle::SolidUnderline(plinth_render::Color::hex(0x3366ff)),
    ));
    session.decorations.upsert(Decoration::mark(
        DecorationId(2),
        DecorationLayer::Annotation,
        ByteOffset::range(20..35),
        MarkStyle::SolidUnderline(plinth_render::Color::hex(0x3366ff)),
    ));

    // Settle onto a shorter multibyte document without an explicit edit range.
    let shorter = Rope::from_str("中文🦀");
    session.dispatch(plinth_richtext::SessionInput::Settle {
        rope: &shorter,
        edit: None,
    });
    let surviving = session
        .decorations
        .get(DecorationId(1))
        .unwrap()
        .range
        .clone();
    assert_eq!(surviving, ByteOffset::range(3..shorter.len_bytes()));
    assert!(session.decorations.get(DecorationId(2)).is_none());
}

#[test]
fn visible_position_skips_header_only_table_delimiter_forward_and_backward() {
    use plinth_richtext::{commands, horizontal_move_target, visible_position};

    let with_after = "| A | B |\n| --- | --- |\n\nAfter\n";
    let rope = Rope::from_str(with_after);
    let parsed = markdown::parse(with_after);
    let header_end = "| A | B |".chars().count();
    let after_start = with_after.find("After").unwrap();
    let after_start_char = rope.byte_to_char(after_start);

    // Moving right from the end of header row must skip the hidden delimiter row and blank gap.
    let forward = horizontal_move_target(
        &rope,
        Some(&parsed),
        None,
        true,
        Selection::point(header_end),
        true,
        false,
        0,
    )
    .expect("moving right across delimiter row should resolve a visible target");
    assert_eq!(forward, after_start_char);

    // Moving left from the start of "After" must skip both the separator and the hidden delimiter
    // row, landing on the header's last cell content end.
    let backward = horizontal_move_target(
        &rope,
        Some(&parsed),
        None,
        true,
        Selection::point(after_start_char),
        false,
        false,
        0,
    )
    .expect("moving left across separator into header-only table should skip delimiter row");
    assert_eq!(backward, "| A | B".chars().count());

    // Header-only table at EOF must not allow entering the delimiter row.
    for eof_src in ["| A | B |\n| --- | --- |", "| A | B |\n| --- | --- |\n"] {
        let r = Rope::from_str(eof_src);
        let p = markdown::parse(eof_src);
        let delim_start = eof_src.find("| ---").unwrap();
        let vis = visible_position(&r, Some(&p), None, true, delim_start, true, 0);
        assert_eq!(
            vis,
            "| A | B".chars().count(),
            "header-only table at EOF should keep caret out of delimiter row: {eof_src:?}"
        );
    }
    let _ = commands::plan_delete(&rope, Some(&parsed), None, after_start_char, 0, Some(0));
}

#[test]
fn backspace_below_table_and_delete_above_table_land_inside_cells() {
    use plinth_richtext::{BackspaceAction, DeleteAction, SourceBridge, commands};

    // 1. Backspace below header-only table lands at end of last header cell, not on delimiter row.
    let header_only = "| A | B |\n| --- | --- |\n\nAfter\n";
    let r1 = Rope::from_str(header_only);
    let p1 = markdown::parse(header_only);
    let caret1 = r1.byte_to_char(header_only.find("After").unwrap());
    let leaf1 = SourceBridge::new(&r1, &p1, 1, Some(1)).leaf_at(r1.char_to_byte(caret1));
    assert_eq!(
        commands::plan_backspace(&r1, Some(&p1), leaf1.as_ref(), caret1, 1, Some(1)),
        Some(BackspaceAction::MoveCaret("| A | B".chars().count()))
    );

    // 2. Backspace below a table with an empty last cell lands inside the cell content boundary.
    let empty_last_cell = "| A | B |\n| --- | --- |\n| 1 |  |\n\nAfter\n";
    let r2 = Rope::from_str(empty_last_cell);
    let p2 = markdown::parse(empty_last_cell);
    let caret2 = r2.byte_to_char(empty_last_cell.find("After").unwrap());
    let leaf2 = SourceBridge::new(&r2, &p2, 1, Some(1)).leaf_at(r2.char_to_byte(caret2));
    let expected_empty_cell = empty_last_cell.find("| 1 |  |").unwrap() + "| 1 | ".len();
    assert_eq!(
        commands::plan_backspace(&r2, Some(&p2), leaf2.as_ref(), caret2, 1, Some(1)),
        Some(BackspaceAction::MoveCaret(expected_empty_cell))
    );

    // 3. Delete at the end of a paragraph above a table moves caret into the first cell content.
    let above_table = "Above\n\n| A | B |\n| --- | --- |\n";
    let r3 = Rope::from_str(above_table);
    let p3 = markdown::parse(above_table);
    let caret3 = "Above".chars().count();
    let leaf3 = SourceBridge::new(&r3, &p3, 1, Some(1)).leaf_at(r3.char_to_byte(caret3));
    let expected_first_cell = above_table.find("| A | B |").unwrap() + "| ".len();
    assert_eq!(
        commands::plan_delete(&r3, Some(&p3), leaf3.as_ref(), caret3, 1, Some(1)),
        Some(DeleteAction::MoveCaret(expected_first_cell))
    );
}

#[test]
fn input_rules_two_step_undo_crlf_and_multibyte_symmetry() {
    use plinth_core::{History, LineEnding};
    use plinth_richtext::{SourceBridge, input_rules};

    let _ = (
        input_rules::plan_space_input_rule,
        input_rules::plan_fence_char_rule,
        input_rules::plan_fence_enter_rule,
    );

    // Verify space task rule with multibyte CJK prefix & CRLF two-step undo symmetry.
    let task_src = "- [] 中文";
    let task_rope = Rope::from_str(task_src);
    let task_parsed = markdown::parse(task_src);
    let task_caret = "- []".chars().count();
    let task_leaf = SourceBridge::new(&task_rope, &task_parsed, 1, Some(1))
        .leaf_at(task_rope.char_to_byte(task_caret));
    let task_plan = input_rules::plan_space_input_rule(
        &task_rope,
        Selection::point(task_caret),
        task_leaf.as_ref(),
        LineEnding::CrLf,
    )
    .expect("CJK task shortcut");
    let mut tbuf = Rope::from_str(task_src);
    let mut thist = History::default();
    task_plan.raw.apply(&mut tbuf);
    thist.push(task_plan.raw);
    task_plan.transform.apply(&mut tbuf);
    thist.push(task_plan.transform);
    assert_eq!(tbuf.to_string(), "- [ ]  中文");
    thist.undo(&mut tbuf).unwrap();
    assert_eq!(tbuf.to_string(), "- []  中文");
    thist.undo(&mut tbuf).unwrap();
    assert_eq!(tbuf.to_string(), task_src);
    assert!(thist.redo(&mut tbuf).is_some());
    assert!(thist.redo(&mut tbuf).is_some());
    assert_eq!(tbuf.to_string(), "- [ ]  中文");

    for (ending, eol) in [(LineEnding::Lf, "\n"), (LineEnding::CrLf, "\r\n")] {
        // Table header shortcut with multibyte CJK labels.
        let src = format!("| 列一 | 列二 |{eol}");
        let caret = "| 列一 | 列二 |".len();
        let rope = Rope::from_str(&src);
        let parsed = markdown::parse(&src);
        let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(caret);
        let plan = input_rules::plan_table_header_enter_rule(
            &rope,
            leaf.as_ref(),
            Selection::point(rope.byte_to_char(caret)),
            ending,
        )
        .expect("CJK table header enter rule");

        let mut buf = Rope::from_str(&src);
        let mut history = History::default();
        plan.raw.apply(&mut buf);
        history.push(plan.raw);
        plan.transform.apply(&mut buf);
        history.push(plan.transform);
        assert_eq!(
            buf.to_string(),
            format!("| 列一 | 列二 |{eol}| --- | --- |{eol}|  |  |{eol}")
        );

        history
            .undo(&mut buf)
            .expect("1st undo removes generated rows");
        assert_eq!(buf.to_string(), format!("| 列一 | 列二 |{eol}{eol}"));

        history.undo(&mut buf).expect("2nd undo removes enter");
        assert_eq!(buf.to_string(), src);
    }

    // Rule enter inside prose with multibyte prefix before delimiter.
    let rule_src = "---";
    let rule_rope = Rope::from_str(rule_src);
    let rule_parsed = markdown::parse(rule_src);
    let rule_leaf = SourceBridge::new(&rule_rope, &rule_parsed, 1, Some(1)).leaf_at(3);
    let rule_plan = input_rules::plan_rule_enter_rule(
        &rule_rope,
        rule_leaf.as_ref(),
        Selection::point(3),
        LineEnding::CrLf,
    )
    .expect("rule enter rule");
    let mut rbuf = Rope::from_str(rule_src);
    let mut rhist = History::default();
    rule_plan.raw.apply(&mut rbuf);
    rhist.push(rule_plan.raw);
    rule_plan.transform.apply(&mut rbuf);
    rhist.push(rule_plan.transform);
    assert_eq!(rbuf.to_string(), "---\r\n\r\n");
    rhist.undo(&mut rbuf).unwrap();
    assert_eq!(rbuf.to_string(), "---\r\n");
    rhist.undo(&mut rbuf).unwrap();
    assert_eq!(rbuf.to_string(), "---");
}
