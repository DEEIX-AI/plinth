//! EPUB 电子书的阅读视图：转换后排版、跳转到各章锚点，阅读位置在切换标签、
//! 关闭后重新打开和重新启动后保留，且非 Markdown 文档不渲染页内大纲。

use crate::app::OutlineDisplay;

use super::*;

/// 三章的书，每章一个标题和 40 段正文；第二章有一节被目录指向。目录为两层。
fn sample_epub() -> Vec<u8> {
    let container = r#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
<rootfiles><rootfile full-path="OEBPS/content.opf"/></rootfiles></container>"#;
    let opf = r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/opf" version="3.0">
<manifest>
<item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
<item id="c1" href="text/c1.xhtml" media-type="application/xhtml+xml"/>
<item id="c2" href="text/c2.xhtml" media-type="application/xhtml+xml"/>
<item id="c3" href="text/c3.xhtml" media-type="application/xhtml+xml"/>
</manifest><spine><itemref idref="c1"/><itemref idref="c2"/><itemref idref="c3"/></spine></package>"#;
    let page = |body: String| {
        format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?><html xmlns=\"http://www.w3.org/1999/xhtml\">\
             <head><title>t</title></head><body>{body}</body></html>"
        )
    };
    let paragraphs = |chapter: usize| -> String {
        (1..=40)
            .map(|k| format!("<p>第 {chapter} 章第 {k} 段：这一段正文用来撑开页面的高度。</p>"))
            .collect()
    };
    let c1 = page(format!("<h1>第一章 出发</h1>{}", paragraphs(1)));
    let c2 = page(format!(
        "<h1>第二章 路上</h1>{}<h2 id=\"rest\">歇脚</h2>{}",
        paragraphs(2),
        paragraphs(2)
    ));
    let c3 = page(format!("<h1>第三章 到达</h1>{}", paragraphs(3)));
    let nav = page(
        "<nav xmlns:epub=\"http://www.idpf.org/ops\" epub:type=\"toc\"><ol>\
         <li><a href=\"text/c1.xhtml\">第一章 出发</a></li>\
         <li><a href=\"text/c2.xhtml\">第二章 路上</a><ol><li><a href=\"text/c2.xhtml#rest\">歇脚</a></li></ol></li>\
         <li><a href=\"text/c3.xhtml\">第三章 到达</a></li></ol></nav>"
            .to_owned(),
    );
    stored_zip(&[
        ("mimetype", b"application/epub+zip"),
        ("META-INF/container.xml", container.as_bytes()),
        ("OEBPS/content.opf", opf.as_bytes()),
        ("OEBPS/nav.xhtml", nav.as_bytes()),
        ("OEBPS/text/c1.xhtml", c1.as_bytes()),
        ("OEBPS/text/c2.xhtml", c2.as_bytes()),
        ("OEBPS/text/c3.xhtml", c3.as_bytes()),
    ])
}

/// 打开写有 [`sample_epub`] 的 `path`，等待转换和排版完成。
fn open_book(path: &Path, dark: bool) -> App {
    std::fs::write(path, sample_epub()).unwrap();
    let mut app = app_with(path, dark);
    settle(&mut app);
    app
}

fn jump_to_chapter(app: &mut App, anchor: &str) {
    app.jump_to_anchor(anchor);
    settle(app);
}

/// EPUB 以只读的阅读视图打开，铺满编辑区；可通过锚点跳转到各章，且不渲染 Markdown 大纲。
#[test]
fn epub_books_open_as_a_reading_view_with_their_contents() {
    let dir = sample_folder("epub-reading");
    let path = dir.join("旅行记.epub");
    let mut app = open_book(&path, false);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.unsupported, Some(plinth_editor::Unsupported::Epub));
    assert!(doc.readonly);
    assert_eq!(app.preview.markdown.area, app.layout.editor);
    assert!(app.preview.markdown.failed.is_none());
    assert_eq!(app.panels.outline.display, OutlineDisplay::Hidden);
    assert!(app.panels.outline.items.is_empty());

    let anchors: Vec<String> = app
        .preview
        .markdown
        .contents
        .as_deref()
        .unwrap()
        .iter()
        .filter_map(|e| e.anchor.clone())
        .collect();
    assert_eq!(anchors.len(), 4);

    let mut last = app.preview.markdown.scroll();
    for anchor in &anchors[1..] {
        jump_to_chapter(&mut app, anchor);
        let scroll = app.preview.markdown.scroll();
        assert!(scroll > last, "{anchor}：{scroll} 应在 {last} 之下");
        last = scroll;
    }
    jump_to_chapter(&mut app, &anchors[0]);
    assert_eq!(app.preview.markdown.scroll(), 0.0);

    let broken = dir.join("损坏.epub");
    std::fs::write(&broken, b"not an epub").unwrap();
    app.open_path(&broken);
    settle(&mut app);
    assert_eq!(
        app.preview.markdown.failed.as_deref(),
        Some(plinth_i18n::t!("preview-epub-invalid"))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// 阅读位置在切换标签后保留，关闭后重新打开、重新启动后都回到原处；回到开头后不再记录。
#[test]
fn the_reading_place_is_kept_across_tabs_and_sessions() {
    let dir = sample_folder("epub-places");
    let path = dir.join("旅行记.epub");
    let mut app = open_book(&path, false);
    let anchors: Vec<String> = app
        .preview
        .markdown
        .contents
        .as_deref()
        .unwrap()
        .iter()
        .filter_map(|e| e.anchor.clone())
        .collect();
    jump_to_chapter(&mut app, &anchors[2]);
    let scroll = app.preview.markdown.scroll();
    assert!(scroll > 0.0);

    app.open_path(&dir.join("a.txt"));
    settle(&mut app);
    app.open_path(&path);
    settle(&mut app);
    assert!((app.preview.markdown.scroll() - scroll).abs() < 0.5);

    app.close_tab(app.editor.active.unwrap());
    settle(&mut app);
    app.open_path(&path);
    settle(&mut app);
    assert!((app.preview.markdown.scroll() - scroll).abs() < 0.5);

    app.remember_session();
    let mut next = blank_app(false);
    next.state = app.state.clone();
    next.open_path(&dir);
    next.open_path(&path);
    settle(&mut next);
    assert!((next.preview.markdown.scroll() - scroll).abs() < 0.5);

    jump_to_chapter(&mut next, &anchors[0]);
    next.remember_session();
    let root = next.editor.root().unwrap();
    assert!(next.state.session_for(root).unwrap().book_places.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
