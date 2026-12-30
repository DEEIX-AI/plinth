//! The developer overlay may observe gestures, but cannot participate in them.
use super::*;
use crate::app::preview::markdown::trace::{Gesture, Row, State as Phase};
use plinth_richtext::lifecycle::Change;
use winit::keyboard::KeyCode;

#[test]
fn input_trace_only_keeps_four_redacted_results_in_the_current_view() {
    let (mut app, _dir) = open_case("trace-private", "原文", "原文", focused_editor);
    app.config.ui_markdown_input_trace = Some(true);
    Character("f", KeyCode::KeyF).apply(&mut app);
    assert!(app.input_trace_bounds().is_none());
    assert_eq!(app.recent_markdown_input().len(), 0);
    app.config.ui_developer_mode = Some(true);
    let panel = app
        .input_trace_bounds()
        .expect("enough room for both panels");
    assert!(app.performance_bounds().unwrap().bottom() < panel.y);
    let area = app.layout.editor;
    app.layout.editor.h = 315.;
    assert!(app.performance_bounds().is_none());
    assert!(app.input_trace_bounds().is_some());
    app.layout.editor.h = 110.;
    assert!(app.input_trace_bounds().is_none());
    app.layout.editor = area;
    Character("p", KeyCode::KeyP).apply(&mut app);
    app.on_ime(Ime::Preedit("private-candidate".into(), None));
    app.on_ime(Ime::Preedit(String::new(), None));
    app.on_ime(Ime::Commit("秘密".into()));
    assert_eq!(doc_text(&app), "原文fp秘密");
    let rows = |app: &App| app.recent_markdown_input().copied().collect::<Vec<_>>();
    assert_eq!(
        rows(&app),
        [
            Row {
                gesture: Gesture::Text,
                change: Change::Content,
                state: Phase::Caret
            },
            Row {
                gesture: Gesture::Compose,
                change: Change::Unchanged,
                state: Phase::Composing
            },
            Row {
                gesture: Gesture::EndPreedit,
                change: Change::Unchanged,
                state: Phase::Caret
            },
            Row {
                gesture: Gesture::Commit,
                change: Change::Content,
                state: Phase::Caret
            },
        ]
    );
    let last = rows(&app);
    settle(&mut app);
    paint_once(&mut app);
    assert_eq!(rows(&app), last);
    click_at(&mut app, 0);
    assert_eq!(rows(&app).len(), 4);
    assert_eq!(rows(&app)[0].gesture, Gesture::Compose);
    assert_eq!(rows(&app)[3].gesture, Gesture::Click);
    app.set_preview_mode(PreviewMode::Source);
    assert!(app.input_trace_bounds().is_none());
    assert_eq!(rows(&app).len(), 0);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    Key(NamedKey::ArrowRight).apply(&mut app);
    assert_eq!(rows(&app).len(), 1);
    let mut next = app.config.clone();
    next.ui_markdown_input_trace = Some(false);
    app.adopt_config(next);
    assert_eq!(app.recent_markdown_input().len(), 0);
    assert!(app.input_trace_bounds().is_none());
}

#[test]
fn input_trace_paints_without_changing_geometry_or_divider_history() {
    let text = "前文\n\n---\n\n后文";
    let run = |enabled| {
        let (mut app, _dir) = open_case("trace-geometry", text, text, focused_editor);
        app.config.ui_developer_mode = Some(true);
        app.config.ui_markdown_input_trace = Some(enabled);
        let mut states = Vec::new();
        for key in [
            Key(NamedKey::ArrowUp),
            Character("6", KeyCode::Digit6),
            Undo,
        ] {
            if key == Undo {
                super::super::interleaving::character_key(&mut app, "z", KeyCode::KeyZ, true);
            } else {
                key.apply(&mut app);
            }
            settle(&mut app);
            let md = &app.preview.markdown;
            let doc = app.replay_doc();
            let layout = md.session.layout.as_ref().unwrap();
            states.push((
                doc_text(&app),
                doc.selection,
                doc.history.version(),
                app.selected_rule(),
                layout.tops().to_vec(),
                layout.height(),
            ));
            if key == Key(NamedKey::ArrowUp) {
                assert_eq!(app.selected_rule(), Some(8..11));
                if enabled {
                    assert_eq!(
                        app.recent_markdown_input().last().unwrap().state,
                        Phase::SelectedRule
                    );
                }
            }
        }
        assert_eq!(states[1].0, "前文\n\n6\n\n后文");
        assert_eq!(doc_text(&app), text);
        assert_eq!(app.selected_rule(), Some(8..11));
        if !enabled {
            assert_eq!(app.recent_markdown_input().len(), 0);
        }
        if enabled {
            let last = app.recent_markdown_input().last().unwrap();
            assert_eq!(last.state, Phase::SelectedRule);
            assert_eq!(last.change, Change::Content);
            assert!(matches!(last.gesture, Gesture::Key("⌘Z" | "Ctrl+Z")));
            shoot(&mut app, "markdown-input-trace-divider");
        }
        let frame = app.frame.renderer.as_ref().unwrap();
        let image = frame.image().unwrap();
        let pixels = image.pixels.clone();
        let width = image.width as usize;
        let scale = frame.scale_factor();
        let rect = app.input_trace_bounds();
        (states, pixels, width, scale, rect)
    };
    let (expected, clean, _, _, _) = run(false);
    let (observed, pixels, width, scale, rect) = run(true);
    assert_eq!(expected, observed);
    let rect = rect.unwrap();
    let different = clean
        .iter()
        .zip(&pixels)
        .enumerate()
        .filter(|(i, (a, b))| {
            a != b && rect.contains((i % width) as f32 / scale, (i / width) as f32 / scale)
        })
        .count();
    assert!(
        different > 1000,
        "overlay missing, {different} changed pixels"
    );
}

#[test]
fn input_trace_does_not_follow_a_switch_or_record_a_field() {
    let (mut app, dir) = open_case("trace-scope", "文", "文", focused_editor);
    app.config.ui_developer_mode = Some(true);
    app.config.ui_markdown_input_trace = Some(true);
    app.focus = Focus::GlobalQuery;
    Key(NamedKey::ArrowLeft).apply(&mut app);
    assert_eq!(app.recent_markdown_input().len(), 0);
    app.focus = Focus::Editor;
    Key(NamedKey::ArrowLeft).apply(&mut app);
    assert_eq!(app.recent_markdown_input().len(), 1);
    let first = app.replay_doc().id;
    let other = dir.file("SECOND.md");
    std::fs::write(&other, "文").unwrap();
    app.open_path(&other);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    app.start_live_editing();
    settle(&mut app);
    assert_ne!(app.replay_doc().id, first);
    assert_eq!(app.recent_markdown_input().len(), 0);
}

#[test]
fn disabling_input_trace_clears_other_panes_of_the_same_note() {
    let (mut app, _dir) = open_case("trace-panes", "甲乙", "甲", focused_editor);
    app.config.ui_developer_mode = Some(true);
    app.config.ui_markdown_input_trace = Some(true);
    let doc = app.replay_doc().id;
    let original = app.editor.panes.focused;
    Key(NamedKey::ArrowLeft).apply(&mut app);
    assert_eq!(app.recent_markdown_input().len(), 1);

    app.run_action(crate::keymap::Action::SplitDown);
    settle(&mut app);
    assert_ne!(app.editor.panes.focused, original);
    assert_eq!(app.replay_doc().id, doc);
    let enabled = app.config.clone();
    let mut disabled = enabled.clone();
    disabled.ui_markdown_input_trace = Some(false);
    app.adopt_config(disabled);
    app.adopt_config(enabled);

    // 同一篇文档切回原窗格不会触发换文档时的清理。
    app.focus_pane(original);
    settle(&mut app);
    assert_eq!(app.editor.panes.focused, original);
    assert_eq!(app.replay_doc().id, doc);
    assert!(app.input_trace_bounds().is_some());
    assert_eq!(app.recent_markdown_input().len(), 0);
    Key(NamedKey::ArrowRight).apply(&mut app);
    assert_eq!(app.recent_markdown_input().len(), 1);
}

#[test]
fn input_trace_uses_source_bytes_for_a_task_after_chinese_prose() {
    let prefix = "> - [x] 中文旧项\n> - ";
    let (mut app, _dir) = open_case("trace-task", prefix, prefix, focused_editor);
    app.config.ui_developer_mode = Some(true);
    app.config.ui_markdown_input_trace = Some(true);
    app.config.markdown_auto_pair = Some(false);
    for action in [
        Character("[", KeyCode::BracketLeft),
        Character(" ", KeyCode::Space),
        Character("]", KeyCode::BracketRight),
    ] {
        action.apply(&mut app);
    }
    assert_eq!(with_caret(&app), format!("{prefix}[ ]|"));
    assert_eq!(
        app.recent_markdown_input().last().unwrap().state,
        Phase::PendingTask
    );
}

#[test]
fn input_trace_only_calls_a_complete_marker_a_handwritten_rule() {
    for (source, at, rule) in [
        ("成本", "成本", false),
        ("前文\n\n-", "前文\n\n-", false),
        ("前文\n\n--", "前文\n\n--", true),
        ("前文\n\n---", "前文\n\n---", false),
        ("~~~\n--\n~~~", "~~~\n--", false),
        ("---\ntitle: A\n--\n---", "---\ntitle: A\n--", false),
        ("    --", "    --", false),
    ] {
        let (mut app, _dir) = open_case("trace-rule", source, at, focused_editor);
        app.config.ui_developer_mode = Some(true);
        app.config.ui_markdown_input_trace = Some(true);
        Character("-", KeyCode::Minus).apply(&mut app);
        assert_eq!(
            app.recent_markdown_input().last().unwrap().state == Phase::TypedRule,
            rule,
            "{source:?} {:?}",
            with_caret(&app)
        );
    }
}

#[test]
fn desktop_menu_history_updates_the_trace_once_without_inventing_a_keystroke() {
    use crate::keymap::Action as Command;
    let (mut app, _dir) = open_case("trace-menu", "复核", "复核", focused_editor);
    app.config.ui_developer_mode = Some(true);
    app.config.ui_markdown_input_trace = Some(true);
    Character("7", KeyCode::Digit7).apply(&mut app);
    assert_eq!(app.recent_markdown_input().len(), 1);
    for (cmd, expected, count) in [(Command::Undo, "复核", 2), (Command::Redo, "复核7", 3)] {
        app.run_desktop_menu_action(cmd);
        assert_eq!(doc_text(&app), expected);
        assert_eq!(app.recent_markdown_input().len(), count);
        let row = app.recent_markdown_input().last().unwrap();
        assert_eq!(row.gesture, Gesture::Menu(cmd));
        assert_eq!(row.change, Change::Content);
        assert_eq!(row.state, Phase::Caret);
    }
    // 仍可派发的重做命令已经没有历史可走，不能把它记为改字。
    app.run_desktop_menu_action(Command::Redo);
    assert_eq!(app.recent_markdown_input().len(), 4);
    assert_eq!(
        app.recent_markdown_input().last().unwrap().change,
        Change::Unchanged
    );
    app.run_desktop_menu_action(Command::SelectAll);
    assert_eq!(app.recent_markdown_input().len(), 4);
    assert_eq!(
        app.recent_markdown_input().last().unwrap().state,
        Phase::Selection
    );
    assert_eq!(
        app.recent_markdown_input().last().unwrap().gesture,
        Gesture::Menu(Command::SelectAll)
    );
}
