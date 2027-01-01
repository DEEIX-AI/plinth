//! 外观设置的测试：窗口毛玻璃、动效、文件图标与工作区表面。

mod fonts;
mod theme_studio;
mod themes;
mod typography;

use super::*;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
use crate::plinth::{Plinth, WindowKey};

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn title_menu_uses_the_app_commands_and_switches_on_hover() {
    use crate::app::MenuButton;

    let mut app = blank_app(false);
    let path = sample_folder("title-menu-bar").join("config.json");
    app.store.config_path = Some(path.clone());
    assert!(!app.switch_on(Setting::TitleMenuBar));
    app.settings_toggle(Setting::NativeTitleBar);
    app.settings_toggle(Setting::TitleMenuBar);
    assert!(!app.switch_on(Setting::NativeTitleBar));
    assert_eq!(Config::load_from(&path).0.ui_menu_bar, Some(true));
    paint(&mut app);
    let l = app.layout;
    assert!(l.title_menu.height > 0.0);
    assert!(l.tabs.y >= l.title_menu.height);
    assert!(l.controls.y < l.title_menu.height);
    assert_eq!(l.app_menu_button.w, 0.0);
    assert_eq!(app.title_menu_layout(250.0).height, 0.0);
    if std::env::var_os("PLINTH_SNAPSHOT_DIR").is_some() {
        let previous = plinth_i18n::locale();
        let mut narrow = blank_app(false);
        narrow.config.ui_menu_bar = Some(true);
        narrow.sync_title_bar();
        for (locale, name) in [
            (plinth_i18n::Locale::ZhCn, "zh"),
            (plinth_i18n::Locale::EnUs, "en"),
        ] {
            plinth_i18n::set_locale(locale);
            for width in [400., 700.] {
                narrow.frame.renderer = Some(
                    plinth_render::Renderer::offscreen(
                        width,
                        320.,
                        SCALE,
                        narrow.palette.frame_bg,
                        None,
                        None,
                    )
                    .unwrap(),
                );
                narrow.relayout();
                shoot(&mut narrow, &format!("menu-{name}-{width}"));
                assert_eq!(narrow.layout.app_menu_button.w > 0., width == 400.);
                assert_eq!(narrow.layout.title_menu.height > 0., width == 700.);
            }
        }
        plinth_i18n::set_locale(previous);
    }
    assert!(l.sidebar_button.bottom() <= l.title_menu.height);
    assert!(l.sidebar_button.right() < l.title_menu.items[0].x);
    let commands = app.app_menu_entries();
    for (index, rect) in l.title_menu.items.into_iter().enumerate() {
        let (x, y) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        if index == 0 {
            click(&mut app, (x, y));
        } else {
            app.on_mouse_move(x, y);
        }
        paint(&mut app);
        assert_eq!(app.overlays.menu_button, Some(MenuButton::TitleMenu(index)));
        let menu = app.overlays.context_menu.as_ref().unwrap();
        assert!(!menu.entries.is_empty());
        let crate::app::MenuEntry::Submenu(_, _, items) = &commands[index] else {
            panic!()
        };
        assert!(menu.entries.starts_with(items));
        for action in match index {
            0 => &[crate::keymap::Action::Settings, crate::keymap::Action::Quit][..],
            3 => &[crate::keymap::Action::ShowCommands][..],
            _ => &[],
        } {
            assert!(menu.entries.iter().any(|entry| matches!(entry,
                crate::app::MenuEntry::Item(crate::app::MenuCommand::DesktopAction(a), _) if a == action)));
        }
    }
    press(&mut app, NamedKey::Escape);
    assert!(app.overlays.menu_button.is_none());
    app.settings_toggle(Setting::NativeTitleBar);
    assert!(!app.switch_on(Setting::TitleMenuBar));
    assert_eq!(app.layout.title_menu.height, 0.0);
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn title_menu_falls_back_at_high_zoom_without_changing_the_button_preference() {
    let mut app = blank_app(false);
    app.config.ui_menu_button = Some(false);
    app.config.ui_menu_bar = Some(true);
    app.sync_title_bar();
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(720., 480., 1.);
    for zoom in [100, 200, 100] {
        app.config.ui_zoom = Some(zoom);
        app.apply_zoom();
        let narrow = zoom == 200;
        assert_eq!(app.layout.title_menu.height > 0., !narrow);
        assert_eq!(app.layout.app_menu_button.w > 0., narrow);
        assert!(app.title_menu_enabled());
        assert!(!app.app_menu_button_shown());
    }
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn title_bar_switch_updates_the_editor_and_persists() {
    let (mut plinth, main, key, path) = interface_windows("title-bar");
    let settings = plinth.app(key);
    settings.settings_show_page(SettingsPage::Appearance);
    let item = Setting::NativeTitleBar;
    assert_eq!(item.page(), Some(SettingsPage::Appearance));
    for query in ["系统标题栏", "native title bar"] {
        assert!(Setting::found(query, settings.settings_modules()).contains(&item));
    }
    assert!(!settings.switch_on(item));
    let menus = Setting::TitleMenuBar;
    for query in ["菜单栏", "menu bar"] {
        assert!(Setting::found(query, settings.settings_modules()).contains(&menus));
    }
    assert!(!settings.switch_on(menus));
    settings.settings_scroll_setting_into_view(menus);
    shoot(settings, "title-bar");
    for native in [true, false] {
        click_part(plinth.app(key), SettingsPart::Switch(item));
        plinth.settle_for_test();
        assert_eq!(plinth.app(key).switch_on(item), native);
        assert_eq!(plinth.app(main).window.controls, !native);
        assert!(!plinth.app(key).window.controls);
        assert_eq!(Config::load_from(&path).0.ui_native_title_bar, Some(native));
    }
    for selected in [item, menus, item] {
        click_part(plinth.app(key), SettingsPart::Switch(selected));
        plinth.settle_for_test();
        let native = selected == item;
        assert_eq!(plinth.app(key).switch_on(item), native);
        assert_eq!(plinth.app(key).switch_on(menus), !native);
        assert_eq!(plinth.app(main).layout.title_menu.height > 0., !native);
        let saved = Config::load_from(&path).0;
        assert_eq!(saved.ui_menu_bar == Some(true), !native);
        assert_eq!(saved.ui_native_title_bar, Some(native));
    }
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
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
    assert!(Setting::found("图标主题", settings.settings_modules()).contains(&item));
    assert!(
        Setting::found("文件图标", settings.settings_modules()).contains(&Setting::ShowFileIcons)
    );
    assert_eq!(settings.config.ui_file_icons, None);
    assert_eq!(settings.file_icon_choice(), 0);
    let style = settings.config.ui_icon_style;
    settings.settings.scroll =
        (layout.row(item).unwrap().row.y - layout.body.y - 80.0).clamp(0.0, layout.max_scroll());
    for choice in [FileIcons::Plinth, FileIcons::System, FileIcons::Theme] {
        let settings = plinth.app(key);
        paint_once(settings);
        click_part(settings, SettingsPart::Action(item));
        let index = crate::app::file_icons::BUILTIN_FILE_ICONS
            .iter()
            .position(|&v| v == choice)
            .unwrap();
        let action = MenuCommand::FileIconTheme(index);
        assert!(menu_commands(settings).contains(&(action, true)));
        if choice == FileIcons::System {
            shoot(settings, "settings-file-icons");
        }
        settings.run_menu_command(action);
        assert_eq!(settings.file_icon_choice(), index);
        assert_eq!(settings.config.ui_icon_style, style);
        plinth.settle_for_test();
        assert!(plinth.app(main).show_tree_icons());
        assert_eq!(Config::load_from(&path).0.ui_file_icons, Some(choice));
    }
    plinth.app(key).settings_toggle(Setting::ShowFileIcons);
    plinth.settle_for_test();
    assert!(!plinth.app(main).show_file_icons());
    let saved = Config::load_from(&path).0;
    assert_eq!(saved.ui_show_file_icons, Some(false));
    assert_eq!(saved.ui_file_icons, Some(FileIcons::Theme));
}

#[test]
fn only_theme_choice_inherits_tree_icon_visibility() {
    use plinth_config::FileIcons;
    let mut app = blank_app(false);
    app.settings_show_page(SettingsPage::Appearance);
    app.measure_fonts();
    assert!(app.settings_layout().row(Setting::FileIcons).is_some());
    assert_eq!(
        crate::app::file_icons::BUILTIN_FILE_ICONS.contains(&FileIcons::System),
        cfg!(target_os = "macos")
    );
    assert!(app.show_tree_icons());
    std::sync::Arc::make_mut(&mut app.theme.active)
        .layout
        .tree_icons = Some(false);
    assert!(!app.show_tree_icons());
    app.config.ui_file_icons = Some(FileIcons::Plinth);
    assert!(app.show_tree_icons());
    app.config.ui_file_icons = Some(FileIcons::Hidden);
    std::sync::Arc::make_mut(&mut app.theme.active)
        .layout
        .tree_icons = Some(true);
    assert!(!app.show_tree_icons());
    assert!(!app.show_file_icons());
    app.set_icon_theme(FileIcons::Plinth, Some("demo:sample".into()));
    assert!(!app.show_file_icons());
    app.settings_toggle(Setting::ShowFileIcons);
    assert!(app.show_tree_icons());
    assert_eq!(
        app.config.ui_file_icon_theme.as_deref(),
        Some("demo:sample")
    );
}

#[cfg(target_os = "macos")]
#[test]
fn settings_vibrancy_switch_is_searchable_persistent_and_synced() {
    let (mut plinth, main, key, path) = interface_windows("settings-vibrancy");
    let settings = plinth.app(key);
    settings.settings_show_page(SettingsPage::Appearance);
    settings.settings_scroll_setting_into_view(Setting::NativeMenus);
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
    settings.settings_scroll_setting_into_view(Setting::NativeMenus);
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
    settings.settings_scroll_setting_into_view(Setting::NativeMenus);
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
    settings.settings_scroll_setting_into_view(Setting::NativeMenus);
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

#[cfg(target_os = "macos")]
#[test]
fn workspace_surface_choices_sync_between_settings_and_the_writing_window() {
    use plinth_config::{SurfaceStyle, TabStyle};
    let (mut plinth, main, key, path) = interface_windows("settings-surfaces");
    let settings = plinth.app(key);
    let layout = settings.settings_layout();
    settings.settings.scroll =
        (layout.row(Setting::SidebarSurface).unwrap().row.y - layout.body.y - 42.0)
            .clamp(0.0, layout.max_scroll());
    paint_once(settings);
    let before = (
        settings.config.ui_layout_preset,
        settings.config.ui_tab_bar_mode,
    );
    click_part(settings, SettingsPart::Segment(Setting::SidebarSurface, 2));
    click_part(settings, SettingsPart::Segment(Setting::EditorSurface, 2));
    click_part(settings, SettingsPart::Segment(Setting::TabStyle, 1));
    shoot(settings, "settings-surfaces");
    plinth.settle_for_test();
    for config in [&plinth.app(main).config, &Config::load_from(&path).0] {
        assert_eq!(config.ui_sidebar_surface, Some(SurfaceStyle::Card));
        assert_eq!(config.ui_right_sidebar_surface, None);
        assert_eq!(config.ui_editor_surface, Some(SurfaceStyle::Card));
        assert_eq!(config.ui_tab_style, Some(TabStyle::Pill));
        assert_eq!((config.ui_layout_preset, config.ui_tab_bar_mode), before);
    }
}

#[cfg(all(target_os = "macos", feature = "resource-extensions"))]
#[test]
fn plugin_file_icons_are_selected_persisted_and_fall_back_when_disabled() {
    use crate::app::file_icons::IconTarget;
    use crate::icons::FileIcon;
    let (mut plinth, _, key, path) = interface_windows("plugin-file-icons");
    let settings = plinth.app(key);
    settings.settings_show_page(SettingsPage::Appearance);
    let root = path.parent().unwrap().join("test-packages");
    let pack = root.join("acme.example");
    std::fs::create_dir_all(&pack).unwrap();
    std::fs::write(pack.join("plugin.json"),r#"{"id":"acme.example","name":"Example","version":"1.0.0","winc":">=0.3.0","contributes":{"iconThemes":[{"id":"ink","label":"Ink","path":"theme.json"}]}}"#).unwrap();
    std::fs::write(
        pack.join("theme.json"),
        r#"{"defaults":{"fileExtensions":{"md":"note.svg"},"uiIcons":{"search":"mask.svg","bold":"note.svg"}}}"#,
    )
    .unwrap();
    std::fs::write(
        pack.join("note.svg"),
        r#"<svg width="16" height="16"><rect width="16" height="16" fill="red"/></svg>"#,
    )
    .unwrap();
    std::fs::write(
        pack.join("mask.svg"),
        r#"<svg width="16" height="16"><rect width="16" height="16" fill="currentColor"/></svg>"#,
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
    let item = Setting::FileIcons;
    settings.settings.snapshots.invalidate_motion();
    assert!(settings.settings_layout().row(item).is_some());
    settings.settings_scroll_setting_into_view(item);
    paint_once(settings);
    let pixel = |icon| {
        use plinth_render::Color;
        let mut renderer = Renderer::offscreen(16., 16., 1., Color::hex(0), None, None).unwrap();
        renderer.draw(|frame| {
            crate::icons::ui(
                frame,
                icon,
                (8., 8.),
                16.,
                Color::hex(0x228844),
                frame.bounds(),
            );
        });
        renderer.image().unwrap().pixels[8 * 16 + 8] & 0xffffff
    };
    use crate::icons::UiIcon;
    let builtin = pixel(UiIcon::Search);
    let note = IconTarget::File("dir/README.md");
    std::sync::Arc::make_mut(&mut settings.theme.active)
        .meta
        .file_icon_theme = Some("acme.example:ink".into());
    assert_eq!(settings.file_icon_choice(), 0);
    assert!(matches!(
        settings.file_icons().resolve(note),
        FileIcon::Bitmap(_)
    ));
    {
        let _icons = settings.enter_icon_theme();
        assert_eq!(pixel(UiIcon::Search), 0x228844);
        assert_eq!(pixel(UiIcon::Bold), 0xff0000);
    }
    assert_eq!(pixel(UiIcon::Search), builtin);
    settings.choose_file_icons(1);
    assert!(matches!(
        settings.file_icons().resolve(note),
        FileIcon::Glyph(..)
    ));
    settings.settings_open_menu(item);
    let index = crate::app::file_icons::BUILTIN_FILE_ICONS.len();
    assert!(menu_commands(settings).contains(&(MenuCommand::FileIconTheme(index), true)));
    settings.run_menu_command(MenuCommand::FileIconTheme(index));
    assert_eq!(settings.settings_popup_label(item), "Ink");
    assert_eq!(
        Config::load_from(&path).0.ui_file_icon_theme.as_deref(),
        Some("acme.example:ink")
    );
    assert!(matches!(
        settings.file_icons().resolve(note),
        FileIcon::Bitmap(_)
    ));
    assert!(matches!(
        settings.file_icons().resolve(IconTarget::File("note.rs")),
        FileIcon::Glyph(..)
    ));
    settings.settings_toggle(Setting::ShowFileIcons);
    assert!(!settings.show_file_icons());
    {
        let _icons = settings.enter_icon_theme();
        assert_eq!(pixel(UiIcon::Search), 0x228844);
    }
    settings.extensions.state.set_enabled("acme.example", false);
    settings.extensions.scan_dir(&root);
    assert_eq!(settings.icon_pack_count(), 0);
    {
        let _icons = settings.enter_icon_theme();
        assert_eq!(pixel(UiIcon::Search), builtin);
    }
    assert!(matches!(
        settings.file_icons().resolve(note),
        FileIcon::Glyph(..)
    ));
    settings.choose_file_icons(1);
    assert_eq!(Config::load_from(&path).0.ui_file_icon_theme, None);
}
