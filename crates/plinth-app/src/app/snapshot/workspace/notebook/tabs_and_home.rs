use super::*;

#[test]
fn sidebar_locate_button_reveals_only_on_button_hover() {
    let (mut app, root) = note_app("sidebar-locate-hover");
    app.config.ui_animations = Some(false);
    app.open_path(&root.join("薄荷.md"));
    paint(&mut app);

    let editor = app.layout.editor;
    app.on_mouse_move(editor.x + editor.w * 0.5, editor.y + editor.h * 0.5);
    paint(&mut app);
    let locate = app.panels.sidebar.navigation.locate;
    let settings = app.panels.sidebar.navigation.settings;
    assert!(locate.w > 0.0);
    assert!(!app.sidebar_locate_present());
    assert_eq!(app.sidebar_locate_hover_opacity(), 0.0);

    let sidebar = app.layout.sidebar;
    app.on_mouse_move(sidebar.x + sidebar.w * 0.5, sidebar.y + sidebar.h * 0.5);
    paint(&mut app);
    assert!(!app.sidebar_locate_present());
    assert_eq!(app.sidebar_locate_hover_opacity(), 0.0);

    app.on_mouse_move(settings.x + settings.w * 0.5, settings.y + settings.h * 0.5);
    paint(&mut app);
    assert!(!app.sidebar_locate_present());
    assert_eq!(app.sidebar_locate_hover_opacity(), 0.0);

    app.on_mouse_move(locate.x + locate.w * 0.5, locate.y + locate.h * 0.5);
    paint(&mut app);
    assert!(app.sidebar_locate_present());
    assert_eq!(app.sidebar_locate_hover_opacity(), 1.0);

    app.on_mouse_move(sidebar.x + sidebar.w * 0.5, sidebar.y + sidebar.h * 0.5);
    paint(&mut app);
    assert!(!app.sidebar_locate_present());
    assert_eq!(app.sidebar_locate_hover_opacity(), 0.0);

    app.on_mouse_move(locate.x + locate.w * 0.5, locate.y + locate.h * 0.5);
    paint(&mut app);
    assert_eq!(app.sidebar_locate_hover_opacity(), 1.0);
    app.cursor_left();
    paint(&mut app);
    assert_eq!(app.sidebar_locate_hover_opacity(), 0.0);

    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn notebook_defaults_to_new_tab_and_restores_it_on_last_doc_close() {
    use crate::app::StartAction as Entry;
    let (mut app, root) = note_app("minc-default-home-tab");
    let mint = root.join("薄荷.md");
    shoot(&mut app, "start-workspace");
    let hit = |app: &App, entry: Entry| app.hits.start.rect_of(&entry).unwrap();
    assert!(app.new_tab_shown());
    assert_eq!(app.panels.sidebar.navigation.locate.w, 0.);
    assert_eq!(app.editor.documents.len(), 1);
    assert!(app.hits.tabs.is_empty() && app.tabs.new_tab.w > 0.0);
    assert_eq!(
        app.hits
            .start
            .entries()
            .map(|(_, entry)| *entry)
            .collect::<Vec<_>>(),
        [
            Entry::QuickOpen,
            Entry::NewFile,
            Entry::OpenFolder,
            Entry::Settings,
            Entry::ToggleRecent
        ]
    );
    let field = hit(&app, Entry::QuickOpen);
    press(&mut app, field);
    assert!(app.product_search_dialog());
    let dialog = app.layout.picker;
    app.close_picker();
    assert!(app.run_action(crate::keymap::Action::QuickOpen));
    assert_eq!(app.layout.picker, dialog);
    app.close_picker();
    app.open_path(&mint);
    paint(&mut app);
    assert_eq!(app.editor.documents.len(), 1);
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&mint));
    let locate = app.panels.sidebar.navigation.locate;
    assert!(locate.w > 0.);
    app.new_tab();
    assert_eq!(app.panels.sidebar.navigation.locate.w, 0.);
    app.close_tab(1);
    paint(&mut app);
    assert!(app.panels.sidebar.navigation.locate.w > 0.);
    app.close_tab(0);
    paint(&mut app);
    assert!(app.new_tab_shown());
    assert_eq!(app.panels.sidebar.navigation.locate.w, 0.);
    assert_eq!(
        app.notebook_sidebar_at(locate.x + locate.w / 2., locate.y + locate.h / 2.),
        Some(crate::app::workspace::notebook::SidebarTarget::Background)
    );
    assert!(app.history.start_recent_expanded);
    let recent = hit(&app, Entry::ToggleRecent);
    press(&mut app, recent);
    assert!(!app.history.start_recent_expanded);
    press(&mut app, recent);
    assert!(app.history.start_recent_expanded);
    assert_eq!(field, hit(&app, Entry::QuickOpen));
    shoot(&mut app, "start-recent");
    let file = hit(&app, Entry::RecentFile(0));
    press(&mut app, file);
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&mint));
    let doc = app.editor.active().unwrap().id;
    let blank = (app.layout.tree.x + 24.0, app.layout.tree.bottom() - 10.0);
    click(&mut app, blank);
    paint(&mut app);
    assert!(!app.new_tab_shown());
    assert_eq!(app.editor.documents.len(), 1);
    assert_eq!(app.editor.active().unwrap().id, doc);
    app.pointer.last_click = None;
    click(&mut app, blank);
    assert!(!app.new_tab_shown());
    assert_eq!(app.editor.documents.len(), 1);
    assert_eq!(app.editor.active().unwrap().id, doc);
    app.activate_tab(0);
    paint(&mut app);
    app.pointer.last_click = None;
    click(&mut app, blank);
    assert!(!app.new_tab_shown());
    assert_eq!(app.editor.documents.len(), 1);
    assert_eq!(app.editor.active().unwrap().id, doc);
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn start_page_without_workspace_opens_recent_folders_and_new_documents() {
    use crate::app::StartAction as Entry;
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    let dir = sample_folder("start-recent-folder");
    app.state.recent.push(dir.clone());
    app.relayout();
    shoot(&mut app, "start-empty");
    let behind = app.hits.start.clone();
    let new_file = behind.rect_of(&Entry::NewFile).unwrap();
    assert!(app.is_start_home());
    assert!(!app.sidebar_open());
    assert!(app.sidebar_button_shown());
    app.toggle_sidebar();
    app.panels.sidebar.motion = None;
    app.relayout();
    paint(&mut app);
    assert!(app.sidebar_open());
    assert_eq!(app.panels.sidebar.navigation.recent.len(), 1);
    app.press_notebook_sidebar(crate::app::workspace::notebook::SidebarTarget::ForgetRecent(0));
    assert!(app.state.recent.is_empty());
    app.state.recent.push(dir.clone());
    app.toggle_sidebar();
    app.panels.sidebar.motion = None;
    app.relayout();
    paint(&mut app);
    assert!(app.history.start_recent_expanded);
    app.run_start_action(Entry::QuickOpen);
    assert!(app.product_search_dialog());
    assert!(!app.product_search_shows_filters());
    assert_eq!(app.overlays.picker.hits, [0]);
    assert_eq!(
        app.overlays.picker.locations,
        [crate::app::Recent::Folder(dir.clone())]
    );
    let parts = crate::app::workspace::picker::picker_parts(&app, app.picker_rect());
    assert_eq!(parts.list.h, parts.row_height);
    shoot(&mut app, "start-folderless-search");
    app.overlays
        .picker
        .input
        .set_text("no-search-result-987654");
    app.picker_refresh();
    app.relayout();
    assert!(app.overlays.picker.hits.is_empty());
    shoot(&mut app, "start-no-match");
    assert_eq!(app.hits.start, behind);
    let parts = crate::app::workspace::picker::picker_parts(&app, app.picker_rect());
    assert_eq!(parts.footer.h, 0.0);
    // 背后的新建按钮仍在原位，点一次只收起浮层。
    assert!(new_file.y > app.picker_rect().bottom());
    press(&mut app, new_file);
    assert!(!app.overlays.picker.open);
    assert!(app.is_start_home());
    assert_eq!(app.hits.start, behind);
    assert!(app.hits.start.rect_of(&Entry::Recent(0)).is_some());
    shoot(&mut app, "start-folders");
    let recent = app.hits.start.rect_of(&Entry::Recent(0)).unwrap();
    let forget = app.hits.start.rect_of(&Entry::Forget(0)).unwrap();
    assert_eq!(
        app.hits
            .start
            .at(forget.x + forget.w * 0.5, forget.y + forget.h * 0.5),
        Some(&Entry::Forget(0))
    );
    assert_eq!(
        app.hits
            .start
            .at(recent.x + 12.0, recent.y + recent.h * 0.5),
        Some(&Entry::Recent(0))
    );
    app.run_start_action(Entry::ToggleRecent);
    paint(&mut app);
    assert!(app.hits.start.rect_of(&Entry::Recent(0)).is_none());
    app.run_start_action(Entry::NewFile);
    assert!(
        app.editor
            .active()
            .is_some_and(|doc| doc.reading.is_none() && doc.path.is_none())
    );
    app.run(Command::Insert("unsaved".into()));
    let draft = app.editor.active().unwrap().id;
    app.set_sidebar(true);
    app.panels.sidebar.motion = None;
    app.relayout();
    paint(&mut app);
    shoot(&mut app, "start-draft-sidebar");
    let blank = (
        app.layout.sidebar.x + 20.0,
        app.layout.sidebar.bottom() - 12.0,
    );
    click(&mut app, blank);
    assert!(!app.start_page_shown());
    assert_eq!(app.editor.active().unwrap().id, draft);
    assert!(app.editor.document(draft).unwrap().is_dirty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn start_locations_and_single_file_sidebar_use_the_same_workspace_paths() {
    use crate::app::{Recent, StartAction};
    use crate::keymap::Action;
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    let dir = plinth_config::files::canonicalize(sample_folder("start-locations")).unwrap();
    let root = dir.join("Notebook");
    let notes = root.join("研究");
    std::fs::create_dir_all(&notes).unwrap();
    let file = notes.join("薄荷.md");
    let external = dir.join("memo.md");
    std::fs::write(&file, "# 薄荷").unwrap();
    std::fs::write(&external, "# Memo").unwrap();

    app.registries.workspaces.workspaces.clear();
    app.registries.workspaces.ensure_mounted(&root);
    assert!(app.registries.workspaces.rename_by_path(&root, "录音手记"));
    app.state.recent = vec![root.clone()];
    app.state.recent_files = vec![file.clone(), external.clone()];
    assert_eq!(app.workspace_path_label(&root), "录音手记");
    assert_eq!(app.workspace_path_label(&notes), "录音手记 › 研究");
    assert_eq!(app.workspace_path_label(&dir), dir.display().to_string());
    app.relayout();
    app.config.remember_recent_files = Some(false);
    app.run_start_action(StartAction::QuickOpen);
    assert!(app.overlays.picker.locations.is_empty());
    assert!(app.overlays.picker.hits.is_empty());
    app.close_picker();
    app.config.remember_recent_files = Some(true);
    shoot(&mut app, "start-paths");
    assert!(app.run_action(Action::QuickOpen));
    assert!(app.product_search_dialog());
    assert_eq!(
        app.overlays.picker.locations,
        [
            Recent::Folder(root.clone()),
            Recent::File(file),
            Recent::File(external.clone())
        ]
    );
    assert_eq!(app.overlays.picker.hits, [0, 1, 2]);
    shoot(&mut app, "start-locations");
    app.overlays.picker.input.set_text("薄荷");
    app.picker_refresh();
    assert_eq!(
        app.quick_open_selection(),
        Some(crate::app::workspace::picker::QuickHit::Location(1))
    );
    app.overlays.picker.input.set_text("memo");
    app.picker_refresh();
    assert_eq!(
        app.quick_open_selection(),
        Some(crate::app::workspace::picker::QuickHit::Location(2))
    );
    paint(&mut app);
    let parts = crate::app::workspace::picker::picker_parts(&app, app.picker_rect());
    press(&mut app, parts.row(0, 0.0));
    assert!(app.editor.root().is_none());
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&external));
    app.set_sidebar(true);
    app.panels.sidebar.motion = None;
    app.relayout();
    shoot(&mut app, "start-file-sidebar");
    let blank = (
        app.layout.sidebar.x + 20.0,
        app.layout.sidebar.bottom() - 12.0,
    );
    click(&mut app, blank);
    paint(&mut app);
    assert!(!app.start_page_shown());
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&external));
    app.return_to_new_tab();
    paint(&mut app);
    assert!(app.start_page_shown());
    // 仅够显示一行时，空标签也不能挤走之前打开的文稿。
    let full_height = app.layout.sidebar.h;
    let row = app.panels.sidebar.navigation.open_tabs[0].0;
    app.layout.sidebar.h = row.bottom() - app.layout.sidebar.y + 1.0;
    app.place_notebook_sidebar();
    assert_eq!(app.panels.sidebar.navigation.open_tabs, [(row, 0)]);
    app.layout.sidebar.h = full_height;
    app.place_notebook_sidebar();
    press(&mut app, row);
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&external));

    app.open_picker();
    app.overlays.picker.input.set_text("录音手记");
    app.picker_refresh();
    assert_eq!(
        app.quick_open_selection(),
        Some(crate::app::workspace::picker::QuickHit::Location(0))
    );
    app.overlays.picker.input.set_text(&root.to_string_lossy());
    app.picker_refresh();
    app.picker_accept();
    assert_eq!(app.editor.root(), Some(root.as_path()));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn new_tab_accepts_typing_and_ime_without_opening_a_draft() {
    use winit::event::{ElementState, Ime};
    use winit::keyboard::{Key, KeyLocation, NativeKeyCode, PhysicalKey};
    let (mut app, root) = note_app("new-tab-typing");
    paint(&mut app);
    assert!(app.takes_text());
    let key = crate::app::input::keyboard::KeyPress {
        state: ElementState::Pressed,
        logical_key: Key::Character("c".into()),
        physical_key: PhysicalKey::Unidentified(NativeKeyCode::Unidentified),
        location: KeyLocation::Standard,
        text: Some("c".into()),
        repeat: false,
    };
    app.on_key_press(&key, "c", None);
    assert!(app.product_search_dialog());
    assert_eq!(app.overlays.picker.input.text(), "c");
    app.close_picker();
    app.on_ime(Ime::Preedit("bo".into(), Some((2, 2))));
    assert_eq!(app.ime.field_preedit, "bo");
    app.on_ime(Ime::Commit("薄荷".into()));
    assert_eq!(app.overlays.picker.input.text(), "薄荷");
    shoot(&mut app, "start-search");
    assert!(app.new_tab_shown());
    app.picker_accept();
    paint(&mut app);
    assert_eq!(
        app.editor.active().unwrap().path.as_deref(),
        Some(root.join("薄荷.md").as_path())
    );
    assert_eq!(app.editor.documents.len(), 1);
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn new_tab_in_compact_windows_respects_history_and_keeps_folder_navigation() {
    use crate::app::StartAction as Entry;
    use crate::keymap::Action;

    let (mut app, root) = note_app("new-tab-compact");
    app.select_theme(true);
    app.config.remember_recent_files = Some(false);
    app.history.start_recent_expanded = true;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(540.0, 410.0, SCALE);
    app.measure_fonts();
    app.relayout();
    shoot(&mut app, "start-compact");
    assert!(app.new_tab_shown());
    assert!(app.hits.start.entries().all(|(rect, action)| {
        rect.w > 0.0
            && rect.h > 0.0
            && rect == rect.intersect(app.layout.editor)
            && !matches!(
                action,
                Entry::ToggleRecent | Entry::Recent(_) | Entry::RecentFile(_)
            )
    }));
    if cfg!(target_os = "macos") {
        assert_eq!(app.keyboard_action(Action::CloseTab), Action::CloseWindow);
    }
    // 紧凑窗口和普通窗口用同一个快速打开面板。
    app.open_picker();
    assert!(app.product_search_dialog());
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(320.0, 304.0, SCALE);
    app.relayout();
    paint(&mut app);
    assert!(app.product_search_dialog());
    app.close_picker();
    app.config.remember_recent_files = Some(true);
    app.history.files.push(root.join("薄荷.md"));
    shoot(&mut app, "start-compact-recent");
    assert!(app.hits.start.entries().any(|(rect, action)| {
        *action == Entry::RecentFile(0) && rect == rect.intersect(app.layout.editor)
    }));
    let folder = root.join("Recipes");
    let index = app
        .editor
        .workspace
        .as_ref()
        .unwrap()
        .row_of(&folder)
        .unwrap();
    app.set_dir_expanded(index, None);
    assert!(app.new_tab_shown());
    app.close_tab(0);
    assert!(app.new_tab_shown());
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn recent_files_persist_and_start_page_previews_three_with_expand_toggle() {
    use crate::app::StartAction as Entry;

    let (mut app, root) = note_app("recent-persist-preview");
    let state_dir = root.parent().unwrap().join("state-data");
    std::fs::create_dir_all(&state_dir).unwrap();
    let state_path = state_dir.join("state.json");
    app.store.state_path = Some(state_path.clone());
    app.state.recent.clear();
    app.state.recent_files.clear();

    let mut created = Vec::new();
    for name in ["note-1.md", "note-2.md", "note-3.md", "note-4.md"] {
        let p = root.join(name);
        std::fs::write(&p, format!("# {name}\n")).unwrap();
        created.push(p);
    }

    // Open three workspace files and verify they persist to state.recent_files.
    for path in &created[..3] {
        app.open_path(path);
    }
    assert_eq!(app.state.recent_files[0], created[2]);
    assert_eq!(app.state.recent_files[1], created[1]);
    assert_eq!(app.state.recent_files[2], created[0]);

    // Save a new document via save_as and verify it persists at the front.
    app.new_file();
    let id = app.editor.active().unwrap().id;
    let saved_path = created[3].clone();
    assert!(app.save_document(id, Some(saved_path.clone())));
    assert_eq!(app.state.recent_files[0], saved_path);

    // A fresh App loaded with persisted State shows recent files immediately by default.
    // Note: in a writing workspace `new_file()` also creates and opens `untitled.md`.
    let loaded_state = plinth_config::State::load_from(&state_path);
    assert_eq!(
        loaded_state.recent_files,
        vec![
            saved_path,
            root.join("untitled.md"),
            created[2].clone(),
            created[1].clone(),
            created[0].clone(),
        ]
    );
    let mut fresh = blank_app(false);
    fresh.panels.sidebar.legacy_chrome = false;
    fresh.state = loaded_state;
    fresh.state.recent.clear();
    fresh
        .frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(900.0, 760.0, SCALE);
    fresh.measure_fonts();
    fresh.relayout();
    paint(&mut fresh);

    assert!(fresh.history.start_recent_expanded);
    assert!(!fresh.history.start_recent_show_all);
    let quick_y = fresh.hits.start.rect_of(&Entry::QuickOpen).unwrap().y;
    let count_files = |app: &App| {
        app.hits
            .start
            .entries()
            .filter(|(_, a)| matches!(a, Entry::RecentFile(_)))
            .count()
    };
    assert_eq!(count_files(&fresh), 3);
    assert!(fresh.hits.start.rect_of(&Entry::RecentFile(0)).is_some());
    assert!(fresh.hits.start.rect_of(&Entry::ToggleRecentMore).is_some());

    // Expand more -> shows all 5 items, upper button stays put.
    fresh.run_start_action(Entry::ToggleRecentMore);
    paint(&mut fresh);
    assert!(fresh.history.start_recent_show_all);
    assert_eq!(count_files(&fresh), 5);
    assert_eq!(
        fresh.hits.start.rect_of(&Entry::QuickOpen).unwrap().y,
        quick_y
    );

    // Show less -> collapses back to 3 items.
    fresh.run_start_action(Entry::ToggleRecentMore);
    paint(&mut fresh);
    assert!(!fresh.history.start_recent_show_all);
    assert_eq!(count_files(&fresh), 3);

    // Collapsing the whole section resets show_all and hides all rows.
    fresh.run_start_action(Entry::ToggleRecentMore);
    assert!(fresh.history.start_recent_show_all);
    fresh.run_start_action(Entry::ToggleRecent);
    paint(&mut fresh);
    assert!(!fresh.history.start_recent_expanded);
    assert!(!fresh.history.start_recent_show_all);
    assert_eq!(count_files(&fresh), 0);
    fresh.run_start_action(Entry::ToggleRecent);
    paint(&mut fresh);
    assert_eq!(count_files(&fresh), 3);

    // Disabling remember_recent_files hides the section and stops persisting.
    fresh.config.remember_recent_files = Some(false);
    paint(&mut fresh);
    assert_eq!(count_files(&fresh), 0);
    assert!(fresh.hits.start.rect_of(&Entry::ToggleRecent).is_none());
    let before = app.state.recent_files.clone();
    app.config.remember_recent_files = Some(false);
    app.remember_recent_file(&root.join("ignored.md"));
    assert_eq!(app.state.recent_files, before);

    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn title_sidebar_keeps_workspace_and_views_on_one_row() {
    use crate::app::workspace::notebook::SidebarTarget;

    let (mut app, root) = note_app("title-sidebar");
    app.open_path(&root.join("薄荷.md"));
    app.config.ui_menu_bar = Some(true);
    app.sync_title_bar();
    for width in [230.0, 180.0] {
        app.panels.sidebar.width = width;
        app.relayout();
        paint(&mut app);
        let nav = &app.panels.sidebar.navigation;
        assert_eq!(app.layout.sidebar.w, width);
        assert!(nav.folder_menu.w > 0.0 && nav.folder_menu.right() <= nav.mode_track.x);
        assert_eq!(
            nav.folder_menu.y + nav.folder_menu.h / 2.0,
            nav.mode_track.y + nav.mode_track.h / 2.0
        );
        assert!((0.0..=10.0).contains(&(app.layout.tree.y - nav.folder_menu.bottom())));
        assert!(nav.new_menu.right() <= nav.search.x && nav.search.right() <= nav.tree_menu.x);
        assert!(nav.search.y >= nav.footer.y && nav.tree_menu.y >= nav.footer.y);
        for (r, target) in [
            (nav.folder_menu, SidebarTarget::FolderMenu),
            (nav.search, SidebarTarget::Search),
            (nav.tree_menu, SidebarTarget::TreeMenu),
            (nav.new_note, SidebarTarget::NewNote),
            (nav.new_menu, SidebarTarget::NewMenu),
            (nav.locate, SidebarTarget::Locate),
            (nav.settings, SidebarTarget::Settings),
        ] {
            assert!(r.w > 0.0);
            assert_eq!(
                app.notebook_sidebar_at(r.x + r.w / 2.0, r.y + r.h / 2.0),
                Some(target)
            );
        }
    }
    let filter = app.panels.sidebar.navigation.tree_menu;
    press(&mut app, filter);
    assert!(app.notebook_menu_open(SidebarTarget::TreeMenu));
    app.dismiss_popup();
    let search = app.panels.sidebar.navigation.search;
    press(&mut app, search);
    assert!(app.overlays.picker.open);
}

#[test]
fn writing_sidebar_resizes_below_its_default_and_restores_the_saved_width() {
    use crate::app::workspace::notebook::SidebarTarget;

    let (mut app, root) = note_app("writing-narrow-sidebar");
    app.open_path(&root.join("薄荷.md"));
    app.state.panel_width = None;
    app.restore_panel_width();
    paint(&mut app);
    assert_eq!(app.layout.sidebar.w, 230.0);
    let y = app.layout.tree.y + 40.0;
    app.on_mouse_move(app.layout.sidebar.right(), y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(200.0, y);
    assert_eq!(app.layout.sidebar.w, 200.0);
    app.on_mouse_move(140.0, y);
    app.on_mouse_up(MouseButton::Left);
    assert!(app.panels.sidebar.visible);
    assert_eq!(app.state.panel_width, Some(180.0));

    app.panels.sidebar.width = app.default_sidebar_width();
    app.restore_panel_width();
    paint(&mut app);
    assert_eq!(app.layout.sidebar.w, 180.0);
    let nav = &app.panels.sidebar.navigation;
    assert!(nav.folder_menu.right() <= nav.search.x);
    assert!(nav.search.right() <= nav.tree_menu.x);
    assert!(nav.tree_menu.right() <= app.layout.sidebar.right());
    for (button, target) in [
        (nav.search, SidebarTarget::Search),
        (nav.tree_menu, SidebarTarget::TreeMenu),
        (nav.new_note, SidebarTarget::NewNote),
        (nav.new_menu, SidebarTarget::NewMenu),
        (nav.locate, SidebarTarget::Locate),
        (nav.settings, SidebarTarget::Settings),
    ] {
        assert_eq!(
            app.notebook_sidebar_at(button.x + button.w / 2.0, button.y + button.h / 2.0),
            Some(target)
        );
    }
    shoot(&mut app, "writing-narrow-sidebar");

    let splitter = (app.layout.sidebar.right(), y);
    click(&mut app, splitter);
    click(&mut app, splitter);
    assert_eq!(app.layout.sidebar.w, 230.0);
    assert_eq!(app.state.panel_width, Some(230.0));
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn sidebar_click_uses_event_position_even_when_cursor_has_left() {
    let (mut app, root) = note_app("sidebar-event-position");
    app.open_path(&root.join("薄荷.md"));
    app.frame.renderer = Some(
        plinth_render::Renderer::offscreen(560.0, 720.0, SCALE, app.palette.frame_bg, None, None)
            .unwrap(),
    );
    app.relayout();
    app.show_files();
    app.panels.sidebar.motion = None;
    paint(&mut app);
    assert!(app.panels.sidebar.peek);
    let search = app.panels.sidebar.navigation.search;

    // 按键前派发的坐标在搜索按钮上，但查询系统指针时它已离开窗口。
    app.window_cursor_moved(440.0, 220.0, true);
    app.window_cursor_moved(search.x + search.w / 2.0, search.y + search.h / 2.0, false);
    assert!(!app.cursor_inside());
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert!(app.overlays.picker.open);
}

#[test]
fn floating_editor_has_a_continuous_border_on_all_four_sides() {
    let (mut app, root) = note_app("writing-card-outline");
    app.config.ui_editor_surface = Some(plinth_config::SurfaceStyle::Card);
    app.config.ui_animations = Some(false);
    app.open_path(&root.join("薄荷.md"));
    app.set_sidebar(true);
    for joined in [false, true] {
        if joined {
            app.config.ui_tab_bar_mode = Some(plinth_config::TabBarMode::Always);
            app.use_theme_tabs(plinth_config::TabStyle::Joined);
            app.relayout();
        }
        shoot(&mut app, if joined { "card-joined" } else { "card-solo" });
        let card = app.layout.card;
        assert!(app.layout.card_radius > 0.0);
        let renderer = app.frame.renderer.as_ref().unwrap();
        let image = renderer.image().unwrap();
        let scale = renderer.scale_factor();
        let pixel = |x: f32, y: f32| {
            image.pixels[(y * scale) as usize * image.width as usize + (x * scale) as usize]
        };
        let x = card.x + card.w * 0.75;
        let y = card.y + card.h * 0.5;
        // 阴影会令各边的亮度略有差异。逐边比较描线和外侧背景，防止漏画或重复描边。
        let edges = [
            (card.x - 0.5, y, -2.0, 0.0),
            (card.right() + 0.5, y, 2.0, 0.0),
            (x, card.y - 0.5, 0.0, -2.0),
            (x, card.bottom() + 0.5, 0.0, 2.0),
        ];
        let reference = pixel(x, card.bottom() + 0.5) & 0xff;
        for (x, y, dx, dy) in edges {
            let edge = pixel(x, y) & 0xff;
            let outside = pixel(x + dx, y + dy) & 0xff;
            assert!(
                edge + 6 < outside && edge.abs_diff(reference) <= 4,
                "joined={joined} ({x}, {y}): edge={edge}, outside={outside}, bottom={reference}"
            );
        }
    }
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn collapsed_header_keeps_new_tab_still_on_hover() {
    let (mut app, root) = note_app("collapsed-header-new-tab");
    let note = root.join("i.md");
    std::fs::write(&note, "# i\n").unwrap();
    app.open_path(&note);
    app.set_sidebar(false);
    app.pointer.cursor_inside = false;
    app.track_modules();
    paint(&mut app);
    assert!(!app.tab_strip_shown());
    assert_eq!(app.layout.sidebar_button.w, 0.0);

    // 从右侧靠近短标题旁的 +，包括按钮左缘，整个过程都不应把目标推走。
    let plus = app.tabs.new_tab;
    let y = plus.y + plus.h * 0.5;
    for x in [
        plus.right() + 8.0,
        plus.right() - 1.0,
        plus.x,
        plus.x + plus.w * 0.5,
    ] {
        app.on_mouse_move(x, y);
        app.track_modules();
        paint(&mut app);
        assert_eq!(app.tabs.new_tab, plus, "pointer x={x}");
        if plus.contains(x, y) {
            assert_eq!(app.pointer.hover, Hover::Chrome(ChromeHover::NewTab));
        }
    }
    press(&mut app, plus);
    assert_eq!(app.editor.tab_count(), 2);
    assert!(app.new_tab_shown());
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

fn repaint_modules(app: &mut App) {
    app.track_modules();
    app.relayout();
    paint(app);
}

#[test]
fn writing_workspace_card_tabs_and_header_behavior() {
    let (mut app, root) = note_app("writing-card-behavior");
    app.config.ui_editor_surface = Some(plinth_config::SurfaceStyle::Card);
    let mint = root.join("薄荷.md");
    let tea = root.join("Recipes/茶.md");
    paint(&mut app);

    // The picker sits immediately before the filter menu in the workspace header.
    let nav = &app.panels.sidebar.navigation;
    assert!(nav.folder_menu.w > 0.0 && nav.tree_menu.x > nav.search.right());
    assert_eq!(nav.search.y, nav.folder_menu.y);
    assert_eq!(nav.search.y, nav.tree_menu.y);
    assert!(nav.mode_track.w > 0.0);
    assert!(nav.new_note.w > 0.0 && nav.new_menu.w > 0.0);
    assert!(nav.locate.w == 0.0 && nav.settings.w > 0.0);
    let search = nav.search;
    press(&mut app, search);
    assert!(app.overlays.picker.open);
    let _ = app.run_action(crate::keymap::Action::QuickOpen);
    assert!(!app.overlays.picker.open);

    // Closing sidebar in single-file mode expands the card and reveals top-left tools only on top-left hover.
    app.open_path(&mint);
    paint(&mut app);
    app.set_sidebar(false);
    app.panels.sidebar.motion = None;
    app.pointer.cursor_inside = false;
    app.relayout();
    paint(&mut app);
    assert_eq!(app.layout.card.y, 0.0);
    assert_eq!(app.layout.sidebar_button.w, 0.0);

    app.pointer.cursor_inside = true;
    app.on_mouse_move(420.0, 18.0);
    app.relayout();
    paint(&mut app);
    assert_eq!(app.layout.sidebar_button.w, 0.0);

    let sb_x = app.layout.sidebar_button.x;
    app.on_mouse_move(sb_x + 12.0, 18.0);
    app.relayout();
    paint(&mut app);
    assert_eq!(app.layout.sidebar_button.w, crate::theme::SIDEBAR_TRIGGER_W);
    assert!(
        app.hits
            .top_bar
            .rect_of(&crate::app::hits::TopBarHit::History(
                crate::app::HistoryStep::Back
            ))
            .is_some_and(|r| r.w > 0.0)
    );

    // Multi-tab Joined sits flush above the card (always showing terminal button); Pill sits inside the card.
    // Collapsing the sidebar expands both Joined and Pill flush to the window.
    app.set_sidebar(true);
    app.panels.sidebar.motion = None;
    app.config.terminal_enabled = Some(true);
    app.terminal.open = false;
    app.pointer.cursor_inside = true;
    app.on_mouse_move(420.0, 200.0);
    app.config.ui_tab_bar_mode = Some(plinth_config::TabBarMode::Always);
    app.new_tab();
    app.open_path(&tea);
    app.use_theme_tabs(plinth_config::TabStyle::Joined);
    repaint_modules(&mut app);
    assert!(app.tab_strip_shown());
    assert!(app.hits.crumbs.is_empty());
    let tab0 = app.hits.tabs[0].tab;
    assert_eq!(app.layout.card.y, crate::theme::OUTER_TAB_BAR_END);
    assert_eq!(app.layout.card_radius, crate::theme::RADIUS_ISLAND);
    assert!((tab0.x - app.layout.card.x).abs() <= 0.5);
    assert!(tab0.bottom() <= app.layout.card.y + 0.5);
    assert_eq!(app.layout.terminal_button.w, crate::theme::BUTTON);

    app.set_sidebar(false);
    app.panels.sidebar.motion = None;
    app.on_mouse_move(420.0, 200.0);
    repaint_modules(&mut app);
    let collapsed_joined_tab0 = app.hits.tabs[0].tab;
    assert_eq!(app.layout.card.x, 0.0);
    assert_eq!(app.layout.card.w, app.layout.window.w);
    assert_eq!(app.layout.card.bottom(), app.layout.window.bottom());
    assert_eq!(app.layout.card.y, crate::theme::OUTER_TAB_BAR_END);
    assert_eq!(app.layout.card_radius, 0.0);
    assert_eq!(app.layout.sidebar_button.w, 0.0);
    assert!((collapsed_joined_tab0.x - app.layout.sidebar_button.x).abs() <= 0.5);
    assert_eq!(app.layout.terminal_button.w, crate::theme::BUTTON);

    let sb_x = app.layout.sidebar_button.x;
    app.on_mouse_move(sb_x + 6.0, 18.0);
    repaint_modules(&mut app);
    let hovered_joined_tab0 = app.hits.tabs[0].tab;
    assert_eq!(app.layout.sidebar_button.w, crate::theme::SIDEBAR_TRIGGER_W);
    assert!(hovered_joined_tab0.x >= app.layout.sidebar_button.right() + 5.5);

    app.on_mouse_move(420.0, 200.0);
    repaint_modules(&mut app);
    assert_eq!(app.layout.sidebar_button.w, 0.0);

    app.set_sidebar(true);
    app.panels.sidebar.motion = None;
    app.use_theme_tabs(plinth_config::TabStyle::Pill);
    repaint_modules(&mut app);
    let tab0 = app.hits.tabs[0].tab;
    assert_eq!(app.layout.card.y, crate::theme::CARD_MARGIN);
    assert!(tab0.y >= app.layout.card.y);
    assert!(tab0.bottom() <= app.layout.top_bar.bottom());
    assert!((tab0.x - (app.layout.card.x + 6.0)).abs() <= 0.5);
    assert!(((tab0.y - app.layout.card.y) - (tab0.x - app.layout.card.x)).abs() <= 0.5);
    assert_eq!(app.layout.terminal_button.w, 0.0);

    // Collapsing the sidebar in Pill mode expands the card flush to the window and auto-hides the top-left sidebar button.
    app.set_sidebar(false);
    app.panels.sidebar.motion = None;
    app.on_mouse_move(420.0, 200.0);
    repaint_modules(&mut app);
    let collapsed_tab0 = app.hits.tabs[0].tab;
    assert_eq!(app.layout.card.y, 0.0);
    assert_eq!(app.layout.card_radius, 0.0);
    assert_eq!(app.layout.sidebar_button.w, 0.0);
    assert!((collapsed_tab0.x - app.layout.sidebar_button.x).abs() <= 0.5);

    let sb_x = app.layout.sidebar_button.x;
    app.on_mouse_move(sb_x + 6.0, 18.0);
    repaint_modules(&mut app);
    let hovered_tab0 = app.hits.tabs[0].tab;
    assert_eq!(app.layout.sidebar_button.w, crate::theme::SIDEBAR_TRIGGER_W);
    assert!(hovered_tab0.x >= app.layout.sidebar_button.right() + 5.5);

    app.on_mouse_move(420.0, 200.0);
    repaint_modules(&mut app);
    assert_eq!(app.layout.sidebar_button.w, 0.0);

    // Terminal button in Pill and single-doc modes is hidden until hovering the top-right corner or opened.
    app.set_sidebar(true);
    app.panels.sidebar.motion = None;
    repaint_modules(&mut app);
    assert_eq!(app.layout.terminal_button.w, 0.0);

    let hot_x = app.layout.top_bar.right() - 16.0;
    app.on_mouse_move(hot_x, 18.0);
    repaint_modules(&mut app);
    assert_eq!(app.layout.terminal_button.w, crate::theme::BUTTON);

    app.on_mouse_move(420.0, 200.0);
    repaint_modules(&mut app);
    assert_eq!(app.layout.terminal_button.w, 0.0);

    app.terminal.open = true;
    repaint_modules(&mut app);
    assert_eq!(app.layout.terminal_button.w, crate::theme::BUTTON);

    // Single-document mode (both MultiOnly and Always when sidebar is closed) uses the 1-row clean header
    // and hides the terminal button until hovering the top-right corner.
    app.terminal.open = false;
    app.config.ui_tab_bar_mode = Some(plinth_config::TabBarMode::MultiOnly);
    while app.editor.tabs().len() > 1 {
        let last = app.editor.tabs().len() - 1;
        app.close_tab(last);
    }
    assert!(!app.tab_strip_shown());
    app.on_mouse_move(420.0, 200.0);
    repaint_modules(&mut app);
    assert_eq!(app.layout.terminal_button.w, 0.0);
    let idle_doc_actions = app.layout.doc_actions;
    assert!(idle_doc_actions.w > 0.0);

    let solo_hot_x = app.layout.top_bar.right() - 16.0;
    app.on_mouse_move(solo_hot_x, 18.0);
    repaint_modules(&mut app);
    assert_eq!(app.layout.terminal_button.w, crate::theme::BUTTON);
    assert_eq!(app.layout.doc_actions, idle_doc_actions);
    assert!(app.layout.terminal_button.right() <= app.layout.doc_actions.x);

    // TabBarMode::Always with 1 unpinned doc shows tabs when sidebar is open, and collapses to 1-row header when closed.
    app.config.ui_tab_bar_mode = Some(plinth_config::TabBarMode::Always);
    app.set_sidebar(true);
    app.panels.sidebar.motion = None;
    repaint_modules(&mut app);
    assert!(app.tab_strip_shown());
    assert!(app.layout.view_header.h > 0.0);

    app.set_sidebar(false);
    app.panels.sidebar.motion = None;
    app.on_mouse_move(420.0, 200.0);
    repaint_modules(&mut app);
    assert!(!app.tab_strip_shown());
    assert_eq!(app.layout.view_header.h, 0.0);
    assert_eq!(app.layout.card.y, 0.0);
    assert_eq!(app.layout.sidebar_button.w, 0.0);

    let sb_x = app.layout.sidebar_button.x;
    app.on_mouse_move(sb_x + 6.0, 18.0);
    repaint_modules(&mut app);
    assert_eq!(app.layout.sidebar_button.w, crate::theme::SIDEBAR_TRIGGER_W);
    let back = app
        .hits
        .top_bar
        .rect_of(&crate::app::hits::TopBarHit::History(
            crate::app::HistoryStep::Back,
        ))
        .unwrap();
    assert!(back.w > 0.0);
    assert!(back.y < crate::theme::TOP_BAR_END);

    // Moving cursor away from sidebar_button retracts immediately even if hover was previously Hover::Chrome(ChromeHover::SidebarButton).
    app.set_hover(Hover::Chrome(ChromeHover::SidebarButton));
    app.on_mouse_move(420.0, 200.0);
    assert_eq!(app.layout.sidebar_button.w, 0.0);
    paint(&mut app);
    assert_eq!(app.layout.sidebar_button.w, 0.0);

    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn writing_sidebar_pins_and_workspace_switcher_management() {
    use crate::app::input::context_menu::{MenuCommand, MenuIcon, MenuTarget, PopupRow};
    use crate::icons::UiIcon;

    let (mut app, root) = note_app("writing-sidebar-pins");
    let parent = root.parent().unwrap();
    let mint = root.join("薄荷.md");
    let recipes = root.join("Recipes");
    let tea = recipes.join("茶.md");
    let alpha_dir = parent.join("AlphaVault");
    let beta_dir = parent.join("BetaVault");
    let keep_file = beta_dir.join("keep.md");
    std::fs::create_dir_all(&alpha_dir).unwrap();
    std::fs::create_dir_all(&beta_dir).unwrap();
    std::fs::write(&keep_file, "# Keep\n").unwrap();

    app.set_note_pinned(&recipes, true);
    app.set_note_pinned(&mint, true);
    app.open_path(&tea);
    app.state.notebook_workspaces.push(alpha_dir.clone());
    app.state.notebook_workspaces.push(beta_dir.clone());
    paint(&mut app);

    // Pinned folder & note click selection / opening and collapsible section headers.
    assert!(app.panels.sidebar.navigation.pinned_heading.is_some());
    assert_eq!(app.panels.sidebar.navigation.pinned_items.len(), 2);
    let folder_row = app.panels.sidebar.navigation.pinned_items[0].0;
    press(&mut app, folder_row);
    paint(&mut app);
    assert_eq!(
        app.editor
            .workspace
            .as_ref()
            .and_then(|ws| ws.selected_entry())
            .map(|e| e.path.as_path()),
        Some(recipes.as_path())
    );
    let note_row = app.panels.sidebar.navigation.pinned_items[1].0;
    press(&mut app, note_row);
    paint(&mut app);
    assert_eq!(
        app.editor.active().and_then(|d| d.path.as_ref()),
        Some(&mint)
    );

    let pinned_head = app.panels.sidebar.navigation.pinned_heading.unwrap();
    press(&mut app, pinned_head);
    paint(&mut app);
    assert!(app.panels.sidebar.navigation.pinned_items.is_empty());
    press(&mut app, pinned_head);
    paint(&mut app);
    assert_eq!(app.panels.sidebar.navigation.pinned_items.len(), 2);

    // The action menu stays above the split button, independent of the pointer.
    let new_menu = app.panels.sidebar.navigation.new_menu;
    press(&mut app, new_menu);
    shoot(&mut app, "writing-sidebar-new");
    let menu = app
        .overlays
        .context_menu
        .as_ref()
        .expect("SidebarNew menu open");
    assert_eq!(menu.target, MenuTarget::SidebarNew);
    let popup = menu.popup.as_ref().unwrap();
    let rect = popup.levels[0].rect;
    assert_eq!(popup.anchor, crate::app::MenuAnchor::Above);
    assert!((rect.bottom() - (new_menu.y - 4.)).abs() <= 0.5);
    assert!((rect.x - app.panels.sidebar.navigation.new_note.x).abs() <= 0.5);
    let icons: Vec<_> = popup.levels[0]
        .rows
        .iter()
        .filter_map(|row| match row {
            PopupRow::Item {
                icon: Some(MenuIcon::Anchor(icon)),
                ..
            } => Some(*icon),
            _ => None,
        })
        .collect();
    assert_eq!(icons, [UiIcon::FolderPlus]);
    app.dismiss_popup();

    // Switcher right-click: active row disables Hide from List; pinning inactive sorts first; hiding leaves files intact.
    let trigger = app.panels.sidebar.navigation.folder_menu;
    press(&mut app, trigger);
    paint(&mut app);
    let row0 = app
        .overlays
        .context_menu
        .as_ref()
        .unwrap()
        .popup
        .as_ref()
        .unwrap()
        .levels[0]
        .row_rects[0];
    right_click(&mut app, (row0.x + row0.w * 0.5, row0.y + row0.h * 0.5));
    assert!(
        menu_commands(&app)
            .into_iter()
            .any(|(c, enabled)| c == MenuCommand::WorkspaceHideFromList && !enabled)
    );
    app.dismiss_popup();

    press(&mut app, trigger);
    paint(&mut app);
    let row2 = app
        .overlays
        .context_menu
        .as_ref()
        .unwrap()
        .popup
        .as_ref()
        .unwrap()
        .levels[0]
        .row_rects[2];
    right_click(&mut app, (row2.x + row2.w * 0.5, row2.y + row2.h * 0.5));
    app.run_menu_command(MenuCommand::WorkspacePinToggle);
    assert!(app.state.is_folder_pinned(&beta_dir));

    press(&mut app, trigger);
    paint(&mut app);
    let menu = app.overlays.context_menu.as_ref().unwrap();
    let MenuTarget::NotebookWorkspaces { items } = &menu.target else {
        panic!("expected workspace switcher");
    };
    assert_eq!(
        items.iter().map(|item| &item.path).collect::<Vec<_>>(),
        [&beta_dir, &root, &alpha_dir]
    );
    assert!(matches!(
        &menu.popup.as_ref().unwrap().levels[0].rows[0],
        PopupRow::Item {
            icon: Some(MenuIcon::Workspace { pinned: true, .. }),
            ..
        }
    ));
    let pinned_rect = menu.popup.as_ref().unwrap().levels[0].row_rects[0];
    right_click(
        &mut app,
        (
            pinned_rect.x + pinned_rect.w * 0.5,
            pinned_rect.y + pinned_rect.h * 0.5,
        ),
    );
    app.run_menu_command(MenuCommand::WorkspaceHideFromList);
    assert!(!app.state.is_folder_pinned(&beta_dir));
    assert!(!app.state.notebook_workspaces.contains(&beta_dir));
    assert!(keep_file.is_file());

    let _ = std::fs::remove_dir_all(parent);
}

#[test]
fn windows_custom_title_bar_aligns_controls_above_writing_card() {
    let prev_lights = crate::layout::traffic_lights_end();
    crate::layout::set_traffic_lights_end(0.0);

    let (mut app, root) = note_app("win-titlebar-align");
    app.config.ui_editor_surface = Some(plinth_config::SurfaceStyle::Card);
    let tea = root.join("Recipes/茶.md");
    let mint = root.join("薄荷.md");
    app.window.app_menu = true;
    app.window.controls = true;
    app.open_path(&tea);
    for _ in 0..3 {
        app.wait_for_markdown();
        paint(&mut app);
    }

    assert!(!app.tab_strip_shown());
    let height = if cfg!(windows) {
        34.
    } else {
        crate::theme::TOP_BAR_END
    };
    assert_eq!(app.layout.card.y, height);
    assert_eq!(app.layout.top_bar.y, 0.0);
    assert!((app.layout.top_bar.bottom() - app.layout.card.y).abs() <= 0.5);
    assert!((app.layout.controls.right() - app.layout.card.right()).abs() <= 0.5);

    let center_y = |r: Rect| r.y + r.h * 0.5;
    let cy = center_y(app.layout.controls);
    assert!((cy - height * 0.5).abs() <= 0.5, "controls center y={cy}");
    assert!((center_y(app.layout.app_menu_button) - cy).abs() <= 0.5);
    assert!((center_y(app.layout.sidebar_button) - cy).abs() <= 0.5);
    assert!((center_y(app.layout.doc_actions) - cy).abs() <= 0.5);
    assert!(
        app.layout.doc_actions.right() <= app.layout.controls.x - 10.0,
        "doc_actions={:?}, controls={:?}",
        app.layout.doc_actions,
        app.layout.controls
    );
    let single_controls = app.layout.controls;

    // Multi-tab Joined mode keeps controls vertically locked at the same row.
    app.new_tab();
    app.open_path(&mint);
    for _ in 0..3 {
        app.wait_for_markdown();
        paint(&mut app);
    }
    assert!(app.tab_strip_shown());
    app.use_theme_tabs(plinth_config::TabStyle::Joined);
    app.relayout();
    paint(&mut app);
    assert_eq!(
        app.layout.card.y,
        height.min(crate::theme::OUTER_TAB_BAR_END)
    );
    assert_eq!(app.layout.controls.y, single_controls.y);
    assert_eq!(app.layout.controls.h, single_controls.h);
    assert!((app.layout.controls.right() - app.layout.card.right()).abs() <= 0.5);

    // Multi-tab Pill mode places pills in the outer top bar on Windows without shifting controls.
    app.use_theme_tabs(plinth_config::TabStyle::Pill);
    app.relayout();
    paint(&mut app);
    assert_eq!(app.layout.card.y, height);
    assert_eq!(app.layout.controls.y, single_controls.y);
    assert_eq!(app.layout.controls.h, single_controls.h);
    assert!((app.layout.controls.right() - app.layout.card.right()).abs() <= 0.5);

    // macOS mode keeps CARD_MARGIN inset for single-doc view.
    crate::layout::set_traffic_lights_end(prev_lights);
    app.window.app_menu = false;
    app.window.controls = false;
    while app.editor.tabs().len() > 1 {
        let last = app.editor.tabs().len() - 1;
        app.close_tab(last);
    }
    app.relayout();
    paint(&mut app);
    assert_eq!(app.layout.card.y, crate::theme::CARD_MARGIN);
    assert_eq!(app.layout.controls.w, 0.0);
}

#[test]
fn first_tab_joins_card_or_flat_surface_and_aligns_with_split_panes() {
    use crate::keymap::Action;

    let (mut app, root) = note_app("tab-align-sidebar-edge");
    app.config.ui_editor_surface = Some(plinth_config::SurfaceStyle::Card);
    let mint = root.join("薄荷.md");
    let tea = root.join("Recipes/茶.md");
    app.open_path(&mint);
    app.set_sidebar(true);
    app.panels.sidebar.motion = None;
    app.config.ui_tab_bar_mode = Some(plinth_config::TabBarMode::Always);
    app.use_theme_tabs(plinth_config::TabStyle::Joined);
    app.relayout();
    paint(&mut app);

    // 1. Always 模式单标签 + 侧栏展开：首标签左缘与侧栏右边线、卡片左缘严格对齐。
    assert!(app.tab_strip_shown());
    let tab0 = app.hits.tabs[0].tab;
    assert!(
        (tab0.x - app.layout.sidebar.right()).abs() <= 0.5,
        "Always single-tab tab0.x={} should align with sidebar.right={}",
        tab0.x,
        app.layout.sidebar.right()
    );
    assert!((tab0.x - app.layout.card.x).abs() <= 0.5);

    // 2. 多标签平铺时，首个书签左下角的弧线应完整落在主区域内。
    app.new_tab();
    app.open_path(&tea);
    app.config.ui_editor_surface = None;
    app.relayout();
    paint(&mut app);
    let flat_tab0 = app.hits.tabs[0].tab;
    assert!(flat_tab0.x - app.layout.sidebar.right() >= crate::theme::TAB_FLARE_RADIUS);
    assert_eq!(flat_tab0.bottom(), app.layout.card.y);

    // 3. 分屏模式：左侧窗格首标签左缘与侧栏右边线对齐，右侧窗格标签栏左缘与分屏边线对齐。
    app.config.ui_editor_surface = Some(plinth_config::SurfaceStyle::Card);
    app.run_action(Action::SplitRight);
    app.relayout();
    paint(&mut app);
    assert!(app.editor.panes.is_split());
    assert_eq!(app.panes.rects.len(), 2);
    let left_pane = app.panes.rects[0];
    let right_pane = app.panes.rects[1];
    assert!(
        (left_pane.tabs.x - app.layout.sidebar.right()).abs() <= 0.5,
        "Split left pane tabs.x={} should align with sidebar.right={}",
        left_pane.tabs.x,
        app.layout.sidebar.right()
    );
    assert!(
        (right_pane.tabs.x - right_pane.whole.x).abs() <= 0.5,
        "Split right pane tabs.x={} should align with right_pane.whole.x={}",
        right_pane.tabs.x,
        right_pane.whole.x
    );
    // 收起再展开侧栏后，分屏左侧窗格标签仍能准确回到侧栏右边线。
    app.set_sidebar(false);
    app.panels.sidebar.motion = None;
    app.relayout();
    paint(&mut app);
    let collapsed_left = app.panes.rects[0];
    assert!(collapsed_left.tabs.x >= app.layout.sidebar_button.right());
    app.set_sidebar(true);
    app.panels.sidebar.motion = None;
    app.relayout();
    paint(&mut app);
    let restored_left = app.panes.rects[0];
    assert!(
        (restored_left.tabs.x - app.layout.sidebar.right()).abs() <= 0.5,
        "Restored split left pane tabs.x={} should align with sidebar.right={}",
        restored_left.tabs.x,
        app.layout.sidebar.right()
    );

    // 4. 传统（非写作工作区）布局：首标签左缘与侧栏右边线对齐。
    let mut legacy = app_with(&mint, false);
    legacy.open_path(&tea);
    legacy.set_sidebar(true);
    legacy.panels.sidebar.motion = None;
    legacy.relayout();
    paint(&mut legacy);
    let legacy_tab0 = legacy.hits.tabs[0].tab;
    assert!(
        (legacy_tab0.x - legacy.layout.sidebar.right()).abs() <= 0.5,
        "Legacy layout tab0.x={} should align with sidebar.right={}",
        legacy_tab0.x,
        legacy.layout.sidebar.right()
    );

    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn workspace_new_note_respects_default_heading_and_undo() {
    let (mut app, root) = note_app("new-heading");
    app.config.markdown_new_doc_default_h1 = Some(true);
    app.new_file();
    assert_eq!(doc_text(&app), "# ");
    assert_eq!(app.editor.active().unwrap().selection.head, 2);
    app.run_action(crate::keymap::Action::Undo);
    assert_eq!(doc_text(&app), "");
    app.config.markdown_new_doc_default_h1 = Some(false);
    app.new_file();
    assert_eq!(doc_text(&app), "");
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}
