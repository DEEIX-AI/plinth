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
