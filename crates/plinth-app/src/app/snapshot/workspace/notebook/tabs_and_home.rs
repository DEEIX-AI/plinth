use super::*;

#[test]
fn auto_save_defaults_on_and_tabs_and_status_behave_as_configured() {
    use plinth_config::AutoSave;

    let (mut app, root) = note_app("minc-autosave-tabs-status");
    let mint = root.join("薄荷.md");
    let tea = root.join("Recipes/茶.md");

    // Auto-Save defaults to AfterDelay (index 2).
    assert_eq!(app.effective_auto_save(), AutoSave::AfterDelay);
    assert_eq!(app.segmented_index(crate::layout::Setting::AutoSave), 2);
    app.open_path(&mint);
    paint(&mut app);
    assert!(!app.tab_strip_shown());
    assert_eq!(app.hits.tabs.len(), 0);
    assert!(app.tabs.new_tab.w > 0.0);

    // Navigating to another file replaces the active clean tab in place.
    app.open_path(&tea);
    paint(&mut app);
    assert_eq!(app.editor.documents.len(), 1);
    assert_eq!(app.hits.tabs.len(), 0);
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&tea));

    // Clicking `+` opens a second empty New Tab without creating a file on disk,
    // and opening another file switches inside that new tab while keeping tab 1 intact.
    app.new_tab();
    paint(&mut app);
    assert_eq!(app.editor.documents.len(), 2);
    assert_eq!(
        app.editor.active().unwrap().reading,
        Some(plinth_editor::Reading::NewTab)
    );
    app.open_path(&mint);
    paint(&mut app);
    assert_eq!(app.editor.documents.len(), 2);
    assert_eq!(app.hits.tabs.len(), 2);
    assert_eq!(app.editor.documents[0].path.as_ref(), Some(&tea));
    assert_eq!(app.editor.documents[1].path.as_ref(), Some(&mint));

    app.set_segmented_choice(crate::layout::Setting::AutoSave, 0);
    assert_eq!(app.config.auto_save, Some(AutoSave::Off));
    assert_eq!(app.effective_auto_save(), AutoSave::Off);
    assert_eq!(app.segmented_index(crate::layout::Setting::AutoSave), 0);

    app.set_segmented_choice(crate::layout::Setting::AutoSave, 2);
    assert_eq!(app.config.auto_save, Some(AutoSave::AfterDelay));
    assert_eq!(app.segmented_index(crate::layout::Setting::AutoSave), 2);

    // Status state reflects Editing (auto-save ON), Unsaved (auto-save OFF), and Saved notice.
    app.run(Command::Insert("hello ".into()));
    paint(&mut app);
    assert!(app.editor.active().unwrap().is_dirty());
    app.save_active();
    app.wait_for_saves();
    paint(&mut app);
    let doc_id = app.editor.active().unwrap().id;
    assert!(app.saved_notice_visible(doc_id));
    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
}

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

    // 4. Explicitly closing the sole Home tab closes it cleanly, and clicking the Files view tab recreates it.
    app.close_tab(0);
    paint(&mut app);
    assert!(app.editor.documents.is_empty());

    let files_tab = app.panels.sidebar.navigation.files_tab;
    press(&mut app, files_tab);
    assert_eq!(app.editor.documents.len(), 1);
    assert_eq!(
        app.editor.active().and_then(|d| d.reading.as_ref()),
        Some(&plinth_editor::Reading::Library)
    );
    assert!(app.library_shown());

    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn notebook_sidebar_focus_ring_requires_second_click_and_trims_guides() {
    let to_u32 = |c: Color| {
        let ch = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
        0xff00_0000 | (ch(c.r) << 16) | (ch(c.g) << 8) | ch(c.b)
    };

    for dark in [false, true] {
        let dir = sample_folder(if dark {
            "minc-focus-ring-dark"
        } else {
            "minc-focus-ring-light"
        });
        let root = dir.join("Notebook");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("alpha.md"), "# Alpha\n\nBody.\n").unwrap();
        std::fs::write(root.join("beta.md"), "# Beta\n\nBody.\n").unwrap();
        std::fs::write(root.join("sub/nested.md"), "# Nested\n\nBody.\n").unwrap();

        let mut app = blank_app(dark);
        app.panels.sidebar.legacy_chrome = false;
        App::apply_preview_state(&mut app.editor, &app.state);
        app.open_path(&root);
        paint(&mut app);

        let alpha_row = row_of(&app, "alpha.md");
        let at = tree_row_center(&app, alpha_row);

        // 1st click: opens note, keeps focus in editor, neutral active fill without focus ring.
        click(&mut app, at);
        paint(&mut app);
        assert_eq!(app.focus, Focus::Editor);

        let pixel = |app: &App, x: f32, y: f32| {
            let renderer = app.frame.renderer.as_ref().unwrap();
            let image = renderer.image().unwrap();
            let scale = renderer.scale_factor();
            let px = (x * scale) as usize;
            let py = (y * scale) as usize;
            image.pixels[py * image.width as usize + px]
        };

        let top = app.tree_row_top(alpha_row);
        let probe_x = app.layout.tree.right() - 24.0;
        let side_bg = pixel(&app, probe_x, app.layout.tree.bottom() - 20.0);
        let fill_px = pixel(&app, probe_x, top + 12.0);
        let ring_px_first = pixel(&app, probe_x, top + 1.75);

        assert_ne!(fill_px, side_bg);
        assert_ne!(fill_px, to_u32(app.palette.popup_bg));
        assert_eq!(ring_px_first, fill_px);

        // 2nd click on the already-active note: focuses the tree and shows the 1.5px ring.
        app.pointer.last_click = None;
        click(&mut app, at);
        paint(&mut app);
        assert_eq!(app.focus, Focus::Tree);
        let ring_px = pixel(&app, probe_x, top + 1.75);

        assert_ne!(ring_px, fill_px);
        assert_ne!(ring_px, side_bg);

        app.focus = Focus::Editor;
        paint(&mut app);
        let fill_px_unfocused = pixel(&app, probe_x, top + 12.0);
        let ring_px_unfocused = pixel(&app, probe_x, top + 1.75);

        assert_eq!(fill_px_unfocused, fill_px);
        assert_eq!(ring_px_unfocused, fill_px_unfocused);

        // Expand `sub` and click `nested.md` twice: guide line must be trimmed at ends and occluded inside the pill.
        let sub_row = row_of(&app, "sub");
        let sub_at = tree_row_center(&app, sub_row);
        app.pointer.last_click = None;
        click(&mut app, sub_at);
        paint(&mut app);

        let nested_row = row_of(&app, "nested.md");
        let nested_at = tree_row_center(&app, nested_row);
        app.pointer.last_click = None;
        click(&mut app, nested_at);
        paint(&mut app);
        app.pointer.last_click = None;
        click(&mut app, nested_at);
        paint(&mut app);
        assert_eq!(app.focus, Focus::Tree);

        let nested_top = app.tree_row_top(nested_row);
        let nested_bottom = nested_top + app.tree_row_height();
        let gx =
            (app.layout.tree.x + 18.0 + app.tree_depth_offset() as f32 * crate::theme::TREE_INDENT)
                .round();
        assert_eq!(pixel(&app, gx, nested_top + 0.5), side_bg);
        assert_eq!(pixel(&app, gx, nested_bottom - 0.5), side_bg);
        assert_eq!(pixel(&app, gx, nested_top + 12.0), fill_px);

        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn notebook_single_tab_breadcrumb_exposes_history_navigation_buttons() {
    let dir = sample_folder("minc-single-tab-history");
    let root = dir.join("Notebook");
    std::fs::create_dir_all(&root).unwrap();
    let root = plinth_config::files::canonicalize(&root).unwrap();
    let alpha = root.join("alpha.md");
    let beta = root.join("beta.md");
    std::fs::write(&alpha, "# Alpha\n").unwrap();
    std::fs::write(&beta, "# Beta\n").unwrap();

    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    App::apply_preview_state(&mut app.editor, &app.state);
    app.open_path(&root);
    paint(&mut app);

    let alpha_at = tree_row_center(&app, row_of(&app, "alpha.md"));
    app.pointer.last_click = None;
    click(&mut app, alpha_at);
    paint(&mut app);

    let beta_at = tree_row_center(&app, row_of(&app, "beta.md"));
    app.pointer.last_click = None;
    click(&mut app, beta_at);
    paint(&mut app);

    assert!(!app.tab_strip_shown());
    assert_eq!(
        app.editor.active().and_then(|d| d.path.as_deref()),
        Some(beta.as_path())
    );
    let [back, fwd] = app.hits.workspace_history;
    assert!(back.w > 0.0 && fwd.w > 0.0);
    assert!(app.can_step_workspace_path(false));

    click(&mut app, (back.x + back.w * 0.5, back.y + back.h * 0.5));
    paint(&mut app);
    assert_eq!(
        app.editor.active().and_then(|d| d.path.as_deref()),
        Some(alpha.as_path())
    );

    let _ = std::fs::remove_dir_all(&dir);
}
