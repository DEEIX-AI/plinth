use super::*;

#[test]
fn hidden_files_switch_menu_and_shortcut_share_state_without_changing_filters() {
    use crate::keymap::{Action, Context};
    use plinth_config::FileTreeVisibility;
    let dir = search_folder("settings-hidden-files");
    for name in [".git", ".idea", ".notes"] {
        std::fs::create_dir_all(dir.join(name)).unwrap();
    }
    std::fs::write(dir.join(".env"), "").unwrap();
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.config.files_exclude = vec![".notes".into()];
    app.open_path(&dir);
    let has = |app: &App, name: &str| {
        app.editor
            .workspace
            .as_ref()
            .unwrap()
            .rows()
            .iter()
            .any(|row| row.name == name)
    };
    let action = Action::ToggleHiddenFiles;
    let command = MenuCommand::NotebookShowHidden;
    assert!(!has(&app, ".env") && !has(&app, ".git"));
    let stroke = command.shortcut(Context::Tree).unwrap();
    assert!(app.on_shortcut(stroke));
    assert!(app.menu_checked(command) && app.desktop_menu_state(action).checked);
    assert!(has(&app, ".env") && !has(&app, ".git") && !has(&app, ".notes"));
    assert_eq!(app.config.files_visibility, None);
    app.open_context_menu(MenuTarget::TreeTools, (20.0, 30.0));
    app.run_menu_command(command);
    assert_eq!(app.config.files_show_hidden, Some(false));
    assert!(!has(&app, ".env"));

    app.open_settings_page(Some(SettingsPage::Workspaces));
    app.set_files_visibility(FileTreeVisibility::All);
    assert!(!has(&app, ".git") && !has(&app, ".notes"));
    let setting = Setting::ShowHiddenFiles;
    app.settings_scroll_setting_into_view(setting);
    click_part(&mut app, SettingsPart::Switch(setting));
    assert!(app.switch_on(setting) && app.menu_checked(command));
    for name in [".env", ".git", ".idea", ".notes"] {
        assert!(has(&app, name), "{name}");
    }
    app.set_files_visibility(FileTreeVisibility::Custom);
    assert!(has(&app, ".env") && !has(&app, ".git") && !has(&app, ".notes"));
    assert_eq!(app.config.files_exclude, [".notes"]);
    assert_eq!(app.config.files_show_hidden, Some(true));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn file_type_switches_follow_visibility_and_refresh_the_tree() {
    use plinth_config::FileTreeVisibility;

    let dir = sample_folder("settings-file-types");
    let mut app = app_with(&dir, false);
    app.open_settings_page(Some(SettingsPage::Workspaces));
    let code = Setting::FileType(crate::layout::FileTypeSwitch::Code);
    assert_eq!(app.config.files_visibility, None);
    assert!(app.settings_layout().row(code).is_some());
    assert!(!app.setting_dimmed(code));
    let has_code = |app: &App| {
        app.editor
            .workspace
            .as_ref()
            .unwrap()
            .rows()
            .iter()
            .any(|row| row.name == "short.rs")
    };
    assert!(has_code(&app));
    app.settings_scroll_setting_into_view(code);
    paint(&mut app);
    click_part(&mut app, SettingsPart::Switch(code));
    assert_eq!(app.config.files_show_code, Some(false));
    assert!(!has_code(&app));

    app.set_files_visibility(FileTreeVisibility::All);
    assert!(app.settings_layout().row(code).is_none());
    assert!(Setting::found(code.label(), app.settings_modules()).contains(&code));
    assert!(app.setting_dimmed(code));
    assert!(has_code(&app));
    app.set_files_visibility(FileTreeVisibility::Custom);
    assert!(!app.setting_dimmed(code));
    assert!(!app.switch_on(code));
    assert!(!has_code(&app));
}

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

    // Workspace toggles, segmented controls and exclude text field
    app.settings_show_page(SettingsPage::Files);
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

    let newline = Setting::FileSwitch(crate::layout::FileSwitch::InsertFinalNewline);
    assert!(!app.switch_on(newline));
    app.settings_toggle(newline);
    assert_eq!(app.config.insert_final_newline, Some(true));
    let action = crate::keymap::Action::ToggleInsertFinalNewline;
    assert!(app.desktop_menu_state(action).checked);
    assert!(app.run_action(action));
    assert_eq!(app.config.insert_final_newline, Some(false));
    assert!(!app.desktop_menu_state(action).checked);

    app.settings_show_page(SettingsPage::Workspaces);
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

    let setting = Setting::FilesVisibility;
    app.settings_scroll_setting_into_view(setting);
    for (i, mode) in FileTreeVisibility::ALL.into_iter().enumerate() {
        click_part(&mut app, SettingsPart::Segment(setting, i));
        assert_eq!(app.config.files_visibility, Some(mode));
        assert_eq!(app.segmented_index(setting), i);
        let (supported, excludes) = app.effective_file_filters();
        assert_eq!(supported, mode == FileTreeVisibility::SupportedOnly);
        assert_eq!(excludes.is_empty(), mode == FileTreeVisibility::All);
        assert_eq!(app.config.files_exclude, ["*.rs", "*.txt"]);
        assert!(app.overlays.context_menu.is_none());
    }
    assert!(!app.editor.workspace.as_ref().unwrap().rows().is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn settings_reorganized_pages_toggles_subpage_and_recent_files() {
    use plinth_config::WordCountUnit;

    let dir = search_folder("settings-ia-toggles");
    let mut app = app_with(&dir, false);
    app.open_settings();

    // 1. WordCountUnit inside Interface > Status Bar opens its Choice menu and updates config.
    app.settings_show_page(SettingsPage::Interface);
    app.open_detail_subpage(Setting::StatusBarSettings);
    app.settings_scroll_setting_into_view(Setting::WordCountUnit);
    paint(&mut app);
    assert!(app.settings_layout().row(Setting::WordCountUnit).is_some());
    app.settings_open_menu(Setting::WordCountUnit);
    assert_eq!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(&MenuTarget::WordCountUnit)
    );
    app.run_menu_command(MenuCommand::WordCountUnit(1));
    assert_eq!(app.word_count_unit(), WordCountUnit::Characters);

    // 2. ClearRecentFiles clears recent history when non-empty.
    app.state.recent.push(dir.clone());
    app.settings_show_page(SettingsPage::Files);
    assert!(
        app.settings_button_spec(Setting::ClearRecentFiles)
            .unwrap()
            .enabled
    );
    app.settings.selected = Setting::ClearRecentFiles;
    app.settings_activate();
    assert!(app.state.recent.is_empty() && app.state.recent_files.is_empty());
    assert!(
        !app.settings_button_spec(Setting::ClearRecentFiles)
            .unwrap()
            .enabled
    );

    // 3. DefaultFileName + suggested_markdown_stem drives untitled save_as_name.
    use crate::app::workspace::files::suggested_markdown_stem;
    assert_eq!(
        suggested_markdown_stem("---\ntitle: \"Project Plan: v1/v2\"\n---\n# Ignored\n").as_deref(),
        Some("Project Plan v1 v2")
    );
    assert_eq!(
        suggested_markdown_stem("\n## First Heading ##\nBody").as_deref(),
        Some("First Heading")
    );
    assert_eq!(
        suggested_markdown_stem("> Quoted first line\nSecond").as_deref(),
        Some("Quoted first line")
    );
    assert_eq!(suggested_markdown_stem("   \n  "), None);

    app.editor.new_untitled_note();
    app.run(plinth_editor::Command::Insert(
        "# Release Checklist\n\nBody.\n".into(),
    ));
    let doc_id = app.editor.active().unwrap().id;
    assert_eq!(app.save_as_name(doc_id), "untitled.md");
    app.set_segmented_choice(Setting::DefaultFileName, 1);
    assert_eq!(app.save_as_name(doc_id), "Release Checklist.md");

    let _ = std::fs::remove_dir_all(&dir);
}
