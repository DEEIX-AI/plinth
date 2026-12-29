//! 设置浮层的测试：文件与同步目录列表。

mod appearance;
mod general;
mod performance;
mod search;
mod shortcuts;
mod startup;
mod writing_preview;

use super::*;
use winit::keyboard::{Key, KeyLocation, NamedKey, NativeKeyCode, PhysicalKey};

fn press(app: &mut App, key: NamedKey) {
    app.on_key_press(
        &crate::app::input::keyboard::KeyPress {
            state: winit::event::ElementState::Pressed,
            logical_key: Key::Named(key),
            physical_key: PhysicalKey::Unidentified(NativeKeyCode::Unidentified),
            location: KeyLocation::Standard,
            text: None,
            repeat: false,
        },
        "",
        None,
    );
}

#[test]
fn workspace_cards_keep_long_paths_clear_of_actions_when_resized() {
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.settings.standalone = true;
    let cloud =
        Path::new("/Users/demo/Library/Mobile Documents/com~apple~CloudDocs/Documents/录音手记");
    app.registries.workspaces.ensure_mounted(cloud);
    app.registries.workspaces.mark_active(cloud);
    app.open_settings_page(Some(SettingsPage::Workspaces));
    for (width, count, name) in [
        (705.0, 1, "workspace-card"),
        (705.0, 3, "workspace-list"),
        (520.0, 3, "workspace-narrow"),
    ] {
        if count > app.registries.workspaces.workspaces.len() {
            app.registries
                .workspaces
                .ensure_mounted(Path::new("/Users/demo/Documents/设计手记"));
            app.registries
                .workspaces
                .ensure_mounted(Path::new("/Users/demo/OneDrive/产品设计与用户研究长期归档"));
        }
        app.frame
            .renderer
            .as_mut()
            .unwrap()
            .resize_offscreen(width, 825.0, SCALE);
        shoot(&mut app, name);
        let layout = app.settings_layout();
        assert_eq!(layout.sync_folders.rows.len(), count);
        for (i, row) in layout.sync_folders.rows.iter().enumerate() {
            assert_eq!(row.pin.x, layout.sync_folders.rows[0].pin.x);
            assert!(row.info.right() <= row.pin.x || row.info.bottom() <= row.pin.y);
            assert_eq!(
                row.info.y - row.row.y,
                row.row.bottom() - row.info.bottom().max(row.pin.bottom())
            );
            assert_eq!(
                layout.part_at(row.pin.x + 1.0, row.pin.y + 1.0),
                Some(SettingsPart::SyncFolderPin(i))
            );
        }
    }
}

#[test]
fn files_and_sync_folder_list_supports_pin_open_and_remove() {
    let root = search_folder("settings-sync-folders");
    let first = root.join("VaultOne");
    let second = root.join("OneDrive - Contoso/Garden");
    std::fs::create_dir_all(&first).unwrap();
    std::fs::create_dir_all(&second).unwrap();
    let first = plinth_config::files::canonicalize(&first).unwrap();
    let second = plinth_config::files::canonicalize(&second).unwrap();

    let mut app = app_with(&first, false);
    app.add_sync_folder(&first);
    app.add_sync_folder(&second);
    app.open_settings();
    app.settings_show_page(SettingsPage::Workspaces);
    let layout = app.settings_layout();
    let row_y = layout.sync_folders.rows.first().map_or(0.0, |r| r.pin.y);
    app.settings.scroll = (row_y - layout.body.y - 40.0).clamp(0.0, layout.max_scroll());
    paint(&mut app);

    let items = app.sync_folder_items();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].path, second);
    assert!(items[0].system_managed);
    assert!(items[0].pinned);
    assert_eq!(items[1].path, first);
    assert!(!items[1].system_managed);
    assert!(items[1].active);

    // 取消置顶第一项，顺序保持或状态更新后再移除不会删除磁盘文件。
    click_part(&mut app, SettingsPart::SyncFolderPin(0));
    assert!(!app.state.is_folder_pinned(&second));

    // 点击第二项切换当前打开的目录。
    let open_index = app
        .sync_folder_items()
        .iter()
        .position(|item| item.path == second)
        .unwrap();
    click_part(&mut app, SettingsPart::SyncFolderOpen(open_index));
    assert!(!app.settings.open);
    assert_eq!(app.editor.root(), Some(second.as_path()));

    // 重新打开设置移除目录：列表删除但磁盘目录仍保留。
    app.open_settings();
    app.settings_show_page(SettingsPage::Workspaces);
    let layout = app.settings_layout();
    let row_y = layout.sync_folders.rows.first().map_or(0.0, |r| r.pin.y);
    app.settings.scroll = (row_y - layout.body.y - 40.0).clamp(0.0, layout.max_scroll());
    paint(&mut app);
    let remove_index = app
        .sync_folder_items()
        .iter()
        .position(|item| item.path == first)
        .unwrap();
    click_part(&mut app, SettingsPart::SyncFolderRemove(remove_index));
    assert!(!app.state.pinned_folders.contains(&first));
    assert!(!app.state.notebook_workspaces.contains(&first));
    assert!(first.is_dir());

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn workspaces_settings_register_mount_friendly_names_and_rename() {
    use crate::app::dialog::FormKind;

    let root = search_folder("workspaces-identity-and-rename");
    let external = root.join("ExternalDocs");
    let managed_dir = root.join("workspace-9");
    std::fs::create_dir_all(&external).unwrap();
    std::fs::write(external.join("readme.md"), "# External\n").unwrap();

    // Opening external folder mounts in-place with zero `.plinth/` dir; creating managed seeds Welcome.md.
    let mut app = app_with(&external, false);
    app.register_opened_workspace(&external);
    assert!(!app.registries.workspaces.is_managed(&external));
    assert!(!external.join(".plinth").exists());

    app.create_managed_workspace_in(&managed_dir, "Personal Space");
    let managed_canon = plinth_config::files::canonicalize(&managed_dir).unwrap();
    assert!(app.registries.workspaces.is_managed(&managed_canon));
    assert!(managed_canon.join("Welcome.md").is_file());

    let items = app.sync_folder_items();
    let active_idx = items
        .iter()
        .position(|item| item.path == managed_canon)
        .expect("managed workspace present");
    assert_eq!(items[active_idx].name, "Personal Space");
    assert!(items[active_idx].managed && items[active_idx].active);

    // Standalone settings without an editor root falls back to active workspace registry entry.
    let mut standalone = blank_app(false);
    standalone.settings.standalone = true;
    standalone.settings.open = true;
    standalone.registries.workspaces = app.registries.workspaces.clone();
    assert_eq!(
        standalone.effective_active_workspace_root(),
        Some(managed_canon.as_path())
    );

    // Removing the active workspace is a no-op; managed workspace supports renaming via FormDialog.
    let count_before = app.sync_folder_items().len();
    app.remove_sync_folder(active_idx);
    assert_eq!(app.sync_folder_items().len(), count_before);

    app.open_settings();
    app.settings_show_page(SettingsPage::Workspaces);
    paint(&mut app);
    click_part(&mut app, SettingsPart::SyncFolderRename(active_idx));
    assert_eq!(
        app.overlays.form_dialog.as_ref().map(|d| &d.kind),
        Some(&FormKind::RenameWorkspace {
            path: managed_canon.clone(),
        })
    );
    app.overlays
        .form_dialog
        .as_mut()
        .unwrap()
        .name
        .set_text("My Desk");
    app.submit_form_dialog();
    assert!(app.overlays.form_dialog.is_none());
    assert_eq!(
        app.registries
            .workspaces
            .find_by_path(&managed_canon)
            .unwrap()
            .name,
        "My Desk"
    );
    assert_eq!(app.sync_folder_items()[active_idx].name, "My Desk");

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn narrow_window_sidebar_toggle_opens_sheet_without_hover_trigger() {
    use crate::app::lifecycle::placement::{MIN_HEIGHT, MIN_WIDTH};

    let dir = search_folder("narrow-window-sidebar-sheet");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.md"), "# Note\n").unwrap();
    let mut app = app_with(&dir, false);
    app.panels.sidebar.legacy_chrome = false;
    paint(&mut app);

    // Wide window: closing sidebar and hovering the left edge must NOT auto-open a sheet.
    app.set_sidebar(false);
    app.panels.sidebar.motion = None;
    app.relayout();
    app.on_mouse_move(4.0, app.layout.top_bar.bottom() + 40.0);
    assert!(!app.panels.sidebar.visible);
    assert!(!app.panels.sidebar.peek);

    // At the minimum window size, the sidebar stays collapsed until opened explicitly.
    app.set_sidebar(true);
    app.panels.sidebar.motion = None;
    app.frame.renderer.as_mut().unwrap().resize_offscreen(
        MIN_WIDTH as f32,
        MIN_HEIGHT as f32,
        SCALE,
    );
    app.relayout();
    app.panels.sidebar.motion = None;
    paint(&mut app);
    assert!(!app.panels.sidebar.visible);
    assert!(app.panels.sidebar.auto_hidden);
    assert!(!app.panels.sidebar.peek);

    app.on_mouse_move(4.0, app.layout.top_bar.bottom() + 40.0);
    assert!(!app.panels.sidebar.peek);

    // Hovering top-left reveals `[ ◧ ]`, and clicking it in narrow mode opens the floating sheet.
    app.pointer.cursor_inside = true;
    let sb_x = app.layout.sidebar_button.x;
    app.on_mouse_move(sb_x + 12.0, 18.0);
    paint(&mut app);
    let sb = app.layout.sidebar_button;
    click(&mut app, (sb.x + sb.w * 0.5, sb.y + sb.h * 0.5));
    paint(&mut app);
    assert!(app.panels.sidebar.peek);
    assert!(!app.panels.sidebar.visible);
    let sheet = app.layout.sidebar;
    assert_eq!(sheet.w, app.panels.sidebar.width.round());
    assert_eq!(sheet, sheet.intersect(app.layout.window));

    // Clicking outside the sheet dismisses it cleanly.
    let outside_x = (sheet.right() + app.layout.window.right()) * 0.5;
    click(&mut app, (outside_x, sheet.y + sheet.h * 0.5));
    assert!(!app.panels.sidebar.peek);

    // Re-opening sheet and pressing Escape dismisses it cleanly too.
    app.toggle_sidebar();
    assert!(app.panels.sidebar.peek);
    let esc = crate::app::input::keyboard::KeyPress {
        state: winit::event::ElementState::Pressed,
        logical_key: winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape),
        physical_key: winit::keyboard::PhysicalKey::Unidentified(
            winit::keyboard::NativeKeyCode::Unidentified,
        ),
        location: winit::keyboard::KeyLocation::Standard,
        text: None,
        repeat: false,
    };
    app.on_key_press(&esc, "", None);
    assert!(!app.panels.sidebar.peek);

    // Re-open sheet then widen window past threshold: seamlessly transitions to docked sidebar.
    app.toggle_sidebar();
    assert!(app.panels.sidebar.peek);
    app.frame.renderer = Some(
        plinth_render::Renderer::offscreen(1280.0, 820.0, SCALE, app.palette.frame_bg, None, None)
            .unwrap(),
    );
    app.relayout();
    assert!(!app.panels.sidebar.peek);
    assert!(app.panels.sidebar.visible);

    let _ = std::fs::remove_dir_all(&dir);
}
