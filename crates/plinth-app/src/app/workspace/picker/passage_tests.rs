//! 手动控制通知顺序，不依赖磁盘和后台线程的速度。
use super::App;
use crate::app::{BackgroundJob, snapshot};
use plinth_editor::PreviewMode;

#[test]
fn quick_passage_yields_to_markdown_ime_before_commit() {
    use crate::app::Focus;
    use plinth_editor::Command;
    use winit::event::Ime;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("note.md");
    let original = "首段\n\n## 目标\n";
    std::fs::write(&path, original).unwrap();
    for mode in [PreviewMode::Preview, PreviewMode::Source] {
        for clear in [false, true] {
            let mut app = snapshot::blank_app(false);
            app.open_path(&path);
            app.set_preview_mode(mode);
            app.focus = Focus::Editor;
            app.go_to(0, 0, 0);
            if mode == PreviewMode::Preview {
                app.start_live_editing();
                snapshot::settle_markdown(&mut app, 4);
            }

            // The search already opened the note. Deliver its passage only
            // after the user starts composing at the visible insertion point.
            app.begin_passage_jump().unwrap().send(Some(2)).unwrap();
            app.on_ime(Ime::Preedit("pin".into(), Some((3, 3))));
            if clear {
                app.on_ime(Ime::Preedit(String::new(), None));
            }
            app.finished(BackgroundJob::QuickPassageLocated);
            app.on_ime(Ime::Commit("拼".into()));
            let doc = app.editor.active().unwrap();
            assert_eq!(
                doc.text().rope().unwrap().to_string(),
                format!("拼{original}")
            );
            assert_eq!(doc.selection.head, 1);
            app.run(Command::Undo);
            let doc = app.editor.active().unwrap();
            assert_eq!(doc.text().rope().unwrap().to_string(), original);
            assert_eq!(doc.selection.head, 0);
        }
    }
}

#[test]
fn quick_passage_respects_manual_scroll_in_both_markdown_views() {
    use winit::event::{MouseScrollDelta, TouchPhase};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("long.md");
    std::fs::write(&path, "一段正文\n\n".repeat(160)).unwrap();
    for mode in [PreviewMode::Source, PreviewMode::Preview] {
        let mut app = snapshot::blank_app(false);
        app.open_path(&path);
        app.set_preview_mode(mode);
        app.go_to(0, 0, 0);
        snapshot::settle_markdown(&mut app, 4);
        let area = app.layout.editor;
        app.pointer.mouse = (area.x + area.w * 0.5, area.y + area.h * 0.5);
        let position = |app: &App| match mode {
            PreviewMode::Source => app.editor.active().unwrap().scroll_line,
            _ => f64::from(app.preview.markdown.scroll()),
        };
        app.begin_passage_jump().unwrap().send(Some(240)).unwrap();
        let delta = MouseScrollDelta::PixelDelta(winit::dpi::PhysicalPosition::new(0., -280.));
        app.on_wheel_event(delta, TouchPhase::Started);
        let scrolled = position(&app);
        assert!(scrolled > 0., "{mode:?}");
        app.finished(BackgroundJob::QuickPassageLocated);
        assert_eq!(app.editor.active().unwrap().selection.head, 0, "{mode:?}");
        assert_eq!(position(&app), scrolled, "{mode:?}");
    }
}

#[test]
fn quick_passage_respects_newer_navigation_even_at_the_same_position() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("note.md");
    let other = dir.path().join("other.md");
    std::fs::write(&path, "x\nx\n## 目标\n").unwrap();
    std::fs::write(&other, "第二篇").unwrap();
    let mut app = snapshot::blank_app(false);
    app.open_path(&path);
    app.set_preview_mode(PreviewMode::Source);
    app.go_to(0, 0, 0);
    let id = app.editor.active().unwrap().id;
    let finish = |app: &mut App| app.finished(BackgroundJob::QuickPassageLocated);
    let check = |app: &mut App, act: &dyn Fn(&mut App)| {
        app.begin_passage_jump().unwrap().send(Some(2)).unwrap();
        act(app);
        let doc = app.editor.active().unwrap();
        assert_eq!(doc.id, id);
        let primary = doc.selection;
        let extra = doc.extra_selections().to_vec();
        finish(app);
        let doc = app.editor.active().unwrap();
        assert_eq!(doc.selection, primary);
        assert_eq!(doc.extra_selections(), extra.as_slice());
    };
    check(&mut app, &|app| app.go_to(0, 0, 0));
    check(&mut app, &|app| {
        app.set_preview_mode(PreviewMode::Preview);
        app.set_preview_mode(PreviewMode::Source);
    });
    check(&mut app, &|app| {
        app.open_path(&other);
        assert_ne!(app.editor.active().unwrap().id, id);
        app.open_path(&path);
    });
    let original = app.editor.panes.focused;
    app.run_action(crate::keymap::Action::SplitDown);
    let sibling = app.editor.panes.focused;
    assert_ne!(sibling, original);
    app.focus_pane(original);
    check(&mut app, &|app| {
        app.focus_pane(sibling);
        app.focus_pane(original);
    });

    // Opening a new search supersedes the first. A late notification must
    // leave the new channel intact. Visiting a pane for paint is harmless.
    app.begin_passage_jump().unwrap().send(Some(1)).unwrap();
    app.open_picker();
    app.close_picker();
    assert!(app.overlays.picker.passage_jump.is_none());
    let latest = app.begin_passage_jump().unwrap();
    finish(&mut app);
    assert_eq!(app.editor.active().unwrap().selection.head, 0);
    app.with_pane(sibling, |app| app.cancel_pending_text_jump());
    latest.send(Some(2)).unwrap();
    finish(&mut app);
    assert_eq!(app.editor.active().unwrap().selection.head, 4);

    app.select(0, 1);
    check(&mut app, &|app| {
        app.select_all_occurrences();
        assert_eq!(app.editor.active().unwrap().extra_selections().len(), 1);
    });
}
