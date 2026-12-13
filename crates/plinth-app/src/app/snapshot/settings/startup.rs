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

#[test]
fn settings_reorganized_pages_toggles_subpage_and_templates_folder() {
    use plinth_config::WordCountUnit;

    assert_eq!(
        Setting::MarkdownLineNumbers.page(),
        Some(SettingsPage::Appearance)
    );
    assert_eq!(
        Setting::WordCountUnit.page(),
        Some(SettingsPage::Appearance)
    );
    assert_eq!(
        Setting::MarkdownDropFileAction.page(),
        Some(SettingsPage::Editor)
    );
    assert_eq!(
        Setting::MarkdownShortcuts.page(),
        Some(SettingsPage::Editor)
    );
    assert_eq!(
        Setting::MarkdownSmartQuotes.page(),
        Some(SettingsPage::Editor)
    );
    assert_eq!(
        Setting::MarkdownSmartDashes.page(),
        Some(SettingsPage::Editor)
    );
    assert_eq!(
        Setting::MarkdownTextReplacements.page(),
        Some(SettingsPage::Editor)
    );
    assert_eq!(Setting::SpellAutoCorrect.page(), Some(SettingsPage::Editor));
    assert_eq!(
        Setting::HideMarkdownExt.page(),
        Some(SettingsPage::Workspace)
    );
    assert_eq!(Setting::TreeMenuStyle.page(), Some(SettingsPage::Workspace));
    #[cfg(not(target_arch = "wasm32"))]
    assert_eq!(
        Setting::TemplatesFolder.page(),
        Some(SettingsPage::Workspace)
    );

    let dir = search_folder("settings-ia-toggles");
    let mut app = app_with(&dir, false);
    app.open_settings();

    // 1. Newly exposed writing & spelling toggles persist into config.
    app.settings_show_page(SettingsPage::Editor);
    type ConfigBool = fn(&plinth_config::Config) -> Option<bool>;
    let toggle_checks: [(Setting, ConfigBool); 4] = [
        (Setting::MarkdownSmartQuotes, |c| c.markdown_smart_quotes),
        (Setting::MarkdownSmartDashes, |c| c.markdown_smart_dashes),
        (Setting::MarkdownTextReplacements, |c| {
            c.markdown_text_replacements
        }),
        (Setting::SpellAutoCorrect, |c| c.markdown_spell_auto_correct),
    ];
    for (setting, getter) in toggle_checks {
        assert!(!app.switch_on(setting));
        app.settings_toggle(setting);
        assert!(app.switch_on(setting));
        assert_eq!(getter(&app.config), Some(true));
    }

    // 2. WordCountUnit inside StatusBar subpage opens its Choice menu and updates config.
    app.settings_show_page(SettingsPage::Appearance);
    if !app.switch_on(Setting::StatusBar) {
        app.settings_toggle(Setting::StatusBar);
    }
    app.open_status_bar_subpage();
    paint(&mut app);
    assert!(app.settings_layout().row(Setting::WordCountUnit).is_some());
    app.settings_open_menu(Setting::WordCountUnit);
    assert_eq!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(&MenuTarget::WordCountUnit)
    );
    app.run_menu_command(MenuCommand::WordCountUnit(1));
    assert_eq!(app.word_count_unit(), WordCountUnit::Characters);
    assert!(app.close_settings_subpage());

    // 3. Activating TemplatesFolder creates `<root>/templates` when absent.
    #[cfg(not(target_arch = "wasm32"))]
    {
        app.settings_show_page(SettingsPage::Workspace);
        app.settings.selected = Setting::TemplatesFolder;
        app.settings_activate();
        assert!(dir.join("templates").is_dir());
    }

    let _ = std::fs::remove_dir_all(&dir);
}
