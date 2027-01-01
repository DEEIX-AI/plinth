//! Markdown 属性面板和原文保存。

use super::*;

#[test]
fn notebook_properties_panel_edits_one_field_and_saves_portable_yaml() {
    use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuTarget};
    use plinth_preview::markdown::properties::control::{PropertyControl, RowAction};
    use plinth_preview::markdown::properties::path::ValueKind;
    let source = "---\nkind: 文章 # 原注释\nauthor:\n  - Dan Abramov\ntags:\n  - 技术\ncomplex: {a: 2} # 别动\n---\n\n正文 **保留**\n";
    let (mut app, dir) = live_doc("md-properties-form", source);

    assert!(
        !app.hits.markdown_links.iter().enumerate().any(|(i, _)| {
            app.hits.property_control(i) == Some(&PropertyControl::Row(0, RowAction::Type))
        }),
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
        .enumerate()
        .find_map(|(i, (rect, _))| {
            (app.hits.property_control(i) == Some(&PropertyControl::Row(0, RowAction::Type)))
                .then_some(*rect)
        })
        .unwrap();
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
        .enumerate()
        .find_map(|(i, (rect, _))| {
            (app.hits.property_control(i) == Some(&PropertyControl::Row(0, RowAction::Type)))
                .then_some(*rect)
        })
        .unwrap();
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
    use plinth_preview::markdown::properties::control::{PropertyControl, RowAction};

    let dir = sample_folder("md-properties-collapsed-default");
    let first = dir.join("first.md");
    let second = dir.join("second.md");
    std::fs::write(&first, "---\ntitle: First\n---\n\nBody\n").unwrap();
    std::fs::write(&second, "---\ntitle: Second\n---\n\nBody\n").unwrap();

    let mut app = app_with(&first, false);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let has_expanded_field = |app: &App| {
        app.hits.markdown_links.iter().enumerate().any(|(i, _)| {
            app.hits.property_control(i) == Some(&PropertyControl::Row(0, RowAction::Type))
        })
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

#[test]
fn yaml_properties_type_conversion_reorder_list_toggle_and_source_guard() {
    use crate::app::input::context_menu::MenuCommand;
    use crate::app::preview::markdown::properties::popup::PropertyInput;
    use plinth_preview::markdown::properties::Kind;
    use plinth_preview::markdown::properties::control::PropertyControl;

    let source = "---\ncount: \"42\"\ntags: [\"rust\", \"md\"]\nflag: \"maybe\"\n---\n\n正文\n";
    let (mut app, dir) = live_doc("stage3-yaml", source);
    let doc_id = app.editor.active().unwrap().id;
    let rev = app.editor.active().unwrap().revision;

    // 无损转换：第 0 行文本 `"42"` -> Number（立即生效，不弹窗）。
    app.run_property_menu(
        doc_id,
        rev,
        Some(0),
        MenuCommand::PropertyType(Kind::Number),
    );
    assert!(app.overlays.form_dialog.is_none());
    assert!(doc_text(&app).contains("count: 42"));

    // 有损重置：第 2 行 `"maybe"` -> Number（弹窗并给出重置提示）。
    let rev = app.editor.active().unwrap().revision;
    app.run_property_menu(
        doc_id,
        rev,
        Some(2),
        MenuCommand::PropertyType(Kind::Number),
    );
    let dialog = app.overlays.form_dialog.as_ref().unwrap();
    assert!(dialog.error.is_some());
    app.close_form_dialog();

    // 下移属性与行内↔块列表切换。
    let rev = app.editor.active().unwrap().revision;
    app.run_property_menu(doc_id, rev, Some(0), MenuCommand::PropertyMoveDown);
    settle(&mut app);
    let rev = app.editor.active().unwrap().revision;
    app.run_property_menu(doc_id, rev, Some(0), MenuCommand::PropertyToggleListStyle);
    settle(&mut app);
    assert!(doc_text(&app).contains("tags:\n  - rust\n  - md"));

    // 源码模式：非法 YAML 阻止退出并保留用户草稿与 `source_error`。
    app.show_property_source(true, plinth_render::Rect::new(0.0, 0.0, 200.0, 80.0));
    settle(&mut app);
    let raw_idx = app
        .hits
        .markdown_links
        .iter()
        .enumerate()
        .position(|(i, _)| app.hits.property_control(i) == Some(&PropertyControl::Raw))
        .unwrap();
    app.open_markdown_link(raw_idx);
    app.overlays.picker.input.set_text("broken: [");
    app.refresh_property_picker();
    assert!(!app.finish_property_picker());
    let popup = app.overlays.picker.property.as_ref().unwrap();
    assert!(matches!(popup.input, PropertyInput::Source));
    assert!(popup.source_error.is_some());
    assert_eq!(app.overlays.picker.input.text(), "broken: [");

    // 点击切回字段模式同样被拦住，防止丢失未修正的源码草稿。
    let fields_anchor = plinth_render::Rect::default();
    app.show_property_source(false, fields_anchor);
    assert_eq!(app.overlays.picker.input.text(), "broken: [");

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
fn polish_property_escape_cancels_composition_then_field_then_panel() {
    use plinth_preview::markdown::properties::control::{PropertyControl, RowAction};
    use winit::event::Ime;
    use winit::keyboard::NamedKey;
    let source = "---\ntitle: Walk\ntags: [notes]\n---\n\n# Walk\n";
    let (mut app, dir) = live_doc("property-escape", source);
    let id = app.editor.active().unwrap().id;
    app.toggle_property_panel();
    settle(&mut app);
    let index = (0..app.hits.markdown_links.len())
        .find(|&i| app.hits.property_control(i) == Some(&PropertyControl::Row(0, RowAction::Value)))
        .unwrap();
    app.open_markdown_link(index);
    assert!(app.overlays.picker.open);
    let initial = app.overlays.picker.input.text().to_owned();
    assert_eq!(initial, "Walk");
    let revision = app.editor.active().unwrap().revision;
    for clear_first in [false, true] {
        app.on_ime(Ime::Preedit("ni".into(), Some((2, 2))));
        named_key(&mut app, NamedKey::Escape);
        assert!(app.overlays.picker.open);
        assert!(app.ime.field_preedit.is_empty());
        if clear_first {
            app.on_ime(Ime::Preedit(String::new(), None));
        }
        app.on_ime(Ime::Commit("临时".into()));
        assert_eq!(app.overlays.picker.input.text(), initial);
    }
    // 立即确认属性也不能把已经取消的候选写回原文。
    named_key(&mut app, NamedKey::Enter);
    assert!(!app.overlays.picker.open);
    assert_eq!(app.editor.active().unwrap().revision, revision);
    assert_eq!(doc_text(&app), source);
    settle(&mut app);
    app.open_markdown_link(index);
    assert!(app.overlays.picker.open);
    // 取消后没有旧提交，新一轮组字也能在原字段里正常确认。
    app.on_ime(Ime::Preedit("ni".into(), Some((2, 2))));
    named_key(&mut app, NamedKey::Escape);
    app.on_ime(Ime::Preedit("hao".into(), Some((3, 3))));
    app.on_ime(Ime::Preedit(String::new(), None));
    app.on_ime(Ime::Commit("好".into()));
    assert_eq!(app.overlays.picker.input.text().matches('好').count(), 1);
    named_key(&mut app, NamedKey::Escape);
    assert!(!app.overlays.picker.open);
    assert!(app.preview.markdown.property_expanded.contains(&id));
    named_key(&mut app, NamedKey::Escape);
    assert!(!app.preview.markdown.property_expanded.contains(&id));
    assert_eq!(app.focus, Focus::Editor);
    assert_eq!(doc_text(&app), source);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn polish_choice_escape_keeps_confirmed_value_and_body_focus() {
    use plinth_config::Json;
    use plinth_preview::markdown::properties::control::{PropertyControl, RowAction};
    use winit::keyboard::NamedKey;
    let source = "---\ntags: [notes]\n---\n\nBody\n";
    let (mut app, dir) = live_doc("property-choices", source);
    let scope = app.property_scope();
    app.state.note_property_schema.insert(
        scope,
        Json::Object(
            [(
                "tags".into(),
                Json::Object([("kind".into(), Json::String("multiselect".into()))].into()),
            )]
            .into(),
        ),
    );
    let id = app.editor.active().unwrap().id;
    app.toggle_property_panel();
    settle(&mut app);
    let index = (0..app.hits.markdown_links.len())
        .find(|&i| app.hits.property_control(i) == Some(&PropertyControl::Row(0, RowAction::Value)))
        .unwrap();
    app.open_markdown_link(index);
    app.overlays.picker.input.set_text("confirmed");
    app.picker_refresh();
    app.picker_accept();
    let confirmed = doc_text(&app);
    assert!(confirmed.contains("confirmed"));
    named_key(&mut app, NamedKey::Escape);
    assert!(app.overlays.picker.open);
    assert!(
        !app.overlays
            .picker
            .property
            .as_ref()
            .unwrap()
            .show_choices()
    );
    named_key(&mut app, NamedKey::Escape);
    assert!(!app.overlays.picker.open);
    named_key(&mut app, NamedKey::Escape);
    assert!(!app.preview.markdown.property_expanded.contains(&id));
    assert_eq!(doc_text(&app), confirmed);
    app.run(plinth_editor::Command::Undo);
    assert_eq!(doc_text(&app), source);
    app.toggle_property_panel();
    settle(&mut app);
    let point = point_of(
        &app,
        app.preview
            .markdown
            .full_text()
            .unwrap()
            .find("Body")
            .unwrap(),
    );
    super::click(&mut app, point);
    named_key(&mut app, NamedKey::Escape);
    assert!(app.preview.markdown.property_expanded.contains(&id));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn remembered_markdown_view_restores_the_open_note_after_restart() {
    let dir = sample_folder("markdown-view-restore");
    let path = dir.join("long.md");
    std::fs::write(
        &path,
        format!("---\ntitle: Long\n---\n\n{}", "A paragraph.\n\n".repeat(80)),
    )
    .unwrap();
    let mut app = app_with(&path, false);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    app.toggle_property_panel();
    settle(&mut app);
    app.preview.markdown.scroll_to(320.);
    assert_eq!(app.preview.markdown.scroll(), 320.);
    app.remember_session();

    let mut next = blank_app(false);
    next.state = plinth_config::State::parse(&app.state.to_json());
    next.config.markdown_default_view = Some(plinth_config::MarkdownDefaultView::Rich);
    App::apply_markdown_default_view(&mut next.editor, &next.config, &next.state);
    next.open_folder_now(&dir);
    let id = next.editor.active().unwrap().id;
    assert!(!next.editor.active().unwrap().is_pending());
    assert_eq!(next.preview.markdown.session_view(id), Some((320., true)));
    settle(&mut next);
    assert_eq!(next.preview.markdown.scroll(), 320.);
    assert!(next.preview.markdown.property_expanded.contains(&id));

    // Save again with a second note visible only in a background pane.
    let second = dir.join("other.md");
    std::fs::write(&second, "Second.\n\n".repeat(120)).unwrap();
    let left = next.editor.panes.focused;
    next.run_action(crate::keymap::Action::SplitRight);
    next.open_path(&second);
    settle(&mut next);
    next.preview.markdown.scroll_to(160.);
    next.focus_pane(left);
    settle(&mut next);
    next.preview.markdown.scroll_to(288.);
    assert_eq!(next.preview.markdown.scroll(), 288.);
    next.remember_session();
    let mut split = blank_app(false);
    split.state = plinth_config::State::parse(&next.state.to_json());
    App::apply_markdown_default_view(&mut split.editor, &next.config, &split.state);
    split.open_folder_now(&dir);
    settle(&mut split);
    assert_eq!(split.preview.markdown.scroll(), 288.);
    split.focus_pane(split.editor.panes.others[0].id);
    settle(&mut split);
    assert_eq!(split.preview.markdown.scroll(), 160.);
    assert!(
        !split
            .preview
            .markdown
            .property_expanded
            .contains(&split.editor.active().unwrap().id)
    );
    std::fs::remove_dir_all(dir).unwrap();
}
