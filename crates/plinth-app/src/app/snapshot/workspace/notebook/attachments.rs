//! 工作区图片拖放与附件路径。

use super::*;

#[test]
fn workspace_image_folder_and_image_drag_drop_embed_preserve_sources() {
    let dir = sample_folder("ws-image-drop");
    let root = dir.join("note-root");
    let sub = root.join("notes");
    std::fs::create_dir_all(&sub).unwrap();
    let note = sub.join("post.md");
    std::fs::write(&note, "# Post\n\n").unwrap();
    let internal_img = root.join("local.png");
    let external_dir = dir.join("outside");
    std::fs::create_dir_all(&external_dir).unwrap();
    let external_img = external_dir.join("cover.png");
    let png = include_bytes!("../../../../../../plinth-preview/testdata/red-8x8.jpg");
    std::fs::write(&internal_img, png).unwrap();
    std::fs::write(&external_img, png).unwrap();

    let mut app = blank_app(false);
    App::apply_preview_state(&mut app.editor, &app.state);
    app.open_path(&root);
    app.open_path(&note);
    paint(&mut app);

    // Set workspace attachments folder in .plinth/config.json via settings.
    app.open_settings();
    app.settings_show_page(crate::layout::SettingsPage::Images);
    paint(&mut app);
    app.settings_open_menu(Setting::ImageLocation);
    app.change_image_scope();
    app.choose_image_location(plinth_editor::paste::ImageLocation::WorkspaceFolder);
    paint(&mut app);
    let settings_layout = app.settings_layout();
    let row_y = settings_layout
        .row(crate::layout::Setting::ImageFolder)
        .unwrap()
        .control
        .y;
    let max_scroll = app.settings_scroll_area().1;
    app.settings.scroll = (row_y - settings_layout.body.y - 40.0).clamp(0.0, max_scroll);
    paint(&mut app);
    click_part(
        &mut app,
        crate::layout::SettingsPart::Field(crate::layout::Setting::ImageFolder),
    );
    app.edit_field(|f| {
        f.select_all();
        f.insert("attachments")
    });
    app.settings_commit_field();
    app.settings_open_menu(Setting::ImageWorkspaceOverride);
    app.close_settings();
    paint(&mut app);
    assert_eq!(
        app.panels.project_image_folder.as_deref(),
        Some("attachments")
    );

    let editor = app.layout.editor;
    let center = (editor.x + editor.w / 2.0, editor.y + editor.h / 2.0);
    app.on_mouse_move(center.0, center.1);

    // Hovering & dropping an external image embeds it into workspace attachments folder without deleting original.
    app.hover_file(&external_img);
    assert_eq!(app.file_hover(), Some(&crate::app::DropZone::EmbedImage));
    app.drop_file_at(&external_img, center.0, center.1);
    assert!(external_img.exists());
    assert!(root.join("attachments/cover.png").exists());
    assert!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string()
            .contains("![cover](../attachments/cover.png)")
    );
    assert_eq!(app.editor.documents.len(), 1);

    // Dropping an internal workspace image references it in place without copying.
    app.run(Command::Insert("\n".into()));
    app.drop_file_at(&internal_img, center.0, center.1);
    assert!(internal_img.exists());
    assert!(!root.join("attachments/local.png").exists());
    assert!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string()
            .contains("![local](../local.png)")
    );
    assert_eq!(app.editor.documents.len(), 1);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn clean_unused_images_scans_markdown_html_wiki_and_unsaved_buffers_then_trashes() {
    let dir = sample_folder("ws-unused-images");
    let root = dir.join("vault");
    let assets = root.join("assets");
    std::fs::create_dir_all(&assets).unwrap();

    let note = root.join("note.md");
    let open_unsaved = root.join("draft.md");
    let used_md = assets.join("used md.png");
    let used_html = assets.join("used-html.png");
    let used_wiki = assets.join("used-wiki.png");
    let used_unsaved = assets.join("used-unsaved.png");
    let unused_a = assets.join("orphan-1.png");
    let unused_b = root.join("orphan-2.jpg");

    let img_bytes = include_bytes!("../../../../../../plinth-preview/testdata/red-8x8.jpg");
    for p in [
        &used_md,
        &used_html,
        &used_wiki,
        &used_unsaved,
        &unused_a,
        &unused_b,
    ] {
        std::fs::write(p, img_bytes).unwrap();
    }
    std::fs::write(
        &note,
        "![md](assets/used%20md.png)\n<img src=\"assets/used-html.png\" alt=\"h\">\n![[used-wiki.png]]\n",
    )
    .unwrap();
    // On disk draft.md does NOT reference used-unsaved.png yet; only the unsaved buffer in App does.
    std::fs::write(&open_unsaved, "# Draft\n").unwrap();

    let mut app = blank_app(false);
    let trashed: std::sync::Arc<std::sync::Mutex<Vec<PathBuf>>> = Default::default();
    let _guard = TRASH_CAPTURE.lock().unwrap();
    *TRASH_CAPTURE_LOG.lock().unwrap() = Some(trashed.clone());
    app.trash = |path| {
        if let Some(log) = TRASH_CAPTURE_LOG.lock().unwrap().as_ref() {
            log.lock().unwrap().push(path.to_path_buf());
        }
        Ok(())
    };

    app.open_path(&root);
    app.open_path(&open_unsaved);
    app.run(Command::Insert(
        "![unsaved](assets/used-unsaved.png)\n".into(),
    ));

    let (_, found) = app.find_unused_images().unwrap();
    assert_eq!(found.len(), 2, "{found:?}");

    assert!(app.run_action(crate::keymap::Action::CleanUnusedImages));
    let deleted = trashed.lock().unwrap();
    assert_eq!(deleted.len(), 2, "{deleted:?}");
    let canon_deleted: std::collections::HashSet<PathBuf> = deleted
        .iter()
        .map(|p| plinth_config::files::canonicalize(p).unwrap_or_else(|_| p.clone()))
        .collect();
    assert!(canon_deleted.contains(&plinth_config::files::canonicalize(&unused_a).unwrap()));
    assert!(canon_deleted.contains(&plinth_config::files::canonicalize(&unused_b).unwrap()));

    *TRASH_CAPTURE_LOG.lock().unwrap() = None;
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cleanup_rejects_a_different_trash_destination_after_preview() {
    use plinth_config::TrashDestination::{SystemTrash, WorkspaceTrash};
    let dir = sample_folder("cleanup-changed-destination");
    let mut app = app_with(&dir, false);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    let image = root.join("unused.png");
    std::fs::write(&image, b"keep").unwrap();
    app.trash = |_| panic!("stale cleanup must not use system trash");
    app.config.trash_destination = Some(SystemTrash);
    let plan = app.image_cleanup_plan().unwrap();
    app.config.trash_destination = Some(WorkspaceTrash);
    app.confirm_unused_images(plan);
    assert_eq!(std::fs::read(&image).unwrap(), b"keep");
    assert!(!root.join(".trash/unused.png").exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn cleanup_respects_workspace_trash_and_cannot_permanently_delete_an_image() {
    let dir = sample_folder("cleanup-workspace-trash");
    let mut app = blank_app(false);
    app.open_path(&dir);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    let image = root.join("unused.png");
    let trashed = root.join(".trash/unused.png");
    std::fs::write(&image, b"keep").unwrap();
    app.config.trash_destination = Some(plinth_config::TrashDestination::WorkspaceTrash);
    app.trash = |_| panic!("unexpected system trash");
    app.trash_checked_images(vec![image], |_| Ok(()));
    assert_eq!(std::fs::read(&trashed).unwrap(), b"keep");
    app.trash_checked_images(vec![trashed.clone()], |_| Ok(()));
    assert_eq!(std::fs::read(trashed).unwrap(), b"keep");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn cleanup_only_trashes_images_in_the_scanned_workspace() {
    let dir = sample_folder("ws-cleanup-shared");
    let root = dir.join("A");
    let other = dir.join("B");
    let shared = dir.join("shared");
    for folder in [&root, &other, &shared] {
        std::fs::create_dir_all(folder).unwrap();
    }
    let note = root.join("note.md");
    std::fs::write(&note, "# A").unwrap();
    std::fs::write(other.join("note.md"), "![cover](../shared/cover.png)").unwrap();
    std::fs::write(shared.join("cover.png"), b"shared").unwrap();
    std::fs::write(root.join("orphan.png"), b"local").unwrap();

    let mut app = blank_app(false);
    app.open_path(&root);
    app.open_path(&note);
    for folder in [
        "../shared".to_owned(),
        shared.to_string_lossy().into_owned(),
    ] {
        app.panels.project_image_folder = Some(folder);
        let (scope, unused) = app.find_unused_images().unwrap();
        assert_eq!(unused, [scope.join("orphan.png")]);
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&shared, root.join("linked")).unwrap();
        app.panels.project_image_folder = Some("linked".to_owned());
    }
    app.trash = |path| {
        assert_eq!(path.file_name().unwrap(), "orphan.png");
        Ok(())
    };
    let plan = app.image_cleanup_plan().unwrap();
    app.confirm_unused_images(plan);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cleanup_protects_pending_utf16_notes_and_both_sides_of_unsaved_replacements() {
    let dir = sample_folder("ws-cleanup-drafts");
    let root = dir.join("vault");
    std::fs::create_dir_all(&root).unwrap();
    let pending = root.join("手册.md");
    let draft = root.join("草稿.md");
    let original = "![图](旧.png)";
    std::fs::write(&draft, original).unwrap();
    let utf16: Vec<_> = std::iter::once(0xfeff_u16)
        .chain("![图](后台.png)".encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    std::fs::write(&pending, utf16).unwrap();
    for name in ["旧.png", "新.png", "后台.png", "孤图.png"] {
        std::fs::write(root.join(name), b"image").unwrap();
    }
    let mut app = blank_app(false);
    app.open_path(&root);
    let index = app.editor.open_pending(&pending);
    app.open_path(&draft);
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
    app.select(0, original.chars().count());
    app.run(Command::Insert("![图](新.png)".into()));
    assert!(app.editor.documents[index].is_pending());
    let (scope, unused) = app.find_unused_images().unwrap();
    assert_eq!(unused, [scope.join("孤图.png")]);
    assert_eq!(std::fs::read_to_string(draft).unwrap(), original);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cleanup_rechecks_late_references_and_cancels_on_incomplete_notes() {
    let dir = sample_folder("ws-cleanup-recheck");
    let root = dir.join("vault");
    std::fs::create_dir_all(&root).unwrap();
    for name in ["入口%20甲.png", "入口 甲.png", "新图.png"] {
        std::fs::write(root.join(name), b"image").unwrap();
    }
    let note = root.join("索引.md");
    std::fs::write(&note, "![旧版](入口%20甲.png)").unwrap();
    let mut app = blank_app(false);
    app.open_path(&root);
    app.trash = |_| panic!("stale or incomplete scan must not trash files");
    let (scope, unused) = app.find_unused_images().unwrap();
    assert_eq!(unused, [scope.join("新图.png")]);
    let plan = app.image_cleanup_plan().unwrap();
    std::fs::write(root.join("新增.md"), "![新增](新图.png)").unwrap();
    app.confirm_unused_images(plan.clone());
    assert!(unused[0].exists());
    std::fs::write(&note, [0xff, 0xfe, 0x5b]).unwrap();
    assert!(app.find_unused_images().is_err());
    app.confirm_unused_images(plan.clone());
    assert!(unused[0].exists());
    let _ = std::fs::remove_dir_all(&dir);
}

static TRASH_CAPTURE: std::sync::Mutex<()> = std::sync::Mutex::new(());
static TRASH_CAPTURE_LOG: std::sync::Mutex<Option<std::sync::Arc<std::sync::Mutex<Vec<PathBuf>>>>> =
    std::sync::Mutex::new(None);

#[test]
fn cleanup_keeps_picked_images_in_untitled_notes_and_rejects_same_path_replacements() {
    let root = sample_folder("ws-cleanup-identity");
    let draft = root.join("draft.png");
    let other = root.join("other.png");
    std::fs::write(&draft, b"draft").unwrap();
    std::fs::write(&other, b"before").unwrap();
    let mut app = blank_app(false);
    app.open_path(&root);
    app.editor.new_untitled_note();
    app.insert_picked_file(&draft);
    assert!(app.editor.active().unwrap().path.is_none());
    let (scope, unused) = app.find_unused_images().unwrap();
    assert_eq!(unused, [scope.join("other.png")]);
    app.trash = |_| panic!("a confirmed path was reused for a different image");
    let plan = app.image_cleanup_plan().unwrap();
    let modified = other.metadata().unwrap().modified().unwrap();
    std::fs::write(&other, b"after!").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&other)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    app.confirm_unused_images(plan);
}

#[test]
fn insertion_and_cleanup_distinguish_html_entity_filenames() {
    let root = sample_folder("ws-entity-images");
    let literal = root.join("AT&amp;T.png");
    let parsed = root.join("AT&T.png");
    std::fs::write(&literal, b"literal").unwrap();
    std::fs::write(&parsed, b"parsed").unwrap();
    let note = root.join("ref.md");
    std::fs::write(&note, "![legacy](AT&amp;T.png)").unwrap();
    let mut app = blank_app(false);
    app.open_path(&root);
    assert!(app.find_unused_images().unwrap().1.is_empty());
    let snippet = plinth_editor::paste::markdown_links(Some(&root), Some(&root), &[literal]);
    assert!(snippet.text.ends_with("(AT%26amp;T.png)"));
    std::fs::write(note, snippet.text).unwrap();
    let (scope, unused) = app.find_unused_images().unwrap();
    assert_eq!(unused, [scope.join("AT&T.png")]);
}

#[test]
fn cleanup_skips_images_in_shared_attachment_directories() {
    let base = sample_folder("ws-cleanup-shared-assets");
    let ws_a = base.join("ws-a");
    let ws_b = base.join("ws-b");
    let ws_c = base.join("ws-c");
    std::fs::create_dir_all(ws_a.join("shared-assets")).unwrap();
    std::fs::create_dir_all(ws_a.join("prefixed-assets")).unwrap();
    std::fs::create_dir_all(ws_a.join("global-assets")).unwrap();
    std::fs::create_dir_all(ws_a.join("local")).unwrap();
    std::fs::create_dir_all(&ws_b).unwrap();
    std::fs::create_dir_all(ws_c.join(".plinth")).unwrap();

    std::fs::write(ws_a.join("note.md"), "# Workspace A\n").unwrap();
    std::fs::write(ws_a.join("shared-assets/from-b.png"), b"shared").unwrap();
    std::fs::write(ws_a.join("prefixed-assets/from-c.png"), b"prefixed").unwrap();
    std::fs::write(ws_a.join("global-assets/global.png"), b"global").unwrap();
    std::fs::write(ws_a.join("local/orphan.png"), b"orphan").unwrap();

    // Workspace B points directly into Workspace A's shared-assets; Workspace C uses a mid-component
    // `${filename}` prefix template AND has no `.plinth/.gitignore` yet (scanning must stay read-only).
    plinth_config::Config::save_project_image_folder(&ws_b, Some("../ws-a/shared-assets")).unwrap();
    std::fs::write(
        ws_c.join(".plinth/config.json"),
        r#"{ "markdown": { "imageFolder": "../ws-a/prefixed-assets/note-${filename}" } }"#,
    )
    .unwrap();

    let mut app = blank_app(false);
    app.state.recent.push(ws_b.clone());
    app.state.recent.push(ws_c.clone());
    app.config.markdown_image_folder = Some(ws_a.join("global-assets").to_string_lossy().into());
    app.open_path(&ws_a);

    let (scope, unused) = app.find_unused_images().unwrap();
    assert_eq!(unused, [scope.join("local/orphan.png")]);
    assert!(
        !ws_c.join(".plinth/.gitignore").exists(),
        "readonly unused-image scan must not write .gitignore into other workspaces"
    );

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn image_storage_cancelling_a_new_folder_keeps_keyboard_focus_on_a_visible_setting() {
    use crate::layout::{Setting, SettingsPage};
    use plinth_editor::paste::ImageLocation;
    let mut app = blank_app(false);
    app.open_settings_page(Some(SettingsPage::Images));
    app.choose_image_location(ImageLocation::Custom);
    assert_eq!(app.settings.selected, Setting::ImageFolder);
    assert_eq!(app.settings_copy_text(Setting::ImageLinkPreview), None);
    assert_eq!(app.settings_copy_text(Setting::ImageSavePreview), None);
    app.settings_cancel_field();
    assert_eq!(app.settings.selected, Setting::ImageLocation);
    assert_eq!(app.image_location(), ImageLocation::Document);
    assert!(app.settings_layout().row(Setting::ImageFolder).is_none());
    app.choose_image_location(ImageLocation::DocumentFolder);
    app.edit_field(|field| field.insert("../outside"));
    app.settings_leave_field();
    assert_eq!(
        app.settings.error.as_ref().unwrap().0,
        Setting::ImageLocation
    );
    assert_eq!(app.settings.selected, Setting::ImageLocation);
    assert!(app.config.markdown_image_folder.is_none());
}

#[test]
fn image_storage_switching_workspaces_discards_unconfirmed_directory_and_name() {
    use plinth_editor::paste::ImageLocation;
    let first = sample_folder("image-settings-a");
    let second = sample_folder("image-settings-b");
    for root in [&first, &second] {
        plinth_config::Config::save_project_image_folder(root, Some("media")).unwrap();
    }
    let mut app = blank_app(false);
    app.settings.standalone = true;
    app.set_settings_project((Some(first.clone()), None));
    app.open_settings_page(Some(SettingsPage::Images));
    app.choose_image_location(ImageLocation::WorkspaceFolder);
    app.edit_field(|f| f.insert("draft"));
    app.set_settings_project((Some(second.clone()), None));
    app.settings_leave_field();
    assert_eq!(app.image_folder_input(), "media");
    assert_eq!(
        plinth_config::Config::load_project(&second)
            .unwrap()
            .0
            .markdown_image_folder
            .as_deref(),
        Some("media")
    );
    app.settings_start_editing(Setting::ImageName);
    app.edit_field(|f| f.insert("unconfirmed"));
    app.set_settings_project((Some(first.clone()), None));
    app.settings_leave_field();
    assert_eq!(app.effective_image_name(), None);
    assert_eq!(app.image_folder_input(), "media");
    let _ = std::fs::remove_dir_all(first);
    let _ = std::fs::remove_dir_all(second);
}

#[test]
fn image_storage_custom_parent_paths_preview_the_resolved_file() {
    use plinth_editor::paste::ImageLocation;
    let root = sample_folder("image-custom-preview");
    let mut app = blank_app(false);
    app.settings.standalone = true;
    app.set_settings_project((Some(root.clone()), Some(root.join("day/Trip.md"))));
    app.open_settings_page(Some(SettingsPage::Images));
    app.choose_image_location(ImageLocation::Custom);
    app.edit_field(|f| f.insert("../pics"));
    let example = app.settings_copy_text(Setting::ImageSavePreview).unwrap();
    assert_eq!(Path::new(&example), Path::new("pics/image.png"));
    assert_eq!(
        app.settings_copy_text(Setting::ImageLinkPreview).as_deref(),
        Some("![image](../pics/image.png)")
    );
    assert!(!root.join("pics").exists());
    app.settings_cancel_field();
    app.change_image_scope();
    app.choose_image_location(ImageLocation::Custom);
    app.edit_field(|f| f.insert("../../outside"));
    assert!(app.settings_copy_text(Setting::ImageSavePreview).is_none());
    assert!(app.settings_copy_text(Setting::ImageLinkPreview).is_none());
    app.settings_cancel_field();
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn image_storage_shows_one_destination_and_honors_the_workspace_override() {
    use crate::layout::{Setting, SettingsPage};
    let root = sample_folder("image-folder-368");
    let dir = root.join("notes");
    std::fs::create_dir_all(&dir).unwrap();
    let doc = dir.join("post.md");
    std::fs::write(&doc, "").unwrap();
    plinth_config::Config::save_project_image_folder(&root, Some("attachments")).unwrap();
    let mut app = blank_app(false);
    app.config.markdown_image_folder = Some("images".into());
    app.config.markdown_image_name = Some("shot".into());
    app.open_path(&root);
    app.open_path(&doc);
    app.paste_image(b"first");
    assert_eq!(
        std::fs::read(root.join("attachments/shot.png")).unwrap(),
        b"first"
    );
    assert!(!dir.join("images/shot.png").exists());
    app.open_settings();
    app.settings_show_page(SettingsPage::Images);
    paint(&mut app);
    let layout = app.settings_layout();
    assert!(layout.row(Setting::ImageFolder).is_none());
    assert!(app.image_workspace_override());
    assert_eq!(app.image_folder_input(), "attachments");
    assert_eq!(
        Path::new(&app.settings_copy_text(Setting::ImageSavePreview).unwrap()),
        Path::new("attachments/shot.png")
    );
    app.change_image_scope();
    assert!(app.image_workspace_override());
    assert_eq!(app.image_folder_input(), "images");
    app.settings_open_menu(Setting::ImageWorkspaceOverride);
    assert!(!app.image_workspace_override());
    assert_eq!(app.image_folder_input(), "images");
    assert_eq!(
        Path::new(&app.settings_copy_text(Setting::ImageSavePreview).unwrap()),
        Path::new("notes/images/shot.png")
    );
    app.close_settings();
    app.paste_image(b"next");
    assert_eq!(std::fs::read(dir.join("images/shot.png")).unwrap(), b"next");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
#[ignore = "Uses the process-wide UI locale for a separate snapshot run"]
fn image_storage_narrow_english() {
    let previous = plinth_i18n::locale();
    plinth_i18n::set_locale(plinth_i18n::Locale::EnUs);
    image_storage_standalone_preview_tracks_edits_and_syncs_the_destination();
    plinth_i18n::set_locale(previous);
}

#[test]
fn image_storage_standalone_preview_tracks_edits_and_syncs_the_destination() {
    use crate::layout::{Setting, SettingsPage};
    use plinth_editor::paste::ImageLocation;
    let root = sample_folder("image-storage-settings");
    let dir = root.join("notes");
    std::fs::create_dir_all(&dir).unwrap();
    let doc = dir.join("Travel.md");
    std::fs::write(&doc, "").unwrap();
    let mut app = blank_app(false);
    app.config.markdown_image_folder = Some("assets".into());
    app.open_path(&root);
    app.open_path(&doc);
    let mut plinth = crate::plinth::Plinth::new(None, None);
    let main = plinth.add_detached(app);
    let settings = plinth.settings_for_test(main, SettingsPage::Images);
    settings.frame.renderer = Some(Renderer::offscreen_with_glyphs(
        740.0,
        662.0,
        SCALE,
        settings.palette.frame_bg,
        shared_default_glyphs(),
    ));
    settings.measure_fonts();
    paint(settings);
    assert!(
        settings
            .settings_layout()
            .row(Setting::ImageFolder)
            .is_none()
    );
    shoot(settings, "image-defaults");
    assert_eq!(
        settings
            .settings_copy_text(Setting::ImageLinkPreview)
            .as_deref(),
        Some("![image](assets/image.png)")
    );
    click_part(settings, SettingsPart::Action(Setting::ImageLocation));
    assert_eq!(
        settings.detail_subpage_setting(),
        Some(Setting::ImageLocation)
    );
    for location in ImageLocation::ALL {
        assert!(
            settings
                .settings_layout()
                .row(Setting::ImageBase(location))
                .is_some()
        );
    }
    shoot(settings, "image-location");
    click_part(settings, SettingsPart::Action(Setting::ImageScope));
    click_part(
        settings,
        SettingsPart::Action(Setting::ImageBase(ImageLocation::WorkspaceFolder)),
    );
    settings.edit_field(|f| f.insert("assets/${filename}"));
    assert_eq!(
        Path::new(
            &settings
                .settings_copy_text(Setting::ImageSavePreview)
                .unwrap()
        ),
        Path::new("assets/Travel/image.png")
    );
    assert_eq!(
        settings
            .settings_copy_text(Setting::ImageLinkPreview)
            .unwrap(),
        "![image](../assets/Travel/image.png)"
    );
    assert!(!root.join("assets").exists());
    settings.settings_commit_field();
    settings.settings_scroll_setting_into_view(Setting::ImageWorkspaceOverride);
    shoot(settings, "image-workspace");
    click_part(
        settings,
        SettingsPart::Action(Setting::ImageWorkspaceOverride),
    );
    settings.choose_image_location(ImageLocation::DocumentFolder);
    settings.edit_field(|f| f.insert("invalid/../outside"));
    settings.settings_commit_field();
    assert!(settings.settings.error.is_some());
    settings.settings_cancel_field();
    assert_eq!(settings.image_location(), ImageLocation::WorkspaceFolder);
    click_part(settings, SettingsPart::SubpageBack);
    click_part(settings, SettingsPart::Action(Setting::ImageDetails));
    settings.settings_start_editing(Setting::ImageName);
    settings.edit_field(|f| f.insert("shot"));
    settings.settings_commit_field();
    settings.set_segmented_choice(Setting::ImageSyntax, 1);
    settings.set_segmented_choice(Setting::ImageAlt, 1);
    assert_eq!(
        settings
            .settings_copy_text(Setting::ImageLinkPreview)
            .unwrap(),
        r#"<img src="../assets/Travel/shot.png" alt="">"#
    );
    settings.set_segmented_choice(Setting::ImageSyntax, 0);
    settings.set_segmented_choice(Setting::ImageAlt, 0);
    assert_eq!(
        settings
            .settings_copy_text(Setting::ImageLinkPreview)
            .unwrap(),
        "![shot](../assets/Travel/shot.png)"
    );
    settings.settings.scroll = 0.0;
    settings.settings_scroll_setting_into_view(Setting::ImageLinkPreview);
    shoot(settings, "image-insertion");
    click_part(settings, SettingsPart::SubpageBack);
    settings.settings.scroll = 0.0;
    shoot(settings, "image-storage");
    plinth.settle_for_test();
    let editor = plinth.app(main);
    editor.paste_image(b"content");
    assert_eq!(
        std::fs::read(root.join("assets/Travel/shot.png")).unwrap(),
        b"content"
    );
    assert_eq!(
        editor
            .editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string(),
        "![shot](../assets/Travel/shot.png)"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn workspace_image_settings_do_not_grant_downloads_or_writes_outside_the_root() {
    let dir = sample_folder("image-storage-escape");
    let root = dir.join("workspace");
    std::fs::create_dir_all(&root).unwrap();
    let note = root.join("note.md");
    std::fs::write(&note, "").unwrap();
    let mut app = blank_app(false);
    app.open_path(&root);
    app.open_path(&note);
    app.panels.project_markdown.localize_remote_images = Some(true);
    assert!(!app.effective_image_localize_remote());
    app.config.markdown_image_localize_remote = Some(true);
    assert!(app.effective_image_localize_remote());
    app.panels.project_markdown.localize_remote_images = Some(false);
    assert!(!app.effective_image_localize_remote());
    app.panels.project_image_folder = Some("../escape".into());
    app.paste_image(b"test");
    assert!(!dir.join("escape").exists());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&dir, root.join("linked")).unwrap();
        app.panels.project_image_folder = Some("linked/escape".into());
        app.paste_image(b"test");
        assert!(!dir.join("escape").exists());
    }
    assert_eq!(app.editor.active().unwrap().text().end_pos(), 0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn image_storage_failed_override_keeps_existing_files_and_global_destination() {
    let root = sample_folder("image-invalid-config");
    let config = plinth_config::WorkspaceLayout::new(&root).config_path();
    std::fs::create_dir_all(config.parent().unwrap()).unwrap();
    std::fs::write(&config, b"{broken").unwrap();
    let mut app = blank_app(false);
    app.open_path(&root);
    app.config.markdown_image_folder = Some("pics".into());
    app.open_settings();
    app.settings_show_page(SettingsPage::Images);
    app.change_image_scope();
    app.settings_open_menu(Setting::ImageWorkspaceOverride);
    assert!(matches!(
        app.settings.error,
        Some((Setting::ImageWorkspaceOverride, _))
    ));
    assert!(!app.image_workspace_override());
    assert_eq!(app.image_folder_input(), "pics");
    assert_eq!(std::fs::read(&config).unwrap(), b"{broken");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn image_storage_existing_workspace_name_is_edited_in_place_and_can_follow_global() {
    let root = sample_folder("image-workspace-name");
    let config = plinth_config::WorkspaceLayout::new(&root).config_path();
    std::fs::create_dir_all(config.parent().unwrap()).unwrap();
    std::fs::write(
        &config,
        r#"{"markdown":{"imageFolder":"attachments","imageName":"local","other":"keep"}}"#,
    )
    .unwrap();
    let mut app = blank_app(false);
    app.config.markdown_image_name = Some("global".into());
    app.open_path(&root);
    app.open_settings();
    app.settings_show_page(SettingsPage::Images);
    app.settings_start_editing(Setting::ImageName);
    assert_eq!(app.settings.editing.as_ref().unwrap().1.text(), "local");
    app.edit_field(|field| field.insert("updated"));
    app.settings_commit_field();
    app.refresh_project_markdown();
    assert_eq!(app.effective_image_name(), Some("updated"));
    assert_eq!(app.config.markdown_image_name.as_deref(), Some("global"));
    app.settings_start_editing(Setting::ImageName);
    app.edit_field(|field| {
        field.set_text("");
        true
    });
    let example = app.settings_copy_text(Setting::ImageSavePreview).unwrap();
    assert!(example.ends_with("global.png"), "{example}");
    app.settings_commit_field();
    app.refresh_project_markdown();
    assert_eq!(app.effective_image_name(), Some("global"));
    assert_eq!(app.image_folder_input(), "attachments");
    assert!(std::fs::read_to_string(config).unwrap().contains("keep"));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn workspace_attachment_controls_show_effective_values_without_mutating_global_preferences() {
    use plinth_config::{DropFileAction, ImageInsertAction, ImagePathStyle};
    let root = sample_folder("attachment-overrides");
    let config = plinth_config::WorkspaceLayout::new(&root).config_path();
    std::fs::create_dir_all(config.parent().unwrap()).unwrap();
    let original = r#"{"markdown":{"localizeRemoteImages":false,"escapeImageUrl":false,"imagePathStyle":"absolute","imageInsertAction":"keep-path","dropFileAction":"ask"}}"#;
    std::fs::write(&config, original).unwrap();
    let mut app = blank_app(false);
    app.config.markdown_image_localize_remote = Some(true);
    app.config.markdown_escape_image_url = Some(true);
    app.config.markdown_image_path_style = Some(ImagePathStyle::Relative);
    app.config.markdown_image_insert_action = Some(ImageInsertAction::CopyExternal);
    app.config.markdown_drop_file_action = Some(DropFileAction::Open);
    app.open_path(&root);
    app.open_settings();
    app.settings_show_page(SettingsPage::Images);
    paint(&mut app);
    for setting in [Setting::ImageLocalizeRemote, Setting::ImageEscapeUrl] {
        assert!(!app.switch_on(setting));
        assert!(app.setting_dimmed(setting));
        app.settings_toggle(setting);
        assert!(!app.switch_on(setting));
    }
    for setting in [Setting::ImageRelativePath, Setting::ImageInsertAction] {
        assert!(app.setting_dimmed(setting));
        app.set_segmented_choice(setting, 1);
        assert_eq!(app.segmented_index(setting), 2);
    }
    assert!(app.setting_dimmed(Setting::MarkdownDropFileAction));
    assert_eq!(app.effective_drop_file_action(), DropFileAction::Ask);
    assert_eq!(app.image_link_options().style, ImagePathStyle::Absolute);
    assert!(!app.image_link_options().escape_url);
    assert_eq!(
        app.effective_image_insert_action(),
        ImageInsertAction::KeepPath
    );
    assert_eq!(std::fs::read_to_string(&config).unwrap(), original);
    std::fs::write(config, "{}").unwrap();
    app.refresh_project_markdown();
    assert!(app.switch_on(Setting::ImageLocalizeRemote));
    assert!(app.switch_on(Setting::ImageEscapeUrl));
    assert_eq!(app.segmented_index(Setting::ImageRelativePath), 0);
    assert_eq!(app.segmented_index(Setting::ImageInsertAction), 0);
    assert_eq!(app.effective_drop_file_action(), DropFileAction::Open);
    app.settings_toggle(Setting::ImageLocalizeRemote);
    app.panels.project_markdown.localize_remote_images = Some(true);
    assert!(!app.switch_on(Setting::ImageLocalizeRemote));
    assert!(!app.setting_dimmed(Setting::ImageLocalizeRemote));
    app.settings_toggle(Setting::ImageLocalizeRemote);
    assert!(app.effective_image_localize_remote());
}

#[test]
fn reference_only_image_paste_ignores_an_unwritable_destination() {
    use std::fs;
    let dir = sample_folder("reference-only");
    let root = dir.join("workspace");
    let doc = root.join("notes/Trip.md");
    let photo = root.join("local.png");
    fs::create_dir_all(doc.parent().unwrap()).unwrap();
    fs::write(&doc, "").unwrap();
    fs::write(&photo, b"local").unwrap();
    let config = plinth_config::WorkspaceLayout::new(&root).config_path();
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    fs::write(config, r#"{"markdown":{"imageFolder":"../../outside"}}"#).unwrap();
    let mut app = blank_app(false);
    app.open_path(&root);
    app.open_path(&doc);
    let text = |app: &App| {
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string()
    };
    app.insert_picked_file(&photo);
    assert_eq!(text(&app), "![local](../local.png)");
    app.select(0, 0);
    app.insert_dropped_file_link(&photo);
    assert_eq!(text(&app), "![local](../local.png)".repeat(2));
    let external = dir.join("external.png");
    fs::write(&external, b"outside").unwrap();
    app.paste_files(std::slice::from_ref(&external));
    assert_eq!(text(&app), "![local](../local.png)".repeat(2));
    assert!(!dir.join("outside").exists());
    assert_eq!(fs::read(&external).unwrap(), b"outside");
    app.config.markdown_image_insert_action = Some(plinth_config::ImageInsertAction::KeepPath);
    app.paste_files(&[external]);
    assert!(text(&app).contains("external.png"));
    assert_eq!(fs::read(photo).unwrap(), b"local");
}

#[test]
fn pasted_html_clipboard_image_round_trips_through_preview_and_cleanup() {
    let root = sample_folder("paste-html-target");
    let note = root.join("Trip.md");
    std::fs::write(&note, "").unwrap();
    let mut app = blank_app(false);
    app.open_path(&root);
    app.open_path(&note);
    app.config.markdown_image_html = Some(true);
    app.config.markdown_image_name = Some("Plan#1%20".into());
    let preview = app.settings_copy_text(Setting::ImageLinkPreview).unwrap();
    app.paste_image(b"clipboard");
    let text = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string();
    assert_eq!(preview, text);
    let src = plinth_preview::note_links::extract_raw_targets(&text);
    let path = plinth_preview::links::local_target(Some(&note), &src[0]).unwrap();
    assert_eq!(path.file_name().unwrap(), "Plan#1%20.png");
    assert_eq!(std::fs::read(path).unwrap(), b"clipboard");
    assert!(app.find_unused_images().unwrap().1.is_empty());
}

#[test]
fn image_storage_default_page_keeps_infrequent_options_searchable() {
    let mut app = blank_app(false);
    app.open_settings();
    app.settings_show_page(SettingsPage::Images);
    let layout = app.settings_layout();
    assert_eq!(layout.groups.len(), 2);
    assert!(layout.row(Setting::ImageSyntax).is_none());
    assert!(layout.row(Setting::ImageWorkspaceOverride).is_none());
    assert!(layout.row(Setting::ImageLinkPreview).is_none());
    app.settings.search.set_text(Setting::ImageSyntax.label());
    app.settings_search_changed();
    assert!(app.settings_layout().row(Setting::ImageSyntax).is_some());
    app.settings_open_result(Setting::ImageSyntax);
    assert!(app.settings_layout().row(Setting::ImageSyntax).is_some());
}

#[test]
fn image_storage_scope_change_does_not_write_before_confirmation() {
    let root = sample_folder("image-scope-draft");
    let mut app = blank_app(false);
    app.open_path(&root);
    app.config.markdown_image_folder = Some("pictures".into());
    app.open_settings();
    app.settings_show_page(SettingsPage::Images);
    app.change_image_scope();
    assert!(!app.image_workspace_override());
    assert_eq!(app.image_folder_input(), "pictures");
    let config = plinth_config::WorkspaceLayout::new(&root).config_path();
    assert!(!config.exists());
    app.choose_image_location(plinth_editor::paste::ImageLocation::WorkspaceFolder);
    app.edit_field(|f| f.insert("pending"));
    app.settings_commit_field();
    assert_eq!(app.image_folder_input(), "pending");
    assert_eq!(app.image_destination().1, "pictures");
    app.change_image_scope();
    assert!(app.settings.image_draft.is_none());
    assert_eq!(app.image_folder_input(), "pictures");
    assert!(!config.exists());
    app.change_image_scope();
    app.close_settings();
    assert!(app.settings.image_draft.is_none());
    assert!(!config.exists());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn image_storage_fresh_profile_seeds_once_and_creates_assets_only_on_paste() {
    let root = sample_folder("fresh-image-profile");
    let file = root.join("config/config.json");
    let state = root.join("state.json");
    let registry = root.join("workspaces.json");
    crate::seed_image_folder(&file, &state, &registry).unwrap();
    let (config, errors) = Config::load_from(&file);
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(config.markdown_image_folder.as_deref(), Some("assets"));
    let mut app = blank_app(false);
    app.config = config;
    let dir = root.join("notes");
    std::fs::create_dir_all(&dir).unwrap();
    let doc = dir.join("note.md");
    std::fs::write(&doc, "").unwrap();
    app.open_path(&root);
    app.open_path(&doc);
    assert!(!dir.join("assets").exists());
    assert_eq!(
        app.settings_copy_text(Setting::ImageLinkPreview).as_deref(),
        Some("![image](assets/image.png)")
    );
    assert!(!app.switch_on(Setting::RemoteImages));
    assert!(!app.switch_on(Setting::ImageLocalizeRemote));
    assert!(!app.switch_on(Setting::ImageAskName));
    app.paste_image(b"one");
    app.paste_image(b"two");
    assert_eq!(std::fs::read(dir.join("assets/image.png")).unwrap(), b"one");
    assert_eq!(
        std::fs::read(dir.join("assets/image-1.png")).unwrap(),
        b"two"
    );
    assert!(!root.join("assets").exists());
    let before = app.config.clone();
    app.config.markdown_image_folder = None;
    app.config.save_to(&file, &before).unwrap();
    crate::seed_image_folder(&file, &state, &registry).unwrap();
    assert!(Config::load_from(&file).0.markdown_image_folder.is_none());
}

#[test]
fn image_storage_preserves_legacy_profiles_including_missing_keys_and_invalid_config() {
    let root = sample_folder("legacy-image-profile");
    let file = root.join("config.json");
    let state = root.join("state.json");
    let registry = root.join("workspaces.json");
    for existing in [&state, &registry] {
        std::fs::write(existing, b"{}").unwrap();
        crate::seed_image_folder(&file, &state, &registry).unwrap();
        assert!(!file.exists());
        std::fs::remove_file(existing).unwrap();
    }
    for raw in [
        "{}",
        "{broken",
        r#"{"markdown":{"imageFolder":"images"},"unknown":1}"#,
        r#"{"markdown":{"imageFolder":"${filename}.assets"}}"#,
    ] {
        std::fs::write(&file, raw).unwrap();
        crate::seed_image_folder(&file, &state, &registry).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), raw.as_bytes());
    }
}

#[test]
fn image_storage_scope_draft_never_copies_private_paths_or_overwrites_a_newer_choice() {
    let root = sample_folder("image-draft-race");
    let mut app = blank_app(false);
    app.open_path(&root);
    app.open_settings();
    app.settings_show_page(SettingsPage::Images);
    let private = root.join("private").display().to_string();
    app.config.markdown_image_folder = Some(private.clone());
    app.change_image_scope();
    assert_eq!(app.image_folder_input(), "assets");
    Config::save_project_image_folder(&root, Some("newer")).unwrap();
    let config = plinth_config::WorkspaceLayout::new(&root).config_path();
    let before = std::fs::read(&config).unwrap();
    app.settings_open_menu(Setting::ImageWorkspaceOverride);
    assert_eq!(std::fs::read(&config).unwrap(), before);
    assert!(app.settings.error.is_some());
    assert_eq!(app.image_folder_input(), "newer");
    assert_eq!(app.config.markdown_image_folder, Some(private));
    app.change_image_scope();
    assert!(app.restoring_image_location());
    app.change_image_scope();
    assert_eq!(std::fs::read(&config).unwrap(), before);
    assert_eq!(app.image_folder_input(), "newer");
}

#[test]
fn image_storage_scope_draft_is_bound_to_its_workspace_and_cancelled_on_navigation() {
    let first = sample_folder("scope-1");
    let second = sample_folder("scope-2");
    let mut app = blank_app(false);
    app.settings.standalone = true;
    app.set_settings_project((Some(first.clone()), None));
    app.open_settings_page(Some(SettingsPage::Images));
    app.change_image_scope();
    app.choose_image_location(plinth_editor::paste::ImageLocation::WorkspaceFolder);
    app.edit_field(|f| f.insert("pending"));
    app.set_settings_project((Some(second.clone()), None));
    app.settings_leave_field();
    assert!(app.settings.image_draft.is_none());
    app.settings_open_menu(Setting::ImageWorkspaceOverride);
    app.change_image_scope();
    app.settings_show_page(SettingsPage::General);
    assert!(app.settings.image_draft.is_none());
    for root in [&first, &second] {
        assert!(
            !plinth_config::WorkspaceLayout::new(root)
                .config_path()
                .exists()
        );
    }
}

#[test]
fn image_storage_invalid_draft_never_applies_a_fallback_on_blur() {
    let root = sample_folder("bad-image-draft");
    let mut app = blank_app(false);
    app.open_path(&root);
    app.open_settings_page(Some(SettingsPage::Images));
    app.settings_open_menu(Setting::ImageLocation);
    app.change_image_scope();
    app.choose_image_location(plinth_editor::paste::ImageLocation::WorkspaceFolder);
    app.edit_field(|f| f.insert("../outside"));
    app.settings_scroll_setting_into_view(Setting::ImageWorkspaceOverride);
    click_part(
        &mut app,
        SettingsPart::Action(Setting::ImageWorkspaceOverride),
    );
    assert!(app.settings.error.is_some());
    assert!(!app.image_workspace_override());
    assert!(
        !plinth_config::WorkspaceLayout::new(&root)
            .config_path()
            .exists()
    );
}

#[test]
fn image_storage_entries_navigate_and_return_without_mutating_legacy_paths() {
    let mut app = blank_app(false);
    app.config.markdown_image_folder = Some("../shared/${filename}".into());
    let before = app.config.clone();
    app.open_settings_page(Some(SettingsPage::Images));
    for entry in [Setting::ImageDetails, Setting::ImageLocation] {
        app.settings.selected = entry;
        app.settings_activate();
        assert_eq!(app.detail_subpage_setting(), Some(entry));
        let layout = app.settings_layout();
        assert!(layout.subpage_back.is_some());
        assert!(layout.row(Setting::RemoteImages).is_none());
        assert_eq!(
            layout.row(Setting::ImageName).is_some(),
            entry == Setting::ImageDetails
        );
        assert_eq!(
            layout.row(Setting::ImageFolder).is_some(),
            entry == Setting::ImageLocation
        );
        click_part(&mut app, SettingsPart::SubpageBack);
        assert_eq!(app.settings.selected, entry);
        assert!(app.settings_layout().subpage_back.is_none());
    }
    assert_eq!(app.config, before);
}

#[cfg(not(target_arch = "wasm32"))]
mod folders;
