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
