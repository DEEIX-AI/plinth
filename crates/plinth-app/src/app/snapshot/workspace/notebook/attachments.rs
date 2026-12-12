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
    let settings_layout = app.settings_layout();
    let row_y = settings_layout
        .row(crate::layout::Setting::WorkspaceImageFolder)
        .unwrap()
        .control
        .y;
    let max_scroll = app.settings_scroll_area().1;
    app.settings.scroll = (row_y - settings_layout.body.y - 40.0).clamp(0.0, max_scroll);
    paint(&mut app);
    click_part(
        &mut app,
        crate::layout::SettingsPart::Field(crate::layout::Setting::WorkspaceImageFolder),
    );
    app.edit_field(|f| {
        f.select_all();
        f.insert("attachments")
    });
    app.settings_commit_field();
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

static TRASH_CAPTURE: std::sync::Mutex<()> = std::sync::Mutex::new(());
static TRASH_CAPTURE_LOG: std::sync::Mutex<Option<std::sync::Arc<std::sync::Mutex<Vec<PathBuf>>>>> =
    std::sync::Mutex::new(None);
