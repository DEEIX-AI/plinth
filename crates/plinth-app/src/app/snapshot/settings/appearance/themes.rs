//! 主题选项、配色方案与自定义主题管理的测试。

use super::*;

#[test]
fn accent_changes_refresh_control_colors_and_reuse_unchanged_themes() {
    let mut app = blank_app(false);
    app.config.light_theme = Some("plinth.github".to_owned());
    app.apply_theme(ThemeChoice::Light);
    let before = app.palette.clone();
    let rev = app.theme.rev;
    app.set_accent_color(Some("#8B320F".into()));
    assert!(app.theme.rev > rev);
    assert_ne!(
        app.palette.controls().primary.hover,
        before.controls().primary.hover
    );
    assert_ne!(
        app.palette.popup_ui.controls.primary.pressed,
        before.popup_ui.controls.primary.pressed
    );
    let current = app.palette.clone();
    app.set_accent_color(Some("#8B320F".into()));
    assert!(std::ptr::eq(current.cpui_theme(), app.palette.cpui_theme()));
    app.set_accent_color(None);
    assert_eq!(before.controls(), app.palette.controls());
}

#[test]
fn settings_sidebar_follows_each_adaptive_theme() {
    for (choice, mode) in [(ThemeChoice::Light, "light"), (ThemeChoice::Dark, "dark")] {
        let mut app = blank_app(mode == "dark");
        app.config.ui_animations = Some(false);
        app.settings.standalone = true;
        let side = crate::theme::SETTINGS_W;
        app.frame
            .renderer
            .as_mut()
            .unwrap()
            .resize_offscreen(side, side, SCALE);
        app.open_settings_page(Some(SettingsPage::Appearance));
        for theme in plinth_theme::builtin_themes() {
            app.config.light_theme = Some(theme.meta.id.clone());
            app.config.dark_theme = app.config.light_theme.clone();
            app.apply_theme(choice);
            let name = theme.meta.id.trim_start_matches("plinth.");
            shoot(&mut app, &format!("settings-{name}-{mode}"));
            let nav = app.settings_layout().nav;
            let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
            // 分类栏左缘的留白不受搜索、行高或选中项影响。
            let x = ((nav.x + 2.0) * SCALE) as usize;
            let y = ((nav.y + nav.h / 2.0) * SCALE) as usize;
            let pixel = image.pixels[y * image.width as usize + x] & 0xffffff;
            assert_eq!(
                format!("#{pixel:06X}"),
                plinth_theme::format_hex_rgb(app.palette.settings_sidebar.background),
                "{name}-{mode}",
            );
            assert_eq!(
                app.palette.settings_sidebar.selected,
                app.palette.sidebar.row.selected
            );
            assert_eq!(
                app.palette.settings_sidebar.hover,
                app.palette.sidebar.row.hover
            );
        }
    }
}

#[test]
fn builtin_themes_show_english_names_and_keep_chinese_search_aliases() {
    let mut app = blank_app(false);
    for (id, chinese, english) in [
        ("plinth.default", "默认", "Default"),
        ("plinth.github", "尺规", "Compass"),
        ("plinth.newsprint", "活字", "Type"),
        ("plinth.pastel", "云笺", "Cloud"),
        ("plinth.ignorance", "书斋", "Study"),
    ] {
        app.config.light_theme = Some(id.into());
        app.config.dark_theme = Some(id.into());
        assert_eq!(app.theme_dropdown_label(false), english);
        assert_eq!(app.theme_dropdown_label(true), english);
        app.open_theme_picker();
        for query in [chinese, english, id] {
            app.overlays.picker.input.set_text(query);
            app.theme_picker_refresh();
            let picker = &app.overlays.picker;
            let row = &picker.theme_rows()[picker.hits[0]];
            assert_eq!((row.id.as_str(), row.name.as_str()), (id, english));
        }
        app.close_picker();
    }
}

#[test]
fn theme_options_follow_the_active_theme_and_persist_independently() {
    use crate::theme::registry::ThemeRegistry;
    use plinth_theme::ThemeOption::{Colorway, Rhythm};

    let path = sample_folder("theme-options").join("config.json");
    let mut app = blank_app(false);
    app.store.config_path = Some(path.clone());
    app.settings.test_theme_tools = true;
    app.config.ui_animations = Some(false);
    app.open_settings_page(Some(SettingsPage::Appearance));
    let colors = Setting::ThemePalette { dark: false };
    let rhythm = Setting::ThemeOption(Rhythm);
    assert_eq!(
        app.settings_layout().colorways[0].unwrap().buttons().len(),
        2
    );
    assert!(!Setting::all(app.settings_modules()).contains(&rhythm));
    let index = |id: &str| {
        ThemeRegistry::builtins()
            .iter()
            .position(|theme| theme.meta.id == id)
            .unwrap()
    };
    let pastel = index("plinth.pastel");
    click_part(&mut app, SettingsPart::Action(Setting::LightTheme));
    shoot(&mut app, "settings-catalog");
    app.run_menu_command(MenuCommand::ThemeBuiltin(pastel));
    assert_eq!(app.theme.active.meta.id, "plinth.pastel");
    assert!(Setting::found(colors.label(), app.settings_modules()).contains(&colors));
    assert!(!Setting::all(app.settings_modules()).contains(&rhythm));
    let original = app.theme_variant().backdrop;
    let rev = app.theme.rev;
    use crate::app::settings::theme_studio::{ThemeStudioField, ThemeStudioTab};
    use crate::layout::settings::themes::ColorwayAction;
    let press = |app: &mut App, action| {
        click_part(app, SettingsPart::Colorway(false, action));
        assert!(app.overlays.context_menu.is_none());
    };
    assert_eq!(
        app.settings_layout().colorways[0].unwrap().buttons().len(),
        5
    );
    press(&mut app, ColorwayAction::Select(1));
    assert_ne!(app.theme_variant().backdrop, original);
    assert!(app.theme.rev > rev);
    assert_eq!(app.config.theme_colorways["plinth.pastel"], "mint");
    for index in [2, 1] {
        press(&mut app, ColorwayAction::Select(index));
        assert_eq!(app.theme_option_index(Colorway), index);
    }
    app.settings.selected = colors;
    app.settings_step(true);
    assert_eq!(app.theme_option_index(Colorway), 2);
    app.settings_step(false);
    app.set_accent_color(Some("#991144".to_owned()));
    press(&mut app, ColorwayAction::ResetAccent);
    assert_eq!(app.config.ui_accent_color, None);
    app.on_mouse_move(0.0, 0.0);
    shoot(&mut app, "pastel-settings");
    let (x, y) = settings_point(
        &app,
        SettingsPart::Colorway(false, ColorwayAction::Customize),
    );
    app.on_mouse_move(x, y);
    shoot(&mut app, "palette-add");
    let mint = app.theme_variant().backdrop;
    press(&mut app, ColorwayAction::Customize);
    let studio = app.settings.theme_studio().unwrap();
    assert_eq!(studio.tab, ThemeStudioTab::Colors);
    assert!(studio.draft.id.starts_with("custom.palette-"));
    assert!(
        studio
            .draft
            .name
            .starts_with(&app.theme_dropdown_label(false))
    );
    assert!(studio.draft.is_adaptive());
    assert_eq!(studio.draft.backdrop, mint);
    assert!(studio.diagnostics_errors.is_empty());
    shoot(&mut app, "pastel-edit");
    app.theme_studio_start_field(ThemeStudioField::BackdropStop(0));
    app.edit_field(|f| {
        f.select_all();
        f.insert("#AABBCC");
        true
    });
    app.theme_studio_commit_field();
    assert_eq!(
        app.theme_variant().backdrop.unwrap().stops[0],
        plinth_theme::Rgba::hex(0xAABBCC)
    );
    assert!(app.close_theme_studio());
    assert_eq!(app.theme_variant().backdrop, mint);

    // 同一主题包添加阅读节奏后以新 ID 安装。菜单、持久化和复位均按主题隔离。
    let source = include_str!("../../../../../../plinth-theme/themes/pastel.toml")
        .replace("plinth.pastel", "demo.reading")
        + "\n[[rhythms]]\nid='relaxed'\nname='Relaxed'\nline_height=1.95\nparagraph_gap=1.3\ncontent_width=624";
    let external = std::sync::Arc::new(
        plinth_theme::parse_manifest(&source)
            .and_then(plinth_theme::resolve_theme)
            .unwrap(),
    );
    app.theme
        .registry
        .set_extension_themes(vec![external.clone()]);
    let custom = app
        .theme
        .registry
        .custom_entries(false)
        .find(|(_, t)| t.meta.id == "demo.reading")
        .unwrap()
        .0;
    app.select_custom_theme(false, custom);
    assert_eq!(app.theme_dropdown_label(false), external.meta.name);
    assert_eq!(app.theme_option_index(Colorway), 0);
    assert_eq!(app.theme_option_index(Rhythm), 0);
    app.select_theme_option(Colorway, 2, rev);
    assert_eq!(app.theme_option_index(Colorway), 0, "stale menu");
    app.select_theme_option(Colorway, 2, app.theme.rev);
    app.settings_scroll_setting_into_view(rhythm);
    click_part(&mut app, SettingsPart::Action(rhythm));
    app.run_menu_command(MenuCommand::ThemeOption(Rhythm, 1));
    assert_eq!(app.markdown_line_height(), 1.95);
    assert_eq!(app.markdown_content_width(), 624.0);
    app.select_builtin_theme(false, pastel);
    assert_eq!(app.theme_option_index(Colorway), 1);
    app.select_custom_theme(true, custom);
    app.set_theme_choice(ThemeChoice::Dark);
    assert!(app.palette.dark);
    assert_eq!(app.theme_option_index(Colorway), 2);
    assert_eq!(app.markdown_line_height(), 1.95);
    let (config, errors) = Config::load_from(&path);
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(config.theme_colorways["demo.reading"], "sky");
    assert_eq!(config.theme_rhythms["demo.reading"], "relaxed");
    let mut other = blank_app(false);
    other.theme.registry.set_extension_themes(vec![external]);
    other.adopt_config(config);
    assert_eq!(other.theme.active, app.theme.active);
    other.config.markdown_line_height = Some(1.7);
    other.config.markdown_content_width = Some(750);
    other.config.markdown_paragraph_spacing = Some(0.6);
    assert_eq!(other.markdown_line_height(), 1.7);
    assert_eq!(other.markdown_content_width(), 750.0);
    assert_eq!(other.markdown_paragraph_gap(), 0.6);
    app.select_theme_option(Colorway, 0, app.theme.rev);
    assert!(!app.config.theme_colorways.contains_key("demo.reading"));
    assert_eq!(app.theme_option_index(Rhythm), 1);
    app.select_builtin_theme(true, 0);
    assert_eq!(
        app.settings_layout().colorways[1].unwrap().buttons().len(),
        2
    );
    assert!(!Setting::found(rhythm.label(), app.settings_modules()).contains(&rhythm));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn theme_picker_only_selects_and_removal_requires_confirmation() {
    use crate::app::AlertPart;
    use crate::layout::settings::themes::ColorwayAction;
    let dir = sample_folder("palette-management");
    let root = dir.join("themes");
    let mut app = blank_app(false);
    app.store.config_path = Some(dir.join("config.json"));
    app.settings.test_theme_tools = true;
    app.config.ui_animations = Some(false);
    assert!(app.theme.registry.scan(&root).is_empty());
    assert_eq!(app.theme.registry.ensure_directory().unwrap(), root);
    app.open_settings_page(Some(SettingsPage::Appearance));

    app.settings.theme_mixer.seed = 1234;
    click_part(&mut app, SettingsPart::ThemeMixShuffle);
    click_part(&mut app, SettingsPart::ThemeMixSave);
    let mix = app.theme.active.meta.id.clone();
    assert!(mix.starts_with("custom.mix-"));
    let first = app.active_custom_theme_index(false).unwrap();
    click_part(
        &mut app,
        SettingsPart::Colorway(false, ColorwayAction::Customize),
    );
    app.theme_studio_save();
    assert!(app.close_theme_studio());
    let copy = app.theme.active.meta.id.clone();
    assert!(copy.starts_with("custom.palette-"));
    let second = app.active_custom_theme_index(false).unwrap();
    assert_ne!(first, second);
    assert!(root.join(&mix).is_dir());
    assert!(root.join(&copy).is_dir());
    let mid = |r: Rect| (r.x + r.w * 0.5, r.y + r.h * 0.5);
    let delete = |app: &mut App, idx, setting| {
        app.settings_scroll_setting_into_view(setting);
        click_part(app, SettingsPart::Action(setting));
        app.dismiss_notice();
        shoot(
            app,
            if idx == first {
                "saved-themes"
            } else {
                "saved-theme-active"
            },
        );
        assert!(app.popup().unwrap().levels[0].hits.is_empty());
        app.dismiss_popup();
        app.confirm_remove_theme(idx);
        assert!(app.overlays.context_menu.is_none());
        assert!(app.overlays.alert.is_some());
        shoot(
            app,
            if idx == first {
                "delete-mix"
            } else {
                "delete-theme"
            },
        );
    };
    let confirm = |app: &mut App| {
        let r = app
            .overlays
            .alert
            .as_ref()
            .unwrap()
            .hits
            .rect_of(&AlertPart::Button(0))
            .unwrap();
        click(app, mid(r));
        assert!(app.overlays.alert.is_none());
    };

    delete(&mut app, first, Setting::LightTheme);
    assert!(app.overlays.alert.as_ref().unwrap().detail.contains(&mix));
    assert!(app.alert_key(
        &winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape),
        false
    ));
    assert!(root.join(&mix).is_dir());
    assert_eq!(app.theme.active.meta.id, copy);
    delete(&mut app, first, Setting::LightTheme);
    confirm(&mut app);
    assert!(!root.join(&mix).exists());
    assert!(app.theme.registry.find_custom(&mix).is_none());
    assert_eq!(app.theme.active.meta.id, copy);
    assert_eq!(app.configured_theme(true), Some(copy.as_str()));
    app.config
        .theme_colorways
        .insert(copy.clone(), "legacy".into());
    app.config.theme_rhythms.insert(copy.clone(), "wide".into());
    app.config
        .theme_colorways
        .insert("plinth.pastel".into(), "mint".into());
    delete(&mut app, second, Setting::DarkTheme);
    confirm(&mut app);
    assert!(!root.join(&copy).exists());
    assert_eq!(app.theme.active.meta.id, plinth_theme::DEFAULT_THEME_ID);
    assert!(app.config.light_theme.is_none() && app.config.dark_theme.is_none());
    assert!(!app.config.theme_colorways.contains_key(&copy));
    assert!(!app.config.theme_rhythms.contains_key(&copy));
    assert_eq!(app.config.theme_colorways["plinth.pastel"], "mint");
}

#[test]
fn appearance_uses_only_colorways_supplied_by_each_theme() {
    use crate::layout::settings::themes::ColorwayAction::{Saved, Select};
    use crate::theme::registry::ThemeRegistry;
    let dir = sample_folder("appearance-palette");
    let path = dir.join("config.json");
    let mut app = blank_app(false);
    // 标准版启用性能面板也不能让配色区多出自定义按钮。
    app.config.ui_developer_mode = Some(!cfg!(feature = "experimental-modules"));
    app.panels.sidebar.legacy_chrome = false;
    app.settings.standalone = true;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(720.0, 748.0, SCALE);
    app.config.ui_animations = Some(false);
    app.store.config_path = Some(path.clone());
    app.relayout();
    app.open_settings_page(Some(SettingsPage::Appearance));
    app.on_mouse_move(0.0, 0.0);
    app.set_theme_choice(ThemeChoice::Light);
    let index = |id: &str| {
        ThemeRegistry::builtins()
            .iter()
            .position(|theme| theme.meta.id == id)
            .unwrap()
    };
    let cloud = index("plinth.pastel");
    let study = index("plinth.ignorance");
    let row = |dark| Setting::ThemePalette { dark };
    let chip = |dark, i| SettingsPart::Colorway(dark, Select(i));
    let hover = |app: &mut App, part| {
        let (x, y) = settings_point(app, part);
        app.on_mouse_move(x, y);
    };
    let layout = app.settings_layout();
    assert!(layout.row(Setting::ThemeStudio).is_none());
    assert_eq!(layout.theme_bar.shuffle.w, 0.0);
    assert!(layout.colorways.iter().all(Option::is_none));
    let segments = layout.segment_rects(Setting::Theme).unwrap();
    assert_eq!(segments.len(), 3);
    assert!(segments[1].x - segments[0].x <= 32.0);
    app.select_builtin_theme(false, index("plinth.github"));
    app.select_builtin_theme(true, index("plinth.newsprint"));
    assert!(!Setting::all(app.settings_modules()).contains(&row(false)));
    assert!(app.settings_layout().colorways.iter().all(Option::is_none));
    shoot(&mut app, "native-fixed");

    app.select_builtin_theme(false, cloud);
    app.select_builtin_theme(true, study);
    let layout = app.settings_layout();
    for (dark, count) in [(false, 4), (true, 8)] {
        let parts = layout.colorways[dark as usize].unwrap();
        assert_eq!(parts.buttons().len(), count);
        for (action, hit) in parts.buttons() {
            assert_eq!(
                layout.part_at(hit.x + hit.w / 2.0, hit.y + hit.h / 2.0),
                Some(SettingsPart::Colorway(dark, action))
            );
        }
    }
    shoot(&mut app, "native-colors");
    let original = app.palette.base;
    let backdrop = app.theme_variant().backdrop;
    let config = app.config.clone();
    hover(&mut app, chip(false, 1));
    assert_ne!(app.theme_variant().backdrop, backdrop);
    assert_eq!(app.palette.text, original.text);
    assert_eq!(app.palette.editor_bg, original.editor_bg);
    assert_eq!(app.config, config);
    shoot(&mut app, "native-hover");
    app.cursor_left();
    assert_eq!(app.palette.base, original);
    assert_eq!(app.theme_variant().backdrop, backdrop);
    hover(&mut app, chip(true, 1));
    assert_eq!(app.palette.base, original);
    shoot(&mut app, "native-inactive");
    click_part(&mut app, chip(true, 1));
    assert_eq!(app.config.theme_colorways["plinth.ignorance"], "pine");
    assert_eq!(app.palette.base, original);
    click_part(&mut app, chip(false, 1));
    app.on_mouse_move(0.0, 0.0);
    assert_eq!(app.config.theme_colorways["plinth.pastel"], "mint");
    let mint = app.theme_variant().backdrop;
    assert_ne!(mint, backdrop);
    assert_eq!(
        Config::load_from(&path).0.theme_colorways,
        app.config.theme_colorways
    );
    app.settings_step(true);
    assert_eq!(app.config.theme_colorways["plinth.pastel"], "sky");
    app.settings_step(false);
    assert_eq!(app.theme_variant().backdrop, mint);
    click_part(&mut app, SettingsPart::Segment(Setting::Theme, 2));
    assert_eq!(
        app.theme_option_index(plinth_theme::ThemeOption::Colorway),
        1
    );
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(620.0, 748.0, SCALE);
    app.relayout();
    app.on_mouse_move(0.0, 0.0);
    shoot(&mut app, "native-dark");
    app.select_builtin_theme(true, cloud);
    assert!(app.settings_layout().colorways[1].is_none());
    assert!(!Setting::all(app.settings_modules()).contains(&row(true)));
    click_part(&mut app, chip(false, 3));
    assert_eq!(
        app.theme_option_index(plinth_theme::ThemeOption::Colorway),
        3
    );
    app.on_mouse_move(0.0, 0.0);
    shoot(&mut app, "native-shared");
    click_part(&mut app, SettingsPart::Segment(Setting::Theme, 1));
    assert_eq!(
        app.theme_option_index(plinth_theme::ThemeOption::Colorway),
        3
    );
    app.select_builtin_theme(true, study);
    assert_eq!(app.config.theme_colorways["plinth.ignorance"], "pine");

    let key = "plinth.pastel.light.background";
    app.config.theme_colors.insert(key.into(), "#FAF7F0".into());
    app.apply_theme(ThemeChoice::Light);
    let saved = app.palette.editor_bg;
    let saved_backdrop = app.theme_variant().backdrop;
    hover(&mut app, chip(false, 0));
    assert_ne!(app.palette.editor_bg, saved);
    assert_eq!(app.config.theme_colors[key], "#FAF7F0");
    app.on_mouse_move(0.0, 0.0);
    assert_eq!(app.palette.editor_bg, saved);
    click_part(&mut app, chip(false, 0));
    assert_eq!(app.palette.base, original);
    assert!(!app.config.theme_colorways.contains_key("plinth.pastel"));
    let restore = SettingsPart::Colorway(false, Saved);
    hover(&mut app, restore);
    assert_eq!(app.theme_variant().backdrop, saved_backdrop);
    assert_eq!(app.palette.editor_bg, saved);
    click_part(&mut app, restore);
    assert_eq!(app.theme_variant().backdrop, saved_backdrop);
    assert_eq!(app.config.theme_colorways["plinth.pastel"], "rose");
    assert_eq!(app.palette.editor_bg, saved);
    assert_eq!(Config::load_from(&path).0.theme_colors[key], "#FAF7F0");
    hover(&mut app, chip(false, 1));
    app.close_settings();
    assert_eq!(app.palette.editor_bg, saved);
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(target_os = "macos")]
#[test]
fn colorway_preview_reaches_the_editor_without_writing_config() {
    use crate::layout::settings::themes::ColorwayAction::Select;
    let (mut plinth, main, key, path) = interface_windows("colorway-windows");
    let settings = plinth.app(key);
    settings.open_settings_page(Some(SettingsPage::Appearance));
    settings.set_theme_choice(ThemeChoice::Light);
    let cloud = crate::theme::registry::ThemeRegistry::builtins()
        .iter()
        .position(|theme| theme.meta.id == "plinth.pastel")
        .unwrap();
    settings.select_builtin_theme(false, cloud);
    plinth.settle_for_test();

    let backdrop = plinth.app(main).theme_variant().backdrop;
    let persisted = std::fs::read(&path).unwrap();
    let chip = SettingsPart::Colorway(false, Select(1));
    let (x, y) = settings_point(plinth.app(key), chip);
    plinth.app(key).on_mouse_move(x, y);
    plinth.settle_for_test();
    let mint = plinth.app(main).theme_variant().backdrop;
    assert_ne!(mint, backdrop);
    assert_eq!(std::fs::read(&path).unwrap(), persisted);

    plinth.app(key).cursor_left();
    plinth.settle_for_test();
    assert_eq!(plinth.app(main).theme_variant().backdrop, backdrop);
    plinth.app(key).on_mouse_move(x, y);
    click_part(plinth.app(key), chip);
    plinth.settle_for_test();
    assert_eq!(plinth.app(main).theme_variant().backdrop, mint);
    assert_eq!(
        Config::load_from(&path).0.theme_colorways["plinth.pastel"],
        "mint"
    );
}

#[test]
fn chrome_tokens_and_backdrop_image_decode_and_paint() {
    // 1x1 不透明红色 PNG。
    const TINY_PNG: &[u8] = &[
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
        0x77, 0x53, 0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8,
        0xcf, 0xc0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0xc9, 0xfe, 0x92, 0xef, 0x00, 0x00, 0x00,
        0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];
    let root = sample_folder("m3-chrome-backdrop");
    let pkg = root.join("example.m3");
    std::fs::create_dir_all(&pkg).unwrap();
    std::fs::write(pkg.join("bg.png"), TINY_PNG).unwrap();
    std::fs::write(
        pkg.join("theme.toml"),
        r##"
schema_version = 2
id = "example.m3"
name = "M3 Test"
version = "1.0.0"
color_scheme = "light"

[components]
control.radius = 3
tab.radius = 5
popup.radius = 15
selection.radius = 1
editor.border_width = 0.0

[layout]
density = "spacious"
status_height = 36
card_shadow = "elevated"
tab_style = "pill"

[palette]
frame = "#f5f5f5"
card = "#ffffff"
text = "#1f2328"
text_muted = "#59636e"
accent = "#0969da"

[palette.backdrop]
image = "bg.png"
image_opacity = 0.35
image_fit = "tile"
"##,
    )
    .unwrap();
    let (theme, diag) = plinth_theme::load_dir(&pkg);
    assert!(diag.passed(), "{:?}", diag.errors);
    let theme = std::sync::Arc::new(theme.unwrap());

    let mut app = blank_app(false);
    app.theme.registry.set_extension_themes(vec![theme]);
    app.config.light_theme = Some("example.m3".to_owned());
    app.apply_theme(ThemeChoice::Light);
    app.relayout();

    assert_eq!(app.palette.control_radius, 3.0);
    assert_eq!(app.palette.tab_radius, 5.0);
    assert_eq!(app.palette.pill_tab_radius, 5.0);
    assert_eq!(app.palette.popup_radius, 15.0);
    assert_eq!(app.palette.bar_radius, 15.0);
    assert_eq!(app.palette.selection_radius, 1.0);
    assert_eq!(app.palette.card_shadow, plinth_theme::CardShadow::Elevated);
    assert_eq!(app.palette.card_border_width, 0.0);
    assert_eq!(app.effective_tab_style(), plinth_config::TabStyle::Pill);
    assert_eq!(app.layout.status.h, 36.0);
    assert!(
        app.frame
            .backdrop_image
            .as_ref()
            .is_some_and(|(_, px)| px.as_ref().is_some_and(|p| p.width == 1 && p.height == 1))
    );
    paint(&mut app);
}

#[test]
fn declarative_theme_option_groups_render_toggle_select_and_persist() {
    let source = r##"
schema_version = 2
id = "example.m4"
name = "M4 Options"
version = "1.0.0"
color_scheme = "light"

[palette]
frame = "#f5f5f5"
card = "#ffffff"
text = "#1f2328"
text_muted = "#59636e"
accent = "#0969da"

[[option_groups]]
id = "three-line"
name = "Three-line tables"
name_zh = "三线表"
default_enabled = false
[option_groups.elements.table]
style = "horizontal"
inner_border_width = 0.0

[[option_groups]]
id = "heading-badge"
name = "Heading badge"
name_zh = "标题徽章"
[[option_groups.choices]]
id = "prefix"
name = "Prefix"
name_zh = "前缀"
[option_groups.choices.elements.h1]
badge = "prefix"
[option_groups.choices.layout]
card_shadow = "none"
"##;
    let theme = std::sync::Arc::new(
        plinth_theme::parse_manifest(source)
            .and_then(plinth_theme::resolve_theme)
            .unwrap(),
    );
    let mut app = blank_app(false);
    app.theme.registry.set_extension_themes(vec![theme]);
    app.config.light_theme = Some("example.m4".to_owned());
    app.apply_theme(ThemeChoice::Light);

    let modules = app.settings_modules();
    assert_eq!(modules.theme_groups[0], Some(true));
    assert_eq!(modules.theme_groups[1], Some(false));
    let items: Vec<Setting> = SettingsPage::Appearance
        .visible_sections(modules)
        .into_iter()
        .flat_map(|s| s.items)
        .collect();
    assert!(
        !items
            .iter()
            .any(|s| matches!(s, Setting::ThemeGroup { .. }))
    );

    // 切换开关并验证配置持久化与样式生效。
    app.toggle_theme_group(0);
    assert_eq!(
        app.config.theme_options.get("example.m4.three-line"),
        Some(&"true".to_owned())
    );
    assert_eq!(app.theme_variant().style.table_inner_border_width, 0.0);

    // 选择单选项并验证徽章与卡片阴影生效，再恢复默认并清理配置项。
    let rev = app.theme.rev;
    app.select_theme_group_choice(1, 1, rev);
    assert_eq!(
        app.config.theme_options.get("example.m4.heading-badge"),
        Some(&"prefix".to_owned())
    );
    assert_eq!(
        app.theme_variant().style.headings[0].badge,
        plinth_theme::HeadingBadge::Prefix
    );
    assert_eq!(app.palette.card_shadow, plinth_theme::CardShadow::None);

    let rev = app.theme.rev;
    app.select_theme_group_choice(1, 0, rev);
    assert!(
        !app.config
            .theme_options
            .contains_key("example.m4.heading-badge")
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn remove_custom_theme_clears_matching_theme_options_only() {
    let dir = sample_folder("remove-theme-opts");
    let theme_id = "paper.removable";
    let theme_dir = dir.join(theme_id);
    std::fs::create_dir_all(&theme_dir).unwrap();
    std::fs::write(
        theme_dir.join("theme.toml"),
        r##"
schema_version = 2
id = "paper.removable"
name = "Paper Removable"
version = "1.0.0"
color_scheme = "light"

[palette]
frame = "#f5f5f5"
card = "#ffffff"
text = "#1f2328"
text_muted = "#59636e"
accent = "#0969da"
"##,
    )
    .unwrap();

    let mut app = blank_app(false);
    let errors = app.theme.registry.scan(&dir);
    assert!(errors.is_empty(), "unexpected scan errors: {errors:?}");
    let (index, theme) = app
        .theme
        .registry
        .custom_entries(false)
        .find(|(_, t)| t.meta.id == theme_id)
        .map(|(i, t)| (i, t.clone()))
        .expect("removable custom theme loaded");
    app.config
        .theme_options
        .insert(format!("{theme_id}.group-a"), "val-1".to_owned());
    app.config
        .theme_options
        .insert("other.theme.group-a".to_owned(), "val-2".to_owned());
    app.config
        .theme_options
        .insert(format!("{theme_id}2.group-a"), "val-3".to_owned());

    app.remove_custom_theme(index, &theme);

    assert!(
        !app.config
            .theme_options
            .contains_key("paper.removable.group-a")
    );
    assert_eq!(
        app.config
            .theme_options
            .get("other.theme.group-a")
            .map(String::as_str),
        Some("val-2")
    );
    assert_eq!(
        app.config
            .theme_options
            .get("paper.removable2.group-a")
            .map(String::as_str),
        Some("val-3")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn builtin_theme_source_opens_without_developer_mode() {
    use crate::app::settings::theme_studio::ThemeStudioTab;

    let mut app = blank_app(false);
    app.config.ui_animations = Some(false);
    app.open_settings_page(Some(SettingsPage::Appearance));
    shoot(&mut app, "appearance");
    assert!(app.settings_layout().edit_theme.is_none());
    app.open_detail_subpage(Setting::Desktop(crate::layout::DesktopSetting::ThemeFiles));
    assert!(app.settings_layout().edit_theme.is_some());
    click_part(&mut app, SettingsPart::EditActiveTheme);
    let studio = app.settings.theme_studio().unwrap();
    assert_eq!(studio.tab, ThemeStudioTab::Source);
    assert!(studio.draft.is_adaptive());
    assert!(plinth_theme::installable_id(&studio.draft.id));
    shoot(&mut app, "source");
    app.close_theme_studio();
    assert_eq!(app.theme.active.meta.id, plinth_theme::DEFAULT_THEME_ID);
}

#[test]
fn builtin_theme_copy_previews_saves_and_restores_without_deleting_the_copy() {
    use crate::layout::DesktopSetting;
    let dir = empty_folder("theme-copy");
    let root = dir.join("themes");
    let mut app = blank_app(false);
    app.store.config_path = Some(dir.join("config.json"));
    app.theme.registry.scan(&root);
    app.apply_theme(ThemeChoice::Light);
    app.open_settings_page(Some(SettingsPage::Appearance));
    let original = app.palette.accent;
    assert!(!app.can_reset_theme());
    app.edit_active_theme_file();
    let studio = app.settings.theme_studio_mut().unwrap();
    let id = studio.draft.id.clone();
    let initial = studio.source_editor.text().to_owned();
    studio.source_editor.set_text("name = [");
    studio.source_dirty = true;
    app.theme_studio_save();
    let studio = app.settings.theme_studio().unwrap();
    assert!(studio.source_error.is_some() && studio.source_dirty);
    assert!(!root.join(&id).exists());
    app.theme_studio_reset();
    let studio = app.settings.theme_studio_mut().unwrap();
    assert_eq!(studio.source_editor.text(), initial);
    let edited = format!(
        "# keep this comment\n{}",
        initial.replacen(&studio.draft.accent, "#8B320F", 1)
    );
    studio.source_editor.set_text(&edited);
    studio.source_dirty = true;
    assert!(app.theme_studio_apply_source());
    assert_eq!(app.palette.accent, plinth_theme::Rgba::hex(0x8B320F));
    app.theme_studio_set_polarity(true);
    assert!(app.palette.dark);
    assert_eq!(
        app.settings.theme_studio().unwrap().source_editor.text(),
        edited
    );
    app.theme_studio_save();
    assert!(app.settings.theme_studio().is_none());
    assert_eq!(app.theme.active.meta.id, id);
    assert_eq!(app.configured_theme(true), Some(id.as_str()));
    assert_eq!(app.palette.accent, plinth_theme::Rgba::hex(0x8B320F));
    let path = root.join(&id).join("theme.toml");
    assert_eq!(app.active_theme_source_path(), Some(path.clone()));
    app.set_accent_color(Some("#227733".into()));
    app.settings_open_menu(Setting::Desktop(DesktopSetting::ResetTheme));
    assert!(!app.can_reset_theme());
    assert_eq!(app.palette.accent, original);
    assert_eq!(app.theme.active.meta.id, plinth_theme::DEFAULT_THEME_ID);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), edited);
    app.edit_active_theme_file();
    assert_ne!(app.settings.theme_studio().unwrap().draft.id, id);
    let studio = app.settings.theme_studio_mut().unwrap();
    studio.source_editor.set_text(&initial);
    studio.source_dirty = true;
    app.theme_studio_save();
    assert!(app.settings.theme_studio().unwrap().source_error.is_some());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), edited);
}

#[test]
fn exported_theme_is_a_standalone_snapshot_for_both_appearances() {
    use crate::app::{DesktopPick, Pick};
    let dir = empty_folder("theme-export");
    let mut app = blank_app(true);
    app.store.config_path = Some(dir.join("config.json"));
    app.theme.registry.scan(&dir.join("installed"));
    app.apply_theme(ThemeChoice::Dark);
    let draft = app.active_theme_draft();
    let toml = draft.to_toml();
    let pick = Pick::Desktop(DesktopPick::ExportTheme(toml.clone().into()));
    let path = dir.join("theme.toml");
    app.on_picked(pick.clone(), None);
    assert!(!path.exists());
    app.config.dark_theme = Some("plinth.github".to_owned());
    app.apply_theme(ThemeChoice::Dark);
    app.on_picked(pick, Some(path.clone()));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), toml);
    app.finish_theme_export(&path, "must not overwrite");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), toml);
    app.install_theme_file(&path);
    for dark in [true, false] {
        assert_eq!(app.configured_theme(dark), Some(draft.id.as_str()));
        let variant = app.theme.active.variant(dark).unwrap();
        let original = if dark {
            plinth_theme::PLINTH_NIGHT
        } else {
            plinth_theme::PLINTH_DAY
        };
        assert_eq!(variant.palette.accent, original.accent);
        assert_eq!(variant.palette.editor_bg, original.editor_bg);
        assert_eq!(variant.palette.text, original.text);
    }
}

#[test]
fn theme_builder_link_carries_the_active_theme_and_mode_only_in_the_fragment() {
    use base64ct::{Base64UrlUnpadded, Encoding};
    let mut app = blank_app(false);
    app.config.dark_theme = Some("plinth.github".into());
    app.set_accent_color(Some("#8B320F".into()));
    for (choice, dark) in [(ThemeChoice::Light, false), (ThemeChoice::Dark, true)] {
        app.apply_theme(choice);
        let url = app.theme_builder_url().unwrap();
        let (address, encoded) = url.split_once("#from=plinth&t=z.").unwrap();
        assert_eq!(
            address,
            format!(
                "https://plinthwrite.com/theme-builder?lang={}",
                plinth_i18n::locale().tag()
            )
        );
        let bytes = Base64UrlUnpadded::decode_vec(encoded).unwrap();
        let raw = miniz_oxide::inflate::decompress_to_vec(&bytes).unwrap();
        let data: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        assert_eq!(data["d"], u8::from(dark));
        let toml = data["t"].as_str().unwrap();
        let draft = plinth_theme::ThemeDraft::from_toml(toml, dark).unwrap();
        assert!(draft.is_adaptive());
        assert_eq!(draft.dark, dark);
        assert_eq!(draft.accent, "#8B320F");
        assert_eq!(draft.accent_fill.as_deref(), Some("#8B320F"));
        assert_eq!(draft.selection.as_deref(), Some("#8B320F3D"));
        assert!(!toml.contains("[elements.wikilink]"));
        let (theme, diagnostics) = draft.resolve().unwrap();
        assert_eq!(theme, app.active_theme_draft().resolve().unwrap().0);
        assert!(diagnostics.passed(), "{:?}", diagnostics.errors);
        if let Some(dir) = std::env::var_os("PLINTH_SNAPSHOT_DIR") {
            let dir = PathBuf::from(dir);
            std::fs::create_dir_all(&dir).unwrap();
            let mode = if dark { "dark" } else { "light" };
            std::fs::write(dir.join(format!("builder-{mode}.txt")), url).unwrap();
        }
    }
}

#[test]
fn v2_ui_size_follows_preview_and_yields_to_the_user_setting() {
    let mut app = blank_app(false);
    let initial = app.fonts;
    let source = r##"
schema_version = 2
id = "test.ui-size"
name = "UI size"
version = "1.0.0"
color_scheme = "light"
[palette]
frame = "#ECEEE9"
card = "#FFFFFF"
text = "#252725"
text_muted = "#535950"
accent = "#29614A"
[typography.ui]
size = 16
[border]
width = 2
style = "bevel_sunken"
[components.sidebar]
border_width = 0
"##;
    let preview = plinth_theme::parse_manifest(source)
        .and_then(plinth_theme::resolve_theme)
        .unwrap();
    app.adopt_theme_preview(Some(std::sync::Arc::new(preview)));
    assert_eq!(
        (app.fonts.ui, app.fonts.ui_small, app.fonts.initials),
        (16.0, 15.0, 13.0)
    );
    assert_eq!(app.fonts.code, initial.code);
    assert_eq!(app.fonts.terminal, initial.terminal);
    assert_eq!(app.palette.card_border_width, 2.0);
    assert_eq!(app.theme.active.layout.sidebar_border_width, Some(0.0));
    assert_eq!(
        app.palette.surface_border_style,
        plinth_theme::BorderStyle::BevelSunken
    );
    app.config.ui_size = Some(12.5);
    app.apply_font_sizes();
    assert_eq!(app.fonts.ui, 12.5);
    app.config.ui_size = None;
    app.apply_font_sizes();
    assert_eq!(app.fonts.ui, 16.0);
    app.adopt_theme_preview(None);
    assert_eq!(app.fonts, initial);
}

#[test]
fn theme_dropdown_is_stable_under_stationary_pointer() {
    for standalone in [true, false] {
        let mut app = blank_app(false);
        app.config.ui_animations = Some(false);
        app.open_settings_page(Some(SettingsPage::Appearance));
        app.settings.standalone = standalone;
        paint(&mut app);
        let at = settings_point(&app, SettingsPart::Action(Setting::LightTheme));
        app.on_mouse_move(at.0, at.1);
        app.on_mouse_down(winit::event::MouseButton::Left);
        paint_once(&mut app);
        let first = app
            .frame
            .renderer
            .as_ref()
            .unwrap()
            .image()
            .unwrap()
            .pixels
            .to_vec();
        app.on_mouse_up(winit::event::MouseButton::Left);
        app.on_mouse_move(at.0, at.1);
        paint_once(&mut app);
        let second = &app.frame.renderer.as_ref().unwrap().image().unwrap().pixels;
        assert!(app.popup().is_some());
        assert_eq!(
            first
                .iter()
                .zip(second.iter())
                .filter(|(a, b)| a != b)
                .count(),
            0
        );
    }
}
