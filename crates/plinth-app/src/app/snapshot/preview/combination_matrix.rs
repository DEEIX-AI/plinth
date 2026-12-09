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
fn m3_table_exit_and_neighbor_list_rule_arrow_edge_guards() {
    let initial = "Above\n\n| h1 | h2 |\n| --- | --- |\n| v1 | v2 |\n\n---\n\n- after\n";
    let (mut app, dir) = live_doc("matrix-m3", initial);
    settle(&mut app);

    // 1. Delete from end of paragraph above table lands inside first header cell (never before `|`).
    put_caret(&mut app, "Above", true);
    press_key(&mut app, NamedKey::Delete);
    settle(&mut app);
    let caret_after_del = app.live_caret_source().unwrap();
    let expected_h1 = doc_text(&app).find("h1").unwrap();
    assert_eq!(caret_after_del, expected_h1);

    // 2. Horizontal movement inside header row never lands on the hidden delimiter row.
    put_caret(&mut app, "h2", true);
    press_key(&mut app, NamedKey::ArrowRight);
    press_key(&mut app, NamedKey::ArrowRight);
    settle(&mut app);
    let caret_after_arrows = app.live_caret_source().unwrap();
    let delim_start = doc_text(&app).find("| ---").unwrap();
    let delim_end = doc_text(&app).find("| v1").unwrap();
    assert!(
        !(delim_start..delim_end).contains(&caret_after_arrows),
        "caret must never land inside delimiter row: caret={caret_after_arrows}, range={delim_start}..{delim_end}"
    );

    // 3. Tab at end of last row appends empty row; Enter on empty last row exits table cleanly.
    put_caret(&mut app, "v2", true);
    press_key(&mut app, NamedKey::Tab);
    settle(&mut app);
    assert!(doc_text(&app).contains("|  |  |"));
    press_key(&mut app, NamedKey::Enter);
    settle(&mut app);
    assert!(!doc_text(&app).contains("|  |  |"));
    assert_eq!(doc_text(&app).matches("---").count(), 3);
    assert_parsed_matches_full(&app);

    // 4. Undo restores initial table.
    for _ in 0..8 {
        if doc_text(&app) == initial {
            break;
        }
        app.run(plinth_editor::Command::Undo);
    }
    settle(&mut app);
    assert_eq!(doc_text(&app), initial);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn m4_blockquote_callout_thematic_break_and_clear_line_height_stability() {
    let initial = "> [!NOTE]\n> body\n\n> alpha\n> ---\n> beta\n\nAnchor\n";
    let (mut app, dir) = live_doc("matrix-m4", initial);
    settle(&mut app);

    let tail_y = |app: &App| -> f32 {
        let pos = doc_text(app).find("Anchor").unwrap();
        app.preview
            .markdown
            .session
            .layout
            .as_ref()
            .and_then(|laid| laid.caret_point(pos))
            .map(|(_, y, _)| y)
            .expect("tail caret point")
    };

    // 1. Clearing `body` inside callout preserves row/tail vertical stability.
    put_caret(&mut app, "body", true);
    paint(&mut app);
    let tail_before = tail_y(&app);
    for _ in 0.."body".chars().count() {
        press_key(&mut app, NamedKey::Backspace);
    }
    settle(&mut app);
    assert!(
        app.preview
            .markdown
            .session
            .layout
            .as_ref()
            .unwrap()
            .caret_point(app.live_caret_source().unwrap())
            .is_some(),
        "empty callout body line must preserve a valid caret point"
    );
    assert!(
        (tail_y(&app) - tail_before).abs() <= 1.0,
        "clearing callout body text must not collapse vertical height: before={tail_before}, after={}",
        tail_y(&app)
    );
    assert_parsed_matches_full(&app);

    // 2. Backspace on blank callout body degrades cleanly into blockquote when backspacing marker.
    for _ in 0.."body".chars().count() {
        app.run(plinth_editor::Command::Undo);
    }
    settle(&mut app);
    assert_eq!(doc_text(&app), initial);

    put_caret(&mut app, "[!NOTE]", true);
    press_key(&mut app, NamedKey::Backspace);
    settle(&mut app);
    assert!(!doc_text(&app).contains("[!NOTE]"));
    assert!(doc_text(&app).contains("> body"));
    assert_parsed_matches_full(&app);

    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), initial);

    // 3. Clearing `alpha` in `> alpha\n> ---` converts Setext H2 to empty `> ` + rule while
    // preserving a full body caret height on the empty `> ` line (not collapsing to hr height).
    put_caret(&mut app, "alpha", true);
    for _ in 0.."alpha".chars().count() {
        press_key(&mut app, NamedKey::Backspace);
    }
    settle(&mut app);
    let caret_src = app.live_caret_source().unwrap();
    let (_, _, caret_h) = app
        .preview
        .markdown
        .session
        .layout
        .as_ref()
        .and_then(|laid| laid.caret_point(caret_src))
        .expect("empty quote line before rule must have a valid caret point");
    assert!(
        caret_h >= 14.0,
        "leading empty quote line before rule must keep body caret height: got {caret_h}"
    );
    assert_parsed_matches_full(&app);

    for _ in 0.."alpha".chars().count() {
        app.run(plinth_editor::Command::Undo);
    }
    settle(&mut app);
    assert_eq!(doc_text(&app), initial);

    let _ = std::fs::remove_dir_all(&dir);

    // 4. Pure multi-line blockquote clearing keeps row height and subsequent anchor position steady.
    let pure_quote = "> line one\n> line two\n\nAnchor\n";
    let (mut qapp, qdir) = live_doc("matrix-m4-pure-quote", pure_quote);
    settle(&mut qapp);
    put_caret(&mut qapp, "line one", true);
    paint(&mut qapp);
    let qtail_pos = doc_text(&qapp).find("Anchor").unwrap();
    let qtail_before = qapp
        .preview
        .markdown
        .session
        .layout
        .as_ref()
        .unwrap()
        .caret_point(qtail_pos)
        .unwrap()
        .1;
    for _ in 0.."line one".chars().count() {
        press_key(&mut qapp, NamedKey::Backspace);
    }
    settle(&mut qapp);
    let qtail_after = qapp
        .preview
        .markdown
        .session
        .layout
        .as_ref()
        .unwrap()
        .caret_point(doc_text(&qapp).find("Anchor").unwrap())
        .unwrap()
        .1;
    assert!(
        (qtail_after - qtail_before).abs() <= 1.0,
        "clearing blockquote line must preserve vertical height: before={qtail_before}, after={qtail_after}"
    );
    assert_parsed_matches_full(&qapp);

    let _ = std::fs::remove_dir_all(&qdir);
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
fn m6_nested_quote_lists_tab_shift_enter_and_clear_height() {
    let initial = "> > - outer\n> >   - inner\n> >\n> > 1. one\n> > 2. two\n\nAnchor\n";
    let (mut app, dir) = live_doc("matrix-m6", initial);
    settle(&mut app);

    // 1. Outdent & indent nested bullet inside nested blockquote cleanly.
    put_caret(&mut app, "inner", true);
    app.pointer.modifiers = winit::keyboard::ModifiersState::SHIFT;
    press_key(&mut app, NamedKey::Tab);
    app.pointer.modifiers = winit::keyboard::ModifiersState::empty();
    settle(&mut app);
    assert_parsed_matches_full(&app);
    press_key(&mut app, NamedKey::Tab);
    settle(&mut app);
    assert_parsed_matches_full(&app);

    // 2. Shift+Enter inside quoted ordered item inserts continuation break inside item.
    put_caret(&mut app, "one", true);
    app.pointer.modifiers = winit::keyboard::ModifiersState::SHIFT;
    press_key(&mut app, NamedKey::Enter);
    app.pointer.modifiers = winit::keyboard::ModifiersState::empty();
    settle(&mut app);
    assert_parsed_matches_full(&app);

    // Undo Shift+Enter and Tab roundtrip back to `initial`.
    for _ in 0..8 {
        if doc_text(&app) == initial {
            break;
        }
        app.run(plinth_editor::Command::Undo);
    }
    settle(&mut app);
    assert_eq!(doc_text(&app), initial);

    // 3. Clearing text of `2. two` inside nested blockquote keeps row/tail vertical stability.
    put_caret(&mut app, "two", true);
    paint(&mut app);
    let tail_before = app
        .preview
        .markdown
        .session
        .layout
        .as_ref()
        .unwrap()
        .caret_point(doc_text(&app).find("Anchor").unwrap())
        .unwrap()
        .1;
    for _ in 0.."two".chars().count() {
        press_key(&mut app, NamedKey::Backspace);
    }
    settle(&mut app);
    let tail_after = app
        .preview
        .markdown
        .session
        .layout
        .as_ref()
        .unwrap()
        .caret_point(doc_text(&app).find("Anchor").unwrap())
        .unwrap()
        .1;
    assert!(
        (tail_after - tail_before).abs() <= 1.0,
        "clearing nested quote list item must preserve height: before={tail_before}, after={tail_after}"
    );
    assert_parsed_matches_full(&app);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn m7_details_toggle_neighbor_table_and_line_clear_stability() {
    let initial = "Intro\n\n<details>\n<summary>Toggle</summary>\n\nInside details\n\n</details>\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n\nAnchor\n";
    let (mut app, dir) = live_doc("matrix-m7", initial);
    settle(&mut app);

    // 1. Open `<details>` block and verify inner content appears.
    let (toggle_rect, _) = app
        .hits
        .markdown_links
        .iter()
        .find(|(_, u)| u.starts_with(crate::app::preview::markdown::laid::DETAILS))
        .cloned()
        .expect("details toggle link");
    super::click(&mut app, (toggle_rect.x + 4.0, toggle_rect.y + 4.0));
    settle(&mut app);
    assert!(
        app.preview
            .markdown
            .full_text()
            .unwrap()
            .contains("Inside details")
    );

    // 2. Edit & clear `Intro` above `<details>`: open state stays preserved and tail stays stable.
    put_caret(&mut app, "Intro", true);
    paint(&mut app);
    let tail_before = app
        .preview
        .markdown
        .session
        .layout
        .as_ref()
        .unwrap()
        .caret_point(doc_text(&app).find("Anchor").unwrap())
        .unwrap()
        .1;
    for _ in 0.."Intro".chars().count() {
        press_key(&mut app, NamedKey::Backspace);
    }
    settle(&mut app);
    let tail_after = app
        .preview
        .markdown
        .session
        .layout
        .as_ref()
        .unwrap()
        .caret_point(doc_text(&app).find("Anchor").unwrap())
        .unwrap()
        .1;
    assert!(
        (tail_after - tail_before).abs() <= 1.0,
        "clearing paragraph above open details must preserve vertical height: before={tail_before}, after={tail_after}"
    );
    assert!(
        app.preview
            .markdown
            .full_text()
            .unwrap()
            .contains("Inside details")
    );
    assert_parsed_matches_full(&app);

    // 3. Edit table cell below `<details>` and undo cleanly.
    put_caret(&mut app, "| 1", true);
    app.run(plinth_editor::Command::Insert("x".into()));
    settle(&mut app);
    assert!(doc_text(&app).contains("| 1x |"));
    assert_parsed_matches_full(&app);
    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert!(!doc_text(&app).contains("| 1x |"));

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

#[test]
fn m9_unified_anchor_links_toc_and_ime_preedit_stability() {
    let filler = "\n\nFiller paragraph.\n".repeat(25);
    let initial = format!(
        "[TOC]\n\n# Top\n\nSee [jump](#bottom) and [[#Bottom]].\n{filler}\n## Bottom\n\nEnd\n"
    );
    let (mut app, dir) = live_doc("matrix-m9", &initial);
    settle(&mut app);

    let find_link = |app: &App, url: &str| {
        app.hits
            .markdown_links
            .iter()
            .find(|(_, u)| u == url)
            .map(|(r, _)| (r.x + r.w * 0.5, r.y + r.h * 0.5))
    };

    // 1. `[TOC]` plain click jumps directly.
    let toc_pt = find_link(&app, "#bottom").expect("TOC #bottom");
    super::click(&mut app, toc_pt);
    settle(&mut app);
    assert!(app.preview.markdown.scroll() > 50.0);

    // 2. Prose `#bottom` & `[[#Bottom]]` plain click enter editing without jumping; Cmd+click jumps.
    app.preview.markdown.scroll_to(0.0);
    paint(&mut app);
    let prose_pt = app
        .hits
        .markdown_links
        .iter()
        .filter(|(_, u)| u == "#bottom")
        .nth(1)
        .map(|(r, _)| (r.x + r.w * 0.5, r.y + r.h * 0.5))
        .expect("prose #bottom");
    super::click(&mut app, prose_pt);
    settle(&mut app);
    assert_eq!(app.preview.markdown.scroll(), 0.0);
    assert!(app.live_editing());

    command_click(&mut app, prose_pt);
    settle(&mut app);
    assert!(app.preview.markdown.scroll() > 50.0);

    // 3. IME composition overlay renders cleanly inside live anchor paragraph and clears cleanly.
    put_caret(&mut app, "See ", true);
    app.ime.preedit = "中文".into();
    paint(&mut app);
    assert!(app.preview.markdown.full_text().unwrap().contains("中文"));
    app.ime.preedit.clear();
    settle(&mut app);
    assert_parsed_matches_full(&app);

    let _ = std::fs::remove_dir_all(&dir);
}
