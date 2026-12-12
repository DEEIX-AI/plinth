//! 验证悬浮标签（HoverTip）的热切换状态机、精简状态感知文案与反色带箭头样式。

use super::*;

#[test]
fn tooltip_switches_immediately_when_warm_and_resets_after_cooldown_or_click() {
    use std::time::Duration;

    let (mut app, root) = note_app("tooltip-warm-handoff");
    paint(&mut app);

    let (files_tab, search, outline) = {
        let nav = &app.panels.sidebar.navigation;
        (nav.files_tab, nav.search, nav.outline)
    };
    let center_of = |r: Rect| (r.x + r.w / 2.0, r.y + r.h / 2.0);

    // 首次冷悬停在「文件」上：未满延迟不立即显示。
    let files_pt = center_of(files_tab);
    app.on_mouse_move(files_pt.0, files_pt.1);
    assert!(app.pointer.hover.has_tooltip());
    assert!(!app.overlays.tooltip.shown);

    // 模拟已满停留延迟并绘制出当前提示。
    app.overlays.tooltip.since =
        Some(Instant::now() - TOOLTIP_DELAY - crate::app::animation::TOOLTIP_FADE);
    app.overlays.tooltip.shown = true;
    paint(&mut app);

    // 直接滑到「搜索」按钮：立即可见且不透明度直接为 1.0，无需等待延迟。
    let search_pt = center_of(search);
    app.on_mouse_move(search_pt.0, search_pt.1);
    assert!(app.overlays.tooltip.shown);
    assert_eq!(app.tooltip_opacity(), 1.0);
    assert_eq!(
        crate::view::tests::tooltip(&app).map(|(_, s)| s),
        Some("搜索".to_owned())
    );

    // 移过相邻按钮间短暂空白再进入「大纲」（处于热切换窗口内）：依然立即展示。
    app.on_mouse_move(search.right() + 1.0, search.y + 1.0);
    assert!(!app.overlays.tooltip.shown);
    assert!(app.overlays.tooltip.warm_until.is_some());
    let outline_pt = center_of(outline);
    app.on_mouse_move(outline_pt.0, outline_pt.1);
    assert!(app.overlays.tooltip.shown);
    assert_eq!(app.tooltip_opacity(), 1.0);
    assert_eq!(
        crate::view::tests::tooltip(&app).map(|(_, s)| s),
        Some("大纲".to_owned())
    );

    // 离开并超过热切换宽限期后，再移入按钮重新冷启动延迟。
    app.on_mouse_move(app.layout.editor.x + 40.0, app.layout.editor.y + 80.0);
    app.overlays.tooltip.warm_until =
        Some(Instant::now() - crate::theme::TOOLTIP_WARM_WINDOW - Duration::from_millis(20));
    app.on_mouse_move(files_pt.0, files_pt.1);
    assert!(!app.overlays.tooltip.shown);

    // 点击任何位置也会立即收起提示并清掉热切换状态。
    app.overlays.tooltip.since =
        Some(Instant::now() - TOOLTIP_DELAY - crate::app::animation::TOOLTIP_FADE);
    app.overlays.tooltip.shown = true;
    app.on_mouse_down(winit::event::MouseButton::Left);
    app.on_mouse_up(winit::event::MouseButton::Left);
    assert!(!app.overlays.tooltip.shown);
    assert_eq!(app.overlays.tooltip.warm_until, None);

    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn tooltip_uses_concise_stateful_labels_and_inverted_tag_with_arrow() {
    use crate::app::workspace::SidebarFileMode;

    let (mut app, root) = note_app("tooltip-inverted-tag");
    paint(&mut app);

    // 1. 状态感知的白话标签（无快捷键拼接 `\t`）。
    let (
        files_tab,
        search,
        outline,
        new_note,
        new_folder,
        tree_menu,
        view_mode,
        collapse_all,
        settings,
    ) = {
        let nav = &app.panels.sidebar.navigation;
        (
            nav.files_tab,
            nav.search,
            nav.outline,
            nav.new_note,
            nav.new_folder,
            nav.tree_menu,
            nav.view_mode,
            nav.collapse_all,
            nav.settings,
        )
    };
    let check_tip = |app: &mut App, rect: Rect, expected: &str| {
        app.on_mouse_move(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        let (_, text) = crate::view::tests::tooltip(app).unwrap();
        assert!(!text.contains('\t'), "unexpected shortcut tab in {text:?}");
        assert_eq!(text, expected);
    };
    check_tip(&mut app, files_tab, "文件");
    check_tip(&mut app, search, "搜索");
    check_tip(&mut app, outline, "大纲");
    check_tip(&mut app, new_note, "新建笔记");
    check_tip(&mut app, new_folder, "新建文件夹");
    check_tip(&mut app, tree_menu, "排序");
    check_tip(&mut app, view_mode, "平铺");
    check_tip(&mut app, collapse_all, "全部展开");
    check_tip(&mut app, settings, "设置");

    app.toggle_tree_expand_all();
    check_tip(&mut app, collapse_all, "全部收起");
    app.toggle_tree_expand_all();
    check_tip(&mut app, collapse_all, "全部展开");

    app.panels.sidebar.file_mode = SidebarFileMode::FlatList;
    check_tip(&mut app, view_mode, "树形");

    // 侧栏展开/收起按钮随状态切换「收起」/「展开」。
    let sb = app.layout.sidebar_button;
    app.on_mouse_move(sb.x + sb.w / 2.0, sb.y + sb.h / 2.0);
    app.overlays.tooltip.since =
        Some(Instant::now() - TOOLTIP_DELAY - crate::app::animation::TOOLTIP_FADE);
    app.overlays.tooltip.shown = true;
    paint(&mut app);
    assert_eq!(
        app.overlays
            .tooltip
            .last
            .borrow()
            .as_ref()
            .map(|(_, l, _)| l.as_str()),
        Some("收起")
    );
    app.set_sidebar(false);
    paint(&mut app);
    let sb = app.layout.sidebar_button;
    app.on_mouse_move(sb.x + sb.w / 2.0, sb.y + sb.h / 2.0);
    app.overlays.tooltip.since =
        Some(Instant::now() - TOOLTIP_DELAY - crate::app::animation::TOOLTIP_FADE);
    app.overlays.tooltip.shown = true;
    paint(&mut app);
    assert_eq!(
        app.overlays
            .tooltip
            .last
            .borrow()
            .as_ref()
            .map(|(_, l, _)| l.as_str()),
        Some("展开")
    );

    // 2. 浅色与深色主题下的反色背景与指向三角箭头像素断言。
    app.set_sidebar(true);
    paint(&mut app);
    let target = app.panels.sidebar.navigation.search;
    let cx = target.x + target.w / 2.0;
    let cy = target.y + target.h / 2.0;
    for (dark, expected_rgb) in [
        (false, (0x1E_u32, 0x1F_u32, 0x23_u32)),
        (true, (0xF2, 0xF3, 0xF5)),
    ] {
        app.select_theme(dark);
        paint(&mut app);
        app.on_mouse_move(cx, cy);
        app.overlays.tooltip.since =
            Some(Instant::now() - TOOLTIP_DELAY - crate::app::animation::TOOLTIP_FADE);
        app.overlays.tooltip.shown = true;
        paint(&mut app);

        let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
        let px = |x: f32, y: f32| {
            let ix = (x * SCALE).round() as u32;
            let iy = (y * SCALE).round() as u32;
            let p = image.pixels[(iy * image.width + ix) as usize];
            ((p >> 16) & 0xff, (p >> 8) & 0xff, p & 0xff)
        };
        // 箭头顶端落在按钮底边下方 gap + 2px 处，正对按钮中心。
        let arrow_probe = px(cx, target.bottom() + 5.5);
        assert_eq!(
            arrow_probe, expected_rgb,
            "arrow pointer missing inverted fill (dark={dark})"
        );
        // 标签本体底内边距带（无文字区域）应严格等于反色背景。
        let tag_probe = px(cx, target.bottom() + 9.0);
        assert_eq!(
            tag_probe, expected_rgb,
            "tag body missing inverted fill (dark={dark})"
        );
    }

    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}
