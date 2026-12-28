use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::app::import::ImportFormat;

use super::app_with;

static IMPORT_SEQ: AtomicU64 = AtomicU64::new(1);

fn temp_dir(name: &str) -> PathBuf {
    let seq = IMPORT_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "plinth-app-import-{}-{}-{seq}",
        name,
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn import_into_workspace_writes_non_destructively_and_respects_open_after() {
    let dir = temp_dir("workflow");
    let workspace = dir.join("workspace");
    let source = dir.join("NotionExport");
    let db_dir = source.join("Projects 0123456789abcdef0123456789abcdef");
    std::fs::create_dir_all(&workspace).unwrap();
    std::fs::create_dir_all(&db_dir).unwrap();
    std::fs::write(workspace.join("existing.md"), "# Workspace Note\n").unwrap();

    std::fs::write(
        source.join("Index aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.md"),
        "# Index\n\n<aside>Tip</aside>\n\nSee [Task](Projects%200123456789abcdef0123456789abcdef/Task%20bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb.md).\n",
    )
    .unwrap();
    std::fs::write(
        source.join("Projects 0123456789abcdef0123456789abcdef.csv"),
        "Name,Status\nTask,Done\n",
    )
    .unwrap();
    std::fs::write(
        db_dir.join("Task bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb.md"),
        "# Task\n\nDetails\n",
    )
    .unwrap();

    let mut app = app_with(&workspace, false);
    app.config.import_open_after = Some(true);
    app.config.import_localize_images = Some(false);
    app.finish_import(ImportFormat::Auto, source.clone());

    let first_out = workspace.join("Imported/NotionExport");
    assert!(first_out.join("Index.md").is_file());
    assert!(first_out.join("import-report.md").is_file());
    let task_md = std::fs::read_to_string(first_out.join("Projects/Task.md")).unwrap();
    assert!(task_md.contains("status: Done"), "{task_md}");
    assert!(app.editor.active().is_some());

    // Running import again must allocate a sibling folder instead of overwriting the first import.
    let active_before = app.editor.active().and_then(|d| d.path.clone());
    app.config.import_open_after = Some(false);
    app.finish_import(ImportFormat::Notion, source);

    let second_out = workspace.join("Imported/NotionExport-2");
    assert!(second_out.join("Index.md").is_file());
    assert!(second_out.join("import-report.md").is_file());
    assert_eq!(
        app.editor.active().and_then(|d| d.path.clone()),
        active_before
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn polish_batch_import_uses_each_note_and_preserves_shared_sources() {
    let dir = temp_dir("per-note-images");
    let workspace = dir.join("ws");
    let source = dir.join("bundle");
    std::fs::create_dir_all(&workspace).unwrap();
    std::fs::create_dir_all(source.join("sub")).unwrap();
    let text =
        "![first](../one.png) ![again](../one.png) ![second](../two.png)\n[download](../one.png)\n";
    for name in ["A", "B"] {
        std::fs::write(source.join(format!("sub/{name}.md")), text).unwrap();
    }
    std::fs::write(source.join("one.png"), b"one").unwrap();
    std::fs::write(source.join("two.png"), b"two").unwrap();
    let mut app = app_with(&workspace, false);
    app.config.markdown_image_folder = Some("images/${filename}/${date}".into());
    app.config.markdown_image_name = Some("photo-${filename}".into());
    app.config.import_open_after = Some(false);
    app.finish_import(ImportFormat::MarkdownFolder, source.clone());
    let out = workspace.join("Imported/bundle/sub");
    for name in ["A", "B"] {
        let note = std::fs::read_to_string(out.join(format!("{name}.md"))).unwrap();
        let targets: Vec<_> = note
            .split("](")
            .skip(1)
            .map(|s| s.split(')').next().unwrap())
            .collect();
        assert_eq!(targets.len(), 4);
        assert_eq!(targets[0], targets[1]);
        assert_ne!(targets[0], targets[2]);
        for (index, target) in targets.iter().enumerate() {
            assert!(target.starts_with(&format!("images/{name}/")), "{note}");
            let date = target.split('/').nth(2).unwrap();
            assert_eq!(date.len(), 8);
            assert!(date.bytes().all(|b| b.is_ascii_digit()));
            assert!(target.contains(&format!("/photo-{name}")));
            assert_eq!(
                std::fs::read(out.join(target)).unwrap(),
                if index == 2 { b"two" } else { b"one" }
            );
        }
        assert_eq!(
            std::fs::read_to_string(source.join(format!("sub/{name}.md"))).unwrap(),
            text
        );
    }
    assert_eq!(std::fs::read(source.join("one.png")).unwrap(), b"one");
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[test]
fn polish_import_does_not_follow_a_workspace_destination_symlink() {
    let dir = temp_dir("linked-import");
    let workspace = dir.join("ws");
    let source = dir.join("bundle");
    let outside = dir.join("outside");
    for folder in [&workspace, &source, &outside] {
        std::fs::create_dir(folder).unwrap();
    }
    std::fs::write(source.join("note.md"), "original").unwrap();
    std::os::unix::fs::symlink(&outside, workspace.join("Imported")).unwrap();
    let mut app = app_with(&workspace, false);
    app.finish_import(ImportFormat::MarkdownFolder, source.clone());
    assert!(std::fs::read_dir(outside).unwrap().next().is_none());
    assert_eq!(std::fs::read(source.join("note.md")).unwrap(), b"original");
    std::fs::remove_dir_all(dir).unwrap();
}
