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
