//! 设置页组件抽象与交互范式一致性测试：分段控件、搜索清除按钮、按钮自适应与禁用态、
//! 控件右对齐与无跳变编辑，以及全分页双主题离屏渲染验证。

use super::*;
use crate::layout::description_room;
use crate::theme::{SETTINGS_BUTTON_MIN_W, SETTINGS_INSET, SETTINGS_PAD};

const SEGMENTED_SETTINGS: [Setting; 23] = [
    Setting::Theme,
    Setting::LayoutPreset,
    Setting::TabBarMode,
    Setting::TreeMenuStyle,
    Setting::MarkdownFocus,
    Setting::MarkdownLinkClick,
    Setting::MarkdownFrontMatterView,
    Setting::MarkdownBulletMarker,
    Setting::MarkdownMathAlign,
    Setting::AutoSave,
    Setting::TrashDestination,
    Setting::DefaultFileExtension,
    Setting::AutoUpdateLinksOnRename,
    Setting::DefaultLineEnding,
    Setting::ImageInsertAction,
    Setting::ImageRelativePath,
    Setting::SyncConflictPolicy,
    Setting::ExportAfterAction,
    Setting::ExportPdfPageSize,
    Setting::ExportImageScale,
    Setting::ExportMarkdownFrontMatter,
    Setting::TerminalPosition,
    Setting::TerminalTabPosition,
];

#[test]
fn segmented_controls_layout_click_step_and_fit() {
    let dir = search_folder("settings-segmented-widgets");
    let mut app = app_with(&dir, true);
    app.config.terminal_enabled = Some(true);
    app.open_settings();

    let listed = Setting::all(app.settings_modules());
    for setting in SEGMENTED_SETTINGS {
        assert_eq!(setting.control(), SettingControl::Segmented, "{setting:?}");
        let labels = setting
            .segmented_labels()
            .expect("segmented setting must declare labels");
        assert!(labels.len() >= 2, "{setting:?}");
        if !listed.contains(&setting) {
            continue;
        }

        app.settings_open_result(setting);
        paint(&mut app);
        let layout = app.settings_layout();
        let row = layout.row(setting).expect("row must lay out");
        let segs = layout
            .segment_rects(setting)
            .expect("segment rects must exist");
        assert_eq!(segs.len(), labels.len(), "{setting:?}");
        assert!(
            description_room(row.row, row.control) >= 40.0,
            "{setting:?} left insufficient label room"
        );
        for seg in segs {
            assert!(seg.w > 0.0 && seg.h > 0.0, "{setting:?}");
            assert!(
                seg.x >= row.control.x && seg.right() <= row.control.right(),
                "{setting:?} segment out of track bounds"
            );
        }
    }

    // 测试点击切换、键盘步进与滑块插值渲染分支。
    app.settings_open_result(Setting::LayoutPreset);
    paint(&mut app);
    click_part(&mut app, SettingsPart::Segment(Setting::LayoutPreset, 2));
    assert_eq!(
        app.effective_layout_preset(),
        plinth_config::LayoutPreset::Workbench
    );
    assert_eq!(app.segmented_index(Setting::LayoutPreset), 2);
    // 离屏测试无原生窗口句柄，注入冻结时钟验证分段滑块插值渲染分支。
    app.settings.segment_slide = Some((
        Setting::LayoutPreset,
        0,
        crate::app::animation::Clock::frozen(
            crate::app::animation::VIEW_SLIDE / 2,
            crate::app::animation::VIEW_SLIDE,
        ),
    ));
    paint(&mut app);
    app.settings.segment_slide = None;

    app.settings_step(false);
    assert_eq!(
        app.effective_layout_preset(),
        plinth_config::LayoutPreset::Document
    );
    assert_eq!(app.segmented_index(Setting::LayoutPreset), 1);

    app.settings_open_result(Setting::ExportPdfPageSize);
    paint(&mut app);
    click_part(
        &mut app,
        SettingsPart::Segment(Setting::ExportPdfPageSize, 2),
    );
    assert_eq!(
        app.config.export_pdf_page_size,
        Some(plinth_config::PdfPageSize::A5)
    );
    app.settings_step(false);
    assert_eq!(
        app.config.export_pdf_page_size,
        Some(plinth_config::PdfPageSize::Letter)
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn search_clear_buttons_reset_global_and_keys_search() {
    let dir = search_folder("settings-search-clear");
    let mut app = app_with(&dir, false);
    app.open_settings();
    paint(&mut app);
    assert!(app.settings_layout().search_clear.is_none());

    // 全局设置搜索框输入后显示清除按钮，点击后清空搜索并保留搜索焦点。
    app.focus_settings_search();
    app.edit_field(|f| f.insert("字号"));
    paint(&mut app);
    let layout = app.settings_layout();
    let clear = layout.search_clear.expect("search_clear should appear");
    assert_eq!(
        app.settings_part_at(clear.x + clear.w / 2.0, clear.y + clear.h / 2.0),
        Some(SettingsPart::SearchClear)
    );

    click_part(&mut app, SettingsPart::SearchClear);
    paint(&mut app);
    assert_eq!(app.settings.search.text(), "");
    assert!(!app.settings_searching());
    assert_eq!(app.focus, Focus::SettingsSearch);
    assert!(app.settings_layout().search_clear.is_none());

    // 快捷键页搜索框输入与滚动后点击清除按钮重置查询、录制状态和滚动量。
    app.settings_show_page(SettingsPage::Keys);
    app.edit_field(|f| f.insert("复制"));
    app.settings.keys_recorded = true;
    app.settings.scroll = 48.0;
    paint(&mut app);
    let keys = app.keys_layout();
    let kclear = keys.header.clear.expect("keys search clear should appear");
    assert_eq!(
        app.settings_part_at(kclear.x + kclear.w / 2.0, kclear.y + kclear.h / 2.0),
        Some(SettingsPart::KeySearchClear)
    );
    click_part(&mut app, SettingsPart::KeySearchClear);
    paint(&mut app);
    assert_eq!(app.settings.keys_query.text(), "");
    assert!(!app.settings.keys_recorded);
    assert_eq!(app.settings.scroll, 0.0);
    assert_eq!(app.focus, Focus::KeySearch);
    assert!(app.keys_layout().header.clear.is_none());

    // 独立设置窗口下快捷键页搜索框右缘与正文卡片右缘齐平。
    app.settings.standalone = true;
    paint(&mut app);
    let layout = app.settings_layout();
    assert_eq!(
        layout.keys_header.search.right(),
        layout.body.right() - SETTINGS_PAD
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn buttons_auto_size_and_disabled_controls_are_non_interactive() {
    let mut app = blank_app(false);
    app.config.terminal_enabled = Some(true);
    app.open_settings();

    // 所有 Button 控件都走统一规格并按文字自适应宽度（>= SETTINGS_BUTTON_MIN_W）。
    for setting in Setting::all(app.settings_modules()) {
        if setting.control() != SettingControl::Button {
            continue;
        }
        if setting == Setting::Updates && !app.updates_supported() {
            continue;
        }
        assert!(
            app.settings_button_spec(setting).is_some(),
            "{setting:?} missing button spec"
        );
        app.settings_open_result(setting);
        paint(&mut app);
        let layout = app.settings_layout();
        let row = layout.row(setting).expect("button row should exist");
        if !setting.is_theme_action() {
            assert!(
                row.control.w >= SETTINGS_BUTTON_MIN_W,
                "{setting:?} button width {} too narrow",
                row.control.w
            );
        }
    }

    // 步进器到达上下限时，禁用侧端点不再响应命中。
    app.settings_open_result(Setting::EditorSize);
    app.config.editor_size = Some(*Config::EDITOR_SIZE_RANGE.end());
    paint(&mut app);
    let plus = StepperParts::new(
        app.settings_layout()
            .row(Setting::EditorSize)
            .unwrap()
            .control,
    )
    .plus;
    assert_eq!(
        app.settings_part_at(plus.x + plus.w / 2.0, plus.y + plus.h / 2.0),
        None
    );

    app.config.editor_size = Some(*Config::EDITOR_SIZE_RANGE.start());
    paint(&mut app);
    let minus = StepperParts::new(
        app.settings_layout()
            .row(Setting::EditorSize)
            .unwrap()
            .control,
    )
    .minus;
    assert_eq!(
        app.settings_part_at(minus.x + minus.w / 2.0, minus.y + minus.h / 2.0),
        None
    );

    // 未打开工作区时，工作区配置文件按钮与工作区附件目录输入均不可交互。
    app.settings_open_result(Setting::WorkspaceConfig);
    paint(&mut app);
    let ws_btn = app
        .settings_layout()
        .row(Setting::WorkspaceConfig)
        .unwrap()
        .control;
    assert_eq!(
        app.settings_part_at(ws_btn.x + ws_btn.w / 2.0, ws_btn.y + ws_btn.h / 2.0),
        None
    );
    app.settings_open_result(Setting::WorkspaceImageFolder);
    paint(&mut app);
    let ws_img = app
        .settings_layout()
        .row(Setting::WorkspaceImageFolder)
        .unwrap()
        .control;
    assert_eq!(
        app.settings_part_at(ws_img.x + ws_img.w / 2.0, ws_img.y + ws_img.h / 2.0),
        None
    );

    // 深色主题下浅色主题选择器不可点击。
    app.set_theme_choice(ThemeChoice::Dark);
    app.settings_open_result(Setting::LightTheme);
    paint(&mut app);
    let light_ctrl = app
        .settings_layout()
        .row(Setting::LightTheme)
        .unwrap()
        .control;
    assert_eq!(
        app.settings_part_at(
            light_ctrl.x + light_ctrl.w / 2.0,
            light_ctrl.y + light_ctrl.h / 2.0
        ),
        None
    );
}

#[test]
fn bordered_controls_align_right_edge_without_edit_jump() {
    let dir = search_folder("settings-control-align");
    let mut app = app_with(&dir, false);
    app.open_settings();

    // 各类带边框控件右缘统一对齐 `row.right() - SETTINGS_INSET`。
    for setting in [
        Setting::WorkspaceConfig,
        Setting::Theme,
        Setting::LightTheme,
        Setting::StatusBar,
        Setting::UiZoom,
        Setting::EditorFont,
        Setting::EditorSize,
        Setting::ImageFolder,
    ] {
        app.settings_open_result(setting);
        paint(&mut app);
        let row = *app.settings_layout().row(setting).unwrap();
        assert_eq!(
            row.control.right(),
            row.row.right() - SETTINGS_INSET,
            "{setting:?} control right edge misaligned"
        );
    }

    // 字体组合框点击进入编辑状态时，控件左右边界保持 0px 跳变。
    app.settings_open_result(Setting::EditorFont);
    paint(&mut app);
    let before = app
        .settings_layout()
        .row(Setting::EditorFont)
        .unwrap()
        .control;
    click_part(&mut app, SettingsPart::Field(Setting::EditorFont));
    paint(&mut app);
    let after = app
        .settings_layout()
        .row(Setting::EditorFont)
        .unwrap()
        .control;
    assert_eq!(before, after);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn all_settings_pages_paint_cleanly_in_light_dark_modal_and_standalone() {
    let dir = search_folder("settings-all-pages-paint");
    let mut app = app_with(&dir, false);
    app.config.terminal_enabled = Some(true);
    app.open_settings();
    app.settings.motion = None;
    let listed_pages: Vec<_> = SettingsPage::listed(app.settings_modules()).collect();

    for dark in [false, true] {
        app.set_theme_choice(if dark {
            ThemeChoice::Dark
        } else {
            ThemeChoice::Light
        });
        for standalone in [false, true] {
            app.settings.standalone = standalone;
            for &page in &listed_pages {
                app.settings_show_page(page);
                app.settings.scroll = 0.0;
                paint(&mut app);
                let layout = app.settings_layout();
                assert_eq!(layout.page, page);
                assert!(layout.card.w > 0.0 && layout.card.h > 0.0);
                assert!(layout.body.w > 0.0 && layout.body.h > 0.0);

                let (_, max_scroll) = app.settings_scroll_area();
                if max_scroll > 0.0 {
                    app.settings.scroll = max_scroll.min(40.0);
                    paint(&mut app);
                }
            }
        }
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn editor_demo_banners_lay_out_in_cards_and_hide_during_search() {
    use crate::layout::SettingDemo;

    let dir = search_folder("settings-demo-layout");
    let mut app = app_with(&dir, false);
    app.open_settings();
    app.settings_show_page(SettingsPage::Editor);
    paint(&mut app);

    let layout = app.settings_layout();
    assert_eq!(layout.demos.len(), 4);
    assert_eq!(layout.demos[0].kind, SettingDemo::AutoPair);
    assert_eq!(layout.demos[1].kind, SettingDemo::TabEscape);
    assert_eq!(layout.demos[2].kind, SettingDemo::CjkTypography);
    assert_eq!(layout.demos[3].kind, SettingDemo::FocusTypewriter);

    let auto_row = layout.row(Setting::MarkdownAutoPair).unwrap().row;
    let tab_row = layout.row(Setting::MarkdownTabEscape).unwrap().row;
    assert_eq!(layout.demos[0].rect.h, crate::theme::SETTINGS_DEMO_H);
    assert_eq!(layout.demos[0].rect.bottom(), auto_row.y);
    assert_eq!(layout.demos[1].rect.h, crate::theme::SETTINGS_DEMO_H);
    assert_eq!(layout.demos[1].rect.bottom(), tab_row.y);
    assert_eq!(layout.demos[2].rect.h, 96.0);
    assert_eq!(layout.demos[3].rect.h, 104.0);
    assert!(
        layout
            .groups
            .iter()
            .any(|g| g.y == layout.demos[0].rect.y && g.bottom() == auto_row.bottom())
    );
    let tab_end_row = layout.row(Setting::MarkdownShortcuts).unwrap().row;
    assert!(
        layout
            .groups
            .iter()
            .any(|g| g.y == layout.demos[1].rect.y && g.bottom() == tab_end_row.bottom())
    );
    assert!(
        layout
            .separators
            .iter()
            .any(|s| (s.y - auto_row.y).abs() < 0.5)
    );
    assert!(
        layout
            .separators
            .iter()
            .any(|s| (s.y - tab_row.y).abs() < 0.5)
    );

    // 搜索模式下折叠演示横幅，只保留匹配的设置行。
    app.settings.search.set_text("Tab");
    app.settings_search_changed();
    let search_layout = app.settings_layout();
    assert!(search_layout.searching);
    assert!(search_layout.demos.is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn procedural_demo_sampler_reflects_toggle_states() {
    use crate::layout::SettingDemo;
    use crate::view::settings::demo::{DemoTone, sample};

    // Auto-Pair 开启：键入 `*` 立即以高亮色补全闭合 `*`，光标停在两者之间。
    let pair_on_start = sample(SettingDemo::AutoPair, 400, true);
    assert_eq!(pair_on_start.cursor_chars, 1.0);
    assert_eq!(pair_on_start.keycap, "*");
    assert!(pair_on_start.key_press > 0.0);
    assert_eq!(
        pair_on_start.spans,
        vec![
            crate::view::settings::demo::DemoSpan {
                text: "*",
                tone: DemoTone::Normal
            },
            crate::view::settings::demo::DemoSpan {
                text: "*",
                tone: DemoTone::Auto
            },
        ]
    );

    // Auto-Pair 关闭：同样时间点不会自动插入闭合 `*`。
    let pair_off = sample(SettingDemo::AutoPair, 1700, false);
    assert_eq!(pair_off.spans.len(), 1);
    assert_eq!(pair_off.spans[0].text, "*fast");
    assert_eq!(pair_off.spans[0].tone, DemoTone::Normal);

    // Smart Tab 开启：按下 `Tab` 后光标平滑滑过 `**` 并继续输入 ` ok`。
    let tab_glide = sample(SettingDemo::TabEscape, 770, true);
    assert!(tab_glide.cursor_chars > 6.0 && tab_glide.cursor_chars < 8.0);
    assert_eq!(tab_glide.keycap, "Tab");
    assert_eq!(tab_glide.spans[2].tone, DemoTone::Auto);
    let tab_done = sample(SettingDemo::TabEscape, 2200, true);
    assert_eq!(tab_done.cursor_chars, 11.0);
    assert_eq!(tab_done.spans.last().unwrap().text, " ok");

    // Smart Tab 关闭：按下 `Tab` 后在粗体标记内部插入空格而非跳出。
    let tab_off = sample(SettingDemo::TabEscape, 2200, false);
    assert_eq!(tab_off.cursor_chars, 8.0);
    assert_eq!(tab_off.spans[1].text, "bold  ");

    // 循环首尾对齐且包含淡出窗口。
    let fade_out = sample(
        SettingDemo::AutoPair,
        crate::layout::DEMO_CYCLE_MS - 100,
        true,
    );
    assert!(fade_out.opacity < 0.5);
}

#[test]
fn demo_scheduler_sleeps_on_hold_and_stops_when_hidden_or_disabled() {
    use crate::layout::demo_next_tick_delay_ms as next_tick_delay_ms;

    // 活动窗口内按 16ms 刷新，静止保持阶段直接休眠到淡出起点，避免 CPU 空转。
    assert!(next_tick_delay_ms(400) <= 16);
    assert!(next_tick_delay_ms(2400) > 500);

    let mut app = blank_app(false);
    let now = web_time::Instant::now();
    app.open_settings();
    app.settings_show_page(SettingsPage::About);
    assert_eq!(app.settings_demo_tick(now), None);

    app.settings_show_page(SettingsPage::General);
    assert_eq!(app.settings_demo_tick(now), None);

    app.settings_show_page(SettingsPage::Editor);
    assert!(app.settings_demo_tick(now).is_some());

    // 关闭动态效果或滚出全部演示卡片视口后，计时器自动停帧。
    app.config.ui_animations = Some(false);
    assert_eq!(app.settings_demo_tick(now), None);

    app.config.ui_animations = None;
    let body = app.settings_layout().body;
    let last_bottom = app.settings_layout().demos.last().unwrap().rect.bottom();
    app.settings.scroll = (last_bottom - body.y) + 20.0;
    assert_eq!(app.settings_demo_tick(now), None);
}

#[test]
fn editor_demo_banners_render_live_toggle_differences() {
    let dir = search_folder("settings-demo-render");
    let mut app = app_with(&dir, false);
    app.open_settings();
    app.settings.motion = None;
    app.settings_show_page(SettingsPage::Editor);
    app.settings.demo_elapsed_ms = Some(1720);

    let sample_demo_pixels = |app: &mut App, dark: bool, standalone: bool| -> Vec<u32> {
        app.set_theme_choice(if dark {
            ThemeChoice::Dark
        } else {
            ThemeChoice::Light
        });
        app.settings.standalone = standalone;
        paint(app);
        let slot = app.settings_layout().demos[0].rect;
        let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
        let x0 = (slot.x * SCALE).round().max(0.0) as u32;
        let y0 = (slot.y * SCALE).round().max(0.0) as u32;
        let x1 = ((slot.right() * SCALE).round() as u32).min(image.width);
        let y1 = ((slot.bottom() * SCALE).round() as u32).min(image.height);
        let mut pixels = Vec::new();
        for y in y0..y1 {
            for x in x0..x1 {
                pixels.push(image.pixels[(y * image.width + x) as usize]);
            }
        }
        pixels
    };

    for (dark, standalone) in [(false, false), (true, true)] {
        app.config.markdown_auto_pair = Some(true);
        let on_pixels = sample_demo_pixels(&mut app, dark, standalone);
        app.config.markdown_auto_pair = Some(false);
        let off_pixels = sample_demo_pixels(&mut app, dark, standalone);
        assert_ne!(
            on_pixels, off_pixels,
            "AutoPair demo pixels should visibly differ when toggled (dark={dark}, standalone={standalone})"
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cjk_and_focus_typewriter_demos_sample_and_render_mode_changes() {
    use crate::view::settings::demo::DemoTone;
    use crate::view::settings::demo::editor::{
        CjkDemoState, sample_cjk_typography, sample_focus_typewriter,
    };
    use plinth_config::FocusMode;

    // 1. CJK 演示采样器严格响应中英空格、自动配对与直角引号开关。
    let all_on = sample_cjk_typography(
        2200,
        CjkDemoState {
            auto_space: true,
            auto_pair: true,
            corner_quotes: true,
        },
    );
    let combined_on: String = all_on.spans.iter().map(|s| s.text).collect();
    assert_eq!(combined_on, "在 Plinth 写 Rust「笔记」");
    assert!(
        all_on
            .spans
            .iter()
            .any(|s| s.text == " " && s.tone == DemoTone::Auto)
    );

    let spaced_off = sample_cjk_typography(
        2200,
        CjkDemoState {
            auto_space: false,
            auto_pair: false,
            corner_quotes: false,
        },
    );
    let combined_off: String = spaced_off.spans.iter().map(|s| s.text).collect();
    assert_eq!(combined_off, "在Plinth写Rust“笔记");

    // 2. 专注与打字机采样器响应 Off / Sentence / Paragraph 与打字机居中开关。
    let off = sample_focus_typewriter(1400, FocusMode::Off, false);
    assert!(off.segments.iter().all(|s| s.opacity == 1.0));
    assert!(!off.center_guide);
    assert_eq!(off.paper_offset_lines, 0.0);

    let sent = sample_focus_typewriter(1400, FocusMode::Sentence, true);
    assert_eq!(sent.segments.iter().filter(|s| s.highlighted).count(), 1);
    assert!(sent.center_guide);
    assert!(sent.paper_offset_lines != 0.0);

    let para = sample_focus_typewriter(1400, FocusMode::Paragraph, true);
    assert_eq!(para.segments.iter().filter(|s| s.highlighted).count(), 3);

    // 3. 真实离屏绘制在切换开关和专注粒度时像素产生可观察差异。
    let dir = search_folder("settings-new-demos");
    let mut app = app_with(&dir, false);
    app.open_settings();
    app.settings.motion = None;
    app.settings_show_page(SettingsPage::Editor);
    app.settings.demo_elapsed_ms = Some(2200);

    let demo_pixels = |app: &mut App, idx: usize| -> Vec<u32> {
        app.settings_scroll_setting_into_view(if idx == 2 {
            Setting::AutoSpaceCjk
        } else {
            Setting::MarkdownFocus
        });
        paint(app);
        let slot = app.settings_layout().demos[idx].rect;
        let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
        let x0 = (slot.x * SCALE).round().max(0.0) as u32;
        let y0 = (slot.y * SCALE).round().max(0.0) as u32;
        let x1 = ((slot.right() * SCALE).round() as u32).min(image.width);
        let y1 = ((slot.bottom() * SCALE).round() as u32).min(image.height);
        let mut pixels = Vec::new();
        for y in y0..y1 {
            for x in x0..x1 {
                pixels.push(image.pixels[(y * image.width + x) as usize]);
            }
        }
        pixels
    };

    app.config.markdown_auto_space_cjk = Some(false);
    let cjk_off = demo_pixels(&mut app, 2);
    app.config.markdown_auto_space_cjk = Some(true);
    let cjk_on = demo_pixels(&mut app, 2);
    assert_ne!(cjk_off, cjk_on);

    app.config.markdown_focus = Some(FocusMode::Off);
    let focus_off = demo_pixels(&mut app, 3);
    app.config.markdown_focus = Some(FocusMode::Sentence);
    let focus_sent = demo_pixels(&mut app, 3);
    assert_ne!(focus_off, focus_sent);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn markdown_page_demos_sample_and_render_mode_changes() {
    use crate::view::settings::demo::markdown::{
        sample_code_block_demo, sample_front_matter_demo, sample_math_diagram_demo,
    };
    use plinth_config::{FrontMatterView, MathAlign};

    let fm_props = sample_front_matter_demo(1200, FrontMatterView::Properties, false);
    assert_eq!(fm_props.view, FrontMatterView::Properties);
    assert!(fm_props.pulse > 0.0);
    let fm_hidden = sample_front_matter_demo(1200, FrontMatterView::Hidden, true);
    assert!(fm_hidden.hide_empty);

    let code_wrapped = sample_code_block_demo(1200, true, true);
    assert_eq!(code_wrapped.scroll_x, 0.0);
    assert_eq!(code_wrapped.thumb_frac, 0.0);
    let code_scrolled = sample_code_block_demo(1200, false, false);
    assert!(code_scrolled.scroll_x > 0.0);
    assert!(code_scrolled.thumb_frac > 0.0);

    let math_on = sample_math_diagram_demo(1200, true, true, true, true);
    assert!(math_on.math_left && math_on.flow_pulse > 0.0 && math_on.collapse_tall);
    let math_off = sample_math_diagram_demo(1200, false, false, false, false);
    assert!(!math_off.math_enabled && !math_off.mermaid_enabled && math_off.flow_pulse == 0.0);

    let dir = search_folder("settings-markdown-demos");
    let mut app = app_with(&dir, false);
    app.open_settings();
    app.settings.motion = None;
    app.settings_show_page(SettingsPage::Markdown);
    app.settings.demo_elapsed_ms = Some(1200);

    let md_demo_pixels = |app: &mut App, idx: usize| -> Vec<u32> {
        app.settings_scroll_setting_into_view(match idx {
            0 => Setting::MarkdownFrontMatterView,
            1 => Setting::MarkdownCodeWordWrap,
            _ => Setting::MarkdownMathAlign,
        });
        paint(app);
        let slot = app.settings_layout().demos[idx].rect;
        let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
        let x0 = (slot.x * SCALE).round().max(0.0) as u32;
        let y0 = (slot.y * SCALE).round().max(0.0) as u32;
        let x1 = ((slot.right() * SCALE).round() as u32).min(image.width);
        let y1 = ((slot.bottom() * SCALE).round() as u32).min(image.height);
        let mut pixels = Vec::new();
        for y in y0..y1 {
            for x in x0..x1 {
                pixels.push(image.pixels[(y * image.width + x) as usize]);
            }
        }
        pixels
    };

    app.config.markdown_front_matter_view = Some(FrontMatterView::Properties);
    let fm_a = md_demo_pixels(&mut app, 0);
    app.config.markdown_front_matter_view = Some(FrontMatterView::Source);
    let fm_b = md_demo_pixels(&mut app, 0);
    assert_ne!(fm_a, fm_b);

    app.config.markdown_code_word_wrap = Some(true);
    let code_a = md_demo_pixels(&mut app, 1);
    app.config.markdown_code_word_wrap = Some(false);
    let code_b = md_demo_pixels(&mut app, 1);
    assert_ne!(code_a, code_b);

    app.config.markdown_math_align = Some(MathAlign::Center);
    app.config.markdown_mermaid_enabled = Some(true);
    let math_a = md_demo_pixels(&mut app, 2);
    app.config.markdown_math_align = Some(MathAlign::Left);
    app.config.markdown_mermaid_enabled = Some(false);
    let math_b = md_demo_pixels(&mut app, 2);
    assert_ne!(math_a, math_b);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn workspace_page_demos_sample_and_render_mode_changes() {
    use crate::view::settings::demo::workspace::{sample_file_tree_demo, sample_trash_link_demo};
    use plinth_config::{FileTreeSortOrder, LinkUpdatePolicy, TrashDestination};

    let trash_safe = sample_trash_link_demo(
        1300,
        true,
        TrashDestination::WorkspaceTrash,
        LinkUpdatePolicy::Always,
    );
    assert!(trash_safe.confirm_delete);
    assert_eq!(trash_safe.trash_dest, TrashDestination::WorkspaceTrash);
    assert!(trash_safe.action_progress > 0.45);

    let tree_sorted = sample_file_tree_demo(1200, FileTreeSortOrder::ModifiedDesc, false, true);
    assert_eq!(tree_sorted.sort_order, FileTreeSortOrder::ModifiedDesc);
    assert!(!tree_sorted.compact_folders && tree_sorted.outline);
    assert!(tree_sorted.pulse > 0.0);

    let dir = search_folder("settings-workspace-demos");
    let mut app = app_with(&dir, false);
    app.open_settings();
    app.settings.motion = None;
    app.settings_show_page(SettingsPage::Workspace);
    app.settings.demo_elapsed_ms = Some(1300);

    let ws_demo_pixels = |app: &mut App, idx: usize| -> Vec<u32> {
        app.settings_scroll_setting_into_view(if idx == 0 {
            Setting::ConfirmDelete
        } else {
            Setting::FileTreeSortOrder
        });
        paint(app);
        let slot = app.settings_layout().demos[idx].rect;
        let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
        let x0 = (slot.x * SCALE).round().max(0.0) as u32;
        let y0 = (slot.y * SCALE).round().max(0.0) as u32;
        let x1 = ((slot.right() * SCALE).round() as u32).min(image.width);
        let y1 = ((slot.bottom() * SCALE).round() as u32).min(image.height);
        let mut pixels = Vec::new();
        for y in y0..y1 {
            for x in x0..x1 {
                pixels.push(image.pixels[(y * image.width + x) as usize]);
            }
        }
        pixels
    };

    app.config.trash_destination = Some(TrashDestination::SystemTrash);
    app.config.auto_update_links_on_rename = Some(LinkUpdatePolicy::Always);
    let safety_a = ws_demo_pixels(&mut app, 0);
    app.config.trash_destination = Some(TrashDestination::WorkspaceTrash);
    app.config.auto_update_links_on_rename = Some(LinkUpdatePolicy::Never);
    let safety_b = ws_demo_pixels(&mut app, 0);
    assert_ne!(safety_a, safety_b);

    app.config.file_tree_sort_order = Some(FileTreeSortOrder::NameAsc);
    app.config.outline = Some(true);
    let tree_a = ws_demo_pixels(&mut app, 1);
    app.config.file_tree_sort_order = Some(FileTreeSortOrder::ModifiedDesc);
    app.config.outline = Some(false);
    let tree_b = ws_demo_pixels(&mut app, 1);
    assert_ne!(tree_a, tree_b);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn images_page_demo_samples_and_renders_mode_changes() {
    use crate::view::settings::demo::images::sample_image_insert_demo;
    use plinth_config::{ImageInsertAction, ImagePathStyle};

    let sampled = sample_image_insert_demo(
        1400,
        ImageInsertAction::CopyAlways,
        ImagePathStyle::DotSlash,
    );
    assert_eq!(sampled.action, ImageInsertAction::CopyAlways);
    assert_eq!(sampled.path_style, ImagePathStyle::DotSlash);
    assert!(sampled.progress > 0.35);

    let dir = search_folder("settings-images-demo");
    let mut app = app_with(&dir, false);
    app.open_settings();
    app.settings.motion = None;
    app.settings_show_page(SettingsPage::Images);
    app.settings.demo_elapsed_ms = Some(1400);

    let img_demo_pixels = |app: &mut App| -> Vec<u32> {
        app.settings_scroll_setting_into_view(Setting::ImageInsertAction);
        paint(app);
        let slot = app.settings_layout().demos[0].rect;
        let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
        let x0 = (slot.x * SCALE).round().max(0.0) as u32;
        let y0 = (slot.y * SCALE).round().max(0.0) as u32;
        let x1 = ((slot.right() * SCALE).round() as u32).min(image.width);
        let y1 = ((slot.bottom() * SCALE).round() as u32).min(image.height);
        let mut pixels = Vec::new();
        for y in y0..y1 {
            for x in x0..x1 {
                pixels.push(image.pixels[(y * image.width + x) as usize]);
            }
        }
        pixels
    };

    app.config.markdown_image_insert_action = Some(ImageInsertAction::CopyExternal);
    app.config.markdown_image_path_style = Some(ImagePathStyle::Relative);
    let a = img_demo_pixels(&mut app);
    app.config.markdown_image_insert_action = Some(ImageInsertAction::KeepPath);
    app.config.markdown_image_path_style = Some(ImagePathStyle::DotSlash);
    let b = img_demo_pixels(&mut app);
    assert_ne!(a, b);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sync_page_demo_and_status_summary_render_and_copy() {
    use crate::view::settings::demo::sync::sample_sync_demo;
    use plinth_config::SyncConflictPolicy;

    let auto = sample_sync_demo(1400, SyncConflictPolicy::AutoMerge, false);
    assert_eq!(auto.policy, SyncConflictPolicy::AutoMerge);
    assert!(auto.progress > 0.45);
    assert!(!auto.system_managed);

    let dir = search_folder("settings-sync-demo");
    let mut app = app_with(&dir, false);
    assert!(app.sync_status_summary_label().contains("·"));

    app.open_settings();
    app.settings.motion = None;
    app.settings_show_page(SettingsPage::Sync);
    app.settings.demo_elapsed_ms = Some(1400);

    let sync_demo_pixels = |app: &mut App| -> Vec<u32> {
        app.settings_scroll_setting_into_view(Setting::SyncConflictPolicy);
        paint(app);
        let slot = app.settings_layout().demos[0].rect;
        let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
        let x0 = (slot.x * SCALE).round().max(0.0) as u32;
        let y0 = (slot.y * SCALE).round().max(0.0) as u32;
        let x1 = ((slot.right() * SCALE).round() as u32).min(image.width);
        let y1 = ((slot.bottom() * SCALE).round() as u32).min(image.height);
        let mut pixels = Vec::new();
        for y in y0..y1 {
            for x in x0..x1 {
                pixels.push(image.pixels[(y * image.width + x) as usize]);
            }
        }
        pixels
    };

    app.config.sync_conflict_policy = Some(SyncConflictPolicy::AutoMerge);
    let a = sync_demo_pixels(&mut app);
    app.config.sync_conflict_policy = Some(SyncConflictPolicy::AlwaysAsk);
    let b = sync_demo_pixels(&mut app);
    assert_ne!(a, b);

    app.settings_open_result(Setting::SyncStatusOverview);
    paint(&mut app);
    click_part(&mut app, SettingsPart::Copy(Setting::SyncStatusOverview));
    assert!(
        app.clipboard_text()
            .unwrap_or_default()
            .contains("conflictPolicy")
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn export_page_demo_samples_and_renders_mode_changes() {
    use crate::view::settings::demo::export::sample_export_demo;
    use plinth_config::{ExportImageScale, PdfPageSize};

    let sampled = sample_export_demo(1400, PdfPageSize::A4, true, true, ExportImageScale::ThreeX);
    assert_eq!(sampled.page_size, PdfPageSize::A4);
    assert_eq!(sampled.scale, ExportImageScale::ThreeX);
    assert!(sampled.outline && sampled.header_footer && sampled.progress > 0.35);

    let dir = search_folder("settings-export-demo");
    let mut app = app_with(&dir, false);
    app.open_settings();
    app.settings.motion = None;
    app.settings_show_page(SettingsPage::ImportExport);
    app.settings.demo_elapsed_ms = Some(1400);

    let export_demo_pixels = |app: &mut App| -> Vec<u32> {
        app.settings_scroll_setting_into_view(Setting::ExportPdfPageSize);
        paint(app);
        let slot = app.settings_layout().demos[0].rect;
        let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
        let x0 = (slot.x * SCALE).round().max(0.0) as u32;
        let y0 = (slot.y * SCALE).round().max(0.0) as u32;
        let x1 = ((slot.right() * SCALE).round() as u32).min(image.width);
        let y1 = ((slot.bottom() * SCALE).round() as u32).min(image.height);
        let mut pixels = Vec::new();
        for y in y0..y1 {
            for x in x0..x1 {
                pixels.push(image.pixels[(y * image.width + x) as usize]);
            }
        }
        pixels
    };

    app.config.export_pdf_page_size = Some(PdfPageSize::A4);
    app.config.export_pdf_include_outline = Some(true);
    app.config.export_image_scale = Some(ExportImageScale::TwoX);
    let a = export_demo_pixels(&mut app);
    app.config.export_pdf_page_size = Some(PdfPageSize::A5);
    app.config.export_pdf_include_outline = Some(false);
    app.config.export_image_scale = Some(ExportImageScale::ThreeX);
    let b = export_demo_pixels(&mut app);
    assert_ne!(a, b);

    let _ = std::fs::remove_dir_all(&dir);
}
