//! 文档导出与预设切换的测试：复制为便携富文本、后台线程导出快照与菜单可用性。

use std::path::PathBuf;

use super::*;
use crate::app::export::ExportFormat;
use crate::app::input::context_menu::MenuCommand;
use crate::keymap::Action;

fn temp_dir(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("plinth-export-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn copy_as_rich_text_populates_inline_html_clipboard() {
    let dir = temp_dir("rich-copy");
    let note = dir.join("snippet.md");
    std::fs::write(&note, "# Title\n\nHello **world** with `code`.\n").unwrap();

    let mut app = app_with(&note, false);
    app.run_action(Action::MarkdownCopyRich);

    let html = app
        .clipboard
        .copied_html
        .as_deref()
        .expect("rich HTML copied to clipboard");
    let plain = app
        .clipboard
        .copied
        .as_deref()
        .expect("plain fallback copied to clipboard");
    assert!(html.contains("<section style="));
    assert!(html.contains("<strong"));
    assert!(html.contains("<code"));
    assert!(plain.contains("Hello world with code."));

    // Copy as Plain Text strips Markdown syntax markers.
    assert!(app.run_action(Action::MarkdownCopyPlain));
    let plain_copy = app.clipboard.copied.as_deref().unwrap();
    assert_eq!(plain_copy, "Title\nHello world with code.");
    assert!(app.clipboard.copied_html.is_none());

    // Copy as HTML places semantic HTML markup on the text clipboard.
    assert!(app.run_action(Action::MarkdownCopyHtml));
    let html_copy = app.clipboard.copied.as_deref().unwrap();
    assert!(html_copy.contains("<h1>Title</h1>"), "{html_copy}");
    assert!(html_copy.contains("<strong>world</strong>"), "{html_copy}");

    // Context menu includes Markdown copy variants in both source and live Markdown modes.
    app.open_context_menu(
        crate::app::input::context_menu::MenuTarget::Editor(app.editor.active().unwrap().id),
        (20.0, 20.0),
    );
    let menu = app.overlays.context_menu.take().unwrap();
    assert!(crate::app::input::context_menu::MenuEntry::offers(
        &menu.entries,
        MenuCommand::CopyRichText
    ));
    assert!(crate::app::input::context_menu::MenuEntry::offers(
        &menu.entries,
        MenuCommand::CopyPlainText
    ));
    assert!(crate::app::input::context_menu::MenuEntry::offers(
        &menu.entries,
        MenuCommand::CopyHtml
    ));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn export_snapshot_runs_html_png_and_pdf_on_a_background_thread() {
    use crate::app::export::run_export_job;

    let dir = temp_dir("off-thread-export");
    let note = dir.join("thread.md");
    std::fs::write(
        &note,
        include_str!("../../../../plinth-preview/testdata/reading.md"),
    )
    .unwrap();

    let mut app = app_with(&note, false);
    app.config.export_pdf_include_outline = Some(true);
    let doc = app.editor.active().unwrap();
    let doc_id = doc.id;
    let source = doc.text().rope().unwrap().to_string();

    for (format, name) in [
        (ExportFormat::Html, "out.html"),
        (ExportFormat::Png, "out.png"),
        (ExportFormat::Pdf, "out.pdf"),
    ] {
        let out = dir.join(name);
        let snapshot = app.export_snapshot(
            format,
            source.clone(),
            Some(note.clone()),
            "thread".into(),
            out.clone(),
        );
        let outcome = std::thread::spawn(move || run_export_job(snapshot))
            .join()
            .expect("worker thread panicked");
        assert!(outcome.result.is_ok(), "{name}: {:?}", outcome.result);
        assert!(out.exists(), "{name} not created");
        match format {
            ExportFormat::Html => {
                let html = std::fs::read_to_string(out).unwrap();
                for needle in [
                    "<mfrac>",
                    "tok-kw",
                    "<mark>Visible</mark>",
                    "class=\"diagram\"",
                    "class=\"toc\"",
                    "href=\"#static-reading\"",
                    "href=\"#results\"",
                ] {
                    assert!(html.contains(needle), "missing {needle}");
                }
                assert!(!html.contains("draft-only") && !html.contains("unread.png"));

                let no_toc_out = dir.join("out-no-toc.html");
                app.config.export_html_include_outline = Some(false);
                let no_toc_snapshot = app.export_snapshot(
                    ExportFormat::Html,
                    source.clone(),
                    Some(note.clone()),
                    "thread".into(),
                    no_toc_out.clone(),
                );
                let no_toc = run_export_job(no_toc_snapshot);
                assert!(no_toc.result.is_ok(), "{:?}", no_toc.result);
                let no_toc_html = std::fs::read_to_string(no_toc_out).unwrap();
                assert!(!no_toc_html.contains("class=\"toc\""));
                app.config.export_html_include_outline = None;
            }
            ExportFormat::Pdf => {
                let outline = plinth_preview::pdf::read_outline(&out);
                assert_eq!(
                    outline
                        .iter()
                        .map(|item| item.title.as_str())
                        .collect::<Vec<_>>(),
                    ["Static reading", "Results"]
                );
                assert!(outline.iter().all(|item| item.page.is_some()));
            }
            _ => {}
        }
    }

    // 在途导出不重复重入。
    app.tasks.exporting = true;
    let ignored = dir.join("ignored.html");
    app.finish_export(ExportFormat::Html, doc_id, ignored.clone());
    assert!(!ignored.exists());
    assert!(app.tasks.exporting);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn export_preserves_existing_output_when_an_asset_cannot_be_written() {
    use crate::app::export::run_export_job;

    let dir = temp_dir("asset-failure");
    let note = dir.join("note.md");
    let source = "![sample](pixel.png)\n";
    std::fs::write(&note, source).unwrap();
    std::fs::write(dir.join("pixel.png"), b"new image").unwrap();
    let mut app = app_with(&note, false);
    app.config.export_html_inline_assets = Some(false);
    for (format, name, assets) in [
        (ExportFormat::Markdown, "copy.md", "copy.assets"),
        (ExportFormat::Html, "copy.html", "copy_files"),
    ] {
        let target = dir.join(name);
        let blocker = dir.join(assets);
        std::fs::write(&target, b"previous output").unwrap();
        std::fs::write(&blocker, b"unrelated file").unwrap();
        let snapshot = app.export_snapshot(
            format,
            source.into(),
            Some(note.clone()),
            "Export".into(),
            target.clone(),
        );
        assert!(run_export_job(snapshot).result.is_err(), "{name}");
        assert_eq!(
            std::fs::read(&target).unwrap(),
            b"previous output",
            "{name}"
        );
        assert_eq!(std::fs::read(&blocker).unwrap(), b"unrelated file");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn export_rejects_oversized_png_without_replacing_the_previous_image() {
    use crate::app::export::run_export_job;

    let dir = temp_dir("oversized-png");
    let note = dir.join("note.md");
    let target = dir.join("output.png");
    std::fs::write(&note, "# Title\n").unwrap();
    std::fs::write(&target, b"previous image").unwrap();
    let app = app_with(&note, false);
    let snapshot = app.export_snapshot(
        ExportFormat::Png,
        "Paragraph\n\n".repeat(900),
        Some(note),
        "Title".into(),
        target.clone(),
    );
    assert!(run_export_job(snapshot).result.is_err());
    assert_eq!(std::fs::read(&target).unwrap(), b"previous image");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn export_reuses_identical_assets_but_never_replaces_existing_assets() {
    use crate::app::export::run_export_job;

    let dir = temp_dir("asset-conflict");
    let note = dir.join("note.md");
    let source = "![first](a.png)\n![second](b.png)\n";
    std::fs::write(&note, source).unwrap();
    std::fs::write(dir.join("a.png"), b"first").unwrap();
    std::fs::write(dir.join("b.png"), b"second").unwrap();
    let mut app = app_with(&note, false);
    app.config.export_html_inline_assets = Some(false);
    for (format, name, assets) in [
        (ExportFormat::Markdown, "copy.md", "copy.assets"),
        (ExportFormat::Html, "copy.html", "copy_files"),
    ] {
        let target = dir.join(name);
        let assets = dir.join(assets);
        let export = || {
            run_export_job(app.export_snapshot(
                format,
                source.into(),
                Some(note.clone()),
                "Title".into(),
                target.clone(),
            ))
            .result
        };
        std::fs::create_dir(&assets).unwrap();
        let second = assets.join("b.png");
        std::fs::write(&target, b"previous document").unwrap();
        std::fs::write(&second, b"old image").unwrap();
        assert!(export().is_err(), "{name}");
        assert_eq!(std::fs::read(&target).unwrap(), b"previous document");
        assert_eq!(std::fs::read(&second).unwrap(), b"old image");
        assert!(!assets.join("a.png").exists());

        std::fs::write(&second, b"second").unwrap();
        export().unwrap();
        let text = std::fs::read_to_string(&target).unwrap();
        assert!(text.contains("a.png") && text.contains("b.png"), "{name}");
        assert_eq!(std::fs::read(assets.join("a.png")).unwrap(), b"first");
        assert_eq!(std::fs::read(&second).unwrap(), b"second");
        export().unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), text);
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn export_rejects_a_new_or_replaced_target_after_the_dialog() {
    use crate::app::export::run_export_job;

    let dir = temp_dir("late-target");
    let note = dir.join("note.md");
    let target = dir.join("copy.md");
    std::fs::write(&note, "Source").unwrap();
    let app = app_with(&note, false);
    for data in ["created late", "updated after confirmation"] {
        let snapshot = app.export_snapshot(
            ExportFormat::Markdown,
            "Source".into(),
            Some(note.clone()),
            "Title".into(),
            target.clone(),
        );
        std::fs::write(&target, data).unwrap();
        assert!(run_export_job(snapshot).result.is_err());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), data);
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn export_does_not_follow_a_linked_asset_directory() {
    use crate::app::export::run_export_job;

    let dir = temp_dir("asset-symlink");
    let note = dir.join("note.md");
    let target = dir.join("copy.md");
    let source = "![sample](pixel.png)\n";
    std::fs::write(&note, source).unwrap();
    std::fs::write(dir.join("pixel.png"), b"new image").unwrap();
    let other = dir.join("other");
    std::fs::create_dir(&other).unwrap();
    std::os::unix::fs::symlink(&other, dir.join("copy.assets")).unwrap();
    let app = app_with(&note, false);
    let snapshot = app.export_snapshot(
        ExportFormat::Markdown,
        source.into(),
        Some(note),
        "Title".into(),
        target.clone(),
    );
    assert!(run_export_job(snapshot).result.is_err());
    assert!(!target.exists());
    assert!(!other.join("pixel.png").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn export_resolves_wikilinks_from_the_final_directory() {
    use crate::app::export::run_export_job;

    let dir = temp_dir("export-wiki-base");
    let note = dir.join("note.md");
    let source = "See [[Other]]";
    std::fs::write(&note, source).unwrap();
    std::fs::write(dir.join("Other.md"), "Other").unwrap();
    let mut app = app_with(&dir, false);
    app.config.export_markdown_wikilinks_to_relative = Some(true);
    let root = app.editor.root().unwrap().to_owned();
    let target = root.join("out/copy.md");
    let lock = plinth_config::WorkspaceLayout::new(&root)
        .try_write_lock()
        .unwrap();
    let blocked = app.export_snapshot(
        ExportFormat::Markdown,
        source.into(),
        Some(note.clone()),
        "Title".into(),
        target.clone(),
    );
    assert!(run_export_job(blocked).result.is_err());
    assert!(!target.exists());
    drop(lock);
    let snapshot = app.export_snapshot(
        ExportFormat::Markdown,
        source.into(),
        Some(note),
        "Title".into(),
        target.clone(),
    );
    run_export_job(snapshot).result.unwrap();
    let text = std::fs::read_to_string(&target).unwrap();
    assert!(text.contains("[Other](../Other.md)"), "{text}");
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn export_refuses_to_replace_a_hard_linked_target() {
    use crate::app::export::run_export_job;

    let dir = temp_dir("hard-linked-output");
    let note = dir.join("note.md");
    let target = dir.join("copy.md");
    std::fs::write(&note, b"original note").unwrap();
    std::fs::hard_link(&note, &target).unwrap();
    let app = app_with(&note, false);
    let snapshot = app.export_snapshot(
        ExportFormat::Markdown,
        "different output".into(),
        Some(note.clone()),
        "Title".into(),
        target.clone(),
    );
    assert!(run_export_job(snapshot).result.is_err());
    for path in [note, target] {
        assert_eq!(std::fs::read(path).unwrap(), b"original note");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn export_preserves_old_output_when_the_active_document_is_disk_backed() {
    use std::fs;

    let dir = plinth_config::files::canonicalize(temp_dir("large-export")).unwrap();
    let note = dir.join("large.md");
    let existing = dir.join("existing.md");
    let new_path = dir.join("new.md");
    let line = "A line of text.\n";
    fs::write(
        &note,
        line.repeat(plinth_editor::LARGE_FILE as usize / line.len() + 1),
    )
    .unwrap();
    fs::write(&existing, b"previous output").unwrap();
    let mut app = app_with(&note, false);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.path.as_ref(), Some(&note));
    assert!(doc.text().is_large());
    let id = doc.id;
    app.finish_export(ExportFormat::Markdown, id, existing.clone());
    assert_eq!(fs::read(&existing).unwrap(), b"previous output");
    app.finish_export_path(ExportFormat::Markdown, note, new_path.clone());
    assert!(!new_path.exists());
    assert!(!app.tasks.exporting);
    drop(app);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn export_allows_a_complete_empty_document() {
    let dir = temp_dir("empty-export");
    let note = dir.join("empty.md");
    let target = dir.join("copy.md");
    std::fs::write(&note, b"").unwrap();
    let mut app = app_with(&note, false);
    let id = app.editor.active().unwrap().id;
    app.finish_export(ExportFormat::Markdown, id, target.clone());
    assert!(std::fs::read(target).unwrap().is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn export_detects_an_equal_length_rewrite_with_preserved_timestamp() {
    use crate::app::export::run_export_job;
    use std::fs;

    let dir = temp_dir("export-same-stat");
    let note = dir.join("note.md");
    let target = dir.join("copy.md");
    fs::write(&note, "Source").unwrap();
    fs::write(&target, "old!").unwrap();
    let app = app_with(&note, false);
    let time = fs::metadata(&target).unwrap().modified().unwrap();
    let job = app.export_snapshot(
        ExportFormat::Markdown,
        "Source".into(),
        Some(note),
        "Title".into(),
        target.clone(),
    );
    fs::write(&target, "late").unwrap();
    fs::File::options()
        .write(true)
        .open(&target)
        .unwrap()
        .set_modified(time)
        .unwrap();
    assert!(run_export_job(job).result.is_err());
    assert_eq!(fs::read(&target).unwrap(), b"late");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn export_disambiguates_case_only_asset_names_for_both_bundle_formats() {
    use crate::app::export::run_export_job;
    use std::fs;

    let dir = temp_dir("export-asset-case");
    let note = dir.join("note.md");
    let source = "![first](a/Logo.png)\n\n![second](b/logo.png)\n";
    fs::write(&note, source).unwrap();
    for (subdir, name, bytes) in [("a", "Logo.png", "first"), ("b", "logo.png", "second")] {
        fs::create_dir(dir.join(subdir)).unwrap();
        fs::write(dir.join(subdir).join(name), bytes).unwrap();
    }
    let mut app = app_with(&note, false);
    app.config.export_html_inline_assets = Some(false);
    for (format, name, assets) in [
        (ExportFormat::Markdown, "copy.md", "copy.assets"),
        (ExportFormat::Html, "copy.html", "copy_files"),
    ] {
        let target = dir.join(name);
        let job = app.export_snapshot(
            format,
            source.into(),
            Some(note.clone()),
            "Title".into(),
            target.clone(),
        );
        run_export_job(job).result.unwrap();
        let exported = fs::read_to_string(target).unwrap();
        for (filename, expected) in [("Logo.png", "first"), ("logo-2.png", "second")] {
            let link = format!("{assets}/{filename}");
            assert!(exported.contains(&link), "{name} missing {link}");
            assert_eq!(fs::read_to_string(dir.join(link)).unwrap(), expected);
        }
    }
    let _ = fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn export_honors_the_workspace_lock_for_a_new_file_under_an_alias() {
    use crate::app::export::run_export_job;
    use std::fs;

    let dir = temp_dir("alias-export");
    let root = dir.join("workspace");
    fs::create_dir(&root).unwrap();
    let app = app_with(&root, false);
    let root = app.editor.root().unwrap();
    let alias = dir.join("alias");
    std::os::unix::fs::symlink(root, &alias).unwrap();
    let lock = plinth_config::WorkspaceLayout::new(root)
        .try_write_lock()
        .unwrap();
    let target = alias.join("out/copy.md");
    let job = app.export_snapshot(
        ExportFormat::Markdown,
        "Source".into(),
        None,
        "Title".into(),
        target.clone(),
    );
    assert!(run_export_job(job).result.is_err());
    assert!(!target.exists());
    drop(lock);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn raster_export_paints_local_svg_pixels() {
    let dir = temp_dir("svg-pixels");
    let note = dir.join("note.md");
    let source = "![map](route%20map.svg)";
    std::fs::write(&note, source).unwrap();
    std::fs::write(
        dir.join("route map.svg"),
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="40"><rect width="80" height="40" fill="#13ca7a"/></svg>"##,
    ).unwrap();
    let app = app_with(&note, false);
    for (format, name) in [
        (ExportFormat::Png, "note.png"),
        (ExportFormat::Pdf, "note.pdf"),
    ] {
        let out = dir.join(name);
        let snapshot = app.export_snapshot(
            format,
            source.into(),
            Some(note.clone()),
            "Map".into(),
            out.clone(),
        );
        crate::app::export::run_export_job(snapshot).result.unwrap();
        let pixels = match format {
            ExportFormat::Png => {
                let image = plinth_preview::image::load(&out).unwrap();
                image.render(image.width, image.height)
            }
            ExportFormat::Pdf if plinth_preview::pdf::supported() => {
                let doc = plinth_preview::pdf::Document::open(&out).unwrap();
                doc.render(0, 595, 842).unwrap()
            }
            _ => continue,
        };
        // Allow small color shifts from PDF compression and platform color profiles.
        let (rgba, _) = pixels.rgba.as_chunks::<4>();
        assert!(
            rgba.iter()
                .any(|px| px[0] < 70 && px[1] > 165 && (80..160).contains(&px[2]) && px[3] == 255),
            "{name}: missing green rectangle"
        );
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn exported_local_links_use_the_final_directory() {
    let dir = temp_dir("relative-links");
    std::fs::create_dir(dir.join("notes")).unwrap();
    std::fs::create_dir(dir.join("day one")).unwrap();
    let note = dir.join("notes/note.md");
    let source = r#"[day](../day%20one/Other.md?q=1#time "title") and [[Other#top]] and `[code](day.md)`
[section](#local) [site](https://example.com/day) [ref][r]

[r]: ../day%20one/Other.md#section "Other""#;
    std::fs::write(&note, source).unwrap();
    std::fs::write(dir.join("day one/Other.md"), "# Other").unwrap();
    let mut app = app_with(&dir, false);
    app.config.export_markdown_wikilinks_to_relative = Some(true);
    let root = app.editor.root().unwrap().to_owned();
    for (format, name) in [
        (ExportFormat::Markdown, "copy.md"),
        (ExportFormat::Html, "copy.html"),
    ] {
        let target = root.join("out/nested").join(name);
        let job = app.export_snapshot(
            format,
            source.into(),
            Some(note.clone()),
            "Day".into(),
            target.clone(),
        );
        crate::app::export::run_export_job(job).result.unwrap();
        let body = std::fs::read_to_string(target).unwrap();
        assert!(
            body.contains("../../day%20one/Other.md?q=1#time"),
            "{name}: wrong relative path"
        );
        assert!(
            body.contains("../../day%20one/Other.md#top"),
            "{name}: wrong wiki target"
        );
        assert!(body.contains("[code](day.md)"));
        assert!(body.contains("../../day%20one/Other.md#section"));
        assert!(body.contains("https://example.com/day"));
        assert!(body.contains("#local"));
        assert!(!body.contains("../../#local"));
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn body_only_preset_omits_properties_from_png_and_pdf() {
    let dir = temp_dir("body-only");
    let note = dir.join("note.md");
    let body = "# Day\n\nA walk.\n";
    let source = format!("---\nstatus: draft\n---\n{body}");
    std::fs::write(&note, &source).unwrap();
    let mut app = app_with(&note, false);
    for (format, ext) in [(ExportFormat::Png, "png"), (ExportFormat::Pdf, "pdf")] {
        let mut export = |preset: &str, text: &str, name: &str| {
            assert!(app.registries.export_presets.set_active(preset));
            let out = dir.join(format!("{name}.{ext}"));
            let job = app.export_snapshot(
                format,
                text.to_owned(),
                Some(note.clone()),
                "Day".into(),
                out.clone(),
            );
            crate::app::export::run_export_job(job).result.unwrap();
            std::fs::read(out).unwrap()
        };
        let with = export("default", &source, "full");
        let without = export("default", body, "plain");
        assert!(with != without, "{ext}: missing control properties");
        let shared = export("share", &source, "shared");
        let expected = export("share", body, "body");
        assert!(
            shared == expected,
            "{ext}: body-only export includes properties"
        );
    }
    assert_eq!(std::fs::read_to_string(&note).unwrap(), source);
    let _ = std::fs::remove_dir_all(dir);
}
