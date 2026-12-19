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
    app.clipboard.copied = Some("https://github.com/Loosand/plinth".into());
    select(&mut app, "正文");
    assert!(app.run_action(Action::MarkdownLink));
    assert!(marked(&app).ends_with("[正文](https://github.com/Loosand/plinth)|\n"));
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

    // 打字机模式：点击放光标时不滚动，免得拖成选区。
    app.scroll.keyed = false;
    put_caret(&mut app, "第 40 段的第一行", true);
    app.ensure_caret_visible();
    app.scroll.glide = None;
    let clicked = app.editor.active().unwrap().scroll_line;
    // 用键盘移动光标后，这一行在编辑区中间。
    app.scroll.keyed = true;
    app.ensure_caret_visible();
    app.scroll.glide = None;
    let doc = app.editor.active().unwrap();
    let row = doc.row_at(doc.selection.head) as f64;
    let visible = app.visible_lines() as f64;
    assert!((doc.scroll_line - (row + 0.5 - visible / 2.0)).abs() < 1.0);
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
        "[![图](shot.png)](https://github.com/Loosand/plinth)\n\n后文\n",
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
        assert!(app.hits.selection_card.is_none(), "{selection}");
        assert!(!app.action_available(Action::MarkdownBold), "{selection}");
        assert!(!app.run_action(Action::MarkdownBold), "{selection}");
        assert_eq!(doc_text(&app), source);
    }
    select(&mut app, "前文\n\n后文");
    app.offer_selection_toolbar();
    paint(&mut app);
    assert!(app.hits.selection_card.is_some());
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

fn open_code_language_badge(app: &mut App) {
    use crate::app::preview::markdown::laid::CODE_LANG;
    let code = *app.hits.markdown_codes.first().expect("code block drawn");
    app.on_mouse_move(code.x + 20.0, code.y + 10.0);
    paint(app);
    let (badge, _) = app
        .hits
        .markdown_links
        .iter()
        .find(|(_, u)| u.starts_with(CODE_LANG))
        .cloned()
        .expect("code block offers clickable language badge on hover");
    super::click(app, (badge.x + badge.w / 2.0, badge.y + badge.h / 2.0));
    paint(app);
    assert!(app.hits.suggest_card.is_some());
}

fn choose_code_language(app: &mut App, language: &str) {
    use crate::app::preview::markdown::suggest::Hit;
    use winit::keyboard::{Key, NamedKey};
    let selected = app
        .preview
        .markdown
        .suggest
        .hits
        .iter()
        .position(|h| matches!(h, Hit::Language { id, .. } if id == language))
        .expect("language present in suggestion list");
    app.preview.markdown.suggest.selected = selected;
    assert!(app.suggest_key(&Key::Named(NamedKey::Enter)));
    settle(app);
}

#[test]
fn code_tools_keep_the_document_still_and_scroll_by_pixels() {
    use crate::app::preview::markdown::laid::COPY;
    use winit::keyboard::{Key, NamedKey};

    let source = "# 工作台脚本\n\n4. 先检查变更，再应用到工作区。\n\n    ```bash\n    python3 工作台/flow_router.py --check\n    python3 工作台/flow_router.py --apply\n    ```\n\n### 处理结果\n\n```python\ndef report(count):\n    if count > 0:\n        print(\"Updated\", count)\n```\n";
    let (mut app, dir) = live_doc("md-code-tools", source);
    let block = app.hits.markdown_codes[0];
    let point = |app: &App| {
        app.preview
            .markdown
            .session
            .layout
            .as_ref()
            .unwrap()
            .caret_point(source.find("python3").unwrap())
            .unwrap()
    };
    let start = point(&app);
    super::click(&mut app, (block.x + 56.0, block.y + block.h / 2.0));
    settle(&mut app);
    assert_eq!(start, point(&app));
    let selection = app.editor.active().unwrap().selection;
    let scroll = app.preview.markdown.scroll();
    shoot(&mut app, "code-hover");
    open_code_language_badge(&mut app);
    assert_eq!(app.editor.active().unwrap().selection, selection);
    assert_eq!(block, app.hits.markdown_codes[0]);
    assert_eq!(scroll, app.preview.markdown.scroll());
    assert_eq!(start, point(&app));
    let card = app.hits.suggest_card.unwrap();
    let anchor = app.preview.markdown.suggest.anchor.unwrap();
    assert!(card.y >= anchor.bottom() || card.bottom() <= anchor.y);
    shoot(&mut app, "code-menu");
    let before = app.preview.markdown.suggest.scroll;
    let dy = if before > 5.0 { 5.0 } else { -5.0 };
    app.on_mouse_move(card.x + 20.0, card.y + 40.0);
    paint(&mut app);
    let scale = app.frame.renderer.as_ref().unwrap().scale_factor();
    let reuses = app.frame.backdrop.reuses();
    app.scroll_by_wheel(
        winit::event::MouseScrollDelta::PixelDelta(winit::dpi::PhysicalPosition::new(
            0.,
            f64::from(dy * scale),
        )),
        true,
    );
    paint(&mut app);
    assert!(
        app.frame.backdrop.reuses() > reuses,
        "menu scroll should reuse the editor"
    );
    assert_eq!(app.preview.markdown.suggest.scroll, before - dy);
    assert_eq!(app.preview.markdown.scroll(), scroll);
    assert_eq!(app.hits.suggest_card, Some(card));
    assert!(app.suggest_key(&Key::Character("p".into())));
    assert!(app.suggest_key(&Key::Named(NamedKey::Backspace)));
    assert!(app.suggest_key(&Key::Character("py".into())));
    assert!(
        matches!(&app.preview.markdown.suggest.hits[app.preview.markdown.suggest.selected],
        crate::app::preview::markdown::suggest::Hit::Language { id, .. } if id == "python")
    );
    assert_eq!(doc_text(&app), source);
    assert!(app.suggest_key(&Key::Named(NamedKey::Escape)));
    paint(&mut app);
    assert!(app.hits.suggest_card.is_none());
    assert_eq!(app.editor.active().unwrap().selection, selection);
    open_code_language_badge(&mut app);
    let copy = app
        .hits
        .markdown_links
        .iter()
        .find(|(_, u)| u == COPY)
        .unwrap()
        .0;
    let center = (copy.x + copy.w * 0.5, copy.y + copy.h * 0.5);
    super::click(&mut app, center);
    shoot(&mut app, "code-copied");
    assert!(app.hits.suggest_card.is_none());
    assert_eq!(
        app.clipboard.copied.as_deref(),
        Some("python3 工作台/flow_router.py --check\npython3 工作台/flow_router.py --apply")
    );
    let (key, _) = app.preview.markdown.copied_code.unwrap();
    app.preview.markdown.copied_code = Some((key, web_time::Instant::now()));
    let _ = app.tick();
    assert!(app.preview.markdown.copied_code.is_none());
    app.clipboard.unavailable = true;
    super::click(&mut app, center);
    assert!(app.preview.markdown.copied_code.is_none());
    assert_eq!(doc_text(&app), source);
    open_code_language_badge(&mut app);
    assert!(app.suggest_key(&Key::Character("py".into())));
    paint(&mut app);
    let selected = app.preview.markdown.suggest.selected;
    let row = app
        .hits
        .suggest
        .iter()
        .find(|(_, i)| *i == selected)
        .unwrap()
        .0;
    super::click(&mut app, (row.x + 40.0, row.y + row.h / 2.0));
    settle(&mut app);
    assert!(app.hits.suggest_card.is_none());
    assert_eq!(doc_text(&app), source.replacen("bash", "python", 1));
    assert_eq!(
        app.editor.active().unwrap().selection.head,
        selection.head + 2
    );
    assert_eq!(app.hits.markdown_codes[0], block);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn code_language_badge_keeps_attributes_on_an_empty_code_block() {
    let (mut app, dir) = live_doc("md-code-lang-empty-badge", "```rust {1}\n```\n");
    open_code_language_badge(&mut app);
    choose_code_language(&mut app, "python");
    assert_eq!(doc_text(&app), "```python {1}\n```\n");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn markdown_image_hover_actions_and_lightbox_preview() {
    use crate::app::preview::markdown::ViewerContent;
    use crate::app::preview::markdown::resize::ImageAction;
    use winit::keyboard::{Key, NamedKey};

    let dir = sample_folder("md-image-hover-lightbox");
    let first_png = plinth_editor::paste::encode_png(220, 140, &[80; 220 * 140 * 4]).unwrap();
    let second_png = plinth_editor::paste::encode_png(200, 120, &[120; 200 * 120 * 4]).unwrap();
    let third_png = plinth_editor::paste::encode_png(240, 120, &[160; 240 * 120 * 4]).unwrap();
    std::fs::write(dir.join("first.png"), first_png).unwrap();
    std::fs::write(dir.join("second.png"), second_png).unwrap();
    let third_path = dir.join("third.png");
    std::fs::write(&third_path, third_png).unwrap();

    let md_path = dir.join("LIVE.md");
    let text = "前文\n\n![主图](first.png)\n\n中段\n\n<img src=\"second.png\" alt=\"副图\" width=\"200\">\n\n后文\n";
    std::fs::write(&md_path, text).unwrap();

    let mut app = app_with(&md_path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);

    let area = app.preview.markdown.area;
    let first = app.hits.markdown_images[0];
    let second = app.hits.markdown_images[1];

    // 1. 悬停第一张图片出现完整四个操作按钮：Edit / Replace / Preview / Delete。
    let center = |r: plinth_render::Rect| (r.x + r.w / 2.0, r.y + r.h / 2.0);
    app.on_mouse_move(first.rect.x + 12.0, first.rect.y + 12.0);
    settle_hover(&mut app);
    paint(&mut app);
    assert_eq!(app.preview.markdown.image_hover, Some(first.rect));
    let overlay = first
        .overlay_layout(area)
        .expect("悬停图片应当生成操作浮条");
    let actions: Vec<ImageAction> = overlay.pill_buttons.iter().map(|(_, a)| *a).collect();
    assert_eq!(
        actions,
        vec![
            ImageAction::Edit,
            ImageAction::Replace,
            ImageAction::Preview,
        ]
    );
    assert!(overlay.delete.is_some());

    // 2. 直接点击图片打开灯箱，支持缩放、1:1、左右切换图库以及点击背景或 Esc 关闭。
    super::click(&mut app, center(first.rect));
    paint(&mut app);
    let view = app
        .preview
        .markdown
        .diagram
        .as_ref()
        .expect("点击图片打开灯箱");
    let shown_rect = match &view.content {
        ViewerContent::Image(img) => {
            assert_eq!(img.gallery.len(), 2);
            assert_eq!(img.index, 0);
            img.shown_rect
        }
        ViewerContent::Mermaid { .. } => panic!("应当打开图片灯箱"),
    };
    let initial_scale = view.scale();
    assert!(app.diagram_view_key(&Key::Character("+".into()), "+", false));
    paint(&mut app);
    assert!(
        app.preview.markdown.diagram.as_ref().unwrap().scale() > initial_scale,
        "放大后倍数增加"
    );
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

    // 点击遮罩空白处关闭灯箱。
    let area_view = app.preview.markdown.diagram.as_ref().unwrap().area;
    let backdrop = (
        area_view.x + 8.0,
        (shown_rect.y - 12.0).max(area_view.y + 8.0),
    );
    assert!(!shown_rect.contains(backdrop.0, backdrop.1));
    super::click(&mut app, backdrop);
    assert!(app.preview.markdown.diagram.is_none());

    // 点击底部胶囊里的眼睛预览按钮同样打开灯箱，Esc 关闭。
    app.on_mouse_move(first.rect.x + 12.0, first.rect.y + 12.0);
    settle_hover(&mut app);
    paint(&mut app);
    let preview_btn = overlay
        .pill_buttons
        .iter()
        .find(|(_, a)| *a == ImageAction::Preview)
        .unwrap()
        .0;
    super::click(&mut app, center(preview_btn));
    paint(&mut app);
    assert!(app.preview.markdown.diagram.is_some());
    assert!(app.diagram_view_key(&Key::Named(NamedKey::Escape), "", false));
    assert!(app.preview.markdown.diagram.is_none());

    // 3. 点击编辑按钮展开图片源码编辑。
    app.on_mouse_move(first.rect.x + 12.0, first.rect.y + 12.0);
    settle_hover(&mut app);
    paint(&mut app);
    let edit_btn = overlay
        .pill_buttons
        .iter()
        .find(|(_, a)| *a == ImageAction::Edit)
        .unwrap()
        .0;
    super::click(&mut app, center(edit_btn));
    paint(&mut app);
    assert!(app.live_caret_shown());

    // 将光标移出后恢复渲染视图。
    put_caret(&mut app, "中段", true);
    settle(&mut app);

    // 4. 触发替换图片：仅改写 HTML <img> 的 src，完整保留 alt 与 width，支持一步撤销。
    let doc = app.editor.active().unwrap();
    let (id, rev) = (doc.id, doc.revision);
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    let second_now = app.hits.markdown_images[1];
    let (s_start, s_end, _) = laid
        .image_source_at(second_now.block, second_now.item)
        .unwrap();
    app.on_picked(
        crate::app::Pick::ReplaceImage(id, rev, s_start, s_end),
        Some(third_path),
    );
    assert!(doc_text(&app).contains("<img src=\"third.png\" alt=\"副图\" width=\"200\">"));
    app.run(plinth_editor::Command::Undo);
    assert!(doc_text(&app).contains("<img src=\"second.png\" alt=\"副图\" width=\"200\">"));
    settle(&mut app);
    let _ = second;

    // 5. 点击右上角删除按钮移除第一张图片，不留三连空行，一步撤销恢复。
    let first_now = app.hits.markdown_images[0];
    app.on_mouse_move(first_now.rect.x + 12.0, first_now.rect.y + 12.0);
    settle_hover(&mut app);
    paint(&mut app);
    let del_btn = first_now
        .overlay_layout(app.preview.markdown.area)
        .unwrap()
        .delete
        .unwrap();
    super::click(&mut app, center(del_btn));
    assert_eq!(
        doc_text(&app),
        "前文\n\n中段\n\n<img src=\"second.png\" alt=\"副图\" width=\"200\">\n\n后文\n"
    );
    app.run(plinth_editor::Command::Undo);
    assert!(doc_text(&app).contains("![主图](first.png)"));

    // 6. 分栏只读预览模式下只提供预览按钮，不显示编辑/替换/删除。
    app.set_preview_mode(PreviewMode::Split);
    settle(&mut app);
    let split_img = app.hits.markdown_images[0];
    assert!(!split_img.editable);
    let split_overlay = split_img.overlay_layout(app.preview.markdown.area).unwrap();
    assert_eq!(
        split_overlay
            .pill_buttons
            .iter()
            .map(|(_, a)| *a)
            .collect::<Vec<_>>(),
        vec![ImageAction::Preview]
    );
    assert!(split_overlay.delete.is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn clicking_image_corner_before_hover_cannot_delete_the_image() {
    use crate::app::preview::markdown::resize::ImageAction;
    let dir = sample_folder("hover-image");
    let png = plinth_editor::paste::encode_png(220, 140, &[80; 220 * 140 * 4]).unwrap();
    std::fs::write(dir.join("sample.png"), png).unwrap();
    let path = dir.join("sample.md");
    let text = "Title\n\n![sample](sample.png)\n\nNext\n";
    std::fs::write(&path, text).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let image = app.hits.markdown_images[0];
    let del = image
        .overlay_layout(app.preview.markdown.area)
        .unwrap()
        .delete
        .unwrap();
    let pt = (del.right() - 1.0, del.y + 1.0);
    app.on_mouse_move(pt.0, pt.1);
    paint(&mut app);
    assert_eq!(app.pointer.hover, Hover::MarkdownImage);
    click(&mut app, pt);
    assert!(app.preview.markdown.diagram.is_some());
    settle_hover(&mut app);
    assert!(app.preview.markdown.image_hover.is_none());
    assert_eq!(doc_text(&app), text);
    assert!(app.diagram_view_key(
        &winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape),
        "",
        false
    ));
    app.cursor_left();
    app.on_mouse_move(pt.0, pt.1);
    assert_eq!(app.pointer.hover, Hover::MarkdownImage);
    settle_hover(&mut app);
    paint(&mut app);
    assert_eq!(app.pointer.hover, Hover::ImageAction(ImageAction::Delete));
    click(&mut app, pt);
    assert!(!doc_text(&app).contains("sample.png"));
    let _ = std::fs::remove_dir_all(dir);
}
