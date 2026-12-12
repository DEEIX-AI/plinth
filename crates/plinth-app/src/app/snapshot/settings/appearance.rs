//! 外观设置的测试：字体、主题、配色和背景图。

use super::*;

#[test]
fn font_size_keys_change_the_editor_font_size_and_reset() {
    let dir = search_folder("zoom");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("src/main.rs"));
    let ui = app.fonts.ui;

    app.step_font_size(Some(true));
    assert_eq!(app.config.editor_size, Some(CODE_FONT + 1.0));
    assert_eq!(app.fonts.code, CODE_FONT + 1.0);
    // 界面字号保持不变。
    assert_eq!(app.fonts.ui, ui);

    app.step_font_size(Some(false));
    app.step_font_size(Some(false));
    assert_eq!(app.fonts.code, CODE_FONT - 1.0);

    // ⌘0 还原：配置中不再记录字号。
    app.step_font_size(None);
    assert_eq!(app.config.editor_size, None);
    assert_eq!(app.fonts.code, CODE_FONT);

    // 已达上限时再放大：字号不变，并在状态栏提示。
    app.config.editor_size = Some(*Config::EDITOR_SIZE_RANGE.end());
    app.step_font_size(Some(true));
    assert_eq!(
        app.config.editor_size,
        Some(*Config::EDITOR_SIZE_RANGE.end())
    );
    assert!(
        app.status
            .message
            .as_deref()
            .is_some_and(|m| m.contains("无法继续调整"))
    );
    // 测试中没有配置文件路径，不会写入用户的配置。
    assert!(app.store.config_path.is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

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
fn a_font_can_be_chosen_from_the_menu() {
    use crate::app::input::context_menu::{MenuCommand, MenuTarget};
    use crate::layout::{SettingsPart, font_menu_button};

    let dir = search_folder("settings-font-menu");
    let mut app = app_with(&dir, false);
    app.open_settings();
    app.settings_show_page(Setting::EditorFont.page().unwrap());
    app.settings_scroll_setting_into_view(Setting::EditorFont);
    paint(&mut app);

    // 点输入框右端的按钮弹出字体菜单；点其余位置仍是输入框。
    let row = *app.settings_layout().row(Setting::EditorFont).unwrap();
    let button = font_menu_button(row.control);
    let (x, y) = (button.x + button.w / 2.0, button.y + button.h / 2.0);
    assert_eq!(
        app.settings_part_at(x, y),
        Some(SettingsPart::FontMenu(Setting::EditorFont))
    );
    assert_eq!(
        app.settings_part_at(button.x - 4.0, y),
        Some(SettingsPart::Field(Setting::EditorFont))
    );
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(&MenuTarget::Font(Setting::EditorFont))
    );
    assert!(app.settings.editing.is_none());
    assert!(app.menu_checked(MenuCommand::FontDefault));
    app.overlays.context_menu = None;
    paint(&mut app);

    // 编辑器字体直接列出已安装的常用编程字体和当前的字体，其余字体在子菜单里。
    use crate::app::input::context_menu::{COMMON_FONTS, MenuEntry, font_menu};
    let fonts = plinth_render::installed_fonts();
    let listed = |setting, current| {
        (font_menu(setting, current).iter())
            .filter(|entry| matches!(entry, MenuEntry::Item(MenuCommand::Font(_), _)))
            .count()
    };
    let count = |list: &[&str]| {
        (fonts.iter())
            .filter(|family| list.contains(&family.name.as_str()))
            .count()
    };
    let common = count(COMMON_FONTS);
    assert_eq!(listed(Setting::EditorFont, None), common);
    if let Some(family) = fonts
        .iter()
        .find(|f| !COMMON_FONTS.contains(&f.name.as_str()))
    {
        let current = format!("{}, Menlo", family.name);
        assert_eq!(listed(Setting::EditorFont, Some(&current)), common + 1);
    }

    #[cfg(target_os = "macos")]
    {
        // 选中后立刻生效并写入配置，再选「系统默认」清除。
        let menlo = fonts.iter().position(|f| f.name == "Menlo").unwrap();
        app.settings_open_menu(Setting::EditorFont);
        app.run_menu_command(MenuCommand::Font(menlo));
        assert_eq!(app.config.editor_font.as_deref(), Some("Menlo"));
        assert_eq!(app.settings.error, None);

        app.settings_open_menu(Setting::EditorFont);
        assert!(app.menu_checked(MenuCommand::Font(menlo)));

        // 「后备字体」中点击一项加到列表末尾并打勾；换第一个字体时保留后备字体；再点一次移去。
        let index = |name: &str| fonts.iter().position(|f| f.name == name).unwrap();
        let (monaco, hiragino) = (index("Monaco"), index("Hiragino Sans GB"));
        app.run_menu_command(MenuCommand::FallbackFont(hiragino));
        assert_eq!(
            app.config.editor_font.as_deref(),
            Some("Menlo, Hiragino Sans GB")
        );
        app.settings_open_menu(Setting::EditorFont);
        assert!(app.menu_checked(MenuCommand::FallbackFont(hiragino)));
        assert!(!app.menu_checked(MenuCommand::FallbackFont(menlo)));
        app.run_menu_command(MenuCommand::Font(monaco));
        assert_eq!(
            app.config.editor_font.as_deref(),
            Some("Monaco, Hiragino Sans GB")
        );
        // 再选一次同一个字体：后备字体不变。
        app.settings_open_menu(Setting::EditorFont);
        app.run_menu_command(MenuCommand::Font(monaco));
        assert_eq!(
            app.config.editor_font.as_deref(),
            Some("Monaco, Hiragino Sans GB")
        );
        app.settings_open_menu(Setting::EditorFont);
        app.run_menu_command(MenuCommand::FallbackFont(hiragino));
        assert_eq!(app.config.editor_font.as_deref(), Some("Monaco"));

        app.settings_open_menu(Setting::EditorFont);
        app.run_menu_command(MenuCommand::FontDefault);
        assert_eq!(app.config.editor_font, None);
        // 系统默认字体时「后备字体」仍是最后一项，但要先选择字体，各项不可用。
        use crate::app::input::context_menu::{MenuEntry, fallback_font_menu, font_menu};
        assert!(matches!(
            font_menu(Setting::EditorFont, None).last(),
            Some(MenuEntry::Submenu(title, _)) if title == "后备字体"
        ));
        let entries = fallback_font_menu(None);
        assert!(!entries.is_empty());
        assert!(
            entries
                .iter()
                .all(|e| matches!(e, MenuEntry::Item(_, false)))
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn appearance_page_has_theme_fonts_and_typography_sections() {
    use crate::app::input::context_menu::MenuCommand;

    let dir = sample_folder("settings-appearance-redesign");
    let md_path = dir.join("doc.md");
    std::fs::write(
        &md_path,
        "# 标题\n\n这是一段正文，用来验证外观设置修改后的排版效果。\n\n第二段正文，以及 `code`。\n",
    )
    .unwrap();
    let mut app = app_with(&md_path, false);
    paint(&mut app);

    // 「格式化」设置页已移除。
    assert!(
        SettingsPage::ALL
            .iter()
            .all(|page| page.title() != "格式化")
    );

    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    paint(&mut app);

    let layout = app.settings_layout();
    assert_eq!(layout.page, SettingsPage::Appearance);

    // 四个区块：主题、字体、排版、窗口与界面；「正文字号」直接列出且默认为自动（跟随主题）。
    let rows: Vec<Setting> = layout.rows.iter().map(|r| r.setting).collect();
    let mut expected = vec![
        Setting::Theme,
        Setting::LightTheme,
        Setting::DarkTheme,
        Setting::AccentColor,
        Setting::InstallTheme,
        Setting::ThemesDirectory,
        Setting::UiFont,
        Setting::BodyFont,
        Setting::HeadingFont,
        Setting::CodeFont,
        Setting::MarkdownFontSize,
        Setting::LineHeight,
        Setting::ParagraphSpacing,
        Setting::LetterSpacing,
        Setting::ContentWidth,
        Setting::LayoutPreset,
        Setting::TabBarMode,
        Setting::HideMarkdownExt,
        Setting::TreeMenuStyle,
        Setting::UiZoom,
        Setting::StatusBar,
        Setting::WordCountUnit,
        Setting::UiAnimations,
    ];
    if !cfg!(any(target_os = "macos", target_arch = "wasm32")) {
        expected.push(Setting::AppMenuButton);
    }
    assert_eq!(rows, expected);
    let headings: Vec<&str> = layout
        .headings
        .iter()
        .map(|(_, title)| title.as_str())
        .collect();
    assert_eq!(headings, ["主题", "字体", "排版", "窗口与界面"]);
    assert!(layout.typography_preview.is_some());
    assert_eq!(
        Setting::AppMenuButton.page(),
        Some(SettingsPage::Appearance)
    );
    assert!(
        SettingsPage::Appearance
            .sections_for_platform(false)
            .iter()
            .any(|s| s.items.contains(&Setting::AppMenuButton))
    );
    assert!(
        !SettingsPage::Appearance
            .sections_for_platform(true)
            .iter()
            .any(|s| s.items.contains(&Setting::AppMenuButton))
    );
    assert!(app.switch_on(Setting::AppMenuButton));
    let baseline_sidebar_x = app.layout.sidebar_button.x;
    app.window.app_menu = true;
    app.relayout();
    assert!(app.layout.app_menu_button.w > 0.0);
    assert_eq!(
        app.layout.sidebar_button.x,
        app.layout.app_menu_button.right() + crate::theme::BUTTON_GAP
    );
    app.settings_toggle(Setting::AppMenuButton);
    assert!(!app.switch_on(Setting::AppMenuButton));
    assert_eq!(app.config.ui_menu_button, Some(false));
    assert_eq!(app.layout.app_menu_button, Rect::default());
    assert_eq!(app.layout.sidebar_button.x, baseline_sidebar_x);
    app.settings_toggle(Setting::AppMenuButton);
    assert!(app.switch_on(Setting::AppMenuButton));
    assert_eq!(app.config.ui_menu_button, Some(true));
    assert!(app.layout.app_menu_button.w > 0.0);
    app.config.ui_menu_button = None;
    app.window.app_menu = false;
    app.relayout();
    assert!(layout.row(Setting::StatusBar).is_some());
    app.panels.sidebar.legacy_chrome = false;
    assert!(!app.switch_on(Setting::StatusBar));
    app.settings_toggle(Setting::StatusBar);
    assert!(app.switch_on(Setting::StatusBar));
    assert_eq!(app.config.status_bar, Some(true));
    app.settings_toggle(Setting::StatusBar);
    assert!(!app.switch_on(Setting::StatusBar));
    assert_eq!(app.config.status_bar, Some(false));
    app.config.status_bar = None;
    app.panels.sidebar.legacy_chrome = true;
    assert!(layout.row(Setting::MarkdownFontSize).is_some());
    assert_eq!(
        Setting::ContentWidth.description(),
        Some("只影响编辑窗口，不影响导出的文件。")
    );

    assert_eq!(app.theme_dropdown_label(false), "Plinth Day");
    assert_eq!(app.theme_dropdown_label(true), "Plinth Night");

    // 字体选择改为二级页面：正文字体和代码字体均可下钻到字体二级页，并在字库中选择、筛选与重置。
    let installed = plinth_render::installed_fonts();
    app.settings_open_menu(Setting::BodyFont);
    assert_eq!(app.font_subpage_setting(), Some(Setting::BodyFont));
    assert_eq!(
        app.settings.font_subpage.as_ref().map(|sub| sub.filter),
        Some(crate::app::settings::FontFilter::All)
    );

    let rev_before = app.font_rev;
    if let Some((idx, fam)) = installed.iter().enumerate().next() {
        app.font_subpage_toggle_family(idx);
        assert_eq!(
            app.config.markdown_body_font.as_deref(),
            Some(fam.name.as_str())
        );
        assert!(app.font_rev > rev_before);
        // 界面字号和界面字体保持系统默认。
        assert_eq!(app.fonts.ui, crate::theme::UI_FONT);
    }
    app.font_subpage_reset();
    assert_eq!(app.config.markdown_body_font, None);
    assert!(app.close_font_subpage());

    app.settings_open_menu(Setting::CodeFont);
    assert_eq!(app.font_subpage_setting(), Some(Setting::CodeFont));
    assert_eq!(
        app.settings.font_subpage.as_ref().map(|sub| sub.filter),
        Some(crate::app::settings::FontFilter::Monospace)
    );
    let mono_count = installed.iter().filter(|f| f.monospace).count();
    assert_eq!(app.filtered_catalog_indices().len(), mono_count);
    if let Some((idx, fam)) = installed.iter().enumerate().find(|(_, f)| f.monospace) {
        let rev_before = app.font_rev;
        app.font_subpage_toggle_family(idx);
        assert_eq!(app.config.editor_font.as_deref(), Some(fam.name.as_str()));
        assert!(app.font_rev > rev_before);
    }
    app.font_subpage_reset();
    assert_eq!(app.config.editor_font, None);
    assert!(app.close_font_subpage());

    // 「字体大小」默认跟随主题，可通过下拉预设或「自定义…」输入修改并钳制。
    assert_eq!(
        app.settings_popup_label(Setting::MarkdownFontSize),
        "自动（跟随主题）"
    );
    app.settings_open_menu(Setting::MarkdownFontSize);
    assert!(app.menu_checked(MenuCommand::MarkdownFontSize(None)));
    app.run_menu_command(MenuCommand::MarkdownFontSize(Some(3))); // 大 (18 px)
    assert_eq!(app.config.markdown_font_size, Some(18.0));
    assert_eq!(app.markdown_base_size(), 18.0);
    assert_eq!(
        app.settings_popup_label(Setting::MarkdownFontSize),
        "大 (18 px)"
    );

    // 选择「自定义…」进入输入并回车提交，超出范围时自动钳制。
    app.settings_open_menu(Setting::MarkdownFontSize);
    app.run_menu_command(MenuCommand::MarkdownFontSizeCustom);
    assert_eq!(app.focus, Focus::Setting);
    app.edit_field(|f| {
        f.select_all();
        f.insert("21 px")
    });
    app.settings_commit_field();
    assert_eq!(app.config.markdown_font_size, Some(21.0));
    assert_eq!(app.markdown_base_size(), 21.0);
    assert_eq!(app.settings_popup_label(Setting::MarkdownFontSize), "21 px");
    app.settings_open_menu(Setting::MarkdownFontSize);
    assert!(app.menu_checked(MenuCommand::MarkdownFontSizeCustom));
    app.overlays.context_menu = None;

    // 超过上限 36 时钳制到 36。
    app.settings_start_editing(Setting::MarkdownFontSize);
    app.edit_field(|f| {
        f.select_all();
        f.insert("99")
    });
    app.settings_commit_field();
    assert_eq!(app.config.markdown_font_size, Some(36.0));
    assert_eq!(app.markdown_base_size(), 36.0);

    // 排版下拉菜单（Tailwind v3 档位）与自定义数值输入实时驱动 Markdown 排版键。
    app.settings_open_menu(Setting::LineHeight);
    assert!(app.menu_checked(MenuCommand::LineHeight(None)));
    app.run_menu_command(MenuCommand::LineHeight(Some(4))); // 宽松 (1.625)
    assert_eq!(app.config.markdown_line_height, Some(1.625));
    assert_eq!(app.markdown_line_height(), 1.625);
    assert_eq!(
        app.settings_popup_label(Setting::LineHeight),
        "宽松 (1.625)"
    );
    app.settings_open_menu(Setting::LineHeight);
    app.run_menu_command(MenuCommand::LineHeightCustom);
    app.edit_field(|f| {
        f.select_all();
        f.insert("1.7")
    });
    app.settings_commit_field();
    assert_eq!(app.config.markdown_line_height, Some(1.7));
    assert_eq!(app.markdown_line_height(), 1.7);
    assert_eq!(app.settings_popup_label(Setting::LineHeight), "1.7");

    app.settings_open_menu(Setting::ContentWidth);
    assert!(app.menu_checked(MenuCommand::ContentWidth(None)));
    app.run_menu_command(MenuCommand::ContentWidth(Some(1))); // 中 (768 px)
    assert_eq!(app.config.markdown_content_width, Some(768));
    assert_eq!(app.markdown_content_width(), 768.0);
    assert_eq!(
        app.settings_popup_label(Setting::ContentWidth),
        "中 (768 px)"
    );
    app.settings_open_menu(Setting::ContentWidth);
    app.run_menu_command(MenuCommand::ContentWidthFull); // 全宽 (100%)
    assert_eq!(app.config.markdown_content_width, None);
    assert_eq!(
        app.config.markdown_text_width,
        Some(plinth_config::TextWidth::Full)
    );
    assert_eq!(app.markdown_content_width(), f32::MAX);
    assert_eq!(
        app.settings_popup_label(Setting::ContentWidth),
        "全宽 (100%)"
    );
    app.settings_open_menu(Setting::ContentWidth);
    assert!(app.menu_checked(MenuCommand::ContentWidthFull));
    app.run_menu_command(MenuCommand::ContentWidthCustom);
    app.edit_field(|f| {
        f.select_all();
        f.insert("800")
    });
    app.settings_commit_field();
    assert_eq!(app.config.markdown_content_width, Some(800));
    assert_eq!(app.markdown_content_width(), 800.0);

    app.settings_open_menu(Setting::ParagraphSpacing);
    assert!(app.menu_checked(MenuCommand::ParagraphSpacing(None)));
    app.run_menu_command(MenuCommand::ParagraphSpacing(Some(4))); // 宽松 (1.25 em)
    assert_eq!(app.config.markdown_paragraph_spacing, Some(1.25));
    assert_eq!(app.markdown_paragraph_gap(), 1.25);
    assert_eq!(
        app.settings_popup_label(Setting::ParagraphSpacing),
        "宽松 (1.25 em)"
    );

    app.settings_open_menu(Setting::LetterSpacing);
    assert!(app.menu_checked(MenuCommand::LetterSpacing(None)));
    assert_eq!(
        app.settings_popup_label(Setting::LetterSpacing),
        "自动（跟随主题）"
    );
    app.run_menu_command(MenuCommand::LetterSpacing(Some(2))); // 标准 (0 em)
    assert_eq!(app.config.markdown_letter_spacing, Some(0.0));
    assert_eq!(
        app.settings_popup_label(Setting::LetterSpacing),
        "标准 (0 em)"
    );
    app.settings_open_menu(Setting::LetterSpacing);
    assert!(!app.menu_checked(MenuCommand::LetterSpacing(None)));
    assert!(app.menu_checked(MenuCommand::LetterSpacing(Some(2))));
    app.run_menu_command(MenuCommand::LetterSpacingCustom);
    app.edit_field(|f| {
        f.select_all();
        f.insert("0.04 em")
    });
    app.settings_commit_field();
    assert_eq!(app.config.markdown_letter_spacing, Some(0.04));

    app.close_settings();
    app.set_preview_mode(plinth_editor::PreviewMode::Preview);
    for _ in 0..4 {
        app.wait_for_markdown();
        paint(&mut app);
    }
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    assert_eq!(laid.key.base, 36.0);
    assert_eq!(laid.key.line_height, 1.7);
    assert_eq!(laid.key.paragraph_gap, 1.25);
    assert_eq!(laid.key.letter_spacing, 0.04);
    assert_eq!(laid.key.fonts, app.font_rev);

    // 全部切回「自动（跟随主题）」（包括空输入提交）恢复默认值。
    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    app.settings_open_menu(Setting::LineHeight);
    app.run_menu_command(MenuCommand::LineHeight(None));
    app.settings_open_menu(Setting::ContentWidth);
    app.run_menu_command(MenuCommand::ContentWidth(None));
    app.settings_open_menu(Setting::ParagraphSpacing);
    app.run_menu_command(MenuCommand::ParagraphSpacing(None));
    app.settings_open_menu(Setting::LetterSpacing);
    app.run_menu_command(MenuCommand::LetterSpacing(None));
    app.settings_start_editing(Setting::MarkdownFontSize);
    app.edit_field(|f| {
        f.set_text("");
        true
    });
    app.settings_commit_field();
    assert_eq!(app.config.markdown_letter_spacing, None);
    assert_eq!(app.config.markdown_line_height, None);
    assert_eq!(app.config.markdown_content_width, None);
    assert_eq!(app.config.markdown_paragraph_spacing, None);
    assert_eq!(app.config.markdown_font_size, None);
    assert_eq!(app.markdown_line_height(), plinth_typeset::BODY_LINE);
    assert_eq!(app.markdown_paragraph_gap(), plinth_typeset::PARAGRAPH_GAP);

    // 自定义主题中的字间距在默认「自动（跟随主题）」时生效，且可被显式 0 em 覆盖。
    let themes_root = dir.join("themes");
    let custom_dir = themes_root.join("custom.letter");
    std::fs::create_dir_all(&custom_dir).unwrap();
    let theme_toml = include_str!("../../../../../../examples/themes/plinth.ash/theme.toml")
        .replace("plinth.ash", "custom.letter")
        .replace("Plinth Ash", "Custom Letter")
        .replace("[typography]\n", "[typography]\nletter_spacing = 0.06\n");
    std::fs::write(custom_dir.join("theme.toml"), theme_toml).unwrap();
    assert!(app.themes.scan(&themes_root).is_empty());
    app.config.light_theme = Some("custom.letter".into());
    app.apply_theme(ThemeChoice::Light);
    assert!((app.markdown_letter_spacing() - 0.06).abs() < 0.0005);
    assert_eq!(
        app.settings_popup_label(Setting::LetterSpacing),
        "自动（跟随主题）"
    );
    app.set_markdown_letter_spacing(Some(0.0));
    assert_eq!(app.markdown_letter_spacing(), 0.0);
    assert_eq!(
        app.settings_popup_label(Setting::LetterSpacing),
        "标准 (0 em)"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn user_typography_overrides_the_active_theme() {
    let root = search_folder("theme-typography");
    let path = root.join("plinth.han");
    std::fs::create_dir_all(&path).unwrap();
    std::fs::write(
        path.join("theme.toml"),
        include_str!("../../../../../../examples/themes/plinth.han/theme.toml"),
    )
    .unwrap();
    let mut app = app_with(&root, false);
    assert!(app.themes.scan(&root).is_empty());
    app.config.light_theme = Some("plinth.han".to_owned());
    let previous_rev = app.theme_rev;
    app.select_theme(false);
    assert_ne!(app.theme_rev, previous_rev);
    assert_eq!(app.markdown_line_height(), 1.75);
    assert_eq!(app.markdown_paragraph_gap(), 1.15);
    assert_eq!(app.markdown_content_width(), 700.0);
    assert_eq!(app.markdown_base_size(), 16.0);

    app.config.markdown_line_height = Some(1.3);
    app.config.markdown_paragraph_spacing = Some(0.5);
    app.config.markdown_content_width = Some(640);
    app.config.markdown_font_size = Some(20.0);
    app.config.markdown_body_font = Some("User Body".to_owned());
    assert_eq!(app.markdown_line_height(), 1.3);
    assert_eq!(app.markdown_paragraph_gap(), 0.5);
    assert_eq!(app.markdown_content_width(), 640.0);
    assert_eq!(app.markdown_base_size(), 20.0);
    app.config.markdown_custom_font_size = Some(false);
    assert_eq!(app.markdown_base_size(), 16.0);
    app.config.markdown_custom_font_size = Some(true);
    assert_eq!(
        app.font_specs()[2],
        [plinth_render::FontSpec::Name("User Body".to_owned())]
    );

    app.select_theme(true);
    assert_eq!(app.markdown_line_height(), 1.3);
    assert_eq!(app.markdown_base_size(), 20.0);
    assert_eq!(app.config.light_theme.as_deref(), Some("plinth.han"));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn theme_dropdowns_select_light_and_dark_themes_independently() {
    let dir = search_folder("theme-dropdown-slots");
    let mut app = app_with(&dir, false);
    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    assert_eq!(app.theme_choice, ThemeChoice::Auto);
    assert!(!app.palette.dark);
    paint(&mut app);

    // 浅色主题下拉列出 3 套内置浅色主题，选中第 2 套后仅更新浅色槽位。
    click_part(&mut app, SettingsPart::Action(Setting::LightTheme));
    let light_menu = app.overlays.context_menu.as_ref().unwrap();
    assert_eq!(light_menu.target, MenuTarget::LightTheme);
    assert_eq!(light_menu.entries.len(), 3);
    app.run_menu_command(MenuCommand::ThemeBuiltin(1));
    assert_eq!(app.theme_choice, ThemeChoice::Auto);
    assert_eq!(app.config.light_theme.as_deref(), Some("plinth.paper"));
    assert_eq!(app.active_theme.meta.id, "plinth.paper");
    assert!(!app.palette.dark);

    // 在「跟随系统」模式下通过深色下拉预选深色主题，不改变当前浅色显示。
    click_part(&mut app, SettingsPart::Action(Setting::DarkTheme));
    let dark_menu = app.overlays.context_menu.as_ref().unwrap();
    assert_eq!(dark_menu.target, MenuTarget::DarkTheme);
    assert_eq!(dark_menu.entries.len(), 3);
    app.run_menu_command(MenuCommand::ThemeBuiltin(2));
    assert_eq!(app.theme_choice, ThemeChoice::Auto);
    assert_eq!(app.config.dark_theme.as_deref(), Some("plinth.ink"));
    assert_eq!(app.config.light_theme.as_deref(), Some("plinth.paper"));
    assert!(!app.palette.dark);

    // 切到固定深色后立即生效，且此时浅色主题下拉处于禁用状态。
    click_part(&mut app, SettingsPart::Segment(Setting::Theme, 2));
    assert!(app.palette.dark);
    assert_eq!(app.active_theme.meta.id, "plinth.ink");
    assert_eq!(
        app.settings_part_at(
            app.settings_layout()
                .row(Setting::LightTheme)
                .unwrap()
                .control
                .x
                + 8.0,
            app.settings_layout()
                .row(Setting::LightTheme)
                .unwrap()
                .control
                .y
                + 8.0,
        ),
        None
    );
    app.settings_open_menu(Setting::LightTheme);
    assert!(app.overlays.context_menu.is_none());
    paint(&mut app);

    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn custom_adaptive_and_light_themes_appear_in_matching_dropdowns() {
    let root = search_folder("theme-custom-dropdowns");
    for (id, toml) in [
        (
            "plinth.ash",
            include_str!("../../../../../../examples/themes/plinth.ash/theme.toml"),
        ),
        (
            "plinth.han",
            include_str!("../../../../../../examples/themes/plinth.han/theme.toml"),
        ),
    ] {
        let dir = root.join(id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("theme.toml"), toml).unwrap();
    }

    let mut app = app_with(&root, false);
    assert!(app.themes.scan(&root).is_empty());
    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    paint(&mut app);

    // 浅色主题菜单包含 3 个内置主题 + 分隔线 + Ash、Han。
    click_part(&mut app, SettingsPart::Action(Setting::LightTheme));
    let light_menu = app.overlays.context_menu.as_ref().unwrap().entries.clone();
    assert_eq!(light_menu.len(), 6);
    assert!(matches!(
        light_menu[3],
        crate::app::input::context_menu::MenuEntry::Separator
    ));
    let ash_cmd = light_menu
        .iter()
        .find_map(|entry| match entry {
            crate::app::input::context_menu::MenuEntry::Item(
                cmd @ MenuCommand::ThemeCustom(_),
                true,
            ) if app.menu_label(*cmd).title == "Ash" => Some(*cmd),
            _ => None,
        })
        .unwrap();
    app.run_menu_command(ash_cmd);
    assert_eq!(app.active_theme.meta.id, "plinth.ash");
    assert_eq!(app.config.light_theme.as_deref(), Some("plinth.ash"));

    // 深色槽位菜单只包含支持深色的自定义主题（Ash），不包含仅浅色的 Han。
    click_part(&mut app, SettingsPart::Action(Setting::DarkTheme));
    let dark_menu = app.overlays.context_menu.as_ref().unwrap().entries.clone();
    assert_eq!(dark_menu.len(), 5);
    let dark_ash = dark_menu
        .iter()
        .find_map(|entry| match entry {
            crate::app::input::context_menu::MenuEntry::Item(
                cmd @ MenuCommand::ThemeCustom(_),
                true,
            ) if app.menu_label(*cmd).title == "Ash" => Some(*cmd),
            _ => None,
        })
        .unwrap();
    app.run_menu_command(dark_ash);
    app.select_theme(true);
    assert_eq!(app.active_theme.meta.id, "plinth.ash");
    assert!(app.palette.dark);

    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn random_theme_button_cycles_freely_and_resets_or_clears_on_close() {
    let dir = search_folder("theme-mixer");
    let mut app = app_with(&dir, false);
    app.apply_theme(plinth_config::ThemeChoice::Light);
    let baseline_id = app.active_theme.meta.id.clone();

    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    paint(&mut app);

    // 连续三次点击「随机主题」，无需先点还原即可持续切到不同新配方。
    let rev_before = app.theme_rev;
    click_part(&mut app, SettingsPart::ThemeMixShuffle);
    paint(&mut app);
    assert!(app.theme_rev > rev_before);
    assert!(app.theme_preview.is_some());
    assert!(app.theme_dropdown_label(false).contains("预览"));
    let first = app.settings.theme_mixer.recipe.clone().unwrap();
    assert!(!first.dark);

    click_part(&mut app, SettingsPart::ThemeMixShuffle);
    paint(&mut app);
    let second = app.settings.theme_mixer.recipe.clone().unwrap();
    assert_ne!(second, first);

    click_part(&mut app, SettingsPart::ThemeMixShuffle);
    paint(&mut app);
    let third = app.settings.theme_mixer.recipe.clone().unwrap();
    assert_ne!(third, second);

    // 还原按钮清除草稿并恢复原主题。
    click_part(&mut app, SettingsPart::ThemeMixReset);
    assert!(app.theme_preview.is_none());
    assert!(app.settings.theme_mixer.recipe.is_none());
    assert_eq!(app.active_theme.meta.id, baseline_id);

    // 再次随机后直接关闭设置页，草稿预览同样被清理。
    click_part(&mut app, SettingsPart::ThemeMixShuffle);
    assert!(app.theme_preview.is_some());
    app.close_settings();
    assert!(app.theme_preview.is_none());
    assert_eq!(app.active_theme.meta.id, baseline_id);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn standalone_settings_window_ignores_ui_zoom() {
    let mut app = blank_app(false);
    app.config.ui_zoom = Some(150);
    assert_eq!(app.zoom(), 1.5);

    app.settings.standalone = true;
    assert_eq!(app.zoom(), 1.0);
}

#[test]
fn typography_menu_labels_split_tier_and_detail_for_alignment() {
    let app = blank_app(false);

    let narrow = app.menu_label(MenuCommand::ContentWidth(Some(0)));
    assert_eq!(narrow.title, "窄");
    assert_eq!(narrow.detail.as_deref(), Some("640 px"));

    let wide = app.menu_label(MenuCommand::ContentWidth(Some(3)));
    assert_eq!(wide.title, "超宽");
    assert_eq!(wide.detail.as_deref(), Some("1280 px"));

    let full = app.menu_label(MenuCommand::ContentWidthFull);
    assert_eq!(full.title, "全宽");
    assert_eq!(full.detail.as_deref(), Some("100%"));

    let xs = app.menu_label(MenuCommand::MarkdownFontSize(Some(0)));
    assert_eq!(xs.title, "极小");
    assert_eq!(xs.detail.as_deref(), Some("12 px"));

    let leading = app.menu_label(MenuCommand::LineHeight(Some(3)));
    assert_eq!(leading.title, "标准");
    assert_eq!(leading.detail.as_deref(), Some("1.5"));

    let tracking = app.menu_label(MenuCommand::LetterSpacing(Some(0)));
    assert_eq!(tracking.title, "极紧");
    assert_eq!(tracking.detail.as_deref(), Some("-0.05 em"));

    let spacing = app.menu_label(MenuCommand::ParagraphSpacing(Some(2)));
    assert_eq!(spacing.title, "偏紧");
    assert_eq!(spacing.detail.as_deref(), Some("0.75 em"));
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
fn accent_color_preset_custom_and_reset_update_live_palette() {
    use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuTarget};

    let dir = search_folder("settings-accent-color");
    let mut app = app_with(&dir, false);
    app.apply_theme(ThemeChoice::Light);
    let baseline_accent = app.palette.accent;

    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    paint(&mut app);

    assert_eq!(
        app.settings_popup_label(Setting::AccentColor),
        "自动（跟随主题）"
    );
    app.settings_open_menu(Setting::AccentColor);
    let menu = app.overlays.context_menu.as_ref().unwrap();
    assert_eq!(menu.target, MenuTarget::AccentColor);
    assert!(matches!(
        menu.entries.first(),
        Some(MenuEntry::Item(MenuCommand::AccentColorDefault, true))
    ));
    assert!(app.menu_checked(MenuCommand::AccentColorDefault));

    // 选择预置「松绿」(#285E50)：即时覆盖当前强调色并刷新调色板。
    app.run_menu_command(MenuCommand::AccentColorPreset(2));
    assert_eq!(app.config.ui_accent_color.as_deref(), Some("#285E50"));
    assert_eq!(
        Some(app.palette.accent),
        plinth_theme::parse_hex_rgb("#285E50")
    );
    assert_eq!(app.settings_popup_label(Setting::AccentColor), "松绿");
    app.settings_open_menu(Setting::AccentColor);
    assert!(app.menu_checked(MenuCommand::AccentColorPreset(2)));

    // 「自定义…」输入非法值时停留输入框并报错，合法 #RRGGBB 提交后归一化保存。
    app.run_menu_command(MenuCommand::AccentColorCustom);
    assert_eq!(app.focus, Focus::Setting);
    app.edit_field(|f| {
        f.select_all();
        f.insert("not-a-color")
    });
    app.settings_commit_field();
    assert!(app.settings.editing.is_some());
    assert_eq!(
        app.settings.error,
        Some((
            Setting::AccentColor,
            "请输入 #RRGGBB 十六进制颜色".to_owned()
        ))
    );

    app.edit_field(|f| {
        f.select_all();
        f.insert("#c2410c")
    });
    app.settings_commit_field();
    assert!(app.settings.editing.is_none());
    assert_eq!(app.settings.error, None);
    assert_eq!(app.config.ui_accent_color.as_deref(), Some("#C2410C"));
    assert_eq!(
        Some(app.palette.accent),
        plinth_theme::parse_hex_rgb("#C2410C")
    );
    assert_eq!(app.settings_popup_label(Setting::AccentColor), "#C2410C");
    app.settings_open_menu(Setting::AccentColor);
    assert!(app.menu_checked(MenuCommand::AccentColorCustom));

    // 切回「自动（跟随主题）」恢复主题自身强调色。
    app.run_menu_command(MenuCommand::AccentColorDefault);
    assert_eq!(app.config.ui_accent_color, None);
    assert_eq!(app.palette.accent, baseline_accent);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ui_font_and_heading_font_populate_independent_font_slots() {
    let dir = search_folder("settings-four-fonts");
    let mut app = app_with(&dir, false);
    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    paint(&mut app);

    let installed = plinth_render::installed_fonts();
    app.settings_open_menu(Setting::UiFont);
    assert_eq!(app.font_subpage_setting(), Some(Setting::UiFont));

    if let Some((idx, fam)) = installed.iter().enumerate().next() {
        app.font_subpage_toggle_family(idx);
        assert_eq!(app.config.ui_font.as_deref(), Some(fam.name.as_str()));
        assert_eq!(
            app.font_specs()[1],
            [plinth_render::FontSpec::Name(fam.name.clone())]
        );
        app.font_subpage_reset();
        assert_eq!(app.config.ui_font, None);
    }
    assert!(app.close_font_subpage());

    app.settings_open_menu(Setting::HeadingFont);
    assert_eq!(app.font_subpage_setting(), Some(Setting::HeadingFont));

    if let Some((idx, fam)) = installed.iter().enumerate().next() {
        app.font_subpage_toggle_family(idx);
        assert_eq!(
            app.config.markdown_heading_font.as_deref(),
            Some(fam.name.as_str())
        );
        assert_eq!(
            app.font_specs()[4],
            [plinth_render::FontSpec::Name(fam.name.clone())]
        );
        app.font_subpage_reset();
        assert_eq!(app.config.markdown_heading_font, None);
    }
    assert!(app.close_font_subpage());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn word_count_unit_and_animations_and_typography_preview_work() {
    use crate::app::input::context_menu::{MenuCommand, MenuTarget};
    use plinth_config::WordCountUnit;

    let dir = search_folder("settings-word-count-preview");
    let note = dir.join("sample.md");
    std::fs::write(&note, "# 标题\n\nhello world 你好\n").unwrap();

    let mut app = app_with(&dir, false);
    app.open_file(&note, false);
    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    paint(&mut app);

    // 实时排版预览卡片紧贴在「排版」分组之后。
    let layout = app.settings_layout();
    let preview = layout.typography_preview.unwrap();
    assert_eq!(preview.h, crate::layout::SETTINGS_TYPOGRAPHY_PREVIEW_H);
    assert!((preview.y - (layout.groups[2].bottom() + 10.0)).abs() < 0.5);

    // 界面动效开关直接映射 ui.animations。
    let initial_anim = app.switch_on(Setting::UiAnimations);
    app.settings_toggle(Setting::UiAnimations);
    assert_eq!(app.config.ui_animations, Some(!initial_anim));
    assert_eq!(app.switch_on(Setting::UiAnimations), !initial_anim);

    // 字数统计单位下拉：默认「字词数」，切换为不含空格/含空格字符数并刷新文档统计。
    assert_eq!(app.word_count_unit(), WordCountUnit::Words);
    let words_stats = app.document_stats().unwrap().words;

    app.settings_open_menu(Setting::WordCountUnit);
    let unit_menu = app.overlays.context_menu.as_ref().unwrap();
    assert_eq!(unit_menu.target, MenuTarget::WordCountUnit);
    assert_eq!(unit_menu.entries.len(), 3);
    assert!(app.menu_checked(MenuCommand::WordCountUnit(0)));

    app.run_menu_command(MenuCommand::WordCountUnit(1)); // Characters
    assert_eq!(
        app.config.ui_word_count_unit,
        Some(WordCountUnit::Characters)
    );
    assert_eq!(
        app.settings_popup_label(Setting::WordCountUnit),
        "字符数（不含空格）"
    );
    let chars_no_spaces = app.document_stats().unwrap().words;

    app.settings_open_menu(Setting::WordCountUnit);
    app.run_menu_command(MenuCommand::WordCountUnit(2)); // CharactersWithSpaces
    assert_eq!(
        app.config.ui_word_count_unit,
        Some(WordCountUnit::CharactersWithSpaces)
    );
    assert_eq!(
        app.settings_popup_label(Setting::WordCountUnit),
        "总字符数（含空格）"
    );
    let chars_with_spaces = app.document_stats().unwrap().words;
    assert!(words_stats < chars_no_spaces);
    assert!(chars_no_spaces < chars_with_spaces);

    paint(&mut app);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn font_subpage_manages_ordered_fallback_chain_filters_and_renders_live_previews() {
    use crate::app::settings::FontFilter;

    let dir = search_folder("settings-font-subpage-chain");
    let mut app = app_with(&dir, false);
    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    app.settings.scroll = 48.0;
    app.settings.selected = Setting::BodyFont;
    paint(&mut app);

    // 1. 摘要展示规则 + 入口下钻 + 保存返回状态。
    assert_eq!(
        app.settings_popup_label(Setting::BodyFont),
        "自动（跟随主题）"
    );
    app.settings_step(true);
    assert_eq!(app.font_subpage_setting(), Some(Setting::BodyFont));
    assert_eq!(app.settings.scroll, 0.0);

    let layout = app.settings_layout();
    assert!(layout.subpage_back.is_some());
    let sub_empty = layout.font_subpage_layout.as_ref().unwrap();
    assert!(sub_empty.empty_hint.is_some());
    assert_eq!(sub_empty.chain_card.h, 0.0);
    paint(&mut app);

    // 2. 添加主字体与多个降级字体，验证摘要与有序移动、删除、统一搜索栏回车添加自定义。
    let installed = plinth_render::installed_fonts();
    let idx_a = installed.iter().position(|f| f.latin && !f.cjk).unwrap();
    let idx_b = installed.iter().position(|f| f.cjk).unwrap();
    let idx_c = installed
        .iter()
        .position(|f| f.monospace)
        .filter(|&i| i != idx_a && i != idx_b)
        .unwrap_or_else(|| (idx_b + 1) % installed.len());
    let name_a = installed[idx_a].name.clone();
    let name_b = installed[idx_b].name.clone();
    let name_c = installed[idx_c].name.clone();

    app.font_subpage_toggle_family(idx_a);
    assert_eq!(app.settings_popup_label(Setting::BodyFont), name_a);
    let sub_active = app.settings_layout();
    assert!(
        sub_active
            .font_subpage_layout
            .as_ref()
            .unwrap()
            .empty_hint
            .is_none()
    );
    assert!(
        sub_active
            .font_subpage_layout
            .as_ref()
            .unwrap()
            .chain_preview
            .h
            > 0.0
    );

    app.font_subpage_toggle_family(idx_b);
    assert_eq!(
        app.settings_popup_label(Setting::BodyFont),
        format!("{name_a} → {name_b}")
    );

    app.font_subpage_toggle_family(idx_c);
    assert_eq!(
        app.settings_popup_label(Setting::BodyFont),
        format!("{name_a} → {name_b} +1")
    );
    assert_eq!(
        app.font_chain_for(Setting::BodyFont),
        vec![name_a.clone(), name_b.clone(), name_c.clone()]
    );

    // 上移第二项，降级链顺序和实际 font_specs()[2] 应同步更新。
    app.font_subpage_move(1, -1);
    assert_eq!(
        app.font_chain_for(Setting::BodyFont),
        vec![name_b.clone(), name_a.clone(), name_c.clone()]
    );
    assert_eq!(
        app.font_specs()[2][0],
        plinth_render::FontSpec::Name(name_b.clone())
    );

    // 离线渲染二级页面：展开降级链预览卡与可见字库列表均正常光栅化。
    paint(&mut app);

    // 移除中间项并通过单一搜索框测试自定义字体校验错误与回车合法添加。
    app.font_subpage_remove(1);
    assert_eq!(
        app.font_chain_for(Setting::BodyFont),
        vec![name_b.clone(), name_c.clone()]
    );

    app.settings
        .font_subpage
        .as_mut()
        .unwrap()
        .search
        .set_text("plinth-missing-font-xyz");
    app.font_subpage_submit_custom();
    assert!(
        app.settings
            .font_subpage
            .as_ref()
            .unwrap()
            .custom_error
            .is_some()
    );

    app.settings
        .font_subpage
        .as_mut()
        .unwrap()
        .search
        .set_text(&name_a);
    app.font_subpage_submit_custom();
    assert_eq!(
        app.settings.font_subpage.as_ref().unwrap().custom_error,
        None
    );
    assert_eq!(
        app.settings.font_subpage.as_ref().unwrap().search.text(),
        ""
    );
    assert_eq!(app.font_chain_for(Setting::BodyFont).len(), 3);

    // 3. 三路筛选与搜索。
    app.font_subpage_set_filter(FontFilter::Cjk);
    assert!(
        app.filtered_catalog_indices()
            .iter()
            .all(|&i| installed[i].cjk)
    );
    app.font_subpage_set_filter(FontFilter::Monospace);
    assert!(
        app.filtered_catalog_indices()
            .iter()
            .all(|&i| installed[i].monospace)
    );
    app.font_subpage_set_filter(FontFilter::All);
    app.settings
        .font_subpage
        .as_mut()
        .unwrap()
        .search
        .set_text(&name_b);
    assert!(app.filtered_catalog_indices().contains(&idx_b));
    app.font_subpage_clear_search();

    // 4. 恢复默认 + Escape 返回「外观」并恢复滚动与选中项，设置浮层保持打开。
    app.font_subpage_reset();
    assert_eq!(app.config.markdown_body_font, None);

    let esc = crate::app::input::keyboard::KeyPress {
        state: winit::event::ElementState::Pressed,
        logical_key: winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape),
        physical_key: winit::keyboard::PhysicalKey::Code(winit::keyboard::KeyCode::Escape),
        location: winit::keyboard::KeyLocation::Standard,
        text: None,
        repeat: false,
    };
    app.on_key_press(&esc, "", None);
    assert_eq!(app.focus, Focus::Settings);
    assert_eq!(app.font_subpage_setting(), Some(Setting::BodyFont));

    app.on_key_press(&esc, "", None);
    assert!(app.settings.open);
    assert_eq!(app.font_subpage_setting(), None);
    assert_eq!(app.settings.selected, Setting::BodyFont);
    assert!((app.settings.scroll - 48.0).abs() < 0.5);

    // 5. SubpageBack 按钮同样可退回首页。
    app.settings_open_menu(Setting::UiFont);
    let back = app.settings_layout().subpage_back.unwrap();
    click(&mut app, (back.x + back.w / 2.0, back.y + back.h / 2.0));
    assert!(app.settings.open);
    assert_eq!(app.font_subpage_setting(), None);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn appearance_page_renders_scripted_timeline_demos_for_theme_layout_and_status() {
    use crate::layout::{DEMO_CYCLE_MS, SettingDemo};
    use crate::view::settings::demo::appearance::{
        sample_appearance_layout, sample_appearance_status, sample_appearance_theme,
    };
    use plinth_config::{LayoutPreset, TabBarMode, ThemeChoice, WordCountUnit};

    // 纯采样器验证：主题分屏、多标签展开与状态栏/动效状态反映准确。
    let auto_start = sample_appearance_theme(0, ThemeChoice::Auto);
    let auto_mid = sample_appearance_theme(1200, ThemeChoice::Auto);
    assert!(auto_start.split_ratio > 0.0 && auto_start.split_ratio < 1.0);
    assert!((auto_start.split_ratio - auto_mid.split_ratio).abs() > 0.05);
    assert_eq!(
        sample_appearance_theme(500, ThemeChoice::Light).split_ratio,
        1.0
    );
    assert_eq!(
        sample_appearance_theme(500, ThemeChoice::Dark).split_ratio,
        0.0
    );

    let multi_early =
        sample_appearance_layout(0, LayoutPreset::Workbench, TabBarMode::MultiOnly, true);
    let multi_late =
        sample_appearance_layout(1500, LayoutPreset::Workbench, TabBarMode::MultiOnly, true);
    let always_early =
        sample_appearance_layout(0, LayoutPreset::Minimal, TabBarMode::Always, false);
    assert_eq!(multi_early.rail_frac, 1.0);
    assert_eq!(multi_early.inspector_frac, 1.0);
    assert_eq!(multi_early.tab_strip_frac, 0.0);
    assert_eq!(multi_late.tab_strip_frac, 1.0);
    assert_eq!(always_early.tab_strip_frac, 1.0);
    assert_eq!(always_early.sidebar_frac, 0.0);

    let static_status = sample_appearance_status(0, false, WordCountUnit::Characters, false);
    assert_eq!(static_status.word_delta, 36);
    assert_eq!(static_status.popover_t, 1.0);
    assert!(!static_status.status_bar);

    let dir = search_folder("settings-appearance-demos");
    let mut app = app_with(&dir, false);
    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);

    let layout = app.settings_layout();
    assert_eq!(layout.demos.len(), 3);
    assert_eq!(layout.demos[0].kind, SettingDemo::AppearanceTheme);
    assert_eq!(layout.demos[1].kind, SettingDemo::AppearanceLayout);
    assert_eq!(layout.demos[2].kind, SettingDemo::AppearanceStatus);

    // 验证不同外观选项与时间轴关键帧离线渲染均正常，不崩溃、不越界。
    for (choice, ms, animations) in [
        (ThemeChoice::Auto, 900, true),
        (ThemeChoice::Light, 2400 % DEMO_CYCLE_MS, true),
        (ThemeChoice::Dark, 2400 % DEMO_CYCLE_MS, false),
    ] {
        app.set_theme_choice(choice);
        app.config.ui_animations = Some(animations);
        app.settings.demo_elapsed_ms = Some(ms);
        app.settings_scroll_setting_into_view(Setting::StatusBar);
        paint(&mut app);
    }

    let _ = std::fs::remove_dir_all(&dir);
}
