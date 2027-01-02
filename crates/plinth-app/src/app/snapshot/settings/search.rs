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

    let mut app = blank_app(false);
    app.config.terminal_enabled = Some(true);
    app.open_settings();
    for page in SettingsPage::ALL {
        let whole_page = matches!(page, Workspaces | Extensions | Terminal)
            || (page == ImportExport && !cfg!(feature = "experimental-modules"));
        assert_eq!(page.is_beta(), whole_page, "{page:?}");
    }

    for (page, expected) in [
        (Appearance, Vec::<&str>::new()),
        (Files, vec![]),
        (Images, vec![]),
        (Workspaces, vec![]),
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

    app.settings_show_page(Appearance);
    app.open_detail_subpage(Setting::Desktop(crate::layout::DesktopSetting::ThemeFiles));
    assert!(app.settings_layout().header_is_beta());
    app.close_settings_subpage();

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
        (Setting::ExportPreset, true),
        (Setting::TerminalSize, true),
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

    // 说明也参与匹配，不区分大小写：「文件夹」出现在「默认打开方式」的说明中。
    search(&mut app, "文件夹");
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
    search(&mut app, Setting::SpellCheckDictionary.label());
    press(&mut app, NamedKey::Enter);
    let target = app.settings.scroll;
    assert!(target > 0.);
    search(&mut app, "代码块");
    press(&mut app, NamedKey::ArrowDown);
    press(&mut app, NamedKey::Escape);
    assert_eq!(
        (app.settings.selected, app.settings.scroll),
        (Setting::SpellCheckDictionary, target)
    );
    assert!(!app.settings_searching() && app.settings.open);

    // Searching a folded Source & Diff item jumps directly into its detail subpage.
    search(&mut app, Setting::MarkdownShortcuts.label());
    press(&mut app, NamedKey::Enter);
    assert_eq!(app.settings.selected, Setting::MarkdownShortcuts);
    assert_eq!(
        app.settings_layout().detail_subpage,
        Some(Setting::SourceDiffSettings)
    );
}

#[test]
fn backspace_restores_the_detail_page_and_switching_pages_discards_it() {
    let mut app = blank_app(false);
    let entry = Setting::StatusBarSettings;
    app.open_settings_page(entry.page());
    app.open_detail_subpage(entry);
    search(&mut app, "x");
    press(&mut app, NamedKey::Backspace);
    assert_eq!(app.detail_subpage_setting(), Some(entry));
    assert_eq!(app.focus, Focus::SettingsSearch);

    app.edit_field(|field| field.insert("代码块"));
    assert!(app.settings_searching());
    assert!(app.settings.subpage.is_none());
    app.settings_show_page(SettingsPage::Workspaces);
    search(&mut app, "代码块");
    press(&mut app, NamedKey::Escape);
    assert_eq!(app.settings.selected.page(), Some(SettingsPage::Workspaces));
    assert!(app.settings.subpage.is_none());
}

#[test]
fn workspace_filter_disclosure_template_subpage_and_cross_page_aliases() {
    let mut app = blank_app(false);
    app.config.terminal_enabled = Some(true);
    app.open_settings_page(Some(SettingsPage::Workspaces));

    // Default visibility collapses custom format filters from the main page.
    app.config.files_visibility = Some(plinth_config::FileTreeVisibility::SupportedOnly);
    let collapsed = app.settings_layout();
    assert!(collapsed.row(Setting::FilesVisibility).is_some());
    assert!(collapsed.row(Setting::FilesFilterMode).is_none());
    assert!(collapsed.row(Setting::FilesCustomFormats).is_none());

    // Custom visibility expands them in place.
    app.config.files_visibility = Some(plinth_config::FileTreeVisibility::Custom);
    let expanded = app.settings_layout();
    assert!(expanded.row(Setting::FilesFilterMode).is_some());
    assert!(expanded.row(Setting::FilesCustomFormats).is_some());

    // Template settings live in a detail subpage and remain directly searchable.
    app.settings_show_page(SettingsPage::Files);
    let files_layout = app.settings_layout();
    assert!(files_layout.row(Setting::TemplateSettings).is_some());
    assert!(files_layout.row(Setting::TemplatesFolder).is_none());
    search(&mut app, Setting::TemplatesFolder.label());
    press(&mut app, NamedKey::Enter);
    assert_eq!(app.settings.selected, Setting::TemplatesFolder);
    assert_eq!(
        app.settings_layout().detail_subpage,
        Some(Setting::TemplateSettings)
    );

    // Sample cross-page aliases across the remaining pages.
    let modules = app.settings_modules();
    for (query, expected) in [
        ("会话恢复", Setting::RestoreWindow),
        ("字重", Setting::BodyFontWeight),
        ("段距", Setting::ParagraphSpacing),
        ("所见即所得", Setting::MarkdownHideSyntax),
        ("盘古之白", Setting::AutoSpaceCjk),
        ("CommonMark", Setting::MarkdownStrictMode),
        (
            "热退出",
            Setting::FileSwitch(crate::layout::FileSwitch::HotExit),
        ),
        ("toc", Setting::ExportHtmlOutline),
        ("目录", Setting::ExportPdfOutline),
        ("长图", Setting::ExportImageScale),
        ("zsh", Setting::TerminalShell),
    ] {
        let found = Setting::found(query, modules);
        assert!(
            found.contains(&expected),
            "expected {expected:?} for alias {query:?}, got {found:?}"
        );
    }
}

#[cfg(feature = "resource-extensions")]
#[test]
fn disabled_extensions_route_search_to_the_switch_and_skip_hidden_actions() {
    let mut app = blank_app(false);
    assert!(app.extensions_enabled());
    app.config.experimental_extensions = Some(false);
    app.open_settings();
    let folder_query = "扩展文件夹";
    for query in ["插件", folder_query, "重新加载"] {
        search(&mut app, query);
        let (rows, _) = listed(&app);
        assert!(rows.contains(&Setting::ExperimentalExtensions));
        assert!(!rows.contains(&Setting::ExtensionsDirectory));
        assert!(!rows.contains(&Setting::ExtensionsReload));
    }
    search(&mut app, folder_query);
    press(&mut app, NamedKey::Enter);
    assert_eq!(app.settings.selected, Setting::ExperimentalExtensions);
    assert!(!app.extensions_enabled());
    press(&mut app, NamedKey::Tab);
    assert_ne!(app.settings_layout().page, SettingsPage::Extensions);
    app.config.experimental_extensions = Some(true);
    search(&mut app, folder_query);
    assert_eq!(app.settings.selected, Setting::ExtensionsDirectory);
    assert!(!listed(&app).0.contains(&Setting::ExperimentalExtensions));
    search(&mut app, "插件");
    let enabled = app.extensions_enabled();
    assert_ne!(
        Setting::ExperimentalExtensions.description(enabled),
        Setting::ExperimentalExtensions.description(false)
    );
    shoot(&mut app, "search-extensions-on");
    search(&mut app, folder_query);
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
fn search_aliases_ranking_tree_split_label_and_source_mode_gates() {
    use crate::app::desktop_menu::spec::action_title;
    use crate::app::input::context_menu::{MenuCommand, MenuEntry};
    use crate::keymap::Action;
    use crate::layout::DesktopSetting;
    use plinth_editor::PreviewMode;

    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.config.terminal_enabled = Some(false);
    let modules = app.settings_modules();

    // 1. 宽度别名互搜首位均是 Setting::ContentWidth。
    for query in [
        "正文宽度",
        "内容宽度",
        "行宽",
        "Text Width",
        "Content Width",
    ] {
        let found = Setting::found(query, modules);
        assert_eq!(
            found.first().copied(),
            Some(Setting::ContentWidth),
            "query {query:?} returned {found:?}"
        );
    }

    // 2. 搜「备份」与「backup」时，文件恢复项排在主题导出之前且保留主题导出。
    for query in ["备份", "backup"] {
        let found = Setting::found(query, modules);
        let export_theme_pos = found
            .iter()
            .position(|&s| s == Setting::Desktop(DesktopSetting::ExportTheme))
            .expect("theme export should remain discoverable");
        let recovery_pos = found
            .iter()
            .position(|&s| {
                matches!(
                    s,
                    Setting::Desktop(
                        DesktopSetting::DiscardedDraftsFolder
                            | DesktopSetting::FileRecoveryFolder
                            | DesktopSetting::SyncRecoveryFolder
                            | DesktopSetting::CleanRecoveryCopies
                    )
                )
            })
            .expect("file recovery should appear for backup query");
        assert!(
            recovery_pos < export_theme_pos,
            "query {query:?}: recovery {recovery_pos} must rank ahead of theme export {export_theme_pos} in {found:?}"
        );
    }

    // 3. 侧边栏 / 字距 / 最近打开 / 未启用终端均可搜索，且搜索终端不会自动开启模块。
    assert!(!app.terminal_enabled());
    for (query, expected) in [
        ("侧边栏", Setting::SidebarDensity),
        ("字距", Setting::LetterSpacing),
        (
            "最近打开",
            Setting::FileSwitch(crate::layout::FileSwitch::RememberRecentFiles),
        ),
        ("终端", Setting::TerminalModule),
        ("terminal", Setting::TerminalModule),
    ] {
        let found = Setting::found(query, modules);
        assert!(
            found.contains(&expected),
            "query {query:?} should find {expected:?}, got {found:?}"
        );
    }
    assert!(!app.terminal_enabled());

    // 4. 侧栏文件右键使用 TreeOpenSplitDown 而非 SplitDown；编码命令主菜单带省略号。
    let dir = plinth_config::files::canonicalize(search_folder("tree-split-label")).unwrap();
    let note = dir.join("note.md");
    std::fs::write(&note, "# Note\n").unwrap();
    app.open_path(&dir);
    app.open_path(&note);
    paint(&mut app);

    let tree_entries = app.tree_menu_entries(Some(&note));
    assert!(MenuEntry::offers(
        &tree_entries,
        MenuCommand::TreeOpenSplitDown
    ));
    assert!(!MenuEntry::offers(&tree_entries, MenuCommand::SplitDown));
    assert!(action_title(Action::ReopenWithEncoding).ends_with('…'));
    assert!(action_title(Action::SaveWithEncoding).ends_with('…'));

    // 5. 源码模式下「隐藏 Markdown 语法标记」在主菜单和右上角更多菜单均为禁用态。
    app.set_preview_mode(PreviewMode::Preview);
    app.focus = Focus::Editor;
    assert!(
        app.desktop_menu_state(Action::ToggleHideMarkdownSyntax)
            .enabled
    );
    app.set_preview_mode(PreviewMode::Source);
    assert!(
        !app.desktop_menu_state(Action::ToggleHideMarkdownSyntax)
            .enabled
    );
    let more_entries = app.doc_more_menu_entries();
    let hide_enabled = more_entries.iter().find_map(|e| match e {
        MenuEntry::Item(MenuCommand::DesktopAction(Action::ToggleHideMarkdownSyntax), enabled) => {
            Some(*enabled)
        }
        _ => None,
    });
    assert_eq!(hide_enabled, Some(false));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn plain_language_copy_keeps_old_terms_searchable() {
    use crate::app::input::palette::action_rank;
    use crate::keymap::Action;
    use plinth_editor::QuickQuery;

    let mut app = blank_app(false);
    app.config.terminal_enabled = Some(true);
    let mut modules = app.settings_modules();
    modules.theme_rhythms = true;

    // New plain labels & former terms resolve to the same settings.
    for (query, expected) in [
        ("简洁", Setting::LayoutPreset),
        ("极简沉浸", Setting::LayoutPreset),
        ("清透文档", Setting::LayoutPreset),
        ("全面工作台", Setting::LayoutPreset),
        ("文档属性", Setting::MarkdownFrontMatterView),
        ("YAML 属性头", Setting::MarkdownFrontMatterView),
        ("排除模式", Setting::FilesFilterMode),
        ("黑名单", Setting::FilesFilterMode),
        ("仅显示所选", Setting::FilesFilterMode),
        ("白名单", Setting::FilesFilterMode),
        ("单次回车", Setting::MarkdownPreserveLineBreaks),
        ("保留换行", Setting::MarkdownPreserveLineBreaks),
        ("符号自动替换", Setting::MarkdownTextReplacements),
        ("文本替换", Setting::MarkdownTextReplacements),
        ("左侧边栏", Setting::SidebarSurface),
        ("主区域", Setting::EditorSurface),
        ("连体", Setting::TabStyle),
        ("闲时淡化", Setting::StatusBarAutoFade),
        (
            "阅读节奏",
            Setting::ThemeOption(plinth_theme::ThemeOption::Rhythm),
        ),
    ] {
        let found = Setting::found(query, modules);
        assert!(
            found.contains(&expected),
            "expected {expected:?} for {query:?}, got {found:?}"
        );
    }

    // Old command names remain discoverable in Command Palette.
    for (query, action) in [
        ("极简沉浸", Action::LayoutPresetMinimal),
        ("清透文档", Action::LayoutPresetDocument),
        ("全面工作台", Action::LayoutPresetWorkbench),
        ("YAML 属性头", Action::MarkdownFrontMatter),
        ("尾随空格", Action::TrimTrailingWhitespace),
        ("粘滞滚动", Action::ToggleStickyScroll),
        ("保留换行", Action::MarkdownPreserveLineBreaks),
        ("标注", Action::MarkdownCalloutNote),
    ] {
        let mut q = QuickQuery::new(query);
        assert!(
            action_rank(&mut q, action).is_some(),
            "expected command {action:?} to match alias {query:?}"
        );
    }

    // Every SettingsPage has a distinct category icon.
    let icons: std::collections::HashSet<_> =
        SettingsPage::ALL.into_iter().map(|p| p.icon()).collect();
    assert_eq!(icons.len(), SettingsPage::ALL.len());
}

#[test]
fn single_section_detail_subpages_omit_duplicate_heading_and_keep_header_resets() {
    use crate::layout::DesktopSetting;

    let mut app = blank_app(false);
    app.open_settings();

    for (page, entry) in [
        (SettingsPage::General, Setting::AdvancedSettings),
        (SettingsPage::Interface, Setting::StatusBarSettings),
        (SettingsPage::Interface, Setting::MotionSettings),
        (SettingsPage::Editor, Setting::SourceDiffSettings),
        (SettingsPage::Files, Setting::TemplateSettings),
        (
            SettingsPage::Appearance,
            Setting::Desktop(DesktopSetting::ThemeFiles),
        ),
        (
            SettingsPage::Files,
            Setting::Desktop(DesktopSetting::RecoveryCopies),
        ),
    ] {
        app.settings_show_page(page);
        app.open_detail_subpage(entry);
        let layout = app.settings_layout();
        let back = layout.subpage_back.expect("subpage back rect");
        let bold_w = app.frame.renderer.as_ref().unwrap().measure_faux(
            plinth_render::FontKind::Ui,
            crate::layout::settings::BOLD,
            (app.fonts.ui + 2.0).round(),
            entry.label(),
        );
        assert!(
            back.right() - (back.x + 22.0 + bold_w) >= 9.5,
            "subpage back pill {back:?} clips bold title {:?} ({bold_w}px)",
            entry.label()
        );
        assert!(
            layout.headings.is_empty(),
            "single-section subpage {entry:?} must not duplicate its title as a heading: {:?}",
            layout.headings
        );
        let reset = match entry {
            Setting::StatusBarSettings => layout.status_bar_reset,
            Setting::MotionSettings => layout.motion_reset,
            Setting::SourceDiffSettings => layout.source_diff_reset,
            _ => None,
        };
        if matches!(
            entry,
            Setting::StatusBarSettings | Setting::MotionSettings | Setting::SourceDiffSettings
        ) {
            let rect = reset.unwrap_or_else(|| panic!("missing header reset for {entry:?}"));
            assert!(
                rect.y >= layout.header.y && rect.bottom() <= layout.header.bottom(),
                "reset rect {rect:?} must sit inside header {:?}",
                layout.header
            );
        }
        app.close_settings_subpage();
    }

    // Multi-section subpages keep their distinct section headings and full back-pill padding.
    app.settings_show_page(SettingsPage::Images);
    app.open_detail_subpage(Setting::ImageDetails);
    let image_layout = app.settings_layout();
    assert!(!image_layout.headings.is_empty());
    let back = image_layout.subpage_back.expect("image subpage back rect");
    let bold_w = app.frame.renderer.as_ref().unwrap().measure_faux(
        plinth_render::FontKind::Ui,
        crate::layout::settings::BOLD,
        (app.fonts.ui + 2.0).round(),
        Setting::ImageDetails.label(),
    );
    assert!(
        back.right() - (back.x + 22.0 + bold_w) >= 9.5,
        "subpage back pill {back:?} clips bold title {:?} ({bold_w}px)",
        Setting::ImageDetails.label()
    );
}

#[test]
fn settings_and_menus_geometric_bounds_hold_in_zh_and_en() {
    use crate::app::input::context_menu::{MenuTarget, PopupHit, PopupRow};
    use crate::layout::{DesktopSetting, SettingControl};
    use plinth_i18n::Locale;
    use plinth_render::FontKind;

    // Locale is process-wide. Run this test alone in a child for each language.
    let Ok(tag) = std::env::var("PLINTH_TEST_BOUNDS_LOCALE") else {
        for locale in ["zh-CN", "en-US"] {
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    concat!(
                        module_path!(),
                        "::settings_and_menus_geometric_bounds_hold_in_zh_and_en"
                    )
                    .split_once("::")
                    .unwrap()
                    .1,
                ])
                .env("PLINTH_TEST_BOUNDS_LOCALE", locale)
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&result.stdout);
            assert!(
                result.status.success() && stdout.contains("1 passed"),
                "{locale} {stdout} {}",
                String::from_utf8_lossy(&result.stderr)
            );
        }
        return;
    };
    let (locale, ltag) = if tag == "zh-CN" {
        (Locale::ZhCn, "zh")
    } else {
        (Locale::EnUs, "en")
    };
    plinth_i18n::set_locale(locale);

    if std::env::var_os("PLINTH_SNAPSHOT_DIR").is_some() {
        let mut app = blank_app(false);
        app.settings.standalone = true;
        app.frame
            .renderer
            .as_mut()
            .unwrap()
            .resize_offscreen(625., 618., SCALE);
        app.relayout();
        app.open_settings_page(Some(SettingsPage::Interface));
        let layout = app.settings_layout();
        app.settings.scroll =
            (layout.row(Setting::SidebarSurface).unwrap().row.y - layout.body.y - 42.)
                .clamp(0., layout.max_scroll());
        shoot(&mut app, &format!("workspace-interface-{ltag}"));
        app.settings_show_page(SettingsPage::Editor);
        app.settings.scroll = 0.;
        shoot(&mut app, &format!("prose-tab-{ltag}"));
        app.open_settings_page(Some(SettingsPage::Files));
        shoot(&mut app, &format!("files-auto-save-{ltag}"));
        app.settings_open_menu(Setting::AutoSaveDelay);
        shoot(&mut app, &format!("files-auto-save-menu-{ltag}"));
    }
    let mut violations: Vec<String> = Vec::new();

    let check_layout = |app: &App, ctx: &str, out: &mut Vec<String>| {
        let layout = app.settings_layout();
        let renderer = app.frame.renderer.as_ref().unwrap();
        let ui = app.fonts.ui;
        let small = app.fonts.ui_small;
        let sub_size = (ui + 2.0).round();

        // 1. Left nav rail page labels & badges
        for &(page, row) in &layout.pages {
            let collapsible = layout.collapsible_pages.contains(&page);
            let beta_reserve = if page.is_beta() {
                layout.beta_space
            } else {
                0.0
            };
            let chevron_reserve = if collapsible { 18.0 } else { 0.0 };
            let room = (row.w - 34.0 - beta_reserve - chevron_reserve).max(0.0);
            let tw = renderer.measure_faux(FontKind::Ui, Default::default(), ui, page.title());
            if tw > room + 0.5 {
                out.push(format!(
                    "[{ctx}] nav page {page:?} ({:?}) truncates: text={tw:.1} > room={room:.1} (row.w={:.1})",
                    page.title(),
                    row.w
                ));
            }
        }
        // 2. Left nav rail expanded section labels
        for &(page, idx, ref title, srow) in &layout.nav_sections {
            let room = (srow.w - 34.0).max(0.0);
            let tw = renderer.measure_faux(FontKind::Ui, Default::default(), ui, title);
            if tw > room + 0.5 {
                out.push(format!(
                    "[{ctx}] nav section {page:?}[{idx}] ({title:?}) truncates: text={tw:.1} > room={room:.1}"
                ));
            }
        }
        // 3. Subpage header back pill, beta badge, header resets, close button
        if let Some(back) = layout.subpage_back {
            let sub_title = layout
                .subpage_title
                .as_deref()
                .or_else(|| {
                    layout
                        .font_subpage
                        .or(layout.detail_subpage)
                        .map(|s| s.label())
                })
                .unwrap_or("");
            let bold_w = renderer.measure_faux(
                FontKind::Ui,
                crate::layout::settings::BOLD,
                sub_size,
                sub_title,
            );
            let pad = back.right() - (back.x + 22.0 + bold_w);
            if pad < 9.5 {
                out.push(format!(
                    "[{ctx}] subpage back pill clips {sub_title:?}: pad={pad:.1} < 9.5 (back={back:?}, bold_w={bold_w:.1})"
                ));
            }
            if back.right() > layout.header.right() {
                out.push(format!(
                    "[{ctx}] subpage back pill overflows header: {back:?} > {:?}",
                    layout.header
                ));
            }
            let badge_w = if layout.header_is_beta() {
                layout.beta_space
            } else {
                0.0
            };
            let title_right = back.right() + badge_w;
            for (name, r_opt) in [
                ("status_bar_reset", layout.status_bar_reset),
                ("motion_reset", layout.motion_reset),
                ("source_diff_reset", layout.source_diff_reset),
                ("close", (!app.settings.standalone).then_some(layout.close)),
            ] {
                if let Some(r) = r_opt {
                    if title_right > r.x + 0.5 {
                        out.push(format!(
                            "[{ctx}] subpage header title/badge ({title_right:.1}) collides with {name} ({r:?})"
                        ));
                    }
                    if r.y < layout.header.y - 0.5 || r.bottom() > layout.header.bottom() + 0.5 {
                        out.push(format!(
                            "[{ctx}] header {name} ({r:?}) outside header ({:?})",
                            layout.header
                        ));
                    }
                }
            }
        } else if !layout.searching {
            let page_title = layout.page.title();
            let title_size = (ui + 7.0).round();
            let title_w = renderer.measure_faux(
                FontKind::Ui,
                plinth_render::Faux {
                    bold: false,
                    italic: false,
                    weight: Some(600),
                },
                title_size,
                page_title,
            );
            let title_end = layout.header.x + SETTINGS_PAD + title_w;
            let badge_right = if layout.header_is_beta() {
                title_end + layout.beta_space
            } else {
                title_end
            };
            for (name, r_opt) in [
                ("edit_theme", layout.edit_theme),
                ("ext_install", layout.ext_install),
                ("ext_search", layout.ext_search),
                ("close", (!app.settings.standalone).then_some(layout.close)),
            ] {
                if let Some(r) = r_opt
                    && badge_right > r.x + 0.5
                {
                    out.push(format!(
                        "[{ctx}] main header {page_title:?} (end={badge_right:.1}) collides with {name} ({r:?})"
                    ));
                }
            }
        }
        // 4. Headings vs typography_reset
        for h in &layout.headings {
            let hw = renderer.measure_faux(FontKind::Ui, Default::default(), small, &h.title);
            let need = hw + if h.beta { layout.beta_space } else { 0.0 };
            if need > h.rect.w + 0.5 {
                out.push(format!(
                    "[{ctx}] heading {:?} overflows: need={need:.1} > rect.w={:.1}",
                    h.title, h.rect.w
                ));
            }
            if let Some(reset) = layout.typography_reset
                && (h.rect.y - reset.y).abs() < 2.0
                && h.rect.x + need > reset.x + 0.5
            {
                out.push(format!(
                    "[{ctx}] heading {:?} collides with typography_reset {reset:?}",
                    h.title
                ));
            }
        }
        // 5. Segments (skip icon-only Theme and visual StatusBarMode cards)
        let body_light = app.body_supports_light();
        for (setting, segs) in &layout.segments {
            if matches!(*setting, Setting::StatusBarMode | Setting::Theme) {
                continue;
            }
            let Some(labels) = setting.segmented_labels_for(body_light) else {
                continue;
            };
            for (i, (label, seg)) in labels.iter().zip(segs.iter()).enumerate() {
                let lw = renderer.measure_faux(FontKind::Ui, Default::default(), small, label());
                if lw + 10.0 > seg.w + 0.5 {
                    out.push(format!(
                        "[{ctx}] segment {setting:?}[{i}] ({:?}) tight/clipped: text={lw:.1}+10 > seg.w={:.1}",
                        label(),
                        seg.w
                    ));
                }
            }
        }
        // 6. Rows: text width, overlap, button/choice/placeholder fit
        for row in &layout.rows {
            if matches!(
                row.setting,
                Setting::ImageFolder
                    | Setting::ImageBrowse
                    | Setting::StatusBarMode
                    | Setting::ImageBase(_)
                    | Setting::ThemePalette { .. }
                    | Setting::ImageSavePreview
                    | Setting::ImageLinkPreview
            ) {
                continue;
            }
            if row.text.w < 90.0 {
                out.push(format!(
                    "[{ctx}] row {:?} ({:?}) narrow text.w={:.1} (row.w={:.1}, ctrl.w={:.1})",
                    row.setting,
                    row.setting.label(),
                    row.text.w,
                    row.row.w,
                    row.control.w
                ));
            }
            let horiz_overlap =
                row.text.right() > row.control.x + 0.5 && row.text.x < row.control.right() - 0.5;
            let vert_overlap =
                row.text.bottom() > row.control.y + 0.5 && row.text.y < row.control.bottom() - 0.5;
            if horiz_overlap && vert_overlap && row.control != row.row {
                out.push(format!(
                    "[{ctx}] row {:?} text ({:?}) overlaps control ({:?})",
                    row.setting, row.text, row.control
                ));
            }
            if row.setting.control() == SettingControl::Button
                && let Some(spec) = app.settings_button_spec(row.setting)
            {
                let lw = renderer.measure_faux(FontKind::Ui, Default::default(), ui, spec.label);
                if lw + 16.0 > row.control.w + 0.5 {
                    out.push(format!(
                        "[{ctx}] button {:?} ({:?}) overflows: text={lw:.1}+16 > ctrl.w={:.1}",
                        row.setting, spec.label, row.control.w
                    ));
                }
            }
            if row.setting.control() == SettingControl::Choice
                && !row.setting.opens_detail_subpage()
            {
                let lbl = app.settings_popup_label(row.setting);
                let lw = renderer.measure_faux(FontKind::Ui, Default::default(), ui, &lbl);
                if lw + 28.0 > row.control.w + 0.5 {
                    out.push(format!(
                        "[{ctx}] choice {:?} ({lbl:?}) overflows: text={lw:.1}+28 > ctrl.w={:.1}",
                        row.setting, row.control.w
                    ));
                }
            }
            if row.control.right() > row.row.right() + 1.0 {
                out.push(format!(
                    "[{ctx}] control {:?} overflows row right edge: {:?} > {:?}",
                    row.setting, row.control, row.row
                ));
            }
            let placeholder = match row.setting {
                Setting::TemplatesFolder => {
                    Some(plinth_i18n::t!("settings-templates-folder-placeholder"))
                }
                Setting::FilesCustomFormats => {
                    Some(plinth_i18n::t!("settings-files-custom-formats-placeholder"))
                }
                Setting::FilesExclude => {
                    Some(plinth_i18n::t!("settings-files-exclude-placeholder"))
                }
                Setting::SpellCheckDictionary => {
                    Some(plinth_i18n::t!("settings-spell-dict-placeholder"))
                }
                _ => None,
            };
            if let Some(ph) = placeholder {
                let pw = renderer.measure_faux(FontKind::Ui, Default::default(), ui, ph);
                if pw + 20.0 > row.control.w + 0.5 {
                    out.push(format!(
                        "[{ctx}] placeholder {:?} ({ph:?}) overflows: text={pw:.1}+20 > ctrl.w={:.1}",
                        row.setting, row.control.w
                    ));
                }
            }
        }
    };

    let check_popup = |app: &App, ctx: &str, out: &mut Vec<String>| {
        let Some(popup) = app
            .overlays
            .context_menu
            .as_ref()
            .and_then(|m| m.popup.as_ref())
        else {
            return;
        };
        let win = app.layout.window;
        let renderer = app.frame.renderer.as_ref().unwrap();
        let ui = app.fonts.ui;
        let small = app.fonts.ui_small;
        for (li, level) in popup.levels.iter().enumerate() {
            if level.rect.x < win.x - 0.5
                || level.rect.y < win.y - 0.5
                || level.rect.right() > win.right() + 0.5
                || level.rect.bottom() > win.bottom() + 0.5
            {
                out.push(format!(
                    "[{ctx}] popup level {li} ({:?}) escapes window ({win:?})",
                    level.rect
                ));
            }
            for (ri, row) in level.rows.iter().enumerate() {
                if matches!(row, PopupRow::TextWidth(_)) {
                    let tw = renderer.measure_faux(
                        FontKind::Ui,
                        Default::default(),
                        ui,
                        plinth_i18n::t!("menu-text-width"),
                    );
                    let labels = Setting::ContentWidth.segmented_labels().unwrap_or(&[]);
                    let medium = plinth_render::Faux {
                        bold: false,
                        italic: false,
                        weight: Some(500),
                    };
                    let segs_w: f32 = labels
                        .iter()
                        .map(|l| renderer.measure_faux(FontKind::Ui, medium, small, l()) + 14.0)
                        .sum::<f32>()
                        + labels.len().saturating_sub(1) as f32 * 2.0
                        + 4.0;
                    if tw + 14.0 + segs_w + 22.0 > level.rect.w + 0.5 {
                        out.push(format!(
                            "[{ctx}] popup TextWidth row[{ri}] tight/overlapping: title={tw:.1}+14+segs={segs_w:.1}+22 > rect.w={:.1}",
                            level.rect.w
                        ));
                    }
                    if !matches!(row, PopupRow::TextWidth(true)) {
                        for c in plinth_config::TextWidth::ALL {
                            if level.hits.rect_of(&PopupHit::TextWidth(c)).is_some() {
                                out.push(format!(
                                    "[{ctx}] disabled TextWidth row leaked hit rect for {c:?}"
                                ));
                            }
                        }
                    }
                }
            }
        }
    };

    let dir = plinth_config::files::canonicalize(search_folder("ui-bounds")).unwrap();
    let note = dir.join("note.md");
    std::fs::write(&note, "# Bounds Note\n\nBody.\n").unwrap();
    let json = dir.join("config.json");
    std::fs::write(&json, "{}\n").unwrap();

    let subpage_roots = [
        (SettingsPage::General, Setting::AdvancedSettings),
        (
            SettingsPage::Appearance,
            Setting::Desktop(DesktopSetting::ThemeFiles),
        ),
        (SettingsPage::Interface, Setting::StatusBarSettings),
        (SettingsPage::Interface, Setting::MotionSettings),
        (SettingsPage::Editor, Setting::SourceDiffSettings),
        (SettingsPage::Files, Setting::TemplateSettings),
        (
            SettingsPage::Files,
            Setting::Desktop(DesktopSetting::RecoveryCopies),
        ),
        (SettingsPage::Images, Setting::ImageLocation),
        (SettingsPage::Images, Setting::ImageDetails),
        (SettingsPage::Images, Setting::ImageUploads),
        (SettingsPage::ImportExport, Setting::ExportPresetsManager),
    ];

    {
        for (standalone, (w, h), wtag) in [
            (true, (880.0, 640.0), "win"),
            (false, (1024.0, 720.0), "modal"),
        ] {
            let mut app = blank_app(false);
            app.settings.standalone = standalone;
            app.config.terminal_enabled = Some(true);
            app.config.ui_developer_mode = Some(true);
            app.settings.test_theme_tools = true;
            app.frame
                .renderer
                .as_mut()
                .unwrap()
                .resize_offscreen(w, h, SCALE);
            app.relayout();
            app.open_settings();

            let listed_pages: Vec<SettingsPage> =
                SettingsPage::listed(app.settings_modules()).collect();
            for page in listed_pages {
                app.settings_show_page(page);
                app.settings.scroll = 0.0;
                check_layout(&app, &format!("{ltag}-{wtag}-{page:?}"), &mut violations);
            }

            app.settings_show_page(SettingsPage::Workspaces);
            app.config.files_visibility = Some(plinth_config::FileTreeVisibility::Custom);
            check_layout(&app, &format!("{ltag}-{wtag}-ws-custom"), &mut violations);
            app.config.files_visibility = Some(plinth_config::FileTreeVisibility::SupportedOnly);

            for (page, entry) in subpage_roots {
                app.settings_show_page(page);
                if entry == Setting::ExportPresetsManager {
                    app.open_export_subpage();
                } else {
                    app.open_detail_subpage(entry);
                }
                check_layout(
                    &app,
                    &format!("{ltag}-{wtag}-sub-{entry:?}"),
                    &mut violations,
                );
                app.close_settings_subpage();
            }

            app.settings_show_page(SettingsPage::Appearance);
            app.open_font_subpage(Setting::BodyFont);
            check_layout(&app, &format!("{ltag}-{wtag}-font-sub"), &mut violations);
            app.close_settings_subpage();

            app.open_theme_studio();
            check_layout(
                &app,
                &format!("{ltag}-{wtag}-theme-studio"),
                &mut violations,
            );
            check_studio_color_fields(&mut app);
            app.close_settings_subpage();

            app.settings_show_page(SettingsPage::Appearance);
            let mut mask = 0u32;
            for p in app.settings_layout().collapsible_pages {
                mask |= 1u32 << (p as u32);
            }
            app.settings.nav_expanded = mask;
            check_layout(&app, &format!("{ltag}-{wtag}-nav-exp"), &mut violations);
            app.settings.nav_expanded = 0;
        }

        let mut app = blank_app(false);
        app.panels.sidebar.legacy_chrome = false;
        app.config.terminal_enabled = Some(true);
        app.open_path(&dir);
        app.open_path(&note);
        app.set_preview_mode(plinth_editor::PreviewMode::Preview);
        paint(&mut app);

        for (tag, target) in [
            ("doc-more-md", None),
            ("app-menu", Some(MenuTarget::AppMenu)),
            ("tree-files", Some(MenuTarget::Tree(Some(note.clone())))),
            ("sidebar-new", Some(MenuTarget::SidebarNew)),
            (
                "editor-menu",
                Some(MenuTarget::Editor(app.editor.active().unwrap().id)),
            ),
        ] {
            if let Some(t) = target {
                app.open_context_menu(t, (120.0, 140.0));
            } else {
                app.open_doc_more_menu();
            }
            paint(&mut app);
            check_popup(&app, &format!("{ltag}-{tag}"), &mut violations);
            app.overlays.context_menu = None;
        }

        app.panels.sidebar.file_mode = crate::app::workspace::SidebarFileMode::FlatList;
        app.open_context_menu(MenuTarget::Tree(Some(note.clone())), (120.0, 140.0));
        paint(&mut app);
        check_popup(&app, &format!("{ltag}-tree-flat"), &mut violations);
        app.overlays.context_menu = None;

        app.open_path(&json);
        paint(&mut app);
        app.open_doc_more_menu();
        paint(&mut app);
        check_popup(&app, &format!("{ltag}-doc-more-json"), &mut violations);
        app.overlays.context_menu = None;
    }

    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        violations.is_empty(),
        "Found {} UI layout violation(s):\n  - {}",
        violations.len(),
        violations.join("\n  - ")
    );
}

fn check_studio_color_fields(app: &mut App) {
    use crate::app::settings::theme_studio::{ThemeStudioField, ThemeStudioTab};
    use crate::layout::theme_studio::StudioRow;
    use plinth_theme::{CHROME_KEYS, SYNTAX_KEYS};

    app.settings.theme_studio_mut().unwrap().expand_ui_editor = true;
    for (tab, keys) in [
        (ThemeStudioTab::Interface, &CHROME_KEYS[..]),
        (ThemeStudioTab::Colors, &SYNTAX_KEYS[..]),
    ] {
        app.theme_studio_set_tab(tab);
        let layout = app.settings_layout();
        let mut seen = vec![false; keys.len()];
        for row in &layout.theme_studio_layout.as_ref().unwrap().rows {
            let StudioRow::ColorField {
                field,
                title,
                row,
                swatch_rect,
                field_rect,
                ..
            } = row
            else {
                continue;
            };
            let index = match (tab, field) {
                (ThemeStudioTab::Interface, ThemeStudioField::Chrome(i))
                | (ThemeStudioTab::Colors, ThemeStudioField::Syntax(i)) => *i,
                _ => continue,
            };
            assert!(!seen[index], "duplicate {title}");
            seen[index] = true;
            assert_eq!(title.rsplit_once(" · ").unwrap().1, keys[index]);
            assert!(
                row.x <= swatch_rect.x
                    && swatch_rect.right() <= field_rect.x
                    && field_rect.right() <= row.right(),
                "{title}"
            );
        }
        assert!(
            seen.iter().all(|present| *present),
            "missing field in {tab:?}"
        );
    }
}
