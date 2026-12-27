//! Exercise physical and text events through the complete dispatch route.
use super::*;

#[test]
fn arrows_while_composing_do_not_steal_the_candidate_or_collapse_a_selection() {
    let source = "甲乙丙丁\n\n后文";
    for mode in [PreviewMode::Preview, PreviewMode::Source] {
        let (mut app, dir) = live_editing_doc("md-ime-nav", source, "甲", |_| {});
        app.set_preview_mode(mode);
        settle(&mut app);
        let selection = plinth_core::Selection::new(3, 1);
        app.editor.active_mut().unwrap().selection = selection;
        app.on_ime(Ime::Preedit("zhong".into(), Some((5, 5))));
        for key in [
            NamedKey::ArrowRight,
            NamedKey::ArrowDown,
            NamedKey::Tab,
            NamedKey::Enter,
            NamedKey::Escape,
        ] {
            named_key(&mut app, key);
            assert_eq!(
                app.editor.active().unwrap().selection,
                selection,
                "{mode:?} {key:?}"
            );
            assert_eq!(doc_text(&app), source);
        }
        app.on_ime(Ime::Preedit(String::new(), None));
        app.on_ime(Ime::Commit("中".into()));
        assert_eq!(doc_text(&app), "甲中丁\n\n后文");
        Undo.apply(&mut app);
        assert_eq!(app.editor.active().unwrap().selection, selection);
        ExtendLeft.apply(&mut app);
        assert_eq!(
            app.editor.active().unwrap().selection,
            plinth_core::Selection::new(3, 0)
        );
        assert_eq!(doc_text(&app), source);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn raw_space_and_character_while_composing_cannot_write_a_second_copy() {
    use winit::keyboard::KeyCode;
    for mode in [PreviewMode::Preview, PreviewMode::Source] {
        let (mut app, dir) = live_editing_doc("md-ime-space", "甲乙", "甲", |_| {});
        app.set_preview_mode(mode);
        settle(&mut app);
        app.on_ime(Ime::Preedit("zhi".into(), Some((3, 3))));
        for action in [
            Character(" ", KeyCode::Space),
            Character("i", KeyCode::KeyI),
            Key(NamedKey::Backspace),
            Key(NamedKey::Delete),
        ] {
            action.apply(&mut app);
            assert_eq!(with_caret(&app), "甲|乙", "{mode:?} {action:?}");
        }
        app.on_ime(Ime::Commit("值".into()));
        assert_eq!(with_caret(&app), "甲值|乙");
        Undo.apply(&mut app);
        assert_eq!(with_caret(&app), "甲|乙");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn suggestions_defer_to_ime_then_take_enter_or_escape_once() {
    for accept in [true, false] {
        let (mut app, dir) = live_editing_doc("md-suggest-owner", "前文\n\n", "前文\n\n", |_| {});
        app.track_suggest();
        Type("/yinyong").apply(&mut app);
        app.track_suggest();
        settle(&mut app);
        let source = "前文\n\n/yinyong";
        assert_eq!(doc_text(&app), source);
        assert!(app.hits.suggest_card().is_some());
        let old = app.editor.active().unwrap().selection;
        let key = if accept {
            NamedKey::Enter
        } else {
            NamedKey::Escape
        };
        app.on_ime(Ime::Preedit("pin".into(), Some((3, 3))));
        named_key(&mut app, key);
        assert_eq!(app.editor.active().unwrap().selection, old);
        assert_eq!(doc_text(&app), source);
        app.on_ime(Ime::Preedit(String::new(), None));
        settle(&mut app);
        assert!(app.hits.suggest_card().is_some());
        named_key(&mut app, key);
        assert_eq!(doc_text(&app), if accept { "前文\n\n> " } else { source });
        settle(&mut app);
        assert!(app.hits.suggest_card().is_none());
        if accept {
            Undo.apply(&mut app);
            assert_eq!(doc_text(&app), source);
        } else {
            Type("7").apply(&mut app);
            assert_eq!(doc_text(&app), "前文\n\n/yinyong7");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
