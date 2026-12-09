use plinth_markdown as markdown;

use super::*;
use crate::{ByteOffset, Decoration, DecorationId, DecorationLayer, MarkStyle};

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
    state.remember_empty(1, 2, 10..12, 12);
    assert_eq!(
        state.matching_empty_paragraph(1, 2, Selection::point(12), false),
        Some((10, 12, 12))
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
fn visible_position_skips_hidden_list_marker_and_collapsed_separator() {
    let text = "第一段\n\n- 第二项\n";
    let rope = Rope::from_str(text);
    let parsed = markdown::parse(text);

    // 落在第二块 `- ` 标记内部向后移动时跳到正文开头「第」。
    let list_marker = rope.line_to_char(2) + 1;
    let second_text = rope.line_to_char(2) + 2;
    assert_eq!(
        visible_position(&rope, Some(&parsed), None, true, list_marker, true, 0),
        second_text
    );
    // 落在两块之间的折叠分隔空行上向后移动时跳到下一块正文开头。
    let sep_char = rope.line_to_char(1);
    assert_eq!(
        visible_position(&rope, Some(&parsed), None, true, sep_char, true, 0),
        second_text
    );
    // 落在两块之间的折叠分隔空行上向前移动时回到第一段行尾。
    assert_eq!(
        visible_position(&rope, Some(&parsed), None, true, sep_char, false, 0),
        line_end(&rope, 0)
    );
}

#[test]
fn live_state_reset_doc_and_leave_mode_clear_all_transients() {
    let mut state: LiveState<u64> = LiveState::default();
    state.set_layout_caret(1, 3, 25);
    state.finish_vertical_move(Some(1), true, 12, 3, 160.0);
    state.remember_empty(1, 3, 10..12, 12);
    state.advance_followed(Some((1, 12, 3)));

    // reset_doc 清除跨文档一切瞬态（不漏掉 goal / upstream / layout_caret / transient）
    state.reset_doc();
    assert_eq!(state.layout_caret_for(1, 3), None);
    assert!(!state.is_upstream(12, 3));
    assert_eq!(state.goal_x_for(12, 3, 10.0), 10.0);
    assert_eq!(
        state.matching_empty_paragraph(1, 3, Selection::point(12), false),
        None
    );

    // leave_mode 额外清除 editing 与 followed
    state.record_click(2, 8, true, 8, 4);
    state.advance_followed(Some((2, 8, 4)));
    state.leave_mode();
    assert!(!state.caret_shown_for(Some(2)));
    assert!(!state.is_upstream(8, 4));
    assert!(!state.sync_editing(2, 9, 5));
}

#[test]
fn leave_doc_mode_preserves_other_docs_editing_state() {
    let mut state: LiveState<u64> = LiveState::default();
    state.begin_editing(Some(1));
    state.begin_editing(Some(2));
    state.finish_vertical_move(Some(2), true, 12, 3, 160.0);
    state.advance_followed(Some((2, 12, 3)));

    state.leave_doc_mode(2);
    assert!(!state.caret_shown_for(Some(2)));
    assert!(state.caret_shown_for(Some(1)));
    assert!(!state.is_upstream(12, 3));

    state.forget_doc(1);
    assert!(!state.caret_shown_for(Some(1)));
}

#[test]
fn live_state_transient_mutual_exclusion_and_navigation_cleanup() {
    let mut state: LiveState<u64> = LiveState::default();
    state.remember_empty(1, 2, 10..12, 12);
    assert!(
        state
            .matching_empty_paragraph(1, 2, Selection::point(12), false)
            .is_some()
    );

    // 表格工具编辑与空段收回互斥
    state.record_table_edit(1, 2);
    assert_eq!(
        state.matching_empty_paragraph(1, 2, Selection::point(12), false),
        None
    );

    // 垂直移动或行首尾跳转自动清理过期空段
    state.remember_empty(1, 3, 14..16, 16);
    state.finish_vertical_move(Some(1), false, 20, 3, 90.0);
    assert_eq!(
        state.matching_empty_paragraph(1, 3, Selection::point(16), false),
        None
    );

    state.remember_empty(1, 4, 18..20, 20);
    state.finish_line_end_move(Some(1), true, 22, 4);
    assert_eq!(
        state.matching_empty_paragraph(1, 4, Selection::point(20), false),
        None
    );

    // 切换文档置入编辑态自动清理旧文档导航与瞬态
    state.remember_empty(1, 5, 22..24, 24);
    state.begin_editing(Some(2));
    assert_eq!(
        state.matching_empty_paragraph(1, 5, Selection::point(24), false),
        None
    );
    assert!(!state.is_upstream(22, 4));

    // VirtualTail 仅匹配指定文档版本，任何导航/重置都会静默清理
    state.enter_virtual_tail(2, 10);
    assert!(state.is_virtual_tail(2, 10));
    assert!(!state.is_virtual_tail(2, 11));
    assert!(state.caret_shown_for(Some(2)));
    state.clear_virtual_tail();
    assert!(!state.is_virtual_tail(2, 10));

    state.enter_virtual_tail(2, 10);
    state.finish_vertical_move(Some(2), false, 5, 10, 0.0);
    assert!(!state.is_virtual_tail(2, 10));
}

#[test]
fn follow_caret_scroll_handles_typewriter_and_edge_margins() {
    // 打字机模式 + 键盘移动：居中平滑滚动；已在中心 1px 内则不滚
    assert_eq!(
        follow_caret_scroll(200.0, 20.0, 0.0, 400.0, true, true),
        Some(ScrollFollow::Glide(10.0))
    );
    assert_eq!(
        follow_caret_scroll(200.0, 20.0, 10.5, 400.0, true, true),
        None
    );
    // 打字机模式 + 鼠标点击（keyed = false）：不强制居中，只做遮挡检查
    assert_eq!(
        follow_caret_scroll(200.0, 20.0, 0.0, 400.0, true, false),
        None
    );

    // 常规键盘模式：上下边缘各留一行余量（h.min(view/4)）
    assert_eq!(
        follow_caret_scroll(10.0, 20.0, 20.0, 400.0, false, true),
        Some(ScrollFollow::Jump(-10.0))
    );
    assert_eq!(
        follow_caret_scroll(390.0, 20.0, 0.0, 400.0, false, true),
        Some(ScrollFollow::Jump(30.0))
    );

    // 常规点击：余量为 0，完全在视口内返回 None，被下边缘遮挡才跳
    assert_eq!(
        follow_caret_scroll(380.0, 20.0, 0.0, 400.0, false, false),
        None
    );
    assert_eq!(
        follow_caret_scroll(390.0, 20.0, 0.0, 400.0, false, false),
        Some(ScrollFollow::Jump(10.0))
    );
}

#[test]
fn resolve_click_source_guards_document_revision_time_slop_and_count() {
    let mut state: LiveState<u64> = LiveState::default();
    let t0 = web_time::Instant::now();
    assert_eq!(
        state.resolve_click_source_at(1, 10, 1, 50.0, 60.0, 18, 5.0, 100, t0),
        18
    );
    // 同文档同版本 500ms 且容差内双击 -> 沿用初次单击偏移。
    assert_eq!(
        state.resolve_click_source_at(
            1,
            10,
            2,
            53.0,
            62.0,
            24,
            5.0,
            100,
            t0 + std::time::Duration::from_millis(200),
        ),
        18
    );
    // 版本号变化后不得复用旧偏移，避免文本变更导致双击错位。
    assert_eq!(
        state.resolve_click_source_at(
            1,
            11,
            2,
            51.0,
            60.0,
            24,
            5.0,
            100,
            t0 + std::time::Duration::from_millis(250),
        ),
        24
    );
    // 超出 500ms、超出半径或三击均回退当前命中位置并清缓存。
    assert_eq!(
        state.resolve_click_source_at(1, 11, 1, 10.0, 10.0, 5, 5.0, 100, t0),
        5
    );
    assert_eq!(
        state.resolve_click_source_at(
            1,
            11,
            2,
            10.0,
            10.0,
            9,
            5.0,
            100,
            t0 + std::time::Duration::from_millis(501),
        ),
        9
    );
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

    // 水平左移跨过隐藏的 `- ` 前缀或块间空行时返回跳过后的目标。
    let body_char = rope.line_to_char(2);
    let after_sep = horizontal_move_target(
        &rope,
        Some(&parsed),
        None,
        true,
        Selection::point(body_char),
        false,
        false,
        0,
    );
    assert_eq!(after_sep, Some(line_end(&rope, 0)));

    // settle_caret_target 在移动落入 `- ` 前缀内部时自动修正到正文开头。
    let settled = settle_caret_target(&rope, Some(&parsed), None, true, 0, Selection::point(1), 0);
    assert_eq!(settled, Some(Selection::point(2)));
}

#[test]
fn detached_session_settles_a_batch_and_migrates_decorations_once() {
    let old = "intro\n\n中文 🦀\n";
    let new = "expanded intro\n\n中文 🦀\n";
    let mut session = DocumentSession::default();
    session.reset(Some(7));
    session.dispatch(SessionInput::Settle {
        rope: &Rope::from_str(old),
        edit: None,
    });
    let mark = DecorationId(1);
    let start = old.find("中文").unwrap();
    session.decorations.upsert(Decoration::mark(
        mark,
        DecorationLayer::Diagnostic,
        ByteOffset::range(start..old.len() - 1),
        MarkStyle::Dimmed(0.5),
    ));
    session.dispatch(SessionInput::Settle {
        rope: &Rope::from_str(new),
        edit: Some((
            ByteOffset::range(0..0),
            ByteOffset::range(0.."expanded ".len()),
        )),
    });
    assert_eq!(
        session.parsed.as_deref(),
        Some(&plinth_markdown::parse(new))
    );
    assert_eq!(
        session.decorations.get(mark).unwrap().range,
        ByteOffset::range(new.find("中文").unwrap()..new.len() - 1)
    );
    assert!(session.unmount_view().is_none());
    assert_eq!(session.doc_id, Some(7));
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

    session.commit_reparse(4);
    assert_eq!(session.checked_revision, Some(4));
    assert_eq!(session.parse_serial, serial_after_reset + 2);

    session.invalidate_parsed();
    assert_eq!(session.checked_revision, None);
    assert_eq!(session.parse_serial, serial_after_reset + 3);

    session.set_preserve_line_breaks(true);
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
    assert_eq!(session.parse_serial, serial_after_reset + 4);
}
