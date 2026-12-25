//! 顶栏工具显隐时，原位点击和跟随按钮点击都应完成最初指向的操作。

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

fn expanded_history() -> App {
    let (mut app, root) = note_app("header-hover-new-tab");
    app.open_path(&root.join("薄荷.md"));
    app.set_sidebar(false);
    hover(&mut app, 420.0, 200.0);
    let left = app.layout.sidebar_button.x;
    hover(&mut app, left + 8.0, 20.0);
    let forward = app
        .hits
        .top_bar
        .rect_of(&crate::app::hits::TopBarHit::History(
            crate::app::HistoryStep::Forward,
        ))
        .unwrap();
    hover(&mut app, forward.x + forward.w * 0.5, 20.0);
    assert_eq!(
        app.pointer.hover,
        Hover::Chrome(ChromeHover::WorkspaceHistory(
            crate::app::HistoryStep::Forward
        ))
    );

    app
}

#[test]
fn new_tab_remains_reachable_when_history_buttons_retract() {
    let mut app = expanded_history();
    follow_and_click(&mut app, Hover::Chrome(ChromeHover::NewTab), |app| {
        app.tabs.new_tab
    });
    assert_eq!(app.editor.tab_count(), 2);
    assert!(app.new_tab_shown());
}

#[test]
fn top_bar_history_hitmap_tracks_state_and_visibility() {
    use crate::app::{HistoryStep, hits::TopBarHit};

    // 禁用态（单文件）仍记录两个按钮，供 tooltip 与窗口客户区使用
    let (mut app, root) = note_app("history-hitmap-state");
    app.open_path(&root.join("薄荷.md"));
    paint(&mut app);
    let back = app
        .hits
        .top_bar
        .rect_of(&TopBarHit::History(HistoryStep::Back))
        .unwrap();
    let fwd = app
        .hits
        .top_bar
        .rect_of(&TopBarHit::History(HistoryStep::Forward))
        .unwrap();
    assert!(back.right() <= fwd.x);

    // 启用态（切换第二个文件后可后退）
    app.open_file_with(
        &root.join("青柠.md"),
        crate::app::workspace::OpenTabOptions::NEW_TAB,
    );
    app.track_navigation();
    paint(&mut app);
    assert!(app.can_step_workspace_path(HistoryStep::Back));
    let back = app
        .hits
        .top_bar
        .rect_of(&TopBarHit::History(HistoryStep::Back))
        .unwrap();
    let back_center = (back.x + back.w * 0.5, back.y + back.h * 0.5);
    assert_eq!(
        app.hover_at(back_center.0, back_center.1),
        Hover::Chrome(ChromeHover::WorkspaceHistory(HistoryStep::Back))
    );
    click(&mut app, back_center);
    assert_eq!(app.editor.active().unwrap().name(), "薄荷.md");
    assert!(app.can_step_workspace_path(HistoryStep::Forward));

    // 当顶栏处于收起态且无二级导航条时，命中表应为空
    app.set_sidebar(false);
    app.config.ui_tab_style = Some(TabStyle::Joined);
    hover(&mut app, 420.0, 200.0);
    if app.layout.view_header.h <= 0.0 && app.closed_header_tools_share() < 0.05 {
        assert!(app.hits.top_bar.is_empty());
    }
}

fn json_source() -> App {
    preview_source("data.json")
}

fn preview_source(name: &str) -> App {
    let (mut app, root) = note_app("header-hover-source");
    let path = root.join(name);
    std::fs::write(
        &path,
        if name.ends_with(".html") {
            "<p>test</p>"
        } else {
            "{}"
        },
    )
    .unwrap();
    app.open_path(&path);
    app.set_preview_mode(PreviewMode::Source);
    app.set_sidebar(false);
    app.window.controls = false;
    hover(&mut app, 420.0, 200.0);

    app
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

fn clipped_tab(style: TabStyle) -> App {
    let mut app = overflowing_tabs(style);
    app.activate_tab(0);
    paint_once(&mut app);
    // 横向滚动到第二个标签只剩下关闭按钮及其左侧一小段。
    let second = app.hits.tabs.iter().find(|h| h.index == 1).unwrap();
    app.tabs.scroll += second.close.x - app.tabs.view.x - 12.0;
    paint_once(&mut app);
    assert_eq!(app.layout.sidebar_button.w, 0.0);
    app
}

fn clipped_tab_body(app: &App) -> Rect {
    let hit = app.hits.tabs.iter().find(|h| h.index == 1).unwrap();
    let mut visible = hit.tab.intersect(app.tabs.view);
    visible.w = hit.close.x - 2.0 - visible.x;
    visible
}

#[test]
fn clipped_tab_remains_reachable_after_sidebar_reveal() {
    for style in [TabStyle::Joined, TabStyle::Pill] {
        let mut app = clipped_tab(style);
        follow_and_click(
            &mut app,
            Hover::Chrome(ChromeHover::Tab(1, false)),
            clipped_tab_body,
        );
        assert_eq!(app.editor.active, Some(1));
        assert!(app.layout.sidebar_button.w > 0.0);
        hover(&mut app, 420.0, 200.0);
        assert_eq!(app.layout.sidebar_button.w, 0.0);
    }
}

#[test]
fn clipped_close_button_remains_reachable() {
    let mut app = overflowing_tabs(TabStyle::Pill);
    let count = app.editor.tab_count();
    let last = *app.hits.tabs.last().unwrap();
    let id = app.editor.documents[last.index].id;
    // 将关闭按钮的右半边滚出可见区域。
    app.tabs.scroll -= app.tabs.view.right() - (last.close.x + last.close.w * 0.5);
    paint_once(&mut app);
    follow_and_click(
        &mut app,
        Hover::Chrome(ChromeHover::Tab(last.index, true)),
        |app| {
            app.hits
                .tabs
                .iter()
                .find(|h| h.index == last.index)
                .map(|h| h.close.intersect(app.tabs.view))
                .unwrap_or_default()
        },
    );
    assert!(app.editor.document(id).is_none());
    assert_eq!(app.editor.tab_count(), count - 1);
}

fn mid_transition(app: &mut App, rect: Rect, target: Hover, ms: u64) -> (f32, f32) {
    let point = center(rect);
    transition_at(app, point, target, ms);
    point
}

fn transition_at(app: &mut App, point: (f32, f32), target: Hover, ms: u64) {
    assert_eq!(app.hover_at(point.0, point.1), target);
    app.motion.module_fx.test_elapsed = Some(std::time::Duration::from_millis(ms));
    hover(app, point.0, point.1);
}

#[test]
fn stationary_click_creates_tab_during_history_retraction() {
    let mut app = expanded_history();
    let plus = app.tabs.new_tab;
    let point = mid_transition(&mut app, plus, Hover::Chrome(ChromeHover::NewTab), 132);
    assert!(app.motion.module_fx.closed_header_tools.moving());
    assert!(!app.tabs.new_tab.contains(point.0, point.1));
    assert!(app.shell_hovered(app.tabs.new_tab, app.layout.top_bar));
    click(&mut app, point);
    assert!(app.new_tab_shown());
    assert_eq!(app.editor.tab_count(), 2);
}

#[test]
fn stationary_click_selects_clipped_tab_during_sidebar_reveal() {
    for style in [TabStyle::Joined, TabStyle::Pill] {
        let mut app = clipped_tab(style);
        let tab = clipped_tab_body(&app);
        let point = mid_transition(
            &mut app,
            tab,
            Hover::Chrome(ChromeHover::Tab(1, false)),
            110,
        );
        assert!(app.motion.module_fx.closed_header_tools.moving());
        assert!(app.layout.sidebar_button.contains(point.0, point.1));
        assert!(!app.shell_hovered(app.layout.sidebar_button, app.layout.window));
        assert!(app.shell_hovered(clipped_tab_body(&app), app.tabs.view));
        click(&mut app, point);
        assert_eq!(app.editor.active, Some(1));
        assert!(!app.sidebar_open());
    }
}

#[test]
fn following_a_tab_during_reveal_then_clicking_the_sidebar_uses_current_hits() {
    let mut app = clipped_tab(TabStyle::Pill);
    let tab = clipped_tab_body(&app);
    let point = mid_transition(
        &mut app,
        tab,
        Hover::Chrome(ChromeHover::Tab(1, false)),
        110,
    );
    let shifted = clipped_tab_body(&app);
    click(&mut app, (shifted.x + shifted.w * 0.5, point.1));
    assert_eq!(app.editor.active, Some(1));
    assert!(!app.sidebar_open());
    click(&mut app, point);
    assert!(app.sidebar_open());
}

#[test]
fn crossing_the_gap_before_new_tab_still_preserves_the_click() {
    let mut app = expanded_history();
    let plus = app.tabs.new_tab;
    let point = (plus.x + plus.w * 0.5, plus.y + plus.h * 0.5);
    app.motion.module_fx.test_elapsed = Some(std::time::Duration::from_millis(132));
    // 从前进按钮移向加号时，先越过导航热区。下一帧重绘前加号仍在原位。
    app.on_mouse_move(plus.x - 6.0, point.1);
    assert!(app.motion.module_fx.closed_header_tools.moving());
    assert_eq!(
        app.hover_at(point.0, point.1),
        Hover::Chrome(ChromeHover::NewTab)
    );
    hover(&mut app, point.0, point.1);
    assert!(!app.tabs.new_tab.contains(point.0, point.1));
    click(&mut app, (point.0 + 1.0, point.1));
    assert!(app.new_tab_shown());
}

fn center(r: Rect) -> (f32, f32) {
    (r.x + r.w * 0.5, r.y + r.h * 0.5)
}

#[test]
fn preview_buttons_are_square_and_select_their_own_mode() {
    let mut app = json_source();
    let group = app.layout.preview;
    let buttons = crate::layout::preview_segments(group);
    let modes = [
        PreviewMode::Source,
        PreviewMode::Split,
        PreviewMode::Preview,
    ];
    for (rect, mode) in buttons.into_iter().zip(modes) {
        assert!(rect.w > 0.0);
        assert_eq!(rect.w, rect.h);
        assert_eq!(center(rect).1, center(group).1);
        for x in [rect.x + 0.5, rect.right() - 0.5] {
            assert_eq!(
                app.hover_at(x, center(rect).1),
                Hover::Chrome(ChromeHover::Preview(mode))
            );
        }
    }
    for (index, name) in [(1, "split"), (2, "preview"), (0, "source")] {
        let (x, y) = center(crate::layout::preview_segments(app.layout.preview)[index]);
        hover(&mut app, x, y);
        let shifted = crate::layout::preview_segments(app.layout.preview)[index];
        click(&mut app, center(shifted));
        assert_eq!(app.editor.active().unwrap().preview_mode(), modes[index]);
        shoot(&mut app, &format!("preview-switch-{name}"));
    }
}

fn left_close(style: TabStyle) -> App {
    let mut app = clipped_tab(style);
    app.tabs.scroll += 10.0;
    paint_once(&mut app);
    app
}

fn close_rect(app: &App) -> Rect {
    app.hits.tabs.iter().find(|t| t.index == 1).unwrap().close
}

#[test]
fn clipped_close_right_edge_stays_reachable() {
    for style in [TabStyle::Pill, TabStyle::Joined] {
        let mut app = left_close(style);
        let id = app.editor.documents[1].id;
        let (x, y) = center(close_rect(&app));
        hover(&mut app, x, y);
        let edge = close_rect(&app).right() + 1.0;
        assert!(app.layout.sidebar_button.w > 0.0);
        assert_eq!(
            app.hover_at(edge, y),
            Hover::Chrome(ChromeHover::Tab(1, true))
        );
        hover(&mut app, edge, y);
        assert_eq!(app.pointer.hover, Hover::Chrome(ChromeHover::Tab(1, true)));
        click(&mut app, (edge, y));
        assert!(app.editor.document(id).is_none());
    }
}

#[test]
fn close_press_survives_sidebar_reveal_until_release() {
    for style in [TabStyle::Pill, TabStyle::Joined] {
        let mut app = left_close(style);
        let id = app.editor.documents[1].id;
        let rect = close_rect(&app);
        let pt = mid_transition(
            &mut app,
            rect,
            Hover::Chrome(ChromeHover::Tab(1, true)),
            103,
        );
        assert!(app.layout.sidebar_button.contains(pt.0, pt.1));
        assert_eq!(app.pointer.hover, Hover::Chrome(ChromeHover::Tab(1, true)));
        app.on_mouse_down(MouseButton::Left);
        // 按下时仍在动画中，松开时已完成让位。
        app.motion.module_fx.test_elapsed = None;
        app.motion.module_fx.closed_header_tools = Default::default();
        app.track_modules();
        paint_once(&mut app);
        assert!(!app.motion.module_fx.closed_header_tools.moving());
        app.on_mouse_up(MouseButton::Left);
        assert!(!app.sidebar_open());
        assert!(app.editor.document(id).is_none());
    }
}

#[test]
fn moving_away_after_pressing_close_cancels_the_click() {
    let mut app = left_close(TabStyle::Pill);
    let id = app.editor.documents[1].id;
    let rect = close_rect(&app);
    mid_transition(
        &mut app,
        rect,
        Hover::Chrome(ChromeHover::Tab(1, true)),
        103,
    );
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(app.pointer.close_pressed, Some(id));
    app.on_mouse_move(420.0, 200.0);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(app.editor.tab_count(), 12);
    assert!(app.pointer.close_pressed.is_none());
}
