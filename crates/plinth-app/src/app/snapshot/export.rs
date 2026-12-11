//! 文档导出与预设切换的端到端测试：PDF（含 `/Outlines` 与分页）、HTML、PNG 长图、
//! 标准 Markdown 打包、复制为便携富文本、Pandoc 错误降级与菜单可用性。

use std::path::PathBuf;

use plinth_config::{FrontMatterExport, PdfPageSize};
use plinth_editor::paste::encode_png;

use super::*;
#[cfg(feature = "experimental-modules")]
use crate::app::NoticeKind;
use crate::app::export::ExportFormat;
use crate::app::input::context_menu::{MenuCommand, MenuTarget};
use crate::keymap::Action;
use crate::layout::{Setting, SettingsPage, SettingsPart};

fn temp_dir(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("plinth-export-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn tiny_png() -> Vec<u8> {
    let rgba = [
        40, 120, 220, 255, 220, 80, 60, 255, 60, 180, 90, 255, 240, 200, 50, 255,
    ];
    encode_png(2, 2, &rgba).expect("encode 2x2 PNG")
}

#[test]
fn export_pdf_creates_paginated_pdf_with_outlines() {
    let dir = temp_dir("pdf");
    let mut md = String::from("---\ntitle: Exported Guide\n---\n\n# Overview\n\n");
    for i in 1..=36 {
        if i % 10 == 1 {
            md.push_str(&format!("\n## Section {i}\n\n"));
        }
        md.push_str(&format!(
            "Paragraph {i}: Plinth renders clean typography across pages with bookmarks and margins.\n\n"
        ));
    }
    let note = dir.join("guide.md");
    std::fs::write(&note, &md).unwrap();

    let mut app = app_with(&note, false);
    let doc_id = app.editor.active().unwrap().id;
    let out_pdf = dir.join("out/guide.pdf");
    app.finish_export(ExportFormat::Pdf, doc_id, out_pdf.clone());

    assert!(out_pdf.is_file(), "PDF output must exist");
    let bytes = std::fs::read(&out_pdf).unwrap();
    assert!(bytes.starts_with(b"%PDF-1.4\n"), "must be PDF 1.4");
    assert!(bytes.ends_with(b"%%EOF\n"), "must end with %%EOF");

    let ascii = String::from_utf8_lossy(&bytes);
    assert!(ascii.contains("/Outlines "), "PDF must contain /Outlines");
    assert!(
        ascii.matches("/Type /Page ").count() >= 2,
        "long document should paginate across multiple pages"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn export_html_supports_inline_and_external_assets() {
    let dir = temp_dir("html");
    std::fs::write(dir.join("pic.png"), tiny_png()).unwrap();
    let note = dir.join("doc.md");
    std::fs::write(&note, "# HTML Test\n\n![sample](pic.png)\n").unwrap();

    let mut app = app_with(&note, false);
    let doc_id = app.editor.active().unwrap().id;

    // 1. Inline Base64 assets.
    app.config.export_html_inline_assets = Some(true);
    let inline_out = dir.join("inline.html");
    app.finish_export(ExportFormat::Html, doc_id, inline_out.clone());
    let inline_html = std::fs::read_to_string(&inline_out).unwrap();
    assert!(inline_html.contains("data:image/png;base64,"));

    // 2. External `<stem>_files/` assets.
    app.config.export_html_inline_assets = Some(false);
    let ext_out = dir.join("external.html");
    app.finish_export(ExportFormat::Html, doc_id, ext_out.clone());
    let ext_html = std::fs::read_to_string(&ext_out).unwrap();
    assert!(ext_html.contains("external_files/pic.png"));
    assert!(dir.join("external_files/pic.png").is_file());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn export_png_renders_valid_hidpi_image() {
    let dir = temp_dir("png");
    std::fs::write(dir.join("logo.png"), tiny_png()).unwrap();
    let note = dir.join("poster.md");
    std::fs::write(
        &note,
        "# Poster Title\n\n- Bullet one\n- Bullet two\n\n![logo](logo.png)\n\n```rust\nfn main() {}\n```\n",
    )
    .unwrap();

    let mut app = app_with(&note, true);
    let doc_id = app.editor.active().unwrap().id;
    let out_png = dir.join("poster.png");
    app.finish_export(ExportFormat::Png, doc_id, out_png.clone());

    let bytes = std::fs::read(&out_png).unwrap();
    assert!(
        bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "valid PNG signature"
    );
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    assert!(width >= 600 && height >= 400, "got {width}x{height}");

    app.settings_toggle(crate::layout::Setting::MarkdownCodeLineNumbers);
    app.finish_export(ExportFormat::Png, doc_id, out_png.clone());
    let numbered = std::fs::read(&out_png).unwrap();
    assert_ne!(
        numbered, bytes,
        "export reflects the code block line number setting"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn export_markdown_bundle_respects_front_matter_and_rewrites_wikilinks() {
    let dir = temp_dir("markdown");
    std::fs::write(dir.join("diagram.png"), tiny_png()).unwrap();
    let note = dir.join("source.md");
    std::fs::write(
        &note,
        "---\ntitle: Demo\n---\n\nSee [[TargetNote|Alias]] and ![](diagram.png).\n",
    )
    .unwrap();

    let mut app = app_with(&note, false);
    let doc_id = app.editor.active().unwrap().id;

    app.config.export_markdown_front_matter = Some(FrontMatterExport::Strip);
    let out_md = dir.join("bundle/clean.md");
    app.finish_export(ExportFormat::Markdown, doc_id, out_md.clone());
    let exported = std::fs::read_to_string(&out_md).unwrap();
    assert!(!exported.contains("title: Demo"));
    assert!(exported.contains("[Alias](./TargetNote.md)"));
    assert!(exported.contains("(./clean.assets/diagram.png)"));
    assert!(dir.join("bundle/clean.assets/diagram.png").is_file());

    app.config.export_markdown_front_matter = Some(FrontMatterExport::Keep);
    let keep_md = dir.join("bundle/keep.md");
    app.finish_export(ExportFormat::Markdown, doc_id, keep_md.clone());
    let kept = std::fs::read_to_string(&keep_md).unwrap();
    assert!(kept.starts_with("---\ntitle: Demo\n---"));

    let _ = std::fs::remove_dir_all(&dir);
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

#[cfg(feature = "experimental-modules")]
#[test]
fn export_docx_reports_missing_pandoc_gracefully() {
    let dir = temp_dir("pandoc-missing");
    let note = dir.join("note.md");
    std::fs::write(&note, "# Hello\n").unwrap();

    let mut app = app_with(&note, false);
    app.config.export_pandoc_path = Some("/nonexistent/plinth-missing-pandoc-bin".to_owned());
    let doc_id = app.editor.active().unwrap().id;
    let out_docx = dir.join("note.docx");
    app.finish_export(ExportFormat::Docx, doc_id, out_docx.clone());

    assert!(!out_docx.exists());
    assert_eq!(app.notice.kind, NoticeKind::Error);
    assert!(
        app.notice
            .text
            .as_deref()
            .is_some_and(|msg| msg.contains("Pandoc"))
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn desktop_menu_and_export_preset_switching_work() {
    #[cfg(target_os = "macos")]
    {
        let empty = blank_app(false);
        for action in [
            Action::ExportPdf,
            Action::ExportHtml,
            Action::ExportImage,
            Action::ExportMarkdown,
            #[cfg(feature = "experimental-modules")]
            Action::ExportDocx,
            Action::MarkdownCopyPlain,
            Action::MarkdownCopyHtml,
            Action::MarkdownCopyRich,
        ] {
            assert!(
                !empty.desktop_menu_state(action).enabled,
                "{action:?} must be disabled without an open document"
            );
        }
    }

    let dir = temp_dir("menu-preset");
    let note = dir.join("doc.md");
    std::fs::write(&note, "# Ready\n").unwrap();
    let mut app = app_with(&note, false);
    #[cfg(target_os = "macos")]
    for action in [
        Action::ExportPdf,
        Action::ExportHtml,
        Action::ExportImage,
        Action::ExportMarkdown,
        #[cfg(feature = "experimental-modules")]
        Action::ExportDocx,
        Action::MarkdownCopyPlain,
        Action::MarkdownCopyHtml,
        Action::MarkdownCopyRich,
    ] {
        assert!(
            app.desktop_menu_state(action).enabled,
            "{action:?} must be enabled with an open document"
        );
    }

    app.open_settings();
    app.settings_show_page(SettingsPage::ImportExport);
    paint(&mut app);

    let layout = app.settings_layout();
    assert!(layout.row(Setting::ExportPreset).is_some());
    #[cfg(feature = "experimental-modules")]
    assert!(layout.row(Setting::ExportPresetsFile).is_some());

    let part = SettingsPart::Action(Setting::ExportPreset);
    let _ = part;
    app.open_context_menu(MenuTarget::ExportPreset, (100.0, 100.0));
    app.run_menu_command(MenuCommand::ExportPreset(2));

    assert_eq!(app.export_presets.active_id, "compact");
    assert_eq!(app.config.export_pdf_page_size, Some(PdfPageSize::A5));
    assert_eq!(
        app.config.export_markdown_front_matter,
        Some(FrontMatterExport::Strip)
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn export_snapshot_runs_html_png_and_pdf_on_a_background_thread() {
    use crate::app::export::run_export_job;

    let dir = temp_dir("off-thread-export");
    let note = dir.join("thread.md");
    std::fs::write(&note, "# Background Export\n\nRendered off UI thread.\n").unwrap();

    let mut app = app_with(&note, false);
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
    }

    // 在途导出不重复重入。
    app.tasks.exporting = true;
    let ignored = dir.join("ignored.html");
    app.finish_export(ExportFormat::Html, doc_id, ignored.clone());
    assert!(!ignored.exists());
    assert!(app.tasks.exporting);

    let _ = std::fs::remove_dir_all(&dir);
}
