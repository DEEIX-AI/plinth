use super::*;
use plinth_markdown::{self as markdown, paragraph::Kind as ParagraphKind};

fn apply_plan(text: &str, plan: &EditPlan) -> String {
    let mut rope = Rope::from_str(text);
    rope.remove(plan.replace.clone());
    rope.insert(plan.replace.start, &plan.insert);
    rope.to_string()
}

#[test]
fn table_navigation_uses_local_rope_rows_and_preserves_crlf() {
    let text = format!(
        "前置段落\r\n\r\n| a | b |\r\n| --- | --- |\r\n{}n | 中\r\n",
        "| x | y |\r\n".repeat(2_000)
    );
    let rope = Rope::from_str(&text);
    let parsed = markdown::parse(&text);
    let caret = text.rfind('中').unwrap();
    let bridge = SourceBridge::new(&rope, &parsed, 1, Some(1));
    let leaf = bridge.leaf_at(caret).unwrap();
    let next = plan_table_step(&rope, &leaf, caret, TableStep::Next).unwrap();
    let (transaction, _) = next.into_transaction(
        &rope,
        Selection::point(rope.byte_to_char(caret)),
        LineEnding::CrLf,
    );
    let change = &transaction.unwrap().changes[0];
    assert_eq!(rope.char_to_byte(change.start), caret + '中'.len_utf8());
    assert_eq!(change.inserted, "\r\n|  |  |");
}

#[test]
fn inline_format_toggles_bold_and_respects_code_blocks() {
    let text = "hello world\n\n```rust\nlet x = 1;\n```\n";
    let rope = Rope::from_str(text);
    let parsed = markdown::parse(text);
    let bridge = SourceBridge::new(&rope, &parsed, 1, Some(1));

    let prose_leaf = bridge.leaf_at(6).unwrap();
    let plan = plan_inline_format(&rope, Selection::new(6, 11), Some(&prose_leaf), "**")
        .expect("正文内应允许加粗");
    assert_eq!(
        apply_plan(text, &plan),
        "hello **world**\n\n```rust\nlet x = 1;\n```\n"
    );
    assert_eq!(plan.selection, Selection::new(8, 13));

    let code_at = text.find("let x").unwrap();
    let code_leaf = bridge.leaf_at(code_at).unwrap();
    let code_char = rope.byte_to_char(code_at);
    assert!(
        plan_inline_format(
            &rope,
            Selection::new(code_char, code_char + 3),
            Some(&code_leaf),
            "**"
        )
        .is_none()
    );
}

#[test]
fn route_live_key_dispatches_table_fence_and_navigation_intents() {
    let plain = LiveKeyModifiers::default();
    let cmd_mac = LiveKeyModifiers {
        cmd: true,
        macos: true,
        ..Default::default()
    };
    let cmd_shift = LiveKeyModifiers {
        cmd: true,
        shift: true,
        ..Default::default()
    };
    assert_eq!(
        route_live_key(LiveKey::ArrowLeft, cmd_mac, false),
        Some(LiveKeyAction::LineEdge { end: false })
    );
    assert_eq!(
        route_live_key(LiveKey::Enter, cmd_mac, false),
        Some(LiveKeyAction::LeaveFenced)
    );
    assert_eq!(
        route_live_key(LiveKey::Enter, cmd_mac, true),
        Some(LiveKeyAction::TableTool("row"))
    );
    assert_eq!(
        route_live_key(LiveKey::Backspace, cmd_shift, true),
        Some(LiveKeyAction::TableTool("delete-row"))
    );
    assert_eq!(
        route_live_key(LiveKey::Space, plain, false),
        Some(LiveKeyAction::SpaceRule)
    );
    assert_eq!(
        route_live_key(LiveKey::Char('`'), plain, false),
        Some(LiveKeyAction::FenceChar('`'))
    );
}

#[test]
fn enter_renumbers_ordered_list_in_single_transaction() {
    let text = "1. 第一项\n2. 第二项\n";
    let rope = Rope::from_str(text);
    let parsed = markdown::parse(text);
    let end_first = line_end(&rope, 0);
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(rope.char_to_byte(end_first));
    let plan = plan_enter(
        &rope,
        leaf.as_ref(),
        Selection::point(end_first),
        None,
        false,
        LineEnding::Lf,
    )
    .expect("有序列表回车应续出下一项");
    assert!(plan.explicit_transaction);
    let tx = plan.into_transaction(&rope, Selection::point(end_first), LineEnding::Lf);
    let mut buf = rope.clone();
    for c in &tx.changes {
        let end = c.start + c.removed.chars().count();
        buf.remove(c.start..end);
        buf.insert(c.start, &c.inserted);
    }
    assert_eq!(buf.to_string(), "1. 第一项\n2. \n3. 第二项\n");
}

#[test]
fn writing_commands_and_fenced_exit_produce_atomic_plans() {
    let rope = Rope::from_str("普通段落");
    let plan = plan_writing(
        &rope,
        Selection::point(2),
        WritingCommand::Paragraph(ParagraphKind::Heading(2)),
        false,
    )
    .expect("应能切换为二级标题");
    assert_eq!(apply_plan("普通段落", &plan), "## 普通段落");
    assert_eq!(plan.selection, Selection::point(5));

    let fenced_doc = "```rust\nlet x = 1;\n```";
    let f_rope = Rope::from_str(fenced_doc);
    let f_parsed = markdown::parse(fenced_doc);
    let fence = SourceBridge::new(&f_rope, &f_parsed, 1, Some(1))
        .fenced_at(10)
        .expect("应识别围栏");
    let leave = plan_leave_fenced(&f_rope, &fence, false).expect("已闭合围栏应支持 ⌘↩ 退出");
    assert_eq!(
        apply_plan(fenced_doc, &leave),
        "```rust\nlet x = 1;\n```\n\n"
    );

    let append = plan_append_paragraph(&f_rope, Some(false), false, false)
        .expect("文末非正文块按 ↓ 应追加段落");
    assert_eq!(
        apply_plan(fenced_doc, &append),
        "```rust\nlet x = 1;\n```\n\n"
    );

    let below = plan_open_paragraph_below_body(&rope, Selection::point(4))
        .expect("点击正文下方应插入双换行");
    assert_eq!(below, (4, "\n\n".to_owned()));

    let md = "| A | B |\n| --- | --- |\n| 1 | 2 |\n";
    let table_rope = Rope::from_str(md);
    let parsed = markdown::parse(md);
    let leaf = SourceBridge::new(&table_rope, &parsed, 1, Some(1))
        .leaf_at(2)
        .unwrap();
    let added = plan_table_tool(&table_rope, &leaf, 2, "row").expect("应能向表格下方插入一行");
    let updated = apply_plan(md, &added);
    assert_eq!(updated.lines().count(), 4);

    let inserted = plan_table_op(&table_rope, 0..md.len(), 0, 1, "insert-col:2")
        .expect("应支持按边界坐标插入列");
    assert_eq!(
        apply_plan(md, &inserted),
        "| A | B |  |\n| --- | --- |---|\n| 1 | 2 |  |\n"
    );

    let default_table = plan_writing(
        &Rope::from_str(""),
        Selection::point(0),
        WritingCommand::Table,
        false,
    )
    .expect("应生成默认 3x3 表格");
    assert_eq!(
        apply_plan("", &default_table),
        "|  |  |  |\n| --- | --- | --- |\n|  |  |  |\n|  |  |  |"
    );

    let cleared = plan_clear_cells(&table_rope, 0..md.len(), 0..=1, 1..=1)
        .expect("应清空指定列的选中单元格并保留表格结构");
    assert_eq!(
        apply_plan(md, &cleared),
        "| A |  |\n| --- | --- |\n| 1 |  |\n"
    );
}

#[test]
fn backspace_on_blank_line_between_paragraphs_never_fuses_blocks() {
    // 两段之间有 1 个额外空行（共 2 个空行）：在空行上按退格应删掉多余空行并把光标退到上一段末尾。
    let text = "适用读者\n\n\n**摘要**\n";
    let rope = Rope::from_str(text);
    let parsed = markdown::parse(text);
    let blank2 = rope.line_to_char(2);
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(rope.char_to_byte(blank2));
    let action = plan_backspace(&rope, Some(&parsed), leaf.as_ref(), blank2, 1, Some(1))
        .expect("空行退格应由内核接管");
    assert_eq!(
        action,
        BackspaceAction::Replace {
            range: rope.line_to_char(1)..rope.line_to_char(2),
            insert: String::new(),
            caret: Some(line_end(&rope, 0)),
        }
    );

    // 两段之间仅剩 1 个分隔空行时：退格只把光标退回上一段末尾，不能把两段粘成一行。
    let sep_text = "适用读者\n\n**摘要**\n";
    let sep_rope = Rope::from_str(sep_text);
    let sep_parsed = markdown::parse(sep_text);
    let sep_line = sep_rope.line_to_char(1);
    let sep_leaf = SourceBridge::new(&sep_rope, &sep_parsed, 1, Some(1))
        .leaf_at(sep_rope.char_to_byte(sep_line));
    assert_eq!(
        plan_backspace(
            &sep_rope,
            Some(&sep_parsed),
            sep_leaf.as_ref(),
            sep_line,
            1,
            Some(1),
        ),
        Some(BackspaceAction::MoveCaret(line_end(&sep_rope, 0)))
    );
}

#[test]
fn list_backspace_and_tab_shift_preserve_clean_markers_and_numbering() {
    // 空的嵌套列表项退格：先退缩进一层，不残留多余空格。
    let nested = "- 甲\n  - ";
    let rope = Rope::from_str(nested);
    let caret = rope.len_chars();
    let parsed = markdown::parse(nested);
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(nested.len());
    let action = plan_backspace(&rope, Some(&parsed), leaf.as_ref(), caret, 1, Some(1)).unwrap();
    assert_eq!(
        action,
        BackspaceAction::Replace {
            range: rope.line_to_char(1)..rope.line_to_char(1) + 2,
            insert: String::new(),
            caret: Some(rope.line_to_char(1) + 2),
        }
    );

    // 空的顶层有序列表项退格：彻底移除记号（空字符串），并重编后续序号。
    let ordered = "1. 甲\n2. \n3. 丙\n";
    let o_rope = Rope::from_str(ordered);
    let o_parsed = markdown::parse(ordered);
    let o_caret = o_rope.line_to_char(1) + 3;
    let o_leaf =
        SourceBridge::new(&o_rope, &o_parsed, 1, Some(1)).leaf_at(o_rope.char_to_byte(o_caret));
    let BackspaceAction::Replace {
        range,
        insert,
        caret: next_caret,
    } = plan_backspace(
        &o_rope,
        Some(&o_parsed),
        o_leaf.as_ref(),
        o_caret,
        1,
        Some(1),
    )
    .unwrap()
    else {
        panic!("expected Replace");
    };
    let mut after_bs = ordered.to_owned();
    let b0 = o_rope.char_to_byte(range.start);
    let b1 = o_rope.char_to_byte(range.end);
    after_bs.replace_range(b0..b1, &insert);
    assert_eq!(after_bs, "1. 甲\n\n2. 丙\n");
    assert_eq!(next_caret, Some(o_rope.line_to_char(1)));

    // 有序列表 Tab 缩进为子项后，后续同层序号自动减 1。
    let shift_src = "1. 甲\n2. 乙\n3. 丙\n";
    let s_rope = Rope::from_str(shift_src);
    let s_parsed = markdown::parse(shift_src);
    let s_pos = s_rope.line_to_char(1) + 3;
    let s_leaf =
        SourceBridge::new(&s_rope, &s_parsed, 1, Some(1)).leaf_at(s_rope.char_to_byte(s_pos));
    let plan = plan_list_shift(&s_rope, Selection::point(s_pos), s_leaf.as_ref(), false)
        .flatten()
        .expect("Tab 应能将 2. 缩进为子项");
    assert_eq!(apply_plan(shift_src, &plan), "1. 甲\n   1. 乙\n2. 丙\n");
}

#[test]
fn select_all_two_stage_handles_paragraph_cell_fenced_and_frontmatter() {
    let doc = "---\ntitle: demo\n---\n\nFirst block\n\n| Col1 | Col2 |\n| --- | --- |\n| cell text | other |\n\n```rust\nlet a = 1;\nlet b = 2;\n```\n";
    let rope = Rope::from_str(doc);
    let parsed = markdown::parse(doc);
    let bridge = SourceBridge::new(&rope, &parsed, 1, Some(1));
    let body_start = rope.byte_to_char(doc.find("First").unwrap());

    // 1. 段落中首次全选只选中当前段落，再次全选扩展到正文全部
    let p_at = doc.find("block").unwrap();
    let p_leaf = bridge.leaf_at(p_at).unwrap();
    let p_char = rope.byte_to_char(p_at);
    let s1 = plan_select_all(&rope, Some(&p_leaf), Selection::point(p_char), body_start);
    assert_eq!(rope.slice(s1.range()).to_string(), "First block");
    let s2 = plan_select_all(&rope, Some(&p_leaf), s1, body_start);
    assert_eq!(s2.range(), body_start..rope.len_chars());

    // 2. 表格单元格中首次全选仅选中格内文字，再次全选扩展到正文全部
    let c_at = doc.find("cell text").unwrap() + 2;
    let c_leaf = bridge.leaf_at(c_at).unwrap();
    let c_char = rope.byte_to_char(c_at);
    let c1 = plan_select_all(&rope, Some(&c_leaf), Selection::point(c_char), body_start);
    assert_eq!(rope.slice(c1.range()).to_string(), "cell text");
    let c2 = plan_select_all(&rope, Some(&c_leaf), c1, body_start);
    assert_eq!(c2.range(), body_start..rope.len_chars());

    // 3. 围栏代码块中首次全选只选中代码正文，再次全选扩展到正文全部
    let f_at = doc.find("let a").unwrap();
    let f_leaf = bridge.leaf_at(f_at).unwrap();
    let f_char = rope.byte_to_char(f_at);
    let f1 = plan_select_all(&rope, Some(&f_leaf), Selection::point(f_char), body_start);
    assert_eq!(rope.slice(f1.range()).to_string(), "let a = 1;\nlet b = 2;");
    let f2 = plan_select_all(&rope, Some(&f_leaf), f1, body_start);
    assert_eq!(f2.range(), body_start..rope.len_chars());
}

#[test]
fn backspace_after_typing_and_deleting_empty_paragraph_removes_both_newlines() {
    for (name, doc, line_idx, expected) in [
        ("eof-no-trailing", "第一段\n\n", 2, "第一段"),
        ("eof-with-trailing", "第一段\n\n\n", 2, "第一段\n"),
        ("eof-extra-blanks", "第一段\n\n\n\n", 2, "第一段\n\n"),
        (
            "between-extra-blanks",
            "第一段\n\n\n\n\n第二段\n",
            2,
            "第一段\n\n\n第二段\n",
        ),
    ] {
        let rope = Rope::from_str(doc);
        let parsed = markdown::parse(doc);
        let caret = rope.line_to_char(line_idx);
        let leaf = SourceBridge::new(&rope, &parsed, 9, Some(9)).leaf_at(rope.char_to_byte(caret));
        let BackspaceAction::Replace {
            range,
            insert,
            caret: next,
        } = plan_backspace(&rope, Some(&parsed), leaf.as_ref(), caret, 9, Some(9))
            .unwrap_or_else(|| panic!("expected Replace for {name}"))
        else {
            panic!("expected Replace action for {name}");
        };
        let mut actual = doc.to_owned();
        let b0 = rope.char_to_byte(range.start);
        let b1 = rope.char_to_byte(range.end);
        actual.replace_range(b0..b1, &insert);
        assert_eq!(actual, expected, "{name}");
        assert_eq!(next, Some(rope.byte_to_char("第一段".len())), "{name}");
    }
}

#[test]
fn backspace_and_delete_remove_visible_blank_lines_inside_lists() {
    let apply_bs = |doc: &str, line_idx: usize, parsed: Option<&Markdown>, checked: Option<u64>| {
        let rope = Rope::from_str(doc);
        let caret = rope.line_to_char(line_idx);
        let leaf = parsed.and_then(|md| {
            SourceBridge::new(&rope, md, 1, checked).leaf_at(rope.char_to_byte(caret))
        });
        let BackspaceAction::Replace {
            range,
            insert,
            caret: next,
        } = plan_backspace(&rope, parsed, leaf.as_ref(), caret, 1, checked)
            .expect("expected Replace on intra-list blank line")
        else {
            panic!("expected Replace");
        };
        let mut out = doc.to_owned();
        let b0 = rope.char_to_byte(range.start);
        let b1 = rope.char_to_byte(range.end);
        out.replace_range(b0..b1, &insert);
        (out, next)
    };

    for (name, doc, line_idx, expected, expected_caret_line) in [
        (
            "unordered-single-lf",
            "- 第一项\n\n- 第二项\n",
            1,
            "- 第一项\n- 第二项\n",
            0,
        ),
        (
            "unordered-single-crlf",
            "- 第一项\r\n\r\n- 第二项\r\n",
            1,
            "- 第一项\r\n- 第二项\r\n",
            0,
        ),
        (
            "ordered-single",
            "1. 第一项\n\n2. 第二项\n",
            1,
            "1. 第一项\n2. 第二项\n",
            0,
        ),
        (
            "nested-single",
            "- 父项\n  - 子项1\n\n  - 子项2\n",
            2,
            "- 父项\n  - 子项1\n  - 子项2\n",
            1,
        ),
        (
            "sublist-before-sibling",
            "- 父项\n  - 子项\n\n- 下一项\n",
            2,
            "- 父项\n  - 子项\n- 下一项\n",
            1,
        ),
    ] {
        let parsed = markdown::parse(doc);
        let (actual, next) = apply_bs(doc, line_idx, Some(&parsed), Some(1));
        assert_eq!(actual, expected, "{name}");
        let expected_caret = line_end(&Rope::from_str(doc), expected_caret_line);
        assert_eq!(next, Some(expected_caret), "{name}");
    }

    // Two blank lines between list items: backspace on the 2nd removes 1 and stays on the 1st;
    // pressing backspace again removes the remaining visible blank line.
    let two_blanks = "- 第一项\n\n\n- 第二项\n";
    let parsed_two = markdown::parse(two_blanks);
    let (after_first, next_first) = apply_bs(two_blanks, 2, Some(&parsed_two), Some(1));
    assert_eq!(after_first, "- 第一项\n\n- 第二项\n");
    assert_eq!(next_first, Some(line_end(&Rope::from_str(two_blanks), 1)));

    let parsed_one = markdown::parse(&after_first);
    let (after_second, next_second) = apply_bs(&after_first, 1, Some(&parsed_one), Some(1));
    assert_eq!(after_second, "- 第一项\n- 第二项\n");
    assert_eq!(
        next_second,
        Some(line_end(&Rope::from_str(&after_first), 0))
    );

    // Fallback when parsed snapshot is absent or stale still deletes intra-list blank lines.
    let stale_doc = "- 第一项\n\n- 第二项\n";
    let (stale_actual, _) = apply_bs(stale_doc, 1, None, None);
    assert_eq!(stale_actual, "- 第一项\n- 第二项\n");

    // A collapsed blank separator between a paragraph and a list stays protected (MoveCaret).
    let para_then_list = "普通段落\n\n- 第一项\n";
    let para_rope = Rope::from_str(para_then_list);
    let para_parsed = markdown::parse(para_then_list);
    let para_blank = para_rope.line_to_char(1);
    let para_leaf = SourceBridge::new(&para_rope, &para_parsed, 1, Some(1))
        .leaf_at(para_rope.char_to_byte(para_blank));
    assert_eq!(
        plan_backspace(
            &para_rope,
            Some(&para_parsed),
            para_leaf.as_ref(),
            para_blank,
            1,
            Some(1),
        ),
        Some(BackspaceAction::MoveCaret(line_end(&para_rope, 0)))
    );

    // Forward Delete at the end of a list item removes only the visible blank line below it.
    let del_doc = "- 第一项\n\n- 第二项\n";
    let del_rope = Rope::from_str(del_doc);
    let del_parsed = markdown::parse(del_doc);
    let head = line_end(&del_rope, 0);
    let del_leaf =
        SourceBridge::new(&del_rope, &del_parsed, 1, Some(1)).leaf_at(del_rope.char_to_byte(head));
    let DeleteAction::Delete(range) = plan_delete(
        &del_rope,
        Some(&del_parsed),
        del_leaf.as_ref(),
        head,
        1,
        Some(1),
    )
    .expect("expected forward Delete to remove intra-list blank line") else {
        panic!("expected Delete");
    };
    let mut after_del = del_doc.to_owned();
    after_del.replace_range(
        del_rope.char_to_byte(range.start)..del_rope.char_to_byte(range.end),
        "",
    );
    assert_eq!(after_del, "- 第一项\n- 第二项\n");
}
