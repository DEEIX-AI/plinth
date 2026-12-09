//! Stage 3 高频组件交互端到端快照测试：
//! 1. `[[WikiLink]]` 即时检索补全；
//! 2. Callout `[!` 补全、点击图标切换、转普通引用及标题 Backspace 退回；
//! 3. 表格手柄拖拽重排、剪切行/列、多格 TSV 粘贴与末行全空 Enter 退表；
//! 4. YAML 属性面板无损/重置转换、上下移动、行内↔块列表切换与源码校验不丢草稿；
//! 5. 块级 `$$` 与行内 `$...$` 实时同步公式预览。

use winit::keyboard::{Key, NamedKey};

use super::*;

#[test]
fn wikilink_autocomplete_searches_workspace_notes_and_closes_brackets() {
    let dir = sample_folder("stage3-wikilink");
    std::fs::write(dir.join("note.md"), "").unwrap();
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("sub/architecture.md"), "# 架构\n").unwrap();
    std::fs::write(dir.join("sub/guide.md"), "# 指南\n").unwrap();

    let mut app = app_with(&dir.join("note.md"), false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    app.start_live_editing();
    app.overlays.picker.stale = true;
    app.track_suggest();
    settle(&mut app);

    app.run(plinth_editor::Command::Insert("参考 [[arch".into()));
    app.track_suggest();
    assert!(!app.preview.markdown.suggest.hits.is_empty());
    paint(&mut app);
    assert!(app.hits.suggest_card.is_some());
    assert!(app.suggest_key(&Key::Named(NamedKey::Enter)));
    settle(&mut app);
    assert_eq!(doc_text(&app), "参考 [[architecture]]");

    // 已经存在闭合 `]]` 时只填入中间部分并把光标移至 `]]` 之后。
    app.run(plinth_editor::Command::Insert("\n详见 [[gui]]".into()));
    let end = doc_text(&app).len();
    let doc = app.editor.active_mut().unwrap();
    let caret = doc.text().rope().unwrap().byte_to_char(end - 2);
    doc.selection = plinth_core::Selection::point(caret);
    app.track_suggest();
    app.run(plinth_editor::Command::Insert("d".into()));
    app.track_suggest();
    paint(&mut app);
    assert!(app.suggest_key(&Key::Named(NamedKey::Enter)));
    settle(&mut app);
    assert!(doc_text(&app).contains("详见 [[guide]]"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn callout_autocomplete_header_switcher_and_backspace_revert() {
    let (mut app, dir) = live_doc("stage3-callout", "> [!");
    app.start_live_editing();
    app.track_suggest();
    let end = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .len_chars();
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(end);
    app.run(plinth_editor::Command::Insert("ti".into()));
    app.track_suggest();
    paint(&mut app);
    assert!(app.hits.suggest_card.is_some());
    assert!(app.suggest_key(&Key::Named(NamedKey::Enter)));
    settle(&mut app);
    assert_eq!(doc_text(&app), "> [!TIP]\n> ");

    // 点击 Callout 头部链接打开切换菜单并切到 Warning。
    let (rect, link_idx) = app
        .hits
        .markdown_links
        .iter()
        .enumerate()
        .find(|(_, (_, url))| url.starts_with(plinth_richtext::CALLOUT))
        .map(|(i, (r, _))| (*r, i))
        .unwrap();
    let _ = rect;
    app.open_markdown_link(link_idx);
    paint(&mut app);
    assert!(app.hits.suggest_card.is_some());
    // Warning 是第 4 项（下标 3）。
    app.accept_suggest(3);
    settle(&mut app);
    assert_eq!(doc_text(&app), "> [!WARNING]\n> ");

    // 点击 Callout 头部并选择「转为普通引用」（最后一项）。
    let link_idx = app
        .hits
        .markdown_links
        .iter()
        .position(|(_, url)| url.starts_with(plinth_richtext::CALLOUT))
        .unwrap();
    app.open_markdown_link(link_idx);
    paint(&mut app);
    let last = app.preview.markdown.suggest.hits.len() - 1;
    app.accept_suggest(last);
    settle(&mut app);
    assert_eq!(doc_text(&app), "> ");

    // Undo 后恢复 `[!WARNING]`，再在正文行首 `> ` 后按 Backspace 退回普通引用。
    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), "> [!WARNING]\n> ");
    let end = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .len_chars();
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(end);
    let bs = Key::Named(NamedKey::Backspace);
    assert!(app.markdown_key(&bs, false));
    settle(&mut app);
    assert_eq!(doc_text(&app), "> ");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn table_handle_drag_cut_tsv_paste_and_empty_last_row_exit() {
    let table = "| A | B |\n|---|---|\n| r1 | 1 |\n| r2 | 2 |\n|   |   |\n";
    let (mut app, dir) = live_doc("stage3-table", table);
    settle(&mut app);

    // 1. 末行全空按 Enter：删去空尾行并退出表格。
    let last_cell = doc_text(&app).rfind("|   |").unwrap() + 2;
    let pos = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .byte_to_char(last_cell);
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(pos);
    let enter = Key::Named(NamedKey::Enter);
    assert!(app.markdown_key(&enter, false));
    settle(&mut app);
    assert_eq!(
        doc_text(&app),
        "| A | B |\n|---|---|\n| r1 | 1 |\n| r2 | 2 |\n\n\n"
    );

    // 2. 拖拽行手柄（第 1 行拖到第 2 行下方）。
    let hit = app.hits.markdown_tables[0].clone();
    let pill_y = hit.rect.y + hit.rows[0] + hit.rows[1] * 0.5;
    let pill_x = hit.visible.x;
    app.on_mouse_move(pill_x + 2.0, pill_y);
    paint(&mut app);
    let row_pill = app
        .hits
        .markdown_links
        .iter()
        .find(|(_, u)| u.ends_with("menu-row:0:1"))
        .unwrap()
        .0;
    let sx = row_pill.x + row_pill.w * 0.5;
    let sy = row_pill.y + row_pill.h * 0.5;
    let drop_y = hit.rect.y + hit.rows.iter().sum::<f32>();
    app.on_mouse_move(sx, sy);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(sx, sy + 10.0);
    app.on_mouse_move(sx, drop_y);
    paint(&mut app);
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);
    assert!(
        doc_text(&app).contains("| r2 | 2 |\n| r1 | 1 |"),
        "{}",
        doc_text(&app)
    );

    // 3. 剪切列并验证内容被删除且剪贴板拿到列数据。
    let range = app.hits.markdown_tables[0].range.clone();
    assert!(app.run_table_handle_op(range, 0, 1, "cut-column"));
    settle(&mut app);
    assert!(!doc_text(&app).contains("| B |"));
    assert_eq!(app.clipboard_text().as_deref(), Some("B\n2\n1"));

    // 4. 在表选区直接粘贴 TSV。
    let hit = app.hits.markdown_tables[0].clone();
    app.preview.markdown.table_selection = Some(crate::app::preview::markdown::TableSelection {
        doc: app.editor.active().unwrap().id,
        revision: app.editor.active().unwrap().revision,
        block: hit.block,
        range: hit.range,
        anchor: (1, 0),
        focus: (1, 0),
    });
    app.set_clipboard("X\tY".into(), false);
    app.paste();
    settle(&mut app);
    assert!(doc_text(&app).contains("| X | Y |"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn yaml_properties_type_conversion_reorder_list_toggle_and_source_guard() {
    use crate::app::input::context_menu::MenuCommand;
    use crate::app::preview::markdown::properties::popup::PropertyInput;
    use plinth_preview::markdown::properties::{Kind, PROPERTY, RAW};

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
        .position(|(_, url)| url == RAW)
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
    let _ = PROPERTY;

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn nested_yaml_properties_render_structured_labels_and_open_source_on_click() {
    use plinth_preview::markdown::properties::SOURCE;

    let source = "---\ntoc:\n  levels: [2, 3]\n  numbered: false\npackage:\n  name: acme-md\n  exports:\n    targets: [browser, node]\nlinks:\n  - label: GitHub\n    url: https://example.com/repo\n---\n\n正文\n";
    let (mut app, dir) = live_doc("stage3-nested-yaml", source);
    settle(&mut app);

    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    let texts: Vec<&str> = laid
        .block_at(0)
        .unwrap()
        .items()
        .iter()
        .filter_map(|item| match item {
            plinth_typeset::Item::Text { text, .. } => Some(text.as_ref()),
            _ => None,
        })
        .collect();
    assert!(
        texts.iter().any(|t| t.contains("levels")) && texts.iter().any(|t| t.contains("GitHub")),
        "missing expected nested labels in {texts:?}"
    );
    assert!(
        texts
            .iter()
            .all(|t| !t.contains("复杂 YAML") && !t.contains("Complex YAML")),
        "unexpected unsupported fallback in {texts:?}"
    );

    let idx = app
        .hits
        .markdown_links
        .iter()
        .position(|(_, url)| url == SOURCE)
        .unwrap();
    app.open_markdown_link(idx);
    settle(&mut app);
    assert!(
        app.preview
            .markdown
            .property_source
            .contains(&app.editor.active().unwrap().id)
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn math_blocks_and_inline_math_preview_update_synchronously() {
    let (mut app, dir) = live_doc("stage3-math", "$$\nx^2\n$$\n\n行内 $E=mc^2$ 测试\n");
    settle(&mut app);

    // 块级公式：编辑 `raw.block` 后不等待后台重解析，直接排版出更新后的公式项。
    let at_x2 = doc_text(&app).find("x^2").unwrap();
    let pos = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .byte_to_char(at_x2 + 3);
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(pos);
    app.run(plinth_editor::Command::Insert(" + y^2".into()));
    paint(&mut app);
    let block_text = app
        .preview
        .markdown
        .session
        .layout
        .as_ref()
        .unwrap()
        .block_at(0)
        .unwrap()
        .text()
        .to_owned();
    assert!(block_text.contains("x^2 + y^2"), "{block_text}");

    // 行内 `$E=mc^2$`：光标落在公式内部，绘制实时气泡不崩溃且源码保持完整。
    let at_inline = doc_text(&app).find("E=mc^2").unwrap() + 1;
    let pos = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .byte_to_char(at_inline);
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(pos);
    settle(&mut app);
    assert!(doc_text(&app).contains("$E=mc^2$"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn nested_yaml_properties_support_full_interactive_editing_and_source_cancel() {
    use crate::app::input::context_menu::{MenuCommand, MenuTarget};
    use plinth_preview::markdown::properties::path::{PathStep, encode_path, node_at_path};
    use plinth_preview::markdown::properties::{
        CANCEL, NESTED_ADD_ITEM, NESTED_ADD_KEY, NESTED_BOOL, NESTED_VAL, PROPERTY, SOURCE,
        YamlNode,
    };

    let source = "---\n# keep comment\ntoc:\n  levels: [2, 3]\n  numbered: false\npackage:\n  name: acme-md\n  license: MIT\nlinks:\n  - label: GitHub\n    url: https://example.com/repo\n---\n\n正文\n";
    let (mut app, dir) = live_doc("stage3-nested-yaml-edit", source);
    settle(&mut app);

    let find_link = |app: &App, target: &str| {
        app.hits
            .markdown_links
            .iter()
            .position(|(_, url)| url == target)
            .unwrap_or_else(|| {
                let urls: Vec<&str> = app
                    .hits
                    .markdown_links
                    .iter()
                    .map(|(_, u)| u.as_str())
                    .collect();
                panic!("missing link {target:?} in {urls:?}");
            })
    };

    // 1. 1-click nested bool toggle on `toc.numbered` + Undo restores false.
    let numbered_path = vec![
        PathStep::Key("toc".into()),
        PathStep::Key("numbered".into()),
    ];
    let idx = find_link(
        &app,
        &format!("{NESTED_BOOL}{}", encode_path(&numbered_path)),
    );
    app.open_markdown_link(idx);
    settle(&mut app);
    assert_eq!(
        node_at_path(&doc_text(&app), &numbered_path),
        Some(YamlNode::Bool(true))
    );
    assert!(doc_text(&app).contains("# keep comment"));
    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(
        node_at_path(&doc_text(&app), &numbered_path),
        Some(YamlNode::Bool(false))
    );

    // 2. Inline scalar edits on `package.name` and `links[0].label`.
    let pkg_name_path = vec![
        PathStep::Key("package".into()),
        PathStep::Key("name".into()),
    ];
    let idx = find_link(
        &app,
        &format!("{NESTED_VAL}{}", encode_path(&pkg_name_path)),
    );
    app.open_markdown_link(idx);
    app.overlays.picker.input.set_text("plinth-md");
    app.refresh_property_picker();
    assert!(app.finish_property_picker());
    settle(&mut app);
    assert_eq!(
        node_at_path(&doc_text(&app), &pkg_name_path),
        Some(YamlNode::Text("plinth-md".into()))
    );

    let link_label_path = vec![
        PathStep::Key("links".into()),
        PathStep::Index(0),
        PathStep::Key("label".into()),
    ];
    let idx = find_link(
        &app,
        &format!("{NESTED_VAL}{}", encode_path(&link_label_path)),
    );
    app.open_markdown_link(idx);
    app.overlays.picker.input.set_text("Homepage");
    app.refresh_property_picker();
    assert!(app.finish_property_picker());
    settle(&mut app);
    assert_eq!(
        node_at_path(&doc_text(&app), &link_label_path),
        Some(YamlNode::Text("Homepage".into()))
    );

    // 3. Append scalar item to `toc.levels`.
    let levels_path = vec![PathStep::Key("toc".into()), PathStep::Key("levels".into())];
    let idx = find_link(
        &app,
        &format!("{NESTED_ADD_ITEM}{}", encode_path(&levels_path)),
    );
    app.open_markdown_link(idx);
    app.overlays.picker.input.set_text("4");
    app.refresh_property_picker();
    assert!(app.finish_property_picker());
    settle(&mut app);
    assert_eq!(
        node_at_path(
            &doc_text(&app),
            &[
                PathStep::Key("toc".into()),
                PathStep::Key("levels".into()),
                PathStep::Index(2),
            ],
        ),
        Some(YamlNode::Number("4".into()))
    );

    // 4. Append object item directly to object-array `links` (`NESTED_ADD_ITEM`).
    let links_path = vec![PathStep::Key("links".into())];
    let idx = find_link(
        &app,
        &format!("{NESTED_ADD_ITEM}{}", encode_path(&links_path)),
    );
    app.open_markdown_link(idx);
    settle(&mut app);
    assert_eq!(
        node_at_path(
            &doc_text(&app),
            &[
                PathStep::Key("links".into()),
                PathStep::Index(1),
                PathStep::Key("label".into()),
            ],
        ),
        Some(YamlNode::Text(String::new()))
    );

    // 5. Add nested key under `package`.
    let pkg_path = vec![PathStep::Key("package".into())];
    let idx = find_link(&app, &format!("{NESTED_ADD_KEY}{}", encode_path(&pkg_path)));
    app.open_markdown_link(idx);
    app.overlays.picker.input.set_text("private");
    app.refresh_property_picker();
    assert!(app.finish_property_picker());
    settle(&mut app);
    assert_eq!(
        node_at_path(
            &doc_text(&app),
            &[
                PathStep::Key("package".into()),
                PathStep::Key("private".into())
            ],
        ),
        Some(YamlNode::Text(String::new()))
    );

    // 6. Toggle flow <-> block layout via context menu on top-level `toc` type icon.
    let toc_path = vec![PathStep::Key("toc".into())];
    let idx = find_link(&app, &format!("{PROPERTY}type:0"));
    app.open_markdown_link(idx);
    assert!(matches!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(MenuTarget::NoteProperty(menu)) if menu.nested_path == toc_path && menu.can_toggle_flow
    ));
    app.run_menu_command(MenuCommand::PropertyNestedToggleFlow);
    settle(&mut app);
    assert!(matches!(
        node_at_path(&doc_text(&app), &toc_path),
        Some(YamlNode::Map { flow: true, .. })
    ));

    // 7. Source mode: type broken YAML, then click CANCEL to discard draft and exit source mode.
    let before_source = doc_text(&app);
    let source_idx = find_link(&app, SOURCE);
    app.open_markdown_link(source_idx);
    settle(&mut app);
    app.overlays.picker.input.set_text("broken: [");
    app.refresh_property_picker();
    let cancel_idx = find_link(&app, CANCEL);
    app.open_markdown_link(cancel_idx);
    settle(&mut app);
    assert!(app.overlays.picker.property.is_none());
    assert!(
        !app.preview
            .markdown
            .property_source
            .contains(&app.editor.active().unwrap().id)
    );
    assert_eq!(doc_text(&app), before_source);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn property_ledger_pairs_short_scalars_aligns_object_table_and_handles_right_click() {
    use plinth_preview::markdown::properties::path::{PathStep, encode_path, node_at_path};
    use plinth_preview::markdown::properties::{
        COLLAPSE, FIELDS, NESTED_ADD_ITEM, NESTED_DEL, NESTED_VAL, PROPERTY, SOURCE,
    };

    let source = "\
---
title: Plinth
draft: false
version: 2
tags: [rust, markdown]
links:
  - label: GitHub
    url: https://example.com/repo
  - label: Docs
    url: https://example.com/docs
---

正文
";
    let (mut app, dir) = live_doc("stage3-yaml-ledger", source);
    settle(&mut app);

    let find_rect = |app: &App, target: &str| {
        app.hits
            .markdown_links
            .iter()
            .find(|(_, url)| url == target)
            .unwrap_or_else(|| panic!("missing link {target:?}"))
            .0
    };

    // 1. Short adjacent scalars (`title`, `draft`) pair on the same visual row (`y` equal, right > left),
    //    while odd scalar `version` and list `tags` stay on subsequent rows.
    let title_key = find_rect(&app, &format!("{PROPERTY}name:0"));
    let draft_key = find_rect(&app, &format!("{PROPERTY}name:1"));
    let version_key = find_rect(&app, &format!("{PROPERTY}name:2"));
    let tags_key = find_rect(&app, &format!("{PROPERTY}name:3"));
    assert_eq!(title_key.y, draft_key.y);
    assert!(draft_key.x > title_key.right());
    assert!(version_key.y > title_key.bottom() - 2.0);
    assert!(tags_key.y > version_key.bottom() - 2.0);

    // 2. Homogeneous object-array `links` aligns columns across rows and supports delete/add.
    let l0_label = find_rect(
        &app,
        &format!(
            "{NESTED_VAL}{}",
            encode_path(&[
                PathStep::Key("links".into()),
                PathStep::Index(0),
                PathStep::Key("label".into()),
            ])
        ),
    );
    let l1_label = find_rect(
        &app,
        &format!(
            "{NESTED_VAL}{}",
            encode_path(&[
                PathStep::Key("links".into()),
                PathStep::Index(1),
                PathStep::Key("label".into()),
            ])
        ),
    );
    let l0_url = find_rect(
        &app,
        &format!(
            "{NESTED_VAL}{}",
            encode_path(&[
                PathStep::Key("links".into()),
                PathStep::Index(0),
                PathStep::Key("url".into()),
            ])
        ),
    );
    let l1_url = find_rect(
        &app,
        &format!(
            "{NESTED_VAL}{}",
            encode_path(&[
                PathStep::Key("links".into()),
                PathStep::Index(1),
                PathStep::Key("url".into()),
            ])
        ),
    );
    assert_eq!(l0_label.x, l1_label.x);
    assert_eq!(l0_url.x, l1_url.x);
    assert!(l1_label.y > l0_label.y);
    assert!(app.hits.markdown_links.iter().any(|(_, u)| u
        == &format!(
            "{NESTED_ADD_ITEM}{}",
            encode_path(&[PathStep::Key("links".into())])
        )));

    let del0 = app
        .hits
        .markdown_links
        .iter()
        .position(|(_, u)| {
            u == &format!(
                "{NESTED_DEL}{}",
                encode_path(&[PathStep::Key("links".into()), PathStep::Index(0)])
            )
        })
        .unwrap();
    app.open_markdown_link(del0);
    settle(&mut app);
    assert_eq!(
        node_at_path(
            &doc_text(&app),
            &[
                PathStep::Key("links".into()),
                PathStep::Index(0),
                PathStep::Key("label".into()),
            ],
        ),
        Some(plinth_preview::markdown::properties::YamlNode::Text(
            "Docs".into()
        ))
    );

    // 3. Right-click directly on a property key opens NoteProperty context menu.
    let key_rect = find_rect(&app, &format!("{PROPERTY}name:0"));
    app.context_click(key_rect.x + key_rect.w * 0.5, key_rect.y + key_rect.h * 0.5);
    assert!(matches!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(MenuTarget::NoteProperty(menu)) if menu.index == Some(0)
    ));
    app.overlays.context_menu = None;

    // 4. Segmented control & collapsed strip: fields mode exposes SOURCE only; collapsed hides both.
    assert!(app.hits.markdown_links.iter().any(|(_, u)| u == SOURCE));
    assert!(!app.hits.markdown_links.iter().any(|(_, u)| u == FIELDS));
    let collapse = find_rect(&app, COLLAPSE);
    super::click(
        &mut app,
        (collapse.x + collapse.w * 0.5, collapse.y + collapse.h * 0.5),
    );
    settle(&mut app);
    assert!(!app.hits.markdown_links.iter().any(|(_, u)| u == SOURCE));
    assert!(!app.hits.markdown_links.iter().any(|(_, u)| u == FIELDS));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn table_mouse_selection_keeps_active_overlay_in_sync() {
    use plinth_richtext::overlay::ActiveOverlay;

    let (mut app, dir) = live_doc(
        "stage3-table-overlay-sync",
        "| A | B |\n| --- | --- |\n| 1 | 2 |\n\nProse line\n",
    );
    settle(&mut app);
    put_caret(&mut app, "1", true);
    paint(&mut app);

    let table_range = app
        .editor
        .active()
        .and_then(|d| d.text().rope())
        .and_then(|_| {
            app.preview
                .markdown
                .session
                .parsed
                .as_ref()
                .and_then(|p| p.leaves.iter().find(|l| l.table).map(|l| l.range.clone()))
        })
        .expect("table range");
    assert!(app.run_table_handle_op(table_range, 0, 0, "select-table"));
    assert!(matches!(
        app.preview.markdown.session.overlays.active,
        ActiveOverlay::TableSelection(_)
    ));

    let screen_point_of = |app: &App, byte_pos: usize| -> (f32, f32) {
        let laid = app.preview.markdown.session.layout.as_ref().unwrap();
        let (x, y, h) = laid.caret_point(byte_pos).unwrap();
        let scroll = app.preview.markdown.scroll();
        (
            laid.column_bounds().0 + x + 4.0,
            app.preview.markdown.area.y + y - scroll + h * 0.5,
        )
    };

    // Clicking on prose must clear both `table_selection` and `ActiveOverlay::TableSelection`.
    let text = doc_text(&app);
    let prose_pt = screen_point_of(&app, text.find("Prose").unwrap());
    super::click(&mut app, prose_pt);
    paint(&mut app);
    assert!(app.preview.markdown.table_selection.is_none());
    assert_eq!(
        app.preview.markdown.session.overlays.active,
        ActiveOverlay::None
    );

    // Shift+clicking a table cell creates a table selection and activates `ActiveOverlay::TableSelection`.
    let cell_b_pt = screen_point_of(&app, text.find("2").unwrap());
    super::click(&mut app, cell_b_pt);
    paint(&mut app);
    app.pointer.modifiers = winit::keyboard::ModifiersState::SHIFT;
    let cell_a_pt = screen_point_of(&app, text.find("A").unwrap());
    super::click(&mut app, cell_a_pt);
    app.pointer.modifiers = winit::keyboard::ModifiersState::empty();
    paint(&mut app);
    assert!(app.preview.markdown.table_selection.is_some());
    assert!(matches!(
        app.preview.markdown.session.overlays.active,
        ActiveOverlay::TableSelection(_)
    ));

    // Clicking outside the preview content area also clears `ActiveOverlay::TableSelection`.
    let outside_pt = (
        app.preview.markdown.area.x + 8.0,
        app.preview.markdown.area.y + 8.0,
    );
    super::click(&mut app, outside_pt);
    paint(&mut app);
    assert!(app.preview.markdown.table_selection.is_none());
    assert_eq!(
        app.preview.markdown.session.overlays.active,
        ActiveOverlay::None
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn toggling_preserve_line_breaks_keeps_decorations_and_live_editing_state() {
    use plinth_richtext::{ByteOffset, Decoration, DecorationId, DecorationLayer, MarkStyle};

    let (mut app, dir) = live_doc("stage3-line-breaks-deco", "first line\nsecond line\n");
    settle(&mut app);
    put_caret(&mut app, "first", true);
    paint(&mut app);
    assert!(app.live_editing());

    app.preview
        .markdown
        .session
        .decorations
        .upsert(Decoration::mark(
            DecorationId(42),
            DecorationLayer::Annotation,
            ByteOffset::range(0.."first".len()),
            MarkStyle::SolidUnderline(plinth_render::Color::hex(0x2288ff)),
        ));
    let two_lines = app.preview.markdown.full_text().unwrap();
    assert!(
        two_lines.contains("first line\nsecond line"),
        "{two_lines:?}"
    );

    app.settings_toggle(crate::layout::Setting::MarkdownPreserveLineBreaks);
    settle(&mut app);
    assert!(!app.markdown_preserve_line_breaks());
    assert!(
        app.live_editing(),
        "live editing state must survive option toggle"
    );
    assert_eq!(
        app.preview
            .markdown
            .session
            .decorations
            .get(DecorationId(42))
            .map(|d| d.range.clone()),
        Some(ByteOffset::range(0.."first".len()))
    );
    let folded = app.preview.markdown.full_text().unwrap();
    assert!(folded.contains("first line second line"), "{folded:?}");

    app.settings_toggle(crate::layout::Setting::MarkdownPreserveLineBreaks);
    settle(&mut app);
    assert!(app.markdown_preserve_line_breaks());
    assert!(
        app.preview
            .markdown
            .session
            .decorations
            .get(DecorationId(42))
            .is_some()
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn clearing_line_in_list_heading_quote_and_table_preserves_vertical_height() {
    let source = "# Heading\n\nParagraph text\n\n- list text\n\n> quote text\n\n| A | B |\n| --- | --- |\n| cell | end |\n\nAnchor tail\n";
    let (mut app, dir) = live_doc("stage3-height-stability", source);
    settle(&mut app);

    let tail_y = |app: &App| -> f32 {
        let pos = doc_text(app).find("Anchor tail").unwrap();
        app.preview
            .markdown
            .session
            .layout
            .as_ref()
            .and_then(|laid| laid.caret_point(pos))
            .map(|(_, y, _)| y)
            .expect("tail caret point")
    };
    let line_height_at = |app: &App, byte_pos: usize| -> f32 {
        app.preview
            .markdown
            .session
            .layout
            .as_ref()
            .and_then(|laid| laid.caret_point(byte_pos))
            .map(|(_, _, h)| h)
            .expect("caret height")
    };

    // 1. Clearing paragraph text completely with Backspace preserves height and tail Y.
    put_caret(&mut app, "Paragraph text", true);
    paint(&mut app);
    let tail_before_para = tail_y(&app);
    let h_before_para = line_height_at(&app, doc_text(&app).find("Paragraph").unwrap());
    for _ in 0.."Paragraph text".chars().count() {
        app.run(plinth_editor::Command::Backspace { word: false });
    }
    settle(&mut app);
    let caret_src = app.live_caret_source().unwrap();
    let h_after_para = line_height_at(&app, caret_src);
    assert!(
        (h_after_para - h_before_para).abs() < 0.5,
        "clearing paragraph line must preserve caret height: before={h_before_para}, after={h_after_para}"
    );
    assert!(
        (tail_y(&app) - tail_before_para).abs() <= 1.0,
        "clearing paragraph text must not vertically shift Anchor tail: before={tail_before_para}, after={}, text={:?}",
        tail_y(&app),
        doc_text(&app)
    );

    // 2. Clearing list item text (keeping `- `) preserves caret height and tail Y.
    put_caret(&mut app, "list text", true);
    paint(&mut app);
    let tail_before_list = tail_y(&app);
    let h_before_list = line_height_at(&app, doc_text(&app).find("list text").unwrap());
    for _ in 0.."list text".chars().count() {
        app.run(plinth_editor::Command::Backspace { word: false });
    }
    settle(&mut app);
    let h_after_list = line_height_at(&app, app.live_caret_source().unwrap());
    assert!(
        (h_after_list - h_before_list).abs() < 0.5,
        "clearing list item text must preserve caret height: before={h_before_list}, after={h_after_list}"
    );
    assert!(
        (tail_y(&app) - tail_before_list).abs() <= 1.0,
        "clearing list item text must not shift Anchor tail: before={tail_before_list}, after={}",
        tail_y(&app)
    );

    // 3. Clearing blockquote line text (keeping `> `) preserves caret height and tail Y.
    put_caret(&mut app, "quote text", true);
    paint(&mut app);
    let tail_before_quote = tail_y(&app);
    let h_before_quote = line_height_at(&app, doc_text(&app).find("quote text").unwrap());
    for _ in 0.."quote text".chars().count() {
        app.run(plinth_editor::Command::Backspace { word: false });
    }
    settle(&mut app);
    let h_after_quote = line_height_at(&app, app.live_caret_source().unwrap());
    assert!(
        (h_after_quote - h_before_quote).abs() < 0.5,
        "clearing quote line text must preserve caret height: before={h_before_quote}, after={h_after_quote}"
    );
    assert!(
        (tail_y(&app) - tail_before_quote).abs() <= 1.0,
        "clearing quote line text must not shift Anchor tail: before={tail_before_quote}, after={}",
        tail_y(&app)
    );

    // 4. Clearing a table cell text preserves row height and tail Y.
    put_caret(&mut app, "cell", true);
    paint(&mut app);
    let tail_before_cell = tail_y(&app);
    for _ in 0.."cell".chars().count() {
        app.run(plinth_editor::Command::Backspace { word: false });
    }
    settle(&mut app);
    assert!(
        (tail_y(&app) - tail_before_cell).abs() <= 1.0,
        "clearing table cell text must not collapse row height or shift Anchor tail: before={tail_before_cell}, after={}",
        tail_y(&app)
    );

    // 5. Clearing empty ATX heading text preserves heading line height and tail Y.
    put_caret(&mut app, "Heading", true);
    paint(&mut app);
    let tail_before_heading = tail_y(&app);
    let h_before_heading = line_height_at(&app, doc_text(&app).find("Heading").unwrap());
    for _ in 0.."Heading".chars().count() {
        app.run(plinth_editor::Command::Backspace { word: false });
    }
    settle(&mut app);
    let h_after_heading = line_height_at(&app, app.live_caret_source().unwrap());
    assert!(
        (h_after_heading - h_before_heading).abs() < 0.5,
        "clearing heading text must preserve heading caret height: before={h_before_heading}, after={h_after_heading}"
    );
    assert!(
        (tail_y(&app) - tail_before_heading).abs() <= 1.0,
        "clearing heading text must not collapse heading row or shift Anchor tail: before={tail_before_heading}, after={}",
        tail_y(&app)
    );

    let _ = std::fs::remove_dir_all(&dir);
}
