use super::writing::{marked, source_doc};
use super::*;

#[test]
fn link_completion_enters_subdirectories_one_level_at_a_time() {
    use crate::app::preview::markdown::suggest::Hit;
    use winit::keyboard::{Key, NamedKey};
    let (mut app, dir) = source_doc("md-suggest-levels", "");
    std::fs::create_dir_all(dir.join("docs/nested")).unwrap();
    std::fs::write(dir.join("docs/nested/guide.md"), "# Guide\n").unwrap();
    app.track_suggest();
    app.run(plinth_editor::Command::Insert("[guide](./".into()));
    for name in ["docs", "nested"] {
        app.track_suggest();
        assert!(
            matches!(app.preview.markdown.suggest.hits.first(), Some(Hit::Directory { name: hit, .. }) if hit == name)
        );
        paint(&mut app);
        assert!(app.suggest_key(&Key::Named(NamedKey::Enter)));
    }
    assert_eq!(marked(&app), "[guide](./docs/nested/|");
    paint(&mut app);
    assert!(app.suggest_key(&Key::Named(NamedKey::Enter)));
    assert_eq!(marked(&app), "[guide](docs/nested/guide.md)|");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn markdown_link_with_a_line_returns_to_the_source_on_close() {
    let (mut app, dir) = source_doc("md-link-line", "[reference](target.md:3)\n");
    let source = app.editor.active().unwrap().id;
    let spare = dir.join("spare.txt");
    let target = dir.join("target.md");
    std::fs::write(&spare, "spare").unwrap();
    std::fs::write(&target, "# Header\n\nTarget line\n").unwrap();
    app.open_path(&spare);
    settle(&mut app);
    app.open_path(&target);
    settle(&mut app);
    app.activate_tab(app.editor.index_of(source).unwrap());
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    assert_eq!(app.hits.markdown_links[0].1, "target.md:3");
    app.open_markdown_link(0);
    settle(&mut app);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.path, Some(plinth_editor::canonical_path(&target)));
    assert_eq!(doc.text().line_of(doc.selection.head), 2);
    let id = doc.id;
    app.close_tabs(vec![id]);
    assert_eq!(app.editor.active().unwrap().id, source);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn task_toggling_skips_code_and_undoes_as_one_edit() {
    let text = "- [ ] one\n- [x] two\n\n```md\n- [ ] literal\n```\n";
    let (mut app, dir) = source_doc("md-toggle-tasks", text);
    app.run(plinth_editor::Command::SelectAll);
    app.toggle_selected_markdown_tasks();
    assert_eq!(
        doc_text(&app),
        text.replacen("[ ] one", "[x] one", 1)
            .replacen("[x] two", "[ ] two", 1)
    );
    app.run(plinth_editor::Command::Undo);
    assert_eq!(doc_text(&app), text);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn standalone_mermaid_is_laid_out_from_the_file() {
    let (mut app, dir) = source_doc("mermaid-alone", "");
    let path = dir.join("chart.mmd");
    std::fs::write(&path, "flowchart LR\n A-->B\n").unwrap();
    App::apply_preview_state(&mut app.editor, &app.state);
    app.open_path(&path);
    settle(&mut app);
    let doc = app.editor.active().unwrap();
    assert_eq!(
        doc.preview_kind(),
        Some(plinth_editor::PreviewKind::Mermaid)
    );
    assert_eq!(doc.preview_mode(), PreviewMode::Preview);
    paint(&mut app);
    let (_, _, view) = app.preview.markdown.standalone_diagram.as_ref().unwrap();
    assert!(matches!(
        view.content,
        crate::app::preview::markdown::ViewerContent::Mermaid { laid: Some(_), .. }
    ));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn search_without_workspace_does_not_offer_or_execute_disk_replacements() {
    use crate::app::workspace::global::ResultRow;
    use crate::layout::{PanelButton, RowAction};
    let mut app = blank_app(false);
    app.new_file();
    app.run(plinth_editor::Command::Insert("needle in a draft".into()));
    let draft = app.editor.active().unwrap().id;
    app.focus_global_search(false, Some("needle".into()));
    app.panels.global.engine.wait();
    app.poll_global();
    app.panels.global.rebuild_rows();

    app.press_panel_button(PanelButton::Expand);
    assert!(!app.panels.global.replace_open);
    assert_eq!(app.panel_parts().expand.w, 0.0);
    app.panels.global.replace.set_text("changed");
    let index = app
        .panels
        .global
        .rows()
        .iter()
        .position(|row| matches!(row, ResultRow::Match(..)))
        .unwrap();
    app.press_row_action(index, RowAction::Replace);
    app.ask_replace_all();
    assert!(app.overlays.alert.is_none());
    assert_eq!(app.panels.global.engine.total(), 1);
    let doc = app.editor.document(draft).unwrap();
    assert_eq!(doc.text().rope().unwrap().to_string(), "needle in a draft");
}

#[test]
fn badge_triggers_reclaim_overlay_ownership_and_reject_stale_keys() {
    use crate::app::input::context_menu::{
        ContextMenu, MenuCommand, MenuEntry, MenuTarget, TableMenuKind,
    };
    use plinth_richtext::overlay::{ActiveOverlay, ControlOverlay};
    use winit::keyboard::{Key, NamedKey};

    let md = "> [!NOTE]\n> body\n\n| a | b |\n|---|---|\n| c | d |\n\n```rust\nlet x = 1;\n```\n";
    let (mut app, dir) = live_doc("md-badge-overlay-ownership", md);
    paint(&mut app);

    let doc_id = app.editor.active().unwrap().id;
    let doc_rev = app.editor.active().unwrap().revision;
    let table = app.hits.markdown_tables[0].clone();
    app.preview.markdown.table_selection = Some(crate::app::preview::markdown::TableSelection {
        doc: doc_id,
        revision: doc_rev,
        block: table.block,
        range: table.range.clone(),
        anchor: (0, 0),
        focus: (0, 0),
    });
    app.overlays.context_menu = Some(ContextMenu {
        target: MenuTarget::TableHandle {
            version: app.hits.markdown_version.unwrap(),
            block: table.block,
            range: table.range.clone(),
            kind: TableMenuKind::Table,
        },
        entries: vec![MenuEntry::Item(MenuCommand::Table("delete"), true)],
        popup: None,
    });
    app.activate_markdown_control(ControlOverlay::Menu, false);
    app.preview.markdown.toolbar = Some((doc_id, plinth_core::Selection::new(0, 2)));
    assert!(app.selection_toolbar().is_none());

    // 徽标触发（代码块语言）清空之前的菜单、选区浮层与表格选区，并成为单一所有者。
    let fence_byte = md.find("```rust").unwrap();
    app.open_code_language_picker(fence_byte, plinth_render::Rect::new(10.0, 10.0, 40.0, 20.0));
    assert!(app.overlays.context_menu.is_none());
    assert!(app.preview.markdown.table_selection.is_none());
    assert!(app.preview.markdown.toolbar.is_none());
    assert!(matches!(
        app.preview.markdown.session.overlays.active,
        ActiveOverlay::Trigger(_)
    ));

    paint(&mut app);
    assert!(app.hits.suggest_card.is_some());

    // 若文档版本已变化而候选帧未刷新，`suggest_key` 不得盗用旧候选提交。
    app.run(plinth_editor::Command::Insert("!".into()));
    assert!(!app.suggest_key(&Key::Named(NamedKey::Enter)));

    // 若控制浮层接管所有权，即使画面上仍有旧卡片矩形，也不得由 suggest_key 处理按键。
    app.activate_markdown_control(ControlOverlay::Menu, false);
    assert!(!app.suggest_key(&Key::Named(NamedKey::Enter)));
    assert!(app.selection_toolbar().is_none());

    // 撤销测试用插入以恢复合法的 Callout 首行，再验证 Callout 徽标改为打开系统/浮层菜单，
    // 同样清掉旧选区与触发浮层并接管控制所有权。
    app.run(plinth_editor::Command::Undo);
    app.preview.markdown.table_selection = Some(crate::app::preview::markdown::TableSelection {
        doc: doc_id,
        revision: app.editor.active().unwrap().revision,
        block: table.block,
        range: table.range,
        anchor: (0, 0),
        focus: (0, 0),
    });
    app.preview.markdown.toolbar = Some((doc_id, plinth_core::Selection::new(0, 2)));
    app.open_callout_picker(0, plinth_render::Rect::new(10.0, 10.0, 40.0, 20.0));
    assert!(matches!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(MenuTarget::CalloutKind { .. })
    ));
    assert!(app.preview.markdown.table_selection.is_none());
    assert!(app.preview.markdown.toolbar.is_none());
    assert!(app.hits.suggest_card.is_none());
    assert!(matches!(
        app.preview.markdown.session.overlays.active,
        ActiveOverlay::Control(control) if control.kind == ControlOverlay::Menu
    ));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn apply_snippet_handles_multibyte_utf8_caret_in_block_mode() {
    let (mut app, dir) = live_doc("md-snippet-utf8", "前文\n\n/kw");
    put_caret(&mut app, "/kw", true);
    let start = doc_text(&app).chars().count() - 3;
    assert!(app.apply_snippet("中文$0测试", false, start));
    assert_eq!(doc_text(&app), "前文\n\n中文测试");
    let caret = app.editor.active().unwrap().selection.head;
    assert_eq!(caret, "前文\n\n中文".chars().count());
    let _ = std::fs::remove_dir_all(&dir);
}

fn select_span(app: &mut App, needle: &str) {
    let at = doc_text(app).find(needle).unwrap();
    let doc = app.editor.active_mut().unwrap();
    let rope = doc.text().rope().unwrap();
    let (a, b) = (rope.byte_to_char(at), rope.byte_to_char(at + needle.len()));
    doc.selection = plinth_core::Selection::new(a, b);
}

#[test]
#[inline(never)]
fn deleting_intro_before_spaced_thematic_breaks_does_not_duplicate_properties_or_body() {
    use plinth_editor::Command;
    use winit::keyboard::{Key, NamedKey};

    let src = "intro\n\n---\n\ntitle: foo\n\n---\n\nbody\n";
    let (mut app, dir) = live_doc("md-spaced-rule-props", src);
    select_span(&mut app, "intro\n\n");
    let bs = Key::Named(NamedKey::Backspace);
    if !app.markdown_key(&bs, false) {
        app.run(Command::Backspace { word: false });
    }
    settle(&mut app);
    assert_eq!(doc_text(&app), "---\n\ntitle: foo\n\n---\n\nbody\n");
    let parsed = app.preview.markdown.session.parsed.as_deref().unwrap();
    assert!(parsed.properties.is_none());
    assert_eq!(
        app.preview.markdown.full_text().as_deref(),
        Some("---\ntitle: foo\nbody\n")
    );
    put_caret(&mut app, "body", true);
    assert_eq!(
        app.preview.markdown.full_text().as_deref(),
        Some("title: foo\nbody\n")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[inline(never)]
fn check_disk_reloads_modified_local_images() {
    let dir = sample_folder("ch03-disk-img");
    let png = dir.join("pic.png");
    let mut red = plinth_render::Image {
        width: 16,
        height: 16,
        pixels: vec![0xffff_0000; 16 * 16],
    };
    write_png(&png, &red).unwrap();
    let md = dir.join("doc.md");
    std::fs::write(&md, "text\n\n![pic](pic.png)\n").unwrap();

    let mut app = app_with(&md, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let canon = plinth_editor::canonical_path(&png);
    let first_px = match app.preview.markdown.images.get(&canon) {
        Some(crate::app::preview::markdown::ImageSlot::Ready { pixels, .. }) => pixels
            .first()
            .and_then(|p| p.rgba.get(..4).map(|s| s.to_vec())),
        _ => None,
    };
    assert_eq!(first_px, Some(vec![255, 0, 0, 255]));

    std::thread::sleep(std::time::Duration::from_millis(50));
    red.pixels.fill(0xff00_ff00);
    let green_path = dir.join("pic_new.png");
    write_png(&green_path, &red).unwrap();
    std::fs::rename(&green_path, &png).unwrap();

    app.check_disk();
    settle(&mut app);
    let updated_px = match app.preview.markdown.images.get(&canon) {
        Some(crate::app::preview::markdown::ImageSlot::Ready { pixels, .. }) => pixels
            .first()
            .and_then(|p| p.rgba.get(..4).map(|s| s.to_vec())),
        _ => None,
    };
    assert_eq!(updated_px, Some(vec![0, 255, 0, 255]));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[inline(never)]
fn stale_or_readonly_table_handle_rejects_mutations() {
    use crate::app::input::context_menu::{
        ContextMenu, MenuCommand, MenuEntry, MenuTarget, TableMenuKind,
    };

    let md = "intro\n\n| A | B |\n|---|---|\n| 1 | 2 |\n";
    let (mut app, dir) = live_doc("ch04-w3-stale-table", md);
    paint(&mut app);

    let table = app.hits.markdown_tables[0].clone();
    app.overlays.context_menu = Some(ContextMenu {
        target: MenuTarget::TableHandle {
            version: app.hits.markdown_version.unwrap(),
            block: table.block,
            range: table.range.clone(),
            kind: TableMenuKind::Table,
        },
        entries: vec![MenuEntry::Item(MenuCommand::Table("delete"), true)],
        popup: None,
    });

    // Mutate document so handle revision becomes stale, then try running the deferred menu command.
    put_caret(&mut app, "intro", true);
    app.run(plinth_editor::Command::Insert("X".into()));
    settle(&mut app);
    let before = doc_text(&app);
    app.run_menu_command(MenuCommand::Table("delete"));
    assert_eq!(doc_text(&app), before);

    // Readonly guards: mutating table handle ops must not alter text or overwrite clipboard.
    app.set_clipboard("KEEP_CLIP".into(), false);
    app.editor.active_mut().unwrap().readonly = true;
    let table_now = app.hits.markdown_tables[0].clone();
    assert!(!app.run_table_handle_op(table_now.range, 1, 0, "cut-row"));
    assert_eq!(app.clipboard_text().as_deref(), Some("KEEP_CLIP"));
    assert_eq!(doc_text(&app), before);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[inline(never)]
fn unmapped_reload_sanitizes_decorations_and_search_hash_tracks_middle_matches() {
    use plinth_richtext::{
        ByteOffset, Decoration, DecorationId, DecorationLayer, MarkStyle, WidgetStyle,
    };

    let md = "xyz AAA xyz BBB xyz\n";
    let (mut app, dir) = live_doc("ch05-08-deco-search", md);
    let pt = point_of(&app, 1);
    super::click(&mut app, pt);
    paint(&mut app);

    // 1. Search decoration key detects changes in middle matches even when endpoints & count match.
    app.open_search(false);
    app.bars.find.input.set_text("xyz");
    app.bars.search.set_query("xyz");
    app.search_changed();
    paint(&mut app);
    let middle_before: Vec<usize> = app
        .preview
        .markdown
        .session
        .decorations
        .in_layer(DecorationLayer::Search)
        .map(|d| d.range.start.0)
        .collect();
    assert_eq!(middle_before.len(), 3);

    // Shift only the middle match ("AAA xyz BBB" -> "AA xyz BBBB"): count, first, last, and current match stay equal.
    let mid_start = md.find("AAA xyz BBB").unwrap();
    let mid_end = mid_start + "AAA xyz BBB".len();
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::new(mid_start, mid_end);
    app.run(plinth_editor::Command::Insert("AA xyz BBBB".into()));
    settle(&mut app);
    app.search_changed();
    paint(&mut app);
    let middle_after: Vec<usize> = app
        .preview
        .markdown
        .session
        .decorations
        .in_layer(DecorationLayer::Search)
        .map(|d| d.range.start.0)
        .collect();
    assert_eq!(middle_after.len(), 3);
    assert_eq!(middle_before[0], middle_after[0]);
    assert_eq!(middle_before[2], middle_after[2]);
    assert_ne!(middle_before[1], middle_after[1]);

    // 2. Unmapped revision jump (> EDIT_LOG sealed edits) clears AiPreview and clamps Annotation.
    app.preview
        .markdown
        .session
        .decorations
        .upsert(Decoration::inline_widget(
            DecorationId(50),
            DecorationLayer::AiPreview,
            ByteOffset(16),
            "ghost",
            WidgetStyle {
                color: plinth_render::Color::hex(0x888888),
                background: None,
                italic: true,
            },
        ));
    let len_now = doc_text(&app).len();
    app.preview
        .markdown
        .session
        .decorations
        .upsert(Decoration::mark(
            DecorationId(51),
            DecorationLayer::Annotation,
            ByteOffset::range(4..len_now - 1),
            MarkStyle::SolidUnderline(plinth_render::Color::hex(0x3366ff)),
        ));
    app.sync_markdown_decorations();

    // Perform 70 sealed edits (> EDIT_LOG=64) so byte_changes_since(prev_rev) returns None.
    for _ in 0..70 {
        app.editor.active_mut().unwrap().history.seal();
        app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(0);
        app.run(plinth_editor::Command::Insert("a".into()));
    }
    app.editor.active_mut().unwrap().history.seal();
    app.run(plinth_editor::Command::SelectAll);
    app.run(plinth_editor::Command::Insert("abc 中文\n".into()));
    settle(&mut app);
    app.sync_markdown_decorations();

    assert_eq!(
        app.preview
            .markdown
            .session
            .decorations
            .layer_len(DecorationLayer::AiPreview),
        0
    );
    let clamped = app
        .preview
        .markdown
        .session
        .decorations
        .get(DecorationId(51))
        .unwrap()
        .range
        .clone();
    let new_text = doc_text(&app);
    assert!(new_text.is_char_boundary(clamped.start.0));
    assert!(new_text.is_char_boundary(clamped.end.0));
    assert!(clamped.end.0 <= new_text.len());

    let _ = std::fs::remove_dir_all(&dir);
}
