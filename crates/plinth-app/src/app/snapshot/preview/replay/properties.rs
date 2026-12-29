//! 可编辑预览只把正文交给按键。面板、源码和历史各走自己的入口。
use super::*;
use winit::keyboard::KeyCode;

#[test]
fn typing_from_a_collapsed_property_moves_into_the_body_before_pairing() {
    for eol in ENDINGS {
        let header = "---\nname: 笔记\n---\n\n".replace('\n', eol);
        let source = format!("{header}写作");
        let trace = compare(
            "从隐藏属性进入正文",
            &source,
            "name: ",
            &[Character("~", KeyCode::Backquote), Commit("中"), Undo, Redo],
        );
        for (step, suffix) in [
            (0, "~|~写作"),
            (1, "~中|~写作"),
            (2, "~|~写作"),
            (3, "~中|~写作"),
        ] {
            trace.expect_at(step, &format!("{header}{suffix}"), "属性保护");
        }
    }
}

#[test]
fn select_all_and_the_first_keystroke_preserve_a_properties_only_note() {
    for eol in ENDINGS {
        for suffix in ["", "\n", "\n\n"] {
            let header = format!("---\nname: 笔记\n---{suffix}").replace('\n', eol);
            let (mut app, _dir) = open_case("md-properties-only", &header, "name: ", no_animation);
            assert!(app.property_body_start().is_some(), "{header:?}");
            assert!(app.live_select_all());
            assert!(
                app.replay_doc().selection.is_empty(),
                "{header:?} {:?}",
                app.replay_doc().selection
            );
            Commit("新").apply(&mut app);
            settle(&mut app);
            let edited = doc_text(&app);
            assert!(edited.starts_with(&header), "{edited:?}");
            assert!(edited.ends_with(&format!("{eol}新")), "{edited:?}");
            assert!(app.property_body_start().is_some(), "{edited:?}");
            assert_parsed_matches_full(&app);
            Undo.apply(&mut app);
            assert_eq!(doc_text(&app), header);
            Redo.apply(&mut app);
            assert_eq!(doc_text(&app), edited);
        }
    }
}

#[test]
fn a_late_parse_never_exposes_the_header_to_body_backspace() {
    for eol in ENDINGS {
        let prefix = "---\nname: 笔记\n---\n\n".replace('\n', eol);
        let source = format!("{prefix}写作");
        let (mut app, _dir) = open_case("md-keep-header", &source, &prefix, no_animation);
        let held = app.preview.markdown.session.parsed.clone().unwrap();
        app.preview.markdown.background_only = true;
        Commit("新").apply(&mut app);
        app.advance_markdown();
        set_caret(&mut app, &prefix, true);
        let revision = app.replay_doc().revision;
        assert!(!app.parse_is_current());
        assert_eq!(app.property_body_start(), Some(prefix.chars().count()));
        Key(NamedKey::Backspace).apply(&mut app);
        assert_eq!(app.replay_doc().revision, revision);
        assert_eq!(doc_text(&app), format!("{prefix}新写作"));
        drop(held);
        settle(&mut app);
        assert_parsed_matches_full(&app);
    }
}

#[test]
fn extra_blank_lines_belong_to_the_body_and_source_can_edit_the_fields() {
    for eol in ENDINGS {
        let prefix = "---\nname: 笔记\n---\n".replace('\n', eol);
        let source = format!("{prefix}{eol}{eol}");
        let (mut app, _dir) = open_case("md-properties-empty", &source, "name: ", no_animation);
        assert!(app.live_select_all());
        assert_eq!(
            app.replay_doc().selection.range(),
            prefix.chars().count()..source.chars().count(),
            "{source:?}"
        );
        Clipboard("正文").apply(&mut app);
        assert_eq!(doc_text(&app), format!("{prefix}正文"));
        Undo.apply(&mut app);
        assert_eq!(doc_text(&app), source);
        app.set_preview_mode(plinth_editor::PreviewMode::Source);
        set_caret(&mut app, "name: ", true);
        Commit("新").apply(&mut app);
        assert_eq!(doc_text(&app), source.replace("笔记", "新笔记"));
        Undo.apply(&mut app);
        assert_eq!(doc_text(&app), source);
    }
}

#[test]
fn pasting_a_url_uses_only_the_selected_body_even_when_the_anchor_is_hidden() {
    use plinth_core::Selection;
    let header = "---\nname: 笔记\n---\n\n";
    let source = format!("{header}正文");
    for reversed in [false, true] {
        let (mut app, _dir) = open_case("md-properties-url", &source, "name: ", no_animation);
        let doc = app.editor.active_mut().unwrap();
        let from = doc.selection.head;
        let to = source.chars().count();
        doc.selection = if reversed {
            Selection::new(to, from)
        } else {
            Selection::new(from, to)
        };
        Clipboard("https://example.org/").apply(&mut app);
        assert_eq!(
            doc_text(&app),
            format!("{header}[正文](https://example.org/)")
        );
        Undo.apply(&mut app);
        assert_eq!(doc_text(&app), source);
    }
}

#[test]
fn extra_carets_never_write_to_collapsed_metadata() {
    use plinth_core::Selection;
    let header = "---\nname: 笔记\n---\n\n";
    let source = format!("{header}正文");
    let (mut app, _dir) = open_case("md-properties-cursors", &source, "name: ", no_animation);
    let doc = app.editor.active_mut().unwrap();
    let hidden = doc.selection;
    let end = Selection::point(source.chars().count());
    doc.set_selections(vec![hidden, end], 1);
    app.run(plinth_editor::Command::Insert("新".into()));
    assert_eq!(doc_text(&app), format!("{header}新正文新"));
    Undo.apply(&mut app);
    assert_eq!(doc_text(&app), source);
    app.editor
        .active_mut()
        .unwrap()
        .set_selections(vec![Selection::point(header.chars().count()), end], 1);
    app.run(plinth_editor::Command::Backspace { word: false });
    assert_eq!(doc_text(&app), source);
}

#[test]
fn returning_to_a_single_separator_recomputes_the_first_editable_position() {
    for eol in ENDINGS {
        let prefix = "---\nname: 笔记\n---\n\n".replace('\n', eol);
        let note = format!("{prefix}写作");
        let replay = compare(
            "连续空行删回一行",
            &note,
            "name: ",
            &[
                HardBreak,
                Key(NamedKey::Enter),
                Key(NamedKey::ArrowUp),
                Key(NamedKey::Backspace),
                Commit("中"),
                Undo,
                Redo,
            ],
        );
        for (i, suffix) in [(4, "中|写作"), (6, "中|写作")] {
            replay.expect_at(i, &format!("{prefix}{suffix}"), "空行折回分隔行");
        }
        assert_eq!(replay.states[5].text.to_string(), note);
    }
}
