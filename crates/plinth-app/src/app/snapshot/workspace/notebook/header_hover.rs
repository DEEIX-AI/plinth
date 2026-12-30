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
    app.config.terminal_enabled = Some(true);
    hover(&mut app, 420.0, 200.0);
    assert_eq!(app.layout.terminal_button.w, 0.0);

    app
}

#[test]
fn split_preview_remains_reachable_after_terminal_reveal() {
    let mut app = json_source();
    follow_and_click(
        &mut app,
        Hover::Chrome(ChromeHover::Preview(PreviewMode::Split)),
        |app| crate::layout::preview_segments(app.layout.preview)[1],
    );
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

fn clipped_tab(style: TabStyle) -> App {
    scroll_to_close(overflowing_tabs(style))
}

fn scroll_to_close(mut app: App) -> App {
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
fn stationary_click_selects_split_during_terminal_reveal() {
    let mut app = json_source();
    let split = crate::layout::preview_segments(app.layout.preview)[1];
    let point = mid_transition(
        &mut app,
        split,
        Hover::Chrome(ChromeHover::Preview(PreviewMode::Split)),
        104,
    );
    assert!(app.motion.module_fx.terminal_hover.moving());
    let [_, split, preview] = crate::layout::preview_segments(app.layout.preview);
    assert!(preview.contains(point.0, point.1));
    assert!(app.shell_hovered(split, app.layout.top_bar));
    assert!(!app.shell_hovered(preview, app.layout.top_bar));
    click(&mut app, point);
    assert_eq!(
        app.editor.active().unwrap().preview_mode(),
        PreviewMode::Split
    );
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
fn moving_to_another_segment_during_reveal_selects_it() {
    let mut app = json_source();
    let split = crate::layout::preview_segments(app.layout.preview)[1];
    let point = mid_transition(
        &mut app,
        split,
        Hover::Chrome(ChromeHover::Preview(PreviewMode::Split)),
        104,
    );
    // 主动移向右侧的预览段，再回到原落点，不能恢复原先的分栏命中。
    app.on_mouse_move(point.0 + 8.0, point.1);
    assert_eq!(
        app.pointer.hover,
        Hover::Chrome(ChromeHover::Preview(PreviewMode::Preview))
    );
    click(&mut app, point);
    assert_eq!(
        app.editor.active().unwrap().preview_mode(),
        PreviewMode::Preview
    );
}

#[test]
fn finished_reveal_uses_current_button_at_rest() {
    let mut app = json_source();
    let split = crate::layout::preview_segments(app.layout.preview)[1];
    let point = mid_transition(
        &mut app,
        split,
        Hover::Chrome(ChromeHover::Preview(PreviewMode::Split)),
        200,
    );
    assert!(!app.motion.module_fx.terminal_hover.moving());
    assert_eq!(
        app.pointer.hover,
        Hover::Chrome(ChromeHover::Preview(PreviewMode::Preview))
    );
    click(&mut app, point);
    assert_eq!(
        app.editor.active().unwrap().preview_mode(),
        PreviewMode::Preview
    );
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

fn preview_tabs(name: &str) -> App {
    let mut app = preview_source(name);
    app.config.ui_tab_style = Some(TabStyle::Pill);
    for i in 1..12 {
        app.editor
            .new_empty_tab(&format!("Document-upload-and-review-{i}"));
    }
    app.activate_tab(0);
    hover(&mut app, 420.0, 200.0);
    app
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

#[test]
fn preview_segment_edges_keep_terminal_expanded_when_followed() {
    for (tabs_file, index, mode) in [
        (None, 1, PreviewMode::Split),
        (Some("data.json"), 0, PreviewMode::Source),
        (Some("page.html"), 0, PreviewMode::Source),
    ] {
        let mut app = match tabs_file {
            None => json_source(),
            Some(name) => preview_tabs(name),
        };
        let segment = |app: &App| crate::layout::preview_segments(app.layout.preview)[index];
        for _ in 0..3 {
            let (x, y) = center(segment(&app));
            hover(&mut app, x, y);
            let edge = segment(&app).x + 0.5;
            assert!(edge < x && app.layout.terminal_button.w > 0.0);
            assert_eq!(
                app.hover_at(edge, y),
                Hover::Chrome(ChromeHover::Preview(mode))
            );
            hover(&mut app, edge, y);
            assert_eq!(app.pointer.hover, Hover::Chrome(ChromeHover::Preview(mode)));
            assert!(app.layout.terminal_button.w > 0.0);
            hover(&mut app, 420.0, 200.0);
            assert_eq!(app.layout.terminal_button.w, 0.0);
        }
    }
}

fn left_close(app: App) -> App {
    let mut app = scroll_to_close(app);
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
        let mut app = left_close(overflowing_tabs(style));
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
        let mut app = left_close(overflowing_tabs(style));
        let id = app.editor.documents[1].id;
        press_through_sidebar_reveal(&mut app);
        assert!(app.editor.document(id).is_none());
    }
}

#[test]
fn unpin_press_survives_sidebar_reveal_until_release() {
    for style in [TabStyle::Pill, TabStyle::Joined] {
        let mut app = overflowing_tabs(style);
        let first = app.editor.documents[0].id;
        let second = app.editor.documents[1].id;
        app.set_tab_pinned(first, true);
        app.set_tab_pinned(second, true);
        let mut app = left_close(app);
        press_through_sidebar_reveal(&mut app);
        assert!(app.editor.document(first).unwrap().is_pinned());
        assert!(!app.editor.document(second).unwrap().is_pinned());
    }
}

fn press_through_sidebar_reveal(app: &mut App) {
    let rect = close_rect(app);
    let pt = mid_transition(app, rect, Hover::Chrome(ChromeHover::Tab(1, true)), 103);
    assert!(app.layout.sidebar_button.contains(pt.0, pt.1));
    assert_eq!(app.pointer.hover, Hover::Chrome(ChromeHover::Tab(1, true)));
    let id = app.editor.documents[1].id;
    let pinned = app.editor.documents[1].is_pinned();
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(app.editor.document(id).unwrap().is_pinned(), pinned);
    // 按下时仍在动画中，松开时已完成让位。
    app.motion.module_fx.test_elapsed = None;
    app.motion.module_fx.closed_header_tools = Default::default();
    app.track_modules();
    paint_once(app);
    assert!(!app.motion.module_fx.closed_header_tools.moving());
    app.on_mouse_up(MouseButton::Left);
    assert!(!app.sidebar_open());
}

#[test]
fn moving_away_after_pressing_close_cancels_the_click() {
    let mut app = left_close(overflowing_tabs(TabStyle::Pill));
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

#[test]
fn both_ends_of_preview_group_keep_their_action_during_reveal() {
    for (tabs_file, index, mode) in [
        (None, 2, PreviewMode::Preview),
        (Some("data.json"), 0, PreviewMode::Source),
        (Some("data.json"), 2, PreviewMode::Preview),
    ] {
        let mut app = match tabs_file {
            None => json_source(),
            Some(name) => preview_tabs(name),
        };
        if index == 0 {
            app.set_preview_mode(PreviewMode::Preview);
            paint_once(&mut app);
        }
        let rect = crate::layout::preview_segments(app.layout.preview)[index];
        let pt = mid_transition(
            &mut app,
            rect,
            Hover::Chrome(ChromeHover::Preview(mode)),
            105,
        );
        let shifted = crate::layout::preview_segments(app.layout.preview)[index];
        assert!(!shifted.contains(pt.0, pt.1));
        assert!(app.shell_hovered(shifted, app.layout.top_bar));
        assert_eq!(app.pointer.hover, Hover::Chrome(ChromeHover::Preview(mode)));
        click(&mut app, pt);
        assert_eq!(app.editor.active().unwrap().preview_mode(), mode);
        assert!(!app.terminal.open);
    }
}

#[test]
fn stationary_click_on_more_and_long_title_plus_during_terminal_reveal() {
    use crate::app::workspace::doc_chrome::DocActionButton;
    for plus in [false, true] {
        let (mut app, root) = note_app("header-long-title");
        let path = root.join(format!("{}.md", "W".repeat(155)));
        std::fs::write(&path, "# Test").unwrap();
        app.open_path(&path);
        app.set_sidebar(false);
        app.window.controls = false;
        app.config.terminal_enabled = Some(true);
        hover(&mut app, 420.0, 200.0);
        let (rect, target) = if plus {
            (app.tabs.new_tab, Hover::Chrome(ChromeHover::NewTab))
        } else {
            (
                app.layout.doc_actions,
                Hover::Chrome(ChromeHover::DocAction(DocActionButton::More)),
            )
        };
        let pt = mid_transition(&mut app, rect, target, 106);
        assert!(app.motion.module_fx.terminal_hover.moving());
        assert_eq!(app.pointer.hover, target);
        click(&mut app, pt);
        if plus {
            assert_eq!(app.editor.tab_count(), 2);
        } else {
            assert!(matches!(
                app.overlays.context_menu.as_ref().map(|m| &m.target),
                Some(MenuTarget::DocumentMore)
            ));
        }
        assert!(!app.terminal.open);
    }
}

#[test]
fn overflowing_plus_and_list_keep_distinct_targets_during_reveal() {
    for (list, edge) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut app = overflowing_tabs(TabStyle::Pill);
        app.config.terminal_enabled = Some(true);
        app.window.controls = false;
        hover(&mut app, 420.0, 200.0);
        let (rect, target) = if list {
            (app.tabs.list.unwrap(), Hover::Chrome(ChromeHover::TabList))
        } else {
            (app.tabs.new_tab, Hover::Chrome(ChromeHover::NewTab))
        };
        let pt = if edge {
            (rect.right() - 0.5, rect.y + rect.h * 0.5)
        } else {
            center(rect)
        };
        transition_at(&mut app, pt, target, 114);
        assert!(app.motion.module_fx.terminal_hover.moving());
        assert_eq!(app.pointer.hover, target);
        click(&mut app, pt);
        assert!(!app.terminal.open);
        if list {
            assert!(matches!(
                app.overlays.context_menu.as_ref().map(|m| &m.target),
                Some(MenuTarget::TabList)
            ));
        } else {
            assert_eq!(app.editor.tab_count(), 13);
        }
    }
}
