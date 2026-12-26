use super::*;
use crate::app::workspace::templates::TemplatePickerAction;
use crate::keymap::Action;

fn temp_templates_workspace(name: &str) -> PathBuf {
    let dir = search_folder(name);
    plinth_config::files::canonicalize(dir).unwrap()
}

#[test]
fn new_note_from_template_expands_vars_places_cursor_and_never_overwrites() {
    let dir = temp_templates_workspace("templates-new-note");
    let tpl_dir = dir.join("templates");
    let sub_dir = dir.join("Projects");
    std::fs::create_dir_all(&tpl_dir).unwrap();
    std::fs::create_dir_all(&sub_dir).unwrap();
    std::fs::write(
        tpl_dir.join("meeting.md"),
        "---\ntitle: \"{{title}}\"\ndate: \"{{date}}\"\n---\n\n# {{title}}\n\nTime: {{time}}\n\n- {{cursor}}\n",
    )
    .unwrap();

    let mut app = blank_app(false);
    app.config.template_date_format = Some("YYYY/MM/DD".to_owned());
    app.config.template_time_format = Some("HH:mm".to_owned());
    app.open_path(&dir);

    app.open_template_picker(TemplatePickerAction::NewNote {
        target_dir: Some(sub_dir.clone()),
    });
    assert!(app.overlays.picker.open);
    assert!(app.overlays.picker.is_templates());
    assert_eq!(app.overlays.picker.hits.len(), 1);
    paint(&mut app);

    app.template_picker_accept();
    assert!(!app.overlays.picker.open);
    let first = sub_dir.join("meeting.md");
    assert!(first.is_file(), "expected created note at {first:?}");
    let content = std::fs::read_to_string(&first).unwrap();
    assert!(content.contains("title: \"meeting\""));
    assert!(content.contains("# meeting"));
    assert!(!content.contains("{{cursor}}"));
    assert!(!content.contains("{{date}}"));
    assert!(!content.contains("{{time}}"));
    let expected_date = crate::app::workspace::templates::format_datetime(
        crate::system::local_time(),
        "YYYY/MM/DD",
    );
    assert!(content.contains(&format!("date: \"{expected_date}\"")));

    // Wait for opened tab and verify caret landed at `{{cursor}}` (right after `- `).
    let active_text = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string();
    let caret = app.editor.active().unwrap().selection.head;
    assert_eq!(active_text, content);
    let expected_caret = content.find("\n- ").unwrap() + "\n- ".len();
    assert_eq!(caret, content[..expected_caret].chars().count());

    // Creating again must NOT overwrite `meeting.md`; creates `meeting 2.md`.
    app.open_template_picker(TemplatePickerAction::NewNote {
        target_dir: Some(sub_dir.clone()),
    });
    app.template_picker_accept();
    let second = sub_dir.join("meeting 2.md");
    assert!(
        second.is_file(),
        "expected non-overwriting sibling {second:?}"
    );
    let second_content = std::fs::read_to_string(&second).unwrap();
    assert!(second_content.contains("# meeting 2"));
    assert_eq!(std::fs::read_to_string(&first).unwrap(), content);

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn insert_template_merges_yaml_front_matter_and_undoes_in_one_step() {
    let dir = temp_templates_workspace("templates-insert-merge");
    let tpl_dir = dir.join(".templates");
    std::fs::create_dir_all(&tpl_dir).unwrap();
    std::fs::write(
        tpl_dir.join("agenda.md"),
        "---\ntitle: Template Default\nauthor: Bob\ntags:\n  - work\n  - meeting\n---\n\n## Agenda\n\n- {{cursor}}\n",
    )
    .unwrap();
    let note = dir.join("Sprint.md");
    let original = "---\n# Note\ntitle: Sprint Plan # keep\ntags:\n  - work # team\n---\n\nIntro\n";
    std::fs::write(&note, original).unwrap();

    let mut app = blank_app(false);
    app.open_path(&dir);
    app.open_path(&note);
    // Move cursor to end of note body.
    let end = app.editor.active().unwrap().text().end_pos();
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(end);

    app.open_template_picker(TemplatePickerAction::Insert);
    assert!(app.overlays.picker.open);
    assert!(app.overlays.picker.is_templates());
    assert_eq!(app.overlays.picker.hits.len(), 1);
    app.template_picker_accept();

    let after = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string();
    assert!(
        after.contains("# Note\ntitle: Sprint Plan # keep"),
        "existing title kept: {after}"
    );
    assert!(after.contains("author: Bob"), "missing key added: {after}");
    assert!(
        after.contains("- work # team"),
        "existing tag kept: {after}"
    );
    assert!(after.contains("- meeting"), "new tag merged: {after}");
    assert_eq!(
        after.matches("- work").count(),
        1,
        "tags deduplicated: {after}"
    );
    assert!(
        after.contains("Intro\n## Agenda\n"),
        "body inserted at cursor: {after}"
    );
    assert!(!after.contains("{{cursor}}"));

    // Caret landed right after `- ` in the inserted body (not inside YAML tags).
    let caret = app.editor.active().unwrap().selection.head;
    let expected_byte = after.rfind("\n- ").unwrap() + "\n- ".len();
    assert_eq!(caret, after[..expected_byte].chars().count());

    // Single Undo must revert BOTH front matter merge AND body insertion cleanly.
    assert!(app.run_action(Action::Undo));
    let undone = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string();
    assert_eq!(undone, original);

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn insert_date_time_and_save_as_template_respect_legacy_dot_templates() {
    let dir = temp_templates_workspace("templates-stamps-save");
    let legacy = dir.join(".templates");
    std::fs::create_dir_all(&legacy).unwrap();
    let note = dir.join("Log.md");
    std::fs::write(&note, "Start ").unwrap();

    let mut app = blank_app(false);
    app.config.template_date_format = Some("YYYY-MM-DD".to_owned());
    app.config.template_time_format = Some("HH:mm".to_owned());
    app.open_path(&dir);
    app.open_path(&note);
    let end = app.editor.active().unwrap().text().end_pos();
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(end);

    assert!(app.insert_current_date());
    app.run_source_edit(Command::Insert(" ".to_owned()));
    assert!(app.insert_current_time());
    let text = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string();
    let now = crate::system::local_time();
    let d = crate::app::workspace::templates::format_datetime(now, "YYYY-MM-DD");
    assert!(text.starts_with(&format!("Start {d} ")), "got: {text}");

    // Save active note as template reuses existing `.templates/` without creating `templates/`.
    let saved1 = app.save_active_as_template().expect("saved template 1");
    assert_eq!(saved1, legacy.join("Log.md"));
    assert!(
        !dir.join("templates").exists(),
        "must not shadow .templates/"
    );
    let saved2 = app.save_active_as_template().expect("saved template 2");
    assert_eq!(saved2, legacy.join("Log 2.md"));

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn slash_template_deletes_trigger_and_opens_insert_picker_and_settings_validates_folder() {
    let dir = temp_templates_workspace("templates-slash-settings");
    let tpl_dir = dir.join("templates");
    std::fs::create_dir_all(&tpl_dir).unwrap();
    std::fs::write(tpl_dir.join("note.md"), "Body").unwrap();
    let note = dir.join("Doc.md");
    std::fs::write(&note, "Intro /template").unwrap();

    let mut app = blank_app(false);
    app.open_path(&dir);
    app.open_path(&note);
    app.set_preview_mode(plinth_editor::PreviewMode::Preview);
    let end = app.editor.active().unwrap().text().end_pos();
    let start = end - "/template".len();
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(end);

    assert!(app.run_slash(crate::app::preview::markdown::slash::Slash::Template, start));
    let after = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string();
    assert_eq!(after, "Intro ");
    assert!(app.overlays.picker.open);
    assert!(app.overlays.picker.is_templates());
    assert_eq!(
        app.overlays.picker.template_picker().unwrap().action,
        TemplatePickerAction::Insert
    );

    app.template_picker_accept();
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string(),
        "Intro Body"
    );

    // Settings validation rejects parent traversal and accepts valid relative paths.
    use crate::layout::Setting;
    app.settings_start_editing(Setting::TemplatesFolder);
    if let Some((_, field)) = app.settings.editing.as_mut() {
        field.set_text("../escape");
    }
    app.settings_commit_field();
    assert!(
        matches!(&app.settings.error, Some((Setting::TemplatesFolder, _))),
        "expected validation error for ../escape"
    );

    if let Some((_, field)) = app.settings.editing.as_mut() {
        field.set_text("./meta/templates/");
    }
    app.settings_commit_field();
    assert!(app.settings.error.is_none());
    assert_eq!(
        app.config.templates_folder.as_deref(),
        Some("meta/templates")
    );

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn insert_lf_template_into_crlf_note_normalizes_eol_cursor_and_undo() {
    let dir = temp_templates_workspace("templates-crlf-insert");
    let tpl_dir = dir.join("templates");
    std::fs::create_dir_all(&tpl_dir).unwrap();
    std::fs::write(
        tpl_dir.join("brief.md"),
        "---\nauthor: Alice\n---\n\n## 摘要\n- {{cursor}}\n",
    )
    .unwrap();
    let note = dir.join("Report.md");
    let original = "---\r\ntitle: Q4\r\n---\r\n\r\n正文\r\n";
    std::fs::write(&note, original).unwrap();

    let mut app = blank_app(false);
    app.open_path(&dir);
    app.open_path(&note);
    let end = app.editor.active().unwrap().text().end_pos();
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(end);

    app.open_template_picker(TemplatePickerAction::Insert);
    app.template_picker_accept();

    let after = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string();
    assert!(
        !after.replace("\r\n", "").contains('\n'),
        "must stay pure CRLF: {after:?}"
    );
    let caret = app.editor.active().unwrap().selection.head;
    let expected_byte = after.rfind("\r\n- ").unwrap() + "\r\n- ".len();
    assert_eq!(caret, after[..expected_byte].chars().count());

    assert!(app.run_action(Action::Undo));
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string(),
        original
    );

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn template_commands_follow_text_editability_including_live_preview() {
    use plinth_editor::PreviewMode;
    let (mut app, root) = note_app("templates-preview-availability");
    app.open_path(&root.join("薄荷.md"));
    for mode in [
        PreviewMode::Source,
        PreviewMode::Split,
        PreviewMode::Preview,
    ] {
        app.set_preview_mode(mode);
        assert!(app.action_available(Action::InsertTemplate));
        assert!(app.action_available(Action::InsertCurrentDate));
        assert!(app.action_available(Action::InsertCurrentTime));
        app.toggle_read_only();
        assert!(!app.action_available(Action::InsertTemplate));
        assert!(!app.action_available(Action::InsertCurrentDate));
        assert!(!app.action_available(Action::InsertCurrentTime));
        assert!(app.action_available(Action::SaveAsTemplate));
        app.toggle_read_only();
    }
    assert!(app.insert_current_date());
    assert!(app.insert_current_time());
    app.toggle_read_only();
    let path = app.save_active_as_template().unwrap();
    assert_eq!(
        std::fs::read_to_string(path).unwrap(),
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string()
    );
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn failed_template_scan_keeps_the_slash_trigger_and_caret() {
    let (mut app, root) = note_app("templates-slash-invalid-folder");
    let note = root.join("Doc.md");
    let original = "Intro /template";
    std::fs::write(&note, original).unwrap();
    app.config.templates_folder = Some("config.txt".into());
    app.open_path(&note);
    app.set_preview_mode(plinth_editor::PreviewMode::Preview);
    let caret = plinth_core::Selection::point(original.len());
    app.editor.active_mut().unwrap().selection = caret;
    assert!(!app.run_slash(
        crate::app::preview::markdown::slash::Slash::Template,
        "Intro ".len()
    ));
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().rope().unwrap().to_string(), original);
    assert_eq!(doc.selection, caret);
    assert!(!app.overlays.picker.open);
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn inserting_a_template_into_an_empty_yaml_map_keeps_one_header() {
    let dir = temp_templates_workspace("templates-empty-mapping");
    let folder = dir.join("templates");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("agenda.md"), "---\nauthor: Bob\n---\nBody\n").unwrap();
    let note = dir.join("Note.md");
    let original = "---\n{}\n---\nNote\n";
    std::fs::write(&note, original).unwrap();
    let mut app = blank_app(false);
    app.open_path(&dir);
    app.open_path(&note);
    let end = app.editor.active().unwrap().text().end_pos();
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(end);
    app.open_template_picker(TemplatePickerAction::Insert);
    app.template_picker_accept();
    let text = |app: &App| {
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string()
    };
    assert_eq!(text(&app), "---\nauthor: Bob\n---\nNote\nBody\n");
    assert!(app.run_action(Action::Undo));
    assert_eq!(text(&app), original);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn unsafe_template_merge_never_replaces_the_selection_with_yaml() {
    let dir = temp_templates_workspace("templates-unsafe-merge");
    let folder = dir.join("templates");
    std::fs::create_dir_all(&folder).unwrap();
    let template = folder.join("agenda.md");
    let note = dir.join("Note.md");
    let original = "---\ntags: [broken\n---\nKeep me\n";
    std::fs::write(&note, original).unwrap();
    std::fs::write(&template, "---\nauthor: Bob\n---\nBody\n").unwrap();
    let mut app = blank_app(false);
    app.open_path(&dir);
    app.open_path(&note);
    let end = app.editor.active().unwrap().text().end_pos();
    let selection = plinth_core::Selection {
        anchor: end,
        head: end - 8,
    };
    app.editor.active_mut().unwrap().selection = selection;
    app.open_template_picker(TemplatePickerAction::Insert);
    assert_eq!(app.overlays.picker.hits.len(), 1);
    app.template_picker_accept();
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().rope().unwrap().to_string(), original);
    assert_eq!(doc.selection, selection);

    // A plain snippet needs no YAML merge, even when the note header cannot be parsed.
    std::fs::write(&template, "Plain").unwrap();
    app.open_template_picker(TemplatePickerAction::Insert);
    app.template_picker_accept();
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string(),
        "---\ntags: [broken\n---\nPlain"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn template_distinguishes_markdown_rules_from_broken_yaml() {
    let dir = temp_templates_workspace("templates-markdown-rules");
    let folder = dir.join("templates");
    std::fs::create_dir_all(&folder).unwrap();
    let template = folder.join("snippet.md");
    let note = dir.join("Note.md");
    let header = "---\nauthor: Bob\n---\n";
    let original = format!("{header}Keep me");
    std::fs::write(&note, &original).unwrap();
    let mut app = blank_app(false);
    app.open_path(&dir);
    app.open_path(&note);
    let selection = plinth_core::Selection::new(header.len(), original.len());
    app.editor.active_mut().unwrap().selection = selection;
    let insert = |app: &mut App, snippet: &str| {
        std::fs::write(&template, snippet).unwrap();
        app.open_template_picker(TemplatePickerAction::Insert);
        app.template_picker_accept();
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string()
    };
    assert_eq!(
        insert(&mut app, "---\ntags: [broken\n---\nBody\n"),
        original
    );
    assert_eq!(app.editor.active().unwrap().selection, selection);
    for markdown in [
        "---\nFoo\n---\nBar\n---\nBaz\n",
        "---\n---\n",
        "---\n- one\n- two\n---\n",
        "---\n**Notes**\n---\nBody\n",
        "---\n> Quote\n---\nBody\n",
        "---\n[Link](https://example.org)\n---\nBody\n",
        "---\n```text\nexample\n```\n---\nBody\n",
    ] {
        app.editor.active_mut().unwrap().selection = selection;
        assert_eq!(insert(&mut app, markdown), format!("{header}{markdown}"));
        assert!(app.run_action(Action::Undo));
        assert_eq!(
            app.editor
                .active()
                .unwrap()
                .text()
                .rope()
                .unwrap()
                .to_string(),
            original
        );
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn template_prepends_yaml_without_consuming_markdown_rules_in_the_note() {
    let dir = temp_templates_workspace("templates-note-rules");
    let folder = dir.join("templates");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("snippet.md"),
        "---\nauthor: Bob\n---\n\n前{{cursor}}后\n",
    )
    .unwrap();
    let note = dir.join("Note.md");
    let original = "---\r\nFoo\r\n---\r\nBar\r\n---\r\nBaz\r\n";
    std::fs::write(&note, original).unwrap();
    let mut app = blank_app(false);
    app.open_path(&dir);
    app.open_path(&note);
    let end = app.editor.active().unwrap().text().end_pos();
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(end);
    app.open_template_picker(TemplatePickerAction::Insert);
    app.template_picker_accept();

    let doc = app.editor.active().unwrap();
    let prefix = format!("---\r\nauthor: Bob\r\n---\r\n\r\n{original}前");
    assert_eq!(
        doc.text().rope().unwrap().to_string(),
        format!("{prefix}后\r\n")
    );
    assert_eq!(
        doc.selection,
        plinth_core::Selection::point(prefix.chars().count())
    );
    assert!(app.run_action(Action::Undo));
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().rope().unwrap().to_string(), original);
    assert_eq!(doc.selection, plinth_core::Selection::point(end));
    let _ = std::fs::remove_dir_all(dir);
}
