//! Linear 风格 Markdown 大纲的测试：仅对 Markdown 生效、默认极简刻度条、悬停浮出圆角卡片、
//! 固定停靠为无边框边栏而不挤压正文、点击跳转标题，以及窄屏自动回退为刻度条或边缘触发。

use web_time::{Duration, Instant};

use super::*;
use crate::app::{OutlineDisplay, OutlineTarget};
use crate::keymap::Action;

fn settle(app: &mut App) {
    settle_markdown(app, 8);
}

fn hit_rect(app: &App, target: OutlineTarget) -> Rect {
    app.hits
        .outline
        .rect_of(&target)
        .unwrap_or_else(|| panic!("missing outline hit target {target:?}"))
}

#[test]
fn outline_only_renders_for_markdown_files_with_headings() {
    let dir = sample_folder("outline-markdown-only");
    let py = dir.join("tool.py");
    let json = dir.join("data.json");
    let empty_md = dir.join("empty.md");
    let md = dir.join("note.md");
    std::fs::write(&py, "class Path:\n    def resolve(self):\n        pass\n").unwrap();
    std::fs::write(&json, "{\"a\": 1}\n").unwrap();
    std::fs::write(&empty_md, "Just a plain paragraph without headings.\n").unwrap();
    std::fs::write(
        &md,
        "# Top Heading\n\nIntro paragraph.\n\n## Sub Section\n\nBody.\n",
    )
    .unwrap();

    let mut app = app_with(&py, false);
    paint(&mut app);
    assert!(!app.markdown_outline_eligible());
    assert_eq!(app.panels.outline.display, OutlineDisplay::Hidden);
    assert!(app.panels.outline.items.is_empty());
    assert_eq!(app.layout.outline.w, 0.0);
    assert_eq!(app.layout.outline_rail.w, 0.0);

    app.open_path(&json);
    paint(&mut app);
    assert!(!app.markdown_outline_eligible());
    assert_eq!(app.panels.outline.display, OutlineDisplay::Hidden);
    assert_eq!(app.layout.outline.w, 0.0);
    assert_eq!(app.layout.outline_rail.w, 0.0);

    app.open_path(&empty_md);
    app.set_preview_mode(plinth_editor::PreviewMode::Preview);
    settle(&mut app);
    assert!(app.markdown_outline_eligible());
    assert_eq!(app.panels.outline.display, OutlineDisplay::Hidden);
    assert!(app.panels.outline.items.is_empty());
    assert_eq!(app.layout.outline.w, 0.0);
    assert_eq!(app.layout.outline_rail.w, 0.0);

    app.open_path(&md);
    app.set_preview_mode(plinth_editor::PreviewMode::Preview);
    settle(&mut app);
    assert!(app.markdown_outline_eligible());
    assert_eq!(app.panels.outline.display, OutlineDisplay::Ticks);
    assert_eq!(app.panels.outline.items.len(), 2);
    assert!(app.layout.outline_rail.w > 0.0);
    assert_eq!(app.layout.outline.w, 0.0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn outline_closes_at_one_heading_and_returns_on_undo() {
    let path = sample_folder("outline-threshold").join("note.md");
    std::fs::write(&path, "# Title\n\n## Section\n").unwrap();
    let mut app = app_with(&path, false);
    app.set_preview_mode(plinth_editor::PreviewMode::Source);
    app.panels.outline.pinned = true;
    app.show_outline();
    assert!(app.panels.outline.popover_forced);

    let refresh = |app: &mut App| {
        if let Some(due) = app.sync_outline(Instant::now()) {
            app.sync_outline(due);
        }
    };
    app.select(0, 2);
    app.run(Command::Insert(" ".into()));
    refresh(&mut app);
    assert_eq!(app.panels.outline.items.len(), 1);
    assert_eq!(app.panels.outline.display, OutlineDisplay::Hidden);
    assert!(!app.panels.outline.popover_open);
    assert!(!app.desktop_menu_state(Action::ShowOutline).enabled);
    app.show_outline();
    assert_eq!(app.focus, Focus::Editor);
    assert!(app.panels.outline.pinned);

    app.run(Command::Undo);
    refresh(&mut app);
    assert!(app.outline_view_available());
    app.show_outline();
    assert_eq!(app.panels.outline.display, OutlineDisplay::Popover);
}

#[test]
fn markdown_outline_hover_popover_pin_dock_jump_and_responsive_fallback() {
    let dir = sample_folder("outline-linear-flow");
    let md = dir.join("guide.md");
    std::fs::write(
        &md,
        "# Overview\n\nParagraph 1.\n\n## Details\n\nParagraph 2.\n\n### Deep Dive\n\nParagraph 3.\n",
    )
    .unwrap();

    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_path(&md);
    app.set_preview_mode(plinth_editor::PreviewMode::Preview);
    settle(&mut app);

    assert_eq!(app.panels.outline.display, OutlineDisplay::Ticks);
    assert!(!app.panels.outline.pinned);
    assert!(app.panels.outline.can_dock);
    let editor_before = (app.layout.editor.x, app.layout.editor.w);

    // 1. 悬停左侧刻度线，浮出圆角目录卡片（不挤压正文宽度）。
    let rail = app.layout.outline_rail;
    assert!(rail.w > 0.0);
    app.on_mouse_move(rail.x + rail.w * 0.5, rail.y + rail.h * 0.5);
    settle_hover(&mut app);
    app.panels.outline.popover_motion = None;
    paint(&mut app);
    assert_eq!(app.panels.outline.display, OutlineDisplay::Popover);
    assert!(app.layout.outline.w > 0.0);
    assert_eq!((app.layout.editor.x, app.layout.editor.w), editor_before);

    // 2. 点击右上角固定按钮，切换为无边框停靠模式，正文位置仍然不动。
    let pin = hit_rect(&app, OutlineTarget::Pin);
    click(&mut app, (pin.x + pin.w * 0.5, pin.y + pin.h * 0.5));
    paint(&mut app);
    assert!(app.panels.outline.pinned);
    assert_eq!(app.panels.outline.display, OutlineDisplay::Docked);
    assert!(app.layout.outline.w > 0.0);
    assert_eq!((app.layout.editor.x, app.layout.editor.w), editor_before);

    // 3. 点击标题行跳转到对应标题位置。
    let row1 = hit_rect(&app, OutlineTarget::Row(1));
    click(&mut app, (row1.x + row1.w * 0.5, row1.y + row1.h * 0.5));
    settle(&mut app);
    assert_eq!(app.focus, Focus::Editor);
    let doc = app.editor.active().unwrap();
    assert!(doc.text().pos_to_line_col(doc.selection.head).0 >= 4);

    // 4. 窄屏下自动回退为刻度线或边缘触发，不遮挡正文。
    app.frame.renderer =
        Some(Renderer::offscreen(760.0, 700.0, SCALE, app.palette.frame_bg, None, None).unwrap());
    app.relayout();
    paint(&mut app);
    assert!(!app.panels.outline.can_dock);
    assert_ne!(app.panels.outline.display, OutlineDisplay::Docked);

    // 5. 恢复宽屏自动还原停靠；取消固定并在鼠标离开延迟后收回到刻度线。
    app.frame.renderer =
        Some(Renderer::offscreen(1280.0, 820.0, SCALE, app.palette.frame_bg, None, None).unwrap());
    app.relayout();
    paint(&mut app);
    assert_eq!(app.panels.outline.display, OutlineDisplay::Docked);

    app.on_mouse_move(
        app.layout.outline.x + app.layout.outline.w * 0.5,
        app.layout.outline.y + 16.0,
    );
    paint(&mut app);
    let unpin = hit_rect(&app, OutlineTarget::Pin);
    click(&mut app, (unpin.x + unpin.w * 0.5, unpin.y + unpin.h * 0.5));
    paint(&mut app);
    assert!(!app.panels.outline.pinned);
    assert_eq!(app.panels.outline.display, OutlineDisplay::Popover);

    // 鼠标移入正文区域并等待 leave_at 到期后平滑收起回刻度线。
    app.on_mouse_move(
        app.layout.editor.right() - 40.0,
        app.layout.editor.y + 120.0,
    );
    let _ = app.outline_hover_tick(Instant::now() + Duration::from_millis(200));
    app.panels.outline.popover_motion = None;
    paint(&mut app);
    assert_eq!(app.panels.outline.display, OutlineDisplay::Ticks);

    // 6. 快捷键 ShowOutline 在宽屏切换固定停靠。
    app.run_action(Action::ShowOutline);
    paint(&mut app);
    assert!(app.panels.outline.pinned);
    assert_eq!(app.panels.outline.display, OutlineDisplay::Docked);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn narrow_edge_only_outline_trigger_matches_card_y_and_hides_pin() {
    let dir = sample_folder("outline-narrow-edge");
    let md = dir.join("guide.md");
    let filler = "Paragraph filler line.\n\n".repeat(16);
    std::fs::write(
        &md,
        format!("# Overview\n\n## Details\n\n{filler}Bottom paragraph.\n"),
    )
    .unwrap();

    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_path(&md);
    app.set_preview_mode(plinth_editor::PreviewMode::Preview);
    app.panels.outline.pinned = true;
    app.frame.renderer =
        Some(Renderer::offscreen(500.0, 800.0, SCALE, app.palette.frame_bg, None, None).unwrap());
    app.relayout();
    settle(&mut app);

    assert!(!app.panels.outline.can_dock);
    assert_eq!(app.panels.outline.display, OutlineDisplay::EdgeOnly);
    let rail = app.layout.outline_rail;
    let bar_x_before = app
        .preview
        .markdown
        .blocks
        .hits
        .last()
        .map(|h| h.bar_x)
        .expect("block hits");

    // 1. Hovering below the card's vertical range near the left edge must NOT open the outline.
    app.on_mouse_move(rail.x + 4.0, rail.bottom() + 60.0);
    paint(&mut app);
    assert_eq!(app.panels.outline.display, OutlineDisplay::EdgeOnly);
    assert!(!app.panels.outline.popover_open);

    // 2. Hovering within edge_rail opens the popover without Pin and without shifting bar_x.
    app.on_mouse_move(rail.x + 4.0, rail.y + 16.0);
    settle_hover(&mut app);
    app.panels.outline.popover_motion = None;
    paint(&mut app);
    assert_eq!(app.panels.outline.display, OutlineDisplay::Popover);
    assert!(app.panels.outline.popover_open);
    assert!(
        app.hits.outline.rect_of(&OutlineTarget::Pin).is_none(),
        "Pin button must stay hidden when outline cannot dock"
    );
    let bar_x_after = app
        .preview
        .markdown
        .blocks
        .hits
        .last()
        .map(|h| h.bar_x)
        .expect("block hits");
    assert_eq!(bar_x_before, bar_x_after);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn narrow_split_pane_source_mode_and_base_view_never_overlap_content_with_outline() {
    let dir = sample_folder("outline-no-overlap");
    let md = dir.join("01-安装与平台支持.md");
    std::fs::write(
        &md,
        "# 安装与平台支持\n\n## Windows\n\n正文内容。\n\n## macOS\n\n更多说明。\n",
    )
    .unwrap();
    let base = dir.join("tasks.base");
    std::fs::write(
        &base,
        "views:\n  - type: table\n    name: 值班表\n    order:\n      - file.name\n",
    )
    .unwrap();

    // 1. 约 1060 点宽窗口 + 侧栏展开 + 左右平分：两侧窗格均降级为 EdgeOnly（不绘制刻度或按钮），不压标题首字。
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_path(&md);
    app.set_preview_mode(plinth_editor::PreviewMode::Preview);
    app.set_sidebar(true);
    app.panels.sidebar.motion = None;
    app.frame.renderer =
        Some(Renderer::offscreen(1060.0, 720.0, SCALE, app.palette.frame_bg, None, None).unwrap());
    app.run_action(Action::SplitRight);
    app.relayout();
    settle(&mut app);
    assert_eq!(app.panes.rects.len(), 2);
    for pane in app.panes.rects.clone() {
        app.focus_pane(pane.id);
        app.relayout();
        settle(&mut app);
        assert_eq!(
            app.panels.outline.display,
            OutlineDisplay::EdgeOnly,
            "narrow split pane should not render visible outline controls over heading"
        );
        assert!(!app.panels.outline.ticks_visible);
        assert_eq!(app.panels.outline.visual_rect.w, 0.0);
    }

    // 窄分屏悬停边缘唤出大纲浮层动画期间也不得闪绘刻度线。
    let rail = app.layout.outline_rail;
    app.on_mouse_move(rail.x + 4.0, rail.y + 16.0);
    settle_hover(&mut app);
    paint(&mut app);
    assert_eq!(app.panels.outline.display, OutlineDisplay::Popover);
    assert!(
        !app.panels.outline.ticks_visible,
        "EdgeOnly popover transition must not draw ticks in narrow split pane"
    );
    app.panels.outline.popover_open = false;
    app.panels.outline.popover_motion = None;

    // 2. 取消分屏并切到宽屏：显示刻度线时，最右侧刻度与正文列左缘之间至少保留 16 px 留白。
    app.run_action(Action::Unsplit);
    app.frame.renderer =
        Some(Renderer::offscreen(1200.0, 720.0, SCALE, app.palette.frame_bg, None, None).unwrap());
    app.relayout();
    settle(&mut app);
    assert_eq!(app.panels.outline.display, OutlineDisplay::Ticks);
    assert!(app.panels.outline.ticks_visible);
    let col = app.markdown_column(app.layout.editor);
    let tick_right = app.layout.outline_rail.x + 16.0 + 16.0;
    assert!(
        tick_right <= col.left - 16.0,
        "outline ticks right={tick_right} should stay well clear of heading left={}",
        col.left
    );

    // 3. 源码模式下大纲默认隐藏，绝不压住左侧行号区。
    app.set_preview_mode(plinth_editor::PreviewMode::Source);
    app.relayout();
    settle(&mut app);
    assert_eq!(app.panels.outline.display, OutlineDisplay::Hidden);
    assert_eq!(app.layout.outline_rail.w, 0.0);

    // 4. 独立打开 `.base` 视图（侧栏展开与收起两种状态）：大纲完全隐藏，绝不压住「值班表」视图名。
    app.open_path(&base);
    for sidebar_open in [true, false] {
        app.set_sidebar(sidebar_open);
        app.panels.sidebar.motion = None;
        app.panels.outline.pinned = false;
        app.relayout();
        paint(&mut app);
        assert!(!app.markdown_outline_eligible());
        assert_eq!(app.panels.outline.display, OutlineDisplay::Hidden);
        assert_eq!(app.layout.outline, Rect::default());
        assert_eq!(app.layout.outline_rail, Rect::default());
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn crossing_the_rail_does_not_capture_a_checkbox_click() {
    let dir = sample_folder("hover-outline");
    let path = dir.join("guide.md");
    let mut text = String::from("# Title\n\n## Details\n\n- [ ] Confirm\n\n");
    for i in 1..20 {
        text.push_str(&format!("## Section {i}\n\n"));
    }
    std::fs::write(&path, text).unwrap();
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.frame.renderer =
        Some(Renderer::offscreen(1100.0, 650.0, SCALE, app.palette.frame_bg, None, None).unwrap());
    app.open_path(&dir);
    app.open_path(&path);
    app.set_preview_mode(plinth_editor::PreviewMode::Preview);
    settle(&mut app);
    let rail = app.layout.outline_rail;
    let (x, y) = (rail.x + rail.w / 2.0, rail.y + rail.h / 2.0);
    let check = app.hits.markdown_links[0].0;
    let pt = (check.x + check.w / 2.0, check.y + check.h / 2.0);
    assert!(
        app.outline_popover_rect().contains(pt.0, pt.1),
        "{:?} {pt:?}",
        app.outline_popover_rect()
    );
    app.on_mouse_move(x, y);
    paint(&mut app);
    assert!(!app.panels.outline.popover_open);
    app.on_mouse_move(pt.0, pt.1);
    settle_hover(&mut app);
    paint(&mut app);
    assert!(!app.panels.outline.popover_open);
    click(&mut app, pt);
    assert!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string()
            .contains("[x]")
    );
    settle(&mut app);
    app.on_mouse_move(x, y);
    settle_hover(&mut app);
    assert!(app.panels.outline.popover_open);

    // 在刻度上停留到卡片刚出现，点到仍在滑动的标题也不能跳转或触发下方的控件。
    use crate::app::animation::{Clock, POPUP_IN};
    app.panels.outline.popover_motion = Some((0.0, Clock::stopped(POPUP_IN, POPUP_IN / 2)));
    paint(&mut app);
    let row = hit_rect(&app, OutlineTarget::Row(4));
    let pos = (row.x + 6.0, row.y + 1.0);
    let head = app.editor.active().unwrap().selection.head;
    click(&mut app, pos);
    assert_eq!(app.editor.active().unwrap().selection.head, head);
    assert!(!matches!(
        app.pointer.hover,
        Hover::Sidebar(SidebarHover::Outline(_))
    ));

    // 滑出时正文的任务框已经重新进入布局，但仍被卡片遮住。
    app.dismiss_outline_popover();
    app.panels.outline.popover_motion = Some((1.0, Clock::stopped(POPUP_IN, POPUP_IN / 2)));
    app.relayout();
    paint(&mut app);
    assert!(app.hits.markdown_links[0].0.contains(pt.0, pt.1));
    let revision = app.editor.active().unwrap().revision;
    click(&mut app, pt);
    assert_eq!(app.editor.active().unwrap().revision, revision);

    app.panels.outline.popover_motion = None;
    paint(&mut app);
    app.on_mouse_move(x, y);
    settle_hover(&mut app);
    paint(&mut app);
    assert_eq!(
        app.hover_at(pos.0, pos.1),
        Hover::Sidebar(SidebarHover::Outline(OutlineTarget::Row(4)))
    );
    click(&mut app, pos);
    assert_ne!(app.editor.active().unwrap().selection.head, head);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn scroll_pacing_outline_tracks_viewport_and_keeps_keyboard_selection() {
    let dir = sample_folder("outline-scroll-pacing");
    let path = dir.join("headings.md");
    let mut text = String::from("Intro[^a]\n\n[^a]: footnote\n\n");
    let mut headings = Vec::new();
    for i in 0..120 {
        headings.push(text.len());
        text.push_str(&format!("## 第 {i} 节\n\nBody text.\n\n"));
    }
    std::fs::write(&path, text).unwrap();
    let mut app = app_with(&path, false);
    app.set_preview_mode(plinth_editor::PreviewMode::Preview);
    settle(&mut app);
    assert_eq!(app.panels.outline.items.len(), headings.len());
    let max = app.preview.markdown.max_scroll();
    assert!(max > 0.0);
    for y in [0.0, max * 0.25, max * 0.9, max, max * 0.5, 0.0] {
        app.scroll_markdown_to(y);
        paint(&mut app);
        let md = &app.preview.markdown;
        let laid = md.session.layout.as_ref().unwrap();
        let probe = md.scroll()
            + if md.scroll() >= md.max_scroll() - 1.0 {
                md.area.h * 0.5
            } else {
                24.0
            };
        let expected = headings
            .iter()
            .take_while(|&&byte| laid.content_y(laid.source_top(byte).unwrap()).max(0.0) <= probe)
            .count()
            .saturating_sub(1);
        assert_eq!(app.outline_current(), Some(expected));
    }
    app.panels.outline.selected = Some(17);
    assert_eq!(app.outline_highlight(), Some(17));
    app.set_preview_mode(plinth_editor::PreviewMode::Source);
    settle(&mut app);
    assert_eq!(app.outline_current(), Some(0));
}

#[test]
fn fullscreen_diagram_viewer_hides_outline_and_blocks_hover() {
    let dir = sample_folder("viewer-outline-zorder");
    let path = dir.join("doc.md");
    let mut text = String::from("# Title\n\n```mermaid\nflowchart LR\n  A --> B\n```\n\n");
    for i in 1..20 {
        text.push_str(&format!("## Section {i}\n\n"));
    }
    std::fs::write(&path, text).unwrap();
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_path(&path);
    app.set_preview_mode(plinth_editor::PreviewMode::Preview);

    // 1. Docked outline hides while viewer is open and restores after closing.
    app.panels.outline.pinned = true;
    settle(&mut app);
    paint(&mut app);
    assert_eq!(app.panels.outline.display, OutlineDisplay::Docked);
    assert!(!app.hits.outline.is_empty());

    app.hits.markdown_expand = Some("flowchart LR\n  A --> B\n".into());
    app.open_diagram_view();
    paint(&mut app);
    assert!(app.hits.outline.is_empty());
    assert!(!app.outline_shown());
    let dock = app.layout.outline;
    assert!(!matches!(
        app.hover_at(dock.x + 12.0, dock.y + 12.0),
        Hover::Sidebar(SidebarHover::Outline(_))
    ));
    app.on_mouse_move(dock.x + 12.0, dock.y + 12.0);
    settle_hover(&mut app);
    assert!(!app.panels.outline.dock_hovered);

    app.close_diagram_view();
    paint(&mut app);
    assert_eq!(app.panels.outline.display, OutlineDisplay::Docked);
    assert!(app.outline_shown());
    assert!(!app.hits.outline.is_empty());

    // 2. Popover outline closes on open and cannot be awakened from the rail while viewer is open.
    app.panels.outline.pinned = false;
    settle(&mut app);
    paint(&mut app);
    assert_eq!(app.panels.outline.display, OutlineDisplay::Ticks);
    let rail = app.layout.outline_rail;
    let (rx, ry) = (rail.x + rail.w / 2.0, rail.y + rail.h / 2.0);
    app.on_mouse_move(rx, ry);
    settle_hover(&mut app);
    app.panels.outline.popover_motion = None;
    paint(&mut app);
    assert!(app.panels.outline.popover_open);

    app.hits.markdown_expand = Some("flowchart LR\n  A --> B\n".into());
    app.open_diagram_view();
    assert!(!app.panels.outline.popover_open);
    app.panels.outline.popover_motion = None;
    paint(&mut app);
    assert!(app.hits.outline.is_empty());
    app.on_mouse_move(rx, ry);
    settle_hover(&mut app);
    paint(&mut app);
    assert!(!app.panels.outline.popover_open);
    assert!(app.hits.outline.is_empty());

    app.close_diagram_view();
    paint(&mut app);
    app.on_mouse_move(rx, ry);
    settle_hover(&mut app);
    app.panels.outline.popover_motion = None;
    paint(&mut app);
    assert!(app.panels.outline.popover_open);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn outline_and_live_preview_agree_after_a_shorter_fence_example() {
    use plinth_preview::markdown::Block;

    let dir = sample_folder("outline-fenced-example");
    let path = dir.join("guide.md");
    let source = "# Guide\n\n````markdown\n```\n# Example\n````\n\n### Setup\n\n```powershell\n# Comment\n```\n";
    std::fs::write(&path, source).unwrap();
    let mut app = app_with(&path, false);
    app.set_preview_mode(plinth_editor::PreviewMode::Preview);
    settle(&mut app);

    let parsed = app.preview.markdown.session.parsed.as_ref().unwrap();
    let headings: Vec<_> = parsed
        .blocks
        .iter()
        .filter_map(|block| match block {
            Block::Heading(level, title) => Some((*level, title.text.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(headings, [(1, "Guide"), (3, "Setup")]);
    let outline: Vec<_> = app
        .panels
        .outline
        .items
        .iter()
        .map(|item| (item.heading, item.name.as_str()))
        .collect();
    assert_eq!(outline, headings);
    std::fs::remove_dir_all(dir).unwrap();
}
