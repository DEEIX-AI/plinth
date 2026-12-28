//! A palette snapshot is scoped to its original document and plugin command identities.

use super::{Action, App, PaletteCommand};
use crate::app::snapshot::{blank_app, empty_folder, paint};
use std::{fs, path::Path};

const WRITER: &str = "writer.interview";
const OTHER: &str = "another.interview";

fn editor() -> App {
    let dir = empty_folder("template-palette");
    let note = dir.join("note.md");
    fs::write(&note, "开头📝").unwrap();
    let root = plinth_config::files::extensions_dir().unwrap();
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/writer.interview");
    plinth_plugin::install(&example, &root).unwrap();
    let mut app = blank_app(false);
    app.open_path(&note);
    app.config.experimental_extensions = Some(true);
    app.sync_extensions();
    enable(&mut app, WRITER, true);
    app
}

fn enable(app: &mut App, id: &str, on: bool) {
    assert!(app.edit_extension_state(|s| s.set_enabled(id, on)));
    app.sync_extensions();
}

fn find(app: &mut App, query: &str) {
    app.overlays.picker.input.set_text(&format!(">{query}"));
    app.picker_refresh();
}

fn template_at(app: &App, i: usize) -> Option<(&str, &str)> {
    match app.palette_command(i)? {
        PaletteCommand::Template(t) => Some((&t.plugin_id, &t.id)),
        PaletteCommand::BuiltIn(_) => None,
    }
}

#[test]
fn palette_reloads_duplicate_titles_by_identity_and_clears_removed_selection() {
    let mut app = editor();
    let title = app
        .plugin_templates()
        .iter()
        .find(|t| t.id == "record")
        .unwrap()
        .title
        .clone();
    let other = empty_folder("matching-title");
    let manifest = serde_json::json!({
        "id": OTHER, "version":"1.0.0", "name":"Other",
        "contributes":{"templates":[{"id":"record","title":title,"path":"other.md"}]}
    });
    fs::write(other.join("plugin.json"), manifest.to_string()).unwrap();
    fs::write(other.join("other.md"), "OTHER").unwrap();
    plinth_plugin::install(&other, &plinth_config::files::extensions_dir().unwrap()).unwrap();
    app.open_palette();
    find(&mut app, &title);
    assert_eq!(template_at(&app, 0), Some((WRITER, "record")));
    // A different package with the same local ID and title appears first.
    enable(&mut app, OTHER, true);
    assert_eq!(template_at(&app, 0), Some((OTHER, "record")));
    assert_eq!(app.overlays.picker.selected, 1);
    assert_eq!(template_at(&app, 1), Some((WRITER, "record")));
    assert!(app.overlays.picker.command_rows_pending);
    paint(&mut app);
    assert!(!app.overlays.picker.command_rows_pending);

    let revision = app.editor.active().unwrap().revision;
    app.overlays.picker.selected = 0;
    enable(&mut app, OTHER, false);
    assert_eq!(template_at(&app, 0), Some((WRITER, "record")));
    assert!(app.palette_command(app.overlays.picker.selected).is_none());
    app.picker_accept();
    assert_eq!(app.editor.active().unwrap().revision, revision);
    assert!(app.overlays.picker.open);
    app.picker_move(true);
    assert_eq!(app.overlays.picker.selected, 0);
    app.set_experimental_extensions(false);
    assert!(template_at(&app, 0).is_none());
    app.picker_accept();
    assert_eq!(app.editor.active().unwrap().revision, revision);
}

#[test]
fn palette_templates_respect_composition_and_the_original_document_selection() {
    let mut app = editor();
    app.open_picker();
    find(&mut app, WRITER);
    assert_eq!(app.overlays.picker.hits.len(), 2);
    assert_eq!(template_at(&app, 0), Some((WRITER, "record")));
    assert_eq!(template_at(&app, 1), Some((WRITER, "followup")));
    let revision = app.editor.active().unwrap().revision;
    app.ime.field_preedit = "zhui".into();
    app.picker_accept();
    assert!(app.overlays.picker.open);
    assert_eq!(app.editor.active().unwrap().revision, revision);
    app.ime.field_preedit.clear();
    app.select(0, 1);
    app.picker_accept();
    assert_eq!(app.editor.active().unwrap().revision, revision);
    assert!(app.history.commands.is_empty());

    app.open_palette();
    find(&mut app, WRITER);
    app.overlays.picker.input.set_text("");
    app.picker_refresh();
    assert!(app.overlays.picker.commands.is_empty());
    enable(&mut app, WRITER, false);
    find(&mut app, WRITER);
    assert!(app.overlays.picker.hits.is_empty());
}

#[test]
fn palette_template_rechecks_the_active_tab_before_the_next_layout() {
    let mut app = editor();
    app.open_palette();
    find(&mut app, WRITER);
    assert_eq!(template_at(&app, 0), Some((WRITER, "record")));
    // The picker would normally close on relayout. Simulate switching tabs just before Enter.
    app.editor.new_untitled_note();
    let before = app.plugin_template_target().unwrap();
    app.picker_accept();
    assert_eq!(app.plugin_template_target().unwrap(), before);
    assert!(!app.overlays.picker.open);
    let message = plinth_i18n::t!("plugin-template-target-changed");
    assert!(
        app.status.message.as_deref() == Some(message)
            || app.notice.text.as_deref() == Some(message)
    );
}

#[test]
fn palette_reload_requires_fresh_confirmation_for_builtin_actions() {
    let mut app = editor();
    app.open_palette();
    find(&mut app, "Close All");
    let pos = (0..app.overlays.picker.hits.len())
        .find(|&i| {
            matches!(
                app.palette_command(i),
                Some(PaletteCommand::BuiltIn(Action::CloseAllTabs))
            )
        })
        .unwrap();
    app.overlays.picker.selected = pos;
    app.picker_accept();
    assert_eq!(app.overlays.picker.armed_confirm, Some(pos));
    app.sync_extensions();
    assert_eq!(app.overlays.picker.armed_confirm, None);
    app.picker_accept();
    assert_eq!(app.overlays.picker.armed_confirm, Some(pos));
    assert!(app.editor.active().is_some());
}
