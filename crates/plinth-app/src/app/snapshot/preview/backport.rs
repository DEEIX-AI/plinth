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
fn fullwidth_slash_and_number_select_heading() {
    use crate::app::preview::markdown::slash::Slash;
    use crate::app::preview::markdown::suggest::Hit;
    use winit::keyboard::{Key, NamedKey};
    let (mut app, dir) = source_doc("md-slash-fullwidth", "");
    app.track_suggest();
    app.run(plinth_editor::Command::Insert("／２".into()));
    app.track_suggest();
    assert_eq!(
        app.preview.markdown.suggest.hits,
        [Hit::Command(Slash::Heading(2))]
    );
    paint(&mut app);
    assert!(app.suggest_key(&Key::Named(NamedKey::Enter)));
    assert_eq!(marked(&app), "## |");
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
    app.hits.markdown_links = vec![(plinth_render::Rect::default(), "target.md:3".into())];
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
fn source_markdown_pastes_plain_clipboard_text() {
    let (mut app, dir) = source_doc("md-plain-paste", "");
    app.clipboard.copied_html = Some("<h1>Title</h1>".into());
    app.clipboard.copied = Some("Title".into());
    app.paste();
    assert_eq!(doc_text(&app), "Title");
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
fn search_without_workspace_opens_a_matching_draft() {
    let mut app = blank_app(false);
    app.new_file();
    app.run(plinth_editor::Command::Insert("a needle in a draft".into()));
    let draft = app.editor.active().unwrap().id;
    app.new_file();
    app.focus_global_search(false, Some("needle".into()));
    app.panels.global.engine.wait();
    app.poll_global();
    app.panels.global.rebuild_rows();
    let index = app
        .panels
        .global
        .rows()
        .iter()
        .position(|row| matches!(row, crate::app::workspace::global::ResultRow::Match(..)))
        .unwrap();
    app.open_result(index, true, true);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.id, draft);
    assert_eq!(
        doc.text_range(doc.selection.from(), doc.selection.to())
            .as_deref(),
        Some("needle")
    );
}

/// 可编辑的预览中选中文字后显示格式工具栏，按钮执行写作命令；选区改变或关闭设置后不显示。
#[test]
fn selecting_text_shows_the_format_toolbar() {
    use crate::app::preview::markdown::toolbar::Tool;
    let (mut app, dir) = live_doc("md-toolbar", "前文\n\n这是一段要强调的文字。\n");
    let select = |app: &mut App, needle: &str| {
        let text = doc_text(app);
        let at = text.find(needle).unwrap();
        let doc = app.editor.active_mut().unwrap();
        let rope = doc.text().rope().unwrap();
        let (a, b) = (rope.byte_to_char(at), rope.byte_to_char(at + needle.len()));
        doc.selection = plinth_core::Selection::new(a, b);
        app.start_live_editing();
        app.offer_selection_toolbar();
        paint(app);
    };
    select(&mut app, "强调");
    assert!(app.hits.selection_card.is_some());
    let left = app.hits.selection_card.unwrap().x;
    shoot(&mut app, "md-toolbar");
    let bold = (app.hits.selection_tools.iter())
        .find(|(_, t)| *t == Tool::Bold)
        .map(|(r, _)| *r)
        .unwrap();
    super::click(&mut app, (bold.x + bold.w / 2.0, bold.y + bold.h / 2.0));
    paint(&mut app);
    assert!(
        doc_text(&app).contains("要**强调**的"),
        "{}",
        doc_text(&app)
    );
    assert!(app.hits.selection_card.is_some());
    assert_eq!(app.active_tools(), [Tool::Bold]);
    assert_eq!(app.hits.selection_card.unwrap().x, left);
    use crate::app::input::keyboard::KeyPress;
    use winit::event::ElementState;
    use winit::keyboard::{Key, KeyCode, KeyLocation, ModifiersState, NamedKey, PhysicalKey};
    let mut event = KeyPress {
        state: ElementState::Pressed,
        logical_key: Key::Named(NamedKey::Shift),
        physical_key: PhysicalKey::Code(KeyCode::ShiftLeft),
        location: KeyLocation::Left,
        text: None,
        repeat: false,
    };
    app.on_key_press(&event, "", None);
    paint(&mut app);
    assert_eq!(app.hits.selection_card.unwrap().x, left);
    app.pointer.modifiers = if cfg!(target_os = "macos") {
        ModifiersState::SUPER
    } else {
        ModifiersState::CONTROL
    };
    event.logical_key = Key::Character("c".into());
    event.physical_key = PhysicalKey::Code(KeyCode::KeyC);
    event.location = KeyLocation::Standard;
    app.on_key_press(&event, "c", None);
    paint(&mut app);
    assert_eq!(app.hits.selection_card.unwrap().x, left);
    app.pointer.modifiers = ModifiersState::empty();
    // 选区改变后不再显示。
    put_caret(&mut app, "文字", true);
    paint(&mut app);
    assert!(app.hits.selection_card.is_none());
    // 关闭设置后不显示。
    app.config.markdown_selection_toolbar = Some(false);
    select(&mut app, "前文");
    assert!(app.hits.selection_card.is_none());
    let _ = std::fs::remove_dir_all(&dir);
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
    app.replace_all_global();
    assert_eq!(app.panels.global.engine.total(), 1);
    let doc = app.editor.document(draft).unwrap();
    assert_eq!(doc.text().rope().unwrap().to_string(), "needle in a draft");
}

#[test]
fn markdown_preview_reset_clears_toolbar_selection_and_suggest() {
    let (mut app, dir) = live_doc("md-reset-cleanup", "正文内容\n\n");
    put_caret(&mut app, "正文内容\n\n", true);
    app.start_live_editing();
    app.track_suggest();
    app.run(plinth_editor::Command::Insert("/".into()));
    app.track_suggest();
    paint(&mut app);

    let doc_id = app.editor.active().unwrap().id;
    app.preview.markdown.toolbar = Some((doc_id, plinth_core::Selection::new(0, 2)));
    app.preview.markdown.toolbar_left = Some(24.0);
    app.preview.markdown.selection = Some((0, 4));
    assert!(app.preview.markdown.suggest.at.is_some());
    assert!(app.hits.suggest_card.is_some());

    // 切换到新文档触发 `MarkdownPreview::reset`。
    app.new_file();
    app.advance_markdown();

    let md = &app.preview.markdown;
    assert!(md.toolbar.is_none());
    assert!(md.toolbar_left.is_none());
    assert!(md.selection.is_none());
    assert!(md.suggest.at.is_none());
    assert!(md.suggest.token.is_none());
    assert!(md.suggest.hits.is_empty());
    assert!(app.hits.suggest_card.is_none());
    assert!(app.hits.suggest_token.is_none());
    assert!(matches!(
        md.session.overlays.active,
        plinth_richtext::overlay::ActiveOverlay::None
    ));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn clearing_table_or_block_selection_dismisses_overlay_immediately() {
    use plinth_richtext::overlay::ActiveOverlay;
    use winit::keyboard::{Key, NamedKey};

    let md = "# Heading\n\nFirst paragraph\n\n| a | b |\n|---|---|\n| c | d |\n";
    let (mut app, dir) = live_doc("md-selection-overlay-exit", md);
    paint(&mut app);

    let doc = app.editor.active().unwrap();
    let (doc_id, rev) = (doc.id, doc.revision);
    let table = app.hits.markdown_tables[0].clone();
    app.preview.markdown.table_selection = Some(crate::app::preview::markdown::TableSelection {
        doc: doc_id,
        revision: rev,
        block: table.block,
        range: table.range,
        anchor: (0, 0),
        focus: (1, 1),
    });
    app.preview
        .markdown
        .session
        .overlays
        .activate(ActiveOverlay::TableSelection(doc_id));

    assert!(app.markdown_key(&Key::Named(NamedKey::Escape), false));
    assert!(app.preview.markdown.table_selection.is_none());
    assert!(matches!(
        app.preview.markdown.session.overlays.active,
        ActiveOverlay::None
    ));

    let block_hit = app.preview.markdown.blocks.hits[1].clone();
    app.preview.markdown.blocks.selection =
        Some(crate::app::preview::markdown::block_ops::BlockSelection {
            doc: doc_id,
            revision: rev,
            anchor: block_hit.unit.range.clone(),
            ranges: vec![block_hit.unit.range],
        });
    app.preview
        .markdown
        .session
        .overlays
        .activate(ActiveOverlay::BlockSelection(doc_id));

    assert!(app.markdown_key(&Key::Named(NamedKey::Escape), false));
    assert!(app.preview.markdown.blocks.selection.is_none());
    assert!(matches!(
        app.preview.markdown.session.overlays.active,
        ActiveOverlay::None
    ));

    let _ = std::fs::remove_dir_all(&dir);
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
            doc: doc_id,
            revision: doc_rev,
            block: table.block,
            range: table.range,
            kind: TableMenuKind::Table,
        },
        entries: vec![MenuEntry::Item(MenuCommand::Table("delete"), true)],
        popup: None,
    });
    app.activate_markdown_control(ControlOverlay::Menu, false);
    app.preview.markdown.toolbar = Some((doc_id, plinth_core::Selection::new(0, 2)));
    assert!(app.selection_toolbar().is_none());

    // 徽标触发清空之前的菜单、选区浮层与表格选区，并成为单一所有者。
    app.open_callout_picker(0, plinth_render::Rect::new(10.0, 10.0, 40.0, 20.0));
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

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn live_table_step_adding_row_records_table_edit() {
    use winit::keyboard::{Key, NamedKey};

    let (mut app, dir) = live_doc("md-table-tab-row", "| A | B |\n| --- | --- |\n| 1 | 2 |\n");
    put_caret(&mut app, "2", true);
    app.start_live_editing();
    settle(&mut app);

    assert!(app.markdown_key(&Key::Named(NamedKey::Tab), false));
    let text = doc_text(&app);
    assert!(text.contains("|  |  |"), "{text}");
    let doc = app.editor.active().unwrap();
    assert!(
        app.preview
            .markdown
            .session
            .live
            .is_table_edit(doc.id, doc.revision)
    );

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

#[test]
fn live_quote_lazy_click_tab_quote_editing_and_inline_triple_backtick_behave_cleanly() {
    use winit::keyboard::{Key, NamedKey};

    // #90: Clicking lazy `===` continuation inside a quote keeps it a paragraph.
    let (mut app_a1, dir_a1) = live_doc("md-lazy-quote-click", "> foo\n===\n\n(below)\n");
    let shown = app_a1.preview.markdown.full_text().unwrap();
    let at = shown[..shown.find("foo").unwrap()].chars().count();
    let pt = point_of(&app_a1, at + 1);
    super::click(&mut app_a1, pt);
    paint(&mut app_a1);
    assert_eq!(
        app_a1.preview.markdown.full_text().as_deref(),
        Some("foo\n===\n(below)\n")
    );
    let _ = std::fs::remove_dir_all(&dir_a1);

    // #91: Enter in a tab-indented quote inside a list item stays inside both containers.
    let src_tab = "- 外层列表项\n\t> 前半段后半段\n\n结尾\n";
    let (mut app_enter, dir_enter) = live_doc("md-tab-quote-enter", src_tab);
    put_caret(&mut app_enter, "前半段", true);
    app_enter.start_live_editing();
    assert!(app_enter.markdown_key(&Key::Named(NamedKey::Enter), false));
    settle(&mut app_enter);
    assert_eq!(
        marked(&app_enter),
        "- 外层列表项\n\t> 前半段\n\t>\n\t> |后半段\n\n结尾\n"
    );
    let _ = std::fs::remove_dir_all(&dir_enter);

    // #92: Backspace at start of tab-indented quote inside a list item strips only `> `.
    let (mut app_bs, dir_bs) = live_doc("md-tab-quote-bs", src_tab);
    put_caret(&mut app_bs, "\t> ", true);
    app_bs.start_live_editing();
    assert!(app_bs.markdown_key(&Key::Named(NamedKey::Backspace), false));
    settle(&mut app_bs);
    assert_eq!(marked(&app_bs), "- 外层列表项\n\t|前半段后半段\n\n结尾\n");
    let _ = std::fs::remove_dir_all(&dir_bs);

    // #93: Typing ```` ```code``` ```` on a line without Enter retracts trailing fence and keeps following paragraphs intact.
    let (mut app_bt, dir_bt) = live_doc("md-inline-triple-bt", "\n\n无辜段落\n");
    app_bt.editor.active_mut().unwrap().selection = plinth_core::Selection::point(0);
    app_bt.start_live_editing();
    for ch in "```code```".chars() {
        let s = ch.to_string();
        let k = Key::Character(s.as_str().into());
        if !app_bt.markdown_key(&k, false) {
            app_bt.run(plinth_editor::Command::Insert(s));
        }
        settle(&mut app_bt);
    }
    assert_eq!(marked(&app_bt), "```code```|\n\n无辜段落\n");
    let parsed = app_bt.preview.markdown.session.parsed.as_deref().unwrap();
    assert_eq!(parsed.blocks.len(), 2);
    let _ = std::fs::remove_dir_all(&dir_bt);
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
fn toc_block_syncs_when_adding_first_heading_or_removing_toc() {
    use plinth_editor::Command;
    use plinth_preview::markdown;

    let (mut app, dir) = live_doc("md-toc-sync", "[TOC]\n\nbody text\n");
    select_span(&mut app, "body text");
    app.start_live_editing();
    app.run(Command::Insert("# H1".into()));
    settle(&mut app);
    let parsed = app.preview.markdown.session.parsed.as_deref().unwrap();
    assert_eq!(
        parsed,
        &markdown::parse_with_line_breaks(&doc_text(&app), true)
    );
    assert!(matches!(
        parsed.blocks.first(),
        Some(markdown::Block::List(None, _))
    ));
    let _ = std::fs::remove_dir_all(&dir);

    let (mut app2, dir2) = live_doc("md-toc-remove", "[TOC]\n\n# H1\n");
    select_span(&mut app2, "[TOC]");
    app2.start_live_editing();
    app2.run(Command::Insert("plain".into()));
    settle(&mut app2);
    let parsed2 = app2.preview.markdown.session.parsed.as_deref().unwrap();
    assert!(!parsed2.has_toc);
    assert_eq!(
        parsed2,
        &markdown::parse_with_line_breaks(&doc_text(&app2), true)
    );
    let _ = std::fs::remove_dir_all(&dir2);
}

#[test]
#[inline(never)]
fn triple_click_on_task_or_quote_item_preserves_prefix_when_typing_replacement() {
    use plinth_editor::Command;
    use winit::keyboard::Key;

    let src = "- [x] task alpha\n\n> quote beta\n";
    let (mut app, dir) = live_doc("md-3click-task-prefix", src);
    let shown = app.preview.markdown.full_text().unwrap();
    let off = shown[..shown.find("task").unwrap()].chars().count() + 1;
    let pt = point_of(&app, off);
    app.on_mouse_move(pt.0, pt.1);
    app.on_mouse_down_with_click_count(MouseButton::Left, Some(3));
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);
    for ch in "replaced".chars() {
        let s = ch.to_string();
        if !app.markdown_key(&Key::Character(s.as_str().into()), false) {
            app.run(Command::Insert(s));
        }
        settle(&mut app);
    }
    assert_eq!(doc_text(&app), "- [x] replaced\n\n> quote beta\n");
    let _ = std::fs::remove_dir_all(&dir);

    let (mut app2, dir2) = live_doc("md-3click-quote-prefix", src);
    let shown2 = app2.preview.markdown.full_text().unwrap();
    let off2 = shown2[..shown2.find("quote").unwrap()].chars().count() + 1;
    let pt2 = point_of(&app2, off2);
    app2.on_mouse_move(pt2.0, pt2.1);
    app2.on_mouse_down_with_click_count(MouseButton::Left, Some(3));
    app2.on_mouse_up(MouseButton::Left);
    settle(&mut app2);
    for ch in "replaced".chars() {
        let s = ch.to_string();
        if !app2.markdown_key(&Key::Character(s.as_str().into()), false) {
            app2.run(Command::Insert(s));
        }
        settle(&mut app2);
    }
    assert_eq!(doc_text(&app2), "- [x] task alpha\n\n> replaced\n");
    let _ = std::fs::remove_dir_all(&dir2);
}

#[test]
#[inline(never)]
fn ordered_list_marker_live_edit_does_not_duplicate_margin_marker() {
    use plinth_editor::Command;
    use winit::keyboard::{Key, NamedKey};

    let (mut app, dir) = live_doc("md-ordered-live-marker", "1. one\n\nmid\n\n2. two\n");
    select_span(&mut app, "mid\n\n");
    let bs = Key::Named(NamedKey::Backspace);
    if !app.markdown_key(&bs, false) {
        app.run(Command::Backspace { word: false });
    }
    settle(&mut app);
    assert_eq!(marked(&app), "1. one\n\n|2. two\n");
    let shown = app.preview.markdown.full_text().unwrap();
    assert_eq!(shown.matches("2.").count(), 1, "{shown:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[inline(never)]
fn tab_switch_preserves_live_selection_and_editing_state() {
    let dir = sample_folder("ch03-tab-switch");
    let path_a = dir.join("doc_a.md");
    let path_b = dir.join("doc_b.md");
    std::fs::write(&path_a, "# Doc A\n\nSelect alpha phrase here.\n").unwrap();
    std::fs::write(&path_b, "# Doc B\n\nSecond document body.\n").unwrap();

    let mut app = app_with(&path_a, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let doc_a_id = app.editor.active().unwrap().id;
    let shown_a = app.preview.markdown.full_text().unwrap();
    let ch_a = shown_a[..shown_a.find("alpha").unwrap()].chars().count();
    let pt_a = point_of(&app, ch_a);
    super::click(&mut app, pt_a);
    for _ in 0..5 {
        app.run(plinth_editor::Command::MoveRight {
            extend: true,
            word: false,
        });
    }
    paint(&mut app);
    let sel_a = app.editor.active().unwrap().selection;
    assert!(!sel_a.is_empty());

    app.open_path(&path_b);
    settle(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let shown_b = app.preview.markdown.full_text().unwrap();
    let ch_b = shown_b[..shown_b.find("Second").unwrap()].chars().count();
    let pt_b = point_of(&app, ch_b);
    super::click(&mut app, pt_b);
    settle(&mut app);

    let idx_a = app.editor.index_of(doc_a_id).unwrap();
    app.activate_tab(idx_a);
    settle(&mut app);
    assert_eq!(app.editor.active().unwrap().selection, sel_a);
    assert!(app.live_caret_shown());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[inline(never)]
fn window_blur_hides_live_caret_and_keeps_selection_visible() {
    let (mut app, dir) = live_doc("ch03-window-blur", "# Title\n\nParagraph with some text.\n");
    let shown = app.preview.markdown.full_text().unwrap();
    let ch = shown[..shown.find("Paragraph").unwrap()].chars().count();
    let pt = point_of(&app, ch);
    super::click(&mut app, pt);
    app.window.focused = true;
    app.blink.visible = true;
    paint(&mut app);

    let renderer = app.frame.renderer.take().unwrap();
    let focused_pixels = renderer.image().unwrap().pixels.clone();
    app.frame.renderer = Some(renderer);

    app.window.focused = false;
    paint(&mut app);
    let renderer = app.frame.renderer.take().unwrap();
    let blurred_pixels = renderer.image().unwrap().pixels.clone();
    app.frame.renderer = Some(renderer);
    assert_ne!(focused_pixels, blurred_pixels);

    // Unfocused non-empty selection remains rendered even when window.focused == false
    app.run(plinth_editor::Command::MoveRight {
        extend: true,
        word: false,
    });
    paint(&mut app);
    let sel_only = app
        .frame
        .renderer
        .take()
        .unwrap()
        .image()
        .unwrap()
        .pixels
        .clone();
    assert_ne!(sel_only, blurred_pixels);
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
fn untitled_doc_renders_abs_and_data_images_and_missing_image_badge() {
    let dir = sample_folder("ch03-untitled-and-data");
    let png = dir.join("sample.png");
    let red = plinth_render::Image {
        width: 16,
        height: 16,
        pixels: vec![0xffff_0000; 16 * 16],
    };
    write_png(&png, &red).unwrap();
    let b64_png = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

    let mut app = blank_app(false);
    app.new_file();
    let missing = dir.join("missing.png");
    let md = format!(
        "![abs]({})\n\n![b64]({b64_png})\n\n![missing]({})\n",
        png.display(),
        missing.display()
    );
    app.run(plinth_editor::Command::Insert(md));
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);

    let ready_count = app
        .preview
        .markdown
        .images
        .iter()
        .filter(|(_, slot)| matches!(slot, crate::app::preview::markdown::ImageSlot::Ready { .. }))
        .count();
    let failed_count = app
        .preview
        .markdown
        .images
        .iter()
        .filter(|(_, slot)| matches!(slot, crate::app::preview::markdown::ImageSlot::Failed))
        .count();
    assert_eq!(ready_count, 2);
    assert_eq!(failed_count, 1);

    // Failed image renders inside a distinct pill (contains an Item::Fill + Item::Path around "missing")
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    let failed_block = laid.block_at(2).unwrap();
    assert!(
        failed_block
            .items()
            .iter()
            .any(|i| matches!(i, plinth_typeset::Item::Fill { .. }))
    );
    assert!(
        failed_block
            .items()
            .iter()
            .any(|i| matches!(i, plinth_typeset::Item::Path { .. }))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[inline(never)]
fn clearing_heading_text_keeps_heading_caret_and_line_height() {
    use plinth_editor::Command;
    let (mut app, dir) = live_doc("ch03-empty-heading-h", "# Top\n\n## 标题Title\n\nafter\n");
    put_caret(&mut app, "标题Title", true);
    paint(&mut app);
    let s_before = app.live_caret_source().unwrap();
    let (_, _, h_before) = app
        .preview
        .markdown
        .session
        .layout
        .as_ref()
        .unwrap()
        .caret_point(s_before)
        .unwrap();
    let tops_before: Vec<f32> = app
        .preview
        .markdown
        .session
        .layout
        .as_ref()
        .unwrap()
        .iter_blocks()
        .map(|(_, t, _)| t)
        .collect();

    for _ in 0.."标题Title".chars().count() {
        app.run(Command::Backspace { word: false });
        settle(&mut app);
    }
    let s_after = app.live_caret_source().unwrap();
    let (_, _, h_after) = app
        .preview
        .markdown
        .session
        .layout
        .as_ref()
        .unwrap()
        .caret_point(s_after)
        .unwrap();
    let tops_after: Vec<f32> = app
        .preview
        .markdown
        .session
        .layout
        .as_ref()
        .unwrap()
        .iter_blocks()
        .map(|(_, t, _)| t)
        .collect();
    assert!(
        (h_before - h_after).abs() < 0.5,
        "heading caret collapsed: before={h_before} after={h_after}"
    );
    assert!(
        (tops_before.last().unwrap() - tops_after.last().unwrap()).abs() < 0.5,
        "after block shifted: before={tops_before:?} after={tops_after:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[inline(never)]
fn clearing_first_blockquote_line_preserves_row_height() {
    use plinth_editor::Command;
    for (tag, source) in [
        ("ch03-d5-root", "> line1\n> next\n"),
        ("ch03-d5-after-intro", "Intro\n\n> line1\n> next\n"),
    ] {
        let (mut app, dir) = live_doc(tag, source);
        put_caret(&mut app, "line1", true);
        paint(&mut app);

        let next_off = source.find("next").unwrap();
        let (_, y_next_before, h_before) = app
            .preview
            .markdown
            .session
            .layout
            .as_ref()
            .unwrap()
            .caret_point(next_off)
            .unwrap();

        for _ in 0.."line1".chars().count() {
            app.run(Command::Backspace { word: false });
            settle(&mut app);
        }

        let live_text = app
            .editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string();
        assert!(live_text.contains("> \n> next\n"), "{live_text:?}");

        let caret_src = app.live_caret_source().unwrap();
        let (_, y_caret_after, h_after) = app
            .preview
            .markdown
            .session
            .layout
            .as_ref()
            .unwrap()
            .caret_point(caret_src)
            .unwrap();
        let next_after_off = live_text.find("next").unwrap();
        let (_, y_next_after, _) = app
            .preview
            .markdown
            .session
            .layout
            .as_ref()
            .unwrap()
            .caret_point(next_after_off)
            .unwrap();

        assert!(
            (h_before - h_after).abs() < 0.5,
            "{tag}: caret height changed before={h_before} after={h_after}"
        );
        assert!(
            y_next_after > y_caret_after + h_after * 0.5,
            "{tag}: next collapsed onto caret row: y_caret={y_caret_after} h={h_after} y_next={y_next_after}"
        );
        assert!(
            (y_next_before - y_next_after).abs() < 6.0,
            "{tag}: next jumped vertically: before={y_next_before} after={y_next_after}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
#[inline(never)]
fn empty_suggest_filter_releases_trigger_overlay_and_restores_on_match() {
    use plinth_richtext::overlay::ActiveOverlay;

    let (mut app, dir) = live_doc("ch04-w1-empty-filter", "selectme\n\n");
    put_caret(&mut app, "selectme\n\n", true);
    app.start_live_editing();
    app.track_suggest();
    app.run(plinth_editor::Command::Insert("/".into()));
    app.track_suggest();
    assert!(!app.preview.markdown.suggest.hits.is_empty());
    assert!(matches!(
        app.preview.markdown.session.overlays.active,
        ActiveOverlay::Trigger(_)
    ));

    // Narrow to zero matches: popup disappears and ActiveOverlay::Trigger must release cleanly.
    app.run(plinth_editor::Command::Insert("zzzz".into()));
    app.track_suggest();
    paint(&mut app);
    assert!(app.preview.markdown.suggest.hits.is_empty());
    assert!(app.preview.markdown.suggest.token.is_none());
    assert!(app.hits.suggest_card.is_none());
    assert!(app.preview.markdown.session.overlays.is_none());
    assert_eq!(app.preview.markdown.session.overlays.borrowed_keys(), None);

    // Deleting back to a matching prefix re-acquires Trigger.
    for _ in 0..4 {
        app.run(plinth_editor::Command::Backspace { word: false });
    }
    app.track_suggest();
    assert!(!app.preview.markdown.suggest.hits.is_empty());
    assert!(matches!(
        app.preview.markdown.session.overlays.active,
        ActiveOverlay::Trigger(_)
    ));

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

    let doc = app.editor.active().unwrap();
    let (doc_id, stale_rev) = (doc.id, doc.revision);
    let table = app.hits.markdown_tables[0].clone();
    app.overlays.context_menu = Some(ContextMenu {
        target: MenuTarget::TableHandle {
            doc: doc_id,
            revision: stale_rev,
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
fn cancel_block_drag_dismisses_block_selection_overlay() {
    use plinth_richtext::overlay::ActiveOverlay;
    use winit::event::MouseButton;

    let (mut app, dir) = live_doc("ch04-w5-cancel-drag", "First\n\nSecond\n");
    paint(&mut app);
    let hit = app.preview.markdown.blocks.hits[1].clone();
    let sx = hit.handle.x + hit.handle.w * 0.5;
    let sy = hit.handle.y + hit.handle.h * 0.5;
    app.on_mouse_move(sx, sy);
    paint(&mut app);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(sx, hit.rect.y - 8.0);
    assert!(matches!(
        app.preview.markdown.session.overlays.active,
        ActiveOverlay::BlockSelection(_)
    ));

    assert!(app.cancel_block_drag());
    assert!(matches!(
        app.preview.markdown.session.overlays.active,
        ActiveOverlay::None
    ));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[inline(never)]
fn slash_hint_hidden_when_unfocused_readonly_or_overlay_active() {
    use plinth_richtext::overlay::ActiveOverlay;

    let (mut app, dir) = live_doc("ch04-w4-slash-hint", "");
    assert!(app.slash_hint_visible());

    app.window.focused = false;
    assert!(!app.slash_hint_visible());
    app.window.focused = true;
    assert!(app.slash_hint_visible());

    app.editor.active_mut().unwrap().readonly = true;
    assert!(!app.slash_hint_visible());
    app.editor.active_mut().unwrap().readonly = false;
    assert!(app.slash_hint_visible());

    let doc_id = app.editor.active().unwrap().id;
    app.preview
        .markdown
        .session
        .overlays
        .activate(ActiveOverlay::BlockSelection(doc_id));
    assert!(!app.slash_hint_visible());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[inline(never)]
fn slash_inserted_blocks_undo_cleanly_and_keep_height_on_delete() {
    use winit::keyboard::{Key, NamedKey};

    let (mut app, dir) = live_doc("ch04-w6-slash-undo-height", "");
    app.start_live_editing();
    app.track_suggest();
    app.run(plinth_editor::Command::Insert("/2".into()));
    app.track_suggest();
    paint(&mut app);
    assert!(app.suggest_key(&Key::Named(NamedKey::Enter)));
    settle(&mut app);
    assert_eq!(doc_text(&app), "## ");

    // Single-step Undo restores the pre-command `/2` text, and Redo restores `## `.
    app.run(plinth_editor::Command::Undo);
    assert_eq!(doc_text(&app), "/2");
    app.run(plinth_editor::Command::Redo);
    settle(&mut app);
    assert_eq!(doc_text(&app), "## ");

    // Typing then clearing heading text keeps H2 height stable.
    app.run(plinth_editor::Command::Insert("Title".into()));
    settle(&mut app);
    let src_with_text = app.live_caret_source().unwrap();
    let (_, _, h_heading) = app
        .preview
        .markdown
        .session
        .layout
        .as_ref()
        .unwrap()
        .caret_point(src_with_text)
        .unwrap();
    for _ in 0..5 {
        app.run(plinth_editor::Command::Backspace { word: false });
        settle(&mut app);
    }
    let src_empty_heading = app.live_caret_source().unwrap();
    let (_, _, h_empty) = app
        .preview
        .markdown
        .session
        .layout
        .as_ref()
        .unwrap()
        .caret_point(src_empty_heading)
        .unwrap();
    assert!((h_heading - h_empty).abs() < 0.5);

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

#[test]
fn empty_markdown_re_focuses_after_source_or_other_file_and_respects_non_editor_focus() {
    use crate::app::Focus;
    use plinth_editor::PreviewMode;

    let (mut app, dir) = live_doc("md-autofocus-edges", "");
    std::fs::write(dir.join("code.rs"), "fn main() {}\n").unwrap();
    let md_path = dir.join("LIVE.md");
    assert_eq!(app.focus, Focus::Editor);
    assert!(app.live_caret_shown());

    // Switching to Source mode and back clears `auto_focus_seen` so live caret returns.
    app.set_preview_mode(PreviewMode::Source);
    app.prepare_previews_after_switch(None);
    assert_eq!(app.preview.markdown.auto_focus_seen, None);
    app.set_preview_mode(PreviewMode::Preview);
    app.prepare_previews_after_switch(None);
    assert!(app.live_caret_shown());

    // Switching to a non-Markdown file and back to the empty note re-triggers auto-focus.
    app.open_path(&dir.join("code.rs"));
    app.prepare_previews_after_switch(None);
    assert_eq!(app.preview.markdown.auto_focus_seen, None);
    app.open_path(&md_path);
    app.prepare_previews_after_switch(None);
    assert!(app.live_caret_shown());

    // If focus is explicitly outside the editor when auto_focus runs, do not steal it.
    app.focus = Focus::Tree;
    app.preview.markdown.auto_focus_seen = None;
    app.prepare_previews_after_switch(None);
    assert_eq!(app.focus, Focus::Tree);

    let _ = std::fs::remove_dir_all(&dir);
}
