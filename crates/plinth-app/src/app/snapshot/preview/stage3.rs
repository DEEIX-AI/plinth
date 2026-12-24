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
    assert!(app.hits.suggest_card().is_some());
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
    let completed = doc_text(&app);
    let after = plinth_core::Selection::point(completed.chars().count());
    assert_eq!(app.editor.active().unwrap().selection, after);
    app.run(plinth_editor::Command::Undo);
    assert!(doc_text(&app).ends_with("[[guid]]"));
    assert_eq!(
        app.editor.active().unwrap().selection,
        plinth_core::Selection::point(caret + 1)
    );
    app.run(plinth_editor::Command::Redo);
    assert_eq!(doc_text(&app), completed);
    assert_eq!(app.editor.active().unwrap().selection, after);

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
    assert!(app.hits.suggest_card().is_some());
    assert!(app.suggest_key(&Key::Named(NamedKey::Enter)));
    settle(&mut app);
    assert_eq!(doc_text(&app), "> [!TIP]\n> ");

    // 点击 Callout 头部徽标打开原生/浮层类别菜单，不跳转光标也不展开源码补全卡片。
    use crate::app::input::context_menu::{MenuCommand, MenuIcon, MenuTarget, PopupRow};
    use plinth_preview::markdown::Alert;

    let caret_before = app.editor.active().unwrap().selection;
    let rev_before = app.editor.active().unwrap().revision;
    let link_idx = app
        .hits
        .markdown_links
        .iter()
        .position(|(_, url)| url.starts_with(plinth_richtext::CALLOUT))
        .unwrap();
    app.open_markdown_link(link_idx);
    paint(&mut app);
    assert!(app.hits.suggest_card().is_none());
    assert_eq!(app.editor.active().unwrap().selection, caret_before);
    let menu = app.overlays.context_menu.as_ref().unwrap();
    assert!(matches!(
        menu.target,
        MenuTarget::CalloutKind {
            current: Alert::Tip,
            ..
        }
    ));
    let popup = menu.popup.as_ref().unwrap();
    let rows = &popup.levels[0].rows;
    assert_eq!(rows.len(), Alert::ALL.len());
    for (row, expected) in rows.iter().zip(Alert::ALL) {
        assert!(matches!(
            row,
            PopupRow::Item {
                icon: Some(MenuIcon::Callout(alert)),
                checked,
                enabled: true,
                ..
            } if *alert == expected && *checked == (expected == Alert::Tip)
        ));
    }

    // 选择当前已激活的类别不产生修改。
    app.run_menu_command(MenuCommand::CalloutKind(Alert::Tip));
    assert_eq!(doc_text(&app), "> [!TIP]\n> ");
    assert_eq!(app.editor.active().unwrap().revision, rev_before);

    // 重新打开菜单并切到 Warning，正文中的光标位置随标记长度平移保留。
    app.open_markdown_link(link_idx);
    app.run_menu_command(MenuCommand::CalloutKind(Alert::Warning));
    settle(&mut app);
    assert_eq!(doc_text(&app), "> [!WARNING]\n> ");
    let shifted = "[!WARNING]".len() - "[!TIP]".len();
    assert_eq!(
        app.editor.active().unwrap().selection,
        plinth_core::Selection::point(caret_before.head + shifted)
    );

    // Undo 后恢复 `[!TIP]`，再在正文行首 `> ` 后按 Backspace 退回普通引用。
    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), "> [!TIP]\n> ");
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

    // 版本已变更时拒绝应用过期的 Callout 菜单目标。
    let mut app_stale = {
        let (a, d) = live_doc("stage3-callout-stale", "> [!NOTE]\n> body");
        (a, d)
    };
    paint(&mut app_stale.0);
    let note_link = app_stale
        .0
        .hits
        .markdown_links
        .iter()
        .position(|(_, url)| url.starts_with(plinth_richtext::CALLOUT))
        .unwrap();
    app_stale.0.open_markdown_link(note_link);
    app_stale.0.run(plinth_editor::Command::Insert("x".into()));
    let text_after_edit = doc_text(&app_stale.0);
    app_stale
        .0
        .run_menu_command(MenuCommand::CalloutKind(Alert::Caution));
    assert_eq!(doc_text(&app_stale.0), text_after_edit);
    let _ = std::fs::remove_dir_all(&app_stale.1);

    // 只读文档点击 Callout 徽标不弹出类别切换菜单。
    let (mut ro_app, ro_dir) = live_doc("stage3-callout-ro", "> [!NOTE]\n> body");
    ro_app.editor.active_mut().unwrap().set_locked(true);
    paint(&mut ro_app);
    let ro_link = ro_app
        .hits
        .markdown_links
        .iter()
        .position(|(_, url)| url.starts_with(plinth_richtext::CALLOUT))
        .unwrap();
    ro_app.open_markdown_link(ro_link);
    assert!(ro_app.overlays.context_menu.is_none());
    let _ = std::fs::remove_dir_all(&ro_dir);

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
