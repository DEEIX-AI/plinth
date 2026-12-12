//! 「导出预设管理」与「同步通道配置」通用二级详情页交互测试。

use super::*;

fn scroll_to_setting(app: &mut App, setting: Setting) {
    let layout = app.settings_layout();
    let row = layout.row(setting).unwrap().row;
    let max = layout.max_scroll();
    if row.y < layout.body.y {
        app.settings.scroll = (app.settings.scroll + row.y - layout.body.y - 12.0).clamp(0.0, max);
    } else if row.bottom() > layout.body.bottom() {
        app.settings.scroll =
            (app.settings.scroll + row.bottom() - layout.body.bottom() + 12.0).clamp(0.0, max);
    }
    paint(app);
}

#[test]
fn export_presets_manager_subpage_duplicates_edits_applies_and_deletes_presets() {
    let dir = search_folder("settings-export-subpage");
    let mut app = app_with(&dir, false);
    app.open_settings();
    app.settings_show_page(SettingsPage::ImportExport);
    paint(&mut app);

    scroll_to_setting(&mut app, Setting::ExportPresetsManager);
    click_part(
        &mut app,
        SettingsPart::Action(Setting::ExportPresetsManager),
    );
    paint(&mut app);
    assert_eq!(
        app.detail_subpage_setting(),
        Some(Setting::ExportPresetsManager)
    );
    assert!(app.settings_layout().subpage_back.is_some());

    // 复制当前预设并确认新建预设成为当前编辑对象。
    let initial_len = app.export_presets.presets.len();
    scroll_to_setting(&mut app, Setting::ExportSubpageDuplicate);
    click_part(
        &mut app,
        SettingsPart::Action(Setting::ExportSubpageDuplicate),
    );
    paint(&mut app);
    assert_eq!(app.export_presets.presets.len(), initial_len + 1);
    let custom_id = app.export_subpage_preset().id.clone();
    assert!(custom_id.starts_with("custom-"));

    // 重命名并修改多个格式参数。
    scroll_to_setting(&mut app, Setting::ExportSubpageName);
    click_part(&mut app, SettingsPart::Field(Setting::ExportSubpageName));
    app.edit_field(|field| {
        field.select_all();
        field.insert("Custom Blog")
    });
    app.settings_commit_field();
    assert_eq!(app.export_subpage_preset().name, "Custom Blog");

    scroll_to_setting(&mut app, Setting::ExportSubpagePdfPageSize);
    click_part(
        &mut app,
        SettingsPart::Segment(Setting::ExportSubpagePdfPageSize, 2),
    );
    assert_eq!(
        app.export_subpage_preset().pdf_page_size,
        plinth_config::PdfPageSize::A5
    );

    scroll_to_setting(&mut app, Setting::ExportSubpageImageScale);
    click_part(
        &mut app,
        SettingsPart::Segment(Setting::ExportSubpageImageScale, 2),
    );
    assert_eq!(app.export_subpage_preset().image_scale, 3.0);

    scroll_to_setting(&mut app, Setting::ExportSubpagePdfHeaderFooter);
    click_part(
        &mut app,
        SettingsPart::Switch(Setting::ExportSubpagePdfHeaderFooter),
    );
    assert!(!app.export_subpage_preset().pdf_header_footer);

    // 设为默认导出预设后，全局导出配置同步更新。
    scroll_to_setting(&mut app, Setting::ExportSubpageApply);
    click_part(&mut app, SettingsPart::Action(Setting::ExportSubpageApply));
    assert_eq!(app.export_presets.active_id, custom_id);
    assert_eq!(
        app.config.export_pdf_page_size,
        Some(plinth_config::PdfPageSize::A5)
    );
    assert_eq!(
        app.config.export_image_scale,
        Some(plinth_config::ExportImageScale::ThreeX)
    );
    assert_eq!(app.config.export_pdf_header_footer, Some(false));

    // 删除该自定义预设后自动回退为剩余预设。
    scroll_to_setting(&mut app, Setting::ExportSubpageDelete);
    click_part(&mut app, SettingsPart::Action(Setting::ExportSubpageDelete));
    paint(&mut app);
    assert_eq!(app.export_presets.presets.len(), initial_len);
    assert_ne!(app.export_presets.active_id, custom_id);

    // 点击返回按钮回到「导入与导出」首页，并保持在设置卡片中。
    click_part(&mut app, SettingsPart::SubpageBack);
    paint(&mut app);
    assert_eq!(app.detail_subpage_setting(), None);
    assert_eq!(app.settings_layout().page, SettingsPage::ImportExport);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sync_profile_form_subpage_saves_removes_and_guards_cloud_folders() {
    let dir = search_folder("settings-sync-subpage");
    let canonical = plinth_config::files::canonicalize(&dir).unwrap();
    let mut app = app_with(&dir, false);
    app.open_settings();
    app.settings_show_page(SettingsPage::Sync);
    paint(&mut app);

    scroll_to_setting(&mut app, Setting::SyncProfileForm);
    click_part(&mut app, SettingsPart::Action(Setting::SyncProfileForm));
    paint(&mut app);
    assert_eq!(app.detail_subpage_setting(), Some(Setting::SyncProfileForm));
    assert!(app.sync_form_can_edit());

    // 切换通道为 S3、填写端点与加密开关并保存。
    scroll_to_setting(&mut app, Setting::SyncFormChannel);
    click_part(&mut app, SettingsPart::Segment(Setting::SyncFormChannel, 2));
    scroll_to_setting(&mut app, Setting::SyncFormEnabled);
    click_part(&mut app, SettingsPart::Switch(Setting::SyncFormEnabled));
    scroll_to_setting(&mut app, Setting::SyncFormE2ee);
    click_part(&mut app, SettingsPart::Switch(Setting::SyncFormE2ee));

    scroll_to_setting(&mut app, Setting::SyncFormRemoteUrl);
    click_part(&mut app, SettingsPart::Field(Setting::SyncFormRemoteUrl));
    app.edit_field(|field| field.insert("https://r2.example.com"));
    app.settings_commit_field();

    scroll_to_setting(&mut app, Setting::SyncFormBucketOrRepo);
    click_part(&mut app, SettingsPart::Field(Setting::SyncFormBucketOrRepo));
    app.edit_field(|field| field.insert("notes-bucket"));
    app.settings_commit_field();

    scroll_to_setting(&mut app, Setting::SyncFormSave);
    click_part(&mut app, SettingsPart::Action(Setting::SyncFormSave));
    let saved = app
        .sync_profiles
        .for_folder(&canonical)
        .expect("profile should be saved for workspace");
    assert_eq!(saved.channel, plinth_config::sync::SyncChannelKind::S3);
    assert!(saved.enabled);
    assert!(saved.e2ee_enabled);
    assert_eq!(saved.remote_url, "https://r2.example.com");
    assert_eq!(saved.bucket_or_repo, "notes-bucket");

    // 移除同步绑定后应从 SyncProfiles 删除。
    paint(&mut app);
    scroll_to_setting(&mut app, Setting::SyncFormRemove);
    click_part(&mut app, SettingsPart::Action(Setting::SyncFormRemove));
    assert!(app.sync_profiles.for_folder(&canonical).is_none());

    // 按 Esc 先退出二级页，不关闭整个设置窗。
    let esc = crate::app::input::keyboard::KeyPress {
        state: winit::event::ElementState::Pressed,
        logical_key: winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape),
        physical_key: winit::keyboard::PhysicalKey::Code(winit::keyboard::KeyCode::Escape),
        location: winit::keyboard::KeyLocation::Standard,
        text: None,
        repeat: false,
    };
    app.on_key_press(&esc, "", None);
    assert!(app.settings.open);
    assert_eq!(app.detail_subpage_setting(), None);
    assert_eq!(app.settings_layout().page, SettingsPage::Sync);

    // 系统网盘托管目录下，同步通道表单禁用交互与保存按钮。
    let cloud = dir.join("OneDrive - Contoso/CloudVault");
    std::fs::create_dir_all(&cloud).unwrap();
    let mut cloud_app = app_with(&cloud, false);
    cloud_app.open_settings();
    cloud_app.settings_show_page(SettingsPage::Sync);
    cloud_app.open_sync_subpage();
    paint(&mut cloud_app);
    assert!(!cloud_app.sync_form_can_edit());
    scroll_to_setting(&mut cloud_app, Setting::SyncFormSave);
    let save_point = settings_point(&cloud_app, SettingsPart::Action(Setting::SyncFormSave));
    assert_eq!(cloud_app.settings_part_at(save_point.0, save_point.1), None);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn status_bar_subpage_requires_switch_on_and_updates_items_and_date_format() {
    use plinth_config::StatusBarDateFormat;

    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    paint(&mut app);

    scroll_to_setting(&mut app, Setting::StatusBar);
    assert!(!app.switch_on(Setting::StatusBar));

    // 状态栏处于关闭状态时，点击开关左侧行体不可进入二级页面。
    let entry_point = settings_point(&app, SettingsPart::SubpageEntry(Setting::StatusBar));
    assert_eq!(app.settings_part_at(entry_point.0, entry_point.1), None);
    click(&mut app, entry_point);
    paint(&mut app);
    assert_eq!(app.detail_subpage_setting(), None);

    // 打开状态栏开关后，整行支持下钻进入「外观 → 状态栏」二级页面。
    click_part(&mut app, SettingsPart::Switch(Setting::StatusBar));
    paint(&mut app);
    assert!(app.switch_on(Setting::StatusBar));
    assert_eq!(
        app.settings_part_at(entry_point.0, entry_point.1),
        Some(SettingsPart::SubpageEntry(Setting::StatusBar))
    );

    click_part(&mut app, SettingsPart::SubpageEntry(Setting::StatusBar));
    paint(&mut app);
    assert_eq!(app.detail_subpage_setting(), Some(Setting::StatusBar));
    assert!(app.settings_layout().subpage_back.is_some());
    assert!(
        app.settings_layout()
            .demos
            .iter()
            .any(|slot| slot.kind == crate::layout::SettingDemo::StatusBar)
    );

    // 切换创建日期开关。
    scroll_to_setting(&mut app, Setting::StatusBarShowCreated);
    assert!(!app.status_bar_show_created());
    click_part(
        &mut app,
        SettingsPart::Switch(Setting::StatusBarShowCreated),
    );
    paint(&mut app);
    assert!(app.status_bar_show_created());
    assert_eq!(app.config.status_bar_show_created, Some(true));

    // 切换所有 4 种日期格式选项。
    scroll_to_setting(&mut app, Setting::StatusBarDateFormat);
    for (idx, expected) in StatusBarDateFormat::ALL.into_iter().enumerate() {
        click_part(
            &mut app,
            SettingsPart::Segment(Setting::StatusBarDateFormat, idx),
        );
        paint(&mut app);
        assert_eq!(app.status_bar_date_format(), expected);
        assert_eq!(app.config.status_bar_date_format, Some(expected));
    }

    // 返回上一页恢复「外观」并保持选中状态栏行。
    click_part(&mut app, SettingsPart::SubpageBack);
    paint(&mut app);
    assert_eq!(app.detail_subpage_setting(), None);
    assert_eq!(app.settings_layout().page, SettingsPage::Appearance);
    assert_eq!(app.settings.selected, Setting::StatusBar);
}
