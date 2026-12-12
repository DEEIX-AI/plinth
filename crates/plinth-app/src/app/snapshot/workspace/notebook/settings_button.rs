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
    assert!(capsule.right() <= single.layout.top_bar.right());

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
    assert!(ws.layout.doc_actions.right() <= ws.layout.controls.x);

    // 启用终端模块时，单标签模式下的 doc_actions 也必须避开顶栏右侧的终端开关按钮。
    ws.config.terminal_enabled = Some(true);
    ws.relayout();
    paint(&mut ws);
    assert!(ws.layout.terminal_button.w > 0.0);
    assert!(ws.layout.doc_actions.right() <= ws.layout.terminal_button.x);

    ws.config.ui_tab_bar_mode = Some(plinth_config::TabBarMode::Always);
    ws.relayout();
    paint(&mut ws);
    assert!(ws.layout.doc_actions.w > 0.0);
    assert!(ws.layout.doc_actions.right() <= ws.layout.view_header.right());
    assert!(ws.layout.tabs.right() <= ws.layout.controls.x);

    let mut solo = blank_app(false);
    solo.panels.sidebar.legacy_chrome = false;
    solo.window.standalone_doc = true;
    solo.panels.sidebar.visible = false;
    solo.open_path(&note);
    solo.relayout();
    paint(&mut solo);
    let renderer = solo.frame.renderer.as_ref().unwrap();
    let image = renderer.image().unwrap();
    let scale = renderer.scale_factor();
    let sample = |x: f32, y: f32| {
        let px = (x * scale) as usize;
        let py = (y * scale) as usize;
        image.pixels[py * image.width as usize + px]
    };
    let top_bg = sample(200.0, 18.0);
    let body_bg = sample(20.0, crate::theme::TOP_BAR_END + 80.0);
    assert_eq!(top_bg, body_bg);
    assert_eq!(sample(20.0, crate::theme::TOP_BAR_END - 1.0), body_bg);
    assert_eq!(sample(200.0, crate::theme::TOP_BAR_END - 1.0), body_bg);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn search_view_keeps_vault_footer_visible_and_above_panel_bottom() {
    let dir = sample_folder("search-footer-visible");
    let note = dir.join("hello.md");
    std::fs::write(&note, "# Hello\n\nSearchable keyword.\n").unwrap();

    let mut app = app_with(&dir, false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_path(&note);
    paint(&mut app);

    let search_btn = app.panels.sidebar.navigation.search;
    press(&mut app, search_btn);
    paint(&mut app);

    assert_eq!(app.panels.sidebar.view, crate::layout::SidebarView::Search);
    assert!(app.sidebar_footer_present());
    assert!(app.panels.sidebar.navigation.footer.h > 0.0);
    assert!(
        app.panel_rect().bottom() <= app.panels.sidebar.navigation.footer.y + 0.5,
        "panel bottom {} overlapped footer top {}",
        app.panel_rect().bottom(),
        app.panels.sidebar.navigation.footer.y
    );

    let _ = std::fs::remove_dir_all(&dir);
}
