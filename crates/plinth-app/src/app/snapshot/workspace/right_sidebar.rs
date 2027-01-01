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

    app.panels.sidebar.visible = true;
    app.panels.right_sidebar.visible = true;
    settle_sidebars(&mut app);
    assert_eq!(app.layout.card_radius, 0.);
    assert_eq!(app.layout.card.bottom(), app.layout.window.bottom());
    assert_eq!(app.layout.card.x, app.layout.sidebar.right());
    assert_eq!(app.layout.card.right(), app.layout.right_sidebar.x);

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
    app.open_path(&root.join("薄荷.md"));
    app.new_tab();
    app.open_path(&root.join("青柠.md"));
    app.panels.sidebar.visible = true;
    app.panels.right_sidebar.visible = false;

    // Flat tabs keep a window margin. On a card the toggle aligns with its right edge.
    app.config.ui_tab_bar_mode = Some(TabBarMode::MultiOnly);
    app.use_theme_tabs(TabStyle::Joined);
    settle_sidebars(&mut app);
    let flat = app.layout.right_sidebar_button;
    assert!(flat.right() < app.layout.window.right());
    app.config.ui_editor_surface = Some(plinth_config::SurfaceStyle::Card);
    settle_sidebars(&mut app);
    let btn = app.layout.right_sidebar_button;
    assert_eq!(btn, flat);
    assert_eq!(btn.y, (OUTER_TAB_BAR_END + JOINED_TAB_INSET - BUTTON) * 0.5);
    assert_eq!(btn.right(), app.layout.card.right());
    assert!(app.caption_controls().contains(&btn));

    // Pill tabs (closed, left sidebar open): completely inside card top bar.
    app.use_theme_tabs(TabStyle::Pill);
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
        app.use_theme_tabs(style);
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
        assert!(count >= 4);
    }
    shoot(&mut app, "sidebar-tabs");

    // 两侧工具图标的空白处应透出侧栏，只有选中项有浅色填充。取图标上方，避开字形。
    let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
    let check_flat = |selected: Rect, idle: Rect| {
        let sample = |r: Rect, offset: f32| {
            image.pixels[(r.y + offset) as usize * image.width as usize + rect_center(r).0 as usize]
        };
        assert_eq!(sample(idle, 2.), sample(idle, -4.), "unexpected tab track");
        assert_ne!(sample(selected, 2.), sample(idle, 2.));
        assert_eq!(
            sample(selected, 0.),
            sample(selected, 2.),
            "raised tab edge"
        );
    };
    let [(tree, _), (list, _), _] = app.panels.sidebar.navigation.mode_tabs;
    check_flat(tree, list);
    let tool_rect = |tool| {
        app.hits
            .panel
            .rows
            .rect_of(&crate::app::hits::PanelHit::Tool(tool))
            .unwrap()
    };
    let tools = app.sidebar_tools();
    check_flat(tool_rect(tools[0]), tool_rect(tools[1]));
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
    // 旧配置中的内嵌右栏不能改变大纲的可用宽度和点击位置。
    let fold = app.hits.panel.rows.rect_of(&PanelHit::Fold(0)).unwrap();
    app.config.ui_right_sidebar_surface = Some(plinth_config::SurfaceStyle::Card);
    settle_sidebars(&mut app);
    assert_eq!(app.hits.panel.rows.rect_of(&PanelHit::Fold(0)), Some(fold));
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
            .rect_of(&PanelHit::Tool(Tool::Plugin(0)))
            .is_none()
    );
    for tool in [Tool::Links, Tool::Tags, Tool::Properties, Tool::Outline] {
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
    assert_eq!(app.sidebar_tool(), Tool::Links);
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
    assert!(app.hits.panel.rows.rect_of(&PanelHit::Item(1)).is_some());
    let (x, y) = rect_center(app.hits.panel.rows.rect_of(&PanelHit::Fold(0)).unwrap());
    click_at(&mut app, x, y);
    settle_sidebars(&mut app);
    assert!(app.panels.right_sidebar.tools.folded.contains(&0));
    assert!(app.hits.panel.rows.rect_of(&PanelHit::Item(1)).is_none());
    assert_eq!(app.panels.global.query.text(), "previous");
    // In-place tag drill-down lists matching notes without touching the left search query.
    let (x, y) = rect_center(app.hits.panel.rows.rect_of(&PanelHit::Item(0)).unwrap());
    click_at(&mut app, x, y);
    settle_sidebars(&mut app);
    assert_eq!(
        app.panels.right_sidebar.tools.drill_label(),
        Some("reading")
    );
    assert_eq!(app.panels.global.query.text(), "previous");
    assert!(
        app.panels
            .right_sidebar
            .tools
            .rows
            .iter()
            .any(|r| r.name == "Guide")
    );
    assert_eq!(app.focus, crate::app::Focus::RightSidebar);
    assert!(app.right_panel_key(
        &winit::keyboard::Key::Named(winit::keyboard::NamedKey::Backspace),
        false
    ));
    settle_sidebars(&mut app);
    assert!(app.panels.right_sidebar.tools.drill_label().is_none());
    assert!(app.panels.right_sidebar.tools.folded.contains(&0));
    app.set_preview_mode(plinth_editor::PreviewMode::Preview);
    app.wait_for_markdown();
    app.open_right_panel(RightPanel::Tool(Tool::Properties));
    settle_sidebars(&mut app);
    assert_eq!(app.panels.right_sidebar.tools.rows[1].name, "project");
    assert_eq!(
        app.panels.right_sidebar.tools.rows[1].property_kind,
        Some(plinth_preview::markdown::properties::Kind::Text)
    );
    shoot(&mut app, "sidebar-properties");
    // Edit a text property directly from the right sidebar in Live Preview mode.
    let prop_row = app.hits.panel.rows.rect_of(&PanelHit::Item(1)).unwrap();
    let val_x =
        prop_row.x + 29. + ((prop_row.right() - 8. - (prop_row.x + 29.)) * 0.43).min(128.) + 10.;
    click_at(&mut app, val_x, prop_row.y + prop_row.h * 0.5);
    paint(&mut app);
    assert!(app.overlays.picker.property.is_some());
    assert!(app.layout.picker.w > 0.0);
    assert!(app.layout.picker.x >= app.layout.right_sidebar.x);
    assert_eq!(app.overlays.picker.input.text(), "Library");
    app.overlays.picker.input.set_text("Archive");
    app.accept_property_picker();
    paint(&mut app);
    assert!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string()
            .contains("project: \"Archive\"")
    );

    // Edit the same property in Source mode (must not be gated on live preview).
    app.set_preview_mode(plinth_editor::PreviewMode::Source);
    settle_sidebars(&mut app);
    let prop_row = app.hits.panel.rows.rect_of(&PanelHit::Item(1)).unwrap();
    let val_x =
        prop_row.x + 29. + ((prop_row.right() - 8. - (prop_row.x + 29.)) * 0.43).min(128.) + 10.;
    click_at(&mut app, val_x, prop_row.y + prop_row.h * 0.5);
    paint(&mut app);
    assert!(app.overlays.picker.property.is_some());
    assert!(app.layout.picker.w > 0.0);
    assert_eq!(app.overlays.picker.input.text(), "Archive");
    app.overlays.picker.input.set_text("Studio");
    app.accept_property_picker();
    paint(&mut app);
    assert!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string()
            .contains("project: \"Studio\"")
    );

    // Right-clicking a property row opens its property context menu.
    let prop_row = app.hits.panel.rows.rect_of(&PanelHit::Item(1)).unwrap();
    right_click(&mut app, rect_center(prop_row));
    assert!(matches!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(crate::app::input::context_menu::MenuTarget::NoteProperty(_))
    ));
    app.dismiss_popup();

    app.open_path(&target);
    app.click_plugin_panel(PanelHit::Item(1));
    assert!(!app.overlays.picker.open);
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn right_sidebar_tags_sort_descending_scrollbar_drag_and_context_menus() {
    use crate::app::{
        hits::PanelHit,
        input::context_menu::MenuTarget,
        workspace::{SidebarFileMode, right_sidebar::RightPanel, right_sidebar::tools::Tool},
    };
    let (mut app, root) = wide_notebook_app("sidebar-ux-regressions");
    for i in 0..4 {
        std::fs::write(
            root.join(format!("freq-{i}.md")),
            "---\ntags: [common, topic/high]\n---\n# Note\n",
        )
        .unwrap();
    }
    std::fs::write(
        root.join("rare.md"),
        "---\ntags: [alpha, topic/low, alpha/nested]\n---\n# Alpha\n## Sub\n### Deep\n",
    )
    .unwrap();
    app.open_path(&root.join("rare.md"));
    app.wait_for_markdown();

    // 1. Exiting global search via top mode tabs returns to Files view.
    app.open_global_search(false);
    settle_sidebars(&mut app);
    assert_eq!(app.panels.sidebar.view, crate::layout::SidebarView::Search);
    let flat_tab = app.panels.sidebar.navigation.mode_tabs[1].0;
    assert!(flat_tab.w > 0.0);
    click_at(
        &mut app,
        flat_tab.x + flat_tab.w * 0.5,
        flat_tab.y + flat_tab.h * 0.5,
    );
    settle_sidebars(&mut app);
    assert_eq!(app.panels.sidebar.view, crate::layout::SidebarView::Files);
    assert_eq!(app.panels.sidebar.file_mode, SidebarFileMode::FlatList);

    // 2. Footer New Note + More button use comfortable width and reserve an update slot gap.
    let nav = &app.panels.sidebar.navigation;
    assert!(nav.new_menu.w >= 26.0);
    assert!(nav.new_note.w >= 80.0);
    if nav.locate.w > 0.0 && nav.update.w == 0.0 {
        assert!(nav.locate.x - nav.new_menu.right() >= 28.0);
    }

    // 3. Tags default to high-to-low count order in both flat and tree modes.
    app.open_right_panel(RightPanel::Tool(Tool::Tags));
    settle_sidebars(&mut app);
    app.note_links_changed(true, &[]);
    for _ in 0..200 {
        app.poll_note_links();
        app.prepare_sidebar_tools();
        if app
            .panels
            .right_sidebar
            .tools
            .rows
            .iter()
            .any(|r| r.name == "common" && r.detail == "4")
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    settle_sidebars(&mut app);
    let rows = &app.panels.right_sidebar.tools.rows;
    assert_eq!(rows[0].name, "common");
    assert_eq!(rows[0].detail, "4");
    app.click_plugin_panel(PanelHit::Tree);
    settle_sidebars(&mut app);
    let tree_rows = &app.panels.right_sidebar.tools.rows;
    // "topic" aggregates topic/high (4) + topic/low (1) = 5 > "common" (4) > "alpha" (1).
    assert_eq!(tree_rows[0].name, "topic");
    assert_eq!(tree_rows[0].detail, "5");
    let common_pos = tree_rows.iter().position(|r| r.name == "common").unwrap();
    let alpha_pos = tree_rows.iter().position(|r| r.name == "alpha").unwrap();
    assert!(common_pos < alpha_pos);
    let high_pos = tree_rows.iter().position(|r| r.name == "high").unwrap();
    let low_pos = tree_rows.iter().position(|r| r.name == "low").unwrap();
    assert!(high_pos < low_pos);

    // 4. Right sidebar scrollbar populates on overflow and Esc restores drag scroll offset.
    let mut long_md = String::from("# Long\n");
    for i in 0..60 {
        long_md.push_str(&format!("## Section {i}\n\nText.\n"));
    }
    std::fs::write(root.join("long.md"), long_md).unwrap();
    app.open_path(&root.join("long.md"));
    app.wait_for_markdown();
    app.open_right_panel(RightPanel::Outline);
    settle_sidebars(&mut app);
    let (track, content) = app.hits.panel.scrollbar.expect("right scrollbar present");
    assert!(content > track.h);
    let before_scroll = app.panels.right_sidebar.plugin.scroll;
    app.on_mouse_move(track.right() - 4.0, track.y + track.h * 0.5);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(track.right() - 4.0, track.bottom() - 20.0);
    assert!(app.panels.right_sidebar.plugin.scroll > before_scroll);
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
    assert_eq!(app.panels.right_sidebar.plugin.scroll, before_scroll);

    // 5. Right-clicking a heading opens OutlineHeading context menu.
    let heading = app.hits.panel.rows.rect_of(&PanelHit::Item(0)).unwrap();
    right_click(&mut app, rect_center(heading));
    assert_eq!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(&MenuTarget::OutlineHeading(0))
    );
    app.dismiss_popup();

    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn right_sidebar_tools_narrow_sheet_keeps_default_tabs() {
    use crate::app::{hits::PanelHit, workspace::right_sidebar::tools::Tool};
    // Locale is process-wide. Keep bilingual renders out of concurrent input tests.
    if std::env::var_os("PLINTH_SNAPSHOT_DIR").is_some()
        && std::env::var_os("PLINTH_TEST_SIDEBAR_LOCALE").is_none()
    {
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("right_sidebar_tools_narrow_sheet_keeps_default_tabs")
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
    for tool in [Tool::Outline, Tool::Links, Tool::Tags, Tool::Properties] {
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

#[test]
fn right_sidebar_drag_reorders_without_activating_the_drop_target() {
    use crate::app::{hits::PanelHit, workspace::right_sidebar::tools::Tool};
    let (mut app, root) = wide_notebook_app("sidebar-drag");
    app.store.config_path = Some(root.parent().unwrap().join("tools.json"));
    app.panels.right_sidebar.visible = true;
    settle_sidebars(&mut app);
    let from = rect_center(
        app.hits
            .panel
            .rows
            .rect_of(&PanelHit::Tool(Tool::Tags))
            .unwrap(),
    );
    let to = rect_center(
        app.hits
            .panel
            .rows
            .rect_of(&PanelHit::Tool(Tool::Outline))
            .unwrap(),
    );
    let drag = |app: &mut App, (x, y)| {
        app.on_mouse_move(from.0, from.1);
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_move(x, y);
        if (x, y) == to {
            shoot(app, "sidebar-drag");
        }
        app.on_mouse_up(MouseButton::Left);
        settle_sidebars(app);
    };
    drag(&mut app, (50., 300.));
    assert!(app.config.ui_right_sidebar_tools.is_empty());
    drag(&mut app, to);
    assert_eq!(
        &app.sidebar_tools()[..3],
        &[Tool::Tags, Tool::Outline, Tool::Links]
    );
    assert_eq!(app.sidebar_tool(), Tool::Outline);

    // When the system pointer is elsewhere, macOS still sends the event coordinates.
    app.window_cursor_moved(to.0, to.1, false);
    app.on_mouse_down(MouseButton::Left);
    app.window_cursor_moved(from.0, from.1, false);
    app.on_mouse_up(MouseButton::Left);
    settle_sidebars(&mut app);
    assert_eq!(
        &app.sidebar_tools()[..3],
        &[Tool::Outline, Tool::Links, Tool::Tags]
    );
    assert_eq!(app.sidebar_tool(), Tool::Outline);
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn right_sidebar_customize_order_and_visibility() {
    use crate::app::{
        hits::PanelHit,
        input::context_menu::{MenuCommand, MenuTarget},
        workspace::right_sidebar::{order::Edit, tools::Tool},
    };
    use winit::keyboard::{Key, NamedKey};
    let (mut app, root) = wide_notebook_app("sidebar-order");
    let config = root.parent().unwrap().join("custom-tools.json");
    app.store.config_path = Some(config.clone());
    app.open_path(&root.join("薄荷.md"));
    app.panels.right_sidebar.visible = true;
    settle_sidebars(&mut app);
    let open = |app: &mut App, tool| {
        let rect = app.hits.panel.rows.rect_of(&PanelHit::Tool(tool)).unwrap();
        right_click(app, rect_center(rect));
        assert_eq!(
            app.overlays.context_menu.as_ref().map(|m| &m.target),
            Some(&MenuTarget::SidebarToolOptions(tool))
        );
    };
    let edit = |app: &mut App, action| {
        app.run_menu_command(MenuCommand::EditSidebar(action));
        settle_sidebars(app);
    };
    let toggle = Edit::Toggle(Tool::Outline);
    open(&mut app, Tool::Outline);
    assert!(app.menu_checked(MenuCommand::EditSidebar(toggle)));
    shoot(&mut app, "sidebar-customize");
    edit(&mut app, Edit::Right);
    assert_eq!(&app.sidebar_tools()[..2], &[Tool::Links, Tool::Outline]);
    assert_eq!(app.sidebar_tool(), Tool::Outline);
    open(&mut app, Tool::Outline);
    edit(&mut app, toggle);
    assert_eq!(app.sidebar_tool(), Tool::Links);
    assert!(!app.sidebar_tools().contains(&Tool::Outline));
    assert!(!app.menu_checked(MenuCommand::EditSidebar(toggle)));
    let (saved, warnings) = plinth_config::Config::load_from(&config);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(
        saved.ui_right_sidebar_tools,
        app.config.ui_right_sidebar_tools
    );
    assert!(app.right_panel_key(&Key::Named(NamedKey::ArrowRight), false));
    settle_sidebars(&mut app);
    assert_eq!(app.sidebar_tool(), Tool::Tags);
    open(&mut app, Tool::Tags);
    edit(&mut app, Edit::Reset);
    assert!(app.config.ui_right_sidebar_tools.is_empty());
    assert_eq!(app.sidebar_tools()[0], Tool::Outline);

    // Legacy IDs ("incoming", "outgoing", "keys") migrate cleanly without duplication.
    app.config.ui_right_sidebar_tools = vec![
        "incoming".into(),
        "outgoing".into(),
        "keys".into(),
        "properties".into(),
    ];
    assert_eq!(&*app.configured_tools(), &[Tool::Links, Tool::Properties]);
    app.activate_sidebar_tool(Tool::Links);
    assert_eq!(&*app.sidebar_tools(), &[Tool::Links, Tool::Properties]);
    app.config.ui_right_sidebar_tools.clear();

    // Unavailable extensions and duplicate IDs must not strand the last tool.
    app.window.controls = true;
    app.window.app_menu = true;
    app.panels.right_sidebar.width = MIN_RIGHT_PANEL_WIDTH;
    app.config.ui_right_sidebar_tools = vec!["tags".into(), "tags".into(), "plugins".into()];
    app.activate_sidebar_tool(Tool::Tags);
    settle_sidebars(&mut app);
    assert_eq!(&*app.sidebar_tools(), &[Tool::Tags]);
    open(&mut app, Tool::Tags);
    assert!(
        menu_commands(&app).contains(&(MenuCommand::EditSidebar(Edit::Toggle(Tool::Tags)), false))
    );
    edit(&mut app, toggle);
    assert_eq!(&*app.sidebar_tools(), &[Tool::Tags, Tool::Outline]);
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn right_sidebar_custom_title_bar_keeps_tools_on_the_window_row() {
    use crate::app::{
        hits::PanelHit,
        input::context_menu::{MenuCommand, MenuTarget},
        workspace::right_sidebar::tools::Tool,
    };
    let (mut app, root) = wide_notebook_app("sidebar-caption");
    app.window.controls = true;
    app.window.app_menu = true;
    app.open_path(&root.join("薄荷.md"));
    app.panels.right_sidebar.visible = true;
    for width in [
        MIN_RIGHT_PANEL_WIDTH,
        DEFAULT_RIGHT_PANEL_WIDTH,
        281.,
        282.,
        MAX_RIGHT_PANEL_WIDTH,
    ] {
        app.panels.right_sidebar.width = width;
        settle_sidebars(&mut app);
        let toggle = app.layout.right_sidebar_button;
        assert!(app.layout.controls.w > 0. && toggle.right() < app.layout.controls.x);
        let mut count = 0;
        for (r, hit) in app.hits.panel.rows.entries() {
            if matches!(hit, PanelHit::Tool(_) | PanelHit::More) {
                assert_eq!(rect_center(r).1, rect_center(toggle).1, "{width}");
                assert!(r.w >= 20. && r.right() < toggle.x);
                assert!(app.caption_controls().contains(&r));
                count += 1;
            }
        }
        assert!(count >= 2);
        if width == MIN_RIGHT_PANEL_WIDTH {
            let more = app.hits.panel.rows.rect_of(&PanelHit::More).unwrap();
            let (x, y) = rect_center(more);
            click_at(&mut app, x, y);
            assert_eq!(
                app.overlays.context_menu.as_ref().map(|m| &m.target),
                Some(&MenuTarget::SidebarTools)
            );
            shoot(&mut app, "sidebar-caption-menu");
            app.run_menu_command(MenuCommand::SidebarTool(Tool::Properties));
            settle_sidebars(&mut app);
            use winit::keyboard::{Key, NamedKey};
            assert_eq!(app.sidebar_tool(), Tool::Properties);
            assert!(app.right_panel_key(&Key::Named(NamedKey::ArrowLeft), false));
            settle_sidebars(&mut app);
            assert_eq!(app.sidebar_tool(), Tool::Tags);
            assert!(
                app.hits
                    .panel
                    .rows
                    .rect_of(&PanelHit::Tool(Tool::Tags))
                    .is_some()
            );
            assert!(app.right_panel_key(&Key::Named(NamedKey::ArrowRight), false));
            settle_sidebars(&mut app);
            assert_eq!(app.sidebar_tool(), Tool::Properties);
        }
        assert!(
            app.hits
                .panel
                .rows
                .rect_of(&PanelHit::Tool(Tool::Properties))
                .is_some()
        );
    }
    assert!(app.hits.panel.rows.rect_of(&PanelHit::More).is_none());
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn right_sidebar_split_retains_tab_shape_and_left_card() {
    use plinth_config::{TabBarMode, TabStyle};
    let (mut app, root) = wide_notebook_app("workspace-split-style");
    app.config.ui_editor_surface = Some(plinth_config::SurfaceStyle::Card);
    app.open_path(&root.join("薄荷.md"));
    app.panels.right_sidebar.visible = true;
    app.config.ui_tab_bar_mode = Some(TabBarMode::Always);
    settle_sidebars(&mut app);
    let radius = app.layout.card_radius;
    assert!(radius > 0.);
    std::sync::Arc::make_mut(&mut app.theme.active)
        .layout
        .sidebar_inset = Some(8);
    settle_sidebars(&mut app);
    assert_eq!(app.layout.card_radius, radius);
    assert!(app.sidebar_card().is_some());
    app.config.ui_editor_surface = Some(plinth_config::SurfaceStyle::Flat);
    settle_sidebars(&mut app);
    assert_eq!(app.layout.card_radius, 0.);
    assert!(app.sidebar_card().is_some());
    assert!(app.run_action(Action::SplitRight));
    for style in [TabStyle::Pill, TabStyle::Joined] {
        app.use_theme_tabs(style);
        settle_sidebars(&mut app);
        assert!(app.editor.panes.is_split());
        assert_eq!(app.layout.card.w, 0.);
        assert!(app.sidebar_card().is_some());
        assert!(!app.hits.tabs.is_empty());
        for tab in &app.hits.tabs {
            assert_eq!(
                tab.tab.h == crate::theme::TAB_HEIGHT,
                style == TabStyle::Pill
            );
            assert!(tab.tab.right() <= app.layout.right_sidebar.x);
        }
    }
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn right_sidebar_theme_layouts_keep_chrome_aligned() {
    use crate::app::hits::PanelHit;
    use plinth_config::TabStyle;
    let (mut app, root) = wide_notebook_app("workspace-styles");
    let path = root.join("薄荷.md");
    std::fs::write(
        &path,
        "# 薄荷观察笔记

四月初，把两枝薄荷插在窗边的玻璃杯里。

## 第一周

第一条根出现在靠水面的茎节。

### 换水

每天早上换一次，保留最顶端的两对叶子。

## 第二周

白色细根已经分叉，可以准备移盆了。
",
    )
    .unwrap();
    app.open_path(&root.join("Recipes/茶.md"));
    app.new_tab();
    app.open_path(&path);
    app.wait_for_markdown();
    app.panels.sidebar.visible = true;
    app.panels.right_sidebar.visible = true;
    app.config.ui_tab_bar_mode = Some(plinth_config::TabBarMode::Always);
    let document = |app: &App| {
        let d = app.editor.active().unwrap();
        (d.id, d.revision, d.selection)
    };
    let initial = document(&app);
    for theme in plinth_theme::builtin_themes() {
        app.config.light_theme = Some(theme.meta.id.clone());
        app.config.dark_theme = app.config.light_theme.clone();
        for (choice, mode) in [(ThemeChoice::Light, "light"), (ThemeChoice::Dark, "dark")] {
            app.apply_theme(choice);
            assert_eq!(app.theme.active.meta.id, theme.meta.id);
            for controls in [false, true] {
                app.window.controls = controls;
                app.window.app_menu = controls;
                settle_sidebars(&mut app);
                let sides = theme.meta.id == "plinth.ignorance";
                let paper = theme.meta.id == "plinth.pastel";
                let l = app.layout;
                assert_eq!(app.sidebar_card().is_some(), sides);
                assert_eq!(l.card_radius > 0., paper);
                assert!(l.editor.x >= l.sidebar.right() && l.editor.right() <= l.right_sidebar.x);
                assert_eq!(app.hits.tabs.len(), 2);
                for tab in &app.hits.tabs {
                    assert_eq!(
                        tab.tab.h == crate::theme::TAB_HEIGHT,
                        app.effective_tab_style() == TabStyle::Pill
                    );
                    assert!(tab.tab.right() <= l.right_sidebar.x);
                }
                let current = app
                    .hits
                    .panel
                    .rows
                    .rect_of(&PanelHit::Tool(app.sidebar_tool()))
                    .unwrap();
                assert_eq!(
                    rect_center(current).1,
                    rect_center(l.right_sidebar_button).1
                );
                let nav = app.panels.sidebar.navigation.folder_menu;
                assert_eq!(rect_center(nav).1, app.sidebar_heading_center());
                if l.view_header.h > 0. {
                    assert_eq!(rect_center(nav).1, rect_center(l.view_header).1);
                }
                assert_eq!(document(&app), initial);
                if std::env::var_os("PLINTH_SNAPSHOT_DIR").is_some() {
                    let bar = if controls { "custom" } else { "native" };
                    shoot(
                        &mut app,
                        &format!("workspace-{}-{mode}-{bar}", theme.meta.id),
                    );
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

mod surfaces;
