//! 外观设置的测试：窗口毛玻璃、动效、文件图标与工作区表面。

mod fonts;
mod theme_studio;
mod themes;
mod typography;

use super::*;
#[cfg(target_os = "macos")]
use crate::plinth::{Plinth, WindowKey};

#[cfg(target_os = "macos")]
fn interface_windows(name: &str) -> (Plinth, WindowKey, WindowKey, PathBuf) {
    let path = sample_folder(name).join("config.json");
    let mut plinth = Plinth::new(None, None);
    let main = plinth.add_detached(blank_app(false));
    plinth.app(main).store.config_path = Some(path.clone());
    let settings = plinth.settings_for_test(main, SettingsPage::Interface);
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
    paint_once(settings);
    (plinth, main, key, path)
}

#[cfg(target_os = "macos")]
#[test]
fn motion_preferences_survive_the_master_switch_and_sync_to_the_editor() {
    use plinth_config::Motion;
    let (mut plinth, main, key, path) = interface_windows("motion-settings");
    let settings = plinth.app(key);
    settings.open_detail_subpage(Setting::MotionSettings);
    let layout = settings.settings_layout();
    let top = layout.row(Setting::UiAnimations).unwrap().row.y;
    settings.settings.scroll = (top - layout.body.y - 44.0).clamp(0.0, layout.max_scroll());
    paint_once(settings);
    let bounce = Setting::Motion(Motion::ScrollBounce);
    assert!(Setting::found("回弹", settings.settings_modules()).contains(&bounce));
    assert!(!settings.switch_on(bounce));
    assert!(!settings.switch_on(Setting::Motion(Motion::CaretGlide)));
    assert!(settings.switch_on(Setting::Motion(Motion::Reorder)));
    assert!(settings.switch_on(Setting::Motion(Motion::TableDrag)));

    let table = Setting::Motion(Motion::TableDrag);
    let (x, y) = settings_point(settings, SettingsPart::Preview(table));
    settings.on_mouse_move(x, y);
    settings.dismiss_hover_preview();
    shoot(settings, "motion-settings");
    click_part(settings, SettingsPart::Preview(table));
    settings.settings.preview.as_mut().unwrap().fixed_ms = Some(905);
    shoot(settings, "motion-preview");
    settings.close_writing_preview();
    assert!(settings.switch_on(table));

    click_part(settings, SettingsPart::Switch(bounce));
    click_part(settings, SettingsPart::Switch(table));
    for enabled in [true, false, true] {
        if plinth.app(key).animations_on() != enabled {
            click_part(plinth.app(key), SettingsPart::Switch(Setting::UiAnimations));
        }
        plinth.settle_for_test();
        assert_eq!(plinth.app(key).setting_dimmed(bounce), !enabled);
        assert_eq!(plinth.app(main).motion_on(Motion::ScrollBounce), enabled);
        assert_eq!(plinth.app(main).motion_on(Motion::Reorder), enabled);
        assert!(!plinth.app(main).motion_on(Motion::TableDrag));
        let saved = Config::load_from(&path).0.ui_motion;
        assert!(saved.enabled(Motion::ScrollBounce));
        assert!(!saved.enabled(Motion::TableDrag));
    }
    click_part(plinth.app(key), SettingsPart::MotionReset);
    plinth.settle_for_test();
    assert!(plinth.app(main).motion_is_default());
    assert_eq!(Config::load_from(&path).0.ui_animations, None);
}

#[cfg(target_os = "macos")]
#[test]
fn settings_file_icons_are_searchable_persistent_and_synced() {
    use plinth_config::FileIcons;
    let (mut plinth, main, key, path) = interface_windows("settings-file-icons");
    let settings = plinth.app(key);
    settings.config.experimental_extensions = Some(false);
    settings.settings_show_page(SettingsPage::Appearance);
    let item = Setting::FileIcons;
    let layout = settings.settings_layout();
    assert!(Setting::found("文件图标", settings.settings_modules()).contains(&item));
    assert_eq!(settings.config.ui_file_icons, None);
    assert_eq!(settings.effective_file_icons(), FileIcons::System);
    assert_eq!(settings.segmented_index(item), 1);
    let style = settings.config.ui_icon_style;
    settings.settings.scroll =
        (layout.row(item).unwrap().row.y - layout.body.y - 80.0).clamp(0.0, layout.max_scroll());
    paint_once(settings);
    for (index, choice) in [(0, FileIcons::Plinth), (1, FileIcons::System)] {
        let settings = plinth.app(key);
        click_part(settings, SettingsPart::Segment(item, index));
        assert_eq!(settings.effective_file_icons(), choice);
        assert_eq!(settings.config.ui_icon_style, style);
        if choice == FileIcons::System {
            shoot(settings, "settings-file-icons");
        }
        plinth.settle_for_test();
        assert_eq!(plinth.app(main).effective_file_icons(), choice);
        assert_eq!(Config::load_from(&path).0.ui_file_icons, Some(choice));
    }
}

#[cfg(not(target_os = "macos"))]
#[test]
fn settings_file_icons_are_hidden_and_ignored_outside_macos() {
    use plinth_config::FileIcons;
    let mut settings = blank_app(false);
    settings.settings_show_page(SettingsPage::Interface);
    settings.measure_fonts();
    assert_eq!(settings.effective_file_icons(), FileIcons::Plinth);
    assert!(settings.settings_layout().row(Setting::FileIcons).is_none());
    settings.config.ui_file_icons = Some(FileIcons::System);
    assert_eq!(settings.effective_file_icons(), FileIcons::Plinth);
}

#[cfg(target_os = "macos")]
#[test]
fn settings_vibrancy_switch_is_searchable_persistent_and_synced() {
    let (mut plinth, main, key, path) = interface_windows("settings-vibrancy");
    let settings = plinth.app(key);
    settings.settings_show_page(SettingsPage::Appearance);
    let item = Setting::SidebarVibrancy;
    let layout = settings.settings_layout();
    assert!(layout.row(item).unwrap().row.bottom() <= layout.body.bottom());
    assert!(layout.row(Setting::SidebarTransparency).is_none());
    assert!(Setting::found("毛玻璃", settings.settings_modules()).contains(&item));
    assert!(
        !Setting::found("透明度", settings.settings_modules())
            .contains(&Setting::SidebarTransparency)
    );
    assert!(!settings.sidebar_vibrancy_on());
    assert!(!settings.wants_sidebar_vibrancy());

    for on in [true, false] {
        let settings = plinth.app(key);
        click_part(settings, SettingsPart::Switch(item));
        assert_eq!(settings.wants_sidebar_vibrancy(), on);
        assert_eq!(
            settings
                .settings_layout()
                .row(Setting::SidebarTransparency)
                .is_some(),
            on
        );
        assert_eq!(
            Setting::found("透明度", settings.settings_modules())
                .contains(&Setting::SidebarTransparency),
            on
        );
        plinth.settle_for_test();
        assert_eq!(plinth.app(main).sidebar_vibrancy_on(), on);
        assert_eq!(Config::load_from(&path).0.ui_sidebar_vibrancy, Some(on));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn settings_vibrancy_slider_previews_across_windows_then_saves_once() {
    let (mut plinth, main, key, path) = interface_windows("glass-slider");
    let settings = plinth.app(key);
    settings.settings_show_page(SettingsPage::Appearance);
    let item = Setting::SidebarTransparency;
    assert!(settings.settings_layout().row(item).is_none());
    click_part(settings, SettingsPart::Switch(Setting::SidebarVibrancy));
    assert!(Setting::found("透明度", settings.settings_modules()).contains(&item));
    let layout = settings.settings_layout();
    let row = layout.row(item).unwrap();
    assert!(row.row.bottom() <= layout.body.bottom());
    let slider = crate::layout::SliderParts::new(row.control);
    let track = slider.track;
    let (x, y) = settings_point(settings, SettingsPart::SidebarTransparency);
    let rev = settings.store.config_rev;
    let knob = slider.knob_x(settings.sidebar_transparency_fraction());
    click(settings, (knob + 5.0, y));
    assert_eq!(settings.config.ui_sidebar_transparency, None);
    settings.on_mouse_move(x, y);
    settings.on_mouse_down(MouseButton::Left);
    assert_eq!(settings.sidebar_transparency(), 60);

    for (x, expected) in [
        (track.x - 30.0, 20),
        (track.right() + 45.0, 100),
        (track.x + track.w * 0.75, 80),
        (track.x + track.w * 0.5, 60),
        (track.x + track.w * 0.25, 40),
    ] {
        let settings = plinth.app(key);
        settings.on_mouse_move(x, y);
        assert_eq!(settings.sidebar_transparency(), expected);
        assert!(settings.wants_sidebar_vibrancy());
        assert_eq!(settings.store.config_rev, rev);
        plinth.settle_for_test();
        assert_eq!(plinth.app(main).sidebar_transparency(), expected);
        assert_eq!(plinth.app(main).config.ui_sidebar_transparency, None);
    }

    let settings = plinth.app(key);
    settings.on_mouse_up(MouseButton::Left);
    assert_eq!(settings.store.config_rev, rev + 1);
    plinth.settle_for_test();
    assert_eq!(plinth.app(main).config.ui_sidebar_transparency, Some(40));
    assert_eq!(Config::load_from(&path).0.ui_sidebar_transparency, Some(40));

    let settings = plinth.app(key);
    settings.settings_step(true);
    assert_eq!(settings.sidebar_transparency(), 60);
    settings.settings_step(false);
    assert_eq!(settings.sidebar_transparency(), 40);
    settings.settings_activate();
    assert_eq!(Config::load_from(&path).0.ui_sidebar_transparency, None);
    plinth.settle_for_test();
    assert_eq!(plinth.app(main).sidebar_transparency(), 80);

    let settings = plinth.app(key);
    settings.window.reduce_transparency = true;
    assert!(settings.settings_layout().row(item).is_none());
    settings.window.reduce_transparency = false;
    assert!(settings.settings_layout().row(item).is_some());
    click_part(settings, SettingsPart::Switch(Setting::SidebarVibrancy));
    assert!(settings.settings_layout().row(item).is_none());
    assert_eq!(settings.settings.selected, Setting::SidebarVibrancy);
}

#[cfg(target_os = "macos")]
#[test]
fn settings_vibrancy_uses_event_position_when_global_cursor_has_moved_away() {
    let (mut plinth, _, key, _) = interface_windows("glass-pointer");
    let settings = plinth.app(key);
    settings.settings_show_page(SettingsPage::Appearance);
    click_part(settings, SettingsPart::Switch(Setting::SidebarVibrancy));
    let (sx, sy) = settings_point(settings, SettingsPart::Switch(Setting::SidebarVibrancy));
    settings.window_cursor_moved(sx, sy, true);
    let (x, y) = settings_point(settings, SettingsPart::SidebarTransparency);
    settings.window_cursor_moved(x, y, false);
    assert!(!settings.cursor_inside());
    settings.on_mouse_down(MouseButton::Left);
    assert_eq!(settings.dragged_sidebar_transparency(), Some(60));
    settings.window_cursor_moved(x + 160.0, y, false);
    settings.on_mouse_up(MouseButton::Left);
    assert!(settings.sidebar_vibrancy_on());
    assert_eq!(settings.config.ui_sidebar_transparency, Some(100));
}

#[cfg(target_os = "macos")]
#[test]
fn settings_vibrancy_cancelled_drag_discards_preview() {
    let (mut plinth, main, key, path) = interface_windows("glass-cancel");
    let settings = plinth.app(key);
    settings.settings_show_page(SettingsPage::Appearance);
    click_part(settings, SettingsPart::Switch(Setting::SidebarVibrancy));
    plinth.settle_for_test();
    let settings = plinth.app(key);
    let (x, y) = settings_point(settings, SettingsPart::SidebarTransparency);
    settings.on_mouse_move(x, y);
    settings.on_mouse_down(MouseButton::Left);
    plinth.settle_for_test();
    assert_eq!(plinth.app(main).sidebar_transparency(), 60);
    plinth.app(key).close_settings();
    plinth.settle_for_test();
    assert_eq!(plinth.app(main).sidebar_transparency(), 80);
    assert_eq!(Config::load_from(&path).0.ui_sidebar_transparency, None);
}

#[cfg(target_os = "macos")]
#[test]
fn settings_vibrancy_only_affects_the_navigation_column() {
    use crate::macos::SidebarVibrancy;

    for dark in [false, true] {
        let mut app = blank_app(dark);
        app.settings.standalone = true;
        app.config.ui_sidebar_vibrancy = Some(true);
        app.open_settings_page(Some(SettingsPage::Appearance));
        let side = crate::theme::SETTINGS_W;
        app.frame
            .renderer
            .as_mut()
            .unwrap()
            .resize_offscreen(side, side, SCALE);
        let mut base = app.palette.base;
        base.editor_bg.a = 0.5;
        app.palette =
            crate::theme::Palette::resolve(base, app.theme_variant(), &app.theme.active.layout);
        assert_eq!(app.sidebar_transparency(), if dark { 60 } else { 80 });
        for (active, value) in [
            (true, None),
            (true, Some(20)),
            (true, Some(100)),
            (false, Some(0)),
        ] {
            app.config.ui_sidebar_transparency = value;
            // 离屏渲染器没有原生窗口，模拟材质挂载后的状态。
            app.window.vibrancy = if active {
                SidebarVibrancy::Simulated
            } else {
                SidebarVibrancy::Off
            };
            if value.is_none() {
                let theme = if dark { "dark" } else { "light" };
                shoot(&mut app, &format!("settings-vibrancy-{theme}"));
            } else {
                paint_once(&mut app);
            }
            let nav = app.settings_layout().nav;
            let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
            let split = (nav.right() * SCALE).round() as usize;
            let alpha = f32::from(100 - app.sidebar_transparency()) / 100.0;
            for row in image.pixels.chunks_exact(image.width as usize) {
                assert_eq!(row[0] >> 24, (alpha * 255.0).round() as u32);
                assert!(row[split..].iter().all(|px| px >> 24 == 255));
            }
        }
    }
}

#[test]
fn workspace_style_menu_preserves_visibility_and_recognizes_manual_edits() {
    use crate::app::input::context_menu::{MenuCommand, MenuTarget};
    use plinth_config::{
        LayoutPreset,
        SurfaceStyle::{Card, Flat},
        TabBarMode,
        TabStyle::Joined,
    };
    let mut app = blank_app(false);
    app.settings.standalone = true;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(625., 618., SCALE);
    app.config.ui_layout_preset = Some(LayoutPreset::Minimal);
    app.config.ui_tab_bar_mode = Some(TabBarMode::MultiOnly);
    app.relayout();
    app.open_settings_page(Some(SettingsPage::Interface));
    let before = app.config.clone();
    let visible = |app: &App| (app.panels.sidebar.visible, app.panels.right_sidebar.visible);
    let initial = visible(&app);
    let layout = app.settings_layout();
    app.settings.scroll =
        (layout.row(Setting::WorkspaceStyle).unwrap().row.y - layout.body.y - 42.)
            .clamp(0., layout.max_scroll());
    let open = |app: &mut App| {
        paint(app);
        click_part(app, SettingsPart::Action(Setting::WorkspaceStyle));
        assert_eq!(
            app.overlays.context_menu.as_ref().map(|m| &m.target),
            Some(&MenuTarget::WorkspaceStyle)
        );
    };
    open(&mut app);
    assert!(app.menu_checked(MenuCommand::WorkspaceStyle(0)));
    shoot(&mut app, "workspace-styles-menu");
    app.run_menu_command(MenuCommand::WorkspaceStyle(5));
    assert_eq!(app.config.ui_tab_style, Some(Joined));
    assert_eq!(app.config.ui_editor_surface, Some(Card));
    assert_eq!(app.config.ui_sidebar_surface, Some(Flat));
    assert_eq!(app.config.ui_right_sidebar_surface, Some(Flat));
    assert_eq!(app.workspace_style_index(), Some(5));
    assert_eq!(visible(&app), initial);
    assert_eq!(app.config.ui_layout_preset, before.ui_layout_preset);
    assert_eq!(app.config.ui_tab_bar_mode, before.ui_tab_bar_mode);
    paint(&mut app);
    click_part(
        &mut app,
        SettingsPart::Segment(Setting::RightSidebarSurface, 2),
    );
    assert_eq!(app.workspace_style_index(), None);
    assert_eq!(app.config.ui_sidebar_surface, Some(Flat));
    assert_eq!(app.config.ui_right_sidebar_surface, Some(Card));
    shoot(&mut app, "workspace-styles-custom");
    open(&mut app);
    app.run_menu_command(MenuCommand::WorkspaceStyle(0));
    assert_eq!(app.workspace_style_index(), Some(0));
    assert_eq!(app.config, before);
}

#[cfg(target_os = "macos")]
#[test]
fn workspace_surface_choices_sync_between_settings_and_the_writing_window() {
    use plinth_config::SurfaceStyle::{Card, Flat};
    let (mut plinth, main, key, path) = interface_windows("settings-surfaces");
    let settings = plinth.app(key);
    let layout = settings.settings_layout();
    settings.settings.scroll =
        (layout.row(Setting::EditorSurface).unwrap().row.y - layout.body.y - 72.0)
            .clamp(0.0, layout.max_scroll());
    paint_once(settings);
    click_part(
        settings,
        SettingsPart::Segment(Setting::RightSidebarSurface, 1),
    );
    click_part(settings, SettingsPart::Segment(Setting::EditorSurface, 1));
    click_part(settings, SettingsPart::Segment(Setting::SidebarSurface, 2));
    shoot(settings, "settings-surfaces");
    plinth.settle_for_test();
    for config in [&plinth.app(main).config, &Config::load_from(&path).0] {
        assert_eq!(config.ui_editor_surface, Some(Flat));
        assert_eq!(config.ui_sidebar_surface, Some(Card));
        assert_eq!(config.ui_right_sidebar_surface, Some(Flat));
    }
}

#[cfg(all(target_os = "macos", feature = "experimental-modules"))]
#[test]
fn plugin_file_icons_are_selected_persisted_and_fall_back_when_disabled() {
    use crate::app::file_icons::{FileIcon, IconTarget};
    let (mut plinth, _, key, path) = interface_windows("plugin-file-icons");
    let settings = plinth.app(key);
    let root = path.parent().unwrap().join("test-packages");
    let pack = root.join("acme.example");
    std::fs::create_dir_all(&pack).unwrap();
    std::fs::write(pack.join("plugin.json"),r#"{"id":"acme.example","name":"Example","version":"1.0.0","winc":">=0.3.0","contributes":{"iconThemes":[{"id":"ink","label":"Ink","path":"theme.json"}]}}"#).unwrap();
    std::fs::write(
        pack.join("theme.json"),
        r#"{"defaults":{"fileExtensions":{"md":"note.svg"}}}"#,
    )
    .unwrap();
    std::fs::write(
        pack.join("note.svg"),
        r#"<svg width="16" height="16"><rect width="16" height="16" fill="red"/></svg>"#,
    )
    .unwrap();
    let bad = root.join("bad");
    std::fs::create_dir_all(&bad).unwrap();
    std::fs::write(bad.join("plugin.json"), "{").unwrap();
    settings.config.experimental_extensions = Some(true);
    settings.extensions.state.set_enabled("acme.example", true);
    settings.extensions.scan_dir(&root);
    settings.settings_show_page(SettingsPage::Appearance);
    assert_eq!(settings.extensions.entries.len(), 2);
    assert!(
        settings
            .extensions
            .entries
            .iter()
            .any(|e| e.id == "bad" && !e.is_valid())
    );
    let item = Setting::FileIconThemes;
    settings.settings.snapshots.invalidate_motion();
    assert!(settings.settings_layout().row(item).is_some());
    settings.settings_scroll_setting_into_view(item);
    paint_once(settings);
    settings.settings_open_menu(item);
    let index = crate::app::file_icons::BUILTIN_FILE_ICONS.len();
    assert!(menu_commands(settings).contains(&(MenuCommand::FileIconTheme(index), true)));
    settings.run_menu_command(MenuCommand::FileIconTheme(index));
    assert_eq!(settings.settings_popup_label(item), "Ink");
    assert_eq!(
        Config::load_from(&path).0.ui_file_icon_theme.as_deref(),
        Some("acme.example:ink")
    );
    let note = IconTarget::File("dir/README.md");
    assert!(matches!(
        settings.file_icons().resolve(note),
        FileIcon::Bitmap(_)
    ));
    assert!(matches!(
        settings.file_icons().resolve(IconTarget::File("note.rs")),
        FileIcon::Glyph(..)
    ));
    settings.extensions.state.set_enabled("acme.example", false);
    settings.extensions.scan_dir(&root);
    assert_eq!(settings.icon_pack_count(), 0);
    assert!(matches!(
        settings.file_icons().resolve(note),
        FileIcon::Glyph(..)
    ));
    settings.choose_file_icons(1);
    assert_eq!(Config::load_from(&path).0.ui_file_icon_theme, None);
}
