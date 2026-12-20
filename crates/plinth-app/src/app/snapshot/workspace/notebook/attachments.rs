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
