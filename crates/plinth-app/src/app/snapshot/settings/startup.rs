use super::*;

#[test]
fn editor_and_workspace_filter_settings_update_config_and_workspace() {
    use plinth_config::{DefaultEol, FileTreeVisibility};
    use plinth_core::text::LineEnding;

    let dir = search_folder("settings-filters-eol");
    let mut app = app_with(&dir, false);
    app.open_settings();

    // Editor toggles: MarkdownTabEscape
    app.settings_show_page(SettingsPage::Editor);
    assert!(app.switch_on(Setting::MarkdownTabEscape));
    app.settings_toggle(Setting::MarkdownTabEscape);
    assert_eq!(app.config.markdown_tab_escape, Some(false));
    assert!(!app.switch_on(Setting::MarkdownTabEscape));

    // Workspace toggles, segmented DefaultLineEnding, choice & exclude text field
    app.settings_show_page(SettingsPage::Workspace);
    app.settings_scroll_setting_into_view(Setting::DefaultLineEnding);
    paint(&mut app);
    click_part(
        &mut app,
        SettingsPart::Segment(Setting::DefaultLineEnding, 1),
    );
    assert_eq!(app.config.default_line_ending, Some(DefaultEol::CrLf));
    assert_eq!(app.editor.default_line_ending, Some(LineEnding::CrLf));
    app.editor.new_untitled();
    assert_eq!(app.editor.active().unwrap().line_ending, LineEnding::CrLf);

    assert!(!app.switch_on(Setting::InsertFinalNewline));
    app.settings_toggle(Setting::InsertFinalNewline);
    assert_eq!(app.config.insert_final_newline, Some(true));
    app.settings_toggle(Setting::InsertFinalNewline);
    assert_eq!(app.config.insert_final_newline, Some(false));

    app.settings_start_editing(Setting::FilesExclude);
    app.settings
        .editing
        .as_mut()
        .unwrap()
        .1
        .set_text("*.rs, *.txt");
    app.settings_commit_field();
    assert_eq!(
        app.config.files_exclude,
        vec!["*.rs".to_string(), "*.txt".to_string()]
    );

    app.settings_open_menu(Setting::FilesVisibility);
    assert_eq!(
        app.overlays.context_menu.as_ref().unwrap().target,
        MenuTarget::FilesVisibility
    );
    app.run_menu_command(MenuCommand::FilesVisibility(1));
    assert_eq!(
        app.config.files_visibility,
        Some(FileTreeVisibility::SupportedOnly)
    );
    assert!(!app.editor.workspace.as_ref().unwrap().rows().is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}
