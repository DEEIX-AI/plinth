//! 「通用」设置页的外部文件路由测试。

use plinth_config::ExternalFileOpen;
use plinth_i18n::t;

use super::*;
use crate::plinth::{ExternalOpenPlan, Plinth};

#[test]
fn auto_save_settings_round_trip_as_independent_switches() {
    use plinth_config::Config;
    let root = sample_folder("save-mode");
    let path = root.join("config.json");
    let mut app = app_with(&root, false);
    app.store.config_path = Some(path.clone());
    app.settings.standalone = true;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(520.0, 825.0, SCALE);
    app.open_settings_page(Some(SettingsPage::Files));
    shoot(&mut app, "autosave-settings-narrow");
    let layout = app.settings_layout();
    for option in [
        Setting::AutoSave,
        Setting::AutoSaveDelay,
        Setting::SaveOnSwitch,
    ] {
        let row = layout.row(option).unwrap();
        assert!(row.text.right() <= row.control.x || row.text.bottom() <= row.control.y);
        assert!(row.control.right() <= row.row.right());
    }
    let delay = Setting::AutoSaveDelay;
    assert_eq!(
        app.settings_popup_label(delay),
        t!("settings-auto-save-instant")
    );
    click_part(&mut app, SettingsPart::Action(delay));
    assert!(app.settings_menu_open(delay));
    assert!(app.menu_checked(MenuCommand::AutoSaveDelay(10)));
    assert_eq!(
        menu_commands(&app),
        [10, 1000, 2000, 3000, 5000, 10_000].map(|ms| (MenuCommand::AutoSaveDelay(ms), true))
    );
    shoot(&mut app, "autosave-delay-menu");
    for ms in [1000, 2000, 3000, 5000, 10_000, 10] {
        let command = MenuCommand::AutoSaveDelay(ms);
        let label = app.menu_label(command).title;
        assert!(!label.is_empty());
        app.run_menu_command(command);
        assert_eq!(app.settings_popup_label(delay), label);
        assert_eq!(Config::load_from(&path).0.auto_save_delay, Some(ms));
        click_part(&mut app, SettingsPart::Action(delay));
        assert!(app.menu_checked(command));
    }
    app.run_menu_command(MenuCommand::AutoSaveDelay(1000));
    assert_ne!(t!("settings-save-on-switch"), "settings-save-on-switch");
    assert!(app.switch_on(Setting::AutoSave));
    assert!(!app.switch_on(Setting::SaveOnSwitch));
    for (switch, idle, on_change) in [
        (Setting::SaveOnSwitch, true, true),
        (Setting::AutoSave, false, true),
        (Setting::SaveOnSwitch, false, false),
        (Setting::AutoSave, true, false),
    ] {
        // Hiding the delay menu moves the next switch into its old hit area.
        paint(&mut app);
        click_part(&mut app, SettingsPart::Switch(switch));
        assert_eq!(app.switch_on(Setting::AutoSave), idle);
        assert_eq!(app.switch_on(Setting::SaveOnSwitch), on_change);
        let (config, problems) = Config::load_from(&path);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(app.settings_layout().row(delay).is_some(), idle);
        assert_eq!(
            Setting::found("autoSaveDelay", app.settings_modules()).contains(&delay),
            idle
        );
        assert_eq!(config.auto_save_delay, Some(1000));
        assert_eq!(config.save_after_idle(), idle);
        assert_eq!(config.save_on_switch(), on_change);
        assert!(!config.legacy_focus_save());
    }
    app.config.auto_save_delay = Some(250);
    assert_eq!(
        app.settings_popup_label(delay),
        t!("settings-auto-save-milliseconds", count = "250")
    );
    click_part(&mut app, SettingsPart::Action(delay));
    assert!(
        menu_commands(&app)
            .iter()
            .all(|(cmd, _)| !app.menu_checked(*cmd))
    );
    assert_eq!(app.config.auto_save_delay, Some(250));
}

#[test]
fn about_shows_build_and_product_links_and_keeps_diagnostics_searchable() {
    for dark in [false, true] {
        let mut app = blank_app(dark);
        app.panels.sidebar.legacy_chrome = false;
        app.settings.standalone = true;
        app.frame
            .renderer
            .as_mut()
            .unwrap()
            .resize_offscreen(800.0, 618.0, SCALE);
        app.relayout();
        app.open_settings_page(Some(SettingsPage::About));
        let layout = app.settings_layout();
        let about = layout.about_layout.as_ref().unwrap();
        assert_eq!(layout.max_scroll(), 0.0);
        assert_eq!(
            about
                .link_buttons
                .iter()
                .map(|p| p.action)
                .collect::<Vec<_>>(),
            [
                crate::layout::AboutAction::Website,
                crate::layout::AboutAction::Documentation,
                crate::layout::AboutAction::ReleaseNotes,
                crate::layout::AboutAction::GitHub,
            ]
        );
        let winc = about.winc_row;
        assert_eq!(
            about.part_at(winc.x + winc.w / 2.0, winc.y + winc.h / 2.0),
            Some(SettingsPart::About(crate::layout::AboutAction::Winc))
        );
        let body = about.body;
        paint(&mut app);
        let about = app.settings_layout().about_layout.unwrap();
        assert_same_hits(body, 2.0, &app.hits.settings_parts, |x, y| {
            about.part_at(x, y)
        });
        assert_eq!(Setting::CopyDiagnostics.page(), Some(SettingsPage::General));
        assert!(Setting::found("诊断", app.settings_modules()).contains(&Setting::CopyDiagnostics));
        assert!(
            Setting::found("布局 动效", app.settings_modules()).contains(&Setting::UiAnimations)
        );
        assert!(
            crate::layout::about_link(Setting::Website)
                .unwrap()
                .starts_with("https://plinthwrite.com")
        );
        assert!(
            crate::layout::about_link(Setting::Documentation)
                .unwrap()
                .starts_with("https://docs.plinthwrite.com/")
        );
        shoot(&mut app, if dark { "about-dark" } else { "about-light" });
        if !dark {
            // 触发小隙眨眼 + 弹跳帧，核验四层 SVG 合成与眼神追踪。
            app.on_mouse_move(680.0, 220.0);
            app.settings.about_mascot_hop = Some(crate::app::animation::Clock::stopped(
                std::time::Duration::from_millis(420),
                std::time::Duration::from_millis(142),
            ));
            shoot(&mut app, "about-mascot-blink");
            app.settings.about_mascot_hop = None;
            app.on_mouse_move(0.0, 0.0);
        }
        if dark {
            click_part(
                &mut app,
                SettingsPart::About(crate::layout::AboutAction::Logo),
            );
            assert!(app.clipboard.text().is_none());
            click_part(
                &mut app,
                SettingsPart::About(crate::layout::AboutAction::Version),
            );
            assert_eq!(app.clipboard.text(), Some(crate::layout::version_label()));
            click_part(
                &mut app,
                SettingsPart::About(crate::layout::AboutAction::Diagnostics),
            );
            assert_eq!(app.clipboard.text(), Some(app.diagnostics_summary()));
            click_part(
                &mut app,
                SettingsPart::About(crate::layout::AboutAction::Contact),
            );
            assert_eq!(
                app.clipboard.text().as_deref(),
                Some(crate::layout::contact_email())
            );
        }
        if !dark {
            for (page, name) in [
                (SettingsPage::Interface, "interface"),
                (SettingsPage::Workspaces, "workspaces"),
                (SettingsPage::Files, "files"),
                (SettingsPage::General, "general"),
                (SettingsPage::Appearance, "type"),
            ] {
                app.settings_show_page(page);
                shoot(&mut app, name);
            }
        }
    }
}

#[test]
fn external_file_open_choice_and_plan_route_correctly() {
    let dir = search_folder("settings-external-open");
    let ws = dir.join("ws");
    let other_ws = dir.join("other-ws");
    let outside = dir.join("outside");
    std::fs::create_dir_all(&ws).unwrap();
    std::fs::create_dir_all(&other_ws).unwrap();
    std::fs::create_dir_all(&outside).unwrap();

    let inside_note = ws.join("inside.md");
    let outside_note = outside.join("note.md");
    let recorded_note = other_ws.join("recorded.md");
    std::fs::write(&inside_note, "# Inside\n").unwrap();
    std::fs::write(&outside_note, "# Outside\n").unwrap();
    std::fs::write(&recorded_note, "# Recorded\n").unwrap();

    let ws_canon = plinth_config::files::canonicalize(&ws).unwrap();
    let other_canon = plinth_config::files::canonicalize(&other_ws).unwrap();
    let outside_canon = plinth_config::files::canonicalize(&outside_note).unwrap();
    let recorded_canon = plinth_config::files::canonicalize(&recorded_note).unwrap();

    // 1. UI 下拉选项切换与默认值。
    let mut app = app_with(&inside_note, false);
    app.open_settings();
    app.settings_show_page(SettingsPage::General);
    paint(&mut app);

    assert_eq!(
        app.settings_popup_label(Setting::ExternalFileOpen),
        t!("settings-external-file-open-standalone")
    );
    click_part(&mut app, SettingsPart::Action(Setting::ExternalFileOpen));
    assert_eq!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(&MenuTarget::ExternalFileOpen)
    );
    assert!(app.menu_checked(MenuCommand::ExternalFileOpen(0)));

    app.run_menu_command(MenuCommand::ExternalFileOpen(1));
    assert_eq!(
        app.config.external_file_open,
        Some(ExternalFileOpen::NewTab)
    );
    assert_eq!(
        app.settings_popup_label(Setting::ExternalFileOpen),
        t!("settings-external-file-open-new-tab")
    );

    // 2. Plinth 路由策略验证：工作区内文件命中所属窗口；工作区外文件随设置切换。
    let target = |path: &Path| crate::cli::Target {
        path: path.to_path_buf(),
        line: None,
        col: None,
    };

    let mut plinth = Plinth::new(None, None);
    let mut ws_app = app_with(&inside_note, false);
    ws_app.state.register_notebook(&other_canon);
    let ws_key = plinth.add_detached(ws_app);
    plinth.set_active(ws_key);
    plinth.settle_for_test();

    // 默认（Standalone）：工作区内命中 ws_key；外部文件走独立窗口；未打开的已记录工作区走独立窗口。
    assert_eq!(
        plinth.external_open_plan_for_test(&[target(&ws_canon.join("inside.md"))]),
        ExternalOpenPlan::ExistingWindow(ws_key)
    );
    assert_eq!(
        plinth.external_open_plan_for_test(&[target(&outside_canon)]),
        ExternalOpenPlan::Standalone
    );
    assert_eq!(
        plinth.external_open_plan_for_test(&[target(&recorded_canon)]),
        ExternalOpenPlan::Standalone
    );

    // NewTab：外部文件优先进当前常规编辑窗口的新标签；若当前全是独立窗口则新建常规窗口。
    plinth.app(ws_key).config.external_file_open = Some(ExternalFileOpen::NewTab);
    plinth.settle_for_test();
    assert_eq!(
        plinth.external_open_plan_for_test(&[target(&outside_canon)]),
        ExternalOpenPlan::ExistingWindow(ws_key)
    );

    let mut solo_only = Plinth::new(None, None);
    let mut solo_app = blank_app(false);
    solo_app.init_standalone_doc();
    solo_app.config.external_file_open = Some(ExternalFileOpen::NewTab);
    let solo_key = solo_only.add_detached(solo_app);
    solo_only.set_active(solo_key);
    solo_only.settle_for_test();
    assert_eq!(
        solo_only.external_open_plan_for_test(&[target(&outside_canon)]),
        ExternalOpenPlan::NewWindow(None)
    );

    // NewWindow：纯外部文件新建空白窗口；已记录工作区中的文件新建并打开该工作区窗口。
    plinth.app(ws_key).config.external_file_open = Some(ExternalFileOpen::NewWindow);
    plinth.settle_for_test();
    assert_eq!(
        plinth.external_open_plan_for_test(&[target(&outside_canon)]),
        ExternalOpenPlan::NewWindow(None)
    );
    assert_eq!(
        plinth.external_open_plan_for_test(&[target(&recorded_canon)]),
        ExternalOpenPlan::NewWindow(Some(other_canon))
    );

    let _ = std::fs::remove_dir_all(&dir);
}

fn click_settings_restart(plinth: &mut Plinth, main: crate::plinth::WindowKey) {
    use crate::plinth::UpdateState;
    let settings = plinth.settings_for_test(main, SettingsPage::General);
    let side = crate::theme::SETTINGS_W;
    settings.frame.renderer = Some(Renderer::offscreen_with_glyphs(
        side,
        side,
        SCALE,
        settings.palette.frame_bg,
        shared_default_glyphs(),
    ));
    settings.measure_fonts();
    let version = "9.9.9".to_owned();
    *settings.link.shared.update_state.borrow_mut() = UpdateState::Downloading(version.clone(), 90);
    paint(settings);
    settings.settings_scroll_setting_into_view(Setting::Updates);
    let action = SettingsPart::Action(Setting::Updates);
    let (x, y) = settings_point(settings, action);
    assert_eq!(settings.settings_part_at(x, y), None);
    assert!(
        !settings
            .settings_button_spec(Setting::Updates)
            .unwrap()
            .enabled
    );
    *settings.link.shared.update_state.borrow_mut() = UpdateState::Ready(version);
    paint(settings);
    let button = settings.settings_button_spec(Setting::Updates).unwrap();
    assert!(button.enabled);
    assert_eq!(button.label, t!("workspace-status-update-restart"));
    let (x, y) = settings_point(settings, action);
    assert_eq!(
        settings.settings_part_at(x, y),
        Some(action),
        "{x}, {y} {:?}",
        settings.settings_layout().body
    );
    click(settings, (x, y));
    assert!(settings.link.shared.restart_after_update.get());
}

#[test]
fn settings_restart_exits_the_document_windows() {
    let mut plinth = Plinth::new(None, None);
    let main = plinth.add_detached(blank_app(false));
    let other = plinth.add_detached(blank_app(false));
    click_settings_restart(&mut plinth, main);
    assert!(plinth.settle_for_test().1);
    assert!(plinth.app(main).closing.quit_requested);
    assert!(plinth.app(other).closing.quit_requested);
    assert!(plinth.restart_after_update());
}

#[test]
fn cancelling_settings_restart_does_not_relaunch_on_a_later_quit() {
    let mut plinth = Plinth::new(None, None);
    let main = plinth.add_detached(blank_app(false));
    let editor = plinth.app(main);
    editor.config.hot_exit = Some(false);
    editor.new_file();
    editor.run(Command::Insert("unsaved".into()));
    click_settings_restart(&mut plinth, main);
    assert!(!plinth.settle_for_test().1);
    assert!(plinth.app(main).quit_pending());
    assert!(!plinth.restart_after_update());
    plinth.app(main).answer_save_prompt(SaveChoice::Cancel);
    assert!(!plinth.settle_for_test().1);
    assert!(plinth.app(main).editor.active().unwrap().is_dirty());

    plinth.app(main).request_quit();
    plinth.app(main).answer_save_prompt(SaveChoice::Discard);
    assert!(plinth.settle_for_test().1);
    assert!(!plinth.restart_after_update());
}

#[test]
fn markdown_default_view_reaches_the_existing_editor_window() {
    use plinth_editor::PreviewMode::{Preview, Source};

    let dir = empty_folder("default-view-settings");
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.store.config_path = Some(dir.join("config.json"));
    App::apply_markdown_default_view(&mut app.editor, &app.config, &app.state);
    let first = dir.join("first.md");
    std::fs::write(&first, "# First\n").unwrap();
    app.open_path(&first);
    paint(&mut app);

    let mut plinth = Plinth::new(None, None);
    let main = plinth.add_detached(app);
    let settings = plinth.settings_for_test(main, SettingsPage::Editor);
    let key = settings.link.key.unwrap();
    for (index, file, current, expected) in [
        (1, "source.md", Preview, Source),
        (0, "rich.md", Source, Preview),
    ] {
        plinth
            .app(key)
            .set_segmented_choice(Setting::MarkdownDefaultView, index);
        plinth.settle_for_test();
        let app = plinth.app(main);
        assert_eq!(app.preferred_markdown_mode(), expected);
        assert_eq!(app.editor.active().unwrap().preview_mode(), current);

        // 普通打开按编辑器的默认视图加载，不经过双链打开后的模式校正。
        let next = dir.join(file);
        std::fs::write(&next, "# Next\n").unwrap();
        app.open_path(&next);
        paint(app);
        assert_eq!(app.editor.active().unwrap().preview_mode(), expected);
    }
}

#[test]
fn developer_mode_switch_is_searchable_and_updates_the_editor() {
    let dir = sample_folder("developer-mode-toggle");
    let path = dir.join("config.json");
    let mut plinth = Plinth::new(None, None);
    let main = plinth.add_detached(app_with(&dir.join("short.rs"), false));
    let editor = plinth.app(main);
    editor.store.config_path = Some(path.clone());
    editor.redraw();
    assert!(editor.frame.monitor.is_none());
    let settings = plinth.settings_for_test(main, SettingsPage::General);
    let key = settings.link.key.unwrap();
    let side = crate::theme::SETTINGS_W;
    settings.frame.renderer = Some(Renderer::offscreen_with_glyphs(
        side,
        side,
        SCALE,
        settings.palette.frame_bg,
        shared_default_glyphs(),
    ));
    settings.measure_fonts();
    let item = Setting::DeveloperMode;
    let trace = Setting::MarkdownInputTrace;
    assert!(settings.setting_dimmed(trace));
    assert!(Setting::found("Markdown", settings.settings_modules()).contains(&trace));
    let guides = Setting::MarkdownLayoutGuides;
    assert!(settings.setting_dimmed(guides));
    assert!(Setting::found("Markdown", settings.settings_modules()).contains(&guides));
    assert!(Setting::found("FPS", settings.settings_modules()).contains(&item));
    assert!(!settings.switch_on(item));
    for enabled in [true, false] {
        let settings = plinth.app(key);
        settings.open_detail_subpage(Setting::AdvancedSettings);
        settings.settings_scroll_setting_into_view(item);
        paint(settings);
        click_part(settings, SettingsPart::Switch(item));
        assert_eq!(settings.switch_on(item), enabled);
        assert_eq!(settings.setting_dimmed(guides), !enabled);
        assert_eq!(settings.setting_dimmed(trace), !enabled);
        if enabled {
            settings.settings_scroll_setting_into_view(guides);
            paint(settings);
            click_part(settings, SettingsPart::Switch(guides));
            assert!(settings.switch_on(guides));
            settings.settings_scroll_setting_into_view(trace);
            paint(settings);
            click_part(settings, SettingsPart::Switch(trace));
            assert!(settings.switch_on(trace));
        }
        assert!(settings.performance_bounds().is_none());
        plinth.settle_for_test();
        let editor = plinth.app(main);
        editor.redraw();
        assert_eq!(editor.frame.monitor.is_some(), enabled);
        assert_eq!(editor.config.ui_markdown_layout_guides, Some(true));
        assert_eq!(editor.config.ui_markdown_input_trace, Some(true));
        assert_eq!(
            Config::load_from(&path).0.ui_markdown_input_trace,
            Some(true)
        );
        assert_eq!(
            Config::load_from(&path).0.ui_markdown_layout_guides,
            Some(true)
        );
        assert_eq!(Config::load_from(&path).0.ui_developer_mode, Some(enabled));
        if enabled {
            shoot(editor, "developer-mode-editor");
            shoot(plinth.app(key), "developer-mode-settings");
        }
    }
}

#[test]
fn export_preset_navigation_stays_in_the_detail_page_and_returns_to_its_button() {
    let mut app = blank_app(false);
    app.open_settings_page(Some(SettingsPage::ImportExport));
    app.settings_scroll_by(-24.);
    let scroll = app.settings.scroll;
    for key in [NamedKey::Tab, NamedKey::ArrowDown] {
        click_part(
            &mut app,
            SettingsPart::Action(Setting::ExportPresetsManager),
        );
        assert_eq!(app.settings.selected, Setting::ExportSubpagePreset);
        assert!(app.settings_layout().header_is_beta());
        press(&mut app, key);
        assert_eq!(app.settings.selected, Setting::ExportSubpageName);
        for _ in 0..15 {
            press(&mut app, key);
            assert_ne!(app.settings.selected, Setting::ExportSubpageDelete);
            assert!(app.settings_layout().row(app.settings.selected).is_some());
        }
        assert_eq!(
            app.settings.selected,
            Setting::ExportSubpageMarkdownWikilinks
        );
        press(&mut app, NamedKey::Escape);
        assert_eq!(app.settings.selected, Setting::ExportPresetsManager);
        assert_eq!(app.settings.scroll, scroll);
    }
}

#[test]
fn automatic_updates_are_hidden_only_when_updates_are_unsupported() {
    use crate::plinth::UpdateState;
    let mut app = blank_app(false);
    app.open_settings();
    for (state, available) in [
        (UpdateState::Off, false),
        (UpdateState::Checking, true),
        (UpdateState::Idle, true),
    ] {
        *app.link.shared.update_state.borrow_mut() = state;
        let layout = app.settings_layout();
        assert!(layout.row(Setting::Updates).is_some());
        assert_eq!(layout.row(Setting::CheckUpdates).is_some(), available);
        assert_eq!(
            Setting::found(Setting::CheckUpdates.label(), app.settings_modules())
                .contains(&Setting::CheckUpdates),
            available
        );
    }
}

#[test]
fn compact_settings_reserve_medium_titles_and_stack_wide_segments_with_their_hits() {
    let mut app = blank_app(false);
    app.settings.standalone = true;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(620., 410., SCALE);
    app.relayout();
    app.open_settings_page(Some(SettingsPage::Markdown));
    let setting = Setting::MarkdownFrontMatterView;
    let layout = app.settings_layout();
    app.settings.scroll = (layout.row(setting).unwrap().row.y - layout.body.y - 80.).max(0.);
    // 模拟翻译后更宽的中等字重标题，不更改其他测试线程使用的全局语言。
    let layout = app.settings_layout_with(&mut |style, size, text| {
        if text == setting.label() && style.weight == Some(500) {
            250.
        } else {
            app.frame.renderer.as_ref().unwrap().measure_faux(
                plinth_render::FontKind::Ui,
                style,
                size,
                text,
            )
        }
    });
    let row = layout.row(setting).unwrap();
    assert!(row.preview.unwrap().x >= row.text.x + 250.);
    assert!(row.control.y >= row.text.bottom());
    assert!(row.control.bottom() <= row.row.bottom());
    let (_, segments) = layout.segments.iter().find(|(s, _)| *s == setting).unwrap();
    for (index, rect) in segments.iter().enumerate() {
        assert_eq!(
            layout.part_at(rect.x + rect.w / 2., rect.y + rect.h / 2.),
            Some(SettingsPart::Segment(setting, index))
        );
    }
}

#[test]
fn deleting_a_preset_leaves_the_next_tab_at_pdf_settings() {
    let mut app = blank_app(false);
    app.open_settings_page(Some(SettingsPage::ImportExport));
    app.open_export_subpage();
    for _ in 0..3 {
        press(&mut app, NamedKey::Tab);
    }
    assert_eq!(app.settings.selected, Setting::ExportSubpageDuplicate);
    press(&mut app, NamedKey::Enter);
    press(&mut app, NamedKey::Tab);
    assert_eq!(app.settings.selected, Setting::ExportSubpageDelete);
    press(&mut app, NamedKey::Enter);
    assert!(!app.export_subpage_can_delete());
    assert_eq!(app.settings.selected, Setting::ExportSubpageDuplicate);
    press(&mut app, NamedKey::Tab);
    assert_eq!(app.settings.selected, Setting::ExportSubpagePdfPageSize);
    app.pointer.modifiers = winit::keyboard::ModifiersState::SHIFT;
    press(&mut app, NamedKey::Tab);
    assert_eq!(app.settings.selected, Setting::ExportSubpageDuplicate);
}

#[test]
fn settings_nav_reaches_last_section_and_toggles_tree_independently() {
    let mut app = blank_app(false);
    app.settings.standalone = true;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(720.0, 618.0, SCALE);
    app.relayout();

    // 默认所有菜单全部折叠。
    app.open_settings_page(Some(SettingsPage::General));
    assert_eq!(app.settings.nav_expanded, 0);

    // 单击目录只打开页面，不自动展开子项。
    click_part(&mut app, SettingsPart::Page(SettingsPage::Appearance));
    assert_eq!(app.settings.selected.page(), Some(SettingsPage::Appearance));
    assert_eq!(app.settings.nav_expanded, 0);
    shoot(&mut app, "settings-tree-collapsed");

    // 点击折叠箭头才展开并切换到该页。
    click_part(&mut app, SettingsPart::NavToggle(SettingsPage::General));
    assert!(app.settings.is_nav_expanded(SettingsPage::General));
    assert_eq!(app.settings.selected.page(), Some(SettingsPage::General));
    let gen_layout = app.settings_layout();
    let gen_last_idx = gen_layout.heading_offsets.len().checked_sub(1).unwrap();
    assert!(gen_last_idx >= 1);
    assert!(gen_layout.max_scroll() >= gen_layout.heading_offsets[gen_last_idx]);
    click_part(
        &mut app,
        SettingsPart::NavSection(SettingsPage::General, gen_last_idx),
    );
    let after_gen = app.settings_layout();
    let gen_last_heading = after_gen.headings.last().unwrap();
    assert!((gen_last_heading.rect.y - after_gen.body.y).abs() <= 1.0);
    assert_eq!(
        after_gen.active_nav_section(app.settings.scroll),
        Some(gen_last_idx)
    );
    if let Some(row) = after_gen.row(Setting::AdvancedSettings) {
        assert!(row.text.w >= 120.0);
    }
    shoot(&mut app, "settings-tree-scrolled-no-divider");

    // 同时展开 General、Appearance、Interface 三个菜单。
    click_part(&mut app, SettingsPart::NavToggle(SettingsPage::Appearance));
    click_part(&mut app, SettingsPart::NavToggle(SettingsPage::Interface));
    assert!(app.settings.is_nav_expanded(SettingsPage::General));
    assert!(app.settings.is_nav_expanded(SettingsPage::Appearance));
    assert!(app.settings.is_nav_expanded(SettingsPage::Interface));
    assert_eq!(app.settings.selected.page(), Some(SettingsPage::Interface));

    // 单击 Editor 只切换内容页，不展开 Editor，也不收起已展开的三组。
    click_part(&mut app, SettingsPart::Page(SettingsPage::Editor));
    assert_eq!(app.settings.selected.page(), Some(SettingsPage::Editor));
    assert!(!app.settings.is_nav_expanded(SettingsPage::Editor));
    assert!(app.settings.is_nav_expanded(SettingsPage::General));
    assert!(app.settings.is_nav_expanded(SettingsPage::Appearance));
    assert!(app.settings.is_nav_expanded(SettingsPage::Interface));
    let multi_layout = app.settings_layout();
    assert!(multi_layout.nav_max_scroll() > 0.0);
    shoot(&mut app, "settings-tree-multi-expanded");

    // 点击已展开 Interface 的最后一个子节：切到 Interface、保留其余展开并顶格锚定。
    let iface_last_idx = multi_layout
        .nav_sections
        .iter()
        .filter(|(p, _, _, _)| *p == SettingsPage::Interface)
        .count()
        .checked_sub(1)
        .unwrap();
    click_part(
        &mut app,
        SettingsPart::NavSection(SettingsPage::Interface, iface_last_idx),
    );
    assert_eq!(app.settings.selected.page(), Some(SettingsPage::Interface));
    assert!(app.settings.is_nav_expanded(SettingsPage::General));
    assert!(app.settings.is_nav_expanded(SettingsPage::Appearance));
    let after_iface = app.settings_layout();
    let iface_last_heading = after_iface.headings.last().unwrap();
    assert!((iface_last_heading.rect.y - after_iface.body.y).abs() <= 1.0);
    assert_eq!(
        after_iface.active_nav_section(app.settings.scroll),
        Some(iface_last_idx)
    );
    for entry in [Setting::StatusBarSettings, Setting::MotionSettings] {
        if let Some(row) = after_iface.row(entry) {
            assert!(row.text.w >= 120.0);
        }
    }

    // 再次点击 Interface 的折叠箭头只折叠 Interface，其余两组保持展开。
    click_part(&mut app, SettingsPart::NavToggle(SettingsPage::Interface));
    assert!(!app.settings.is_nav_expanded(SettingsPage::Interface));
    assert!(app.settings.is_nav_expanded(SettingsPage::General));
    assert!(app.settings.is_nav_expanded(SettingsPage::Appearance));

    // 二级详情页（动效与动画）右上角不显示「编辑 theme.toml」。
    #[cfg(not(target_arch = "wasm32"))]
    {
        app.open_settings_page(Some(SettingsPage::Interface));
        app.open_detail_subpage(Setting::MotionSettings);
        assert!(app.settings_layout().edit_theme.is_none());
    }

    // 通用页「高级与诊断」为纯图标方形按钮，通用/外观下拉菜单均走非原生弹出菜单。
    app.open_settings_page(Some(SettingsPage::General));
    let adv_row = app
        .settings_layout()
        .row(Setting::AdvancedSettings)
        .copied()
        .expect("advanced row");
    assert_eq!(adv_row.control.w, crate::theme::SETTINGS_CONTROL_H);
    assert_eq!(adv_row.control.h, crate::theme::SETTINGS_CONTROL_H);

    for (target, expected_setting) in [
        (
            crate::app::MenuTarget::ExternalFileOpen,
            Setting::ExternalFileOpen,
        ),
        (crate::app::MenuTarget::NetworkProxy, Setting::NetworkProxy),
        (crate::app::MenuTarget::FileIconThemes, Setting::FileIcons),
    ] {
        app.open_context_menu(target, (120.0, 120.0));
        assert!(
            app.overlays
                .context_menu
                .as_ref()
                .and_then(|m| m.popup.as_ref())
                .is_some(),
            "{expected_setting:?} should open non-native popup menu"
        );
        app.overlays.context_menu = None;
    }

    // 字体选择器：搜索栏显示文本光标、可选项与菜单外显示默认箭头且不漏出底层设置控件。
    app.open_settings_page(Some(SettingsPage::Appearance));
    let font_setting = Setting::QuickFont(crate::layout::QuickFont::BodyLatin);
    app.settings_scroll_setting_into_view(font_setting);
    let font_row = app
        .settings_layout()
        .row(font_setting)
        .copied()
        .expect("body latin font row");
    app.open_context_menu(
        crate::app::MenuTarget::Font(font_setting),
        (font_row.control.x, font_row.control.bottom() + 4.0),
    );
    paint(&mut app);
    let (search_pt, item_pt, outside_pt) = {
        let popup = app.popup().expect("font picker popup");
        let level = &popup.levels[0];
        let search = level.row_rects[0];
        let item = level.row_rects[1];
        let outside = (
            (level.rect.x - 40.0).max(4.0),
            font_row.control.y + font_row.control.h * 0.5,
        );
        (
            (search.x + search.w * 0.5, search.y + search.h * 0.5),
            (item.x + item.w * 0.5, item.y + item.h * 0.5),
            outside,
        )
    };
    app.on_mouse_move(search_pt.0, search_pt.1);
    assert_eq!(app.pointer.cursor_icon, winit::window::CursorIcon::Text);
    app.on_mouse_move(item_pt.0, item_pt.1);
    assert_eq!(app.pointer.cursor_icon, winit::window::CursorIcon::Default);
    app.on_mouse_move(outside_pt.0, outside_pt.1);
    assert_eq!(app.pointer.cursor_icon, winit::window::CursorIcon::Default);
    app.on_mouse_move(search_pt.0, search_pt.1);
    app.popup_mouse_down(winit::event::MouseButton::Left);
    assert!(app.popup().is_some());
    assert_eq!(app.pointer.cursor_icon, winit::window::CursorIcon::Text);
    app.overlays.context_menu = None;
}

#[test]
fn settings_cpui_hitmap_matches_layout_part_at_on_standard_page() {
    let mut app = blank_app(false);
    app.open_settings_page(Some(SettingsPage::Editor));
    paint(&mut app);
    let layout = app.settings_layout();
    assert!(
        !app.hits.settings_parts.is_empty(),
        "expected standard settings page widgets to record cpui HitMap entries"
    );
    assert_eq!(
        app.hits
            .settings_parts
            .at(
                layout.close.x + layout.close.w * 0.5,
                layout.close.y + layout.close.h * 0.5
            )
            .copied(),
        Some(SettingsPart::Close)
    );
    let mut y = layout.card.y;
    while y <= layout.card.bottom() {
        let mut x = layout.card.x;
        while x <= layout.card.right() {
            let from_hitmap = app.hits.settings_parts.at(x, y).copied();
            if let Some(part) = from_hitmap {
                let from_layout = layout.part_at(x, y);
                let expected = match part {
                    SettingsPart::Decrease(s) if app.setting_value(s).1 => None,
                    SettingsPart::Increase(s) if app.setting_value(s).2 => None,
                    other => Some(other),
                };
                assert_eq!(from_layout, expected, "mismatch at ({x}, {y})");
            }
            x += 4.0;
        }
        y += 4.0;
    }
}

#[test]
fn command_setting_hits_as_field_on_default_pages() {
    let mut app = blank_app(false);
    app.open_settings_page(Some(SettingsPage::General));
    app.settings_scroll_setting_into_view(Setting::NetworkProxy);
    paint(&mut app);
    let row = app
        .settings_layout()
        .row(Setting::NetworkProxy)
        .copied()
        .expect("NetworkProxy row on General settings page");
    let cx = row.control.x + row.control.w * 0.5;
    let cy = row.control.y + row.control.h * 0.5;
    assert_eq!(
        app.hits.settings_parts.at(cx, cy).copied(),
        Some(SettingsPart::Field(Setting::NetworkProxy)),
        "NetworkProxy HitMap entry"
    );
    assert_eq!(
        app.settings_part_at(cx, cy),
        Some(SettingsPart::Field(Setting::NetworkProxy)),
        "NetworkProxy settings_part_at"
    );
}

#[test]
fn font_filter_popover_hit_parity_dismisses_outside_panel() {
    let mut app = blank_app(false);
    app.config.ui_animations = Some(false);
    app.settings.standalone = true;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(720.0, 618.0, SCALE);
    app.relayout();
    app.open_settings_page(Some(SettingsPage::Appearance));
    app.open_font_subpage(Setting::BodyFont);
    if app.active_font_chain().is_empty() {
        let first = plinth_render::installed_fonts()
            .iter()
            .position(|f| f.latin && plinth_theme::is_safe_font_family(&f.name))
            .expect("at least one safe font in catalog");
        app.font_subpage_toggle_family(first);
    }
    paint(&mut app);
    click_part(&mut app, SettingsPart::FontFilters);
    paint(&mut app);

    let full_layout = app.settings_layout();
    let sub = full_layout
        .font_subpage_layout
        .as_ref()
        .expect("font subpage layout");
    let panel = sub.panel.as_ref().expect("filter popover open");
    assert!(
        !sub.chain_rows.is_empty(),
        "expected non-empty font chain so reset button is laid out"
    );

    let rx = sub.reset_button.x + sub.reset_button.w * 0.5;
    let ry = sub.reset_button.y + sub.reset_button.h * 0.5;
    assert!(
        !panel.rect.contains(rx, ry),
        "reset button should lie outside filter popover"
    );
    assert_eq!(
        app.hits.settings_parts.at(rx, ry).copied(),
        None,
        "reset button hit should be suppressed while filter popover is open"
    );
    assert_eq!(
        app.settings_part_at(rx, ry),
        Some(SettingsPart::FontFilters),
        "clicking over reset button outside panel should dismiss filter popover"
    );

    let mut y = sub.body.y;
    while y <= sub.body.bottom() {
        let mut x = sub.body.x;
        while x <= sub.body.right() {
            assert_eq!(
                app.settings_part_in(&full_layout, x, y),
                full_layout.part_at(x, y),
                "font popover mismatch at ({x}, {y})"
            );
            x += 4.0;
        }
        y += 4.0;
    }
}

#[test]
fn native_cursor_conventions_reserve_pointer_for_links() {
    use crate::layout::AboutAction;
    use winit::window::CursorIcon;

    // 1. Settings chrome, switches, and About pill buttons stay Default; links use Pointer.
    let mut settings_app = blank_app(false);
    settings_app.open_settings_page(Some(SettingsPage::About));
    paint(&mut settings_app);
    assert_eq!(
        settings_app.settings_cursor_icon(Some(SettingsPart::Close)),
        CursorIcon::Default
    );
    assert_eq!(
        settings_app.settings_cursor_icon(Some(SettingsPart::Page(SettingsPage::General))),
        CursorIcon::Default
    );
    assert_eq!(
        settings_app.settings_cursor_icon(Some(SettingsPart::Switch(Setting::AutoSave))),
        CursorIcon::Default
    );
    for link in [
        SettingsPart::Link(Setting::Website),
        SettingsPart::About(AboutAction::Winc),
        SettingsPart::About(AboutAction::Feedback),
        SettingsPart::About(AboutAction::Privacy),
        SettingsPart::About(AboutAction::License),
    ] {
        assert_eq!(
            settings_app.settings_cursor_icon(Some(link)),
            CursorIcon::Pointer,
            "{link:?} should use Pointer"
        );
    }
    for action in [
        AboutAction::Contact,
        AboutAction::Diagnostics,
        AboutAction::Website,
    ] {
        assert_eq!(
            settings_app.settings_cursor_icon(Some(SettingsPart::About(action))),
            CursorIcon::Default,
            "{action:?} should use Default"
        );
    }
    // Check live mouse move over the rendered Winc row and Diagnostics button.
    let about = settings_app.settings_layout().about_layout.unwrap();
    let winc = about.winc_row;
    settings_app.on_mouse_move(winc.x + winc.w * 0.5, winc.y + winc.h * 0.5);
    assert_eq!(settings_app.pointer.cursor_icon, CursorIcon::Pointer);

    // 2. Live preview: plain link is Text, cmd/ctrl+hover link is Pointer,
    //    task checkbox is Default, block handle is Grab, and splitter is ColResize.
    let dir = sample_folder("cursor-conventions");
    std::fs::create_dir_all(dir.join("lib")).unwrap();
    let note = dir.join("note.md");
    std::fs::write(
        &note,
        "Visit [Plinth](https://plinthwrite.com)\n\n- [ ] Task item\n",
    )
    .unwrap();
    let mut app = app_with(&dir, false);
    app.open_path(&note);
    app.set_preview_mode(plinth_editor::PreviewMode::Preview);
    settle_markdown(&mut app, 4);

    // Splitter uses ColResize.
    let splitter = app.layout.splitter;
    app.on_mouse_move(splitter.x + splitter.w * 0.5, splitter.y + splitter.h * 0.5);
    assert_eq!(app.pointer.cursor_icon, CursorIcon::ColResize);

    // Block handle uses Grab.
    let handle = app
        .preview
        .markdown
        .blocks
        .hits
        .first()
        .expect("block handle hit")
        .handle;
    app.on_mouse_move(handle.x + handle.w * 0.5, handle.y + handle.h * 0.5);
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Grab);

    // Plain link vs command-hover link.
    let link_rect = app
        .hits
        .markdown_links
        .iter()
        .find(|(_, hit)| matches!(hit, crate::app::hits::MarkdownHit::Link(_)))
        .map(|(r, _)| *r)
        .expect("markdown link hit");
    let link_pt = (
        link_rect.x + link_rect.w * 0.5,
        link_rect.y + link_rect.h * 0.5,
    );
    app.pointer.modifiers = winit::keyboard::ModifiersState::empty();
    app.on_mouse_move(link_pt.0, link_pt.1);
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Text);

    app.pointer.modifiers = if cfg!(target_os = "macos") {
        command_modifiers()
    } else {
        winit::keyboard::ModifiersState::CONTROL
    };
    app.on_mouse_move(link_pt.0, link_pt.1);
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Pointer);
    app.pointer.modifiers = winit::keyboard::ModifiersState::empty();

    // Task checkbox (preview control) uses Default, not Pointer or Text.
    let checkbox_rect = app
        .hits
        .markdown_links
        .iter()
        .find(|(_, hit)| {
            matches!(
                hit,
                crate::app::hits::MarkdownHit::Task(_) | crate::app::hits::MarkdownHit::Control(_)
            )
        })
        .map(|(r, _)| *r)
        .expect("markdown task checkbox hit");
    app.on_mouse_move(
        checkbox_rect.x + checkbox_rect.w * 0.5,
        checkbox_rect.y + checkbox_rect.h * 0.5,
    );
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Default);

    // 3. Invalid file-tree drop inside the tree pane uses NotAllowed.
    app.set_sidebar(true);
    paint(&mut app);
    let tree = app.editor.workspace.as_ref().unwrap();
    let note_row = tree
        .rows()
        .iter()
        .position(|r| r.name == "note.md")
        .expect("note.md row");
    let note_y = app.layout.tree.y + (note_row as f32 + 0.5) * app.tree_row_height();
    let note_x = app.layout.tree.x + 40.0;
    app.on_mouse_move(note_x, note_y);
    app.on_mouse_down(MouseButton::Left);
    // Move past drag threshold while staying on the same file (parent is unchanged -> invalid target).
    app.on_mouse_move(note_x + 12.0, note_y);
    assert!(app.tree_dragging().is_some());
    assert!(app.tree_dragging().unwrap().target.is_none());
    assert!(app.layout.tree.contains(note_x + 12.0, note_y));
    assert_eq!(app.pointer.cursor_icon, CursorIcon::NotAllowed);
    app.cancel_tree_drag();

    // 4. Alert resets underlying Text cursor to Default; picker over live preview does not leak Text.
    app.on_mouse_move(link_pt.0, link_pt.1);
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Text);
    assert!(app.show_confirm("Confirm", "Detail", "OK", |_| None));
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Default);
    app.overlays.alert = None;
    app.update_cursor_icon();
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Text);

    app.open_picker();
    paint(&mut app);
    let picker = app.layout.picker;
    app.on_mouse_move(picker.x + picker.w * 0.5, picker.bottom() - 24.0);
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Default);
    app.close_picker();
}

#[test]
fn about_can_disable_daily_reporting_without_changing_updates() {
    let root = sample_folder("usage-settings");
    let mut app = app_with(&root, false);
    let path = root.join("config.json");
    app.store.config_path = Some(path.clone());
    assert!(app.switch_on(Setting::Telemetry));
    app.settings_toggle(Setting::Telemetry);
    assert!(!app.switch_on(Setting::Telemetry));
    assert!(app.switch_on(Setting::CheckUpdates));
    assert_eq!(
        plinth_config::Config::load_from(&path).0.telemetry_enabled,
        Some(false)
    );
    app.settings.standalone = true;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(520.0, 825.0, SCALE);
    app.open_settings_page(Some(SettingsPage::About));
    paint(&mut app);
    let about = app.settings_layout().about_layout.unwrap();
    let (_, row) = about.privacy.unwrap();
    assert_eq!(Setting::Telemetry.page(), Some(SettingsPage::About));
    assert!(row.text.right() <= row.control.x || row.text.bottom() <= row.control.y);
    assert!(row.control.right() <= row.row.right());
    assert!(row.row.bottom() <= about.friend_heading.y);
    click(
        &mut app,
        (
            row.control.x + row.control.w / 2.,
            row.control.y + row.control.h / 2.,
        ),
    );
    assert!(app.switch_on(Setting::Telemetry));
    std::fs::remove_dir_all(&root).unwrap();
}
