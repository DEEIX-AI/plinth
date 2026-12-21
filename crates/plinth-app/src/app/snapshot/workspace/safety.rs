//! 附加工作区的文件写入、引用与清理边界。

use super::*;

#[test]
fn attached_save_and_save_as_use_the_destination_lock() {
    let (mut app, a, b) = attached_workspace("save-owner");
    let path = b.join("note.md");
    app.open_path(&path);
    let id = app.editor.active().unwrap().id;
    app.run(plinth_editor::Command::Insert("edit ".into()));
    let lock = plinth_config::WorkspaceLayout::new(&b)
        .try_acquire_lock()
        .unwrap()
        .unwrap();
    assert!(!app.save_document(id, None));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "p1needle\n");
    let save_as = b.join("new.md");
    assert!(!app.save_document(id, Some(save_as.clone())));
    assert!(!save_as.exists());
    drop(lock);
    let _a = plinth_config::WorkspaceLayout::new(&a)
        .try_acquire_lock()
        .unwrap()
        .unwrap();
    assert!(app.save_document(id, None));
    assert!(std::fs::read_to_string(path).unwrap().contains("edit "));
}

#[test]
fn attached_base_property_respects_lock_encoding_and_history() {
    use plinth_preview::markdown::properties::Kind;
    let (mut app, _, b) = attached_workspace("base-owner");
    let path = b.join("note.md");
    let before = "---\r\ntitle: draft\r\n---\r\n正文\r\n";
    let encoding = plinth_editor::Encoding::Utf16Le;
    let bytes = plinth_editor::encoding::encode(before, encoding).unwrap();
    std::fs::write(&path, &bytes).unwrap();
    let history = b.join(".history");
    app.history.local_history_root = Some(history.clone());
    let lock = plinth_config::WorkspaceLayout::new(&b)
        .try_acquire_lock()
        .unwrap()
        .unwrap();
    assert!(!app.write_note_property(&path, "title", Kind::Text, "ready"));
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    drop(lock);
    assert!(app.write_note_property(&path, "title", Kind::Text, "ready"));
    let (updated, actual_encoding) =
        plinth_editor::encoding::decode_unknown(&std::fs::read(&path).unwrap());
    assert_eq!(actual_encoding, encoding);
    assert!(updated.contains("ready") && updated.ends_with("正文\r\n"));
    // 历史面板只展示文本，同时间戳的原始副本保留 UTF-16 字节和 BOM。
    let snapshots = crate::app::workspace::local_history::list_snapshots(&history, &path);
    assert_eq!(snapshots.len(), 1);
    let saved = &snapshots[0];
    assert_eq!(std::fs::read_to_string(&saved.path).unwrap(), before);
    let digest = plinth_editor::FileRevision::of(&bytes).hex();
    let original = saved.path.with_extension(format!("{digest}.original"));
    assert_eq!(std::fs::read(original).unwrap(), bytes);
}

#[test]
fn attached_relocation_scans_and_locks_only_its_owner() {
    let (mut app, a, b) = attached_workspace("link-owner");
    let old = b.join("Old.md");
    let new = b.join("New.md");
    std::fs::write(&new, "new").unwrap();
    for root in [&a, &b] {
        std::fs::write(root.join("note.md"), "[[Old]]").unwrap();
    }
    app.config.auto_update_links_on_rename = Some(plinth_config::LinkUpdatePolicy::Always);
    let lock = plinth_config::WorkspaceLayout::new(&b)
        .try_acquire_lock()
        .unwrap()
        .unwrap();
    app.paths_moved(&old, &new);
    assert_eq!(
        std::fs::read_to_string(b.join("note.md")).unwrap(),
        "[[Old]]"
    );
    drop(lock);
    let _a = plinth_config::WorkspaceLayout::new(&a)
        .try_acquire_lock()
        .unwrap()
        .unwrap();
    app.paths_moved(&old, &new);
    assert_eq!(
        std::fs::read_to_string(b.join("note.md")).unwrap(),
        "[[New]]"
    );
    assert_eq!(
        std::fs::read_to_string(a.join("note.md")).unwrap(),
        "[[Old]]"
    );
}

#[test]
fn attached_cleanup_scans_cross_folder_references_and_rechecks_scope() {
    let (mut app, a, b) = attached_workspace("cleanup-owner");
    let image = a.join("kept.png");
    std::fs::write(&image, b"img").unwrap();
    std::fs::write(b.join("note.md"), "![img](../A/kept.png)").unwrap();
    assert!(app.find_unused_images().unwrap().1.is_empty());
    std::fs::write(b.join("note.md"), "").unwrap();
    assert_eq!(
        app.find_unused_images().unwrap().1,
        std::slice::from_ref(&image)
    );
    let plan = app.image_cleanup_plan().unwrap();
    app.editor.workspace.as_mut().unwrap().remove_folder(&b);
    app.confirm_unused_images(plan);
    assert!(image.exists());
    app.add_folder(&b);
    let huge = b.join("huge.md");
    std::fs::File::create(&huge)
        .unwrap()
        .set_len((4 << 20) + 1)
        .unwrap();
    assert!(app.find_unused_images().is_err());
    std::fs::remove_file(huge).unwrap();
    app.open_path(&b.join("note.md"));
    assert_eq!(app.find_unused_images().unwrap().0, b);
}

#[test]
fn attached_wiki_embed_uses_the_active_folder_for_explicit_paths() {
    let (mut app, a, b) = attached_workspace("embed-owner");
    for root in [&a, &b] {
        std::fs::create_dir(root.join("sub")).unwrap();
        std::fs::write(root.join("sub/Plan.md"), "# Plan").unwrap();
    }
    let source = b.join("note.md");
    app.open_path(&source);
    app.ensure_note_links();
    app.poll_note_links();
    let embed = format!("{}sub/Plan", plinth_typeset::NOTE_EMBED_OPEN);
    app.open_markdown_link_target(&embed);
    assert_eq!(
        app.editor.active().unwrap().path.as_ref(),
        Some(&b.join("sub/Plan.md"))
    );
}

#[test]
fn incomplete_backlinks_remain_unknown_until_the_omitted_note_is_read() {
    let (mut app, _, b) = attached_workspace("backlinks-owner");
    let source = b.join("source.md");
    std::fs::File::create(&source)
        .unwrap()
        .set_len((4 << 20) + 1)
        .unwrap();
    app.open_path(&b.join("note.md"));
    app.ensure_note_links();
    app.poll_note_links();
    assert_eq!(app.active_backlink_count(), None);
    assert!(app.active_backlinks().is_none());
    std::fs::write(&source, "[[note]]").unwrap();
    app.note_links_changed(false, std::slice::from_ref(&source));
    app.poll_note_links();
    assert_eq!(app.active_backlink_count(), Some(1));
    std::fs::remove_file(&source).unwrap();
    app.note_links_changed(false, &[source]);
    app.poll_note_links();
    assert_eq!(app.active_backlink_count(), Some(0));
}

#[test]
fn attached_tree_operations_lock_source_destination_and_trash() {
    let (mut app, a, b) = attached_workspace("tree-owner");
    let from = b.join("old.md");
    std::fs::write(&from, "old").unwrap();
    let lock = plinth_config::WorkspaceLayout::new(&b)
        .try_acquire_lock()
        .unwrap()
        .unwrap();
    app.submit_rename(&from, "new.md");
    assert!(from.exists());
    assert!(!app.create_note_in_dir(b.clone(), false));
    app.move_entries(std::slice::from_ref(&from), &a);
    assert!(from.exists());
    let to_move = a.join("move.md");
    std::fs::write(&to_move, "move").unwrap();
    app.move_entries(std::slice::from_ref(&to_move), &b);
    assert!(to_move.exists());
    app.config.confirm_delete = Some(false);
    app.config.trash_destination = Some(plinth_config::TrashDestination::WorkspaceTrash);
    app.ask_delete_all(vec![a.join("note.md"), b.join("note.md")], false);
    assert!(a.join(".trash/note.md").exists());
    assert!(b.join("note.md").exists());
    drop(lock);
    app.submit_rename(&from, "new.md");
    assert!(b.join("new.md").exists());
    app.move_entries(&[to_move], &b);
    assert!(b.join("move.md").exists());
}

#[test]
fn attached_base_creation_and_pasted_images_respect_the_target_folder() {
    let (mut app, a, b) = attached_workspace("base-create-owner");
    app.open_path(&b.join("note.md"));
    app.panels.project_image_folder = Some("assets".into());
    let target = app.markdown_image_folder().unwrap();
    assert!(target.starts_with(&b), "{target:?}");
    let lock = plinth_config::WorkspaceLayout::new(&b)
        .try_acquire_lock()
        .unwrap()
        .unwrap();
    app.create_new_base_file(&b);
    app.paste_image(b"png");
    assert!(!target.exists());
    assert_eq!(std::fs::read_dir(&b).unwrap().count(), 1);
    drop(lock);
    let _a = plinth_config::WorkspaceLayout::new(&a)
        .try_acquire_lock()
        .unwrap()
        .unwrap();
    app.paste_image(b"png");
    assert_eq!(std::fs::read_dir(target).unwrap().count(), 1);
    app.create_new_base_file(&b);
    assert!(
        app.editor
            .active()
            .unwrap()
            .path
            .as_ref()
            .unwrap()
            .extension()
            .unwrap()
            == "base"
    );
}
