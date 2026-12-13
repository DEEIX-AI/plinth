//! 外观设置的测试：字体校验与字号切换异常回归。

use super::*;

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

    // 配置中原本就是用不了的字体（例如手动改了配置文件）：打开设置时外观页的「代码字体」立即写明原因，
    // 换到编辑器页时同样在「字体」行写明原因。
    app.settings_cancel_field();
    app.close_settings();
    app.config.editor_font = Some(path.clone());
    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    assert!(matches!(&app.settings.error, Some((Setting::CodeFont, _))));
    app.settings_show_page(SettingsPage::Editor);
    assert!(matches!(
        &app.settings.error,
        Some((Setting::EditorFont, _))
    ));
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
fn switching_font_size_to_xs_with_yaml_frontmatter_does_not_panic() {
    let dir = search_folder("xs-frontmatter-no-panic");
    let note = dir.join("note.md");
    std::fs::write(
        &note,
        "---\ntitle: Demo\nmeta:\n  author: Test\ntags: [a, b]\n---\n\n# Heading\n\nBody.\n",
    )
    .unwrap();

    let mut app = app_with(&dir, false);
    app.open_file(&note, false);
    paint(&mut app);

    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    paint(&mut app);

    app.settings_open_menu(Setting::MarkdownFontSize);
    app.run_menu_command(MenuCommand::MarkdownFontSize(Some(0)));
    assert_eq!(app.config.markdown_font_size, Some(12.0));
    paint(&mut app);

    app.close_settings();
    paint(&mut app);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn first_line_indent_setting_opens_menu_and_updates_config() {
    let dir = search_folder("first-line-indent-setting");
    let note = dir.join("note.md");
    std::fs::write(&note, "# Title\n\nBody paragraph.\n").unwrap();

    let mut app = app_with(&dir, false);
    app.open_file(&note, false);
    paint(&mut app);

    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    paint(&mut app);

    app.settings_open_menu(Setting::FirstLineIndent);
    assert_eq!(
        app.overlays.context_menu.as_ref().unwrap().target,
        MenuTarget::FirstLineIndent
    );
    app.run_menu_command(MenuCommand::FirstLineIndent(2));
    assert_eq!(app.config.markdown_first_line_indent, Some(2));
    assert_eq!(app.markdown_first_line_indent(), 2);
    paint(&mut app);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn theme_studio_opens_paints_all_tabs_and_restores_preview_on_close() {
    let dir = search_folder("theme-studio-tabs");
    let mut app = app_with(&dir, false);
    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    paint(&mut app);

    click_part(&mut app, SettingsPart::Action(Setting::ThemeStudio));
    assert!(app.settings.theme_studio().is_some());
    assert!(app.theme_preview.is_some());
    assert!(app.settings_layout().theme_studio_layout.is_some());

    use crate::app::settings::theme_studio::{ThemeStudioSection, ThemeStudioTab};
    for tab in ThemeStudioTab::ALL {
        app.theme_studio_set_tab(tab);
        if tab == ThemeStudioTab::Interface {
            for sec in [
                ThemeStudioSection::UiFrame,
                ThemeStudioSection::UiControls,
                ThemeStudioSection::UiEditor,
            ] {
                if !app
                    .settings
                    .theme_studio()
                    .unwrap()
                    .is_section_expanded(sec)
                {
                    app.theme_studio_toggle_section(sec);
                }
            }
        }
        if tab == ThemeStudioTab::Colors {
            for sec in [
                ThemeStudioSection::Syntax,
                ThemeStudioSection::Alerts,
                ThemeStudioSection::Ansi,
            ] {
                if !app
                    .settings
                    .theme_studio()
                    .unwrap()
                    .is_section_expanded(sec)
                {
                    app.theme_studio_toggle_section(sec);
                }
            }
        }
        paint(&mut app);
    }

    assert!(app.close_theme_studio());
    assert!(app.settings.theme_studio().is_none());
    assert!(app.theme_preview.is_none());
    paint(&mut app);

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
    let expected_card =
        plinth_theme::format_color(plinth_theme::themes(false)[1].palette.editor_bg);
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
    app.settings.scroll = 430.0;
    maybe_shoot(&mut app, "v2_01b_appearance_typography");
    {
        let layout = app.settings_layout();
        let segs = layout.segment_rects(Setting::ContentWidth).unwrap();
        assert_eq!(segs.len(), 4);
        let narrow = segs[0];
        click(&mut app, mid(narrow));
        assert_eq!(
            app.config.markdown_text_width,
            Some(plinth_config::TextWidth::Narrow)
        );
        assert_eq!(
            app.markdown_content_width(),
            crate::app::preview::markdown::laid::NARROW_WIDTH
        );
        click_part(&mut app, SettingsPart::Segment(Setting::ContentWidth, 1));
        assert_eq!(
            app.config.markdown_text_width,
            Some(plinth_config::TextWidth::Standard)
        );
    }

    // 2. 验证排版步进器：直接显示带空格单位数值（px/em），支持点击中间数字内联修改与最小/最大边界限制
    assert_eq!(app.setting_value(Setting::MarkdownFontSize).0, "15 px");
    assert_eq!(app.setting_value(Setting::LineHeight).0, "1.5");
    assert_eq!(app.setting_value(Setting::ParagraphSpacing).0, "0.5 em");
    assert_eq!(app.setting_value(Setting::LetterSpacing).0, "0 em");
    let value_rect = StepperParts::new(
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
    assert_eq!(app.setting_value(Setting::LineHeight).0, "1.6");
    assert!(!app.typography_is_default());
    maybe_shoot(&mut app, "v2_01c_appearance_typography_modified");

    // 点击「排版」右侧「恢复默认」后全部排版覆写清空并恢复默认。
    click_part(&mut app, SettingsPart::TypographyReset);
    assert!(app.typography_is_default());
    assert_eq!(app.setting_value(Setting::MarkdownFontSize).0, "15 px");
    assert_eq!(app.setting_value(Setting::LineHeight).0, "1.5");
    assert_eq!(app.segmented_index(Setting::ContentWidth), 1);

    // 深色模式 + 显式强调色外观预览
    app.settings.scroll = 0.0;
    app.set_theme_choice(ThemeChoice::Dark);
    app.set_accent_color(Some("#B45309".to_owned()));
    maybe_shoot(&mut app, "v2_02_appearance_dark");

    // 3. 字体二级页面：5 段国际化 Tab（全部 / 推荐 / 系统 / 衬线 / 等宽）+ 零乱码渲染
    app.set_theme_choice(ThemeChoice::Light);
    app.set_accent_color(None);
    app.open_font_subpage(Setting::UiFont);
    maybe_shoot(&mut app, "v2_04_font_picker_all");

    app.font_subpage_set_filter(FontFilter::Recommended);
    assert!(!app.filtered_catalog_indices().is_empty());
    maybe_shoot(&mut app, "v2_05_font_picker_recommended");

    app.font_subpage_set_filter(FontFilter::Serif);
    maybe_shoot(&mut app, "v2_06_font_picker_serif");

    app.font_subpage_set_filter(FontFilter::Monospace);
    maybe_shoot(&mut app, "v2_07_font_picker_mono");

    let _ = std::fs::remove_dir_all(&dir);
}
