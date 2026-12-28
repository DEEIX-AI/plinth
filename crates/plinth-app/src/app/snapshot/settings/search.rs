//! 设置分类栏顶部搜索框的测试：找出各页中名称或说明含有关键字的设置项，键盘和点击进出搜索结果。

use super::*;

/// 把焦点移到搜索框，把其中的文字换成 `query`。
fn search(app: &mut App, query: &str) {
    app.focus_settings_search();
    app.edit_field(|f| {
        f.set_text(query);
        true
    });
}

/// 返回当前列出的设置项和各组标题。
fn listed(app: &App) -> (Vec<Setting>, Vec<String>) {
    let layout = app.settings_layout();
    let rows = layout.rows.iter().map(|r| r.setting).collect();
    let titles = layout
        .headings
        .iter()
        .map(|heading| heading.title.clone())
        .collect();
    (rows, titles)
}

#[test]
fn beta_badges_follow_pages_and_sections_in_search() {
    use SettingsPage::*;
    use plinth_i18n::t;

    let mut app = blank_app(false);
    app.config.terminal_enabled = Some(true);
    app.open_settings();
    for page in SettingsPage::ALL {
        assert!(!page.is_beta(), "{page:?}");
    }

    for (page, expected) in [
        (Appearance, vec![t!("settings-section-theme-files")]),
        (Files, vec![]),
        (Images, vec![]),
        (
            Workspaces,
            vec![
                #[cfg(feature = "experimental-modules")]
                t!("settings-section-sync-status"),
            ],
        ),
        (Terminal, vec![t!("settings-section-terminal-integration")]),
    ] {
        app.settings_show_page(page);
        let layout = app.settings_layout();
        assert_eq!(layout.header_is_beta(), page.is_beta());
        let badges: Vec<_> = layout
            .headings
            .iter()
            .filter(|h| h.beta)
            .map(|h| h.title.as_str())
            .collect();
        assert_eq!(badges, expected, "{page:?}");
    }

    for (setting, beta) in [
        (
            Setting::QuickFont(crate::layout::QuickFont::BodyLatin),
            false,
        ),
        (
            Setting::Desktop(crate::layout::DesktopSetting::InstallTheme),
            true,
        ),
        (Setting::MarkdownFontSize, false),
        (Setting::DefaultLineEnding, false),
        (Setting::ConfirmDelete, false),
        (Setting::ExportPreset, false),
        (Setting::TerminalSize, false),
        (Setting::TerminalShellIntegration, true),
        (Setting::ImageLocation, false),
        #[cfg(feature = "experimental-modules")]
        (Setting::ImportOpenAfter, false),
    ] {
        search(&mut app, setting.label());
        let layout = app.settings_layout();
        assert!(layout.searching && !layout.header_is_beta());
        let row = layout.row(setting).unwrap();
        let heading = layout
            .headings
            .iter()
            .rev()
            .find(|h| h.rect.y < row.row.y)
            .unwrap();
        assert_eq!(heading.beta, beta, "{setting:?}");
    }
}

#[test]
fn search_finds_settings_on_every_page() {
    let dir = search_folder("settings-search");
    let mut app = app_with(&dir, false);
    app.config.terminal_enabled = Some(true);
    app.open_settings();

    // 名称含「字号」的设置项分布在主题与排版、编辑与写作、终端三页：按页分组，以页名为标题，选中第一条。
    search(&mut app, "字号");
    assert!(app.settings_layout().searching);
    let (rows, titles) = listed(&app);
    assert_eq!(
        rows,
        [
            Setting::MarkdownFontSize,
            Setting::EditorSize,
            Setting::TerminalSize
        ]
    );
    assert_eq!(
        titles,
        [
            "外观 › 排版",
            "编辑与写作 › 源码与差异对比",
            "终端 › 布局与字体"
        ]
    );
    assert_eq!(app.settings.selected, Setting::MarkdownFontSize);

    // 与快速搜索共用的别名也能在设置页中定位选项。
    search(&mut app, "Line Spacing");
    assert_eq!(app.settings.selected, Setting::LineHeight);
    search(&mut app, "自动存储");
    assert_eq!(app.settings.selected, Setting::AutoSave);

    // 说明也参与匹配，不区分大小写：「目录」出现在「默认打开方式」的说明中。
    search(&mut app, "目录");
    assert!(listed(&app).0.contains(&Setting::ExternalFileOpen));

    // 有标题的组保留原标题：主题项仍在「主题」分组之下。
    search(&mut app, "主题");
    let (rows, titles) = listed(&app);
    assert!(
        rows.contains(&Setting::Theme)
            && rows.contains(&Setting::Desktop(
                crate::layout::DesktopSetting::InstallTheme
            ))
            && rows.contains(&Setting::Desktop(
                crate::layout::DesktopSetting::ThemesDirectory
            ))
    );
    assert!(titles.iter().any(|title| title == "外观 › 主题"));

    for (query, action) in [
        ("去官网定制", crate::layout::DesktopSetting::ThemeBuilder),
        ("导入主题", crate::layout::DesktopSetting::InstallTheme),
        ("export theme", crate::layout::DesktopSetting::ExportTheme),
    ] {
        search(&mut app, query);
        assert_eq!(app.settings.selected, Setting::Desktop(action));
    }

    // 「严格模式」已作为 Markdown 页正式设置回归；已撤下的旧页文案仍不参与搜索。
    search(&mut app, "严格模式");
    assert!(listed(&app).0.contains(&Setting::MarkdownStrictMode));
    search(&mut app, "SSH 远程");
    assert!(listed(&app).0.is_empty(), "SSH 远程");

    // 没有匹配时正文为空，键盘移动不做任何事。
    search(&mut app, "没有这一项");
    assert!(listed(&app).0.is_empty());
    app.settings_move(true);

    // 终端模块关闭时不列出终端页的设置项。
    app.config.terminal_enabled = Some(false);
    search(&mut app, "字号");
    assert_eq!(
        listed(&app).0,
        [Setting::MarkdownFontSize, Setting::EditorSize]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(not(feature = "resource-extensions"))]
#[test]
fn deferred_extensions_page_is_hidden_from_settings() {
    let dir = search_folder("settings-deferred-hidden");
    let mut app = app_with(&dir, false);
    app.config.experimental_extensions = Some(true);
    app.open_settings();

    let listed_pages: Vec<SettingsPage> = SettingsPage::listed(app.settings_modules()).collect();
    assert!(!listed_pages.contains(&SettingsPage::Extensions));

    let nav_pages: Vec<SettingsPage> = app
        .settings_layout()
        .pages
        .iter()
        .map(|(page, _)| *page)
        .collect();
    assert!(!nav_pages.contains(&SettingsPage::Extensions));

    // Trying to navigate directly to deferred pages keeps current page unchanged.
    assert_eq!(app.settings_layout().page, SettingsPage::General);
    app.settings_show_page(SettingsPage::Extensions);
    assert_eq!(app.settings_layout().page, SettingsPage::General);

    // Search omits Agent, Attribution, and Local Extensions settings.
    for query in ["Agent", "归属", "本地扩展"] {
        search(&mut app, query);
        let (rows, _) = listed(&app);
        assert!(
            rows.is_empty(),
            "expected no settings search results for {query:?}, got {rows:?}"
        );
    }
    search(&mut app, "扩展");
    let (ext_rows, _) = listed(&app);
    assert!(
        !ext_rows.iter().any(|s| matches!(
            s,
            Setting::ExperimentalExtensions
                | Setting::ExtensionsDirectory
                | Setting::ExtensionsReload
        )),
        "expected no Extensions-page settings in search results, got {ext_rows:?}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn settings_search_ranks_labels_before_descriptions_and_opens_the_first_match() {
    let mut app = blank_app(false);
    app.open_settings();
    search(&mut app, "代码块");
    let (rows, _) = listed(&app);
    assert!(rows.starts_with(&[
        Setting::MarkdownCodeLineNumbers,
        Setting::MarkdownCodeWordWrap
    ]));
    assert!(rows.contains(&Setting::MarkdownMermaidEnabled));
    press(&mut app, NamedKey::Enter);
    assert_eq!(app.settings.selected, Setting::MarkdownCodeLineNumbers);
    search(&mut app, "图片");
    assert_ne!(app.settings.selected, Setting::NetworkProxy);
    search(&mut app, " Markdown 代码块行号 ");
    assert_eq!(listed(&app).0, [Setting::MarkdownCodeLineNumbers]);
}

#[test]
fn settings_search_uses_results_scroll_bounds_until_entering_shortcuts() {
    let mut app = blank_app(false);
    app.open_settings();
    search(&mut app, Setting::KeySearch.label());
    assert_eq!(listed(&app).0, [Setting::KeySearch]);
    app.settings_scroll_by(-280.);
    assert_eq!(app.settings.scroll, 0.);
    assert_eq!(app.settings_scroll_area().1, 0.);
    press(&mut app, NamedKey::Enter);
    assert_eq!(app.focus, Focus::KeySearch);
    assert!(app.settings_scroll_area().1 > 0.);
}

#[test]
fn cancelling_a_search_restores_the_previous_location_but_enter_commits_the_jump() {
    let mut app = blank_app(false);
    app.open_settings_page(Some(SettingsPage::Workspaces));
    let origin = app.settings.selected;
    app.settings_scroll_by(-220.);
    let scroll = app.settings.scroll;
    assert!(scroll > 0.);
    search(&mut app, "代码块");
    search(&mut app, "不存在的设置");
    click_part(&mut app, SettingsPart::SearchClear);
    assert_eq!(
        (app.settings.selected, app.settings.scroll),
        (origin, scroll)
    );
    search(&mut app, Setting::MarkdownShortcuts.label());
    press(&mut app, NamedKey::Enter);
    let target = app.settings.scroll;
    assert!(target > 0.);
    search(&mut app, "代码块");
    press(&mut app, NamedKey::ArrowDown);
    press(&mut app, NamedKey::Escape);
    assert_eq!(
        (app.settings.selected, app.settings.scroll),
        (Setting::MarkdownShortcuts, target)
    );
    assert!(!app.settings_searching() && app.settings.open);
}

#[cfg(feature = "resource-extensions")]
#[test]
fn disabled_extensions_route_search_to_the_switch_and_skip_hidden_actions() {
    let mut app = blank_app(false);
    assert!(app.extensions_enabled());
    app.config.experimental_extensions = Some(false);
    app.open_settings();
    for query in ["插件", "扩展目录", "重新加载"] {
        search(&mut app, query);
        let (rows, _) = listed(&app);
        assert!(rows.contains(&Setting::ExperimentalExtensions));
        assert!(!rows.contains(&Setting::ExtensionsDirectory));
        assert!(!rows.contains(&Setting::ExtensionsReload));
    }
    search(&mut app, "扩展目录");
    press(&mut app, NamedKey::Enter);
    assert_eq!(app.settings.selected, Setting::ExperimentalExtensions);
    assert!(!app.extensions_enabled());
    press(&mut app, NamedKey::Tab);
    assert_ne!(app.settings_layout().page, SettingsPage::Extensions);
    app.config.experimental_extensions = Some(true);
    search(&mut app, "扩展目录");
    assert_eq!(app.settings.selected, Setting::ExtensionsDirectory);
    assert!(!listed(&app).0.contains(&Setting::ExperimentalExtensions));
    search(&mut app, "插件");
    let enabled = app.extensions_enabled();
    assert_ne!(
        Setting::ExperimentalExtensions.description(enabled),
        Setting::ExperimentalExtensions.description(false)
    );
    shoot(&mut app, "search-extensions-on");
    search(&mut app, "扩展目录");
    press(&mut app, NamedKey::Enter);
    press(&mut app, NamedKey::Tab);
    assert_eq!(app.settings.selected, Setting::ExtensionsReload);
}

#[test]
fn search_keeps_unsaved_theme_edits_and_restores_the_detail_page() {
    use crate::app::settings::theme_studio::{ThemeStudioField, ThemeStudioTab};

    let mut app = blank_app(false);
    app.settings.test_theme_tools = true;
    app.open_settings_page(Some(SettingsPage::Appearance));
    app.open_theme_studio();
    app.theme_studio_set_tab(ThemeStudioTab::Colors);
    app.theme_studio_start_field(ThemeStudioField::PaletteAccent);
    app.edit_field(|f| {
        f.select_all();
        f.insert("#752632")
    });
    app.theme_studio_commit_field();
    app.settings_scroll_by(-120.);
    let scroll = app.settings.scroll;
    click_part(&mut app, SettingsPart::SearchField);
    assert!(app.settings.theme_studio().is_some());
    press(&mut app, NamedKey::Escape);
    assert!(app.settings.open && app.settings.theme_studio().is_some());
    for clear in [true, false] {
        search(&mut app, "代码块");
        assert!(app.settings.theme_studio().is_none());
        press(&mut app, NamedKey::ArrowDown);
        press(&mut app, NamedKey::ArrowDown);
        assert_eq!(app.settings.selected, Setting::MarkdownCodeWordWrap);
        if clear {
            click_part(&mut app, SettingsPart::SearchClear);
        } else {
            press(&mut app, NamedKey::Escape);
        }
        let studio = app.settings.theme_studio().unwrap();
        assert_eq!(studio.draft.accent, "#752632");
        assert_eq!(studio.tab, ThemeStudioTab::Colors);
        assert_eq!(app.settings.scroll, scroll);
        assert_eq!(app.focus, Focus::Settings);
    }
    search(&mut app, "代码块");
    press(&mut app, NamedKey::Enter);
    assert!(app.settings.subpage.is_none() && app.theme.preview.is_none());
    assert_eq!(app.settings.selected, Setting::MarkdownCodeLineNumbers);
}

#[test]
fn result_buttons_show_their_detail_page_and_release_keyboard_on_return() {
    let mut app = blank_app(false);
    app.settings.test_theme_tools = true;
    app.open_settings();
    for entry in [
        Setting::StatusBarSettings,
        Setting::ThemeStudio,
        Setting::ExportPresetsManager,
    ] {
        app.settings_show_page(SettingsPage::Workspaces);
        search(&mut app, entry.label());
        click_part(&mut app, SettingsPart::Action(entry));
        let layout = app.settings_layout();
        assert!(
            !layout.searching && layout.subpage_back.is_some(),
            "{entry:?}"
        );
        assert_eq!(Some(layout.page), entry.page());
        let scroll = app.settings.scroll;
        search(&mut app, "代码块");
        click_part(&mut app, SettingsPart::SearchClear);
        assert!(app.settings_layout().subpage_back.is_some());
        assert_eq!(app.settings.scroll, scroll);
        press(&mut app, NamedKey::Escape);
        assert_eq!(app.settings.selected, entry);
        assert!(app.settings.subpage.is_none());
        search(&mut app, "代码块");
        press(&mut app, NamedKey::ArrowDown);
        press(&mut app, NamedKey::ArrowDown);
        assert_eq!(app.settings.selected, Setting::MarkdownCodeWordWrap);
    }
}

#[test]
fn normal_settings_keep_experimental_theme_studio_out_of_search_and_navigation() {
    let mut app = blank_app(false);
    app.open_settings_page(Some(SettingsPage::Appearance));
    app.config.ui_developer_mode = Some(!cfg!(feature = "experimental-modules"));
    for preview in [false, true] {
        if preview {
            app.theme.preview = Some(app.theme.active.clone());
        }
        let modules = app.settings_modules();
        assert!(!Setting::all(modules).contains(&Setting::ThemeStudio));
        assert!(
            !Setting::found(Setting::ThemeStudio.label(), modules).contains(&Setting::ThemeStudio)
        );
        assert!(app.settings_layout().row(Setting::ThemeStudio).is_none());
        assert!(app.settings_button_spec(Setting::ThemeStudio).is_none());
        assert!(
            modules
                .theme_colorways
                .iter()
                .flatten()
                .all(|strip| !strip.customize)
        );
        app.settings_open_menu(Setting::ThemeStudio);
        assert!(app.settings.theme_studio().is_none());
    }
}

#[test]
fn modified_preferences_filter_reset_and_undo_only_affected_values() {
    let mut app = blank_app(false);
    app.config.markdown_font_size = Some(app.markdown_base_size());
    let size = app.config.markdown_font_size;
    app.config.ui_animations = Some(false);
    app.config.markdown_image_folder = Some("photos".into());
    app.config.markdown_line_numbers = Some(false);
    app.open_settings_page(Some(SettingsPage::Files));
    let origin = app.settings.selected;
    app.toggle_modified();
    let rows = listed(&app).0;
    for s in [
        Setting::MarkdownFontSize,
        Setting::UiAnimations,
        Setting::ImageLocation,
    ] {
        assert_eq!(rows.iter().filter(|&&r| r == s).count(), 1, "{s:?}");
    }
    assert!(!rows.contains(&Setting::MarkdownLineNumbers));
    search(&mut app, "font size");
    assert_eq!(listed(&app).0, [Setting::MarkdownFontSize]);
    app.reset_one(Setting::MarkdownFontSize, false);
    assert!(listed(&app).0.is_empty());
    assert_eq!(app.config.markdown_font_size, None);
    app.config.markdown_line_height = Some(1.9);
    app.undo_reset();
    assert_eq!(app.config.markdown_font_size, size);
    assert_eq!(app.config.markdown_line_height, Some(1.9));
    search(&mut app, "");
    app.toggle_modified();
    assert_eq!(app.settings.selected, origin);
}

#[test]
fn modified_workspace_folder_is_scoped_and_rechecks_identity_on_undo() {
    let root = sample_folder("modified-workspace");
    let other = sample_folder("modified-other");
    Config::save_project_image_folder(&root, Some("photos")).unwrap();
    let mut app = blank_app(false);
    app.settings.standalone = true;
    app.config.markdown_image_folder = Some("global".into());
    app.set_settings_project((Some(root.clone()), None));
    app.open_settings_page(Some(SettingsPage::Images));
    click_part(&mut app, SettingsPart::Modified);
    let s = Setting::ImageLocation;
    assert_eq!(app.modified_scopes(s), (true, true));
    let layout = app.settings_layout();
    let row = layout.row(s).unwrap();
    let global = app.reset_rect(row, false).unwrap();
    let local = app.reset_rect(row, true).unwrap();
    assert!(global.bottom() <= local.y && local.bottom() <= row.row.bottom());
    click_part(&mut app, SettingsPart::ResetOne(s, true));
    assert_eq!(app.config.markdown_image_folder.as_deref(), Some("global"));
    assert_eq!(app.modified_scopes(s), (true, false));
    assert!(
        Config::load_project(&root)
            .unwrap()
            .0
            .markdown_image_folder
            .is_none()
    );
    app.set_settings_project((Some(other.clone()), None));
    app.undo_reset();
    assert!(Config::load_project(&other).is_none());
    app.set_settings_project((Some(root.clone()), None));
    app.undo_reset();
    assert_eq!(
        Config::load_project(&root)
            .unwrap()
            .0
            .markdown_image_folder
            .as_deref(),
        Some("photos")
    );
    assert!(!root.join("photos").exists());
    let _ = std::fs::remove_dir_all(root);
    let _ = std::fs::remove_dir_all(other);
}

#[test]
fn modified_keyboard_and_group_preview_preserve_other_settings() {
    let mut app = blank_app(false);
    app.config.markdown_font_size = Some(28.);
    app.config.markdown_line_height = Some(1.9);
    app.config.markdown_strict_mode = Some(true);
    app.config.markdown_ext_highlight = Some(false);
    app.open_settings_page(Some(SettingsPage::Appearance));
    app.preview_reset(Setting::MarkdownFontSize);
    assert_eq!(
        listed(&app).0,
        [Setting::MarkdownFontSize, Setting::LineHeight]
    );
    press(&mut app, NamedKey::Escape);
    assert_eq!(app.config.markdown_font_size, Some(28.));
    app.preview_reset(Setting::MarkdownFontSize);
    let rev = app.store.config_rev;
    press(&mut app, NamedKey::Enter);
    assert_eq!(app.store.config_rev, rev + 1);
    assert_eq!(app.config.markdown_line_height, None);
    assert!(app.markdown_strict_mode_on());
    click_part(&mut app, SettingsPart::UndoReset);
    assert_eq!(app.config.markdown_font_size, Some(28.));
    assert_eq!(app.config.markdown_line_height, Some(1.9));
    app.toggle_modified();
    app.modified_page(Some(SettingsPage::Markdown));
    assert!(listed(&app).0.contains(&Setting::MarkdownExtHighlight));
    click_part(&mut app, SettingsPart::AllCategories);
    search(&mut app, Setting::MarkdownFontSize.label());
    press(&mut app, NamedKey::ArrowDown);
    press(&mut app, NamedKey::Delete);
    assert_eq!(app.config.markdown_font_size, None);
    assert_eq!(app.config.markdown_line_height, Some(1.9));
    app.config.markdown_font_size = Some(25.);
    app.undo_reset();
    assert_eq!(app.config.markdown_font_size, Some(25.));
}

#[test]
fn modified_reset_reopens_and_keeps_external_fields() {
    let root = sample_folder("modified-file");
    let path = root.join("config.json");
    std::fs::write(
        &path,
        r#"{"markdown":{"fontSize":28,"customFontSize":true}}"#,
    )
    .unwrap();
    let mut app = blank_app(false);
    app.store.config_path = Some(path.clone());
    app.reload_external_config();
    app.open_settings();
    app.reset_one(Setting::MarkdownFontSize, false);
    assert_eq!(Config::load_from(&path).0.markdown_font_size, None);
    std::fs::write(&path, r#"{"other":true,"markdown":{"lineHeight":1.9}}"#).unwrap();
    app.undo_reset();
    let config = Config::load_from(&path).0;
    assert_eq!(config.markdown_font_size, Some(28.));
    assert_eq!(config.markdown_custom_font_size, Some(true));
    assert_eq!(config.markdown_line_height, Some(1.9));
    assert!(std::fs::read_to_string(&path).unwrap().contains("other"));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn modified_compact_filter_keeps_reset_hits_and_excludes_actions() {
    for dark in [false, true] {
        let mut app = blank_app(dark);
        app.frame
            .renderer
            .as_mut()
            .unwrap()
            .resize_offscreen(720., 540., SCALE);
        app.config.markdown_font_size = Some(25.);
        app.config.markdown_custom_font_size = Some(false);
        app.config.markdown_image_upload = Some(true);
        app.config.ui_animations = Some(false);
        app.config
            .ui_motion
            .set(plinth_config::Motion::TableDrag, Some(false));
        app.open_settings();
        app.toggle_modified();
        assert_eq!(
            listed(&app).0,
            [
                Setting::UiAnimations,
                Setting::Motion(plinth_config::Motion::TableDrag)
            ]
        );
        let layout = app.settings_layout();
        for row in &layout.rows {
            let rect = app.reset_rect(row, false).unwrap();
            assert!(rect.x > row.row.x && rect.right() <= row.row.right());
            let (x, y) = (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5);
            assert_eq!(
                app.settings_part_at(x, y),
                Some(SettingsPart::ResetOne(row.setting, false))
            );
        }
        shoot(
            &mut app,
            if dark {
                "modified-settings-dark"
            } else {
                "modified-settings-light"
            },
        );
        app.reset_one(Setting::Motion(plinth_config::Motion::TableDrag), false);
        assert_eq!(app.config.ui_animations, Some(false));
        assert_eq!(app.config.markdown_image_upload, Some(true));
        assert_eq!(app.config.markdown_font_size, Some(25.));
    }
}

#[test]
fn renamed_settings_keep_their_previous_search_terms() {
    let mut app = blank_app(false);
    app.config.terminal_enabled = Some(true);
    app.open_settings();
    for (query, setting) in [
        (
            "恢复草稿",
            Setting::Desktop(crate::layout::DesktopSetting::DiscardedDraftsFolder),
        ),
        (
            "recover drafts",
            Setting::Desktop(crate::layout::DesktopSetting::DiscardedDraftsFolder),
        ),
        ("终端应用优先", Setting::TerminalApplicationPriority),
        (
            "terminal application priority",
            Setting::TerminalApplicationPriority,
        ),
        ("颜色模式", Setting::Theme),
        ("appearance", Setting::Theme),
    ] {
        search(&mut app, query);
        assert!(listed(&app).0.contains(&setting), "{query}");
    }
}

#[cfg(feature = "experimental-modules")]
#[test]
fn sync_detail_inherits_the_sync_group_badge() {
    let mut app = blank_app(false);
    app.open_settings();
    app.settings_show_page(SettingsPage::Workspaces);
    assert!(!app.settings_layout().header_is_beta());
    app.open_sync_subpage();
    let layout = app.settings_layout();
    assert!(layout.header_is_beta());
    assert!(layout.headings.iter().all(|heading| !heading.beta));
}
