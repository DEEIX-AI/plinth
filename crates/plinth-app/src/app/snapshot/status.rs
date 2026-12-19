//! 状态栏的测试：路径（面包屑）窗口目录菜单及状态栏胶囊点击跳转。

use std::time::Duration;

use super::*;

#[test]
fn status_restart_waits_for_save_approval() {
    use crate::plinth::{Plinth, UpdateState};
    let dir = sample_folder("status-restart");
    let mut plinth = Plinth::new(None, None);
    let main = plinth.add_detached(app_with(&dir.join("short.rs"), false));
    let editor = plinth.app(main);
    editor.config.hot_exit = Some(false);
    editor.run(Command::Insert("unsaved".into()));
    let version = "9.9.9".to_owned();
    *editor.link.shared.update.borrow_mut() = Some(version.clone());
    *editor.link.shared.update_state.borrow_mut() = UpdateState::Ready(version);
    paint(editor);
    let (rect, _) = *editor
        .hits
        .status
        .iter()
        .find(|(_, i)| *i == StatusItem::Update)
        .unwrap();
    click(editor, (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0));
    assert!(!plinth.settle_for_test().1);
    assert!(plinth.app(main).quit_pending());
    assert!(!plinth.restart_after_update());
    plinth.app(main).answer_save_prompt(SaveChoice::Discard);
    assert!(plinth.settle_for_test().1);
    assert!(plinth.restart_after_update());
}

#[test]
fn a_found_update_shows_in_the_status_bar_and_the_setting_turns_checks_off() {
    let dir = sample_folder("status-update");
    let mut app = app_with(&dir.join("short.rs"), false);
    paint(&mut app);
    let has_update = |app: &App| {
        app.hits
            .status
            .iter()
            .any(|(_, i)| *i == StatusItem::Update)
    };
    assert!(!has_update(&app));

    // 后台检查找到了新版本：状态栏上有可以点的提示；收起后不再显示。
    *app.link.shared.update.borrow_mut() = Some("0.1.400".into());
    paint(&mut app);
    assert!(has_update(&app));
    app.open_status_menu(StatusItem::Update);
    assert!(app.overlays.context_menu.is_none());
    *app.link.shared.update.borrow_mut() = None;
    paint(&mut app);
    assert!(!has_update(&app));

    // 定时检查默认开着，设置里可以关掉。
    assert!(app.switch_on(Setting::CheckUpdates));
    app.settings_toggle(Setting::CheckUpdates);
    assert_eq!(app.config.update_auto_check, Some(false));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn clicking_words_zoom_and_backlinks_status_pills_opens_expected_targets() {
    use crate::app::StatusItem;
    use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuTarget};

    let dir = sample_folder("status-words-zoom-backlinks");
    std::fs::write(dir.join("target.md"), "# Target\n\nBody text here.\n").unwrap();
    std::fs::write(dir.join("linker.md"), "# Linker\n\nSee [[target]].\n").unwrap();

    let mut app = app_with(&dir, false);
    app.panels.sidebar.legacy_chrome = false;
    app.config.status_bar = Some(true);
    app.config.status_bar_show_backlinks = Some(true);
    app.open_path(&dir.join("target.md"));
    app.track_words();
    app.set_zoom(125);
    app.ensure_note_links();
    for _ in 0..100 {
        app.poll_note_links();
        if app.note_links.index.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    paint(&mut app);

    assert!(app.hits.status.iter().any(|(_, i)| *i == StatusItem::Words));
    assert!(app.hits.status.iter().any(|(_, i)| *i == StatusItem::Zoom));
    assert!(
        app.hits
            .status
            .iter()
            .any(|(_, i)| *i == StatusItem::Backlinks)
    );

    app.open_status_menu(StatusItem::Words);
    let menu = app.overlays.context_menu.as_ref().unwrap();
    assert_eq!(menu.target, MenuTarget::StatusWords);
    assert!(
        menu.entries
            .iter()
            .any(|e| matches!(e, MenuEntry::Item(MenuCommand::StatusInfo(0), false)))
    );
    app.run_menu_command(MenuCommand::WordCountUnit(1));
    assert_eq!(
        app.word_count_unit(),
        plinth_config::WordCountUnit::Characters
    );

    app.open_status_menu(StatusItem::Zoom);
    assert_eq!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(&MenuTarget::Zoom)
    );
    assert!(app.menu_checked(MenuCommand::ZoomPercent(125)));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn status_style_picker_uses_the_whole_thumbnail_and_caption() {
    use plinth_config::StatusBarMode;
    for (theme, width, dark) in [("light", 720.0, false), ("dark", 620.0, true)] {
        let mut app = blank_app(dark);
        app.panels.sidebar.legacy_chrome = false;
        app.settings.standalone = true;
        app.frame
            .renderer
            .as_mut()
            .unwrap()
            .resize_offscreen(width, 550.0, SCALE);
        app.relayout();
        app.open_settings_page(Some(SettingsPage::Interface));
        let setting = Setting::StatusBarMode;
        let layout = app.settings_layout();
        app.settings.scroll = layout.row(setting).unwrap().row.y - layout.body.y - 42.0;
        for (index, mode) in StatusBarMode::ALL.into_iter().enumerate() {
            paint(&mut app);
            let layout = app.settings_layout();
            let choices = layout.segment_rects(setting).unwrap();
            assert_eq!(choices.len(), 3);
            let choice = choices[index];
            for y in [choice.y + 8.0, choice.bottom() - 8.0] {
                assert_eq!(
                    app.settings_part_at(choice.x + choice.w / 2.0, y),
                    Some(SettingsPart::Segment(setting, index))
                );
            }
            click_part(&mut app, SettingsPart::Segment(setting, index));
            assert_eq!(app.status_bar_mode(), mode);
            shoot(&mut app, &format!("styles-{theme}-{}", mode.name()));
        }
    }
}

#[test]
fn status_bar_styles_reading_time_auto_fade_and_reset_defaults() {
    use plinth_config::{StatusBarMode, WordCountUnit};

    let dir = sample_folder("status-styles-reset");
    let text = "雨停以后，山路上只剩下松针的气味。溪水绕过石头，流到桥的另一边。\n\n".repeat(14);
    std::fs::write(dir.join("note.md"), format!("# 雨后\n\n{text}")).unwrap();

    let mut app = app_with(&dir, false);
    app.panels.sidebar.legacy_chrome = false;
    app.config.ui_layout_preset = Some(plinth_config::LayoutPreset::Workbench);
    app.relayout();
    app.open_path(&dir.join("note.md"));
    app.set_preview_mode(plinth_editor::PreviewMode::Preview);
    app.wait_for_markdown();
    app.track_words();
    paint(&mut app);

    // 默认 Floating 模式：不占底部固定通栏高度，只在右下显示一个悬浮栏。
    assert!(app.status_bar_is_default());
    assert_eq!(app.status_bar_mode(), StatusBarMode::Floating);
    assert_eq!(
        app.status_bar_date_format(),
        plinth_config::StatusBarDateFormat::Relative
    );
    assert_eq!(app.layout.status.h, 0.0);
    assert_eq!(app.hits.status_capsules.len(), 1);
    assert!(!app.status_bar_show_modified());
    let floating = app.hits.status_capsules[0];
    assert!(floating.x > app.layout.editor.x + app.layout.editor.w / 2.0);
    assert_eq!(
        app.hits
            .status
            .iter()
            .filter(|(_, i)| *i == StatusItem::Words)
            .count(),
        1
    );
    assert!(app.read_word_count().is_some_and(|words| words > 300));
    shoot(&mut app, "status-floating");
    assert!(
        !app.hits
            .status
            .iter()
            .any(|(_, item)| matches!(item, StatusItem::EncodingEol | StatusItem::Position))
    );
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::new(6, 25);
    app.track_words();
    for _ in 0..100 {
        app.poll_words();
        if app.word_count().is_some_and(|(_, selected)| selected > 0) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(app.word_count().is_some_and(|(_, selected)| selected > 0));
    shoot(&mut app, "status-selection");
    assert!(app.hits.status_capsules[0].w < floating.w);
    assert!(
        !app.hits
            .status
            .iter()
            .any(|(_, i)| *i == StatusItem::HeadingOutline)
    );
    assert!(
        app.hits
            .status
            .iter()
            .any(|(_, i)| *i == StatusItem::SaveState)
    );
    assert!(app.hits.status.iter().any(|(_, i)| *i == StatusItem::Words));

    app.open_status_menu(StatusItem::SaveState);
    shoot(&mut app, "status-file-details");
    app.dismiss_popup();

    // 启用 AutoFade 后：闲置透明度淡出，悬停胶囊后立即清晰。
    app.config.status_bar_auto_fade = Some(true);
    app.config.ui_animations = Some(false);
    paint(&mut app);
    assert!(app.status_floating_alpha() < 0.5);
    let capsule = app.hits.status_capsules[0];
    app.on_mouse_move(capsule.x + capsule.w / 2.0, capsule.y + capsule.h / 2.0);
    assert!((app.status_floating_alpha() - 1.0).abs() < 0.01);

    // 通过设置面板切换为 Bar（底部通栏）、切换阅读时间并点击「恢复默认」。
    app.open_settings();
    app.settings_show_page(SettingsPage::Interface);
    app.settings_scroll_setting_into_view(Setting::StatusBarMode);
    paint(&mut app);
    // 此前开启了 AutoFade，故「恢复默认」此时可点击。
    assert!(!app.status_bar_is_default());
    if let Some(reset_rect) = app.settings_layout().status_bar_reset {
        assert_eq!(
            app.settings_part_at(
                reset_rect.x + reset_rect.w / 2.0,
                reset_rect.y + reset_rect.h / 2.0,
            ),
            Some(SettingsPart::StatusBarReset)
        );
    }
    click_part(&mut app, SettingsPart::Segment(Setting::StatusBarMode, 1));
    paint(&mut app);
    assert!(!app.status_bar_is_default());
    assert_eq!(app.status_bar_mode(), StatusBarMode::Bar);
    assert_eq!(app.layout.status.h, crate::theme::STATUS_HEIGHT);
    assert!(app.hits.status_capsules.is_empty());

    // Bar 模式下 AutoFade 设置行自动收起；切换回 Floating 后才出现。
    paint(&mut app);
    assert!(
        app.settings_layout()
            .row(Setting::StatusBarAutoFade)
            .is_none()
    );

    assert!(app.switch_on(Setting::StatusBarReadTime));
    app.settings_scroll_setting_into_view(Setting::StatusBarReadTime);
    click_part(&mut app, SettingsPart::Switch(Setting::StatusBarReadTime));
    assert_eq!(app.config.status_bar_show_read_time, Some(false));
    app.set_word_count_unit(WordCountUnit::Characters);
    app.settings_scroll_setting_into_view(Setting::StatusBarMode);
    paint(&mut app);

    // 切换到 Hidden。
    click_part(&mut app, SettingsPart::Segment(Setting::StatusBarMode, 0));
    paint(&mut app);
    assert_eq!(app.status_bar_mode(), StatusBarMode::Hidden);
    assert!(app.hits.status.is_empty());
    assert!(app.hits.status_capsules.is_empty());
    assert!(app.setting_dimmed(Setting::WordCountUnit));
    let layout = app.settings_layout();
    for setting in [
        Setting::StatusBarReadTime,
        Setting::WordCountUnit,
        Setting::StatusBarAutoFade,
    ] {
        assert!(layout.row(setting).is_none());
    }

    // 恢复默认时记得恢复阅读时间和单位。
    app.settings_scroll_setting_into_view(Setting::StatusBarMode);
    paint(&mut app);
    click_part(&mut app, SettingsPart::StatusBarReset);
    assert!(app.status_bar_is_default());
    paint(&mut app);
    if let Some(reset_rect) = app.settings_layout().status_bar_reset {
        assert_eq!(
            app.settings_part_at(
                reset_rect.x + reset_rect.w / 2.0,
                reset_rect.y + reset_rect.h / 2.0,
            ),
            None
        );
    }
    assert_eq!(app.status_bar_mode(), StatusBarMode::Floating);
    assert!(app.status_bar_show_read_time());
    assert!(!app.status_bar_show_encoding());
    assert!(!app.status_bar_show_text_direction());
    assert_eq!(app.word_count_unit(), WordCountUnit::Words);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn status_bar_popovers_narrow_degradation_and_text_direction_setting() {
    use crate::app::input::context_menu::{MenuCommand, MenuTarget};
    use plinth_config::{FocusMode, TextDirection};
    use plinth_core::LineEnding;

    let dir = sample_folder("status-popovers-direction");
    std::fs::write(dir.join("doc.md"), "# First\n\nIntro\n\n# Second\n\nBody\n").unwrap();

    let mut app = app_with(&dir, false);
    app.panels.sidebar.legacy_chrome = false;
    app.config.ui_layout_preset = Some(plinth_config::LayoutPreset::Workbench);
    app.relayout();
    app.config.status_bar_show_position = Some(true);
    app.config.status_bar_show_encoding = Some(true);
    app.config.status_bar_show_focus = Some(true);
    app.config.status_bar_show_typewriter = Some(true);
    app.config.status_bar_show_text_direction = Some(true);
    app.config.status_bar_show_created = Some(true);
    app.open_path(&dir.join("doc.md"));
    app.track_words();
    paint(&mut app);

    // 1. HeadingOutline popover jumps to `# Second`.
    app.open_status_menu(StatusItem::HeadingOutline);
    assert_eq!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(&MenuTarget::StatusHeadingOutline)
    );
    app.run_menu_command(MenuCommand::StatusJumpHeading(1));
    let caret_line = app
        .editor
        .active()
        .map(|d| d.text().pos_to_line_col(d.selection.head).0);
    assert_eq!(caret_line, Some(4));

    // 2. SaveState popover toggles read-only without emitting duplicate SaveState hits.
    paint(&mut app);
    app.open_status_menu(StatusItem::SaveState);
    assert!(matches!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(MenuTarget::StatusSaveState(_))
    ));
    assert!(
        app.status_menu_label(MenuCommand::StatusInfo(9))
            .is_some_and(|label| label.detail.is_some())
    );
    app.run_menu_command(MenuCommand::StatusToggleReadOnly);
    assert!(app.editor.active().unwrap().is_locked());
    assert!(app.editor.active().unwrap().readonly_reason().is_some());
    paint(&mut app);
    let save_hits = app
        .hits
        .status
        .iter()
        .filter(|(_, i)| *i == StatusItem::SaveState)
        .count();
    assert_eq!(save_hits, 1);

    // Tabular two-column formatting in StatusWords menu.
    assert!(
        app.status_menu_label(MenuCommand::StatusInfo(0))
            .is_some_and(|label| label.detail.is_some())
    );

    // 3. EncodingEol popover toggles CRLF (re-enable writable first).
    let doc_id = app.editor.active().unwrap().id;
    app.set_read_only(doc_id, false);
    paint(&mut app);
    app.open_status_menu(StatusItem::EncodingEol);
    assert!(matches!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(MenuTarget::StatusEncodingEol(_))
    ));
    app.run_menu_command(MenuCommand::LineEnding(LineEnding::CrLf));
    assert_eq!(app.editor.active().unwrap().line_ending, LineEnding::CrLf);

    // 4. FocusMode & TypewriterMode click toggles directly; TextDirection opens selector.
    app.open_status_menu(StatusItem::FocusMode);
    assert_eq!(app.config.markdown_focus_mode(), FocusMode::Sentence);
    app.open_status_menu(StatusItem::TypewriterMode);
    assert_eq!(app.config.markdown_typewriter, Some(true));
    paint(&mut app);
    app.open_status_menu(StatusItem::TextDirection);
    assert_eq!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(&MenuTarget::StatusTextDirection)
    );
    app.run_menu_command(MenuCommand::StatusTextDirection(2));
    assert_eq!(app.markdown_text_direction(), TextDirection::Rtl);

    // 5. Settings Themes & Type > Typography > TextDirection segmented control updates config.
    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    app.settings_scroll_setting_into_view(Setting::TextDirection);
    paint(&mut app);
    click_part(&mut app, SettingsPart::Segment(Setting::TextDirection, 1));
    assert_eq!(app.markdown_text_direction(), TextDirection::Ltr);
    app.close_settings();

    // 6. Narrow window degradation keeps status items non-overlapping inside editor.
    app.frame.renderer = Some(
        plinth_render::Renderer::offscreen(340.0, 500.0, SCALE, app.palette.frame_bg, None, None)
            .unwrap(),
    );
    app.relayout();
    paint(&mut app);
    for pair in app.hits.status.windows(2) {
        let a = pair[0].0;
        let b = pair[1].0;
        assert!(a.w >= 0.0 && b.w >= 0.0);
    }
    assert!(
        app.hits
            .status
            .iter()
            .all(|(r, _)| r.right() <= app.layout.editor.right() + 1.0)
    );

    // 7. Extremely long heading is ellipsized before layout so right-side Words stay visible.
    let long_heading = format!(
        "# {}\n\nBody words here for count.\n",
        "LongHeading ".repeat(10)
    );
    std::fs::write(dir.join("long.md"), long_heading).unwrap();
    app.frame.renderer = Some(
        plinth_render::Renderer::offscreen(900.0, 600.0, SCALE, app.palette.frame_bg, None, None)
            .unwrap(),
    );
    app.relayout();
    app.open_path(&dir.join("long.md"));
    app.track_words();
    paint(&mut app);
    let heading_rect = app
        .hits
        .status
        .iter()
        .find(|(_, i)| *i == StatusItem::HeadingOutline)
        .map(|(r, _)| *r)
        .expect("heading hit present");
    assert!(heading_rect.w <= 230.0);
    assert!(app.hits.status.iter().any(|(_, i)| *i == StatusItem::Words));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn active_heading_summary_caches_by_doc_revision_and_tracks_caret() {
    let dir = sample_folder("status-heading-cache");
    let note = dir.join("note.md");
    std::fs::write(&note, "# First\nbody\n## Second\nmore\n").unwrap();
    let mut app = app_with(&note, false);

    assert_eq!(app.active_heading_summary(), Some((0, "First".to_owned())));
    let cached_key = app.status.headings.borrow().key;
    assert!(cached_key.is_some());
    assert_eq!(app.status.headings.borrow().headings.len(), 2);

    use plinth_core::Lines as _;

    let line2 = app.editor.active().unwrap().text().line_col_to_pos(2, 0);
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(line2);
    assert_eq!(app.active_heading_summary(), Some((1, "Second".to_owned())));
    assert_eq!(app.status.headings.borrow().key, cached_key);

    let end = app.editor.active().unwrap().text().end_pos();
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(end);
    app.run(Command::Insert("\n### Third\n".into()));
    assert_eq!(app.active_heading_summary(), Some((2, "Third".to_owned())));
    assert_ne!(app.status.headings.borrow().key, cached_key);

    let _ = std::fs::remove_dir_all(&dir);
}
