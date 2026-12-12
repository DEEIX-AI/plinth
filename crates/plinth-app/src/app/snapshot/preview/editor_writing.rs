//! 「编辑与写作」重塑功能测试：三档专注模式与打字机联动、链接点击与剪贴板行为、
//! 中文排版四件套（含两步撤销与一键整理）及英文拼写检查波浪线/右键词典闭环。

use super::*;
use crate::app::input::context_menu::MenuCommand;
use crate::keymap::Action;
use crate::layout::Setting;
use plinth_config::{FocusMode, LinkClickBehavior};
use plinth_richtext::DecorationLayer;
use winit::keyboard::{Key, NamedKey};

fn dark_min_luma_in_needle(app: &App, source: &str, needle: &str) -> u32 {
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    let offset = source.find(needle).unwrap() + 1;
    let (fx, fy, fh) = laid.caret_point(offset).unwrap();
    let ox = laid.column_bounds().0 + fx;
    let oy = laid.origin_y(app.preview.markdown.area.y, app.preview.markdown.scroll())
        + laid.content_y(fy);
    let img = app.frame.renderer.as_ref().unwrap().image().unwrap();
    let x0 = ((ox + 1.0) * SCALE).round().max(0.0) as usize;
    let x1 = (((ox + 48.0) * SCALE).round() as usize).min(img.width as usize);
    let y0 = (oy * SCALE).round().max(0.0) as usize;
    let y1 = (((oy + fh) * SCALE).round() as usize).min(img.height as usize);
    let mut min_lum = u32::MAX;
    for py in y0..y1 {
        for px in x0..x1 {
            let argb = img.pixels[py * img.width as usize + px];
            let r = (argb >> 16) & 0xff;
            let g = (argb >> 8) & 0xff;
            let b = argb & 0xff;
            min_lum = min_lum.min(r + g + b);
        }
    }
    min_lum
}

#[test]
fn focus_mode_sentence_vs_paragraph_and_typewriter_linkage() {
    let source = "FirstSentenceAlpha. SecondSentenceBeta.\n\nOutsideParagraphGamma.\n";
    let (mut app, dir) = live_doc("md-focus-sentence", source);
    app.focus = Focus::Editor;
    put_caret(&mut app, "FirstSentenceAlpha", false);
    app.start_live_editing();
    settle(&mut app);

    // 1. 当前段（Paragraph）：同段第二句保持清晰高亮，不同段淡化。
    app.set_markdown_focus_mode(FocusMode::Paragraph);
    paint(&mut app);
    let para_second = dark_min_luma_in_needle(&app, source, "SecondSentenceBeta");
    let para_outside = dark_min_luma_in_needle(&app, source, "OutsideParagraphGamma");
    assert!(
        para_second < para_outside,
        "Paragraph mode should keep same-paragraph sentence darker than outside paragraph: same={para_second}, out={para_outside}"
    );

    // 2. 当前句（Sentence）：同段非当前句也明显淡化。
    app.set_markdown_focus_mode(FocusMode::Sentence);
    paint(&mut app);
    let sent_first = dark_min_luma_in_needle(&app, source, "FirstSentenceAlpha");
    let sent_second = dark_min_luma_in_needle(&app, source, "SecondSentenceBeta");
    assert!(
        sent_second > sent_first + 80,
        "Sentence mode should dim non-active sentence in same paragraph: first={sent_first}, second={sent_second}"
    );

    // 3. 打字机与专注开关联动。
    app.config.markdown_typewriter = Some(false);
    app.config.markdown_focus = Some(FocusMode::Off);
    app.settings_toggle(Setting::MarkdownTypewriterSyncFocus);
    assert_eq!(app.config.markdown_typewriter_sync_focus, Some(true));

    app.settings_toggle(Setting::MarkdownTypewriter);
    assert_eq!(app.config.markdown_typewriter, Some(true));
    assert_eq!(app.config.markdown_focus, Some(FocusMode::Paragraph));

    app.set_markdown_focus_mode(FocusMode::Off);
    assert_eq!(app.config.markdown_typewriter, Some(false));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn link_click_behavior_and_clipboard_markdown_toggles() {
    let filler = "\n\n".repeat(45);
    let source =
        format!("# TopHeading\n\n[JumpNow](#TargetSection)\n{filler}## TargetSection\n\nEnd.\n");
    let (mut app, dir) = live_doc("md-link-clipboard", &source);
    let link_xy = app
        .hits
        .markdown_links
        .iter()
        .find(|(_, u)| u == "#TargetSection")
        .map(|(r, _)| (r.x + r.w * 0.5, r.y + r.h * 0.5))
        .expect("expected anchor link hit rect");

    // 1. LinkClickBehavior::Edit：普通左键编辑，Cmd+Click 打开/跳转；LinkClickBehavior::Open 反转。
    app.set_markdown_link_click(LinkClickBehavior::Edit);
    click(&mut app, link_xy);
    settle(&mut app);
    assert_eq!(app.preview.markdown.scroll(), 0.0);
    assert!(app.live_editing());

    command_click(&mut app, link_xy);
    settle(&mut app);
    assert!(app.preview.markdown.scroll() > 0.0);

    app.preview.markdown.scroll_to(0.0);
    app.preview.markdown.session.live.leave_mode();
    settle(&mut app);

    app.set_markdown_link_click(LinkClickBehavior::Open);
    let link_xy_open = app
        .hits
        .markdown_links
        .iter()
        .find(|(_, u)| u == "#TargetSection")
        .map(|(r, _)| (r.x + r.w * 0.5, r.y + r.h * 0.5))
        .unwrap();
    click(&mut app, link_xy_open);
    settle(&mut app);
    assert!(app.preview.markdown.scroll() > 0.0);

    // 2. MarkdownCopyAsMarkdown 开关控制 Action::Copy 输出。
    let (mut copy_app, dir2) = live_doc("md-copy-toggle", "请看 **重点** 词汇\n");
    {
        let byte = doc_text(&copy_app).find("重点").unwrap();
        let doc = copy_app.editor.active_mut().unwrap();
        let rope = doc.text().rope().unwrap();
        let (a, b) = (
            rope.byte_to_char(byte),
            rope.byte_to_char(byte + "重点".len()),
        );
        doc.selection = plinth_core::Selection::new(a, b);
    }
    copy_app.settings_toggle(Setting::MarkdownCopyAsMarkdown);
    assert_eq!(copy_app.config.markdown_copy_as_markdown, Some(false));
    assert!(copy_app.run_action(Action::Copy));
    assert_eq!(copy_app.clipboard.copied.as_deref(), Some("重点"));
    assert!(copy_app.clipboard.copied_html.is_some());

    copy_app.settings_toggle(Setting::MarkdownCopyAsMarkdown);
    assert_eq!(copy_app.config.markdown_copy_as_markdown, Some(true));
    assert!(copy_app.run_action(Action::Copy));
    assert_eq!(copy_app.clipboard.copied.as_deref(), Some("**重点**"));

    // 3. MarkdownPasteHtmlAsMarkdown 开关控制粘贴网页 HTML 时是否转 Markdown。
    let (mut paste_app, dir3) = live_doc("md-paste-html-toggle", "");
    paste_app.clipboard.copied = Some("纯文本".into());
    paste_app.clipboard.copied_html = Some("<p><strong>加粗</strong></p>".into());
    paste_app.paste();
    assert_eq!(doc_text(&paste_app), "**加粗**");

    paste_app.settings_toggle(Setting::MarkdownPasteHtmlAsMarkdown);
    assert_eq!(
        paste_app.config.markdown_paste_html_as_markdown,
        Some(false)
    );
    paste_app.run(plinth_editor::Command::Insert("\n".into()));
    paste_app.clipboard.copied = Some("纯文本".into());
    paste_app.clipboard.copied_html = Some("<p><strong>不会转换</strong></p>".into());
    paste_app.paste();
    assert_eq!(doc_text(&paste_app), "**加粗**\n纯文本");

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir2);
    let _ = std::fs::remove_dir_all(&dir3);
}

#[test]
fn cjk_typography_suite_two_step_undo_and_format_command() {
    let (mut app, dir) = live_doc("md-cjk-suite", "中");
    app.settings_toggle(Setting::AutoSpaceCjk);
    app.settings_toggle(Setting::CornerQuotes);
    assert_eq!(app.config.markdown_auto_space_cjk, Some(true));
    assert_eq!(app.config.markdown_corner_quotes, Some(true));

    put_caret(&mut app, "中", true);
    app.run(plinth_editor::Command::Insert("A".into()));
    assert_eq!(doc_text(&app), "中 A");

    // 两步撤销：第一步撤回自动补全空格，第二步撤回输入字符 `A`。
    app.run(plinth_editor::Command::Undo);
    assert_eq!(doc_text(&app), "中A");
    app.run(plinth_editor::Command::Undo);
    assert_eq!(doc_text(&app), "中");

    // 直角引号优先 + 中文配对 + 空配对一键退格删除。
    app.run(plinth_editor::Command::Insert("“".into()));
    assert_eq!(doc_text(&app), "中「」");
    assert!(app.markdown_key(&Key::Named(NamedKey::Backspace), false));
    assert_eq!(doc_text(&app), "中");

    // 中文全角前缀快捷键。
    app.run(plinth_editor::Command::Insert("\n＃".into()));
    assert!(app.markdown_key(&Key::Named(NamedKey::Space), false));
    assert_eq!(doc_text(&app), "中\n# ");

    // FormatCjkSpacing 命令仅整理正文，跳过代码与链接。
    let raw = "在Plinth写`RustCode`。\n\n```rust\nlet x=1;//在Code不改\n```\n";
    let (mut fmt_app, dir2) = live_doc("md-cjk-format", raw);
    assert!(fmt_app.run_action(Action::FormatCjkSpacing));
    assert_eq!(
        doc_text(&fmt_app),
        "在 Plinth 写`RustCode`。\n\n```rust\nlet x=1;//在Code不改\n```\n"
    );

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir2);
}

#[test]
fn spell_check_decorations_context_menu_and_custom_dictionary() {
    let source = "Hello wrld and `codetypo` and 中文。\n";
    let (mut app, dir) = live_doc("md-spell-check", source);
    app.settings_toggle(Setting::SpellCheck);
    assert_eq!(app.config.markdown_spell_check, Some(true));
    settle(&mut app);

    // 1. DecorationLayer::SpellCheck 标出 `wrld`，跳过行内代码与中文。
    let marks: Vec<_> = app
        .preview
        .markdown
        .session
        .decorations
        .in_layer(DecorationLayer::SpellCheck)
        .collect();
    let wrld_start = source.find("wrld").unwrap();
    assert_eq!(marks.len(), 1);
    assert_eq!(marks[0].range.start.0, wrld_start);
    assert_eq!(marks[0].range.end.0, wrld_start + 4);

    // 2. 右键点击错词应弹出建议列表和「添加到词典」，执行添加到词典后清除波浪线。
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    let (fx, fy, fh) = laid.caret_point(wrld_start + 1).unwrap();
    let click_x = laid.column_bounds().0 + fx;
    let click_y = laid.origin_y(app.preview.markdown.area.y, app.preview.markdown.scroll())
        + laid.content_y(fy)
        + fh * 0.5;
    right_click(&mut app, (click_x, click_y));
    let cmds: Vec<_> = menu_commands(&app).into_iter().map(|(c, _)| c).collect();
    assert!(cmds.contains(&MenuCommand::SpellAddToDictionary));
    assert!(
        cmds.iter()
            .any(|c| matches!(c, MenuCommand::SpellReplace(_)))
    );

    app.run_menu_command(MenuCommand::SpellAddToDictionary);
    settle(&mut app);
    assert_eq!(
        app.config.markdown_spell_check_dictionary,
        Some(vec!["wrld".to_owned()])
    );
    assert!(
        app.preview
            .markdown
            .session
            .decorations
            .in_layer(DecorationLayer::SpellCheck)
            .next()
            .is_none()
    );

    // 3. 在设置文本框中编辑 SpellCheckDictionary 同步更新并持久化。
    app.open_settings();
    app.settings_show_page(crate::layout::SettingsPage::Editor);
    app.settings_start_editing(Setting::SpellCheckDictionary);
    app.settings
        .editing
        .as_mut()
        .unwrap()
        .1
        .set_text("Customterm, Anotherword, customterm");
    app.settings_commit_field();
    assert_eq!(
        app.config.markdown_spell_check_dictionary,
        Some(vec!["Customterm".to_owned(), "Anotherword".to_owned()])
    );

    let _ = std::fs::remove_dir_all(&dir);
}
