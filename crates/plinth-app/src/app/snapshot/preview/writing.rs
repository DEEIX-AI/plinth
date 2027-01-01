//! Markdown 写作命令的测试：源代码和可编辑的预览中设标题、切换列表和引用、插入块和链接，以及
//! `markdown.shortcuts` 关掉后源代码不再使用这些键。

use super::*;
use crate::keymap::{Action, Context};

/// 打开内容为 `text` 的 Markdown 文件，只看源代码。
pub(super) fn source_doc(name: &str, text: &str) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let path = dir.join("NOTES.md");
    std::fs::write(&path, text).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    (app, dir)
}

/// 返回在光标处插入 `|`（有选区时在两端插入 `[`、`]`）后的文档文字。
pub(super) fn marked(app: &App) -> String {
    let doc = app.editor.active().unwrap();
    let rope = doc.text().rope().unwrap();
    let (a, b) = (
        rope.char_to_byte(doc.selection.from()),
        rope.char_to_byte(doc.selection.to()),
    );
    let mut text = rope.to_string();
    if a == b {
        text.insert(a, '|');
    } else {
        text.insert(b, ']');
        text.insert(a, '[');
    }
    text
}

/// 选中第一处 `needle`。
fn select(app: &mut App, needle: &str) {
    let at = doc_text(app).find(needle).unwrap();
    let doc = app.editor.active_mut().unwrap();
    let rope = doc.text().rope().unwrap();
    let (a, b) = (rope.byte_to_char(at), rope.byte_to_char(at + needle.len()));
    doc.selection = plinth_core::Selection::new(a, b);
}

#[test]
fn writing_commands_edit_the_markdown_source() {
    let (mut app, dir) = source_doc("md-writing", "标题\n\n一\n二\n\n正文\n");
    assert_eq!(app.key_context(), Context::Markdown);
    put_caret(&mut app, "题", false);
    assert!(app.run_action(Action::MarkdownHeading2));
    assert_eq!(marked(&app), "## 标|题\n\n一\n二\n\n正文\n");
    // 同一级再按一次改回正文，一次撤销回到原样。
    assert!(app.run_action(Action::MarkdownHeading2));
    assert_eq!(marked(&app), "标|题\n\n一\n二\n\n正文\n");
    app.run(plinth_editor::Command::Undo);
    app.run(plinth_editor::Command::Undo);
    assert_eq!(doc_text(&app), "标题\n\n一\n二\n\n正文\n");

    // 选中两行：改成有序列表，再改成引用。
    select(&mut app, "一\n二");
    assert!(app.run_action(Action::MarkdownOrderedList));
    assert_eq!(marked(&app), "标题\n\n[1. 一\n2. 二]\n\n正文\n");
    assert!(app.run_action(Action::MarkdownQuote));
    assert_eq!(marked(&app), "标题\n\n[> 1. 一\n> 2. 二]\n\n正文\n");

    // 有字的一行上插入代码块和表格：插在下面，光标在可以接着写的地方。
    put_caret(&mut app, "正文", true);
    assert!(app.run_action(Action::MarkdownCodeBlock));
    assert!(marked(&app).ends_with("正文\n\n```|\n\n```\n"));
    app.run(plinth_editor::Command::Undo);
    put_caret(&mut app, "正文", true);
    assert!(app.run_action(Action::MarkdownTable));
    assert!(
        marked(&app)
            .ends_with("正文\n\n| | |  |  |\n| --- | --- | --- |\n|  |  |  |\n|  |  |  |\n")
    );

    // 选中文字插入链接：剪贴板里是网址时作为地址。
    app.run(plinth_editor::Command::Undo);
    app.clipboard.copied = Some("https://github.com/DEEIX-AI/plinth".into());
    select(&mut app, "正文");
    assert!(app.run_action(Action::MarkdownLink));
    assert!(marked(&app).ends_with("[正文](https://github.com/DEEIX-AI/plinth)|\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 粘贴的图片按设置的目录和名字保存，链接写成相对文档的路径。
#[test]
fn pasted_images_follow_the_folder_and_name_settings() {
    let (mut app, dir) = source_doc("md-paste-image", "");
    app.paste_image(b"one");
    assert_eq!(marked(&app), "![[image]](image.png)");
    assert!(dir.join("image.png").is_file());

    app.config.markdown_image_folder = Some("${filename}.assets".into());
    app.config.markdown_image_name = Some("${filename}-shot".into());
    put_caret(&mut app, "png)", true);
    app.run(plinth_editor::Command::Insert("\n".into()));
    app.paste_image(b"two");
    let pasted = "![image](image.png)\n![[NOTES-shot]](NOTES.assets/NOTES-shot.png)";
    assert_eq!(marked(&app), pasted);
    let saved = dir.join("NOTES.assets/NOTES-shot.png");
    assert_eq!(std::fs::read(saved).unwrap(), b"two");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 专注模式淡化光标所在段落以外的文字，打字机模式让光标所在的行停在中间；F8、F9 切换。
#[test]
fn focus_and_typewriter_modes_follow_the_caret() {
    use crate::app::preview::markdown::paragraph_lines;
    let text: String = (0..80)
        .map(|i| format!("第 {i} 段的第一行\n第 {i} 段的第二行\n\n"))
        .collect();
    let (mut app, dir) = source_doc("md-focus", &text);
    let rope = app.editor.active().unwrap().text().rope().unwrap().clone();
    let at = rope.line_to_char(4);
    assert_eq!(paragraph_lines(&rope, at), (3, 4));
    assert_eq!(paragraph_lines(&rope, rope.line_to_char(2)), (2, 2));

    // F8、F9 在 Markdown 文件里切换两种模式。
    assert!(app.run_action(Action::MarkdownFocusMode));
    assert!(app.run_action(Action::MarkdownTypewriterMode));
    assert!(app.markdown_focus() && app.markdown_typewriter());
    paint_once(&mut app);

    // 打字机模式：点击放光标时不滚动，免得拖成选区。
    app.scroll.keyed = false;
    app.set_active_scroll(116.);
    put_caret(&mut app, "第 40 段的第一行", true);
    app.ensure_caret_visible();
    app.scroll.glide = None;
    let clicked = app.editor.active().unwrap().scroll_line;
    assert_eq!(clicked, 116.);
    // 用键盘移动光标后，行中心回到编辑区高度的 45%。
    app.scroll.keyed = true;
    app.ensure_caret_visible();
    app.scroll.glide = None;
    let doc = app.editor.active().unwrap();
    let row = doc.row_at(doc.selection.head) as f64;
    let y = (row + 0.5 - app.editor_view_line(doc)) as f32 * app.editor_line_height();
    assert!((y + app.layout.text.y - app.layout.editor.y - app.layout.editor.h * 0.45).abs() < 1.5);
    assert!(clicked < doc.scroll_line);
    shoot(&mut app, "md-focus-source");

    // 可编辑的预览里同样淡化其余的块。
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    app.start_live_editing();
    settle(&mut app);
    shoot(&mut app, "md-focus-preview");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 右键菜单「在新标签中打开图片」打开本地图片，包括包在链接中的图片。
#[test]
fn images_open_in_a_tab_from_the_menu() {
    use crate::app::input::context_menu::MenuCommand;
    let dir = sample_folder("md-image-open");
    let png = plinth_editor::paste::encode_png(200, 120, &[90; 200 * 120 * 4]).unwrap();
    std::fs::write(dir.join("shot.png"), png).unwrap();
    let path = dir.join("LIVE.md");
    std::fs::write(
        &path,
        "[![图](shot.png)](https://github.com/DEEIX-AI/plinth)\n\n后文\n",
    )
    .unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let [(image, _)] = app.hits.markdown_pictures.clone()[..] else {
        panic!("画出了一张本地图片");
    };
    right_click(&mut app, (image.x + 20.0, image.y + 20.0));
    assert!(menu_commands(&app).contains(&(MenuCommand::OpenImage, true)));
    app.run_menu_command(MenuCommand::OpenImage);
    settle(&mut app);
    let opened = app.editor.active().and_then(|d| d.path.clone()).unwrap();
    assert!(
        opened.ends_with("md-image-open/shot.png"),
        "{}",
        opened.display()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn image_upload_menu_targets_only_the_clicked_local_image() {
    use crate::app::input::context_menu::MenuCommand;
    let dir = sample_folder("md-image-upload-menu");
    let png = plinth_editor::paste::encode_png(164, 90, &[90; 164 * 90 * 4]).unwrap();
    std::fs::write(dir.join("shot.png"), png).unwrap();
    let path = dir.join("LIVE.md");
    let source = "![First](shot.png)\n\n[![Second](shot.png)](https://example.org)\n\nEnd\n";
    std::fs::write(&path, source).unwrap();
    let mut app = app_with(&path, false);
    app.config.markdown_image_upload = Some(true);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let second = app.hits.markdown_images[1].rect;
    right_click(&mut app, (second.x + 20.0, second.y + 20.0));
    assert!(menu_commands(&app).contains(&(MenuCommand::UploadImage, true)));
    assert_eq!(
        &source[app.local_upload_target().unwrap()],
        "![Second](shot.png)"
    );
    app.run_menu_command(MenuCommand::UploadImage);
    assert!(app.alert_key(
        &winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape),
        false
    ));
    assert_eq!(doc_text(&app), source);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：HTML 块中前一张图片无法加载时，调整的仍是右键点击的图片。
#[test]
fn resizing_picks_the_clicked_image_when_an_earlier_one_fails() {
    use crate::app::input::context_menu::MenuCommand;
    let dir = sample_folder("md-image-resize-failed");
    let png = plinth_editor::paste::encode_png(200, 80, &[90; 200 * 80 * 4]).unwrap();
    std::fs::write(dir.join("logo.png"), png).unwrap();
    let path = dir.join("LIVE.md");
    let text = "<p align=\"center\">\n  <img src=\"missing.png\" alt=\"无\">\n  \
        <img src=\"logo.png\" alt=\"标志\">\n</p>\n\n后文\n";
    std::fs::write(&path, text).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let [image] = app.hits.markdown_images[..] else {
        panic!("只画出了读得出的那张");
    };
    let center = (image.rect.x + 20.0, image.rect.y + 20.0);
    right_click(&mut app, center);
    app.run_menu_command(MenuCommand::ImageWidth(50));
    let changed =
        "<img src=\"missing.png\" alt=\"无\">\n  <img src=\"logo.png\" alt=\"标志\" width=\"50%\">";
    assert!(doc_text(&app).contains(changed), "{}", doc_text(&app));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unsupported_selections_do_not_offer_inline_tool_buttons() {
    use crate::keymap::Action;
    let source =
        "前文\n\n后文\n\n```text\n代码示例\n```\n\n| 列甲 | 列乙 |\n| --- | --- |\n| 茶 | 纸 |";
    let (mut app, dir) = live_doc("md-toolbar-disabled", source);
    for selection in ["代码", "茶 | 纸"] {
        select(&mut app, selection);
        app.offer_selection_toolbar();
        paint(&mut app);
        assert!(
            app.hits
                .selection_bar
                .rect_of(&crate::app::hits::SelectionBarHit::Card)
                .is_none(),
            "{selection}"
        );
        assert!(!app.action_available(Action::MarkdownBold), "{selection}");
        assert!(!app.run_action(Action::MarkdownBold), "{selection}");
        assert_eq!(doc_text(&app), source);
    }
    select(&mut app, "前文\n\n后文");
    app.offer_selection_toolbar();
    paint(&mut app);
    assert!(
        app.hits
            .selection_bar
            .rect_of(&crate::app::hits::SelectionBarHit::Card)
            .is_some()
    );
    assert!(app.action_available(Action::MarkdownBold));
    assert!(app.run_action(Action::MarkdownBold));
    settle(&mut app);
    assert!(doc_text(&app).starts_with("**前文**\n\n**后文**\n\n"));
    std::fs::remove_dir_all(dir).unwrap();
}

/// 可编辑的预览中同样可以用 `/` 呼出写作命令。
#[test]
fn slash_commands_work_in_the_editable_preview() {
    use winit::keyboard::{Key, NamedKey};
    let (mut app, dir) = live_doc("md-slash-live", "前文\n\n");
    put_caret(&mut app, "前文\n\n", true);
    app.start_live_editing();
    app.track_suggest();
    app.run(plinth_editor::Command::Insert("/yinyong".into()));
    app.track_suggest();
    assert!(!app.preview.markdown.suggest.hits.is_empty());
    paint(&mut app);
    assert!(app.suggest_key(&Key::Named(NamedKey::Enter)));
    assert_eq!(doc_text(&app), "前文\n\n> ");
    app.run(plinth_editor::Command::Undo);
    assert_eq!(doc_text(&app), "前文\n\n/yinyong");
    app.run(plinth_editor::Command::Redo);
    assert_eq!(doc_text(&app), "前文\n\n> ");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn empty_markdown_does_not_steal_focus_from_the_new_file_name_input() {
    use crate::app::Focus;
    use winit::event::Ime;

    // 与 `App::redraw` 相同：每次绘制前先推进预览（空白笔记的自动聚焦就在这一步）。
    let frame = |app: &mut App| {
        app.prepare_previews_after_switch(None);
        paint(app);
    };

    // 空白笔记打开时聚焦编辑区；随后在文件树中新建文件，之后的每一帧都不能把焦点抢回编辑区。
    let (mut app, dir) = live_doc("md-empty-new-file-focus", "");
    assert_eq!(app.focus, Focus::Editor);

    app.start_new_entry(false);
    assert_eq!(app.focus, Focus::Prompt);
    frame(&mut app);
    frame(&mut app);
    assert_eq!(app.focus, Focus::Prompt);

    // 输入的名字进入命名输入框，笔记内容不变。
    app.panels.name_input.as_mut().unwrap().field.set_text("");
    app.on_ime(Ime::Commit("bug".into()));
    frame(&mut app);
    assert_eq!(app.focus, Focus::Prompt);
    assert_eq!(app.panels.name_input.as_ref().unwrap().field.text(), "bug");
    assert_eq!(doc_text(&app), "");

    // 取消新建回到触发前的编辑区焦点；主动将焦点移到文件树本身时，空白笔记同样不会抢焦点。
    app.close_name_input();
    frame(&mut app);
    assert_eq!(app.focus, Focus::Editor);
    app.focus = Focus::Tree;
    frame(&mut app);
    assert_eq!(app.focus, Focus::Tree);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn picked_media_and_files_insert_relative_markdown_links() {
    use crate::app::Pick;
    let (mut app, dir) = live_doc("md-pick-file", "");
    let id = app.editor.active().unwrap().id;
    let photo = dir.join("pic.png");
    let doc_file = dir.join("spec.pdf");
    std::fs::write(&photo, b"png").unwrap();
    std::fs::write(&doc_file, b"pdf").unwrap();

    app.on_picked(Pick::InsertImage(id), Some(photo));
    assert!(
        doc_text(&app).contains("![pic](pic.png)"),
        "{}",
        doc_text(&app)
    );

    app.run(plinth_editor::Command::Insert("\n".into()));
    app.on_picked(Pick::AttachFile(id), Some(doc_file));
    assert!(
        doc_text(&app).contains("[spec.pdf](spec.pdf)"),
        "{}",
        doc_text(&app)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn code_tools_keep_the_document_still_and_scroll_by_pixels() {
    use plinth_typeset::Item;
    let source = "# 工作台脚本\n\n4. 先检查变更，再应用到工作区。\n\n    ```bash\n    python3 工作台/flow_router.py --check\n    python3 工作台/flow_router.py --apply\n    ```\n\n### 处理结果\n\n```python\ndef report(count):\n    if count > 0:\n        print(\"Updated\", count)\n```\n";
    let (mut app, dir) = live_doc("md-code-tools", source);
    let block = app.hits.markdown_codes[0];
    let laid = markdown_layout(&app);
    let code_block_idx = laid
        .iter_blocks()
        .find(|(_, _, b)| b.items().iter().any(|it| matches!(it, Item::Code { .. })))
        .map(|(i, _, _)| i)
        .expect("fenced code block present");
    // Unfocused: static top-right language label is rendered inside the card, no overhanging toolbar.
    assert!(
        laid.block_at(code_block_idx)
            .unwrap()
            .items()
            .iter()
            .any(|it| matches!(it, Item::Text { text, span: None, .. } if &**text == "bash"))
    );
    let point = |app: &App| {
        markdown_layout(app)
            .caret_point(source.find("python3").unwrap())
            .unwrap()
    };
    let start = point(&app);
    super::click(&mut app, (block.x + 56.0, block.y + block.h / 2.0));
    settle(&mut app);
    // Focused: opening and closing fences are revealed inside the card without shifting body horizontally.
    let focused_text = markdown_layout(&app)
        .block_at(code_block_idx)
        .unwrap()
        .text()
        .to_owned();
    assert!(focused_text.contains("```bash"), "{focused_text}");
    assert!(focused_text.contains("```"), "{focused_text}");
    assert_eq!(start.0, point(&app).0);
    // Static language label is hidden while focused.
    assert!(
        !markdown_layout(&app)
            .block_at(code_block_idx)
            .unwrap()
            .items()
            .iter()
            .any(|it| matches!(it, Item::Text { text, span: None, .. } if &**text == "bash"))
    );
    assert!(app.hits.suggest_card().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn code_block_copy_button_shows_on_hover_and_in_edit_mode() {
    use crate::app::hits::MarkdownHit;
    use plinth_typeset::Item;

    let source = "```json\n{\"ok\": true}\n```\n\n后文\n";
    let (mut app, dir) = live_doc("md-code-copy-ux", source);
    let block = app.hits.markdown_codes[0];

    // 1. 未聚焦且未悬停：不注册复制按钮。
    app.on_mouse_move(block.x, block.bottom() + 40.0);
    paint(&mut app);
    assert!(
        !app.hits
            .markdown_links
            .iter()
            .any(|(_, hit)| matches!(hit, MarkdownHit::CopyCode { .. }))
    );

    // 2. 未聚焦但悬停代码块：复制按钮出现在右上角语言标签左侧，点击复制代码正文。
    app.on_mouse_move(block.x + 24.0, block.y + block.h * 0.5);
    paint(&mut app);
    let copy_idx = app
        .hits
        .markdown_links
        .iter()
        .position(|(_, hit)| matches!(hit, MarkdownHit::CopyCode { .. }))
        .expect("hovered code block must show copy button");
    let copy_rect = app.hits.markdown_links[copy_idx].0;
    let label_x = markdown_layout(&app)
        .block_at(0)
        .unwrap()
        .items()
        .iter()
        .find_map(|it| match it {
            Item::Text {
                x,
                text,
                span: None,
                ..
            } if &**text == "json" => Some(*x + markdown_layout(&app).column_bounds().0),
            _ => None,
        })
        .expect("static json label present");
    assert!(
        copy_rect.right() <= label_x,
        "copy button {copy_rect:?} must sit left of label_x={label_x}"
    );
    app.open_markdown_link(copy_idx);
    assert_eq!(app.clipboard.copied.as_deref(), Some("{\"ok\": true}"));

    // 3. 进入编辑模式后即使鼠标移出代码块，右上角仍保持复制按钮且可复制正文。
    super::click(&mut app, (block.x + 24.0, block.y + block.h * 0.5));
    settle(&mut app);
    app.on_mouse_move(block.x, block.bottom() + 60.0);
    paint(&mut app);
    let edit_copy_idx = app
        .hits
        .markdown_links
        .iter()
        .position(|(_, hit)| matches!(hit, crate::app::hits::MarkdownHit::CopyCode { .. }))
        .expect("editing code block must keep top-right copy button");
    let edit_copy_rect = app.hits.markdown_links[edit_copy_idx].0;
    assert!(edit_copy_rect.right() > label_x);
    app.clipboard.copied = None;
    app.open_markdown_link(edit_copy_idx);
    assert_eq!(app.clipboard.copied.as_deref(), Some("{\"ok\": true}"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn code_language_badge_keeps_attributes_on_an_empty_code_block() {
    let (mut app, dir) = live_doc("md-code-lang-empty-badge", "```rust {1}\n```\n");
    let block = app.hits.markdown_codes[0];
    super::click(&mut app, (block.x + 24.0, block.y + block.h / 2.0));
    settle(&mut app);
    let text = markdown_layout(&app).block_at(0).unwrap().text();
    assert!(text.contains("```rust {1}"), "{text}");
    assert_eq!(doc_text(&app), "```rust {1}\n```\n");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn markdown_image_hover_actions_and_lightbox_preview() {
    use crate::app::hits::SourceButtonKind;
    use crate::app::preview::markdown::ViewerContent;
    use plinth_typeset::SourceBlockKind;
    use winit::keyboard::{Key, NamedKey};

    let dir = sample_folder("md-image-hover-lightbox");
    let first_png = plinth_editor::paste::encode_png(220, 140, &[80; 220 * 140 * 4]).unwrap();
    let second_png = plinth_editor::paste::encode_png(200, 120, &[120; 200 * 120 * 4]).unwrap();
    std::fs::write(dir.join("first.png"), first_png).unwrap();
    std::fs::write(dir.join("second.png"), second_png).unwrap();

    let md_path = dir.join("LIVE.md");
    let text = "前文\n\n![主图](first.png)\n\n中段\n\n<img src=\"second.png\" alt=\"副图\" width=\"200\">\n\n后文\n";
    std::fs::write(&md_path, text).unwrap();

    let mut app = app_with(&md_path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);

    let first = app.hits.markdown_images[0];
    let center = |r: plinth_render::Rect| (r.x + r.w / 2.0, r.y + r.h / 2.0);

    // 1. 悬停第一张图片出现右上角 [放大预览] 与 [</>] 按钮（不再显示旧底部胶囊与删除按钮）。
    app.on_mouse_move(first.rect.x + 12.0, first.rect.y + 12.0);
    settle_hover(&mut app);
    paint(&mut app);
    let btns: Vec<SourceButtonKind> = app
        .hits
        .markdown_source_buttons
        .iter()
        .filter(|b| b.target.kind == SourceBlockKind::Image)
        .map(|b| b.button)
        .collect();
    assert_eq!(
        btns,
        vec![SourceButtonKind::Zoom, SourceButtonKind::ToggleSource]
    );

    // 离开后立即点击角落，即使上一帧的按钮还在，也不能触发源码或放大。
    let corners: Vec<_> = app
        .hits
        .markdown_source_buttons
        .iter()
        .filter(|b| b.target.kind == SourceBlockKind::Image)
        .map(|b| center(b.rect))
        .collect();
    for pt in corners {
        app.cursor_left();
        app.on_mouse_move(pt.0, pt.1);
        assert_eq!(app.pointer.hover, Hover::Markdown(MarkdownHover::Image));
        super::click(&mut app, pt);
        assert!(app.preview.markdown.diagram.is_none());
        assert!(app.preview.markdown.session.drawer.open.is_none());
        assert_eq!(doc_text(&app), text);
        paint(&mut app);
        assert!(app.source_button_at(pt.0, pt.1).is_none());
        settle_hover(&mut app);
        paint(&mut app);
        assert!(app.source_button_at(pt.0, pt.1).is_some());
    }

    // 2. 实时可编辑模式下单击图片主体不直接弹出灯箱也不展开源码。
    super::click(&mut app, center(first.rect));
    paint(&mut app);
    assert!(app.preview.markdown.diagram.is_none());
    assert!(app.preview.markdown.session.drawer.open.is_none());

    // 3. 点击右上角 [放大预览] 打开灯箱，支持缩放、1:1、左右切换图库以及点击背景或 Esc 关闭。
    app.on_mouse_move(first.rect.x + 12.0, first.rect.y + 12.0);
    settle_hover(&mut app);
    paint(&mut app);
    let zoom_btn = app
        .hits
        .markdown_source_buttons
        .iter()
        .find(|b| b.target.kind == SourceBlockKind::Image && b.button == SourceButtonKind::Zoom)
        .unwrap()
        .rect;
    super::click(&mut app, center(zoom_btn));
    paint(&mut app);
    let view = app
        .preview
        .markdown
        .diagram
        .as_ref()
        .expect("点击放大预览按钮打开灯箱");
    let shown_rect = match &view.content {
        ViewerContent::Image(img) => {
            assert_eq!(img.gallery.len(), 2);
            assert_eq!(img.index, 0);
            img.shown_rect
        }
        ViewerContent::Mermaid { .. } => panic!("应当打开图片灯箱"),
    };
    let initial_scale = view.scale();
    use crate::app::preview::markdown::DiagramTool;
    let button = |tool| view.buttons.iter().find(|(_, t)| *t == tool).unwrap().0;
    let plus = button(DiagramTool::ZoomIn);
    let minus = button(DiagramTool::ZoomOut);
    let fit = button(DiagramTool::Fit);
    let close = button(DiagramTool::Close);
    assert!(plus.right() < close.x);
    super::click(&mut app, ((plus.right() + close.x) / 2., center(close).1));
    let view = app.preview.markdown.diagram.as_ref().unwrap();
    assert!(view.grab.is_none());
    assert_eq!(view.scale(), initial_scale);
    super::click(&mut app, center(plus));
    paint(&mut app);
    assert!(app.preview.markdown.diagram.as_ref().unwrap().scale() > initial_scale);
    super::click(&mut app, center(minus));
    paint(&mut app);
    assert!((app.preview.markdown.diagram.as_ref().unwrap().scale() - initial_scale).abs() < 0.001);
    super::click(&mut app, center(fit));
    paint(&mut app);
    assert!(
        app.preview
            .markdown
            .diagram
            .as_ref()
            .unwrap()
            .zoom
            .is_none()
    );
    assert!(app.diagram_view_key(&Key::Character("+".into()), "+", false));
    paint(&mut app);
    assert!(app.preview.markdown.diagram.as_ref().unwrap().scale() > initial_scale);
    assert!(app.diagram_view_key(&Key::Character("1".into()), "1", false));
    paint(&mut app);
    assert_eq!(
        app.preview.markdown.diagram.as_ref().unwrap().zoom,
        Some(1.0)
    );
    assert!(app.diagram_view_key(&Key::Named(NamedKey::ArrowRight), "", false));
    paint(&mut app);
    match &app.preview.markdown.diagram.as_ref().unwrap().content {
        ViewerContent::Image(img) => assert_eq!(img.index, 1),
        ViewerContent::Mermaid { .. } => panic!("预期仍在灯箱"),
    }
    assert!(app.diagram_view_key(&Key::Named(NamedKey::ArrowLeft), "", false));
    paint(&mut app);
    match &app.preview.markdown.diagram.as_ref().unwrap().content {
        ViewerContent::Image(img) => assert_eq!(img.index, 0),
        ViewerContent::Mermaid { .. } => panic!("预期仍在灯箱"),
    }
    // 点击信息条两侧靠近上沿的位置也能切图，不能穿透遮罩关闭灯箱。
    for (tool, index) in [(DiagramTool::Next, 1), (DiagramTool::Prev, 0)] {
        let view = app.preview.markdown.diagram.as_ref().unwrap();
        let r = view.buttons.iter().find(|(_, t)| *t == tool).unwrap().0;
        super::click(&mut app, (center(r).0, r.y + 1.0));
        paint(&mut app);
        let view = app.preview.markdown.diagram.as_ref().unwrap();
        assert!(matches!(&view.content, ViewerContent::Image(img) if img.index == index));
    }
    let area_view = app.preview.markdown.diagram.as_ref().unwrap().area;
    let backdrop = (
        area_view.x + 8.0,
        (shown_rect.y - 12.0).max(area_view.y + 8.0),
    );
    super::click(&mut app, backdrop);
    assert!(app.preview.markdown.diagram.is_none());

    // 4. 点击右上角 [</>] 在图片下方打开源码抽屉，原位变 [×]，下方保留 [复制] 和 [×]。
    app.on_mouse_move(first.rect.x + 12.0, first.rect.y + 12.0);
    settle_hover(&mut app);
    paint(&mut app);
    let src_btn = app
        .hits
        .markdown_source_buttons
        .iter()
        .find(|b| {
            b.target.kind == SourceBlockKind::Image && b.button == SourceButtonKind::ToggleSource
        })
        .unwrap()
        .rect;
    super::click(&mut app, center(src_btn));
    settle(&mut app);
    assert!(app.preview.markdown.session.drawer.open.is_some());
    let (x, y) = center(src_btn);
    assert_eq!(
        app.source_button_at(x, y).unwrap().button,
        SourceButtonKind::Close
    );
    let copy_btn = app
        .hits
        .markdown_source_buttons
        .iter()
        .find(|b| b.button == SourceButtonKind::Copy)
        .expect("展开抽屉应显示复制按钮")
        .rect;
    let close_btn = app
        .hits
        .markdown_source_buttons
        .iter()
        .find(|b| b.button == SourceButtonKind::Close && b.rect != src_btn)
        .expect("展开抽屉应显示关闭按钮")
        .rect;
    super::click(&mut app, center(copy_btn));
    assert_eq!(app.clipboard.copied.as_deref(), Some("![主图](first.png)"));
    // 展开抽屉时，悬停上方图片预览仍应显示 [放大预览] 按钮。
    let open_img = app
        .hits
        .markdown_source_targets
        .iter()
        .find(|t| t.drawer_open && t.kind == SourceBlockKind::Image)
        .expect("展开态图片目标应存在");
    let preview_rect = open_img
        .preview_rect
        .expect("展开态图片目标应记录 preview_rect");
    assert!((preview_rect.y - first.rect.y).abs() <= 1.0);
    assert!(open_img.rect.y >= preview_rect.bottom());
    app.on_mouse_move(preview_rect.x + 16.0, preview_rect.y + 16.0);
    settle_hover(&mut app);
    paint(&mut app);
    assert!(
        app.hits
            .markdown_source_buttons
            .iter()
            .any(|b| b.button == SourceButtonKind::Zoom && b.target.kind == SourceBlockKind::Image),
        "展开图片抽屉时悬停上方预览应显示放大按钮"
    );
    super::click(&mut app, center(close_btn));
    settle(&mut app);
    assert!(app.preview.markdown.session.drawer.open.is_none());

    // 5. 分栏只读预览模式下只提供 [放大预览] 按钮，不显示 [</>]。
    app.set_preview_mode(PreviewMode::Split);
    settle(&mut app);
    let split_img = app.hits.markdown_images[0];
    assert!(!split_img.editable);
    app.on_mouse_move(split_img.rect.x + 12.0, split_img.rect.y + 12.0);
    settle_hover(&mut app);
    paint(&mut app);
    let split_btns: Vec<SourceButtonKind> = app
        .hits
        .markdown_source_buttons
        .iter()
        .filter(|b| b.target.kind == SourceBlockKind::Image)
        .map(|b| b.button)
        .collect();
    assert_eq!(split_btns, vec![SourceButtonKind::Zoom]);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn image_paste_prompt_cancel_invalid_stale_and_colliding_names() {
    let (mut app, dir) = source_doc("paste-image-ask", "");
    app.config.markdown_ask_image_name = Some(true);
    app.config.markdown_image_folder = Some("pics".into());
    app.paste_image(b"cancelled");
    assert_eq!(app.bars.goto_input.as_ref().unwrap().text(), "image");
    shoot(&mut app, "image-name-prompt");
    app.close_prompt();
    assert!(!dir.join("pics").exists());
    app.paste_image(b"stale");
    app.config.markdown_image_folder = Some("assets".into());
    app.submit_prompt();
    assert!(!dir.join("pics").exists() && !dir.join("assets").exists());
    app.paste_image(b"new");
    app.edit_field(|f| f.insert("../oops"));
    app.submit_prompt();
    assert!(app.bars.goto_input.is_some());
    assert!(!dir.join("oops.png").exists());
    assert!(!dir.join("assets").exists());
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    std::fs::write(dir.join("assets/cat.png"), b"old").unwrap();
    app.config.markdown_image_html = Some(true);
    app.config.markdown_image_empty_alt = Some(true);
    app.edit_field(|f| f.insert("cat.png"));
    app.submit_prompt();
    assert_eq!(std::fs::read(dir.join("assets/cat.png")).unwrap(), b"old");
    assert_eq!(std::fs::read(dir.join("assets/cat-1.png")).unwrap(), b"new");
    assert_eq!(marked(&app), r#"<img src="assets/cat-1.png" alt="|">"#);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn wikilink_autocomplete_searches_workspace_notes_and_closes_brackets() {
    use winit::keyboard::{Key, NamedKey};
    let dir = sample_folder("stage3-wikilink");
    std::fs::write(dir.join("note.md"), "").unwrap();
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("sub/architecture.md"), "# 架构\n").unwrap();
    std::fs::write(dir.join("sub/guide.md"), "# 指南\n").unwrap();

    let mut app = app_with(&dir.join("note.md"), false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    app.start_live_editing();
    app.overlays.picker.stale = true;
    app.track_suggest();
    settle(&mut app);

    app.run(plinth_editor::Command::Insert("参考 [[arch".into()));
    app.track_suggest();
    assert!(!app.preview.markdown.suggest.hits.is_empty());
    paint(&mut app);
    assert!(app.hits.suggest_card().is_some());
    assert!(app.suggest_key(&Key::Named(NamedKey::Enter)));
    settle(&mut app);
    assert_eq!(doc_text(&app), "参考 [[architecture]]");

    // 已经存在闭合 `]]` 时只填入中间部分并把光标移至 `]]` 之后。
    app.run(plinth_editor::Command::Insert("\n详见 [[gui]]".into()));
    let end = doc_text(&app).len();
    let doc = app.editor.active_mut().unwrap();
    let caret = doc.text().rope().unwrap().byte_to_char(end - 2);
    doc.selection = plinth_core::Selection::point(caret);
    app.track_suggest();
    app.run(plinth_editor::Command::Insert("d".into()));
    app.track_suggest();
    paint(&mut app);
    assert!(app.suggest_key(&Key::Named(NamedKey::Enter)));
    settle(&mut app);
    assert!(doc_text(&app).contains("详见 [[guide]]"));
    let completed = doc_text(&app);
    let after = plinth_core::Selection::point(completed.chars().count());
    assert_eq!(app.editor.active().unwrap().selection, after);
    app.run(plinth_editor::Command::Undo);
    assert!(doc_text(&app).ends_with("[[guid]]"));
    assert_eq!(
        app.editor.active().unwrap().selection,
        plinth_core::Selection::point(caret + 1)
    );
    app.run(plinth_editor::Command::Redo);
    assert_eq!(doc_text(&app), completed);
    assert_eq!(app.editor.active().unwrap().selection, after);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn callout_autocomplete_header_switcher_and_backspace_revert() {
    use winit::keyboard::{Key, NamedKey};
    let (mut app, dir) = live_doc("stage3-callout", "> [!");
    app.start_live_editing();
    app.track_suggest();
    let end = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .len_chars();
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(end);
    app.run(plinth_editor::Command::Insert("ti".into()));
    app.track_suggest();
    paint(&mut app);
    assert!(app.hits.suggest_card().is_some());
    assert!(app.suggest_key(&Key::Named(NamedKey::Enter)));
    settle(&mut app);
    assert_eq!(doc_text(&app), "> [!TIP]\n> ");

    // 点击 Callout 头部徽标打开原生/浮层类别菜单，不跳转光标也不展开源码补全卡片。
    use crate::app::input::context_menu::{MenuCommand, MenuIcon, MenuTarget, PopupRow};
    use plinth_preview::markdown::Alert;

    let caret_before = app.editor.active().unwrap().selection;
    let rev_before = app.editor.active().unwrap().revision;
    let link_idx = app
        .hits
        .markdown_links
        .iter()
        .position(|(_, hit)| {
            matches!(
                hit,
                crate::app::hits::MarkdownHit::Control(
                    plinth_richtext::overlay::ControlHandle::CalloutKindBadge(_)
                )
            )
        })
        .unwrap();
    app.open_markdown_link(link_idx);
    paint(&mut app);
    assert!(app.hits.suggest_card().is_none());
    assert_eq!(app.editor.active().unwrap().selection, caret_before);
    let menu = app.overlays.context_menu.as_ref().unwrap();
    assert!(matches!(
        menu.target,
        MenuTarget::CalloutKind {
            current: Alert::Tip,
            ..
        }
    ));
    let popup = menu.popup.as_ref().unwrap();
    let rows = &popup.levels[0].rows;
    assert_eq!(rows.len(), Alert::ALL.len());
    for (row, expected) in rows.iter().zip(Alert::ALL) {
        assert!(matches!(
            row,
            PopupRow::Item {
                icon: Some(MenuIcon::Callout(alert)),
                checked,
                enabled: true,
                ..
            } if *alert == expected && *checked == (expected == Alert::Tip)
        ));
    }

    // 选择当前已激活的类别不产生修改。
    app.run_menu_command(MenuCommand::CalloutKind(Alert::Tip));
    assert_eq!(doc_text(&app), "> [!TIP]\n> ");
    assert_eq!(app.editor.active().unwrap().revision, rev_before);

    // 重新打开菜单并切到 Warning，正文中的光标位置随标记长度平移保留。
    app.open_markdown_link(link_idx);
    app.run_menu_command(MenuCommand::CalloutKind(Alert::Warning));
    settle(&mut app);
    assert_eq!(doc_text(&app), "> [!WARNING]\n> ");
    let shifted = "[!WARNING]".len() - "[!TIP]".len();
    assert_eq!(
        app.editor.active().unwrap().selection,
        plinth_core::Selection::point(caret_before.head + shifted)
    );

    // Undo 后恢复 `[!TIP]`，再在正文行首 `> ` 后按 Backspace 退回普通引用。
    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), "> [!TIP]\n> ");
    let end = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .len_chars();
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(end);
    let bs = Key::Named(NamedKey::Backspace);
    assert!(app.markdown_key(&bs, false));
    settle(&mut app);
    assert_eq!(doc_text(&app), "> ");

    // 版本已变更时拒绝应用过期的 Callout 菜单目标。
    let mut app_stale = {
        let (a, d) = live_doc("stage3-callout-stale", "> [!NOTE]\n> body");
        (a, d)
    };
    paint(&mut app_stale.0);
    let note_link = app_stale
        .0
        .hits
        .markdown_links
        .iter()
        .position(|(_, hit)| {
            matches!(
                hit,
                crate::app::hits::MarkdownHit::Control(
                    plinth_richtext::overlay::ControlHandle::CalloutKindBadge(_)
                )
            )
        })
        .unwrap();
    app_stale.0.open_markdown_link(note_link);
    app_stale.0.run(plinth_editor::Command::Insert("x".into()));
    let text_after_edit = doc_text(&app_stale.0);
    app_stale
        .0
        .run_menu_command(MenuCommand::CalloutKind(Alert::Caution));
    assert_eq!(doc_text(&app_stale.0), text_after_edit);
    let _ = std::fs::remove_dir_all(&app_stale.1);

    // 只读文档点击 Callout 徽标不弹出类别切换菜单。
    let (mut ro_app, ro_dir) = live_doc("stage3-callout-ro", "> [!NOTE]\n> body");
    ro_app.editor.active_mut().unwrap().set_locked(true);
    paint(&mut ro_app);
    let ro_link = ro_app
        .hits
        .markdown_links
        .iter()
        .position(|(_, hit)| {
            matches!(
                hit,
                crate::app::hits::MarkdownHit::Control(
                    plinth_richtext::overlay::ControlHandle::CalloutKindBadge(_)
                )
            )
        })
        .unwrap();
    ro_app.open_markdown_link(ro_link);
    assert!(ro_app.overlays.context_menu.is_none());
    let _ = std::fs::remove_dir_all(&ro_dir);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn link_completion_enters_subdirectories_one_level_at_a_time() {
    use crate::app::preview::markdown::suggest::Hit;
    use winit::keyboard::{Key, NamedKey};
    let (mut app, dir) = source_doc("md-suggest-levels", "");
    std::fs::create_dir_all(dir.join("docs/nested")).unwrap();
    std::fs::write(dir.join("docs/nested/guide.md"), "# Guide\n").unwrap();
    app.track_suggest();
    app.run(plinth_editor::Command::Insert("[guide](./".into()));
    for name in ["docs", "nested"] {
        app.track_suggest();
        assert!(
            matches!(app.preview.markdown.suggest.hits.first(), Some(Hit::Directory { name: hit, .. }) if hit == name)
        );
        paint(&mut app);
        assert!(app.suggest_key(&Key::Named(NamedKey::Enter)));
    }
    assert_eq!(marked(&app), "[guide](./docs/nested/|");
    paint(&mut app);
    assert!(app.suggest_key(&Key::Named(NamedKey::Enter)));
    assert_eq!(marked(&app), "[guide](docs/nested/guide.md)|");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn markdown_link_with_a_line_returns_to_the_source_on_close() {
    let (mut app, dir) = source_doc("md-link-line", "[reference](target.md:3)\n");
    let source = app.editor.active().unwrap().id;
    let spare = dir.join("spare.txt");
    let target = dir.join("target.md");
    std::fs::write(&spare, "spare").unwrap();
    std::fs::write(&target, "# Header\n\nTarget line\n").unwrap();
    app.open_path(&spare);
    settle(&mut app);
    app.open_path(&target);
    settle(&mut app);
    app.activate_tab(app.editor.index_of(source).unwrap());
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    assert_eq!(
        app.hits.link_target(0),
        Some(&plinth_preview::note_links::LinkTarget::LocalPath(
            "target.md:3".into()
        ))
    );
    app.open_markdown_link(0);
    settle(&mut app);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.path, Some(plinth_editor::canonical_path(&target)));
    assert_eq!(doc.text().line_of(doc.selection.head), 2);
    let id = doc.id;
    app.close_tabs(vec![id]);
    assert_eq!(app.editor.active().unwrap().id, source);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn task_toggling_skips_code_and_undoes_as_one_edit() {
    let text = "- [ ] one\n- [x] two\n\n```md\n- [ ] literal\n```\n";
    let (mut app, dir) = source_doc("md-toggle-tasks", text);
    app.run(plinth_editor::Command::SelectAll);
    app.toggle_selected_markdown_tasks();
    assert_eq!(
        doc_text(&app),
        text.replacen("[ ] one", "[x] one", 1)
            .replacen("[x] two", "[ ] two", 1)
    );
    app.run(plinth_editor::Command::Undo);
    assert_eq!(doc_text(&app), text);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn apply_snippet_handles_multibyte_utf8_caret_in_block_mode() {
    let (mut app, dir) = live_doc("md-snippet-utf8", "前文\n\n/kw");
    put_caret(&mut app, "/kw", true);
    let start = doc_text(&app).chars().count() - 3;
    assert!(app.apply_snippet("中文$0测试", false, start));
    assert_eq!(doc_text(&app), "前文\n\n中文测试");
    let caret = app.editor.active().unwrap().selection.head;
    assert_eq!(caret, "前文\n\n中文".chars().count());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn selection_toolbar_theme_sizes_match_click_targets() {
    use crate::app::hits::SelectionBarHit;
    use crate::app::preview::markdown::toolbar::Tool;
    let (mut app, dir) = live_doc("md-toolbar-theme", "A sample paragraph");
    select(&mut app, "sample");
    app.offer_selection_toolbar();
    shoot(&mut app, "selection-toolbar-default");
    let default_card = app
        .hits
        .selection_bar
        .rect_of(&SelectionBarHit::Card)
        .unwrap();
    assert_eq!(default_card.h, 36.0);
    let mut variant = app.theme_variant().clone();
    variant.selection_toolbar_bg = Some(plinth_theme::Rgba::hex(0x203040));
    variant.selection_toolbar_icon = Some(plinth_theme::Rgba::hex(0xffffff));
    variant.selection_toolbar_border = Some(plinth_theme::Rgba::hex(0x395877));
    let layout = plinth_theme::ThemeLayout {
        selection_toolbar_button_size: Some(32),
        selection_toolbar_icon_size: Some(18),
        selection_toolbar_padding: Some(6),
        selection_toolbar_gap: Some(3),
        selection_toolbar_shadow: Some(false),
        ..Default::default()
    };
    app.palette = crate::theme::Palette::resolve(app.palette.base, &variant, &layout);
    shoot(&mut app, "selection-toolbar-custom");
    let hits = &app.hits.selection_bar;
    let card = hits.rect_of(&SelectionBarHit::Card).unwrap();
    let bold = hits.rect_of(&SelectionBarHit::Tool(Tool::Bold)).unwrap();
    let italic = hits.rect_of(&SelectionBarHit::Tool(Tool::Italic)).unwrap();
    assert_eq!(card.h, 44.0);
    assert_eq!((bold.w, bold.h), (32.0, 32.0));
    assert_eq!(bold.x - card.x, 6.0);
    assert_eq!(italic.x - bold.right(), 3.0);
    click(&mut app, (bold.right() - 1.0, bold.y + 16.0));
    assert_eq!(doc_text(&app), "A **sample** paragraph");

    app.select_theme(true);
    settle(&mut app);
    select(&mut app, "sample");
    app.offer_selection_toolbar();
    shoot(&mut app, "selection-toolbar-dark-active");
    let dark_card = app
        .hits
        .selection_bar
        .rect_of(&SelectionBarHit::Card)
        .unwrap();
    assert_eq!((dark_card.w, dark_card.h), (default_card.w, default_card.h));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn typewriter_anchors_the_first_frame_and_follows_typing() {
    for mode in [PreviewMode::Source, PreviewMode::Preview] {
        let (mut app, dir) = source_doc("typewriter-empty", "");
        app.set_preview_mode(mode);
        app.window.focused = true;
        app.focus = Focus::Editor;
        app.config.ui_animations = Some(false);
        settle(&mut app);
        let check = |app: &mut App, step: &str| {
            paint_once(app);
            let area = app.layout.editor;
            let caret = app.ime.cursor.expect("visible insertion point");
            let y = caret.y + caret.h * 0.5 - area.y;
            assert!(
                (y - area.h * 0.45).abs() < 1.5,
                "{mode:?} {step}: {y} of {}",
                area.h
            );
        };
        assert!(app.run_action(Action::MarkdownTypewriterMode));
        check(&mut app, "enable");
        assert_eq!(marked(&app), "|");
        assert!(!app.editor.active().unwrap().is_dirty());
        assert!(!app.editor.active().unwrap().history.has_changes());
        app.scroll.keyed = true;
        app.insert_typed_text("字".into());
        check(&mut app, "first character");
        app.run(plinth_editor::Command::Insert("\n第二行".into()));
        check(&mut app, "newline");
        app.run(plinth_editor::Command::Undo);
        check(&mut app, "undo newline");
        app.run(plinth_editor::Command::Undo);
        check(&mut app, "undo to empty");
        assert_eq!(marked(&app), "|");
        let path = dir.join("next.md");
        std::fs::write(&path, "").unwrap();
        app.open_path(&path);
        app.set_preview_mode(mode);
        app.scroll.keyed = false;
        check(&mut app, "open empty");
        app.frame
            .renderer
            .as_mut()
            .unwrap()
            .resize_offscreen(780., 520., SCALE);
        check(&mut app, "resize");
        app.scroll.keyed = true;
        app.run(plinth_editor::Command::Insert("Long paragraph ".repeat(80)));
        check(&mut app, "wrapped last line");
        app.run(plinth_editor::Command::Undo);
        check(&mut app, "remove wrapped text");
        assert!(app.run_action(Action::MarkdownTypewriterMode));
        settle(&mut app);
        let caret = app.ime.cursor.unwrap();
        assert!(caret.y - app.layout.editor.y < app.layout.editor.h * 0.25);
        assert_eq!(marked(&app), "|");
        let _ = std::fs::remove_dir_all(dir);
    }
}
