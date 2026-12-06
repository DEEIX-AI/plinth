use super::*;
use plinth_richtext::ByteOffset;

// ---------------------------------------------------------------------------
// R1 扩充矩阵（把 plinth-richtext 总单测拉升至 150+，逐格覆盖 M-1 ~ M-6）
// ---------------------------------------------------------------------------

#[test]
fn m1_x_enter_blank_line_inserts_single_newline() {
    let doc = "上段\n\n\n下段\n";
    let plan = enter_at(doc, 4, false, LineEnding::Lf).unwrap();
    let (r, _, _) = apply_enter_plan(doc, 4, plan, LineEnding::Lf);
    assert_eq!(r.to_string(), "上段\n\n\n\n下段\n");
}

#[test]
fn m1_x_enter_continuation_joins_existing_newline() {
    let doc = "第一行\n第二行\n";
    let plan = enter_at(doc, 3, false, LineEnding::Lf).unwrap();
    let (r, _, sel) = apply_enter_plan(doc, 3, plan, LineEnding::Lf);
    assert_eq!(r.to_string(), "第一行\n\n第二行\n");
    assert_eq!(sel, Selection::point(5));
}

#[test]
fn m1_x_enter_before_adjacent_block_adds_trailing_separator() {
    let doc = "段落\n- 列表";
    let plan = enter_at(doc, 2, false, LineEnding::Lf).unwrap();
    assert_eq!(plan.trailing_len, 1);
    let (r, _, _) = apply_enter_plan(doc, 2, plan, LineEnding::Lf);
    // 原文已有 `\n`，`plan_enter` 插入 `\n\n` 与 `trailing` 1 个 `\n`，共得 `\n\n\n\n` 隔开邻接列表块
    assert_eq!(r.to_string(), "段落\n\n\n\n- 列表");
}

#[test]
fn m1_x_enter_plus_and_star_bullets_preserve_symbol() {
    for sym in ["+", "*"] {
        let doc = format!("{sym} 项目");
        let caret = doc.chars().count();
        let plan = enter_at(&doc, caret, false, LineEnding::Lf).unwrap();
        let (r, _, _) = apply_enter_plan(&doc, caret, plan, LineEnding::Lf);
        assert_eq!(r.to_string(), format!("{sym} 项目\n{sym} "));
    }
}

#[test]
fn m1_x_enter_ordered_paren_delimiter_increments() {
    let doc = "1) 第一\n2) 第二\n";
    let caret = "1) 第一".chars().count();
    let plan = enter_at(doc, caret, false, LineEnding::Lf).unwrap();
    let (r, _, _) = apply_enter_plan(doc, caret, plan, LineEnding::Lf);
    assert_eq!(r.to_string(), "1) 第一\n2) \n3) 第二\n");
}

#[test]
fn m1_x_shift_enter_inside_list_and_quote_preserves_indent() {
    let list = "- 列表首行";
    let p1 = enter_at(list, list.chars().count(), true, LineEnding::Lf).unwrap();
    let (r1, _, _) = apply_enter_plan(list, list.chars().count(), p1, LineEnding::Lf);
    assert_eq!(r1.to_string(), "- 列表首行  \n  ");

    let quote = "> 引用首行";
    let p2 = enter_at(quote, quote.chars().count(), true, LineEnding::Lf).unwrap();
    let (r2, _, _) = apply_enter_plan(quote, quote.chars().count(), p2, LineEnding::Lf);
    assert_eq!(r2.to_string(), "> 引用首行  \n> ");
}

#[test]
fn m1_x_shift_enter_does_not_duplicate_existing_two_spaces() {
    let doc = "已有空格  ";
    let p = enter_at(doc, doc.chars().count(), true, LineEnding::Lf).unwrap();
    let (r, _, _) = apply_enter_plan(doc, doc.chars().count(), p, LineEnding::Lf);
    assert_eq!(r.to_string(), "已有空格  \n");
}

#[test]
fn m1_x_list_shift_ordered_renumbers_target_level() {
    let doc = "1. 一\n2. 二\n";
    let rope = Rope::from_str(doc);
    let parsed = markdown::parse(doc);
    let at = doc.find("二").unwrap();
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(at);
    let plan = commands::plan_list_shift(
        &rope,
        Selection::point(rope.byte_to_char(at)),
        leaf.as_ref(),
        false,
    )
    .unwrap()
    .unwrap();
    let (r, _) = apply_edit_plan(doc, &plan);
    assert_eq!(r.to_string(), "1. 一\n   1. 二\n");
}

#[test]
fn m1_x_list_shift_returns_none_for_non_list_and_non_prose() {
    let doc = "普通段落\n\n```rust\n- not list\n```\n";
    let rope = Rope::from_str(doc);
    let parsed = markdown::parse(doc);
    let b = SourceBridge::new(&rope, &parsed, 1, Some(1));
    assert!(
        commands::plan_list_shift(&rope, Selection::point(2), b.leaf_at(0).as_ref(), false)
            .is_none()
    );
    let code_at = doc.find("- not").unwrap();
    assert!(
        commands::plan_list_shift(
            &rope,
            Selection::point(rope.byte_to_char(code_at)),
            b.leaf_at(code_at).as_ref(),
            false
        )
        .is_none()
    );
}

#[test]
fn m1_x_backspace_checked_task_removes_checkbox() {
    let doc = "- [x] 完成";
    let rope = Rope::from_str(doc);
    let parsed = markdown::parse(doc);
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(6);
    let act = commands::plan_backspace(&rope, Some(&parsed), leaf.as_ref(), 6, 1, Some(1)).unwrap();
    assert_eq!(apply_bs(doc, act), "- 完成");
}

#[test]
fn m1_x_backspace_at_line_zero_returns_none() {
    let doc = "首行文字";
    let rope = Rope::from_str(doc);
    let parsed = markdown::parse(doc);
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(0);
    assert!(commands::plan_backspace(&rope, Some(&parsed), leaf.as_ref(), 0, 1, Some(1)).is_none());
}

#[test]
fn m1_x_backspace_with_mid_line_text_returns_none() {
    let doc = "第一行\n第二行";
    let rope = Rope::from_str(doc);
    let parsed = markdown::parse(doc);
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(doc.len());
    assert!(
        commands::plan_backspace(
            &rope,
            Some(&parsed),
            leaf.as_ref(),
            rope.byte_to_char(doc.len()),
            1,
            Some(1)
        )
        .is_none()
    );
}

#[test]
fn m1_x_backspace_joins_two_paragraphs_across_one_line_only_when_mid_doc_not_blocked() {
    let doc = "上段\n\n下段";
    let rope = Rope::from_str(doc);
    let parsed = markdown::parse(doc);
    let at = doc.find("下段").unwrap();
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(at);
    let act = commands::plan_backspace(
        &rope,
        Some(&parsed),
        leaf.as_ref(),
        rope.byte_to_char(at),
        1,
        Some(1),
    )
    .unwrap();
    assert_eq!(apply_bs(doc, act), "上段下段");
}

#[test]
fn m1_x_backspace_collapses_extra_blank_line_after_h1_h2() {
    // 紧跟 H1/H2 下方的单空行同样作为块间折叠分隔；删去最后一个额外空行时直接回到标题行末
    let doc = "# 一级标题\n\n\n正文\n";
    let rope = Rope::from_str(doc);
    let parsed = markdown::parse(doc);
    let line2 = rope.line_to_char(2);
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(rope.char_to_byte(line2));
    let act = commands::plan_backspace(&rope, Some(&parsed), leaf.as_ref(), line2, 1, Some(1))
        .expect("should collapse extra blank line after H1");
    assert!(matches!(
        act,
        BackspaceAction::Replace { caret: Some(c), .. } if c == line_end(&rope, 0)
    ));
    assert_eq!(apply_bs(doc, act), "# 一级标题\n\n正文\n");
}

#[test]
fn m1_x_delete_returns_none_mid_line_or_on_non_prose() {
    let doc = "abc\n\ndef";
    let rope = Rope::from_str(doc);
    let parsed = markdown::parse(doc);
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(1);
    assert!(commands::plan_delete(&rope, Some(&parsed), leaf.as_ref(), 1, 1, Some(1)).is_none());

    let code = "```\nx\n```\n\ny";
    let r2 = Rope::from_str(code);
    let p2 = markdown::parse(code);
    let l2 = SourceBridge::new(&r2, &p2, 1, Some(1)).leaf_at(4);
    assert!(commands::plan_delete(&r2, Some(&p2), l2.as_ref(), 5, 1, Some(1)).is_none());
}

#[test]
fn m1_x_delete_moves_caret_when_next_block_is_code_fence() {
    let doc = "前段\n\n```rust\nlet a = 1;\n```\n";
    let rope = Rope::from_str(doc);
    let parsed = markdown::parse(doc);
    let end0 = line_end(&rope, 0);
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(rope.char_to_byte(end0));
    let act = commands::plan_delete(&rope, Some(&parsed), leaf.as_ref(), end0, 1, Some(1)).unwrap();
    assert!(matches!(act, DeleteAction::MoveCaret(_)));
}

#[test]
fn m1_x_fenced_backspace_unclosed_and_tagged_fence_returns_none() {
    let tagged = "```rust\ncode\n```";
    let rope = Rope::from_str(tagged);
    let parsed = markdown::parse(tagged);
    let fence = SourceBridge::new(&rope, &parsed, 1, Some(1))
        .fenced_at(8)
        .unwrap();
    // 带语言标签的开行退格不做裸剥离，返回 None 走常规退格
    assert!(commands::plan_fenced_backspace(&rope, &fence, 3).is_none());
    // 内容行中间退格返回 None
    assert!(commands::plan_fenced_backspace(&rope, &fence, 10).is_none());
}

#[test]
fn m1_x_leave_fenced_returns_none_for_unclosed_fence() {
    let open = "```rust\ncode";
    let rope = Rope::from_str(open);
    let parsed = markdown::parse(open);
    let fence = SourceBridge::new(&rope, &parsed, 1, Some(1))
        .fenced_at(8)
        .unwrap();
    assert!(commands::plan_leave_fenced(&rope, &fence, false).is_none());
}

#[test]
fn m1_x_route_live_key_table_vs_prose_cmd_enter_and_backspace() {
    let cmd_only = LiveKeyModifiers {
        cmd: true,
        ..Default::default()
    };
    let cmd_shift = LiveKeyModifiers {
        cmd: true,
        shift: true,
        ..Default::default()
    };
    assert_eq!(
        commands::route_live_key(LiveKey::Enter, cmd_only, true),
        Some(LiveKeyAction::TableTool("row"))
    );
    assert_eq!(
        commands::route_live_key(LiveKey::Enter, cmd_only, false),
        Some(LiveKeyAction::LeaveFenced)
    );
    assert_eq!(
        commands::route_live_key(LiveKey::Backspace, cmd_shift, false),
        None
    );
    assert_eq!(
        commands::route_live_key(LiveKey::Home, LiveKeyModifiers::default(), false),
        Some(LiveKeyAction::LineEdge { end: false })
    );
    assert_eq!(
        commands::route_live_key(LiveKey::End, LiveKeyModifiers::default(), false),
        Some(LiveKeyAction::LineEdge { end: true })
    );
    assert_eq!(
        commands::route_live_key(LiveKey::Delete, LiveKeyModifiers::default(), false),
        Some(LiveKeyAction::Delete)
    );
    assert_eq!(
        commands::route_live_key(LiveKey::ArrowUp, LiveKeyModifiers::default(), false),
        Some(LiveKeyAction::Vertical {
            down: false,
            page: false
        })
    );
    assert_eq!(
        commands::route_live_key(LiveKey::ArrowDown, LiveKeyModifiers::default(), false),
        Some(LiveKeyAction::Vertical {
            down: true,
            page: false
        })
    );
}

#[test]
fn m1_x_selected_lines_handles_trailing_newline_boundary() {
    let doc = "line1\nline2\nline3\n";
    let rope = Rope::from_str(doc);
    // 选到第 1 行末尾（含换行，终点刚好落在第 2 行行首）：last 应为 0
    assert_eq!(
        commands::selected_lines(&rope, Selection::new(0, rope.line_to_char(1))),
        (0, 0, None)
    );
    assert_eq!(
        commands::selected_lines(&rope, Selection::point(2)),
        (0, 0, Some(2))
    );
}

#[test]
fn m1_x_writing_headings_and_task_list_toggle() {
    let rope = Rope::from_str("文本");
    for (kind, expect) in [
        (ParagraphKind::Heading(1), "# 文本"),
        (ParagraphKind::Heading(3), "### 文本"),
        (ParagraphKind::Bullet, "- 文本"),
        (ParagraphKind::Ordered, "1. 文本"),
        (ParagraphKind::Task, "- [ ] 文本"),
        (ParagraphKind::Heading(0), "文本"),
    ] {
        let p = commands::plan_paragraph_kind(&rope, Selection::point(1), kind, false);
        assert_eq!(apply_edit_plan("文本", &p).0.to_string(), expect);
    }
}

#[test]
fn m1_x_insert_table_on_blank_line_replaces_in_place() {
    let doc = "上段\n\n下段\n";
    let rope = Rope::from_str(doc);
    let plan = commands::plan_insert_table(&rope, Selection::point(rope.line_to_char(1)), false);
    let (r, _) = apply_edit_plan(doc, &plan);
    assert!(r.to_string().starts_with("上段\n| "), "{r}");
}

#[test]
fn m1_x_insert_link_rejects_multiline_selection() {
    let doc = "line1\nline2";
    let rope = Rope::from_str(doc);
    assert!(
        commands::plan_insert_link(&rope, Selection::new(0, doc.len()), None, false, false)
            .is_none()
    );
}

#[test]
fn m1_x_insert_link_without_url_creates_empty_parens_and_selects_url_slot() {
    let doc = "词语";
    let rope = Rope::from_str(doc);
    let plan =
        commands::plan_insert_link(&rope, Selection::new(0, 2), Some("not-a-url"), false, false)
            .unwrap();
    let (r, sel) = apply_edit_plan(doc, &plan);
    assert_eq!(r.to_string(), "[词语]()");
    assert_eq!(sel, Selection::point(5));
}

#[test]
fn m2_x_reveal_hides_backticks_and_math_dollars_until_caret_enters() {
    let src = "行内 `code` 与 $a+b$";
    assert_eq!(
        inline_text_of(&reveal(src, None, None, false)),
        "行内 code 与 a+b"
    );

    let c_at = src.find("code").unwrap();
    let shown_c = inline_text_of(&reveal(src, Some(c_at), None, false));
    assert!(shown_c.contains("`code`"), "{shown_c}");
    assert!(!shown_c.contains("$a+b$"), "{shown_c}");

    let m_at = src.find("a+b").unwrap();
    let shown_m = inline_text_of(&reveal(src, Some(m_at), None, false));
    assert!(shown_m.contains("$a+b$"), "{shown_m}");
}

#[test]
fn m2_x_reveal_shows_image_syntax_when_touched() {
    let src = "图 ![说明](pic.png) 文";
    let hidden = inline_text_of(&reveal(src, None, None, false));
    assert!(!hidden.contains("![说明]"), "{hidden}");
    let at = src.find("说明").unwrap();
    let shown = inline_text_of(&reveal(src, Some(at), None, false));
    assert!(shown.contains("![说明](pic.png)"), "{shown}");
}

#[test]
fn m2_x_reveal_heading_prefix_shows_only_when_caret_on_heading() {
    let src = "## 二级标题 **重点**";
    assert_eq!(
        inline_text_of(&reveal(src, None, None, false)),
        "二级标题 重点"
    );
    let at = src.find("二级").unwrap();
    let shown = inline_text_of(&reveal(src, Some(at), None, false));
    assert!(shown.starts_with("## "), "{shown}");
}

#[test]
fn m2_x_reveal_escaped_mark_does_not_highlight_or_hide() {
    let src = r"转义 \==文字== 与普通";
    let text = inline_text_of(&reveal(src, None, None, false));
    assert!(text.contains("==文字=="), "{text}");
}

#[test]
fn m2_x_reveal_blocks_verbatim_fallback_for_non_prose_or_empty() {
    let blocks = reveal_blocks("", None, None, false);
    assert!(!blocks.is_empty());
    let b2 = reveal("```rust\nfn x(){}\n```", Some(2), None, false);
    assert!(matches!(b2, markdown::Block::Paragraph(_)));
}

#[test]
fn m2_x_inline_format_untoggles_existing_bold_and_italic() {
    let doc = "**加粗** 与 *斜体*";
    let rope = Rope::from_str(doc);
    let parsed = markdown::parse(doc);
    let b = SourceBridge::new(&rope, &parsed, 1, Some(1));
    let leaf = b.leaf_at(0).unwrap();

    let p_bold =
        commands::plan_inline_format(&rope, Selection::new(2, 4), Some(&leaf), "**").unwrap();
    let (r1, _) = apply_edit_plan(doc, &p_bold);
    assert_eq!(r1.to_string(), "加粗 与 *斜体*");

    let it_start = rope.byte_to_char(doc.find("斜体").unwrap());
    let p_it = commands::plan_inline_format(
        &rope,
        Selection::new(it_start, it_start + 2),
        Some(&leaf),
        "*",
    )
    .unwrap();
    let (r2, _) = apply_edit_plan(doc, &p_it);
    assert_eq!(r2.to_string(), "**加粗** 与 斜体");
}

#[test]
fn m2_x_operation_range_keeps_markers_when_caret_revealed_inside() {
    let doc = "- **重点**\n";
    let rope = Rope::from_str(doc);
    let parsed = markdown::parse(doc);
    let from = rope.byte_to_char(doc.find("重点").unwrap());
    let to = from + 2;
    let revealed = Some(doc.find("重点").unwrap() + 1);
    let op = clipboard::operation_range(
        &rope,
        Selection::new(from, to),
        Some(&parsed),
        true,
        revealed,
    );
    assert_eq!(rope.slice(op).to_string(), "重点");
}

#[test]
fn m2_x_operation_range_expands_single_line_and_skips_multiline_when_parse_stale() {
    let doc = "- **重点**\n";
    let rope = Rope::from_str(doc);
    let parsed = markdown::parse(doc);
    let from = rope.byte_to_char(doc.find("重点").unwrap());
    let sel = Selection::new(from, from + 2);
    assert_eq!(
        clipboard::operation_range(&rope, sel, Some(&parsed), false, None),
        0..8
    );

    let multi = "**甲\n乙**\n";
    let rope_multi = Rope::from_str(multi);
    let sel_multi = Selection::new(2, 5);
    assert_eq!(
        clipboard::operation_range(&rope_multi, sel_multi, None, false, None),
        sel_multi.range()
    );
}

#[test]
fn m2_x_repair_emphasis_returns_none_on_single_line_or_same_delimiter() {
    let doc = "第一行 **甲\n第二行 乙**\n";
    let rope = Rope::from_str(doc);
    let a = rope.byte_to_char(doc.find('甲').unwrap());
    let b = rope.byte_to_char(doc.find('乙').unwrap()) + 1;
    // 同一定界符替换为空时保留配对，不拆成残余
    assert!(
        clipboard::plan_repair_emphasis(&rope, Selection::new(a, b), a..b, "", |_| Some(true))
            .is_none()
    );
    // 单行替换直接返回 None
    assert!(
        clipboard::plan_repair_emphasis(&rope, Selection::new(0, 2), 0..2, "", |_| Some(true))
            .is_none()
    );
}

#[test]
fn m3_x_change_map_empty_and_boundary_deletions() {
    let empty = ChangeMap::empty();
    assert_eq!(empty.map_pos(ByteOffset(42), Assoc::Before), ByteOffset(42));
    assert_eq!(empty.map_pos(ByteOffset(42), Assoc::After), ByteOffset(42));
    assert_eq!(
        empty.map_range(ByteOffset(3)..ByteOffset(9)),
        ByteOffset(3)..ByteOffset(9)
    );

    let del = ChangeMap::single(ByteOffset(4), 5, 0); // 删除 4..9
    assert_eq!(del.map_pos(ByteOffset(4), Assoc::Before), ByteOffset(4));
    assert_eq!(del.map_pos(ByteOffset(7), Assoc::After), ByteOffset(4));
    assert_eq!(del.map_pos(ByteOffset(9), Assoc::After), ByteOffset(4));
    assert_eq!(del.map_pos(ByteOffset(12), Assoc::Before), ByteOffset(7));
    assert_eq!(
        del.map_range(ByteOffset(4)..ByteOffset(9)),
        ByteOffset(4)..ByteOffset(4)
    );
    assert_eq!(
        del.map_range(ByteOffset(2)..ByteOffset(12)),
        ByteOffset(2)..ByteOffset(7)
    );
}

#[test]
fn m3_x_change_seq_invert_like_roundtrip_on_multiple_edits() {
    let seq = plinth_richtext::CharChangeMap::from_char_changes(&[
        Change {
            start: 0,
            removed: String::new(),
            inserted: "12345".to_owned(),
        },
        Change {
            start: 2,
            removed: "34".to_owned(),
            inserted: "X".to_owned(),
        },
        Change {
            start: 6,
            removed: String::new(),
            inserted: "YZ".to_owned(),
        },
    ]);
    assert_eq!(
        seq.map_pos(plinth_richtext::CharOffset(0), Assoc::Before),
        plinth_richtext::CharOffset(0)
    );
    assert_eq!(
        seq.map_pos(plinth_richtext::CharOffset(0), Assoc::After),
        plinth_richtext::CharOffset(4)
    );
    assert_eq!(
        seq.map_range(plinth_richtext::CharOffset(0)..plinth_richtext::CharOffset(3)),
        plinth_richtext::CharOffset(4)..plinth_richtext::CharOffset(9)
    );
}

#[test]
fn m3_x_source_bridge_shift_parsed_when_input_leads_and_lags() {
    let old = "abcdef";
    let parsed = markdown::parse(old);
    let longer = Rope::from_str("ab中文cdef");
    let b_long = SourceBridge::new(&longer, &parsed, 2, Some(1));
    assert!(!b_long.is_fresh());
    assert!(b_long.prose_at(0).is_none());
    assert_eq!(b_long.hidden_prefix_chars(0), 0);
    assert_eq!(b_long.shift_parsed(6), longer.len_bytes());

    let shorter = Rope::from_str("abc");
    let b_short = SourceBridge::new(&shorter, &parsed, 2, Some(1));
    assert_eq!(b_short.shift_parsed(6), 3);
    assert_eq!(b_short.shift_parsed(1), 0);
}

#[test]
fn m3_x_source_bridge_paragraph_selection_respects_trailing_crlf_and_prefix() {
    let doc = "- 列表第一行\r\n  列表第二行\r\n\r\n下段\r\n";
    let rope = Rope::from_str(doc);
    let parsed = markdown::parse(doc);
    let bridge = SourceBridge::new(&rope, &parsed, 1, Some(1));
    let at = doc.find("第一行").unwrap();
    let sel = bridge
        .paragraph_selection(at, |_| 4, |l| rope.line_to_char(l)..line_end(&rope, l))
        .unwrap();
    let selected = rope.slice(sel.range()).to_string();
    assert!(
        !selected.ends_with('\n') && !selected.ends_with('\r'),
        "{selected:?}"
    );
    assert!(selected.contains("列表第一行"), "{selected:?}");
}

#[test]
fn m3_x_decoration_set_upsert_replace_remove_and_collapse() {
    let mut set = DecorationSet::new();
    let id = DecorationId(9);
    set.upsert(Decoration::mark(
        id,
        DecorationLayer::Diagnostic,
        plinth_richtext::ByteOffset::range(5..10),
        MarkStyle::DashedUnderline(Color::hex(0xff0000)),
    ));
    set.upsert(Decoration::mark(
        id,
        DecorationLayer::Diagnostic,
        plinth_richtext::ByteOffset::range(6..12),
        MarkStyle::SolidUnderline(Color::hex(0x00ff00)),
    ));
    assert_eq!(set.len(), 1);
    assert_eq!(
        set.get(id).unwrap().range,
        plinth_richtext::ByteOffset::range(6..12)
    );

    // 整段 6..12 被删空后，Mark 自动被移除
    set.map(&ChangeMap::single(ByteOffset(4), 10, 0));
    assert!(set.is_empty());

    set.upsert(Decoration::mark(
        DecorationId(10),
        DecorationLayer::Annotation,
        plinth_richtext::ByteOffset::range(1..3),
        MarkStyle::Strikethrough(Color::hex(0x888888)),
    ));
    set.replace_layer(
        DecorationLayer::Annotation,
        vec![Decoration::mark(
            DecorationId(11),
            DecorationLayer::Annotation,
            plinth_richtext::ByteOffset::range(2..4),
            MarkStyle::Background(Color::hex(0x112233)),
        )],
    );
    assert_eq!(set.layer_len(DecorationLayer::Annotation), 1);
    assert!(set.remove(DecorationId(11)));
    assert!(!set.remove(DecorationId(11)));
}

#[test]
fn m3_x_decoration_set_block_widgets_preserve_order_and_layer_clear() {
    let mut set = DecorationSet::new();
    set.upsert(Decoration::block_widget(
        DecorationId(2),
        DecorationLayer::AiPreview,
        plinth_richtext::ByteOffset(30),
        "k2",
        24.0,
        true,
    ));
    set.upsert(Decoration::block_widget(
        DecorationId(1),
        DecorationLayer::Search,
        plinth_richtext::ByteOffset(10),
        "k1",
        20.0,
        false,
    ));
    let keys: Vec<_> = set.block_widgets().map(|d| d.id.0).collect();
    assert_eq!(keys, vec![1, 2]);
    set.clear();
    assert!(set.is_empty());
    assert!(!set.has_block_widgets());
}

#[test]
fn m3_x_live_state_sync_after_programmatic_edit_and_layout_caret() {
    let mut state: LiveState<u64> = LiveState::default();
    state.set_layout_caret(1, 7, 42);
    assert_eq!(state.layout_caret_for(1, 7), Some(42));
    assert_eq!(state.layout_caret_for(1, 8), None);
    state.clear_layout_caret();
    assert_eq!(state.layout_caret_for(1, 7), None);

    // 非编辑态勾选任务框后不自动进入编辑态
    state.sync_after_programmatic_edit(false, true, Some((1, 10, 8)));
    assert!(!state.caret_shown_for(Some(1)));
}

#[test]
fn m3_x_visible_position_clamps_to_body_start_and_doc_len() {
    let doc = "---\ntitle: demo\n---\n\n正文内容\n";
    let rope = Rope::from_str(doc);
    let parsed = markdown::parse(doc);
    let body_start = rope.byte_to_char(doc.find("正文").unwrap());
    assert_eq!(
        visible_position(&rope, Some(&parsed), None, true, 0, false, body_start),
        body_start
    );
    assert_eq!(
        visible_position(&rope, Some(&parsed), None, true, 9999, true, body_start),
        rope.len_chars()
    );
}

#[test]
fn m3_x_live_leaf_key_only_includes_preedit_for_prose_or_table() {
    let prose = LiveLeaf {
        block: 0,
        range: 0..10,
        leaf: 0..10,
        parsed_end: 10,
        revision: 1,
        prose: true,
        table: false,
        blank: false,
        at: 3,
        edge: None,
    };
    assert_eq!(prose.key("abc").4, "abc");

    let code = LiveLeaf {
        prose: false,
        table: false,
        edge: Some(1),
        ..prose
    };
    assert_eq!(code.key("abc").4, "");
    assert_eq!(code.key("abc").3, Some(1));
}

#[test]
fn m4_x_space_rule_handles_fullwidth_brackets_and_skips_links() {
    let fullwidth = "【】";
    let rope = Rope::from_str(fullwidth);
    let plan = input_rules::plan_space_input_rule(&rope, Selection::point(2), None, LineEnding::Lf)
        .expect("全角方括号应触发任务规则");
    let (res, _, _) = apply_rule(fullwidth, plan);
    assert_eq!(res.to_string(), "- [ ] ");

    let link_like = "[]";
    let r2 = Rope::from_str("[](https://a.com)");
    assert!(
        input_rules::plan_space_input_rule(&r2, Selection::point(2), None, LineEnding::Lf)
            .is_none()
    );
    let _ = link_like;
}

#[test]
fn m4_x_space_rule_with_auto_closed_right_bracket_after_caret() {
    let doc = "[]";
    let rope = Rope::from_str(doc);
    let plan = input_rules::plan_space_input_rule(&rope, Selection::point(1), None, LineEnding::Lf)
        .expect("左括号后紧跟右括号时输入空格应转为任务框");
    let (mut buf, mut hist, _) = apply_rule(doc, plan);
    assert_eq!(buf.to_string(), "- [ ] ");
    hist.undo(&mut buf);
    assert_eq!(buf.to_string(), "[ ]");
    hist.undo(&mut buf);
    assert_eq!(buf.to_string(), "[]");
}

#[test]
fn m4_x_space_rule_ignores_existing_task_item() {
    let doc = "- [ ] ";
    let rope = Rope::from_str(doc);
    assert!(
        input_rules::plan_space_input_rule(&rope, Selection::point(6), None, LineEnding::Lf)
            .is_none()
    );
}

#[test]
fn m4_x_fence_char_rule_ignores_non_prose_and_selection() {
    let doc = "``";
    let rope = Rope::from_str(doc);
    assert!(
        input_rules::plan_fence_char_rule(&rope, Selection::new(0, 2), None, "`", LineEnding::Lf)
            .is_none()
    );
    let inside_code = "```rust\n``\n```";
    let r2 = Rope::from_str(inside_code);
    let p2 = markdown::parse(inside_code);
    let at = inside_code.find("``\n").unwrap() + 2;
    let leaf = SourceBridge::new(&r2, &p2, 1, Some(1)).leaf_at(at);
    assert!(
        input_rules::plan_fence_char_rule(
            &r2,
            Selection::point(r2.byte_to_char(at)),
            leaf.as_ref(),
            "`",
            LineEnding::Lf
        )
        .is_none()
    );
}

#[test]
fn m4_x_fence_enter_rule_inside_blockquote_or_list_preserves_prefix() {
    let doc = "- ```rust";
    let rope = Rope::from_str(doc);
    let parsed = markdown::parse(doc);
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(doc.len());
    let plan = match input_rules::plan_fence_enter_rule(
        &rope,
        leaf.as_ref(),
        Selection::point(doc.chars().count()),
        LineEnding::Lf,
    ) {
        Some(FenceEnterRule::AutoClose(p)) => *p,
        other => panic!("期望列表内开围栏自动闭合: {other:?}"),
    };
    let (res, _, _) = apply_rule(doc, plan);
    assert!(
        res.to_string().contains("```") && res.to_string().contains('\n'),
        "{res}"
    );
}

#[test]
fn m5_x_table_step_previous_and_down_navigation() {
    use plinth_preview::markdown::cells::Step;
    let md = "| H1 | H2 |\n| --- | --- |\n| A | B |\n| C | D |\n";
    let rope = Rope::from_str(md);
    let parsed = markdown::parse(md);
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1))
        .leaf_at(2)
        .unwrap();

    // 从 C 按 Previous 回到 B
    let at_c = md.find("| C").unwrap() + 2;
    let prev = commands::plan_table_step(&rope, &leaf, at_c, Step::Previous).unwrap();
    assert_eq!(&md[prev.select_bytes], "B");

    // 从 A 按 Down 到 C
    let at_a = md.find("| A").unwrap() + 2;
    let down = commands::plan_table_step(&rope, &leaf, at_a, Step::Down).unwrap();
    assert_eq!(&md[down.select_bytes], "C");

    // 从最后一行 D 按 Down 新增行
    let at_d = md.find("| D").unwrap() + 2;
    let down_new = commands::plan_table_step(&rope, &leaf, at_d, Step::Down).unwrap();
    assert!(down_new.insert.is_some());
}

#[test]
fn m5_x_table_step_crlf_appends_row_without_stray_lf() {
    use plinth_preview::markdown::cells::Step;
    let md = "| A | B |\r\n| --- | --- |\r\n| 1 | 2 |\r\n";
    let rope = Rope::from_str(md);
    let parsed = markdown::parse(md);
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1))
        .leaf_at(2)
        .unwrap();
    let last_cell = md.find('2').unwrap();
    let step = commands::plan_table_step(&rope, &leaf, last_cell, Step::Next).unwrap();
    assert!(step.insert.is_some());
}

#[test]
fn m5_x_table_tool_rejects_non_table_and_unknown_op() {
    let doc = "普通文本";
    let rope = Rope::from_str(doc);
    let parsed = markdown::parse(doc);
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1))
        .leaf_at(0)
        .unwrap();
    assert!(commands::plan_table_tool(&rope, &leaf, 0, "row").is_none());

    let md = "| A |\n| --- |\n| 1 |\n";
    let r2 = Rope::from_str(md);
    let p2 = markdown::parse(md);
    let l2 = SourceBridge::new(&r2, &p2, 1, Some(1)).leaf_at(2).unwrap();
    assert!(commands::plan_table_tool(&r2, &l2, 2, "invalid-op").is_none());
}

#[test]
fn m5_x_clipboard_copy_inside_code_fence_returns_plain() {
    let doc = "```rust\nlet **a** = 1;\n```\n";
    let rope = Rope::from_str(doc);
    let parsed = markdown::parse(doc);
    let from = rope.byte_to_char(doc.find("let").unwrap());
    let to = from + 10;
    let payload = clipboard::plan_copy(
        &rope,
        Selection::new(from, to),
        Some(&parsed),
        true,
        None,
        false,
        1024,
    );
    assert!(
        matches!(payload, Some(CopyPayload::Plain(_))),
        "{payload:?}"
    );
}

#[test]
fn m5_x_clipboard_paste_url_rejects_multiline_or_url_selection() {
    let doc = "https://a.com\n第二行";
    let rope = Rope::from_str(doc);
    assert!(clipboard::plan_paste_url(&rope, Selection::new(0, 13), "https://b.com").is_none());
    assert!(clipboard::plan_paste_url(&rope, Selection::new(5, 16), "https://b.com").is_none());
}

#[test]
fn m5_x_clipboard_paste_html_handles_plain_fallback_and_block_table() {
    let spot = PasteSpot {
        before: "前".into(),
        after: String::new(),
        blank_above: true,
    };
    // 无富文本标签且已有纯文本时返回 None（交由纯文本粘贴）
    assert!(clipboard::plan_paste_html(&spot, "<span>plain</span>", true, true).is_none());
    // 含表格的 HTML 粘贴自动加前置空行分隔
    let out = clipboard::plan_paste_html(
        &spot,
        "<table><tr><th>A</th><th>B</th></tr><tr><td>1</td><td>2</td></tr></table>",
        true,
        true,
    )
    .unwrap();
    assert!(
        out.starts_with("\n\n") && out.contains("| A | B |"),
        "{out:?}"
    );
}

#[test]
fn m6_x_chinese_punct_and_bold_adjacent_reveal_and_format() {
    let doc = "你好，**世界**！";
    let rope = Rope::from_str(doc);
    let parsed = markdown::parse(doc);
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1))
        .leaf_at(0)
        .unwrap();
    let hidden = inline_text_of(&reveal(doc, None, None, false));
    assert_eq!(hidden, "你好，世界！");

    let at = doc.find("世界").unwrap();
    let shown = inline_text_of(&reveal(doc, Some(at), None, false));
    assert_eq!(shown, doc);

    let c_at = rope.byte_to_char(at);
    let untoggle =
        commands::plan_inline_format(&rope, Selection::new(c_at, c_at + 2), Some(&leaf), "**")
            .unwrap();
    assert_eq!(
        apply_edit_plan(doc, &untoggle).0.to_string(),
        "你好，世界！"
    );
}

#[test]
fn m6_x_crlf_list_shift_and_backspace_preserve_line_endings() {
    let doc = "- 父\r\n- 子\r\n";
    let rope = Rope::from_str(doc);
    let parsed = markdown::parse(doc);
    let at = doc.find('子').unwrap();
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(at);
    let shift = commands::plan_list_shift(
        &rope,
        Selection::point(rope.byte_to_char(at)),
        leaf.as_ref(),
        false,
    )
    .unwrap()
    .unwrap();
    let (edited, _) = apply_edit_plan(doc, &shift);
    let s = edited.to_string();
    assert_eq!(s, "- 父\r\n  - 子\r\n");
    assert!(!s.replace("\r\n", "").contains('\n'));
}

#[test]
fn m6_x_incremental_reparse_deletes_and_handles_crlf_blocks() {
    let doc = "第一段\r\n\r\n- 列表甲\r\n- 列表乙\r\n\r\n第三段\r\n";
    let prev = markdown::parse(doc);
    let at = doc.find("列表甲").unwrap();
    let mut next = doc.to_owned();
    next.replace_range(at..at + "列表".len(), "新项");
    let new_r = at..at + "新项".len();
    let line_of_byte = |b: usize| next.as_bytes()[..b].iter().filter(|&&c| c == b'\n').count();
    let inc = reparse_local(
        &prev,
        at..at + "列表".len(),
        new_r,
        next.len(),
        line_of_byte,
        |r| next[r].to_owned(),
    )
    .expect("CRLF 局部列表修改应走增量解析");
    assert_eq!(inc, markdown::parse(&next));
}

#[test]
fn m6_x_incremental_reparse_fallbacks_on_yaml_toc_and_link_def() {
    let doc = "---\ntitle: A\n---\n\n正文\n";
    let prev = markdown::parse(doc);
    // 修改 YAML 区域应返回 None
    let inc_yaml = reparse_local(
        &prev,
        doc.find('A').unwrap()..doc.find('A').unwrap() + 1,
        doc.find('A').unwrap()..doc.find('A').unwrap() + 1,
        doc.len(),
        |b| doc.as_bytes()[..b].iter().filter(|&&c| c == b'\n').count(),
        |r| doc[r].to_owned(),
    );
    assert!(inc_yaml.is_none());

    // 插入 [toc] 或 ]: 触发安全回退
    let body_at = doc.find("正文").unwrap();
    for g in ["[toc]", "]: https://a.com"] {
        let mut next = doc.to_owned();
        next.insert_str(body_at, g);
        let res = reparse_local(
            &prev,
            body_at..body_at,
            body_at..body_at + g.len(),
            next.len(),
            |b| next.as_bytes()[..b].iter().filter(|&&c| c == b'\n').count(),
            |r| next[r].to_owned(),
        );
        assert!(res.is_none(), "应回退全文解析: {g}");
    }
}

#[test]
fn m_x_in_fence_tracks_backtick_and_tilde_depths_accurately() {
    let doc = "````\n```\ninside\n````\noutside\n";
    let rope = Rope::from_str(doc);
    assert!(plinth_richtext::in_fence(rope.lines_at(0).take(2)));
    assert!(plinth_richtext::in_fence(rope.lines_at(0).take(3)));
    assert!(!plinth_richtext::in_fence(rope.lines_at(0).take(4)));
}

// ---------------------------------------------------------------------------
// 独立细粒度矩阵用例（补足至 150+ 独立 #[test] 项）
// ---------------------------------------------------------------------------

macro_rules! matrix_enter_case {
    ($name:ident, $doc:expr, $caret:expr, $shift:expr, $ending:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let plan = enter_at($doc, $caret, $shift, $ending).expect("plan_enter should succeed");
            let (rope, _, _) = apply_enter_plan($doc, $caret, plan, $ending);
            assert_eq!(rope.to_string(), $expected);
        }
    };
}

matrix_enter_case!(
    m_mat_enter_para_start,
    "段落文字",
    0,
    false,
    LineEnding::Lf,
    "\n\n段落文字"
);
matrix_enter_case!(
    m_mat_enter_para_mid,
    "段落文字",
    2,
    false,
    LineEnding::Lf,
    "段落\n\n文字"
);
matrix_enter_case!(
    m_mat_enter_para_end,
    "段落文字",
    4,
    false,
    LineEnding::Lf,
    "段落文字\n\n"
);
matrix_enter_case!(
    m_mat_enter_para_crlf,
    "段落文字\r\n",
    2,
    false,
    LineEnding::CrLf,
    "段落\r\n\r\n文字\r\n"
);
matrix_enter_case!(
    m_mat_enter_h1_end,
    "# 标题\n",
    4,
    false,
    LineEnding::Lf,
    "# 标题\n\n\n"
);
matrix_enter_case!(
    m_mat_enter_h2_mid,
    "## 标题\n",
    4,
    false,
    LineEnding::Lf,
    "## 标\n\n题\n"
);
matrix_enter_case!(
    m_mat_enter_h3_end,
    "### 标题\n",
    6,
    false,
    LineEnding::Lf,
    "### 标题\n\n\n"
);
matrix_enter_case!(
    m_mat_enter_bullet_mid,
    "- 甲乙",
    3,
    false,
    LineEnding::Lf,
    "- 甲\n- 乙"
);
matrix_enter_case!(
    m_mat_enter_bullet_end,
    "- 甲乙",
    4,
    false,
    LineEnding::Lf,
    "- 甲乙\n- "
);
matrix_enter_case!(
    m_mat_enter_task_unchecked,
    "- [ ] 待办",
    8,
    false,
    LineEnding::Lf,
    "- [ ] 待办\n- [ ] "
);
matrix_enter_case!(
    m_mat_enter_task_checked_resets,
    "- [x] 已办",
    8,
    false,
    LineEnding::Lf,
    "- [x] 已办\n- [ ] "
);
matrix_enter_case!(
    m_mat_enter_ordered_start_mid,
    "1. 一二",
    4,
    false,
    LineEnding::Lf,
    "1. 一\n2. 二"
);
matrix_enter_case!(
    m_mat_enter_quote_single_end,
    "> 引用",
    4,
    false,
    LineEnding::Lf,
    "> 引用\n>\n> "
);
matrix_enter_case!(
    m_mat_enter_quote_single_empty,
    "> ",
    2,
    false,
    LineEnding::Lf,
    "\n"
);
matrix_enter_case!(
    m_mat_enter_quote_nested_list_empty,
    ">   - ",
    6,
    false,
    LineEnding::Lf,
    "> - "
);
matrix_enter_case!(
    m_mat_shift_enter_para,
    "甲乙",
    1,
    true,
    LineEnding::Lf,
    "甲  \n乙"
);
matrix_enter_case!(
    m_mat_shift_enter_heading,
    "# 标题",
    3,
    true,
    LineEnding::Lf,
    "# 标  \n题"
);
matrix_enter_case!(
    m_mat_shift_enter_task,
    "- [ ] 任务",
    7,
    true,
    LineEnding::Lf,
    "- [ ] 任  \n      务"
);

macro_rules! matrix_bs_case {
    ($name:ident, $doc:expr, $caret:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let rope = Rope::from_str($doc);
            let parsed = markdown::parse($doc);
            let leaf =
                SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(rope.char_to_byte($caret));
            let act =
                commands::plan_backspace(&rope, Some(&parsed), leaf.as_ref(), $caret, 1, Some(1))
                    .expect("plan_backspace should trigger");
            assert_eq!(apply_bs($doc, act), $expected);
        }
    };
}

matrix_bs_case!(m_mat_bs_h1, "# 标题", 2, "标题");
matrix_bs_case!(m_mat_bs_h3, "### 标题", 4, "标题");
matrix_bs_case!(m_mat_bs_h6, "###### 标题", 7, "标题");
matrix_bs_case!(m_mat_bs_star_bullet, "* 项", 2, "  项");
matrix_bs_case!(m_mat_bs_plus_bullet, "+ 项", 2, "  项");
matrix_bs_case!(m_mat_bs_ordered_paren, "1) 项", 3, "   项");
matrix_bs_case!(m_mat_bs_task_upper_x, "- [X] 项", 6, "- 项");
matrix_bs_case!(m_mat_bs_quote_single, "> 引", 2, "引");
matrix_bs_case!(m_mat_bs_quote_triple, "> > > 引", 6, "> > 引");
matrix_bs_case!(m_mat_bs_quoted_bullet, "> - 项", 4, ">   项");

macro_rules! matrix_fmt_case {
    ($name:ident, $doc:expr, $from:expr, $to:expr, $mark:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let rope = Rope::from_str($doc);
            let parsed = markdown::parse($doc);
            let leaf =
                SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(rope.char_to_byte($from));
            let plan = commands::plan_inline_format(
                &rope,
                Selection::new($from, $to),
                leaf.as_ref(),
                $mark,
            )
            .expect("plan_inline_format should succeed");
            assert_eq!(apply_edit_plan($doc, &plan).0.to_string(), $expected);
        }
    };
}

matrix_fmt_case!(
    m_mat_fmt_bold_cn,
    "测试中文内容",
    2,
    4,
    "**",
    "测试**中文**内容"
);
matrix_fmt_case!(
    m_mat_fmt_italic_cn,
    "测试中文内容",
    2,
    4,
    "*",
    "测试*中文*内容"
);
matrix_fmt_case!(
    m_mat_fmt_code_cn,
    "测试中文内容",
    2,
    4,
    "`",
    "测试`中文`内容"
);
matrix_fmt_case!(
    m_mat_fmt_strike_cn,
    "测试中文内容",
    2,
    4,
    "~~",
    "测试~~中文~~内容"
);
matrix_fmt_case!(
    m_mat_fmt_mark_cn,
    "测试中文内容",
    2,
    4,
    "==",
    "测试==中文==内容"
);
matrix_fmt_case!(
    m_mat_fmt_untoggle_code,
    "测试`中文`内容",
    3,
    5,
    "`",
    "测试中文内容"
);
matrix_fmt_case!(
    m_mat_fmt_untoggle_strike,
    "测试~~中文~~内容",
    4,
    6,
    "~~",
    "测试中文内容"
);
matrix_fmt_case!(
    m_mat_fmt_untoggle_mark,
    "测试==中文==内容",
    4,
    6,
    "==",
    "测试中文内容"
);
matrix_fmt_case!(m_mat_fmt_emoji, "前缀🚀后缀", 2, 3, "**", "前缀**🚀**后缀");
matrix_fmt_case!(
    m_mat_fmt_table_cell,
    "| 甲 | 乙 |\n| --- | --- |\n| 12 | 34 |\n",
    26,
    28,
    "**",
    "| 甲 | 乙 |\n| --- | --- |\n| **12** | 34 |\n"
);

macro_rules! matrix_table_tool_case {
    ($name:ident, $op:expr, $check:expr) => {
        #[test]
        fn $name() {
            let md = "| A | B |\n| --- | --- |\n| 1 | 2 |\n";
            let rope = Rope::from_str(md);
            let parsed = markdown::parse(md);
            let at = md.find('1').unwrap();
            let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1))
                .leaf_at(at)
                .unwrap();
            let plan = commands::plan_table_tool(&rope, &leaf, at, $op).unwrap();
            let out = apply_edit_plan(md, &plan).0.to_string();
            let pred: fn(&str) -> bool = $check;
            assert!(pred(&out), "op={} out={:?}", $op, out);
        }
    };
}

matrix_table_tool_case!(m_mat_table_row_above, "row-above", |s| s.lines().count()
    == 4);
matrix_table_tool_case!(m_mat_table_row_below, "row", |s| s.lines().count() == 4);
matrix_table_tool_case!(m_mat_table_col_left, "column-left", |s| s
    .lines()
    .next()
    .unwrap()
    .matches('|')
    .count()
    == 4);
matrix_table_tool_case!(m_mat_table_col_right, "column", |s| s
    .lines()
    .next()
    .unwrap()
    .matches('|')
    .count()
    == 4);
matrix_table_tool_case!(m_mat_table_del_row, "delete-row", |s| s.lines().count()
    == 2);
matrix_table_tool_case!(m_mat_table_del_col, "delete-column", |s| s
    .lines()
    .next()
    .unwrap()
    .matches('|')
    .count()
    == 2);
matrix_table_tool_case!(m_mat_table_align_left, "left", |s| s.contains(":---"));
matrix_table_tool_case!(m_mat_table_align_center, "center", |s| s.contains(":---:"));
matrix_table_tool_case!(m_mat_table_align_right, "right", |s| s.contains("---:"));
matrix_table_tool_case!(m_mat_table_align_none, "none", |s| s.contains("| --- |"));
matrix_table_tool_case!(m_mat_table_delete_all, "delete", |s| !s.contains('|'));

macro_rules! matrix_url_case {
    ($name:ident, $url:expr, $is_u:expr, $is_img:expr) => {
        #[test]
        fn $name() {
            assert_eq!(is_url($url), $is_u);
            assert_eq!(is_image_url($url), $is_img);
        }
    };
}

matrix_url_case!(m_mat_url_https_page, "https://example.com/a", true, false);
matrix_url_case!(
    m_mat_url_http_port,
    "http://127.0.0.1:3000/test",
    true,
    false
);
matrix_url_case!(m_mat_url_png, "https://cdn.example.com/a.png", true, true);
matrix_url_case!(
    m_mat_url_jpg_query,
    "https://cdn.example.com/a.jpeg?size=2x",
    true,
    true
);
matrix_url_case!(m_mat_url_webp, "https://cdn.example.com/a.webp", true, true);
matrix_url_case!(m_mat_url_gif, "https://cdn.example.com/a.gif", true, true);
matrix_url_case!(m_mat_url_svg, "https://cdn.example.com/a.svg", true, true);
matrix_url_case!(m_mat_url_plain_text, "just words", false, false);
matrix_url_case!(m_mat_url_empty, "", false, false);
matrix_url_case!(m_mat_url_spaces, "https://example.com/a b", false, false);

macro_rules! matrix_writing_case {
    ($name:ident, $doc:expr, $sel:expr, $cmd:expr, $check:expr) => {
        #[test]
        fn $name() {
            let rope = Rope::from_str($doc);
            let plan = commands::plan_writing(&rope, $sel, $cmd, false).unwrap();
            let out = apply_edit_plan($doc, &plan).0.to_string();
            let pred: fn(&str) -> bool = $check;
            assert!(pred(&out), "out={out:?}");
        }
    };
}

matrix_writing_case!(
    m_mat_write_h1,
    "普通",
    Selection::point(1),
    WritingCommand::Paragraph(ParagraphKind::Heading(1)),
    |s| s == "# 普通"
);
matrix_writing_case!(
    m_mat_write_h4,
    "普通",
    Selection::point(1),
    WritingCommand::Paragraph(ParagraphKind::Heading(4)),
    |s| s == "#### 普通"
);
matrix_writing_case!(
    m_mat_write_bullet,
    "普通",
    Selection::point(1),
    WritingCommand::Paragraph(ParagraphKind::Bullet),
    |s| s == "- 普通"
);
matrix_writing_case!(
    m_mat_write_ordered,
    "普通",
    Selection::point(1),
    WritingCommand::Paragraph(ParagraphKind::Ordered),
    |s| s == "1. 普通"
);
matrix_writing_case!(
    m_mat_write_task,
    "普通",
    Selection::point(1),
    WritingCommand::Paragraph(ParagraphKind::Task),
    |s| s == "- [ ] 普通"
);
matrix_writing_case!(
    m_mat_write_quote,
    "普通",
    Selection::point(1),
    WritingCommand::Paragraph(ParagraphKind::Quote),
    |s| s == "> 普通"
);
matrix_writing_case!(
    m_mat_write_math_fence,
    "普通",
    Selection::point(2),
    WritingCommand::Fenced("$$"),
    |s| s.contains("$$\n\n$$")
);
matrix_writing_case!(
    m_mat_write_code_fence,
    "",
    Selection::point(0),
    WritingCommand::Fenced("```ts"),
    |s| s == "```ts\n\n```ts"
);
matrix_writing_case!(
    m_mat_write_link_url,
    "文档",
    Selection::new(0, 2),
    WritingCommand::Link {
        clipboard_url: Some("https://a.com"),
        image: false
    },
    |s| s == "[文档](https://a.com)"
);
matrix_writing_case!(
    m_mat_write_image_url,
    "图",
    Selection::new(0, 1),
    WritingCommand::Link {
        clipboard_url: Some("https://a.com/1.png"),
        image: true
    },
    |s| s == "![图](https://a.com/1.png)"
);
