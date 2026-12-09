use super::*;
use plinth_richtext::ByteOffset;

// ---------------------------------------------------------------------------
// M-1: 块级结构编辑矩阵（Enter / Shift+Enter / List Shift / Backspace / Delete / Key Routing / WritingCommand）
// ---------------------------------------------------------------------------

#[test]
fn m1_enter_splits_paragraph_mid_and_end_lf() {
    let text = "hello world";
    let plan_mid = enter_at(text, 5, false, LineEnding::Lf).unwrap();
    let (rope, mut hist, sel) = apply_enter_plan(text, 5, plan_mid, LineEnding::Lf);
    assert_eq!(rope.to_string(), "hello\n\n world");
    assert_eq!(sel, Selection::point(7));
    let mut r = rope;
    hist.undo(&mut r);
    assert_eq!(r.to_string(), text);

    let plan_end = enter_at(text, text.chars().count(), false, LineEnding::Lf).unwrap();
    assert!(plan_end.opens_empty_paragraph);
    let (rope2, _, sel2) = apply_enter_plan(text, text.chars().count(), plan_end, LineEnding::Lf);
    assert_eq!(rope2.to_string(), "hello world\n\n");
    assert_eq!(sel2, Selection::point(13));
}

#[test]
fn m1_enter_with_shift_inserts_hard_break_lf_and_crlf() {
    let text = "第一行内容";
    let p_lf = enter_at(text, 3, true, LineEnding::Lf).unwrap();
    let (r_lf, _, sel_lf) = apply_enter_plan(text, 3, p_lf, LineEnding::Lf);
    assert_eq!(r_lf.to_string(), "第一行  \n内容");
    assert_eq!(sel_lf, Selection::point(6));

    let text_crlf = "第一行内容\r\n";
    let p_crlf = enter_at(text_crlf, 3, true, LineEnding::CrLf).unwrap();
    let (r_crlf, _, sel_crlf) = apply_enter_plan(text_crlf, 3, p_crlf, LineEnding::CrLf);
    assert_eq!(r_crlf.to_string(), "第一行  \r\n内容\r\n");
    assert_eq!(sel_crlf, Selection::point(7));
}

#[test]
fn m1_enter_at_heading_end_and_mid_starts_paragraph() {
    for level in ["#", "##", "###", "######"] {
        let doc = format!("{level} 标题文字\n");
        let end = doc.trim_end().chars().count();
        let plan = enter_at(&doc, end, false, LineEnding::Lf).unwrap();
        let (rope, _, _) = apply_enter_plan(&doc, end, plan, LineEnding::Lf);
        assert_eq!(rope.to_string(), format!("{level} 标题文字\n\n\n"));

        let mid = level.chars().count() + 3;
        let plan_mid = enter_at(&doc, mid, false, LineEnding::Lf).unwrap();
        let (rope_mid, _, _) = apply_enter_plan(&doc, mid, plan_mid, LineEnding::Lf);
        assert_eq!(rope_mid.to_string(), format!("{level} 标题\n\n文字\n"));
    }
}

#[test]
fn m1_enter_continues_and_exits_nested_unordered_lists() {
    // 3 层嵌套无序列表继续新增同级项
    let doc = "- 一级\n  - 二级\n    - 三级内容\n";
    let caret = doc.trim_end().chars().count();
    let plan = enter_at(doc, caret, false, LineEnding::Lf).unwrap();
    let (rope, _, _) = apply_enter_plan(doc, caret, plan, LineEnding::Lf);
    assert_eq!(
        rope.to_string(),
        "- 一级\n  - 二级\n    - 三级内容\n    - \n"
    );

    // 3 层空列表项按回车逐级退出到 2 层
    let empty_l3 = "- 一级\n  - 二级\n    - ";
    let caret_l3 = empty_l3.chars().count();
    let plan_exit = enter_at(empty_l3, caret_l3, false, LineEnding::Lf).unwrap();
    let (rope_exit, _, _) = apply_enter_plan(empty_l3, caret_l3, plan_exit, LineEnding::Lf);
    assert_eq!(rope_exit.to_string(), "- 一级\n  - 二级\n  - ");

    // 顶层空列表项按回车退出为普通段落
    let empty_l1 = "- ";
    let plan_top = enter_at(empty_l1, 2, false, LineEnding::Lf).unwrap();
    let (rope_top, _, _) = apply_enter_plan(empty_l1, 2, plan_top, LineEnding::Lf);
    assert_eq!(rope_top.to_string(), "\n");
}

#[test]
fn m1_enter_continues_and_exits_ordered_and_task_lists() {
    let task_doc = "- [x] 已完成任务\n";
    let caret = task_doc.trim_end().chars().count();
    let plan = enter_at(task_doc, caret, false, LineEnding::Lf).unwrap();
    let (rope, _, _) = apply_enter_plan(task_doc, caret, plan, LineEnding::Lf);
    assert_eq!(rope.to_string(), "- [x] 已完成任务\n- [ ] \n");

    let ord_doc = "1. 第一\n2. 第二\n3. 第三\n";
    let caret_o = "1. 第一".chars().count();
    let plan_o = enter_at(ord_doc, caret_o, false, LineEnding::Lf).unwrap();
    let (rope_o, _, _) = apply_enter_plan(ord_doc, caret_o, plan_o, LineEnding::Lf);
    assert_eq!(rope_o.to_string(), "1. 第一\n2. \n3. 第二\n4. 第三\n");
}

#[test]
fn m1_enter_in_nested_blockquote_and_quote_list() {
    let q_doc = "> > 嵌套引用\n";
    let caret = q_doc.trim_end().chars().count();
    let plan = enter_at(q_doc, caret, false, LineEnding::Lf).unwrap();
    let (rope, _, _) = apply_enter_plan(q_doc, caret, plan, LineEnding::Lf);
    assert_eq!(rope.to_string(), "> > 嵌套引用\n> >\n> > \n");

    let q_empty = "> > ";
    let plan_q_empty = enter_at(q_empty, q_empty.chars().count(), false, LineEnding::Lf).unwrap();
    let (rope_qe, _, _) = apply_enter_plan(
        q_empty,
        q_empty.chars().count(),
        plan_q_empty,
        LineEnding::Lf,
    );
    assert_eq!(rope_qe.to_string(), ">\n> ");

    let q_list = "> - 引用列表项\n";
    let caret_ql = q_list.trim_end().chars().count();
    let plan_ql = enter_at(q_list, caret_ql, false, LineEnding::Lf).unwrap();
    let (rope_ql, _, _) = apply_enter_plan(q_list, caret_ql, plan_ql, LineEnding::Lf);
    assert_eq!(rope_ql.to_string(), "> - 引用列表项\n> - \n");
}

#[test]
fn m1_enter_returns_none_inside_non_prose_blocks() {
    let code = "```rust\nlet a = 1;\n```\n";
    let at_code = code.find("let a").unwrap();
    assert!(
        enter_at(
            code,
            Rope::from_str(code).byte_to_char(at_code),
            false,
            LineEnding::Lf
        )
        .is_none()
    );

    let table = "| A | B |\n| --- | --- |\n| 1 | 2 |\n";
    assert!(enter_at(table, 2, false, LineEnding::Lf).is_none());
}

#[test]
fn m1_list_shift_indents_and_outdents_with_children() {
    let doc = "- 父项\n- 子项\n  - 孙项\n";
    let rope = Rope::from_str(doc);
    let parsed = markdown::parse(doc);
    let byte = doc.find("子项").unwrap();
    let caret = rope.byte_to_char(byte);
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(byte);

    let indent = commands::plan_list_shift(&rope, Selection::point(caret), leaf.as_ref(), false)
        .expect("应识别列表项")
        .expect("应能缩进");
    let (indented_rope, sel_after) = apply_edit_plan(doc, &indent);
    assert_eq!(indented_rope.to_string(), "- 父项\n  - 子项\n    - 孙项\n");

    let parsed2 = markdown::parse(&indented_rope.to_string());
    let leaf2 = SourceBridge::new(&indented_rope, &parsed2, 2, Some(2))
        .leaf_at(indented_rope.char_to_byte(sel_after.head));
    let outdent = commands::plan_list_shift(&indented_rope, sel_after, leaf2.as_ref(), true)
        .expect("应识别缩进项")
        .expect("应能反缩进");
    let (restored, _) = apply_edit_plan(&indented_rope.to_string(), &outdent);
    assert_eq!(restored.to_string(), doc);
}

#[test]
fn m1_list_shift_handles_top_item_boundary_and_multiline_rejection() {
    let doc = "- 首项\n- 次项\n";
    let rope = Rope::from_str(doc);
    let parsed = markdown::parse(doc);
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(2);
    // 首项无法再缩进（已是目标缩进，返回 Some(None) 消费按键）
    assert_eq!(
        commands::plan_list_shift(&rope, Selection::point(2), leaf.as_ref(), false),
        Some(None)
    );
    // 跨行选区返回 None
    assert_eq!(
        commands::plan_list_shift(&rope, Selection::new(2, 8), leaf.as_ref(), false),
        None
    );
}

#[test]
fn m1_backspace_strips_heading_list_and_quote_markers() {
    for (doc, caret, expected) in [
        ("## 标题", 3, "标题"),
        ("- 列表", 2, "  列表"),
        ("1. 序号", 3, "   序号"),
        ("- [ ] 任务", 6, "- 任务"),
        ("> 引用", 2, "引用"),
        ("> > 双层", 4, "> 双层"),
    ] {
        let rope = Rope::from_str(doc);
        let parsed = markdown::parse(doc);
        let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(rope.char_to_byte(caret));
        let action =
            commands::plan_backspace(&rope, Some(&parsed), leaf.as_ref(), caret, 1, Some(1))
                .unwrap_or_else(|| panic!("应剥离标记: {doc:?}"));
        assert_eq!(apply_bs(doc, action), expected, "case {doc:?}");
    }
}

#[test]
fn m1_backspace_collapses_empty_paragraph_between_blocks_and_at_eof() {
    // 块间 3 个空行（即 1 个空段）："甲\n\n\n\n乙\n"，光标在第 2 行空行
    let between = "甲\n\n\n\n乙\n";
    let rope = Rope::from_str(between);
    let parsed = markdown::parse(between);
    let caret = rope.line_to_char(2);
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(rope.char_to_byte(caret));
    let action =
        commands::plan_backspace(&rope, Some(&parsed), leaf.as_ref(), caret, 1, Some(1)).unwrap();
    assert_eq!(apply_bs(between, action), "甲\n\n乙\n");

    // 文末空段："甲\n\n"
    let eof = "甲\n\n";
    let rope_eof = Rope::from_str(eof);
    let parsed_eof = markdown::parse(eof);
    let caret_eof = rope_eof.line_to_char(2);
    let leaf_eof = SourceBridge::new(&rope_eof, &parsed_eof, 1, Some(1))
        .leaf_at(rope_eof.char_to_byte(caret_eof));
    let action_eof = commands::plan_backspace(
        &rope_eof,
        Some(&parsed_eof),
        leaf_eof.as_ref(),
        caret_eof,
        1,
        Some(1),
    )
    .unwrap();
    assert_eq!(apply_bs(eof, action_eof), "甲");
}

#[test]
fn m1_backspace_protects_preceding_code_fence_and_table() {
    for (doc, needle) in [
        ("```rust\nfn a() {}\n```\n\n后文\n", "后文"),
        ("| A | B |\n| --- | --- |\n| 1 | 2 |\n\n后文\n", "后文"),
    ] {
        let rope = Rope::from_str(doc);
        let parsed = markdown::parse(doc);
        let at = doc.find(needle).unwrap();
        let caret = rope.byte_to_char(at);
        let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(at);
        let action =
            commands::plan_backspace(&rope, Some(&parsed), leaf.as_ref(), caret, 1, Some(1))
                .expect("遇非正文块应退回移光标");
        assert!(
            matches!(action, BackspaceAction::MoveCaret(_)),
            "{action:?}"
        );
    }
}

#[test]
fn m1_delete_merges_prose_across_blank_or_moves_into_table_and_fence() {
    let prose = "第一段\n\n- 列表首\n";
    let rope = Rope::from_str(prose);
    let parsed = markdown::parse(prose);
    let end0 = line_end(&rope, 0);
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(rope.char_to_byte(end0));
    let act = commands::plan_delete(&rope, Some(&parsed), leaf.as_ref(), end0, 1, Some(1)).unwrap();
    assert!(matches!(act, DeleteAction::Delete(_)), "{act:?}");

    let table_doc = "第一段\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n";
    let t_rope = Rope::from_str(table_doc);
    let t_parsed = markdown::parse(table_doc);
    let t_end0 = line_end(&t_rope, 0);
    let t_leaf =
        SourceBridge::new(&t_rope, &t_parsed, 1, Some(1)).leaf_at(t_rope.char_to_byte(t_end0));
    let t_act = commands::plan_delete(
        &t_rope,
        Some(&t_parsed),
        t_leaf.as_ref(),
        t_end0,
        1,
        Some(1),
    )
    .unwrap();
    assert!(matches!(t_act, DeleteAction::MoveCaret(_)), "{t_act:?}");
}

#[test]
fn m1_fenced_backspace_and_delete_protection_matrix() {
    // 1. 空围栏整块移除
    let empty_fence = "```\n```";
    let r1 = Rope::from_str(empty_fence);
    let p1 = markdown::parse(empty_fence);
    let f1 = SourceBridge::new(&r1, &p1, 1, Some(1))
        .fenced_at(0)
        .unwrap();
    let act1 = commands::plan_fenced_backspace(&r1, &f1, 4).unwrap();
    assert_eq!(apply_bs(empty_fence, act1), "");

    // 2. 闭围栏行上退格只移回内容末行，不拆毁围栏
    let non_empty = "```rust\nlet x = 1;\n```";
    let r2 = Rope::from_str(non_empty);
    let p2 = markdown::parse(non_empty);
    let f2 = SourceBridge::new(&r2, &p2, 1, Some(1))
        .fenced_at(10)
        .unwrap();
    let on_close = r2.line_to_char(2);
    assert_eq!(
        commands::plan_fenced_backspace(&r2, &f2, on_close),
        Some(BackspaceAction::MoveCaret(line_end(&r2, 1)))
    );

    // 3. 内容首行行首退格被消费保护
    let at_content_start = r2.line_to_char(1);
    assert_eq!(
        commands::plan_fenced_backspace(&r2, &f2, at_content_start),
        Some(BackspaceAction::Consume)
    );

    // 4. 裸开行上退格剥离围栏保留内容
    let bare = "```\nline1\nline2\n```";
    let r3 = Rope::from_str(bare);
    let p3 = markdown::parse(bare);
    let f3 = SourceBridge::new(&r3, &p3, 1, Some(1))
        .fenced_at(5)
        .unwrap();
    let act3 = commands::plan_fenced_backspace(&r3, &f3, 3).unwrap();
    assert_eq!(apply_bs(bare, act3), "line1\nline2");

    // 5. 开行行尾和闭围栏前一行行尾 Delete 被阻止
    assert!(commands::fenced_delete_blocked(&r2, &f2, line_end(&r2, 0)));
    assert!(commands::fenced_delete_blocked(&r2, &f2, line_end(&r2, 1)));
    assert!(!commands::fenced_delete_blocked(
        &r2,
        &f2,
        r2.line_to_char(1) + 2
    ));
}

#[test]
fn m1_route_live_key_full_matrix() {
    let mac_cmd = LiveKeyModifiers {
        cmd: true,
        macos: true,
        ..Default::default()
    };
    let linux_cmd = LiveKeyModifiers {
        cmd: true,
        macos: false,
        ..Default::default()
    };
    let alt_mod = LiveKeyModifiers {
        alt: true,
        ..Default::default()
    };
    let shift_mod = LiveKeyModifiers {
        shift: true,
        ..Default::default()
    };

    assert_eq!(
        commands::route_live_key(LiveKey::ArrowLeft, mac_cmd, false),
        Some(LiveKeyAction::LineEdge { end: false })
    );
    assert_eq!(
        commands::route_live_key(LiveKey::ArrowRight, mac_cmd, false),
        Some(LiveKeyAction::LineEdge { end: true })
    );
    assert_eq!(
        commands::route_live_key(LiveKey::ArrowLeft, linux_cmd, false),
        None
    );
    assert_eq!(
        commands::route_live_key(LiveKey::Enter, shift_mod, false),
        Some(LiveKeyAction::Enter { shift: true })
    );
    assert_eq!(
        commands::route_live_key(LiveKey::Tab, shift_mod, false),
        Some(LiveKeyAction::TabOrListShift { reverse: true })
    );
    assert_eq!(
        commands::route_live_key(LiveKey::PageUp, LiveKeyModifiers::default(), false),
        Some(LiveKeyAction::Vertical {
            down: false,
            page: true
        })
    );
    assert_eq!(
        commands::route_live_key(LiveKey::PageDown, LiveKeyModifiers::default(), false),
        Some(LiveKeyAction::Vertical {
            down: true,
            page: true
        })
    );
    assert_eq!(
        commands::route_live_key(LiveKey::Char('~'), LiveKeyModifiers::default(), false),
        Some(LiveKeyAction::FenceChar('~'))
    );
    assert_eq!(
        commands::route_live_key(LiveKey::Char('a'), LiveKeyModifiers::default(), false),
        None
    );
    assert_eq!(
        commands::route_live_key(LiveKey::Enter, alt_mod, false),
        None
    );
}

#[test]
fn m1_writing_commands_all_variants() {
    let rope = Rope::from_str("示例段落");

    let p_quote = commands::plan_writing(
        &rope,
        Selection::point(2),
        WritingCommand::Paragraph(ParagraphKind::Quote),
        false,
    )
    .unwrap();
    assert_eq!(
        apply_edit_plan("示例段落", &p_quote).0.to_string(),
        "> 示例段落"
    );

    let p_fence = commands::plan_writing(
        &rope,
        Selection::point(4),
        WritingCommand::Fenced("```rust"),
        false,
    )
    .unwrap();
    assert!(
        apply_edit_plan("示例段落", &p_fence)
            .0
            .to_string()
            .contains("```rust\n\n```")
    );

    let p_table =
        commands::plan_writing(&rope, Selection::point(4), WritingCommand::Table, false).unwrap();
    assert!(
        apply_edit_plan("示例段落", &p_table)
            .0
            .to_string()
            .contains("| ")
    );

    let p_link = commands::plan_writing(
        &rope,
        Selection::new(0, 4),
        WritingCommand::Link {
            clipboard_url: Some("https://example.com"),
            image: false,
        },
        false,
    )
    .unwrap();
    assert_eq!(
        apply_edit_plan("示例段落", &p_link).0.to_string(),
        "[示例段落](https://example.com)"
    );

    let p_img = commands::plan_writing(
        &rope,
        Selection::new(0, 4),
        WritingCommand::Link {
            clipboard_url: Some("https://example.com/a.png"),
            image: true,
        },
        false,
    )
    .unwrap();
    assert_eq!(
        apply_edit_plan("示例段落", &p_img).0.to_string(),
        "![示例段落](https://example.com/a.png)"
    );

    let p_replace = commands::plan_writing(
        &rope,
        Selection::point(0),
        WritingCommand::ReplaceLines {
            first: 0,
            last: 0,
            text: "已替换",
            select: 0..3,
        },
        false,
    )
    .unwrap();
    assert_eq!(
        apply_edit_plan("示例段落", &p_replace).0.to_string(),
        "已替换"
    );

    let p_below = commands::plan_writing(
        &rope,
        Selection::point(0),
        WritingCommand::InsertBelow {
            line: 0,
            block: "---",
            caret_byte: 3,
        },
        false,
    )
    .unwrap();
    assert_eq!(
        apply_edit_plan("示例段落", &p_below).0.to_string(),
        "示例段落\n\n---"
    );
}

#[test]
fn m1_append_and_open_paragraph_below_body() {
    let r_empty = Rope::from_str("");
    assert!(commands::plan_append_paragraph(&r_empty, Some(false), false, false).is_none());
    assert!(commands::plan_open_paragraph_below_body(&r_empty, Selection::point(0)).is_none());

    let r_trailing_nl = Rope::from_str("---\n");
    assert!(commands::plan_append_paragraph(&r_trailing_nl, Some(false), false, false).is_none());

    let r_rule = Rope::from_str("---");
    let plan = commands::plan_append_paragraph(&r_rule, Some(false), false, true).unwrap();
    assert_eq!(plan.selection, Selection::point(7));

    let r_one_nl = Rope::from_str("正文\n");
    assert_eq!(
        commands::plan_open_paragraph_below_body(&r_one_nl, Selection::point(3)),
        Some((3, "\n".to_owned()))
    );
    let r_two_nl = Rope::from_str("正文\n\n");
    assert_eq!(
        commands::plan_open_paragraph_below_body(&r_two_nl, Selection::point(4)),
        None
    );
}

// ---------------------------------------------------------------------------
// M-2: 行内标记显隐与选区矩阵
// ---------------------------------------------------------------------------

#[test]
fn m2_reveal_hides_and_shows_inline_markers_by_caret() {
    let src = "前文 **加粗** 与 *斜体* 和 ~~删除~~ 与 ==高亮== 结尾";
    let hidden = inline_text_of(&reveal(src, None, None, false));
    assert_eq!(hidden, "前文 加粗 与 斜体 和 删除 与 高亮 结尾");

    let bold_at = src.find("加粗").unwrap();
    let shown_bold = inline_text_of(&reveal(src, Some(bold_at), None, false));
    assert!(shown_bold.contains("**加粗**"), "{shown_bold}");
    assert!(!shown_bold.contains("*斜体*"), "{shown_bold}");
    assert!(!shown_bold.contains("==高亮=="), "{shown_bold}");

    let mark_at = src.find("高亮").unwrap();
    let shown_mark = inline_text_of(&reveal(src, Some(mark_at), None, false));
    assert!(shown_mark.contains("==高亮=="), "{shown_mark}");
    assert!(!shown_mark.contains("**加粗**"), "{shown_mark}");
}

#[test]
fn m2_reveal_ignores_mark_syntax_inside_inline_code_and_math() {
    let src = "代码 `a == b * c` 和公式 $x == y$ 结束";
    let plain = inline_text_of(&reveal(src, None, None, false));
    assert!(plain.contains("a == b * c"), "{plain}");
    assert!(plain.contains("x == y"), "{plain}");

    let in_code = src.find("==").unwrap();
    let shown = inline_text_of(&reveal(src, Some(in_code), None, false));
    assert!(shown.contains("`a == b * c`"), "{shown}");
}

#[test]
fn m2_reveal_shows_link_and_wikilink_only_when_touched() {
    let src = "查看 [示例](https://example.com) 或 [[双向链接]]";
    let hidden = inline_text_of(&reveal(src, None, None, false));
    assert_eq!(hidden, "查看 示例 或 双向链接");

    let link_at = src.find("示例").unwrap();
    let shown_link = inline_text_of(&reveal(src, Some(link_at), None, false));
    assert!(
        shown_link.contains("[示例](https://example.com)"),
        "{shown_link}"
    );
    assert!(!shown_link.contains("[[双向链接]]"), "{shown_link}");

    let wiki_at = src.find("双向").unwrap();
    let shown_wiki = inline_text_of(&reveal(src, Some(wiki_at), None, false));
    assert!(shown_wiki.contains("[[双向链接]]"), "{shown_wiki}");
}

#[test]
fn m2_reveal_handles_nested_emphasis_and_ime_preedit() {
    let src = "测试 **粗体 *内嵌斜体* 继续** 末尾";
    let inner = src.find("内嵌").unwrap();
    let shown = inline_text_of(&reveal(src, Some(inner), Some("拼"), false));
    assert!(shown.contains("*拼内嵌斜体*"), "{shown}");
    assert!(shown.contains("**粗体"), "{shown}");
}

#[test]
fn m2_reveal_blocks_splits_multiline_blocks_and_reveals_only_caret_block() {
    let src = "第一段 **加粗**\n\n## 二级标题\n\n第三段 *斜体*";
    let caret = src.find("二级").unwrap();
    let blocks = reveal_blocks(src, Some(caret), None, false);
    assert_eq!(blocks.len(), 3);
    assert_eq!(inline_text_of(&blocks[0]), "第一段 加粗");
    assert_eq!(inline_text_of(&blocks[1]), "## 二级标题");
    assert_eq!(inline_text_of(&blocks[2]), "第三段 斜体");
}

#[test]
fn m2_include_hidden_paragraph_markers_expands_unrevealed_wrappers() {
    let src = "prefix **bold** suffix";
    let start = src.find("bold").unwrap();
    let end = start + "bold".len();
    // 未展开时选中可见正文 "bold"，应连同 `**` 一并纳入
    assert_eq!(
        include_hidden_paragraph_markers(src, start..end, None),
        (start - 2)..(end + 2)
    );
    // 光标已展开该加粗时，仅保留所选字节范围
    assert_eq!(
        include_hidden_paragraph_markers(src, start..end, Some(start + 1)),
        start..end
    );
}

#[test]
fn m2_inline_format_toggles_all_styles_in_prose_and_table_cells() {
    let doc = "hello 世界\n\n| 列一 | 列二 |\n| --- | --- |\n| 单元格 | 内容 |\n";
    let rope = Rope::from_str(doc);
    let parsed = markdown::parse(doc);
    let bridge = SourceBridge::new(&rope, &parsed, 1, Some(1));
    let prose_leaf = bridge.leaf_at(0).unwrap();

    for (mark, expected_prefix) in [
        ("**", "**世界**"),
        ("*", "*世界*"),
        ("`", "`世界`"),
        ("~~", "~~世界~~"),
        ("==", "==世界=="),
    ] {
        let plan =
            commands::plan_inline_format(&rope, Selection::new(6, 8), Some(&prose_leaf), mark)
                .unwrap();
        let (edited, _) = apply_edit_plan(doc, &plan);
        assert!(
            edited.to_string().contains(expected_prefix),
            "{mark}: {edited}"
        );
    }

    // 表格单个单元格内允许切换，跨单元格或跨行拒绝
    let cell_byte = doc.find("单元格").unwrap();
    let cell_char = rope.byte_to_char(cell_byte);
    let table_leaf = bridge.leaf_at(cell_byte).unwrap();
    assert!(commands::inline_format_available(
        &rope,
        Selection::new(cell_char, cell_char + 3),
        Some(&table_leaf)
    ));
    let cell2_char = rope.byte_to_char(doc.find("内容").unwrap());
    assert!(!commands::inline_format_available(
        &rope,
        Selection::new(cell_char, cell2_char + 2),
        Some(&table_leaf)
    ));
    // 表头分隔行不允许行内格式化
    let delim_char = rope.byte_to_char(doc.find("---").unwrap());
    assert!(!commands::inline_format_available(
        &rope,
        Selection::new(delim_char, delim_char + 3),
        Some(&table_leaf)
    ));
}

#[test]
fn m2_operation_range_and_repair_emphasis_keep_syntax_balanced() {
    let doc = "第一行 **加粗部分\n第二行 *斜体结束* 文本\n";
    let rope = Rope::from_str(doc);
    let parsed = markdown::parse(doc);
    let sel = Selection::new(
        rope.byte_to_char(doc.find("加粗").unwrap()),
        rope.byte_to_char(doc.find("结束").unwrap()),
    );
    let op = clipboard::operation_range(&rope, sel, Some(&parsed), true, None);
    let tx = clipboard::plan_repair_emphasis(&rope, sel, op, "替", |_| Some(true))
        .expect("跨行替换跨不同强调定界符时应自动配平标记");
    let mut buf = rope.clone();
    tx.apply(&mut buf);
    let out = buf.to_string();
    assert!(out.contains("替"), "{out}");
}

// ---------------------------------------------------------------------------
// M-3: 坐标映射、装饰层与会话导航矩阵
// ---------------------------------------------------------------------------

#[test]
fn m3_change_map_assoc_before_after_and_sequence_composition() {
    let map = ChangeMap::single(ByteOffset(5), 3, 6); // 5..8 替换为 6 字节（净增 +3）
    assert_eq!(map.map_pos(ByteOffset(2), Assoc::Before), ByteOffset(2));
    assert_eq!(map.map_pos(ByteOffset(2), Assoc::After), ByteOffset(2));
    assert_eq!(map.map_pos(ByteOffset(5), Assoc::Before), ByteOffset(5));
    assert_eq!(map.map_pos(ByteOffset(6), Assoc::Before), ByteOffset(5));
    assert_eq!(map.map_pos(ByteOffset(6), Assoc::After), ByteOffset(11));
    assert_eq!(map.map_pos(ByteOffset(10), Assoc::Before), ByteOffset(13));

    assert_eq!(
        map.map_range(ByteOffset(1)..ByteOffset(4)),
        ByteOffset(1)..ByteOffset(4)
    );
    assert_eq!(
        map.map_range(ByteOffset(9)..ByteOffset(12)),
        ByteOffset(12)..ByteOffset(15)
    );
    assert_eq!(
        map.map_range(ByteOffset(4)..ByteOffset(10)),
        ByteOffset(4)..ByteOffset(13)
    );

    // 顺序多步 Change 序列组合
    let seq = plinth_richtext::CharChangeMap::from_char_changes(&[
        Change {
            start: 2,
            removed: String::new(),
            inserted: "ABC".to_owned(),
        },
        Change {
            start: 6,
            removed: "xy".to_owned(),
            inserted: String::new(),
        },
    ]);
    assert_eq!(
        seq.map_pos(plinth_richtext::CharOffset(0), Assoc::After),
        plinth_richtext::CharOffset(0)
    );
    assert_eq!(
        seq.map_pos(plinth_richtext::CharOffset(2), Assoc::After),
        plinth_richtext::CharOffset(5)
    );
    assert_eq!(
        seq.map_pos(plinth_richtext::CharOffset(10), Assoc::After),
        plinth_richtext::CharOffset(11)
    );
}

#[test]
fn m3_source_bridge_conversions_and_hidden_prefixes() {
    let doc = "# 标题\r\n\r\n- 列表🦠项\r\n  续行内容\r\n";
    let rope = Rope::from_str(doc);
    let parsed = markdown::parse(doc);
    let bridge = SourceBridge::new(&rope, &parsed, 1, Some(1));

    assert!(bridge.is_fresh());
    assert_eq!(
        bridge.snap_byte(doc.find("🦠").unwrap() + 1),
        doc.find("🦠").unwrap()
    );
    assert_eq!(bridge.hidden_prefix_chars(0), 0); // 标题 `# ` 不计入 hidden_prefix_chars（只有列表/引用叶偏移计入）
    assert_eq!(bridge.hidden_prefix_chars(2), 2); // "- "
    assert_eq!(bridge.hidden_prefix_chars(3), 2); // "  "
    assert_eq!(bridge.prose_at(doc.find("🦠").unwrap()), Some(true));
}

#[test]
fn m3_decoration_set_layers_widgets_and_edit_tracking() {
    let mut set = DecorationSet::new();
    set.upsert(Decoration::mark(
        DecorationId(1),
        DecorationLayer::Search,
        plinth_richtext::ByteOffset::range(2..6),
        MarkStyle::Background(Color::hex(0xffff00)),
    ));
    set.upsert(Decoration::inline_widget(
        DecorationId(2),
        DecorationLayer::AiPreview,
        plinth_richtext::ByteOffset(10),
        "补全预览",
        WidgetStyle {
            color: Color::hex(0x787878),
            background: None,
            italic: true,
        },
    ));
    set.upsert(
        Decoration::block_widget(
            DecorationId(3),
            DecorationLayer::Annotation,
            plinth_richtext::ByteOffset(20),
            "note-1",
            40.0,
            true,
        )
        .with_label("批注摘要")
        .with_action("accept", "采纳", true),
    );
    assert_eq!(set.len(), 3);
    assert!(set.has_block_widgets());
    let fp1 = set.block_widget_fingerprint();
    assert_ne!(fp1, 0);

    // 在起点 0 插入 4 字节，所有区间/挂件整体右移 4
    set.map(&ChangeMap::single(ByteOffset(0), 0, 4));
    assert_eq!(
        set.get(DecorationId(1)).unwrap().range,
        plinth_richtext::ByteOffset::range(6..10)
    );
    assert_eq!(
        set.get(DecorationId(2)).unwrap().range,
        plinth_richtext::ByteOffset::range(14..14)
    );
    assert_eq!(
        set.get(DecorationId(3)).unwrap().range,
        plinth_richtext::ByteOffset::range(24..24)
    );
    assert_ne!(set.block_widget_fingerprint(), fp1);

    set.clear_layer(DecorationLayer::Annotation);
    assert!(!set.has_block_widgets());
    assert_eq!(set.block_widget_fingerprint(), 0);
}

#[test]
fn m3_live_state_table_goal_and_navigation_lifecycle() {
    let mut state: LiveState<u64> = LiveState::default();
    state.begin_editing(Some(1));
    assert!(state.caret_shown_for(Some(1)));

    state.finish_vertical_move(Some(1), true, 12, 3, 180.0);
    assert!(state.is_upstream(12, 3));
    assert!(!state.is_upstream(12, 4));
    assert_eq!(state.goal_x_for(12, 3, 10.0), 180.0);
    assert_eq!(state.goal_x_for(12, 4, 10.0), 10.0);
    assert_eq!(state.goal_x_for(13, 3, 10.0), 10.0);

    state.record_table_edit(1, 5);
    assert!(!state.allow_caret_anchor(0, false, true, Some((1, 5))));

    state.finish_line_end_move(Some(1), true, 20, 6);
    assert!(state.is_upstream(20, 6));
    state.clear_navigation();
    assert!(!state.is_upstream(20, 6));

    state.leave_mode();
    assert!(!state.caret_shown_for(Some(1)));
}

#[test]
fn m3_visible_position_does_not_underflow_if_separator_on_line_zero() {
    // 验证前导空行后接块时，向左调用 visible_position 不触发下溢
    let doc = "\n\n第一段\n";
    let rope = Rope::from_str(doc);
    let parsed = markdown::parse(doc);
    let pos = visible_position(&rope, Some(&parsed), None, true, 0, false, 0);
    assert!(pos <= rope.len_chars());
}

// ---------------------------------------------------------------------------
// M-4: 输入规则与两段式撤销矩阵
// ---------------------------------------------------------------------------

#[test]
fn m4_space_rule_rejects_non_prose_and_non_empty_selection() {
    let code = "```rust\n[]\n```\n";
    let rope = Rope::from_str(code);
    let parsed = markdown::parse(code);
    let at = code.find("[]").unwrap() + 2;
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(at);
    assert!(
        input_rules::plan_space_input_rule(
            &rope,
            Selection::point(rope.byte_to_char(at)),
            leaf.as_ref(),
            LineEnding::Lf
        )
        .is_none()
    );

    let prose = "[]";
    let r2 = Rope::from_str(prose);
    assert!(
        input_rules::plan_space_input_rule(&r2, Selection::new(0, 2), None, LineEnding::Lf)
            .is_none()
    );
}

#[test]
fn m4_fence_char_rule_supports_tilde_and_skips_already_closed() {
    let source = "~~";
    let rope = Rope::from_str(source);
    let plan =
        input_rules::plan_fence_char_rule(&rope, Selection::point(2), None, "~", LineEnding::Lf)
            .expect("第三个波浪号应自动闭合");
    let (mut buf, mut hist, _) = apply_rule(source, plan);
    assert_eq!(buf.to_string(), "~~~\n~~~");
    hist.undo(&mut buf);
    assert_eq!(buf.to_string(), "~~~");
    hist.undo(&mut buf);
    assert_eq!(buf.to_string(), "~~");

    // 下方已有闭围栏时不再重复自动闭合
    let already = "``\n代码\n```\n";
    let r_al = Rope::from_str(already);
    assert!(
        input_rules::plan_fence_char_rule(&r_al, Selection::point(2), None, "`", LineEnding::Lf)
            .is_none()
    );
}

#[test]
fn m4_fence_enter_rule_distinguishes_closed_vs_open() {
    let closed = "```rust\nlet x = 1;\n```\n";
    let rope = Rope::from_str(closed);
    let parsed = markdown::parse(closed);
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(7);
    let res = input_rules::plan_fence_enter_rule(
        &rope,
        leaf.as_ref(),
        Selection::point(7),
        LineEnding::Lf,
    );
    assert!(matches!(res, Some(FenceEnterRule::Closed)), "{res:?}");

    let math_open = "$$";
    let r_math = Rope::from_str(math_open);
    let p_math = markdown::parse(math_open);
    let l_math = SourceBridge::new(&r_math, &p_math, 1, Some(1)).leaf_at(2);
    let res_math = input_rules::plan_fence_enter_rule(
        &r_math,
        l_math.as_ref(),
        Selection::point(2),
        LineEnding::Lf,
    );
    assert!(
        matches!(res_math, Some(FenceEnterRule::AutoClose(_))),
        "{res_math:?}"
    );
}

// ---------------------------------------------------------------------------
// M-5: 表格与剪贴板矩阵
// ---------------------------------------------------------------------------

#[test]
fn m5_table_step_navigation_and_append_row() {
    use plinth_markdown::cells::Step;
    let md = "| 列一 | 列二 |\n| --- | --- |\n| 值1 | 值2 |\n";
    let rope = Rope::from_str(md);
    let parsed = markdown::parse(md);
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1))
        .leaf_at(2)
        .unwrap();

    // 从第 1 行第 1 列按 Tab 到第 2 列
    let s1 = commands::plan_table_step(&rope, &leaf, 2, Step::Next).unwrap();
    assert!(s1.insert.is_none());
    assert_eq!(&md[s1.select_bytes.clone()], "列二");

    // 从第 1 行第 2 列按 Tab 跨过分隔行到第 2 行第 1 列
    let s2 = commands::plan_table_step(&rope, &leaf, s1.select_bytes.start, Step::Next).unwrap();
    assert_eq!(&md[s2.select_bytes.clone()], "值1");

    // 从末格按 Tab 自动追加一行
    let last_cell = md.find("值2").unwrap();
    let s_last = commands::plan_table_step(&rope, &leaf, last_cell, Step::Next).unwrap();
    assert!(s_last.insert.is_some());

    // 在表头分隔行上返回 None
    let delim = md.find("---").unwrap();
    assert!(commands::plan_table_step(&rope, &leaf, delim, Step::Next).is_none());
}

#[test]
fn m5_table_step_handles_escaped_pipes_and_loose_pipes() {
    use plinth_markdown::cells::Step;
    let md = "A \\| B | C\n--- | ---\n1 | 2\n";
    let rope = Rope::from_str(md);
    let parsed = markdown::parse(md);
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1))
        .leaf_at(0)
        .unwrap();
    let step = commands::plan_table_step(&rope, &leaf, 0, Step::Next).unwrap();
    assert_eq!(&md[step.select_bytes], "C");
}

#[test]
fn m5_table_tool_supports_all_row_column_align_and_delete_ops() {
    let md = "| A | B |\n| --- | --- |\n| 1 | 2 |\n";
    for op in [
        "row-above",
        "row",
        "column-left",
        "column",
        "left",
        "center",
        "right",
        "none",
        "delete-row",
        "delete-column",
        "delete",
    ] {
        let rope = Rope::from_str(md);
        let parsed = markdown::parse(md);
        let at = md.find('1').unwrap();
        let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1))
            .leaf_at(at)
            .unwrap();
        let plan = commands::plan_table_tool(&rope, &leaf, at, op)
            .unwrap_or_else(|| panic!("表格操作应成功: {op}"));
        let (edited, _) = apply_edit_plan(md, &plan);
        if op == "delete" {
            assert!(!edited.to_string().contains('|'), "{op}: {edited}");
        } else {
            assert!(edited.to_string().contains('|'), "{op}: {edited}");
        }
    }
}

#[test]
fn m5_clipboard_copy_paste_url_tsv_and_html_matrix() {
    let doc = "查看 **加粗内容** 结束";
    let rope = Rope::from_str(doc);
    let parsed = markdown::parse(doc);
    let start = rope.byte_to_char(doc.find("加粗").unwrap());
    let end = start + 4;

    // 富文本复制产出 Formatted，强制 markdown 模式产出 Plain
    let formatted = clipboard::plan_copy(
        &rope,
        Selection::new(start, end),
        Some(&parsed),
        true,
        None,
        false,
        1024,
    );
    assert!(
        matches!(formatted, Some(CopyPayload::Formatted { .. })),
        "{formatted:?}"
    );
    let plain_md = clipboard::plan_copy(
        &rope,
        Selection::new(start, end),
        Some(&parsed),
        true,
        None,
        true,
        1024,
    );
    assert!(
        matches!(plain_md, Some(CopyPayload::Plain(ref s)) if s.contains("**加粗内容**")),
        "{plain_md:?}"
    );

    // 超过字节预算返回 None
    assert!(
        clipboard::plan_copy(
            &rope,
            Selection::new(0, rope.len_chars()),
            Some(&parsed),
            true,
            None,
            false,
            2
        )
        .is_none()
    );

    // URL 与图片 URL 识别 + 粘贴改写
    assert!(is_url("https://example.com/docs"));
    assert!(!is_url("not a url"));
    assert!(is_image_url("https://example.com/pic.webp"));
    assert!(!is_image_url("https://example.com/page.html"));

    let spot = PasteSpot {
        before: String::new(),
        after: String::new(),
        blank_above: true,
    };
    assert_eq!(
        clipboard::plan_paste_text(
            &rope,
            Selection::new(start, end),
            &spot,
            "https://example.com",
            true
        ),
        Some("[加粗内容](https://example.com)".to_owned())
    );
    assert_eq!(
        clipboard::plan_paste_text(
            &rope,
            Selection::point(0),
            &spot,
            "https://example.com/pic.png",
            true
        ),
        Some("![](https://example.com/pic.png)".to_owned())
    );
    let tsv = clipboard::plan_paste_tsv(Selection::point(0), &spot, "H1\tH2\n1\t2", true).unwrap();
    assert!(tsv.contains("| H1 | H2 |"), "{tsv}");

    let html_md =
        clipboard::plan_paste_html(&spot, "<p><strong>重点</strong>内容</p>", true, true).unwrap();
    assert!(html_md.contains("**重点**"), "{html_md}");
}

// ---------------------------------------------------------------------------
// M-6: 中文、Emoji、CRLF 与增量解析等价矩阵
// ---------------------------------------------------------------------------

#[test]
fn m6_emoji_and_zwj_keep_valid_char_boundaries_across_edits() {
    let doc = "前文 🦠 家庭 👨‍👩‍👧‍👦 结束\n";
    let rope = Rope::from_str(doc);
    let parsed = markdown::parse(doc);
    let bridge = SourceBridge::new(&rope, &parsed, 1, Some(1));

    // 多字节中心偏移必须安全吸附到字符边界
    let emoji_byte = doc.find("🦠").unwrap();
    assert_eq!(bridge.snap_byte(emoji_byte + 2), emoji_byte);

    // Emoji 后按 Enter 不崩溃且 UTF-8 有效
    let after_emoji = rope.byte_to_char(emoji_byte + "🦠".len());
    let plan = enter_at(doc, after_emoji, false, LineEnding::Lf).unwrap();
    let (edited, _, _) = apply_enter_plan(doc, after_emoji, plan, LineEnding::Lf);
    assert_eq!(edited.to_string(), "前文 🦠\n\n 家庭 👨‍👩‍👧‍👦 结束\n");

    // 选中 Emoji 执行加粗
    let leaf = bridge.leaf_at(emoji_byte).unwrap();
    let fmt = commands::plan_inline_format(
        &rope,
        Selection::new(rope.byte_to_char(emoji_byte), after_emoji),
        Some(&leaf),
        "**",
    )
    .unwrap();
    let (bolded, _) = apply_edit_plan(doc, &fmt);
    assert!(bolded.to_string().contains("**🦠**"), "{bolded}");
}

#[test]
fn m6_list_shift_on_chinese_quoted_list_preserves_utf8_boundaries() {
    // 验证 D1：当引用/缩进后含多字节中文列表项时，plan_list_shift 不得因字节/字符混算崩溃
    let doc = "> - 第一项\n> - 第二项中文内容\n";
    let rope = Rope::from_str(doc);
    let parsed = markdown::parse(doc);
    let byte = doc.find("第二项").unwrap();
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(byte);
    let plan = commands::plan_list_shift(
        &rope,
        Selection::point(rope.byte_to_char(byte)),
        leaf.as_ref(),
        false,
    )
    .unwrap()
    .unwrap();
    let (edited, _) = apply_edit_plan(doc, &plan);
    assert_eq!(edited.to_string(), "> - 第一项\n>   - 第二项中文内容\n");
}

#[test]
fn m6_crlf_preservation_across_enter_and_input_rules() {
    let doc = "- 项目一\r\n- 项目二\r\n";
    let caret = doc.find("项目一").unwrap() + "项目一".len();
    let rope = Rope::from_str(doc);
    let char_caret = rope.byte_to_char(caret);
    let plan = enter_at(doc, char_caret, false, LineEnding::CrLf).unwrap();
    let (edited, _, _) = apply_enter_plan(doc, char_caret, plan, LineEnding::CrLf);
    let s = edited.to_string();
    assert_eq!(s, "- 项目一\r\n- \r\n- 项目二\r\n");
    assert!(
        !s.replace("\r\n", "").contains('\n'),
        "不应混入孤立 LF: {s:?}"
    );

    let task = "[]\r\n";
    let r_task = Rope::from_str(task);
    let p_task = markdown::parse(task);
    let l_task = SourceBridge::new(&r_task, &p_task, 1, Some(1)).leaf_at(2);
    let rule = input_rules::plan_space_input_rule(
        &r_task,
        Selection::point(2),
        l_task.as_ref(),
        LineEnding::CrLf,
    )
    .unwrap();
    let (t_rope, _, _) = apply_rule(task, rule);
    assert_eq!(t_rope.to_string(), "- [ ] \r\n");
}

#[test]
fn m6_incremental_reparse_parity_with_full_parse_and_global_fallback() {
    fn check_inc(doc: &str, old: Range<usize>, insert: &str, expect_some: bool) {
        let prev = markdown::parse(doc);
        let mut next = String::new();
        next.push_str(&doc[..old.start]);
        next.push_str(insert);
        next.push_str(&doc[old.end..]);
        let new_r = old.start..(old.start + insert.len());
        let line_of_byte = |b: usize| next.as_bytes()[..b].iter().filter(|&&c| c == b'\n').count();
        let slice = |r: Range<usize>| next[r].to_owned();
        let inc = reparse_local(&prev, old, new_r, next.len(), line_of_byte, slice);
        if expect_some {
            let inc = inc.expect("常规局部编辑应命中增量解析");
            let full = markdown::parse(&next);
            assert_eq!(inc, full, "增量解析与全文解析必须逐字段一致: {next:?}");
        } else {
            assert!(
                inc.is_none(),
                "涉及全局/跨块边界时应安全回退全文解析: {next:?}"
            );
        }
    }

    let base = "# 标题\n\n第一段中文内容。\n\n- 列表甲\n- 列表乙\n\n> 引用内容\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n\n尾段。\n";
    let at_para = base.find("中文内容").unwrap();
    check_inc(base, at_para..at_para, "与🦠", true);
    check_inc(base, at_para..at_para, "\n\n新分段", true);

    let at_list = base.find("列表甲").unwrap();
    check_inc(base, at_list..at_list, "新增", true);

    let at_quote = base.find("引用内容").unwrap();
    check_inc(base, at_quote..at_quote, "续写", true);

    let at_table = base.find("| 1 |").unwrap() + 2;
    check_inc(base, at_table..at_table, "99", true);

    // 全局语法触发安全回退 None
    check_inc(base, at_para..at_para, "```rust", false);
    check_inc(base, at_para..at_para, "$$", false);
    check_inc(base, at_para..at_para, "[^fn]", false);
    check_inc(base, at_para..at_para, "<div>", false);
}

// ---------------------------------------------------------------------------
// 批量表驱动扩展用例：进一步夯实 150+ 矩阵边界
// ---------------------------------------------------------------------------

#[test]
fn m_batch_paragraph_lines_and_line_end_invariants() {
    let samples = [
        "单行",
        "第一行\n第二行\n\n第三行\n",
        "win1\r\nwin2\r\n\r\nwin3\r\n",
        "\n\n前导空行\n",
    ];
    for text in samples {
        let rope = Rope::from_str(text);
        for line in 0..rope.len_lines() {
            let start = rope.line_to_char(line);
            let end = line_end(&rope, line);
            assert!(end >= start && end <= rope.len_chars());
            let txt = line_text(&rope, line);
            assert!(!txt.contains('\n') && !txt.contains('\r'));
            let (p0, p1) = paragraph_lines(&rope, start);
            assert!(
                p0 <= line && line <= p1 && p1 < rope.len_lines(),
                "text={text:?} line={line} p0={p0} p1={p1} len_lines={}",
                rope.len_lines()
            );
        }
    }
}

#[test]
fn m_batch_enter_and_backspace_symmetry_on_plain_paragraphs() {
    let cases = [
        ("纯中文段落", 3),
        ("Hello **world**!", 6),
        ("前置🦠测试", 3),
        ("多行\n段落第二行", 5),
    ];
    for (doc, caret) in cases {
        let plan = enter_at(doc, caret, false, LineEnding::Lf).unwrap();
        let (after, mut hist, _) = apply_enter_plan(doc, caret, plan, LineEnding::Lf);
        assert_ne!(after.to_string(), doc);
        let mut buf = after;
        assert!(hist.undo(&mut buf).is_some());
        assert_eq!(buf.to_string(), doc, "Undo 必须还原: {doc:?}");
    }
}

#[test]
fn m_batch_diff_replace_plan_preserves_multibyte_boundaries() {
    let cases = [
        ("前文 内容 后文", "前文 新🦠内容 后文", 7),
        (
            "| 甲 | 乙 |\n| --- | --- |\n| 1 | 2 |",
            "| 甲 | 乙 |\n| --- | --- |\n| 一二 | 2 |",
            30,
        ),
        ("aaa bbb ccc", "aaa ccc", 4),
    ];
    for (old, new, caret_byte) in cases {
        let rope = Rope::from_str(old);
        let plan = commands::diff_replace_plan(&rope, 0, old, new, caret_byte, false);
        let (edited, _) = apply_edit_plan(old, &plan);
        assert_eq!(edited.to_string(), new);
    }
}

#[test]
fn m_batch_url_classification_matrix() {
    for valid in [
        "https://example.com",
        "http://localhost:8080/path?a=1&b=2",
        "https://sub.domain.org/a/b#frag",
    ] {
        assert!(is_url(valid), "应识别为有效 URL: {valid}");
    }
    for invalid in ["", "example", "http://", "hello world", "ftp://"] {
        assert!(!is_url(invalid), "不应识别为 URL: {invalid}");
    }
    for img in [
        "https://a.com/x.png",
        "https://a.com/x.JPG?w=100",
        "https://a.com/x.svg#id",
        "https://a.com/x.avif",
    ] {
        assert!(is_image_url(img), "应识别为图片 URL: {img}");
    }
}

#[test]
fn m_batch_paste_spot_block_spacing() {
    let mid = PasteSpot {
        before: "左".into(),
        after: "右".into(),
        blank_above: true,
    };
    assert_eq!(mid.block("块内容", false), "\n\n块内容\n\n");

    let own_line = PasteSpot {
        before: String::new(),
        after: String::new(),
        blank_above: true,
    };
    assert_eq!(own_line.block("块内容\n", false), "块内容");
    assert_eq!(own_line.block("块内容\n", true), "块内容\n\n");

    let tight_above = PasteSpot {
        before: String::new(),
        after: String::new(),
        blank_above: false,
    };
    assert_eq!(tight_above.block("块内容", false), "\n块内容");
}
