//! Offscreen regressions for unified workspace note search (`Cmd+Shift+F`).

use super::*;
use crate::app::PickerPart;
use crate::app::workspace::picker::{SearchGroup, SearchScope};

#[test]
fn notebook_search_dialog_matches_titles_and_body_and_preview_does_not_open_a_result() {
    let (mut app, root) = note_app("minc-search");
    let tea = root.join("Recipes/茶.md");
    app.open_path(&tea);
    app.state.recent_note_edits = vec![tea.clone()];
    paint(&mut app);
    app.open_notebook_search();
    paint(&mut app);
    assert!(app.product_search_dialog());
    assert!(app.overlays.picker.filters_open);
    assert_eq!(
        app.overlays.picker.search_type,
        Some(SearchGroup::Documents)
    );
    assert_eq!(
        app.overlays.picker.search_scope,
        SearchScope::CurrentWorkspace
    );
    assert_eq!(app.panels.sidebar.view, SidebarView::Files);
    assert_eq!(app.focus, Focus::Picker);
    let initial_files: Vec<String> = (0..app.overlays.picker.hits.len())
        .filter_map(|row| app.overlays.picker.quick_file(row))
        .filter_map(|i| app.overlays.picker.index.file(i))
        .map(|f| f.name.to_owned())
        .collect();
    assert!(
        initial_files.contains(&"薄荷.md".to_owned())
            && initial_files.contains(&"茶.md".to_owned()),
        "unexpected initial files: {initial_files:?}"
    );

    // Ensure full-text index is loaded for body matching.
    let index = crate::app::workspace::note_search::index_notes(&root, &[]);
    app.overlays.picker.notebook_cache.index = Some(std::sync::Arc::new(index));
    app.overlays.picker.input.set_text("薄荷");
    app.picker_refresh();
    paint(&mut app);
    let results = |app: &App| -> Vec<String> {
        let p = &app.overlays.picker;
        (0..p.hits.len())
            .filter_map(|row| p.quick_file(row))
            .filter_map(|i| p.index.file(i))
            .map(|f| f.name.to_owned())
            .collect()
    };
    assert_eq!(results(&app), ["薄荷.md", "茶.md"]);

    let card = app.layout.picker;
    let parts = crate::app::workspace::picker::picker_parts(&app, card);
    if let Some(preview) = parts.preview {
        press(
            &mut app,
            Rect::new(preview.x + 10.0, preview.y + 80.0, 20.0, 20.0),
        );
        assert!(app.overlays.picker.open);
    }

    let titles = app
        .hits
        .picker_parts
        .rect_of(&PickerPart::ToggleTitleOnly)
        .expect("ToggleTitleOnly chip registered");
    press(&mut app, titles);
    assert_eq!(results(&app), ["薄荷.md"]);
    app.picker_accept();
    assert!(!app.overlays.picker.open);
    assert_eq!(
        app.editor.active().unwrap().path.as_deref(),
        Some(root.join("薄荷.md").as_path())
    );
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}
