//! 「编辑与写作」重塑功能测试：三档专注模式与打字机联动、链接点击与剪贴板行为、
//! 中文排版四件套（含两步撤销与一键整理）及英文拼写检查波浪线/右键词典闭环。

use super::*;
use crate::app::input::context_menu::MenuCommand;
use crate::keymap::Action;
use crate::layout::Setting;
use plinth_richtext::DecorationLayer;
use winit::keyboard::{Key, NamedKey};

#[test]
fn cjk_spacing_maps_selections_and_history_across_unchanged_lines() {
    use plinth_core::Selection;
    use plinth_editor::Command;

    let raw = "甲A\n\n中😀间\n\n末B";
    let (mut app, dir) = live_doc("md-cjk-selections", raw);
    let before = Selection::new(7, 4);
    let after = Selection::new(8, 5);
    app.editor
        .active_mut()
        .unwrap()
        .set_selections(vec![before, Selection::point(raw.chars().count())], 0);
    for (action, text, primary) in [
        (None, "甲 A\n\n中😀间\n\n末 B", after),
        (Some(Command::Undo), raw, before),
        (Some(Command::Redo), "甲 A\n\n中😀间\n\n末 B", after),
    ] {
        if let Some(command) = action {
            app.run(command);
        } else {
            assert!(app.run_action(Action::FormatCjkSpacing));
        }
        assert_eq!(doc_text(&app), text);
        let doc = app.editor.active().unwrap();
        assert_eq!(doc.selection, primary);
        assert_eq!(
            doc.extra_selections(),
            &[Selection::point(text.chars().count())]
        );
    }
    let _ = std::fs::remove_dir_all(dir);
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

#[test]
fn spell_views_share_utf8_ranges_and_reject_stale_replacement() {
    let original =
        "中文🙂 There is a chance of rain tomorrow morning. Please check the speling.\r\n";
    let (mut app, dir) = live_doc("spell-shared-utf8", original);
    app.settings_toggle(Setting::SpellCheck);
    settle(&mut app);
    assert_eq!(doc_text(&app), original);
    assert_eq!(app.active_spell_issue_count(), 1);
    let start = original.find("speling").unwrap();
    let range = start..start + 7;
    let menu = app.spell_menu(range.clone(), "speling".into()).unwrap();
    let fix = menu.suggestions.iter().find(|s| *s == "spelling").unwrap();
    let key = app.source_spell.cache_key;
    app.set_preview_mode(PreviewMode::Source);
    settle(&mut app);
    assert_eq!(key, app.source_spell.cache_key);
    assert_eq!(app.source_spell.issues[0].start_byte, start);
    app.replace_misspelled_word(&menu, fix);
    assert_eq!(doc_text(&app), original.replace("speling", "spelling"));
    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), original);
    app.replace_misspelled_word(&menu, fix);
    assert_eq!(doc_text(&app), original);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let menu = app.spell_menu(range, "speling".into()).unwrap();
    app.replace_misspelled_word(&menu, fix);
    assert_eq!(doc_text(&app), original.replace("speling", "spelling"));
    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), original);
    app.settings_toggle(Setting::SpellCheck);
    assert!(app.source_spell.visible_doc.is_none());
    app.ime.preedit = "zhong".into();
    app.settings_toggle(Setting::SpellCheck);
    app.refresh_source_spell_issues(false);
    assert!(!app.spell_ready());
    app.ime.preedit.clear();
    app.refresh_source_spell_issues(false);
    assert_eq!(app.active_spell_issue_count(), 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn spell_dictionary_survives_reload_and_write_failure() {
    let (mut app, dir) = live_doc("spell-custom-reload", "speling writed");
    let path = dir.join("settings.json");
    app.store.config_path = Some(path.clone());
    app.settings_toggle(Setting::SpellCheck);
    app.add_spell_dictionary_word("Speling");
    app.add_spell_dictionary_word("speling");
    let (saved, warnings) = plinth_config::Config::load_from(&path);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(
        saved.markdown_spell_check_dictionary,
        Some(vec!["Speling".to_owned()])
    );
    let bytes = std::fs::read(&path).unwrap();
    app.store.config_path = Some(path.join("invalid.json"));
    app.add_spell_dictionary_word("writed");
    assert_eq!(app.notice.kind, crate::app::NoticeKind::Error);
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert_eq!(
        app.config.markdown_spell_check_dictionary,
        saved.markdown_spell_check_dictionary
    );
    app.store.config_path = Some(path);
    app.adopt_config(saved);
    settle(&mut app);
    assert_eq!(app.active_spell_issue_count(), 1);
    let mut config = app.config.clone();
    config.markdown_spell_check_dictionary = None;
    app.adopt_config(config);
    settle(&mut app);
    assert_eq!(app.active_spell_issue_count(), 2);
    let _ = std::fs::remove_dir_all(dir);
}
