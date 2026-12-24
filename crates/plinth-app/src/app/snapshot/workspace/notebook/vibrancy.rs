//! 离屏窗口没有 WindowServer，直接设置成功启用后的状态，验证实际绘制和布局。

use super::*;
use crate::macos::SidebarVibrancy;
use plinth_render::Color;

fn pixel(app: &App, x: f32, y: f32) -> u32 {
    let renderer = app.frame.renderer.as_ref().unwrap();
    let image = renderer.image().unwrap();
    let scale = renderer.scale_factor();
    image.pixels[(y * scale) as usize * image.width as usize + (x * scale) as usize]
}

#[test]
fn scrolling_fades_rows_without_painting_bands_on_sidebar_glass() {
    let root = sample_folder("sidebar-glass").join("沿岸观察");
    std::fs::create_dir_all(&root).unwrap();
    for i in 0..60 {
        std::fs::write(root.join(format!("{i:02} 海岸线观察.md")), "").unwrap();
    }
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.config.ui_animations = Some(false);
    app.open_path(&root);
    app.set_sidebar(true);
    app.config.ui_sidebar_vibrancy = Some(true);
    app.window.vibrancy = SidebarVibrancy::Simulated;
    app.panels.tree.scroll = 180.0;

    for transparency in [60, 100] {
        app.config.ui_sidebar_transparency = Some(transparency);
        paint_once(&mut app);
        let tree = app.layout.tree;
        let metrics = app.tree_rows().view.metrics();
        assert!(metrics.offset > 0.0 && metrics.offset < metrics.max_offset());
        // 左侧留白没有文字或选中背景，渐隐区域应与中段的预乘像素完全一致。
        let x = tree.x + 3.0;
        let glass = pixel(&app, x, tree.y + tree.h / 2.0);
        assert!(glass >> 24 < 255);
        for y in [tree.y + 1.0, tree.bottom() - 1.0] {
            assert_eq!(pixel(&app, x, y), glass);
        }
    }
}

#[test]
fn vibrancy_card_replaces_previous_pixels_even_with_translucent_theme() {
    let (mut app, root) = note_app("vibrancy-card");
    app.open_path(&root.join("薄荷.md"));
    app.set_preview_mode(plinth_editor::PreviewMode::Source);
    app.set_sidebar(true);
    app.panels.sidebar.motion = None;
    let mut base = app.palette.base;
    base.editor_bg = Color::hex(0xffffff).alpha(0.5);
    app.palette =
        crate::theme::Palette::resolve(base, app.theme_variant(), &app.theme.active.layout);
    app.config.ui_sidebar_vibrancy = Some(true);
    app.window.vibrancy = SidebarVibrancy::Simulated;

    let draw = |app: &mut App, previous: Color| {
        app.frame.renderer.as_mut().unwrap().draw(|frame| {
            frame.rect(frame.bounds(), previous);
        });
        paint_once(app);
        assert!(app.wants_sidebar_vibrancy());
        assert!(pixel(app, 2.0, 200.0) >> 24 < 255);
        let card = app.layout.card;
        pixel(app, card.x + card.w / 2.0, card.y + card.h / 2.0)
    };
    let on_black = draw(&mut app, Color::hex(0));
    let on_white = draw(&mut app, Color::hex(0xffffff));
    assert_eq!(on_black, on_white);
    assert_eq!(on_black >> 24, 255);
    for (value, alpha) in [(20, 204), (80, 51), (100, 0)] {
        app.config.ui_sidebar_transparency = Some(value);
        assert_eq!(draw(&mut app, Color::hex(0)), on_white);
        assert_eq!(pixel(&app, 2.0, 200.0) >> 24, alpha);
    }
}

#[test]
fn vibrancy_follows_exposed_frame_and_keeps_tab_tint_in_focus_mode() {
    let (mut app, root) = note_app("vibrancy-focus");
    app.open_path(&root.join("薄荷.md"));
    app.set_sidebar(false);
    app.panels.sidebar.motion = None;
    app.relayout();
    assert_eq!(app.layout.card, app.layout.window);
    assert!(!app.wants_sidebar_vibrancy());

    app.open_file_with(
        &root.join("Recipes/茶.md"),
        crate::app::workspace::OpenTabOptions::NEW_TAB,
    );
    app.set_preview_mode(plinth_editor::PreviewMode::Source);
    app.config.ui_tab_style = Some(plinth_config::TabStyle::Joined);
    app.config.ui_sidebar_vibrancy = Some(true);
    app.window.vibrancy = SidebarVibrancy::Simulated;
    app.pointer.mouse = (600.0, 300.0);
    paint_once(&mut app);
    assert!(app.tab_strip_shown() && app.wants_sidebar_vibrancy());
    let normal = pixel(&app, 850.0, 2.0);
    let tint = view::sidebar_vibrancy_tint(&app);
    assert_eq!(normal >> 24, (tint.a * 255.0).round() as u32);

    app.config.markdown_focus = Some(plinth_config::FocusMode::Paragraph);
    paint_once(&mut app);
    assert!(app.focus_chrome_dimmed());
    assert_eq!(pixel(&app, 850.0, 2.0), normal);

    app.config.ui_tab_style = Some(plinth_config::TabStyle::Pill);
    app.relayout();
    assert!(!app.wants_sidebar_vibrancy());
}

#[test]
fn reduce_transparency_overrides_vibrancy_without_changing_preference() {
    let (mut app, _) = note_app("vibrancy-accessibility");
    app.set_sidebar(true);
    app.panels.sidebar.motion = None;
    app.relayout();
    let setting = Setting::SidebarVibrancy;
    assert!(!app.wants_sidebar_vibrancy());
    for preference in [None, Some(true), Some(false)] {
        app.config.ui_sidebar_vibrancy = preference;
        app.window.reduce_transparency = true;
        assert!(app.setting_dimmed(setting));
        assert!(!app.switch_on(setting));
        assert!(!app.wants_sidebar_vibrancy());
        app.settings_toggle(setting);
        assert_eq!(app.config.ui_sidebar_vibrancy, preference);
        app.window.reduce_transparency = false;
        assert_eq!(app.wants_sidebar_vibrancy(), preference == Some(true));
    }
    app.config.ui_sidebar_vibrancy = Some(true);
    app.window.occluded = true;
    assert!(!app.wants_sidebar_vibrancy());
    app.window.occluded = false;
    app.settings.standalone = true;
    assert!(app.wants_sidebar_vibrancy());
    app.window.reduce_transparency = true;
    assert!(!app.wants_sidebar_vibrancy());
}
