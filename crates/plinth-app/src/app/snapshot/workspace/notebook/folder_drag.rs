use super::*;

#[test]
fn notebook_folder_icon_fades_into_chevron_on_hover_and_toggles_smoothly() {
    let (mut app, root) = note_app("minc-folder-hover-fade");
    let folder = root.join("Recipes");
    let mint = root.join("薄荷.md");
    app.open_path(&mint);
    paint(&mut app);

    let row = row_of(&app, "Recipes");
    let at = tree_row_center(&app, row);
    assert_eq!(app.panels.tree.fx.row_hover(&folder), 0.0);

    app.on_mouse_move(at.0, at.1);
    paint(&mut app);
    assert!(
        app.panels.tree.fx.row_hover(&folder) > 0.0,
        "hovering folder row fades the single icon toward chevron"
    );

    // Clicking the icon slot toggles expansion while keeping the open note active.
    let icon_x =
        crate::layout::tree_indent_x(app.layout.tree.x, app.tree_depth_offset(), 0.0) + 4.0;
    click(&mut app, (icon_x, at.1));
    paint(&mut app);
    assert!(app.editor.workspace.as_ref().unwrap().rows()[row].expanded);
    assert!(!app.library_shown());
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&mint));

    // Clicking away clears hot hover fade cleanly.
    app.on_mouse_move(
        app.layout.editor.x + app.layout.editor.w * 0.5,
        app.layout.editor.y + app.layout.editor.h * 0.5,
    );
    for _ in 0..4 {
        paint(&mut app);
    }

    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
}

#[test]
fn notebook_sidebar_drag_reorders_without_prompt_and_syncs_library() {
    let (mut app, root) = note_app("minc-sidebar-reorder");
    paint(&mut app);

    let recipes_row = row_of(&app, "Recipes");
    let mint_row = row_of(&app, "薄荷.md");
    let from = tree_row_center(&app, mint_row);
    let mut top = tree_row_center(&app, recipes_row);
    top.1 -= app.tree_row_height() * 0.35;

    app.on_mouse_move(from.0, from.1);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(top.0 + 4.0, top.1);
    assert!(app.tree_dragging().is_some());
    assert!(
        app.panels
            .tree
            .drag
            .as_ref()
            .is_some_and(|d| d.reorder.is_some()),
        "dragging in same dir in notebook mode should aim reorder slot"
    );

    app.on_mouse_up(MouseButton::Left);
    paint(&mut app);

    assert!(
        app.overlays.alert.is_none(),
        "same-dir reorder has no confirmation"
    );
    assert!(app.panels.sidebar.manual_sort);
    let saved = app
        .panels
        .sidebar
        .manual_orders
        .get(&root)
        .expect("manual order recorded for root");
    let pos_mint = saved.iter().position(|n| n == "薄荷.md").unwrap();
    let pos_recipes = saved.iter().position(|n| n == "Recipes").unwrap();
    assert!(
        pos_mint < pos_recipes,
        "薄荷.md should now precede Recipes: {saved:?}"
    );

    let mint_path = root.join("薄荷.md");
    let recipes_path = root.join("Recipes");
    let card_pos_mint = app
        .library
        .cards
        .iter()
        .position(|c| c.path == mint_path)
        .unwrap();
    let card_pos_recipes = app
        .library
        .cards
        .iter()
        .position(|c| c.path == recipes_path)
        .unwrap();
    assert!(card_pos_mint < card_pos_recipes);

    // Pressing Escape during a sidebar drag cancels without modifying order.
    let before_order = saved.clone();
    let config_row = row_of(&app, "config.txt");
    let c_from = tree_row_center(&app, config_row);
    app.on_mouse_move(c_from.0, c_from.1);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(c_from.0 + 12.0, c_from.1 - 32.0);
    assert!(app.tree_dragging().is_some());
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
    assert!(app.tree_dragging().is_none());
    assert_eq!(
        app.panels.sidebar.manual_orders.get(&root),
        Some(&before_order)
    );

    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
}

#[test]
fn notebook_sidebar_drag_keeps_rows_stationary_and_suppresses_noop_self_slot() {
    let (mut app, root) = note_app("minc-drag-stationary");
    paint(&mut app);

    let recipes_row = row_of(&app, "Recipes");
    let mint_row = row_of(&app, "薄荷.md");
    let from = tree_row_center(&app, mint_row);
    let mut top = tree_row_center(&app, recipes_row);
    top.1 -= app.tree_row_height() * 0.35;

    app.on_mouse_move(from.0, from.1);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(top.0 + 4.0, top.1);
    paint(&mut app);

    assert!(app.tree_dragging().is_some_and(|d| d.reorder.is_some()));
    for entry in app.editor.workspace.as_ref().unwrap().rows() {
        assert_eq!(app.panels.tree.fx.row_offset(&entry.path), 0.0);
    }

    // Hovering back onto the dragged row's own slot suppresses no-op reorder indicators.
    app.on_mouse_move(from.0 + 6.0, from.1);
    paint(&mut app);
    let drag = app.tree_dragging().unwrap();
    assert!(drag.reorder.is_none());
    assert!(drag.target.is_none());

    app.on_mouse_up(MouseButton::Left);
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn notebook_sidebar_drag_to_editor_replaces_or_splits_all_sides() {
    use plinth_editor::panes::Axis;

    let (mut app, root) = note_app("minc-drag-editor-drop");
    let mint = root.join("薄荷.md");
    let config = root.join("config.txt");
    app.open_path(&mint);
    paint(&mut app);

    let drag_to = |app: &mut App,
                   path_prefix: &str,
                   to: (f32, f32)|
     -> Option<crate::app::workspace::file_drop::PaneDrop> {
        let row = row_of(app, path_prefix);
        let from = tree_row_center(app, row);
        app.on_mouse_move(from.0, from.1);
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_move(to.0, to.1);
        paint(app);
        let drop = app
            .tree_dragging()
            .and_then(|d| d.editor_drop)
            .map(|(d, _)| d);
        app.on_mouse_up(MouseButton::Left);
        paint(app);
        drop
    };

    // 1. Center drop replaces the active note without splitting.
    let editor = app.layout.editor;
    let drop = drag_to(
        &mut app,
        "config.txt",
        (editor.x + editor.w * 0.5, editor.y + editor.h * 0.5),
    );
    assert!(matches!(drop, Some(d) if d.edge.is_none()));
    assert!(!app.editor.panes.is_split());
    assert_eq!(app.editor.documents.len(), 1);
    assert_eq!(
        app.editor.active().and_then(|d| d.path.as_deref()),
        Some(config.as_path())
    );

    // 2. Bottom edge drop creates a top/bottom vertical split (`Axis::Column`, `before = false`).
    let editor = app.layout.editor;
    let drop = drag_to(
        &mut app,
        "薄荷.md",
        (editor.x + editor.w * 0.5, editor.bottom() - 16.0),
    );
    assert!(matches!(drop, Some(d) if d.edge == Some((Axis::Column, false))));
    assert!(app.editor.panes.is_split());
    assert_eq!(app.panes.rects.len(), 2);
    assert!(app.panes.rects[0].whole.y < app.panes.rects[1].whole.y);
    assert_eq!(
        app.editor.active().and_then(|d| d.path.as_deref()),
        Some(mint.as_path())
    );
    let top_id = app.panes.rects[0].id;
    let (top_docs, _) = app.editor.pane_tabs(top_id);
    assert_eq!(top_docs.len(), 1);
    assert_eq!(
        app.editor
            .document(top_docs[0])
            .and_then(|d| d.path.as_deref()),
        Some(config.as_path())
    );

    // 3. Top edge drop splits above (`Axis::Column`, `before = true`).
    assert!(app.run_action(crate::keymap::Action::Unsplit));
    app.open_path(&mint);
    paint(&mut app);
    let editor = app.layout.editor;
    let drop = drag_to(
        &mut app,
        "config.txt",
        (editor.x + editor.w * 0.5, editor.y + 16.0),
    );
    assert!(matches!(drop, Some(d) if d.edge == Some((Axis::Column, true))));
    assert_eq!(app.panes.rects.len(), 2);
    assert_eq!(app.editor.panes.focused, app.panes.rects[0].id);
    assert_eq!(
        app.editor.active().and_then(|d| d.path.as_deref()),
        Some(config.as_path())
    );

    // 4. Right edge drop splits right (`Axis::Row`, `before = false`).
    assert!(app.run_action(crate::keymap::Action::Unsplit));
    app.open_path(&mint);
    paint(&mut app);
    let editor = app.layout.editor;
    let drop = drag_to(
        &mut app,
        "config.txt",
        (editor.right() - 16.0, editor.y + editor.h * 0.5),
    );
    assert!(matches!(drop, Some(d) if d.edge == Some((Axis::Row, false))));
    assert_eq!(app.panes.rects.len(), 2);
    assert!(app.panes.rects[0].whole.x < app.panes.rects[1].whole.x);
    assert_eq!(
        app.editor.active().and_then(|d| d.path.as_deref()),
        Some(config.as_path())
    );

    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn notebook_tree_menu_split_down_opens_target_file_in_bottom_pane() {
    let (mut app, root) = note_app("minc-tree-menu-split-down");
    let mint = root.join("薄荷.md");
    let config = root.join("config.txt");
    app.open_path(&mint);
    paint(&mut app);

    app.run_tree_command(
        crate::app::input::context_menu::MenuCommand::SplitDown,
        Some(config.clone()),
    );
    paint(&mut app);

    assert!(app.editor.panes.is_split());
    assert_eq!(app.panes.rects.len(), 2);
    assert!(app.panes.rects[0].whole.y < app.panes.rects[1].whole.y);
    assert_eq!(app.editor.panes.focused, app.panes.rects[1].id);
    assert_eq!(
        app.editor.active().and_then(|d| d.path.as_deref()),
        Some(config.as_path())
    );
    let (top_docs, _) = app.editor.pane_tabs(app.panes.rects[0].id);
    assert_eq!(top_docs.len(), 1);
    assert_eq!(
        app.editor
            .document(top_docs[0])
            .and_then(|d| d.path.as_deref()),
        Some(mint.as_path())
    );

    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn notebook_split_drag_renders_new_pane_content_and_actions_immediately() {
    let (mut app, root) = note_app("minc-split-immediate-render");
    let mint = root.join("薄荷.md");
    let lemon = root.join("柠檬.md");
    std::fs::write(&lemon, "# 柠檬\n\n第一段测试正文。\n").unwrap();
    if let Some(ws) = &mut app.editor.workspace {
        ws.refresh();
    }
    app.open_path(&mint);
    paint(&mut app);

    let editor = app.layout.editor;
    let from = tree_row_center(&app, row_of(&app, "柠檬.md"));
    app.on_mouse_move(from.0, from.1);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(editor.x + editor.w * 0.5, editor.bottom() - 16.0);
    app.on_mouse_up(MouseButton::Left);
    // Single frame paint after drop: bottom pane preview must already be built (not blank).
    paint_once(&mut app);

    assert_eq!(app.panes.rects.len(), 2);

    let top = app.panes.rects[0];
    let bottom = app.panes.rects[1];
    assert!(top.editor.w > 0.0 && bottom.editor.w > 0.0);

    let renderer = app.frame.renderer.as_ref().unwrap();
    let image = renderer.image().unwrap();
    let scale = renderer.scale_factor();
    let editor_bg = app.palette.editor_bg;
    let to_u32 = |c: Color| {
        let ch = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
        0xff00_0000 | (ch(c.r) << 16) | (ch(c.g) << 8) | ch(c.b)
    };
    let bg_px = to_u32(editor_bg);
    // Background pane's view header retains right-side doc action icons (non-bg pixels).
    let mut top_action_pixels = 0usize;
    let mut bottom_body_pixels = 0usize;
    let w = image.width as usize;
    for dy in 8..28 {
        for dx in ((top.editor.right() - 70.0) as usize)..((top.editor.right() - 12.0) as usize) {
            let py = ((top.editor.y + dy as f32) * scale) as usize;
            let px = (dx as f32 * scale) as usize;
            if image.pixels[py * w + px] != bg_px {
                top_action_pixels += 1;
            }
        }
    }
    for dy in 12..140 {
        for dx in ((bottom.editor.x + 24.0) as usize)..((bottom.editor.x + 260.0) as usize) {
            let py = ((bottom.editor.y + dy as f32) * scale) as usize;
            let px = (dx as f32 * scale) as usize;
            if image.pixels[py * w + px] != bg_px {
                bottom_body_pixels += 1;
            }
        }
    }
    assert!(top_action_pixels > 0);
    assert!(bottom_body_pixels > 0);

    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}
