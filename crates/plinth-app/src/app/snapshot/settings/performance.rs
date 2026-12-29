//! #584 以每次输入引起的工作量检查退化，避免用机器负载敏感的耗时作断言。

use super::*;
use winit::event::TouchPhase;
use winit::window::CursorIcon;

fn settings_window(height: f32) -> App {
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.settings.standalone = true;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(720., height, SCALE);
    app.relayout();
    app.registries
        .workspaces
        .ensure_mounted(&empty_folder("settings-workspace"));
    app.open_settings_page(Some(SettingsPage::General));
    app
}

fn wheel(app: &mut App) {
    app.on_wheel_event(
        MouseScrollDelta::PixelDelta(PhysicalPosition::new(0., -10.)),
        TouchPhase::Moved,
    );
}

#[test]
fn general_open_paint_and_input_skip_workspace_list() {
    let mut app = settings_window(520.);
    paint_once(&mut app);
    let body = app.settings_layout().body;
    for i in 0..20 {
        app.on_mouse_move(body.x + 2., body.y + 30. + i as f32);
        wheel(&mut app);
    }
    assert!(app.settings.scroll > 0.);
    assert_eq!(app.settings.folder_lists.get(), 0);
}

#[test]
fn workspace_search_skips_hidden_list_and_clearing_restores_it() {
    let mut app = settings_window(750.);
    app.settings_show_page(SettingsPage::Workspaces);
    app.invalidate_sync_folders();
    app.settings.folder_lists.set(0);
    app.settings.search.set_text("no-matching-option");
    app.settings_search_changed();
    assert!(app.settings_layout().sync_folders.rows.is_empty());
    assert_eq!(app.settings.folder_lists.get(), 0);

    app.cancel_settings_search();
    assert_eq!(app.settings_layout().sync_folders.rows.len(), 1);
    assert_eq!(app.settings.folder_lists.get(), 1);

    app.settings.folder_lists.set(0);
    paint_once(&mut app);
    assert_eq!(app.settings.folder_lists.get(), 0);
}

#[test]
fn hover_shares_layout_for_hit_scrollbar_and_cursor() {
    let mut app = settings_window(750.);
    let layout = app.settings_layout();
    app.on_mouse_move(layout.search.x + 10., layout.search.y + 10.);
    assert_eq!(app.settings.hover, Some(SettingsPart::SearchField));
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Text);
    app.settings.layout_passes.set(0);
    for i in 0..60 {
        app.on_mouse_move(layout.body.x + 2., layout.body.y + 30. + i as f32);
    }
    assert_eq!(app.settings.hover, None);
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Default);
    assert!(
        app.settings.layout_passes.get() <= 60,
        "{} layouts for 60 moves",
        app.settings.layout_passes.get()
    );
}

#[test]
fn pixel_wheel_shares_layout_and_only_scrolls_target_column() {
    let mut app = settings_window(410.);
    app.settings.toggle_nav_expanded(SettingsPage::General);
    let layout = app.settings_layout();
    assert!(layout.nav_max_scroll() > 0.);
    let nav = layout.nav_list_clip;
    app.settings.layout_passes.set(0);
    app.pointer.mouse = (layout.body.x + 2., layout.body.y + 30.);
    for _ in 0..20 {
        wheel(&mut app);
    }
    let offset = app.settings.scroll;
    assert!(offset > 0.);
    assert_eq!(app.settings.nav_scroll, 0.);
    app.pointer.mouse = (nav.x + 2., nav.y + 30.);
    for _ in 0..20 {
        wheel(&mut app);
    }
    assert_eq!(app.settings.scroll, offset);
    assert!(app.settings.nav_scroll > 0.);
    assert!(
        app.settings.layout_passes.get() <= 40,
        "{} layouts for 40 wheel events",
        app.settings.layout_passes.get()
    );
}

#[test]
fn wheel_over_header_or_stationary_navigation_does_not_schedule_frames() {
    let mut app = settings_window(750.);
    let layout = app.settings_layout();
    assert_eq!(layout.nav_max_scroll(), 0.);
    for area in [layout.header, layout.nav_list_clip] {
        app.pointer.mouse = (area.x + 10., area.y + 10.);
        app.frame.dirty = false;
        wheel(&mut app);
        assert_eq!(app.settings.scroll, 0.);
        assert_eq!(app.settings.nav_scroll, 0.);
        assert!(!app.frame.dirty);
        assert!(app.scroll.wheel.input_at.is_none());
    }
}

#[cfg(unix)]
#[test]
fn pinned_alias_keeps_registered_workspace_name_and_kind() {
    let mut app = settings_window(750.);
    let workspace = &mut app.registries.workspaces.workspaces[0];
    workspace.name = "Notebook".into();
    workspace.kind = plinth_config::WorkspaceKind::Managed;
    let alias = empty_folder("settings-shortcuts").join("alias");
    std::os::unix::fs::symlink(&workspace.path, &alias).unwrap();
    app.state.pinned_folders.push(alias.clone());
    let items = app.sync_folder_items();
    assert_eq!(items[0].path, alias);
    assert!(items[0].pinned && items[0].managed);
    assert_eq!(items[0].name, "Notebook");
    app.settings_show_page(SettingsPage::Files);
    app.config.default_file_location = Some(items[1].path.to_string_lossy().into_owned());
    app.settings_open_menu(Setting::DefaultFileLocation);
    let selected = MenuCommand::DefaultFileLocationPreset(0);
    assert!(app.menu_checked(selected));
    assert_eq!(app.menu_label(selected).title, "Notebook");
    assert!(
        app.menu_label(MenuCommand::DefaultFileLocationPreset(1))
            .title
            .is_empty()
    );
}

fn add_workspaces(app: &mut App, count: usize) {
    let base = empty_folder("workspace-options");
    for i in 0..count {
        let path = base.join(format!("notes-{i}"));
        std::fs::create_dir(&path).unwrap();
        app.registries.workspaces.ensure_mounted(&path);
    }
}

#[test]
fn default_location_prepares_options_once_and_uses_the_displayed_path() {
    let mut app = settings_window(750.);
    add_workspaces(&mut app, 199);
    app.settings_show_page(SettingsPage::Files);
    let path = app.registries.workspaces.workspaces[1].path.clone();
    app.config.default_file_location = Some(path.to_string_lossy().into_owned());
    app.settings_open_menu(Setting::DefaultFileLocation);
    let command = MenuCommand::DefaultFileLocationPreset(1);
    assert!(app.settings_menu_open(Setting::DefaultFileLocation));
    assert_eq!(app.menu_label(command).title, "notes-0");
    assert!(app.menu_checked(command));
    assert!(!app.menu_checked(MenuCommand::DefaultFileLocationNone));
    assert_eq!(app.settings.location_lists.get(), 1);

    // While the menu is open another window can update the pinned order.
    app.update_state(|state| {
        state.toggle_pinned_folder(&path);
    });
    app.run_menu_command(command);
    assert_eq!(
        app.config.default_file_location.as_deref().map(Path::new),
        Some(path.as_path())
    );
    assert_eq!(app.settings.location_lists.get(), 1);
    app.settings_open_menu(Setting::DefaultFileLocation);
    assert!(app.menu_checked(MenuCommand::DefaultFileLocationPreset(0)));
    assert_eq!(app.settings.location_lists.get(), 2);
}

#[test]
fn switcher_resolves_each_title_once_including_duplicates() {
    let mut app = app_with(&empty_folder("switcher-active"), false);
    app.panels.sidebar.legacy_chrome = false;
    add_workspaces(&mut app, 199);
    let entries = &mut app.registries.workspaces.workspaces;
    let n = entries.len();
    entries[n - 1].name = "Reading\tList".into();
    entries[n - 2].name = "Reading List".into();
    let first = entries[n - 1].path.clone();
    app.state.notebook_workspaces = vec![first.clone()];
    app.state.pinned_folders = vec![first.clone(), first.clone(), first.join("absent")];
    app.open_notebook_workspaces((15., 12.));
    let rows = &app.popup().unwrap().levels[0].rows;
    let count = rows
        .iter()
        .take_while(|row| matches!(row, PopupRow::Item { .. }))
        .count();
    assert_eq!(count, 200);
    let label = app.menu_label(MenuCommand::SwitchNotebookWorkspace(0));
    assert_eq!(label.title, "Reading List");
    assert!(label.subtitle.is_some());
    assert!(
        app.menu_label(MenuCommand::SwitchNotebookWorkspace(1))
            .subtitle
            .is_none()
    );
    assert_eq!(app.settings.workspace_titles.get(), count);
}

#[test]
fn workspace_input_reuses_unchanged_list() {
    let mut app = settings_window(750.);
    let base = empty_folder("scroll-workspaces");
    let template = app.registries.workspaces.workspaces[0].clone();
    app.registries
        .workspaces
        .workspaces
        .extend((1..1000).map(|i| {
            let name = format!("notebook-{i}");
            plinth_config::WorkspaceEntry {
                id: name.clone(),
                path: base.join(&name),
                name,
                ..template.clone()
            }
        }));
    app.settings_show_page(SettingsPage::Workspaces);
    let layout = app.settings_layout();
    assert_eq!(layout.sync_folders.items.len(), 1000);
    let height = layout.sync_folders.rows[0].row.h;
    assert!(layout.sync_folders.rows.len() <= (layout.body.h / height).ceil() as usize + 1);
    app.settings.folder_lists.set(0);
    for i in 0..20 {
        app.on_mouse_move(layout.body.x + 2., layout.body.y + 30. + i as f32);
        wheel(&mut app);
    }
    paint_once(&mut app);
    assert!(app.settings.scroll > 0.);
    assert_eq!(app.settings.folder_lists.get(), 0);
}

#[test]
fn scrolled_workspace_rows_only_cover_viewport_and_keep_absolute_actions() {
    let mut app = settings_window(410.);
    add_workspaces(&mut app, 64);
    app.settings_show_page(SettingsPage::Workspaces);
    let layout = app.settings_layout();
    let height = layout.sync_folders.rows[0].row.h;
    let index = 50;
    let path = layout.sync_folders.items[index].path.clone();
    app.settings.scroll = layout.sync_folders.card.y - layout.body.y + index as f32 * height - 4.;
    paint_once(&mut app);
    let layout = app.settings_layout();
    let rows = &layout.sync_folders.rows;
    assert_eq!(layout.sync_folders.card.h, height * 65.);
    assert_eq!(rows[0].index, index - 1);
    assert!(rows.len() <= (layout.body.h / height).ceil() as usize + 1);
    let pin = rows[1].pin;
    assert_eq!(
        layout.part_at(pin.x + 1., pin.y + 1.),
        Some(SettingsPart::SyncFolderPin(index))
    );
    app.on_mouse_move(pin.x + 1., pin.y + 1.);
    app.on_mouse_down(MouseButton::Left);
    assert!(app.state.is_folder_pinned(&path));
    app.settings.scroll = 0.;
    let layout = app.settings_layout();
    assert_eq!(layout.sync_folders.items[0].path, path);
    assert!(layout.sync_folders.items[0].pinned);
}

#[test]
fn unchanged_search_reuses_results_and_refreshes_on_query_or_module_change() {
    let mut app = settings_window(750.);
    app.settings.search.set_text("markdown");
    app.settings_search_changed();
    let layout = app.settings_layout();
    assert!(!layout.rows.is_empty());
    for i in 0..20 {
        app.on_mouse_move(layout.body.x + 2., layout.body.y + 30. + i as f32);
        wheel(&mut app);
    }
    assert_eq!(app.settings.searches.get(), 1);
    app.settings.search.set_text("no-matching-option");
    app.settings_search_changed();
    assert!(app.settings_layout().rows.is_empty());
    assert_eq!(app.settings.searches.get(), 2);
    app.settings.test_theme_tools = !app.settings_modules().theme_tools;
    assert!(app.settings_layout().rows.is_empty());
    assert_eq!(app.settings.searches.get(), 3);
}

#[test]
fn default_location_includes_unlisted_path_and_empty_choice() {
    let mut app = settings_window(750.);
    app.settings_show_page(SettingsPage::Files);
    let path = empty_folder("unlisted");
    app.config.default_file_location = Some(path.to_string_lossy().into_owned());
    app.settings_open_menu(Setting::DefaultFileLocation);
    let command = MenuCommand::DefaultFileLocationPreset(1);
    assert!(app.menu_checked(command));
    assert_eq!(app.menu_label(command).title, "unlisted");
    app.run_menu_command(MenuCommand::DefaultFileLocationNone);
    assert!(app.config.default_file_location.is_none());
    app.settings_open_menu(Setting::DefaultFileLocation);
    assert!(app.menu_checked(MenuCommand::DefaultFileLocationNone));
    assert!(!app.menu_checked(MenuCommand::DefaultFileLocationPreset(0)));
    assert!(app.menu_label(command).title.is_empty());
}
