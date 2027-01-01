//! 排版滑杆与行宽预留的测试。

use super::*;
use crate::layout::SliderParts;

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

    app.open_detail_subpage(Setting::TypographySettings);
    // 1. 验证内容宽度滑杆和「排版」默认状态恢复按钮。
    assert!(app.typography_is_default());
    assert_eq!(app.segmented_index(Setting::ContentWidth), 1);
    // 上方的主题设置因平台而异，按排版分组的实际位置滚动，让标题和控件都能点击。
    let layout = app.settings_layout();
    app.settings.scroll =
        (layout.typography_reset.unwrap().y - layout.body.y).clamp(0.0, layout.max_scroll());
    maybe_shoot(&mut app, "v2_01b_appearance_typography");
    {
        let layout = app.settings_layout();
        let parts = SliderParts::with_value(layout.row(Setting::ContentWidth).unwrap().control);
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

    // 2. 点击滑杆旁的数值直接编辑，检查单位和输入范围。
    assert_eq!(app.setting_value(Setting::MarkdownFontSize).0, "15 px");
    assert_eq!(app.setting_value(Setting::LineHeight).0, "1.65");
    assert_eq!(app.setting_value(Setting::ParagraphSpacing).0, "0.8 em");
    assert_eq!(app.setting_value(Setting::LetterSpacing).0, "0 em");
    let value_rect = SliderParts::with_value(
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
    assert_eq!(app.config.markdown_font_size, Some(24.0));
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
    assert_eq!(app.setting_value(Setting::LineHeight).0, "1.7");
    app.settings_adjust(Setting::BodyFontWeight, true);
    assert_eq!(app.config.markdown_font_weight, Some(450));
    assert!(!app.typography_is_default());
    maybe_shoot(&mut app, "v2_01c_appearance_typography_modified");

    // 点击「排版」右侧「恢复默认」后全部排版覆写清空并恢复默认。
    click_part(&mut app, SettingsPart::TypographyReset);
    assert!(app.typography_is_default());
    assert_eq!(app.config.markdown_font_weight, None);
    assert_eq!(app.setting_value(Setting::MarkdownFontSize).0, "15 px");
    assert_eq!(app.setting_value(Setting::LineHeight).0, "1.65");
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
fn typography_keyboard_edits_numbers_and_steps_through_presets() {
    let mut app = blank_app(false);
    app.config.markdown_content_width = Some(800);
    app.open_settings_page(Some(SettingsPage::Appearance));
    app.open_detail_subpage(Setting::TypographySettings);

    for (setting, input) in [
        (Setting::MarkdownFontSize, "17 px"),
        (Setting::LineHeight, "1.8"),
        (Setting::LetterSpacing, "0.02 em"),
        (Setting::ParagraphSpacing, "0.9 em"),
    ] {
        app.settings_open_result(setting);
        press(&mut app, NamedKey::Enter);
        assert_eq!(
            app.settings.editing.as_ref().map(|(s, _)| *s),
            Some(setting)
        );
        assert!(app.overlays.context_menu.is_none());
        app.edit_field(|field| {
            field.select_all();
            field.insert(input);
            true
        });
        press(&mut app, NamedKey::Enter);
    }
    assert_eq!(app.config.markdown_font_size, Some(17.0));
    assert_eq!(app.config.markdown_line_height, Some(1.8));
    assert_eq!(app.config.markdown_letter_spacing, Some(0.02));
    assert_eq!(app.config.markdown_paragraph_spacing, Some(0.9));

    app.settings_open_result(Setting::ContentWidth);
    press(&mut app, NamedKey::Enter);
    assert!(app.settings.editing.is_none());
    assert!(app.overlays.context_menu.is_none());
    assert_eq!(app.markdown_content_width(), 800.0);
    press(&mut app, NamedKey::ArrowRight);
    assert_eq!(app.config.markdown_content_width, None);
    assert_eq!(
        app.config.markdown_text_width,
        Some(plinth_config::TextWidth::Wide)
    );

    app.settings_open_result(Setting::FirstLineIndent);
    press(&mut app, NamedKey::ArrowRight);
    assert_eq!(app.config.markdown_first_line_indent, Some(2));
    press(&mut app, NamedKey::ArrowRight);
    assert_eq!(app.config.markdown_first_line_indent, Some(4));
    assert_eq!(app.segmented_index(Setting::FirstLineIndent), 2);
    press(&mut app, NamedKey::ArrowLeft);
    assert_eq!(app.config.markdown_first_line_indent, Some(2));
    press(&mut app, NamedKey::ArrowLeft);
    assert_eq!(app.config.markdown_first_line_indent, None);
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
    assert!(
        app.settings_layout()
            .row(Setting::TypographySettings)
            .is_some()
    );
    assert!(app.settings_layout().row(Setting::LineHeight).is_none());
    app.settings_scroll_setting_into_view(Setting::TypographySettings);
    click_part(&mut app, SettingsPart::Action(Setting::TypographySettings));
    assert_eq!(
        app.settings_layout().detail_subpage,
        Some(Setting::TypographySettings)
    );
    // 全部 6 个排版滑杆保持统一加长宽度与对齐轨道，集中在上方且不夹杂 tab。
    let sliders = [
        Setting::MarkdownFontSize,
        Setting::BodyFontWeight,
        Setting::LineHeight,
        Setting::LetterSpacing,
        Setting::ContentWidth,
        Setting::ParagraphSpacing,
    ];
    let after = app.settings_layout();
    let first_control = after.row(sliders[0]).unwrap().control;
    assert!(
        first_control.w >= 300.0,
        "expected longer slider control width, got {}",
        first_control.w
    );
    let mut prev_bottom: Option<f32> = None;
    for &setting in &sliders {
        assert_eq!(setting.control(), SettingControl::Slider);
        assert_eq!(
            setting.description(false),
            None,
            "{setting:?} should have no description"
        );
        let c = after.row(setting).unwrap().control;
        assert_eq!(c.x, first_control.x);
        assert_eq!(c.w, first_control.w);
        if let Some(pb) = prev_bottom {
            assert!(c.y > pb, "each slider should sit on its own row");
        }
        prev_bottom = Some(c.bottom());
    }
    let last_pill_bottom = after
        .row(Setting::ParagraphSpacing)
        .unwrap()
        .control
        .bottom();
    assert!(after.row(Setting::FirstLineIndent).unwrap().row.y > last_pill_bottom);
    assert!(after.row(Setting::TextDirection).unwrap().row.y > last_pill_bottom);
    assert!(after.row(Setting::MarkdownLineNumbers).unwrap().row.y > last_pill_bottom);
    assert_eq!(
        Setting::FirstLineIndent.control(),
        SettingControl::Segmented
    );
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

    // `body_supports_light()` 在绘制期间（`renderer` 暂被移出）仍保持一致。
    let supports_before = app.body_supports_light();
    paint(&mut app);
    assert_eq!(app.body_supports_light(), supports_before);

    // 拖动「字重」到最右端应设为 450。
    let bw_parts = SliderParts::with_value(after.row(Setting::BodyFontWeight).unwrap().control);
    let bw_y = bw_parts.track.y + bw_parts.track.h * 0.5;
    app.on_mouse_move(bw_parts.track.right(), bw_y);
    app.on_mouse_down(winit::event::MouseButton::Left);
    assert_eq!(app.config.markdown_font_weight, Some(450));
    app.on_mouse_up(winit::event::MouseButton::Left);
    app.config.markdown_font_weight = None;

    // 拖动「正文字号」到约 50% 位置：拖拽中实时递增 config_rev，吸附整数刻度，松手后持久化。
    let rev_before = app.store.config_rev;
    let font_parts = SliderParts::with_value(after.row(Setting::MarkdownFontSize).unwrap().control);
    let mid_x = font_parts.track.x + font_parts.track.w * 0.5;
    let mid_y = font_parts.track.y + font_parts.track.h * 0.5;
    app.on_mouse_move(mid_x, mid_y);
    app.on_mouse_down(winit::event::MouseButton::Left);
    assert!(app.store.config_rev > rev_before);
    assert_eq!(app.config.markdown_font_size, Some(18.0));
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
    let ls_parts = SliderParts::with_value(after.row(Setting::LetterSpacing).unwrap().control);
    let ls_y = ls_parts.track.y + ls_parts.track.h * 0.5;
    app.on_mouse_move(ls_parts.track.x, ls_y);
    app.on_mouse_down(winit::event::MouseButton::Left);
    assert_eq!(app.config.markdown_letter_spacing, Some(-0.03));
    app.on_mouse_up(winit::event::MouseButton::Left);

    assert_eq!(app.markdown_first_line_indent(), 0);
    assert_eq!(app.segmented_index(Setting::FirstLineIndent), 0);
    app.set_segmented_choice(Setting::FirstLineIndent, 1);
    assert_eq!(app.config.markdown_first_line_indent, Some(2));
    assert_eq!(app.segmented_index(Setting::FirstLineIndent), 1);
    click_part(&mut app, SettingsPart::Segment(Setting::FirstLineIndent, 2));
    assert_eq!(app.markdown_first_line_indent(), 4);
    app.set_segmented_choice(Setting::FirstLineIndent, 0);
    assert_eq!(app.config.markdown_first_line_indent, None);

    // 拖动「内容宽度」到「宽」（第 2 档）和「全宽」（第 3 档）。
    let cw_parts = SliderParts::with_value(after.row(Setting::ContentWidth).unwrap().control);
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

    app.settings_step(false);
    assert_eq!(
        app.config.markdown_text_width,
        Some(plinth_config::TextWidth::Wide)
    );

    // 自定义排版后，分别截取浅色和深色模式。
    app.config.markdown_font_size = Some(18.0);
    app.config.markdown_line_height = Some(1.6);
    app.config.markdown_paragraph_spacing = Some(0.6);
    app.config.markdown_first_line_indent = Some(2);
    app.config.markdown_letter_spacing = Some(0.06);
    app.config.markdown_text_width = Some(plinth_config::TextWidth::Wide);
    shoot(&mut app, "custom-typography-light");

    app.set_theme_choice(ThemeChoice::Dark);
    app.config.markdown_first_line_indent = None;
    app.config.markdown_letter_spacing = Some(-0.03);
    app.config.markdown_text_width = Some(plinth_config::TextWidth::Standard);
    shoot(&mut app, "custom-typography-dark");
}

#[test]
fn typography_slider_drag_handles_right_click_standalone_bounds_and_spacing_step() {
    let mut app = blank_app(false);
    app.settings.standalone = true;
    app.open_settings_page(Some(SettingsPage::Appearance));
    app.open_detail_subpage(Setting::TypographySettings);
    if let Some(row) = app.settings_layout().row(Setting::MarkdownFontSize) {
        let body = app.settings_layout().body;
        app.settings.scroll = (row.row.y - body.y - 40.0).max(0.0);
    }
    let layout = app.settings_layout();
    let font_parts =
        SliderParts::with_value(layout.row(Setting::MarkdownFontSize).unwrap().control);
    let mid_x = font_parts.track.x + font_parts.track.w * 0.5;
    let mid_y = font_parts.track.y + font_parts.track.h * 0.5;

    // 左键开始拖拽后，右键抬起不应清除拖拽状态或提前丢失待提交标记。
    app.on_mouse_move(mid_x, mid_y);
    app.on_mouse_down(winit::event::MouseButton::Left);
    assert_eq!(app.config.markdown_font_size, Some(18.0));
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
    assert_eq!(app.config.markdown_font_size, Some(24.0));

    // 左键抬起正常提交并清空拖拽状态。
    app.on_mouse_up(winit::event::MouseButton::Left);
    assert_eq!(app.pointer.drag, crate::app::Drag::None);

    // 段落间距滑杆步长与键盘步进统一为 0.1 em，可精确吸附 0.5 em。
    let ps_spec = Setting::ParagraphSpacing.slider_spec().unwrap();
    assert!((ps_spec.step - 0.1).abs() < 1e-6);
    assert!((ps_spec.snap(0.5 / 2.0) - 0.5).abs() < 1e-4);
    app.config.markdown_paragraph_spacing = Some(0.4);
    app.settings_adjust(Setting::ParagraphSpacing, true);
    assert_eq!(app.config.markdown_paragraph_spacing, Some(0.5));
}

#[test]
fn english_typography_slider_reserves_full_label_and_preview_width() {
    let mut app = blank_app(false);
    app.open_settings_page(Some(SettingsPage::Appearance));
    app.open_detail_subpage(Setting::TypographySettings);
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
