//! Exercise the same asynchronous callback as the platform dialogs, with isolated paths.
use super::*;
use crate::app::Pick;
use plinth_editor::paste::ImageLocation;

fn settings(root: &Path) -> App {
    let note = root.join("notes/Trip.md");
    std::fs::create_dir_all(note.parent().unwrap()).unwrap();
    std::fs::write(&note, "").unwrap();
    let mut app = blank_app(false);
    app.settings.standalone = true;
    app.config.markdown_image_folder = Some("assets".into());
    app.set_settings_project((Some(root.to_owned()), Some(note)));
    app.open_settings_page(Some(SettingsPage::Images));
    app.settings_open_menu(Setting::ImageLocation);
    app
}

fn select(app: &mut App, folder: &Path) {
    let (id, _) = app.begin_image_picker().unwrap();
    app.on_picked(
        Pick::Desktop(crate::app::DesktopPick::ImageFolder(id)),
        Some(folder.to_owned()),
    );
}

#[test]
fn image_storage_native_picker_keeps_relative_bases_and_previews() {
    let root = sample_folder("image-picker");
    let mut app = settings(&root);
    let folder = root.join("notes/示例 图/bay");
    std::fs::create_dir_all(&folder).unwrap();
    let (id, start) = app.begin_image_picker().unwrap();
    assert_eq!(start, Some(root.join("notes")));
    app.on_picked(
        Pick::Desktop(crate::app::DesktopPick::ImageFolder(id)),
        Some(folder.clone()),
    );
    assert_eq!(
        app.config.markdown_image_folder.as_deref(),
        Some("示例 图/bay")
    );
    assert_eq!(
        Path::new(&app.settings_copy_text(Setting::ImageSavePreview).unwrap()),
        Path::new("notes/示例 图/bay/image.png")
    );
    assert!(!folder.join("image.png").exists());
    app.choose_image_location(ImageLocation::WorkspaceFolder);
    let (id, start) = app.begin_image_picker().unwrap();
    assert_eq!(start, Some(root.clone()));
    app.on_picked(
        Pick::Desktop(crate::app::DesktopPick::ImageFolder(id)),
        Some(folder.clone()),
    );
    assert_eq!(
        app.config.markdown_image_folder.as_deref(),
        Some("${workspace}/notes/示例 图/bay")
    );
    select(&mut app, &root);
    assert_eq!(app.image_location(), ImageLocation::Workspace);
    app.choose_image_location(ImageLocation::Custom);
    select(&mut app, &folder);
    assert_eq!(app.image_location(), ImageLocation::Custom);
    assert_eq!(
        Path::new(app.image_folder_input()),
        plinth_config::files::canonicalize(folder).unwrap()
    );
    app.choose_image_location(ImageLocation::DocumentFolder);
    select(&mut app, &root.join("notes"));
    assert!(app.config.markdown_image_folder.is_none());
    assert!(
        !plinth_config::WorkspaceLayout::new(&root)
            .config_path()
            .exists()
    );
}

#[test]
fn image_storage_native_picker_rejects_escapes_and_unrepresentable_names() {
    let dir = sample_folder("image-picker-boundary");
    let root = dir.join("work");
    let mut app = settings(&root);
    let template = root.join("notes/${filename}");
    std::fs::create_dir_all(&template).unwrap();
    for invalid in [
        &root,
        &template,
        &root.join("notes/Trip.md"),
        &root.join("notes/gone"),
    ] {
        select(&mut app, invalid);
        assert!(matches!(
            app.settings.error,
            Some((Setting::ImageFolder, _))
        ));
        assert_eq!(app.config.markdown_image_folder.as_deref(), Some("assets"));
    }
    #[cfg(unix)]
    {
        let link = root.join("notes/link");
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        select(&mut app, &link);
        assert!(app.settings.error.is_some());
        assert_eq!(app.config.markdown_image_folder.as_deref(), Some("assets"));
    }
    app.change_image_scope();
    app.choose_image_location(ImageLocation::Custom);
    select(&mut app, &dir);
    assert!(app.settings.error.is_some());
    let config = plinth_config::WorkspaceLayout::new(&root).config_path();
    app.settings_open_menu(Setting::ImageWorkspaceOverride);
    assert!(!config.exists());
    select(&mut app, &root.join("notes"));
    assert_eq!(app.image_location(), ImageLocation::WorkspaceFolder);
    assert!(!config.exists());
    app.settings_open_menu(Setting::ImageWorkspaceOverride);
    assert_eq!(
        Config::load_project(&root)
            .unwrap()
            .0
            .markdown_image_folder
            .as_deref(),
        Some("notes")
    );
    assert_eq!(app.config.markdown_image_folder.as_deref(), Some("assets"));
}

#[test]
fn image_storage_rejects_metadata_and_saves_workspace_paths_without_host_prefixes() {
    let root = sample_folder("image-picker-metadata");
    let mut app = settings(&root);
    let metadata = root.join("notes/.Plinth");
    std::fs::create_dir_all(&metadata).unwrap();
    select(&mut app, &metadata);
    assert!(app.settings.error.is_some());
    #[cfg(unix)]
    {
        let link = root.join("notes/private");
        std::os::unix::fs::symlink(&metadata, &link).unwrap();
        select(&mut app, &link);
        assert!(app.settings.error.is_some());
        app.choose_image_location(ImageLocation::DocumentFolder);
        app.edit_field(|f| f.insert("private/assets"));
        app.settings_commit_field();
        assert!(app.settings.error.is_some());
        app.settings_cancel_field();
    }
    assert_eq!(app.config.markdown_image_folder.as_deref(), Some("assets"));
    app.change_image_scope();
    app.choose_image_location(ImageLocation::WorkspaceFolder);
    app.edit_field(|f| f.insert("notes/.Plinth/assets"));
    app.settings_commit_field();
    assert!(app.settings.error.is_some());
    app.settings_cancel_field();
    app.choose_image_location(ImageLocation::Custom);
    let template = root.join("images/${filename}");
    app.edit_field(|f| f.insert(template.to_str().unwrap()));
    app.settings_commit_field();
    app.settings_open_menu(Setting::ImageWorkspaceOverride);
    assert_eq!(
        Config::load_project(&root)
            .unwrap()
            .0
            .markdown_image_folder
            .as_deref(),
        Some("${workspace}/images/${filename}")
    );
}

#[test]
fn image_storage_native_picker_cancellation_and_stale_callbacks_do_not_commit() {
    let root = sample_folder("image-picker-cancel");
    let mut app = settings(&root);
    let picked = root.join("notes/photos");
    std::fs::create_dir_all(&picked).unwrap();
    app.choose_image_location(ImageLocation::DocumentFolder);
    app.edit_field(|f| f.insert("draft"));
    click_part(&mut app, SettingsPart::Action(Setting::ImageBrowse));
    assert_eq!(app.settings.editing.as_ref().unwrap().1.text(), "draft");
    let (id, _) = app.begin_image_picker().unwrap();
    app.on_picked(
        Pick::Desktop(crate::app::DesktopPick::ImageFolder(id)),
        None,
    );
    assert_eq!(app.settings.editing.as_ref().unwrap().1.text(), "draft");
    app.settings_cancel_field();
    let (old, _) = app.begin_image_picker().unwrap();
    let (new, _) = app.begin_image_picker().unwrap();
    app.on_picked(
        Pick::Desktop(crate::app::DesktopPick::ImageFolder(old)),
        Some(picked.clone()),
    );
    assert_eq!(app.image_folder_input(), "assets");
    app.on_picked(
        Pick::Desktop(crate::app::DesktopPick::ImageFolder(new)),
        Some(picked),
    );
    assert_eq!(app.image_folder_input(), "photos");
    let before = app.config.clone();
    for step in 0..5 {
        let (id, _) = app.begin_image_picker().unwrap();
        match step {
            0 => {
                app.close_settings_subpage();
                app.settings_open_menu(Setting::ImageLocation);
            }
            1 => app.set_settings_project((Some(root.clone()), Some(root.join("notes/Other.md")))),
            2 => {
                app.change_image_scope();
                app.change_image_scope();
            }
            3 => {
                app.settings_start_editing(Setting::ImageFolder);
                app.edit_field(|f| f.insert("other"));
            }
            _ => app.close_settings(),
        }
        app.on_picked(
            Pick::Desktop(crate::app::DesktopPick::ImageFolder(id)),
            Some(root.join("notes")),
        );
        assert_eq!(app.config, before);
        app.settings_cancel_field();
    }
}

#[test]
fn image_storage_native_picker_does_not_overwrite_a_new_workspace_setting() {
    let root = sample_folder("image-picker-race");
    let mut app = settings(&root);
    app.change_image_scope();
    app.choose_image_location(ImageLocation::WorkspaceFolder);
    let (id, _) = app.begin_image_picker().unwrap();
    Config::save_project_image_folder(&root, Some("newer")).unwrap();
    let file = plinth_config::WorkspaceLayout::new(&root).config_path();
    let original = std::fs::read(&file).unwrap();
    app.on_picked(
        Pick::Desktop(crate::app::DesktopPick::ImageFolder(id)),
        Some(root.join("notes")),
    );
    assert!(app.settings.error.is_some());
    assert!(app.settings.image_draft.is_none());
    assert_eq!(app.image_folder_input(), "newer");
    assert_eq!(std::fs::read(file).unwrap(), original);
}

#[test]
fn image_storage_subpage_keyboard_search_and_return_discard_the_scope_draft() {
    let root = sample_folder("image-search-draft");
    let mut app = settings(&root);
    app.change_image_scope();
    app.choose_image_location(ImageLocation::WorkspaceFolder);
    app.edit_field(|f| f.insert("pending"));
    app.settings_commit_field();
    click_part(&mut app, SettingsPart::SubpageBack);
    assert!(app.settings.image_draft.is_none());
    assert_eq!(app.settings.selected, Setting::ImageLocation);
    app.settings_step(true);
    assert_eq!(app.detail_subpage_setting(), Some(Setting::ImageLocation));
    app.focus_settings_search();
    app.settings.search.set_text(Setting::ImageName.label());
    app.settings_search_changed();
    assert!(app.settings_layout().row(Setting::ImageName).is_some());
    app.cancel_settings_search();
    assert_eq!(app.detail_subpage_setting(), Some(Setting::ImageLocation));
    app.focus_settings_search();
    app.settings.search.set_text(Setting::ImageName.label());
    app.settings_search_changed();
    click_part(&mut app, SettingsPart::Result(Setting::ImageName));
    assert_eq!(app.detail_subpage_setting(), Some(Setting::ImageDetails));
    assert_eq!(app.settings.selected, Setting::ImageName);
    assert!(app.can_preview_setting(Setting::ImageName));
    app.open_writing_preview(Setting::ImageName);
    assert!(app.settings.preview.is_some());
    app.close_writing_preview();
    app.close_settings_subpage();
    assert_eq!(app.settings.selected, Setting::ImageDetails);
    assert!(
        !plinth_config::WorkspaceLayout::new(&root)
            .config_path()
            .exists()
    );
}

#[test]
fn image_storage_escape_cancels_the_field_then_returns_to_the_location_row() {
    use crate::app::input::keyboard::KeyPress;
    use winit::event::ElementState;
    use winit::keyboard::{Key, KeyLocation, NamedKey, NativeKeyCode, PhysicalKey};
    let mut app = settings(&sample_folder("image-escape"));
    app.change_image_scope();
    app.choose_image_location(ImageLocation::Custom);
    let key = KeyPress {
        state: ElementState::Pressed,
        logical_key: Key::Named(NamedKey::Escape),
        physical_key: PhysicalKey::Unidentified(NativeKeyCode::Unidentified),
        location: KeyLocation::Standard,
        text: None,
        repeat: false,
    };
    app.on_key_press(&key, "", None);
    assert!(app.settings.editing.is_none());
    assert_eq!(app.detail_subpage_setting(), Some(Setting::ImageLocation));
    app.on_key_press(&key, "", None);
    assert!(app.settings.open);
    assert!(app.settings.image_draft.is_none());
    assert_eq!(app.settings.selected, Setting::ImageLocation);
    assert_eq!(app.config.markdown_image_folder.as_deref(), Some("assets"));
}

#[test]
fn image_storage_no_note_keeps_manual_paths_and_disables_relative_picking() {
    let mut app = blank_app(false);
    app.config.markdown_image_folder = Some("old/${filename}".into());
    app.open_settings_page(Some(SettingsPage::Images));
    click_part(&mut app, SettingsPart::Action(Setting::ImageLocation));
    assert!(app.begin_image_picker().is_none());
    assert!(app.settings_layout().row(Setting::ImageScope).is_none());
    assert!(
        !app.settings_button_spec(Setting::ImageBrowse)
            .unwrap()
            .enabled
    );
    app.settings_start_editing(Setting::ImageFolder);
    app.edit_field(|f| f.insert("new/${filename}"));
    app.settings_commit_field();
    assert_eq!(
        app.config.markdown_image_folder.as_deref(),
        Some("new/${filename}")
    );
    app.choose_image_location(ImageLocation::Custom);
    assert!(app.begin_image_picker().is_some());
    app.settings_cancel_field();
    assert_eq!(
        app.config.markdown_image_folder.as_deref(),
        Some("new/${filename}")
    );
}

#[test]
fn image_storage_visiting_unchanged_fields_preserves_legacy_config_bytes() {
    let root = sample_folder("image-unchanged");
    let config = plinth_config::WorkspaceLayout::new(&root).config_path();
    std::fs::create_dir_all(config.parent().unwrap()).unwrap();
    let original =
        br#"{"markdown":{"imageFolder":"${workspace}/pics","imageName":"shot","extra":true}}"#;
    std::fs::write(&config, original).unwrap();
    let mut app = settings(&root);
    for setting in [Setting::ImageFolder, Setting::ImageName] {
        app.settings_open_result(setting);
        app.settings_start_editing(setting);
        click_part(&mut app, SettingsPart::SubpageBack);
        assert_eq!(std::fs::read(&config).unwrap(), original);
    }
}
