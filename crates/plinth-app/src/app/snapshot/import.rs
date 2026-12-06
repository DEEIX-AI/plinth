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

#[cfg(target_os = "macos")]
#[test]
fn desktop_menu_enables_import_without_an_open_document() {
    use crate::keymap::Action;

    let empty = super::blank_app(false);
    for action in [
        Action::ImportAuto,
        Action::ImportNotion,
        Action::ImportFeishu,
        Action::ImportDocx,
        Action::ImportMarkdownFolder,
    ] {
        assert!(
            empty.desktop_menu_state(action).enabled,
            "{action:?} must stay enabled even without an open document"
        );
    }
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
