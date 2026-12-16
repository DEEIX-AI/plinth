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
        .map(|(_, title)| title.clone())
        .collect();
    (rows, titles)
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
            "主题与排版 › 排版",
            "编辑与写作 › 源码与差异对比",
            "终端 › 布局与字体"
        ]
    );
    assert_eq!(app.settings.selected, Setting::MarkdownFontSize);

    // 说明也参与匹配，不区分大小写：「导出」出现在主题与排版页「内容宽度」的说明中。
    search(&mut app, "导出");
    assert!(listed(&app).0.contains(&Setting::ContentWidth));

    // 有标题的组保留原标题：主题项仍在「主题」分组之下。
    search(&mut app, "主题");
    let (rows, titles) = listed(&app);
    assert!(
        rows.contains(&Setting::Theme)
            && rows.contains(&Setting::InstallTheme)
            && rows.contains(&Setting::ThemesDirectory)
    );
    assert!(titles.iter().any(|title| title == "主题与排版 › 主题"));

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

#[cfg(not(feature = "experimental-modules"))]
#[test]
fn deferred_agent_and_extensions_pages_are_hidden_from_settings_and_keys() {
    use crate::keymap::Action;

    let dir = search_folder("settings-deferred-hidden");
    let mut app = app_with(&dir, false);
    app.config.experimental_agent = Some(true);
    app.config.experimental_extensions = Some(true);
    app.config.attribution_enabled = Some(true);
    app.open_settings();

    let listed_pages: Vec<SettingsPage> = SettingsPage::listed(app.settings_modules()).collect();
    assert!(!listed_pages.contains(&SettingsPage::Agent));
    assert!(!listed_pages.contains(&SettingsPage::Extensions));

    let nav_pages: Vec<SettingsPage> = app
        .settings_layout()
        .pages
        .iter()
        .map(|(page, _)| *page)
        .collect();
    assert!(!nav_pages.contains(&SettingsPage::Agent));
    assert!(!nav_pages.contains(&SettingsPage::Extensions));

    // Trying to navigate directly to deferred pages keeps current page unchanged.
    assert_eq!(app.settings_layout().page, SettingsPage::General);
    app.settings_show_page(SettingsPage::Agent);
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

    // Keys page omits deferred Agent/Attribution actions.
    app.focus_settings_search();
    app.edit_field(|f| {
        f.set_text("");
        true
    });
    app.settings_show_page(SettingsPage::Keys);
    let keys = app.keys_layout();
    assert!(
        !keys
            .rows()
            .any(|(_, row)| matches!(row.action, Action::ToggleAttribution | Action::PasteAsAi))
    );

    let _ = std::fs::remove_dir_all(&dir);
}
