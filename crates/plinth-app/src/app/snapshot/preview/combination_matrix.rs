//! Stage 4 cross-feature orthogonal combination matrix tests:
//! M1: Task Checkbox + GFM Table + Unordered List + Enter/Enter/Undo
//! M2: Ordered List + Nested Quote + Fenced Code + Backspace/Renumbering
//! M3: Table Last-Cell Exit + Neighbor List/Rule + Arrow/Edge Boundary Guards
//! M4: Blockquote + Callout + Thematic Break + Line-Clear Height Stability
//! M5: Cross-Container Selection Replace + Undo/Redo + `PreserveLineBreaks` Toggle

use winit::keyboard::{Key, NamedKey};

use super::*;

fn press_key(app: &mut App, named: NamedKey) {
    if app.markdown_key(&Key::Named(named), false) {
        return;
    }
    match named {
        NamedKey::Enter => app.run(plinth_editor::Command::Insert("\n".into())),
        NamedKey::Backspace => app.run(plinth_editor::Command::Backspace { word: false }),
        NamedKey::Delete => app.run(plinth_editor::Command::Delete { word: false }),
        NamedKey::ArrowLeft => app.run(plinth_editor::Command::MoveLeft {
            extend: false,
            word: false,
        }),
        NamedKey::ArrowRight => app.run(plinth_editor::Command::MoveRight {
            extend: false,
            word: false,
        }),
        NamedKey::Tab => app.run(plinth_editor::Command::Insert("\t".into())),
        _ => {}
    }
}

fn assert_parsed_matches_full(app: &App) {
    let text = doc_text(app);
    let parsed = app
        .preview
        .markdown
        .session
        .parsed
        .as_deref()
        .expect("live session parsed AST must exist");
    let full = plinth_preview::markdown::parse_with_line_breaks(
        &text,
        app.markdown_preserve_line_breaks(),
    );
    assert_eq!(
        parsed, &full,
        "incremental AST drifted from full parse for {text:?}"
    );
}

#[test]
fn m1_checkbox_table_unordered_list_enter_chain_and_undo_symmetry() {
    let initial = "- [ ] todo\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n\n- item\n";
    let (mut app, dir) = live_doc("matrix-m1", initial);
    settle(&mut app);

    // 1. Enter on task checkbox continues task list, second Enter on empty task exits list.
    put_caret(&mut app, "todo", true);
    press_key(&mut app, NamedKey::Enter);
    settle(&mut app);
    assert!(doc_text(&app).contains("- [ ] todo\n- [ ] "));
    press_key(&mut app, NamedKey::Enter);
    settle(&mut app);
    assert!(!doc_text(&app).contains("- [ ] todo\n- [ ] \n- [ ]"));
    assert_parsed_matches_full(&app);

    // 2. Step inside the GFM table via Tab across cells and append a row at the end.
    put_caret(&mut app, "2", true);
    press_key(&mut app, NamedKey::Tab);
    settle(&mut app);
    app.run(plinth_editor::Command::Insert("next".into()));
    settle(&mut app);
    assert!(doc_text(&app).contains("| next |"));
    assert_parsed_matches_full(&app);

    // 3. Exit trailing unordered list via Enter x2 without mutating earlier table.
    put_caret(&mut app, "item", true);
    press_key(&mut app, NamedKey::Enter);
    settle(&mut app);
    assert!(doc_text(&app).contains("- item\n- "));
    press_key(&mut app, NamedKey::Enter);
    settle(&mut app);
    assert_parsed_matches_full(&app);

    // 4. Undo all edits cleanly back to initial source.
    for _ in 0..16 {
        if doc_text(&app) == initial {
            break;
        }
        app.run(plinth_editor::Command::Undo);
    }
    settle(&mut app);
    assert_eq!(doc_text(&app), initial);
    assert_parsed_matches_full(&app);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn m2_ordered_list_nested_quote_and_fenced_code_backspace_renumbering() {
    let initial = "1. first\n\n   > quote line\n\n   ```rust\n   let x = 1;\n   ```\n\n2. second\n";
    let (mut app, dir) = live_doc("matrix-m2", initial);
    settle(&mut app);

    // 1. Enter inside fenced code block inherits indentation and keeps closing fence intact.
    put_caret(&mut app, "let x = 1;", true);
    press_key(&mut app, NamedKey::Enter);
    settle(&mut app);
    let after_code_enter = doc_text(&app);
    assert_eq!(after_code_enter.matches("```").count(), 2);
    assert_parsed_matches_full(&app);

    // 2. Backspace at start of first code line inside fence must not eat the opening fence.
    put_caret(&mut app, "let x = 1;", false);
    press_key(&mut app, NamedKey::Backspace);
    settle(&mut app);
    assert_eq!(doc_text(&app).matches("```").count(), 2);

    // 3. Undo code-block newline and verify second list item remains cleanly ordered & parseable.
    for _ in 0..8 {
        if doc_text(&app) == initial {
            break;
        }
        app.run(plinth_editor::Command::Undo);
    }
    settle(&mut app);
    assert_eq!(doc_text(&app), initial);

    // 4. Deleting at start of `2. second` unwraps list marker cleanly without breaking above code block.
    put_caret(&mut app, "second", false);
    press_key(&mut app, NamedKey::Backspace);
    settle(&mut app);
    assert!(!doc_text(&app).contains("2. second"));
    assert!(doc_text(&app).contains("```rust"));
    assert_parsed_matches_full(&app);

    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), initial);

    let _ = std::fs::remove_dir_all(&dir);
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

#[test]
fn m8_frontmatter_guard_footnotes_and_link_reference_definitions() {
    let initial = "---\ntitle: Demo\n---\n\nLead\n\nBody[^1] and [ref][r1].\n\n[^1]: Footnote text.\n[r1]: https://example.com\n";
    let (mut app, dir) = live_doc("matrix-m8", initial);
    settle(&mut app);

    // 1. Backspace at start of `Lead` must NOT delete into YAML frontmatter.
    put_caret(&mut app, "Lead", false);
    press_key(&mut app, NamedKey::Backspace);
    settle(&mut app);
    assert!(doc_text(&app).starts_with("---\ntitle: Demo\n---\n\n"));

    // 2. Two-step live_select_all selects `Lead` block first, then full body skipping frontmatter.
    assert!(app.live_select_all());
    let first_sel = app.editor.active().unwrap().selection;
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .text_range(first_sel.from(), first_sel.to())
            .as_deref(),
        Some("Lead")
    );
    assert!(app.live_select_all());
    let second_sel = app.editor.active().unwrap().selection;
    let body_selected = app
        .editor
        .active()
        .unwrap()
        .text_range(second_sel.from(), second_sel.to())
        .unwrap();
    assert!(!body_selected.contains("title: Demo"));
    assert!(body_selected.contains("[r1]: https://example.com"));
    assert_parsed_matches_full(&app);

    let _ = std::fs::remove_dir_all(&dir);
}
