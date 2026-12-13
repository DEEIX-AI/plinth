use super::*;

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

// ---------------------------------------------------------------------------
// M-3: 坐标映射、装饰层与会话导航矩阵
// ---------------------------------------------------------------------------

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
// M-5: 表格与剪贴板矩阵
// ---------------------------------------------------------------------------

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

// ---------------------------------------------------------------------------
// M-6: 中文、Emoji、CRLF 与增量解析等价矩阵
// ---------------------------------------------------------------------------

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
