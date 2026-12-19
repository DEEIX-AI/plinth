//! 独立文档窗口适配与笔记置顶测试。

use crate::app::input::context_menu::MenuCommand;
use crate::keymap::Action;
use crate::plinth::Request;

use super::*;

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
    // 保留右上角 `⋮`，单标题文档不显示页内大纲刻度条。
    let mut solo = blank_app(false);
    solo.panels.sidebar.legacy_chrome = false;
    solo.init_standalone_doc();
    solo.config.status_bar = Some(true);
    solo.config.terminal_enabled = Some(true);
    solo.open_path(&second);
    solo.set_preview_mode(plinth_editor::PreviewMode::Preview);
    solo.relayout();
    paint(&mut solo);

    assert!(!solo.sidebar_open());
    assert!(!solo.sidebar_button_shown());
    assert!(!solo.status_bar_shown());
    assert_eq!(solo.layout.terminal_button, Rect::default());
    assert_eq!(solo.layout.sidebar.right(), 0.0);
    assert!(solo.hits.tabs.is_empty());
    assert_eq!(solo.tabs.new_tab, Rect::default());
    assert!(solo.layout.doc_actions.w > 0.0);
    assert_eq!(solo.panels.outline.items.len(), 1);
    assert_eq!(solo.layout.outline_rail, Rect::default());
    assert!(!solo.run_action(Action::ShowFiles));

    // `ToggleStatusBar` 在独立窗口内独立生效，不改写全局 `config.status_bar`。
    let saved_global_status = solo.config.status_bar;
    assert!(solo.run_action(Action::ToggleStatusBar));
    paint(&mut solo);
    assert!(solo.status_bar_shown());
    assert_eq!(solo.config.status_bar, saved_global_status);
    assert!(!solo.hits.status_capsules.is_empty());
    assert!(!solo.hits.status.is_empty());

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

#[test]
fn standalone_window_regains_sidebar_when_opening_a_workspace() {
    let dir = sample_folder("standalone-workspace");
    let root = dir.join("写作笔记");
    std::fs::create_dir_all(root.join("随笔")).unwrap();
    let note = root.join("春日散步.md");
    std::fs::write(&note, "# 春日散步\n\n午后沿河走，桥下停着几只白鹭。\n\n## 途中所见\n\n- 河边的新柳\n- 石桥上的光影\n\n## 明天\n\n带上相机，去看看河的另一面。\n").unwrap();

    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.state.panel_width = Some(248.0);
    app.config.ui_animations = Some(true);
    app.config.terminal_enabled = Some(false);
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(900.0, 1050.0, SCALE);
    app.init_standalone_doc();
    app.open_path(&note);
    paint(&mut app);
    assert_eq!(app.layout.sidebar.right(), 0.0);
    assert!(!app.sidebar_button_shown());

    // 从独立文档窗口切换到目录，再打开其中的笔记并切回前台。
    app.switch_folder(&root);
    app.open_path(&note);
    app.set_preview_mode(plinth_editor::PreviewMode::Preview);
    app.hide_window();
    app.show_window();
    shoot(&mut app, "sidebar-workspace");
    assert!(app.editor.root().is_some());
    assert_eq!(app.layout.sidebar.right(), 248.0);
    assert!(app.layout.tree.h > 0.0);
    assert!(app.notebook_sidebar());
    assert!(app.sidebar_button_shown());
    assert!(app.panels.sidebar.navigation.settings.w > 0.0);
    assert!(app.run_action(Action::ShowFiles));
    app.remember_session();
    assert!(app.state.session_for(app.editor.root().unwrap()).is_some());
}

#[test]
fn standalone_window_stays_minimal_until_reused() {
    let dir = sample_folder("standalone-reuse");
    let note = dir.join("note.md");
    std::fs::write(&note, "# Note\n").unwrap();
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.init_standalone_doc();
    app.open_path(&note);
    app.open_folder_now(&dir.join("missing"));
    app.set_sidebar(true);
    app.hide_window();
    app.show_window();
    paint(&mut app);
    assert!(app.window.standalone_doc);
    assert!(!app.sidebar_open());
    assert_eq!(app.layout.sidebar.right(), 0.0);

    // 关闭最后一个独立窗口后，从程序坞重新打开，开始页应能作为普通窗口使用。
    app.request_close(CloseRequest::CloseWindow);
    assert!(app.window.hidden);
    app.reopen_window();
    assert!(!app.window.standalone_doc);
    assert!(app.is_start_home());
    app.open_path(&note);
    assert!(app.run_action(Action::ShowFiles));
    paint(&mut app);
    assert!(app.sidebar_button_shown());
    assert!(app.panels.sidebar.navigation.open_folder.h > 0.0);
}

#[test]
fn reused_standalone_window_honors_hidden_workspace_sidebar() {
    let root = plinth_config::files::canonicalize(sample_folder("standalone-hidden")).unwrap();
    let note = root.join("note.md");
    std::fs::write(&note, "# Note\n").unwrap();
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.init_standalone_doc();
    app.open_path(&note);
    app.request_close(CloseRequest::CloseWindow);
    assert!(app.window.hidden);

    // 从外部直接打开目录时，先在隐藏的窗口里恢复目录，再把窗口带回前台。
    app.state.set_session(plinth_config::Session {
        folder: root.clone(),
        sidebar_hidden: true,
        ..Default::default()
    });
    app.open_folder_now(&root);
    app.raise();
    paint(&mut app);
    assert!(app.notebook_sidebar());
    assert!(app.sidebar_button_shown());
    assert_eq!(app.layout.sidebar.right(), 0.0);
    assert!(app.run_action(Action::ToggleSidebar));
    paint(&mut app);
    assert!(app.layout.tree.h > 0.0);
    assert!(app.panels.sidebar.navigation.settings.w > 0.0);
}

#[test]
fn doc_more_text_width_submenu_matches_settings_content_width_segments() {
    use crate::app::input::context_menu::{MenuEntry, MenuTarget};
    use crate::layout::Setting;
    use plinth_config::TextWidth;

    let mut app = blank_app(false);
    paint(&mut app);

    let entries = app.doc_more_menu_entries();
    let submenu = entries
        .iter()
        .find_map(|entry| match entry {
            MenuEntry::Submenu(title, _, children)
                if title == plinth_i18n::t!("menu-text-width") =>
            {
                Some(children.as_slice())
            }
            _ => None,
        })
        .expect("document more menu should contain text-width submenu");

    let commands: Vec<MenuCommand> = submenu
        .iter()
        .map(|entry| match entry {
            MenuEntry::Item(cmd, enabled) => {
                assert!(*enabled);
                *cmd
            }
            other => panic!("unexpected text-width submenu entry: {other:?}"),
        })
        .collect();

    assert_eq!(
        commands,
        [
            MenuCommand::TextWidth(TextWidth::Narrow),
            MenuCommand::TextWidth(TextWidth::Standard),
            MenuCommand::TextWidth(TextWidth::Wide),
            MenuCommand::TextWidth(TextWidth::Full),
        ]
    );

    let setting_labels: Vec<&str> = Setting::ContentWidth
        .segmented_labels()
        .expect("ContentWidth should be segmented")
        .iter()
        .map(|label| label())
        .collect();
    let menu_labels: Vec<&str> = commands.iter().map(|cmd| cmd.label()).collect();
    assert_eq!(menu_labels, setting_labels);

    // 默认（标准）状态下勾选与设置页分段一致。
    assert_eq!(app.segmented_index(Setting::ContentWidth), 1);
    assert!(!app.menu_checked(MenuCommand::TextWidth(TextWidth::Narrow)));
    assert!(app.menu_checked(MenuCommand::TextWidth(TextWidth::Standard)));
    assert!(!app.menu_checked(MenuCommand::TextWidth(TextWidth::Wide)));
    assert!(!app.menu_checked(MenuCommand::TextWidth(TextWidth::Full)));

    // 通过设置页切换到「窄」时，⋯ 菜单勾选同步更新。
    app.set_segmented_choice(Setting::ContentWidth, 0);
    assert!(app.menu_checked(MenuCommand::TextWidth(TextWidth::Narrow)));
    assert!(!app.menu_checked(MenuCommand::TextWidth(TextWidth::Standard)));

    // 通过 ⋯ 菜单切换到「宽」时，设置页分段与实际内容宽度同步更新。
    app.open_context_menu(MenuTarget::DocumentMore, (100.0, 40.0));
    app.run_menu_command(MenuCommand::TextWidth(TextWidth::Wide));
    assert_eq!(app.segmented_index(Setting::ContentWidth), 2);
    assert!(app.menu_checked(MenuCommand::TextWidth(TextWidth::Wide)));
    assert_eq!(app.markdown_content_width(), plinth_richtext::WIDE_WIDTH);

    // 通过 ⋯ 菜单切换到「全宽」时，设置页分段切至第 4 项。
    app.open_context_menu(MenuTarget::DocumentMore, (100.0, 40.0));
    app.run_menu_command(MenuCommand::TextWidth(TextWidth::Full));
    assert_eq!(app.segmented_index(Setting::ContentWidth), 3);
    assert!(app.menu_checked(MenuCommand::TextWidth(TextWidth::Full)));
    assert_eq!(app.markdown_content_width(), f32::MAX);
}
