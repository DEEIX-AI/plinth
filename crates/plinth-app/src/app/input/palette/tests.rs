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
        PaletteCommand::BuiltIn(_) | PaletteCommand::Panel(_) => None,
    }
}

#[test]
fn palette_and_panel_distinguish_matching_template_titles_with_local_ids() {
    let mut app = editor();
    let dir = plinth_config::files::extensions_dir().unwrap().join(WRITER);
    let path = dir.join("plugin.json");
    let original = fs::read_to_string(&path).unwrap();
    let title = app.plugin_templates()[0].title.clone();
    fs::write(&path, original.replace("%followup%", "%record%")).unwrap();
    fs::write(dir.join("templates/followup.md"), "第二条").unwrap();
    app.sync_extensions();
    app.open_palette();
    find(&mut app, WRITER);
    for (row, id) in ["record", "followup"].into_iter().enumerate() {
        let action = &app.plugin_panels()[0].actions[row];
        assert_eq!(action.title, title);
        let (label, _, _) = app.palette_command(row).unwrap().plugin_label().unwrap();
        assert_eq!(label, format!("{title} · {id}"));
        assert_eq!(action.label(), label);
    }
    find(&mut app, "followup");
    assert_eq!(template_at(&app, 0), Some((WRITER, "followup")));
    app.palette_accept();
    let text = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string();
    assert!(text.contains("第二条"));

    // The title is unique again. The action remains searchable by its stable ID.
    fs::write(path, original).unwrap();
    app.sync_extensions();
    let action = &app.plugin_panels()[0].actions[0];
    assert_eq!(action.label(), title);
    app.open_palette();
    find(&mut app, "record");
    assert_eq!(template_at(&app, 0), Some((WRITER, "record")));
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
    assert_eq!(
        app.palette_command(0).unwrap().plugin_label().unwrap().0,
        title
    );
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
    assert_eq!(app.overlays.picker.hits.len(), 3);
    assert_eq!(template_at(&app, 0), Some((WRITER, "record")));
    assert_eq!(template_at(&app, 1), Some((WRITER, "followup")));
    assert!(
        matches!(app.palette_command(2), Some(PaletteCommand::Panel(p))
        if p.plugin_id == WRITER && p.id == "interview")
    );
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
fn palette_opens_the_same_panel_twice_even_when_insertion_is_locked() {
    let mut app = editor();
    app.editor.active_mut().unwrap().set_locked(true);
    let before = app.plugin_template_target().unwrap();
    let title = plinth_i18n::t!(
        "plugin-panel-open",
        title = app.plugin_panels()[0].title.as_str()
    );
    for query in [WRITER, &title] {
        app.open_palette();
        find(&mut app, query);
        assert!(
            matches!(app.palette_command(0), Some(PaletteCommand::Panel(p))
            if p.plugin_id == WRITER && p.title == title)
        );
        app.ime.field_preedit = "kai".into();
        app.picker_accept();
        assert!(app.overlays.picker.open);
        app.ime.field_preedit.clear();
        app.picker_accept();
        assert!(!app.overlays.picker.open);
        assert!(app.right_sidebar_open());
        assert!(app.history.commands.is_empty());
        assert_eq!(app.plugin_template_target().unwrap(), before);
    }
}

#[test]
fn palette_reloading_a_removed_panel_does_not_select_a_template_in_its_place() {
    let mut app = editor();
    app.open_palette();
    find(&mut app, WRITER);
    app.overlays.picker.selected = 2;
    let path = plinth_config::files::extensions_dir()
        .unwrap()
        .join(WRITER)
        .join("plugin.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    manifest["contributes"]
        .as_object_mut()
        .unwrap()
        .remove("panels");
    // Same package, row and local ID. A template must not inherit an "open panel" selection.
    manifest["contributes"]["templates"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "id":"interview", "title":"Interview", "path":"templates/record.md"
        }));
    fs::write(path, manifest.to_string()).unwrap();
    app.sync_extensions();
    assert_eq!(template_at(&app, 2), Some((WRITER, "interview")));
    assert!(app.palette_command(app.overlays.picker.selected).is_none());
    let before = app.plugin_template_target().unwrap();
    app.picker_accept();
    assert!(app.overlays.picker.open);
    assert!(!app.right_sidebar_open());
    assert_eq!(app.plugin_template_target().unwrap(), before);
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
