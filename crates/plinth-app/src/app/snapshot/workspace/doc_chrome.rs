//! 浮动文档操作胶囊（`ⓘ` · `⋮`）、浮动信息弹出卡、无抬升悬停与独立文档窗口测试。

use crate::app::input::context_menu::{MenuCommand, MenuTarget};
use crate::app::workspace::doc_chrome::DocPopoverTab;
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
fn doc_actions_popover_tabs_and_more_menu_work() {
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
    let [info_btn, more_btn] = app.doc_action_rects().map(|(r, _)| r);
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

    // 4. 点击 `⋮` 弹出文档更多操作下拉菜单。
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
    let info_btn = solo.doc_action_rects()[0].0;
    click(&mut solo, center(info_btn));
    paint(&mut solo);
    assert!(solo.panels.doc_chrome.info_open);
    assert!(solo.doc_popover_rect().w > 0.0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn layout_overhaul_adaptive_topbar_popover_and_note_menu_work() {
    use crate::app::input::context_menu::{MenuCommand, MenuEntry};
    use plinth_config::{LayoutPreset, TabBarMode, TreeMenuStyle};

    let dir = plinth_config::files::canonicalize(sample_folder("layout-overhaul-v1")).unwrap();
    let note = dir.join("welcome.md");
    std::fs::write(&note, "# Welcome\n\nBody paragraph for word stats.\n").unwrap();

    let mut app = writing_app(&note);
    app.open_folder_now(&dir);
    app.open_path(&note);
    app.show_files();
    app.relayout();
    paint(&mut app);

    // 1. Document preset default: MultiOnly hides tab strip on 1 doc (breadcrumb + `+` + `[ⓘ ⋯]` in top bar),
    // strips `.md` extension, places view tabs in top bar and 5 explorer actions right below,
    // and keeps bottom bar & bottom-right pill hidden.
    assert_eq!(app.effective_layout_preset(), LayoutPreset::Document);
    assert_eq!(app.effective_tab_bar_mode(), TabBarMode::MultiOnly);
    assert!(!app.tab_strip_shown());
    assert!(app.hits.tabs.is_empty());
    assert_eq!(app.layout.view_header.h, 0.0);
    assert!(app.layout.doc_actions.w > 0.0);
    assert!(app.panels.sidebar.navigation.files_tab.y < crate::theme::TOP_BAR_END);
    assert!(app.panels.sidebar.navigation.search.y < crate::theme::TOP_BAR_END);
    assert!(app.panels.sidebar.navigation.outline.y < crate::theme::TOP_BAR_END);
    assert!(app.panels.sidebar.navigation.view_mode.y >= crate::theme::TOP_BAR_END);
    assert!(app.panels.sidebar.navigation.view_mode.y < app.layout.tree.y);
    assert!(app.panels.sidebar.navigation.settings.y >= app.panels.sidebar.navigation.footer.y);
    assert!(app.panels.tree.overflow.is_none());
    assert!(app.tabs.new_tab.w > 0.0);
    assert_eq!(app.note_display_name("welcome.md"), "welcome");
    assert_eq!(app.note_display_name("自定义笔记.txt"), "自定义笔记.txt");
    assert_eq!(app.note_display_name("自定义.md"), "自定义");
    assert_eq!(app.note_display_name("文档.MARKDOWN"), "文档");
    assert_eq!(app.note_display_name(".md"), ".md");
    assert!(!app.status_bar_shown());

    // Clicking `+` opens tab 2 and automatically expands MultiOnly into connected tab strip + Row 2 `.view-header`.
    let plus = app.tabs.new_tab;
    click(&mut app, center(plus));
    paint(&mut app);
    assert_eq!(app.editor.tab_count(), 2);
    assert!(app.tab_strip_shown());
    assert_eq!(app.hits.tabs.len(), 2);
    app.activate_tab(0);
    paint(&mut app);
    assert!(app.layout.view_header.h > 0.0);
    app.close_tab(1);
    app.open_path(&note);
    paint(&mut app);
    assert!(!app.tab_strip_shown());

    // Switching to Always keeps connected tab strip visible even for 1 doc.
    app.config.ui_tab_bar_mode = Some(TabBarMode::Always);
    app.relayout();
    paint(&mut app);
    assert!(app.tab_strip_shown());
    assert_eq!(app.hits.tabs.len(), 1);
    assert!(app.layout.view_header.h > 0.0);
    app.config.ui_tab_bar_mode = None;
    app.relayout();
    paint(&mut app);

    // 2. Clicking `ⓘ` opens the Bear-style floating popover; clicking outside closes it.
    let info_btn = app.doc_action_rects()[0].0;
    click(&mut app, center(info_btn));
    paint(&mut app);
    assert!(app.panels.doc_chrome.info_open);
    let pop = app.doc_popover_rect();
    assert!(pop.w > 0.0);

    let editor_outside = (app.layout.editor.x + 24.0, app.layout.editor.y + 40.0);
    click(&mut app, editor_outside);
    paint(&mut app);
    assert!(!app.panels.doc_chrome.info_open);

    // 3. Layout presets switch cleanly across Workbench, Minimal, and back to Document.
    app.apply_layout_preset(LayoutPreset::Workbench);
    paint(&mut app);
    assert!(app.tab_strip_shown());
    assert!(app.status_bar_shown());
    assert!(app.sidebar_open());
    assert!(!app.panels.doc_chrome.info_open);

    app.apply_layout_preset(LayoutPreset::Minimal);
    paint(&mut app);
    assert!(!app.status_bar_shown());
    assert!(!app.sidebar_open());
    assert!(!app.panels.doc_chrome.info_open);

    // 4. Note-First vs File-Explorer sidebar context menu and `.md` hiding setting.
    app.apply_layout_preset(LayoutPreset::Document);
    app.show_files();
    paint(&mut app);
    assert_eq!(app.effective_tree_menu_style(), TreeMenuStyle::NoteFirst);
    let note_first = app.tree_menu_entries(Some(note.as_path()));
    assert!(note_first.iter().any(|entry| matches!(
        entry,
        MenuEntry::Item(MenuCommand::TreePinNotePlanned, false)
    )));
    assert!(
        note_first
            .iter()
            .any(|entry| matches!(entry, MenuEntry::Item(MenuCommand::TreeCopyNoteLink, true)))
    );

    app.config.ui_tree_menu_style = Some(TreeMenuStyle::FileExplorer);
    app.config.ui_hide_markdown_extension = Some(false);
    assert_eq!(app.note_display_name("welcome.md"), "welcome.md");
    let file_explorer = app.tree_menu_entries(Some(note.as_path()));
    assert!(
        !file_explorer
            .iter()
            .any(|entry| matches!(entry, MenuEntry::Item(MenuCommand::TreePinNotePlanned, _)))
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn doc_popover_outline_scrolls_by_wheel_and_scrollbar_drag() {
    use std::fmt::Write;
    use winit::dpi::PhysicalPosition;
    use winit::event::MouseScrollDelta;

    let dir = sample_folder("doc-chrome-outline-scroll");
    let file = dir.join("long.md");
    let mut text = String::from("# Root Heading\n\nIntro\n\n");
    for idx in 1..=25 {
        let _ = writeln!(text, "## Heading {idx:02}\n\nParagraph {idx}\n");
    }
    std::fs::write(&file, &text).unwrap();

    let mut app = writing_app(&file);
    if app.panels.sidebar.visible {
        app.toggle_sidebar();
    }
    paint(&mut app);

    let info_btn = app.doc_action_rects()[0].0;
    click(&mut app, center(info_btn));
    paint(&mut app);

    if std::env::var_os("PLINTH_SNAPSHOT_DIR").is_some() {
        shoot(&mut app, "popover-stats-light");
    }

    let outline_tab = app
        .hits
        .doc_popover_tabs
        .iter()
        .find(|(_, t)| *t == DocPopoverTab::Outline)
        .unwrap()
        .0;
    click(&mut app, center(outline_tab));
    paint(&mut app);

    assert!(app.panels.doc_chrome.info_open);
    assert_eq!(app.panels.doc_chrome.info_tab, DocPopoverTab::Outline);
    assert_eq!(app.panels.outline.items.len(), 26);
    assert!(app.doc_popover_outline_max_scroll() > 100.0);

    let body = app.doc_popover_body_rect();
    assert!(app.hits.doc_popover_outline.len() < 26);

    // 1. 滚轮/触控板落在弹出卡内时直接滚动大纲。
    app.on_mouse_move(body.x + body.w * 0.5, body.y + body.h * 0.5);
    assert_eq!(
        app.scroll_target_at(body.x + body.w * 0.5, body.y + body.h * 0.5),
        crate::app::scroll::ScrollTarget::DocPopover
    );
    app.on_wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(
        0.0, -140.0,
    )));
    paint(&mut app);
    let after_wheel = app.panels.doc_chrome.outline_scroll;
    assert!(after_wheel > 50.0);

    if std::env::var_os("PLINTH_SNAPSHOT_DIR").is_some() {
        shoot(&mut app, "popover-outline-light");
    }

    // 2. 拖动弹出卡右侧滚动条不会关闭浮层且可继续向下拖动到底。
    let thumb = crate::layout::scrollbar_thumb(
        body,
        app.panels.doc_chrome.outline_scroll,
        app.doc_popover_outline_content_height(),
    )
    .expect("outline scrollbar thumb");
    let grab_x = thumb.x + thumb.w * 0.5;
    let grab_y = thumb.y + thumb.h * 0.5;
    app.on_mouse_move(grab_x, grab_y);
    assert_eq!(app.pointer.hover, Hover::Scrollbar(Scrollbar::DocPopover));
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(grab_x, body.bottom() - 8.0);
    app.on_mouse_up(MouseButton::Left);
    paint(&mut app);
    assert!(app.panels.doc_chrome.info_open);
    assert!(app.panels.doc_chrome.outline_scroll > after_wheel);

    let last_target = app.hits.doc_popover_outline.last().unwrap().1;
    assert_eq!(
        last_target,
        crate::app::workspace::outline::OutlineTarget::Row(25)
    );

    let backlinks_tab = app
        .hits
        .doc_popover_tabs
        .iter()
        .find(|(_, t)| *t == DocPopoverTab::Backlinks)
        .unwrap()
        .0;
    click(&mut app, center(backlinks_tab));
    paint(&mut app);
    if std::env::var_os("PLINTH_SNAPSHOT_DIR").is_some() {
        shoot(&mut app, "popover-backlinks-light");

        let mut dark = app_with(&file, true);
        dark.panels.sidebar.legacy_chrome = false;
        dark.relayout();
        if dark.panels.sidebar.visible {
            dark.toggle_sidebar();
        }
        paint(&mut dark);
        let dark_info = dark.doc_action_rects()[0].0;
        click(&mut dark, center(dark_info));
        paint(&mut dark);
        shoot(&mut dark, "popover-stats-dark");

        let dark_outline = dark
            .hits
            .doc_popover_tabs
            .iter()
            .find(|(_, t)| *t == DocPopoverTab::Outline)
            .unwrap()
            .0;
        click(&mut dark, center(dark_outline));
        paint(&mut dark);
        let dark_body = dark.doc_popover_body_rect();
        dark.on_mouse_move(
            dark_body.x + dark_body.w * 0.5,
            dark_body.y + dark_body.h * 0.5,
        );
        dark.on_wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(
            0.0, -140.0,
        )));
        paint(&mut dark);
        shoot(&mut dark, "popover-outline-dark");
    }

    let _ = std::fs::remove_dir_all(&dir);
}
