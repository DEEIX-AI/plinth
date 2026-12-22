//! Stage 4 cross-feature orthogonal combination matrix tests:
//! M5: Cross-Container Selection Replace + Undo/Redo + `PreserveLineBreaks` Toggle

use super::*;

pub(super) fn assert_parsed_matches_full(app: &App) -> plinth_preview::markdown::Markdown {
    assert!(
        app.preview
            .markdown
            .is_checked(app.editor.active().unwrap()),
        "尚未追平当前原文"
    );
    let text = doc_text(app);
    let parsed = app
        .preview
        .markdown
        .session
        .parsed
        .as_deref()
        .expect("live session parsed AST must exist");
    let full = plinth_preview::markdown::parse_with_options(&text, app.markdown_parse_options());
    assert_eq!(
        parsed, &full,
        "incremental AST drifted from full parse for {text:?}"
    );
    full
}

#[test]
fn m5_cross_container_replace_undo_redo_and_line_breaks_toggle() {
    use plinth_richtext::{ByteOffset, Decoration, DecorationId, DecorationLayer, MarkStyle};

    let initial = "> quote start\n> quote end\n\n- list one\n- list two\n\nTail\n";
    let (mut app, dir) = live_doc("matrix-m5", initial);
    settle(&mut app);

    // Register a persistent decoration on `Tail` and verify it maps + survives line-break toggle.
    let tail_start = initial.find("Tail").unwrap();
    app.preview
        .markdown
        .session
        .decorations
        .upsert(Decoration::mark(
            DecorationId(901),
            DecorationLayer::Annotation,
            ByteOffset::range(tail_start..tail_start + "Tail".len()),
            MarkStyle::SolidUnderline(plinth_render::Color::hex(0x44aa88)),
        ));

    // 1. Cross-container selection replace (from `quote end` across blank gap into `list one`).
    let from = initial.find("quote end").unwrap();
    let to = initial.find("list one").unwrap() + "list one".len();
    {
        let doc = app.editor.active_mut().unwrap();
        let rope = doc.text().rope().unwrap();
        doc.selection = plinth_core::Selection::new(rope.byte_to_char(from), rope.byte_to_char(to));
    }
    app.start_live_editing();
    app.run(plinth_editor::Command::Insert("merged line".into()));
    settle(&mut app);
    assert!(doc_text(&app).contains("merged line"));
    assert_parsed_matches_full(&app);

    let new_tail_start = doc_text(&app).find("Tail").unwrap();
    assert_eq!(
        app.preview
            .markdown
            .session
            .decorations
            .get(DecorationId(901))
            .map(|d| d.range.clone()),
        Some(ByteOffset::range(
            new_tail_start..new_tail_start + "Tail".len()
        ))
    );

    // 2. Toggle MarkdownPreserveLineBreaks off & on while keeping decoration & live editing active.
    app.settings_toggle(crate::layout::Setting::MarkdownPreserveLineBreaks);
    settle(&mut app);
    assert!(!app.markdown_preserve_line_breaks());
    assert!(app.live_editing());
    assert!(
        app.preview
            .markdown
            .session
            .decorations
            .get(DecorationId(901))
            .is_some()
    );
    assert_parsed_matches_full(&app);

    app.settings_toggle(crate::layout::Setting::MarkdownPreserveLineBreaks);
    settle(&mut app);
    assert!(app.markdown_preserve_line_breaks());
    assert_parsed_matches_full(&app);

    // 3. Undo and Redo restore exact cross-container source and decoration anchor.
    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), initial);
    assert_parsed_matches_full(&app);

    app.run(plinth_editor::Command::Redo);
    settle(&mut app);
    assert!(doc_text(&app).contains("merged line"));
    assert_parsed_matches_full(&app);

    let _ = std::fs::remove_dir_all(&dir);
}
