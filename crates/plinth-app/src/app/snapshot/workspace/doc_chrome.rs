//! 独立文档窗口适配与笔记置顶测试。

use crate::app::input::context_menu::MenuCommand;
use crate::keymap::Action;
use crate::plinth::Request;

use super::*;

#[test]
fn double_clicking_file_uses_writing_chrome_with_sidebar_initially_closed() {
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

    // 使用普通顶栏和状态栏偏好，侧栏默认收起。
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
    assert!(solo.sidebar_button_shown());
    assert!(solo.status_bar_shown());
    assert_eq!(solo.layout.sidebar.right(), 0.0);
    assert!(solo.tabs.new_tab.w > 0.0);
    assert!(solo.layout.doc_actions.w > 0.0);
    assert!(solo.run_action(Action::ShowFiles));
    paint(&mut solo);
    assert!(solo.sidebar_open());
    assert!(solo.layout.tree.h > 0.0);
    assert!(solo.run_action(Action::ToggleStatusBar));
    assert!(!solo.status_bar_shown());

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
    app.run_tree_command(MenuCommand::TreePinNote(false), Some(alpha));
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
    assert!(app.sidebar_button_shown());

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
fn single_file_navigation_survives_a_failed_workspace_open_until_reused() {
    let dir = plinth_config::files::canonicalize(sample_folder("standalone-reuse")).unwrap();
    let note = dir.join("note.md");
    std::fs::write(&note, "# Note\n").unwrap();
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.init_standalone_doc();
    app.open_path(&note);
    app.switch_folder(&dir.join("missing"));
    assert_eq!(
        app.editor.active().and_then(|d| d.path.as_deref()),
        Some(note.as_path())
    );
    app.set_sidebar(true);
    app.hide_window();
    app.show_window();
    paint(&mut app);
    assert!(app.window.standalone_doc);
    assert!(app.sidebar_open());
    assert!(app.panels.sidebar.parent_tree.is_some());

    // 关闭最后一个独立窗口后，从程序坞重新打开，开始页应能作为普通窗口使用。
    app.request_close(CloseRequest::CloseWindow);
    assert!(app.window.hidden);
    app.reopen_window();
    assert!(!app.window.standalone_doc);
    assert!(app.panels.sidebar.parent_tree.is_none());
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
fn reopening_a_closed_workspace_window_restores_sidebar_without_animation() {
    use std::time::Duration;

    let dir = plinth_config::files::canonicalize(sample_folder("reopen-sidebar-motion")).unwrap();
    let note = dir.join("note.md");
    std::fs::write(&note, "# Note\n").unwrap();
    let other_dir =
        plinth_config::files::canonicalize(sample_folder("reopen-sidebar-folderless")).unwrap();
    let stray = other_dir.join("stray.md");
    std::fs::write(&stray, "# Stray\n").unwrap();

    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.config.ui_tab_bar_mode = Some(plinth_config::TabBarMode::Always);
    app.config.startup_behavior = Some(plinth_config::StartupBehavior::RestoreFilesAndFolders);
    app.open_folder_now(&dir);
    app.open_path(&note);
    assert!(app.sidebar_open());
    paint(&mut app);
    assert!(app.tabs.known.is_some());

    // 若 show_window 先于目录恢复执行，folderless_session 会抢占编辑器文档并打断工作区恢复。
    app.state.folderless_session = Some(plinth_config::Session {
        tabs: vec![plinth_config::Tab::File(stray)],
        active: Some(0),
        ..Default::default()
    });
    app.panels.sidebar.motion = Some(SidebarMotion {
        from: 0.0,
        clock: Clock::frozen(Duration::from_millis(100), SIDEBAR_ANIMATION),
    });

    app.request_close(CloseRequest::CloseWindow);
    assert!(app.window.hidden);
    assert!(!app.animation_clock_allowed());
    assert!(app.panels.sidebar.motion.is_none());
    assert!(app.tabs.known.is_none());

    app.reopen_window();
    paint(&mut app);
    assert!(!app.window.hidden);
    assert!(app.animation_clock_allowed());
    assert_eq!(app.editor.root(), Some(dir.as_path()));
    assert!(app.sidebar_open());
    assert!(app.panels.sidebar.motion.is_none());
    assert_eq!(app.sidebar_shown(), 1.0);
    assert_eq!(
        app.editor.active().and_then(|d| d.path.as_deref()),
        Some(note.as_path())
    );

    // 侧边栏处于收起状态时关窗重开，同样直接保持收起且不播放动画。
    app.set_sidebar(false);
    paint(&mut app);
    assert!(!app.sidebar_open());
    app.request_close(CloseRequest::CloseWindow);
    assert!(app.window.hidden);

    app.reopen_window();
    paint(&mut app);
    assert!(!app.window.hidden);
    assert!(!app.sidebar_open());
    assert!(app.panels.sidebar.motion.is_none());
    assert_eq!(app.sidebar_shown(), 0.0);

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&other_dir);
}

#[test]
fn doc_more_text_width_follows_slider_and_saves_menu_changes() {
    use crate::app::input::context_menu::MenuEntry;
    use crate::layout::SliderParts;
    use plinth_config::TextWidth;
    use winit::keyboard::{Key, NamedKey};

    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    let width = Setting::ContentWidth;
    assert_eq!(app.slider_value(width), 1.0);
    assert_eq!(
        app.slider_label(width),
        plinth_i18n::t!("settings-text-width-standard")
    );
    assert!(
        app.doc_more_menu_entries()
            .iter()
            .any(|entry| matches!(entry, MenuEntry::TextWidth(false)))
    );

    let dir = empty_folder("doc-more-width-slider");
    let note = dir.join("note.md");
    std::fs::write(&note, "# Note\n").unwrap();
    app.open_path(&dir);
    app.open_path(&note);
    let path = dir.join("config.json");
    app.store.config_path = Some(path.clone());
    app.config.markdown_content_width = Some(800);
    app.save_config();
    let saved = || Config::load_from(&path).0;

    // 自定义宽度落在标准刻度上，按下时不能把实际宽度改成标准值。
    app.open_settings_page(Some(SettingsPage::Appearance));
    app.open_detail_subpage(Setting::TypographySettings);
    app.settings_scroll_setting_into_view(width);
    paint(&mut app);
    let track = SliderParts::with_value(app.settings_layout().row(width).unwrap().control).track;
    let y = track.y + track.h * 0.5;
    app.on_mouse_move(track.x + track.w / 3.0, y);
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(app.slider_label(width), "800 px");
    assert_eq!(app.markdown_content_width(), 800.0);

    app.on_mouse_move(track.x, y);
    assert_eq!(app.config.markdown_text_width, Some(TextWidth::Narrow));
    assert_eq!(saved().markdown_content_width, Some(800));
    app.on_mouse_up(MouseButton::Left);
    let narrow = saved();
    assert_eq!(narrow.markdown_content_width, None);
    assert_eq!(narrow.markdown_text_width, Some(TextWidth::Narrow));
    app.close_settings();
    paint(&mut app);

    // 从刚选的窄档向右一步，菜单和滑杆都应回到标准。
    app.open_doc_more_menu();
    paint(&mut app);
    assert!(app.popup_logical_key(&Key::Named(NamedKey::ArrowDown)));
    assert!(app.popup_logical_key(&Key::Named(NamedKey::ArrowRight)));
    assert_eq!(app.slider_value(width), 1.0);
    assert_eq!(app.markdown_content_width(), plinth_richtext::MAX_WIDTH);
    assert_eq!(saved().markdown_text_width, Some(TextWidth::Standard));
    assert_eq!(std::fs::read_to_string(&note).unwrap(), "# Note\n");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn writing_window_browses_siblings_without_registering_a_workspace() {
    let base = sample_folder("file-neighbors");
    let dir = base.join("城市散步");
    std::fs::create_dir_all(dir.join("照片")).unwrap();
    let dir = plinth_config::files::canonicalize(dir).unwrap();
    let file = dir.join("沿河散步.md");
    let other = dir.join("周末计划.md");
    std::fs::write(&file, "# 沿河散步\n\n周末从老桥出发，沿河慢慢走到图书馆。\n\n## 途中的风景\n\n- 桥下的白鹭\n- 河边的新柳\n- 街角的旧书店\n\n## 出发前\n\n- [x] 看天气预报\n- [ ] 带好相机和水\n").unwrap();
    std::fs::write(&other, "# 周末计划\n").unwrap();
    std::fs::write(dir.join("照片/清单.md"), "# 清单").unwrap();
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(900.0, 610.0, SCALE);
    app.init_standalone_doc();
    app.open_path(&file);
    app.set_preview_mode(plinth_editor::PreviewMode::Preview);
    app.wait_for_markdown();
    app.pointer.cursor_inside = false;
    app.track_modules();
    shoot(&mut app, "file-closed");
    assert!(!app.sidebar_open());
    assert!(app.sidebar_button_shown());
    assert!(app.panels.sidebar.parent_tree.is_none());
    assert_eq!(app.layout.sidebar_button.w, 0.0);
    let x = app.layout.sidebar_button.x;
    app.on_mouse_move(x + 4.0, 20.0);
    app.track_modules();
    shoot(&mut app, "file-hover");
    let button = app.layout.sidebar_button;
    assert!(button.w > 0.0);
    press(&mut app, button);
    app.wait_for_markdown();
    shoot(&mut app, "file-parent");
    assert!(app.notebook_sidebar());
    assert!(app.panels.sidebar.navigation.folder_menu.w > 0.0);
    assert!(app.panels.sidebar.navigation.search.w > 0.0);
    assert!(app.panels.sidebar.navigation.tree_menu.w > 0.0);
    assert!(app.panels.sidebar.navigation.mode_track.w > 0.0);
    assert!(app.panels.sidebar.navigation.new_note.w > 0.0);
    assert!(app.panels.sidebar.navigation.new_menu.w > 0.0);
    assert!(app.panels.sidebar.navigation.locate.w > 0.0);
    assert!(app.panels.sidebar.navigation.settings.w > 0.0);
    assert_eq!(app.panels.sidebar.navigation.open_folder.w, 0.0);
    assert!(app.layout.tree.h > 0.0);
    assert_eq!(app.sidebar_tree().unwrap().root, dir);
    assert_eq!(
        app.sidebar_tree().unwrap().current_path(),
        Some(file.as_path())
    );
    let select = |app: &mut App, name: &str| {
        let index = app
            .sidebar_tree()
            .unwrap()
            .rows()
            .iter()
            .position(|e| e.name == name)
            .unwrap();
        let at = tree_row_center(app, index);
        click(app, at);
        paint(app);
    };
    select(&mut app, "照片");
    assert!(
        app.sidebar_tree()
            .unwrap()
            .rows()
            .iter()
            .any(|e| e.name == "清单.md")
    );
    select(&mut app, "周末计划.md");
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&other));
    // 独立窗口文件树右键菜单：隐藏会写会话的置顶项，禁用依赖工作区状态的条目，保留改名等可用项。
    fn find_item(
        entries: &[crate::app::input::context_menu::MenuEntry],
        target: MenuCommand,
    ) -> Option<bool> {
        use crate::app::input::context_menu::MenuEntry;
        for entry in entries {
            match entry {
                MenuEntry::Item(cmd, enabled) if *cmd == target => return Some(*enabled),
                MenuEntry::Submenu(_, _, children) => {
                    if let Some(enabled) = find_item(children, target) {
                        return Some(enabled);
                    }
                }
                _ => {}
            }
        }
        None
    }
    let entries = app.tree_menu_entries(Some(&other));
    assert_eq!(find_item(&entries, MenuCommand::Rename), Some(true));
    assert_eq!(find_item(&entries, MenuCommand::TreePinNote(true)), None);
    assert_eq!(find_item(&entries, MenuCommand::TreePinNote(false)), None);
    for disabled in [
        MenuCommand::Delete,
        MenuCommand::Cut,
        MenuCommand::TreeMoveTo,
        MenuCommand::TreeDuplicateNote,
    ] {
        assert_eq!(
            find_item(&entries, disabled),
            Some(false),
            "{disabled:?} should be disabled in standalone sidebar"
        );
    }
    // 通过顶栏 3-Tab 切换平铺列表 / 大纲 / 文件树。
    let flat_tab = app.panels.sidebar.navigation.mode_tabs[1].0;
    press(&mut app, flat_tab);
    paint(&mut app);
    assert_eq!(
        app.panels.sidebar.file_mode,
        crate::app::workspace::SidebarFileMode::FlatList
    );
    assert!(!app.panels.sidebar.flat_notes.items.is_empty());
    let outline_tab = app.panels.sidebar.navigation.mode_tabs[2].0;
    press(&mut app, outline_tab);
    paint(&mut app);
    assert_eq!(
        app.panels.sidebar.file_mode,
        crate::app::workspace::SidebarFileMode::Outline
    );
    let tree_tab = app.panels.sidebar.navigation.mode_tabs[0].0;
    press(&mut app, tree_tab);
    paint(&mut app);
    assert_eq!(
        app.panels.sidebar.file_mode,
        crate::app::workspace::SidebarFileMode::Tree
    );
    app.save_session();
    assert!(app.state.session_for(&dir).is_none());
    assert!(app.state.last.is_none());
    assert!(app.state.draft_sidebar_open.is_none());
    assert!(!dir.join(".plinth").exists());
    assert!(app.editor.root().is_none());
    assert!(app.state.recent.is_empty());
    assert!(app.state.notebook_workspaces.is_empty());
}

#[test]
fn writing_window_sheet_refreshes_and_reuses_unsaved_background_tab() {
    use crate::plinth::{ExternalOpenPlan, Plinth};
    let dir = plinth_config::files::canonicalize(sample_folder("narrow-single")).unwrap();
    let file = dir.join("first.md");
    let other = dir.join("second.md");
    std::fs::write(&file, "first").unwrap();
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(560.0, 580.0, SCALE);
    app.init_standalone_doc();
    app.open_path(&file);
    app.focus = Focus::Editor;
    app.run(Command::Insert("unsaved".into()));
    let id = app.editor.active().unwrap().id;
    assert!(app.editor.active().unwrap().is_dirty());
    paint(&mut app);
    app.show_files();
    paint(&mut app);
    assert!(app.panels.sidebar.peek);
    assert!(!app.panels.sidebar.visible);
    app.close_sidebar_sheet();
    std::fs::write(&other, "second").unwrap();
    app.show_files();
    paint(&mut app);
    let index = app
        .sidebar_tree()
        .unwrap()
        .rows()
        .iter()
        .position(|e| e.path == other)
        .unwrap();
    let at = tree_row_center(&app, index);
    click(&mut app, at);
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&other));
    assert!(!app.panels.sidebar.peek);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "first");
    let mut windows = Plinth::new(None, None);
    let key = windows.add_detached(app);
    let targets = [crate::cli::Target {
        path: file,
        line: None,
        col: None,
    }];
    assert_eq!(
        windows.external_open_plan_for_test(&targets),
        ExternalOpenPlan::ExistingWindow(key)
    );
    let app = windows.app(key);
    app.open_files(&targets);
    assert_eq!(app.editor.active().unwrap().id, id);
    assert!(app.editor.active().unwrap().is_dirty());
    assert_eq!(app.editor.documents.len(), 2);
    assert!(app.editor.root().is_none());
    assert!(app.state.notebook_workspaces.is_empty());
}

fn single_file_app(name: &str) -> (App, PathBuf) {
    let root = plinth_config::files::canonicalize(sample_folder(name)).unwrap();
    let path = root.join("first.md");
    std::fs::write(&path, "first").unwrap();
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
    app.init_standalone_doc();
    app.open_path(&path);
    app.show_files();
    app.focus = Focus::Editor;
    (app, root)
}

#[test]
fn standalone_autosave_uses_the_same_idle_timer_and_honors_explicit_choices() {
    use plinth_config::AutoSave;
    use web_time::Instant;

    let (mut app, root) = single_file_app("single-file-save-default");
    app.config.auto_save = None;
    let note = root.join("first.md");
    app.run(Command::Insert("改".into()));
    let id = app.editor.active().unwrap().id;
    let now = Instant::now();
    assert_eq!(
        app.auto_save_tick(now),
        Some(now + web_time::Duration::from_millis(10))
    );
    app.config.auto_save = Some(AutoSave::Off);
    assert_eq!(app.auto_save_tick(Instant::now()), None);
    app.auto_save(&[id]);
    assert_eq!(std::fs::read_to_string(&note).unwrap(), "first");
    assert!(app.editor.active().unwrap().is_dirty());
    app.config.auto_save = Some(AutoSave::OnFocusChange);
    app.auto_save(&[id]);
    assert_eq!(std::fs::read_to_string(&note).unwrap(), "改first");
    app.config.auto_save = Some(AutoSave::AfterDelay);
    app.run(Command::Insert("好".into()));
    let due = app.auto_save_tick(Instant::now()).unwrap();
    app.auto_save_tick(due);
    assert_eq!(std::fs::read_to_string(&note).unwrap(), "改好first");
}

#[test]
fn single_file_failed_switch_after_prompt_preserves_document_and_backup() {
    use plinth_editor::backup::Backups;
    let (mut app, root) = single_file_app("single-file-switch-prompt");
    let target = root.join("destination");
    let backups = root.join("backups");
    std::fs::create_dir(&target).unwrap();
    app.backup.root = Some(backups.clone());
    app.run(Command::Insert("draft ".into()));
    super::session::back_up_now(&mut app);
    let id = app.editor.active().unwrap().id;
    let store = Backups::new(&backups, None);
    let backup_file = store.file_for(app.editor.active().unwrap(), "");
    let bytes = std::fs::read(&backup_file).unwrap();
    app.switch_folder(&target);
    assert!(app.closing.prompt.is_some());
    std::fs::rename(&target, root.join("moved")).unwrap();
    app.answer_save_prompt(SaveChoice::Discard);
    assert!(app.editor.root().is_none());
    assert_eq!(app.editor.active().map(|d| d.id), Some(id));
    assert!(app.editor.active().unwrap().is_dirty());
    assert_eq!(std::fs::read(&backup_file).unwrap(), bytes);
    assert!(store.lock().is_none());
    assert_eq!(
        std::fs::read_to_string(root.join("first.md")).unwrap(),
        "first"
    );
    app.run(Command::Undo);
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .text_range(0, usize::MAX)
            .as_deref(),
        Some("first")
    );
    app.show_files();
    assert_eq!(app.sidebar_tree().unwrap().root, root);
}

#[test]
fn single_file_switch_retires_only_its_own_confirmed_backups() {
    use plinth_editor::backup::Backups;
    let (mut app, root) = single_file_app("single-file-clean-lock");
    let target = root.join("destination");
    let backups = root.join("backups");
    std::fs::create_dir(&target).unwrap();
    app.backup.root = Some(backups.clone());
    app.run(Command::Insert("draft ".into()));
    super::session::back_up_now(&mut app);
    let store = Backups::new(&backups, None);
    let backup_file = store.file_for(app.editor.active().unwrap(), "");
    assert!(backup_file.is_file());
    app.switch_folder(&target);
    app.answer_save_prompt(SaveChoice::Cancel);
    assert!(app.editor.active().unwrap().is_dirty());
    assert!(backup_file.is_file());
    app.switch_folder(&target);
    app.answer_save_prompt(SaveChoice::Discard);
    assert_eq!(app.editor.root(), Some(target.as_path()));
    assert!(store.lock().is_some());
    assert!(!backup_file.exists());
    assert!(app.panels.sidebar.parent_tree.is_none());
    assert_eq!(
        std::fs::read_to_string(root.join("first.md")).unwrap(),
        "first"
    );
}

#[test]
fn single_file_sidebar_footer_paints_its_click_targets() {
    use crate::app::workspace::notebook::SidebarTarget;

    let (mut app, _) = single_file_app("single-file-footer");
    app.config.ui_animations = Some(false);
    app.set_sidebar(true);
    shoot(&mut app, "single-file-footer");
    assert!(app.editor.root().is_none());
    let nav = &app.panels.sidebar.navigation;
    let renderer = app.frame.renderer.as_ref().unwrap();
    let image = renderer.image().unwrap();
    let scale = renderer.scale_factor();
    for (button, target) in [
        (nav.new_note, SidebarTarget::NewNote),
        (nav.new_menu, SidebarTarget::NewMenu),
        (nav.settings, SidebarTarget::Settings),
    ] {
        let center = (button.x + button.w / 2., button.y + button.h / 2.);
        assert_eq!(app.notebook_sidebar_at(center.0, center.1), Some(target));
        // 命中区域存在时，按钮内部也必须实际画出文字或图标。
        let columns = (button.x * scale) as usize..(button.right() * scale) as usize;
        let rows = (button.y * scale) as usize..(button.bottom() * scale) as usize;
        let mut pixels = image
            .pixels
            .chunks_exact(image.width as usize)
            .skip(rows.start)
            .take(rows.len())
            .flat_map(|row| &row[columns.clone()]);
        let first = pixels.next().unwrap();
        assert!(pixels.any(|p| p != first), "{target:?} is invisible");
    }
}

#[test]
fn single_file_sidebar_new_note_uses_the_active_directory_without_mounting_it() {
    let (mut app, root) = single_file_app("single-file-new-note");
    let sub = root.join("drafts");
    std::fs::create_dir(&sub).unwrap();
    let original = sub.join("untitled.md");
    std::fs::write(&original, "original").unwrap();
    app.open_path(&original);
    app.config.ui_animations = Some(false);
    app.set_sidebar(true);
    paint(&mut app);
    let button = app.panels.sidebar.navigation.new_note;
    click(
        &mut app,
        (button.x + button.w / 2., button.y + button.h / 2.),
    );
    let created = sub.join("untitled-2.md");
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&created));
    assert!(created.is_file());
    assert_eq!(std::fs::read_to_string(original).unwrap(), "original");
    assert!(app.sidebar_tree().unwrap().row_of(&created).is_some());
    assert!(app.editor.root().is_none());
    assert!(app.state.notebook_workspaces.is_empty());
    app.new_file();
    assert!(app.editor.active().unwrap().path.is_none());
}

#[test]
fn single_file_tree_follows_save_as_and_close_across_directories() {
    let (mut app, root) = single_file_app("single-file-move-tab");
    let other = plinth_config::files::canonicalize(sample_folder("single-file-other")).unwrap();
    let id = app.editor.active().unwrap().id;
    let saved = other.join("saved.md");
    assert!(app.save_document(id, Some(saved.clone())));
    assert_eq!(
        app.sidebar_tree().unwrap().current_path(),
        Some(saved.as_path())
    );
    app.open_file_with(
        &root.join("first.md"),
        crate::app::workspace::OpenTabOptions::NEW_TAB,
    );
    assert_eq!(app.sidebar_tree().unwrap().root, root);
    app.close_tab(app.editor.active.unwrap());
    assert_eq!(app.editor.active().unwrap().id, id);
    assert_eq!(
        app.sidebar_tree().unwrap().current_path(),
        Some(saved.as_path())
    );
    assert!(app.state.notebook_workspaces.is_empty());
}

#[test]
fn single_file_closing_last_tab_leaves_a_normal_start_page() {
    let (mut app, root) = single_file_app("single-file-close-last");
    app.state.last = Some(root.clone());
    app.close_tab(app.editor.active.unwrap());
    assert!(app.is_start_home());
    assert!(app.panels.sidebar.parent_tree.is_none());
    app.save_session();
    assert_eq!(app.state.last, Some(root));
    assert!(!app.sidebar_open());
}

#[test]
fn single_file_dropping_a_known_file_does_not_promote_the_folder() {
    let (mut app, root) = single_file_app("single-file-drag");
    app.state.register_notebook(&root);
    let note = root.join("second.md");
    std::fs::write(&note, "second").unwrap();
    app.drop_plain(&note, None);
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&note));
    assert!(app.editor.root().is_none());
    assert!(app.sidebar_open());
    assert_eq!(
        app.sidebar_tree().unwrap().current_path(),
        Some(note.as_path())
    );
}

#[test]
fn single_file_cannot_switch_into_a_file() {
    let (mut app, root) = single_file_app("single-file-not-dir");
    let doc = app.editor.active().unwrap().id;
    app.switch_folder(&root.join("first.md"));
    assert!(app.editor.root().is_none());
    assert_eq!(app.editor.active().map(|d| d.id), Some(doc));
}

#[test]
fn single_file_reopening_preserves_source_mode_and_parent() {
    let (mut app, root) = single_file_app("single-file-reopen-source");
    app.set_preview_mode(plinth_editor::PreviewMode::Source);
    app.run(Command::Insert("draft ".into()));
    app.open_files(&[crate::cli::Target {
        path: root.join("first.md"),
        line: None,
        col: None,
    }]);
    assert_eq!(
        app.editor.active().unwrap().preview_mode(),
        plinth_editor::PreviewMode::Source
    );
    app.drop_plain(&root.join("first.md"), None);
    assert_eq!(
        app.editor.active().unwrap().preview_mode(),
        plinth_editor::PreviewMode::Source
    );
    assert!(app.editor.active().unwrap().is_dirty());
    assert_eq!(app.editor.documents.len(), 1);
    app.state.register_notebook(&root);
    std::fs::write(root.join("second.md"), "second").unwrap();
    app.open_files(&[crate::cli::Target {
        path: root.join("second.md"),
        line: None,
        col: None,
    }]);
    assert!(app.closing.prompt.is_none());
    assert_eq!(app.editor.documents.len(), 2);
    assert!(app.editor.root().is_none());
}

#[test]
fn single_file_new_workspace_prompts_before_replacing_dirty_tabs() {
    let (mut app, root) = single_file_app("single-file-create");
    app.run(Command::Insert("draft ".into()));
    let dest = root.join("managed");
    app.create_managed_workspace_in(&dest, "New");
    assert!(app.closing.prompt.is_some());
    app.answer_save_prompt(SaveChoice::Cancel);
    assert!(app.editor.root().is_none());
    assert!(app.editor.active().unwrap().is_dirty());
    assert!(app.state.last.is_none());
    app.create_managed_workspace_in(&dest, "New");
    app.answer_save_prompt(SaveChoice::Save);
    assert_eq!(app.editor.root(), Some(dest.as_path()));
    assert_eq!(
        std::fs::read_to_string(root.join("first.md")).unwrap(),
        "draft first"
    );
    assert_eq!(
        app.editor.active().unwrap().path,
        Some(dest.join("Welcome.md"))
    );
}

#[test]
fn single_file_auto_restored_sidebar_follows_active_tab() {
    let (mut app, root) = single_file_app("single-file-resize");
    app.sync_sidebar_for_width(1150.0, 450.0);
    assert!(!app.sidebar_open());
    let other = plinth_config::files::canonicalize(sample_folder("single-file-sibling"))
        .unwrap()
        .join("new.md");
    std::fs::write(&other, "other").unwrap();
    app.open_file_with(&other, crate::app::workspace::OpenTabOptions::NEW_TAB);
    app.sync_sidebar_for_width(450.0, 1150.0);
    assert!(app.sidebar_open());
    assert_eq!(
        app.sidebar_tree().unwrap().current_path(),
        Some(other.as_path())
    );
    let sibling = other.with_file_name("added.md");
    std::fs::write(&sibling, "another").unwrap();
    app.check_disk();
    app.poll_tree_scans();
    assert!(app.sidebar_tree().unwrap().row_of(&sibling).is_some());
    assert_eq!(
        std::fs::read_to_string(root.join("first.md")).unwrap(),
        "first"
    );
}

#[test]
fn single_file_reopen_prefers_dirty_tab_over_a_clean_copy() {
    use crate::plinth::{ExternalOpenPlan, Plinth};
    let (mut draft, root) = single_file_app("single-file-two-windows");
    draft.run(Command::Insert("draft ".into()));
    let path = root.join("first.md");
    let clean = app_with(&path, false);
    let mut windows = Plinth::new(None, None);
    let main = windows.add_detached(clean);
    let edited = windows.add_detached(draft);
    windows.set_active(main);
    let targets = [crate::cli::Target {
        path,
        line: None,
        col: None,
    }];
    assert_eq!(
        windows.external_open_plan_for_test(&targets),
        ExternalOpenPlan::ExistingWindow(edited)
    );
}

#[test]
fn single_file_a_stale_file_row_cannot_open_a_workspace() {
    let (mut app, root) = single_file_app("single-stale-row");
    let path = root.join("short.rs");
    let index = app.sidebar_tree().unwrap().row_of(&path).unwrap();
    std::fs::rename(&path, root.join("moved.rs")).unwrap();
    std::fs::create_dir(&path).unwrap();
    paint(&mut app);
    let at = tree_row_center(&app, index);
    click(&mut app, at);
    assert_eq!(
        app.editor.active().unwrap().path,
        Some(root.join("first.md"))
    );
    assert!(app.editor.root().is_none());
    assert!(app.state.notebook_workspaces.is_empty());
}

#[test]
fn single_file_last_discard_then_immediate_switch_releases_clean_slot() {
    use plinth_editor::backup::Backups;
    let (mut app, root) = single_file_app("single-file-discard-last");
    let backups = root.join("backups");
    app.backup.root = Some(backups.clone());
    app.run(Command::Insert("draft ".into()));
    super::session::back_up_now(&mut app);
    let store = Backups::new(&backups, None);
    let file = store.file_for(app.editor.active().unwrap(), "");
    assert!(file.exists());
    app.close_tab(app.editor.active.unwrap());
    app.answer_save_prompt(SaveChoice::Discard);
    app.switch_folder(&root);
    assert_eq!(app.editor.root(), Some(root.as_path()));
    assert!(!file.exists());
    let _writer =
        super::session::folderless_draft(&backups, &root.join("first.md"), "other writer ");
    let newer = std::fs::read(&file).unwrap();
    app.request_quit();
    assert_eq!(std::fs::read(&file).unwrap(), newer);
}

#[test]
fn single_file_moving_a_tab_updates_the_source_tree() {
    let (mut app, root) = single_file_app("single-file-transfer");
    let other = sample_folder("single-file-transfer-target").join("short.rs");
    app.open_file_with(&other, crate::app::workspace::OpenTabOptions::NEW_TAB);
    let id = app.editor.active().unwrap().id;
    app.take_tab_for_window(id).unwrap();
    assert_eq!(app.sidebar_tree().unwrap().root, root);
    let last = app.editor.active().unwrap().id;
    app.take_tab_for_window(last).unwrap();
    assert!(app.panels.sidebar.parent_tree.is_none());
}

#[cfg(unix)]
#[test]
fn single_file_does_not_follow_changed_folder_while_prompting() {
    let (mut app, root) = single_file_app("single-file-switch-retarget");
    let target = root.join("old");
    std::fs::create_dir(&target).unwrap();
    app.run(Command::Insert("draft ".into()));
    app.switch_folder(&target);
    std::fs::rename(&target, root.join("moved")).unwrap();
    std::os::unix::fs::symlink(&root, &target).unwrap();
    app.answer_save_prompt(SaveChoice::Discard);
    assert!(app.editor.root().is_none());
    assert!(app.editor.active().unwrap().is_dirty());
}

#[test]
fn single_file_running_app_recovers_a_closed_workspace_draft() {
    use crate::plinth::{ExternalOpenPlan, Plinth, Template};
    let (mut original, root) = single_file_app("single-file-hot-open");
    let path = root.join("first.md");
    let backup = root.join("backups");
    original.backup.root = Some(backup.clone());
    original.switch_folder(&root);
    original.open_path(&path);
    original.run(Command::Insert("draft ".into()));
    super::session::back_up_now(&mut original);
    let mut other = blank_app(false);
    other.state = original.state.clone();
    drop(original);
    let mut windows = Plinth::new(
        None,
        Some(Template {
            backup_root: Some(backup),
            config_path: None,
            state_path: None,
        }),
    );
    windows.add_detached(other);
    let targets = [crate::cli::Target {
        path,
        line: None,
        col: None,
    }];
    assert_eq!(
        windows.external_open_plan_for_test(&targets),
        ExternalOpenPlan::NewWindow(Some(root))
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn tree_export_preserves_dirty_active_note_buffer_and_selection() {
    use crate::app::export::ExportFormat;
    use plinth_core::Selection;

    let dir = plinth_config::files::canonicalize(sample_folder("tree-export-isolation")).unwrap();
    let a = dir.join("a.md");
    let b = dir.join("b.md");
    let out_md = dir.join("out-b.md");
    let out_html = dir.join("out-b.html");
    let orig_a = "# Alpha\nOriginal A\n";
    let orig_b = "# Beta\nBody B\n";
    std::fs::write(&a, orig_a).unwrap();
    std::fs::write(&b, orig_b).unwrap();

    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_path(&dir);
    app.open_path(&a);
    paint(&mut app);

    // 制造未保存修改和非空选区。
    app.run(Command::Insert("DRAFT ".into()));
    let id_a = app.editor.active().unwrap().id;
    let dirty_a = doc_text(&app);
    let sel_a = Selection::new(0, 6);
    app.editor.active_mut().unwrap().selection = sel_a;
    assert!(app.editor.active().unwrap().is_dirty());
    assert_eq!(std::fs::read_to_string(&a).unwrap(), orig_a);

    // 对未打开的 b.md 走侧栏右键导出路径。
    app.finish_export_path(ExportFormat::Markdown, b.clone(), out_md.clone());
    app.finish_export_path(ExportFormat::Html, b.clone(), out_html.clone());

    let exported_md = std::fs::read_to_string(&out_md).unwrap();
    let exported_html = std::fs::read_to_string(&out_html).unwrap();
    assert!(exported_md.contains("Beta") && exported_md.contains("Body B"));
    assert!(!exported_md.contains("Alpha") && !exported_md.contains("DRAFT"));
    assert!(exported_html.contains("Beta") && exported_html.contains("Body B"));
    assert!(!exported_html.contains("Alpha") && !exported_html.contains("DRAFT"));

    assert_eq!(app.editor.active().unwrap().id, id_a);
    assert!(app.editor.active().unwrap().is_dirty());
    assert_eq!(doc_text(&app), dirty_a);
    assert_eq!(app.editor.active().unwrap().selection, sel_a);
    assert_eq!(std::fs::read_to_string(&a).unwrap(), orig_a);

    // 后台打开 b.md 并写入未保存修改，切回 a.md 后导出 b.md 应使用最新缓冲区。
    app.open_path(&b);
    app.run(Command::Insert("UPDATED ".into()));
    let dirty_b = doc_text(&app);
    assert!(app.editor.active().unwrap().is_dirty());
    app.open_path(&a);
    app.editor.active_mut().unwrap().selection = sel_a;
    assert_eq!(app.editor.active().unwrap().id, id_a);

    let out_b_dirty = dir.join("out-b-dirty.md");
    app.finish_export_path(ExportFormat::Markdown, b.clone(), out_b_dirty.clone());
    assert_eq!(std::fs::read_to_string(&out_b_dirty).unwrap(), dirty_b);
    assert_eq!(app.editor.active().unwrap().id, id_a);
    assert_eq!(app.editor.active().unwrap().selection, sel_a);
    assert_eq!(std::fs::read_to_string(&a).unwrap(), orig_a);
    assert_eq!(std::fs::read_to_string(&b).unwrap(), orig_b);

    // 导出不存在的文件时报告错误，不影响活动文档 a.md。
    let missing = dir.join("missing.md");
    let out_missing = dir.join("out-missing.md");
    app.finish_export_path(ExportFormat::Markdown, missing, out_missing.clone());
    assert!(!out_missing.exists());
    assert_eq!(app.editor.active().unwrap().id, id_a);
    assert_eq!(app.editor.active().unwrap().selection, sel_a);
    assert_eq!(app.notice.kind, crate::app::NoticeKind::Error);
    assert!(app.notice.text.is_some());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn encoding_commands_guard_target_document_and_preserve_state_on_cancel() {
    use crate::app::input::context_menu::MenuTarget;
    use plinth_core::Selection;

    let dir = plinth_config::files::canonicalize(sample_folder("encoding-guard")).unwrap();
    let a = dir.join("a.md");
    let b = dir.join("b.md");
    let orig_a = "# Alpha\nLine A\n";
    let orig_b = "# Beta\nLine B\n";
    std::fs::write(&a, orig_a).unwrap();
    std::fs::write(&b, orig_b).unwrap();

    let mut app = blank_app(false);
    app.open_path(&a);
    app.run(Command::Insert("UNSAVED ".into()));
    let id_a = app.editor.active().unwrap().id;
    let enc_a = app.editor.active().unwrap().encoding;
    let dirty_a = doc_text(&app);
    let sel_a = Selection::new(0, 7);
    app.editor.active_mut().unwrap().selection = sel_a;

    // 打开编码选择菜单后取消，未保存内容、选区与磁盘字节均不变。
    app.open_encoding_action_menu(true);
    assert_eq!(
        app.overlays.context_menu.as_ref().map(|m| m.target.clone()),
        Some(MenuTarget::ReopenEncoding(id_a))
    );
    app.dismiss_popup();
    assert!(app.overlays.context_menu.is_none());
    assert_eq!(app.editor.active().unwrap().id, id_a);
    assert_eq!(app.editor.active().unwrap().selection, sel_a);
    assert_eq!(doc_text(&app), dirty_a);
    assert_eq!(std::fs::read_to_string(&a).unwrap(), orig_a);

    // 切到 b.md 后向旧 id_a 投递过期编码命令，守卫必须忽略。
    app.open_path(&b);
    let id_b = app.editor.active().unwrap().id;
    let enc_b = app.editor.active().unwrap().encoding;
    assert_ne!(id_a, id_b);

    app.run_status_command(MenuCommand::SaveEncoding(0), id_a);
    app.run_status_command(MenuCommand::ReopenEncoding(0), id_a);

    let doc_a = app.editor.document(id_a).unwrap();
    let doc_b = app.editor.document(id_b).unwrap();
    assert_eq!(doc_a.encoding, enc_a);
    assert_eq!(doc_b.encoding, enc_b);
    assert_eq!(doc_a.text().rope().unwrap().to_string(), dirty_a);
    assert_eq!(doc_b.text().rope().unwrap().to_string(), orig_b);
    assert_eq!(std::fs::read_to_string(&a).unwrap(), orig_a);
    assert_eq!(std::fs::read_to_string(&b).unwrap(), orig_b);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unexposed_keymap_action_ids_remain_resolvable_and_bound() {
    for action in [
        Action::SelectAllMatches,
        Action::ColumnSelectUp,
        Action::ColumnSelectDown,
        Action::ColumnSelectLeft,
        Action::ColumnSelectRight,
    ] {
        let id = action.id();
        assert_eq!(
            Action::from_id(&id),
            Some(action),
            "action ID {id} must round-trip for persisted keymaps"
        );
    }
}

#[test]
fn doc_more_menu_focuses_on_active_document_and_offers_full_export() {
    use crate::app::desktop_menu::spec::{DesktopEntry, view_entries};
    use crate::app::input::context_menu::MenuEntry;

    let dir = plinth_config::files::canonicalize(sample_folder("doc-more-focused")).unwrap();
    let note = dir.join("note.md");
    std::fs::write(&note, "# Note\n").unwrap();

    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_path(&dir);
    app.open_path(&note);
    paint(&mut app);

    assert!(app.sidebar_footer_present());
    let entries = app.doc_more_menu_entries();
    assert!(!MenuEntry::offers(
        &entries,
        MenuCommand::DesktopAction(Action::AlwaysOnTop)
    ));
    assert!(!MenuEntry::offers(
        &entries,
        MenuCommand::DesktopAction(Action::ToggleStatusBar)
    ));
    assert!(!MenuEntry::offers(
        &entries,
        MenuCommand::DesktopAction(Action::Settings)
    ));
    let has_preset_submenu = entries.iter().any(|e| match e {
        MenuEntry::Submenu(title, _, _) => title == plinth_i18n::t!("menu-layout-preset-group"),
        _ => false,
    });
    assert!(!has_preset_submenu);

    let export = entries
        .iter()
        .find_map(|e| match e {
            MenuEntry::Submenu(title, _, items)
                if title == plinth_i18n::t!("menu-export-group") =>
            {
                Some(items.as_slice())
            }
            _ => None,
        })
        .expect("export submenu");
    assert!(MenuEntry::offers(
        export,
        MenuCommand::DesktopAction(Action::ExportImage)
    ));
    assert!(export.iter().any(|e| matches!(
        e,
        MenuEntry::Item(
            MenuCommand::DesktopAction(Action::ExportLastSettings),
            false
        )
    )));
    assert!(MenuEntry::offers(
        export,
        MenuCommand::DesktopAction(Action::OpenExportSettings)
    ));
    app.tasks.last_export_format = Some(crate::app::export::ExportFormat::Pdf);
    let after_export = app.doc_more_menu_entries();
    let export_after = after_export
        .iter()
        .find_map(|e| match e {
            MenuEntry::Submenu(title, _, items)
                if title == plinth_i18n::t!("menu-export-group") =>
            {
                Some(items.as_slice())
            }
            _ => None,
        })
        .expect("export submenu");
    assert!(MenuEntry::offers(
        export_after,
        MenuCommand::DesktopAction(Action::ExportLastSettings)
    ));

    // 收起侧栏后，右上角更多菜单动态补上「设置…」兜底入口。
    app.set_sidebar(false);
    paint(&mut app);
    assert!(!app.sidebar_footer_present());
    let collapsed = app.doc_more_menu_entries();
    assert!(MenuEntry::offers(
        &collapsed,
        MenuCommand::DesktopAction(Action::Settings)
    ));

    // 主菜单「视图」承接布局预设子菜单。
    let view = view_entries(false);
    let view_presets = view.iter().find_map(|e| match e {
        DesktopEntry::Submenu(title, _, items)
            if title() == plinth_i18n::t!("menu-layout-preset-group") =>
        {
            Some(items)
        }
        _ => None,
    });
    assert!(view_presets.is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn desktop_menus_follow_ellipsis_grouping_and_platform_rules() {
    use crate::app::desktop_menu::spec::{
        DesktopEntry, action_title, edit_entries, file_entries, format_entries, view_entries,
    };

    // Ellipsis honesty (M1).
    assert!(action_title(Action::ExportLastSettings).ends_with('…'));
    assert!(action_title(Action::ChangeEndOfLine).ends_with('…'));
    assert!(!action_title(Action::MarkdownImage).ends_with('…'));

    // View panel noun titles (M3).
    assert_eq!(
        action_title(Action::ShowOutline),
        plinth_i18n::t!("menu-outline")
    );
    assert_eq!(
        action_title(Action::ShowFiles),
        plinth_i18n::t!("menu-files-panel")
    );

    // Edit: no single-item "Paste From" submenu; MarkdownPastePlain is top-level; ChangeEndOfLine is in Transform Text.
    let edit = edit_entries();
    assert!(
        edit.iter()
            .any(|e| matches!(e, DesktopEntry::Command(Action::MarkdownPastePlain)))
    );
    assert!(edit.iter().any(|e| match e {
        DesktopEntry::Submenu(title, _, items)
            if title() == plinth_i18n::t!("menu-transform-text-group") =>
        {
            items
                .iter()
                .any(|c| matches!(c, DesktopEntry::Command(Action::ChangeEndOfLine)))
        }
        _ => false,
    }));
    assert!(edit.iter().any(|e| match e {
        DesktopEntry::Submenu(title, _, _) => {
            title() == plinth_i18n::t!("menu-insert-template-date-group")
        }
        _ => false,
    }));
    assert!(edit.iter().any(|e| match e {
        DesktopEntry::Submenu(title, _, _) => {
            title() == plinth_i18n::t!("menu-typing-preferences-group")
        }
        _ => false,
    }));

    // Format > Insert has no duplicate date command.
    let format = format_entries();
    let format_insert = format
        .iter()
        .find_map(|e| match e {
            DesktopEntry::Submenu(title, _, items)
                if title() == plinth_i18n::t!("menu-insert-group") =>
            {
                Some(items)
            }
            _ => None,
        })
        .expect("format insert submenu");
    assert!(
        !format_insert
            .iter()
            .any(|e| matches!(e, DesktopEntry::Command(Action::MarkdownInsertDate)))
    );

    // File still keeps ExportLastSettings.
    let file = file_entries(false);
    assert!(file.iter().any(|e| match e {
        DesktopEntry::Submenu(title, _, items)
            if title() == plinth_i18n::t!("menu-export-group") =>
        {
            items
                .iter()
                .any(|c| matches!(c, DesktopEntry::Command(Action::ExportLastSettings)))
        }
        _ => false,
    }));

    // View: Terminal moved to top-level panels; AlwaysOnTop only in non-macOS view menu.
    let mac_view = view_entries(false);
    let win_view = view_entries(true);
    #[cfg(not(target_arch = "wasm32"))]
    {
        assert!(
            mac_view
                .iter()
                .any(|e| matches!(e, DesktopEntry::Command(Action::ToggleTerminalPanel)))
        );
        assert!(
            mac_view
                .iter()
                .any(|e| matches!(e, DesktopEntry::Command(Action::EnableTerminal)))
        );
    }
    assert!(
        !mac_view
            .iter()
            .any(|e| matches!(e, DesktopEntry::Command(Action::AlwaysOnTop)))
    );
    assert!(
        win_view
            .iter()
            .any(|e| matches!(e, DesktopEntry::Command(Action::AlwaysOnTop)))
    );
}

#[test]
fn context_menus_and_command_search_aliases_follow_target_rules() {
    use crate::app::input::context_menu::{EditorMenuState, MenuEntry, editor_menu, tree_menu};
    use crate::app::input::palette::action_rank;
    use crate::keymap::{Os, Row, row_matches};
    use plinth_editor::{EntryKind, QuickQuery};

    // Source mode right-click: Markdown omits CopyReference and leads with clipboard.
    let md_menu = editor_menu(EditorMenuState {
        editable: true,
        bookmarked: false,
        is_markdown: true,
    });
    assert!(matches!(
        md_menu.first(),
        Some(MenuEntry::Item(MenuCommand::Cut, true))
    ));
    assert!(MenuEntry::offers(&md_menu, MenuCommand::PastePlain));
    assert!(MenuEntry::offers(&md_menu, MenuCommand::SelectAll));
    assert!(!MenuEntry::offers(&md_menu, MenuCommand::CopyReference));

    let code_menu = editor_menu(EditorMenuState {
        editable: true,
        bookmarked: false,
        is_markdown: false,
    });
    assert!(MenuEntry::offers(&code_menu, MenuCommand::CopyReference));

    // Classic file tree file menu: includes split actions, omits creation items.
    let file_tree = tree_menu(Some(EntryKind::File), true);
    assert!(MenuEntry::offers(
        &file_tree,
        MenuCommand::TreeOpenSplitRight
    ));
    assert!(MenuEntry::offers(
        &file_tree,
        MenuCommand::TreeOpenSplitDown
    ));
    assert!(!MenuEntry::offers(&file_tree, MenuCommand::NewFile));
    assert!(!MenuEntry::offers(&file_tree, MenuCommand::NewFolder));

    // Folder menu still offers creation items.
    let dir_tree = tree_menu(Some(EntryKind::Dir), true);
    assert!(MenuEntry::offers(&dir_tree, MenuCommand::NewFile));

    // Command Palette matches cross-entry aliases and desktop menu titles.
    let mut q_prefs = QuickQuery::new("偏好设置");
    assert!(action_rank(&mut q_prefs, Action::Settings).is_some());
    let mut q_width = QuickQuery::new("正文宽度");
    assert!(action_rank(&mut q_width, Action::Settings).is_some());
    let mut q_trash = QuickQuery::new("移到废纸篓");
    assert!(action_rank(&mut q_trash, Action::DeleteFile).is_some());
    let mut q_backup = QuickQuery::new("backup");
    assert!(action_rank(&mut q_backup, Action::LocalHistory).is_some());
    let mut q_outline = QuickQuery::new("大纲");
    assert!(action_rank(&mut q_outline, Action::ShowOutline).is_some());

    // Keyboard shortcuts page matches cross-entry aliases too.
    let dummy_row = |action: Action| Row {
        action,
        when: crate::keymap::When::Global,
        keys: Vec::new(),
        display_keys: Vec::new(),
    };
    assert!(row_matches(
        &dummy_row(Action::SplitRight),
        "左右分屏",
        Os::Mac,
        false
    ));
    assert!(row_matches(
        &dummy_row(Action::MarkdownSourceMode),
        "wysiwyg",
        Os::Mac,
        false
    ));
    assert!(row_matches(
        &dummy_row(Action::DeleteFile),
        "trash",
        Os::Mac,
        false
    ));
}

#[test]
fn doc_more_menu_embeds_live_inline_text_width_capsule() {
    use crate::app::input::context_menu::{PopupHit, PopupRow};
    use plinth_config::TextWidth;
    use winit::keyboard::{Key, NamedKey};

    let dir = plinth_config::files::canonicalize(sample_folder("doc-more-inline-width")).unwrap();
    let note = dir.join("note.md");
    std::fs::write(&note, "# Note\n\nParagraph text for width check.\n").unwrap();

    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_path(&dir);
    app.open_path(&note);
    app.config.markdown_text_width = Some(TextWidth::Standard);
    paint(&mut app);

    app.open_doc_more_menu();
    paint(&mut app);

    let popup = app
        .overlays
        .context_menu
        .as_ref()
        .and_then(|m| m.popup.as_ref())
        .expect("DocumentMore should render via CPUI PopupMenu");
    assert!(matches!(popup.levels[0].rows[0], PopupRow::TextWidth(true)));
    let wide_rect = popup.levels[0]
        .hits
        .rect_of(&PopupHit::TextWidth(TextWidth::Wide))
        .expect("Wide segment hit rect");
    let mut right = 0.0;
    for choice in [
        TextWidth::Narrow,
        TextWidth::Standard,
        TextWidth::Wide,
        TextWidth::Full,
    ] {
        let rect = popup.levels[0]
            .hits
            .rect_of(&PopupHit::TextWidth(choice))
            .unwrap();
        assert!(rect.x >= right, "out of order: {choice:?}");
        right = rect.right();
    }

    // Clicking Wide updates config in place without dismissing the menu.
    app.pointer.mouse = (
        wide_rect.x + wide_rect.w * 0.5,
        wide_rect.y + wide_rect.h * 0.5,
    );
    assert!(app.popup_mouse_down(winit::event::MouseButton::Left));
    assert_eq!(app.config.markdown_text_width, Some(TextWidth::Wide));
    assert_eq!(app.slider_value(Setting::ContentWidth), 2.0);
    assert_eq!(app.markdown_content_width(), plinth_richtext::WIDE_WIDTH);
    assert!(app.overlays.context_menu.is_some());

    // Keyboard ArrowDown selects row 0; ArrowRight steps Wide -> Full live; Enter dismisses.
    assert!(app.popup_logical_key(&Key::Named(NamedKey::ArrowDown)));
    assert_eq!(
        app.overlays
            .context_menu
            .as_ref()
            .and_then(|m| m.popup.as_ref())
            .and_then(|p| p.levels[0].hover),
        Some(0)
    );
    assert!(app.popup_logical_key(&Key::Named(NamedKey::ArrowRight)));
    assert_eq!(app.config.markdown_text_width, Some(TextWidth::Full));
    assert_eq!(app.slider_value(Setting::ContentWidth), 3.0);
    assert_eq!(app.markdown_content_width(), f32::MAX);
    assert!(app.overlays.context_menu.is_some());
    assert!(app.popup_logical_key(&Key::Named(NamedKey::Enter)));
    assert!(app.overlays.context_menu.is_none());

    // Narrow 420px window still lays out DocumentMore and expands Export submenu inside bounds.
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(420.0, 560.0, SCALE);
    app.relayout();
    app.open_doc_more_menu();
    paint(&mut app);
    let export_rect = app
        .overlays
        .context_menu
        .as_ref()
        .and_then(|m| m.popup.as_ref())
        .and_then(|p| {
            let idx = p.levels[0].rows.iter().position(|r| {
                matches!(r, PopupRow::Submenu { label, .. } if label.title == plinth_i18n::t!("menu-export-group"))
            })?;
            p.levels[0].row_rects.get(idx).copied()
        })
        .expect("export submenu row rect");
    app.pointer.mouse = (
        export_rect.x + export_rect.w * 0.5,
        export_rect.y + export_rect.h * 0.5,
    );
    assert!(app.popup_mouse_down(winit::event::MouseButton::Left));
    paint(&mut app);
    let narrow_popup = app
        .overlays
        .context_menu
        .as_ref()
        .and_then(|m| m.popup.as_ref())
        .unwrap();
    assert!(narrow_popup.levels.len() >= 2);
    let sub_rect = narrow_popup.levels[1].rect;
    assert!(
        sub_rect.x >= 0.0 && sub_rect.right() <= 420.0,
        "export submenu {sub_rect:?} must fit inside 420px narrow window"
    );

    // Non-Markdown files show the TextWidth row disabled and non-interactive.
    let json = dir.join("config.json");
    std::fs::write(&json, "{}\n").unwrap();
    app.open_path(&json);
    paint(&mut app);
    app.open_doc_more_menu();
    paint(&mut app);
    assert!(matches!(
        app.doc_more_menu_entries()[0],
        crate::app::input::context_menu::MenuEntry::TextWidth(false)
    ));
    let json_popup = app
        .overlays
        .context_menu
        .as_ref()
        .and_then(|m| m.popup.as_ref())
        .expect("DocumentMore popup for JSON file");
    assert!(matches!(
        json_popup.levels[0].rows[0],
        PopupRow::TextWidth(false)
    ));
    assert!(!json_popup.levels[0].rows[0].selectable());
    assert!(
        json_popup.levels[0]
            .hits
            .rect_of(&PopupHit::TextWidth(TextWidth::Wide))
            .is_none()
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tree_double_click_setting_controls_standalone_vs_current_window() {
    let dir = plinth_config::files::canonicalize(sample_folder("tree-double-click")).unwrap();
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
        app.set_segmented_choice(crate::layout::Setting::TreeDoubleClick, 1);
        assert_eq!(
            app.effective_tree_double_click(),
            plinth_config::TreeDoubleClick::CurrentWindow
        );
        paint(app);
    }

    let app = plinth.app(key);
    let row = app
        .editor
        .workspace
        .as_ref()
        .unwrap()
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
    assert!(
        !requests
            .iter()
            .any(|r| matches!(r, Request::OpenStandaloneFile(_))),
        "CurrentWindow preference must not open a standalone window: {requests:?}"
    );
    let app = plinth.app(key);
    assert_eq!(
        app.editor.active().and_then(|d| d.path.as_deref()),
        Some(second.as_path())
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn note_first_file_menu_omits_creation_entries_from_file_ops() {
    use crate::app::input::context_menu::MenuEntry;

    let dir = plinth_config::files::canonicalize(sample_folder("note-first-trim")).unwrap();
    let note = dir.join("note.md");
    std::fs::write(&note, "# Note\n").unwrap();

    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_path(&dir);
    app.open_path(&note);
    paint(&mut app);

    let file_menu = app.tree_menu_entries(Some(&note));
    let file_ops = file_menu
        .iter()
        .find_map(|e| match e {
            MenuEntry::Submenu(title, _, items)
                if title == plinth_i18n::t!("menu-tree-file-ops-group") =>
            {
                Some(items.as_slice())
            }
            _ => None,
        })
        .expect("file_ops submenu");
    for cmd in [
        MenuCommand::NewFile,
        MenuCommand::NewFromTemplate,
        MenuCommand::NewBase,
        MenuCommand::NewFolder,
    ] {
        assert!(
            !MenuEntry::offers(file_ops, cmd),
            "single-file file_ops should not repeat {cmd:?}"
        );
    }

    let root_menu = app.tree_menu_entries(None);
    assert!(MenuEntry::offers(&root_menu, MenuCommand::NewFile));
    assert!(MenuEntry::offers(&root_menu, MenuCommand::NewFolder));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn semantic_menu_anchor_icons_use_distinct_standard_glyphs() {
    use crate::app::desktop_menu::spec::{MenuAnchorIcon, action_icon};
    use crate::icons::UiIcon;

    assert_eq!(MenuAnchorIcon::Save.icon(), UiIcon::Save);
    assert_eq!(MenuAnchorIcon::Export.icon(), UiIcon::ShareExport);
    assert_eq!(MenuAnchorIcon::Download.icon(), UiIcon::Download);
    assert_eq!(
        action_icon(Action::MarkdownSourceMode),
        Some(MenuAnchorIcon::Code)
    );
    assert_eq!(
        action_icon(Action::ShowOutline),
        Some(MenuAnchorIcon::Outline)
    );
    assert_eq!(
        action_icon(Action::LocalHistory),
        Some(MenuAnchorIcon::History)
    );
    assert_eq!(
        action_icon(Action::RenameFile),
        Some(MenuAnchorIcon::Rename)
    );
}

#[cfg(target_os = "macos")]
#[test]
fn macos_doc_more_prepare_menu_embeds_segmented_text_width_and_keeps_command_tags_aligned() {
    use crate::app::input::context_menu::{MenuCommand, MenuEntry};
    use plinth_config::TextWidth;

    let dir =
        plinth_config::files::canonicalize(sample_folder("doc-more-native-seg-tags")).unwrap();
    let note = dir.join("note.md");
    std::fs::write(&note, "# Note\n\nBody.\n").unwrap();

    let mut app = blank_app(false);
    app.open_path(&dir);
    app.open_path(&note);
    app.config.markdown_text_width = Some(TextWidth::Wide);

    let entries = app.doc_more_menu_entries();
    let prepared = app.prepare_menu(&entries, crate::keymap::Context::Editor, true, &mut 0);

    let expected_labels = vec![
        plinth_i18n::t!("settings-text-width-narrow"),
        plinth_i18n::t!("settings-text-width-standard"),
        plinth_i18n::t!("settings-text-width-wide"),
        plinth_i18n::t!("settings-text-width-full"),
    ];
    let first = prepared[0].as_ref().expect("TextWidth row");
    assert_eq!(first.segmented.as_ref(), Some(&(expected_labels, 2)));
    assert_eq!(first.tag, 0);
    assert!(first.children.is_empty());

    fn walk(
        items: &[Option<crate::app::input::context_menu::Prepared>],
        entries: &[MenuEntry],
        seen_tags: &mut Vec<isize>,
    ) {
        for item in items.iter().flatten() {
            if item.tag > 0 {
                assert!(
                    MenuEntry::command_at(entries, item.tag).is_some(),
                    "prepared tag {} has no matching command",
                    item.tag
                );
                seen_tags.push(item.tag);
            }
            walk(&item.children, entries, seen_tags);
        }
    }
    let mut seen_tags = Vec::new();
    walk(&prepared, &entries, &mut seen_tags);
    assert!(!seen_tags.is_empty());
    assert_eq!(
        MenuEntry::command_at(&entries, 1),
        Some(MenuCommand::DesktopAction(Action::MarkdownLivePreview))
    );
    assert_eq!(
        MenuEntry::command_at(&entries, 2),
        Some(MenuCommand::DesktopAction(Action::MarkdownSourceView))
    );
    assert_eq!(
        MenuEntry::command_at(&entries, 3),
        Some(MenuCommand::DesktopAction(Action::MarkdownSplitPreview))
    );
}

#[test]
fn markdown_edit_mode_submenu_and_split_preview_preserve_state_and_narrow_fallback() {
    use crate::app::input::context_menu::{MenuCommand, MenuEntry};
    use crate::app::lifecycle::relayout::SPLIT_MIN;
    use plinth_core::Selection;
    use plinth_editor::{Command, PreviewMode};

    let dir = sample_folder("md-split-menu");
    let path = dir.join("note.md");
    let mut body = String::from("# Title\n\n");
    for i in 0..80 {
        body.push_str(&format!("Paragraph {i} with editable content.\n\n"));
    }
    std::fs::write(&path, &body).unwrap();

    let mut app = app_with(&path, false);
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
    app.set_preview_mode(PreviewMode::Preview);
    settle_markdown(&mut app, 8);

    // Doc ··· menu and View menu both offer the Edit Mode submenu with the 3 modes.
    let more = app.doc_more_menu_entries();
    assert!(more.iter().any(|entry| matches!(
        entry,
        MenuEntry::Submenu(title, _, children)
            if title == plinth_i18n::t!("menu-edit-mode-group")
                && children.iter().any(|c| matches!(c, MenuEntry::Item(MenuCommand::DesktopAction(Action::MarkdownLivePreview), true)))
                && children.iter().any(|c| matches!(c, MenuEntry::Item(MenuCommand::DesktopAction(Action::MarkdownSourceView), true)))
                && children.iter().any(|c| matches!(c, MenuEntry::Item(MenuCommand::DesktopAction(Action::MarkdownSplitPreview), true)))
    )));
    let view = crate::app::desktop_menu::spec::view_entries(false);
    assert!(view.iter().any(|entry| matches!(
        entry,
        crate::app::desktop_menu::spec::DesktopEntry::Submenu(title, _, children)
            if title() == plinth_i18n::t!("menu-edit-mode-group")
                && children.len() == 3
    )));
    assert!(app.desktop_menu_state(Action::MarkdownLivePreview).checked);
    assert!(!app.desktop_menu_state(Action::MarkdownSourceView).checked);
    assert!(!app.desktop_menu_state(Action::MarkdownSplitPreview).checked);
    assert!(!app.preview_switch_available());

    // Edit in the middle of the document while in live preview.
    let mid = body.find("Paragraph 40").unwrap();
    let mid_char = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .byte_to_char(mid);
    app.editor.active_mut().unwrap().selection = Selection::point(mid_char);
    app.run(Command::Insert("UPDATED ".into()));
    let after_insert = doc_text(&app);
    let sel_after_insert = app.editor.active().unwrap().selection;
    assert!(app.editor.active().unwrap().is_dirty());

    // Enter Split Preview via command action.
    assert!(app.run_action(Action::MarkdownSplitPreview));
    settle_markdown(&mut app, 8);
    assert_eq!(
        app.editor.active().unwrap().preview_mode(),
        PreviewMode::Split
    );
    assert!(app.layout.split.w > 0.0);
    assert_eq!(app.focus, crate::app::Focus::Editor);
    assert!(app.desktop_menu_state(Action::MarkdownSplitPreview).checked);
    assert!(app.desktop_menu_state(Action::MarkdownSplitPreview).enabled);
    assert!(!app.desktop_menu_state(Action::MarkdownLivePreview).checked);
    assert!(!app.desktop_menu_state(Action::MarkdownSourceView).checked);
    assert!(app.editor.active().unwrap().is_dirty());
    assert_eq!(app.editor.active().unwrap().selection, sel_after_insert);
    assert_eq!(doc_text(&app), after_insert);
    assert!(app.preview.markdown.area.w > 0.0);
    assert_eq!(app.preview.markdown.area, app.layout.split);

    // Editing in Split source updates the same document and preserves undo.
    app.run(Command::Insert("SPLIT ".into()));
    assert!(doc_text(&app).contains("UPDATED SPLIT Paragraph 40"));
    settle_markdown(&mut app, 8);
    assert!(
        app.preview
            .markdown
            .session
            .layout
            .as_ref()
            .unwrap()
            .full_text()
            .contains("UPDATED SPLIT Paragraph 40")
    );
    let scroll_in_split = app.editor.active().unwrap().scroll_line;

    // Return to Live Preview; edits, selection, undo history, and focus survive.
    assert!(app.run_action(Action::MarkdownLivePreview));
    settle_markdown(&mut app, 8);
    assert_eq!(
        app.editor.active().unwrap().preview_mode(),
        PreviewMode::Preview
    );
    assert_eq!(app.focus, crate::app::Focus::Editor);
    assert!(app.desktop_menu_state(Action::MarkdownLivePreview).checked);
    assert!(doc_text(&app).contains("UPDATED SPLIT Paragraph 40"));
    app.run(Command::Undo);
    assert_eq!(doc_text(&app), after_insert);
    app.run(Command::Undo);
    assert_eq!(doc_text(&app), body);
    assert!(scroll_in_split >= 0.0);

    let resize = |app: &mut App, width: f32, height: f32| {
        app.frame
            .renderer
            .as_mut()
            .unwrap()
            .resize_offscreen(width, height, 1.0);
        app.relayout();
    };

    // Narrow window: shrinking an active Split pane falls back to Source in effective mode and menu.
    assert!(app.run_action(Action::MarkdownSplitPreview));
    settle_markdown(&mut app, 8);
    assert!(app.desktop_menu_state(Action::MarkdownSplitPreview).checked);
    let narrow_w = (SPLIT_MIN * 2.0 - 40.0).max(320.0);
    resize(&mut app, narrow_w, 720.0);
    assert_eq!(app.layout.split.w, 0.0);
    assert!(!app.markdown_split_fits());
    assert_eq!(app.effective_markdown_mode(), Some(PreviewMode::Source));
    assert!(!app.desktop_menu_state(Action::MarkdownSplitPreview).checked);
    assert!(!app.desktop_menu_state(Action::MarkdownSplitPreview).enabled);
    assert!(app.desktop_menu_state(Action::MarkdownSourceView).checked);

    // Widening restores Split seamlessly.
    resize(&mut app, 1280.0, 800.0);
    assert!(app.layout.split.w > 0.0);
    assert!(app.markdown_split_fits());
    assert_eq!(app.effective_markdown_mode(), Some(PreviewMode::Split));
    assert!(app.desktop_menu_state(Action::MarkdownSplitPreview).checked);
    assert!(app.desktop_menu_state(Action::MarkdownSplitPreview).enabled);

    // Explicitly invoking MarkdownSplitPreview in a narrow window does not fake Split mode.
    assert!(app.run_action(Action::MarkdownLivePreview));
    resize(&mut app, narrow_w, 720.0);
    assert!(app.run_action(Action::MarkdownSplitPreview));
    assert_eq!(
        app.editor.active().unwrap().preview_mode(),
        PreviewMode::Preview
    );
    assert_eq!(
        app.status.message.as_deref(),
        Some(plinth_i18n::t!("preview-split-too-narrow"))
    );

    let _ = std::fs::remove_dir_all(&dir);
}
