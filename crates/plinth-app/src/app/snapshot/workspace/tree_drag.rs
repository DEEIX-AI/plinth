//! 文件树拖放的测试：拖动阈值、拖入目录移动/复制文件、放回原处、600ms 悬停展开、
//! 拖出窗口、从侧栏直接拖进分栏，以及从窗口外拖入分栏与目录。

use super::*;

/// 创建拖放测试用的目录并返回其路径。
///
/// 有 `src`、`lib` 两个目录，`lib` 中有子目录 `deep`（默认收起），以及若干文件。
fn drag_folder(name: &str) -> PathBuf {
    let dir = search_folder(name);
    std::fs::create_dir_all(dir.join("lib/deep")).unwrap();
    std::fs::write(dir.join("lib/deep/x.rs"), "").unwrap();
    std::fs::write(dir.join("notes.md"), "notes\n").unwrap();
    dir
}

/// 按住第 `from` 行（从 0 起），移到第 `to` 行上，不松开鼠标。
fn drag_row(app: &mut App, from: usize, to: usize) {
    let (x, y) = tree_row_center(app, from);
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    let (_, to_y) = tree_row_center(app, to);
    app.on_mouse_move(x + 10.0, to_y);
}

#[test]
fn dragging_a_file_onto_a_folder_moves_it_and_its_tab_follows() {
    let dir = drag_folder("drag-move");
    let mut app = app_with(&dir, false);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    app.open_path(&root.join("notes.md"));
    app.run(Command::Insert("edited ".into()));
    paint(&mut app);

    // 拖到 `lib` 上：`lib` 是放置目标，鼠标下的行不显示悬停高亮。
    let notes = row_of(&app, "notes.md");
    let lib = row_of(&app, "lib");
    drag_row(&mut app, notes, lib);
    // 形成拖动后松开不会打开文件，不算待打开。
    assert!(!app.tree_open_pending());
    let drag = app.tree_dragging().unwrap();
    assert_eq!(drag.target.as_deref(), Some(root.join("lib").as_path()));
    assert_eq!(app.pointer.hover, Hover::None);
    paint(&mut app);

    // 拖到文件上等于放入该文件所在的目录；拖回被拖文件原本所在的目录没有意义，因此没有放置目标。
    let main = row_of(&app, "src");
    app.editor.workspace.as_mut().unwrap().toggle(main);
    paint(&mut app);
    let config = row_of(&app, "config.rs");
    let (_, y) = tree_row_center(&app, config);
    app.on_mouse_move(60.0, y);
    let target = app.tree_dragging().unwrap().target.clone();
    assert_eq!(target.as_deref(), Some(root.join("src").as_path()));
    let cargo = row_of(&app, "Cargo.toml");
    let (_, y) = tree_row_center(&app, cargo);
    app.on_mouse_move(60.0, y);
    assert_eq!(app.tree_dragging().unwrap().target, None);

    // 放在 `lib` 上：文件移入，已打开标签的路径更新为新路径，未保存的修改仍然保留。
    let lib = row_of(&app, "lib");
    let (_, y) = tree_row_center(&app, lib);
    app.on_mouse_move(60.0, y);
    app.on_mouse_up(MouseButton::Left);
    assert!(root.join("lib/notes.md").is_file());
    assert!(!root.join("notes.md").exists());
    let doc = app.editor.active().unwrap();
    assert_eq!(
        doc.path.as_deref(),
        Some(root.join("lib/notes.md").as_path())
    );
    assert!(doc.is_dirty());
    let ws = app.editor.workspace.as_ref().unwrap();
    assert_eq!(ws.selected_entry().unwrap().path, root.join("lib/notes.md"));
    assert!(app.panels.tree.drag.is_none());

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_folder_cannot_go_into_itself_and_escape_cancels() {
    let dir = drag_folder("drag-refuse");
    let mut app = app_with(&dir, false);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    let lib = row_of(&app, "lib");
    app.editor.workspace.as_mut().unwrap().toggle(lib);
    paint(&mut app);

    // 将 `lib` 拖到 `lib` 自己的子目录 `deep` 上：不能放置，不移动任何文件。
    let deep = row_of(&app, "deep");
    drag_row(&mut app, lib, deep);
    assert_eq!(app.tree_dragging().unwrap().target, None);
    app.on_mouse_up(MouseButton::Left);
    assert!(root.join("lib/deep/x.rs").is_file());

    // 拖到 `src` 上再按 Esc：取消拖动，松开鼠标也不移动。
    let src = row_of(&app, "src");
    drag_row(&mut app, lib, src);
    assert!(app.tree_dragging().unwrap().target.is_some());
    app.cancel_tree_drag();
    assert!(app.tree_dragging().is_none());
    app.on_mouse_up(MouseButton::Left);
    assert!(root.join("lib").is_dir());

    // 不覆盖同名文件：`src` 里已有 `main.rs`，把根目录下的同名文件拖进去会提示错误。
    std::fs::write(root.join("main.rs"), "top\n").unwrap();
    app.editor.workspace.as_mut().unwrap().refresh();
    paint(&mut app);
    let top = row_of(&app, "main.rs");
    let src = row_of(&app, "src");
    drag_row(&mut app, top, src);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(
        std::fs::read_to_string(root.join("main.rs")).unwrap(),
        "top\n"
    );
    assert!(
        app.notice
            .text
            .as_deref()
            .unwrap()
            .starts_with("无法移动「main.rs」")
    );

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn option_drag_copies_hover_expands_after_600ms_and_dragging_out_hands_off() {
    let dir = drag_folder("drag-copy-expand-out");
    let mut app = app_with(&dir, false);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    paint(&mut app);

    // 停在收起的目录 `lib` 上：600ms 后自动展开。
    let notes = row_of(&app, "notes.md");
    let lib = row_of(&app, "lib");
    let lib_path = root.join("lib");
    let lib_expanded = |app: &App| {
        app.editor
            .workspace
            .as_ref()
            .unwrap()
            .rows()
            .iter()
            .any(|e| (e.path == lib_path || e.chain().iter().any(|p| p == &lib_path)) && e.expanded)
    };
    drag_row(&mut app, notes, lib);
    assert!(!lib_expanded(&app));
    let before_due = web_time::Instant::now() + web_time::Duration::from_millis(300);
    app.tree_drag_tick(before_due);
    assert!(!lib_expanded(&app));
    let after_due = web_time::Instant::now() + web_time::Duration::from_millis(650);
    app.tree_drag_tick(after_due);
    assert!(lib_expanded(&app));

    // 按住 Alt 松手：复制而非移动。
    app.pointer.modifiers = ModifiersState::ALT;
    app.on_mouse_up(MouseButton::Left);
    app.pointer.modifiers = ModifiersState::empty();
    assert!(root.join("notes.md").is_file());
    assert!(
        root.join("lib/deep/notes.md").is_file(),
        "expected copied file under expanded lib/deep"
    );

    // 拖出窗口：交给系统拖放。
    let notes = app
        .editor
        .workspace
        .as_ref()
        .unwrap()
        .rows()
        .iter()
        .position(|e| e.path == root.join("notes.md"))
        .unwrap();
    let (x, y) = tree_row_center(&app, notes);
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(-20.0, y);
    assert!(app.panels.tree.drag.is_none());
    assert_eq!(app.panels.tree.dragged_out, vec![root.join("notes.md")]);

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 创建一个真实写作工作区（`writing_workspace() == true`）供侧栏与分栏拖放测试使用。
fn writing_drag_app(name: &str) -> (PathBuf, PathBuf, App) {
    let base = search_folder(name);
    let root = base.join("vault");
    std::fs::create_dir_all(root.join("folder")).unwrap();
    std::fs::write(root.join("folder/sub.md"), "# Sub\n").unwrap();
    std::fs::write(root.join("active.md"), "# Active\n").unwrap();
    std::fs::write(root.join("second.md"), "# Second\n").unwrap();

    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_path(&root);
    app.open_path(&root.join("active.md"));
    paint(&mut app);
    assert!(app.writing_workspace());
    assert!(app.notebook_sidebar());
    let canon_root = app.editor.workspace.as_ref().unwrap().root.clone();
    (base, canon_root, app)
}

#[test]
fn dragging_sidebar_file_and_external_file_onto_pane_edges_splits_writing_workspace() {
    let (base, root, mut app) = writing_drag_app("drag-split-writing");
    let ext = base.join("outside.md");
    std::fs::write(&ext, "# Outside\n").unwrap();

    // 1. 从侧栏文件树直接拖到编辑区右边缘：高亮右半边并拆出分栏。
    let second_idx = row_of(&app, "second.md");
    let (sx, sy) = tree_row_center(&app, second_idx);
    let editor = app.layout.editor;
    let right_edge = (editor.right() - 16.0, editor.y + editor.h * 0.5);
    app.on_mouse_move(sx, sy);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(right_edge.0, right_edge.1);
    assert!(matches!(
        app.tree_dragging().and_then(|d| d.editor_drop),
        Some(crate::app::workspace::tree_drag::TreeEditorDrop::Split {
            axis: plinth_editor::panes::Axis::Row,
            before: false,
            ..
        })
    ));
    paint(&mut app);
    app.on_mouse_up(MouseButton::Left);
    assert!(app.editor.panes.is_split());
    assert_eq!(
        app.editor.active().and_then(|d| d.path.as_deref()),
        Some(root.join("second.md").as_path())
    );

    // 2. 合并后，从系统外部拖入普通文件到下边缘：同样可以直接拆出分栏。
    app.unsplit_editor();
    paint(&mut app);
    let editor = app.layout.editor;
    let bottom_edge = (editor.x + editor.w * 0.5, editor.bottom() - 16.0);
    app.on_mouse_move(bottom_edge.0, bottom_edge.1);
    app.hover_file(&ext);
    assert!(matches!(
        app.file_hover(),
        Some(crate::app::DropZone::Open(Some(drop)))
            if drop.edge == Some((plinth_editor::panes::Axis::Column, false))
    ));
    paint(&mut app);
    app.drop_file_at(&ext, bottom_edge.0, bottom_edge.1);
    assert!(app.editor.panes.is_split());
    let canon_ext = plinth_config::files::canonicalize(&ext).unwrap();
    assert_eq!(
        app.editor.active().and_then(|d| d.path.as_deref()),
        Some(canon_ext.as_path())
    );

    // 3. 平铺列表中的笔记也能直接拖到编辑区左边缘拆出分栏。
    app.unsplit_editor();
    app.panels.sidebar.file_mode = crate::app::workspace::SidebarFileMode::FlatList;
    app.sync_flat_notes();
    app.relayout();
    paint(&mut app);
    let flat_pos = app
        .panels
        .sidebar
        .flat_notes
        .items
        .iter()
        .position(|item| item.path == root.join("second.md"))
        .unwrap();
    let flat_x = app.layout.tree.x + 32.0;
    let flat_y =
        app.layout.tree.y + flat_pos as f32 * crate::app::workspace::flat_list::FLAT_ROW + 24.0;
    let left_edge = (
        app.layout.editor.x + 16.0,
        app.layout.editor.y + app.layout.editor.h * 0.5,
    );
    app.on_mouse_move(flat_x, flat_y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(left_edge.0, left_edge.1);
    assert!(matches!(
        app.tree_dragging().and_then(|d| d.editor_drop),
        Some(crate::app::workspace::tree_drag::TreeEditorDrop::Split {
            axis: plinth_editor::panes::Axis::Row,
            before: true,
            ..
        })
    ));
    app.on_mouse_up(MouseButton::Left);
    assert!(app.editor.panes.is_split());

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn external_folder_hover_highlights_tree_or_editor_card_cleanly() {
    let (base, root, mut app) = writing_drag_app("drag-external-zone");
    let outside_dir = base.join("Music");
    std::fs::create_dir_all(&outside_dir).unwrap();
    std::fs::write(outside_dir.join("track.md"), "# Track\n").unwrap();

    // 悬停在侧栏收起目录上：DropZone::Tree(target_dir)。
    let folder_idx = row_of(&app, "folder");
    let (fx, fy) = tree_row_center(&app, folder_idx);
    app.on_mouse_move(fx, fy);
    app.hover_file(&outside_dir);
    assert_eq!(
        app.file_hover(),
        Some(&crate::app::DropZone::Tree(root.join("folder")))
    );
    paint(&mut app);

    // 悬停在编辑区上：DropZone::Open(None)（整张编辑卡片高亮，不再区分 NotebookSwitch）。
    let editor = app.layout.editor;
    let center = (editor.x + editor.w * 0.5, editor.y + editor.h * 0.5);
    app.on_mouse_move(center.0, center.1);
    app.update_file_hover();
    assert_eq!(app.file_hover(), Some(&crate::app::DropZone::Open(None)));
    paint(&mut app);

    // 松手按 drop_folder 规则执行（设为 Add 时加入附加目录）。
    app.config.drop_folder = Some(plinth_config::FolderDrop::Add);
    app.drop_file_at(&outside_dir, center.0, center.1);
    let canon_out = plinth_config::files::canonicalize(&outside_dir).unwrap();
    assert_eq!(app.extra_folders(), std::slice::from_ref(&canon_out));

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn multi_file_split_drops_keep_every_dropped_tab_open() {
    let (base, root, mut app) = writing_drag_app("drag-multi-split");
    let third = root.join("third.md");
    let ext_a = base.join("ext_a.md");
    let ext_b = base.join("ext_b.md");
    std::fs::write(&third, "# Third\n").unwrap();
    std::fs::write(&ext_a, "# Ext A\n").unwrap();
    std::fs::write(&ext_b, "# Ext B\n").unwrap();
    if let Some(ws) = &mut app.editor.workspace {
        ws.refresh();
    }
    paint(&mut app);

    // 1. 侧栏多选两个文件拖向分栏边缘：两个标签都应保留在新窗格中。
    let pane = app.editor.panes.focused;
    app.open_dropped_in_split(
        &root.join("second.md"),
        pane,
        (plinth_editor::panes::Axis::Row, false),
    );
    app.open_dropped_in_split(&third, pane, (plinth_editor::panes::Axis::Row, false));
    assert!(app.editor.panes.is_split());
    let paths_in_split: Vec<_> = app
        .editor
        .tabs()
        .iter()
        .filter_map(|d| d.path.clone())
        .collect();
    assert!(paths_in_split.contains(&root.join("second.md")));
    assert!(paths_in_split.contains(&third));

    // 2. 外部连续触发两个 DroppedFile 到右侧边缘：第 2 个文件不应覆盖第 1 个。
    app.unsplit_editor();
    paint(&mut app);
    let editor = app.layout.editor;
    let right_edge = (editor.right() - 16.0, editor.y + editor.h * 0.5);
    app.hover_file(&ext_a);
    app.hover_file(&ext_b);
    app.drop_file_at(&ext_a, right_edge.0, right_edge.1);
    app.drop_file_at(&ext_b, right_edge.0, right_edge.1);
    assert!(app.editor.panes.is_split());
    let canon_a = plinth_config::files::canonicalize(&ext_a).unwrap();
    let canon_b = plinth_config::files::canonicalize(&ext_b).unwrap();
    let ext_paths: Vec<_> = app
        .editor
        .tabs()
        .iter()
        .filter_map(|d| d.path.clone())
        .collect();
    assert!(ext_paths.contains(&canon_a));
    assert!(ext_paths.contains(&canon_b));

    let _ = std::fs::remove_dir_all(&base);
}
