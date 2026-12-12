//! 桌面主菜单、底部/边界弹出菜单与目录工具多选扩展测试。

use super::*;

#[test]
fn desktop_app_menu_layout_submenus_search_and_quit() {
    use plinth_i18n::t;
    use winit::event::Ime;
    use winit::keyboard::{Key, NamedKey};

    let dir = sample_folder("desktop-app-menu");
    let mut app = app_with(&dir.join("short.rs"), false);
    // 默认（macOS/未开启时）不显示左上角主菜单按钮。
    assert_eq!(app.layout.app_menu_button, Rect::default());

    app.window.app_menu = true;
    app.relayout();
    paint(&mut app);

    let menu_btn = app.layout.app_menu_button;
    assert!(menu_btn.w > 0.0 && menu_btn.h > 0.0);
    assert!(app.layout.sidebar_button.x > menu_btn.right());
    assert!(app.layout.tabs.x > app.layout.sidebar_button.right());
    assert!(app.caption_controls().into_iter().any(|r| r == menu_btn));

    // 收起侧栏与起始页状态下仍显示左上角主菜单按钮。
    app.set_sidebar(false);
    app.panels.sidebar.motion = None;
    app.relayout();
    assert_eq!(app.layout.app_menu_button, menu_btn);

    let mut start = blank_app(false);
    start.panels.sidebar.legacy_chrome = false;
    start.window.app_menu = true;
    start.relayout();
    assert!(!start.sidebar_button_shown());
    assert!(start.layout.app_menu_button.w > 0.0);

    // 点击 ☰ 打开桌面主菜单，检查搜索行、6 个级联子菜单、快捷命令和红色退出行。
    let center = (menu_btn.x + menu_btn.w / 2.0, menu_btn.y + menu_btn.h / 2.0);
    app.on_mouse_move(center.0, center.1);
    assert_eq!(app.pointer.hover, Hover::AppMenuButton);
    click(&mut app, center);
    paint(&mut app);

    assert_eq!(
        app.overlays.menu_button,
        Some(crate::app::MenuButton::AppMenu)
    );
    let popup = app.popup().expect("点击 ☰ 后弹出桌面主菜单").clone();
    assert_eq!(
        popup.search_placeholder.as_deref(),
        Some(t!("menu-search-commands"))
    );
    let top = &popup.levels[0];
    assert!(matches!(top.rows[0], PopupRow::Query(ref q) if q.is_empty()));
    let submenus: Vec<&str> = top
        .rows
        .iter()
        .filter_map(|r| match r {
            PopupRow::Submenu { label, .. } => Some(label.title.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        submenus,
        [
            t!("menu-file"),
            t!("menu-edit"),
            t!("menu-format"),
            t!("menu-view"),
            t!("menu-help"),
        ]
    );
    assert!(top.rows.iter().any(|r| matches!(
        r,
        PopupRow::Item {
            label,
            destructive: true,
            ..
        } if label.title == t!("menu-quit")
    )));

    // 再点一次 ☰ 收起菜单。
    click(&mut app, center);
    assert!(app.popup().is_none());
    assert_eq!(app.overlays.menu_button, None);

    // 悬停一级子菜单「视图」展开，再通过搜索输入中文 IME 过滤并回车执行「状态栏」。
    click(&mut app, center);
    paint(&mut app);
    let view_row = app.popup().unwrap().levels[0]
        .rows
        .iter()
        .position(
            |r| matches!(r, PopupRow::Submenu { label, .. } if label.title == t!("menu-view")),
        )
        .unwrap();
    let view_rect = app.popup().unwrap().levels[0].row_rects[view_row];
    app.on_mouse_move(
        view_rect.x + view_rect.w / 2.0,
        view_rect.y + view_rect.h / 2.0,
    );
    paint(&mut app);
    assert_eq!(app.popup().unwrap().levels.len(), 2);

    // 搜索期间中文输入法组字与提交均进入菜单搜索框，不污染编辑器文档。
    let before_text = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string();
    assert!(app.takes_text());
    let query_text = t!("menu-status-bar").to_owned();
    app.on_ime(Ime::Preedit("zhuangtai".into(), Some((9, 9))));
    assert_eq!(app.popup().unwrap().preedit, "zhuangtai");
    app.on_ime(Ime::Commit(query_text.clone()));
    paint(&mut app);
    let popup = app.popup().unwrap();
    assert!(popup.preedit.is_empty());
    assert_eq!(popup.query, query_text);
    assert_eq!(popup.levels.len(), 1);
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string(),
        before_text
    );

    // 回车执行首个匹配命令「状态栏」。
    let was_shown = app.status_bar_shown();
    assert!(app.popup_logical_key(&Key::Named(NamedKey::Enter)));
    assert!(app.popup().is_none());
    assert_eq!(app.status_bar_shown(), !was_shown);

    // 打开菜单后按两次 Esc：先清空筛选，再关闭菜单。
    click(&mut app, center);
    paint(&mut app);
    assert!(app.popup_logical_key(&Key::Character("x".into())));
    assert_eq!(app.popup().unwrap().query, "x");
    assert!(app.popup_logical_key(&Key::Named(NamedKey::Escape)));
    assert!(app.popup().is_some());
    assert!(app.popup().unwrap().query.is_empty());
    assert!(app.popup_logical_key(&Key::Named(NamedKey::Escape)));
    assert!(app.popup().is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn desktop_app_menu_alt_tap_and_guards() {
    use winit::event::ElementState;
    use winit::keyboard::{Key, KeyCode, KeyLocation, NamedKey, PhysicalKey};

    let send_key = |app: &mut App, state: ElementState, logical_key: Key, phys: KeyCode| {
        let press = crate::app::input::keyboard::KeyPress {
            state,
            logical_key,
            physical_key: PhysicalKey::Code(phys),
            location: KeyLocation::Standard,
            text: None,
            repeat: false,
        };
        app.on_key_press(&press, "", None);
    };

    let mut app = blank_app(false);
    // 未启用桌面主菜单（例如 macOS）时，单按 Alt 不会打开浮层菜单。
    send_key(
        &mut app,
        ElementState::Pressed,
        Key::Named(NamedKey::Alt),
        KeyCode::AltLeft,
    );
    send_key(
        &mut app,
        ElementState::Released,
        Key::Named(NamedKey::Alt),
        KeyCode::AltLeft,
    );
    assert!(app.popup().is_none());

    // 启用桌面主菜单后，单按 Alt 打开，再单按 Alt 关闭。
    app.window.app_menu = true;
    app.relayout();
    send_key(
        &mut app,
        ElementState::Pressed,
        Key::Named(NamedKey::Alt),
        KeyCode::AltLeft,
    );
    send_key(
        &mut app,
        ElementState::Released,
        Key::Named(NamedKey::Alt),
        KeyCode::AltLeft,
    );
    assert_eq!(
        app.overlays.menu_button,
        Some(crate::app::MenuButton::AppMenu)
    );
    send_key(
        &mut app,
        ElementState::Pressed,
        Key::Named(NamedKey::Alt),
        KeyCode::AltLeft,
    );
    send_key(
        &mut app,
        ElementState::Released,
        Key::Named(NamedKey::Alt),
        KeyCode::AltLeft,
    );
    assert!(app.popup().is_none());

    // Alt + 其他键组合不得在松开 Alt 时误触发打开主菜单。
    send_key(
        &mut app,
        ElementState::Pressed,
        Key::Named(NamedKey::Alt),
        KeyCode::AltLeft,
    );
    send_key(
        &mut app,
        ElementState::Pressed,
        Key::Character("a".into()),
        KeyCode::KeyA,
    );
    send_key(
        &mut app,
        ElementState::Released,
        Key::Named(NamedKey::Alt),
        KeyCode::AltLeft,
    );
    assert!(app.popup().is_none());

    // Alt + 鼠标点击不得在松开 Alt 时误触发打开主菜单。
    send_key(
        &mut app,
        ElementState::Pressed,
        Key::Named(NamedKey::Alt),
        KeyCode::AltLeft,
    );
    click(&mut app, (200.0, 200.0));
    send_key(
        &mut app,
        ElementState::Released,
        Key::Named(NamedKey::Alt),
        KeyCode::AltLeft,
    );
    assert!(app.popup().is_none());

    // 隐藏左上角 ☰ 按钮后，布局不再保留该按钮，但单按 Alt 仍可正常呼出与关闭主菜单。
    app.config.ui_menu_button = Some(false);
    app.relayout();
    assert_eq!(app.layout.app_menu_button, Rect::default());
    send_key(
        &mut app,
        ElementState::Pressed,
        Key::Named(NamedKey::Alt),
        KeyCode::AltLeft,
    );
    send_key(
        &mut app,
        ElementState::Released,
        Key::Named(NamedKey::Alt),
        KeyCode::AltLeft,
    );
    assert_eq!(
        app.overlays.menu_button,
        Some(crate::app::MenuButton::AppMenu)
    );
    send_key(
        &mut app,
        ElementState::Pressed,
        Key::Named(NamedKey::Alt),
        KeyCode::AltLeft,
    );
    send_key(
        &mut app,
        ElementState::Released,
        Key::Named(NamedKey::Alt),
        KeyCode::AltLeft,
    );
    assert!(app.popup().is_none());
}

#[test]
fn context_menu_near_window_bottom_flips_above_click_point() {
    let dir = sample_folder("ctx-bottom-flip");
    for i in 0..30 {
        std::fs::write(dir.join(format!("note-{i:02}.md")), "").unwrap();
    }
    let mut app = app_with(&dir, false);
    paint(&mut app);

    let y = app.layout.tree.bottom() - 20.0;
    let at = (app.layout.tree.x + 40.0, y);
    right_click(&mut app, at);
    paint(&mut app);

    let level0 = &app.popup().unwrap().levels[0];
    assert!(
        level0.rect.bottom() <= y + 0.5,
        "{:?} at y={y}",
        level0.rect
    );
    assert!(
        level0.rect.h >= level0.content - 0.5,
        "menu should not collapse: {:?}",
        level0.rect
    );
    let _ = std::fs::remove_dir_all(&dir);
}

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
    paint(&mut app);
    let plus = app
        .hits
        .tree_row_actions
        .iter()
        .find(|&&(_, r, a)| r == folder_row && a == TreeRowAction::NewNote)
        .expect("hovered dir row should expose + button")
        .0;
    app.on_mouse_move(plus.x + plus.w * 0.5, plus.y + plus.h * 0.5);
    assert_eq!(
        app.pointer.hover,
        Hover::TreeRowAction(folder_row, TreeRowAction::NewNote)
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
