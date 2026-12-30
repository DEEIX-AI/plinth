use plinth_markdown as markdown;

use super::*;

#[test]
fn live_state_tracks_editing_empty_paragraph_and_caret_anchor() {
    let mut state: LiveState<u64> = LiveState::default();
    assert!(!state.caret_shown_for(Some(1)));

    // 首次同步不自动进入编辑态；光标或版本变化后进入编辑态。
    assert!(!state.sync_editing(1, 0, 1));
    assert!(!state.advance_followed(Some((1, 0, 1))));
    assert!(state.sync_editing(1, 5, 2));
    assert!(state.caret_shown_for(Some(1)));
    assert!(state.advance_followed(Some((1, 5, 2))));

    // 记录空段并在精确匹配时可收回。
    let retract = ParagraphRetraction {
        inserted: CharOffset::range(10..12),
        restore: Selection::point(5),
    };
    state.remember_empty(1, 2, retract.clone(), 12);
    assert_eq!(
        state.matching_empty_paragraph(1, 2, Selection::point(12), false),
        Some(retract)
    );
    assert_eq!(
        state.matching_empty_paragraph(1, 2, Selection::point(11), false),
        None
    );
    state.finish_empty_paragraph_backspace(Some(1));
    assert_eq!(
        state.matching_empty_paragraph(1, 2, Selection::point(12), false),
        None
    );

    // 单击落点首次不锚定，随后键入移动时恢复锚定。
    state.record_click(1, 5, true, 5, 2);
    assert!(state.is_upstream(5, 2));
    assert!(!state.allow_caret_anchor(5, false, false, Some((1, 2))));
    assert!(state.allow_caret_anchor(5, false, false, Some((1, 2))));
}

#[test]
fn goal_x_and_caret_navigation_helpers_guard_revision_and_hidden_prefixes() {
    let mut state: LiveState<u64> = LiveState::default();
    state.finish_vertical_move(Some(1), true, 12, 3, 180.0);
    assert_eq!(state.goal_x_for(12, 3, 10.0), 180.0);
    // 同字符偏移但版本号变化时不再沿用旧目标横坐标。
    assert_eq!(state.goal_x_for(12, 4, 10.0), 10.0);

    let text = "- 第一项\n\n第二段\n";
    let rope = Rope::from_str(text);
    let parsed = markdown::parse(text);

    // 首行列表标记内向上到达文档顶时，落在正文开头而非隐藏的 `- ` 内。
    assert_eq!(
        resolve_vertical_position(&rope, Some(&parsed), None, true, None, false, 0),
        (2, false)
    );
    assert_eq!(
        resolve_vertical_position(&rope, Some(&parsed), None, true, None, true, 0),
        (rope.len_chars(), false)
    );

    let bridge = SourceBridge::current(&rope, &parsed);
    // 水平左移跨过隐藏的 `- ` 前缀或块间空行时返回跳过后的目标。
    let body_char = rope.line_to_char(2);
    let after_sep =
        horizontal_move_target(&bridge, None, Selection::point(body_char), false, false, 0);
    assert_eq!(after_sep, Some(line_end(&rope, 0)));

    // settle_caret_target 在移动落入 `- ` 前缀内部时自动修正到正文开头。
    let settled = settle_caret_target(&bridge, None, 0, Selection::point(1), 0);
    assert_eq!(settled, Some(Selection::point(2)));
}

#[test]
fn session_parse_lifecycle_and_line_breaks_stay_consistent() {
    let mut session = DocumentSession::default();
    session.reset(Some(1));
    let serial_after_reset = session.parse_serial;
    assert_eq!(session.checked_revision, None);

    session.commit_parsed(3, Some(plinth_markdown::parse("a\nb\n")));
    assert_eq!(session.checked_revision, Some(3));
    assert_eq!(session.parse_serial, serial_after_reset + 1);

    // 相同的开关不应丢弃刚提交的快照，也不触发额外的排版。
    assert!(!session.set_parse_options(markdown::ParseOptions::default()));
    assert!(session.parsed.is_some());
    assert_eq!(session.checked_revision, Some(3));
    assert_eq!(session.parse_serial, serial_after_reset + 1);

    session.commit_reparse(4);
    assert_eq!(session.checked_revision, Some(4));
    assert_eq!(session.parse_serial, serial_after_reset + 2);

    session.invalidate_parsed();
    assert_eq!(session.checked_revision, None);
    assert_eq!(session.parse_serial, serial_after_reset + 3);

    session.set_preserve_line_breaks(true);
    assert!(session.parsed.is_none());
    assert_eq!(session.parse_serial, serial_after_reset + 4);
    session.dispatch(SessionInput::Settle {
        rope: &Rope::from_str("first\nsecond\n"),
        edit: None,
    });
    assert_eq!(
        session.parsed.as_deref(),
        Some(&plinth_markdown::parse_with_line_breaks(
            "first\nsecond\n",
            true
        ))
    );
    assert_eq!(session.parse_serial, serial_after_reset + 5);
}

#[test]
fn changed_options_apply_to_the_whole_document_on_the_next_edit() {
    let mut session = DocumentSession::<u64>::default();
    let before = "甲\n乙\n\n末段\n";
    let after = "甲\n乙\n\n末段字\n";
    session.commit_parsed(1, Some(markdown::parse(before)));
    session.set_preserve_line_breaks(true);
    assert_eq!(session.checked_revision, None);
    let at = before.trim_end().len();
    session.dispatch(SessionInput::Settle {
        rope: &Rope::from_str(after),
        edit: Some((
            ByteOffset::range(at..at),
            ByteOffset::range(at..at + "字".len()),
        )),
    });
    assert_eq!(
        session.parsed.as_deref(),
        Some(&markdown::parse_with_line_breaks(after, true))
    );
}

#[test]
fn settling_without_a_revision_cannot_certify_the_last_host_revision() {
    let mut session = DocumentSession::<u64>::default();
    session.commit_parsed(7, Some(markdown::parse("甲")));
    session.dispatch(SessionInput::Settle {
        rope: &Rope::from_str("乙"),
        edit: None,
    });
    assert_eq!(session.checked_revision, None);
    assert_eq!(session.parsed.as_deref(), Some(&markdown::parse("乙")));
}

#[test]
fn heading_prefix_is_skipped_by_caret_navigation_and_stripped_by_backspace() {
    let text = "前段\n\n## 标题\n";
    let rope = Rope::from_str(text);
    let parsed = markdown::parse(text);
    let heading_text_char = rope.byte_to_char(text.find("标题").unwrap());
    let heading_line_start = rope.line_to_char(2);

    let bridge = SourceBridge::current(&rope, &parsed);
    // Settling inside `## ` snaps to content start (`## |标题`).
    let settled = settle_caret_target(&bridge, None, 0, Selection::point(heading_line_start), 0);
    assert_eq!(settled, Some(Selection::point(heading_text_char)));

    // Moving left from `## |标题` jumps straight over `## ` and the collapsed separator to end of line 0.
    let left_target = horizontal_move_target(
        &bridge,
        None,
        Selection::point(heading_text_char),
        false,
        false,
        0,
    );
    assert_eq!(left_target, Some(line_end(&rope, 0)));

    // Moving right from end of line 0 skips `## ` and lands directly at `## |标题`.
    let right_target = horizontal_move_target(
        &bridge,
        None,
        Selection::point(line_end(&rope, 0)),
        true,
        false,
        0,
    );
    assert_eq!(right_target, Some(heading_text_char));

    // Pressing Backspace at empty heading `## |` removes `## ` in one step.
    let empty_heading = "## ";
    let empty_rope = Rope::from_str(empty_heading);
    let empty_parsed = markdown::parse(empty_heading);
    let leaf = SourceBridge::new(&empty_rope, &empty_parsed, 1, Some(1)).leaf_at(3);
    let action = crate::commands::plan_backspace(
        &empty_rope,
        Some(&empty_parsed),
        leaf.as_ref(),
        3,
        1,
        Some(1),
    );
    assert_eq!(
        action,
        Some(crate::BackspaceAction::Replace {
            range: 0..3,
            insert: String::new(),
            caret: None,
        })
    );

    // Pressing Backspace at content start of non-empty heading `## |标题` strips `## ` and leaves `标题`.
    let bridge = SourceBridge::new(&rope, &parsed, 1, Some(1));
    let heading_leaf = bridge.leaf_at(text.find("标题").unwrap());
    let non_empty_action = crate::commands::plan_backspace(
        &rope,
        Some(&parsed),
        heading_leaf.as_ref(),
        heading_text_char,
        1,
        Some(1),
    );
    assert_eq!(
        non_empty_action,
        Some(crate::BackspaceAction::Replace {
            range: heading_line_start..heading_text_char,
            insert: String::new(),
            caret: None,
        })
    );

    // 1st-stage Cmd+A and triple-click on `## 标题` select only `标题` (after `## `).
    let heading_end = heading_text_char + "标题".chars().count();
    let local_sel = crate::plan_select_all(
        &rope,
        heading_leaf.as_ref(),
        Selection::point(heading_text_char),
        0,
    );
    assert_eq!(local_sel, Selection::new(heading_text_char, heading_end));

    let triple_sel = bridge.paragraph_selection(
        text.find("标题").unwrap(),
        |_| rope.len_lines(),
        |line| rope.line_to_char(line)..line_end(&rope, line),
    );
    assert_eq!(
        triple_sel,
        Some(Selection::new(heading_text_char, heading_end))
    );
}

#[test]
fn paragraph_selection_at_next_list_item_start_does_not_match_previous_item() {
    let text = "- item 1\n- item 2\n\n- item 3\n";
    let rope = Rope::from_str(text);
    let parsed = markdown::parse(text);
    let bridge = crate::SourceBridge::new(&rope, &parsed, 1, Some(1));
    let item2_line_start = text.find("- item 2").unwrap();
    let item2_text = text.find("item 2").unwrap();
    let sel = bridge.paragraph_selection(
        item2_line_start,
        |_| rope.len_lines(),
        |line| rope.line_to_char(line)..line_end(&rope, line),
    );
    let item1_start = rope.byte_to_char(text.find("item 1").unwrap());
    let item1_end = item1_start + "item 1".chars().count();
    assert_ne!(sel, Some(Selection::new(item1_start, item1_end)));
    let expected_start = rope.byte_to_char(item2_text);
    let expected_end = expected_start + "item 2".chars().count();
    assert_eq!(sel, Some(Selection::new(expected_start, expected_end)));
}

#[test]
fn leaf_analysis_cache_hits_on_same_key_and_invalidates_on_changes() {
    let mut session = DocumentSession::default();
    session.reset(Some(1u64));
    let leaf = "hello **world**";
    let range = ByteOffset::range(0..leaf.len());

    let first = session.leaf_analysis(1, 10, range.clone(), leaf);
    let second = session.leaf_analysis(1, 10, range.clone(), leaf);
    assert!(std::sync::Arc::ptr_eq(&first, &second));

    let rev_changed = session.leaf_analysis(1, 11, range, leaf);
    assert!(!std::sync::Arc::ptr_eq(&first, &rev_changed));

    let range_changed = session.leaf_analysis(1, 11, ByteOffset::range(2..leaf.len()), leaf);
    assert!(!std::sync::Arc::ptr_eq(&rev_changed, &range_changed));

    let mut opts = markdown::ParseOptions::default();
    opts.highlight = !opts.highlight;
    assert!(session.set_parse_options(opts));
    let opts_changed = session.leaf_analysis(1, 11, ByteOffset::range(2..leaf.len()), leaf);
    assert!(!std::sync::Arc::ptr_eq(&range_changed, &opts_changed));

    session.reset(Some(1));
    let after_reset = session.leaf_analysis(1, 11, ByteOffset::range(2..leaf.len()), leaf);
    assert!(!std::sync::Arc::ptr_eq(&opts_changed, &after_reset));
}

#[test]
fn reparse_before_multibyte_footnote_definition_does_not_panic() {
    let old_text = "Intro[^中]\n\nLast paragraph\n\n[^中]: note\n";
    let old_rope = Rope::from_str(old_text);
    let parsed = markdown::parse(old_text);
    let at = old_text.find("paragraph").unwrap() + "paragraph".len();
    let mut new_text = old_text.to_owned();
    new_text.insert(at, '!');
    let new_rope = Rope::from_str(&new_text);

    let mut session = DocumentSession::default();
    session.reset(Some(1));
    session.commit_parsed(1, Some(parsed));
    let used_local = session.reparse(
        &new_rope,
        ByteOffset::range(at..at),
        ByteOffset::range(at..at + 1),
        16 * 1024,
        true,
    );
    assert!(used_local);
    let expected = markdown::parse(&new_text);
    let actual = session.parsed.as_deref().expect("parsed doc");
    assert_eq!(actual.blocks, expected.blocks);
    assert_eq!(actual.ranges, expected.ranges);
    assert_eq!(actual.hashes, expected.hashes);
    assert_eq!(old_rope.len_bytes() + 1, new_rope.len_bytes());
}

#[test]
fn large_document_single_char_edit_reparses_within_small_local_window() {
    let para = "Lorem ipsum dolor sit amet, consectetur adipiscing elit.\n\n";
    let mut doc = para.repeat(5_500);
    assert!(doc.len() > 300 * 1024);

    let edit_at = doc.len() / 2;
    let edit_at = doc[..edit_at].rfind("ipsum").unwrap() + 2;
    let mut session = DocumentSession::default();
    session.reset(Some(1u64));
    let initial = markdown::parse_with_options(&doc, session.parse_options());
    session.commit_parsed(1, Some(initial));

    doc.insert(edit_at, 'X');
    let rope = Rope::from_str(&doc);
    let ok = session.reparse(
        &rope,
        ByteOffset::range(edit_at..edit_at),
        ByteOffset::range(edit_at..edit_at + 1),
        16 * 1024,
        true,
    );
    assert!(
        ok,
        "expected 16 KB local window reparse to succeed on >300 KB doc"
    );

    let expected = markdown::parse_with_options(&doc, session.parse_options());
    let actual = session.parsed.as_deref().expect("parsed doc");
    assert_eq!(actual.blocks, expected.blocks);
    assert_eq!(actual.ranges, expected.ranges);
    assert_eq!(actual.hashes, expected.hashes);
}

#[test]
fn navigation_window_clears_position_bound_state_but_keeps_table_edits() {
    let point = Selection::point(5);
    let plan = EditPlan {
        replace: 1..5,
        insert: "- ".into(),
        selection: Selection::point(3),
        paste: false,
        slide: false,
    };
    for vertical in [false, true] {
        let mut live = LiveState::default();
        live.begin_editing(Some(1));
        let navigate = |state: &mut LiveState<i32>| {
            if vertical {
                state.finish_vertical_move(Some(1), false, 5, 2, 42.);
            } else {
                state.finish_line_end_move(Some(1), false, 5, 2);
            }
        };
        live.remember_nested_empty(1, 2, point, Box::new(plan.clone()));
        assert_eq!(live.nested_empty_outdent(1, 2, point), Some(plan.clone()));
        assert_eq!(live.nested_empty_outdent(2, 2, point), None);
        assert_eq!(live.nested_empty_outdent(1, 3, point), None);
        assert_eq!(live.nested_empty_outdent(1, 2, Selection::new(4, 5)), None);
        navigate(&mut live);
        assert_eq!(live.nested_empty_outdent(1, 2, point), None);
        live.remember_empty(
            1,
            2,
            ParagraphRetraction {
                inserted: CharOffset::range(3..5),
                restore: Selection::point(3),
            },
            5,
        );
        navigate(&mut live);
        assert_eq!(live.matching_empty_paragraph(1, 2, point, false), None);
        live.enter_virtual_tail(1, 2);
        navigate(&mut live);
        assert!(!live.is_virtual_tail(1, 2));
        live.record_table_edit(1, 2);
        navigate(&mut live);
        assert!(live.is_table_edit(1, 2));
        live.reset_doc();
        assert!(!live.is_table_edit(1, 2));
    }
}

#[test]
fn keyboard_selection_does_not_impersonate_a_painted_pointer_target() {
    let mut state: LiveState<u64> = LiveState::default();
    state.set_layout_caret(1, 3, 7);
    state.begin_key_selection(1, 3, Some(ByteOffset(12)));
    assert_eq!(state.layout_caret_for(1, 3), Some(12));
    assert_eq!(state.layout_caret_for(1, 4), None);
    assert_eq!(state.layout_caret_for(2, 3), None);
    state.begin_reveal_gesture(1, 3);
    assert_eq!(state.layout_caret_for(1, 3), Some(7));
    state.set_layout_caret(1, 3, 23);
    assert_eq!(state.layout_caret_for(1, 3), Some(7));
    state.end_reveal_gesture();
    assert_eq!(state.layout_caret_for(1, 3), Some(23));
    state.begin_key_selection(1, 3, None);
    assert_eq!(state.layout_caret_for(1, 3), None);
    state.reset_doc();
    assert_eq!(state.layout_caret_for(1, 3), None);
}

#[test]
fn composition_protects_the_old_selection_while_a_new_drag_reads_the_latest_frame() {
    let mut state: LiveState<u64> = LiveState::default();
    let selected = Selection::new(9, 4);
    state.set_layout_caret(1, 3, 7);
    state.remember_gesture_selection(1, 3, selected, 2..11);
    state.preserve_selection_reveal(1, 3);
    state.set_layout_caret(1, 3, 5);
    state.preserve_selection_reveal(1, 3);
    assert_eq!(state.layout_caret_for(1, 3), Some(7));
    assert_eq!(state.gesture_selection_for(1, 3, selected), Some(2..11));
    state.begin_reveal_gesture(1, 3);
    assert_eq!(state.gesture_selection_for(1, 3, selected), None);
    assert_eq!(state.layout_caret_for(1, 3), Some(5));

    // 起选时没有可见标记，后来画出的候选也不能反过来改变这一判断。
    state.begin_key_selection(1, 3, None);
    state.preserve_selection_reveal(1, 3);
    state.set_layout_caret(1, 3, 11);
    assert_eq!(state.layout_caret_for(1, 3), None);
    state.begin_reveal_gesture(1, 3);
    assert_eq!(state.layout_caret_for(1, 3), Some(11));
}

#[test]
fn a_reflow_anchor_belongs_to_the_same_visible_caret() {
    let mut state: LiveState<u64> = LiveState::default();
    state.advance_followed(Some((7, 42, 9)));
    for reparsed in [false, true] {
        assert!(state.allow_caret_anchor(42, true, reparsed, Some((7, 9))));
        // 同一版原文中，方向键可让原来未编辑的块展开并改变前面若干行的高度。
        // 不能把新落点在旧画面上的位置当成之前的光标。
        assert!(!state.allow_caret_anchor(43, true, reparsed, Some((7, 9))));
        assert!(!state.allow_caret_anchor(42, true, reparsed, Some((7, 10))));
        assert!(!state.allow_caret_anchor(42, true, reparsed, Some((8, 9))));
        assert!(!state.allow_caret_anchor(42, true, reparsed, None));
    }
}

// 上一帧是粗体，当前一颗星仍能闭合内侧的斜体。新围栏或不配对的字符则不能跳。
#[test]
fn paired_exit_needs_the_current_prose_and_a_complete_delimiter() {
    let tree = markdown::parse("前文\n\n**茶**\n\n后文");
    for (doc, right, by) in [
        ("前文\n\n**茶**\n\n后记", true, Some(2)),
        ("前文\n\n**茶**\n\n后记", false, Some(-2)),
        ("前文\n\n**茶* \n\n后记", true, Some(1)),
        ("前文\n\n**茶~~\n\n后记", true, None),
        ("```md\n**茶**\n```", true, None),
        ("```md\n**茶**\n```", false, None),
    ] {
        let rope = ropey::Rope::from_str(doc);
        let source = SourceBridge::new(&rope, &tree, 2, Some(1));
        let start = rope.byte_to_char(doc.find('茶').unwrap());
        let head = start + usize::from(right);
        let target = inline_exit(&source, head, right);
        assert_eq!(
            target,
            by.map(|delta| head.checked_add_signed(delta).unwrap()),
            "{doc} {right}"
        );
    }
}

#[test]
fn long_prose_keeps_nearby_link_and_mark_boundaries() {
    let long = "字".repeat(crate::mapping::COMMAND_PARSE_BYTES / 3 + 1);
    for (left, right) in [
        ("**", "**"),
        ("~~", "~~"),
        ("==", "=="),
        ("[", "](a(b)c)"),
        ("[", "][x]"),
        ("[", "][]"),
    ] {
        for (prefix, suffix) in [
            (format!("{long} "), " 后".to_owned()),
            ("前 ".to_owned(), format!(" {long}")),
            ("> 1. 前 ".to_owned(), format!(" 后\r\n>    {long}")),
            (format!("- {long} "), String::new()),
        ] {
            let text = format!("{prefix}{left}茶{right}{suffix}\n\n[x]: /tea\n\n[茶]: /tea");
            let rope = ropey::Rope::from_str(&text);
            let parsed = markdown::parse(&text);
            let bridge = SourceBridge::current(&rope, &parsed);
            let head = prefix.chars().count() + left.len() + 1;
            assert_eq!(
                inline_exit(&bridge, head, true),
                Some(head + right.len()),
                "右侧 {left}茶{right}, 前缀 {}，后缀 {}",
                prefix.len(),
                suffix.len()
            );
            if left.len() > 1 {
                assert_eq!(
                    inline_exit(&bridge, head - 1, false),
                    Some(prefix.chars().count())
                );
            }
        }
    }
}

#[test]
fn a_long_pending_paragraph_only_lends_a_verified_inline_boundary() {
    let prefix = format!("{} ", "上文".repeat(4_000));
    let source = format!("{prefix}[茶][x] 后\n\n[x]: /hot");
    let parsed = markdown::parse(&source);
    let insert = prefix.len() + "[茶".len();
    for (extra, allowed) in [
        ("中7", true),
        ("，", true),
        ("🧋", true),
        ("e\u{301}", true),
        (" 新版", true),
        ("**新**", true),
        ("[", false),
        ("\n\n```\n", false),
        ("\\", false),
    ] {
        let mut next = source.clone();
        next.insert_str(insert, extra);
        let rope = ropey::Rope::from_str(&next);
        let head = rope.byte_to_char(insert + extra.len());
        let bridge = SourceBridge::new(&rope, &parsed, 2, Some(1)).with_byte_changes(vec![(
            insert,
            0,
            extra.len(),
        )]);
        assert_eq!(
            bridge.reference_exit(head),
            allowed.then_some(head + 4),
            "{extra:?}"
        );
        assert_eq!(
            SourceBridge::new(&rope, &parsed, 2, None).reference_exit(head),
            None
        );
    }
    let renamed = source.replace("[x]:", "[y]:");
    let rope = ropey::Rope::from_str(&renamed);
    let bridge = SourceBridge::new(&rope, &parsed, 2, Some(1)).with_byte_changes(vec![(
        source.find("[x]:").unwrap() + 1,
        1,
        1,
    )]);
    assert_eq!(bridge.reference_exit(rope.byte_to_char(insert)), None);
}

#[test]
fn the_neighbor_of_a_long_emphasis_still_decides_if_it_closes() {
    let prefix = "a".repeat(crate::mapping::COMMAND_PARSE_BYTES);
    for (mark, next, allowed) in [(',', "x", false), (',', " x", true), ('，', "字", true)] {
        let old = format!("{prefix} **茶**{next}");
        let parsed = markdown::parse(&old);
        let at = prefix.len() + " **茶".len();
        let mut text = old;
        text.insert(at, mark);
        let rope = ropey::Rope::from_str(&text);
        let head = rope.byte_to_char(at + mark.len_utf8());
        let pending = SourceBridge::new(&rope, &parsed, 2, Some(1)).with_byte_changes(vec![(
            at,
            0,
            mark.len_utf8(),
        )]);
        let current = markdown::parse(&text);
        for bridge in [pending, SourceBridge::current(&rope, &current)] {
            assert_eq!(
                inline_exit(&bridge, head, true),
                allowed.then_some(head + 2),
                "{mark:?} {next:?}"
            );
        }
    }
}

#[test]
fn a_single_keystroke_near_the_inline_budget_keeps_the_same_exit() {
    for eol in ["\n", "\r\n"] {
        for gap in 0..=6 {
            let prefix =
                "a".repeat(crate::mapping::COMMAND_PARSE_BYTES - gap - " [茶][x] 后".len());
            let source = format!("{prefix} [茶][x] 后{eol}{eol}[x]: /tea");
            let parsed = markdown::parse(&source);
            let bytes = source.find("][").unwrap();
            let next = source.replacen("茶", "茶7", 1);
            let rope = ropey::Rope::from_str(&next);
            let head = rope.byte_to_char(bytes + 1);
            let pending = SourceBridge::new(&rope, &parsed, 2, Some(1))
                .with_byte_changes(vec![(bytes, 0, 1)]);
            let current = markdown::parse(&next);
            for bridge in [pending, SourceBridge::current(&rope, &current)] {
                assert_eq!(bridge.reference_exit(head), Some(head + 4), "{eol:?} {gap}");
            }
        }
    }
}

#[test]
fn a_pending_link_cannot_cross_a_code_span_or_a_new_table() {
    let pad = "字".repeat(5500);
    for (pre, typed, tail, allowed) in [
        ("前 ` ", "`", "", false),
        ("前 ` ", "`新`", "", false),
        ("前 ", "`", " `", false),
        ("前 ", "`新`", "", true),
        ("前 ", "a|b", "", true),
        ("前 ", "a|b", "\n前后 a-b", true),
        ("前 ", "a|b", "\n---|---", false),
        ("前 ", "[x]", "", false),
        ("前 ", "[b]", "", true),
        ("前 ", "\\[", "", true),
    ] {
        let prefix = format!("{pad} {pre}");
        let initial = format!("{prefix}[茶][x] 后{tail}\n\n[x]: /tea");
        let parsed = markdown::parse(&initial);
        let at = prefix.len() + "[茶".len();
        let mut next = initial;
        next.insert_str(at, typed);
        let rope = ropey::Rope::from_str(&next);
        let head = rope.byte_to_char(at + typed.len());
        let pending = SourceBridge::new(&rope, &parsed, 2, Some(1)).with_byte_changes(vec![(
            at,
            0,
            typed.len(),
        )]);
        let current = markdown::parse(&next);
        for bridge in [SourceBridge::current(&rope, &current), pending] {
            assert_eq!(
                bridge.reference_exit(head),
                allowed.then_some(head + 4),
                "{pre:?} {typed:?} {tail:?} fresh={}",
                bridge.is_fresh()
            );
        }
    }
}

#[test]
fn editing_after_a_nested_mark_in_a_long_link_stays_in_the_label() {
    let prefix = "字".repeat(5500);
    for text in ["**茶**", "茶 <b>单</b>", "`茶`", "茶~~单~~"] {
        let initial = format!("{prefix} [{text}][x] 后\n\n[x]: /tea");
        let parsed = markdown::parse(&initial);
        let at = initial.find("][").unwrap();
        let mut next = initial;
        next.insert(at, '行');
        let rope = ropey::Rope::from_str(&next);
        let head = rope.byte_to_char(at + "行".len());
        let pending = SourceBridge::new(&rope, &parsed, 2, Some(1)).with_byte_changes(vec![(
            at,
            0,
            "行".len(),
        )]);
        let current = markdown::parse(&next);
        for bridge in [SourceBridge::current(&rope, &current), pending] {
            assert_eq!(
                bridge.reference_exit(head),
                Some(head + 4),
                "{text}, fresh={}",
                bridge.is_fresh()
            );
        }
    }
}

#[test]
fn editing_next_to_a_long_inline_span_keeps_the_current_syntax() {
    let pad = "字".repeat(5_500);
    for (left, right) in [
        (format!("{pad} 前"), "后".to_owned()),
        ("前".to_owned(), format!("后{pad}")),
    ] {
        for (mark, opening, closing) in [
            ("[茶][x]", "[茶", "][x]"),
            ("[茶](drink)", "[茶", "](drink)"),
            ("**茶**", "**茶", "**"),
            ("~~茶~~", "~~茶", "~~"),
        ] {
            for eol in ["\n", "\r\n"] {
                let doc = |label: &str| format!("{left}{label}{right}{eol}{eol}[x]: /tea");
                let previous = format!("甲{mark}");
                for (old, change) in [
                    (
                        mark,
                        vec![(left.len() + mark.len(), 0, "新"), (left.len(), 0, "🧋")],
                    ),
                    ("", vec![(left.len(), 0, mark)]),
                    (previous.as_str(), vec![(left.len(), "甲".len(), "")]),
                ] {
                    let mut source = doc(old);
                    let parsed = markdown::parse(&source);
                    let mut edits = Vec::new();
                    for (byte, remove, extra) in change {
                        source.replace_range(byte..byte + remove, extra);
                        edits.push((byte, remove, extra.len()));
                    }
                    let rope = ropey::Rope::from_str(&source);
                    let byte = source.find(opening).unwrap() + opening.len();
                    let head = rope.byte_to_char(byte);
                    let pending =
                        SourceBridge::new(&rope, &parsed, 2, Some(1)).with_byte_changes(edits);
                    let now = markdown::parse(&source);
                    for bridge in [pending, SourceBridge::current(&rope, &now)] {
                        assert_eq!(
                            inline_exit(&bridge, head, true),
                            Some(head + closing.len()),
                            "{old:?} {mark} {eol:?}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn neighboring_edits_cannot_reuse_a_definition_or_escape_a_protected_block() {
    let pad = "字".repeat(5_500);
    for (before, insertion, suffix, expected) in [
        (" ", "新", "", true),
        (" ", "\\", "", false),
        (" `", "新", " `", false),
        (" ", "`", " `", false),
        (" ", " | ", "\n---|---", false),
        (" ", "\n\n```\n", "", false),
        (" ", "\r\n\r\n    ", "", false),
    ] {
        let prefix = format!("{pad}{before}");
        let mut source = format!("{prefix}[茶][x] 后{suffix}\n\n[x]: /tea");
        let parsed = markdown::parse(&source);
        source.insert_str(prefix.len(), insertion);
        let rope = ropey::Rope::from_str(&source);
        let head = rope.byte_to_char(source.find("][").unwrap());
        let change = (prefix.len(), 0, insertion.len());
        let bridge = SourceBridge::new(&rope, &parsed, 2, Some(1)).with_byte_changes(vec![change]);
        assert_eq!(
            bridge.reference_exit(head),
            expected.then_some(head + 4),
            "{insertion:?}"
        );

        let edit_definition = source.rfind("[x]:").unwrap() + 1;
        let renamed = ropey::Rope::from_str(&source.replace("[x]:", "[y]:"));
        let edits = vec![change, (edit_definition, 1, 1)];
        let bridge = SourceBridge::new(&renamed, &parsed, 3, Some(1)).with_byte_changes(edits);
        assert_eq!(bridge.reference_exit(head), None);
    }
}
