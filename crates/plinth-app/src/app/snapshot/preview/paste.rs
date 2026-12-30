//! Markdown 粘贴的测试：链接、富文本、表格和粘贴后的光标。

use super::*;

#[test]
fn pasting_urls_and_spreadsheet_cells_rewrites_them() {
    let (mut app, dir) = live_doc("md-paste-link", "见文档。\n\n`代码`\n\n```\n块\n```\n");
    let select = |app: &mut App, needle: &str| {
        let text = doc_text(app);
        let byte = text.find(needle).unwrap();
        let doc = app.editor.active_mut().unwrap();
        let rope = doc.text().rope().unwrap();
        let (a, b) = (
            rope.byte_to_char(byte),
            rope.byte_to_char(byte + needle.len()),
        );
        doc.selection = plinth_core::Selection::new(a, b);
    };
    select(&mut app, "文档");
    assert_eq!(
        app.markdown_paste(" https://a.dev/x\n").as_deref(),
        Some("[文档](https://a.dev/x)")
    );
    assert_eq!(
        app.markdown_paste("https://a.dev/(1)").as_deref(),
        Some("[文档](<https://a.dev/(1)>)")
    );
    // 不是网址、没有选区、在行内代码或代码块中时按普通方式粘贴。
    assert!(app.markdown_paste("文字").is_none());
    assert!(app.markdown_paste("https://a.dev x").is_none());
    select(&mut app, "代码");
    assert!(app.markdown_paste("https://a.dev").is_none());
    select(&mut app, "块");
    assert!(app.markdown_paste("https://a.dev").is_none());
    put_caret(&mut app, "见", true);
    assert!(app.markdown_paste("https://a.dev").is_none());
    // 切换回源代码：预览已释放解析结果，按围栏判断代码块。
    app.set_preview_mode(PreviewMode::Source);
    settle(&mut app);
    assert!(
        app.preview.markdown.session.parsed.is_none()
            && app.preview.markdown.session.layout.is_none()
    );
    select(&mut app, "块");
    assert!(app.markdown_paste("https://a.dev").is_none());
    select(&mut app, "文档");
    assert!(app.markdown_paste("https://a.dev").is_some());

    // 没有选区时图片网址写成图片，表格单元格写成单独成块的表格。
    put_caret(&mut app, "见文档。", true);
    let image = app.markdown_paste("https://a.dev/shot.PNG?raw=1");
    assert_eq!(image.as_deref(), Some("![](https://a.dev/shot.PNG?raw=1)"));
    assert!(app.markdown_paste("https://a.dev/page").is_none());
    let table = app.markdown_paste("名称\t数量\n苹果\t3\n");
    let expected = "\n\n| 名称 | 数量 |\n| --- | --- |\n| 苹果 | 3 |";
    assert_eq!(table.as_deref(), Some(expected));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn truncated_html_paste_keeps_the_full_clipboard_text() {
    let (mut app, dir) = live_doc("md-paste-prefix", "前文\n");
    for (html, expected) in [
        ("<strong>一二三</strong>", "一二三四五六"),
        ("<strong>一二三", "一二三四五六"),
        ("<strong>一二三</strong>四五六", "**一二三**四五六"),
    ] {
        put_caret(&mut app, "前文", true);
        app.clipboard.copied = Some("一二三四五六".into());
        app.clipboard.copied_html = Some(html.into());
        app.paste();
        assert_eq!(doc_text(&app), format!("前文{expected}\n"));
        app.run(plinth_editor::Command::Undo);
        assert_eq!(doc_text(&app), "前文\n");
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// 剪贴板中带结构的 HTML 粘贴为 Markdown；没有结构的 HTML 和「粘贴为纯文本」粘贴文字。
#[test]
fn pasting_web_content_writes_markdown() {
    let (mut app, dir) = live_doc("md-paste-html", "前文\n");
    put_caret(&mut app, "前文", true);
    app.clipboard.copied = Some("标题\n要点".into());
    app.clipboard.copied_html = Some("<h2>标题</h2><ul><li><b>要点</b></li></ul>".into());
    app.paste();
    assert_eq!(doc_text(&app), "前文\n\n## 标题\n\n- **要点**\n");
    // 一段带链接的文字就地插入。
    app.run(plinth_editor::Command::Insert("\n\n".into()));
    app.clipboard.copied = Some("看文档".into());
    app.clipboard.copied_html =
        Some("看<a href=\"https://github.com/DEEIX-AI/plinth\">文档</a>".into());
    app.paste();
    assert!(doc_text(&app).ends_with("\n\n看[文档](https://github.com/DEEIX-AI/plinth)\n"));
    app.clipboard.copied = Some("fn main() {}".into());
    app.clipboard.copied_html =
        Some("<div><span style=\"color:#00f\">fn</span> main() {}</div>".into());
    app.paste();
    assert!(doc_text(&app).ends_with("github.com/DEEIX-AI/plinth)fn main() {}\n"));
    // 选中文字后粘贴 HTML 链接时，以选中的文字作为链接文字。
    app.run(plinth_editor::Command::Insert("\n\n说明".into()));
    let doc = app.editor.active_mut().unwrap();
    let end = doc.text().rope().unwrap().len_chars() - 1;
    doc.selection = plinth_core::Selection::new(end - 2, end);
    app.clipboard.copied = Some("https://github.com/DEEIX-AI/plinth".into());
    app.clipboard.copied_html = Some(
        "<a href=\"https://github.com/DEEIX-AI/plinth\">https://github.com/DEEIX-AI/plinth</a>"
            .into(),
    );
    app.paste();
    assert!(
        doc_text(&app).ends_with("\n\n[说明](https://github.com/DEEIX-AI/plinth)\n"),
        "{}",
        doc_text(&app)
    );
    app.clipboard.copied = Some("纯".into());
    app.clipboard.copied_html = Some("<b>纯</b>".into());
    assert!(app.run_action(crate::keymap::Action::MarkdownPastePlain));
    assert!(doc_text(&app).ends_with("(https://github.com/DEEIX-AI/plinth)纯\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pasting_a_web_table_restores_the_replaced_selection_on_undo() {
    use plinth_core::Selection;
    use plinth_editor::Command;
    let (mut app, dir) = live_doc("md-web-table-replace", "前文\n\n替换我");
    let before = Selection::new(7, 4);
    app.editor.active_mut().unwrap().selection = before;
    app.clipboard.copied_html = Some("<table><tr><th>茶</th><th>数量</th></tr></table>".into());
    app.paste();
    let expected = "前文\n\n| 茶 | 数量 |\n| --- | --- |\n\n";
    assert_eq!(doc_text(&app), expected);
    paint(&mut app); // Draw without waiting for background parsing.
    assert!(app.live_caret_shown());
    assert!(app.live_leaf().is_none_or(|leaf| !leaf.kind.is_table()));
    assert!(caret_screen_y(&app).is_finite());
    assert!(
        !app.preview
            .markdown
            .full_text()
            .unwrap()
            .contains("| --- |")
    );
    app.run(Command::Undo);
    assert_eq!(doc_text(&app), "前文\n\n替换我");
    assert_eq!(app.editor.active().unwrap().selection, before);
    app.run(Command::Redo);
    assert_eq!(doc_text(&app), expected);
    settle(&mut app);
    assert!(app.live_leaf().is_none_or(|leaf| !leaf.kind.is_table()));
    assert!(caret_screen_y(&app).is_finite());
    app.run(Command::Insert("下文".into()));
    assert_eq!(doc_text(&app), format!("{expected}下文"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn pasting_spreadsheet_cells_leaves_a_prose_row_and_preserves_crlf() {
    let (mut app, dir) = live_doc("md-tsv-paste-crlf", "前文\r\n");
    put_caret(&mut app, "\r\n", true);
    app.clipboard.copied = Some("品名\t数量\n茶\t3".into());
    app.paste();
    app.run(plinth_editor::Command::Insert("下文".into()));
    assert_eq!(
        doc_text(&app),
        "前文\r\n\r\n| 品名 | 数量 |\r\n| --- | --- |\r\n| 茶 | 3 |\r\n\r\n下文"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn plain_text_paste_preserves_table_rows_and_columns() {
    let source = "| Name | Size |\r\n| --- | --- |\r\n| Report | 1.2K |\r\n| Log | 3.4K |\r\n";
    let (mut app, dir) = live_doc("md-table-text-paste", source);
    put_caret(&mut app, "1.2K", true);
    app.clipboard.copied = Some("第一行\r\n第二行 | x \\| y\r第三行".into());
    app.paste();
    let expected = source.replace("1.2K", "1.2K第一行<br>第二行 \\| x \\| y<br>第三行");
    assert_eq!(doc_text(&app), expected);
    let parsed = plinth_preview::markdown::parse(&expected);
    let [plinth_preview::markdown::Block::Table(_, rows, _)] = &parsed.blocks[..] else {
        panic!("expected a single table");
    };
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[1][1].text, "1.2K第一行\n第二行 | x | y\n第三行");
    app.run(plinth_editor::Command::Undo);
    assert_eq!(doc_text(&app), source);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn markdown_source_clipboard_preserves_plain_markup_and_replaces_nul() {
    let (mut app, dir) = live_doc("clipboard-markdown-source-mark", "");
    app.clipboard.copied = Some("**原文**\0\n".into());
    app.clipboard.copied_html = Some("<p>Highlighted HTML</p>".into());
    app.clipboard.copied_editor_data = Some(r#"{"mode":"markdown"}"#.into());
    app.paste();
    assert_eq!(doc_text(&app), "**原文**�\n");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn pasting_a_list_distinguishes_item_paragraphs_from_incidental_spaces() {
    // An explicit item paragraph owns the entire pasted list.
    let source = "- 第一项\n\n  ";
    let (mut app, dir) = live_doc("md-paste-list-cont", source);
    app.editor.active_mut().unwrap().selection =
        plinth_core::Selection::point(source.chars().count());
    settle(&mut app);
    app.clipboard.copied = Some("- 粘贴项一\n- 粘贴项二\n  - 子项".into());
    app.paste();
    assert_eq!(
        doc_text(&app),
        "- 第一项\n\n  - 粘贴项一\n  - 粘贴项二\n    - 子项"
    );
    app.run(plinth_editor::Command::Undo);
    assert_eq!(doc_text(&app), source);
    std::fs::remove_dir_all(dir).unwrap();

    // 2. HTML list pasted onto a blank line after a list item also stays level-1.
    let source = "- 第一项\n  ";
    let (mut app, dir) = live_doc("md-paste-list-html", source);
    app.editor.active_mut().unwrap().selection =
        plinth_core::Selection::point(source.chars().count());
    settle(&mut app);
    app.clipboard.copied = Some("- 网页项".into());
    app.clipboard.copied_html = Some("<ul><li>网页项</li><li>第二项</li></ul>".into());
    app.paste();
    let result = doc_text(&app);
    assert!(
        result.contains("\n- 网页项") && !result.contains("  - 网页项"),
        "{result:?}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn paste_plain_escapes_markdown_in_prose_only() {
    let (mut app, dir) = live_doc("md-paste-plain-escape", "正文 \n\n```\ninside\n```\n");
    put_caret(&mut app, "正文 ", true);
    app.clipboard.copied = Some("# Title *em* [link](https://a.dev)".into());
    app.clipboard.copied_html = Some("<h1>Title</h1>".into());
    assert!(app.run_action(crate::keymap::Action::MarkdownPastePlain));
    assert!(
        doc_text(&app).starts_with("正文 \\# Title \\*em\\* &#91;link&#93;(https://a.dev)\n"),
        "{}",
        doc_text(&app)
    );

    // Inside fenced code block: plain paste stays literal without backslash escapes.
    put_caret(&mut app, "inside", true);
    app.clipboard.copied = Some(" # Title *em*".into());
    assert!(app.run_action(crate::keymap::Action::MarkdownPastePlain));
    assert!(
        doc_text(&app).contains("```\ninside # Title *em*\n```"),
        "{}",
        doc_text(&app)
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cross_doc_copy_paste_recalculates_relative_links_and_copies_per_doc_assets() {
    let root = sample_folder("cross-doc-paste");
    std::fs::create_dir_all(root.join("a/sub/img")).unwrap();
    std::fs::create_dir_all(root.join("b")).unwrap();
    std::fs::write(root.join("a/sub/img/shot.png"), b"pngdata").unwrap();
    std::fs::write(root.join("shared.md"), "# shared\n").unwrap();
    let src_content = "![截屏](img/shot.png) [指南](../../shared.md)\n";
    std::fs::write(root.join("a/sub/src.md"), src_content).unwrap();
    std::fs::write(root.join("b/dst.md"), "").unwrap();

    let mut app = blank_app(false);
    app.open_path(&root);
    app.open_path(&root.join("a/sub/src.md"));
    settle(&mut app);

    // Source mode copy -> live mode paste across folders.
    app.set_preview_mode(PreviewMode::Source);
    settle(&mut app);
    app.focus = Focus::Editor;
    app.select(0, doc_text(&app).chars().count());
    app.copy(false);

    app.open_path(&root.join("b/dst.md"));
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    assert!(app.markdown_live());
    app.paste();
    settle(&mut app);
    assert_eq!(
        doc_text(&app),
        "![截屏](../a/sub/img/shot.png) [指南](../shared.md)\n"
    );

    // CopyAlways uses the resolved per-note folder. A template alone never grants a copy.
    app.config.markdown_image_insert_action = Some(plinth_config::ImageInsertAction::CopyAlways);
    std::fs::create_dir_all(root.join("b/other")).unwrap();
    std::fs::write(root.join("b/other/target.md"), "").unwrap();
    app.config.markdown_image_folder = Some("${filename}.assets".into());
    app.open_path(&root.join("a/sub/src.md"));
    settle(&mut app);
    app.focus = Focus::Editor;
    app.select(0, doc_text(&app).chars().count());
    app.copy(false);

    app.open_path(&root.join("b/other/target.md"));
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    app.paste();
    settle(&mut app);
    assert!(
        doc_text(&app).contains("![截屏](target.assets/shot.png)"),
        "{:?}",
        doc_text(&app)
    );
    assert!(root.join("b/other/target.assets/shot.png").is_file());

    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn plain_pasted_brackets_remain_text_on_reopen() {
    let (mut app, dir) = live_doc("literal-brackets", "");
    let text = "通知 [待确认] 南桥集合 [网站](https://example.org)";
    app.clipboard.copied = Some(text.to_owned());
    assert!(app.run_action(crate::keymap::Action::MarkdownPastePlain));
    settle(&mut app);
    app.save_active();
    let mut reopened = app_with(&dir.join("LIVE.md"), false);
    paint(&mut reopened);
    reopened.set_preview_mode(PreviewMode::Preview);
    settle(&mut reopened);
    assert_eq!(
        reopened.preview.markdown.full_text().unwrap().trim_end(),
        text
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn table_menu_copy_keeps_the_source_image_despite_a_namesake() {
    let root = sample_folder("menu-table-copy");
    let source = root.join("src.md");
    let target = root.join("other");
    std::fs::create_dir_all(&target).unwrap();
    std::fs::write(
        &source,
        "| 位置 | 示意 |\n| --- | --- |\n| 桥 | ![图](map.png) |\n",
    )
    .unwrap();
    std::fs::write(root.join("map.png"), b"original").unwrap();
    std::fs::write(target.join("map.png"), b"namesake").unwrap();
    std::fs::write(target.join("copy.md"), "").unwrap();
    let mut app = blank_app(false);
    app.open_path(&root);
    app.open_path(&source);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let paste_table = |app: &mut App, file: &str| {
        let range = app.hits.markdown_tables[0].range.clone();
        assert!(app.run_table_handle_op(range, 1, 1, "copy-table"));
        app.open_path(&target.join(file));
        app.set_preview_mode(PreviewMode::Preview);
        settle(app);
        app.paste();
        settle(app);
    };
    app.config.markdown_image_folder = Some("${filename}.assets".into());
    paste_table(&mut app, "copy.md");
    assert!(!target.join("copy.assets").exists());
    assert!(
        doc_text(&app).contains("![图](../map.png)"),
        "{}",
        doc_text(&app)
    );
    assert_eq!(std::fs::read(target.join("map.png")).unwrap(), b"namesake");

    std::fs::write(target.join("note.md"), "").unwrap();
    app.config.markdown_image_insert_action = Some(plinth_config::ImageInsertAction::CopyAlways);
    app.open_path(&source);
    settle(&mut app);
    paste_table(&mut app, "note.md");
    assert!(doc_text(&app).contains("![图](note.assets/map.png)"));
    assert_eq!(
        std::fs::read(target.join("note.assets/map.png")).unwrap(),
        b"original"
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn pasting_web_math_prefers_editable_tex_and_undo_restores_the_note() {
    let source = "前文\n";
    let (mut app, dir) = live_doc("md-paste-math", source);
    put_caret(&mut app, "前文", true);
    app.clipboard.copied = Some("x2".into());
    app.clipboard.copied_html = Some("<math><semantics><mi>x2</mi><annotation encoding='application/x-tex'>x^2</annotation></semantics></math>".into());
    app.paste();
    assert_eq!(doc_text(&app), "前文$x^2$\n");
    app.run(plinth_editor::Command::Undo);
    assert_eq!(doc_text(&app), source);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn container_fence_paste_keeps_code_indent_and_following_blocks() {
    for (before, margin) in [
        ("- 计划\n\n", "  "),
        ("", "> "),
        ("> 1. 计划\n>\n", ">    "),
        ("", ""),
    ] {
        let source = format!(
            "{before}{margin}```python\n{margin}x = 1\n{margin}```\n\n- 下一条\n\n```js\nlet a = 1;\n```\n"
        );
        let (mut app, dir) = live_doc("md-container-fence", &source);
        put_caret(&mut app, "x = 1", true);
        assert!(app.markdown_key(
            &winit::keyboard::Key::Named(winit::keyboard::NamedKey::Enter),
            false
        ));
        settle(&mut app);
        let edited = doc_text(&app);
        app.clipboard.copied = Some("if x:\r\n    print(x)\r\n\r\ny = 2\r\n# 注释".into());
        app.paste();
        settle(&mut app);
        assert_eq!(doc_text(&app),source.replace("x = 1",&format!("x = 1\n{margin}if x:\n{margin}    print(x)\n{margin}\n{margin}y = 2\n{margin}# 注释")));
        app.run(plinth_editor::Command::Undo);
        settle(&mut app);
        assert_eq!(doc_text(&app), edited);
        let _ = std::fs::remove_dir_all(dir);
    }
}
