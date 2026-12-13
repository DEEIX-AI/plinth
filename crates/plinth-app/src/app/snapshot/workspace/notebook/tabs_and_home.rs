use super::*;

#[test]
fn notebook_defaults_to_home_tab_and_returns_to_home_tab_on_last_doc_close() {
    let (mut app, root) = note_app("minc-default-home-tab");
    let mint = root.join("薄荷.md");
    paint(&mut app);

    // 1. Opening a workspace opens Home with adaptive single-doc breadcrumb & `+` new-tab button.
    assert!(app.library_shown());
    assert_eq!(app.editor.documents.len(), 1);
    assert_eq!(
        app.editor.active().and_then(|d| d.reading.as_ref()),
        Some(&plinth_editor::Reading::Library)
    );
    assert_eq!(app.hits.tabs.len(), 0);
    assert!(app.tabs.new_tab.w > 0.0);

    // 2. Opening a document replaces the Home tab in place.
    app.open_path(&mint);
    paint(&mut app);
    assert_eq!(app.editor.documents.len(), 1);
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&mint));
    assert!(!app.library_shown());

    // 3. Closing that last document tab returns to the Home tab (`Reading::Library`).
    app.close_tab(0);
    paint(&mut app);
    assert_eq!(app.editor.documents.len(), 1);
    assert_eq!(
        app.editor.active().and_then(|d| d.reading.as_ref()),
        Some(&plinth_editor::Reading::Library)
    );
    assert!(app.library_shown());
    assert_eq!(app.hits.tabs.len(), 0);
    assert!(app.tabs.new_tab.w > 0.0);

    // 4. Explicitly closing the sole Home tab closes it cleanly (Obsidian top tabs are removed), and reopening Home restores it.
    app.close_tab(0);
    paint(&mut app);
    assert!(app.editor.documents.is_empty());
    assert_eq!(app.panels.sidebar.navigation.files_tab, Rect::default());

    app.browse_library();
    assert_eq!(app.editor.documents.len(), 1);
    assert_eq!(
        app.editor.active().and_then(|d| d.reading.as_ref()),
        Some(&plinth_editor::Reading::Library)
    );
    assert!(app.library_shown());

    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn product_sidebar_places_workspace_switcher_above_search_trigger_and_opens_unified_picker() {
    let (mut app, root) = note_app("product-sidebar-layout");
    paint(&mut app);

    let nav = &app.panels.sidebar.navigation;
    assert_eq!(nav.files_tab, Rect::default());
    assert_eq!(nav.outline, Rect::default());
    assert_eq!(nav.new_note, Rect::default());
    assert_eq!(app.layout.sidebar_button.w, crate::theme::SIDEBAR_TRIGGER_W);
    assert!(nav.folder_menu.w > 0.0 && nav.folder_menu.y >= crate::theme::TOP_BAR_END);
    assert!(nav.new_menu.w > 0.0 && nav.new_menu.x > nav.folder_menu.right());
    assert!((nav.new_menu.y - nav.folder_menu.y).abs() < 0.5);
    assert!(nav.search.w > 0.0 && nav.search.y > nav.folder_menu.bottom());
    assert!(nav.explorer_bar.y > nav.search.bottom());
    assert!(app.layout.tree.y > nav.explorer_bar.bottom());
    assert!(
        nav.settings.w > 0.0
            && nav.settings.y >= nav.footer.y
            && nav.settings.x < nav.footer.x + 20.0
    );

    let open_sb_x = app.layout.sidebar_button.x;
    app.set_sidebar(false);
    app.panels.sidebar.motion = None;
    app.pointer.cursor_inside = true;
    app.on_mouse_move(open_sb_x + 8.0, 18.0);
    app.relayout();
    paint(&mut app);
    assert_eq!(app.layout.sidebar_button.x, open_sb_x);
    app.set_sidebar(true);
    app.panels.sidebar.motion = None;
    app.relayout();
    paint(&mut app);

    let nav = &app.panels.sidebar.navigation;
    let search = nav.search;
    press(&mut app, search);
    assert!(app.overlays.picker.open);
    assert!(app.overlays.picker.notebook.is_none());

    app.run_action(crate::keymap::Action::QuickOpen);
    assert!(!app.overlays.picker.open);
    app.run_action(crate::keymap::Action::QuickOpen);
    assert!(app.overlays.picker.open);
    assert!(app.overlays.picker.notebook.is_none());

    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn in_document_outline_toggles_left_toc_beside_prose_and_collapses_cleanly() {
    use crate::app::{OutlineMode, OutlineTarget};

    let (mut app, root) = note_app("in-doc-toc");
    let doc_path = root.join("toc-demo.md");
    std::fs::write(
        &doc_path,
        "# Top Heading\n\nBody paragraph.\n\n## Sub Section\n",
    )
    .unwrap();
    app.open_path(&doc_path);
    app.panels.outline.open = false;
    paint(&mut app);

    assert!(app.in_document_outline());
    assert_eq!(app.panels.sidebar.view, SidebarView::Files);
    let toggle = app.layout.doc_outline_toggle;
    assert!(toggle.w > 0.0 && toggle.h > 0.0);
    assert_eq!(app.layout.outline.w, 0.0);

    // 1. Clicking the toggle button opens the side-by-side TOC (wide window).
    press(&mut app, toggle);
    for _ in 0..40 {
        paint(&mut app);
        if app.panels.outline.items.len() >= 2 {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.panels.outline.open);
    assert!(!app.layout.outline_overlay);
    assert_eq!(app.panels.sidebar.view, SidebarView::Files);
    assert!(app.layout.outline.w > 0.0);
    assert!(app.layout.outline.x < app.layout.editor.x);

    let hit_rect = |app: &App, target: OutlineTarget| -> Rect {
        app.hits
            .outline
            .iter()
            .find(|(_, t)| *t == target)
            .unwrap_or_else(|| panic!("missing outline hit target {target:?}"))
            .0
    };

    // 2. Real pointer click on Backlinks / Outline tabs switches outline mode cleanly.
    let backlinks_tab = hit_rect(&app, OutlineTarget::Tab(OutlineMode::Backlinks));
    press(&mut app, backlinks_tab);
    paint(&mut app);
    assert_eq!(app.panels.outline.mode, OutlineMode::Backlinks);

    let outline_tab = hit_rect(&app, OutlineTarget::Tab(OutlineMode::Outline));
    press(&mut app, outline_tab);
    paint(&mut app);
    assert_eq!(app.panels.outline.mode, OutlineMode::Outline);

    // 3. Real pointer click on heading row jumps the editor cursor to `## Sub Section`.
    let row_rect = hit_rect(&app, OutlineTarget::Row(1));
    press(&mut app, row_rect);
    for _ in 0..3 {
        app.wait_for_markdown();
        paint(&mut app);
    }
    let doc = app.editor.active().unwrap();
    assert!(doc.text().pos_to_line_col(doc.selection.head).0 > 0);

    // 4. Real pointer click on `«` aligns pixel-for-pixel with `doc_outline_toggle` and collapses TOC.
    let close_rect = hit_rect(&app, OutlineTarget::Close);
    assert_eq!(close_rect, toggle);
    press(&mut app, close_rect);
    app.panels.outline.motion = Some((
        220.0,
        crate::app::animation::Clock::stopped(
            Duration::from_millis(200),
            Duration::from_millis(90),
        ),
    ));
    paint(&mut app);
    assert!(app.layout.outline.w > 10.0 && app.layout.outline.w < 120.0);
    assert!(
        app.panels
            .outline
            .heading_layout
            .as_ref()
            .expect("heading layout cached during collapse")
            .width
            >= 180.0
    );
    shoot(&mut app, "writing-outline-mid-collapse");

    app.panels.outline.motion = None;
    paint(&mut app);
    assert!(!app.panels.outline.open);
    assert_eq!(app.layout.outline.w, 0.0);
    assert_eq!(app.layout.doc_outline_toggle, close_rect);

    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn in_document_outline_uses_overlay_in_narrow_window_and_closes_on_click() {
    use crate::app::OutlineTarget;

    let (mut app, root) = note_app("in-doc-toc-overlay");
    let doc_path = root.join("narrow-toc.md");
    std::fs::write(&doc_path, "# Heading\n\nNarrow window prose.\n").unwrap();
    app.open_path(&doc_path);
    app.panels.outline.open = false;

    let renderer =
        Renderer::offscreen(800.0, 700.0, SCALE, app.palette.frame_bg, None, None).unwrap();
    app.frame.renderer = Some(renderer);
    app.relayout();
    paint(&mut app);

    assert!(app.in_document_outline());
    let editor_x_before = app.layout.editor.x;
    let editor_w_before = app.layout.editor.w;
    assert!(editor_w_before < 680.0);

    let toggle = app.layout.doc_outline_toggle;
    press(&mut app, toggle);
    paint(&mut app);

    assert!(app.panels.outline.open);
    assert!(app.layout.outline.w > 0.0);
    assert!(app.layout.outline_overlay);
    assert_eq!(app.layout.editor.x, editor_x_before);
    assert_eq!(app.layout.editor.w, editor_w_before);

    let close_rect = app
        .hits
        .outline
        .iter()
        .find(|(_, t)| *t == OutlineTarget::Close)
        .expect("close button hit")
        .0;
    press(&mut app, close_rect);
    paint(&mut app);
    assert!(!app.panels.outline.open);
    assert_eq!(app.layout.outline.w, 0.0);
    assert!(!app.layout.outline_overlay);

    // Re-open overlay and click outside on the editor canvas -> auto-collapses overlay.
    let reopen_toggle = app.layout.doc_outline_toggle;
    press(&mut app, reopen_toggle);
    paint(&mut app);
    assert!(app.panels.outline.open && app.layout.outline_overlay);
    let outside_rect = Rect::new(
        app.layout.outline.right() + 24.0,
        app.layout.editor.y + 80.0,
        20.0,
        20.0,
    );
    assert!(app.layout.editor.contains(outside_rect.x, outside_rect.y));
    assert!(!app.layout.outline.contains(outside_rect.x, outside_rect.y));
    press(&mut app, outside_rect);
    paint(&mut app);
    assert!(!app.panels.outline.open);
    assert_eq!(app.layout.outline.w, 0.0);

    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn writing_card_floats_editor_and_supports_two_tab_styles() {
    let (mut app, root) = note_app("writing-card-tabs");
    let mint = root.join("薄荷.md");
    let recipes = root.join("Recipes");
    let tea = recipes.join("茶.md");
    app.open_path(&mint);
    app.set_note_pinned(&recipes, true);
    app.set_note_pinned(&mint, true);
    app.relayout();
    paint(&mut app);

    // Single document: the floating card starts below the top margin and hosts the breadcrumb row.
    let card = app.layout.card;
    assert!(card.w > 0.0 && card.h > 0.0);
    assert_eq!(card.y, crate::theme::CARD_MARGIN);
    assert_eq!(app.layout.card_radius, crate::theme::RADIUS_ISLAND);
    assert!(card.right() <= app.layout.window.right() - crate::theme::CARD_MARGIN + 0.5);
    assert!(app.layout.top_bar.y >= card.y && app.layout.editor.y >= app.layout.top_bar.bottom());
    shoot(&mut app, "writing-card-single");
    app.config.status_bar_mode = Some(plinth_config::StatusBarMode::Floating);
    app.relayout();
    paint(&mut app);
    shoot(&mut app, "writing-card-floating-status");
    app.config.status_bar_mode = None;
    app.relayout();
    paint(&mut app);

    // Closing sidebar in single-file mode expands the card cleanly to the window edges and
    // auto-hides the top-left 3 tools unless hovering the top-left hot zone.
    app.set_sidebar(false);
    app.panels.sidebar.motion = None;
    app.pointer.cursor_inside = false;
    app.relayout();
    paint(&mut app);
    assert_eq!(app.layout.card.y, 0.0);
    assert_eq!(app.layout.card_radius, 0.0);
    assert_eq!(app.layout.top_bar.y, 0.0);
    assert_eq!(app.layout.sidebar_button.w, 0.0);
    assert_eq!(app.layout.tabs.x, app.layout.sidebar_button.x);
    assert_eq!(app.hits.workspace_history, [Rect::default(); 2]);
    shoot(&mut app, "writing-card-single-closed");

    // Hovering the center/right of the top bar must NOT reveal the top-left tools.
    app.pointer.cursor_inside = true;
    app.on_mouse_move(420.0, 18.0);
    app.relayout();
    paint(&mut app);
    assert_eq!(app.layout.sidebar_button.w, 0.0);
    assert_eq!(app.hits.workspace_history, [Rect::default(); 2]);

    // Hovering the top-left corner reveals `[ ◧ ] [ ← ] [ → ]`.
    let sb_x = app.layout.sidebar_button.x;
    app.on_mouse_move(sb_x + 12.0, 18.0);
    app.relayout();
    paint(&mut app);
    assert_eq!(app.layout.sidebar_button.w, crate::theme::SIDEBAR_TRIGGER_W);
    assert!(app.layout.tabs.x > app.layout.sidebar_button.right());
    assert!(app.hits.workspace_history[0].w > 0.0);
    shoot(&mut app, "writing-card-single-closed-hover");

    // Moving horizontally out of the top-left zone into header middle hides them again.
    app.on_mouse_move(420.0, 18.0);
    app.relayout();
    paint(&mut app);
    assert_eq!(app.layout.sidebar_button.w, 0.0);
    assert_eq!(app.hits.workspace_history, [Rect::default(); 2]);
    app.cursor_left();

    // StatusBarMode::Bar embeds seamlessly at the bottom of the floating writing card.
    app.set_sidebar(true);
    app.panels.sidebar.motion = None;
    app.config.status_bar_mode = Some(plinth_config::StatusBarMode::Bar);
    app.relayout();
    paint(&mut app);
    assert!((app.layout.status.bottom() - app.layout.card.bottom()).abs() < 0.5);
    assert!(app.layout.editor.bottom() <= app.layout.status.y + 0.5);
    shoot(&mut app, "writing-card-status-bar");
    app.config.status_bar_mode = None;
    app.relayout();
    paint(&mut app);

    app.config.ui_tab_bar_mode = Some(plinth_config::TabBarMode::Always);
    app.new_tab();
    app.open_path(&tea);
    app.relayout();
    paint(&mut app);
    // Main editor header renders ONLY the active document filename (no folder crumb hits).
    assert_eq!(
        crate::view::writing_breadcrumb_labels(&app),
        vec![("茶".to_owned(), None)]
    );
    assert!(app.hits.crumbs.is_empty());
    let vh = app.layout.view_header;
    app.on_mouse_move(vh.x + 80.0, vh.y + vh.h * 0.5);
    assert_eq!(app.pointer.hover, Hover::None);

    for (style, name) in [
        (plinth_config::TabStyle::Joined, "writing-card-joined"),
        (plinth_config::TabStyle::Pill, "writing-card-pill"),
    ] {
        app.config.ui_tab_style = Some(style);
        app.relayout();
        paint(&mut app);
        assert!(app.tab_strip_shown());
        assert!(app.hits.tabs.len() >= 2);
        let card = app.layout.card;
        let tabs = app.layout.tabs;
        assert!(tabs.bottom() <= card.y + 0.5);
        let sb_cy = app.layout.sidebar_button.y + app.layout.sidebar_button.h * 0.5;
        let tab = app.hits.tabs[0].tab;
        let tab_cy = tab.y + tab.h * 0.5;
        assert!(
            (tab_cy - sb_cy).abs() <= 0.5,
            "{name}: tab_cy={tab_cy} vs sidebar_button_cy={sb_cy}"
        );
        assert!(
            (tab.x - card.x).abs() <= 0.5,
            "{name}: tab0.x={} vs card.x={}",
            tab.x,
            card.x
        );
        if style == plinth_config::TabStyle::Pill {
            assert!(
                card.y - tab.bottom() >= 6.0,
                "{name}: expected breathing gap between pill tabs and card (card.y={}, tab.bottom={})",
                card.y,
                tab.bottom()
            );
        }
        assert!(app.layout.view_header.y >= card.y);
        shoot(&mut app, name);

        let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
        let w = image.width as usize;
        let sample = |lx: f32, ly: f32| {
            let px = (lx * SCALE).round() as usize;
            let py = (ly * SCALE).round() as usize;
            image.pixels[py * w + px]
        };
        let luma = |argb: u32| (argb >> 8) & 0xff;
        let side_bg = crate::view::workspace_sidebar_bg(&app);
        let side_luma = ((side_bg.g.clamp(0.0, 1.0) * 255.0 + 0.5) as u32) & 0xff;
        let card_bg = app.palette.editor_bg;
        let want_paper = 0xff00_0000
            | ((card_bg.r.clamp(0.0, 1.0) * 255.0 + 0.5) as u32) << 16
            | ((card_bg.g.clamp(0.0, 1.0) * 255.0 + 0.5) as u32) << 8
            | ((card_bg.b.clamp(0.0, 1.0) * 255.0 + 0.5) as u32);
        // All 4 rounded corners keep pure paper interior (no corner shadow blocks).
        for &(lx, ly) in &[
            (card.x + 3.5, card.y + 3.5),
            (card.right() - 3.5, card.y + 3.5),
            (card.right() - 3.5, card.bottom() - 3.5),
            (card.x + 3.5, card.bottom() - 3.5),
        ] {
            assert_eq!(
                sample(lx, ly),
                want_paper,
                "{name}: corner interior darkened at ({lx}, {ly})"
            );
        }
        // Bright whisper-light shell with gentle balanced 4-side feather shadows.
        assert!(
            luma(want_paper) >= side_luma + 3,
            "{name}: expected shell-to-card luma contrast >= 3 (paper={}, shell={side_luma})",
            luma(want_paper)
        );
        let left_shadow = luma(sample(card.x - 1.5, card.y + card.h * 0.5));
        let right_shadow = luma(sample(card.right() + 1.5, card.y + card.h * 0.5));
        let bottom_shadow = luma(sample(card.x + card.w * 0.5, card.bottom() + 1.5));
        assert!(
            left_shadow < side_luma,
            "{name}: left={left_shadow}, side={side_luma}"
        );
        assert!(
            right_shadow < side_luma,
            "{name}: right={right_shadow}, side={side_luma}"
        );
        assert!(
            bottom_shadow < side_luma,
            "{name}: bottom={bottom_shadow}, side={side_luma}"
        );
        if style == plinth_config::TabStyle::Joined {
            let active_tab = app
                .hits
                .tabs
                .iter()
                .find(|h| Some(h.index) == app.editor.active)
                .unwrap()
                .tab;
            let top_shadow = luma(sample(
                active_tab.x + active_tab.w * 0.5,
                active_tab.y - 1.5,
            ));
            assert!(
                top_shadow < side_luma,
                "{name}: joined top={top_shadow}, side={side_luma}"
            );
            assert!(
                top_shadow.abs_diff(bottom_shadow) <= 6,
                "{name}: top={top_shadow} vs bottom={bottom_shadow} unbalanced"
            );
        } else {
            let top_shadow = luma(sample(card.x + card.w * 0.5, card.y - 1.5));
            assert!(
                top_shadow < side_luma,
                "{name}: top={top_shadow}, side={side_luma}"
            );
            assert!(
                top_shadow.abs_diff(bottom_shadow) <= 10,
                "{name}: top={top_shadow} vs bottom={bottom_shadow} unbalanced"
            );
        }
    }

    // Joined style with Tab 0 active: flush-left straight edge + rounded top-left tab corner.
    app.config.ui_tab_style = Some(plinth_config::TabStyle::Joined);
    app.activate_tab(0);
    app.relayout();
    paint(&mut app);
    shoot(&mut app, "writing-card-joined-first-tab");
    {
        let card = app.layout.card;
        let tab0 = app.hits.tabs[0].tab;
        assert!((tab0.x - card.x).abs() <= 0.5);
        let card_bg = app.palette.editor_bg;
        let want_paper = 0xff00_0000
            | ((card_bg.r.clamp(0.0, 1.0) * 255.0 + 0.5) as u32) << 16
            | ((card_bg.g.clamp(0.0, 1.0) * 255.0 + 0.5) as u32) << 8
            | ((card_bg.b.clamp(0.0, 1.0) * 255.0 + 0.5) as u32);
        let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
        let w = image.width as usize;
        let sample = |lx: f32, ly: f32| {
            let px = (lx * SCALE).round() as usize;
            let py = (ly * SCALE).round() as usize;
            image.pixels[py * w + px]
        };
        let luma = |argb: u32| (argb >> 8) & 0xff;
        assert_eq!(sample(card.x + 1.5, card.y + 1.5), want_paper);
        assert_ne!(sample(tab0.x + 0.5, tab0.y + 0.5), want_paper);
        assert!(
            luma(sample(card.x - 0.5, card.y)).abs_diff(luma(sample(card.x - 0.5, card.y + 40.0)))
                <= 1
        );
    }

    // StatusBarMode::Bar embeds seamlessly inside the bottom of the rounded editor card.
    app.config.status_bar_mode = Some(plinth_config::StatusBarMode::Bar);
    app.config.ui_tab_style = Some(plinth_config::TabStyle::Joined);
    app.relayout();
    paint(&mut app);
    shoot(&mut app, "writing-card-bar-status");
    let bar = app.layout.status;
    let bar_card = app.layout.card;
    assert_eq!(bar.x, bar_card.x);
    assert_eq!(bar.w, bar_card.w);
    assert_eq!(
        bar.bottom(),
        app.layout.window.bottom() - crate::theme::CARD_MARGIN
    );
    assert_eq!(bar.bottom(), bar_card.bottom());
    assert!(app.layout.editor.bottom() <= bar.y + 0.5);
    {
        let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
        let w = image.width as usize;
        let sample = |lx: f32, ly: f32| {
            let px = (lx * SCALE).round() as usize;
            let py = (ly * SCALE).round() as usize;
            image.pixels[py * w + px]
        };
        let luma = |argb: u32| (argb >> 8) & 0xff;
        let side_bg = crate::view::workspace_sidebar_bg(&app);
        let side_luma = ((side_bg.g.clamp(0.0, 1.0) * 255.0 + 0.5) as u32) & 0xff;
        let sb_bg = app.palette.editor_bg;
        let want_bar = 0xff00_0000
            | ((sb_bg.r.clamp(0.0, 1.0) * 255.0 + 0.5) as u32) << 16
            | ((sb_bg.g.clamp(0.0, 1.0) * 255.0 + 0.5) as u32) << 8
            | ((sb_bg.b.clamp(0.0, 1.0) * 255.0 + 0.5) as u32);
        assert_eq!(sample(bar.x + 4.0, bar.y + 4.0), want_bar);
        assert!(sample(bar.x + 0.5, bar.bottom() - 0.5) != want_bar);
        assert!(luma(sample(bar.x - 1.5, bar.y + bar.h * 0.5)) < side_luma);
    }

    // Partial damage over a card corner matches a full redraw bit-for-bit.
    let card = app.layout.card;
    paint(&mut app);
    let full = app
        .frame
        .renderer
        .as_ref()
        .unwrap()
        .image()
        .unwrap()
        .pixels
        .clone();
    {
        let mut renderer = app.frame.renderer.take().unwrap();
        renderer.damage_next_frame(plinth_render::Rect::new(
            card.x - 16.0,
            card.bottom() - 24.0,
            48.0,
            32.0,
        ));
        app.declare_base(&mut renderer);
        renderer.draw(|frame| view::draw(&mut app, frame));
        let partial = renderer.image().unwrap().pixels.clone();
        assert_eq!(partial, full);
        app.frame.renderer = Some(renderer);
    }

    // Narrow window (< 720 px) auto-collapses docked sidebar; hovering does nothing, while clicking `[ ◧ ]` opens the floating rounded sheet.
    app.config.status_bar_mode = None;
    app.config.ui_tab_style = Some(plinth_config::TabStyle::Pill);
    app.frame.renderer =
        Some(Renderer::offscreen(560.0, 820.0, SCALE, app.palette.frame_bg, None, None).unwrap());
    app.relayout();
    app.panels.sidebar.motion = None;
    assert!(!app.panels.sidebar.visible);
    assert!(!app.panels.sidebar.peek);
    app.on_mouse_move(4.0, app.layout.top_bar.bottom() + 40.0);
    assert!(!app.panels.sidebar.peek);

    let sb = app.layout.sidebar_button;
    click(&mut app, (sb.x + sb.w * 0.5, sb.y + sb.h * 0.5));
    assert!(app.panels.sidebar.peek);
    paint(&mut app);
    shoot(&mut app, "writing-card-sidebar-peek");
    {
        let sheet = app.layout.sidebar;
        assert!(sheet.x >= crate::theme::CARD_MARGIN - 0.5);
        assert!(sheet.y >= app.layout.sidebar_button.bottom() + 4.0);
        let folder_menu = app.panels.sidebar.navigation.folder_menu;
        let footer = app.panels.sidebar.navigation.footer;
        assert!(folder_menu.y >= sheet.y + 8.0);
        {
            let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
            let w = image.width as usize;
            let sample = |lx: f32, ly: f32| {
                let px = (lx * SCALE).round() as usize;
                let py = (ly * SCALE).round() as usize;
                image.pixels[py * w + px]
            };
            let side_bg = crate::view::workspace_sidebar_bg(&app);
            let want_sheet = 0xff00_0000
                | ((side_bg.r.clamp(0.0, 1.0) * 255.0 + 0.5) as u32) << 16
                | ((side_bg.g.clamp(0.0, 1.0) * 255.0 + 0.5) as u32) << 8
                | ((side_bg.b.clamp(0.0, 1.0) * 255.0 + 0.5) as u32);
            // Empty interior inside the floating sheet renders pure sheet fill (zero editor bleed-through).
            assert_eq!(sample(sheet.right() - 24.0, footer.y - 24.0), want_sheet);
        }
        // Hovering over the floating peek sheet's header hits FolderMenu instead of underlying editor.
        app.on_mouse_move(folder_menu.x + 16.0, folder_menu.y + folder_menu.h * 0.5);
        assert_eq!(
            app.pointer.hover,
            Hover::NotebookNav(crate::app::workspace::notebook::SidebarTarget::FolderMenu)
        );
        // Hovering empty padding inside the floating sheet does not hit underlying controls.
        app.on_mouse_move(sheet.right() - 12.0, footer.y - 24.0);
        assert_eq!(app.pointer.hover, Hover::None);
        // Clicking workspace switcher on the peek sheet opens the workspace menu instead of hitting underlying header/editor.
        click(
            &mut app,
            (folder_menu.x + 16.0, folder_menu.y + folder_menu.h * 0.5),
        );
        assert!(matches!(
            app.overlays.context_menu.as_ref().map(|m| &m.target),
            Some(crate::app::input::context_menu::MenuTarget::NotebookWorkspaces { .. })
        ));
        app.overlays.context_menu = None;
        // Pressing Escape dismisses the sheet cleanly.
        let esc = crate::app::input::keyboard::KeyPress {
            state: winit::event::ElementState::Pressed,
            logical_key: winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape),
            physical_key: winit::keyboard::PhysicalKey::Unidentified(
                winit::keyboard::NativeKeyCode::Unidentified,
            ),
            location: winit::keyboard::KeyLocation::Standard,
            text: None,
            repeat: false,
        };
        app.on_key_press(&esc, "", None);
        assert!(!app.panels.sidebar.peek);
    }

    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn writing_sidebar_sections_collapse_pin_folder_and_open_new_menu() {
    use crate::app::input::context_menu::{MenuCommand, MenuTarget};
    use crate::app::workspace::notebook::SidebarSection;

    let (mut app, root) = note_app("writing-sidebar-sections");
    let mint = root.join("薄荷.md");
    let recipes = root.join("Recipes");
    let tea = recipes.join("茶.md");
    app.set_note_pinned(&recipes, true);
    app.set_note_pinned(&mint, true);
    app.open_path(&tea);
    paint(&mut app);

    let sections = &app.panels.sidebar.navigation.sections;
    assert_eq!(sections.len(), 1);
    assert_eq!(sections[0].1, SidebarSection::Pinned);
    let pinned_items = &app.panels.sidebar.navigation.pinned_items;
    assert_eq!(pinned_items.len(), 2);
    assert!(pinned_items[0].2 && pinned_items[0].1 == recipes);
    assert!(!pinned_items[1].2 && pinned_items[1].1 == mint);
    let folder_row = pinned_items[0].0;
    assert!(
        app.editor
            .workspace
            .as_ref()
            .unwrap()
            .rows()
            .iter()
            .any(|e| e.path == recipes && e.pinned)
    );
    assert!(app.tree_menu_entries(Some(&recipes)).iter().any(|entry| {
        matches!(
            entry,
            crate::app::input::context_menu::MenuEntry::Item(MenuCommand::TreePinNote(false), true)
        )
    }));

    // Clicking a pinned folder reveals and selects it in the Documents tree.
    press(&mut app, folder_row);
    paint(&mut app);
    assert_eq!(
        app.editor
            .workspace
            .as_ref()
            .and_then(|ws| ws.selected_entry())
            .map(|e| e.path.as_path()),
        Some(recipes.as_path())
    );

    // Clicking a pinned note switches active document to that note.
    let note_row = app.panels.sidebar.navigation.pinned_items[1].0;
    press(&mut app, note_row);
    paint(&mut app);
    assert_eq!(
        app.editor.active().and_then(|d| d.path.as_ref()),
        Some(&mint)
    );

    // Clicking the Pinned section heading collapses and expands it.
    let pinned_head = app.panels.sidebar.navigation.sections[0].0;
    press(&mut app, pinned_head);
    paint(&mut app);
    assert!(app.panels.sidebar.navigation.pinned_items.is_empty());
    assert_eq!(app.panels.sidebar.navigation.sections.len(), 1);
    press(&mut app, pinned_head);
    paint(&mut app);
    assert_eq!(app.panels.sidebar.navigation.pinned_items.len(), 2);

    // Clicking the Documents heading collapses and restores the file tree height.
    let docs_head = app.panels.sidebar.navigation.explorer_bar;
    assert!(app.layout.tree.h > 0.0);
    press(&mut app, docs_head);
    paint(&mut app);
    assert_eq!(app.layout.tree.h, 0.0);
    press(&mut app, docs_head);
    paint(&mut app);
    assert!(app.layout.tree.h > 0.0);

    // Clicking the compose button in the sidebar header opens the downward SidebarNew popup menu.
    let new_menu = app.panels.sidebar.navigation.new_menu;
    press(&mut app, new_menu);
    paint(&mut app);
    let menu = app
        .overlays
        .context_menu
        .as_ref()
        .expect("SidebarNew menu open");
    assert_eq!(menu.target, MenuTarget::SidebarNew);
    let popup_rect = menu.popup.as_ref().unwrap().levels[0].rect;
    assert!(popup_rect.y >= new_menu.bottom() - 2.0);

    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn workspace_switcher_shows_clean_sections_friendly_names_and_kind_icons() {
    use crate::app::input::context_menu::{
        MenuCommand, MenuEntry, MenuIcon, MenuTarget, PopupRow, WorkspaceMenuIcon,
    };

    let (mut app, root) = note_app("ws-switcher-sections");
    let parent = root.parent().unwrap();
    let cloud_dir = parent.join("OneDrive").join("CloudNotes");
    let local_dir = parent.join("LocalVault");
    std::fs::create_dir_all(&cloud_dir).unwrap();
    std::fs::create_dir_all(&local_dir).unwrap();

    app.workspaces
        .upsert_managed(plinth_config::WorkspaceEntry {
            id: "personal".to_owned(),
            name: "Personal Space".to_owned(),
            path: root.clone(),
            kind: plinth_config::WorkspaceKind::Managed,
            pinned_files: Vec::new(),
            last_opened: 1,
        });
    app.state.notebook_workspaces.push(cloud_dir.clone());
    app.state.notebook_workspaces.push(local_dir.clone());
    paint(&mut app);

    let trigger = app.panels.sidebar.navigation.folder_menu;
    press(&mut app, trigger);
    paint(&mut app);

    let menu = app
        .overlays
        .context_menu
        .as_ref()
        .expect("workspace switcher menu open");
    assert_eq!(
        menu.target,
        MenuTarget::NotebookWorkspaces {
            roots: vec![root.clone(), cloud_dir.clone(), local_dir.clone()],
        }
    );
    assert_eq!(
        menu.entries,
        vec![
            MenuEntry::Item(MenuCommand::SwitchNotebookWorkspace(0), true),
            MenuEntry::Item(MenuCommand::SwitchNotebookWorkspace(1), true),
            MenuEntry::Item(MenuCommand::SwitchNotebookWorkspace(2), true),
            MenuEntry::Item(MenuCommand::AddNotebookWorkspace, true),
            MenuEntry::Separator,
            MenuEntry::Item(MenuCommand::Reveal, true),
            MenuEntry::Separator,
            MenuEntry::Item(MenuCommand::NewManagedWorkspace, true),
            MenuEntry::Item(MenuCommand::ManageWorkspaces, true),
        ]
    );

    let popup = menu.popup.as_ref().expect("popup rendered");
    let rows = &popup.levels[0].rows;
    assert!(
        !rows
            .iter()
            .any(|row| matches!(row, PopupRow::Heading(_) | PopupRow::Submenu { .. }))
    );

    match &rows[0] {
        PopupRow::Item {
            label,
            icon,
            checked,
            ..
        } => {
            assert_eq!(label.title, "Personal Space");
            assert_eq!(label.detail, None);
            assert!(*checked);
            assert_eq!(
                *icon,
                Some(MenuIcon::Workspace {
                    kind: WorkspaceMenuIcon::Builtin,
                    pinned: false,
                })
            );
        }
        other => panic!("unexpected row 0: {other:?}"),
    }
    match &rows[1] {
        PopupRow::Item {
            label,
            icon,
            checked,
            ..
        } => {
            assert_eq!(label.title, "CloudNotes");
            assert_eq!(label.detail, None);
            assert!(!*checked);
            assert_eq!(
                *icon,
                Some(MenuIcon::Workspace {
                    kind: WorkspaceMenuIcon::Cloud,
                    pinned: false,
                })
            );
        }
        other => panic!("unexpected row 1: {other:?}"),
    }
    match &rows[2] {
        PopupRow::Item {
            label,
            icon,
            checked,
            ..
        } => {
            assert_eq!(label.title, "LocalVault");
            assert_eq!(label.detail, None);
            assert!(!*checked);
            assert_eq!(
                *icon,
                Some(MenuIcon::Workspace {
                    kind: WorkspaceMenuIcon::Local,
                    pinned: false,
                })
            );
        }
        other => panic!("unexpected row 2: {other:?}"),
    }
    assert!(matches!(
        &rows[3],
        PopupRow::Item {
            icon: Some(MenuIcon::Anchor(crate::icons::LucideIcon::FolderPlus)),
            ..
        }
    ));
    assert!(matches!(
        &rows[5],
        PopupRow::Item {
            icon: Some(MenuIcon::Anchor(crate::icons::LucideIcon::Folder)),
            ..
        }
    ));
    assert!(matches!(
        &rows[7],
        PopupRow::Item {
            icon: Some(MenuIcon::Anchor(crate::icons::LucideIcon::Plus)),
            ..
        }
    ));
    assert!(matches!(
        &rows[8],
        PopupRow::Item {
            icon: Some(MenuIcon::Anchor(crate::icons::LucideIcon::Settings)),
            ..
        }
    ));

    let _ = std::fs::remove_dir_all(parent);
}

#[test]
fn workspace_switcher_sorts_pinned_first_and_right_click_manages_item() {
    use crate::app::input::context_menu::{
        MenuCommand, MenuIcon, MenuTarget, PopupRow, WorkspaceMenuIcon,
    };

    let (mut app, root) = note_app("ws-switcher-context");
    let parent = root.parent().unwrap();
    let alpha_dir = parent.join("AlphaVault");
    let beta_dir = parent.join("BetaVault");
    let keep_file = beta_dir.join("keep.md");
    std::fs::create_dir_all(&alpha_dir).unwrap();
    std::fs::create_dir_all(&beta_dir).unwrap();
    std::fs::write(&keep_file, "# Keep\n").unwrap();

    app.state.notebook_workspaces.push(alpha_dir.clone());
    app.state.notebook_workspaces.push(beta_dir.clone());
    paint(&mut app);

    // 1. Right-click active workspace row -> Hide from List must be disabled.
    let trigger = app.panels.sidebar.navigation.folder_menu;
    press(&mut app, trigger);
    paint(&mut app);
    let active_rect = app
        .overlays
        .context_menu
        .as_ref()
        .unwrap()
        .popup
        .as_ref()
        .unwrap()
        .levels[0]
        .row_rects[0];
    right_click(
        &mut app,
        (
            active_rect.x + active_rect.w / 2.0,
            active_rect.y + active_rect.h / 2.0,
        ),
    );
    assert_eq!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(&MenuTarget::NotebookWorkspaceItem(root.clone()))
    );
    assert_eq!(
        menu_commands(&app),
        vec![
            (MenuCommand::WorkspacePinToggle, true),
            (MenuCommand::OpenInNewWindow, true),
            (MenuCommand::Reveal, true),
            (MenuCommand::CopyPath, true),
            (MenuCommand::WorkspaceHideFromList, false),
        ]
    );
    app.dismiss_popup();

    // 2. Right-click inactive workspace row (`BetaVault`) and pin it.
    press(&mut app, trigger);
    paint(&mut app);
    let beta_rect = app
        .overlays
        .context_menu
        .as_ref()
        .unwrap()
        .popup
        .as_ref()
        .unwrap()
        .levels[0]
        .row_rects[2];
    right_click(
        &mut app,
        (
            beta_rect.x + beta_rect.w / 2.0,
            beta_rect.y + beta_rect.h / 2.0,
        ),
    );
    assert_eq!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(&MenuTarget::NotebookWorkspaceItem(beta_dir.clone()))
    );
    assert_eq!(
        menu_commands(&app),
        vec![
            (MenuCommand::WorkspacePinToggle, true),
            (MenuCommand::OpenInNewWindow, true),
            (MenuCommand::Reveal, true),
            (MenuCommand::CopyPath, true),
            (MenuCommand::WorkspaceHideFromList, true),
        ]
    );

    app.run_menu_command(MenuCommand::WorkspacePinToggle);
    assert!(app.state.is_folder_pinned(&beta_dir));

    // 3. Reopening the switcher shows pinned `BetaVault` first with a Pin badge, while active `root` remains checked.
    press(&mut app, trigger);
    paint(&mut app);
    let menu = app.overlays.context_menu.as_ref().unwrap();
    assert_eq!(
        menu.target,
        MenuTarget::NotebookWorkspaces {
            roots: vec![beta_dir.clone(), root.clone(), alpha_dir.clone()],
        }
    );
    let rows = &menu.popup.as_ref().unwrap().levels[0].rows;
    assert!(matches!(
        &rows[0],
        PopupRow::Item {
            checked: false,
            icon: Some(MenuIcon::Workspace {
                kind: WorkspaceMenuIcon::Local,
                pinned: true,
            }),
            ..
        }
    ));
    assert!(matches!(
        &rows[1],
        PopupRow::Item {
            checked: true,
            icon: Some(MenuIcon::Workspace {
                kind: WorkspaceMenuIcon::Local,
                pinned: false,
            }),
            ..
        }
    ));

    // 4. Right-click pinned `BetaVault` -> label is Unpin; Hide from List removes it from the switcher without touching disk files.
    let pinned_rect = menu.popup.as_ref().unwrap().levels[0].row_rects[0];
    right_click(
        &mut app,
        (
            pinned_rect.x + pinned_rect.w / 2.0,
            pinned_rect.y + pinned_rect.h / 2.0,
        ),
    );
    assert_eq!(
        app.menu_label(MenuCommand::WorkspacePinToggle).title,
        plinth_i18n::t!("workspace-unpin")
    );
    app.run_menu_command(MenuCommand::WorkspaceHideFromList);
    assert!(!app.state.is_folder_pinned(&beta_dir));
    assert!(!app.state.notebook_workspaces.contains(&beta_dir));
    assert!(keep_file.is_file());

    press(&mut app, trigger);
    assert_eq!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(&MenuTarget::NotebookWorkspaces {
            roots: vec![root.clone(), alpha_dir.clone()],
        })
    );

    let _ = std::fs::remove_dir_all(parent);
}
