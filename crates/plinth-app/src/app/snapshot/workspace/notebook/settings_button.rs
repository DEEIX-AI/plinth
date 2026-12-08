use super::*;

#[test]
fn top_bar_settings_button_stays_reachable_across_modes_and_windows_chrome() {
    use crate::app::workspace::notebook::FOOTER_IDLE_OPACITY;

    let dir = sample_folder("top-bar-settings-btn");
    let note = dir.join("note.md");
    std::fs::write(&note, "# Title\n\n## Section\n").unwrap();

    // 1. 仅打开单个文件且无工作区时，顶栏右上角仍常驻设置按钮并支持悬停提示与点击打开。
    let mut single = blank_app(false);
    single.panels.sidebar.legacy_chrome = false;
    single.window.controls = true;
    single.open_path(&note);
    single.close_folder();
    paint(&mut single);
    assert!(single.library_root().is_none());

    let btn = single.layout.settings_button;
    assert!(btn.w > 0.0 && btn.h > 0.0);
    assert!(single.caption_controls().contains(&btn));
    let first_win_btn = single.window_control_rects()[0].0;
    assert!(btn.right() < first_win_btn.x);
    assert!(single.tabs.new_tab.right() < btn.x);

    let center = (btn.x + btn.w / 2.0, btn.y + btn.h / 2.0);
    single.on_mouse_move(center.0, center.1);
    assert_eq!(single.pointer.hover, Hover::SettingsButton);
    assert!(single.pointer.hover.has_tooltip());
    let (tip_rect, tip_text) =
        crate::view::tests::tooltip(&single).expect("SettingsButton should show tooltip");
    assert_eq!(tip_rect, btn);
    assert!(tip_text.starts_with(plinth_i18n::t!("cmd-settings")));

    // 无工作区 + 大纲模式 + 侧栏收起时，设置入口仍然可达。
    single.show_outline();
    paint(&mut single);
    assert_eq!(single.panels.sidebar.view, SidebarView::Outline);
    assert!(single.layout.settings_button.w > 0.0);

    single.set_sidebar(false);
    paint(&mut single);
    assert!(!single.panels.sidebar.visible);
    assert!(single.layout.settings_button.w > 0.0);

    // 专注模式下仍保持按钮存在且可点击打开设置。
    assert!(single.run_action(crate::keymap::Action::MarkdownFocusMode));
    single.on_mouse_move(single.layout.editor.x + 20.0, single.layout.editor.y + 80.0);
    paint(&mut single);
    assert!(single.focus_chrome_dimmed());
    let focus_btn = single.layout.settings_button;
    press(&mut single, focus_btn);
    paint(&mut single);
    assert!(single.settings.open);
    single.close_settings();
    assert!(single.run_action(crate::keymap::Action::MarkdownFocusMode));

    // 2. 有工作区时：大纲/搜索模式均可见设置按钮；大纲不与常驻低透明度工作区底栏重叠。
    let (mut ws, root) = note_app("top-bar-settings-ws");
    ws.window.controls = true;
    ws.open_path(&root.join("薄荷.md"));
    ws.show_outline();
    paint(&mut ws);
    assert_eq!(ws.panels.sidebar.view, SidebarView::Outline);
    assert_eq!(ws.sidebar_footer_opacity(), FOOTER_IDLE_OPACITY);
    assert!(ws.layout.outline.bottom() <= ws.panels.sidebar.navigation.footer.y);
    let ws_btn = ws.layout.settings_button;
    press(&mut ws, ws_btn);
    paint(&mut ws);
    assert!(ws.settings.open);
    ws.close_settings();

    ws.focus_global_search(false, None);
    paint(&mut ws);
    assert_eq!(ws.panels.sidebar.view, SidebarView::Search);
    assert_eq!(ws.sidebar_footer_opacity(), 0.0);
    assert!(ws.layout.settings_button.w > 0.0);

    // 右侧停靠终端时不越界，终端最大化时隐藏。
    ws.config.terminal_enabled = Some(true);
    ws.terminal.open = true;
    ws.terminal
        .tabs
        .push(crate::app::terminal::TermTab::new(1, ws.terminal_size()));
    ws.config.terminal_right = Some(true);
    paint(&mut ws);
    assert!(ws.layout.settings_button.w > 0.0);
    assert!(ws.layout.settings_button.right() <= ws.layout.terminal.x);

    ws.terminal.maximized = true;
    ws.terminal.grow = None;
    paint(&mut ws);
    assert_eq!(ws.layout.settings_button.w, 0.0);

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}
