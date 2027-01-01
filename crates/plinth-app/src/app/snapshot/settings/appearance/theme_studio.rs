//! 主题工坊与自适应配色的测试。

use super::*;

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
        "tree_selected_bg",
        "tree_selected_text",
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

    // 3. 将半透明浮层边框色滚到视口底部，检查向上翻转的拾色器。
    app.theme_studio_set_tab(ThemeStudioTab::Interface);
    let layout = app.settings_layout().theme_studio_layout.unwrap();
    let (field, row) = layout
        .rows
        .iter()
        .find_map(|item| match item {
            StudioRow::ColorField {
                field: ThemeStudioField::Chrome(i),
                row,
                ..
            } if plinth_theme::CHROME_KEYS[*i] == "popup_border" => {
                Some((ThemeStudioField::Chrome(*i), *row))
            }
            _ => None,
        })
        .unwrap();
    app.settings.scroll =
        (row.bottom() - layout.scroll_body.bottom() + 4.0).clamp(0.0, layout.max_scroll());
    app.theme_studio_toggle_picker(field);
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
fn invalid_studio_source_survives_tab_and_toolbar_actions_until_corrected() {
    use crate::app::settings::theme_studio::ThemeStudioTab;

    let dir = search_folder("studio-source-draft");
    let mut app = app_with(&dir, false);
    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    app.open_theme_studio();
    app.theme_studio_set_tab(ThemeStudioTab::Source);
    let studio = app.settings.theme_studio_mut().unwrap();
    let valid = studio.source_editor.text().to_owned();
    let dark = studio.draft.dark;
    let original = studio.draft.to_toml();
    let invalid = "name = [ # still editing";
    studio.source_editor.set_text(invalid);
    studio.source_dirty = true;

    app.theme_studio_set_tab(ThemeStudioTab::Interface);
    assert_eq!(
        app.settings.theme_studio().unwrap().tab,
        ThemeStudioTab::Source
    );
    app.theme_studio_set_polarity(!dark);
    app.theme_studio_shuffle();
    app.theme_studio_apply_builtin(1);
    let studio = app.settings.theme_studio_mut().unwrap();
    assert!(studio.source_dirty);
    assert!(studio.source_error.is_some());
    assert_eq!(studio.source_editor.text(), invalid);
    assert_eq!(studio.draft.to_toml(), original);

    let corrected = valid.replacen(
        &format!("name = \"{}\"", studio.draft.name),
        "name = \"Corrected\"",
        1,
    );
    studio.source_editor.set_text(&corrected);
    app.theme_studio_set_tab(ThemeStudioTab::Interface);
    let studio = app.settings.theme_studio().unwrap();
    assert_eq!(studio.tab, ThemeStudioTab::Interface);
    assert_eq!(studio.draft.name, "Corrected");
    assert!(!studio.source_dirty);
    assert!(studio.source_error.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn explicit_source_sync_can_discard_a_broken_studio_draft() {
    use crate::app::settings::theme_studio::ThemeStudioTab;

    let dir = search_folder("studio-discard-draft");
    let mut app = app_with(&dir, false);
    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    app.open_theme_studio();
    app.theme_studio_set_tab(ThemeStudioTab::Source);
    let studio = app.settings.theme_studio_mut().unwrap();
    let original = studio.source_editor.text().to_owned();
    studio.source_editor.set_text("name = [");
    studio.source_dirty = true;
    assert!(!app.theme_studio_apply_source());
    app.theme_studio_sync_source_from_draft();
    let studio = app.settings.theme_studio().unwrap();
    assert_eq!(studio.source_editor.text(), original);
    assert!(!studio.source_dirty);
    assert!(studio.source_error.is_none());
    app.theme_studio_set_tab(ThemeStudioTab::Colors);
    assert_eq!(
        app.settings.theme_studio().unwrap().tab,
        ThemeStudioTab::Colors
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn studio_edits_installs_and_reopens_a_v2_theme_without_expanding_inheritance() {
    use crate::app::settings::theme_studio::{ThemeStudioMetric, ThemeStudioTab};
    let dir = search_folder("studio-components");
    let mut app = app_with(&dir, false);
    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    app.open_theme_studio();
    app.theme_studio_set_tab(ThemeStudioTab::Source);
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../plinth-theme/testdata/test.shapes/theme.toml"
    ));
    let studio = app.settings.theme_studio_mut().unwrap();
    studio.source_editor.set_text(source);
    studio.source_dirty = true;
    app.theme_studio_set_tab(ThemeStudioTab::Interface);
    let preview = app.theme.preview.as_ref().unwrap();
    assert_eq!(preview.layout.control_radius, Some(0));
    assert_eq!(preview.layout.scrollbar_radius, Some(2));
    let studio = app.settings.theme_studio_mut().unwrap();
    studio.draft.code_block.radius = Some(32.);
    studio.draft.table.radius = Some(128.);
    app.theme_studio_step_metric(ThemeStudioMetric::CodeRadius, 1);
    app.theme_studio_step_metric(ThemeStudioMetric::TableRadius, 1);
    app.theme_studio_step_metric(ThemeStudioMetric::InlineCodeRadius, 1);
    let draft = &app.settings.theme_studio().unwrap().draft;
    let saved = draft.to_toml();
    let root = dir.join("test-themes");
    crate::theme::install::from_toml(&draft.id, &saved, &root).unwrap();
    assert!(app.theme.registry.scan(&root).is_empty());
    let reopened = app
        .theme
        .registry
        .saved_draft("test.shapes", false)
        .unwrap();
    assert_eq!(reopened.inline_code.radius, Some(1.));
    assert_eq!(reopened.code_block.radius, Some(33.));
    assert_eq!(reopened.table.radius, Some(128.));
    app.settings
        .theme_studio_mut()
        .unwrap()
        .draft
        .inline_code
        .radius = Some(32.);
    app.theme_studio_step_metric(ThemeStudioMetric::InlineCodeRadius, 1);
    assert_eq!(
        app.settings
            .theme_studio()
            .unwrap()
            .draft
            .inline_code
            .radius,
        Some(33.)
    );
    assert_eq!(reopened.layout.scrollbar_radius, Some(2));
    assert_eq!(reopened.to_toml(), saved);
    app.clear_theme_preview();
    app.activate_saved_draft("test.shapes", &reopened);
    assert_eq!(app.active_theme_draft().to_toml(), saved);
    assert!(!saved.contains("[components.control]"));
    assert!(!saved.contains("[elements.inline_code]"));
    let _ = std::fs::remove_dir_all(dir);
}
