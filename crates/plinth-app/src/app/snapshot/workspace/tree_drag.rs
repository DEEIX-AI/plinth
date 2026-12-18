//! 文件树拖放的测试：拖动阈值、拖入目录移动文件、放回原处、悬停展开与边缘滚动，
//! 拖出窗口，以及从窗口外拖入文件。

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

    // 拖到 `lib` 上：`lib` 是放置目标，鼠标下的行不显示悬停高亮，鼠标旁跟随显示被拖动的名称。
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

    // 拖到 `src` 上再按 Esc（按键处理中调用的就是 `cancel_tree_drag`）：取消拖动，
    // 松开鼠标也不移动。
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

/// 创建一个真实写作工作区（`writing_workspace() == true`）供侧栏拖放测试使用。
fn writing_drag_app(name: &str) -> (PathBuf, PathBuf, App) {
    let base = search_folder(name);
    let root = base.join("vault");
    std::fs::create_dir_all(root.join("竞品调研/Resomark")).unwrap();
    std::fs::write(root.join("竞品调研/index.md"), "# 竞品调研\n").unwrap();
    std::fs::write(root.join("竞品调研/Resomark/note.md"), "# Resomark\n").unwrap();
    std::fs::create_dir_all(root.join("Typora")).unwrap();
    std::fs::write(root.join("Typora/old.md"), "# Old\n").unwrap();
    std::fs::write(root.join("Typora 2.0.md"), "# Typora 2.0\n").unwrap();
    std::fs::write(root.join("active.md"), "# Active\n").unwrap();
    std::fs::write(root.join("z-last.md"), "# Last\n").unwrap();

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
fn drag_card_tracks_pointer_without_lag_on_fast_reverse_and_keeps_origin_placeholder() {
    let (base, root, mut app) = writing_drag_app("drag-pointer-lock");
    let item_idx = row_of(&app, "Typora 2.0.md");
    let folder_idx = row_of(&app, "Typora");
    let (x, start_y) = tree_row_center(&app, item_idx);

    app.on_mouse_move(x, start_y);
    app.on_mouse_down(MouseButton::Left);
    let grab_y = app.panels.tree.drag.as_ref().unwrap().grab_y;

    // 向下快速拖过目录中部再快速反向拖回目录上方与原位：浮卡纵坐标始终 1:1 锁死在 my - grab_y + 1。
    let (_, folder_y) = tree_row_center(&app, folder_idx);
    for my in [
        start_y + 24.0,
        start_y + 72.0,
        folder_y,
        start_y - 12.0,
        start_y,
    ] {
        app.on_mouse_move(x + 6.0, my);
        paint(&mut app);
        let card = app.panels.tree.drag_fx.last_card_rect.unwrap();
        let expected_y = (my - grab_y).clamp(
            app.layout.window.y + 4.0,
            (app.layout.window.bottom() - app.tree_row_height() - 4.0)
                .max(app.layout.window.y + 4.0),
        ) + 1.0;
        assert!(
            (card.y - expected_y).abs() < 0.5,
            "card.y={} lagged behind expected_y={} at pointer my={}",
            card.y,
            expected_y,
            my
        );
        // 原位占位行始终保持可见（不隐藏）。
        assert!(
            !app.panels
                .tree
                .drag_fx
                .row_hidden(&root.join("Typora 2.0.md"))
        );
    }

    app.cancel_tree_drag();
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn dragging_back_to_origin_cancels_even_with_alt_and_restores_temp_expanded_dirs() {
    let (base, root, mut app) = writing_drag_app("drag-origin-cancel");
    let item_idx = row_of(&app, "Typora 2.0.md");
    let folder_idx = row_of(&app, "竞品调研");
    assert!(!app.editor.workspace.as_ref().unwrap().rows()[folder_idx].expanded);

    let (x, origin_y) = tree_row_center(&app, item_idx);
    let (_, folder_y) = tree_row_center(&app, folder_idx);
    app.on_mouse_move(x, origin_y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(x + 8.0, folder_y);
    assert_eq!(
        app.tree_dragging().unwrap().target.as_deref(),
        Some(root.join("竞品调研").as_path())
    );

    // 悬停超过 450ms 自动展开「竞品调研」。
    let later = web_time::Instant::now() + web_time::Duration::from_millis(500);
    app.tree_drag_tick(later);
    paint(&mut app);
    let expanded_idx = row_of(&app, "竞品调研");
    assert!(app.editor.workspace.as_ref().unwrap().rows()[expanded_idx].expanded);

    // 拖回原位占位行，即使按住 Alt（复制修饰键）也必须判为原位取消。
    let new_item_idx = row_of(&app, "Typora 2.0.md");
    let (_, new_origin_y) = tree_row_center(&app, new_item_idx);
    app.pointer.modifiers = ModifiersState::ALT;
    app.on_mouse_move(x, new_origin_y);
    let drag = app.tree_dragging().unwrap();
    assert!(drag.on_origin);
    assert_eq!(drag.target, None);
    assert_eq!(drag.reorder, None);

    // 松手后不复制也不移动，且临时展开的「竞品调研」自动收起。
    app.on_mouse_up(MouseButton::Left);
    app.pointer.modifiers = ModifiersState::empty();
    assert!(root.join("Typora 2.0.md").is_file());
    assert!(!root.join("竞品调研/Typora 2.0.md").exists());
    let restored_idx = row_of(&app, "竞品调研");
    assert!(!app.editor.workspace.as_ref().unwrap().rows()[restored_idx].expanded);

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn internal_drag_modifier_toggles_copy_and_blocks_protected_or_descendant_dirs() {
    let (base, root, mut app) = writing_drag_app("drag-internal-rules");
    std::fs::create_dir_all(root.join(".plinth")).unwrap();
    std::fs::write(root.join(".plinth/config.json"), "{}\n").unwrap();
    app.config.files_show_hidden = Some(true);
    app.config.files_visibility = Some(plinth_config::FileTreeVisibility::All);
    app.refresh_sidebar_entries();
    app.editor.workspace.as_mut().unwrap().refresh();
    paint(&mut app);

    // 拖起 active.md 到 z-last.md 下缘：默认同目录排序（reorder = Some）。
    let active_idx = row_of(&app, "active.md");
    let other_idx = row_of(&app, "z-last.md");
    let (x, start_y) = tree_row_center(&app, active_idx);
    let other_rect = app.tree_row_geometry(other_idx).0;
    let reorder_y = other_rect.bottom() - 2.0;
    app.on_mouse_move(x, start_y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(x + 8.0, reorder_y);
    assert!(app.tree_dragging().unwrap().reorder.is_some());

    // 按住 Alt 实时切为复制：隐藏排序插入线，指向明确目录。
    app.pointer.modifiers = ModifiersState::ALT;
    app.drag_tree_item(x + 8.0, reorder_y);
    assert!(app.tree_dragging().unwrap().reorder.is_none());
    assert_eq!(
        app.tree_dragging().unwrap().target.as_deref(),
        Some(root.as_path())
    );
    app.pointer.modifiers = ModifiersState::empty();

    // 拖到受保护的 .plinth 目录上：禁放并给出原因，松手不移动。
    let plinth_idx = row_of(&app, ".plinth");
    let (_, plinth_y) = tree_row_center(&app, plinth_idx);
    app.on_mouse_move(x + 8.0, plinth_y);
    assert_eq!(
        app.tree_dragging().unwrap().forbidden,
        Some(crate::app::DropForbidden::ProtectedDir(".plinth".into()))
    );
    app.on_mouse_up(MouseButton::Left);
    assert!(root.join("active.md").is_file());
    assert!(!root.join(".plinth/active.md").exists());

    // 拖目录到自身子目录：明确标记 IntoSelfOrDescendant 禁放。
    let research_idx = row_of(&app, "竞品调研");
    app.editor.workspace.as_mut().unwrap().toggle(research_idx);
    paint(&mut app);
    let resomark_idx = row_of(&app, "Resomark");
    drag_row(&mut app, research_idx, resomark_idx);
    assert_eq!(
        app.tree_dragging().unwrap().forbidden,
        Some(crate::app::DropForbidden::IntoSelfOrDescendant)
    );
    app.on_mouse_up(MouseButton::Left);

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn external_drag_into_writing_workspace_sidebar_follows_drop_spec() {
    let (base, root, mut app) = writing_drag_app("drag-external-spec");
    let outside = base.join("outside");
    let copy_src = outside.join("ExtCopy");
    let move_src = outside.join("ExtMove");
    let other_vault = outside.join("OtherVault");
    std::fs::create_dir_all(&copy_src).unwrap();
    std::fs::write(copy_src.join("doc.md"), "# ExtCopy\n").unwrap();
    std::fs::create_dir_all(&move_src).unwrap();
    std::fs::write(move_src.join("moved.md"), "# ExtMove\n").unwrap();
    std::fs::create_dir_all(&other_vault).unwrap();
    std::fs::write(other_vault.join("hello.md"), "# Other\n").unwrap();

    // 1. 外部文件夹悬停在收起的「竞品调研」上：默认复制（绝不整栏变蓝切工作区），450ms 自动展开，取消时收起。
    let research_idx = row_of(&app, "竞品调研");
    let (rx, ry) = tree_row_center(&app, research_idx);
    app.on_mouse_move(rx, ry);
    app.hover_file(&copy_src);
    assert_eq!(
        app.file_hover(),
        Some(&crate::app::DropZone::Tree(
            root.join("竞品调研"),
            crate::app::TreeDropOp::Copy
        ))
    );
    let later = web_time::Instant::now() + web_time::Duration::from_millis(500);
    app.file_hover_tick(later);
    paint(&mut app);
    assert!(app.editor.workspace.as_ref().unwrap().rows()[row_of(&app, "竞品调研")].expanded);
    app.cancel_file_hover();
    paint(&mut app);
    assert!(!app.editor.workspace.as_ref().unwrap().rows()[row_of(&app, "竞品调研")].expanded);

    // 2. 展开「竞品调研」，将外部文件夹落到「Resomark」：默认复制进 Resomark，保持当前工作区与文稿打开。
    let research_idx = row_of(&app, "竞品调研");
    app.editor.workspace.as_mut().unwrap().toggle(research_idx);
    paint(&mut app);
    let resomark_idx = row_of(&app, "Resomark");
    let (mx, my) = tree_row_center(&app, resomark_idx);
    app.drop_file_at(&copy_src, mx, my);
    assert!(root.join("竞品调研/Resomark/ExtCopy/doc.md").is_file());
    assert!(copy_src.join("doc.md").is_file());
    assert_eq!(app.editor.root(), Some(root.as_path()));
    assert_eq!(
        app.editor.active().and_then(|d| d.path.as_deref()),
        Some(root.join("active.md").as_path())
    );

    // 3. 按住平台移动修饰键（macOS ⌘ / Win&Linux Shift）：悬停实时切为 Move，松开切回 Copy；松手执行移动。
    let move_mod = if cfg!(target_os = "macos") {
        ModifiersState::SUPER
    } else {
        ModifiersState::SHIFT
    };
    app.on_mouse_move(mx, my);
    app.pointer.modifiers = move_mod;
    app.hover_file(&move_src);
    assert_eq!(
        app.file_hover(),
        Some(&crate::app::DropZone::Tree(
            root.join("竞品调研/Resomark"),
            crate::app::TreeDropOp::Move
        ))
    );
    app.pointer.modifiers = ModifiersState::empty();
    app.update_file_hover();
    assert_eq!(
        app.file_hover(),
        Some(&crate::app::DropZone::Tree(
            root.join("竞品调研/Resomark"),
            crate::app::TreeDropOp::Copy
        ))
    );
    app.pointer.modifiers = move_mod;
    app.drop_file_at(&move_src, mx, my);
    app.pointer.modifiers = ModifiersState::empty();
    assert!(root.join("竞品调研/Resomark/ExtMove/moved.md").is_file());
    assert!(!move_src.exists());
    assert_eq!(app.editor.root(), Some(root.as_path()));

    // 4. 当前工作区项落到原父目录/空白处仅定位不复制；拖入自身子目录禁放（不切工作区）。
    let tree = app.layout.tree;
    let blank = (tree.x + 24.0, tree.bottom() - 8.0);
    app.on_mouse_move(blank.0, blank.1);
    app.hover_file(&root.join("active.md"));
    assert_eq!(
        app.file_hover(),
        Some(&crate::app::DropZone::Locate(root.join("active.md")))
    );
    app.drop_file_at(&root.join("active.md"), blank.0, blank.1);
    assert!(!root.join("active 2.md").exists());

    app.on_mouse_move(mx, my);
    app.hover_file(&root.join("竞品调研"));
    assert_eq!(
        app.file_hover(),
        Some(&crate::app::DropZone::Forbidden(
            crate::app::DropForbidden::IntoSelfOrDescendant
        ))
    );
    app.drop_file_at(&root.join("竞品调研"), mx, my);
    assert_eq!(app.editor.root(), Some(root.as_path()));

    // 5. 拖到主区：当前工作区子目录仅定位（避免嵌套工作区）；外部文件夹切换工作区。
    let editor = app.layout.editor;
    let center = (editor.x + editor.w / 2.0, editor.y + editor.h / 2.0);
    app.on_mouse_move(center.0, center.1);
    app.hover_file(&root.join("竞品调研"));
    assert_eq!(
        app.file_hover(),
        Some(&crate::app::DropZone::Locate(root.join("竞品调研")))
    );
    app.drop_file_at(&root.join("竞品调研"), center.0, center.1);
    assert_eq!(app.editor.root(), Some(root.as_path()));

    app.hover_file(&other_vault);
    assert_eq!(
        app.file_hover(),
        Some(&crate::app::DropZone::NotebookSwitch)
    );
    app.drop_file_at(&other_vault, center.0, center.1);
    let canon_other = plinth_config::files::canonicalize(&other_vault).unwrap();
    assert_eq!(app.editor.root(), Some(canon_other.as_path()));

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn move_cancel_restore_collapses_temp_expanded_and_restores_selection_and_scroll() {
    let (base, root, mut app) = writing_drag_app("move-cancel-restore");
    for i in 0..30 {
        std::fs::write(root.join(format!("item-{i:02}.md")), "# item\n").unwrap();
    }
    app.editor.workspace.as_mut().unwrap().refresh();
    paint(&mut app);

    let active_idx = row_of(&app, "active.md");
    app.editor
        .workspace
        .as_mut()
        .unwrap()
        .select(Some(active_idx));
    app.panels.tree.scroll = 12.0;
    paint(&mut app);
    assert!((app.panels.tree.scroll - 12.0).abs() < 0.01);

    let research_idx = row_of(&app, "竞品调研");
    app.set_dir_expanded(research_idx, Some(true));
    paint(&mut app);
    let resomark_idx = row_of(&app, "Resomark");
    app.set_dir_expanded(resomark_idx, Some(true));
    paint(&mut app);
    let note_idx = row_of(&app, "note.md");
    app.editor
        .workspace
        .as_mut()
        .unwrap()
        .select(Some(note_idx));
    app.panels.tree.scroll = 48.0;
    paint(&mut app);
    assert!((app.panels.tree.scroll - 48.0).abs() < 0.01);

    assert!(app.editor.workspace.as_ref().unwrap().rows()[row_of(&app, "竞品调研")].expanded);
    assert!(app.editor.workspace.as_ref().unwrap().rows()[row_of(&app, "Resomark")].expanded);

    app.cancel_move_restore(crate::app::workspace::tree_drag::MoveCancelRestore {
        temp_expanded: vec![root.join("竞品调研"), root.join("竞品调研/Resomark")],
        saved_selection: vec![root.join("active.md")],
        saved_scroll: Some(12.0),
    });
    paint(&mut app);

    let ws = app.editor.workspace.as_ref().unwrap();
    let research_row = row_of(&app, "竞品调研");
    assert!(!ws.rows()[research_row].expanded);
    assert_eq!(ws.selected, Some(row_of(&app, "active.md")));
    assert!((app.panels.tree.scroll - 12.0).abs() < 0.01);

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn queued_external_move_batches_multiple_files_into_single_move() {
    let (base, root, mut app) = writing_drag_app("batched-external-move");
    let ext_dir = base.join("ext");
    std::fs::create_dir_all(&ext_dir).unwrap();
    let ext_a = ext_dir.join("a.md");
    let ext_b = ext_dir.join("b.md");
    std::fs::write(&ext_a, "# a\n").unwrap();
    std::fs::write(&ext_b, "# b\n").unwrap();

    let target = root.join("Typora");
    let canon_a = plinth_config::files::canonicalize(&ext_a).unwrap();
    let canon_b = plinth_config::files::canonicalize(&ext_b).unwrap();

    app.queue_external_move(
        canon_a.clone(),
        target.clone(),
        crate::app::workspace::tree_drag::MoveCancelRestore::default(),
    );
    app.queue_external_move(
        canon_b.clone(),
        target.clone(),
        crate::app::workspace::tree_drag::MoveCancelRestore::default(),
    );
    let pending = app.panels.pending_external_move.as_ref().unwrap();
    assert_eq!(pending.paths, vec![canon_a, canon_b]);
    assert!(ext_a.is_file() && ext_b.is_file());

    app.flush_pending_external_move();
    assert!(app.panels.pending_external_move.is_none());
    assert!(target.join("a.md").is_file());
    assert!(target.join("b.md").is_file());
    assert!(!ext_a.exists() && !ext_b.exists());
    assert_eq!(app.editor.root(), Some(root.as_path()));

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn mixed_external_and_workspace_dir_hover_onto_self_is_forbidden() {
    let (base, root, app) = writing_drag_app("mixed-dir-self-hover");
    let ext_dir = base.join("ext");
    std::fs::create_dir_all(&ext_dir).unwrap();
    let ext_file = ext_dir.join("outside.md");
    std::fs::write(&ext_file, "# outside\n").unwrap();

    let sub_idx = row_of(&app, "Typora");
    let (sx, sy) = tree_row_center(&app, sub_idx);

    assert_eq!(
        app.path_drop_zone_for_paths(&[root.join("Typora")], sx, sy),
        crate::app::DropZone::Locate(root.join("Typora"))
    );
    assert_eq!(
        app.path_drop_zone_for_paths(&[ext_file.clone(), root.join("Typora")], sx, sy),
        crate::app::DropZone::Forbidden(crate::app::DropForbidden::IntoSelfOrDescendant)
    );
    assert_eq!(
        app.path_drop_zone_for_paths(&[root.join("active.md"), root.join("Typora")], sx, sy),
        crate::app::DropZone::Forbidden(crate::app::DropForbidden::IntoSelfOrDescendant)
    );

    let _ = std::fs::remove_dir_all(&base);
}
