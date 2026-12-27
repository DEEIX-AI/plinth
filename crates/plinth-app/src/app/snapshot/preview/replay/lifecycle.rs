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

mod switches;
mod transitions;
