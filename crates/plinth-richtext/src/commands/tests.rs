use super::*;
use crate::paragraph::Kind as ParagraphKind;
use plinth_markdown as markdown;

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
    let next = plan_table_step(&rope, &leaf, caret, cells::Step::Next).unwrap();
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
    let apply_exit = |plan: EnterPlan| {
        assert_eq!(plan.paragraph_starts, [CharOffset(f_rope.len_chars() + 2)]);
        let tx = plan.into_transaction(&f_rope, Selection::point(10));
        apply_tx(&f_rope, &tx)
    };
    let leave = plan_leave_fenced(&f_rope, &fence, false).expect("已闭合围栏应支持 ⌘↩ 退出");
    assert_eq!(apply_exit(leave), "```rust\nlet x = 1;\n```\n\n");

    let append = plan_append_paragraph(&f_rope, Some(false), false, false)
        .expect("文末非正文块按 ↓ 应追加段落");
    assert_eq!(apply_exit(append), "```rust\nlet x = 1;\n```\n\n");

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

    let inserted = plan_table_op(
        Default::default(),
        &table_rope,
        0..md.len(),
        0,
        1,
        "insert-col:2",
    )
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

    let cleared = plan_clear_cells(Default::default(), &table_rope, 0..md.len(), 0..=1, 1..=1)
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
fn writable_row_creation_follows_the_command_even_when_the_text_edits_match() {
    for (source, shift, expected) in [
        ("- 甲\n- |", false, Some(5)),
        ("1. 甲\n2. |", false, Some(6)),
        ("- [x] 甲\n- [ ] |", false, Some(9)),
        ("> 甲\n> |", false, Some(5)),
        ("甲|\n\n乙", false, Some(3)),
        ("甲\n\n|乙", false, Some(3)),
        ("甲|乙", false, None),
        ("甲|\n乙", false, None),
        // A trailing hard break reserves a continuation. A split with text on the right
        // already has a visible line and needs no session marker.
        ("甲|", true, Some(4)),
        ("甲|\n\n乙", true, Some(4)),
        ("甲|乙", true, None),
        ("- 甲|", false, None),
        ("- 甲\n  - |", false, None),
        ("> - 甲\n> - |", false, None),
        ("> > 甲\n> > |", false, None),
        ("> 甲|", false, None),
    ] {
        let caret = source[..source.find('|').unwrap()].chars().count();
        let text = source.replace('|', "");
        let rope = Rope::from_str(&text);
        let md = markdown::parse(&text);
        let leaf = SourceBridge::current(&rope, &md).leaf_at(rope.char_to_byte(caret));
        let plan = plan_enter(
            &rope,
            leaf.as_ref(),
            Selection::point(caret),
            None,
            shift,
            LineEnding::Lf,
        )
        .unwrap();
        assert_eq!(
            plan.paragraph_starts,
            expected.map(CharOffset).as_slice(),
            "{source}"
        );
    }
}

#[test]
fn m1_11_repeated_enter_and_backspace_at_paragraph_start_lf_and_crlf() {
    for (ending, eol) in [(LineEnding::Lf, "\n"), (LineEnding::CrLf, "\r\n")] {
        let mut doc = "甲 乙".to_owned();
        let mut caret = 2usize; // "甲 |乙"

        // Step 1: Enter splits paragraph into two paragraphs separated by 1 blank line.
        let rope = Rope::from_str(&doc);
        let parsed = markdown::parse(&doc);
        let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(rope.char_to_byte(caret));
        let enter1 = plan_enter(
            &rope,
            leaf.as_ref(),
            Selection::point(caret),
            None,
            false,
            ending,
        )
        .expect("step 1 enter");
        let tx1 = enter1.into_transaction(&rope, Selection::point(caret));
        doc = apply_tx(&rope, &tx1);
        caret = tx1.after.head;
        assert_eq!(doc, format!("甲 {eol}{eol}乙"));
        assert_eq!(
            caret,
            Rope::from_str(&doc).byte_to_char(doc.find('乙').unwrap())
        );

        // Step 2: Enter again at non-empty paragraph start adds only ONE newline.
        let rope = Rope::from_str(&doc);
        let parsed = markdown::parse(&doc);
        let leaf = SourceBridge::new(&rope, &parsed, 2, Some(2)).leaf_at(rope.char_to_byte(caret));
        let enter2 = plan_enter(
            &rope,
            leaf.as_ref(),
            Selection::point(caret),
            None,
            false,
            ending,
        )
        .expect("step 2 enter");
        let tx2 = enter2.into_transaction(&rope, Selection::point(caret));
        doc = apply_tx(&rope, &tx2);
        caret = tx2.after.head;
        assert_eq!(doc, format!("甲 {eol}{eol}{eol}乙"));
        assert_eq!(
            caret,
            Rope::from_str(&doc).byte_to_char(doc.find('乙').unwrap())
        );

        // Step 3: Backspace at paragraph start removes ONLY ONE extra blank line.
        let rope = Rope::from_str(&doc);
        let parsed = markdown::parse(&doc);
        let leaf = SourceBridge::new(&rope, &parsed, 3, Some(3)).leaf_at(rope.char_to_byte(caret));
        let bs1 = plan_backspace(&rope, Some(&parsed), leaf.as_ref(), caret, 3, Some(3))
            .expect("step 3 backspace");
        match bs1 {
            BackspaceAction::Replace {
                range,
                insert,
                caret: next_caret,
            } => {
                let mut r = rope.clone();
                r.remove(range.clone());
                r.insert(range.start, &insert);
                doc = r.to_string();
                caret = next_caret.unwrap_or(range.start);
            }
            other => panic!("expected Replace, got {other:?}"),
        }
        assert_eq!(doc, format!("甲 {eol}{eol}乙"));
        assert_eq!(
            caret,
            Rope::from_str(&doc).byte_to_char(doc.find('乙').unwrap())
        );

        // Step 4: Backspace with only 1 separator blank line merges the two paragraphs, preserving space.
        let rope = Rope::from_str(&doc);
        let parsed = markdown::parse(&doc);
        let leaf = SourceBridge::new(&rope, &parsed, 4, Some(4)).leaf_at(rope.char_to_byte(caret));
        let bs2 = plan_backspace(&rope, Some(&parsed), leaf.as_ref(), caret, 4, Some(4))
            .expect("step 4 backspace");
        match bs2 {
            BackspaceAction::Replace {
                range,
                insert,
                caret: next_caret,
            } => {
                let mut r = rope.clone();
                r.remove(range.clone());
                r.insert(range.start, &insert);
                doc = r.to_string();
                caret = next_caret.unwrap_or(range.start);
            }
            other => panic!("expected Replace, got {other:?}"),
        }
        assert_eq!(doc, "甲 乙");
        assert_eq!(caret, 2);
    }
}

fn apply_tx(rope: &Rope, tx: &plinth_core::Transaction) -> String {
    let mut r = rope.clone();
    for change in tx.changes.iter().rev() {
        let end = change.start + change.removed.chars().count();
        r.remove(change.start..end);
        r.insert(change.start, &change.inserted);
    }
    r.to_string()
}

#[test]
fn m8_7_table_paste_even_backslashes_do_not_add_extra_space() {
    let src = "| a | b |\n| --- | --- |\n|  | c |";
    let rope = Rope::from_str(src);
    let parsed = markdown::parse(src);
    let caret = rope.byte_to_char(src.find("|  |").unwrap() + 3);
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(rope.char_to_byte(caret));
    assert_eq!(
        plan_table_paste(&rope, leaf.as_ref(), Selection::point(caret), "foo\\\\"),
        Some("foo\\\\".to_owned())
    );
    assert_eq!(
        plan_table_paste(&rope, leaf.as_ref(), Selection::point(caret), "foo\\"),
        Some("foo\\ ".to_owned())
    );
}

#[test]
fn mid_list_enter_splits_with_both_blanks_and_backspace_collapses_in_one_step() {
    for (ending, eol) in [(LineEnding::Lf, "\n"), (LineEnding::CrLf, "\r\n")] {
        // 序列 A：- 一|\n- 二 -> Enter -> - 一\n- |\n- 二 -> Enter -> - 一\n\n|\n\n- 二 -> Backspace -> - 一|\n- 二
        let start = format!("- 一{eol}- 二");
        let caret0 = Rope::from_str(&start).byte_to_char(start.find(eol).unwrap());
        let rope = Rope::from_str(&start);
        let parsed = markdown::parse(&start);
        let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(rope.char_to_byte(caret0));
        let e1 = plan_enter(
            &rope,
            leaf.as_ref(),
            Selection::point(caret0),
            None,
            false,
            ending,
        )
        .expect("enter 1");
        let tx1 = e1.into_transaction(&rope, Selection::point(caret0));
        let doc1 = apply_tx(&rope, &tx1);
        assert_eq!(doc1, format!("- 一{eol}- {eol}- 二"));
        let caret1 = tx1.after.head;

        let rope = Rope::from_str(&doc1);
        let parsed = markdown::parse(&doc1);
        let leaf = SourceBridge::new(&rope, &parsed, 2, Some(2)).leaf_at(rope.char_to_byte(caret1));
        let e2 = plan_enter(
            &rope,
            leaf.as_ref(),
            Selection::point(caret1),
            None,
            false,
            ending,
        )
        .expect("enter 2");
        let tx2 = e2.into_transaction(&rope, Selection::point(caret1));
        let doc2 = apply_tx(&rope, &tx2);
        assert_eq!(doc2, format!("- 一{eol}{eol}{eol}{eol}- 二"));
        let caret2 = tx2.after.head;
        assert_eq!(caret2, caret0 + 2 * eol.len());

        let rope = Rope::from_str(&doc2);
        let parsed = markdown::parse(&doc2);
        let leaf = SourceBridge::new(&rope, &parsed, 3, Some(3)).leaf_at(rope.char_to_byte(caret2));
        let bs = plan_backspace(&rope, Some(&parsed), leaf.as_ref(), caret2, 3, Some(3))
            .expect("collapse split list");
        match bs {
            BackspaceAction::Replace {
                range,
                insert,
                caret: next_caret,
            } => {
                let mut r = rope.clone();
                r.remove(range.clone());
                r.insert(range.start, &insert);
                assert_eq!(r.to_string(), format!("- 一{eol}- 二"));
                assert_eq!(next_caret, Some(caret0));
            }
            other => panic!("expected Replace, got {other:?}"),
        }

        // 序列 B：先进入上一项正文，再一次性收回空段。
        let rope = Rope::from_str(&doc1);
        let parsed = markdown::parse(&doc1);
        let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(rope.char_to_byte(caret1));
        let bs1 = plan_backspace(&rope, Some(&parsed), leaf.as_ref(), caret1, 1, Some(1))
            .expect("strip bullet");
        let (doc_b1, caret_b1) = match bs1 {
            BackspaceAction::Replace {
                range,
                insert,
                caret: next_caret,
            } => {
                let mut r = rope.clone();
                r.remove(range.clone());
                r.insert(range.start, &insert);
                (r.to_string(), next_caret.unwrap_or(range.start))
            }
            other => panic!("expected Replace, got {other:?}"),
        };
        assert_eq!(doc_b1, format!("- 一{eol}{eol}  {eol}- 二"));
        assert_eq!(caret_b1, caret0 + 2 * eol.len() + 2);

        let rope = Rope::from_str(&doc_b1);
        let parsed = markdown::parse(&doc_b1);
        let leaf =
            SourceBridge::new(&rope, &parsed, 2, Some(2)).leaf_at(rope.char_to_byte(caret_b1));
        let bs2 = plan_backspace(&rope, Some(&parsed), leaf.as_ref(), caret_b1, 2, Some(2))
            .expect("remove single intra-list blank");
        match bs2 {
            BackspaceAction::Replace {
                range,
                insert,
                caret: next_caret,
            } => {
                let mut r = rope.clone();
                r.remove(range.clone());
                r.insert(range.start, &insert);
                assert_eq!(r.to_string(), format!("- 一{eol}- 二"));
                assert_eq!(next_caret, Some(caret0));
            }
            other => panic!("expected Replace, got {other:?}"),
        }
    }
}

#[test]
fn enter_splits_faithfully_at_caret_around_closing_inline_syntax() {
    let cases = [
        (
            "  - `信息/待处理/`：`status: Todo`|",
            "  - `信息/待处理/`：`status: Todo`\n  - ",
        ),
        (
            "  - `信息/待处理/`：`status: Todo|`",
            "  - `信息/待处理/`：`status: Todo\n  - `",
        ),
        ("**加粗**|", "**加粗**\n\n"),
        ("**加粗|**", "**加粗\n\n**"),
        ("[说明](a.md)|", "[说明](a.md)\n\n"),
        ("[说明|](a.md)", "[说明\n\n](a.md)"),
    ];
    for (with_caret, expected) in cases {
        let caret_byte = with_caret.find('|').unwrap();
        let src = with_caret.replace('|', "");
        let rope = Rope::from_str(&src);
        let caret = rope.byte_to_char(caret_byte);
        let parsed = markdown::parse(&src);
        let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(caret_byte);
        let plan = plan_enter(
            &rope,
            leaf.as_ref(),
            Selection::point(caret),
            None,
            false,
            LineEnding::Lf,
        )
        .expect("plan_enter");
        let tx = plan.into_transaction(&rope, Selection::point(caret));
        let got = apply_tx(&rope, &tx);
        assert_eq!(got, expected, "input: {with_caret:?}");
    }
}

#[test]
fn nested_empty_list_backspace_opens_then_retracts_an_item_paragraph() {
    let run_bs = |doc: &str, caret: usize, rev: u64| {
        let rope = Rope::from_str(doc);
        let parsed = markdown::parse(doc);
        let leaf =
            SourceBridge::new(&rope, &parsed, rev, Some(rev)).leaf_at(rope.char_to_byte(caret));
        let action = plan_backspace(&rope, Some(&parsed), leaf.as_ref(), caret, rev, Some(rev))
            .expect("plan_backspace");
        match action {
            BackspaceAction::Replace {
                range,
                insert,
                caret: next_caret,
            } => {
                let mut r = rope;
                r.remove(range.clone());
                r.insert(range.start, &insert);
                (
                    r.to_string(),
                    next_caret.unwrap_or(range.start + insert.chars().count()),
                )
            }
            other => panic!("expected Replace, got {other:?}"),
        }
    };

    // 无序子列表中间：一次退格回到上一子项内另起一段，再退格回到上一子项末尾。
    let doc = "- 任务/\n  - 待处理\n  - \n  - 已完成";
    let caret0 = doc.find("  - 已完成").unwrap() - 1; // "  - |" 处字符偏移（前段含中文，需用 byte_to_char）
    let rope0 = Rope::from_str(doc);
    let caret0 = rope0.byte_to_char(caret0);
    let (doc1, caret1) = run_bs(doc, caret0, 1);
    assert_eq!(doc1, "- 任务/\n  - 待处理\n\n    \n  - 已完成");
    let (doc2, caret2) = run_bs(&doc1, caret1, 2);
    assert_eq!(doc2, "- 任务/\n  - 待处理\n  - 已完成");
    let expected_caret = Rope::from_str(&doc2).byte_to_char(doc2.find("\n  - 已完成").unwrap());
    assert_eq!(caret2, expected_caret);

    // 有序子列表中间：一次退格去掉 "   2. " 并重排兄弟项 "3." -> "2."。
    let ord = "1. 第一项\n   1. 子1\n   2. \n   3. 子2";
    let ord_caret = Rope::from_str(ord).byte_to_char(ord.find("\n   3. 子2").unwrap());
    let (ord1, _) = run_bs(ord, ord_caret, 1);
    assert_eq!(ord1, "1. 第一项\n   1. 子1\n\n      \n   2. 子2");

    // 引用内嵌套列表：引用内的分隔行和正文行都保留引用前缀。
    let quoted = "> - 外\n>   - 内\n>   - \n>   - 后";
    let q_caret = Rope::from_str(quoted).byte_to_char(quoted.find("\n>   - 后").unwrap());
    let (q1, _) = run_bs(quoted, q_caret, 1);
    assert_eq!(q1, "> - 外\n>   - 内\n>\n>     \n>   - 后");
}

#[test]
fn non_empty_list_item_backspace_merges_into_prev_item_and_strips_cleanly_at_start() {
    let run_bs = |doc: &str, caret_marker_pos: usize| {
        let rope = Rope::from_str(doc);
        let parsed = markdown::parse(doc);
        let caret = rope.byte_to_char(caret_marker_pos);
        let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(caret_marker_pos);
        let action = plan_backspace(&rope, Some(&parsed), leaf.as_ref(), caret, 1, Some(1))
            .expect("plan_backspace");
        match action {
            BackspaceAction::Replace {
                range,
                insert,
                caret: next_caret,
            } => {
                let mut r = rope;
                r.remove(range.clone());
                r.insert(range.start, &insert);
                let out_caret = next_caret.unwrap_or(range.start + insert.chars().count());
                let mut out = r.to_string();
                let byte = r.char_to_byte(out_caret);
                out.insert(byte, '|');
                out
            }
            other => panic!("expected Replace, got {other:?}"),
        }
    };

    // 1. 拆分闭合反引号后的非空列表项退格：一步合并回上一项，不留缩进续行。
    let split =
        "- 任务/\n  - `任务/待处理/`：`status: Todo\n  - `\n  - `任务/已完成/`：`status: Done`\n";
    let pos = split.find("\n  - `\n").unwrap() + "\n  - ".len();
    assert_eq!(
        run_bs(split, pos),
        "- 任务/\n  - `任务/待处理/`：`status: Todo|`\n  - `任务/已完成/`：`status: Done`\n"
    );

    // 2. 有序列表非空项合并并重排后续编号。
    let ordered = "1. 一\n2. 二\n3. 三\n";
    let pos = ordered.find("2. 二").unwrap() + "2. ".len();
    assert_eq!(run_bs(ordered, pos), "1. 一|二\n2. 三\n");

    // 3. CRLF 换行下合并。
    let crlf = "  - foo\r\n  - bar\r\n";
    let pos = crlf.find("  - bar").unwrap() + "  - ".len();
    assert_eq!(run_bs(crlf, pos), "  - foo|bar\r\n");

    // 4. 空行之后的松散列表项退格：剥离缩进与记号，不残留前导空格。
    let loose = "- 甲\n\n  - 乙\n";
    let pos = loose.find("  - 乙").unwrap() + "  - ".len();
    assert_eq!(run_bs(loose, pos), "- 甲\n\n|乙\n");

    // 5. 引用内同层级列表项退格合并。
    let quoted = "> - 甲\n> - 乙\n";
    let pos = quoted.find("> - 乙").unwrap() + "> - ".len();
    assert_eq!(run_bs(quoted, pos), "> - 甲|乙\n");

    for (src, expected) in [
        ("- A\n  - child\n- B", "- A\n  - child\n|B"),
        ("- A\n1. B", "- A\n|B"),
        ("- A\n+ B", "- A\n|B"),
        ("1. A\n2) B", "1. A\n|B"),
        ("- item\n***\nbody\n- B", "- item\n***\nbody\n|B"),
        ("- A\n  more\n- B", "- A\n  more|B"),
    ] {
        assert_eq!(run_bs(src, src.find('B').unwrap()), expected, "{src:?}");
    }

    // 6. 代码块之后紧跟的列表项退格：仅剥离记号，不并入闭围栏。
    let after_fence = "- 甲\n  ```\n  x\n  ```\n- 乙\n";
    let pos = after_fence.find("- 乙").unwrap() + "- ".len();
    assert_eq!(run_bs(after_fence, pos), "- 甲\n  ```\n  x\n  ```\n|乙\n");
}

/// 将 `¦` 处的字符选区和原文快照交给按键规划器，显式覆盖多字节及两种行尾。
fn at_caret(text: &str, check: impl Fn(&KeyContext<'_>)) {
    for ending in [LineEnding::Lf, LineEnding::CrLf] {
        let marked = text.replace('\n', ending.as_str());
        let (before, after) = marked.split_once('¦').unwrap();
        let text = format!("{before}{after}");
        let rope = Rope::from_str(&text);
        let parsed = markdown::parse(&text);
        let bridge = SourceBridge::current(&rope, &parsed);
        check(&KeyContext::new(
            bridge,
            Selection::point(before.chars().count()),
            ending,
        ));
    }
}

#[test]
fn backspace_keeps_math_on_the_opening_line() {
    at_caret("$$α+1\n¦$$", |ctx| {
        assert!(matches!(
            ctx.delete(false, DeleteOptions::default()).plan,
            Some(KeyPlan::Move(at)) if at == Selection::point("$$α+1".chars().count())
        ));
    });
    at_caret("$$\n¦$$", |ctx| {
        assert!(matches!(
            ctx.delete(false, DeleteOptions::default()).plan,
            Some(KeyPlan::Replace { insert, .. }) if insert.is_empty()
        ));
    });
}

#[test]
fn key_decision_distinguishes_fence_boundaries_and_literal_content() {
    at_caret("```rust¦\ncode\n```", |ctx| {
        assert!(ctx.enter(false, None).is_none())
    });
    at_caret("```rust¦", |ctx| {
        assert!(matches!(
            ctx.enter(false, None),
            Some(KeyPlan::Rule(_, None))
        ))
    });
    at_caret("```\n| 甲 | 乙 |¦\n```", |ctx| {
        for shift in [false, true] {
            assert!(matches!(ctx.enter(shift, None), Some(KeyPlan::Edit(_))));
        }
        assert!(matches!(
            ctx.tab(true, "  ", 2, true),
            Some(KeyPlan::Consume)
        ));
    });
    at_caret("```\n正文\n```¦", |ctx| {
        assert!(matches!(ctx.enter(false, None), Some(KeyPlan::Enter(_))))
    });
}

#[test]
fn key_decision_prioritizes_table_navigation_over_inline_escape() {
    at_caret("| 一 | 二 |\n| --- | --- |\n| **甲¦** | 乙 |", |ctx| {
        assert!(matches!(
            ctx.tab(false, "  ", 2, true),
            Some(KeyPlan::TableStep { .. })
        ));
        assert!(matches!(
            ctx.enter(false, None),
            Some(KeyPlan::TableStep { .. })
        ));
        let Some(KeyPlan::TableEdit(plan)) = ctx.enter(true, None) else {
            panic!("expected table break")
        };
        assert_eq!(plan.insert, "<br>");
    });
    at_caret("**甲¦**", |ctx| {
        assert!(ctx.tab(false, "  ", 2, false).is_none());
        assert!(
            matches!(ctx.tab(false, "  ", 2, true), Some(KeyPlan::Move(sel)) if sel == Selection::point(5))
        );
    });
}

#[test]
fn key_decision_uses_fence_completion_even_with_inline_pairing_disabled() {
    at_caret("``¦", |ctx| {
        for pair in [false, true] {
            assert!(matches!(
                ctx.delimiter('`', pair),
                Some(KeyPlan::Rule(_, None))
            ));
        }
    });
    at_caret("甲 ¦", |ctx| assert!(ctx.delimiter('*', false).is_none()));
}

#[test]
fn key_decision_protects_boundaries_before_inline_deletion() {
    let seamless = || DeleteOptions {
        seamless: Some(Default::default()),
        ..Default::default()
    };
    for (text, forward) in [("```\n中¦\n```", true), ("```\n¦中\n```", false)] {
        at_caret(text, |ctx| {
            let decision = ctx.delete(forward, seamless());
            assert!(matches!(decision.plan, Some(KeyPlan::Consume)));
            assert!(!decision.clear_inline);
        });
    }
    for ending in [LineEnding::Lf, LineEnding::CrLf] {
        let text = format!("甲{0}{0}", ending.as_str());
        let rope = Rope::from_str(&text);
        let head = rope.len_chars();
        let parsed = markdown::parse(&text);
        let ctx = KeyContext::new(
            SourceBridge::current(&rope, &parsed),
            Selection::point(head),
            ending,
        );
        let options = || DeleteOptions {
            empty_paragraph: Some(ParagraphRetraction {
                inserted: CharOffset::range(1..head),
                restore: Selection::point(1),
            }),
            ..seamless()
        };
        let guarded = ctx.delete(
            false,
            DeleteOptions {
                body_start: Some(head),
                ..options()
            },
        );
        assert!(matches!(guarded.plan, Some(KeyPlan::Consume)));
        let retract = ctx.delete(false, options());
        assert!(
            matches!(retract.plan, Some(KeyPlan::Retract(retract)) if retract.inserted == CharOffset::range(1..head) && retract.restore == Selection::point(1))
        );
        assert!(!retract.clear_inline);
        let forward = ctx.delete(true, options());
        assert!(forward.plan.is_none());
        assert!(forward.clear_inline);
    }
}

#[test]
fn key_decision_deletes_whole_images_in_both_directions_and_respects_selections() {
    for (text, forward) in [("甲¦![乙](a.png)丙", true), ("甲![乙](a.png)¦丙", false)] {
        at_caret(text, |ctx| {
            let decision = ctx.delete(forward, DeleteOptions::default());
            let Some(KeyPlan::Replace { range, insert, .. }) = decision.plan else {
                panic!("expected image deletion")
            };
            assert_eq!(
                CharOffset::raw_range(&range),
                1..1 + "![乙](a.png)".chars().count()
            );
            assert!(insert.is_empty());
        });
    }
    let rope = Rope::from_str("甲**乙");
    let ctx = KeyContext::unparsed(&rope, Selection::new(0, 2), LineEnding::Lf);
    for forward in [false, true] {
        assert!(
            ctx.delete(
                forward,
                DeleteOptions {
                    markdown_pair: true,
                    ..Default::default()
                }
            )
            .plan
            .is_none()
        );
    }
}

#[test]
fn key_decision_respects_independent_pair_settings_and_direction() {
    for (text, markdown_pair) in [("甲 *¦*", true), ("甲（¦）", false)] {
        at_caret(text, |ctx| {
            for enabled in [true, false] {
                let opts = || DeleteOptions {
                    markdown_pair: enabled == markdown_pair,
                    cjk_pair: enabled != markdown_pair,
                    ..Default::default()
                };
                assert_eq!(
                    matches!(ctx.delete(false, opts()).plan, Some(KeyPlan::Pair(_))),
                    enabled
                );
                assert!(!matches!(
                    ctx.delete(true, opts()).plan,
                    Some(KeyPlan::Pair(_))
                ));
            }
        });
    }
}

#[test]
fn key_decision_maps_stale_image_boundaries_after_multibyte_input() {
    let old = "前文 ![图](missing.png) 尾";
    let parsed = markdown::parse(old);
    let text = old.replace("前文", "前文中");
    let rope = Rope::from_str(&text);
    let start = "前文中 ".chars().count();
    let end = start + "![图](missing.png)".chars().count();
    for (forward, head) in [(true, start), (false, end)] {
        let bridge = SourceBridge::new(&rope, &parsed, 2, Some(1)).with_byte_changes(vec![(
            "前文".len(),
            0,
            "中".len(),
        )]);
        let ctx = KeyContext::new(bridge, Selection::point(head), LineEnding::Lf);
        let Some(KeyPlan::Replace { range, insert, .. }) =
            ctx.delete(forward, DeleteOptions::default()).plan
        else {
            panic!("expected the mapped image range")
        };
        assert_eq!(CharOffset::raw_range(&range), start..end);
        assert!(insert.is_empty());
    }
    // 尚无本篇解析时不能凭相似字节删图，正文回车仍可用。
    let ctx = KeyContext::unparsed(&rope, Selection::point(start), LineEnding::Lf);
    assert!(ctx.delete(true, DeleteOptions::default()).plan.is_none());
    assert!(matches!(ctx.enter(false, None), Some(KeyPlan::Enter(_))));
}

#[test]
fn blank_backspace_preserves_the_neighboring_separator_and_caret() {
    // Mapped list exits, loose list separators and prose deliberately have different ranges.
    for eol in ["\n", "\r\n"] {
        for (before, after) in [
            ("- 甲\n|\n- 乙", "- 甲|\n- 乙"),
            ("- 甲\n\n|\n- 乙", "- 甲|\n- 乙"),
            ("- 甲\n\n|\n\n- 乙", "- 甲|\n- 乙"),
            ("- 甲\n\n|\n\n\n- 乙", "- 甲\n|\n\n\n- 乙"),
            ("甲\n|\n乙", "甲|\n\n乙"),
            ("甲\n\n|\n乙", "甲|\n\n乙"),
            ("甲\n\n|\n\n乙", "甲|\n\n乙"),
            ("甲\n\n|", "甲|"),
        ] {
            let before = before.replace('\n', eol);
            let pos = before.find('|').unwrap();
            let text = before.replace('|', "");
            let mut rope = Rope::from_str(&text);
            let parsed = markdown::parse(&text);
            let leaf = SourceBridge::current(&rope, &parsed).leaf_at(pos);
            let action = plan_backspace(
                &rope,
                Some(&parsed),
                leaf.as_ref(),
                rope.byte_to_char(pos),
                1,
                Some(1),
            );
            let at = match action {
                Some(BackspaceAction::Replace {
                    range,
                    insert,
                    caret: Some(at),
                }) => {
                    assert!(insert.is_empty());
                    rope.remove(range);
                    at
                }
                Some(BackspaceAction::MoveCaret(at)) => at,
                other => panic!("{before:?} {other:?}"),
            };
            rope.insert(at, "|");
            assert_eq!(rope.to_string(), after.replace('\n', eol), "{before:?}");
        }
    }
}

#[test]
fn retract_spans_the_separator_after_the_caret_but_never_the_next_block() {
    for ending in [LineEnding::Lf, LineEnding::CrLf] {
        let prefix = "# 标题🚀";
        let nl = ending.as_str();
        let original = format!("{prefix}{nl}- 列表");
        let mut rope = Rope::from_str(&original);
        let md = markdown::parse(&original);
        let at = prefix.chars().count();
        let before = Selection::point(at);
        let ctx = KeyContext::new(SourceBridge::current(&rope, &md), before, ending);
        let Some(KeyPlan::Enter(plan)) = ctx.enter(false, None) else {
            panic!("expected paragraph")
        };
        let retract = plan.retract.clone().unwrap();
        assert_eq!(plan.paragraph_starts, [plan.caret]);
        assert_eq!(plan.caret, CharOffset(at + 2 * nl.chars().count()));
        let tx = plan.into_transaction(&rope, before);
        tx.apply(&mut rope);
        assert_eq!(rope, format!("{prefix}{}- 列表", nl.repeat(4)));
        assert_eq!(rope.slice(CharOffset::raw_range(&retract)), nl.repeat(3));
        rope.remove(CharOffset::raw_range(&retract));
        assert_eq!(rope, original);
    }
}

#[test]
fn setext_enter_uses_the_structural_end_and_keeps_the_undo_selection() {
    for eol in [LineEnding::Lf, LineEnding::CrLf] {
        let nl = eol.as_str();
        for (title, suffix) in [
            ("潮🌊\n===", "\n\n"),
            ("甲\n==", "\n\n"),
            ("乙\n-", "\n\n"),
            ("第一行\n第二行\n----  ", "\n\n"),
            ("> 题目\n> ===", "\n>\n> "),
        ] {
            let prefix = title.rsplit_once('\n').unwrap().0.replace('\n', nl);
            let title = title.replace('\n', nl);
            let mut rope = Rope::from_str(&title);
            let parsed = markdown::parse(&title);
            let before = Selection::point(prefix.chars().count());
            let ctx = KeyContext::new(SourceBridge::current(&rope, &parsed), before, eol);
            let Some(KeyPlan::Enter(plan)) = ctx.enter(false, None) else {
                panic!("missing enter for {title:?}");
            };
            assert_eq!(plan.replace.start.0, rope.len_chars(), "{title:?}");
            let tx = plan.into_transaction(&rope, before);
            assert_eq!(tx.before, before);
            tx.apply(&mut rope);
            assert_eq!(rope, format!("{title}{}", suffix.replace('\n', nl)));
        }
    }
}

#[test]
fn setext_detection_never_skips_unrelated_text_or_a_rule() {
    for input in [
        "## 甲¦\n---",
        "甲¦\n\n---",
        "甲¦乙\n===",
        "甲¦\n==文字",
        "甲¦\n乙\n---",
    ] {
        let (text, _) = input.split_once('¦').unwrap();
        at_caret(input, |ctx| {
            let Some(KeyPlan::Enter(plan)) = ctx.enter(false, None) else {
                panic!("missing enter for {input:?}");
            };
            assert_eq!(plan.replace.start.0, text.chars().count(), "{input:?}");
        });
    }
}

#[test]
fn quoted_table_steps_preserve_missing_cells_line_endings_and_undo() {
    for ending in [LineEnding::Lf, LineEnding::CrLf] {
        let eol = ending.as_str();
        let source = format!(
            "前文{eol}{eol}> > | A | B |{eol}> > |---|---|{eol}> > | 甲 |{eol}> > | x | 乙 |{eol}"
        );
        let mut rope = Rope::from_str(&source);
        let parsed = markdown::parse(&source);
        let at = source.find('乙').unwrap();
        let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1))
            .leaf_at(at)
            .unwrap();
        let short =
            plan_table_step(&rope, &leaf, source.find('甲').unwrap(), cells::Step::Next).unwrap();
        assert_eq!(short.missing_cell, Some((1, 1)));
        let missing = missing_table_cell(leaf.parse_options, &rope, &leaf.leaf, (1, 1)).unwrap();
        assert_eq!(
            apply_plan(&source, &missing.insert(&rope, "z")),
            source.replace("甲 |", "甲 | z |")
        );
        let next = plan_table_step(&rope, &leaf, at, cells::Step::Next).unwrap();
        let before = Selection::point(rope.byte_to_char(at));
        let (tx, after) = next.into_transaction(&rope, before, ending);
        let mut history = plinth_core::History::default();
        let tx = tx.unwrap();
        tx.apply(&mut rope);
        history.push(tx);
        assert_eq!(rope.to_string(), format!("{}> > |  |  |{eol}", source));
        assert_eq!(after, Selection::point(source.chars().count() + 6));
        assert_eq!(history.undo(&mut rope).unwrap().selection, before);
        assert_eq!(rope.to_string(), source);
    }
}

#[test]
fn unparsed_block_context_guards_enter_shift_and_backspace() {
    let inside = "```\n- item";
    let rope = Rope::from_str(inside);
    let end = rope.len_chars();
    assert!(
        plan_enter(
            &rope,
            None,
            Selection::point(end),
            None,
            false,
            LineEnding::Lf
        )
        .is_none()
    );
    assert!(plan_list_shift(&rope, Selection::point(end), None, false).is_none());
    assert!(plan_backspace(&rope, None, None, end, 1, None).is_none());

    let fm = "---\ntitle: demo\n- item\n---";
    let fm_rope = Rope::from_str(fm);
    let fm_at = fm_rope.byte_to_char(fm.find("- item").unwrap() + "- item".len());
    assert!(
        plan_enter(
            &fm_rope,
            None,
            Selection::point(fm_at),
            None,
            false,
            LineEnding::Lf
        )
        .is_none()
    );
    assert!(plan_list_shift(&fm_rope, Selection::point(fm_at), None, false).is_none());

    let closed = "```\n正文\n```";
    let closed_rope = Rope::from_str(closed);
    let closed_end = closed_rope.len_chars();
    assert!(
        plan_enter(
            &closed_rope,
            None,
            Selection::point(closed_end),
            None,
            false,
            LineEnding::Lf
        )
        .is_some()
    );
}

#[test]
fn list_shift_handles_multiline_digit_width_quoted_fence_and_crlf() {
    let run_shift = |doc: &str, sel_text: &str, outdent: bool, ending: LineEnding| {
        let rope = Rope::from_str(doc);
        let parsed = markdown::parse(doc);
        let a_byte = doc.find(sel_text).unwrap();
        let b_byte = a_byte + sel_text.len();
        let sel = Selection::new(rope.byte_to_char(a_byte), rope.byte_to_char(b_byte));
        let leaf = SourceBridge::current(&rope, &parsed).leaf_at(a_byte);
        let plan = plan_list_shift_in(&rope, sel, leaf.as_ref(), outdent, ending)
            .expect("should recognize list")
            .expect("should produce shift plan");
        (rope, plan)
    };

    // 1. 多行有序列表缩进并重编后续项。
    let ord = "1. a\n2. b\n3. c\n4. d\n";
    let (rope, plan) = run_shift(ord, "2. b\n3. c", false, LineEnding::Lf);
    assert_eq!(apply_plan(ord, &plan), "1. a\n   1. b\n   2. c\n2. d\n");
    assert!(!rope.slice(plan.replace).to_string().is_empty());

    // 2. 同时选中父子项不发生双重缩进。
    let nested = "- a\n- b\n  - c\n";
    let (_, plan) = run_shift(nested, "- b\n  - c", false, LineEnding::Lf);
    assert_eq!(apply_plan(nested, &plan), "- a\n  - b\n    - c\n");

    // 3. 有序列表 9. -> 10. 宽度变化时子项按 content_col 差值平移。
    let width = "9. nine\n   1. child\n      - grandchild\n";
    let (_, plan) = run_shift(width, "child", true, LineEnding::Lf);
    assert_eq!(
        apply_plan(width, &plan),
        "9. nine\n10. child\n    - grandchild\n"
    );

    // 4. 引用内围栏代码块包含行首 `>` 时整段一起缩进。
    let quoted_fence = "> - prev\n> - item\n>   ```\n>   > code\n>   ```\n";
    let (_, plan) = run_shift(quoted_fence, "item", false, LineEnding::Lf);
    assert_eq!(
        apply_plan(quoted_fence, &plan),
        "> - prev\n>   - item\n>     ```\n>     > code\n>     ```\n"
    );

    // 5. CRLF 文档下 insert 保持纯 LF，规范化应用后无 `\r\r\n` 且光标精确。
    let crlf_doc = "1. a\r\n2. b\r\n3. c\r\n";
    let (crlf_rope, plan) = run_shift(crlf_doc, "b", false, LineEnding::CrLf);
    assert!(!plan.insert.contains('\r'), "insert={:?}", plan.insert);
    let mut out = crlf_rope;
    out.remove(plan.replace.clone());
    out.insert(plan.replace.start, &plan.insert.replace('\n', "\r\n"));
    let got = out.to_string();
    assert_eq!(got, "1. a\r\n   1. b\r\n2. c\r\n");
    assert_eq!(out.char(plan.selection.head), '\r');
}

#[test]
fn seamless_backspace_delegates_lists_and_nested_quotes() {
    let apply_bs = |marked: &str, expected: &str| {
        let (before, after) = marked.split_once('¦').unwrap();
        let text = format!("{before}{after}");
        let mut rope = Rope::from_str(&text);
        let parsed = markdown::parse(&text);
        let caret = before.chars().count();
        let ctx = KeyContext::new(
            SourceBridge::current(&rope, &parsed),
            Selection::point(caret),
            LineEnding::Lf,
        );
        let decision = ctx.delete(
            false,
            DeleteOptions {
                seamless: Some(Default::default()),
                ..Default::default()
            },
        );
        match decision.plan {
            Some(KeyPlan::Replace { range, insert, .. }) => {
                rope.remove(CharOffset::raw_range(&range));
                rope.insert(range.start.0, &insert);
            }
            Some(KeyPlan::Inline(plan)) => {
                rope.remove(plan.replace.clone());
                rope.insert(plan.replace.start, &plan.insert);
            }
            other => panic!("unexpected plan for {marked:?}: {other:?}"),
        }
        assert_eq!(rope.to_string(), expected, "input={marked:?}");
    };

    apply_bs("- [ ] ¦todo", "- todo");
    apply_bs("- 计划\n- ¦", "- 计划\n\n  ");
    apply_bs("- 计划\n\n  ¦", "- 计划");
    apply_bs("1. a\n2. ¦b\n3. c", "1. ab\n2. c");
    apply_bs("> - ¦item", "> item");
    apply_bs("> > ¦quote", "> quote");
    apply_bs("- item\n    > ¦quote", "- item\n    quote");
}

#[test]
fn review_regressions_tab_children_anchors_fences_and_writing_clamps() {
    let run_shift = |doc: &str, needle: &str, outdent: bool| {
        let rope = Rope::from_str(doc);
        let at = doc.find(needle).unwrap();
        let sel = Selection::point(rope.byte_to_char(at));
        let plan = plan_list_shift_in(&rope, sel, None, outdent, LineEnding::Lf)
            .expect("should handle list")
            .expect("should produce edit");
        apply_plan(doc, &plan)
    };

    // Tab-indented child normalizes to spaces on indent and outdent.
    assert_eq!(
        run_shift("- a\n  - x\n  - b\n\t- c\n", "b", false),
        "- a\n  - x\n    - b\n      - c\n"
    );
    assert_eq!(
        run_shift("- a\n  - b\n  \t- c\n", "b", true),
        "- a\n- b\n  - c\n"
    );

    // Bullet item between ordered items does not poison removed_anchors.
    assert_eq!(
        run_shift("- top\n- bullet\n1. a\n2. b\n", "bullet", false),
        "- top\n  - bullet\n1. a\n2. b\n"
    );

    // Multi-line Shift+Tab renumbers unchanged sibling line `2. b` -> `3. b`.
    let multi = "1. a\n   1. a1\n   2. a2\n2. b\n3. c\n";
    let multi_rope = Rope::from_str(multi);
    let sel_start = multi_rope.byte_to_char(multi.find("2. a2").unwrap());
    let sel_end = multi_rope.byte_to_char(multi.find("2. b").unwrap() + 4);
    let multi_plan = plan_list_shift_in(
        &multi_rope,
        Selection::new(sel_start, sel_end),
        None,
        true,
        LineEnding::Lf,
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        apply_plan(multi, &multi_plan),
        "1. a\n   1. a1\n2. a2\n3. b\n4. c\n"
    );

    // Shifting a list item containing a fenced code block succeeds.
    let fenced_item = "- a\n- b\n  ```\n  code\n  ```\n";
    let fi_rope = Rope::from_str(fenced_item);
    let fi_sel = Selection::new(
        fi_rope.byte_to_char(fenced_item.find("- b").unwrap()),
        fi_rope.byte_to_char(fenced_item.len() - 1),
    );
    let fi_plan = plan_list_shift_in(&fi_rope, fi_sel, None, false, LineEnding::Lf)
        .unwrap()
        .unwrap();
    assert_eq!(
        apply_plan(fenced_item, &fi_plan),
        "- a\n  - b\n    ```\n    code\n    ```\n"
    );

    // Selection ending at col 0 of next line stays at col 0.
    let map_doc = "- a\n- b\n  - child\n";
    let map_rope = Rope::from_str(map_doc);
    let m_sel = Selection::new(
        map_rope.byte_to_char(map_doc.find("- b").unwrap()),
        map_rope.byte_to_char(map_doc.find("  - child").unwrap()),
    );
    let m_plan = plan_list_shift_in(&map_rope, m_sel, None, false, LineEnding::Lf)
        .unwrap()
        .unwrap();
    assert_eq!(
        m_plan.selection.head,
        map_rope.byte_to_char(map_doc.find("  - child").unwrap()) + 2
    );

    // Multi-line plan_enter spanning a fenced code block returns None.
    let enter_doc = "para\n```\ncode\n```\n";
    let enter_rope = Rope::from_str(enter_doc);
    let enter_sel = Selection::new(0, enter_rope.byte_to_char(enter_doc.find("code").unwrap()));
    assert!(plan_enter(&enter_rope, None, enter_sel, None, false, LineEnding::Lf).is_none());

    // Bold on "- [ ] # tag" keeps "# tag" inside bold; bold on empty "- " does not wrap marker.
    let task_hash = Rope::from_str("- [ ] # tag");
    let th_plan = writing::plan_inline_format_in(
        &task_hash,
        Selection::new(0, task_hash.len_chars()),
        None,
        None,
        "**",
        false,
    )
    .unwrap();
    let mut th_buf = task_hash;
    th_buf.remove(th_plan.replace.clone());
    th_buf.insert(th_plan.replace.start, &th_plan.insert);
    assert_eq!(th_buf.to_string(), "- [ ] **# tag**");

    let empty_bullet = Rope::from_str("- ");
    let eb_plan = writing::plan_inline_format_in(
        &empty_bullet,
        Selection::new(0, 2),
        None,
        None,
        "**",
        false,
    )
    .unwrap();
    let mut eb_buf = empty_bullet;
    eb_buf.remove(eb_plan.replace.clone());
    eb_buf.insert(eb_plan.replace.start, &eb_plan.insert);
    assert_eq!(eb_buf.to_string(), "- ****");
}

#[test]
fn heading_input_only_accepts_real_item_prefixes() {
    for prefix in [
        "- ",
        "9) ",
        "> > - ",
        "1. 父\n   - ",
        "- [x] 甲\n\n  ",
        "> 10. 甲\n>\n>     ",
        "1. 父\n   - 甲\n\n     ",
        "- 甲\n\t",
    ] {
        for marks in ["", "#", "######"] {
            let rope = Rope::from_str(&format!("{prefix}{marks}"));
            assert_eq!(
                heading_input_start(&rope, rope.len_bytes()),
                Some(prefix.len()),
                "{rope:?}"
            );
        }
    }
    for text in [
        "  ",
        "    ",
        "    - ",
        "段落 ",
        "- [x] ",
        "- 甲\n\n ",
        "- 甲\n\n      ",
        "- 甲\n\n正文\n\n  ",
        "- 甲\n\n  ```\n  ",
        "- 甲\n\n  #######",
        "> - 甲\n>\n>  ",
        "> - 甲\n>\n  ",
        "- 甲\n\n  标签#",
    ] {
        let rope = Rope::from_str(text);
        assert_eq!(
            heading_input_start(&rope, rope.len_bytes()),
            None,
            "{text:?}"
        );
    }
}

#[test]
fn item_paragraph_transitions_follow_the_container_even_when_parse_is_stale() {
    for (input, backspace, expected) in [
        (
            "- 父\n\n  说明\n\n  |\n  - 子\n- 后",
            false,
            "- 父\n\n  说明\n\n  - 子\n- |\n- 后",
        ),
        (
            "1. 父\n   - 子\n   - |\n2. 后",
            false,
            "1. 父\n   - 子\n\n   |\n2. 后",
        ),
        (
            "1. 父\n   - 子\n   - |\n   - 同级\n2. 后",
            false,
            "1. 父\n   - 子\n   - 同级\n\n   |\n2. 后",
        ),
        (
            "9. 父\n   - 子\n\n   说明\n\n   |\n10. 后",
            false,
            "9. 父\n   - 子\n\n   说明\n\n10. |\n11. 后",
        ),
        (
            "> 9. 父\n>    - 子\n>    - |\n> 10. 后",
            false,
            "> 9. 父\n>    - 子\n>\n>    |\n> 10. 后",
        ),
        (
            "- 父  \n  说明\n- |\n  - 子\n    - 孙\n- 后",
            false,
            "- 父  \n  说明\n  - 子\n    - 孙\n\n|\n\n- 后",
        ),
        ("- 计划\n- |", true, "- 计划\n\n  |"),
        ("- 计划\n\n- |", true, "- 计划\n\n  |"),
        ("- 计划\n  - |", true, "- 计划\n\n  |"),
        ("- 计划\n\n  - |", true, "- 计划\n\n  |"),
        (
            "- 计划\n  - 子项\n    - |",
            true,
            "- 计划\n  - 子项\n\n    |",
        ),
        (
            "10. 计划\n    1. |\n11. 后",
            true,
            "10. 计划\n\n    |\n11. 后",
        ),
        ("> - 计划\n>   - |", true, "> - 计划\n>\n>   |"),
        ("- 计划\n  - 子项\n- |", true, "- 计划\n  - 子项\n\n  |"),
        ("- 计划\n  - 子项\n  - |", true, "- 计划\n  - 子项\n\n    |"),
        ("- 计划\n\n  说明|", false, "- 计划\n\n  说明\n\n  |"),
        ("- 计划\n\n  ## 标题|", false, "- 计划\n\n  ## 标题\n\n  |"),
        ("- 计划\n\n  ## 标题\n\n  |", true, "- 计划\n\n  ## 标题|"),
        (
            "- 计划\n  ***\n  说明|",
            false,
            "- 计划\n  ***\n  说明\n\n  |",
        ),
        ("- 计划\n\n  说明\n\n  |", false, "- 计划\n\n  说明\n\n- |"),
        ("- 计划  \n  换行|", false, "- 计划  \n  换行\n- |"),
        ("- 计划\n\n  第一|段", false, "- 计划\n\n  第一\n\n  |段"),
        ("9. 计划\n10. |\n11. 后", true, "9. 计划\n\n   |\n10. 后"),
        (
            "9. 计划\n\n   说明\n\n   |\n10. 后",
            false,
            "9. 计划\n\n   说明\n\n10. |\n11. 后",
        ),
        ("> - [x] 任务\n> - [ ] |", true, "> - [x] 任务\n>\n>   |"),
        (
            "> - [x] 任务\n>\n>   说明|",
            false,
            "> - [x] 任务\n>\n>   说明\n>\n>   |",
        ),
        (
            "> - [x] 任务\n>\n>   说明\n>\n>   |",
            false,
            "> - [x] 任务\n>\n>   说明\n>\n> - [ ] |",
        ),
        (
            "- 计划\n\n  说明\n  - 子项\n\n  总结|",
            false,
            "- 计划\n\n  说明\n  - 子项\n\n  总结\n\n  |",
        ),
        ("- 首项\n\n正文\n- |", true, "- 首项\n\n正文\n|"),
        ("- 首项\n+ |", true, "- 首项\n|"),
        ("- 首项\n\n  说明\n\n  |", true, "- 首项\n\n  说明|"),
    ] {
        for eol in ["\n", "\r\n"] {
            let marked = input.replace('\n', eol);
            let byte = marked.find('|').unwrap();
            let mut rope = Rope::from_str(&marked.replace('|', ""));
            let caret = rope.byte_to_char(byte);
            let at = if backspace {
                let Some(BackspaceAction::Replace {
                    range,
                    insert,
                    caret,
                }) = plan_backspace(&rope, None, None, caret, 1, None)
                else {
                    panic!("backspace {marked:?}")
                };
                rope.remove(range.clone());
                rope.insert(range.start, &insert);
                caret.unwrap_or(range.start + insert.chars().count())
            } else {
                let sel = Selection::point(caret);
                let plan =
                    plan_enter(&rope, None, sel, None, false, LineEnding::detect(&rope)).unwrap();
                let tx = plan.into_transaction(&rope, sel);
                tx.apply(&mut rope);
                tx.after.head
            };
            rope.insert(at, "|");
            assert_eq!(rope.to_string(), expected.replace('\n', eol), "{marked:?}");
        }
    }
}

#[test]
fn item_paragraph_keeps_a_writable_line_and_undo_restores_numbering() {
    for ending in [LineEnding::Lf, LineEnding::CrLf] {
        let nl = ending.as_str();
        let original = format!("9. 计划{nl}10. {nl}11. 后项{nl}    - 子项");
        let mut rope = Rope::from_str(&original);
        let parsed = markdown::parse(&original);
        let at = line_end(&rope, 1);
        let point = Selection::point(at);
        let keys = KeyContext::new(SourceBridge::current(&rope, &parsed), point, ending);
        let Some(KeyPlan::Replace {
            range,
            insert,
            caret: Some(caret),
            paragraph_start: Some(start),
        }) = keys.delete(false, DeleteOptions::default()).plan
        else {
            panic!("empty sibling")
        };
        let range = CharOffset::raw_range(&range);
        let tx = Transaction::new(
            vec![Change {
                start: range.start,
                removed: rope.slice(range).to_string(),
                inserted: insert,
            }],
            point,
            Selection::point(caret.0),
            EditKind::Other,
        );
        tx.apply(&mut rope);
        let expected = format!("9. 计划{nl}{nl}   {nl}10. 后项{nl}    - 子项");
        assert_eq!(rope.to_string(), expected);
        assert_eq!(start.0, rope.line_to_char(2));
        assert_eq!(caret.0, start.0 + 3);
        let mut history = plinth_core::History::default();
        history.push(tx);
        assert!(history.undo(&mut rope).is_some());
        assert_eq!(rope.to_string(), original);
        assert!(history.redo(&mut rope).is_some());
        assert_eq!(rope.to_string(), expected);
        rope.insert(caret.0, "说明");
        let doc = markdown::parse(&rope.to_string());
        let [markdown::Block::List(_, items)] = doc.blocks.as_slice() else {
            panic!("list lost")
        };
        assert_eq!(items.len(), 2);
        assert!(matches!(&items[0].blocks[1], markdown::Block::Paragraph(p) if p.text == "说明"));
        assert!(matches!(&items[1].blocks[1], markdown::Block::List(..)));
    }
}

#[test]
fn container_exit_returns_to_the_owner_of_tables_and_fences() {
    for (parent, margin) in [
        ("- 计划\n\n", "  "),
        ("", "> "),
        ("> 1. 计划\n>\n", ">    "),
    ] {
        for crlf in [false, true] {
            for block in [
                "| A | B |\n|---|---|\n| 1 | 2 |",
                "~~~python\nif x:\n    pass\n~~~",
            ] {
                let table = block.starts_with('|');
                let before = format!(
                    "{parent}{margin}{}",
                    block.replace('\n', &format!("\n{margin}"))
                );
                let source = format!(
                    "{before}{}\n\n{margin}- 后文\n",
                    if table {
                        format!("\n{margin}|  |  |")
                    } else {
                        String::new()
                    }
                );
                let text = generated_text(source, crlf);
                let exit = if !table && margin == "> " { "" } else { margin };
                let expected = generated_text(
                    format!("{before}\n{}\n{exit}|\n\n{margin}- 后文\n", exit.trim_end()),
                    crlf,
                );
                let mut rope = Rope::from_str(&text);
                let parsed = markdown::parse(&text);
                let bridge = SourceBridge::current(&rope, &parsed);
                let byte = if table {
                    text.find("|  |").unwrap() + 2
                } else {
                    text.find("pass").unwrap()
                };
                let plan = if table {
                    let leaf = bridge.leaf_at(byte).unwrap();
                    plan_table_empty_last_row_exit(&rope, &leaf, byte, crlf)
                } else {
                    plan_leave_fenced(&rope, &bridge.fenced_at(byte).unwrap(), crlf)
                }
                .unwrap();
                let tx = plan.into_transaction(&rope, Selection::point(rope.byte_to_char(byte)));
                tx.apply(&mut rope);
                rope.insert(tx.after.head, "|");
                assert_eq!(rope.to_string(), expected, "{text:?}");
            }
        }
    }
}

#[test]
fn markdown_byte_changes_keep_item_enter_independent_of_partial_parse_progress() {
    for ending in [LineEnding::Lf, LineEnding::CrLf] {
        for quote in ["", "> ", "> > "] {
            for (marker, next, width) in [
                ("-", "-", 2),
                ("*", "*", 2),
                ("+", "+", 2),
                ("1.", "2.", 3),
                ("9)", "10)", 3),
                ("10.", "11.", 4),
                ("- [x]", "- [ ]", 2),
            ] {
                let nl = ending.as_str();
                let margin = format!("{quote}{}", " ".repeat(width));
                let start = format!("{quote}{marker} 准备{nl}{}{nl}{margin}", quote.trim_end());
                let tail = format!("{nl}{quote}{next} 验收{nl}");
                for extra in 0..=5 {
                    let prefix = format!("{start}{}", " ".repeat(extra));
                    check_item_enter_and_paste(&prefix, &tail, &margin, ending);
                }
            }
        }
    }
}

fn check_item_enter_and_paste(prefix: &str, tail: &str, margin: &str, ending: LineEnding) {
    use crate::clipboard::{plan_paste_list, plan_paste_text, prose_spot};
    let head = format!("{prefix}说明");
    let rope = Rope::from_str(&format!("{head}{tail}"));
    let sel = Selection::point(head.chars().count());
    let nl = ending.as_str();
    let blank = margin.trim_end();
    let expected = format!("{head}{nl}{blank}{nl}{margin}");
    for prior in [Some("说明"), Some("说"), Some(""), None] {
        let old = format!("{prefix}{}", prior.unwrap_or_default());
        let snapshot = markdown::parse(&format!("{old}{tail}"));
        let ctx = match prior {
            Some("说明") => KeyContext::new(SourceBridge::current(&rope, &snapshot), sel, ending),
            Some(_) => KeyContext::new(
                SourceBridge::new(&rope, &snapshot, 2, Some(1)).with_byte_changes(vec![(
                    old.len(),
                    0,
                    head.len() - old.len(),
                )]),
                sel,
                ending,
            ),
            None => KeyContext::unparsed(&rope, sel, ending),
        };
        let Some(KeyPlan::Enter(plan)) = ctx.enter(false, None) else {
            panic!("enter {prior:?} {head:?}");
        };
        let tx = plan.into_transaction(&rope, sel);
        let mut edited = rope.clone();
        tx.apply(&mut edited);
        assert_eq!(
            edited.to_string(),
            format!("{expected}{tail}"),
            "{prior:?} {head:?}"
        );
        assert_eq!(tx.after, Selection::point(expected.chars().count()));

        let parsed = markdown::parse(&edited.to_string());
        let (view, fresh) = match prior {
            Some("说明") => (Some(&parsed), true),
            Some(_) => (Some(&snapshot), false),
            None => (None, false),
        };
        let spot = prose_spot(&edited, tx.after, view, fresh).unwrap();
        for input in [
            "- 甲\n- 乙",
            "1. 甲\n2. 乙",
            "- [ ] 甲\n- [x] 乙",
            "甲\n乙",
            "甲\n\n乙",
        ] {
            let pasted = if let Some(plan) = plan_paste_list(tx.after, &spot, input) {
                assert_eq!(plan.replace_before, 0);
                plan.text
            } else {
                plan_paste_text(&edited, tx.after, &spot, input, true)
                    .unwrap_or_else(|| input.to_owned())
            };
            // 编辑器最后统一行尾。每一行的前缀必须已由粘贴计划给出。
            let expected = if input.contains("\n\n") {
                format!("甲\n{blank}\n{margin}乙")
            } else {
                input.replace('\n', &format!("\n{margin}"))
            };
            assert_eq!(pasted, expected, "{prior:?} {head:?} {input:?}");
        }
    }
}

#[test]
fn prose_tab_inserts_two_ideographic_spaces_regardless_of_source_indent() {
    for (source, indent) in [("中文", "  "), ("English", "    ")] {
        let mut rope = Rope::from_str(source);
        let parsed = markdown::parse(source);
        let ctx = KeyContext::new(
            SourceBridge::current(&rope, &parsed),
            Selection::point(0),
            LineEnding::Lf,
        );
        let Some(KeyPlan::Indent { tx, .. }) = ctx.tab(false, indent, 4, false) else {
            panic!("expected a paragraph indent");
        };
        tx.apply(&mut rope);
        assert_eq!(rope.to_string(), format!("　　{source}"));
        assert_eq!(tx.after, Selection::point(2));
    }
}

#[test]
fn list_indent_keeps_its_owner_between_large_unselected_rows() {
    for ending in [LineEnding::Lf, LineEnding::CrLf] {
        let intro = "文".repeat(24_000);
        let parts = |pad: &str| {
            format!("{intro}\n\n> 10. 工具\n>\n>     {pad}说明一\n>\n>     {pad}说明二\n> 11. 邻项{intro}")
                .replace('\n', ending.as_str())
        };
        let source = parts("");
        let want = parts("　");
        let rope = Rope::from_str(&source);
        let a = rope.byte_to_char(source.find("说明一").unwrap());
        let b = rope.byte_to_char(source.find("说明二").unwrap()) + 3;
        let current = markdown::parse(&source);
        let stale = markdown::parse(&source.replace("10. 工具", "9. 工具"));
        for sel in [Selection::new(a, b), Selection::new(b, a)] {
            for ctx in [
                KeyContext::new(SourceBridge::current(&rope, &current), sel, ending),
                KeyContext::new(SourceBridge::new(&rope, &stale, 2, Some(1)), sel, ending),
                KeyContext::unparsed(&rope, sel, ending),
            ] {
                let Some(KeyPlan::Indent { tx, .. }) = ctx.tab(false, "  ", 2, false) else {
                    panic!("missing indent {sel:?} {ending:?}")
                };
                let mut edited = rope.clone();
                tx.apply(&mut edited);
                assert!(
                    edited == want,
                    "unexpected paragraph indentation {sel:?} {ending:?}"
                );
                assert_eq!(tx.before, sel);
                assert_eq!(tx.after.anchor > tx.after.head, sel.anchor > sel.head);
            }
        }
    }
}

#[test]
fn list_indent_stale_table_does_not_capture_prose_above_its_header() {
    let source = "> 9. 工具\n>\n>    甲\n>\n>    | 乙 |\n>    | --- |\n>    | 格 |\n> 10. 邻项";
    let rope = Rope::from_str(source);
    let current = markdown::parse(source);
    let stale = markdown::parse(&source.replace('甲', ""));
    let a = rope.byte_to_char(source.find('甲').unwrap());
    let b = rope.byte_to_char(source.find('乙').unwrap()) + 1;
    for sel in [Selection::new(a, b), Selection::new(b, a)] {
        for bridge in [
            SourceBridge::current(&rope, &current),
            SourceBridge::new(&rope, &stale, 2, Some(1)),
        ] {
            let ctx = KeyContext::new(bridge, sel, LineEnding::Lf);
            let plan = ctx.tab(false, "  ", 2, false);
            let Some(KeyPlan::Indent { tx, .. }) = plan else {
                panic!("expected a prose indent, got {plan:?} at {sel:?}");
            };
            let mut result = rope.clone();
            tx.apply(&mut result);
            assert_eq!(result.to_string(), source.replace('甲', "　甲"));
            assert_eq!(tx.before, sel);
            assert_eq!(tx.after.anchor > tx.after.head, sel.anchor > sel.head);
        }
    }
}

#[test]
fn list_indent_stale_table_outside_the_window_does_not_become_prose() {
    let source = format!(
        "| 列 |\n| --- |\n{}| 甲 |\n| 乙 |",
        "| 旧行 |\n".repeat(enter::LOOKBACK + 1)
    );
    let rope = Rope::from_str(&source);
    let stale = markdown::parse(&source.replace('甲', ""));
    let a = rope.byte_to_char(source.find('甲').unwrap());
    let b = rope.byte_to_char(source.find('乙').unwrap()) + 1;
    for sel in [Selection::new(a, b), Selection::new(b, a)] {
        let ctx = KeyContext::new(
            SourceBridge::new(&rope, &stale, 2, Some(1)),
            sel,
            LineEnding::Lf,
        );
        let plan = ctx.tab(false, "  ", 2, false);
        assert!(matches!(plan, Some(KeyPlan::Consume)), "{plan:?}");
    }
}

#[test]
fn list_indent_truncated_window_protects_code_and_unseen_owners() {
    for text in [
        format!(
            "```rs\n{}甲\n```\n\n乙",
            "一行\n".repeat(enter::LOOKBACK + 1)
        ),
        format!(
            "> - 工具\n{}>\n>   甲\n>\n>   乙",
            ">   一行\n".repeat(enter::LOOKBACK + 1)
        ),
    ] {
        let rope = Rope::from_str(&text);
        let stale = markdown::parse(&text.replace('甲', ""));
        let a = rope.byte_to_char(text.find('甲').unwrap());
        let b = rope.len_chars();
        for sel in [Selection::new(a, b), Selection::new(b, a)] {
            for ctx in [
                KeyContext::new(
                    SourceBridge::new(&rope, &stale, 2, Some(1)),
                    sel,
                    LineEnding::Lf,
                ),
                KeyContext::unparsed(&rope, sel, LineEnding::Lf),
            ] {
                for reverse in [false, true] {
                    let plan = ctx.tab(reverse, "  ", 2, false);
                    assert!(matches!(plan, Some(KeyPlan::Consume)), "{sel:?} {plan:?}");
                }
            }
        }
    }
}

#[test]
fn outdenting_a_root_must_not_promote_its_literal_or_real_children_alone() {
    for end in [LineEnding::Lf, LineEnding::CrLf] {
        let eol = if end == LineEnding::Lf { "\n" } else { "\r\n" };
        for source in [
            "- 开头\n  ```\n  - 代码\n  ```\n- 尾项",
            "- 开头\n  ~~~text\n  1. 代码\n  ~~~~~\n- 尾项",
            "> - 开头\n>   - 子项\n>     - 孙项\n> - 尾项",
            "- 开头\n  - 子项\n    ```text\n    - 代码\n    ```\n- 尾项",
        ] {
            let source = source.replace('\n', eol);
            let rope = Rope::from_str(&source);
            let to = rope.len_chars();
            for selection in [Selection::new(0, to), Selection::new(to, 0)] {
                let got = plan_list_shift_in(&rope, selection, None, true, end);
                assert!(
                    matches!(got, Some(None)),
                    "root outdent changed {source:?} {got:?}"
                );
            }
        }
    }
}

#[test]
fn outdent_does_not_guess_a_hidden_parent_or_skip_a_level() {
    for middle in [
        "     说明\n".repeat(enter::LOOKBACK + 1),
        format!("     {}\n", "甲".repeat(24000)),
    ] {
        let doc = format!("1. 祖项\n   - 父项\n{middle}     - 子项\n2. 下一项");
        let rope = Rope::from_str(&doc);
        let at = rope.byte_to_char(doc.find("子项").unwrap());
        let current = markdown::parse(&doc);
        let stale = markdown::parse(&doc.replace("子项", ""));
        let caret = Selection::point(at);
        for ctx in [
            KeyContext::unparsed(&rope, caret, LineEnding::Lf),
            KeyContext::new(
                SourceBridge::new(&rope, &stale, 5, Some(4)),
                caret,
                LineEnding::Lf,
            ),
            KeyContext::new(
                SourceBridge::current(&rope, &current),
                caret,
                LineEnding::Lf,
            ),
        ] {
            let outcome = ctx.tab(true, "  ", 2, false);
            assert!(matches!(outcome, Some(KeyPlan::Consume)), "{outcome:?}");
        }
        let doc = format!("{middle}1. 祖项\n   - 父项\n     - 子项\n2. 下一项");
        let rope = Rope::from_str(&doc);
        let at = rope.byte_to_char(doc.find("子项").unwrap());
        let ctx = KeyContext::unparsed(&rope, Selection::point(at), LineEnding::Lf);
        assert!(matches!(
            ctx.tab(true, "  ", 2, false),
            Some(KeyPlan::Edit(_))
        ));
    }
}

#[test]
fn unknown_item_owner_limits_enter_and_backspace_to_plain_input() {
    let text = format!(
        "1. 祖项\n   - 父项\n{}     - ",
        "     说明\n".repeat(enter::LOOKBACK + 2)
    );
    let rope = Rope::from_str(&text);
    let caret = Selection::point(rope.len_chars());
    let md = markdown::parse(&text);
    for ctx in [
        KeyContext::unparsed(&rope, caret, LineEnding::Lf),
        KeyContext::new(SourceBridge::current(&rope, &md), caret, LineEnding::Lf),
    ] {
        let Some(KeyPlan::Enter(plan)) = ctx.enter(false, None) else {
            panic!("expected a literal break")
        };
        let mut result = rope.clone();
        plan.into_transaction(&rope, caret).apply(&mut result);
        assert_eq!(result.to_string().strip_prefix(&text), Some("\n     "));
    }
    assert!(plan_backspace(&rope, None, None, caret.head, 2, None).is_none());
}

#[test]
fn stale_prose_cannot_create_a_list_item_inside_a_new_protected_block() {
    let old = markdown::parse("abc\n- 甲\nxyz");
    for (head, tail) in [("```", "```"), ("~~~", "~~~"), ("---", "---"), ("$$", "$$")] {
        let text = format!("{head}\n- 甲\n{tail}");
        let rope = Rope::from_str(&text);
        let at = rope.line_to_char(1) + 3;
        let ctx = KeyContext::new(
            SourceBridge::new(&rope, &old, 2, Some(1)),
            Selection::point(at),
            LineEnding::Lf,
        );
        let action = ctx.enter(false, None);
        assert!(action.is_none(), "{head} {action:?}");
        let ctx = KeyContext::new(
            SourceBridge::new(&rope, &old, 2, Some(1)),
            Selection::point(at - 1),
            LineEnding::Lf,
        );
        let action = ctx.delete(false, DeleteOptions::default());
        assert!(action.plan.is_none(), "{head} {:?}", action.plan);
    }
}

#[test]
fn a_heading_draft_never_starts_inside_a_protected_block() {
    for text in [
        "```\n#\n```",
        "~~~\n#\n~~~",
        "---\n#\n---",
        "$$\n#\n$$",
        "> ```\n> #\n> ```",
    ] {
        let rope = Rope::from_str(text);
        let at = text.find('#').unwrap() + 1;
        assert_eq!(heading_input_start(&rope, at), None, "{text:?}");
    }
}

#[test]
fn a_list_path_uses_the_pre_edit_source_for_all_parse_timings() {
    for (eol, ending) in [("\n", LineEnding::Lf), ("\r\n", LineEnding::CrLf)] {
        let text="> 9. 准备\n>    - 工具\n>    - 资料\n>\n>      # 标题\n>\n>      说明\n> 10. 验收\n>     - 原有".replace('\n',eol);
        let rope = Rope::from_str(&text);
        let md = markdown::parse(&text);
        let stale = markdown::parse(&text.replace("资料", "旧").replace("说明", ""));
        for (anchor, part) in [
            ("标题", enter::ItemPart::Heading),
            ("说明", enter::ItemPart::Body),
        ] {
            let at = text.find(anchor).unwrap() + anchor.len();
            let s = Selection::point(rope.byte_to_char(at));
            for ctx in [
                KeyContext::unparsed(&rope, s, ending),
                KeyContext::new(SourceBridge::new(&rope, &stale, 7, Some(6)), s, ending),
                KeyContext::new(SourceBridge::current(&rope, &md), s, ending),
            ] {
                let path = ctx.item_path().unwrap();
                assert_eq!(path.part, part);
                assert_eq!(path.item.line, 2);
                assert_eq!(path.item.content_col, 5);
                assert_eq!(path.parent.unwrap().line, 0);
                assert_eq!(path.previous_sibling.unwrap().line, 1);
                assert_eq!(path.prose_margin(), Some(7));
                let Some(KeyPlan::Enter(plan)) = ctx.enter(false, None) else {
                    panic!("{path:?}")
                };
                let tx = plan.into_transaction(&rope, s);
                let mut edited = rope.clone();
                tx.apply(&mut edited);
                let expected = format!("{}{eol}>{eol}>      {}", &text[..at], &text[at..]);
                assert_eq!(edited.to_string(), expected);
                assert_eq!(tx.after, Selection::point(s.head + eol.len() * 2 + 8));
            }
        }
        assert_eq!(
            item_path_at(&rope, text.find("工具").unwrap() + 1, None),
            Err(enter::ItemBoundary::Unknown)
        );
    }
}

#[test]
fn task_like_text_keeps_its_block_protection_without_a_current_parse() {
    let old = markdown::parse("abc\n- [ ]\nxyz");
    for head in ["```", "~~~", "---", "$$"] {
        let text = format!("{head}\n- [ ]\n{head}");
        let rope = Rope::from_str(&text);
        let caret = Selection::point(rope.line_to_char(1) + 5);
        let ctx = KeyContext::new(
            SourceBridge::new(&rope, &old, 3, Some(2)),
            caret,
            LineEnding::Lf,
        );
        assert_eq!(ctx.item_path(), Err(enter::ItemBoundary::Protected));
    }
}

#[test]
fn a_container_prefix_can_use_the_next_leaf_for_display_but_not_protection() {
    for eol in ["\n", "\r\n"] {
        for long in [false, true] {
            let lead = if long {
                format!("{}{}", "序".repeat(6_000), eol.repeat(2))
            } else {
                String::new()
            };
            for after in [">     - 原有", ">     原有", "> ---"] {
                let prefix = format!("{lead}> 10. 验收  {eol}>     ");
                let at = prefix.len();
                let text = format!("{prefix}{after}");
                let rope = Rope::from_str(&text);
                let parsed = markdown::parse(&text);
                let current = SourceBridge::current(&rope, &parsed);
                let stale = SourceBridge::new(&rope, &parsed, 2, Some(1));
                let owner = item_path_at(&rope, at, None).unwrap();
                assert_eq!(owner.item.line, if long { 2 } else { 0 });
                assert_eq!(owner.item.content_col, 4);
                for leaf in [current.command_leaf_at(at), stale.command_leaf_at(at), None] {
                    assert_eq!(
                        heading_input_start_with_leaf(&rope, at, leaf.as_ref()),
                        Some(at),
                        "{after} {leaf:?}"
                    );
                    assert_eq!(
                        item_path_at(&rope, at, leaf.as_ref()),
                        Ok(owner),
                        "{after} {leaf:?}"
                    );
                }
            }
        }
        for raw in [
            "> 10. 验收  \n>     >     │原有",
            "> 10. 验收  \n>     │> ~~~\n>     > 代码\n>     > ~~~",
            "> 10. 验收  \n>     ~~~\n>     │>     原有\n>     ~~~",
        ] {
            let raw = raw.replace('\n', eol);
            let at = raw.find('│').unwrap();
            let text = raw.replace('│', "");
            let rope = Rope::from_str(&text);
            let parsed = markdown::parse(&text);
            let current = SourceBridge::current(&rope, &parsed);
            for leaf in [current.command_leaf_at(at), None] {
                assert_eq!(
                    heading_input_start_with_leaf(&rope, at, leaf.as_ref()),
                    None,
                    "{raw:?}"
                );
                assert_eq!(
                    item_path_at(&rope, at, leaf.as_ref()),
                    Err(enter::ItemBoundary::Protected),
                    "{raw:?}"
                );
            }
        }
    }
}

#[test]
fn rule_beginning_is_an_insertion_point_unless_the_container_protects_it() {
    for eol in ["\n", "\r\n"] {
        for (marked, prefix) in [
            ("│---\n\n后文", true),
            ("上文\n\n│* * *\n\n下文", true),
            (">│___", true),
            ("> 1. 一\n>    > │---", true),
            ("- 一\n  │---\n- 三", true),
            ("---\n│---", false),
            ("~~~\n│---\n~~~", false),
            ("$$\n│***\n$$", false),
            ("    │---", false),
            (">     │---", false),
            ("1. 一\n\n       │---", false),
            ("> 1. 一\n>    ~~~\n>    │---\n>    ~~~", false),
        ] {
            let marked = marked.replace('\n', eol);
            let at = marked.find('│').unwrap();
            let text = marked.replace('│', "");
            let rope = Rope::from_str(&text);
            let parsed = markdown::parse(&text);
            let current = SourceBridge::current(&rope, &parsed);
            let old = markdown::parse("旧段落\n");
            let stale = SourceBridge::new(&rope, &old, 2, Some(1));
            for leaf in [current.command_leaf_at(at), stale.command_leaf_at(at), None] {
                assert_eq!(
                    heading_input_start_with_leaf(&rope, at, leaf.as_ref()),
                    prefix.then_some(at),
                    "{marked:?} {leaf:?}"
                );
                if prefix {
                    assert_eq!(
                        item_path_at(&rope, at, leaf.as_ref()),
                        item_path_at(&rope, at, None),
                        "{marked:?} {leaf:?}"
                    );
                }
            }
        }
    }
}

/// 空白本身不足以证明这里可以跨段。已打开的原文、作者留下的间隔、代码块与子项
/// 各有自己的光标行为，局部解析和完整解析都不能把它们当成系统生成的空续段。
#[test]
fn list_navigation_respects_literal_spaces_code_and_other_editable_rows() {
    for (before, row) in [
        ("正文\n\n", "  说明"),
        ("- 甲\n\n", "  "),
        ("- 甲\n  \n", "  说明"),
        ("- 甲\n\n", "      代码"),
        ("- 甲\n\n", "  - 子项"),
        ("- 甲\n\n  ```text\n\n", "  原文\n  ```"),
    ] {
        let note = format!("{before}{row}");
        let rope = Rope::from_str(&note);
        let parsed = markdown::parse(&note);
        for checked in [Some(1), None] {
            let src = SourceBridge::new(&rope, &parsed, 1, checked);
            assert_eq!(
                list_paragraph_gap(&src, before.len()),
                None,
                "{note:?} {checked:?}"
            );
        }
    }
    let note = "- 甲\n\n  \n  ";
    let rope = Rope::from_str(note);
    let parsed = markdown::parse(note);
    let last = note.len() - 2;
    let starts = [last - 3, last];
    for checked in [Some(1), None] {
        let src = SourceBridge::new(&rope, &parsed, 1, checked).with_paragraph_starts(&starts);
        assert_eq!(list_paragraph_gap(&src, last), Some(last..note.len()));
        assert_eq!(list_paragraph_gap(&src, last - 1), None);
    }
}

#[test]
fn joining_list_paragraphs_requires_two_prose_edges_with_the_same_owner() {
    let mut mistakes = Vec::new();
    for (left, separator, margin, right) in [
        ("- 父", "", "  ", "- 子"),
        ("- 父\n  - 子", "", "  ", "回到父项"),
        ("- 父", " ", "  ", "说明"),
        ("- 父\n", "", "  ", "说明"),
        ("- 父", "", "  ", "# 标题"),
        ("- 父", "", "  ", "---"),
        ("- 父", "", "  ", "标题\n  ---"),
        ("- 父", "", "  ", "| 名称 |\n  | --- |\n  | 甲 |"),
        ("- 父\n\n  标题\n  ---", "", "  ", "说明"),
        ("- 父\n\n  ```\n  - 甲", "", "    ", "说明\n  ```"),
        ("- 父\n\n  ---", "", "  ", "说明"),
        ("- 父\n\n  ```txt\n  字面", "", "  ", "代码\n  ```"),
        ("- 父\n\n  ```txt\n  ```", "", "  ", "说明"),
        ("- 父\n\n  | 表 |\n  |---|\n  | 值 |", "", "  ", "说明"),
        ("- 父", "", "  ", "    代码"),
        ("> - 父", ">", ">   ", "- 子"),
    ] {
        let note = format!("{left}\n{separator}\n{margin}{right}");
        let rope = Rope::from_str(&note);
        let parsed = markdown::parse(&note);
        for checked in [Some(1), None] {
            let src = SourceBridge::new(&rope, &parsed, 1, checked);
            let start = left.chars().count();
            let end = rope.byte_to_char(note.len() - right.len());
            for (head, forward) in [(start, true), (end, false)] {
                if let Some(KeyPlan::Replace { range, .. }) =
                    list_boundary::deletion(&src, head, forward)
                    && !(left.ends_with('\n') && rope.slice(range.start.0..range.end.0) == "\n")
                {
                    mistakes.push(format!("{note:?} {checked:?} {forward}: {range:?}"));
                }
            }
        }
    }
    assert!(mistakes.is_empty(), "{mistakes:#?}");
}

#[test]
fn replacing_a_line_end_uses_the_current_paragraph_on_both_selection_directions() {
    for ending in [LineEnding::Lf, LineEnding::CrLf] {
        let eol = ending.as_str();
        for (suffix, breaks) in [("末行", 2), ("# 标题", 4)] {
            let text = format!("甲拼{eol}{suffix}");
            // 长度相同，旧解析却把末行当作另一段。不能按旧段尾或选区方向猜间距。
            let old = format!("甲{eol}{eol}{suffix}{}", "a".repeat(3 - eol.len()));
            assert_eq!(old.len(), text.len());
            for parsed in [&text, &old] {
                let tree = markdown::parse(parsed);
                for sel in [Selection::new(1, 2), Selection::new(2, 1)] {
                    let mut rope = Rope::from_str(&text);
                    let current = u64::from(parsed == &text);
                    let source = SourceBridge::new(&rope, &tree, 1, Some(current));
                    let Some(KeyPlan::Enter(plan)) =
                        KeyContext::new(source, sel, ending).enter(false, None)
                    else {
                        panic!("行尾反选应能分段")
                    };
                    let tx = plan.into_transaction(&rope, sel);
                    assert_eq!(tx.before, sel);
                    tx.apply(&mut rope);
                    assert_eq!(
                        rope,
                        format!("甲{}{suffix}", eol.repeat(breaks)),
                        "{sel:?} current={current}"
                    );
                }
            }
        }
    }
}

#[test]
fn display_line_shortcuts_preserve_platform_and_modifier_boundaries() {
    for (key, shortcut, edge) in [
        (LiveKey::Home, LiveKey::ArrowLeft, LineEdge::Start),
        (LiveKey::End, LiveKey::ArrowRight, LineEdge::End),
    ] {
        for shift in [false, true] {
            let normal = LiveKeyModifiers {
                shift,
                ..Default::default()
            };
            let mac = LiveKeyModifiers {
                macos: true,
                cmd: true,
                ..normal
            };
            for in_table in [false, true] {
                let target = Some(LiveKeyAction::LineEdge(edge));
                assert_eq!(route_live_key(key, normal, in_table), target);
                assert_eq!(route_live_key(shortcut, mac, in_table), target);
                for modifiers in [
                    LiveKeyModifiers { alt: true, ..mac },
                    LiveKeyModifiers {
                        macos: false,
                        ..mac
                    },
                ] {
                    assert_eq!(route_live_key(shortcut, modifiers, in_table), None);
                }
                assert_ne!(route_live_key(shortcut, normal, in_table), target);
            }
        }
    }
}

#[test]
fn enter_replacing_line_end_rechecks_continuation_when_parse_lags() {
    for ending in [LineEnding::Lf, LineEnding::CrLf] {
        let nl = ending.as_str();
        let mut rope = Rope::from_str(&format!("$拼{nl}尾"));
        // 旧文长度相同，但原先的分段已经合并。反选末字时光标仍落在旧首段。
        let old = format!("${nl}{nl}尾{}", "a".repeat(3 - nl.len()));
        assert_eq!(old.len(), rope.len_bytes());
        let parsed = markdown::parse(&old);
        let before = Selection::new(2, 1);
        let ctx = KeyContext::new(
            SourceBridge::new(&rope, &parsed, 1, Some(0)),
            before,
            ending,
        );
        let Some(KeyPlan::Enter(plan)) = ctx.enter(false, None) else {
            panic!("expected paragraph break")
        };
        plan.into_transaction(&rope, before).apply(&mut rope);
        assert_eq!(rope, format!("${nl}{nl}尾"));
    }
}
