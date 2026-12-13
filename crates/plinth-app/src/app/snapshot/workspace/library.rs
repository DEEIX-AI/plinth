//! 笔记库的磁盘、卡片点击、滚动与保留编辑现场的集成测试。

use super::*;
use crate::app::workspace::library::{CardContent, LibraryTarget, PreviewLine};
use crate::theme::TREE_ROW;

fn hit(app: &App, target: LibraryTarget) -> Rect {
    app.hits
        .library
        .iter()
        .find(|(_, t)| *t == target)
        .unwrap()
        .0
}

fn press(app: &mut App, rect: Rect) {
    click(app, (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0));
    paint(app);
}

#[test]
fn library_browses_real_folders_and_returns_to_the_same_notes() {
    let dir = sample_folder("library-browse");
    let notes = dir.join("笔记库");
    std::fs::create_dir(&notes).unwrap();
    let root = plinth_config::files::canonicalize(&notes).unwrap();
    let folder = root.join("博客");
    let note = folder.join("随笔.md");
    std::fs::create_dir_all(&folder).unwrap();
    let source = "---\ntags: [日记]\n---\n\n# 随笔\n\n第一段。\n下一行。\n\n第二段。\n";
    std::fs::write(&note, source).unwrap();
    std::fs::write(root.join(".private.md"), "hidden").unwrap();
    std::fs::write(root.join("说明.MD"), "这是根目录的说明。").unwrap();

    let mut app = blank_app(false);
    App::apply_preview_state(&mut app.editor, &app.state);
    app.open_path(&root);
    paint(&mut app);
    assert!(app.library_shown());
    assert_eq!(app.library.folder.as_deref(), Some(root.as_path()));
    assert!(app.editor.documents.is_empty());
    assert!(app.library_home_button().bottom() <= app.layout.tree.y);
    assert_eq!(app.library.cards.len(), 2);
    assert_eq!(app.library.cards[0].name, "博客");
    let CardContent::Folder(Some(folder_card)) = &app.library.cards[0].content else {
        panic!("缺少文件夹预览")
    };
    assert_eq!((folder_card.count, folder_card.papers), (1, 1));
    let front = folder_card.front.as_ref().unwrap();
    assert_eq!(front.name, "随笔");
    assert!(matches!(&front.content, CardContent::Note(lines)
        if lines.contains(&PreviewLine::Text("第二段。".into()))));
    assert_eq!(app.library.cards[1].name, "说明");
    assert!(matches!(app.library.cards[1].content, CardContent::Note(_)));

    let folder_card = hit(&app, LibraryTarget::Card(0));
    let paper = hit(&app, LibraryTarget::Card(1));
    assert!(folder_card.y < paper.y && (folder_card.bottom() - paper.bottom()).abs() < 1.0);
    assert!((paper.h / paper.w - 1.2).abs() < 0.01);
    press(&mut app, folder_card);
    assert_eq!(
        app.editor.root(),
        Some(root.as_path()),
        "浏览不会切换笔记库"
    );
    assert_eq!(app.library.folder.as_deref(), Some(folder.as_path()));
    let CardContent::Note(lines) = &app.library.cards[0].content else {
        panic!("缺少笔记预览")
    };
    assert_eq!(
        lines.as_slice(),
        [
            PreviewLine::Heading("随笔".into()),
            PreviewLine::Text("第一段。下一行。".into()),
            PreviewLine::Text("第二段。".into())
        ]
    );
    assert_eq!(app.library.cards.len(), 1);
    let home = app.library_home_button();
    press(&mut app, home);
    assert_eq!(app.library.folder.as_deref(), Some(root.as_path()));

    // 在主页使用现有的文件树浏览文件夹，仍能展开和定位原目录。
    let row = row_of(&app, "博客");
    let tree = app.layout.tree;
    press(
        &mut app,
        Rect::new(
            tree.x + 10.0,
            tree.y + row as f32 * TREE_ROW,
            80.0,
            TREE_ROW,
        ),
    );
    assert_eq!(app.library.folder.as_deref(), Some(folder.as_path()));
    let note_card = hit(&app, LibraryTarget::Card(0));
    press(&mut app, note_card);
    assert!(app.markdown_live());
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.path.as_ref(), Some(&note));
    let id = doc.id;
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
    app.run(Command::Insert("未保存".into()));
    assert!(app.editor.active().unwrap().is_dirty());

    let home = app.library_home_button();
    press(&mut app, home);
    assert!(app.library_shown());
    assert_eq!(app.library.folder.as_deref(), Some(root.as_path()));
    assert_eq!(app.editor.tab_count(), 2);
    assert!(app.editor.document(id).unwrap().is_dirty());
    press(&mut app, home);
    assert_eq!(app.editor.tab_count(), 2, "重复点击主页不重复开标签");
    let index = app.editor.index_of(id).unwrap();
    let tab = app.hits.tabs.iter().find(|h| h.index == index).unwrap().tab;
    press(&mut app, tab);
    assert_eq!(app.editor.active().unwrap().id, id);
    assert!(app.editor.active().unwrap().is_dirty());
    assert_eq!(
        std::fs::read_to_string(note).unwrap(),
        source,
        "浏览不会改写笔记"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn library_card_drag_drops_into_folder_reorders_grid_and_cancels_on_escape() {
    let (mut app, root) = note_app("library-card-drag");
    paint(&mut app);

    let folder = root.join("Recipes");
    let cfg = root.join("config.txt");
    let mint = root.join("薄荷.md");

    let card_rect = |app: &App, target_path: &Path| -> Rect {
        let index = app
            .library
            .cards
            .iter()
            .position(|c| c.path == target_path)
            .unwrap();
        hit(app, LibraryTarget::Card(index))
    };

    // 1. Short click (< 5px) still opens a note card on mouse_up.
    let mint_rect = card_rect(&app, &mint);
    app.on_mouse_move(
        mint_rect.x + mint_rect.w * 0.5,
        mint_rect.y + mint_rect.h * 0.5,
    );
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(
        mint_rect.x + mint_rect.w * 0.5 + 2.0,
        mint_rect.y + mint_rect.h * 0.5 + 2.0,
    );
    app.on_mouse_up(MouseButton::Left);
    paint(&mut app);
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&mint));

    // Return to library root.
    app.browse_library_folder(root.clone(), Focus::Editor);
    paint(&mut app);

    // 2. Pressing Escape during an active card drag cancels without moving files or changing order.
    let before_names: Vec<_> = app.library.cards.iter().map(|c| c.name.clone()).collect();
    let r_cfg = card_rect(&app, &cfg);
    let r_folder = card_rect(&app, &folder);
    app.on_mouse_move(r_cfg.x + r_cfg.w * 0.5, r_cfg.y + r_cfg.h * 0.5);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(r_folder.x + r_folder.w * 0.5, r_folder.y + r_folder.h * 0.5);
    assert!(app.library.has_card_drag());
    assert_eq!(app.library.drop_over_folder(), Some(folder.as_path()));
    app.on_key_press(
        &crate::app::input::keyboard::KeyPress {
            state: winit::event::ElementState::Pressed,
            logical_key: winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape),
            physical_key: winit::keyboard::PhysicalKey::Code(winit::keyboard::KeyCode::Escape),
            location: winit::keyboard::KeyLocation::Standard,
            text: None,
            repeat: false,
        },
        "",
        None,
    );
    assert!(!app.library.has_card_drag());
    assert!(cfg.exists());
    let after_escape: Vec<_> = app.library.cards.iter().map(|c| c.name.clone()).collect();
    assert_eq!(after_escape, before_names);

    // 3. Dragging config.txt onto the middle of Recipes moves the file into Recipes.
    let r_cfg = card_rect(&app, &cfg);
    let r_folder = card_rect(&app, &folder);
    app.on_mouse_move(r_cfg.x + r_cfg.w * 0.5, r_cfg.y + r_cfg.h * 0.5);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(r_folder.x + r_folder.w * 0.5, r_folder.y + r_folder.h * 0.5);
    assert_eq!(app.library.drop_over_folder(), Some(folder.as_path()));
    app.on_mouse_up(MouseButton::Left);
    paint(&mut app);
    assert!(!cfg.exists());
    assert!(folder.join("config.txt").exists());

    // 4. Dragging 薄荷.md to the left edge of Recipes reorders grid and syncs manual_orders.
    let r_mint = card_rect(&app, &mint);
    let r_folder = card_rect(&app, &folder);
    app.on_mouse_move(r_mint.x + r_mint.w * 0.5, r_mint.y + r_mint.h * 0.5);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(r_folder.x + 6.0, r_folder.y + r_folder.h * 0.5);
    assert!(
        app.library.drop_over_folder().is_none(),
        "outer edge targets reorder slot, not folder drop"
    );
    app.on_mouse_up(MouseButton::Left);
    paint(&mut app);

    assert!(app.panels.sidebar.manual_sort);
    let saved = app.panels.sidebar.manual_orders.get(&root).unwrap();
    let pos_mint = saved.iter().position(|n| n == "薄荷.md").unwrap();
    let pos_folder = saved.iter().position(|n| n == "Recipes").unwrap();
    assert!(
        pos_mint < pos_folder,
        "薄荷.md should reorder before Recipes: {saved:?}"
    );

    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
}

#[test]
fn library_list_mode_toggles_persists_navigates_and_reorders() {
    let (mut app, root) = note_app("library-list-mode");
    paint(&mut app);

    // 1. Toggle from grid to list mode via the header Segmented control.
    assert!(!app.library_list_view());
    let list_toggle = hit(&app, LibraryTarget::ViewMode(true));
    press(&mut app, list_toggle);
    assert!(app.library_list_view());
    assert!(app.state.library_list_view);

    let grid = app.library_grid(app.layout.editor);
    assert!(grid.list);
    assert_eq!(grid.cols, 1);
    assert!((grid.height - 40.0).abs() < 0.01);

    let card_rect = |app: &App, target_path: &Path| -> Rect {
        let index = app
            .library
            .cards
            .iter()
            .position(|c| c.path == target_path)
            .unwrap();
        hit(app, LibraryTarget::Card(index))
    };

    let folder = root.join("Recipes");
    let cfg = root.join("config.txt");
    let mint = root.join("薄荷.md");

    let r_folder = card_rect(&app, &folder);
    let r_mint = card_rect(&app, &mint);
    assert!((r_folder.h - 40.0).abs() < 0.5);
    assert!((r_mint.h - 40.0).abs() < 0.5);
    assert!(r_mint.y > r_folder.y);

    // 2. Vertical drag of config.txt onto the middle of Recipes moves it into Recipes.
    let r_cfg = card_rect(&app, &cfg);
    app.on_mouse_move(r_cfg.x + r_cfg.w * 0.5, r_cfg.y + r_cfg.h * 0.5);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(r_folder.x + r_folder.w * 0.5, r_folder.y + r_folder.h * 0.5);
    assert_eq!(app.library.drop_over_folder(), Some(folder.as_path()));
    app.on_mouse_up(MouseButton::Left);
    paint(&mut app);
    assert!(!cfg.exists());
    assert!(folder.join("config.txt").exists());

    // 3. Vertical drag of 薄荷.md to the top edge (y < 25%) of Recipes reorders before Recipes.
    let r_mint = card_rect(&app, &mint);
    let r_folder = card_rect(&app, &folder);
    app.on_mouse_move(r_mint.x + r_mint.w * 0.5, r_mint.y + r_mint.h * 0.5);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(r_folder.x + r_folder.w * 0.5, r_folder.y + 4.0);
    assert!(app.library.drop_over_folder().is_none());
    app.on_mouse_up(MouseButton::Left);
    paint(&mut app);
    let saved = app.panels.sidebar.manual_orders.get(&root).unwrap();
    let pos_mint = saved.iter().position(|n| n == "薄荷.md").unwrap();
    let pos_folder = saved.iter().position(|n| n == "Recipes").unwrap();
    assert!(pos_mint < pos_folder);

    // 4. Clicking a folder row opens it, and clicking a note row opens the note.
    let r_folder = card_rect(&app, &folder);
    press(&mut app, r_folder);
    assert_eq!(app.library.folder.as_deref(), Some(folder.as_path()));
    let moved_cfg = hit(&app, LibraryTarget::Card(0));
    assert!((moved_cfg.h - 40.0).abs() < 0.5);

    app.browse_library_folder(root.clone(), Focus::Editor);
    paint(&mut app);
    let r_mint = card_rect(&app, &mint);
    press(&mut app, r_mint);
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&mint));

    // 5. Return to library and switch back to grid mode.
    app.browse_library_folder(root.clone(), Focus::Editor);
    paint(&mut app);
    let grid_toggle = hit(&app, LibraryTarget::ViewMode(false));
    press(&mut app, grid_toggle);
    assert!(!app.library_list_view());
    assert!(!app.state.library_list_view);
    let paper = card_rect(&app, &mint);
    assert!((paper.h / paper.w - 1.2).abs() < 0.01);

    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
}
