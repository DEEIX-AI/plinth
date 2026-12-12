//! 「通用」设置页的分组结构、平台裁剪、外部文件路由、关闭最后窗口退出、警告重置与网络代理测试。

use plinth_config::{ExternalFileOpen, FolderDrop};
use plinth_i18n::t;

use super::*;
use crate::plinth::{ExternalOpenPlan, Plinth};

#[test]
fn general_page_groups_and_platform_items_match_design() {
    let macos = SettingsPage::General.sections_for_platform(true);
    let titles: Vec<Option<&'static str>> = macos.iter().map(|s| s.title).collect();
    assert_eq!(
        titles,
        [
            Some(t!("settings-section-language")),
            Some(t!("settings-section-application")),
            Some(t!("settings-section-updates")),
            #[cfg(not(target_arch = "wasm32"))]
            Some(t!("settings-section-os")),
        ]
    );
    assert!(macos.iter().all(|s| s.demo.is_none()));
    assert_eq!(macos[0].items, [Setting::Language]);
    assert_eq!(
        macos[1].items,
        [
            Setting::ExternalFileOpen,
            Setting::RestoreWindow,
            Setting::QuitOnLastWindowClose,
            #[cfg(not(target_arch = "wasm32"))]
            Setting::TerminalModule,
            Setting::ResetWarnings,
        ]
    );
    assert_eq!(
        macos[2].items,
        [
            Setting::CheckUpdates,
            Setting::UpdateChannel,
            Setting::Updates,
            Setting::NetworkProxy,
        ]
    );
    #[cfg(not(target_arch = "wasm32"))]
    assert_eq!(
        macos[3].items,
        [
            Setting::DefaultMarkdownApp,
            Setting::ShellCommand,
            Setting::FinderService,
        ]
    );

    let other = SettingsPage::General.sections_for_platform(false);
    assert!(other.iter().all(|s| s.demo.is_none()));
    assert_eq!(other[0].items, [Setting::Language]);
    assert_eq!(
        other[1].items,
        [
            Setting::ExternalFileOpen,
            Setting::RestoreWindow,
            #[cfg(not(target_arch = "wasm32"))]
            Setting::TerminalModule,
            Setting::ResetWarnings,
        ]
    );
    assert_eq!(
        other[2].items,
        [
            Setting::CheckUpdates,
            Setting::UpdateChannel,
            Setting::Updates,
            Setting::NetworkProxy,
        ]
    );
    #[cfg(not(target_arch = "wasm32"))]
    assert_eq!(other[3].items, [Setting::ShellCommand]);
}

#[test]
fn external_file_open_choice_and_plan_route_correctly() {
    let dir = search_folder("settings-external-open");
    let ws = dir.join("ws");
    let other_ws = dir.join("other-ws");
    let outside = dir.join("outside");
    std::fs::create_dir_all(&ws).unwrap();
    std::fs::create_dir_all(&other_ws).unwrap();
    std::fs::create_dir_all(&outside).unwrap();

    let inside_note = ws.join("inside.md");
    let outside_note = outside.join("note.md");
    let recorded_note = other_ws.join("recorded.md");
    std::fs::write(&inside_note, "# Inside\n").unwrap();
    std::fs::write(&outside_note, "# Outside\n").unwrap();
    std::fs::write(&recorded_note, "# Recorded\n").unwrap();

    let ws_canon = plinth_config::files::canonicalize(&ws).unwrap();
    let other_canon = plinth_config::files::canonicalize(&other_ws).unwrap();
    let outside_canon = plinth_config::files::canonicalize(&outside_note).unwrap();
    let recorded_canon = plinth_config::files::canonicalize(&recorded_note).unwrap();

    // 1. UI 下拉选项切换与默认值。
    let mut app = app_with(&inside_note, false);
    app.open_settings();
    app.settings_show_page(SettingsPage::General);
    paint(&mut app);

    assert_eq!(
        app.settings_popup_label(Setting::ExternalFileOpen),
        t!("settings-external-file-open-standalone")
    );
    click_part(&mut app, SettingsPart::Action(Setting::ExternalFileOpen));
    assert_eq!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(&MenuTarget::ExternalFileOpen)
    );
    assert!(app.menu_checked(MenuCommand::ExternalFileOpen(0)));

    app.run_menu_command(MenuCommand::ExternalFileOpen(1));
    assert_eq!(
        app.config.external_file_open,
        Some(ExternalFileOpen::NewTab)
    );
    assert_eq!(
        app.settings_popup_label(Setting::ExternalFileOpen),
        t!("settings-external-file-open-new-tab")
    );

    // 2. Plinth 路由策略验证：工作区内文件命中所属窗口；工作区外文件随设置切换。
    let target = |path: &Path| crate::cli::Target {
        path: path.to_path_buf(),
        line: None,
        col: None,
    };

    let mut plinth = Plinth::new(None, None);
    let mut ws_app = app_with(&inside_note, false);
    ws_app.state.register_notebook(&other_canon);
    let ws_key = plinth.add_detached(ws_app);
    plinth.set_active(ws_key);
    plinth.settle_for_test();

    // 默认（Standalone）：工作区内命中 ws_key；外部文件走独立窗口；未打开的已记录工作区走独立窗口。
    assert_eq!(
        plinth.external_open_plan_for_test(&[target(&ws_canon.join("inside.md"))]),
        ExternalOpenPlan::ExistingWindow(ws_key)
    );
    assert_eq!(
        plinth.external_open_plan_for_test(&[target(&outside_canon)]),
        ExternalOpenPlan::Standalone
    );
    assert_eq!(
        plinth.external_open_plan_for_test(&[target(&recorded_canon)]),
        ExternalOpenPlan::Standalone
    );

    // NewTab：外部文件优先进当前常规编辑窗口的新标签；若当前全是独立窗口则新建常规窗口。
    plinth.app(ws_key).config.external_file_open = Some(ExternalFileOpen::NewTab);
    plinth.settle_for_test();
    assert_eq!(
        plinth.external_open_plan_for_test(&[target(&outside_canon)]),
        ExternalOpenPlan::ExistingWindow(ws_key)
    );

    let mut solo_only = Plinth::new(None, None);
    let mut solo_app = blank_app(false);
    solo_app.init_standalone_doc();
    solo_app.config.external_file_open = Some(ExternalFileOpen::NewTab);
    let solo_key = solo_only.add_detached(solo_app);
    solo_only.set_active(solo_key);
    solo_only.settle_for_test();
    assert_eq!(
        solo_only.external_open_plan_for_test(&[target(&outside_canon)]),
        ExternalOpenPlan::NewWindow(None)
    );

    // NewWindow：纯外部文件新建空白窗口；已记录工作区中的文件新建并打开该工作区窗口。
    plinth.app(ws_key).config.external_file_open = Some(ExternalFileOpen::NewWindow);
    plinth.settle_for_test();
    assert_eq!(
        plinth.external_open_plan_for_test(&[target(&outside_canon)]),
        ExternalOpenPlan::NewWindow(None)
    );
    assert_eq!(
        plinth.external_open_plan_for_test(&[target(&recorded_canon)]),
        ExternalOpenPlan::NewWindow(Some(other_canon))
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn quit_on_last_window_close_and_reset_warnings_work() {
    // 1. 警告重置按钮清空三处「不再询问」持久化标志。
    let mut app = blank_app(false);
    app.config.open_folder_in_new_window = Some(true);
    app.config.confirm_drag_and_drop = Some(false);
    app.config.drop_folder = Some(FolderDrop::Open);

    app.open_settings();
    app.settings_show_page(SettingsPage::General);
    paint(&mut app);

    let row = app
        .settings_layout()
        .row(Setting::ResetWarnings)
        .expect("ResetWarnings should be on General page")
        .row;
    if row.bottom() > app.settings_layout().body.bottom() {
        app.settings.scroll = (row.bottom() - app.settings_layout().body.bottom() + 12.0)
            .min(app.settings_layout().max_scroll());
    }
    paint(&mut app);

    click_part(&mut app, SettingsPart::Action(Setting::ResetWarnings));
    assert_eq!(app.config.open_folder_in_new_window, None);
    assert_eq!(app.config.confirm_drag_and_drop, None);
    assert_eq!(app.config.drop_folder, None);
    assert_eq!(app.notice.kind, NoticeKind::Done);
    assert_eq!(
        app.notice.text.as_deref(),
        Some(t!("settings-reset-warnings-toast"))
    );

    // 2. macOS 下打开「关闭最后窗口时退出」开关后，关闭最后一个窗口触发退出流程。
    let mut plinth = Plinth::new(None, None);
    let mut last = blank_app(false);
    if cfg!(target_os = "macos") {
        last.open_settings();
        last.settings_show_page(SettingsPage::General);
        paint(&mut last);
        let row = last
            .settings_layout()
            .row(Setting::QuitOnLastWindowClose)
            .expect("QuitOnLastWindowClose should be on General page")
            .row;
        if row.bottom() > last.settings_layout().body.bottom() {
            last.settings.scroll = (row.bottom() - last.settings_layout().body.bottom() + 12.0)
                .min(last.settings_layout().max_scroll());
        }
        paint(&mut last);
        click_part(
            &mut last,
            SettingsPart::Switch(Setting::QuitOnLastWindowClose),
        );
        assert_eq!(last.config.quit_on_last_window_close, Some(true));
        last.close_settings();
    } else {
        last.config.quit_on_last_window_close = Some(true);
    }
    let key = plinth.add_detached(last);
    plinth.app(key).request_close_window();
    let (_, exit) = plinth.settle_for_test();
    assert!(plinth.app(key).closing.quit_requested);
    assert!(exit);
}

#[test]
fn network_proxy_menu_and_inline_validation_work() {
    let mut app = blank_app(false);
    app.open_settings();
    app.settings_show_page(SettingsPage::General);
    paint(&mut app);

    let row = app
        .settings_layout()
        .row(Setting::NetworkProxy)
        .expect("NetworkProxy should be on General page")
        .row;
    if row.bottom() > app.settings_layout().body.bottom() {
        app.settings.scroll = (row.bottom() - app.settings_layout().body.bottom() + 12.0)
            .min(app.settings_layout().max_scroll());
    }
    paint(&mut app);

    // 默认跟随系统。
    assert_eq!(
        app.settings_popup_label(Setting::NetworkProxy),
        t!("settings-network-proxy-system")
    );
    click_part(&mut app, SettingsPart::Field(Setting::NetworkProxy));
    assert_eq!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(&MenuTarget::NetworkProxy)
    );
    assert!(app.menu_checked(MenuCommand::NetworkProxySystem));

    // 选择直连。
    app.run_menu_command(MenuCommand::NetworkProxyDirect);
    assert_eq!(app.config.system_proxy, Some(false));
    assert_eq!(app.config.network_proxy, None);
    assert_eq!(
        app.settings_popup_label(Setting::NetworkProxy),
        t!("settings-network-proxy-direct")
    );

    // 选择自定义代理并输入非法值：保留错误状态并可正常重绘。
    app.settings_open_menu(Setting::NetworkProxy);
    app.run_menu_command(MenuCommand::NetworkProxyCustom);
    assert!(matches!(
        &app.settings.editing,
        Some((Setting::NetworkProxy, _))
    ));
    app.edit_field(|f| f.insert("not valid proxy"));
    app.settings_commit_field();
    assert!(matches!(
        &app.settings.error,
        Some((Setting::NetworkProxy, _))
    ));
    assert_eq!(app.config.network_proxy, None);
    paint(&mut app);

    // 改为合法地址后提交生效。
    app.edit_field(|f| {
        f.select_all();
        f.insert("127.0.0.1:7890")
    });
    app.settings_commit_field();
    assert_eq!(app.settings.error, None);
    assert!(app.settings.editing.is_none());
    assert_eq!(app.config.network_proxy.as_deref(), Some("127.0.0.1:7890"));
    assert_eq!(
        app.settings_popup_label(Setting::NetworkProxy),
        "127.0.0.1:7890"
    );

    // 切回跟随系统并清理全局状态，避免影响同进程其余测试。
    app.settings_open_menu(Setting::NetworkProxy);
    app.run_menu_command(MenuCommand::NetworkProxySystem);
    assert_eq!(app.config.network_proxy, None);
    assert_eq!(app.config.system_proxy, Some(true));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn shell_command_and_finder_service_rows_render_and_click_safely() {
    let mut app = blank_app(false);
    app.open_settings();
    app.settings_show_page(SettingsPage::General);
    paint(&mut app);

    let layout = app.settings_layout();
    let shell_row = layout
        .row(Setting::ShellCommand)
        .expect("ShellCommand should be on General page");
    if shell_row.row.bottom() > layout.body.bottom() {
        app.settings.scroll = (app.settings.scroll + shell_row.row.bottom() - layout.body.bottom()
            + 12.0)
            .min(layout.max_scroll());
    }
    paint(&mut app);

    let (sx, sy) = settings_point(&app, SettingsPart::Action(Setting::ShellCommand));
    if crate::shell_command::placement().is_none() {
        assert_eq!(app.settings_part_at(sx, sy), None);
    } else {
        assert_eq!(
            app.settings_part_at(sx, sy),
            Some(SettingsPart::Action(Setting::ShellCommand))
        );
    }

    if cfg!(target_os = "macos") {
        let layout = app.settings_layout();
        let finder_row = layout
            .row(Setting::FinderService)
            .expect("FinderService should be on General page on macOS");
        if finder_row.row.bottom() > layout.body.bottom() {
            app.settings.scroll =
                (app.settings.scroll + finder_row.row.bottom() - layout.body.bottom() + 12.0)
                    .min(layout.max_scroll());
        }
        paint(&mut app);
        click_part(&mut app, SettingsPart::Action(Setting::FinderService));
        assert_eq!(app.settings.selected, Setting::FinderService);
    }
}

#[test]
fn general_page_renders_without_demo_banners_across_external_open_modes() {
    let dir = search_folder("settings-general-clean");
    let mut app = app_with(&dir, false);
    app.open_settings();
    app.settings_show_page(SettingsPage::General);
    paint(&mut app);

    let layout = app.settings_layout();
    assert!(layout.demos.is_empty());

    // 搜索「应用程序」仍可命中分组下的各项。
    app.settings
        .search
        .set_text(t!("settings-section-application"));
    app.settings_search_changed();
    let search_layout = app.settings_layout();
    assert!(search_layout.searching);
    assert!(search_layout.demos.is_empty());
    assert!(search_layout.row(Setting::RestoreWindow).is_some());
    assert!(search_layout.row(Setting::ResetWarnings).is_some());
    app.settings.search.set_text("");
    app.settings_search_changed();

    app.settings.motion = None;
    for mode in ExternalFileOpen::ALL {
        app.config.external_file_open = Some(mode);
        paint(&mut app);
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn update_channel_segment_switches_and_persists() {
    use plinth_config::UpdateChannel;

    let mut app = blank_app(false);
    app.open_settings();
    app.settings_show_page(SettingsPage::General);
    paint(&mut app);

    let row = app
        .settings_layout()
        .row(Setting::UpdateChannel)
        .expect("UpdateChannel should be on General page")
        .row;
    if row.bottom() > app.settings_layout().body.bottom() {
        app.settings.scroll = (row.bottom() - app.settings_layout().body.bottom() + 12.0)
            .min(app.settings_layout().max_scroll());
    }
    paint(&mut app);

    let default_index =
        usize::from(UpdateChannel::for_version(plinth_version::VERSION) == UpdateChannel::Beta);
    assert_eq!(app.segmented_index(Setting::UpdateChannel), default_index);

    click_part(&mut app, SettingsPart::Segment(Setting::UpdateChannel, 1));
    assert_eq!(app.config.update_channel, Some(UpdateChannel::Beta));
    assert_eq!(app.effective_update_channel(), UpdateChannel::Beta);
    assert_eq!(app.segmented_index(Setting::UpdateChannel), 1);

    click_part(&mut app, SettingsPart::Segment(Setting::UpdateChannel, 0));
    assert_eq!(app.config.update_channel, Some(UpdateChannel::Stable));
    assert_eq!(app.effective_update_channel(), UpdateChannel::Stable);
    assert_eq!(app.segmented_index(Setting::UpdateChannel), 0);
}
