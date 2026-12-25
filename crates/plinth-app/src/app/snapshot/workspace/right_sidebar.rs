//! 右侧边栏基建与内置「文档信息」面板测试。

use crate::app::workspace::right_sidebar::{RightPanelId, RightSidebarHit};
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
fn right_sidebar_respects_focus_mode_layout_preset_and_escape() {
    let (mut app, root) = wide_notebook_app("right-sidebar-focus-preset");
    app.panels.right_sidebar.visible = true;
    settle_sidebars(&mut app);
    app.focus = Focus::RightSidebar;

    // Escape returns focus from RightSidebar to Editor.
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
    assert_eq!(app.focus, Focus::Editor);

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

    // Minimal layout preset closes right sidebar.
    app.apply_layout_preset(plinth_config::LayoutPreset::Minimal);
    settle_sidebars(&mut app);
    assert!(!app.right_sidebar_open());

    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn document_info_panel_renders_states_copies_path_and_scrolls() {
    let (mut app, root) = wide_notebook_app("right-sidebar-info-panel");
    app.panels.right_sidebar.visible = true;
    app.panels.right_sidebar.active = RightPanelId::Info;

    // Empty state renders cleanly.
    settle_sidebars(&mut app);
    assert!(
        app.hits
            .right_sidebar
            .rect_of(&RightSidebarHit::CopyPath)
            .is_none()
    );

    // In-memory unsaved draft (no disk path) renders cleanly without file actions.
    app.editor.new_untitled();
    settle_sidebars(&mut app);
    assert!(app.editor.active().is_some());
    assert!(app.editor.active().unwrap().path.is_none());
    assert!(
        app.hits
            .right_sidebar
            .rect_of(&RightSidebarHit::CopyPath)
            .is_none()
    );

    // Saved Markdown file exposes CopyPath hit and copies full path.
    let note = root.join("薄荷.md");
    app.open_path(&note);
    settle_sidebars(&mut app);
    let copy_rect = app
        .hits
        .right_sidebar
        .rect_of(&RightSidebarHit::CopyPath)
        .expect("CopyPath button for saved file");
    let (cx, cy) = rect_center(copy_rect);
    click_at(&mut app, cx, cy);
    assert!(
        app.clipboard
            .text()
            .is_some_and(|text| text.ends_with("薄荷.md")),
        "expected copied path ending in 薄荷.md, got {:?}",
        app.clipboard.text()
    );

    // Constrained height enables scrolling via wheel.
    app.frame.renderer = Some(
        plinth_render::Renderer::offscreen(1280.0, 220.0, 1.0, app.palette.editor_bg, None, None)
            .unwrap(),
    );
    app.relayout();
    paint(&mut app);
    assert!(app.right_sidebar_max_scroll() > 0.0);
    let (bx, by) = rect_center(app.layout.right_sidebar_body);
    app.scroll_target_by(
        crate::app::ScrollTarget::RightSidebar,
        (bx, by),
        false,
        (0.0, -60.0),
    );
    assert!(app.panels.right_sidebar.scroll > 0.0);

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

    // Single-row top-bar tab strip: header sits in y = 0..TOP_BAR_END with both tabs left of `[◨]`.
    assert_eq!(app.layout.right_sidebar_header.y, 0.0);
    assert_eq!(app.layout.right_sidebar_header.h, crate::theme::TOP_BAR_END);
    let info_tab = app
        .hits
        .right_sidebar
        .rect_of(&RightSidebarHit::Tab(RightPanelId::Info))
        .expect("Info tab in right sidebar top bar");
    let outline_tab = app
        .hits
        .right_sidebar
        .rect_of(&RightSidebarHit::Tab(RightPanelId::Outline))
        .expect("Outline tab in right sidebar top bar");
    let history_tab = app
        .hits
        .right_sidebar
        .rect_of(&RightSidebarHit::Tab(RightPanelId::History))
        .expect("History tab in right sidebar top bar");
    assert!(info_tab.y >= 0.0 && info_tab.bottom() <= crate::theme::TOP_BAR_END);
    assert!(outline_tab.right() <= btn.x);
    assert!(history_tab.right() <= btn.x);
    assert!(app.caption_controls().contains(&info_tab));
    assert!(app.caption_controls().contains(&outline_tab));
    assert!(app.caption_controls().contains(&history_tab));

    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn right_sidebar_tabs_switch_and_outline_collapses_and_jumps() {
    let (mut app, root) = wide_notebook_app("right-sidebar-outline");
    let note = root.join("大纲测试.md");
    let body = "\
# 顶层标题

开场段落。

## 第一节

段落 A。

### 子节 1.1

段落 B。

## 第二节

段落 C。
";
    std::fs::write(&note, body).unwrap();
    app.open_path(&note);
    app.panels.right_sidebar.visible = true;
    app.panels.right_sidebar.active = RightPanelId::Info;
    settle_sidebars(&mut app);

    // Click Outline tab -> switches active panel and persists panel id.
    let outline_tab = app
        .hits
        .right_sidebar
        .rect_of(&RightSidebarHit::Tab(RightPanelId::Outline))
        .expect("Outline tab hit");
    let (tx, ty) = rect_center(outline_tab);
    click_at(&mut app, tx, ty);
    settle_sidebars(&mut app);
    assert_eq!(app.panels.right_sidebar.active, RightPanelId::Outline);
    assert_eq!(
        app.state.right_sidebar_panel.as_deref(),
        Some(RightPanelId::Outline.id())
    );

    // All 4 headings should be visible, with toggles on index 0 (#) and 1 (##).
    for idx in 0..4 {
        assert!(
            app.hits
                .right_sidebar
                .rect_of(&RightSidebarHit::OutlineRow(idx))
                .is_some(),
            "expected outline row {idx}"
        );
    }
    let toggle_1 = app
        .hits
        .right_sidebar
        .rect_of(&RightSidebarHit::OutlineToggle(1))
        .expect("toggle chevron for section 1");
    assert!(
        app.hits
            .right_sidebar
            .rect_of(&RightSidebarHit::OutlineToggle(3))
            .is_none(),
        "leaf heading should not have a collapse toggle"
    );

    // Clicking toggle on index 1 hides child index 2 while keeping sibling index 3.
    let (cx, cy) = rect_center(toggle_1);
    click_at(&mut app, cx, cy);
    settle_sidebars(&mut app);
    assert!(
        app.hits
            .right_sidebar
            .rect_of(&RightSidebarHit::OutlineRow(2))
            .is_none(),
        "child heading should be hidden while parent is collapsed"
    );
    assert!(
        app.hits
            .right_sidebar
            .rect_of(&RightSidebarHit::OutlineRow(3))
            .is_some(),
        "sibling heading should remain visible"
    );

    // Clicking toggle again expands index 2 back.
    let toggle_1 = app
        .hits
        .right_sidebar
        .rect_of(&RightSidebarHit::OutlineToggle(1))
        .expect("toggle chevron stays visible when collapsed");
    let (cx, cy) = rect_center(toggle_1);
    click_at(&mut app, cx, cy);
    settle_sidebars(&mut app);
    assert!(
        app.hits
            .right_sidebar
            .rect_of(&RightSidebarHit::OutlineRow(2))
            .is_some(),
        "child heading should reappear after re-expanding"
    );

    // Clicking heading row 3 (`## 第二节`) moves the editor cursor to that heading's line.
    let row_3 = app
        .hits
        .right_sidebar
        .rect_of(&RightSidebarHit::OutlineRow(3))
        .expect("outline row 3");
    let (rx, ry) = rect_center(row_3);
    click_at(&mut app, rx, ry);
    settle_sidebars(&mut app);
    let cursor_line = app
        .editor
        .active()
        .map(|doc| doc.text().pos_to_line_col(doc.selection.head).0)
        .unwrap();
    let expected_line = app.active_document_headings()[3].line;
    assert_eq!(cursor_line, expected_line);

    // Document without headings renders empty outline cleanly.
    let plain = root.join("无标题.md");
    std::fs::write(&plain, "普通正文，没有任何标题。\n").unwrap();
    app.open_path(&plain);
    settle_sidebars(&mut app);
    assert!(
        app.hits
            .right_sidebar
            .rect_of(&RightSidebarHit::OutlineRow(0))
            .is_none()
    );

    // Switch to History tab -> syncs history inspector into right_sidebar_body.
    let history_tab = app
        .hits
        .right_sidebar
        .rect_of(&RightSidebarHit::Tab(RightPanelId::History))
        .expect("History tab hit");
    let (hx, hy) = rect_center(history_tab);
    click_at(&mut app, hx, hy);
    settle_sidebars(&mut app);
    assert_eq!(app.panels.right_sidebar.active, RightPanelId::History);
    assert!(app.history.inspector.panel.open);
    assert_eq!(
        app.history.inspector.panel.area,
        app.layout.right_sidebar_body
    );

    // Switch back to Info tab -> closes history inspector cleanly.
    let info_tab = app
        .hits
        .right_sidebar
        .rect_of(&RightSidebarHit::Tab(RightPanelId::Info))
        .expect("Info tab hit");
    let (ix, iy) = rect_center(info_tab);
    click_at(&mut app, ix, iy);
    settle_sidebars(&mut app);
    assert_eq!(app.panels.right_sidebar.active, RightPanelId::Info);
    assert!(!app.history.inspector.panel.open);

    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn terminal_moves_to_doc_more_menu_and_status_unseen_indicator() {
    use crate::app::StatusItem;
    use crate::app::hits::StatusHit;
    use crate::app::input::context_menu::{MenuCommand, MenuEntry};
    use crate::app::terminal::{self, TermTab};
    use plinth_config::StatusBarMode;

    let (mut app, root) = wide_notebook_app("right-sidebar-terminal-move");
    app.open_path(&root.join("薄荷.md"));

    // Hidden from `⋯` menu when terminal module is disabled.
    app.config.terminal_enabled = Some(false);
    let has_terminal_entry = |app: &App| {
        app.doc_more_menu_entries().iter().any(|entry| {
            matches!(
                entry,
                MenuEntry::Item(
                    MenuCommand::DesktopAction(Action::ToggleTerminalPanel),
                    true
                )
            )
        })
    };
    assert!(!has_terminal_entry(&app));

    // Exposed in `⋯` menu when terminal module is enabled.
    app.config.terminal_enabled = Some(true);
    assert!(has_terminal_entry(&app));

    // Test both Bar and Floating status bar modes.
    for mode in [StatusBarMode::Bar, StatusBarMode::Floating] {
        app.set_status_bar_mode(mode);
        app.terminal.open = false;
        app.terminal.height = terminal::DEFAULT_HEIGHT;
        app.terminal.tabs.clear();
        settle_sidebars(&mut app);
        assert!(
            app.hits
                .status
                .rect_of(&StatusHit::Item(StatusItem::Terminal))
                .is_none(),
            "no indicator without unseen output in {mode:?}"
        );

        let size = app.terminal_size();
        let mut tab = TermTab::new(1, size);
        tab.unseen = Some(false);
        app.terminal.tabs.push(tab);
        settle_sidebars(&mut app);
        let badge = app
            .hits
            .status
            .rect_of(&StatusHit::Item(StatusItem::Terminal))
            .expect("terminal unseen indicator should appear in status bar");
        let (bx, by) = rect_center(badge);
        click_at(&mut app, bx, by);
        settle_sidebars(&mut app);
        assert!(
            app.terminal.open,
            "clicking badge opens terminal in {mode:?}"
        );
        assert!(
            app.hits
                .status
                .rect_of(&StatusHit::Item(StatusItem::Terminal))
                .is_none(),
            "indicator clears while terminal is open in {mode:?}"
        );
    }

    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn history_panel_wheel_is_blocked_by_modal_and_tab_label_is_concise() {
    let (mut app, root) = wide_notebook_app("right-sidebar-modal-wheel");
    app.open_path(&root.join("薄荷.md"));
    app.panels.right_sidebar.visible = true;
    app.panels.right_sidebar.active = RightPanelId::History;
    settle_sidebars(&mut app);

    // Concise label without repeating Info.
    let label = RightPanelId::History.label();
    assert!(
        !label.contains("信息") && !label.contains("Info"),
        "got {label}"
    );

    // Simulate scrollable History panel under an open modal overlay (`settings.open`).
    let area = app.layout.right_sidebar_body;
    app.history.inspector.panel.open = true;
    app.history.inspector.panel.area = area;
    app.history.inspector.panel.list_area = area;
    app.history.inspector.panel.list_content_h = area.h + 240.0;
    app.history.inspector.panel.scroll = 0.0;
    let (mx, my) = rect_center(area);
    app.on_mouse_move(mx, my);
    app.settings.open = true;
    app.on_wheel(winit::event::MouseScrollDelta::LineDelta(0.0, -5.0));
    assert_eq!(app.history.inspector.panel.scroll, 0.0);

    // Closing the modal restores wheel scrolling on History panel via unified RightSidebar target.
    app.settings.open = false;
    app.on_wheel(winit::event::MouseScrollDelta::LineDelta(0.0, -5.0));
    assert!(app.history.inspector.panel.scroll > 0.0);

    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}
