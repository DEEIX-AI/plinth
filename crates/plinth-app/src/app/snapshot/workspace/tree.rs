//! 文件树的测试：放不下的名称、横向滚动、新建条目的输入行、工具栏、固定在顶部的目录，
//! 紧凑目录，以及在终端中打开。

use super::*;

mod rows;

#[test]
fn active_file_highlight_stays_on_its_row_while_a_folder_toggles() {
    let dir = sample_folder("tree-fold-active-file");
    let folder = dir.join("folder");
    std::fs::create_dir(&folder).unwrap();
    for name in ["one.md", "two.md", "three.md"] {
        std::fs::write(folder.join(name), "# Child").unwrap();
    }
    let note = dir.join("current.md");
    std::fs::write(&note, "# Current").unwrap();
    let mut app = app_with(&note, false);
    app.panels.sidebar.legacy_chrome = false;
    app.config.ui_animations = Some(true);
    paint(&mut app);

    let active_pixel = |app: &App| {
        let renderer = app.frame.renderer.as_ref().unwrap();
        let scale = renderer.scale_factor();
        let image = renderer.image().unwrap();
        let (_, y) = tree_row_center(app, row_of(app, "current.md"));
        let x = app.layout.tree.right() - 28.0;
        image.pixels[(y * scale) as usize * image.width as usize + (x * scale) as usize]
    };
    let expected = active_pixel(&app);
    for expanded in [true, false, true, false] {
        let at = tree_row_center(&app, row_of(&app, "folder"));
        click(&mut app, at);
        paint(&mut app);
        let ws = app.editor.workspace.as_ref().unwrap();
        assert_eq!(ws.rows()[row_of(&app, "folder")].expanded, expanded);
        assert_eq!(active_pixel(&app), expected, "expanded = {expanded}");
    }

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn pressing_a_file_keeps_the_active_background_until_open() {
    let dir = sample_folder("tree-stable-click");
    for name in ["current.md", "next.md"] {
        std::fs::write(dir.join(name), "# Note").unwrap();
    }
    let mut app = app_with(&dir.join("current.md"), false);
    app.panels.sidebar.legacy_chrome = false;
    app.config.ui_animations = Some(true);
    paint(&mut app);

    let pixels = |app: &App| {
        let renderer = app.frame.renderer.as_ref().unwrap();
        let scale = renderer.scale_factor();
        let image = renderer.image().unwrap();
        ["current.md", "next.md"].map(|file| {
            let (_, y) = tree_row_center(app, row_of(app, file));
            let x = app.layout.tree.right() - 28.0;
            image.pixels[(y * scale) as usize * image.width as usize + (x * scale) as usize]
        })
    };
    let active = pixels(&app)[0];
    for file in ["current.md", "next.md"] {
        let (x, y) = tree_row_center(&app, row_of(&app, file));
        app.on_mouse_move(x, y);
        paint(&mut app);
        let before = pixels(&app);
        assert_ne!(before[0], before[1]);
        app.on_mouse_down(MouseButton::Left);
        paint(&mut app);
        assert_eq!(pixels(&app), before);
        app.on_mouse_up(MouseButton::Left);
        paint(&mut app);
        assert_eq!(app.editor.active().unwrap().name(), file);
        assert_eq!(pixels(&app)[usize::from(file == "next.md")], active);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn tree_tools_create_a_file_and_collapse_folders() {
    let dir = sample_folder("tools");
    let mut app = app_with(&dir.join("a.txt"), false);
    paint(&mut app);

    let button = |app: &App, tool: TreeTool| {
        app.hits
            .sidebar_header
            .rect_of(&crate::app::hits::SidebarHeaderHit::Tool(tool))
            .unwrap()
    };

    // 新建文件：输入名称并回车，文件被创建并打开。
    let new_file = button(&app, TreeTool::NewFile);
    app.on_mouse_move(new_file.x + 4.0, new_file.y + 4.0);
    app.on_mouse_down(MouseButton::Left);
    assert!(matches!(
        app.panels.name_input.as_ref().map(|e| e.kind),
        Some(EntryKind::File)
    ));
    app.edit_field(|f| f.insert("deep/hello.rs"));
    app.submit_prompt();
    assert!(dir.join("deep/hello.rs").exists());
    assert_eq!(app.editor.active().unwrap().name(), "hello.rs");
    assert!(app.panels.name_input.is_none());

    // 新建目录：创建在选中文件所在的目录中（`hello.rs` 在 `deep` 里），焦点留在文件树。
    paint(&mut app);
    let new_folder = button(&app, TreeTool::NewFolder);
    app.on_mouse_move(new_folder.x + 4.0, new_folder.y + 4.0);
    app.on_mouse_down(MouseButton::Left);
    app.edit_field(|f| f.insert("docs"));
    app.submit_prompt();
    assert!(dir.join("deep/docs").is_dir());
    assert_eq!(app.focus, Focus::Tree);

    // 点击「刷新」后文件树仍然存在，没有报错。
    let refresh = button(&app, TreeTool::Refresh);
    app.on_mouse_move(refresh.x + 4.0, refresh.y + 4.0);
    app.on_mouse_down(MouseButton::Left);
    assert!(app.editor.workspace.is_some());

    // 全部折叠：只剩根目录下的行；选中的文件被收起时，改为选中包含它的最外层目录。
    let collapse = button(&app, TreeTool::CollapseAll);
    app.on_mouse_move(collapse.x + 4.0, collapse.y + 4.0);
    app.on_mouse_down(MouseButton::Left);
    let ws = app.editor.workspace.as_ref().unwrap();
    assert!(ws.rows().iter().all(|e| e.depth == 0));

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn open_in_terminal_goes_to_the_folder_of_what_is_selected() {
    let dir = search_folder("terminal");
    let mut app = app_with(&dir, false);
    let root = app.editor.root().unwrap().to_path_buf();

    // 没有打开的文件：使用打开的目录。
    app.run_action(crate::keymap::Action::OpenInTerminal);
    assert_eq!(app.opened_terminal.as_deref(), Some(root.as_path()));

    // 已有打开的文件：使用该文件所在的目录。
    app.open_path(&root.join("src/main.rs"));
    app.run_action(crate::keymap::Action::OpenInTerminal);
    assert_eq!(
        app.opened_terminal.as_deref(),
        Some(root.join("src").as_path())
    );

    // 在文件树中右键一个目录：使用该目录本身。
    app.run_tree_command(MenuCommand::OpenInTerminal, Some(root.join("src")));
    assert_eq!(
        app.opened_terminal.as_deref(),
        Some(root.join("src").as_path())
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// 打开含 `src/main/java/{a,b}` 的目录，展开 `src`，并绘制一帧。
fn compact_app(name: &str) -> (App, PathBuf, usize) {
    let dir = sample_folder(name);
    let root = dir.join("project");
    std::fs::create_dir_all(root.join("src/main/java/a")).unwrap();
    std::fs::create_dir_all(root.join("src/main/java/b")).unwrap();
    let mut app = app_with(&root, true);
    let root = app.editor.root().unwrap().to_path_buf();
    let row = row_of(&app, "src");
    let ws = app.editor.workspace.as_mut().unwrap();
    ws.toggle(row);
    ws.select(None);
    paint(&mut app);
    (app, root, row)
}

#[test]
fn double_clicking_empty_writing_sidebar_creates_file_in_root() {
    let dir = sample_folder("empty-writing-sidebar-dblclick");
    let empty = dir.join("empty");
    std::fs::create_dir(&empty).unwrap();
    let mut app = app_with(&empty, false);
    app.panels.sidebar.legacy_chrome = false;
    assert!(app.notebook_sidebar());
    assert!(app.editor.workspace.as_ref().unwrap().rows().is_empty());
    let root = app.editor.root().unwrap().to_path_buf();
    paint(&mut app);

    let x = app.layout.tree.x + app.layout.tree.w * 0.5;
    let y = app.layout.tree.y + app.layout.tree.h * 0.5;
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert!(app.panels.name_input.is_none());

    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    let input = app
        .panels
        .name_input
        .as_ref()
        .expect("double-click should open new-file input in empty writing sidebar");
    assert_eq!(input.kind, EntryKind::File);
    assert_eq!(input.dir, root);
    assert_eq!(app.focus, Focus::Prompt);
    let name = input.field.text().to_owned();
    assert!(name.ends_with(".md"), "unexpected default name: {name}");

    app.submit_name_input();
    assert!(app.panels.name_input.is_none());
    let created = root.join(&name);
    assert!(created.is_file(), "expected created file at {created:?}");
    assert_eq!(
        app.editor.active().and_then(|d| d.path.as_deref()),
        Some(created.as_path())
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn polish_active_file_has_a_distinct_tree_focus_ring() {
    let dir = sample_folder("active-focus");
    let path = dir.join("note.md");
    std::fs::write(&path, "# Note").unwrap();
    let mut app = app_with(&path, false);
    app.panels.sidebar.legacy_chrome = false;
    app.config.ui_animations = Some(false);
    paint(&mut app);
    let row = row_of(&app, "note.md");
    app.editor.workspace.as_mut().unwrap().select(Some(row));
    let sample = |app: &mut App, focus| {
        app.focus = focus;
        app.pointer.modality = crate::ui::InputModality::Keyboard;
        paint(app);
        let (_, y) = tree_row_center(app, row);
        let renderer = app.frame.renderer.as_ref().unwrap();
        let scale = renderer.scale_factor();
        let image = renderer.image().unwrap();
        let x = ((app.layout.tree.right() - 28.) * scale) as usize;
        ((y - app.tree_row_height() / 2.).max(0.) as usize
            ..(y + app.tree_row_height() / 2.) as usize + 1)
            .map(|i| image.pixels[(i as f32 * scale) as usize * image.width as usize + x])
            .collect::<Vec<_>>()
    };
    assert_ne!(
        sample(&mut app, Focus::Tree),
        sample(&mut app, Focus::Editor)
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn expanded_folders_survive_reopening_without_tabs() {
    let dir = sample_folder("tree-session");
    for name in ["first", "second", "closed", "removed"] {
        std::fs::create_dir(dir.join(name)).unwrap();
        std::fs::write(dir.join(name).join("note.md"), "# Note").unwrap();
    }
    let mut app = blank_app(false);
    app.open_folder_now(&dir);
    for name in ["first", "second", "closed", "closed", "removed"] {
        let index = row_of(&app, name);
        app.editor.workspace.as_mut().unwrap().toggle(index);
    }
    app.remember_session();
    let state = plinth_config::State::parse(&app.state.to_json());
    drop(app);
    std::fs::remove_dir_all(dir.join("removed")).unwrap();

    let mut next = blank_app(false);
    next.state = state;
    next.open_folder_now(&dir);
    let tree = next.editor.workspace.as_ref().unwrap();
    assert!(tree.rows()[row_of(&next, "first")].expanded);
    assert!(tree.rows()[row_of(&next, "second")].expanded);
    assert!(!tree.rows()[row_of(&next, "closed")].expanded);
    assert_eq!(tree.expanded_folders().len(), 2);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn remembered_collapsed_parent_stays_closed_until_locate() {
    let (mut app, root) = note_app("restore-collapsed-parent");
    app.open_path(&root.join("Recipes/茶.md"));
    let row = row_of(&app, "Recipes");
    app.set_dir_expanded(row, Some(false));
    app.remember_session();
    let mut next = blank_app(false);
    next.panels.sidebar.legacy_chrome = false;
    next.state = plinth_config::State::parse(&app.state.to_json());
    next.open_folder_now(&root);
    let expanded =
        |app: &App| app.editor.workspace.as_ref().unwrap().rows()[row_of(app, "Recipes")].expanded;
    assert!(!expanded(&next));
    next.locate_active_note_in_tree();
    assert!(expanded(&next));
    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
}
