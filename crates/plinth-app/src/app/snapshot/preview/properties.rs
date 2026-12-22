//! Markdown 属性面板和原文保存。

use super::*;

#[test]
fn notebook_properties_panel_edits_one_field_and_saves_portable_yaml() {
    use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuTarget};
    use plinth_preview::markdown::properties::PROPERTY;
    use plinth_preview::markdown::properties::path::ValueKind;
    let source = "---\nkind: 文章 # 原注释\nauthor:\n  - Dan Abramov\ntags:\n  - 技术\ncomplex: {a: 2} # 别动\n---\n\n正文 **保留**\n";
    let (mut app, dir) = live_doc("md-properties-form", source);

    assert!(
        !app.hits
            .markdown_links
            .iter()
            .any(|(_, target)| target == &format!("{PROPERTY}type:0")),
        "property panel should default to collapsed on initial open"
    );
    app.toggle_property_panel();
    settle(&mut app);

    // Clicking any top-level property type icon opens the unified 6-type YAML menu
    // grouped under `Convert to` / `Reset to` plus `Insert above` / `Insert below`.
    let hit = app
        .hits
        .markdown_links
        .iter()
        .find(|(_, target)| target == &format!("{PROPERTY}type:0"))
        .unwrap()
        .0;
    super::click(&mut app, (hit.x + hit.w * 0.5, hit.y + hit.h * 0.5));
    assert!(matches!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(MenuTarget::NoteProperty(menu))
            if menu.index == Some(0) && menu.value_kind == Some(ValueKind::String)
    ));
    let entries = &app.overlays.context_menu.as_ref().unwrap().entries;
    assert!(matches!(&entries[0], MenuEntry::Heading(_)));
    assert!(entries.contains(&MenuEntry::Item(
        MenuCommand::PropertyNestedType(ValueKind::Object),
        true
    )));
    assert!(entries.contains(&MenuEntry::Item(
        MenuCommand::PropertyNestedInsert(-1),
        true
    )));
    assert!(entries.contains(&MenuEntry::Item(MenuCommand::PropertyNestedInsert(1), true)));

    // Convert top-level scalar `kind` into an Object and verify sibling comments stay intact.
    let end = source.trim_end().chars().count();
    let before = plinth_core::Selection::new(end, end - 2);
    app.editor.active_mut().unwrap().selection = before;
    app.run_menu_command(MenuCommand::PropertyNestedType(ValueKind::Object));
    settle(&mut app);
    assert!(doc_text(&app).contains("kind: {value: 文章}"));
    assert!(doc_text(&app).contains("complex: {a: 2} # 别动"));

    // 修改属性时正文中的反向选区也要随事务一起撤销、重做。
    let end = doc_text(&app).trim_end().chars().count();
    let after = plinth_core::Selection::new(end, end - 2);
    assert_eq!(app.editor.active().unwrap().selection, after);
    app.run(plinth_editor::Command::Undo);
    assert_eq!(doc_text(&app), source);
    assert_eq!(app.editor.active().unwrap().selection, before);
    app.run(plinth_editor::Command::Redo);
    assert_eq!(app.editor.active().unwrap().selection, after);
    let expected = doc_text(&app);
    let id = app.editor.active().unwrap().id;
    assert!(app.save_document(id, None));
    assert_eq!(
        std::fs::read_to_string(dir.join("LIVE.md")).unwrap(),
        expected
    );

    // Top-level `Insert above` inserts a blank sibling property before `kind`.
    settle(&mut app);
    let hit = app
        .hits
        .markdown_links
        .iter()
        .find(|(_, target)| target == &format!("{PROPERTY}type:0"))
        .unwrap()
        .0;
    super::click(&mut app, (hit.x + hit.w * 0.5, hit.y + hit.h * 0.5));
    app.run_menu_command(MenuCommand::PropertyNestedInsert(-1));
    assert!(doc_text(&app).starts_with("---\nproperty: \"\"\nkind:"));

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn adding_properties_to_a_note_without_yaml_does_not_change_the_body() {
    use crate::app::input::context_menu::MenuCommand;
    use plinth_preview::markdown::properties::Kind;
    let (mut app, dir) = live_doc("md-properties-add", "正文\n");
    let doc = app.editor.active().unwrap();
    app.run_property_menu(
        doc.id,
        doc.revision,
        None,
        MenuCommand::PropertyType(Kind::Number),
    );
    let dialog = app.overlays.form_dialog.as_mut().unwrap();
    dialog.name.set_text("评分");
    dialog.second.set_text("4.5");
    app.submit_form_dialog();
    assert_eq!(doc_text(&app), "---\n\"评分\": 4.5\n---\n\n正文\n");
    settle(&mut app);
    assert!(
        app.preview
            .markdown
            .session
            .parsed
            .as_ref()
            .unwrap()
            .properties
            .is_some()
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn yaml_fence_paste_into_a_note_without_properties_is_atomic() {
    let original = "正文 🦀\r\n";
    let (mut app, dir) = live_doc("property-fence-paste", original);
    app.clipboard.copied = Some("\x60\x60\x60yaml\nname: new\n\x60\x60\x60".into());
    app.paste_property_yaml();
    assert_eq!(doc_text(&app), "---\r\nname: new\r\n---\r\n\r\n正文 🦀\r\n");
    app.run(plinth_editor::Command::Undo);
    assert_eq!(doc_text(&app), original);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn property_panel_defaults_collapsed_remembers_expansion_by_path_and_auto_expands_on_command() {
    use plinth_preview::markdown::properties::PROPERTY;

    let dir = sample_folder("md-properties-collapsed-default");
    let first = dir.join("first.md");
    let second = dir.join("second.md");
    std::fs::write(&first, "---\ntitle: First\n---\n\nBody\n").unwrap();
    std::fs::write(&second, "---\ntitle: Second\n---\n\nBody\n").unwrap();

    let mut app = app_with(&first, false);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let has_expanded_field = |app: &App| {
        app.hits
            .markdown_links
            .iter()
            .any(|(_, target)| target == &format!("{PROPERTY}type:0"))
    };

    assert!(!has_expanded_field(&app));

    // Expanding remembers the state per file path across close/reopen.
    app.toggle_property_panel();
    settle(&mut app);
    assert!(has_expanded_field(&app));

    app.open_path(&second);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    assert!(!has_expanded_field(&app));

    let second_tab = app.editor.active().unwrap().id;
    app.open_path(&first);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let first_tab = app.editor.active().unwrap().id;
    app.close_tabs(vec![first_tab]);
    assert_eq!(app.editor.active().unwrap().id, second_tab);

    app.open_path(&first);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    assert!(has_expanded_field(&app));

    // Invoking the frontmatter command on a collapsed note expands it.
    app.open_path(&second);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    assert!(!has_expanded_field(&app));
    app.markdown_front_matter();
    settle(&mut app);
    assert!(has_expanded_field(&app));

    let _ = std::fs::remove_dir_all(&dir);
}
