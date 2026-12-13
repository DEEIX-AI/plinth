//! 「通用」设置页的外部文件路由测试。

use plinth_config::ExternalFileOpen;
use plinth_i18n::t;

use super::*;
use crate::plinth::{ExternalOpenPlan, Plinth};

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
