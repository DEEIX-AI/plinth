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
    assert!(nav.folder_menu.w > 0.0 && nav.folder_menu.y >= crate::theme::TOP_BAR_END);
    assert!(nav.new_note.x > nav.folder_menu.right());
    assert!(nav.search.w > 0.0 && nav.search.y > nav.folder_menu.bottom());
    assert!(nav.explorer_bar.y > nav.search.bottom());
    assert!(app.layout.tree.y > nav.explorer_bar.bottom());
    assert!(nav.settings.w > 0.0 && nav.settings.y >= nav.footer.y);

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

    press(&mut app, toggle);
    paint(&mut app);
    assert!(app.panels.outline.open);
    assert_eq!(app.panels.sidebar.view, SidebarView::Files);
    assert!(app.layout.outline.w > 0.0);
    assert!(app.layout.outline.x < app.layout.editor.x);
    assert!(
        app.hits
            .outline
            .iter()
            .any(|(_, t)| *t == crate::app::OutlineTarget::Close)
    );

    app.press_outline(crate::app::OutlineTarget::Close);
    paint(&mut app);
    assert!(!app.panels.outline.open);
    assert_eq!(app.layout.outline.w, 0.0);
    assert!(app.layout.doc_outline_toggle.w > 0.0);

    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}
