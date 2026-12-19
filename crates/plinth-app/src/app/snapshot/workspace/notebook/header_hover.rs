//! 顶栏工具显隐时，跟随让位后的按钮仍能完成同一个操作。

use super::*;
use plinth_config::TabStyle;
use plinth_editor::PreviewMode;

fn hover(app: &mut App, x: f32, y: f32) {
    app.on_mouse_move(x, y);
    // 离屏窗口没有动画时钟。再走一帧，让新的命中矩形参与显隐判断。
    for _ in 0..2 {
        app.track_modules();
        paint_once(app);
    }
}

fn follow_and_click(app: &mut App, target: Hover, locate: impl Fn(&App) -> Rect) {
    let mut tried = Vec::new();
    for _ in 0..3 {
        let r = locate(app);
        assert!(
            r.w > 0.0 && r.h > 0.0,
            "{target:?} disappeared after {tried:?}"
        );
        let point = (r.x + r.w * 0.5, r.y + r.h * 0.5);
        assert_eq!(app.hover_at(point.0, point.1), target);
        assert!(
            !tried.contains(&point),
            "{target:?} cycled: {tried:?} -> {point:?}"
        );
        tried.push(point);
        hover(app, point.0, point.1);
        if app.pointer.hover == target {
            click(app, point);
            return;
        }
    }
    panic!("{target:?} never settled at {tried:?}");
}

#[test]
fn new_tab_remains_reachable_when_history_buttons_retract() {
    let (mut app, root) = note_app("header-hover-new-tab");
    app.open_path(&root.join("薄荷.md"));
    app.set_sidebar(false);
    hover(&mut app, 420.0, 200.0);
    let left = app.layout.sidebar_button.x;
    hover(&mut app, left + 8.0, 20.0);
    let forward = app.hits.workspace_history[1];
    hover(&mut app, forward.x + forward.w * 0.5, 20.0);
    assert_eq!(app.pointer.hover, Hover::WorkspaceHistory(true));

    follow_and_click(&mut app, Hover::NewTab, |app| app.tabs.new_tab);
    assert_eq!(app.editor.tab_count(), 2);
    assert!(app.new_tab_shown());
}

#[test]
fn split_preview_remains_reachable_after_terminal_reveal() {
    let (mut app, root) = note_app("header-hover-json");
    let path = root.join("data.json");
    std::fs::write(&path, "{}").unwrap();
    app.open_path(&path);
    app.set_preview_mode(PreviewMode::Source);
    app.set_sidebar(false);
    app.window.controls = false;
    app.config.terminal_enabled = Some(true);
    hover(&mut app, 420.0, 200.0);
    assert_eq!(app.layout.terminal_button.w, 0.0);

    follow_and_click(&mut app, Hover::Preview(PreviewMode::Split), |app| {
        crate::layout::preview_segments(app.layout.preview)[1]
    });
    assert_eq!(
        app.editor.active().unwrap().preview_mode(),
        PreviewMode::Split
    );
    assert!(app.layout.terminal_button.w > 0.0);
    hover(&mut app, 420.0, 200.0);
    assert_eq!(app.layout.terminal_button.w, 0.0);
}

fn overflowing_tabs(style: TabStyle) -> App {
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.config.ui_tab_style = Some(style);
    app.set_sidebar(false);
    for i in 0..12 {
        app.editor
            .new_empty_tab(&format!("Document-upload-and-review-{i}"));
    }
    hover(&mut app, 420.0, 200.0);
    assert!(app.tabs.list.is_some());
    app
}

#[test]
fn clipped_tab_remains_reachable_after_sidebar_reveal() {
    for style in [TabStyle::Joined, TabStyle::Pill] {
        let mut app = overflowing_tabs(style);
        app.activate_tab(0);
        paint_once(&mut app);
        // 横向滚动到第二个标签只剩下关闭按钮及其左侧一小段。
        let second = app.hits.tabs.iter().find(|h| h.index == 1).unwrap();
        app.tabs.scroll += second.close.x - app.tabs.view.x - 12.0;
        paint_once(&mut app);
        assert_eq!(app.layout.sidebar_button.w, 0.0);
        follow_and_click(&mut app, Hover::Tab(1, false), |app| {
            let hit = app.hits.tabs.iter().find(|h| h.index == 1).unwrap();
            let mut visible = hit.tab.intersect(app.tabs.view);
            visible.w = hit.close.x - 2.0 - visible.x;
            visible
        });
        assert_eq!(app.editor.active, Some(1));
        assert!(app.layout.sidebar_button.w > 0.0);
        hover(&mut app, 420.0, 200.0);
        assert_eq!(app.layout.sidebar_button.w, 0.0);
    }
}

#[test]
fn clipped_close_button_remains_reachable_with_terminal_enabled() {
    let mut app = overflowing_tabs(TabStyle::Pill);
    app.config.terminal_enabled = Some(true);
    let list = app.tabs.list.unwrap();
    hover(&mut app, list.x + list.w * 0.5, list.y + list.h * 0.5);
    assert!(app.layout.terminal_button.w > 0.0);
    hover(&mut app, 420.0, 200.0);
    assert_eq!(app.layout.terminal_button.w, 0.0);

    let count = app.editor.tab_count();
    let last = *app.hits.tabs.last().unwrap();
    let id = app.editor.documents[last.index].id;
    // 将关闭按钮的右半边滚出可见区域。
    app.tabs.scroll -= app.tabs.view.right() - (last.close.x + last.close.w * 0.5);
    paint_once(&mut app);
    follow_and_click(&mut app, Hover::Tab(last.index, true), |app| {
        app.hits
            .tabs
            .iter()
            .find(|h| h.index == last.index)
            .map(|h| h.close.intersect(app.tabs.view))
            .unwrap_or_default()
    });
    assert!(app.editor.document(id).is_none());
    assert_eq!(app.editor.tab_count(), count - 1);
}
