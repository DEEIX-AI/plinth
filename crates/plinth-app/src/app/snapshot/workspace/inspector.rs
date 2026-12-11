//! 右侧检查器面板的布局、切换、大纲联动、文档统计与窄窗口自适应测试。

use super::*;
use crate::app::workspace::inspector::{
    DEFAULT_INSPECTOR_WIDTH, InspectorTab, MIN_INSPECTOR_WIDTH,
};
use crate::keymap::Action;

fn center(rect: Rect) -> (f32, f32) {
    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

fn writing_app(file: &Path) -> App {
    let mut app = app_with(file, false);
    app.panels.sidebar.legacy_chrome = false;
    app.relayout();
    app
}

fn resize(app: &mut App, size: (f32, f32)) {
    let background = app.palette.frame_bg;
    let renderer = Renderer::offscreen(size.0, size.1, SCALE, background, None, None).unwrap();
    app.frame.renderer = Some(renderer);
    app.relayout();
    app.clamp_scroll();
}

#[test]
fn inspector_is_closed_by_default_and_toggles_cleanly() {
    let dir = sample_folder("inspector-toggle");
    let file = dir.join("note.md");
    std::fs::write(&file, "# Intro\n\nHello world\n").unwrap();
    let mut app = writing_app(&file);
    paint(&mut app);

    assert!(!app.panels.inspector.visible);
    assert_eq!(app.layout.inspector.w, 0.0);
    assert!(app.layout.inspector_button.w > 0.0);
    assert!(app.layout.inspector_button.right() <= app.layout.settings_button.x);
    assert!(!app.desktop_menu_state(Action::ToggleInspector).checked);

    let full_editor_w = app.layout.editor.w;
    let full_top_w = app.layout.top_bar.w;

    // 点击顶栏检查器开关展开右侧检查器。
    let btn = center(app.layout.inspector_button);
    click(&mut app, btn);
    paint(&mut app);

    assert!(app.panels.inspector.visible);
    assert_eq!(app.layout.inspector.w, DEFAULT_INSPECTOR_WIDTH);
    assert_eq!(app.layout.editor.w, full_editor_w - DEFAULT_INSPECTOR_WIDTH);
    assert_eq!(app.layout.top_bar.w, full_top_w - DEFAULT_INSPECTOR_WIDTH);
    assert!(app.desktop_menu_state(Action::ToggleInspector).checked);
    assert_eq!(app.hits.inspector_tabs.len(), InspectorTab::ALL.len());

    // 通过 Action 再次收起，恢复编辑区和顶栏宽度。
    assert!(app.run_action(Action::ToggleInspector));
    paint(&mut app);
    assert!(!app.panels.inspector.visible);
    assert_eq!(app.layout.inspector.w, 0.0);
    assert_eq!(app.layout.editor.w, full_editor_w);
    assert_eq!(app.layout.top_bar.w, full_top_w);
    assert!(!app.desktop_menu_state(Action::ToggleInspector).checked);

    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn inspector_tabs_render_live_outline_info_and_planned_cards() {
    let dir = sample_folder("inspector-tabs");
    let file = dir.join("doc.md");
    std::fs::write(
        &file,
        "# First Heading\n\nAlpha beta gamma\n\n## Second Heading\n\nDelta epsilon\n",
    )
    .unwrap();
    let mut app = writing_app(&file);
    if app.panels.sidebar.visible {
        app.toggle_sidebar();
    }
    app.toggle_inspector();
    paint(&mut app);

    // 即使左侧栏关闭，检查器「大纲」也能同步提取标题并支持点击跳转。
    assert_eq!(app.panels.inspector.tab, InspectorTab::Outline);
    assert_eq!(app.panels.outline.items.len(), 2);
    assert_eq!(app.hits.inspector_outline.len(), 2);

    let second_rect = app.hits.inspector_outline[1].0;
    click(&mut app, center(second_rect));
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().pos_to_line_col(doc.selection.head).0, 4);

    // 切换到「信息」与四个「计划中」标签页。
    for tab in InspectorTab::ALL {
        let hit = app
            .hits
            .inspector_tabs
            .iter()
            .find(|(_, item)| *item == tab)
            .expect("inspector tab hit rect must exist")
            .0;
        click(&mut app, center(hit));
        paint(&mut app);
        assert_eq!(app.panels.inspector.tab, tab);
    }

    let info = app
        .inspector_document_info()
        .expect("active markdown document should report info");
    assert_eq!(info.title, "doc.md");
    assert_eq!(info.path, "doc.md");
    assert_eq!(info.headings, 2);
    assert_eq!(info.words, 9);
    assert!(info.chars > 0);
    assert!(info.lines >= 7);
    assert_eq!(info.read_minutes, 1);

    assert!(InspectorTab::Backlinks.planned_description().is_some());
    assert!(InspectorTab::Properties.planned_description().is_some());
    assert!(InspectorTab::Attachments.planned_description().is_some());
    assert!(InspectorTab::Attribution.planned_description().is_some());

    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn inspector_splitter_resizes_and_narrow_window_auto_hides() {
    let dir = sample_folder("inspector-resize");
    let file = dir.join("note.md");
    std::fs::write(&file, "# Title\n").unwrap();
    let mut app = writing_app(&file);
    if app.panels.sidebar.visible {
        app.toggle_sidebar();
    }
    app.toggle_inspector();
    paint(&mut app);

    let win_right = app.layout.window.right();
    let split = center(app.layout.inspector_splitter);
    app.on_mouse_move(split.0, split.1);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(win_right - 340.0, split.1);
    app.on_mouse_up(MouseButton::Left);
    paint(&mut app);
    assert!((app.layout.inspector.w - 340.0).abs() <= 1.0);

    // 拖到过窄位置时钳制到 MIN_INSPECTOR_WIDTH。
    let split = center(app.layout.inspector_splitter);
    app.on_mouse_move(split.0, split.1);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(win_right - 80.0, split.1);
    app.on_mouse_up(MouseButton::Left);
    paint(&mut app);
    assert_eq!(app.layout.inspector.w, MIN_INSPECTOR_WIDTH);

    // 窗口缩窄到不足 320 + MIN_INSPECTOR_WIDTH 时自动隐藏，拉宽后自动恢复。
    resize(&mut app, (480.0, 720.0));
    paint(&mut app);
    assert!(app.panels.inspector.visible);
    assert_eq!(app.layout.inspector.w, 0.0);

    resize(&mut app, (1100.0, 720.0));
    paint(&mut app);
    assert_eq!(app.layout.inspector.w, MIN_INSPECTOR_WIDTH);

    std::fs::remove_dir_all(dir).unwrap();
}
