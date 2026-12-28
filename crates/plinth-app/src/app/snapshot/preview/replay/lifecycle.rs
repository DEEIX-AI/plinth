//! Typing groups depend on navigation, not frame cadence.
use super::*;

#[test]
fn crossing_a_paragraph_separates_typing_without_a_new_undo_step() {
    for eol in ["\n", "\r\n"] {
        for frames in 0..3 {
            let prefix = format!("前文{eol}{eol}");
            let suffix = format!("{eol}{eol}后文");
            let (mut app, dir) = live_editing_doc(
                "md-history-leave",
                &format!("{prefix}{suffix}"),
                &prefix,
                |app| app.config.ui_animations = Some(false),
            );
            for c in ["a", "b", "c"] {
                Type(c).apply(&mut app);
            }
            settle(&mut app);
            let history = app.editor.active().unwrap().history.version();
            Key(NamedKey::ArrowDown).apply(&mut app);
            assert!(app.live_caret_source().unwrap() > prefix.len() + 3);
            match frames {
                0 => (),
                1 => paint_once(&mut app),
                _ => settle(&mut app),
            }
            Key(NamedKey::ArrowUp).apply(&mut app);
            assert_eq!(with_caret(&app), format!("{prefix}abc|{suffix}"));
            assert_eq!(app.editor.active().unwrap().history.version(), history);
            Type("7").apply(&mut app);
            assert_eq!(with_caret(&app), format!("{prefix}abc7|{suffix}"));
            Undo.apply(&mut app);
            assert_eq!(with_caret(&app), format!("{prefix}abc|{suffix}"));
            assert_eq!(app.editor.active().unwrap().history.version(), history);
            Redo.apply(&mut app);
            assert_eq!(with_caret(&app), format!("{prefix}abc7|{suffix}"));
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn a_paint_cannot_confirm_a_heading_but_an_explicit_jump_can() {
    let lead = "前文\n\n";
    let (mut app, dir) = live_editing_doc("md-draft-jump", lead, lead, |app| {
        app.config.ui_animations = Some(false);
    });
    Type("# 标题").apply(&mut app);
    settle(&mut app);
    let start = Some(lead.len());
    assert_eq!(app.draft_heading_start(), start);
    let end = app.editor.active().unwrap().selection.head;
    // Inject a raw, temporary caret for measurement. No input event occurred.
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(0);
    settle(&mut app);
    assert_eq!(app.draft_heading_start(), None);
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(end);
    assert_eq!(app.draft_heading_start(), start);
    app.select(0, 0);
    app.select(end, end);
    assert_eq!(app.draft_heading_start(), None);
    std::fs::remove_dir_all(dir).unwrap();
}

mod cursors;
mod switches;
mod transitions;

#[test]
fn first_direct_edit_activates_the_caret_before_any_paint() {
    for action in [Type("字"), Clipboard("文"), Key(NamedKey::ArrowRight)] {
        let (mut app, dir) = live_doc("read-to-write", "开头\n\n后文");
        assert!(!app.live_caret_shown(), "{action:?}");
        action.apply(&mut app);
        assert!(
            app.live_caret_shown(),
            "{action:?} 必须在事件结束前进入编辑态"
        );
        let id = app.editor.active().unwrap().id;
        let before = app.markdown_point();
        for _ in 0..2 {
            paint_once(&mut app);
            assert!(app.live_caret_shown());
            assert_eq!(app.markdown_point(), before);
            assert_eq!(app.editor.active().unwrap().id, id);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn restoring_a_source_position_while_reading_does_not_start_typing_on_repaint() {
    let (mut app, dir) = live_doc(
        "read-with-restored-position",
        "开头\n\n正文 **粗体**\n\n后文",
    );
    assert!(!app.live_caret_shown());
    // 宿主恢复一个保存位置，未收到点击、输入或导航事件。
    set_caret(&mut app, "正文 **粗", true);
    let before = app.markdown_point();
    let fonts = app.frame.renderer.as_ref().unwrap().font_system();
    app.layout_markdown_for_navigation(&fonts);
    assert!(!app.live_caret_shown());
    settle(&mut app);
    assert_eq!(app.markdown_point(), before);
    assert!(!app.live_caret_shown());
    Key(NamedKey::ArrowLeft).apply(&mut app);
    assert!(app.live_caret_shown());
    assert_eq!(
        app.editor.active().unwrap().selection.head,
        "开头\n\n正文 **".chars().count()
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn revealing_a_search_match_is_an_explicit_selection_before_paint() {
    let (mut app, dir) = live_doc("read-to-search", "第一段\n\n第二段");
    assert!(!app.live_caret_shown());
    let old = app.markdown_point().unwrap();
    app.reveal_match(5, 8);
    assert!(app.live_caret_shown());
    let selected = app.markdown_point().unwrap();
    assert_eq!(selected.history, old.history);
    assert_eq!(selected.revision, old.revision);
    assert_eq!(selected.selection, plinth_core::Selection::new(5, 8));
    Commit("新").apply(&mut app);
    assert_eq!(doc_text(&app), "第一段\n\n新");
    Undo.apply(&mut app);
    assert_eq!(doc_text(&app), "第一段\n\n第二段");
    assert_eq!(app.editor.active().unwrap().selection, selected.selection);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn final_frame_requires_two_current_observations_and_reports_exhaustion() {
    let (mut app, dir) = live_editing_doc(
        "md-observations",
        "第一段\n\n中间\n\n后文",
        "中间",
        |app| app.config.ui_animations = Some(false),
    );
    let expected = app.markdown_point();
    let reason = settlement::converge(&mut app, 1).unwrap_err();
    assert!(
        reason.contains("未收敛") && reason.contains("两次"),
        "{reason}"
    );
    assert_eq!(
        settlement::converge(&mut app, 2).map(|(rounds, _)| rounds),
        Ok(2)
    );
    assert_eq!(app.markdown_point(), expected);
    app.preview.markdown.background_only = true;
    Commit("字").apply(&mut app);
    paint_once(&mut app);
    assert_eq!(doc_text(&app), "第一段\n\n中间字\n\n后文");
    assert_live_settled(&mut app);
    assert!(app.markdown_hits_current());
    assert_parsed_matches_full(&app);
    std::fs::remove_dir_all(dir).unwrap();
}
