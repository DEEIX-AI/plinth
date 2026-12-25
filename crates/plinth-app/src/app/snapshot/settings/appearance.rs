//! 外观设置的测试：窗口毛玻璃、字体校验与字号切换异常回归。

use super::*;
use crate::layout::TickSliderParts;
use plinth_theme::font_catalog::FontTag;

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
fn settings_font_name_is_checked_and_can_be_abandoned() {
    let dir = search_folder("settings-font");
    let mut app = app_with(&dir, false);
    app.open_settings();
    app.settings_start_editing(Setting::EditorFont);
    assert_eq!(app.focus, Focus::Setting);

    app.edit_field(|f| {
        f.select_all();
        f.insert("绝对不存在的字体 ZZZ")
    });
    app.settings_commit_field();

    // 字体找不到：按 ↩ 提交时停留在输入框并显示错误，配置退回原值。
    assert!(app.settings.editing.is_some());
    assert_eq!(
        app.settings.error,
        Some((
            Setting::EditorFont,
            "未安装字体「绝对不存在的字体 ZZZ」".to_owned()
        ))
    );

    // 字体列表中逐个检查，写明第一个找不到的字体（第一项是系统中已安装的任一字族）。
    if let Some(family) = plinth_render::installed_fonts().first() {
        let list = format!("{}, 绝对不存在的字体 ZZZ, 另一个 YYY", family.name);
        app.edit_field(|f| {
            f.select_all();
            f.insert(&list)
        });
        app.settings_commit_field();
        assert!(app.settings.editing.is_some());
        assert_eq!(
            app.settings.error.as_ref().map(|e| e.1.as_str()),
            Some("未安装字体「绝对不存在的字体 ZZZ」")
        );
    }

    // 找得到但画不出字形的字体（例如字形只放在 `hvgl` 表中）同样不能提交：渲染层会静默改用
    // 默认字体，界面字体设成这种字体时所有文字都是空白。
    let font = dir.join("hvgl.ttf");
    let mut data = vec![0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    data.extend(b"hvgl");
    data.extend([0, 0, 0, 0, 0, 0, 0, 28, 0, 0, 0, 0]);
    std::fs::write(&font, data).unwrap();
    let path = font.to_string_lossy().into_owned();
    app.edit_field(|f| {
        f.select_all();
        f.insert(&path)
    });
    app.settings_commit_field();
    assert!(app.settings.editing.is_some());
    assert_eq!(
        app.settings.error,
        Some((
            Setting::EditorFont,
            format!("不支持字体「{path}」的字形格式")
        ))
    );

    // 配置中原本就是用不了的字体（例如手动改了配置文件）：打开设置时外观页的「代码字体 · 英文」
    // 立即写明原因；编辑器页已移除重复的源码字体项，不再报错。
    app.settings_cancel_field();
    app.close_settings();
    app.config.editor_font = Some(path.clone());
    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    assert!(matches!(
        &app.settings.error,
        Some((Setting::QuickFont(crate::layout::QuickFont::CodeLatin), _))
    ));
    app.settings_show_page(SettingsPage::Editor);
    assert_eq!(app.settings.error, None);
    app.close_settings();
    app.config.editor_font = None;
    app.open_settings();
    app.settings_start_editing(Setting::EditorFont);
    app.edit_field(|f| {
        f.select_all();
        f.insert("绝对不存在的字体 ZZZ")
    });

    // Esc 只放弃本次输入，浮层保持打开，焦点回到浮层。
    app.settings_cancel_field();
    assert!(app.settings.open);
    assert!(app.settings.editing.is_none());
    assert_eq!(app.focus, Focus::Settings);
    assert_eq!(app.config.editor_font, None);

    // 输入到一半就关闭浮层：不完整的名称不保留在配置中。
    app.settings_start_editing(Setting::EditorFont);
    app.edit_field(|f| {
        f.select_all();
        f.insert("JetB")
    });
    assert_eq!(app.config.editor_font.as_deref(), Some("JetB"));
    app.close_settings();
    assert_eq!(app.config.editor_font, None);
    assert_eq!(app.focus, Focus::Editor);

    // 再次打开：从第一页的顶部开始。
    app.open_settings();
    assert_eq!(app.settings.selected, Setting::Language);
    assert_eq!(app.settings_layout().page, SettingsPage::General);
    assert_eq!(app.settings.scroll, 0.0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn adaptive_mix_survives_studio_edits_source_roundtrip_and_installation() {
    use crate::app::settings::theme_studio::{ThemeStudioField, ThemeStudioTab};

    let dir = search_folder("adaptive-studio");
    let mut app = app_with(&dir, false);
    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    app.settings.theme_mixer.seed = 3_u64.wrapping_sub(0x9E37_79B9_7F4A_7C15);
    app.shuffle_theme_mix();
    app.set_theme_choice(ThemeChoice::Dark);
    let preview = app.theme.preview.clone().unwrap();
    let day = preview.variant(false).unwrap();
    app.open_theme_studio();
    assert!(app.settings.theme_studio().unwrap().draft.dark);
    app.theme_studio_set_tab(ThemeStudioTab::Interface);
    for key in [
        "primary_hover",
        "primary_pressed",
        "text_on_accent",
        "hover_text",
        "tab_hover",
        "sidebar_hover",
    ] {
        let index = plinth_theme::CHROME_KEYS
            .iter()
            .position(|k| *k == key)
            .unwrap();
        let field = ThemeStudioField::Chrome(index);
        let state = app.settings.theme_studio().unwrap();
        let effective = state.field_effective(field, &preview);
        assert!(plinth_theme::parse_color_literal(&effective).is_some());
        app.theme_studio_toggle_picker(field);
        app.theme_studio_picker_apply_swatch(0);
        app.theme_studio_close_picker();
        assert!(
            app.settings
                .theme_studio()
                .unwrap()
                .draft
                .chrome
                .contains_key(key)
        );
        if key == "text_on_accent" {
            // 同色按钮和字色不应绕过可读性校验，清除覆盖后恢复自动推导。
            let studio = app.settings.theme_studio().unwrap();
            assert!(
                studio
                    .diagnostics_errors
                    .iter()
                    .any(|e| e.contains("text_on_accent"))
            );
            app.theme_studio_clear_field(field);
            assert!(
                app.settings
                    .theme_studio()
                    .unwrap()
                    .diagnostics_errors
                    .is_empty()
            );
        }
    }
    app.theme_studio_set_polarity(false);
    app.theme_studio_set_tab(ThemeStudioTab::Source);
    assert!(app.theme_studio_apply_source());
    let draft = &app.settings.theme_studio().unwrap().draft;
    assert!(draft.is_adaptive());
    assert!(!draft.chrome.contains_key("primary_hover"));
    assert_eq!(draft.resolve().unwrap().0.variant(false).unwrap(), day);
    let id = draft.id.clone();
    let source = draft.to_toml();
    let root = dir.join("test-themes");
    crate::theme::install::from_toml(&id, &source, &root).unwrap();
    let (theme, report) = plinth_theme::load_dir(&root.join(&id));
    assert!(report.passed(), "{:?}", report.errors);
    let saved = theme.unwrap();
    let draft = draft.clone();
    assert!(app.theme.registry.scan(&root).is_empty());
    app.clear_theme_preview();
    app.activate_saved_draft(&id, &draft);
    assert_eq!(app.configured_theme(false), Some(id.as_str()));
    assert_eq!(app.configured_theme(true), Some(id.as_str()));
    assert_eq!(app.theme.active.meta.id, id);
    assert_eq!(saved.layout, preview.layout);
    assert_eq!(saved.variant(false).unwrap(), day);
    // 旧随机主题仍可原地编辑，重新导出不再写搜索布局开关。
    assert!(!source.contains("compact_search"));
    for value in [true, false] {
        let legacy = source.replace(
            "[layout]\n",
            &format!("[layout]\ncompact_search = {value}\n"),
        );
        assert_ne!(legacy, source);
        std::fs::write(root.join(&id).join("theme.toml"), legacy).unwrap();
        assert!(app.theme.registry.scan(&root).is_empty());
        assert_eq!(
            app.theme
                .registry
                .saved_draft(&id, false)
                .unwrap()
                .to_toml(),
            source
        );
    }
    assert!(
        saved
            .variant(true)
            .unwrap()
            .palette
            .interaction
            .primary_hover
            .is_some()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn theme_studio_layers_locks_presets_field_sync_and_source_roundtrip() {
    let dir = search_folder("theme-studio-roundtrip");
    let mut app = app_with(&dir, false);
    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    app.open_theme_studio();

    // 锁定 Surface 层后重随：底色保持不变，再单层重随 Accent。
    let initial_card = app.settings.theme_studio().unwrap().draft.card.clone();
    let initial_frame = app.settings.theme_studio().unwrap().draft.frame.clone();
    app.theme_studio_toggle_lock(plinth_theme::ThemeDimension::Surface);
    app.theme_studio_shuffle();
    assert_eq!(
        app.settings.theme_studio().unwrap().draft.card,
        initial_card
    );
    assert_eq!(
        app.settings.theme_studio().unwrap().draft.frame,
        initial_frame
    );
    let before_accent = app.settings.theme_studio().unwrap().draft.accent.clone();
    app.theme_studio_reroll_layer(plinth_theme::ThemeDimension::Accent);
    assert_ne!(
        app.settings.theme_studio().unwrap().draft.accent,
        before_accent
    );

    // 套用内置配色预设与排版风格预设。
    app.theme_studio_apply_builtin(1);
    let expected_card = plinth_theme::format_color(
        plinth_theme::builtin_themes()[1]
            .variant(false)
            .unwrap()
            .palette
            .editor_bg,
    );
    assert_eq!(
        app.settings.theme_studio().unwrap().draft.card,
        expected_card
    );
    app.theme_studio_apply_style(plinth_theme::StylePresetId::Technical);
    assert!(
        app.settings
            .theme_studio()
            .unwrap()
            .draft
            .content_width
            .is_some()
    );

    // 可视化输入框修改颜色并双向同步到 TOML 源码。
    use crate::app::settings::theme_studio::{ThemeStudioField, ThemeStudioTab};
    app.theme_studio_start_field(ThemeStudioField::PaletteAccent);
    assert_eq!(app.focus, Focus::ThemeStudioField);
    app.edit_field(|f| {
        f.select_all();
        f.insert("#2563EB");
        true
    });
    app.theme_studio_commit_field();
    assert_eq!(app.focus, Focus::Settings);
    assert_eq!(app.settings.theme_studio().unwrap().draft.accent, "#2563EB");
    assert!(
        app.settings
            .theme_studio()
            .unwrap()
            .source_editor
            .text()
            .contains("#2563EB")
    );

    // 直接在 TOML 源码编辑器中修改名称并应用回 Studio 草稿与实时预览。
    app.theme_studio_set_tab(ThemeStudioTab::Source);
    let current_name = app.settings.theme_studio().unwrap().draft.name.clone();
    let updated_toml = app
        .settings
        .theme_studio()
        .unwrap()
        .source_editor
        .text()
        .replacen(
            &format!("name = \"{current_name}\""),
            "name = \"Studio Edited\"",
            1,
        );
    app.settings
        .theme_studio_mut()
        .unwrap()
        .source_editor
        .set_text(&updated_toml);
    assert!(app.theme_studio_apply_source());
    assert_eq!(
        app.settings.theme_studio().unwrap().draft.name,
        "Studio Edited"
    );
    assert_eq!(
        app.settings
            .theme_studio()
            .unwrap()
            .preview_theme
            .as_ref()
            .unwrap()
            .meta
            .name,
        "Studio Edited"
    );
    paint(&mut app);

    // 交互式拾色器：打开 UI Token (`top_bar_bg`) 拾色器、拖动调色、切换语义变量与预设色卡。
    use crate::app::settings::theme_studio::StudioColorChannel;
    app.theme_studio_set_tab(ThemeStudioTab::Interface);
    app.theme_studio_toggle_picker(ThemeStudioField::Chrome(0));
    assert!(app.settings.theme_studio().unwrap().color_picker.is_some());
    paint(&mut app);
    let sv_rect = app
        .settings_layout()
        .theme_studio_layout
        .as_ref()
        .and_then(|s| s.picker_channel_rect(StudioColorChannel::Sv))
        .unwrap();
    app.theme_studio_picker_drag(
        StudioColorChannel::Sv,
        sv_rect,
        sv_rect.x + sv_rect.w * 0.75,
        sv_rect.y + sv_rect.h * 0.25,
    );
    app.theme_studio_picker_end_drag();
    let dragged_top_bar = app
        .settings
        .theme_studio()
        .unwrap()
        .draft
        .chrome
        .get("top_bar_bg")
        .cloned()
        .unwrap();
    assert!(dragged_top_bar.starts_with('#'));
    assert!(
        app.settings
            .theme_studio()
            .unwrap()
            .source_editor
            .text()
            .contains(&dragged_top_bar)
    );
    app.theme_studio_picker_apply_semantic(0);
    assert_eq!(
        app.settings
            .theme_studio()
            .unwrap()
            .draft
            .chrome
            .get("top_bar_bg")
            .map(String::as_str),
        Some("$frame")
    );
    app.theme_studio_picker_apply_swatch(0);
    assert_ne!(
        app.settings
            .theme_studio()
            .unwrap()
            .draft
            .chrome
            .get("top_bar_bg")
            .map(String::as_str),
        Some("$frame")
    );
    app.theme_studio_close_picker();

    // 从主题工作室字体槽位下钻至原生字体选择页并无损返回。
    app.theme_studio_set_tab(ThemeStudioTab::Typography);
    app.open_theme_studio_font_subpage(0);
    assert!(app.settings.font_subpage().is_some());
    paint(&mut app);
    if let Some(first_font) = plinth_render::installed_fonts()
        .iter()
        .position(|f| f.latin && plinth_theme::is_safe_font_family(&f.name))
    {
        let expected_font = plinth_render::installed_fonts()[first_font].name.clone();
        app.font_subpage_toggle_family(first_font);
        assert!(app.close_settings_subpage());
        let studio = app.settings.theme_studio().unwrap();
        assert!(studio.draft.ui_font.contains(&expected_font));
        assert!(studio.source_editor.text().contains(&expected_font));
    } else {
        assert!(app.close_settings_subpage());
        assert!(app.settings.theme_studio().is_some());
    }
    paint(&mut app);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn theme_studio_polarity_floating_picker_dismiss_and_input_consistency() {
    use crate::app::settings::theme_studio::{ThemeStudioField, ThemeStudioPart, ThemeStudioTab};
    use crate::layout::theme_studio::StudioRow;

    let maybe_shoot = |app: &mut App, name: &str| {
        if std::env::var_os("PLINTH_SNAPSHOT_DIR").is_some() {
            shoot(app, name);
        } else {
            paint(app);
        }
    };
    let mid = |r: Rect| (r.x + r.w * 0.5, r.y + r.h * 0.5);

    let dir = search_folder("theme-studio-ux");
    let mut app = app_with(&dir, false);
    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    app.open_theme_studio();
    maybe_shoot(&mut app, "01_recipes_light");

    // 1. 还原按钮在无修改时处于禁用态；顶部极性分段开关切换至深色后再点同段保持幂等。
    {
        let studio = app.settings.theme_studio().unwrap();
        assert!(!studio.draft.dark);
        assert_eq!(studio.draft, studio.baseline);
        let layout = app.settings_layout().theme_studio_layout.unwrap();
        let reset_btn = layout
            .action_buttons
            .iter()
            .find(|(part, ..)| *part == ThemeStudioPart::Reset)
            .unwrap();
        assert!(!reset_btn.4);
    }

    let dark_seg = app
        .settings_layout()
        .theme_studio_layout
        .unwrap()
        .polarity_rects[1]
        .1;
    click(&mut app, mid(dark_seg));
    assert!(app.settings.theme_studio().unwrap().draft.dark);
    maybe_shoot(&mut app, "02_recipes_dark");

    // 在深色下做一点改动，再重复点击当前激活的「深色」分段，应保持幂等不清空修改。
    app.theme_studio_start_field(ThemeStudioField::PaletteAccent);
    app.edit_field(|f| {
        f.select_all();
        f.insert("#7C3AED");
        true
    });
    app.theme_studio_commit_field();
    let dark_seg = app
        .settings_layout()
        .theme_studio_layout
        .unwrap()
        .polarity_rects[1]
        .1;
    click(&mut app, mid(dark_seg));
    assert_eq!(app.settings.theme_studio().unwrap().draft.accent, "#7C3AED");

    // 切回浅色后再切到色彩系统标签，对比输入未聚焦与聚焦态。
    let light_seg = app
        .settings_layout()
        .theme_studio_layout
        .unwrap()
        .polarity_rects[0]
        .1;
    click(&mut app, mid(light_seg));
    assert!(!app.settings.theme_studio().unwrap().draft.dark);

    app.theme_studio_set_tab(ThemeStudioTab::Colors);
    maybe_shoot(&mut app, "03_colors_unfocused");

    let field_rect = app
        .settings_layout()
        .theme_studio_layout
        .unwrap()
        .rows
        .iter()
        .find_map(|row| match row {
            StudioRow::ColorField {
                field: ThemeStudioField::PaletteAccent,
                field_rect,
                ..
            } => Some(*field_rect),
            _ => None,
        })
        .unwrap();
    click(&mut app, mid(field_rect));
    assert_eq!(app.focus, Focus::ThemeStudioField);
    maybe_shoot(&mut app, "04_colors_focused");
    app.theme_studio_cancel_field();

    // 2. 点击色块打开悬浮拾色器弹窗：不改变行高布局、内部空白不误关、Esc 仅关弹窗、点击外部关闭。
    let row_y_before: Vec<f32> = app
        .settings_layout()
        .theme_studio_layout
        .unwrap()
        .rows
        .iter()
        .filter_map(|r| match r {
            StudioRow::ColorField { row, .. } => Some(row.y),
            _ => None,
        })
        .collect();

    app.theme_studio_toggle_picker(ThemeStudioField::PaletteAccent);
    maybe_shoot(&mut app, "05_colors_picker_open");

    let ts_layout = app.settings_layout().theme_studio_layout.unwrap();
    let row_y_after: Vec<f32> = ts_layout
        .rows
        .iter()
        .filter_map(|r| match r {
            StudioRow::ColorField { row, .. } => Some(row.y),
            _ => None,
        })
        .collect();
    assert_eq!(row_y_before, row_y_after, "悬浮拾色器不应挤动下方列表行");

    let cp = ts_layout.color_picker.expect("悬浮拾色器已展开");
    assert!(
        ts_layout.full_body.contains(cp.card.x, cp.card.y)
            && cp.card.right() <= ts_layout.full_body.right()
            && cp.card.bottom() <= ts_layout.full_body.bottom()
    );
    // 点弹窗内空白边沿应留在弹窗内。
    click(&mut app, (cp.card.x + 4.0, cp.card.bottom() - 4.0));
    assert!(app.settings.theme_studio().unwrap().color_picker.is_some());

    // Esc 优先关闭悬浮拾色器，而不关闭主题工作室。
    {
        use crate::app::input::keyboard::KeyPress;
        use winit::event::ElementState;
        use winit::keyboard::{Key, KeyLocation, NamedKey, NativeKeyCode, PhysicalKey};
        let esc = KeyPress {
            state: ElementState::Pressed,
            logical_key: Key::Named(NamedKey::Escape),
            physical_key: PhysicalKey::Unidentified(NativeKeyCode::Unidentified),
            location: KeyLocation::Standard,
            text: None,
            repeat: false,
        };
        app.on_key_press(&esc, "", None);
    }
    assert!(app.settings.theme_studio().is_some());
    assert!(app.settings.theme_studio().unwrap().color_picker.is_none());

    // 再次打开后点空白处收起。
    app.theme_studio_toggle_picker(ThemeStudioField::PaletteAccent);
    paint(&mut app);
    let outside = (
        ts_layout.full_body.x + 10.0,
        ts_layout.scroll_body.bottom() - 8.0,
    );
    click(&mut app, outside);
    assert!(app.settings.theme_studio().is_some());
    assert!(app.settings.theme_studio().unwrap().color_picker.is_none());

    // 3. 界面 UI 标签 + 半透明 Token (`popup_border` / `Chrome(12)`) + 底部向上翻转弹窗 + 源码标签。
    app.theme_studio_set_tab(ThemeStudioTab::Interface);
    app.settings.scroll = 460.0;
    app.theme_studio_toggle_picker(ThemeStudioField::Chrome(12));
    maybe_shoot(&mut app, "06_interface_picker_bottom");
    assert!(
        app.settings_layout()
            .theme_studio_layout
            .unwrap()
            .color_picker
            .is_some(),
        "滚到底部的半透明 token 应成功弹出悬浮拾色器"
    );

    app.theme_studio_set_tab(ThemeStudioTab::Typography);
    maybe_shoot(&mut app, "08_typography_tab");

    app.theme_studio_set_tab(ThemeStudioTab::Elements);
    maybe_shoot(&mut app, "09_elements_tab");

    app.theme_studio_set_tab(ThemeStudioTab::Source);
    maybe_shoot(&mut app, "07_source_tab");

    assert!(app.close_theme_studio());
    assert!(app.settings.theme_studio().is_none());
    assert!(app.theme.preview.is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn appearance_typography_accent_and_font_picker_ux() {
    use crate::app::settings::FontFilter;

    let maybe_shoot = |app: &mut App, name: &str| {
        if std::env::var_os("PLINTH_SNAPSHOT_DIR").is_some() {
            shoot(app, name);
        } else {
            paint(app);
        }
    };
    let mid = |r: Rect| (r.x + r.w * 0.5, r.y + r.h * 0.5);

    let dir = search_folder("appearance-ux-v2");
    let mut app = app_with(&dir, false);
    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    // 确保主题预设使用清晰可见的强调色以检查强调色存在感与内联色点
    app.set_accent_color(Some("#3975B1".to_owned()));
    maybe_shoot(&mut app, "v2_01_appearance_light");

    // 1. 验证内容宽度分段控件：[窄 | 标准 | 宽 | 全宽] 与「排版」默认状态恢复按钮
    assert!(app.typography_is_default());
    assert_eq!(app.segmented_index(Setting::ContentWidth), 1);
    // 上方的主题设置因平台而异，按排版分组的实际位置滚动，让标题和控件都能点击。
    let layout = app.settings_layout();
    app.settings.scroll =
        (layout.typography_reset.unwrap().y - layout.body.y).clamp(0.0, layout.max_scroll());
    maybe_shoot(&mut app, "v2_01b_appearance_typography");
    {
        let layout = app.settings_layout();
        let parts = TickSliderParts::new(layout.row(Setting::ContentWidth).unwrap().control);
        let y = parts.track.y + parts.track.h / 2.0;
        click(&mut app, (parts.track.x, y));
        assert_eq!(
            app.config.markdown_text_width,
            Some(plinth_config::TextWidth::Narrow)
        );
        assert_eq!(
            app.markdown_content_width(),
            crate::app::preview::markdown::laid::NARROW_WIDTH
        );
        click(&mut app, (parts.track.x + parts.track.w / 3.0, y));
        assert_eq!(
            app.config.markdown_text_width,
            Some(plinth_config::TextWidth::Standard)
        );
    }

    // 2. 验证排版步进器：直接显示带空格单位数值（px/em），支持点击中间数字内联修改与最小/最大边界限制
    assert_eq!(app.setting_value(Setting::MarkdownFontSize).0, "15 px");
    assert_eq!(app.setting_value(Setting::LineHeight).0, "1.62");
    assert_eq!(app.setting_value(Setting::ParagraphSpacing).0, "0.72 em");
    assert_eq!(app.setting_value(Setting::LetterSpacing).0, "0 em");
    let value_rect = TickSliderParts::new(
        app.settings_layout()
            .row(Setting::MarkdownFontSize)
            .unwrap()
            .control,
    )
    .value;
    click(&mut app, mid(value_rect));
    assert_eq!(app.focus, Focus::Setting);
    assert!(matches!(
        &app.settings.editing,
        Some((Setting::MarkdownFontSize, _))
    ));
    maybe_shoot(&mut app, "v2_03_appearance_stepper_editing");

    app.edit_field(|f| {
        f.select_all();
        f.insert("99");
        true
    });
    app.settings_commit_field();
    assert_eq!(app.config.markdown_font_size, Some(28.0));
    assert!(app.setting_value(Setting::MarkdownFontSize).2);

    app.settings_start_editing(Setting::MarkdownFontSize);
    app.edit_field(|f| {
        f.select_all();
        f.insert("6px");
        true
    });
    app.settings_commit_field();
    assert_eq!(app.config.markdown_font_size, Some(12.0));
    assert!(app.setting_value(Setting::MarkdownFontSize).1);

    app.settings_adjust(Setting::MarkdownFontSize, true);
    assert_eq!(app.config.markdown_font_size, Some(13.0));
    app.settings_adjust(Setting::LineHeight, true);
    assert_eq!(app.setting_value(Setting::LineHeight).0, "1.72");
    assert!(!app.typography_is_default());
    maybe_shoot(&mut app, "v2_01c_appearance_typography_modified");

    // 点击「排版」右侧「恢复默认」后全部排版覆写清空并恢复默认。
    click_part(&mut app, SettingsPart::TypographyReset);
    assert!(app.typography_is_default());
    assert_eq!(app.setting_value(Setting::MarkdownFontSize).0, "15 px");
    assert_eq!(app.setting_value(Setting::LineHeight).0, "1.62");
    assert_eq!(app.segmented_index(Setting::ContentWidth), 1);

    // 深色模式 + 显式强调色外观预览
    app.settings.scroll = 0.0;
    app.set_theme_choice(ThemeChoice::Dark);
    app.set_accent_color(Some("#B45309".to_owned()));
    maybe_shoot(&mut app, "v2_02_appearance_dark");

    // 3. 字库的推荐、字形和字宽分别独立筛选。
    app.set_theme_choice(ThemeChoice::Light);
    app.set_accent_color(None);
    app.open_font_subpage(Setting::UiFont);
    maybe_shoot(&mut app, "v2_04_font_picker_all");

    app.font_subpage_set_filter(FontFilter::Recommended);
    assert!(!app.filtered_catalog_indices().is_empty());
    maybe_shoot(&mut app, "v2_05_font_picker_recommended");

    app.font_subpage_set_filter(FontFilter::All);
    app.font_subpage_set_filter(FontFilter::Serif);
    maybe_shoot(&mut app, "v2_06_font_picker_serif");

    app.font_subpage_set_filter(FontFilter::All);
    app.font_subpage_set_filter(FontFilter::Monospace);
    maybe_shoot(&mut app, "v2_07_font_picker_mono");

    let _ = std::fs::remove_dir_all(&dir);
}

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
fn settings_sidebar_neutral_for_every_adaptive_theme() {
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
        let mut baseline = None;
        for theme in plinth_theme::builtin_themes() {
            app.config.light_theme = Some(theme.meta.id.clone());
            app.config.dark_theme = app.config.light_theme.clone();
            app.apply_theme(choice);
            let name = theme.meta.id.trim_start_matches("plinth.");
            shoot(&mut app, &format!("settings-{name}-{mode}"));
            let nav = app.settings_layout().nav;
            let split = (nav.right() * SCALE).round() as usize;
            let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
            let pixels: Vec<_> = image
                .pixels
                .chunks_exact(image.width as usize)
                .flat_map(|row| row[..split].iter().copied())
                .collect();
            assert!(!pixels.is_empty());
            let reference = baseline.get_or_insert_with(|| pixels.clone());
            assert_eq!(pixels.len(), reference.len());
            assert_eq!(
                pixels
                    .iter()
                    .zip(reference.iter())
                    .filter(|(a, b)| a != b)
                    .count(),
                0,
                "{name}-{mode}"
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
    let source = include_str!("../../../../../plinth-theme/themes/pastel.toml")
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
fn settings_delete_saved_themes_without_selecting_them() {
    use crate::app::{AlertPart, PopupHit};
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
        let popup = app
            .overlays
            .context_menu
            .as_ref()
            .unwrap()
            .popup
            .as_ref()
            .unwrap();
        let r = popup.levels[0]
            .hits
            .rect_of(&PopupHit::RemoveTheme(idx))
            .unwrap();
        click(app, mid(r));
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
            .rect_of(&AlertPart::Button(1))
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
fn font_library_compact_panel_scrolls_without_moving_the_results() {
    let mut app = blank_app(false);
    app.config.ui_animations = Some(false);
    app.settings.standalone = true;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(660., 420., SCALE);
    app.relayout();
    app.open_settings_page(Some(SettingsPage::Appearance));
    app.open_font_subpage(Setting::BodyFont);
    assert!(app.settings_layout().header_is_beta());
    let layout = |app: &App| app.settings_layout().font_subpage_layout.unwrap();
    let initial = layout(&app);
    let rows = initial.catalog_rows;
    click_part(&mut app, SettingsPart::FontFilters);
    let before = layout(&app).panel.unwrap();
    assert!(before.max_scroll > 0.);
    app.settings_scroll_by(-1000.);
    let after = layout(&app).panel.unwrap();
    assert_eq!(after.offset, after.max_scroll);
    assert_eq!(initial.search, layout(&app).search);
    assert_eq!(initial.sample, layout(&app).sample);
    assert_eq!(before.done, after.done);
    assert_eq!(layout(&app).catalog_rows, rows);
    shoot(&mut app, "font-compact");
    click(&mut app, (after.done.x + 4., after.done.y + 4.));
    click_part(&mut app, SettingsPart::FontSample);
    assert_eq!(app.focus, Focus::FontSample);
    assert!(layout(&app).panel.is_none());
}

#[test]
fn font_library_long_priority_list_and_custom_sample_keep_independent_positions() {
    let mut app = blank_app(false);
    app.config.ui_animations = Some(false);
    app.settings.standalone = true;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(690., 520., SCALE);
    app.relayout();
    let fonts = plinth_render::installed_fonts();
    if fonts.len() < 10 {
        return;
    }
    app.config.markdown_body_font = Some(
        fonts
            .iter()
            .take(8)
            .map(|f| f.name.as_str())
            .collect::<Vec<_>>()
            .join(", "),
    );
    app.open_settings_page(Some(SettingsPage::Appearance));
    app.open_font_subpage(Setting::BodyFont);
    let layout = |app: &App| app.settings_layout().font_subpage_layout.unwrap();
    let first = layout(&app);
    assert_eq!(first.chain_rows.len(), 8);
    assert!(first.chain_max_scroll > 0.);
    let card = first.chain_card;
    let point = (card.x + 15., card.y + 12.);
    app.scroll_target_by(
        app.scroll_target_at(point.0, point.1),
        point,
        false,
        (0., -1000.),
    );
    let end = layout(&app);
    assert_eq!(end.chain_offset, first.chain_max_scroll);
    assert_eq!(end.catalog_rows, first.catalog_rows);
    assert_eq!(end.chain_rows.last().unwrap().row.bottom(), card.bottom());
    assert!(card.bottom() < end.sample.y);
    shoot(&mut app, "font-long");
    click_part(&mut app, SettingsPart::FontFilters);
    let panel = layout(&app).panel.unwrap();
    assert!(
        panel.rect.bottom() < first.filter_toggle.y || panel.rect.y > first.filter_toggle.bottom()
    );
    click_part(&mut app, SettingsPart::FontFilters);
    assert!(layout(&app).panel.is_none());
    app.settings_scroll_by(-480.);
    let top = |app: &App| {
        let layout = layout(app);
        layout
            .catalog_rows
            .iter()
            .find(|(_, r)| r.bottom() > layout.scroll_body.y)
            .unwrap()
            .0
    };
    let anchor = top(&app);
    click_part(&mut app, SettingsPart::FontSample);
    app.edit_field(|field| field.insert("Plinth"));
    assert_eq!(top(&app), anchor);
    click_part(&mut app, SettingsPart::FontSampleClear);
    assert_eq!(top(&app), anchor);
    assert_eq!(layout(&app).chain_offset, end.chain_offset);
    click_part(&mut app, SettingsPart::FontChainReset);
    assert!(layout(&app).chain_rows.is_empty());
    assert_eq!(layout(&app).chain_offset, 0.);
}

#[test]
fn font_library_filters_and_sample_are_independent_of_the_fallback_chain() {
    use crate::app::settings::{FontFacet, FontFilter, missing_count};
    use SettingsPart::{FontCatalogFilter as Filter, FontFacet as Facet};
    let mut app = blank_app(false);
    app.config.ui_animations = Some(false);
    app.settings.standalone = true;
    let side = crate::theme::SETTINGS_W;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(side, side, SCALE);
    app.open_settings_page(Some(SettingsPage::Appearance));
    app.open_font_subpage(Setting::UiFont);
    let original = app.active_font_chain();
    let fonts = plinth_render::installed_fonts();
    assert_eq!(app.filtered_catalog_indices().len(), fonts.len());
    shoot(&mut app, "font-library");
    let font_layout = |app: &App| app.settings_layout().font_subpage_layout.unwrap();
    let initial = font_layout(&app);
    use winit::keyboard::{Key, KeyLocation, NamedKey, NativeKeyCode, PhysicalKey};
    let press = |app: &mut App, key| {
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
    };
    if app.settings_scroll_area().1 > 0.0 {
        press(&mut app, NamedKey::ArrowDown);
        assert!(app.settings.scroll > 0.0);
        press(&mut app, NamedKey::ArrowUp);
        assert_eq!(app.settings.scroll, 0.0);
        press(&mut app, NamedKey::PageDown);
        assert!(app.settings.scroll > 0.0);
        let scrolled = font_layout(&app);
        assert_eq!(initial.search, scrolled.search);
        assert_eq!(initial.sample, scrolled.sample);
        assert_eq!(initial.filter_toggle, scrolled.filter_toggle);
        assert!(scrolled.catalog_rows[0].1.y < initial.catalog_rows[0].1.y);
        assert_eq!(
            scrolled.part_at(scrolled.filter_toggle.x + 4., scrolled.filter_toggle.y + 4.),
            Some(SettingsPart::FontFilters)
        );
        shoot(&mut app, "font-scrolled");
        press(&mut app, NamedKey::PageUp);
        assert_eq!(app.settings.scroll, 0.0);
    }
    press(&mut app, NamedKey::Tab);
    assert_eq!(app.focus, Focus::FontSearch);
    press(&mut app, NamedKey::Tab);
    assert_eq!(app.focus, Focus::FontSample);
    press(&mut app, NamedKey::Enter);
    assert_eq!(app.focus, Focus::Settings);
    assert!(initial.panel.is_none());
    click_part(&mut app, SettingsPart::FontFilters);
    let expanded = font_layout(&app);
    assert!(expanded.panel.is_some());
    let panel = expanded.panel.as_ref().unwrap();
    assert!(panel.rect.y > expanded.filter_toggle.bottom());
    assert!(panel.viewport.bottom() <= panel.done.y);
    assert!(initial.chain_rows.is_empty());
    assert!(
        initial.sample.bottom() < initial.search.y
            && initial.search.bottom() < initial.catalog_card.y
    );
    assert!(
        app.settings
            .font_subpage()
            .unwrap()
            .specimen()
            .contains("Plinth")
    );
    let charset = crate::app::settings::FontSubpageState::CHARSET.concat();
    assert!((' '..='~').all(|c| charset.contains(c)));
    assert_eq!(expanded.catalog_rows, initial.catalog_rows);
    assert_eq!(expanded.scroll_body, initial.scroll_body);
    shoot(&mut app, "font-languages");
    click_part(&mut app, Filter(FontFilter::Simplified));
    assert!(
        app.settings
            .font_subpage()
            .unwrap()
            .specimen()
            .contains("简")
    );
    click_part(&mut app, Filter(FontFilter::Serif));
    let subset = app.filtered_catalog_indices();
    assert!(
        subset
            .iter()
            .all(|&i| fonts[i].serif && fonts[i].covers('简'))
    );
    #[cfg(target_os = "macos")]
    assert!(!subset.is_empty());
    app.settings_scroll_by(-900.);
    click_part(&mut app, SettingsPart::FontSample);
    assert_eq!(app.focus, Focus::FontSample);
    let text = "山色有无中 · Chapter 01";
    app.edit_field(|field| field.insert(text));
    assert!(font_layout(&app).panel.is_none());
    shoot(&mut app, "font-custom");
    click_part(&mut app, SettingsPart::FontFilters);
    click_part(&mut app, Filter(FontFilter::Complete));
    let filtered = app.filtered_catalog_indices();
    assert_eq!(
        filtered,
        subset
            .into_iter()
            .filter(|&i| missing_count(&fonts[i], text) == 0)
            .collect::<Vec<_>>()
    );
    shoot(&mut app, "font-comparison");
    app.settings_scroll_by(900.);
    click_part(&mut app, Facet(FontFacet::Shape));
    let filters = &app.settings.font_subpage().unwrap().filters;
    assert!(!filters.active(FontFilter::Serif));
    assert!(filters.active(FontFilter::Simplified) && filters.active(FontFilter::Complete));
    press(&mut app, NamedKey::Escape);
    assert!(font_layout(&app).panel.is_none());
    assert_eq!(app.settings.font_subpage().unwrap().specimen(), text);
    click_part(&mut app, SettingsPart::FontFilters);
    click_part(&mut app, Filter(FontFilter::All));
    assert_eq!(app.settings.font_subpage().unwrap().specimen(), text);
    click_part(&mut app, SettingsPart::FontSampleClear);
    assert!(font_layout(&app).panel.is_none());
    assert!(app.settings.font_subpage().unwrap().show_charset());
    click_part(&mut app, SettingsPart::FontFilters);
    assert_eq!(app.filtered_catalog_indices().len(), fonts.len());
    click_part(&mut app, Filter(FontFilter::Tag(FontTag::Pixel)));
    let done = font_layout(&app).panel.unwrap().done;
    click(&mut app, (done.x + 5., done.y + 5.));
    assert!(font_layout(&app).panel.is_none());
    shoot(&mut app, "font-pixel");
    if let Some((_, row)) = font_layout(&app).catalog_rows.first() {
        app.on_mouse_move(row.x + 12., row.y + 15.);
        shoot(&mut app, "font-hover");
        assert_eq!(app.active_font_chain(), original);
    }
    let pixel = app.filtered_catalog_indices();
    for name in ["Zpix", "Silver", "Departure Mono"] {
        if let Some(i) = plinth_render::find_installed_family(name) {
            assert!(pixel.contains(&i));
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Some((_, row)) = font_layout(&app).catalog_rows.first() {
        right_click(&mut app, (row.x + 24.0, row.y + 12.0));
        let pixel_tag = MenuCommand::Desktop(
            crate::app::input::context_menu::DesktopMenuCommand::FontTag(FontTag::Pixel, true),
        );
        assert!(menu_commands(&app).contains(&(pixel_tag, true)));
        assert!(app.menu_checked(pixel_tag));
        press(&mut app, NamedKey::Escape);
        assert_eq!(app.active_font_chain(), original);
    }
    click_part(&mut app, SettingsPart::FontFilters);
    app.settings_scroll_by(-900.);
    click_part(&mut app, Filter(FontFilter::Complete));
    assert!(
        app.filtered_catalog_indices()
            .iter()
            .all(|i| pixel.contains(i))
    );
    shoot(&mut app, "font-pixel-covered");
    click_part(&mut app, Filter(FontFilter::All));
    click_part(&mut app, SettingsPart::FontCatalogSearch);
    app.edit_field(|field| field.insert("__no_such_family_39187__"));
    assert!(app.filtered_catalog_indices().is_empty());
    click_part(&mut app, SettingsPart::FontCatalogSearchClear);
    assert_eq!(app.active_font_chain(), original);
    assert!(app.close_font_subpage());
    for (setting, name) in [
        (Setting::BodyFont, "font-body"),
        (Setting::HeadingFont, "font-heading"),
    ] {
        app.open_font_subpage(setting);
        shoot(&mut app, name);
        assert!(app.close_font_subpage());
    }
    app.apply_theme(ThemeChoice::Dark);
    app.open_font_subpage(Setting::CodeFont);
    assert!(
        app.filtered_catalog_indices()
            .iter()
            .all(|&i| fonts[i].monospace)
    );
    click_part(&mut app, SettingsPart::FontFilters);
    app.settings_scroll_by(-900.);
    click_part(&mut app, Filter(FontFilter::Recommended));
    app.settings_scroll_by(900.);
    click_part(&mut app, Filter(FontFilter::Tag(FontTag::Code)));
    shoot(&mut app, "font-panel-dark");
    let header = font_layout(&app).chain_header;
    click(&mut app, (header.x + 8., header.y - 2.));
    assert!(font_layout(&app).panel.is_none());
    shoot(&mut app, "font-code");
    if let Some((_, row)) = font_layout(&app)
        .catalog_rows
        .iter()
        .find(|(idx, r)| fonts[*idx].matches_name("Departure Mono") && r.y + 12. < side)
    {
        app.on_mouse_move(row.x + 10., row.y + 10.);
        shoot(&mut app, "font-code-hover");
        assert!(app.active_font_chain().is_empty());
    }
    let indices = app.filtered_catalog_indices();
    if let Some(&idx) = indices.first() {
        click_part(&mut app, SettingsPart::FontCatalogRow(idx));
        let selected = font_layout(&app);
        assert_eq!(selected.chain_rows.len(), 1);
        assert!(
            selected.chain_card.bottom() < selected.sample.y && !selected.catalog_rows.is_empty()
        );
        shoot(&mut app, "font-selected");
        if let Some(&second) = indices.get(1) {
            click_part(&mut app, SettingsPart::FontCatalogRow(second));
            assert_eq!(app.active_font_chain_position(&fonts[second].name), Some(0));
            assert_eq!(app.active_font_chain_position(&fonts[idx].name), Some(1));
            let from = settings_point(&app, SettingsPart::FontChainDrag(0));
            let to = settings_point(&app, SettingsPart::FontChainDrag(1));
            let order = app.active_font_chain();
            for cancel in [true, false] {
                app.on_mouse_move(from.0, from.1);
                app.on_mouse_down(MouseButton::Left);
                app.on_mouse_move(to.0, to.1);
                assert_eq!(app.active_font_chain(), order);
                if cancel {
                    press(&mut app, NamedKey::Escape);
                } else {
                    shoot(&mut app, "font-reorder");
                }
                app.on_mouse_up(MouseButton::Left);
                assert!(app.font_chain_drag().is_none());
                if cancel {
                    assert_eq!(app.active_font_chain(), order);
                }
            }
            assert_eq!(app.active_font_chain_position(&fonts[idx].name), Some(0));
            assert_eq!(app.active_font_chain_position(&fonts[second].name), Some(1));
            shoot(&mut app, "font-chain");
            click_part(&mut app, SettingsPart::FontChainRemove(1));
        }
        click_part(&mut app, SettingsPart::FontChainRemove(0));
        assert!(font_layout(&app).chain_rows.is_empty());
        assert!(app.active_font_chain().is_empty());
    }
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn font_library_online_is_browsable_offline() {
    use crate::app::settings::{FontFilter, FontTab};
    use crate::font_library::{Failure, PACKAGES, Status};
    let mut app = blank_app(false);
    app.config.ui_animations = Some(false);
    app.settings.standalone = true;
    let side = crate::theme::SETTINGS_W;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(side, side, SCALE);
    app.open_settings_page(Some(SettingsPage::Appearance));
    app.open_font_subpage(Setting::UiFont);
    let original = app.active_font_chain();
    click_part(&mut app, SettingsPart::FontFilters);
    click_part(&mut app, SettingsPart::FontTab(FontTab::Online));
    let rows = app.filtered_catalog_indices();
    assert_eq!(rows.len(), PACKAGES.len());
    let layout = app.settings_layout().font_subpage_layout.unwrap();
    let panel = layout.panel.as_ref().unwrap();
    for tab in FontTab::ALL {
        let part = SettingsPart::FontTab(tab);
        let r = panel.chips.iter().find(|(p, _)| *p == part).unwrap().1;
        assert!(r.x > panel.rect.x && r.right() < panel.rect.right());
        assert_eq!(layout.part_at(r.x + 4., r.y + 4.), Some(part));
    }
    click_part(&mut app, SettingsPart::FontFilters);
    let layout = app.settings_layout().font_subpage_layout.unwrap();
    let (first, row) = layout.catalog_rows[0];
    let b = crate::layout::FontSubpageLayout::package_button(row);
    assert_eq!(
        layout.part_at(b.x + 5., b.y + 5.),
        Some(SettingsPart::FontPackageAction(first))
    );
    shoot(&mut app, "font-online");
    {
        let mut library = app.link.shared.font_library.borrow_mut();
        library.transfers.insert(rows[0], Status::Progress(46));
        library
            .transfers
            .insert(rows[1], Status::Failed(Failure::Network));
    }
    shoot(&mut app, "font-online-progress");
    app.font_subpage_set_filter(FontFilter::Tag(FontTag::Pixel));
    let (expected_pixel, expected_pixel_mono) = {
        let sub = app.settings.font_subpage().unwrap();
        let mut total = 0;
        let mut mono = 0;
        for (i, pkg) in PACKAGES.iter().enumerate() {
            if sub
                .online_tags(i)
                .any(|t| t == FontFilter::Tag(FontTag::Pixel))
            {
                total += 1;
                if pkg.tags.contains(&FontFilter::Monospace) {
                    mono += 1;
                }
            }
        }
        (total, mono)
    };
    assert!(expected_pixel >= 2);
    assert!(expected_pixel_mono >= 1);
    assert_eq!(app.filtered_catalog_indices().len(), expected_pixel);
    app.font_subpage_set_filter(FontFilter::Monospace);
    assert_eq!(app.filtered_catalog_indices().len(), expected_pixel_mono);
    app.font_subpage_set_filter(FontFilter::All);
    assert_eq!(app.settings.font_subpage().unwrap().tab, FontTab::Local);
    app.font_switch_tab(FontTab::Online);
    app.settings
        .font_subpage_mut()
        .unwrap()
        .search
        .set_text("更纱黑体");
    let matches = app.filtered_catalog_indices();
    assert!(
        matches
            .iter()
            .any(|&idx| PACKAGES[idx].family == "Sarasa Mono SC")
    );
    app.font_subpage_submit_custom();
    assert_eq!(app.active_font_chain(), original);
    click_part(&mut app, SettingsPart::FontFilters);
    click_part(&mut app, SettingsPart::FontTab(FontTab::Downloaded));
    assert_eq!(
        app.settings.font_subpage().unwrap().search.text(),
        "更纱黑体"
    );
    click_part(&mut app, SettingsPart::FontCatalogSearchClear);
    assert!(
        app.settings_layout()
            .font_subpage_layout
            .unwrap()
            .panel
            .is_none()
    );
    assert!(app.filtered_catalog_indices().is_empty());
    shoot(&mut app, "font-downloaded-empty");
    let layout = app.settings_layout().font_subpage_layout.unwrap();
    assert!(layout.empty_library);
    let browse = layout.browse.unwrap();
    assert_eq!(
        layout.part_at(browse.x + 2., browse.y + 2.),
        Some(SettingsPart::FontTab(FontTab::Online))
    );
    click_part(&mut app, SettingsPart::FontFilters);
    let layout = app.settings_layout().font_subpage_layout.unwrap();
    let panel = layout.panel.as_ref().unwrap();
    assert_eq!(
        layout.part_at(panel.import.x + 2., panel.import.y + 2.),
        Some(SettingsPart::FontImport)
    );
    click_part(&mut app, SettingsPart::FontTab(FontTab::Online));
    assert_eq!(app.filtered_catalog_indices(), rows);
    click_part(&mut app, SettingsPart::FontTab(FontTab::Local));
    assert_eq!(
        app.filtered_catalog_indices().len(),
        plinth_render::installed_fonts().len()
    );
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
    click_part(settings, SettingsPart::Segment(Setting::EditorSurface, 1));
    click_part(settings, SettingsPart::Segment(Setting::SidebarSurface, 2));
    shoot(settings, "settings-surfaces");
    plinth.settle_for_test();
    for config in [&plinth.app(main).config, &Config::load_from(&path).0] {
        assert_eq!(config.ui_editor_surface, Some(Flat));
        assert_eq!(config.ui_sidebar_surface, Some(Card));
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
    let legacy = root.join("acme.legacy");
    std::fs::create_dir_all(legacy.join("templates")).unwrap();
    std::fs::write(
        legacy.join("plinth-extension.toml"),
        r#"schema_version = 1
id = "acme.legacy"
version = "1.0.0"
name = "Legacy"
author = "Plinth"
description = "Old template pack"
[contributes]
templates = "templates"
"#,
    )
    .unwrap();
    std::fs::write(legacy.join("templates/one.md"), "# Markdown").unwrap();
    let bad = root.join("bad");
    std::fs::create_dir_all(&bad).unwrap();
    std::fs::write(bad.join("plugin.json"), "{").unwrap();
    settings.config.experimental_extensions = Some(true);
    settings.extensions.scan_dir(&root);
    settings.settings_show_page(SettingsPage::Appearance);
    assert_eq!(settings.extensions.entries.len(), 3);
    assert!(
        settings
            .extensions
            .entries
            .iter()
            .any(|e| e.id == "bad" && !e.is_valid())
    );
    assert!(
        settings
            .extensions
            .entries
            .iter()
            .any(|e| e.id == "acme.legacy" && e.is_valid())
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
fn m3_chrome_tokens_and_backdrop_image_decode_and_paint() {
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
schema_version = 1
id = "example.m3"
name = "M3 Test"
version = "1.0.0"
color_scheme = "light"

[layout]
control_radius = 3
tab_radius = 5
popup_radius = 15
selection_radius = 1
density = "spacious"
status_height = 36
card_shadow = "elevated"
card_border_width = 0.0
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
fn m4_declarative_theme_option_groups_render_toggle_select_and_persist() {
    let source = r##"
schema_version = 1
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

#[test]
fn typography_tick_sliders_drag_snap_and_render() {
    let mut app = blank_app(false);
    app.settings.standalone = true;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(720.0, 618.0, SCALE);
    app.relayout();
    app.open_settings_page(Some(SettingsPage::Appearance));
    app.settings.toggle_nav_expanded(SettingsPage::Appearance);

    let layout = app.settings_layout();
    let typ_idx = layout
        .nav_sections
        .iter()
        .position(|(p, _, title, _)| *p == SettingsPage::Appearance && title.contains("排版"))
        .unwrap();
    click_part(
        &mut app,
        SettingsPart::NavSection(SettingsPage::Appearance, typ_idx),
    );

    // 所有 6 个排版刻度滑杆应具有统一加长控件宽度（>= 300px）与对齐轨道，且无描述文字。
    let sliders = [
        Setting::MarkdownFontSize,
        Setting::LineHeight,
        Setting::ParagraphSpacing,
        Setting::FirstLineIndent,
        Setting::LetterSpacing,
        Setting::ContentWidth,
    ];
    let after = app.settings_layout();
    let first_control = after.row(sliders[0]).unwrap().control;
    assert!(
        first_control.w >= 300.0,
        "expected longer slider control width, got {}",
        first_control.w
    );
    for &setting in &sliders {
        assert_eq!(setting.control(), SettingControl::Slider);
        assert_eq!(
            setting.description(false),
            None,
            "{setting:?} should have no description"
        );
        let c = after.row(setting).unwrap().control;
        assert_eq!(c.w, first_control.w);
        assert_eq!(c.x, first_control.x);
    }
    assert_eq!(Setting::TextDirection.description(false), None);
    assert_eq!(Setting::MarkdownLineNumbers.description(false), None);
    assert!(
        after
            .row(Setting::ParagraphSpacing)
            .unwrap()
            .preview
            .is_none()
    );
    assert!(after.row(Setting::ContentWidth).unwrap().preview.is_none());
    assert!(
        after
            .row(Setting::FirstLineIndent)
            .unwrap()
            .preview
            .is_some()
    );

    // 拖动「正文字号」到约 50% 位置：拖拽中实时递增 config_rev，吸附整数刻度，松手后持久化。
    let rev_before = app.store.config_rev;
    let font_parts = TickSliderParts::new(after.row(Setting::MarkdownFontSize).unwrap().control);
    let mid_x = font_parts.track.x + font_parts.track.w * 0.5;
    let mid_y = font_parts.track.y + font_parts.track.h * 0.5;
    app.on_mouse_move(mid_x, mid_y);
    app.on_mouse_down(winit::event::MouseButton::Left);
    assert!(app.store.config_rev > rev_before);
    assert_eq!(app.config.markdown_font_size, Some(20.0));
    assert!(matches!(
        app.pointer.drag,
        crate::app::Drag::Settings(SettingsDrag::Slider {
            setting: Setting::MarkdownFontSize,
            dirty: true,
            ..
        })
    ));
    // 在同一刻度内微移不应再次递增 config_rev。
    let rev_mid = app.store.config_rev;
    app.on_mouse_move(mid_x + 1.0, mid_y);
    assert_eq!(app.store.config_rev, rev_mid);
    app.on_mouse_up(winit::event::MouseButton::Left);
    assert_eq!(app.pointer.drag, crate::app::Drag::None);

    // 拖动「字间距」到最左端（负值区间），验证负向填充与边界吸附。
    let ls_parts = TickSliderParts::new(after.row(Setting::LetterSpacing).unwrap().control);
    let ls_y = ls_parts.track.y + ls_parts.track.h * 0.5;
    app.on_mouse_move(ls_parts.track.x, ls_y);
    app.on_mouse_down(winit::event::MouseButton::Left);
    assert_eq!(app.config.markdown_letter_spacing, Some(-0.05));
    app.on_mouse_up(winit::event::MouseButton::Left);

    // 「段落首行缩进」默认 0 显示「关闭」，键盘步进 +1 字符。
    assert_eq!(app.markdown_first_line_indent(), 0);
    app.settings_adjust(Setting::FirstLineIndent, true);
    assert_eq!(app.config.markdown_first_line_indent, Some(1));
    assert_eq!(
        app.slider_label(Setting::FirstLineIndent),
        crate::layout::first_line_indent_label(1)
    );

    // 拖动「内容宽度」到「宽」（第 2 档）和「全宽」（第 3 档）。
    let cw_parts = TickSliderParts::new(after.row(Setting::ContentWidth).unwrap().control);
    let cw_y = cw_parts.track.y + cw_parts.track.h * 0.5;
    app.on_mouse_move(cw_parts.track.x + cw_parts.track.w * (2.0 / 3.0), cw_y);
    app.on_mouse_down(winit::event::MouseButton::Left);
    assert_eq!(
        app.config.markdown_text_width,
        Some(plinth_config::TextWidth::Wide)
    );
    app.on_mouse_up(winit::event::MouseButton::Left);
    app.on_mouse_move(cw_parts.track.right(), cw_y);
    app.on_mouse_down(winit::event::MouseButton::Left);
    assert_eq!(
        app.config.markdown_text_width,
        Some(plinth_config::TextWidth::Full)
    );
    app.on_mouse_up(winit::event::MouseButton::Left);

    // 设置一组贴近 Bear 示例观感的值后输出亮暗双模式截图。
    app.config.markdown_font_size = Some(18.0);
    app.config.markdown_line_height = Some(1.6);
    app.config.markdown_paragraph_spacing = Some(0.6);
    app.config.markdown_first_line_indent = Some(2);
    app.config.markdown_letter_spacing = Some(0.06);
    app.config.markdown_text_width = Some(plinth_config::TextWidth::Wide);
    shoot(&mut app, "bear-typography-light");

    app.set_theme_choice(ThemeChoice::Dark);
    app.config.markdown_first_line_indent = None;
    app.config.markdown_letter_spacing = Some(-0.03);
    app.config.markdown_text_width = Some(plinth_config::TextWidth::Standard);
    shoot(&mut app, "bear-typography-dark");
}

#[test]
fn typography_slider_drag_handles_right_click_standalone_bounds_and_spacing_step() {
    let mut app = blank_app(false);
    app.settings.standalone = true;
    app.open_settings_page(Some(SettingsPage::Appearance));
    if let Some(row) = app.settings_layout().row(Setting::MarkdownFontSize) {
        let body = app.settings_layout().body;
        app.settings.scroll = (row.row.y - body.y - 40.0).max(0.0);
    }
    let layout = app.settings_layout();
    let font_parts = TickSliderParts::new(layout.row(Setting::MarkdownFontSize).unwrap().control);
    let mid_x = font_parts.track.x + font_parts.track.w * 0.5;
    let mid_y = font_parts.track.y + font_parts.track.h * 0.5;

    // 左键开始拖拽后，右键抬起不应清除拖拽状态或提前丢失待提交标记。
    app.on_mouse_move(mid_x, mid_y);
    app.on_mouse_down(winit::event::MouseButton::Left);
    assert_eq!(app.config.markdown_font_size, Some(20.0));
    app.on_mouse_up(winit::event::MouseButton::Right);
    assert!(matches!(
        app.pointer.drag,
        crate::app::Drag::Settings(SettingsDrag::Slider {
            setting: Setting::MarkdownFontSize,
            dirty: true,
            ..
        })
    ));

    // 独立设置窗口移出窗口边界（!under_cursor）仍应持续更新滑杆到最大值。
    app.window_cursor_moved(font_parts.track.right() + 120.0, mid_y, false);
    assert_eq!(app.config.markdown_font_size, Some(28.0));

    // 左键抬起正常提交并清空拖拽状态。
    app.on_mouse_up(winit::event::MouseButton::Left);
    assert_eq!(app.pointer.drag, crate::app::Drag::None);

    // 段落间距滑杆步长与键盘步进统一为 0.1 em，可精确吸附 0.5 em。
    let ps_spec = Setting::ParagraphSpacing.slider_spec().unwrap();
    assert!((ps_spec.step - 0.1).abs() < 1e-6);
    assert!((ps_spec.snap(0.5 / 3.0) - 0.5).abs() < 1e-4);
    app.config.markdown_paragraph_spacing = Some(0.4);
    app.settings_adjust(Setting::ParagraphSpacing, true);
    assert_eq!(app.config.markdown_paragraph_spacing, Some(0.5));
}

#[test]
fn english_typography_slider_reserves_full_label_and_preview_width() {
    let mut app = blank_app(false);
    app.open_settings_page(Some(SettingsPage::Appearance));
    let expected = "First-line indent";
    let label = Setting::FirstLineIndent.label();
    let label_w = app.frame.renderer.as_ref().unwrap().measure_faux(
        plinth_render::FontKind::Ui,
        crate::layout::settings::MEDIUM,
        app.fonts.ui,
        expected,
    );
    let layout = app.settings_layout_with(&mut |style, size, text| {
        let measured = if text == label { expected } else { text };
        app.frame.renderer.as_ref().unwrap().measure_faux(
            plinth_render::FontKind::Ui,
            style,
            size,
            measured,
        )
    });
    let row = layout.row(Setting::FirstLineIndent).unwrap();
    let preview = row.preview.expect("FirstLineIndent keeps its preview icon");
    assert!(
        row.text.w >= label_w + preview.w + 8.0,
        "expected text width ({}) >= label ({}) + preview ({}) + gap",
        row.text.w,
        label_w,
        preview.w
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
schema_version = 1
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
fn appearance_quick_font_groups_and_hidden_legacy_rows() {
    use crate::layout::QuickFont;
    use plinth_i18n::t;
    let mut app = blank_app(false);
    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    let layout = app.settings_layout();
    for slot in QuickFont::ALL {
        assert!(
            layout.row(Setting::QuickFont(slot)).is_some(),
            "missing QuickFont row: {slot:?}"
        );
    }
    assert!(layout.row(Setting::HeadingFont).is_none());
    assert!(layout.row(Setting::UiFont).is_none());
    assert!(layout.row(Setting::BodyFont).is_none());
    assert!(layout.row(Setting::CodeFont).is_none());
    for title in [
        t!("settings-ui-font"),
        t!("settings-body-font"),
        t!("settings-code-font"),
    ] {
        assert!(
            layout.headings.iter().any(|h| h.title == title),
            "missing font group heading: {title}"
        );
    }
    // 截图供人工检查外观页三组字体布局。
    if let Some(row) = layout.row(Setting::QuickFont(QuickFont::UiLatin)) {
        app.settings.scroll = (row.row.y - 110.0).max(0.0);
    }
    shoot(&mut app, "appearance-fonts-light");

    app.settings_show_page(SettingsPage::Editor);
    assert!(app.settings_layout().row(Setting::EditorFont).is_none());
}

#[test]
fn quick_font_picker_lists_recommendations_filters_and_opens_subpage() {
    use crate::app::{MenuTarget, PopupHit, PopupRow};
    use crate::layout::QuickFont;
    use plinth_i18n::t;

    let mut app = blank_app(false);
    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    let body_latin = Setting::QuickFont(QuickFont::BodyLatin);
    if let Some(row) = app.settings_layout().row(body_latin) {
        app.settings.scroll = (row.row.y - 110.0).max(0.0);
    }
    let anchor = app
        .settings_layout()
        .row(body_latin)
        .map(|r| (r.control.right(), r.control.bottom() + 4.0))
        .unwrap_or((500.0, 260.0));
    app.open_context_menu(MenuTarget::Font(body_latin), anchor);

    {
        let popup = app.popup().expect("quick font popup open");
        assert!(popup.picker_style);
        assert!(popup.footer_action.is_some());
        let rows = &popup.levels[0].rows;
        assert!(rows.iter().any(|r| matches!(r, PopupRow::Heading(_))));
        assert!(
            rows.iter().any(|r| matches!(
                r,
                PopupRow::Item { label, .. }
                    if label.detail.as_deref().is_some_and(|d| d.starts_with('↓'))
            )),
            "expected at least one downloadable recommendation with size detail"
        );
        assert!(
            rows.iter().any(
                |r| matches!(r, PopupRow::Heading(h) if h == t!("settings-font-installed-other"))
            ),
            "expected other installed fonts group heading"
        );
    }

    // 搜索时应跨推荐与本机字体过滤，且不残留分组标题。
    if let Some(popup) = app
        .overlays
        .context_menu
        .as_mut()
        .and_then(|m| m.popup.as_mut())
    {
        popup.set_query("Inter".to_owned());
    }
    {
        let rows = &app.popup().unwrap().levels[0].rows;
        assert!(
            !rows.iter().any(|r| matches!(r, PopupRow::Heading(_))),
            "search results must not leave orphan headings"
        );
        assert!(
            rows.iter().any(|r| matches!(
                r,
                PopupRow::Item { label, .. } if label.title.to_lowercase().contains("inter")
            )),
            "expected Inter in search results"
        );
    }
    if let Some(popup) = app
        .overlays
        .context_menu
        .as_mut()
        .and_then(|m| m.popup.as_mut())
    {
        popup.set_query(String::new());
    }
    shoot(&mut app, "appearance-fonts-picker");
    let footer = app
        .popup()
        .and_then(|p| p.levels[0].hits.rect_of(&PopupHit::FooterAction))
        .expect("footer action hit rect");
    app.pointer.mouse = (footer.x + 8.0, footer.y + 8.0);
    app.popup_mouse_down(winit::event::MouseButton::Left);
    assert!(app.popup().is_none());
    assert!(
        app.settings
            .font_subpage()
            .is_some_and(|s| s.setting == Setting::BodyFont)
    );
    assert_eq!(app.settings_layout().page, SettingsPage::Appearance);
}

#[test]
fn body_font_override_falls_back_heading_and_base_chain_clears_overrides() {
    let mut app = blank_app(false);
    let mut theme = (*app.theme.active).clone();
    theme.fonts.heading = vec!["Georgia".to_owned()];
    theme.fonts.heading_cjk = vec!["Songti SC".to_owned()];
    app.theme.active = std::sync::Arc::new(theme);

    let baseline = app.font_specs();
    assert!(!baseline[4].is_empty(), "theme heading should stay active");
    assert!(
        !baseline[7].is_empty(),
        "theme heading_cjk should stay active"
    );

    let Some(family) = plinth_render::installed_fonts()
        .first()
        .map(|f| f.name.clone())
    else {
        return;
    };
    app.config.markdown_latin_font = Some(family.clone());
    app.config.markdown_cjk_font = Some(family.clone());
    let overridden = app.font_specs();
    assert!(
        overridden[4].is_empty(),
        "heading should fall back to body when body latin font is overridden"
    );
    assert!(
        overridden[7].is_empty(),
        "heading_cjk should clear when body cjk font is overridden"
    );

    // 单独在主题/配置层设置 markdown.headingFont 时仍保留标题覆盖粒度。
    app.config.markdown_heading_font = Some(family.clone());
    let explicit_heading = app.font_specs();
    assert!(!explicit_heading[4].is_empty());

    // 在字体子页应用主链时应清空对应的 latin/cjk 快捷覆盖。
    app.apply_font_chain(Setting::BodyFont, vec![family])
        .expect("apply body font chain");
    assert_eq!(app.config.markdown_latin_font, None);
    assert_eq!(app.config.markdown_cjk_font, None);
}
