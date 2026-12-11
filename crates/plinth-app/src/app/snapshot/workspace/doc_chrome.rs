//! 浮动文档操作胶囊（`BIU` · `ⓘ` · `⋮`）、信息弹出卡、底部格式栏、无抬升悬停与独立文档窗口测试。

use crate::app::input::context_menu::{MenuCommand, MenuTarget};
use crate::app::workspace::doc_chrome::{DocPopoverTab, FormatTool};
use crate::app::workspace::library::{Grid, LibraryTarget};
use crate::keymap::Action;
use crate::plinth::Request;

use super::*;

fn center(rect: Rect) -> (f32, f32) {
    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

fn writing_app(file: &Path) -> App {
    let mut app = app_with(file, false);
    app.panels.sidebar.legacy_chrome = false;
    app.relayout();
    app
}

#[test]
fn library_file_card_has_no_hover_lift_and_hides_doc_actions() {
    let dir = sample_folder("doc-chrome-library");
    let note = dir.join("alpha.md");
    std::fs::write(&note, "# Alpha\n\nBody\n").unwrap();
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_path(&dir);
    paint(&mut app);

    assert!(app.library_shown());
    assert_eq!(app.layout.doc_actions, Rect::default());

    let (idx, card_rect) = app
        .hits
        .library
        .iter()
        .find_map(|(r, t)| match *t {
            LibraryTarget::Card(i) if !app.library.cards[i].is_folder() => Some((i, *r)),
            _ => None,
        })
        .expect("file card hit rect");

    let grid = Grid::new(app.layout.editor, &app.library.cards);
    let base = grid.card(idx, app.library.scroll, false);
    assert_eq!(card_rect.y, base.y);

    // 悬停非文件夹卡片后再次重绘，Y 坐标保持静止、不上移。
    app.on_mouse_move(
        card_rect.x + card_rect.w / 2.0,
        card_rect.y + card_rect.h / 2.0,
    );
    app.track_library_motion();
    paint(&mut app);
    let after = app
        .hits
        .library
        .iter()
        .find_map(|(r, t)| (*t == LibraryTarget::Card(idx)).then_some(*r))
        .unwrap();
    assert_eq!(after.y, base.y);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn doc_actions_popover_tabs_and_bottom_format_bar_work() {
    let dir = sample_folder("doc-chrome-popover");
    let file = dir.join("note.md");
    std::fs::write(
        &file,
        "# Heading One\n\nFirst paragraph here.\n\n## Heading Two\n\nSecond paragraph.\n",
    )
    .unwrap();
    let mut app = writing_app(&file);
    if app.panels.sidebar.visible {
        app.toggle_sidebar();
    }
    paint(&mut app);

    assert!(app.layout.doc_actions.w > 0.0);
    let [fmt_btn, info_btn, more_btn] = app.doc_action_rects().map(|(r, _)| r);
    assert!(fmt_btn.right() < info_btn.x);
    assert!(info_btn.right() < more_btn.x);

    // 1. 点击 `ⓘ` 展开浮动信息卡，统计卡片字段完整。
    click(&mut app, center(info_btn));
    paint(&mut app);
    assert!(app.panels.doc_chrome.info_open);
    assert!(!app.desktop_menu_state(Action::ToggleDocumentInfo).hidden);
    assert!(app.desktop_menu_state(Action::ToggleDocumentInfo).checked);
    assert_eq!(app.panels.doc_chrome.info_tab, DocPopoverTab::Stats);
    assert_eq!(app.hits.doc_popover_tabs.len(), DocPopoverTab::ALL.len());

    let stats = app.document_stats().expect("stats for active markdown");
    assert!(stats.words >= 8);
    assert_eq!(stats.paragraphs, 4);
    assert!(stats.chars > 0);
    assert_eq!(stats.read_minutes, 1);
    assert!(stats.modified.is_some());
    assert!(stats.created.is_some());

    // 2. 切到「大纲」：左侧栏关闭时仍可同步标题并支持点击跳转。
    let outline_tab = app
        .hits
        .doc_popover_tabs
        .iter()
        .find(|(_, t)| *t == DocPopoverTab::Outline)
        .unwrap()
        .0;
    click(&mut app, center(outline_tab));
    paint(&mut app);
    assert_eq!(app.panels.doc_chrome.info_tab, DocPopoverTab::Outline);
    assert_eq!(app.panels.outline.items.len(), 2);
    assert_eq!(app.hits.doc_popover_outline.len(), 2);

    let second = app.hits.doc_popover_outline[1].0;
    click(&mut app, center(second));
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().pos_to_line_col(doc.selection.head).0, 4);

    // 3. 切到「反向链接」占位标签页，点卡片外空白自动关闭信息卡。
    let backlinks_tab = app
        .hits
        .doc_popover_tabs
        .iter()
        .find(|(_, t)| *t == DocPopoverTab::Backlinks)
        .unwrap()
        .0;
    click(&mut app, center(backlinks_tab));
    paint(&mut app);
    assert_eq!(app.panels.doc_chrome.info_tab, DocPopoverTab::Backlinks);

    let outside = (app.layout.editor.x + 24.0, app.layout.editor.y + 40.0);
    click(&mut app, outside);
    paint(&mut app);
    assert!(!app.panels.doc_chrome.info_open);
    assert!(!app.desktop_menu_state(Action::ToggleDocumentInfo).checked);

    // 4. 点击 `BIU` 展开底部浮动格式栏，点击工具按钮生效。
    click(&mut app, center(fmt_btn));
    paint(&mut app);
    assert!(app.panels.doc_chrome.format_bar_open);
    assert_eq!(app.hits.doc_format_tools.len(), FormatTool::ALL.len());
    let bold_btn = app
        .hits
        .doc_format_tools
        .iter()
        .find(|(_, tool)| *tool == FormatTool::Bold)
        .unwrap()
        .0;
    app.run(plinth_editor::Command::Insert("word".into()));
    app.run(plinth_editor::Command::SelectAll);
    click(&mut app, center(bold_btn));
    let text = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string();
    assert!(text.contains("**"));

    // 5. 点击 `⋮` 弹出文档更多操作下拉菜单。
    click(&mut app, center(more_btn));
    let menu = app
        .overlays
        .context_menu
        .as_ref()
        .expect("document more menu should open");
    assert_eq!(menu.target, MenuTarget::DocumentMore);
    assert!(menu.entries.iter().any(|e| matches!(
        e,
        crate::app::input::context_menu::MenuEntry::Item(MenuCommand::OpenInStandaloneWindow, true)
    )));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn double_clicking_file_requests_standalone_window_with_minimal_chrome() {
    let dir = plinth_config::files::canonicalize(sample_folder("doc-chrome-standalone")).unwrap();
    let first = dir.join("first.md");
    let second = dir.join("second.md");
    std::fs::write(&first, "# First\n").unwrap();
    std::fs::write(&second, "# Second\n").unwrap();

    let mut plinth = crate::Plinth::new(None, None);
    let key = plinth.add_detached(blank_app(false));
    {
        let app = plinth.app(key);
        app.panels.sidebar.legacy_chrome = false;
        app.panels.sidebar.file_mode = crate::app::workspace::SidebarFileMode::Tree;
        app.open_path(&dir);
        app.open_path(&first);
        app.show_files();
        paint(app);
    }

    // 侧栏文件树中双击 `second.md` 发出 `Request::OpenStandaloneFile`。
    let app = plinth.app(key);
    let ws = app.editor.workspace.as_ref().unwrap();
    let row = ws
        .rows()
        .iter()
        .position(|e| e.path == second)
        .expect("second.md row");
    let (rx, ry) = (
        app.layout.tree.x + 60.0,
        app.tree_row_top(row) + TREE_ROW / 2.0,
    );
    app.pointer.last_click = None;
    for _ in 0..2 {
        app.on_mouse_move(rx, ry);
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_up(MouseButton::Left);
    }
    let (requests, _) = plinth.settle_for_test();
    assert_eq!(requests, [Request::OpenStandaloneFile(second.clone())]);

    // 验证独立文档窗口（`window.standalone_doc = true`）隐藏侧栏、标签栏和状态栏，仅保留右上角文档操作胶囊。
    let mut solo = writing_app(&second);
    solo.window.standalone_doc = true;
    solo.panels.sidebar.visible = false;
    solo.config.status_bar = Some(true);
    solo.relayout();
    paint(&mut solo);

    assert!(!solo.sidebar_button_shown());
    assert!(!solo.status_bar_shown());
    assert_eq!(solo.layout.sidebar.right(), 0.0);
    assert!(solo.hits.tabs.is_empty());
    assert_eq!(solo.tabs.new_tab, Rect::default());
    assert!(solo.layout.doc_actions.w > 0.0);

    // 验证 `DocActionButton::Info` 在独立窗口照常可用。
    let info_btn = solo.doc_action_rects()[1].0;
    click(&mut solo, center(info_btn));
    paint(&mut solo);
    assert!(solo.panels.doc_chrome.info_open);
    assert!(solo.doc_popover_rect().w > 0.0);

    let _ = std::fs::remove_dir_all(&dir);
}
