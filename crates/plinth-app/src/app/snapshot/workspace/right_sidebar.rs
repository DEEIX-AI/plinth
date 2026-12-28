//! 右侧边栏的布局与交互。
use crate::keymap::Action;
use crate::theme::{
    CARD_MARGIN, DEFAULT_RIGHT_PANEL_WIDTH, MAX_RIGHT_PANEL_WIDTH, MIN_RIGHT_PANEL_WIDTH,
    RIGHT_SIDEBAR_AUTO_HIDE_WIDTH, SIDEBAR_AUTO_HIDE_WIDTH,
};

use super::*;

fn wide_notebook_app(name: &str) -> (App, PathBuf) {
    let (mut app, root) = note_app(name);
    app.frame.renderer = Some(
        plinth_render::Renderer::offscreen(1280.0, 800.0, 1.0, app.palette.editor_bg, None, None)
            .unwrap(),
    );
    app.panels.right_sidebar.motion = None;
    app.panels.sidebar.motion = None;
    app.relayout();
    paint(&mut app);
    (app, root)
}

fn settle_sidebars(app: &mut App) {
    app.panels.sidebar.motion = None;
    app.panels.right_sidebar.motion = None;
    app.relayout();
    paint(app);
}

fn click_at(app: &mut App, x: f32, y: f32) {
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
}

fn rect_center(rect: Rect) -> (f32, f32) {
    (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5)
}

#[test]
fn right_sidebar_toggles_via_action_and_top_right_button() {
    let (mut app, root) = wide_notebook_app("right-sidebar-toggle");
    assert!(!app.right_sidebar_open());
    assert!(app.right_sidebar_button_shown());
    assert!(app.layout.right_sidebar_button.w > 0.0);

    // Toggle open via Action.
    assert!(app.run_action(Action::ToggleRightSidebar));
    settle_sidebars(&mut app);
    assert!(app.right_sidebar_open());
    assert!(app.layout.right_sidebar.x < app.layout.window.right());
    assert!(app.layout.right_splitter.w > 0.0);

    // Clicking the fixed top-right toggle button closes the docked sidebar.
    let (bx, by) = rect_center(app.layout.right_sidebar_button);
    assert!(app.layout.right_sidebar_button.contains(bx, by));
    click_at(&mut app, bx, by);
    settle_sidebars(&mut app);
    assert!(!app.right_sidebar_open());

    // Clicking it again re-opens it.
    let (bx, by) = rect_center(app.layout.right_sidebar_button);
    click_at(&mut app, bx, by);
    settle_sidebars(&mut app);
    assert!(app.right_sidebar_open());

    // Clicking it closes again (no redundant header close button).
    let (bx, by) = rect_center(app.layout.right_sidebar_button);
    click_at(&mut app, bx, by);
    settle_sidebars(&mut app);
    assert!(!app.right_sidebar_open());

    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn right_sidebar_keeps_the_document_untouched_and_restores_per_workspace() {
    let (mut app, root) = wide_notebook_app("right-sidebar-session");
    app.open_path(&root.join("薄荷.md"));
    let document = |app: &App| {
        let doc = app.editor.active().unwrap();
        (doc.id, doc.revision, doc.selection)
    };
    let before = document(&app);
    assert!(app.run_action(Action::ToggleRightSidebar));
    settle_sidebars(&mut app);
    let (x, y) = rect_center(app.layout.right_sidebar);
    click_at(&mut app, x, y);
    assert!(app.right_sidebar_open());
    assert_eq!(document(&app), before);
    assert_eq!(
        app.scroll_target_at(x, y),
        crate::app::ScrollTarget::Blocked
    );
    app.remember_session();
    assert!(app.state.session_for(&root).unwrap().right_sidebar_open);
    app.panels.right_sidebar.visible = false;
    app.restore_sidebar_for_window();
    assert!(app.right_sidebar_open());
    assert!(app.run_action(Action::ToggleRightSidebar));
    settle_sidebars(&mut app);
    app.remember_session();
    assert!(!app.state.session_for(&root).unwrap().right_sidebar_open);
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn writing_card_geometry_is_symmetric_across_all_sidebar_states() {
    let (mut app, root) = wide_notebook_app("right-sidebar-card-geom");
    app.config.ui_editor_surface = Some(plinth_config::SurfaceStyle::Card);

    // (false, false) -> edge-to-edge
    app.panels.sidebar.visible = false;
    app.panels.right_sidebar.visible = false;
    settle_sidebars(&mut app);
    assert_eq!(app.layout.card_radius, 0.0);
    assert_eq!(app.layout.card.x, 0.0);
    assert_eq!(app.layout.card.right(), app.layout.window.right());

    // (true, false) -> floating card with right inset = CARD_MARGIN
    app.panels.sidebar.visible = true;
    app.panels.right_sidebar.visible = false;
    settle_sidebars(&mut app);
    assert!(app.layout.card_radius > 0.0);
    assert_eq!(app.layout.card.x, app.layout.sidebar.right());
    assert_eq!(
        app.layout.card.right(),
        app.layout.window.right() - CARD_MARGIN
    );

    // (false, true) -> floating card with left inset = CARD_MARGIN, flush to right sidebar
    app.panels.sidebar.visible = false;
    app.panels.right_sidebar.visible = true;
    settle_sidebars(&mut app);
    assert!(app.layout.card_radius > 0.0);
    assert_eq!(app.layout.card.x, CARD_MARGIN);
    assert_eq!(app.layout.card.right(), app.layout.right_sidebar.x);

    // (true, true) -> symmetric bookends between both sidebars
    app.panels.sidebar.visible = true;
    app.panels.right_sidebar.visible = true;
    settle_sidebars(&mut app);
    assert!(app.layout.card_radius > 0.0);
    assert_eq!(app.layout.card.x, app.layout.sidebar.right());
    assert_eq!(app.layout.card.right(), app.layout.right_sidebar.x);

    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn right_splitter_resizes_clamps_resets_collapses_and_persists() {
    let (mut app, root) = wide_notebook_app("right-sidebar-splitter");
    app.panels.right_sidebar.visible = true;
    app.panels.right_sidebar.width = DEFAULT_RIGHT_PANEL_WIDTH;
    settle_sidebars(&mut app);

    // Drag left to widen beyond MAX_RIGHT_PANEL_WIDTH -> clamped.
    let (sx, sy) = rect_center(app.layout.right_splitter);
    app.on_mouse_move(sx, sy);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(sx - 500.0, sy);
    app.on_mouse_up(MouseButton::Left);
    settle_sidebars(&mut app);
    assert_eq!(app.panels.right_sidebar.width, MAX_RIGHT_PANEL_WIDTH);
    assert_eq!(app.state.right_panel_width, Some(MAX_RIGHT_PANEL_WIDTH));

    // Drag to valid custom width.
    let (sx, sy) = rect_center(app.layout.right_splitter);
    app.on_mouse_move(sx, sy);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(sx + 200.0, sy);
    app.on_mouse_up(MouseButton::Left);
    settle_sidebars(&mut app);
    let expected =
        (MAX_RIGHT_PANEL_WIDTH - 200.0).clamp(MIN_RIGHT_PANEL_WIDTH, MAX_RIGHT_PANEL_WIDTH);
    assert_eq!(app.panels.right_sidebar.width, expected);
    assert_eq!(app.state.right_panel_width, Some(expected));

    // Drag far right (< MIN_RIGHT_PANEL_WIDTH / 2) -> collapses while preserving prior width.
    let (sx, sy) = rect_center(app.layout.right_splitter);
    app.on_mouse_move(sx, sy);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(app.layout.window.w - 40.0, sy);
    app.on_mouse_up(MouseButton::Left);
    settle_sidebars(&mut app);
    assert!(!app.right_sidebar_open());
    assert_eq!(app.panels.right_sidebar.width, expected);

    // Re-open and double-click splitter -> resets to DEFAULT_RIGHT_PANEL_WIDTH.
    app.panels.right_sidebar.visible = true;
    settle_sidebars(&mut app);
    let (sx, sy) = rect_center(app.layout.right_splitter);
    app.pointer.last_click = None;
    click_at(&mut app, sx, sy);
    click_at(&mut app, sx, sy);
    settle_sidebars(&mut app);
    assert_eq!(app.panels.right_sidebar.width, DEFAULT_RIGHT_PANEL_WIDTH);
    assert_eq!(app.state.right_panel_width, Some(DEFAULT_RIGHT_PANEL_WIDTH));

    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn right_sidebar_auto_hides_before_left_and_supports_narrow_peek_sheet() {
    let (mut app, root) = wide_notebook_app("right-sidebar-responsive");
    app.panels.sidebar.visible = true;
    app.panels.right_sidebar.visible = true;
    settle_sidebars(&mut app);
    assert!(app.sidebar_open() && app.right_sidebar_open());

    // Shrink below RIGHT_SIDEBAR_AUTO_HIDE_WIDTH (960) but above SIDEBAR_AUTO_HIDE_WIDTH (720).
    let mid_w = (RIGHT_SIDEBAR_AUTO_HIDE_WIDTH + SIDEBAR_AUTO_HIDE_WIDTH) * 0.5;
    app.frame.renderer = Some(
        plinth_render::Renderer::offscreen(mid_w, 800.0, 1.0, app.palette.editor_bg, None, None)
            .unwrap(),
    );
    app.relayout();
    settle_sidebars(&mut app);
    assert!(app.sidebar_open(), "left sidebar stays open at {mid_w}px");
    assert!(
        !app.right_sidebar_open(),
        "right sidebar auto-hides at {mid_w}px"
    );
    assert!(app.panels.right_sidebar.auto_hidden);

    // Manual toggle at narrow width opens floating peek sheet without shrinking editor.w.
    let editor_w_before = app.layout.editor.w;
    assert!(app.run_action(Action::ToggleRightSidebar));
    paint(&mut app);
    assert!(!app.right_sidebar_open());
    assert!(app.panels.right_sidebar.peek);
    assert_eq!(app.layout.editor.w, editor_w_before);

    // The empty sheet must not forward clicks or scrolling to the document.
    let (sx, sy) = rect_center(app.layout.right_sidebar);
    assert_eq!(
        app.scroll_target_at(sx, sy),
        crate::app::ScrollTarget::Blocked
    );
    click_at(&mut app, sx, sy);
    assert!(app.panels.right_sidebar.peek);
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
    assert!(!app.panels.right_sidebar.peek);
    assert!(app.run_action(Action::ToggleRightSidebar));
    paint(&mut app);

    // Clicking outside dismisses the peek sheet.
    let (ex, ey) = (app.layout.editor.x + 20.0, app.layout.editor.y + 40.0);
    click_at(&mut app, ex, ey);
    paint(&mut app);
    assert!(!app.panels.right_sidebar.peek);

    // Re-open peek sheet and close via top-right toggle button.
    assert!(app.run_action(Action::ToggleRightSidebar));
    paint(&mut app);
    assert!(app.panels.right_sidebar.peek);
    let (bx, by) = rect_center(app.layout.right_sidebar_button);
    click_at(&mut app, bx, by);
    paint(&mut app);
    assert!(!app.panels.right_sidebar.peek);

    // Widen back past RIGHT_SIDEBAR_AUTO_HIDE_WIDTH -> docked right sidebar restores.
    app.frame.renderer = Some(
        plinth_render::Renderer::offscreen(1280.0, 800.0, 1.0, app.palette.editor_bg, None, None)
            .unwrap(),
    );
    app.relayout();
    settle_sidebars(&mut app);
    assert!(app.right_sidebar_open());
    assert!(!app.panels.right_sidebar.auto_hidden);

    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn right_sidebar_respects_focus_mode_layout_preset() {
    let (mut app, root) = wide_notebook_app("right-sidebar-focus-preset");
    app.panels.right_sidebar.visible = true;
    settle_sidebars(&mut app);
    // Open a Markdown note so MarkdownFocusMode is enabled.
    app.open_path(&root.join("薄荷.md"));
    settle_sidebars(&mut app);

    // Focus mode hides and restores.
    assert!(app.run_action(Action::MarkdownFocusMode));
    settle_sidebars(&mut app);
    assert!(!app.right_sidebar_open());
    assert!(app.panels.right_sidebar.focus_hidden);
    assert!(app.run_action(Action::MarkdownFocusMode));
    settle_sidebars(&mut app);
    assert!(app.right_sidebar_open());
    assert!(!app.panels.right_sidebar.focus_hidden);

    // Widening the window during focus mode must not restore an auto-hidden panel.
    let narrow = RIGHT_SIDEBAR_AUTO_HIDE_WIDTH - 40.0;
    let wide = app.frame.renderer.take().unwrap();
    app.frame.renderer = Some(
        plinth_render::Renderer::offscreen(narrow, 800.0, 1.0, app.palette.editor_bg, None, None)
            .unwrap(),
    );
    app.relayout();
    settle_sidebars(&mut app);
    assert!(app.panels.right_sidebar.auto_hidden);
    assert!(app.run_action(Action::MarkdownFocusMode));
    app.frame.renderer = Some(wide);
    app.relayout();
    settle_sidebars(&mut app);
    assert!(!app.right_sidebar_open());
    assert!(app.run_action(Action::MarkdownFocusMode));
    settle_sidebars(&mut app);
    assert!(app.right_sidebar_open());

    // Minimal layout preset closes right sidebar.
    app.apply_layout_preset(plinth_config::LayoutPreset::Minimal);
    settle_sidebars(&mut app);
    assert!(!app.right_sidebar_open());

    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn right_sidebar_button_aligns_across_tab_modes() {
    use crate::theme::{BUTTON, OUTER_TAB_BAR_END, TOP_BAR};
    use plinth_config::{TabBarMode, TabStyle};

    let (mut app, root) = wide_notebook_app("right-sidebar-align");
    app.window.controls = false;
    app.config.ui_editor_surface = Some(plinth_config::SurfaceStyle::Card);
    app.open_path(&root.join("薄荷.md"));
    app.new_tab();
    app.open_path(&root.join("青柠.md"));
    app.panels.sidebar.visible = true;
    app.panels.right_sidebar.visible = false;

    // Joined tabs (closed): centered in outer 36px tab bar, flush to card right.
    app.config.ui_tab_bar_mode = Some(TabBarMode::MultiOnly);
    app.config.ui_tab_style = Some(TabStyle::Joined);
    settle_sidebars(&mut app);
    let btn = app.layout.right_sidebar_button;
    assert_eq!(btn.y, (OUTER_TAB_BAR_END - BUTTON) * 0.5);
    assert_eq!(btn.right(), app.layout.card.right());
    assert!(app.caption_controls().contains(&btn));

    // Pill tabs (closed, left sidebar open): completely inside card top bar.
    app.config.ui_tab_style = Some(TabStyle::Pill);
    settle_sidebars(&mut app);
    let btn = app.layout.right_sidebar_button;
    assert!(btn.y >= app.layout.card.y);
    assert!(btn.right() <= app.layout.card.right());
    let top_center_y = app.layout.top_bar.y + app.layout.top_bar.h * 0.5;
    assert!((btn.y + btn.h * 0.5 - top_center_y).abs() <= 0.5);

    // Single-document mode (closed, left sidebar open): inside card, same baseline as `⋯`.
    while app.editor.tabs().len() > 1 {
        let last = app.editor.tabs().len() - 1;
        app.close_tab(last);
    }
    settle_sidebars(&mut app);
    assert!(!app.tab_strip_shown());
    let btn = app.layout.right_sidebar_button;
    let more = app.layout.doc_actions;
    assert!(btn.y >= app.layout.card.y);
    assert!(btn.right() <= app.layout.card.right());
    assert_eq!(btn.y, more.y);
    assert!(more.right() < btn.x);

    // Docked right sidebar open: toggle moves to outer strip, splitter in caption_controls, `⋯` stays inside card.
    app.panels.right_sidebar.visible = true;
    settle_sidebars(&mut app);
    let btn = app.layout.right_sidebar_button;
    let more = app.layout.doc_actions;
    assert_eq!(btn.y, (TOP_BAR - BUTTON) * 0.5);
    assert!(btn.x >= app.layout.right_sidebar.x);
    assert!(more.right() <= app.layout.card.right());
    assert!(app.caption_controls().contains(&btn));
    assert!(app.caption_controls().contains(&app.layout.right_splitter));

    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn right_sidebar_host_can_open_outline_without_extensions() {
    use crate::app::workspace::right_sidebar::RightPanel;
    let (mut app, root) = wide_notebook_app("outline-host");
    app.set_experimental_extensions(false);
    app.focus = Focus::Editor;
    app.open_right_panel(RightPanel::Outline);
    settle_sidebars(&mut app);
    assert!(app.right_sidebar_open());
    assert_eq!(app.focus, Focus::RightSidebar);
    app.toggle_right_sidebar();
    settle_sidebars(&mut app);
    assert_eq!(app.focus, Focus::Editor);
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(760., 540., 1.);
    settle_sidebars(&mut app);
    app.toggle_right_sidebar();
    settle_sidebars(&mut app);
    assert!(app.panels.right_sidebar.peek);
    assert_eq!(app.active_right_panel(), Some(&RightPanel::Outline));
    assert_eq!(app.focus, Focus::RightSidebar);
    app.sync_extensions();
    assert_eq!(app.focus, Focus::RightSidebar);
    app.close_right_sidebar_sheet();
    settle_sidebars(&mut app);
    assert_eq!(app.focus, Focus::Editor);
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}
