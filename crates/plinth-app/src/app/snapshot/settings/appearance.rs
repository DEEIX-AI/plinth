//! 外观设置的测试：字体校验与字号切换异常回归。

use super::*;

#[test]
fn settings_font_name_is_checked_and_can_be_abandoned() {
    let dir = search_folder("settings-font");
    let mut app = app_with(&dir, false);
    app.open_settings();
    app.settings_start_editing(Setting::EditorFont);
    assert_eq!(app.focus, Focus::Setting);

    app.edit_field(|f| {
        f.select_all();
        f.insert("绝对不存在的字体 ZZZ")
    });
    app.settings_commit_field();

    // 字体找不到：按 ↩ 提交时停留在输入框并显示错误，配置退回原值。
    assert!(app.settings.editing.is_some());
    assert_eq!(
        app.settings.error,
        Some((
            Setting::EditorFont,
            "未安装字体「绝对不存在的字体 ZZZ」".to_owned()
        ))
    );

    // 字体列表中逐个检查，写明第一个找不到的字体（第一项是系统中已安装的任一字族）。
    if let Some(family) = plinth_render::installed_fonts().first() {
        let list = format!("{}, 绝对不存在的字体 ZZZ, 另一个 YYY", family.name);
        app.edit_field(|f| {
            f.select_all();
            f.insert(&list)
        });
        app.settings_commit_field();
        assert!(app.settings.editing.is_some());
        assert_eq!(
            app.settings.error.as_ref().map(|e| e.1.as_str()),
            Some("未安装字体「绝对不存在的字体 ZZZ」")
        );
    }

    // 找得到但画不出字形的字体（例如字形只放在 `hvgl` 表中）同样不能提交：渲染层会静默改用
    // 默认字体，界面字体设成这种字体时所有文字都是空白。
    let font = dir.join("hvgl.ttf");
    let mut data = vec![0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    data.extend(b"hvgl");
    data.extend([0, 0, 0, 0, 0, 0, 0, 28, 0, 0, 0, 0]);
    std::fs::write(&font, data).unwrap();
    let path = font.to_string_lossy().into_owned();
    app.edit_field(|f| {
        f.select_all();
        f.insert(&path)
    });
    app.settings_commit_field();
    assert!(app.settings.editing.is_some());
    assert_eq!(
        app.settings.error,
        Some((
            Setting::EditorFont,
            format!("不支持字体「{path}」的字形格式")
        ))
    );

    // 配置中原本就是用不了的字体（例如手动改了配置文件）：打开设置时外观页的「代码字体」立即写明原因，
    // 换到编辑器页时同样在「字体」行写明原因。
    app.settings_cancel_field();
    app.close_settings();
    app.config.editor_font = Some(path.clone());
    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    assert!(matches!(&app.settings.error, Some((Setting::CodeFont, _))));
    app.settings_show_page(SettingsPage::Editor);
    assert!(matches!(
        &app.settings.error,
        Some((Setting::EditorFont, _))
    ));
    app.close_settings();
    app.config.editor_font = None;
    app.open_settings();
    app.settings_start_editing(Setting::EditorFont);
    app.edit_field(|f| {
        f.select_all();
        f.insert("绝对不存在的字体 ZZZ")
    });

    // Esc 只放弃本次输入，浮层保持打开，焦点回到浮层。
    app.settings_cancel_field();
    assert!(app.settings.open);
    assert!(app.settings.editing.is_none());
    assert_eq!(app.focus, Focus::Settings);
    assert_eq!(app.config.editor_font, None);

    // 输入到一半就关闭浮层：不完整的名称不保留在配置中。
    app.settings_start_editing(Setting::EditorFont);
    app.edit_field(|f| {
        f.select_all();
        f.insert("JetB")
    });
    assert_eq!(app.config.editor_font.as_deref(), Some("JetB"));
    app.close_settings();
    assert_eq!(app.config.editor_font, None);
    assert_eq!(app.focus, Focus::Editor);

    // 再次打开：从第一页的顶部开始。
    app.open_settings();
    assert_eq!(app.settings.selected, Setting::Language);
    assert_eq!(app.settings_layout().page, SettingsPage::General);
    assert_eq!(app.settings.scroll, 0.0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn switching_font_size_to_xs_with_yaml_frontmatter_does_not_panic() {
    let dir = search_folder("xs-frontmatter-no-panic");
    let note = dir.join("note.md");
    std::fs::write(
        &note,
        "---\ntitle: Demo\nmeta:\n  author: Test\ntags: [a, b]\n---\n\n# Heading\n\nBody.\n",
    )
    .unwrap();

    let mut app = app_with(&dir, false);
    app.open_file(&note, false);
    paint(&mut app);

    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    paint(&mut app);

    app.settings_open_menu(Setting::MarkdownFontSize);
    app.run_menu_command(MenuCommand::MarkdownFontSize(Some(0)));
    assert_eq!(app.config.markdown_font_size, Some(12.0));
    paint(&mut app);

    app.close_settings();
    paint(&mut app);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn first_line_indent_setting_opens_menu_and_updates_config() {
    let dir = search_folder("first-line-indent-setting");
    let note = dir.join("note.md");
    std::fs::write(&note, "# Title\n\nBody paragraph.\n").unwrap();

    let mut app = app_with(&dir, false);
    app.open_file(&note, false);
    paint(&mut app);

    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    paint(&mut app);

    app.settings_open_menu(Setting::FirstLineIndent);
    assert_eq!(
        app.overlays.context_menu.as_ref().unwrap().target,
        MenuTarget::FirstLineIndent
    );
    app.run_menu_command(MenuCommand::FirstLineIndent(2));
    assert_eq!(app.config.markdown_first_line_indent, Some(2));
    assert_eq!(app.markdown_first_line_indent(), 2);
    paint(&mut app);

    let _ = std::fs::remove_dir_all(&dir);
}
