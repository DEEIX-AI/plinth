//! Markdown 属性面板和原文保存。

use super::*;

#[test]
fn notebook_properties_panel_edits_one_field_and_saves_portable_yaml() {
    use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuTarget};
    use plinth_preview::markdown::properties::PROPERTY;
    use plinth_preview::markdown::properties::path::ValueKind;
    let source = "---\nkind: 文章 # 原注释\nauthor:\n  - Dan Abramov\ntags:\n  - 技术\ncomplex: {a: 2} # 别动\n---\n\n正文 **保留**\n";
    let (mut app, dir) = live_doc("md-properties-form", source);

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
    app.run_menu_command(MenuCommand::PropertyNestedType(ValueKind::Object));
    settle(&mut app);
    assert!(doc_text(&app).contains("kind: {value: 文章}"));
    assert!(doc_text(&app).contains("complex: {a: 2} # 别动"));

    // Undo restores the original YAML header; Redo reapplies and persists cleanly to disk.
    app.run(plinth_editor::Command::Undo);
    assert_eq!(doc_text(&app), source);
    app.run(plinth_editor::Command::Redo);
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
fn property_values_open_anchored_editors_and_calendar_keeps_iso_yaml() {
    use crate::app::PickerPart;
    use crate::app::preview::markdown::properties::popup::CalendarPart;
    use plinth_preview::markdown::properties::{Kind, PROPERTY};

    let source = "---\nkind: 文章 # 注释\ntags: [学习]\ndate: 2026-11-05\nstarred:\n---\n\n正文\n";
    let (mut app, dir) = live_doc("md-properties-popover", source);
    let root = app.library_root().unwrap().to_owned();
    app.state.note_property_schema.insert(
        root.to_string_lossy().into_owned(),
        plinth_config::Json::parse(r#"{"kind":{"kind":"select","options":["文章","工具","随笔"]},"starred":{"kind":"checkbox"}}"#)
            .unwrap(),
    );
    let obsidian = root.join(".obsidian");
    std::fs::create_dir_all(&obsidian).unwrap();
    std::fs::write(
        obsidian.join("types.json"),
        r#"{"types":{"kind":"select","tags":"multiselect"}}"#,
    )
    .unwrap();
    app.property_types_changed(false, &[obsidian.join("types.json")]);
    let center = |r: plinth_render::Rect| (r.x + r.w * 0.5, r.y + r.h * 0.5);
    let value = |app: &App, index| {
        app.hits
            .markdown_links
            .iter()
            .find(|(_, link)| link == &format!("{PROPERTY}{index}"))
            .unwrap()
            .0
    };
    let click_part = |app: &mut App, part| {
        let rect = app
            .hits
            .picker_parts
            .iter()
            .find(|(_, p)| *p == part)
            .unwrap()
            .0;
        super::click(app, center(rect));
    };
    settle(&mut app);
    let hit = value(&app, 0);
    super::click(&mut app, center(hit));
    assert!(app.overlays.context_menu.is_none());
    assert_eq!(
        app.overlays.picker.property.as_ref().unwrap().kind(),
        Kind::Select
    );
    assert_eq!(app.layout.picker.x, hit.x);
    assert!(app.layout.picker.y >= hit.bottom());
    let screenshots = std::env::var_os("PLINTH_SNAPSHOT_DIR").is_some();
    if screenshots {
        super::shoot(&mut app, "minc-property-choice");
    }
    app.edit_field(|f| f.insert("教程"));
    assert_eq!(app.overlays.picker.hits.len(), 1);
    app.picker_accept();
    assert!(!app.overlays.picker.open);
    assert!(doc_text(&app).contains("kind: \"教程\" # 注释"));
    settle(&mut app);

    let hit = value(&app, 1);
    super::click(&mut app, center(hit));
    assert_eq!(
        app.overlays.picker.property.as_ref().unwrap().kind(),
        Kind::MultiSelect
    );
    app.edit_field(|f| f.insert("技术"));
    app.picker_accept();
    assert!(app.overlays.picker.open);
    assert!(doc_text(&app).contains("tags: [\"学习\", \"技术\"]"));
    app.picker_accept();
    assert!(app.overlays.picker.open);
    assert!(doc_text(&app).contains("tags: [\"技术\"]"));
    app.close_picker();
    settle(&mut app);

    let hit = value(&app, 2);
    super::click(&mut app, center(hit));
    settle(&mut app);
    assert_eq!(
        app.overlays.picker.property.as_ref().unwrap().month,
        (2026, 11)
    );
    if screenshots {
        super::shoot(&mut app, "minc-property-calendar");
    }
    click_part(&mut app, PickerPart::PropertyCalendar(CalendarPart::Next));
    settle(&mut app);
    assert_eq!(
        app.overlays.picker.property.as_ref().unwrap().month,
        (2026, 12)
    );
    click_part(&mut app, PickerPart::PropertyCalendar(CalendarPart::Day(2)));
    assert!(!app.overlays.picker.open);
    assert!(doc_text(&app).contains("date: \"2026-12-02\""));
    settle(&mut app);

    let hit = value(&app, 3);
    super::click(&mut app, center(hit));
    assert!(!app.overlays.picker.open);
    assert!(doc_text(&app).contains("starred: true"));
    app.run(plinth_editor::Command::Undo);
    assert!(doc_text(&app).contains("starred:\n---\n\n正文\n"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn property_panel_edits_inline_and_switches_between_fields_and_yaml() {
    use plinth_preview::markdown::properties::{COLLAPSE, FIELDS, PROPERTY, RAW, SOURCE};
    let source =
        "---\nkind: 文章 # keep\ntags:\n- 技术\n- 性能\nstarred: false\nrating: 5\n---\n\n正文\n";
    let (mut app, dir) = live_doc("md-property-inline", source);
    let click = |app: &mut App, target: &str| {
        let r = app
            .hits
            .markdown_links
            .iter()
            .find(|(_, url)| url == target)
            .unwrap()
            .0;
        super::click(app, (r.x + r.w / 2.0, r.y + r.h / 2.0));
    };
    click(&mut app, COLLAPSE);
    settle(&mut app);
    assert!(!app.hits.markdown_links.iter().any(|(_, url)| url == FIELDS));
    click(&mut app, COLLAPSE);
    settle(&mut app);
    if std::env::var_os("PLINTH_SNAPSHOT_DIR").is_some() {
        super::shoot(&mut app, "minc-property-fields");
    }

    click(&mut app, &format!("{PROPERTY}0"));
    settle(&mut app);
    if std::env::var_os("PLINTH_SNAPSHOT_DIR").is_some() {
        super::shoot(&mut app, "minc-property-inline");
    }
    let cell = app
        .hits
        .markdown_links
        .iter()
        .find(|(_, url)| url == &format!("{PROPERTY}0"))
        .unwrap()
        .0;
    assert_eq!(app.layout.picker, cell);
    app.edit_field(|field| {
        field.set_text("教程");
        true
    });
    // The same click commits the text and activates the name field.
    click(&mut app, &format!("{PROPERTY}name:0"));
    assert!(doc_text(&app).contains("kind: \"教程\" # keep"));
    app.edit_field(|field| {
        field.set_text("type");
        true
    });
    app.picker_accept();
    settle(&mut app);
    assert!(doc_text(&app).contains("\"type\": \"教程\" # keep"));

    click(&mut app, &format!("{PROPERTY}list:1"));
    app.edit_field(|field| field.insert("Web, UI"));
    app.picker_accept();
    settle(&mut app);
    assert!(doc_text(&app).contains("tags: [\"技术\", \"性能\", \"Web, UI\"]"));
    click(&mut app, &format!("{PROPERTY}item:1:0"));
    settle(&mut app);
    assert!(doc_text(&app).contains("tags: [\"性能\", \"Web, UI\"]"));
    click(&mut app, &format!("{PROPERTY}delete:2"));
    settle(&mut app);
    assert!(!doc_text(&app).contains("starred"));
    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert!(doc_text(&app).contains("starred: false"));

    click(&mut app, SOURCE);
    settle(&mut app);
    assert!(app.hits.markdown_links.iter().any(|(_, url)| url == RAW));
    assert!(app.overlays.picker.input.is_multiline());
    assert!(app.overlays.picker.input.text().starts_with("\"type\":"));
    app.picker_accept();
    settle(&mut app);
    assert!(!app.overlays.picker.open);
    if std::env::var_os("PLINTH_SNAPSHOT_DIR").is_some() {
        super::shoot(&mut app, "minc-property-source-idle");
    }
    click(&mut app, RAW);
    assert!(app.overlays.picker.input.is_multiline());
    app.edit_field(|field| {
        field.set_text("tags: [");
        true
    });
    if std::env::var_os("PLINTH_SNAPSHOT_DIR").is_some() {
        super::shoot(&mut app, "minc-property-source");
    }
    click(&mut app, FIELDS);
    assert!(app.overlays.picker.input.is_multiline());
    assert!(doc_text(&app).contains("starred: false"));
    app.edit_field(|field| {
        field.set_text("# raw\ntitle: 新标题\ntags: [技术]");
        true
    });
    click(&mut app, FIELDS);
    settle(&mut app);
    assert!(!app.overlays.picker.open);
    assert_eq!(
        doc_text(&app),
        "---\n# raw\ntitle: 新标题\ntags: [技术]\n---\n\n正文\n"
    );
    assert!(
        app.hits
            .markdown_links
            .iter()
            .any(|(_, url)| url == &format!("{PROPERTY}name:0"))
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn property_list_reserves_inline_editing_space_in_a_narrow_note() {
    use plinth_preview::markdown::properties::{ADD, FIELDS, PROPERTY, SOURCE};
    let dir = sample_folder("md-property-narrow");
    let path = dir.join("LIVE.md");
    std::fs::write(
        &path,
        "---\ntitle: 写作备忘\ndate: 2026-02-17\nstarred: true\ntags: [一个很长的属性标签用于检查窄窗口中添加按钮会不会挤到边缘]\nrating: 5\n---\n\n正文\n",
    )
    .unwrap();
    let mut app = app_with(&path, true);
    app.frame.renderer = Some(
        plinth_render::Renderer::offscreen(
            700.0,
            620.0,
            super::SCALE,
            app.palette.frame_bg,
            None,
            None,
        )
        .unwrap(),
    );
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let hit = |app: &App, target: &str| {
        app.hits
            .markdown_links
            .iter()
            .find(|(_, url)| url == target)
            .unwrap()
            .0
    };
    let (add, source) = (hit(&app, ADD), hit(&app, SOURCE));
    assert!(add.y > source.bottom(), "add={add:?}, source={source:?}");
    assert!(
        !app.hits.markdown_links.iter().any(|(_, url)| url == FIELDS),
        "fields mode only shows SOURCE toggle in header"
    );
    super::click(
        &mut app,
        (source.x + source.w * 0.5, source.y + source.h * 0.5),
    );
    settle(&mut app);
    let _fields_btn = hit(&app, FIELDS);
    let fields_idx = app
        .hits
        .markdown_links
        .iter()
        .position(|(_, url)| url == FIELDS)
        .unwrap();
    app.open_markdown_link(fields_idx);
    settle(&mut app);
    let plus = hit(&app, &format!("{PROPERTY}list:3"));
    let chip = hit(&app, &format!("{PROPERTY}item:3:0"));
    assert!(plus.y >= chip.bottom());

    super::click(&mut app, (plus.x + plus.w * 0.5, plus.y + plus.h * 0.5));
    settle(&mut app);
    assert!(app.overlays.picker.input.view.area.w >= 96.0);
    app.on_mouse_move(plus.x + plus.w * 0.5, plus.y + plus.h * 0.5);
    assert_eq!(app.pointer.cursor_icon, winit::window::CursorIcon::Text);
    if std::env::var_os("PLINTH_SNAPSHOT_DIR").is_some() {
        super::shoot(&mut app, "minc-property-narrow-dark");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn right_click_add_property_creates_frontmatter_on_note_without_properties() {
    use crate::app::input::context_menu::MenuCommand;
    use plinth_preview::markdown::properties::path::ValueKind;

    for (name, initial, key, expected_prefix) in [
        (
            "md-right-click-add-prop-body",
            "正文\n",
            "author",
            "---\nauthor: \"\"\n---\n\n正文\n",
        ),
        (
            "md-right-click-add-prop-empty",
            "",
            "score",
            "---\nscore: 0\n---\n\n",
        ),
    ] {
        let (mut app, dir) = live_doc(name, initial);
        settle(&mut app);
        let area = app.preview.markdown.area;
        right_click(&mut app, (area.x + area.w * 0.5, area.y + area.h * 0.5));

        let kind = if key == "score" {
            ValueKind::Number
        } else {
            ValueKind::String
        };
        app.run_menu_command(MenuCommand::PropertyAddKind(kind));
        paint(&mut app);

        assert!(app.overlays.picker.property.is_some());
        assert!(
            app.layout.picker.w > 0.0 && app.layout.picker.h > 0.0,
            "add-property input should remain visible without frontmatter: {:?}",
            app.layout.picker
        );

        app.edit_field(|f| f.insert(key));
        app.accept_property_picker();
        settle(&mut app);

        assert_eq!(doc_text(&app), expected_prefix);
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
fn datetime_preserves_time_and_wikilink_navigates_on_cmd_click() {
    use crate::app::PickerPart;
    use crate::app::input::context_menu::MenuCommand;
    use crate::app::preview::markdown::properties::popup::CalendarPart;
    use plinth_preview::markdown::properties::path::ValueKind;
    use plinth_preview::markdown::properties::{ADD, Kind, PROPERTY};

    let dir = sample_folder("md-properties-datetime-link");
    let target = dir.join("TargetNote.md");
    std::fs::write(&target, "# Target Note\n").unwrap();
    let live = dir.join("LIVE.md");
    let source = "---\nscheduled: 2026-12-05 14:30\nrelated: \"[[TargetNote]]\"\n---\n\n正文\n";
    std::fs::write(&live, source).unwrap();

    let mut app = app_with(&live, true);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);

    let center = |r: plinth_render::Rect| (r.x + r.w * 0.5, r.y + r.h * 0.5);
    let value_hit = |app: &App, index| {
        app.hits
            .markdown_links
            .iter()
            .find(|(_, link)| link == &format!("{PROPERTY}{index}"))
            .unwrap()
            .0
    };

    // DateTime opens calendar popover and preserves ` 14:30` suffix when choosing another day.
    let dt_rect = value_hit(&app, 0);
    super::click(&mut app, center(dt_rect));
    settle(&mut app);
    assert_eq!(
        app.overlays.picker.property.as_ref().unwrap().kind(),
        Kind::Date
    );
    let day_12 = app
        .hits
        .picker_parts
        .iter()
        .find(|(_, p)| *p == PickerPart::PropertyCalendar(CalendarPart::Day(12)))
        .unwrap()
        .0;
    super::click(&mut app, center(day_12));
    assert!(doc_text(&app).contains("scheduled: \"2026-12-12 14:30\""));

    settle(&mut app);

    // `+ Add property` menu lists the 6 pure YAML types and adds via inline key input.
    let add_rect = app
        .hits
        .markdown_links
        .iter()
        .find(|(_, link)| link == ADD)
        .unwrap()
        .0;
    super::click(&mut app, center(add_rect));
    let add_entries = &app.overlays.context_menu.as_ref().unwrap().entries;
    assert_eq!(add_entries.len(), 6);
    app.run_menu_command(MenuCommand::PropertyAddKind(ValueKind::Null));
    app.edit_field(|f| f.insert("nullable"));
    app.accept_property_picker();
    assert!(doc_text(&app).contains("nullable: null"));

    settle(&mut app);

    // Cmd-clicking a `[[TargetNote]]` property navigates to TargetNote.md.
    let link_rect = value_hit(&app, 1);
    app.pointer.modifiers = command_modifiers();
    super::click(&mut app, center(link_rect));
    app.pointer.modifiers = Default::default();
    let expected = plinth_config::files::canonicalize(&target).unwrap();
    assert_eq!(
        app.editor.active().and_then(|d| d.path.as_deref()),
        Some(expected.as_path())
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
fn opening_property_picker_releases_slash_overlay_during_preedit() {
    use crate::app::preview::markdown::properties::popup::PropertyInput;
    use plinth_richtext::overlay::{ActiveOverlay, ControlOverlay};
    use winit::keyboard::{Key, NamedKey};
    let (mut app, dir) = live_doc("property-replaces-slash", "---\nname: 原文\n---\n\n");
    app.run(plinth_editor::Command::DocEnd { extend: false });
    app.start_live_editing();
    app.track_suggest();
    app.run(plinth_editor::Command::Insert("/".into()));
    app.track_suggest();
    paint(&mut app);
    assert!(app.hits.suggest_card.is_some());
    app.on_ime(winit::event::Ime::Preedit("zhong".into(), Some((5, 5))));
    for key in [NamedKey::Space, NamedKey::Enter, NamedKey::Escape] {
        assert!(!app.suggest_key(&Key::Named(key)));
    }
    assert!(app.preview.markdown.suggest.at.is_some());
    app.on_ime(winit::event::Ime::Preedit(String::new(), None));
    use plinth_preview::markdown::properties::control::{PropertyControl, RowAction};
    let index = app
        .hits
        .markdown_controls
        .keys()
        .copied()
        .find(|&index| {
            app.hits.property_control(index) == Some(&PropertyControl::Row(0, RowAction::Value))
        })
        .unwrap();
    let rect = app.hits.markdown_links[index].0;
    app.open_property_value(0, rect, PropertyInput::Value);
    assert!(app.preview.markdown.suggest.at.is_none());
    assert!(
        matches!(app.preview.markdown.session.overlays.active, ActiveOverlay::Control(control) if control.kind == ControlOverlay::Picker)
    );
    std::fs::remove_dir_all(dir).unwrap();
}
