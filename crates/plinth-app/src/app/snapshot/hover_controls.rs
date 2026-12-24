//! 悬停工具的原位快点与停留后操作。用事件循环的到期时间推进，无需等待真实时钟。

use super::*;
use crate::app::terminal::{HeaderHit, TermTab};

fn center(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

#[test]
fn folder_actions_do_not_replace_a_quick_click_on_the_name() {
    for target in [TreeRowAction::NewNote, TreeRowAction::More] {
        let root = sample_folder("hover-folder");
        let folder = root.join("A very long folder name that reaches the right edge");
        std::fs::create_dir_all(&folder).unwrap();
        let mut app = blank_app(false);
        app.panels.sidebar.legacy_chrome = false;
        app.open_path(&root);
        app.open_path(&root.join("short.rs"));
        paint(&mut app);
        let row = row_of(&app, "A very long");
        let (x, y) = tree_row_center(&app, row);
        app.on_mouse_move(x, y);
        settle_hover(&mut app);
        paint(&mut app);
        let rect = app.hits.tree_row_actions.rect_of(&(row, target)).unwrap();
        let pt = center(rect);
        let out = center(app.layout.editor);
        // 在下一帧前移出又进入。旧的命中矩形不能越过新一轮等待。
        app.on_mouse_move(out.0, out.1);
        app.on_mouse_move(pt.0, pt.1);
        assert_eq!(
            app.pointer.hover,
            Hover::Sidebar(SidebarHover::TreeRow(row))
        );
        paint(&mut app);
        assert_eq!(
            app.pointer.hover,
            Hover::Sidebar(SidebarHover::TreeRow(row))
        );
        let was_open = app.editor.workspace.as_ref().unwrap().rows()[row].expanded;
        click(&mut app, pt);
        assert!(app.panels.name_input.is_none() && app.overlays.context_menu.is_none());
        assert_ne!(
            app.editor.workspace.as_ref().unwrap().rows()[row].expanded,
            was_open
        );
        app.on_mouse_move(out.0, out.1);
        paint(&mut app);
        app.on_mouse_move(pt.0, pt.1);
        settle_hover(&mut app);
        paint(&mut app);
        assert_eq!(
            app.pointer.hover,
            Hover::Sidebar(SidebarHover::TreeRowAction(row, target))
        );
        click(&mut app, pt);
        match target {
            TreeRowAction::NewNote => assert!(app.panels.name_input.is_some()),
            TreeRowAction::More => assert!(app.overlays.context_menu.is_some()),
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[test]
fn vertical_terminal_first_click_selects_and_deliberate_close_still_works() {
    let mut app = blank_app(false);
    app.config.terminal_enabled = Some(true);
    app.config.terminal_vertical_tabs = Some(true);
    app.terminal.open = true;
    app.terminal.height = crate::app::terminal::DEFAULT_HEIGHT;
    app.relayout();
    let size = app.terminal_size();
    app.terminal.tabs = vec![TermTab::new(1, size), TermTab::new(2, size)];
    app.terminal.active = 1;
    paint(&mut app);
    let rect = |app: &App, hit| app.hits.terminal.rect_of(&hit).unwrap();
    let row = rect(&app, HeaderHit::Tab(0));
    let pt = (row.right() - 5.0, center(row).1);
    app.on_mouse_move(pt.0, pt.1);
    paint(&mut app);
    assert_eq!(
        app.pointer.hover,
        Hover::Terminal(TerminalHover::Header(HeaderHit::Tab(0)))
    );
    click(&mut app, pt);
    assert_eq!(app.terminal.tabs.len(), 2);
    assert_eq!(app.terminal.active, 0);
    settle_hover(&mut app);
    paint(&mut app);
    let close = rect(&app, HeaderHit::Close(0));
    assert!(close.contains(pt.0, pt.1));
    click(&mut app, center(close));
    assert_eq!(app.terminal.tabs.len(), 1);
    assert_eq!(app.terminal.tabs[0].id, 2);
}
