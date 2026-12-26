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
        app.panels.drop_plan.as_ref().map(|plan| plan.primary),
        Some(crate::app::workspace::drop_plan::DropAction::Split {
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
        app.panels.drop_plan.as_ref().map(|plan| plan.primary),
        Some(crate::app::workspace::drop_plan::DropAction::Split {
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

#[test]
fn dragging_tree_file_across_editor_suppresses_ambient_hover_and_hands_off_on_right_edge() {
    let (base, root, mut app) = writing_drag_app("drag-right-edge-hover");
    app.open_path(&root.join("active.md"));
    app.panels.tree.dragged_out.clear();
    paint(&mut app);

    let second_idx = row_of(&app, "second.md");
    let (sx, sy) = tree_row_center(&app, second_idx);
    app.on_mouse_move(sx, sy);
    app.on_mouse_down(MouseButton::Left);

    // Move across the editor and over the right-side outline rail.
    let editor = app.layout.editor;
    let mid_x = editor.x + editor.w * 0.5;
    let mid_y = editor.y + editor.h * 0.5;
    app.on_mouse_move(mid_x, mid_y);
    assert!(app.dragging());
    assert!(!app.panels.outline.popover_open);
    assert!(app.preview.markdown.blocks.hover_unit.is_none());

    let rail = app.layout.outline_rail;
    if rail.w > 0.0 && rail.h > 0.0 {
        app.on_mouse_move(rail.x + rail.w * 0.5, rail.y + rail.h * 0.5);
        assert!(app.dragging());
        assert!(!app.panels.outline.popover_open);
    }

    // Move past the right edge of the window: should hand off to OS drag-out.
    app.on_mouse_move(app.layout.window.right() + 10.0, mid_y);
    assert!(app.panels.tree.drag.is_none());
    assert_eq!(app.panels.tree.dragged_out, vec![root.join("second.md")]);

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn dropping_multiple_external_files_into_folder_copies_all_of_them() {
    let (base, root, mut app) = writing_drag_app("drag-multi-copy-folder");
    let ext_files = ["one.md", "two.md", "three.md"].map(|name| {
        let path = base.join(name);
        std::fs::write(&path, format!("# {name}\n")).unwrap();
        path
    });
    paint(&mut app);

    let folder_idx = row_of(&app, "folder");
    let (fx, fy) = tree_row_center(&app, folder_idx);
    for path in &ext_files {
        app.drop_file_at(path, fx, fy);
    }
    for name in ["one.md", "two.md", "three.md"] {
        assert!(
            root.join("folder").join(name).is_file(),
            "missing copied file {name}"
        );
    }
    assert!(app.notice.text.is_none());

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn escape_and_drop_drags_cancel_tab_and_terminal_drags() {
    let (base, root, mut app) = writing_drag_app("drag-cancel-tab-term");
    app.open_external_file(&root.join("second.md"), true);
    paint(&mut app);

    let tab_hit = app.hits.tabs.first().expect("expected tab hit").tab;
    let (tx, ty) = (tab_hit.x + tab_hit.w * 0.5, tab_hit.y + tab_hit.h * 0.5);
    app.on_mouse_move(tx, ty);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(tx + 20.0, ty);
    assert!(app.tab_dragging());
    assert!(app.dragging());

    assert!(app.cancel_active_drag());
    assert!(!app.tab_dragging());
    assert!(!app.dragging());

    // Verify drop_drags cancels an active terminal strip drag.
    app.terminal.strip.press_drag_for_test();
    assert!(app.terminal.strip.dragging());
    app.drop_drags();
    assert!(!app.terminal.strip.dragging());

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn dropping_on_header_opens_new_tab_and_center_does_not_split() {
    let (base, root, mut app) = writing_drag_app("drag-header-and-center");
    let ext = base.join("extra.md");
    std::fs::write(&ext, "# Extra\n").unwrap();
    app.set_preview_mode(plinth_editor::PreviewMode::Source);
    paint(&mut app);

    // 1. Header drop always opens a new tab instead of replacing active.md.
    let header_y = app.layout.top_bar.y + app.layout.top_bar.h * 0.5;
    let header_x = app.layout.top_bar.x + app.layout.top_bar.w * 0.5;
    app.on_mouse_move(header_x, header_y);
    app.hover_file(&ext);
    let plan = app.panels.drop_plan.as_ref().expect("expected drop plan");
    assert_eq!(
        plan.primary,
        crate::app::workspace::drop_plan::DropAction::OpenNewTab
    );
    assert_eq!(plan.split_preview, None);
    app.drop_file_at(&ext, header_x, header_y);
    assert_eq!(app.editor.tab_count(), 2);
    assert!(
        app.editor
            .tabs()
            .iter()
            .any(|d| d.path.as_deref() == Some(root.join("active.md").as_path()))
    );
    assert!(!app.editor.panes.is_split());

    // 2. Dropping inside the editor body (even 20% from the edge) does NOT split and shows chooser pills.
    let editor = app.layout.editor;
    let inner_x = editor.x + editor.w * 0.2;
    let inner_y = editor.y + editor.h * 0.5;
    app.on_mouse_move(inner_x, inner_y);
    app.hover_file(&root.join("second.md"));
    let plan = app
        .panels
        .drop_plan
        .as_ref()
        .expect("expected body drop plan");
    assert_eq!(plan.split_preview, None);
    assert!(
        plan.choices
            .contains(&crate::app::workspace::drop_plan::DropAction::OpenNewTab)
    );
    assert!(
        plan.choices
            .contains(&crate::app::workspace::drop_plan::DropAction::Open)
    );
    app.panels.drop_dock_since = Some(web_time::Instant::now() - web_time::Duration::from_secs(1));
    paint(&mut app);
    let open_pill = app
        .hits
        .drop_options
        .rect_of(&crate::app::workspace::drop_plan::DropOverlayHit::Option(
            crate::app::workspace::drop_plan::DropAction::Open,
        ))
        .expect("expected Open pill rect");
    let (px, py) = (
        open_pill.x + open_pill.w * 0.5,
        open_pill.y + open_pill.h * 0.5,
    );
    app.on_mouse_move(px, py);
    app.update_file_hover();
    assert_eq!(
        app.panels.drop_plan.as_ref().map(|p| p.primary),
        Some(crate::app::workspace::drop_plan::DropAction::Open)
    );
    app.drop_file_at(&root.join("second.md"), px, py);
    assert!(!app.editor.panes.is_split());
    assert_eq!(
        app.editor.active().and_then(|d| d.path.as_deref()),
        Some(root.join("second.md").as_path())
    );

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn flush_pending_drops_batches_multiple_files_into_folder() {
    let (base, root, mut app) = writing_drag_app("drag-flush-batch");
    let files: Vec<PathBuf> = ["a.md", "b.md", "c.md"]
        .into_iter()
        .map(|name| {
            let p = base.join(name);
            std::fs::write(&p, format!("# {name}\n")).unwrap();
            p
        })
        .collect();
    paint(&mut app);

    let folder_idx = row_of(&app, "folder");
    let (fx, fy) = tree_row_center(&app, folder_idx);
    app.panels.pending_drop_point = Some((fx, fy));
    app.panels.pending_drops = files;
    app.flush_pending_drops();

    for name in ["a.md", "b.md", "c.md"] {
        assert!(root.join("folder").join(name).is_file(), "missing {name}");
    }
    assert!(app.panels.pending_drops.is_empty());
    assert!(app.panels.pending_drop_point.is_none());

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn option_dock_clears_bottom_split_zone_and_retains_choices_across_pill_gaps() {
    use crate::app::workspace::drop_plan::{DropAction, DropOverlayHit};

    let (base, root, mut app) = writing_drag_app("drag-dock-gap-retention");
    app.set_preview_mode(plinth_editor::PreviewMode::Source);
    paint(&mut app);

    let editor = app.layout.editor;
    let center = (editor.x + editor.w * 0.5, editor.y + editor.h * 0.5);
    app.on_mouse_move(center.0, center.1);
    app.hover_file(&root.join("second.md"));
    paint(&mut app);
    assert_eq!(app.drop_dock_progress(), 0.0);
    assert!(
        app.hits
            .drop_options
            .rect_of(&DropOverlayHit::Dock)
            .is_none()
    );

    app.panels.drop_dock_since = Some(web_time::Instant::now() - web_time::Duration::from_secs(1));
    paint(&mut app);
    assert_eq!(app.drop_dock_progress(), 1.0);

    let dock = app
        .hits
        .drop_options
        .rect_of(&DropOverlayHit::Dock)
        .expect("expected floating drop dock");
    assert!(
        dock.bottom() <= editor.bottom() - 48.0,
        "dock bottom {} overlapped 48px bottom split zone (editor bottom {})",
        dock.bottom(),
        editor.bottom()
    );

    let new_tab = app
        .hits
        .drop_options
        .rect_of(&DropOverlayHit::Option(DropAction::OpenNewTab))
        .expect("expected OpenNewTab pill");
    let open = app
        .hits
        .drop_options
        .rect_of(&DropOverlayHit::Option(DropAction::Open))
        .expect("expected Open pill");
    let (ox, oy) = (open.x + open.w * 0.5, open.y + open.h * 0.5);
    app.on_mouse_move(ox, oy);
    app.update_file_hover();
    assert_eq!(
        app.panels.drop_plan.as_ref().map(|p| p.primary),
        Some(DropAction::Open)
    );

    let gap_x = (new_tab.right() + open.x) * 0.5;
    let gap_y = open.y + open.h * 0.75;
    assert!(dock.contains(gap_x, gap_y));
    assert!(!new_tab.contains(gap_x, gap_y));
    assert!(!open.contains(gap_x, gap_y));
    app.on_mouse_move(gap_x, gap_y);
    app.update_file_hover();
    let plan = app
        .panels
        .drop_plan
        .as_ref()
        .expect("expected retained plan");
    assert!(!plan.choices.is_empty());
    assert_eq!(plan.primary, DropAction::Open);

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn sidebar_drag_of_active_doc_and_mixed_folder_selection_executes_editor_plan() {
    use crate::app::workspace::drop_plan::{DropAction, DropOverlayHit};

    let (base, root, mut app) = writing_drag_app("drag-active-and-mixed");
    app.set_preview_mode(plinth_editor::PreviewMode::Source);
    paint(&mut app);

    app.config.markdown_drop_file_action = Some(plinth_config::DropFileAction::InsertLink);
    // 1. Dragging the currently active file onto its own Markdown body inserts a link on release.
    let active_idx = row_of(&app, "active.md");
    let (ax, ay) = tree_row_center(&app, active_idx);
    let editor = app.layout.editor;
    let body = (editor.x + editor.w * 0.5, editor.y + editor.h * 0.5);
    app.on_mouse_move(ax, ay);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(body.0, body.1);
    assert_eq!(
        app.panels.drop_plan.as_ref().map(|p| p.primary),
        Some(DropAction::InsertLink)
    );
    app.on_mouse_up(MouseButton::Left);
    let text = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string();
    assert!(
        text.contains("active.md"),
        "expected inserted link to active.md, got: {text:?}"
    );

    // 2. Multi-selecting a file and a folder resolves using the file entries (not HandleFolder).
    let second = root.join("second.md");
    let folder = root.join("folder");
    if let Some(ws) = &mut app.editor.workspace {
        ws.select_paths(&[second.clone(), folder]);
    }
    paint(&mut app);
    let second_idx = row_of(&app, "second.md");
    let (sx, sy) = tree_row_center(&app, second_idx);
    app.on_mouse_move(sx, sy);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(body.0, body.1);
    let plan = app.panels.drop_plan.as_ref().expect("expected mixed plan");
    assert_eq!(
        plan.choices,
        vec![
            DropAction::InsertLink,
            DropAction::OpenNewTab,
            DropAction::Open
        ]
    );
    app.panels.drop_dock_since = Some(web_time::Instant::now() - web_time::Duration::from_secs(1));
    paint(&mut app);
    let new_tab = app
        .hits
        .drop_options
        .rect_of(&DropOverlayHit::Option(DropAction::OpenNewTab))
        .expect("expected OpenNewTab pill");
    app.on_mouse_move(new_tab.x + new_tab.w * 0.5, new_tab.y + new_tab.h * 0.5);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(app.editor.tab_count(), 2);
    assert!(
        app.editor
            .tabs()
            .iter()
            .any(|d| d.path.as_deref() == Some(second.as_path()))
    );

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn os_drag_preserves_window_origin_on_update_and_forbids_noop_sidebar_drag_back() {
    use crate::app::workspace::drag_bridge::{DragPayload, OsDragEvent};
    use crate::app::workspace::drop_plan::DropAction;

    let (base, root, mut app) = writing_drag_app("drag-os-origin-forbidden");
    paint(&mut app);

    let folder_idx = row_of(&app, "folder");
    let (fx, fy) = tree_row_center(&app, folder_idx);
    let second = root.join("second.md");
    app.handle_os_drag(OsDragEvent::Entered {
        pos: (fx, fy),
        payload: DragPayload::Files(vec![second.clone()]),
        from_own_window: false,
    });
    assert_eq!(
        app.panels.drop_plan.as_ref().map(|p| p.primary),
        Some(DropAction::CopyToDir)
    );
    app.handle_os_drag(OsDragEvent::Updated {
        pos: (fx, fy),
        from_own_window: false,
    });
    assert_eq!(
        app.panels.drop_plan.as_ref().map(|p| p.primary),
        Some(DropAction::CopyToDir)
    );

    let second_idx = row_of(&app, "second.md");
    let (sx, sy) = tree_row_center(&app, second_idx);
    app.handle_os_drag(OsDragEvent::Entered {
        pos: (sx, sy),
        payload: DragPayload::Files(vec![second.clone()]),
        from_own_window: true,
    });
    assert_eq!(
        app.panels.drop_plan.as_ref().map(|p| p.primary),
        Some(DropAction::Forbidden)
    );
    assert_eq!(app.file_hover(), None);
    let tabs_before = app.editor.tab_count();
    app.handle_os_drag(OsDragEvent::Dropped {
        pos: (sx, sy),
        payload: DragPayload::Files(vec![second]),
        from_own_window: true,
    });
    assert_eq!(app.editor.tab_count(), tabs_before);

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn project_drop_choice_waits_for_confirmation_and_rechecks_the_selection() {
    use crate::app::workspace::drop_plan::DropAction;

    let (base, root, mut app) = writing_drag_app("drag-ask");
    app.set_preview_mode(plinth_editor::PreviewMode::Source);
    paint(&mut app);
    let editor = app.layout.editor;
    let body = (editor.x + editor.w * 0.5, editor.y + editor.h * 0.5);
    let second = root.join("second.md");
    app.config.markdown_drop_file_action = None;
    let body_plan = |app: &App| {
        app.resolve_drop_plan_at(
            crate::app::workspace::drop_plan::DropOrigin::External,
            std::slice::from_ref(&second),
            body.0,
            body.1,
        )
    };
    assert_eq!(body_plan(&app).primary, DropAction::Open);
    app.panels.project_markdown.drop_file_action = Some(plinth_config::DropFileAction::Ask);
    let original = app.editor.active().unwrap().revision;
    app.drop_file_at(&second, body.0, body.1);
    assert!(app.overlays.alert.is_some());
    assert_eq!(app.editor.active().unwrap().revision, original);
    app.alert_key(
        &winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape),
        false,
    );
    assert!(app.overlays.alert.is_none());
    assert_eq!(app.editor.active().unwrap().revision, original);
    // A delayed answer must not act on different text.
    app.drop_file_at(&second, body.0, body.1);
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(1);
    let tab_count = app.editor.tab_count();
    app.alert_key(
        &winit::keyboard::Key::Named(winit::keyboard::NamedKey::Enter),
        false,
    );
    assert_eq!(app.editor.tab_count(), tab_count);
    assert_ne!(
        app.editor.active().unwrap().path.as_deref(),
        Some(second.as_path())
    );
    // A single decision applies to the whole batch.
    app.drop_paths_at(
        &[second.clone(), root.join("folder/sub.md")],
        body.0,
        body.1,
    );
    paint(&mut app);
    let insert = app
        .overlays
        .alert
        .as_ref()
        .unwrap()
        .hits
        .rect_of(&crate::app::AlertPart::Button(1))
        .unwrap();
    app.on_mouse_move(insert.x + insert.w / 2., insert.y + insert.h / 2.);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert!(app.overlays.alert.is_none());
    let text = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string();
    assert!(
        text.contains("second.md") && text.contains("sub.md"),
        "{text}"
    );

    app.drop_file_at(&second, body.0, body.1);
    app.alert_key(
        &winit::keyboard::Key::Named(winit::keyboard::NamedKey::Enter),
        false,
    );
    assert_eq!(
        app.editor.active().unwrap().path.as_deref(),
        Some(second.as_path())
    );
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn explicit_open_preference_readonly_doc_and_modal_overlay_govern_body_drops() {
    use crate::app::workspace::drop_plan::DropAction;

    let (base, root, mut app) = writing_drag_app("drag-pref-readonly-overlay");
    app.set_preview_mode(plinth_editor::PreviewMode::Source);
    paint(&mut app);

    let editor = app.layout.editor;
    let body = (editor.x + editor.w * 0.5, editor.y + editor.h * 0.5);
    let second = root.join("second.md");
    let ext = base.join("outside.md");
    std::fs::write(&ext, "# Outside\n").unwrap();

    // 1. Explicit Open preference selects Open by default while still offering InsertLink.
    app.config.markdown_drop_file_action = Some(plinth_config::DropFileAction::Open);
    app.on_mouse_move(body.0, body.1);
    app.hover_file(&second);
    let plan = app.panels.drop_plan.as_ref().expect("expected pref plan");
    assert_eq!(plan.primary, DropAction::Open);
    assert!(plan.choices.contains(&DropAction::InsertLink));

    // 2. Read-only document disables InsertLink and defaults to OpenNewTab.
    app.config.markdown_drop_file_action = None;
    app.editor.active_mut().unwrap().readonly = true;
    app.update_file_hover();
    let plan = app
        .panels
        .drop_plan
        .as_ref()
        .expect("expected readonly plan");
    assert_eq!(plan.primary, DropAction::OpenNewTab);
    assert!(!plan.choices.contains(&DropAction::InsertLink));
    app.editor.active_mut().unwrap().readonly = false;

    // 3. In-window modal overlay blocks external drops from falling through to the editor.
    app.open_settings();
    paint(&mut app);
    let tabs_before = app.editor.tab_count();
    let text_before = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string();
    app.on_mouse_move(body.0, body.1);
    app.hover_file(&ext);
    assert_eq!(
        app.panels.drop_plan.as_ref().map(|p| p.primary),
        Some(DropAction::Forbidden)
    );
    app.drop_file_at(&ext, body.0, body.1);
    assert_eq!(app.editor.tab_count(), tabs_before);
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string(),
        text_before
    );

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn double_clicking_empty_writing_tree_starts_new_file_instead_of_new_tab() {
    let base =
        std::env::temp_dir().join(format!("plinth-empty-writing-tree-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let root = base.join("ws");
    std::fs::create_dir_all(&root).unwrap();
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_path(&root);
    app.set_sidebar(true);
    app.panels.sidebar.view = SidebarView::Files;
    app.relayout();
    paint(&mut app);
    assert!(app.notebook_sidebar());

    let (tx, ty) = (app.layout.tree.x + 60.0, app.layout.tree.y + 80.0);
    app.on_mouse_move(tx, ty);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert!(app.panels.name_input.is_none());

    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert!(
        app.panels.name_input.is_some(),
        "double-clicking empty writing tree should start inline new file creation"
    );

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn os_drag_url_image_and_text_payloads_insert_into_markdown() {
    use crate::app::workspace::drag_bridge::{DragPayload, OsDragEvent};

    let base = std::env::temp_dir().join(format!("plinth-rich-drop-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let root = base.join("ws");
    std::fs::create_dir_all(&root).unwrap();
    let note = root.join("note.md");
    std::fs::write(&note, "hello ").unwrap();

    let mut app = app_with(&note, false);
    app.relayout();
    paint(&mut app);
    let body = (
        app.layout.editor.x + app.layout.editor.w * 0.5,
        app.layout.editor.y + app.layout.editor.h * 0.5,
    );
    app.run(Command::Insert(String::new()));
    let end = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .len_chars();
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(end);

    app.handle_os_drag(OsDragEvent::Dropped {
        pos: body,
        payload: DragPayload::Url {
            url: "https://plinth.app".into(),
            title: Some("Plinth".into()),
        },
        from_own_window: false,
    });
    let text = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string();
    assert!(text.contains("[Plinth](https://plinth.app)"), "got: {text}");

    app.handle_os_drag(OsDragEvent::Dropped {
        pos: body,
        payload: DragPayload::Text(" snippet".into()),
        from_own_window: false,
    });
    let text = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string();
    assert!(text.contains("snippet"), "got: {text}");

    app.handle_os_drag(OsDragEvent::Dropped {
        pos: body,
        payload: DragPayload::ImagePng {
            bytes: b"png-bytes".to_vec(),
            name: None,
        },
        from_own_window: false,
    });
    let text = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string();
    assert!(text.contains("!["), "expected embedded image, got: {text}");

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn exclusive_drag_arbiter_and_remote_tab_drop_preview() {
    use crate::app::input::mouse::drag_session::ActiveDragKind;
    use crate::app::workspace::drag_bridge::{DragPayload, OsDragEvent};

    let base = std::env::temp_dir().join(format!("plinth-drag-arbiter-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let root = base.join("ws");
    std::fs::create_dir_all(&root).unwrap();
    let note = root.join("note.md");
    std::fs::write(&note, "hello").unwrap();

    let mut app = app_with(&note, false);
    app.relayout();
    paint(&mut app);

    let body = (
        app.layout.editor.x + app.layout.editor.w * 0.5,
        app.layout.editor.y + app.layout.editor.h * 0.5,
    );
    app.handle_os_drag(OsDragEvent::Entered {
        pos: body,
        payload: DragPayload::Text("hi".into()),
        from_own_window: false,
    });
    assert_eq!(app.active_drag_kind(), Some(ActiveDragKind::ExternalDrop));
    assert!(app.has_active_drag());
    assert!(app.cancel_active_drag());
    assert_eq!(app.active_drag_kind(), None);

    // Remote tab drop preview sets, paints cleanly, and clears.
    let from = crate::plinth::WindowKey::for_test(99);
    app.set_remote_tab_drop_hover(from, body, 2, true);
    assert!(app.tabs.remote_tab_drop.is_some());
    paint(&mut app);
    app.clear_remote_tab_drop_hover(from);
    assert!(app.tabs.remote_tab_drop.is_none());

    let _ = std::fs::remove_dir_all(&base);
}
