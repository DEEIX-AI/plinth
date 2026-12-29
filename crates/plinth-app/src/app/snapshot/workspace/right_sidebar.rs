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

    // Shrink below RIGHT_SIDEBAR_AUTO_HIDE_WIDTH but above SIDEBAR_AUTO_HIDE_WIDTH (720).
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
    use crate::theme::{BUTTON, JOINED_TAB_INSET, OUTER_TAB_BAR_END};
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
    assert_eq!(btn.y, (OUTER_TAB_BAR_END + JOINED_TAB_INSET - BUTTON) * 0.5);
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

    // All docked tool icons share the actual tab center, even at minimum width.
    app.panels.right_sidebar.width = MIN_RIGHT_PANEL_WIDTH;
    app.panels.right_sidebar.visible = true;
    for style in [TabStyle::Joined, TabStyle::Pill] {
        app.config.ui_tab_style = Some(style);
        settle_sidebars(&mut app);
        let y = rect_center(app.hits.tabs[0].tab).1;
        assert_eq!(rect_center(app.layout.sidebar_button).1, y);
        assert_eq!(rect_center(app.layout.right_sidebar_button).1, y);
        let mut count = 0;
        for (r, hit) in app.hits.panel.rows.entries() {
            if matches!(hit, crate::app::hits::PanelHit::Tool(_)) {
                assert_eq!(rect_center(r).1, y);
                assert!(r.right() < app.layout.right_sidebar_button.x);
                count += 1;
            }
        }
        assert!(count >= 6);
    }
    shoot(&mut app, "sidebar-tabs");
    app.panels.right_sidebar.visible = false;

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
    assert_eq!(btn.y, more.y);
    assert_eq!(rect_center(btn).1, rect_center(app.layout.sidebar_button).1);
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

#[test]
fn right_sidebar_tools_follow_the_document_without_extensions() {
    use crate::app::{hits::PanelHit, workspace::right_sidebar::tools::Tool};
    let (mut app, root) = wide_notebook_app("sidebar-tools");
    app.set_experimental_extensions(false);
    let file = root.join("Recipes/茶.md");
    app.open_path(&file);
    app.wait_for_markdown();
    app.toggle_right_sidebar();
    settle_sidebars(&mut app);
    assert_eq!(app.sidebar_tool(), Tool::Outline);
    assert_eq!(app.panels.right_sidebar.tools.rows.len(), 3);
    shoot(&mut app, "sidebar-outline");
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(900., 800., 1.);
    settle_sidebars(&mut app);
    assert!(app.right_sidebar_open());
    let toggle = app.layout.right_sidebar_button;
    let center = rect_center(toggle).1;
    assert_eq!(center, rect_center(app.layout.sidebar_button).1);
    assert_eq!(center, rect_center(app.layout.tabs).1);
    for (r, hit) in app.hits.panel.rows.entries() {
        if matches!(hit, PanelHit::Tool(_)) {
            assert_eq!(rect_center(r).1, center);
            assert!(r.right() < toggle.x && r.w >= 20.);
            assert!(app.caption_controls().contains(&r));
        }
    }
    shoot(&mut app, "sidebar-half");
    let (x, y) = rect_center(app.hits.panel.rows.rect_of(&PanelHit::Fold(0)).unwrap());
    click_at(&mut app, x, y);
    settle_sidebars(&mut app);
    assert_eq!(app.panels.right_sidebar.tools.visible, vec![0]);
    click_at(&mut app, x, y);
    settle_sidebars(&mut app);
    assert_eq!(app.panels.right_sidebar.tools.visible, vec![0, 1, 2]);
    assert!(
        app.hits
            .panel
            .rows
            .rect_of(&PanelHit::Tool(Tool::Plugins))
            .is_none()
    );
    for tool in [
        Tool::Incoming,
        Tool::Outgoing,
        Tool::Tags,
        Tool::Keys,
        Tool::Properties,
        Tool::Outline,
    ] {
        let (x, y) = rect_center(app.hits.panel.rows.rect_of(&PanelHit::Tool(tool)).unwrap());
        click_at(&mut app, x, y);
        settle_sidebars(&mut app);
        assert_eq!(app.sidebar_tool(), tool);
    }
    app.open_path(&root.join("薄荷.md"));
    app.wait_for_markdown();
    settle_sidebars(&mut app);
    assert_eq!(app.panels.right_sidebar.tools.rows[0].name, "薄荷");
    assert_eq!(app.panels.right_sidebar.tools.rows.len(), 1);
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn right_sidebar_index_navigation_and_property_target() {
    use crate::app::{
        hits::PanelHit,
        workspace::right_sidebar::{RightPanel, tools::Tool},
    };
    let (mut app, root) = wide_notebook_app("sidebar-index");
    let path = root.join("Guide.md");
    let target = root.join("Notes.md");
    std::fs::write(&path,"---\ntags: [reading/books, reading/papers]\nproject: Library\n---\n# Guide\n\n[Notes](Notes.md)\n").unwrap();
    std::fs::write(&target, "# Notes\n\n[[Guide]]").unwrap();
    app.open_path(&path);
    app.wait_for_markdown();
    app.open_status_menu(crate::app::StatusItem::Backlinks);
    settle_sidebars(&mut app);
    app.note_links_changed(true, &[]);
    for _ in 0..200 {
        app.poll_note_links();
        if app.active_backlink_count() == Some(1) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    settle_sidebars(&mut app);
    assert_eq!(app.sidebar_tool(), Tool::Incoming);
    assert_eq!(app.panels.right_sidebar.tools.rows.len(), 1);
    app.open_right_panel(RightPanel::Tool(Tool::Outgoing));
    settle_sidebars(&mut app);
    assert!(
        app.panels
            .right_sidebar
            .tools
            .rows
            .iter()
            .any(|r| r.name == "Notes")
    );
    app.open_right_panel(RightPanel::Tool(Tool::Tags));
    settle_sidebars(&mut app);
    app.click_plugin_panel(PanelHit::Tree);
    settle_sidebars(&mut app);
    assert_eq!(app.panels.right_sidebar.tools.rows[0].name, "reading");
    assert_eq!(app.panels.right_sidebar.tools.rows[0].detail, "1");
    assert_eq!(app.panels.right_sidebar.tools.rows[1].depth, 1);
    shoot(&mut app, "sidebar-tags");
    app.panels.global.query.set_text("previous");
    assert!(app.hits.panel.rows.rect_of(&PanelHit::Item(1)).is_none());
    let (x, y) = rect_center(app.hits.panel.rows.rect_of(&PanelHit::Fold(0)).unwrap());
    click_at(&mut app, x, y);
    settle_sidebars(&mut app);
    assert!(app.panels.right_sidebar.tools.folded.contains(&0));
    assert_eq!(app.panels.global.query.text(), "previous");
    app.set_preview_mode(plinth_editor::PreviewMode::Preview);
    app.wait_for_markdown();
    app.open_right_panel(RightPanel::Tool(Tool::Properties));
    settle_sidebars(&mut app);
    assert_eq!(app.panels.right_sidebar.tools.rows[1].name, "project");
    shoot(&mut app, "sidebar-properties");
    let (x, y) = rect_center(app.hits.panel.rows.rect_of(&PanelHit::Item(1)).unwrap());
    click_at(&mut app, x, y);
    assert!(app.overlays.picker.property.is_some());
    assert_eq!(app.overlays.picker.input.text(), "Library");
    app.close_picker();
    settle_sidebars(&mut app);
    app.open_path(&target);
    app.click_plugin_panel(PanelHit::Item(1));
    assert!(!app.overlays.picker.open);
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn right_sidebar_tools_narrow_sheet_keeps_all_six_tabs() {
    use crate::app::{hits::PanelHit, workspace::right_sidebar::tools::Tool};
    // Locale is process-wide. Keep bilingual renders out of concurrent input tests.
    if std::env::var_os("PLINTH_SNAPSHOT_DIR").is_some()
        && std::env::var_os("PLINTH_TEST_SIDEBAR_LOCALE").is_none()
    {
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("right_sidebar_tools_narrow_sheet_keeps_all_six_tabs")
            .env("PLINTH_TEST_SIDEBAR_LOCALE", "1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&result.stdout);
        assert!(
            result.status.success() && stdout.contains("1 passed"),
            "{stdout} {}",
            String::from_utf8_lossy(&result.stderr)
        );
        return;
    }
    let (mut app, root) = wide_notebook_app("tools-narrow");
    app.open_path(&root.join("Recipes/茶.md"));
    app.wait_for_markdown();
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(760., 540., 1.);
    settle_sidebars(&mut app);
    app.toggle_right_sidebar();
    settle_sidebars(&mut app);
    assert!(app.panels.right_sidebar.peek);
    let mut last = 0.;
    for tool in [
        Tool::Outline,
        Tool::Incoming,
        Tool::Outgoing,
        Tool::Tags,
        Tool::Keys,
        Tool::Properties,
    ] {
        let r = app.hits.panel.rows.rect_of(&PanelHit::Tool(tool)).unwrap();
        assert!(r.w >= 20. && r.x >= last && r.right() <= app.layout.window.right());
        last = r.right();
    }
    if std::env::var_os("PLINTH_SNAPSHOT_DIR").is_some() {
        let previous = plinth_i18n::locale();
        for (lang, name) in [
            (plinth_i18n::Locale::ZhCn, "sidebar-zh-narrow"),
            (plinth_i18n::Locale::EnUs, "sidebar-en-narrow"),
        ] {
            plinth_i18n::set_locale(lang);
            shoot(&mut app, name);
        }
        plinth_i18n::set_locale(previous);
    }
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}
