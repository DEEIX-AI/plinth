//! 文档操作按钮（`⋮`）、无抬升悬停与独立文档窗口适配测试。

use crate::app::input::context_menu::{MenuCommand, MenuTarget};
use crate::app::workspace::doc_chrome::DocActionButton;
use crate::app::workspace::library::{Grid, LibraryTarget};
use crate::keymap::Action;
use crate::layout::SidebarView;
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
fn doc_actions_more_menu_replaces_info_popover() {
    let dir = sample_folder("doc-chrome-more");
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
    let [(more_btn, kind)] = app.doc_action_rects();
    assert_eq!(kind, DocActionButton::More);

    // 点击 `⋮` 弹出文档更多操作下拉菜单：已移除文档信息弹出卡入口，提供侧栏大纲与状态栏入口。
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
    assert!(menu.entries.iter().any(|e| matches!(
        e,
        crate::app::input::context_menu::MenuEntry::Item(
            MenuCommand::DesktopAction(Action::ShowOutline),
            true
        )
    )));
    assert!(menu.entries.iter().any(|e| matches!(
        e,
        crate::app::input::context_menu::MenuEntry::Item(
            MenuCommand::DesktopAction(Action::ToggleStatusBar),
            true
        )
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

    // 验证独立文档窗口（`window.standalone_doc = true`）默认保持纯净：隐藏侧栏、标签栏、终端按钮与状态栏，
    // 但常驻保留左上角大纲切换图标与右上角 `⋮`。
    let mut solo = blank_app(false);
    solo.panels.sidebar.legacy_chrome = false;
    solo.init_standalone_doc();
    solo.config.status_bar = Some(true);
    solo.config.terminal_enabled = Some(true);
    solo.open_path(&second);
    solo.relayout();
    paint(&mut solo);

    assert!(!solo.sidebar_open());
    assert!(solo.sidebar_button_shown());
    assert!(solo.layout.sidebar_button.w > 0.0);
    assert!(!solo.status_bar_shown());
    assert_eq!(solo.layout.terminal_button, Rect::default());
    assert_eq!(solo.layout.sidebar.right(), 0.0);
    assert!(solo.hits.tabs.is_empty());
    assert_eq!(solo.tabs.new_tab, Rect::default());
    assert!(solo.layout.doc_actions.w > 0.0);

    // 点击常驻大纲图标可在独立窗口中展开纯大纲侧栏，同时隐藏工作区目录切换。
    let outline_btn = center(solo.layout.sidebar_button);
    click(&mut solo, outline_btn);
    paint(&mut solo);
    assert!(solo.sidebar_open());
    assert!(solo.sidebar_button_shown());
    assert_eq!(solo.panels.sidebar.view, SidebarView::Outline);
    assert_eq!(solo.panels.sidebar.navigation.files_tab, Rect::default());
    assert!(solo.layout.outline.h > 100.0);
    assert!(solo.outline_list().h > 100.0);
    assert_eq!(solo.panels.outline.items.len(), 1);
    assert_eq!(solo.hits.outline.len(), 1);
    assert!(!solo.run_action(Action::ShowFiles));
    assert_eq!(solo.panels.sidebar.view, SidebarView::Outline);

    // 再次点击常驻大纲图标收起大纲侧栏，图标仍保持可见。
    let outline_btn = center(solo.layout.sidebar_button);
    click(&mut solo, outline_btn);
    paint(&mut solo);
    assert!(!solo.sidebar_open());
    assert!(solo.sidebar_button_shown());

    // `ToggleStatusBar` 在独立窗口内独立生效，不改写全局 `config.status_bar`。
    let saved_global_status = solo.config.status_bar;
    assert!(solo.run_action(Action::ToggleStatusBar));
    paint(&mut solo);
    assert!(solo.status_bar_shown());
    assert_eq!(solo.config.status_bar, saved_global_status);
    assert!(solo.layout.status.h > 0.0);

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

    // 2. Layout presets switch cleanly across Workbench, Minimal, and back to Document.
    app.apply_layout_preset(LayoutPreset::Workbench);
    paint(&mut app);
    assert!(app.tab_strip_shown());
    assert!(app.status_bar_shown());
    assert!(app.sidebar_open());

    app.apply_layout_preset(LayoutPreset::Minimal);
    paint(&mut app);
    assert!(!app.status_bar_shown());
    assert!(!app.sidebar_open());

    // 4. Note-First vs File-Explorer sidebar context menu and `.md` hiding setting.
    app.apply_layout_preset(LayoutPreset::Document);
    app.show_files();
    paint(&mut app);
    assert_eq!(app.effective_tree_menu_style(), TreeMenuStyle::NoteFirst);
    let note_first = app.tree_menu_entries(Some(note.as_path()));
    assert!(
        note_first
            .iter()
            .any(|entry| matches!(entry, MenuEntry::Item(MenuCommand::TreePinNote(true), true)))
    );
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
            .any(|entry| matches!(entry, MenuEntry::Item(MenuCommand::TreePinNote(_), _)))
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn note_pinning_floats_in_tree_and_flat_list_relocates_prunes_and_persists_locally() {
    let dir = sample_folder("doc-chrome-note-pin");
    std::fs::write(dir.join("alpha.md"), "# alpha\n").unwrap();
    std::fs::write(dir.join("zeta.md"), "# zeta\n").unwrap();
    let dir = plinth_config::files::canonicalize(&dir).unwrap();
    let alpha = dir.join("alpha.md");
    let zeta = dir.join("zeta.md");

    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_path(&dir);
    paint(&mut app);

    // Pin `zeta.md` via context menu command; it floats above `alpha.md` in tree & flat list.
    app.run_tree_command(MenuCommand::TreePinNote(true), Some(zeta.clone()));
    paint(&mut app);
    let tree_names: Vec<&str> = app
        .editor
        .workspace
        .as_ref()
        .unwrap()
        .rows()
        .iter()
        .filter(|e| e.kind == plinth_editor::EntryKind::File)
        .map(|e| e.name.as_str())
        .collect();
    assert_eq!(tree_names[0], "zeta.md");
    assert!(
        tree_names
            .iter()
            .position(|&n| n == "alpha.md")
            .is_some_and(|i| i > 0)
    );
    assert!(
        app.tree_menu_entries(Some(zeta.as_path()))
            .iter()
            .any(|entry| matches!(
                entry,
                crate::app::input::context_menu::MenuEntry::Item(
                    MenuCommand::TreePinNote(false),
                    true
                )
            ))
    );

    app.sync_flat_notes();
    assert_eq!(app.panels.sidebar.flat_notes.items[0].stem, "zeta");
    assert!(app.panels.sidebar.flat_notes.items[0].pinned);

    // Pinned path lives in local state.json Session, never in `.plinth/`.
    let session = app.state.session_for(&dir).unwrap();
    assert_eq!(session.pinned_notes, vec![zeta.clone()]);
    assert!(!dir.join(".plinth").exists());

    // Renaming updates pinned note path in workspace and session state.
    let renamed = dir.join("beta.md");
    std::fs::rename(&zeta, &renamed).unwrap();
    app.paths_moved(&zeta, &renamed);
    app.editor.workspace.as_mut().unwrap().refresh();
    app.sync_flat_notes();
    assert_eq!(app.panels.sidebar.flat_notes.items[0].stem, "beta");
    assert!(app.panels.sidebar.flat_notes.items[0].pinned);
    assert_eq!(
        app.state.session_for(&dir).unwrap().pinned_notes,
        vec![renamed.clone()]
    );

    // Reopening folder restores pinned notes from state.json.
    app.close_folder();
    app.open_path(&dir);
    assert!(app.is_note_pinned(&renamed));

    // Unpinning returns note to alphabetical order.
    app.run_tree_command(MenuCommand::TreePinNote(false), Some(alpha.clone()));
    assert!(app.is_note_pinned(&renamed));
    app.run_tree_command(MenuCommand::TreePinNote(false), Some(renamed.clone()));
    assert!(!app.is_note_pinned(&renamed));
    assert!(app.state.session_for(&dir).unwrap().pinned_notes.is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}
