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
    assert!(!workspace.join("Imported").exists());
    assert!(
        app.overlays
            .alert
            .as_ref()
            .unwrap()
            .detail
            .contains("NotionExport")
    );
    press(&mut app, winit::keyboard::NamedKey::Enter);
    assert!(first_out.join("Index.md").is_file());
    assert!(first_out.join("import-report.md").is_file());
    let task_md = std::fs::read_to_string(first_out.join("Projects/Task.md")).unwrap();
    assert!(task_md.contains("status: Done"), "{task_md}");
    assert!(app.editor.active().is_some());

    // Running import again must allocate a sibling folder instead of overwriting the first import.
    press(&mut app, winit::keyboard::NamedKey::Escape);
    let active_before = app.editor.active().and_then(|d| d.path.clone());
    app.config.import_open_after = Some(false);
    app.finish_import(ImportFormat::Notion, source);

    let second_out = workspace.join("Imported/NotionExport-2");
    assert!(
        app.overlays
            .alert
            .as_ref()
            .unwrap()
            .detail
            .contains("NotionExport-2")
    );
    press(&mut app, winit::keyboard::NamedKey::Enter);
    assert!(second_out.join("Index.md").is_file());
    assert!(second_out.join("import-report.md").is_file());
    assert_eq!(
        app.editor.active().and_then(|d| d.path.clone()),
        active_before
    );

    let _ = std::fs::remove_dir_all(&dir);
}

fn press(app: &mut crate::app::App, key: winit::keyboard::NamedKey) {
    assert!(app.alert_key(&winit::keyboard::Key::Named(key), false));
}

fn choose(app: &mut crate::app::App, index: usize) {
    super::paint(app);
    let rect = app
        .overlays
        .alert
        .as_ref()
        .unwrap()
        .hits
        .rect_of(&crate::app::AlertPart::Button(index))
        .unwrap();
    super::click(app, (rect.x + rect.w / 2., rect.y + rect.h / 2.));
}

#[test]
fn folder_import_reviews_warnings_switches_format_and_opens_actual_report() {
    use winit::keyboard::NamedKey;
    let dir = temp_dir("folder");
    let workspace = dir.join("workspace");
    let source = dir.join("Vault");
    std::fs::create_dir_all(&workspace).unwrap();
    std::fs::create_dir_all(source.join(".obsidian")).unwrap();
    let original = "![[cat.png]]\n![web](https://example.invalid/test.png)";
    std::fs::write(source.join("import-report.md"), original).unwrap();
    std::fs::write(source.join("cat.png"), b"image").unwrap();
    std::fs::write(source.join(".obsidian/config.json"), b"secret").unwrap();
    let mut app = app_with(&workspace, false);
    app.config.import_localize_images = Some(true);
    app.config.import_open_after = Some(false);
    app.finish_import(ImportFormat::MarkdownFolder, source.clone());
    assert!(
        app.overlays
            .alert
            .as_ref()
            .unwrap()
            .detail
            .contains("import-report-2.md")
    );
    choose(&mut app, 1);
    choose(&mut app, 0);
    choose(&mut app, 0);
    assert!(
        app.overlays
            .alert
            .as_ref()
            .unwrap()
            .detail
            .contains(".obsidian")
    );
    press(&mut app, NamedKey::Escape);
    choose(&mut app, 1);
    choose(&mut app, 2);
    choose(&mut app, 1);
    assert!(!workspace.join("Imported").exists());
    press(&mut app, NamedKey::Enter);
    let out = workspace.join("Imported/Vault");
    assert!(!out.join(".obsidian").exists());
    assert!(
        std::fs::read_to_string(out.join("import-report.md"))
            .unwrap()
            .contains("https://example.invalid/test.png")
    );
    assert_eq!(
        std::fs::read_to_string(source.join("import-report.md")).unwrap(),
        original
    );
    choose(&mut app, 0);
    assert_eq!(
        app.editor.active().unwrap().path.as_ref().unwrap(),
        &plinth_config::files::canonicalize(out.join("import-report-2.md")).unwrap()
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn cancel_stale_source_and_workspace_lock_do_not_create_an_import() {
    use winit::keyboard::NamedKey;
    let dir = temp_dir("guard");
    let workspace = dir.join("workspace");
    let source = dir.join("note.md");
    std::fs::create_dir_all(&workspace).unwrap();
    std::fs::write(&source, "original").unwrap();
    let mut app = app_with(&workspace, false);
    app.finish_import(ImportFormat::Auto, source.clone());
    press(&mut app, NamedKey::Escape);
    assert!(app.overlays.alert.is_none());
    app.finish_import(ImportFormat::Auto, source.clone());
    std::fs::write(&source, "changed").unwrap();
    press(&mut app, NamedKey::Enter);
    assert!(!workspace.join("Imported").exists());
    press(&mut app, NamedKey::Escape);
    let lock = plinth_config::WorkspaceLayout::new(&workspace)
        .try_write_lock()
        .unwrap();
    app.finish_import(ImportFormat::Auto, source.clone());
    press(&mut app, NamedKey::Enter);
    assert!(!workspace.join("Imported").exists());
    drop(lock);
    press(&mut app, NamedKey::Escape);
    app.finish_import(ImportFormat::Auto, source);
    let other = dir.join("other");
    std::fs::create_dir(&other).unwrap();
    app.open_folder_now(&other);
    press(&mut app, NamedKey::Enter);
    assert!(!workspace.join("Imported").exists());
    assert!(!other.join("Imported").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn narrow_import_review_supports_opening_original_without_copy() {
    // Locale is process-wide. Run this test alone in a child for each language.
    let Ok(tag) = std::env::var("PLINTH_TEST_IMPORT_LOCALE") else {
        for locale in ["en-US", "zh-CN"] {
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    concat!(
                        module_path!(),
                        "::narrow_import_review_supports_opening_original_without_copy"
                    )
                    .split_once("::")
                    .unwrap()
                    .1,
                ])
                .env("PLINTH_TEST_IMPORT_LOCALE", locale)
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&result.stdout);
            assert!(
                result.status.success() && stdout.contains("1 passed"),
                "{locale} {stdout} {}",
                String::from_utf8_lossy(&result.stderr)
            );
        }
        return;
    };
    let dir = temp_dir("narrow");
    let source = dir.join("笔记 Vault");
    std::fs::create_dir(&source).unwrap();
    std::fs::write(source.join("a.md"), "hello").unwrap();
    let mut app = super::blank_app(false);
    plinth_i18n::set_locale(if tag == "zh-CN" {
        plinth_i18n::Locale::ZhCn
    } else {
        plinth_i18n::Locale::EnUs
    });
    app.frame.renderer = Some(plinth_render::Renderer::offscreen_with_glyphs(
        390.,
        680.,
        super::SCALE,
        app.palette.frame_bg,
        super::shared_default_glyphs(),
    ));
    app.relayout();
    app.finish_import(ImportFormat::MarkdownFolder, source.clone());
    super::paint(&mut app);
    let alert = app.overlays.alert.as_ref().unwrap();
    assert_eq!(alert.buttons.len(), 4);
    assert!(alert.detail.contains("Markdown"));
    for index in 0..4 {
        let rect = alert
            .hits
            .rect_of(&crate::app::AlertPart::Button(index))
            .unwrap();
        assert!(
            rect.x >= 0. && rect.y >= 0. && rect.x + rect.w <= 390. && rect.y + rect.h <= 680.,
            "{rect:?}"
        );
    }
    choose(&mut app, 2);
    assert_eq!(
        app.editor.root(),
        Some(
            plinth_config::files::canonicalize(&source)
                .unwrap()
                .as_path()
        )
    );
    assert!(!dir.join("笔记 Vault-imported").exists());

    let bundle = dir.join("bundle");
    std::fs::create_dir_all(bundle.join(".obsidian")).unwrap();
    std::fs::write(bundle.join("import-report.md"), "![missing](gone.png)").unwrap();
    app.finish_import(ImportFormat::Auto, bundle);
    let (title, diagnosis, evidence) = if tag == "zh-CN" {
        ("# 导入报告", "无法解析本地链接", "检测到通用 Markdown 笔记")
    } else {
        (
            "# Import Report",
            "Unresolved local link",
            "Generic Markdown source",
        )
    };
    assert!(
        app.overlays
            .alert
            .as_ref()
            .unwrap()
            .detail
            .contains(diagnosis)
    );
    choose(&mut app, 1);
    assert!(
        app.overlays
            .alert
            .as_ref()
            .unwrap()
            .detail
            .contains(evidence)
    );
    press(&mut app, winit::keyboard::NamedKey::Escape);
    press(&mut app, winit::keyboard::NamedKey::Enter);
    let report =
        std::fs::read_to_string(source.join("Imported/bundle/import-report-2.md")).unwrap();
    assert!(
        report.starts_with(title) && report.contains(diagnosis) && report.contains("gone.png"),
        "{report}"
    );
    if tag == "zh-CN" {
        assert!(!report.contains("Skipped") && !report.contains("Warnings"));
    }
    let _ = std::fs::remove_dir_all(dir);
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
    assert!(!workspace.join("Imported").exists());
    press(&mut app, winit::keyboard::NamedKey::Enter);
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
    assert_eq!(
        app.overlays.alert.as_ref().unwrap().message,
        plinth_i18n::t!("import-unavailable")
    );
    assert!(std::fs::read_dir(outside).unwrap().next().is_none());
    assert_eq!(std::fs::read(source.join("note.md")).unwrap(), b"original");
    std::fs::remove_dir_all(dir).unwrap();
}
