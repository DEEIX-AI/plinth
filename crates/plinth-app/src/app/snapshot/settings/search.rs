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

    // 名称含「字号」的设置项分布在外观、编辑与写作、终端三页：按页分组，以页名为标题，选中第一条。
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

    // 说明也参与匹配，不区分大小写：「导出」出现在外观页「内容宽度」的说明中。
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
    assert!(titles.iter().any(|title| title == "外观 › 主题"));

    // 「严格模式」已作为 Markdown 页正式设置回归；已撤下的旧页文案仍不参与搜索。
    search(&mut app, "严格模式");
    assert!(listed(&app).0.contains(&Setting::MarkdownStrictMode));
    for query in ["SSH 远程"] {
        search(&mut app, query);
        assert!(listed(&app).0.is_empty(), "{query}");
    }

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

#[test]
fn keyboard_and_clicks_move_in_and_out_of_search() {
    let dir = search_folder("settings-search-keys");
    let mut app = app_with(&dir, false);
    app.config.terminal_enabled = Some(true);
    app.open_settings();

    // 点击搜索框：焦点移到搜索框。
    click_part(&mut app, SettingsPart::SearchField);
    assert_eq!(app.focus, Focus::SettingsSearch);

    // ↓ 进入结果：焦点回到浮层，选中第一条，上下在结果之间移动，到头后不再移动。
    search(&mut app, "字号");
    app.settings_enter_results();
    assert_eq!(app.focus, Focus::Settings);
    assert!(app.settings.keyboard);
    app.settings_move(true);
    app.settings_move(true);
    app.settings_move(true);
    assert_eq!(app.settings.selected, Setting::TerminalSize);
    // 结果就是该设置项本身，可以直接调整。
    app.settings_step(true);
    assert_eq!(app.config.terminal_size, Some(CODE_FONT + 1.0));

    // 清空搜索框：回到选中项所在的页，仍选中它。
    app.settings_move(false);
    search(&mut app, "");
    let layout = app.settings_layout();
    assert!(!layout.searching);
    assert_eq!(layout.page, SettingsPage::Editor);
    assert_eq!(app.settings.selected, Setting::EditorSize);

    // 搜索时点击分类栏中的一页：离开搜索结果，显示该页。在快捷键页搜索时正文同样是结果。
    app.settings_show_page(SettingsPage::Keys);
    search(&mut app, "字号");
    assert!(app.settings_layout().searching);
    click_part(&mut app, SettingsPart::Page(SettingsPage::Appearance));
    let layout = app.settings_layout();
    assert!(!layout.searching);
    assert_eq!(layout.page, SettingsPage::Appearance);
    assert!(app.settings.search.text().is_empty());

    // 重新打开设置时搜索框为空。
    search(&mut app, "字号");
    app.close_settings();
    app.open_settings();
    assert!(!app.settings_layout().searching);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn search_matches_sections_and_opens_the_selected_row() {
    let mut app = blank_app(false);
    app.open_settings();
    search(&mut app, "图像与附件 图片命名");
    assert_eq!(
        listed(&app),
        (
            vec![Setting::ImageName],
            vec!["图像与附件 › 图片与附件".to_owned()]
        )
    );
    click_part(&mut app, SettingsPart::Result(Setting::ImageName));
    let layout = app.settings_layout();
    assert_eq!(layout.page, SettingsPage::Images);
    assert_eq!(app.settings.selected, Setting::ImageName);
    assert!(!layout.searching);
    let row = layout.row(Setting::ImageName).unwrap().row;
    assert!(row.y >= layout.body.y && row.bottom() <= layout.body.bottom());

    search(&mut app, "快捷键");
    assert!(listed(&app).0.contains(&Setting::KeySearch));
    app.settings_open_result(Setting::KeySearch);
    assert_eq!(app.settings_layout().page, SettingsPage::Keys);
    assert_eq!(app.focus, Focus::KeySearch);
}
