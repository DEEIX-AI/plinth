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
        Some("看<a href=\"https://github.com/Loosand/plinth\">文档</a>".into());
    app.paste();
    assert!(doc_text(&app).ends_with("\n\n看[文档](https://github.com/Loosand/plinth)\n"));
    app.clipboard.copied = Some("fn main() {}".into());
    app.clipboard.copied_html =
        Some("<div><span style=\"color:#00f\">fn</span> main() {}</div>".into());
    app.paste();
    assert!(doc_text(&app).ends_with("github.com/Loosand/plinth)fn main() {}\n"));
    // 选中文字后粘贴 HTML 链接时，以选中的文字作为链接文字。
    app.run(plinth_editor::Command::Insert("\n\n说明".into()));
    let doc = app.editor.active_mut().unwrap();
    let end = doc.text().rope().unwrap().len_chars() - 1;
    doc.selection = plinth_core::Selection::new(end - 2, end);
    app.clipboard.copied = Some("https://github.com/Loosand/plinth".into());
    app.clipboard.copied_html = Some(
        "<a href=\"https://github.com/Loosand/plinth\">https://github.com/Loosand/plinth</a>"
            .into(),
    );
    app.paste();
    assert!(
        doc_text(&app).ends_with("\n\n[说明](https://github.com/Loosand/plinth)\n"),
        "{}",
        doc_text(&app)
    );
    app.clipboard.copied = Some("纯".into());
    app.clipboard.copied_html = Some("<b>纯</b>".into());
    assert!(app.run_action(crate::keymap::Action::MarkdownPastePlain));
    assert!(doc_text(&app).ends_with("(https://github.com/Loosand/plinth)纯\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pasting_a_web_table_preserves_cells_even_when_text_is_absent_or_tabular() {
    use plinth_editor::Command;
    for (name, plain) in [
        ("html-only", None),
        ("html-and-tsv", Some("名称\t说明\n重点\t甲乙")),
    ] {
        let (mut app, dir) = live_doc(&format!("md-web-table-{name}"), "前后\n");
        put_caret(&mut app, "前", true);
        app.clipboard.copied = plain.map(str::to_owned);
        app.clipboard.copied_html = Some("<table><tr><th>名称</th><th>说明</th></tr><tr><td><strong>重点</strong></td><td>甲<br>乙</td></tr></table>".into());
        app.paste();
        let expected = "前\n\n| 名称 | 说明 |\n| --- | --- |\n| **重点** | 甲<br>乙 |\n\n后\n";
        assert_eq!(doc_text(&app), expected);
        assert_eq!(after_caret(&app, 1), "后");
        app.run(Command::Insert("续".into()));
        assert_eq!(doc_text(&app), expected.replace("后", "续后"));
        app.run(Command::Undo);
        assert_eq!(doc_text(&app), expected);
        app.run(Command::Undo);
        assert_eq!(doc_text(&app), "前后\n");
        app.run(Command::Redo);
        settle(&mut app);
        assert_eq!(after_caret(&app, 1), "后");
        let id = app.editor.active().unwrap().id;
        assert!(app.save_document(id, None));
        assert_eq!(
            std::fs::read_to_string(dir.join("LIVE.md")).unwrap(),
            expected
        );
        assert!(
            app.preview
                .markdown
                .session
                .parsed
                .as_ref()
                .unwrap()
                .blocks
                .iter()
                .any(|b| matches!(b, plinth_preview::markdown::Block::Table(..)))
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn pasting_a_web_table_at_the_end_leaves_the_caret_in_a_new_paragraph() {
    use plinth_editor::Command;
    use plinth_preview::markdown::Block;
    let (mut app, dir) = live_doc("md-web-table-at-end", "");
    app.clipboard.copied_html = Some(
        "<table><tr><th>名称</th><th>说明</th></tr><tr><td>茶</td><td>甲</td></tr></table>".into(),
    );
    app.paste();
    // Type before waiting for a reparse or a frame.
    app.run(Command::Insert("继续".into()));
    let expected = "| 名称 | 说明 |\n| --- | --- |\n| 茶 | 甲 |\n\n继续";
    assert_eq!(doc_text(&app), expected);
    settle(&mut app);
    let id = app.editor.active().unwrap().id;
    assert!(app.save_document(id, None));
    assert_eq!(
        std::fs::read_to_string(dir.join("LIVE.md")).unwrap(),
        expected
    );
    app.close_tab(app.editor.index_of(id).unwrap());
    App::apply_preview_state(&mut app.editor, &app.state);
    app.open_path(&dir.join("LIVE.md"));
    settle(&mut app);
    assert!(app.markdown_live());
    let parsed = app.preview.markdown.session.parsed.as_ref().unwrap();
    assert!(matches!(
        parsed.blocks.as_slice(),
        [Block::Table(..), Block::Paragraph(_)]
    ));
    std::fs::remove_dir_all(dir).unwrap();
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
    assert!(app.live_leaf().is_none_or(|leaf| !leaf.table));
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
    assert!(app.live_leaf().is_none_or(|leaf| !leaf.table));
    assert!(caret_screen_y(&app).is_finite());
    app.run(Command::Insert("下文".into()));
    assert_eq!(doc_text(&app), format!("{expected}下文"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn pasting_a_web_table_places_ime_preedit_below_its_last_cell() {
    use winit::event::Ime;
    let (mut app, dir) = live_doc("md-table-ime", "");
    app.panels.sidebar.legacy_chrome = false;
    app.clipboard.copied_html = Some("<table><tr><th>名称</th><th>说明</th></tr><tr><td><strong>重点</strong></td><td>甲<br>乙</td></tr></table>".into());
    app.paste();
    paint(&mut app);
    let id = app.editor.active().unwrap().id;
    app.auto_save(&[id]);
    app.wait_for_saves();
    app.on_ime(Ime::Preedit("nihao".into(), Some((5, 5))));
    paint(&mut app);
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    let caret = app.ime.cursor.expect("IME candidate position");
    let table_bottom = app.preview.markdown.area.y
        + (laid.body_bottom() - laid.height)
        + laid.block_at(0).unwrap().height
        - app.preview.markdown.scroll();
    assert!(
        caret.y >= table_bottom,
        "{caret:?}, table bottom {table_bottom}"
    );
    app.on_ime(Ime::Commit("你好".into()));
    assert!(doc_text(&app).ends_with("| **重点** | 甲<br>乙 |\n\n你好"));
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
fn pasting_pipes_or_code_does_not_add_a_table_separator() {
    let (mut app, dir) = live_doc("md-paste-pipe-prose", "");
    app.clipboard.copied_html = Some("<p>| <strong>普通</strong> |</p>".into());
    app.paste();
    assert_eq!(doc_text(&app), "| **普通** |");
    std::fs::remove_dir_all(dir).unwrap();

    let (mut app, dir) = live_doc("md-paste-tsv-code", "```\n标记\n```\n");
    put_caret(&mut app, "标记", true);
    app.clipboard.copied = Some("名\t量\n茶\t3".into());
    app.clipboard.copied_html =
        Some("<table><tr><td>名</td><td>量</td></tr><tr><td>茶</td><td>3</td></tr></table>".into());
    app.paste();
    assert_eq!(doc_text(&app), "```\n标记名\t量\n茶\t3\n```\n");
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
fn pasting_copied_list_after_blank_or_continuation_line_stays_level_one() {
    // 1. After an indented blank continuation line inside a list item, pasting a level-1 list stays level-1.
    let source = "- 第一项\n\n  ";
    let (mut app, dir) = live_doc("md-paste-list-cont", source);
    app.editor.active_mut().unwrap().selection =
        plinth_core::Selection::point(source.chars().count());
    settle(&mut app);
    app.clipboard.copied = Some("- 粘贴项一\n- 粘贴项二".into());
    app.paste();
    let result = doc_text(&app);
    assert!(
        result.contains("\n- 粘贴项一\n- 粘贴项二") && !result.contains("  - 粘贴项一"),
        "{result:?}"
    );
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
fn pasting_multiline_plain_text_preserves_visible_line_breaks_while_focused_and_unfocused() {
    let sample = concat!(
        "第一点：更新了首页文案描述。\n",
        "第二点：移除了旧的 ~~删除线~~ 内容。\n",
        "第三点：调整了模块展示顺序。\n",
        "第四点：核对了导出分页与边距效果。",
    );
    let (mut app, dir) = live_doc("md-paste-multiline-breaks", "");
    assert!(app.markdown_preserve_line_breaks());

    app.clipboard.copied = Some(sample.into());
    app.paste();
    settle(&mut app);
    assert_eq!(doc_text(&app), sample);

    // Caret stays inside the pasted paragraph immediately after paste: every single `\n` must remain visible.
    let expected_rendered = "第一点：更新了首页文案描述。\n第二点：移除了旧的 删除线 内容。\n第三点：调整了模块展示顺序。\n第四点：核对了导出分页与边距效果。";
    let focused_shown = app.preview.markdown.full_text().unwrap();
    assert_eq!(
        focused_shown.trim_end_matches('\n'),
        expected_rendered,
        "{focused_shown:?}"
    );

    // Move caret into another block to verify unfocused layout matches focused reveal.
    app.run(plinth_editor::Command::Insert("\n\n尾注段落".into()));
    settle(&mut app);
    let unfocused_shown = app.preview.markdown.full_text().unwrap();
    assert!(
        unfocused_shown.starts_with(expected_rendered),
        "{unfocused_shown:?}"
    );

    // Turning the setting off folds soft line breaks in both unfocused and focused states.
    assert!(app.run_action(crate::keymap::Action::MarkdownPreserveLineBreaks));
    settle(&mut app);
    assert!(!app.markdown_preserve_line_breaks());
    let folded = app.preview.markdown.full_text().unwrap();
    assert!(
        folded.contains("第一点：更新了首页文案描述。第二点：移除了旧的 删除线 内容。"),
        "{folded:?}"
    );
    put_caret(&mut app, "第二点", true);
    paint(&mut app);
    let focused_folded = app.preview.markdown.full_text().unwrap();
    assert!(
        focused_folded.contains("第一点：更新了首页文案描述。第二点：移除了旧的 删除线 内容。"),
        "{focused_folded:?}"
    );

    // Turning it back on via setting toggle restores visible single line breaks immediately.
    app.settings_toggle(crate::layout::Setting::MarkdownPreserveLineBreaks);
    settle(&mut app);
    assert!(app.markdown_preserve_line_breaks());
    let restored = app.preview.markdown.full_text().unwrap();
    assert!(restored.starts_with(expected_rendered), "{restored:?}");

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
        doc_text(&app).starts_with("正文 \\# Title \\*em\\* \\[link\\](https://a.dev)\n"),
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
fn table_selection_paste_parses_html_table_even_without_tabs_in_plain_text() {
    let (mut app, dir) = live_doc(
        "md-table-html-paste",
        "| A | B |\n| --- | --- |\n| 1 | 2 |\n| 3 | 4 |\n",
    );
    let doc = app.editor.active().unwrap();
    let table_range = app.preview.markdown.session.parsed.as_ref().unwrap().leaves[0]
        .range
        .clone();
    app.set_table_selection_overlay(crate::app::preview::markdown::TableSelection {
        doc: doc.id,
        revision: doc.revision,
        block: 0,
        range: table_range,
        anchor: (1, 0),
        focus: (2, 1),
    });
    app.clipboard.copied = Some("H1 H2 X Y".into());
    app.clipboard.copied_html = Some(
        "<table><tr><td><strong>H1</strong></td><td>H2</td></tr><tr><td>X</td><td>Y</td></tr></table>"
            .into(),
    );
    app.paste();
    let text = doc_text(&app);
    assert!(text.contains("**H1**"), "{text}");
    assert!(text.contains("| X"), "{text}");
    assert!(text.contains("| **H1**"), "{text}");
    assert!(!text.contains("H1 H2 X Y"), "{text}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn live_inline_pair_completes_skips_backspaces_and_respects_setting() {
    use winit::keyboard::{Key, NamedKey};
    let star = Key::Character("*".into());
    let under = Key::Character("_".into());
    let back = Key::Named(NamedKey::Backspace);

    let (mut app, dir) = live_doc("md-live-inline-pair", "前 \n");
    put_caret(&mut app, "前 ", true);
    assert!(app.markdown_key(&star, false));
    assert_eq!(with_caret(&app), "前 *|*\n");

    // Empty pair backspace removes both delimiters in one step.
    assert!(app.markdown_key(&back, false));
    assert_eq!(with_caret(&app), "前 |\n");

    // Typing opening pair, inner content, and closing delimiter skips over right delimiter.
    assert!(app.markdown_key(&under, false));
    assert_eq!(with_caret(&app), "前 _|_\n");
    app.run(plinth_editor::Command::Insert("ok".into()));
    paint(&mut app);
    assert!(app.markdown_key(&under, false));
    assert_eq!(with_caret(&app), "前 _ok_|\n");

    // Turning setting off disables auto-pairing.
    app.settings_toggle(crate::layout::Setting::MarkdownAutoPair);
    assert!(!app.markdown_auto_pair());
    assert!(!app.markdown_key(&star, false));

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

    // Per-document `${filename}.assets` setting copies the referenced image into dst.assets.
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
