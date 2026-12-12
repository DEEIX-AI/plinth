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
