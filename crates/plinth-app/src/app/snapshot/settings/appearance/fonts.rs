//! 字体库、字体子页与快捷字体选择器的测试。

use super::*;
use plinth_theme::font_catalog::FontTag;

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

#[test]
fn appearance_quick_font_groups_and_hidden_legacy_rows() {
    use crate::layout::QuickFont;
    use plinth_i18n::t;
    let mut app = blank_app(false);
    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    let layout = app.settings_layout();

    app.open_detail_subpage(Setting::TypographySettings);
    let detail = app.settings_layout();
    for slot in QuickFont::ALL {
        let body = matches!(slot, QuickFont::BodyLatin | QuickFont::BodyCjk);
        assert_eq!(layout.row(Setting::QuickFont(slot)).is_some(), body);
        assert_eq!(detail.row(Setting::QuickFont(slot)).is_some(), !body);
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
            layout
                .headings
                .iter()
                .chain(&detail.headings)
                .any(|h| h.title == title),
            "missing font group heading: {title}"
        );
    }
    app.settings_scroll_setting_into_view(Setting::QuickFont(QuickFont::UiLatin));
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
            rows.iter()
                .any(|r| matches!(r, PopupRow::Heading(h) if h == t!("settings-font-group-other"))),
            "expected Other group heading at bottom"
        );
        assert!(
            rows.iter().any(|r| matches!(
                r,
                PopupRow::MoreToggle {
                    expanded: false,
                    ..
                }
            )),
            "expected collapsed MoreToggle rows"
        );
    }

    // 原地展开第一个「查看更多 (+N)」不关闭菜单，再次切换可收起。
    let toggle_id = match app.popup().unwrap().levels[0].rows.iter().find(|r| {
        matches!(
            r,
            PopupRow::MoreToggle {
                expanded: false,
                ..
            }
        )
    }) {
        Some(PopupRow::MoreToggle { id, .. }) => *id,
        _ => panic!("missing MoreToggle"),
    };
    let rows_before = app.popup().unwrap().levels[0].rows.len();
    app.overlays
        .context_menu
        .as_mut()
        .unwrap()
        .popup
        .as_mut()
        .unwrap()
        .toggle_more(toggle_id);
    assert!(app.popup().is_some());
    assert!(app.popup().unwrap().levels[0].rows.len() > rows_before);
    app.overlays
        .context_menu
        .as_mut()
        .unwrap()
        .popup
        .as_mut()
        .unwrap()
        .toggle_more(toggle_id);
    assert_eq!(app.popup().unwrap().levels[0].rows.len(), rows_before);

    // 搜索时应跨折叠组与推荐/本机字体过滤，且不残留分组标题。
    if let Some(popup) = app
        .overlays
        .context_menu
        .as_mut()
        .and_then(|m| m.popup.as_mut())
    {
        popup.set_query("Fraunces".to_owned());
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
                PopupRow::Item { label, .. } if label.title.to_lowercase().contains("fraunces")
            )),
            "expected collapsed More item Fraunces in search results"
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
    assert_eq!(
        app.popup().unwrap().levels[0].rows.len(),
        rows_before,
        "clearing search should restore collapsed state"
    );
    shoot(&mut app, "appearance-fonts-picker");
    let footer = app
        .popup()
        .and_then(|p| p.levels[0].hits.rect_of(&PopupHit::FooterAction))
        .expect("footer action hit rect");
    app.pointer.mouse = (footer.x + 8.0, footer.y + 8.0);
    app.popup_mouse_down(winit::event::MouseButton::Left);
    app.popup_mouse_up(winit::event::MouseButton::Left);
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
