//! 写作预览应只操作示例，所有输入路径共用布局和焦点状态。

use super::*;
use winit::keyboard::{Key, KeyLocation, ModifiersState, NamedKey, NativeKeyCode, PhysicalKey};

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

fn show(app: &mut App, setting: Setting) {
    let layout = app.settings_layout();
    app.settings.scroll =
        (layout.row(setting).unwrap().row.y - layout.body.y + app.settings.scroll - 86.0)
            .clamp(0.0, layout.max_scroll());
    click_part(app, SettingsPart::Preview(setting));
    let layout = app.settings_layout();
    let panel = layout.preview(setting).unwrap();
    let row = layout.row(setting).unwrap();
    assert!(row.preview.unwrap().right() < row.control.x);
    assert_eq!(panel.intersect(layout.card), panel);
    assert_eq!(panel.intersect(row.row).h, 0.0);
    assert_eq!(app.settings.preview.as_ref().unwrap().setting, setting);
}

#[test]
fn writing_preview_follows_the_hovered_row_without_making_it_clickable() {
    let mut app = blank_app(false);
    app.settings.standalone = true;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(800.0, 618.0, SCALE);
    app.relayout();
    app.open_settings_page(Some(SettingsPage::Editor));
    let pair = Setting::MarkdownAutoPair;
    let tab = Setting::MarkdownTabEscape;
    app.settings_scroll_setting_into_view(tab);
    let layout = app.settings_layout();
    let description = |s| {
        let row = layout.row(s).unwrap().row;
        (row.x + 28.0, row.bottom() - 18.0)
    };
    // 比较播放图标所在区域，确认按钮确实从画面消失，同时保留布局位置。
    let icon = |app: &App, s| {
        let rect = layout.row(s).unwrap().preview.unwrap();
        let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
        let x = ((rect.x + 4.0) * SCALE) as usize;
        let y = ((rect.y + 4.0) * SCALE) as usize;
        let size = (16.0 * SCALE) as usize;
        image
            .pixels
            .chunks_exact(image.width as usize)
            .skip(y)
            .take(size)
            .flat_map(|line| &line[x..x + size])
            .copied()
            .collect::<Vec<_>>()
    };
    app.cursor_left();
    shoot(&mut app, "writing-preview-idle");
    let idle = icon(&app, pair);
    assert!(idle.iter().all(|pixel| *pixel == idle[0]));
    assert_eq!(icon(&app, tab), idle);
    for (target, other) in [(pair, tab), (tab, pair)] {
        let (x, y) = description(target);
        assert_eq!(app.settings_part_at(x, y), None);
        app.frame.dirty = false;
        app.on_mouse_move(x, y);
        assert!(app.frame.dirty);
        paint_once(&mut app);
        assert_ne!(icon(&app, target), idle);
        assert_eq!(icon(&app, other), idle);
        assert!(app.settings.preview.is_none());
    }
    shoot(&mut app, "writing-preview-hover");
    app.frame.dirty = false;
    app.cursor_left();
    assert!(app.frame.dirty);
    paint_once(&mut app);
    assert_eq!(icon(&app, tab), idle);
    click_part(&mut app, SettingsPart::Preview(tab));
    let (x, y) = settings_point(&app, SettingsPart::PreviewBody);
    app.on_mouse_move(x, y);
    paint_once(&mut app);
    assert_ne!(icon(&app, tab), idle);
}

#[test]
fn writing_preview_autoplays_every_example_without_editing_settings() {
    let save = std::env::var_os("PLINTH_SNAPSHOT_DIR").is_some_and(|dir| !dir.is_empty());
    for dark in [false, true] {
        let mut app = blank_app(dark);
        app.settings.standalone = true;
        app.frame
            .renderer
            .as_mut()
            .unwrap()
            .resize_offscreen(800.0, 618.0, SCALE);
        app.relayout();
        app.open_settings_page(Some(SettingsPage::Editor));
        let before = app.config.clone();
        let theme = if dark { "dark" } else { "light" };
        for (page, count) in [(SettingsPage::Editor, 15), (SettingsPage::Markdown, 10)] {
            app.settings_show_page(page);
            let layout = app.settings_layout();
            let examples: Vec<_> = layout
                .rows
                .iter()
                .filter(|r| r.preview.is_some())
                .map(|r| r.setting)
                .collect();
            assert_eq!(examples.len(), count);
            assert!(layout.status_preview.is_none());
            for setting in examples {
                show(&mut app, setting);
                let at = match setting {
                    Setting::MarkdownAutoPair => 1800,
                    Setting::MarkdownTabEscape => 1010,
                    Setting::AutoSpaceCjk => 2250,
                    Setting::CjkShortcuts => 2580,
                    Setting::MarkdownSmartQuotes | Setting::AutoPairCjk | Setting::CornerQuotes => {
                        1640
                    }
                    Setting::MarkdownSmartDashes | Setting::MarkdownTextReplacements => 1900,
                    Setting::MarkdownFocus | Setting::MarkdownTypewriter => 3160,
                    _ => 2470,
                };
                let preview = app.settings.preview.as_mut().unwrap();
                preview.fixed_ms = Some(at);
                if save {
                    shoot(&mut app, &format!("writing-{setting:?}-{theme}"));
                } else {
                    paint_once(&mut app);
                }
                let preview = app.settings.preview.as_ref().unwrap();
                if let crate::app::settings::preview::Scene::Markdown(sample) = &preview.scene {
                    let block = &sample.layout.as_ref().unwrap().block;
                    assert!(!block.items().is_empty(), "{setting:?}");
                    assert!(
                        block.height <= layout.preview(setting).unwrap().h - 20.0,
                        "{setting:?} {}",
                        block.height
                    );
                }
                assert!(app.hits.selection_tools.is_empty());
                click_part(&mut app, SettingsPart::PreviewBody);
                assert!(app.settings.preview.is_some());
                click_part(&mut app, SettingsPart::Preview(setting));
                assert!(app.settings.preview.is_none());
            }
        }
        assert_eq!(app.config, before);
        assert!(app.editor.active().is_none());
        app.settings_show_page(SettingsPage::Appearance);
        assert!(app.settings_layout().status_preview.is_some());
    }
}

#[test]
fn writing_preview_search_keyboard_and_dismissal_do_not_activate_the_row() {
    let mut app = blank_app(false);
    app.open_settings();
    let setting = Setting::MarkdownTabEscape;
    app.settings.search.set_text(setting.label());
    app.settings_search_changed();
    app.settings_enter_results();
    let before = app.switch_on(setting);
    press(&mut app, NamedKey::Tab);
    assert!(app.settings.preview_focus);
    press(&mut app, NamedKey::Enter);
    assert!(app.settings.preview.is_some());
    app.config.ui_animations = Some(true);
    let now = web_time::Instant::now();
    let due = app.writing_preview_tick(now).unwrap();
    assert!(due > now);
    assert_eq!(app.writing_preview_tick(now), Some(due));
    assert!(app.writing_preview_tick(due).unwrap() > due);
    app.config.ui_animations = Some(false);
    assert_eq!(app.writing_preview_tick(due), None);
    press(&mut app, NamedKey::Escape);
    assert!(app.settings.open && app.settings.preview.is_none() && app.settings.preview_focus);
    app.config.ui_animations = Some(true);
    assert_eq!(app.writing_preview_tick(due), None);
    assert_eq!(app.settings.search.text(), setting.label());
    click_part(&mut app, SettingsPart::Preview(setting));
    assert!(app.settings.preview.is_some());
    click_part(&mut app, SettingsPart::Switch(setting));
    assert!(app.settings.preview.is_none());
    assert_eq!(app.switch_on(setting), before);
    click_part(&mut app, SettingsPart::Preview(setting));
    app.settings_scroll_by(-60.0);
    assert!(app.settings.preview.is_none());
    click_part(&mut app, SettingsPart::Preview(setting));
    app.close_settings();
    assert!(app.settings.preview.is_none());
}

#[test]
fn writing_preview_uses_group_order_only_when_both_sides_fit() {
    use Setting::*;
    let mut app = blank_app(false);
    app.settings.standalone = true;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(800.0, 618.0, SCALE);
    app.relayout();
    app.open_settings_page(Some(SettingsPage::Editor));

    // 多行分组中，首项和中间项优先向上，末项优先向下。
    let layout = app.settings_layout();
    app.settings.scroll = layout.row(MarkdownSmartQuotes).unwrap().row.y - layout.body.y - 150.0;
    for (setting, down) in [
        (MarkdownSmartQuotes, false),
        (MarkdownSmartDashes, false),
        (MarkdownTextReplacements, true),
    ] {
        click_part(&mut app, SettingsPart::Preview(setting));
        let layout = app.settings_layout();
        let row = layout.row(setting).unwrap().row;
        let panel = layout.preview(setting).unwrap();
        assert!(row.y - layout.body.y >= panel.h + 17.0);
        assert!(layout.body.bottom() - row.bottom() >= panel.h + 17.0);
        assert_eq!(panel.y > row.bottom(), down, "{setting:?}");
        assert_eq!(panel.intersect(row).h, 0.0);
        assert_eq!(
            app.settings_part_at(panel.x + 30.0, panel.y + 20.0),
            Some(SettingsPart::PreviewBody)
        );
        shoot(&mut app, &format!("writing-position-{setting:?}"));
        press(&mut app, NamedKey::Escape);
    }

    // 可用高度扣掉间距和安全边距后，刚好能放下时不翻转，少一个像素时翻转。
    let layout = app.settings_layout();
    let h = layout.body.h;
    let row_h = layout.row(MarkdownTabEscape).unwrap().row.h;
    let space = 82.0 + 9.0 + 8.0;
    for (setting, offset, down) in [
        (MarkdownAutoPair, space, false),
        (MarkdownAutoPair, space - 1.0, true),
        (MarkdownTabEscape, h - row_h - space, true),
        (MarkdownTabEscape, h - row_h - space + 1.0, false),
        // 打字机模式后还有一个无预览的普通设置，且其浮层比输入演示高。
        (MarkdownTypewriter, 200.0, false),
        (MarkdownTypewriter, 150.0, true),
    ] {
        let layout = app.settings_layout();
        app.settings.scroll += layout.row(setting).unwrap().row.y - layout.body.y - offset;
        let layout = app.settings_layout();
        let panel = layout.preview(setting).unwrap();
        let row = layout.row(setting).unwrap().row;
        assert_eq!(panel.y > row.bottom(), down, "{setting:?} at {offset}");
        assert_eq!(panel.intersect(row).h, 0.0);
        assert_eq!(panel.intersect(layout.body), panel);
    }
}

#[test]
fn writing_preview_flips_in_a_short_window_and_preserves_keyboard_order() {
    let mut app = blank_app(false);
    app.settings.standalone = true;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(625.0, 520.0, SCALE);
    app.relayout();
    app.open_settings_page(Some(SettingsPage::Editor));
    let tab = Setting::MarkdownTabEscape;
    let pair = Setting::MarkdownAutoPair;
    let layout = app.settings_layout();
    app.settings.scroll = (layout.row(tab).unwrap().row.bottom() - layout.body.bottom() + 20.0)
        .clamp(0.0, layout.max_scroll());
    click_part(&mut app, SettingsPart::Preview(tab));
    let layout = app.settings_layout();
    let panel = layout.preview(tab).unwrap();
    assert!(panel.bottom() < layout.row(tab).unwrap().row.y);
    assert_eq!(panel.intersect(layout.card), panel);
    shoot(&mut app, "writing-short-window");
    press(&mut app, NamedKey::Escape);
    app.pointer.modifiers = ModifiersState::SHIFT;
    press(&mut app, NamedKey::Shift);
    press(&mut app, NamedKey::Tab);
    assert_eq!(app.settings.selected, tab);
    assert!(!app.settings.preview_focus);
    press(&mut app, NamedKey::Tab);
    assert_eq!(app.settings.selected, pair);
    assert!(app.settings.preview_focus);
    app.pointer.modifiers = ModifiersState::empty();
    press(&mut app, NamedKey::Tab);
    assert_eq!(app.settings.selected, tab);
    assert!(!app.settings.preview_focus);
    show(&mut app, tab);
    click_part(&mut app, SettingsPart::Preview(pair));
    assert_eq!(app.settings.preview.as_ref().unwrap().setting, pair);
    assert!(app.settings.preview.is_some());
    press(&mut app, NamedKey::Escape);
    show(&mut app, Setting::MarkdownFocus);
    shoot(&mut app, "writing-narrow-focus");
    let config = app.config.clone();
    press(&mut app, NamedKey::ArrowDown);
    assert!(app.settings.preview.is_some());
    press(&mut app, NamedKey::Escape);
    press(&mut app, NamedKey::ArrowRight);
    assert!(app.settings.preview_focus);
    assert_eq!(app.config, config);
}
