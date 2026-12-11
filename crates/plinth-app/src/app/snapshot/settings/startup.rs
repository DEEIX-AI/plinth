use super::*;
use crate::app::input::context_menu::MenuEntry;

#[test]
fn startup_behavior_and_default_file_location_menus_update_config() {
    use plinth_config::StartupBehavior;

    let dir = std::env::temp_dir().join(format!(
        "plinth-startup-settings-test-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let vault = dir.join("NotesVault");
    std::fs::create_dir_all(&vault).unwrap();
    let canon_vault = plinth_config::files::canonicalize(&vault).unwrap();

    let mut app = blank_app(false);
    app.open_settings();
    app.settings_show_page(SettingsPage::Workspace);

    let all = Setting::all(app.settings_modules());
    assert!(all.contains(&Setting::StartupBehavior));
    assert!(all.contains(&Setting::DefaultFileLocation));
    assert_eq!(Setting::StartupBehavior.control(), SettingControl::Choice);
    assert_eq!(
        Setting::DefaultFileLocation.control(),
        SettingControl::Choice
    );

    // Legacy `restore_folder: Some(false)` shows "Open New File" and gets cleared when changed.
    app.config.restore_folder = Some(false);
    assert_eq!(
        app.settings_popup_label(Setting::StartupBehavior),
        crate::layout::startup_behavior_label(StartupBehavior::NewFile)
    );

    app.settings_open_menu(Setting::StartupBehavior);
    let menu = app.overlays.context_menu.as_ref().unwrap();
    assert_eq!(menu.target, MenuTarget::StartupBehavior);
    assert!(app.menu_checked(MenuCommand::StartupBehavior(0)));
    app.run_menu_command(MenuCommand::StartupBehavior(1));
    assert_eq!(
        app.config.startup_behavior,
        Some(StartupBehavior::RestoreFolders)
    );
    assert_eq!(app.config.restore_folder, None);
    assert_eq!(
        app.settings_popup_label(Setting::StartupBehavior),
        crate::layout::startup_behavior_label(StartupBehavior::RestoreFolders)
    );

    // Default File Location menu starts at None, includes pinned folders, selects and clears.
    assert_eq!(
        app.settings_popup_label(Setting::DefaultFileLocation),
        plinth_i18n::t!("settings-default-file-location-none")
    );
    app.state.remember_sync_folder(&canon_vault);
    app.settings_open_menu(Setting::DefaultFileLocation);
    {
        let loc_menu = app.overlays.context_menu.as_ref().unwrap();
        assert_eq!(loc_menu.target, MenuTarget::DefaultFileLocation);
        assert!(loc_menu.entries.iter().any(|e| matches!(
            e,
            MenuEntry::Item(MenuCommand::DefaultFileLocationNone, true)
        )));
        assert!(loc_menu.entries.iter().any(|e| matches!(
            e,
            MenuEntry::Item(MenuCommand::DefaultFileLocationPreset(0), true)
        )));
    }
    assert!(app.menu_checked(MenuCommand::DefaultFileLocationNone));

    app.run_menu_command(MenuCommand::DefaultFileLocationPreset(0));
    assert_eq!(
        app.config.default_file_location.as_deref(),
        Some(canon_vault.to_string_lossy().as_ref())
    );
    assert_eq!(
        app.settings_popup_label(Setting::DefaultFileLocation),
        "NotesVault"
    );
    app.settings_open_menu(Setting::DefaultFileLocation);
    assert!(app.menu_checked(MenuCommand::DefaultFileLocationPreset(0)));

    app.run_menu_command(MenuCommand::DefaultFileLocationNone);
    assert_eq!(app.config.default_file_location, None);
    assert_eq!(
        app.settings_popup_label(Setting::DefaultFileLocation),
        plinth_i18n::t!("settings-default-file-location-none")
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn editor_and_workspace_filter_settings_update_config_and_workspace() {
    use plinth_config::{DefaultEol, FileTreeVisibility};
    use plinth_core::text::LineEnding;

    let dir = search_folder("settings-filters-eol");
    let mut app = app_with(&dir, false);
    app.open_settings();

    // Editor toggles & choice: MarkdownTabEscape + DefaultLineEnding
    app.settings_show_page(SettingsPage::Editor);
    assert!(app.switch_on(Setting::MarkdownTabEscape));
    app.settings_toggle(Setting::MarkdownTabEscape);
    assert_eq!(app.config.markdown_tab_escape, Some(false));
    assert!(!app.switch_on(Setting::MarkdownTabEscape));

    app.settings_open_menu(Setting::DefaultLineEnding);
    assert_eq!(
        app.overlays.context_menu.as_ref().unwrap().target,
        MenuTarget::DefaultLineEnding
    );
    app.run_menu_command(MenuCommand::DefaultLineEnding(1));
    assert_eq!(app.config.default_line_ending, Some(DefaultEol::CrLf));
    assert_eq!(app.editor.default_line_ending, Some(LineEnding::CrLf));
    app.editor.new_untitled();
    assert_eq!(app.editor.active().unwrap().line_ending, LineEnding::CrLf);

    // Workspace toggles, choice & exclude text field
    app.settings_show_page(SettingsPage::Workspace);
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
