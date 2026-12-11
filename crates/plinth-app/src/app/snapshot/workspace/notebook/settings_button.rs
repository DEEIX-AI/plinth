//! 验证顶栏文档操作胶囊替代原独立设置入口：主页卡片与独立设置窗口隐藏，打开文档时可点击。

use super::*;

#[test]
fn top_bar_doc_actions_replace_settings_button_and_respect_windows_chrome() {
    let dir = sample_folder("top-bar-doc-actions");
    let note = dir.join("note.md");
    std::fs::write(&note, "# Note\n\nBody.\n").unwrap();

    // 独立文档窗口与普通文档窗口都显示右上角文档操作胶囊。
    let mut single = blank_app(false);
    single.panels.sidebar.legacy_chrome = false;
    single.open_path(&note);
    single.relayout();
    paint(&mut single);
    let capsule = single.layout.doc_actions;
    assert!(capsule.w > 0.0);
    assert!(capsule.right() <= single.layout.view_header.right());

    // 从命令打开设置页后胶囊依然不阻塞窗口控制或设置操作。
    assert!(single.run_action(crate::keymap::Action::Settings));
    paint(&mut single);
    assert!(single.settings.open);

    // 独立设置窗口本身隐藏右上角文档胶囊。
    let mut standalone_settings = blank_app(false);
    standalone_settings.panels.sidebar.legacy_chrome = false;
    standalone_settings.settings.standalone = true;
    standalone_settings.relayout();
    paint(&mut standalone_settings);
    assert_eq!(standalone_settings.layout.doc_actions.w, 0.0);

    // 工作区处于主页卡片网格时隐藏右上角文档胶囊；Windows/Linux 自绘标题栏时让出窗口按钮。
    let mut ws = blank_app(false);
    ws.panels.sidebar.legacy_chrome = false;
    ws.open_path(&dir);
    ws.relayout();
    paint(&mut ws);
    assert!(ws.library_shown());
    assert_eq!(ws.layout.doc_actions.w, 0.0);

    ws.open_path(&note);
    ws.window.controls = true;
    ws.relayout();
    paint(&mut ws);
    assert!(ws.layout.doc_actions.w > 0.0);
    assert!(ws.layout.doc_actions.right() <= ws.layout.view_header.right());
    assert!(ws.layout.tabs.right() <= ws.layout.controls.x);

    ws.config.ui_tab_bar_mode = Some(plinth_config::TabBarMode::MultiOnly);
    ws.relayout();
    paint(&mut ws);
    assert!(ws.layout.doc_actions.w > 0.0);
    assert!(ws.layout.doc_actions.right() <= ws.layout.controls.x);

    let _ = std::fs::remove_dir_all(&dir);
}
