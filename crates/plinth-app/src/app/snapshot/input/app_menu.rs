//! 目录工具多选扩展测试。

use super::*;

#[test]
fn tree_tools_created_order_dir_hover_actions_non_active_export_and_merge_notes() {
    use crate::app::TreeRowAction;
    use crate::app::export::ExportFormat;

    let dir = sample_folder("tree-batch3b");
    let root = plinth_config::files::canonicalize(&dir).unwrap();
    std::fs::create_dir_all(root.join("notes")).unwrap();
    let first = root.join("notes/first.md");
    let second = root.join("notes/second.md");
    std::fs::write(&first, "---\ntitle: First\n---\n\nFirst body.\n").unwrap();
    std::fs::write(
        &second,
        "---\ntitle: Second\n---\n\n# Second Heading\n\nSecond body.\n",
    )
    .unwrap();

    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    App::apply_preview_state(&mut app.editor, &app.state);
    app.open_path(&root);
    app.open_path(&first);
    paint(&mut app);

    // 1. TreeTools 支持 CreatedDesc 排序并显示勾选状态。
    app.open_context_menu(MenuTarget::TreeTools, (10.0, 40.0));
    let tools = &app.overlays.context_menu.as_ref().unwrap().entries;
    assert!(crate::app::input::context_menu::MenuEntry::offers(
        tools,
        MenuCommand::TreeCreatedOrder
    ));
    app.run_menu_command(MenuCommand::TreeCreatedOrder);
    assert!(app.menu_checked(MenuCommand::TreeCreatedOrder));
    assert!(app.panels.sidebar.sort_by_created);
    assert_eq!(
        app.config.file_tree_sort_order,
        Some(plinth_config::FileTreeSortOrder::CreatedDesc)
    );
    paint(&mut app);

    // 2. 右键非当前打开的笔记同样启用「导出 ▸」。
    let entries = app.tree_menu_entries(Some(&second));
    let has_pdf_export = entries.iter().any(|entry| match entry {
        crate::app::input::context_menu::MenuEntry::Submenu(_, _, items) => {
            crate::app::input::context_menu::MenuEntry::offers(
                items,
                MenuCommand::TreeExport(ExportFormat::Pdf),
            )
        }
        _ => false,
    });
    assert!(
        has_pdf_export,
        "non-active note should offer Export submenu"
    );

    // 3. 悬停目录行出现 `+` / `…` 按钮，鼠标移到按钮上时不闪烁消失。
    let folder_row = row_of(&app, "notes");
    if !app.editor.workspace.as_ref().unwrap().rows()[folder_row].expanded {
        app.set_dir_expanded(folder_row, Some(true));
        paint(&mut app);
    }
    let center = tree_row_center(&app, folder_row);
    app.on_mouse_move(center.0, center.1);
    settle_hover(&mut app);
    paint(&mut app);
    let plus = app
        .hits
        .tree_row_actions
        .rect_of(&(folder_row, TreeRowAction::NewNote))
        .expect("hovered dir row should expose + button");
    app.on_mouse_move(plus.x + plus.w * 0.5, plus.y + plus.h * 0.5);
    assert_eq!(
        app.pointer.hover,
        Hover::Sidebar(SidebarHover::TreeRowAction(
            folder_row,
            TreeRowAction::NewNote
        ))
    );
    paint(&mut app);
    assert!(!app.hits.tree_row_actions.is_empty());

    // 4. 多选合并两篇笔记（切换回名称升序，保留第一篇属性，剔除后续属性并自动打开合并结果）。
    app.open_context_menu(MenuTarget::TreeTools, (10.0, 40.0));
    app.run_menu_command(MenuCommand::NotebookNameOrder(false));
    paint(&mut app);
    let r1 = row_of(&app, "first.md");
    let r2 = row_of(&app, "second.md");
    {
        let ws = app.editor.workspace.as_mut().unwrap();
        ws.select(Some(r1));
        ws.select_range(r2);
    }
    let multi_menu = app.tree_menu_entries(Some(&second));
    assert!(crate::app::input::context_menu::MenuEntry::offers(
        &multi_menu,
        MenuCommand::TreeMergeNotes
    ));
    app.run_tree_command(MenuCommand::TreeMergeNotes, Some(second.clone()));
    let merged_doc = app.editor.active().unwrap();
    let merged_path = merged_doc.path.as_deref().unwrap().to_path_buf();
    assert_ne!(merged_path, first);
    assert_ne!(merged_path, second);
    assert!(first.is_file() && second.is_file());
    let merged_text = merged_doc.text().rope().unwrap().to_string();
    assert!(
        merged_text.starts_with("---\ntitle: First\n---"),
        "{merged_text:?}"
    );
    assert!(!merged_text.contains("title: Second"), "{merged_text:?}");
    assert!(
        merged_text.contains("# first\n\nFirst body.\n\n---\n\n# Second Heading\n\nSecond body."),
        "{merged_text:?}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
