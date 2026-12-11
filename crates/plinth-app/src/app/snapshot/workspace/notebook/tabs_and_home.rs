use super::*;

#[test]
fn auto_save_defaults_on_and_tabs_and_status_behave_as_configured() {
    use plinth_config::AutoSave;

    let (mut app, root) = note_app("minc-autosave-tabs-status");
    let mint = root.join("薄荷.md");
    let tea = root.join("Recipes/茶.md");

    // Auto-Save defaults ON, and Settings switches it ON <-> OFF.
    assert_eq!(app.effective_auto_save(), AutoSave::AfterDelay);
    assert!(app.switch_on(crate::layout::Setting::AutoSave));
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

    app.settings_toggle(crate::layout::Setting::AutoSave);
    assert_eq!(app.config.auto_save, Some(AutoSave::Off));
    assert_eq!(app.effective_auto_save(), AutoSave::Off);
    assert!(!app.switch_on(crate::layout::Setting::AutoSave));

    app.settings_toggle(crate::layout::Setting::AutoSave);
    assert_eq!(app.config.auto_save, Some(AutoSave::AfterDelay));
    assert!(app.switch_on(crate::layout::Setting::AutoSave));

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
