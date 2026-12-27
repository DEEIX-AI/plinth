use super::*;

// ---------------------------------------------------------------------------
// B-01 ~ B-10: 已定稿主观写作手感契约回归矩阵
// ---------------------------------------------------------------------------

#[test]
fn b02_empty_quote_line_enter_exits_one_level() {
    let nested = "> > 内层\n> > ";
    let caret = nested.chars().count();
    let plan = enter_at(nested, caret, false, LineEnding::Lf).unwrap();
    let (rope, _, _) = apply_enter_plan(nested, caret, plan);
    assert_eq!(rope.to_string(), "> > 内层\n>\n> ");

    let single = "> 引用\n> ";
    let caret_single = single.chars().count();
    let plan_single = enter_at(single, caret_single, false, LineEnding::Lf).unwrap();
    let (rope_single, _, _) = apply_enter_plan(single, caret_single, plan_single);
    assert_eq!(rope_single.to_string(), "> 引用\n\n");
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
    let tx1 = p1.into_transaction(&rope, Selection::point(caret));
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
    let tx3 = p2.into_transaction(&rope, Selection::point(caret));
    caret = push_tx(&mut rope, &mut history, tx3);
    assert_eq!(
        rope.to_string(),
        "1. 第一项\n   1. 子条目\n   2. \n2. 第二项\n"
    );

    // Step 4: 对空子项 "   2. " 连按两次 Backspace：进入上一子项的独立段，再收回空段
    for expected in [
        "1. 第一项\n   1. 子条目\n\n      \n2. 第二项\n",
        "1. 第一项\n   1. 子条目\n2. 第二项\n",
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
        let doc = markdown::parse_for_editing(src, markdown::ParseOptions::default(), src.len());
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
fn refresh_near_shifts_tops_starts_blanks_and_widgets_on_block_growth() {
    use plinth_richtext::{
        ByteOffset, Decoration, DecorationId, DecorationLayer, DecorationSet, Laid, LayoutInput,
        Near,
    };

    let mut doc = String::new();
    for idx in 0..525 {
        if idx == 520 {
            doc.push_str("![sample](img.png)\n\n");
        } else if idx == 521 {
            doc.push_str("- 甲\n\n\n\n- 乙\n\n");
        } else {
            doc.push_str(&format!("Paragraph block {idx}\n\n"));
        }
    }
    doc.push('\n');
    let rope = Rope::from_str(&doc);
    let parsed = markdown::parse(&doc);
    assert!(parsed.blocks.len() > 512);

    let list_blank = doc.find("- 甲").unwrap() + "- 甲\n\n".len();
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
        first_line_indent: 0,
        text_direction: plinth_richtext::layout::TextDirection::Auto,
        letter_spacing: 0.0,
        body_weight: None,
        fonts: 0,
        theme_rev: 0,
        text: plinth_render::Color::hex(0x202020),
        background: plinth_render::Color::hex(0xffffff),
        images: 0,
        numbers: false,
        draft_heading: None,
        code_tab_width: 4,
        tall: 400.0,
        horizontal_scroll: true,
        code_toolbar: false,
        code_word_wrap: true,
        table_horizontal_scroll: true,
        task_strikethrough: true,
        mermaid_enabled: true,
        math_left_align: false,
        hide_front_matter: false,
        hide_syntax: false,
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
            paragraph_starts: &[list_blank],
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
            token_style: None,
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
            source_drawer: None,
            hidden_blocks: &[],
            hidden_blocks_rev: 0,
        };
        let (built, _) = Laid::build(
            input,
            &mut frame.measurer(),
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
    // 第 521 块最初在视口外。重新进入时必须保留项间空段，只随图片增高整体平移。
    let list = laid.block_at(521).unwrap();
    assert!(list.is_shed());
    assert_eq!(list.blank_slots().len(), 1);
    let list_height = list.height;
    let list_y = laid.caret_point(list_blank).unwrap().1;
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
            paragraph_starts: &[list_blank],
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
            token_style: None,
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
            source_drawer: None,
            hidden_blocks: &[],
            hidden_blocks_rev: 0,
        };
        if let Some(moved_near) = moved_near.take() {
            let _ = laid.refresh_near(input, &mut frame.measurer(), &parsed, None, moved_near);
        }
    });

    let top521_after = laid.iter_blocks().nth(521).unwrap().1;
    let dy = top521_after - top521_before;
    assert!(dy > 60.0, "expected block 520 growth, got dy={dy}");
    let list = laid.block_at(521).unwrap();
    assert!(!list.is_shed());
    assert!(
        (list.height - list_height).abs() < 0.5,
        "list height {list_height} -> {}",
        list.height
    );
    assert_eq!(list.blank_slots().len(), 1);
    assert!((laid.caret_point(list_blank).unwrap().1 - list_y - dy).abs() < 0.5);
    assert!((laid.height() - height_before - dy).abs() < 0.5);
    let (_, blank_y_after, _) = laid.caret_point(trailing_blank_src).unwrap();
    assert!((blank_y_after - blank_y_before - dy).abs() < 0.5);
    let widget_y_after = laid.widget_by_id(DecorationId(1)).unwrap().rect.y;
    assert!((widget_y_after - widget_y_before - dy).abs() < 0.5);
}

#[test]
fn visible_position_skips_header_only_table_delimiter_forward_and_backward() {
    use plinth_richtext::{SourceBridge, commands, horizontal_move_target, visible_position};

    let with_after = "| A | B |\n| --- | --- |\n\nAfter\n";
    let rope = Rope::from_str(with_after);
    let parsed = markdown::parse(with_after);
    let bridge = SourceBridge::current(&rope, &parsed);
    let header_end = "| A | B |".chars().count();
    let after_start = with_after.find("After").unwrap();
    let after_start_char = rope.byte_to_char(after_start);

    // Moving right from the end of header row must skip the hidden delimiter row and blank gap.
    let forward =
        horizontal_move_target(&bridge, None, Selection::point(header_end), true, false, 0)
            .expect("moving right across delimiter row should resolve a visible target");
    assert_eq!(forward, after_start_char);

    // Moving left from the start of "After" must skip both the separator and the hidden delimiter
    // row, landing on the header's last cell content end.
    let backward = horizontal_move_target(
        &bridge,
        None,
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
        let vis = visible_position(&SourceBridge::current(&r, &p), None, delim_start, true, 0);
        assert_eq!(
            vis,
            "| A | B".chars().count(),
            "header-only table at EOF should keep caret out of delimiter row: {eof_src:?}"
        );
    }
    let _ = commands::plan_delete(&rope, Some(&parsed), None, after_start_char, 0, Some(0));
}

#[test]
fn renumber_keeps_nested_tasks_and_fenced_content_with_their_parent() {
    let input = "98. 早班\r\n99. 晚班\r\n    - [x] 领队\r\n\r\n    ```md\r\n    4. 原样\r\n    ```\r\n100. 离场\r\n";
    let expected = "98. 早班\r\n99. \r\n100. 晚班\r\n     - [x] 领队\r\n\r\n     ```md\r\n     4. 原样\r\n     ```\r\n101. 离场\r\n";
    let caret = "98. 早班".chars().count();
    let plan = enter_at(input, caret, false, LineEnding::CrLf).unwrap();
    let (mut rope, mut history, selection) = apply_enter_plan(input, caret, plan);
    assert_eq!(rope.to_string(), expected);
    assert_eq!(selection.head, "98. 早班\r\n99. ".chars().count());
    history.undo(&mut rope).unwrap();
    assert_eq!(rope.to_string(), input);
    history.redo(&mut rope).unwrap();
    assert_eq!(rope.to_string(), expected);
}

#[test]
fn split_quoted_parent_across_ten_adjusts_only_its_own_children() {
    let input = "> 9) 上下\n>    - [x] 已办\n>    > 说明\n> 10) 末尾\n\n   独立段落\n";
    let caret = "> 9) 上".chars().count();
    let plan = enter_at(input, caret, false, LineEnding::Lf).unwrap();
    let (rope, _, _) = apply_enter_plan(input, caret, plan);
    assert_eq!(
        rope.to_string(),
        "> 9) 上\n> 10) 下\n>     - [x] 已办\n>     > 说明\n> 11) 末尾\n\n   独立段落\n"
    );
}

#[test]
fn rollover_only_reindents_the_current_list_even_with_lazy_continuations() {
    let input = "8. A\n9. B\n续行\n   - [x] C\n10. D\n\n1) 独立列表\n   - 另一个子项\n";
    let expected = "8. A\n9. \n10. B\n续行\n    - [x] C\n11. D\n\n1) 独立列表\n   - 另一个子项\n";
    let plan = enter_at(input, 4, false, LineEnding::Lf).unwrap();
    let (rope, _, _) = apply_enter_plan(input, 4, plan);
    assert_eq!(rope.to_string(), expected);
    let parsed = markdown::parse(expected);
    let markdown::Block::List(_, items) = &parsed.blocks[0] else {
        panic!()
    };
    assert_eq!(items.len(), 4);
    assert!(
        matches!(items[2].blocks.last(), Some(markdown::Block::List(_,children)) if children[0].task == Some(true))
    );
}

#[test]
fn rollover_preserves_independent_python_and_nested_literal_whitespace() {
    let separate = "\n\n  ```python\n  if ok:\n      save()\n  ```\n";
    let input = format!("8. A\n9. B\n   ```text\n   a\n    \n   b\n   ```{separate}");
    let plan = enter_at(&input, 4, false, LineEnding::Lf).unwrap();
    let (mut rope, mut history, _) = apply_enter_plan(&input, 4, plan);
    let output = rope.to_string();
    assert_eq!(
        output,
        format!("8. A\n9. \n10. B\n    ```text\n    a\n     \n    b\n    ```{separate}")
    );
    history.undo(&mut rope).unwrap();
    assert_eq!(rope.to_string(), input);
}

#[test]
fn quoted_table_navigation_skips_separator_and_container_prefix() {
    use plinth_richtext::{SourceBridge, visible_position};
    for margin in ["> ", "> > ", "  > "] {
        let text = format!("{margin}| A | B |\n{margin}| --- | --- |\n{margin}| 左 | 右 |\n");
        let rope = Rope::from_str(&text);
        let parsed = markdown::parse(&text);
        let bridge = SourceBridge::current(&rope, &parsed);
        let separator = rope.byte_to_char(text.find("---").unwrap());
        let left = rope.byte_to_char(text.find('左').unwrap());
        assert_eq!(
            visible_position(&bridge, None, separator, true, 0),
            left,
            "{text:?}"
        );
        assert_eq!(
            visible_position(&bridge, None, separator, false, 0),
            rope.byte_to_char(text.find('B').unwrap() + 1),
            "{text:?}"
        );
    }
}
