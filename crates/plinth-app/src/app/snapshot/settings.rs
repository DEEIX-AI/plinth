//! 设置浮层的测试：文件与同步目录列表。

mod appearance;
mod general;
mod search;
mod shortcuts;
mod startup;

use super::*;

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
fn managed_and_mounted_workspaces_register_without_creating_hidden_dirs_in_external_folders() {
    let root = search_folder("workspaces-managed-mounted");
    let external = root.join("ExternalDocs");
    let managed_dir = root.join("ManagedPersonal");
    std::fs::create_dir_all(&external).unwrap();
    std::fs::write(external.join("readme.md"), "# External\n").unwrap();

    // Open external folder -> mounted in-place with zero `.plinth/` hidden dir.
    let mut app = app_with(&external, false);
    app.register_opened_workspace(&external);
    assert!(!app.workspaces.is_managed(&external));
    assert!(!external.join(".plinth").exists());

    // Create a managed workspace in isolated temp dir -> seeds Welcome.md & registers as Managed.
    app.create_managed_workspace_in(&managed_dir, "Personal");
    let managed_canon = plinth_config::files::canonicalize(&managed_dir).unwrap();
    let external_canon = plinth_config::files::canonicalize(&external).unwrap();
    assert!(app.workspaces.is_managed(&managed_canon));
    assert!(managed_canon.join("Welcome.md").is_file());
    assert_eq!(app.editor.root(), Some(managed_canon.as_path()));

    // Both show up in Workspaces settings list cleanly.
    let items = app.sync_folder_items();
    assert!(items.iter().any(|item| item.path == managed_canon));
    assert!(items.iter().any(|item| item.path == external_canon));

    let _ = std::fs::remove_dir_all(&root);
}
