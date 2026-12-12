//! 设置浮层与字号缩放的测试：模态行为、键盘遍历、鼠标命中、字体名校验、滚动、拖动、动画。

mod appearance;
mod search;
mod shortcuts;
mod startup;
#[cfg(feature = "experimental-modules")]
mod terminal;

use super::*;

#[test]
fn dragging_the_title_row_moves_the_card_and_keeps_it_in_the_window() {
    use web_time::{Duration, Instant};

    let dir = sample_folder("settings-drag");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.open_settings();
    app.settings.motion = None;
    paint(&mut app);
    let before = app.settings_layout();
    let window = app.layout.window;

    // 按住标题行的空白处拖动：卡片随鼠标移动，关闭按钮等部件跟着走。
    let header = before.header;
    let (x, y) = (header.x + header.w / 2.0, header.y + header.h / 2.0);
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(x - 100.0, y + 40.0);
    let moved = app.settings_layout();
    assert_eq!(
        (moved.card.x, moved.card.y),
        (before.card.x - 100.0, before.card.y + 40.0)
    );
    let close = moved.close;
    let at = (close.x + close.w / 2.0, close.y + close.h / 2.0);
    assert_eq!(app.settings_part_at(at.0, at.1), Some(SettingsPart::Close));

    // 拖动期间只重绘卡片，画面与完整绘制相同。
    paint(&mut app);
    assert!(app.settings.scroll_base.is_some());
    app.on_mouse_move(x - 120.0, y + 60.0);
    paint(&mut app);
    let reused = app
        .frame
        .renderer
        .as_ref()
        .unwrap()
        .image()
        .unwrap()
        .pixels
        .clone();
    assert!(
        app.settings_scroll_tick(Instant::now() + Duration::from_secs(1))
            .is_none()
    );
    paint(&mut app);
    let full = &app.frame.renderer.as_ref().unwrap().image().unwrap().pixels;
    let differ = (reused.iter().zip(full)).filter(|(a, b)| a != b).count();
    assert_eq!(differ, 0, "拖动时使用快照的画面与完整绘制不同");

    // 拖得再远，卡片也停在窗口四周的边距以内。
    app.on_mouse_move(-5000.0, -5000.0);
    app.on_mouse_up(MouseButton::Left);
    let card = app.settings_layout().card;
    assert_eq!(
        (card.x, card.y),
        (window.x + SETTINGS_MARGIN, window.y + SETTINGS_MARGIN)
    );

    // 按住时关闭设置，拖动随之结束。
    let strip = app.settings_layout().title_strip();
    app.on_mouse_move(strip.x + 4.0, strip.y + strip.h / 2.0);
    app.on_mouse_down(MouseButton::Left);
    assert!(app.settings_dragging());
    app.close_settings();
    assert!(!app.settings_dragging());
    app.on_mouse_up(MouseButton::Left);

    // 关闭后再打开，卡片仍在原处；点在卡片外照常关闭。
    app.open_settings();
    assert_eq!(app.settings_layout().card, card);
    app.on_mouse_move(window.right() - 5.0, window.bottom() - 5.0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert!(!app.settings.open);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn scrolling_settings_reuses_the_window_below_and_looks_the_same() {
    use web_time::{Duration, Instant};

    let dir = sample_folder("settings-scroll-base");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.open_settings();
    app.settings.motion = None;
    paint(&mut app);
    assert!(app.settings.scroll_base.is_none());

    // 第一帧完整绘制并保存快照。
    app.settings_scroll_by(-10.0);
    paint(&mut app);
    assert!(app.settings.scroll_base.is_some());
    let window = app.layout.window;
    let scale = app.frame.renderer.as_ref().unwrap().scale_factor();
    assert!(app.settings_reuses_base(window, scale));

    // 之后的帧使用快照，画面与完整绘制相同。
    app.settings_scroll_by(-30.0);
    paint(&mut app);
    let reused = app
        .frame
        .renderer
        .as_ref()
        .unwrap()
        .image()
        .unwrap()
        .pixels
        .clone();

    // 停止滚动后释放快照并重绘。
    let now = Instant::now();
    assert!(app.settings_scroll_tick(now).is_some());
    assert!(app.settings.scroll_base.is_some());
    assert_eq!(app.settings_scroll_tick(now + Duration::from_secs(1)), None);
    assert!(app.settings.scroll_base.is_none());
    assert!(!app.settings_reuses_base(window, scale));
    paint(&mut app);
    let full = &app.frame.renderer.as_ref().unwrap().image().unwrap().pixels;
    let differ = (reused.iter().zip(full)).filter(|(a, b)| a != b).count();
    assert_eq!(differ, 0, "使用快照的画面与完整绘制不同");

    // 关闭设置时释放快照。
    app.settings_scroll_by(-10.0);
    paint(&mut app);
    app.close_settings();
    assert!(app.settings.scroll_base.is_none());
    assert_eq!(app.settings.scrolled_at, None);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn zoom_scales_the_whole_window_in_steps() {
    let dir = search_folder("ui-zoom");
    let mut app = app_with(&dir, false);
    paint(&mut app);
    let window = app.layout.window;
    let scale = |app: &App| app.frame.renderer.as_ref().unwrap().scale_factor();
    let base = scale(&app);

    // 放大一档：渲染倍数变大，窗口的逻辑尺寸按比例变小；字号不变。
    app.step_zoom(Some(true));
    assert_eq!(app.config.ui_zoom, Some(110));
    assert_eq!(app.status.message.as_deref(), Some("界面缩放 110%"));
    assert!((scale(&app) - base * 1.1).abs() < 1e-4);
    assert!((app.layout.window.w - window.w / 1.1).abs() < 0.01);
    assert_eq!(app.fonts.code, CODE_FONT);

    // 配置中写了档位以外的值：移到该方向上最近的档位。
    app.config.ui_zoom = Some(117);
    app.step_zoom(Some(true));
    assert_eq!(app.config.ui_zoom, Some(125));
    app.config.ui_zoom = Some(117);
    app.step_zoom(Some(false));
    assert_eq!(app.config.ui_zoom, Some(110));

    // 已到上限时不变，并在状态栏提示。
    app.set_zoom(200);
    app.step_zoom(Some(true));
    assert_eq!(app.config.ui_zoom, Some(200));
    assert!(
        app.status
            .message
            .as_deref()
            .is_some_and(|m| m.contains("无法继续调整"))
    );

    // 还原：配置中不再记录，窗口回到原来的逻辑尺寸。
    app.step_zoom(None);
    assert_eq!(app.config.ui_zoom, None);
    assert_eq!(scale(&app), base);
    assert_eq!(app.layout.window, window);

    // 直接设置缩放档位：写入配置并按比例缩放。
    app.set_zoom(150);
    assert_eq!(app.config.ui_zoom, Some(150));
    assert!((scale(&app) - base * 1.5).abs() < 1e-4);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn long_descriptions_wrap_and_make_the_row_taller() {
    use crate::theme::{SETTINGS_DESC_LINE, SETTINGS_DESC_LINES, SETTINGS_ROW_TALL};

    let dir = search_folder("settings-wrap");
    let mut app = app_with(&dir, false);
    app.open_settings();
    app.settings_show_page(SettingsPage::Editor);
    let row = |app: &mut App, setting: Setting| {
        app.settings_show_page(setting.page().unwrap());
        app.settings_layout().row(setting).unwrap().row
    };

    // 默认大小的窗口中各项说明都放得下一行。
    assert_eq!(row(&mut app, Setting::WholeLines).h, SETTINGS_ROW_TALL);
    assert_eq!(row(&mut app, Setting::ConfirmClose).h, SETTINGS_ROW_TALL);

    // 放大界面后可用宽度变小：较长的说明折成两行，该行加高一行的行距，不超过上限；短说明仍是
    // 一行。
    app.set_zoom(200);
    let h = row(&mut app, Setting::WholeLines).h;
    let most = SETTINGS_ROW_TALL + (SETTINGS_DESC_LINES - 1) as f32 * SETTINGS_DESC_LINE;
    assert!(
        h >= SETTINGS_ROW_TALL + SETTINGS_DESC_LINE && h <= most,
        "{h}"
    );
    assert_eq!(row(&mut app, Setting::ConfirmClose).h, SETTINGS_ROW_TALL);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn settings_is_a_modal_over_the_whole_window() {
    let dir = search_folder("settings-modal");
    let mut app = app_with(&dir.join("a.txt"), false);
    let tabs = app.editor.documents.len();

    app.open_settings();
    assert!(app.settings.open);
    // 设置不是标签：标签数量不变，当前文档仍是原来的文档。
    assert_eq!(app.editor.documents.len(), tabs);
    assert_eq!(app.editor.active().unwrap().name(), "a.txt");

    // 卡片相对整个窗口居中，而不是相对编辑区居中（遮罩覆盖侧栏和编辑区）。
    let layout = app.settings_layout();
    let window = app.layout.window;
    let editor = app.layout.editor;
    assert!((layout.card.x + layout.card.w / 2.0 - window.w / 2.0).abs() <= 1.0);
    assert!((layout.card.x + layout.card.w / 2.0 - (editor.x + editor.w / 2.0)).abs() > 50.0);

    // 模态：下层的文件树和编辑区不响应悬停；按键不会修改文档。
    let tree = app.layout.tree;
    app.on_mouse_move(tree.x + 4.0, tree.y + 4.0);
    assert_eq!(app.pointer.hover, Hover::None);
    let before = app.editor.active().unwrap().revision;
    app.edit_field(|f| f.insert("x"));
    assert_eq!(app.editor.active().unwrap().revision, before);

    // 点击遮罩关闭设置，焦点回到编辑区；该次点击不传递到下层。
    click(&mut app, (window.x + 4.0, window.bottom() - 4.0));
    assert!(!app.settings.open);
    assert_eq!(app.focus, Focus::Editor);

    // 关闭按钮同样可以关闭设置。
    app.open_settings();
    let close = settings_point(&app, SettingsPart::Close);
    click(&mut app, close);
    assert!(!app.settings.open);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn settings_keyboard_walks_every_item_and_adjusts() {
    let dir = search_folder("settings-keys");
    let mut app = app_with(&dir, false);
    // 终端模块开启时才列出「终端」页。
    app.config.terminal_enabled = Some(true);
    app.config.experimental_agent = Some(true);
    app.open_settings();

    // 从第一页走到最后一页，越过一页的末项时自动换页，到达末尾后不再移动。
    let mut seen = vec![app.settings.selected];
    for _ in 0..Setting::all(app.settings_modules()).len() + 2 {
        app.settings_move(true);
        if seen.last() != Some(&app.settings.selected) {
            seen.push(app.settings.selected);
        }
    }
    assert_eq!(seen, Setting::all(app.settings_modules()));
    #[cfg(feature = "experimental-modules")]
    {
        assert_eq!(app.settings.selected, Setting::AgentHookCommand);
        assert_eq!(app.settings_layout().page, SettingsPage::Agent);
        // 快捷键排在终端和 Agent 之前，向上走过两页后聚焦其搜索框。
        let trailing_items: usize = [SettingsPage::Terminal, SettingsPage::Agent]
            .into_iter()
            .flat_map(|page| page.sections())
            .map(|section| section.items.len())
            .sum();
        for _ in 0..trailing_items {
            app.settings_move(false);
        }
    }
    assert_eq!(app.settings.selected, Setting::KeySearch);
    assert_eq!(app.settings_layout().page, SettingsPage::Keys);
    assert_eq!(app.focus, Focus::KeySearch);
    app.settings_move(false);
    assert_eq!(app.focus, Focus::Settings);
    #[cfg(all(not(target_arch = "wasm32"), feature = "experimental-modules"))]
    assert_eq!(app.settings.selected, Setting::ExportPandocPath);
    #[cfg(any(target_arch = "wasm32", not(feature = "experimental-modules")))]
    assert_eq!(app.settings.selected, Setting::ExportMarkdownFrontMatter);

    // 主题：← → 在三个选项之间切换，到头后不再变化。
    app.settings_show_page(SettingsPage::Appearance);
    assert_eq!(app.settings.selected, Setting::Theme);
    app.set_theme_choice(ThemeChoice::Auto);
    app.settings_step(true);
    assert_eq!(app.theme_choice, ThemeChoice::Light);
    assert!(!app.palette.dark);
    app.settings_step(true);
    assert_eq!(app.theme_choice, ThemeChoice::Dark);
    assert!(app.palette.dark);
    app.settings_step(true);
    assert_eq!(app.theme_choice, ThemeChoice::Dark);

    // 浅/深主题、导入与打开目录按钮：顺次经过后到达「正文字体」。
    for expected in [
        Setting::LightTheme,
        Setting::DarkTheme,
        Setting::InstallTheme,
        Setting::ThemesDirectory,
        Setting::BodyFont,
    ] {
        app.settings_move(true);
        assert_eq!(app.settings.selected, expected);
    }

    // 从源码字体移到字号：→ 加 1；到达上限后不再变化，对应一侧的按钮变淡。
    app.settings_open_result(Setting::EditorFont);
    app.settings_move(true);
    assert_eq!(app.settings.selected, Setting::EditorSize);
    let before = app.fonts.code;
    app.settings_step(true);
    assert_eq!(app.fonts.code, before + 1.0);
    for _ in 0..40 {
        app.settings_step(true);
    }
    assert_eq!(
        app.config.editor_size,
        Some(*Config::EDITOR_SIZE_RANGE.end())
    );
    assert!(app.setting_value(Setting::EditorSize).2);

    // 测试环境没有配置路径，这些改动都不会写入磁盘。
    assert!(app.store.config_path.is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn settings_mouse_controls_use_the_same_geometry_as_drawing() {
    let dir = search_folder("settings-mouse");
    let mut app = app_with(&dir, false);
    app.open_settings();
    paint(&mut app);

    // 点击分类栏切换到编辑器。
    click_part(&mut app, SettingsPart::Page(SettingsPage::Editor));
    assert_eq!(app.settings_layout().page, SettingsPage::Editor);
    app.settings_scroll_setting_into_view(Setting::EditorSize);
    let before = app.fonts.code;
    click_part(&mut app, SettingsPart::Increase(Setting::EditorSize));
    assert_eq!(app.fonts.code, before + 1.0);
    click_part(&mut app, SettingsPart::Decrease(Setting::EditorSize));
    assert_eq!(app.fonts.code, before);

    // 悬停在加号上：记录悬停的是哪个控件。
    app.settings_scroll_setting_into_view(Setting::TabWidth);
    let (x, y) = settings_point(&app, SettingsPart::Increase(Setting::TabWidth));
    app.on_mouse_move(x, y);
    assert_eq!(
        app.settings.hover,
        Some(SettingsPart::Increase(Setting::TabWidth))
    );

    click_part(&mut app, SettingsPart::Page(SettingsPage::Appearance));
    click_part(&mut app, SettingsPart::Theme(ThemeChoice::Dark));
    assert_eq!(app.theme_choice, ThemeChoice::Dark);

    // 点击「字体大小」弹出菜单，选择「自定义…」后进入输入框。
    click_part(&mut app, SettingsPart::Field(Setting::MarkdownFontSize));
    assert!(matches!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(MenuTarget::MarkdownFontSize)
    ));
    app.run_menu_command(MenuCommand::MarkdownFontSizeCustom);
    assert_eq!(app.focus, Focus::Setting);
    assert!(matches!(
        &app.settings.editing,
        Some((Setting::MarkdownFontSize, _))
    ));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn settings_menu_trigger_fits_the_current_value() {
    use crate::theme::{SETTINGS_GLYPH_PAD, SETTINGS_POPUP_ARROW_W, SETTINGS_POPUP_INSET};

    let mut app = blank_app(false);
    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    let setting = Setting::BodyFont;
    let part = SettingsPart::Action(setting);
    let control = |app: &App| app.settings_layout().row(setting).unwrap().control;

    let automatic = control(&app);
    app.config.markdown_body_font = Some("Menlo".to_owned());
    paint(&mut app);
    let shorter = control(&app);
    let w = app
        .frame
        .renderer
        .as_ref()
        .unwrap()
        .measure(FontKind::Ui, app.fonts.ui, "Menlo");
    assert_eq!(
        shorter.w,
        (w + SETTINGS_POPUP_INSET + SETTINGS_POPUP_ARROW_W + SETTINGS_GLYPH_PAD).ceil()
    );
    assert!(shorter.x > automatic.x);
    assert_eq!(shorter.right(), automatic.right());
    let y = shorter.y + shorter.h / 2.0;
    assert_eq!(app.settings_part_at(automatic.x + 1.0, y), None);
    assert_eq!(app.settings_part_at(shorter.x + 1.0, y), Some(part));
    click_part(&mut app, part);
    assert!(matches!(
        app.overlays.context_menu.as_ref().map(|menu| &menu.target),
        Some(MenuTarget::BodyFont)
    ));
}

#[test]
fn settings_pages_are_listed_on_the_left() {
    let dir = search_folder("settings-pages");
    let mut app = app_with(&dir, false);
    app.open_settings();
    paint(&mut app);

    // 模块关闭时不列出它的那一页。
    let pages: Vec<SettingsPage> = (app.settings_layout().pages.iter())
        .map(|&(page, _)| page)
        .collect();
    assert_eq!(
        pages,
        [
            SettingsPage::General,
            SettingsPage::Appearance,
            SettingsPage::Editor,
            SettingsPage::Workspace,
            SettingsPage::ImportExport,
            SettingsPage::Keys,
        ]
    );

    // 分类栏列出每一页，每页只放属于该页的设置项；所有页合起来恰好是全部设置，不遗漏也不重复。
    app.config.terminal_enabled = Some(true);
    app.config.experimental_agent = Some(true);
    app.config.experimental_extensions = Some(true);
    let layout = app.settings_layout();
    let expected_pages: Vec<SettingsPage> = SettingsPage::listed(app.settings_modules()).collect();
    #[cfg(feature = "experimental-modules")]
    assert_eq!(expected_pages, SettingsPage::ALL);
    assert_eq!(
        layout
            .pages
            .iter()
            .map(|&(page, _)| page)
            .collect::<Vec<_>>(),
        expected_pages
    );
    for &(_, row) in &layout.pages {
        assert!(layout.nav.contains(row.x, row.y) && row.right() <= layout.nav.right());
    }
    let mut listed = Vec::new();
    for page in expected_pages {
        let view = crate::layout::SettingsView {
            page,
            query: "",
            terminal: 1.0,
            agent: 1.0,
            extensions: 1.0,
            modules: app.settings_modules(),
            editing: None,
            scroll: 0.0,
            offset: (0.0, 0.0),
            theme_mixer_active: false,
            sync_folders: &[],
        };
        let layout = SettingsLayout::compute(app.layout.window, &view, &mut |_| 0.0);
        for row in &layout.rows {
            assert_eq!(row.setting.page(), Some(page));
            let in_group = layout
                .groups
                .iter()
                .any(|g| g.contains(row.row.x + 1.0, row.row.y + 1.0));
            assert_eq!(
                in_group,
                row.setting.control() != SettingControl::Action && !row.setting.is_theme_action()
            );
            assert!(row.row.x >= layout.nav.right(), "设置项不压到分类栏上");
        }
        listed.extend(layout.rows.iter().map(|r| r.setting));
        // 快捷键页没有设置项，只有搜索框。
        if page == SettingsPage::Keys {
            listed.push(Setting::KeySearch);
        }
    }
    assert_eq!(listed, Setting::all(app.settings_modules()));

    // 悬停在分类栏的一项上时记录该项；点击后换页，选中该页的第一项，滚动位置回到顶部。
    let (x, y) = settings_point(&app, SettingsPart::Page(SettingsPage::Editor));
    app.on_mouse_move(x, y);
    assert_eq!(
        app.settings.hover,
        Some(SettingsPart::Page(SettingsPage::Editor))
    );
    app.settings.scroll = 30.0;
    click_part(&mut app, SettingsPart::Page(SettingsPage::Editor));
    assert_eq!(app.settings.selected, Setting::SelectionToolbar);
    assert_eq!(app.settings.scroll, 0.0);
    assert!(app.settings.open);

    // 字体名无效时点击同一页的其他控件：输入退回原值，出错原因留在该行，这次点击仍然生效。
    let missing = |app: &mut App| {
        app.settings_start_editing(Setting::EditorFont);
        app.edit_field(|f| {
            f.select_all();
            f.insert("绝对不存在的字体 ZZZ")
        });
    };
    app.settings_scroll_setting_into_view(Setting::TabWidth);
    missing(&mut app);
    let tab_width = app.editor.tab_width;
    click_part(&mut app, SettingsPart::Increase(Setting::TabWidth));
    assert_eq!(app.editor.tab_width, tab_width + 1);
    assert!(app.settings.editing.is_none());
    assert_eq!(app.config.editor_font, None);
    assert!(matches!(
        &app.settings.error,
        Some((Setting::EditorFont, _))
    ));
    assert_eq!(app.focus, Focus::Settings);

    // `Tab` 同样离开输入框，移到下一项。
    missing(&mut app);
    app.settings_move(true);
    assert!(app.settings.editing.is_none());
    assert_eq!(app.config.editor_font, None);
    assert_ne!(app.settings.selected, Setting::EditorFont);

    // 点击其他页：仍然换页，出错原因随之清除。
    missing(&mut app);
    click_part(&mut app, SettingsPart::Page(SettingsPage::Appearance));
    assert_eq!(app.settings_layout().page, SettingsPage::Appearance);
    assert!(app.settings.editing.is_none());
    assert_eq!(app.config.editor_font, None);
    assert_eq!(app.settings.error, None);
    app.settings_show_page(SettingsPage::Editor);

    // 换页时卡片大小不变。
    let editor = app.settings_layout().card;
    app.settings_show_page(SettingsPage::Appearance);
    assert_eq!(app.settings_layout().card, editor);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn settings_body_scrolls_when_the_window_is_short() {
    let dir = search_folder("settings-scroll");
    let mut app = app_with(&dir, false);
    app.open_settings();
    // 搜索没有匹配项时，正文放得下，滚轮不滚动内容。
    app.settings.search.set_text("没有这一项");
    app.settings_search_changed();
    let body = app.settings_layout().body;
    app.on_mouse_move(body.x + 20.0, body.y + 20.0);
    app.on_wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(
        0.0, -200.0,
    )));
    assert_eq!(app.settings.scroll, 0.0);

    // 窗口变矮后可以滚动，到底即停；文档本身不动。
    app.settings_show_page(SettingsPage::Appearance);
    app.layout.window.h = 280.0;
    let body = app.settings_layout().body;
    app.on_mouse_move(body.x + 20.0, body.y + 20.0);
    app.on_wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(
        0.0, -2000.0,
    )));
    let max = app.settings_layout().max_scroll();
    assert!(max > 0.0);
    assert_eq!(app.settings.scroll, max);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn settings_open_from_the_shortcut_without_a_tab() {
    let dir = search_folder("settings-shortcut");
    let mut app = app_with(&dir, false);
    assert!(app.editor.active.is_none(), "只开了目录，没有标签");
    paint(&mut app);

    // 顶栏右端没有按钮：标签栏一直延伸到右端。
    assert_eq!(app.layout.tabs.right(), app.layout.top_bar.right() - 8.0);

    // ⌘,（其他系统上是 Ctrl+,）在任何地方都能打开设置；macOS 的菜单栏「设置…」走同一个动作。
    assert!(app.run_action(crate::keymap::Action::Settings));
    assert!(app.settings.open);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn scrolled_rows_stay_under_the_header() {
    let dir = search_folder("settings-scroll-clip");
    let mut app = app_with(&dir, false);
    app.frame.renderer =
        Some(Renderer::offscreen(820.0, 420.0, SCALE, app.palette.frame_bg, None, None).unwrap());
    app.open_settings();
    app.settings_show_page(SettingsPage::Editor);
    app.relayout();

    // 滚动到某一行压在标题下沿上。
    let layout = app.settings_layout();
    let target = layout.row(Setting::WordWrap).unwrap().row;
    app.settings.scroll = target.y - layout.body.y + 20.0;
    assert!(app.settings.scroll <= app.settings_layout().max_scroll());
    paint(&mut app);

    // 标题下沿的一条像素带（标题文字和关闭按钮下方）只应有底色。
    let layout = app.settings_layout();
    let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
    let px = |x: f32, y: f32| {
        let (x, y) = ((x * SCALE) as u32, (y * SCALE) as u32);
        image.pixels[(y * image.width + x) as usize]
    };
    let body = layout.body;
    let first = px(body.x + 1.0, body.y - 7.0);
    for y in [body.y - 7.0, body.y - 4.0, body.y - 1.5] {
        for x in (body.x as i32 + 1..body.right() as i32 - 1).step_by(3) {
            assert_eq!(px(x as f32, y), first, "({x}, {y}) 画到了标题里");
        }
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_settings_scrollbar_can_be_dragged() {
    use crate::layout::{Scrollbar, settings_thumb};

    // 回归：设置页的滚动条悬停时会显示，按下却拖不动。快捷键页和其他页各试一次。
    let mut app = blank_app(false);
    app.open_settings();
    click_part(&mut app, SettingsPart::Page(SettingsPage::Keys));
    paint(&mut app);
    // 外观页的两组主题各有两排，窗口变矮后一定放不下。
    for page in [SettingsPage::Keys, SettingsPage::Appearance] {
        if page != SettingsPage::Keys {
            app.settings_show_page(page);
            app.layout.window.h = 280.0;
            paint(&mut app);
        }
        let (area, max) = app.settings_scroll_area();
        assert!(max > 0.0, "{page:?}");
        let selected = app.settings.selected;
        let x = area.right() - 3.0;

        // 悬停认滚动条；按住滑块拖到底再拖回顶，下方的设置项不被选中。
        let thumb = settings_thumb(area, app.settings.scroll, max).unwrap();
        app.on_mouse_move(x, thumb.y + 2.0);
        assert_eq!(
            app.pointer.hover,
            Hover::Scrollbar(Scrollbar::Settings),
            "{page:?}"
        );
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_move(x, area.bottom() + 40.0);
        assert_eq!(app.settings.scroll, max, "{page:?}");
        app.on_mouse_move(x, area.y - 40.0);
        assert_eq!(app.settings.scroll, 0.0, "{page:?}");
        app.on_mouse_up(MouseButton::Left);
        assert_eq!(app.settings.selected, selected, "{page:?}");

        // 按在轨道上滑块以外的地方：滑块跳到鼠标处。
        app.on_mouse_move(x, area.bottom() - 6.0);
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_up(MouseButton::Left);
        assert!(app.settings.scroll > max / 2.0, "{page:?}");
        app.settings.scroll = 0.0;
    }
}

#[test]
fn the_keys_page_lists_searches_and_records() {
    crate::app::snapshot::use_vscode_keys();
    use crate::keymap::{Action, KeyCode, Mods, Stroke};

    let mut app = blank_app(false);
    app.open_settings();
    click_part(&mut app, SettingsPart::Page(SettingsPage::Keys));
    // 进入该页时焦点就在搜索框。
    assert_eq!(app.focus, Focus::KeySearch);
    paint(&mut app);
    let all = app.keys_layout().rows.len();
    assert!(all > 50, "{all}");
    let actions = |app: &App| {
        let keys = app.keys_layout();
        keys.rows().map(|(_, r)| r.action).collect::<Vec<_>>()
    };

    // 按名称搜索，中文名和英文名都可以。
    app.edit_field(|f| f.insert("行注释"));
    assert_eq!(actions(&app), [Action::ToggleComment]);
    // Esc 先清空搜索框，搜索框为空时才关闭设置。
    app.keys_page_stroke(Stroke {
        key: KeyCode::Escape,
        mods: Mods::NONE,
    });
    assert_eq!(app.keys_layout().rows.len(), all);
    assert!(app.settings.open);

    // 录制按键：按下的键写入搜索框并据此查找对应命令，按下的键本身不执行。
    click_part(&mut app, SettingsPart::Record);
    assert!(app.settings.recording);
    let cmd = if cfg!(target_os = "macos") {
        Mods::META
    } else {
        Mods::CTRL
    };
    for key in ['k', 's'] {
        app.keys_page_stroke(Stroke {
            key: KeyCode::Char(key),
            mods: cmd,
        });
    }
    assert_eq!(actions(&app), [Action::KeyboardShortcuts]);
    assert!(app.settings.open);
    app.keys_page_stroke(Stroke {
        key: KeyCode::Escape,
        mods: Mods::NONE,
    });
    assert!(!app.settings.recording);
    // 停止录制后，搜索框中仍保留录下的按键。
    assert_eq!(actions(&app), [Action::KeyboardShortcuts]);

    // 滚动到底：列表的最后一行完全露出。
    app.edit_field(|f| {
        f.set_text("");
        true
    });
    app.settings_scroll_by(-1e6);
    let keys = app.keys_layout();
    let last = keys.rows.last().unwrap().0;
    assert!(last.bottom() <= keys.list.bottom());
    assert!(app.settings.scroll > 0.0);
}

#[test]
fn settings_scales_in_and_fades_out() {
    use crate::app::animation::{Clock, DIALOG_IN, DIALOG_OUT};

    let dir = search_folder("settings-motion");
    let mut app = app_with(&dir, true);
    app.open_settings();
    let rest = app.settings_layout().card;

    // 出现途中：卡片整张淡入、放大（缩放只作用于绘制），点击仍按原位置命中。第一帧照常绘制
    // 并保存快照，之后的帧直接使用快照。
    app.settings.motion = Some((true, Clock::frozen(DIALOG_IN / 3, DIALOG_IN)));
    app.settings.cache = None;
    assert_eq!(app.settings_layout().card, rest);
    assert!(app.animating());
    paint(&mut app);
    assert!(app.settings.cache.is_some());
    let mut renderer = app.frame.renderer.take().unwrap();
    let mut cached = false;
    renderer.draw(|frame| cached = crate::view::tests::settings_draw_cached(&mut app, frame));
    app.frame.renderer = Some(renderer);
    assert!(cached);

    // 关闭：键盘和鼠标立即回到主界面，浮层继续绘制淡出，结束后才移除。
    app.close_settings();
    assert!(!app.settings.open);
    app.settings.motion = Some((false, Clock::frozen(DIALOG_OUT / 2, DIALOG_OUT)));
    assert_eq!(app.settings_layout().card, rest);
    assert!(app.animating());
    paint(&mut app);
    app.settings.motion = Some((false, Clock::frozen(DIALOG_OUT, DIALOG_OUT)));
    app.settle_animations();
    assert!(app.settings.motion.is_none());
    assert!(app.settings.cache.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 截图：设置浮层出现到四分之一（整张淡入、放大）；「模式」从跟随系统换到深色，
/// 凸起的那一段滑到一半。
#[test]
#[ignore]
fn shoot_settings_motion() {
    use crate::app::animation::{Clock, DIALOG_IN, VIEW_SLIDE};

    let dir = search_folder("settings-motion-shot");
    let mut app = app_with(&dir, true);
    app.open_settings();
    app.settings.motion = Some((true, Clock::frozen(DIALOG_IN / 4, DIALOG_IN)));
    shoot(&mut app, "settings-opening");
    app.settings.motion = None;
    app.theme_choice = ThemeChoice::Dark;
    app.settings.mode_slide = Some((ThemeChoice::Auto, Clock::frozen(VIEW_SLIDE / 4, VIEW_SLIDE)));
    shoot(&mut app, "settings-mode-slide");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 测量：设置浮层出现动画途中绘制一帧的耗时（与不在动画中时对比）。
///
/// `paint` 每次绘制两帧，实际一帧的耗时是打印值的一半。运行
/// `cargo test --release -- --ignored measure_settings_motion --nocapture` 查看结果。
#[test]
#[ignore]
fn measure_settings_motion() {
    use crate::app::animation::{Clock, DIALOG_IN};
    use web_time::Instant;

    let dir = search_folder("settings-motion-measure");
    let mut app = app_with(&dir, true);
    app.open_settings();
    let time = |app: &mut App| {
        paint(app);
        let start = Instant::now();
        for _ in 0..20 {
            paint(app);
        }
        start.elapsed() / 20
    };
    let still = time(&mut app);
    app.settings.motion = Some((true, Clock::frozen(DIALOG_IN / 3, DIALOG_IN)));
    let moving = time(&mut app);
    println!("静止 {still:?}，动画中 {moving:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn general_settings_shows_the_version_and_the_update_state() {
    use crate::plinth::UpdateState;

    let dir = sample_folder("settings-about");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.open_settings();
    paint(&mut app);
    assert_eq!(app.settings_layout().page, SettingsPage::General);
    paint(&mut app);
    let layout = app.settings_layout();
    for setting in [
        Setting::Version,
        Setting::Updates,
        Setting::CheckUpdates,
        Setting::UpdateChannel,
    ] {
        assert!(layout.row(setting).is_some(), "{setting:?}");
    }
    assert_eq!(Setting::CheckUpdates.page(), Some(SettingsPage::General));
    assert_eq!(Setting::UpdateChannel.page(), Some(SettingsPage::General));

    // 切换更新通道：打开「更新通道」菜单并在 Stable / Beta 间切换。
    app.open_context_menu(MenuTarget::UpdateChannel, (100.0, 100.0));
    app.run_menu_command(MenuCommand::UpdateChannel(1));
    assert_eq!(
        app.config.update_channel,
        Some(plinth_config::UpdateChannel::Beta)
    );
    assert_eq!(
        app.effective_update_channel(),
        plinth_config::UpdateChannel::Beta
    );
    assert_eq!(
        app.settings_popup_label(Setting::UpdateChannel),
        crate::layout::update_channel_label(plinth_config::UpdateChannel::Beta)
    );
    app.open_context_menu(MenuTarget::UpdateChannel, (100.0, 100.0));
    app.run_menu_command(MenuCommand::UpdateChannel(0));
    assert_eq!(
        app.config.update_channel,
        Some(plinth_config::UpdateChannel::Stable)
    );
    assert_eq!(
        app.effective_update_channel(),
        plinth_config::UpdateChannel::Stable
    );
    app.settings_open_result(Setting::Version);
    let (x, y) = settings_point(&app, SettingsPart::Copy(Setting::Version));
    assert_eq!(
        app.settings_part_at(x, y),
        Some(SettingsPart::Copy(Setting::Version))
    );
    click_part(&mut app, SettingsPart::Copy(Setting::Version));
    assert_eq!(
        app.clipboard.copied.as_deref(),
        Some(&*crate::layout::version_label())
    );
    assert_eq!(app.settings.selected, Setting::Version);

    // 当前版本不检查更新时按钮点了没有反应；能检查时点了交给 Sparkle（测试里不启用）。
    assert!(!app.can_check_updates());
    app.settings_open_result(Setting::Updates);
    click_part(&mut app, SettingsPart::Action(Setting::Updates));
    assert_eq!(app.settings.selected, Setting::Updates);
    assert!(app.overlays.context_menu.is_none());
    *app.link.shared.update_state.borrow_mut() = UpdateState::Found("0.1.400".into());
    assert!(app.can_check_updates());
    *app.link.shared.update_state.borrow_mut() = UpdateState::Checking;
    assert!(!app.can_check_updates());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn general_settings_links_out_and_hides_unavailable_updates() {
    use crate::layout::{about_link, about_value};
    use crate::plinth::UpdateState;

    let dir = search_folder("settings-about-links");
    let mut app = app_with(&dir, false);
    app.open_settings();
    app.settings_show_page(SettingsPage::General);

    // 链接取自 Cargo.toml：显示名去掉协议和 github.com，许可证链接到仓库中的全文。
    let value = |setting| about_value(setting).unwrap();
    assert_eq!(value(Setting::Website), "DEEIX-AI/plinth");
    assert_eq!(value(Setting::Repository), "DEEIX-AI/plinth");
    assert_eq!(value(Setting::License), "Apache-2.0");
    assert_eq!(
        about_link(Setting::License).as_deref(),
        Some("https://github.com/DEEIX-AI/plinth/blob/HEAD/LICENSE")
    );
    assert_eq!(about_link(Setting::Version), None);

    // 版本号和链接只有文字那一块可点，控件左侧的空白不算。
    for (setting, part) in [
        (Setting::Version, SettingsPart::Copy(Setting::Version)),
        (Setting::Website, SettingsPart::Link(Setting::Website)),
    ] {
        app.settings_open_result(setting);
        let (x, y) = settings_point(&app, part);
        assert_eq!(app.settings_part_at(x, y), Some(part));
    }
    let control = app.settings_layout().row(Setting::Website).unwrap().control;
    let y = control.y + control.h / 2.0;
    assert_eq!(app.settings_part_at(control.x + 2.0, y), None);

    // 不支持应用内更新时不显示「检查更新」按钮，也点不到。
    app.settings_open_result(Setting::Updates);
    let button = app.settings_layout().row(Setting::Updates).unwrap().control;
    let (x, y) = (button.x + button.w / 2.0, button.y + button.h / 2.0);
    *app.link.shared.update_state.borrow_mut() = UpdateState::Off;
    assert_eq!(app.settings_part_at(x, y), None);
    *app.link.shared.update_state.borrow_mut() = UpdateState::Idle;
    assert_eq!(
        app.settings_part_at(x, y),
        Some(SettingsPart::Action(Setting::Updates))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn line_numbers_and_the_status_bar_can_be_hidden() {
    let dir = sample_folder("settings-chrome");
    let mut app = app_with(&dir.join("short.rs"), false);
    paint(&mut app);
    let (gutter, text, editor_bottom) = (
        app.layout.gutter.w,
        app.layout.text.w,
        app.layout.editor.bottom(),
    );
    assert!(!app.hits.status.is_empty());

    // 行号：行号栏变窄，文字区域变宽，折叠箭头和书签的空白还在。
    assert!(app.switch_on(Setting::LineNumbers));
    assert!(app.run_action(crate::keymap::Action::ToggleLineNumbers));
    assert!(!app.switch_on(Setting::LineNumbers));
    assert_eq!(app.config.line_numbers, Some(false));
    assert_eq!(app.layout.gutter.w, 2.0 * crate::theme::GUTTER_PADDING);
    assert!(app.layout.gutter.w < gutter);
    assert!(app.layout.text.w > text);
    paint(&mut app);

    // 状态栏：隐藏后高度归零，编辑区贴到底边，点不到状态栏上的项。
    assert!(app.status_bar_shown());
    assert!(app.run_action(crate::keymap::Action::ToggleStatusBar));
    assert_eq!(app.config.status_bar, Some(false));
    assert_eq!(app.layout.status.h, 0.0);
    assert!(app.layout.editor.bottom() > editor_bottom);
    paint(&mut app);
    assert!(app.hits.status.is_empty());
    assert!(app.hits.crumbs.is_empty());

    // 短提示本来显示在状态栏上，隐藏后改到右上角。
    app.flash("copied");
    assert_eq!(app.status.message, None);
    assert_eq!(app.notice.text.as_deref(), Some("copied"));

    // 命令面板能把它们打开回来。
    assert!(app.run_action(crate::keymap::Action::ToggleStatusBar));
    assert!(app.run_action(crate::keymap::Action::ToggleLineNumbers));
    assert_eq!(app.layout.gutter.w, gutter);
    assert_eq!(app.layout.editor.bottom(), editor_bottom);
    paint(&mut app);
    assert!(!app.hits.status.is_empty());

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 「关于」页的「更新日志」一行与是否支持应用内更新无关，点击后关闭设置。
#[test]
fn general_settings_opens_the_release_notes() {
    let mut app = blank_app(false);
    app.open_settings();
    app.settings_show_page(SettingsPage::General);
    paint(&mut app);
    assert!(!app.updates_supported());
    app.settings_open_result(Setting::ReleaseNotes);
    click_part(&mut app, SettingsPart::Link(Setting::ReleaseNotes));
    assert!(!app.settings.open);
}

#[cfg(feature = "experimental-modules")]
#[test]
fn agent_connector_page_exposes_skill_prompt_cli_and_attribution_controls() {
    let mut app = blank_app(false);
    app.config.experimental_agent = Some(true);
    app.open_settings();
    app.settings_show_page(SettingsPage::Agent);
    paint(&mut app);

    click_part(&mut app, SettingsPart::Action(Setting::AgentInstallSkill));
    assert_eq!(
        app.clipboard.copied.as_deref(),
        Some("npx skills add DEEIX-AI/plinth")
    );
    assert_eq!(
        app.settings.copied.map(|(s, _)| s),
        Some(Setting::AgentInstallSkill)
    );
    assert_eq!(app.notice.kind, NoticeKind::Done);
    assert!(!app.notice.reentering);

    // 连续点击同一复制按钮时应重新触发 toast 动画（reentering）。
    click_part(&mut app, SettingsPart::Action(Setting::AgentInstallSkill));
    assert!(app.notice.reentering);

    click_part(&mut app, SettingsPart::Action(Setting::AgentSetupPrompt));
    assert!(
        app.clipboard
            .copied
            .as_deref()
            .is_some_and(|s| s.contains("docs/AGENT_INSTALL.md"))
    );

    app.settings.scroll = app.settings_scroll_area().1 * 0.5;
    click_part(&mut app, SettingsPart::Action(Setting::AgentCliExamples));
    assert!(
        app.clipboard
            .copied
            .as_deref()
            .is_some_and(|s| s.contains("plinth-cli ls") && s.contains("plinth-cli guide"))
    );

    app.settings.scroll = app.settings_scroll_area().1;
    click_part(&mut app, SettingsPart::Action(Setting::AgentHookCommand));
    assert!(
        app.clipboard
            .copied
            .as_deref()
            .is_some_and(|s| s.contains("plinth-cli attr hook"))
    );
}

#[test]
fn repeated_flash_done_restarts_toast_entrance_animation() {
    use crate::app::animation::{Clock, NOTICE_REENTER};

    let mut app = blank_app(false);
    app.open_settings();
    app.flash_done("已复制到剪贴板");
    assert_eq!(app.notice.kind, NoticeKind::Done);
    assert_eq!(app.notice.text.as_deref(), Some("已复制到剪贴板"));
    assert!(!app.notice.reentering);

    // 第二次触发同一文案时，标记为重新入场（先消失再出现）并可正常绘制冻结帧。
    app.flash_done("已复制到剪贴板");
    assert!(app.notice.reentering);
    app.notice.entering = Some(Clock::frozen(Duration::from_millis(90), NOTICE_REENTER));
    paint(&mut app);
    app.notice.entering = Some(Clock::frozen(Duration::from_millis(180), NOTICE_REENTER));
    paint(&mut app);
}

#[test]
fn the_window_frame_is_noted_once_resizing_settles() {
    use web_time::Instant;

    use crate::app::lifecycle::placement::FRAME_SETTLE;

    let dir = sample_folder("settings-window-settle");
    let mut app = app_with(&dir.join("short.rs"), false);
    let now = Instant::now();
    assert_eq!(app.window_frame_tick(now), None);

    // 记录时刻为最后一次变化之后 `FRAME_SETTLE`；到达之前不记录，到达之后不再唤醒。
    app.window_frame_changed();
    let due = app.window.frame_due.unwrap();
    assert!(due >= now + FRAME_SETTLE);
    assert_eq!(app.window_frame_tick(now), Some(due));
    assert_eq!(app.window_frame_tick(due), None);
    assert_eq!(app.window.frame_due, None);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn default_markdown_app_setting_is_listed_on_macos_and_becomes_default_on_click() {
    let mut app = blank_app(false);
    app.open_settings();
    app.settings_show_page(SettingsPage::General);

    let layout = app.settings_layout();
    let row = layout.row(Setting::DefaultMarkdownApp);
    if !cfg!(target_os = "macos") {
        assert!(row.is_none());
        return;
    }

    let row = row
        .expect("DefaultMarkdownApp should be listed on macOS")
        .row;
    if row.bottom() > layout.body.bottom() {
        app.settings.scroll = (row.bottom() - layout.body.bottom() + 12.0).min(layout.max_scroll());
    }
    paint(&mut app);

    let (x, y) = settings_point(&app, SettingsPart::Action(Setting::DefaultMarkdownApp));
    assert_eq!(
        app.settings_part_at(x, y),
        Some(SettingsPart::Action(Setting::DefaultMarkdownApp))
    );

    click(&mut app, (x, y));
    assert_eq!(
        app.settings.default_markdown_status,
        crate::app::DefaultMarkdownStatus::Default
    );
    assert_eq!(app.settings_part_at(x, y), None);
}

#[cfg(feature = "experimental-modules")]
#[test]
fn experimental_agent_switch_controls_agent_page_and_search() {
    let mut app = blank_app(false);
    assert!(!app.agent_enabled());
    app.open_settings();
    paint(&mut app);

    let has_agent_page = |app: &App| {
        app.settings_layout()
            .pages
            .iter()
            .any(|&(page, _)| page == SettingsPage::Agent)
    };
    assert!(!has_agent_page(&app));
    assert!(
        !crate::layout::Setting::found("cli", app.settings_modules())
            .contains(&Setting::AttributionEnabled)
    );
    assert!(
        !crate::layout::Setting::found("attribution", app.settings_modules())
            .contains(&Setting::AttributionEnabled)
    );
    app.settings_show_page(SettingsPage::Agent);
    assert_ne!(app.settings_layout().page, SettingsPage::Agent);

    app.settings_toggle(Setting::ExperimentalAgent);
    assert!(app.agent_enabled());
    assert!(has_agent_page(&app));
    assert!(
        crate::layout::Setting::found("attribution", app.settings_modules())
            .contains(&Setting::AttributionEnabled)
    );
    app.settings_show_page(SettingsPage::Agent);
    assert_eq!(app.settings_layout().page, SettingsPage::Agent);
    paint(&mut app);
    let body = app.settings_layout().body;
    let renderer = app.frame.renderer.as_ref().unwrap();
    let agent_layout =
        crate::layout::settings::agent::compute(&app, body, &mut |font, size, text| {
            renderer.measure(font, size, text)
        });
    assert_eq!(agent_layout.banner.badge.0, "Beta");
    assert!(agent_layout.banner.desc_lines.join("").contains("Beta"));

    app.settings_toggle(Setting::ExperimentalAgent);
    assert!(!app.agent_enabled());
    assert!(!has_agent_page(&app));
    assert_eq!(app.settings_layout().page, SettingsPage::General);
}

#[test]
fn import_and_export_settings_persist_changes() {
    let dir = search_folder("settings-import-export");
    let mut app = app_with(&dir, false);
    app.open_settings();
    app.settings_show_page(SettingsPage::ImportExport);
    paint(&mut app);

    #[cfg(feature = "experimental-modules")]
    {
        assert!(app.switch_on(Setting::ImportLocalizeImages));
        click_part(
            &mut app,
            SettingsPart::Switch(Setting::ImportLocalizeImages),
        );
        assert_eq!(app.config.import_localize_images, Some(false));
        assert!(!app.switch_on(Setting::ImportLocalizeImages));
    }

    assert!(app.switch_on(Setting::ExportHtmlInlineAssets));
    click_part(
        &mut app,
        SettingsPart::Switch(Setting::ExportHtmlInlineAssets),
    );
    assert_eq!(app.config.export_html_inline_assets, Some(false));

    click_part(&mut app, SettingsPart::Action(Setting::ExportPdfPageSize));
    assert!(matches!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(MenuTarget::ExportPdfPageSize)
    ));
    app.run_menu_command(crate::app::input::context_menu::MenuCommand::ExportPdfPageSize(1));
    assert_eq!(
        app.config.export_pdf_page_size,
        Some(plinth_config::PdfPageSize::Letter)
    );

    click_part(
        &mut app,
        SettingsPart::Action(Setting::ExportMarkdownFrontMatter),
    );
    app.run_menu_command(
        crate::app::input::context_menu::MenuCommand::ExportMarkdownFrontMatter(1),
    );
    assert_eq!(
        app.config.export_markdown_front_matter,
        Some(plinth_config::FrontMatterExport::Strip)
    );

    #[cfg(all(not(target_arch = "wasm32"), feature = "experimental-modules"))]
    {
        app.settings.scroll = app.settings_scroll_area().1;
        paint(&mut app);
        click_part(&mut app, SettingsPart::Field(Setting::ExportPandocPath));
        app.edit_field(|field| field.insert("/usr/local/bin/pandoc"));
        app.settings_commit_field();
        assert_eq!(
            app.config.export_pandoc_path.as_deref(),
            Some("/usr/local/bin/pandoc")
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn files_and_sync_folder_list_supports_pin_open_and_remove() {
    let root = search_folder("settings-sync-folders");
    let first = root.join("VaultOne");
    let second = root.join("OneDrive - Contoso/Garden");
    std::fs::create_dir_all(&first).unwrap();
    std::fs::create_dir_all(&second).unwrap();
    let first = plinth_config::files::canonicalize(&first).unwrap();
    let second = plinth_config::files::canonicalize(&second).unwrap();

    let mut app = app_with(&first, false);
    app.add_sync_folder(&first);
    app.add_sync_folder(&second);
    app.open_settings();
    app.settings_show_page(SettingsPage::Workspace);
    let layout = app.settings_layout();
    let row_y = layout.sync_folders.rows.first().map_or(0.0, |r| r.pin.y);
    app.settings.scroll = (row_y - layout.body.y - 40.0).clamp(0.0, layout.max_scroll());
    paint(&mut app);

    let items = app.sync_folder_items();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].path, second);
    assert!(items[0].system_managed);
    assert!(items[0].pinned);
    assert_eq!(items[1].path, first);
    assert!(!items[1].system_managed);
    assert!(items[1].active);

    // 取消置顶第一项，顺序保持或状态更新后再移除不会删除磁盘文件。
    click_part(&mut app, SettingsPart::SyncFolderPin(0));
    assert!(!app.state.is_folder_pinned(&second));

    // 点击第二项切换当前打开的目录。
    let open_index = app
        .sync_folder_items()
        .iter()
        .position(|item| item.path == second)
        .unwrap();
    click_part(&mut app, SettingsPart::SyncFolderOpen(open_index));
    assert!(!app.settings.open);
    assert_eq!(app.editor.root(), Some(second.as_path()));

    // 重新打开设置移除目录：列表删除但磁盘目录仍保留。
    app.open_settings();
    app.settings_show_page(SettingsPage::Workspace);
    let layout = app.settings_layout();
    let row_y = layout.sync_folders.rows.first().map_or(0.0, |r| r.pin.y);
    app.settings.scroll = (row_y - layout.body.y - 40.0).clamp(0.0, layout.max_scroll());
    paint(&mut app);
    let remove_index = app
        .sync_folder_items()
        .iter()
        .position(|item| item.path == first)
        .unwrap();
    click_part(&mut app, SettingsPart::SyncFolderRemove(remove_index));
    assert!(!app.state.pinned_folders.contains(&first));
    assert!(!app.state.notebook_workspaces.contains(&first));
    assert!(first.is_dir());

    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(not(feature = "experimental-modules"))]
#[test]
fn v010_scope_pruning_hides_deferred_modules_and_preserves_legacy_configs() {
    use crate::app::input::desktop_menu::spec::{
        DesktopEntry, edit_entries, file_entries, view_entries,
    };
    use crate::keymap::Action;

    // 1. 0.0.6 旧配置即使打开了终端、Agent、扩展开关，默认构建仍关闭它们，只露出 6 个正式设置分页。
    let dir = search_folder("v010-scope-pruning");
    let note = dir.join("note.md");
    std::fs::write(&note, "# Title\n\nBody\n").unwrap();
    let mut app = app_with(&note, false);
    app.config.terminal_enabled = Some(true);
    app.config.experimental_agent = Some(true);
    app.config.experimental_extensions = Some(true);

    assert!(!app.terminal_enabled());
    assert!(!app.agent_enabled());
    assert!(!app.extensions_enabled());

    app.open_settings();
    paint(&mut app);
    let listed_pages: Vec<SettingsPage> = SettingsPage::listed(app.settings_modules()).collect();
    assert_eq!(
        listed_pages,
        [
            SettingsPage::General,
            SettingsPage::Appearance,
            SettingsPage::Editor,
            SettingsPage::Workspace,
            SettingsPage::ImportExport,
            SettingsPage::Keys,
        ]
    );

    // 2. 导出页标题在 0.1.0 默认构建为「导出」/「Export」，仅保留零依赖原生导出设置。
    assert_eq!(
        SettingsPage::ImportExport.title(),
        plinth_i18n::t!("settings-page-export")
    );
    let export_settings: Vec<Setting> = SettingsPage::ImportExport
        .sections()
        .into_iter()
        .flat_map(|s| s.items)
        .collect();
    assert_eq!(
        export_settings,
        [
            Setting::ExportPreset,
            Setting::ExportPdfPageSize,
            Setting::ExportHtmlInlineAssets,
            Setting::ExportMarkdownFrontMatter,
        ]
    );

    // 3. 所有列出的设置与搜索结果均排除已裁剪模块和入口，系统云盘入口仍然保留。
    let all_settings = Setting::all(app.settings_modules());
    for hidden in [
        Setting::TerminalModule,
        Setting::ExperimentalAgent,
        Setting::ExperimentalExtensions,
        Setting::SyncNow,
        Setting::SyncProfilesFile,
        Setting::ImportLocalizeImages,
        Setting::ImportOpenAfter,
        Setting::ExportPresetsFile,
        Setting::ExportPandocPath,
    ] {
        assert!(!all_settings.contains(&hidden), "{hidden:?} must be hidden");
    }
    assert!(Setting::found("终端", app.settings_modules()).is_empty());
    assert!(Setting::found("pandoc", app.settings_modules()).is_empty());
    assert!(Setting::found("Agent", app.settings_modules()).is_empty());
    let import_hits = Setting::found("导入", app.settings_modules());
    assert!(
        import_hits.iter().all(|s| *s == Setting::InstallTheme),
        "unexpected import hits: {import_hits:?}"
    );
    let sync_hits = Setting::found("同步", app.settings_modules());
    assert!(
        !sync_hits.contains(&Setting::SyncNow) && !sync_hits.contains(&Setting::SyncProfilesFile),
        "unexpected sync hits: {sync_hits:?}"
    );
    assert!(all_settings.contains(&Setting::SyncConflictPolicy));
    #[cfg(not(target_arch = "wasm32"))]
    assert!(all_settings.contains(&Setting::SyncAddFolder));

    // 4. 桌面菜单、命令可用性与快捷键列表同样屏蔽延期入口，保留原生导出。
    let collect_actions = |entries: Vec<DesktopEntry>| -> Vec<Action> {
        let mut out = Vec::new();
        for entry in entries {
            match entry {
                DesktopEntry::Command(a) => out.push(a),
                DesktopEntry::Group(_, actions) => out.extend_from_slice(actions),
                _ => {}
            }
        }
        out
    };
    let file_actions = collect_actions(file_entries(true));
    let edit_actions = collect_actions(edit_entries());
    let view_actions = collect_actions(view_entries(true));
    let key_actions: Vec<Action> = app
        .keys_layout()
        .rows()
        .map(|(_, row)| row.action)
        .collect();

    for hidden_action in [
        Action::EnableTerminal,
        Action::ToggleTerminalPanel,
        Action::NewTerminal,
        Action::ImportAuto,
        Action::ImportNotion,
        Action::ImportFeishu,
        Action::ImportDocx,
        Action::ImportMarkdownFolder,
        Action::ExportDocx,
        Action::SyncWorkspace,
        Action::PasteAsAi,
        Action::MarkSelectionAsAi,
        Action::ToggleAttribution,
    ] {
        assert!(!app.action_available(hidden_action), "{hidden_action:?}");
        assert!(!file_actions.contains(&hidden_action), "{hidden_action:?}");
        assert!(!edit_actions.contains(&hidden_action), "{hidden_action:?}");
        assert!(!view_actions.contains(&hidden_action), "{hidden_action:?}");
        assert!(!key_actions.contains(&hidden_action), "{hidden_action:?}");
    }
    for kept_export in [
        Action::ExportPdf,
        Action::ExportHtml,
        Action::ExportImage,
        Action::ExportMarkdown,
    ] {
        assert!(app.action_available(kept_export), "{kept_export:?}");
        assert!(file_actions.contains(&kept_export), "{kept_export:?}");
    }

    let _ = std::fs::remove_dir_all(&dir);
}
