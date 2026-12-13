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

#[test]
fn workspaces_settings_reflect_friendly_names_active_status_and_rename() {
    use crate::app::dialog::FormKind;

    let root = search_folder("workspaces-identity-and-rename");
    let external = root.join("ExternalDocs");
    let managed_dir = root.join("workspace-9");
    std::fs::create_dir_all(&external).unwrap();

    let mut app = app_with(&external, false);
    app.register_opened_workspace(&external);
    app.create_managed_workspace_in(&managed_dir, "Personal Space");
    let managed_canon = plinth_config::files::canonicalize(&managed_dir).unwrap();

    // 1. Settings list uses friendly registry name (`Personal Space`), not directory basename (`workspace-9`).
    let items = app.sync_folder_items();
    let active_idx = items
        .iter()
        .position(|item| item.path == managed_canon)
        .expect("managed workspace present");
    assert_eq!(items[active_idx].name, "Personal Space");
    assert!(items[active_idx].managed);
    assert!(items[active_idx].active);

    // 2. Standalone settings without an editor root falls back to active workspace registry entry.
    let mut standalone = blank_app(false);
    standalone.settings.standalone = true;
    standalone.settings.open = true;
    standalone.workspaces = app.workspaces.clone();
    assert!(standalone.editor.root().is_none());
    assert_eq!(
        standalone.effective_active_workspace_root(),
        Some(managed_canon.as_path())
    );
    let none_label = plinth_i18n::t!(
        "settings-sync-status-none",
        count = standalone.sync_folder_items().len()
    );
    assert_ne!(standalone.sync_status_summary_label(), none_label);

    // 3. Removing the active workspace from Settings is a no-op; managed workspace supports renaming.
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
        app.workspaces.find_by_path(&managed_canon).unwrap().name,
        "My Desk"
    );
    assert_eq!(app.sync_folder_items()[active_idx].name, "My Desk");

    // 4. `create_managed_workspace` opens the naming dialog (`NewWorkspace`), and named bootstrap uses sanitized folder + starter note.
    app.create_managed_workspace();
    assert_eq!(
        app.overlays.form_dialog.as_ref().map(|d| &d.kind),
        Some(&FormKind::NewWorkspace)
    );
    app.close_form_dialog();

    let slug = plinth_config::sanitize_workspace_dir_name("读书笔记 / Reading:01");
    assert_eq!(slug, "读书笔记 - Reading-01");
    let custom_dir = root.join(&slug);
    let custom_entry =
        plinth_config::bootstrap_named_workspace(&custom_dir, "读书笔记 / Reading:01", true)
            .unwrap();
    assert_eq!(custom_entry.name, "读书笔记 / Reading:01");
    let starter = std::fs::read_to_string(custom_dir.join("Welcome.md")).unwrap();
    assert!(starter.starts_with("# 读书笔记 / Reading:01"));
    assert!(!starter.contains("自动创建的默认个人工作区"));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn tour_steps_advance_with_keys_and_settle_cleanly() {
    let dir = search_folder("tour-steps");
    let mut app = app_with(&dir, false);
    assert!(!app.state.tour_seen);

    app.start_tour();
    assert!(app.tour.active);
    assert_eq!(app.tour.step, 0);

    assert!(app.tour_key(&winit::keyboard::Key::Named(
        winit::keyboard::NamedKey::ArrowRight
    )));
    assert_eq!(app.tour.step, 1);
    assert!(app.tour_key(&winit::keyboard::Key::Named(
        winit::keyboard::NamedKey::ArrowLeft
    )));
    assert_eq!(app.tour.step, 0);

    for _ in 0..crate::app::tour::TOUR_STEP_COUNT {
        assert!(app.tour_key(&winit::keyboard::Key::Named(
            winit::keyboard::NamedKey::Enter
        )));
    }
    assert!(!app.tour.active);
    assert!(app.state.tour_seen);
    assert!(!app.animating());

    // Replaying with Esc finishes cleanly too.
    app.start_tour();
    assert!(app.tour.active);
    assert!(app.tour_key(&winit::keyboard::Key::Named(
        winit::keyboard::NamedKey::Escape
    )));
    assert!(!app.tour.active);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn narrow_window_sidebar_toggle_opens_sheet_without_hover_trigger() {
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

    // Resize below SIDEBAR_AUTO_HIDE_WIDTH (720 px): sidebar stays collapsed; hover still does not open it.
    app.set_sidebar(true);
    app.panels.sidebar.motion = None;
    app.frame.renderer = Some(
        plinth_render::Renderer::offscreen(560.0, 720.0, SCALE, app.palette.frame_bg, None, None)
            .unwrap(),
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

    // Clicking outside the sheet on the editor dismisses the sheet.
    click(&mut app, (440.0, 220.0));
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

#[test]
fn new_doc_default_h1_and_typora_heading_shortcuts_work_in_markdown() {
    let dir = search_folder("new-doc-h1-typora");
    let mut app = app_with(&dir, false);
    app.config.markdown_new_doc_default_h1 = Some(true);
    app.config.markdown_heading_shortcuts_typora = Some(true);

    app.new_file();
    let text = app
        .editor
        .active()
        .and_then(|d| d.text().rope())
        .map(ToString::to_string)
        .unwrap_or_default();
    assert_eq!(text, "# ");

    assert!(
        crate::app::input::keyboard::typora_heading_shortcut("2")
            == Some(crate::keymap::Action::MarkdownHeading2)
    );
    app.run_action(crate::keymap::Action::MarkdownHeading2);
    let updated = app
        .editor
        .active()
        .and_then(|d| d.text().rope())
        .map(ToString::to_string)
        .unwrap_or_default();
    assert_eq!(updated, "## ");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn workspace_private_pin_syncs_with_registry_without_touching_folder() {
    let root = search_folder("workspace-pin-sync");
    std::fs::create_dir_all(&root).unwrap();
    let note = root.join("note.md");
    std::fs::write(&note, "# Pin Test\n").unwrap();
    let canon = plinth_config::files::canonicalize(&root).unwrap();

    let mut app = app_with(&root, false);
    app.register_opened_workspace(&root);
    app.set_note_pinned(&note, true);
    assert!(app.workspaces.is_pinned(&canon, "note.md"));
    assert!(!root.join(".plinth").exists());

    app.set_note_pinned(&note, false);
    assert!(!app.workspaces.is_pinned(&canon, "note.md"));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn appearance_exposes_tab_style_and_theme_studio() {
    let dir = search_folder("appearance-tab-style-studio");
    let mut app = app_with(&dir, false);
    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    paint(&mut app);

    let layout = app.settings_layout();
    assert!(layout.row(Setting::ThemeStudio).is_some());
    assert!(layout.row(Setting::TabStyle).is_some());

    app.settings_scroll_setting_into_view(Setting::TabStyle);
    paint(&mut app);
    click_part(&mut app, SettingsPart::Segment(Setting::TabStyle, 1));
    assert_eq!(app.effective_tab_style(), plinth_config::TabStyle::Pill);

    let _ = std::fs::remove_dir_all(&dir);
}
