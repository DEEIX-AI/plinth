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
    let rect = editor
        .hits
        .status
        .rect_of(&crate::app::hits::StatusHit::Item(StatusItem::Update))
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
            .rect_of(&crate::app::hits::StatusHit::Item(StatusItem::Update))
            .is_some()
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

    assert!(
        app.hits
            .status
            .rect_of(&crate::app::hits::StatusHit::Item(StatusItem::Words))
            .is_some()
    );
    assert!(
        app.hits
            .status
            .rect_of(&crate::app::hits::StatusHit::Item(StatusItem::Zoom))
            .is_some()
    );
    assert!(
        app.hits
            .status
            .rect_of(&crate::app::hits::StatusHit::Item(StatusItem::Backlinks))
            .is_some()
    );

    app.open_status_menu(StatusItem::Words);
    let menu = app.overlays.context_menu.as_ref().unwrap();
    assert_eq!(menu.target, MenuTarget::StatusWords);
    assert!(
        menu.entries
            .iter()
            .any(|e| matches!(e, MenuEntry::Item(MenuCommand::StatusInfo(0), false)))
    );
    for kind in 0..=4 {
        assert!(
            app.status_menu_label(MenuCommand::StatusInfo(kind))
                .unwrap()
                .detail
                .is_some()
        );
    }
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
        app.open_detail_subpage(Setting::StatusBarSettings);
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
    let capsules = |app: &App| -> Vec<Rect> {
        app.hits
            .status
            .entries()
            .filter_map(|(r, h)| matches!(h, crate::app::hits::StatusHit::Capsule).then_some(r))
            .collect()
    };
    assert_eq!(capsules(&app).len(), 1);
    assert!(!app.status_bar_show_modified());
    let floating = capsules(&app)[0];
    assert!(floating.x > app.layout.editor.x + app.layout.editor.w / 2.0);
    assert_eq!(
        app.hits
            .status
            .entries()
            .filter(|(_, i)| matches!(i, crate::app::hits::StatusHit::Item(StatusItem::Words)))
            .count(),
        1
    );
    assert!(app.read_word_count().is_some_and(|words| words > 300));
    shoot(&mut app, "status-floating");
    assert!(!app.hits.status.entries().any(|(_, item)| matches!(
        item,
        crate::app::hits::StatusHit::Item(StatusItem::EncodingEol | StatusItem::Position)
    )));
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
    assert!(capsules(&app)[0].w < floating.w);
    assert!(
        app.hits
            .status
            .rect_of(&crate::app::hits::StatusHit::Item(
                StatusItem::HeadingOutline
            ))
            .is_none()
    );
    assert!(
        app.hits
            .status
            .rect_of(&crate::app::hits::StatusHit::Item(StatusItem::SaveState))
            .is_some()
    );
    assert!(
        app.hits
            .status
            .rect_of(&crate::app::hits::StatusHit::Item(StatusItem::Words))
            .is_some()
    );

    app.open_status_menu(StatusItem::SaveState);
    shoot(&mut app, "status-file-details");
    app.dismiss_popup();

    // 启用 AutoFade 后：闲置透明度淡出，悬停胶囊后立即清晰。
    app.config.status_bar_auto_fade = Some(true);
    app.config.ui_animations = Some(false);
    paint(&mut app);
    assert!(app.status_floating_alpha() < 0.5);
    let capsule = capsules(&app)[0];
    app.on_mouse_move(capsule.x + capsule.w / 2.0, capsule.y + capsule.h / 2.0);
    assert!((app.status_floating_alpha() - 1.0).abs() < 0.01);

    // 通过设置面板切换为 Bar（底部通栏）、切换阅读时间并点击「恢复默认」。
    app.open_settings();
    app.settings_show_page(SettingsPage::Interface);
    app.open_detail_subpage(Setting::StatusBarSettings);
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
    assert!(capsules(&app).is_empty());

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
    app.sync_outline(Instant::now());
    paint(&mut app);

    // 1. HeadingOutline popover jumps to `# Second`.
    app.open_status_menu(StatusItem::HeadingOutline);
    assert_eq!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(&MenuTarget::StatusHeadingOutline)
    );
    let doc = app.editor.active().unwrap();
    app.run_menu_command(MenuCommand::StatusJumpHeading(doc.id, doc.revision, 1));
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
    {
        use crate::app::input::context_menu::MenuEntry;
        let target = &app.overlays.context_menu.as_ref().unwrap().target;
        let entries = app.status_menu_entries(target).unwrap();
        assert!(entries.contains(&MenuEntry::Item(MenuCommand::StatusOpenHistory, true)));
    }
    app.run_menu_command(MenuCommand::StatusToggleReadOnly);
    assert!(app.editor.all_locked());
    assert!(!app.editor.active().unwrap().is_locked());
    assert!(app.editor.active().unwrap().readonly_reason().is_some());
    paint(&mut app);
    let save_hits = app
        .hits
        .status
        .entries()
        .filter(|(_, i)| matches!(i, crate::app::hits::StatusHit::Item(StatusItem::SaveState)))
        .count();
    assert_eq!(save_hits, 1);

    // Tabular two-column formatting in StatusWords menu.
    assert!(
        app.status_menu_label(MenuCommand::StatusInfo(0))
            .is_some_and(|label| label.detail.is_some())
    );

    // 3. EncodingEol popover toggles CRLF (re-enable writable first).
    app.open_status_menu(StatusItem::SaveState);
    app.run_menu_command(MenuCommand::StatusToggleReadOnly);
    assert!(!app.editor.all_locked());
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
    app.open_detail_subpage(Setting::TypographySettings);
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
    let status_rects: Vec<_> = app.hits.status.rects().collect();
    for pair in status_rects.windows(2) {
        let a = pair[0];
        let b = pair[1];
        assert!(a.w >= 0.0 && b.w >= 0.0);
    }
    assert!(
        app.hits
            .status
            .rects()
            .all(|r| r.right() <= app.layout.editor.right() + 1.0)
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
    app.sync_outline(Instant::now());
    paint(&mut app);
    let heading_rect = app
        .hits
        .status
        .rect_of(&crate::app::hits::StatusHit::Item(
            StatusItem::HeadingOutline,
        ))
        .expect("heading hit present");
    assert!(heading_rect.w <= 230.0);
    assert!(
        app.hits
            .status
            .rect_of(&crate::app::hits::StatusHit::Item(StatusItem::Words))
            .is_some()
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn status_reuses_current_headings_and_rejects_stale_menu_jumps() {
    use crate::app::input::context_menu::MenuCommand;
    let dir = sample_folder("status-heading-cache");
    let note = dir.join("note.md");
    std::fs::write(&note, "# First\nbody\n## Second\nmore\n").unwrap();
    let mut app = app_with(&note, false);
    app.panels.sidebar.legacy_chrome = false;
    app.config.status_bar_mode = Some(plinth_config::StatusBarMode::Floating);
    app.config.status_bar_show_position = Some(true);
    let now = Instant::now();
    app.sync_outline(now);
    assert_eq!(app.active_heading_summary(), Some((0, "First".to_owned())));
    let items = app.panels.outline.items.as_ptr();
    assert_eq!(app.current_headings().unwrap().as_ptr(), items);
    let doc = app.editor.active().unwrap();
    let stale = MenuCommand::StatusJumpHeading(doc.id, doc.revision, 0);
    let line2 = doc.text().line_col_to_pos(2, 0);
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(line2);
    assert_eq!(app.active_heading_summary(), Some((1, "Second".to_owned())));
    assert_eq!(app.current_headings().unwrap().as_ptr(), items);

    let end = app.editor.active().unwrap().text().end_pos();
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(end);
    app.run(Command::Insert("\n### Third\n".into()));
    assert_eq!(app.active_heading_summary(), Some((1, "Second".to_owned())));
    let due = app.sync_outline(now).unwrap();
    assert!(app.current_headings().is_none());
    app.sync_outline(due);
    assert_eq!(app.active_heading_summary(), Some((2, "Third".to_owned())));
    let caret = app.editor.active().unwrap().selection;
    app.run_status_popover_command(stale);
    assert_eq!(app.editor.active().unwrap().selection, caret);

    app.run(Command::Insert(
        "\n```md\n# Example\n```\n#### Fourth\n".into(),
    ));
    assert!(app.current_headings().is_none());
    app.prepare_heading_menu();
    assert_eq!(app.current_headings().unwrap().len(), 4);

    assert!(!app.sidebar_left_outline());
    assert!(!app.right_sidebar_present());
    app.sync_outline(due);
    paint(&mut app);
    assert_eq!(app.active_heading_summary(), Some((3, "Fourth".to_owned())));
    let other = dir.join("other.md");
    std::fs::write(&other, "# Elsewhere\n").unwrap();
    app.open_path(&other);
    assert!(app.active_heading_summary().is_none());
    app.sync_outline(due);
    assert_eq!(
        app.active_heading_summary(),
        Some((0, "Elsewhere".to_owned()))
    );
    app.config.status_bar_show_position = Some(false);
    app.run(Command::Insert("New ".into()));
    assert!(app.sync_outline(due).is_none());
    assert!(app.current_headings().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn update_restart_respects_discard_while_other_windows_are_deciding() {
    use crate::plinth::{Plinth, UpdateState};
    let dir = sample_folder("restart-discard");
    let file = dir.join("short.rs");
    let original = std::fs::read(&file).unwrap();
    let mut windows = Plinth::new(None, None);
    let active = windows.add_detached(blank_app(false));
    let other = windows.add_detached(app_with(&file, false));
    let app = windows.app(active);
    app.new_file();
    app.run(Command::Insert("pending".into()));
    let app = windows.app(other);
    app.run(Command::Insert("unsaved ".into()));
    let doc = app.editor.active().unwrap().id;
    windows.apply_update_state(UpdateState::Ready("0.1.1".into()));
    windows.app(active).click_update();
    assert!(!windows.settle_for_test().1);
    windows.app(other).answer_save_prompt(SaveChoice::Discard);
    assert!(!windows.settle_for_test().1);
    assert!(windows.app(active).quit_pending());
    windows.app(other).auto_save(&[doc]);
    windows.app(other).wait_for_saves();
    assert_eq!(std::fs::read(&file).unwrap(), original);
    windows.app(active).answer_save_prompt(SaveChoice::Cancel);
    assert!(!windows.settle_for_test().1);
    let app = windows.app(other);
    assert!(app.editor.active().unwrap().is_dirty());
    app.auto_save(&[doc]);
    app.wait_for_saves();
    assert!(std::fs::read(&file).unwrap().starts_with(b"unsaved "));
}

#[test]
fn update_restart_does_not_recreate_a_file_deleted_during_confirmation() {
    use crate::plinth::{Plinth, UpdateState};
    let dir = sample_folder("restart-moved");
    let file = dir.join("short.rs");
    let moved = dir.join("moved.rs");
    let original = std::fs::read(&file).unwrap();
    let mut windows = Plinth::new(None, None);
    let key = windows.add_detached(app_with(&file, false));
    let app = windows.app(key);
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
    app.run(Command::Insert("unsaved".into()));
    windows.apply_update_state(UpdateState::Ready("0.1.1".into()));
    windows.app(key).click_update();
    assert!(!windows.settle_for_test().1);
    assert!(windows.app(key).quit_pending());
    std::fs::rename(&file, &moved).unwrap();
    windows.app(key).answer_save_prompt(SaveChoice::Save);
    assert!(!windows.settle_for_test().1);
    assert!(!file.exists());
    assert_eq!(std::fs::read(&moved).unwrap(), original);
    assert!(windows.app(key).editor.active().unwrap().is_dirty());
}

#[test]
fn update_restart_never_discards_edits_made_after_the_prompt_opened() {
    use crate::plinth::{Plinth, UpdateState};
    let mut windows = Plinth::new(None, None);
    let key = windows.add_detached(blank_app(false));
    let app = windows.app(key);
    app.new_file();
    app.run(Command::Insert("before".into()));
    windows.apply_update_state(UpdateState::Ready("0.1.1".into()));
    windows.app(key).click_update();
    assert!(!windows.settle_for_test().1);
    let app = windows.app(key);
    assert!(app.quit_pending());
    app.run(Command::Insert(" later".into()));
    app.answer_save_prompt(SaveChoice::Discard);
    assert!(!windows.settle_for_test().1);
    assert!(windows.app(key).editor.active().unwrap().is_dirty());
    assert!(!windows.restart_after_update());
}

#[test]
fn update_restart_ignores_a_late_save_choice_after_the_package_is_withdrawn() {
    use crate::plinth::{Plinth, UpdateState};
    let mut windows = Plinth::new(None, None);
    let key = windows.add_detached(blank_app(false));
    let app = windows.app(key);
    app.new_file();
    app.run(Command::Insert("keep this".into()));
    windows.apply_update_state(UpdateState::Ready("0.1.1".into()));
    windows.app(key).click_update();
    assert!(!windows.settle_for_test().1);
    assert!(windows.app(key).quit_pending());
    windows.apply_update_state(UpdateState::Idle);
    windows.app(key).answer_save_prompt(SaveChoice::Discard);
    assert!(!windows.settle_for_test().1);
    assert!(windows.app(key).window_update().is_none());
    assert!(windows.app(key).editor.active().unwrap().is_dirty());
}

#[test]
fn update_restart_ignores_a_late_save_as_after_the_channel_changes() {
    use crate::plinth::{Plinth, UpdateState};
    let mut windows = Plinth::new(None, None);
    let key = windows.add_detached(blank_app(false));
    let app = windows.app(key);
    app.new_file();
    app.run(Command::Insert("draft".into()));
    let id = app.editor.active().unwrap().id;
    windows.apply_update_state(UpdateState::Ready("0.1.1".into()));
    windows.app(key).click_update();
    assert!(!windows.settle_for_test().1);
    windows.app(key).answer_save_prompt(SaveChoice::Save);
    assert!(!windows.settle_for_test().1);
    assert!(windows.app(key).closing.continuation.is_some());
    windows.apply_update_state(UpdateState::Idle);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("draft.md");
    windows
        .app(key)
        .on_picked(Pick::SaveAs(id), Some(path.clone()));
    assert!(!windows.settle_for_test().1);
    assert_eq!(std::fs::read_to_string(path).unwrap().trim_end(), "draft");
    assert!(!windows.app(key).closing.quit_requested);
}

#[test]
fn update_restart_refuses_an_external_edit_even_before_the_watcher_runs() {
    use crate::plinth::{Plinth, UpdateState};
    let dir = sample_folder("restart-conflict");
    let path = dir.join("note.md");
    std::fs::write(&path, "original").unwrap();
    let mut windows = Plinth::new(None, None);
    let key = windows.add_detached(app_with(&path, false));
    let app = windows.app(key);
    app.config.hot_exit = Some(true);
    app.run(Command::Insert("my edit ".into()));
    std::fs::write(&path, "external edit").unwrap();
    *app.link.shared.update_state.borrow_mut() = UpdateState::Ready("0.1.1".into());
    app.click_update();
    assert!(!windows.settle_for_test().1);
    let app = windows.app(key);
    assert!(!app.link.shared.restart_after_update.get());
    let doc = app.editor.active().unwrap();
    assert!(doc.in_conflict());
    assert!(doc.is_dirty());
    assert_eq!(std::fs::read(&path).unwrap(), b"external edit");
}

#[test]
fn update_restart_waits_for_a_successful_save_after_a_workspace_lock_failure() {
    use crate::plinth::{Plinth, UpdateState};
    let dir = sample_folder("restart-locked");
    let path = dir.join("note.md");
    std::fs::write(&path, "original\n").unwrap();
    let mut windows = Plinth::new(None, None);
    let key = windows.add_detached(app_with(&path, false));
    let app = windows.app(key);
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
    app.run(Command::Insert("my edit ".into()));
    windows.apply_update_state(UpdateState::Ready("0.1.1".into()));
    let writer = plinth_config::WorkspaceLayout::new(&dir)
        .acquire_lock()
        .unwrap();
    windows.app(key).click_update();
    assert!(!windows.settle_for_test().1);
    windows.app(key).answer_save_prompt(SaveChoice::Save);
    assert!(!windows.settle_for_test().1);
    assert!(windows.app(key).editor.active().unwrap().is_dirty());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "original\n");
    drop(writer);
    windows.app(key).click_update();
    assert!(!windows.settle_for_test().1);
    windows.app(key).answer_save_prompt(SaveChoice::Save);
    assert!(windows.settle_for_test().1);
    assert!(windows.restart_after_update());
    assert_eq!(std::fs::read_to_string(path).unwrap(), "my edit original\n");
}

#[test]
fn update_restart_does_not_restore_an_explicitly_discarded_hot_exit_draft() {
    use crate::plinth::{Plinth, UpdateState};
    let dir = sample_folder("restart-hot-exit");
    let root = tempfile::tempdir().unwrap();
    let file = dir.join("short.rs");
    let original = std::fs::read(&file).unwrap();
    let mut windows = Plinth::new(None, None);
    let key = windows.add_detached(app_with(&file, false));
    let app = windows.app(key);
    app.backup.root = Some(root.path().to_owned());
    app.config.hot_exit = Some(true);
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
    app.run(Command::Insert("unsaved".into()));
    super::workspace::session::back_up_now(app);
    let folder = app.editor.workspace.as_ref().unwrap().root.clone();
    let backups = plinth_editor::backup::Backups::new(root.path(), Some(&folder));
    assert_eq!(backups.read_all().len(), 1);
    windows.apply_update_state(UpdateState::Ready("0.1.1".into()));
    let app = windows.app(key);
    assert_eq!(app.window_update(), Some(WindowUpdate::Restart));
    app.click_update();
    assert!(!windows.settle_for_test().1);
    windows.app(key).answer_save_prompt(SaveChoice::Cancel);
    assert!(!windows.settle_for_test().1);
    assert_eq!(backups.read_all().len(), 1);
    windows.app(key).click_update();
    assert!(!windows.settle_for_test().1);
    windows.app(key).answer_save_prompt(SaveChoice::Discard);
    assert!(windows.settle_for_test().1);
    windows.app(key).prepare_exit();
    assert!(backups.read_all().is_empty());
    assert_eq!(std::fs::read(&file).unwrap(), original);
}

#[test]
fn update_restart_rechecks_a_window_edited_during_another_save_prompt() {
    use crate::plinth::{Plinth, UpdateState};
    let mut windows = Plinth::new(None, None);
    let active = windows.add_detached(blank_app(false));
    let other = windows.add_detached(blank_app(false));
    for key in [active, other] {
        let app = windows.app(key);
        app.new_file();
        app.run(Command::Insert("before".into()));
    }
    let app = windows.app(active);
    *app.link.shared.update_state.borrow_mut() = UpdateState::Ready("0.1.1".into());
    app.click_update();
    assert!(!windows.settle_for_test().1);
    assert!(windows.app(other).quit_pending());
    windows.app(other).answer_save_prompt(SaveChoice::Discard);
    assert!(!windows.settle_for_test().1);
    assert!(windows.app(active).quit_pending());
    windows.app(other).run(Command::Insert(" later".into()));
    windows.app(active).answer_save_prompt(SaveChoice::Discard);
    assert!(!windows.settle_for_test().1);
    assert!(!windows.restart_after_update());
    assert!(!windows.app(other).closing.quit_requested);
    assert!(windows.app(other).editor.active().unwrap().is_dirty());
}

#[test]
fn writing_window_update_entry_works_with_the_status_bar_hidden() {
    use crate::plinth::{Plinth, UpdateState};
    let dir = sample_folder("update-entry");
    let mut windows = Plinth::new(None, None);
    let key = windows.add_detached(blank_app(false));
    let app = windows.app(key);
    app.panels.sidebar.legacy_chrome = false;
    app.config.hot_exit = Some(false);
    app.open_path(&dir);
    app.open_path(&dir.join("short.rs"));
    app.show_files();
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
    app.focus = Focus::Editor;
    app.run(Command::Insert("unsaved".into()));
    paint(app);
    assert!(!app.status_bar_shown());
    assert_eq!(app.panels.sidebar.navigation.update.w, 0.0);
    *app.link.shared.update.borrow_mut() = Some("0.1.1".into());
    *app.link.shared.update_state.borrow_mut() = UpdateState::Ready("0.1.1".into());
    paint(app);
    let update = app.panels.sidebar.navigation.update;
    assert!(update.w > 0.);
    click(app, (update.x + update.w / 2., update.y + update.h / 2.));
    assert!(!windows.settle_for_test().1);
    assert!(windows.app(key).quit_pending());
    assert!(!windows.restart_after_update());
}

#[test]
fn writing_window_update_moves_to_the_menu_and_clears_when_current() {
    use crate::app::workspace::notebook::SidebarTarget;
    use crate::plinth::UpdateState;
    let base = sample_folder("update-preview");
    let dir = base.join("旅行手记");
    std::fs::create_dir_all(dir.join("影像")).unwrap();
    let path = dir.join("京都的清晨.md");
    std::fs::write(&path, "# 京都的清晨\n\n沿着鸭川往北走，第一班电车刚刚经过桥头。面包店的灯已经亮了，街上还有一点薄雾。\n\n## 今天的路线\n\n- 出町柳的河岸\n- 糺之森的小路\n- 一家藏在巷子里的咖啡店\n\n## 随身清单\n\n- [x] 相机和备用电池\n- [ ] 手帐和铅笔\n").unwrap();
    std::fs::write(dir.join("出发前.md"), "# 出发前").unwrap();
    std::fs::write(dir.join("行程安排.md"), "# 行程安排").unwrap();
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(940.0, 610.0, SCALE);
    app.open_path(&dir);
    app.open_path(&path);
    app.set_preview_mode(plinth_editor::PreviewMode::Preview);
    app.wait_for_markdown();
    app.set_sidebar(true);
    paint(&mut app);
    let settings = app.panels.sidebar.navigation.settings;
    assert!(settings.w > 0.0);
    assert_eq!(app.panels.sidebar.navigation.update.w, 0.0);
    let found = Some("0.1.1".to_owned());
    *app.link.shared.update_state.borrow_mut() = UpdateState::Found("0.1.1".into());
    assert!(app.window_update().is_none());
    *app.link.shared.update_state.borrow_mut() = UpdateState::Downloading("0.1.1".into(), 100);
    assert!(app.window_update().is_none());
    *app.link.shared.update_state.borrow_mut() = UpdateState::Verifying("0.1.1".into());
    assert!(app.window_update().is_none());
    *app.link.shared.update_state.borrow_mut() = UpdateState::Ready("0.1.1".into());
    *app.link.shared.update.borrow_mut() = found;
    shoot(&mut app, "update-sidebar");
    let button = app.panels.sidebar.navigation.update;
    assert!(button.w > 26.0);
    let nav = &app.panels.sidebar.navigation;
    assert!(nav.new_menu.right() < button.x);
    assert!(button.right() < nav.locate.x);
    assert!(nav.locate.right() < nav.settings.x);
    let at = (button.x + button.w * 0.5, button.y + button.h * 0.5);
    app.on_mouse_move(at.0, at.1);
    assert!(app.pointer.hover.has_tooltip());
    app.overlays.tooltip.since = Some(Instant::now() - Duration::from_secs(1));
    shoot(&mut app, "update-hover");
    let update = app.window_update().unwrap();
    assert_eq!(update.title(), plinth_i18n::t!("workspace-status-update"));
    app.return_to_new_tab();
    paint(&mut app);
    assert!(
        !app.hits
            .start
            .entries()
            .any(|(_, a)| matches!(a, StartAction::Update(_)))
    );
    app.open_path(&path);
    paint(&mut app);
    app.on_mouse_move(at.0, at.1);
    assert_eq!(
        app.pointer.hover,
        Hover::Sidebar(SidebarHover::NotebookNav(SidebarTarget::Update(update)))
    );
    app.set_sidebar(false);
    app.on_mouse_move(490.0, 52.0);
    app.track_modules();
    app.wait_for_markdown();
    shoot(&mut app, "update-collapsed");
    assert!(app.update_in_menu());
    let more = app.layout.doc_actions;
    click(&mut app, (more.right() - 14.0, more.y + 14.0));
    assert!(menu_commands(&app).contains(&(MenuCommand::ApplyUpdate(update), true)));
    shoot(&mut app, "update-menu");
    // 菜单展开后版本已失效，旧命令不能触发任何更新或重启。
    *app.link.shared.update.borrow_mut() = None;
    *app.link.shared.update_state.borrow_mut() = UpdateState::Latest;
    app.run_menu_command(MenuCommand::ApplyUpdate(update));
    assert!(!app.update_in_menu());
    app.set_sidebar(true);
    paint(&mut app);
    assert_eq!(app.panels.sidebar.navigation.settings, settings);
    assert_eq!(app.panels.sidebar.navigation.update.w, 0.0);
}

#[test]
fn writing_window_update_on_start_page_and_app_menu_follows_progress() {
    use crate::plinth::UpdateState;
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    *app.link.shared.update.borrow_mut() = Some("0.1.1".into());
    *app.link.shared.update_state.borrow_mut() = UpdateState::Found("0.1.1".into());
    shoot(&mut app, "update-start");
    let action = app.window_update().unwrap();
    let rect = app
        .hits
        .start
        .rect_of(&StartAction::Update(action))
        .unwrap();
    app.on_mouse_move(rect.x + 10.0, rect.y + 10.0);
    assert_eq!(
        app.pointer.hover,
        Hover::Overlay(OverlayHover::Start(StartAction::Update(action)))
    );
    assert!(app.pointer.hover.has_tooltip());
    click(&mut app, (rect.x + 10.0, rect.y + 10.0));
    assert!(!app.settings.open);
    *app.link.shared.update_state.borrow_mut() = UpdateState::Downloading("0.1.1".into(), 57);
    let busy = app.window_update().unwrap();
    assert!(!busy.enabled());
    assert!(app.app_menu_entries().iter().any(
        |entry| matches!(entry, MenuEntry::Item(MenuCommand::ApplyUpdate(u),false) if *u == busy)
    ));
    *app.link.shared.update_state.borrow_mut() = UpdateState::Ready("0.1.1".into());
    app.activate_window_update(action);
    assert!(!app.link.shared.restart_after_update.get());
    app.init_standalone_doc();
    app.open_path(&sample_folder("update-single").join("short.rs"));
    assert!(app.window_update().is_none());
    app.close_tab(app.editor.active.unwrap());
    assert!(app.is_start_home());
    assert_eq!(app.window_update(), Some(WindowUpdate::Restart));
}

#[test]
fn notice_card_and_button_hits_come_from_hitmap() {
    use crate::app::hits::NoticeHit;
    let mut app = blank_app(false);
    app.notify_with(
        NoticeKind::Info,
        "Saved copy ready",
        NoticeAction::ReleaseNotes(None),
    );
    paint(&mut app);

    let card = app.hits.notice.rect_of(&NoticeHit::Card).unwrap();
    let button = app.hits.notice.rect_of(&NoticeHit::Button).unwrap();
    assert!(card.contains(button.x + button.w * 0.5, button.y + button.h * 0.5));

    let bx = button.x + button.w * 0.5;
    let by = button.y + button.h * 0.5;
    assert_eq!(app.hits.notice.at(bx, by), Some(&NoticeHit::Button));
    app.on_mouse_move(bx, by);
    assert_eq!(app.pointer.hover, Hover::Chrome(ChromeHover::NoticeButton));
    assert!(app.over_corner_card(bx, by));

    let cx = card.x + 12.0;
    let cy = card.y + card.h * 0.5;
    assert_eq!(app.hits.notice.at(cx, cy), Some(&NoticeHit::Card));
    app.on_mouse_move(cx, cy);
    assert_eq!(app.pointer.hover, Hover::None);
    assert!(app.over_corner_card(cx, cy));

    assert_eq!(app.hits.notice.at(card.x - 10.0, cy), None);
    assert!(!app.over_corner_card(card.x - 10.0, cy));
}

#[test]
fn large_word_counts_coalesce_edits_and_flush_the_latest_selection() {
    let dir = sample_folder("word-count-coalescing");
    let path = dir.join("draft.md");
    std::fs::write(&path, "Plinth words here.\n".repeat(8000)).unwrap();
    let mut app = app_with(&path, false);
    let start = Instant::now();
    app.track_words_at(start);
    let (initial, _) = app.word_count().unwrap();
    assert!(initial > 0);
    assert_eq!(app.word_count_tick(start), None);

    app.run(Command::Insert("one ".into()));
    app.track_words_at(start);
    let until = app.word_count_tick(start).unwrap();
    assert!(until > start && until <= start + Duration::from_millis(200));
    app.run(Command::Insert("two ".into()));
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::new(0, 7);
    let before = until - Duration::from_millis(1);
    app.track_words_at(before);
    assert_eq!(app.word_count_tick(before), Some(until));
    assert_eq!(app.word_count(), Some((initial, 0)));
    assert_eq!(app.word_count_tick(until), None);
    assert_eq!(app.word_count(), Some((initial + 2, 2)));
    assert_eq!(app.read_word_count(), Some(initial + 2));

    // 同一版本只改选区时立即返回。改统计口径也不用等上一轮计时。
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::new(0, 3);
    app.track_words_at(until);
    assert_eq!(app.word_count(), Some((initial + 2, 1)));
    app.config.ui_word_count_unit = Some(plinth_config::WordCountUnit::Characters);
    app.track_words_at(until);
    assert_eq!(app.word_count().unwrap().1, 3);
    assert_eq!(app.read_word_count(), Some(initial + 2));
    assert_eq!(app.word_count_tick(until), None);
}

#[test]
fn large_word_counts_do_not_delay_other_tabs_or_small_edits() {
    let dir = sample_folder("word-count-tabs");
    let long = dir.join("long.md");
    let short = dir.join("note.md");
    std::fs::write(&long, "Plinth words here.\n".repeat(8000)).unwrap();
    std::fs::write(&short, "short note").unwrap();
    let mut app = app_with(&long, false);
    let start = Instant::now();
    app.track_words_at(start);
    app.run(Command::Insert("one ".into()));
    app.track_words_at(start);
    assert!(app.word_count_tick(start).is_some());

    app.open_path(&short);
    app.track_words_at(start);
    assert_eq!(app.word_count_tick(start), None);
    assert_eq!(app.word_count(), Some((2, 0)));
    app.run(Command::Insert("one ".into()));
    app.track_words_at(start);
    assert_eq!(app.word_count(), Some((3, 0)));
    assert_eq!(app.word_count_tick(start), None);
}

#[test]
fn hidden_counts_leave_typing_alone_and_resume_with_current_text_and_selection() {
    use plinth_config::{StatusBarMode, WordCountUnit};
    let dir = sample_folder("status-count-consumers");
    let note = dir.join("draft.md");
    let original = "word here\n".repeat(16000);
    std::fs::write(&note, &original).unwrap();
    let mut app = app_with(&note, false);
    app.panels.sidebar.legacy_chrome = false;
    app.config.status_bar_mode = Some(StatusBarMode::Hidden);
    let now = Instant::now();
    for _ in 0..20 {
        app.run(Command::Insert("中".into()));
        app.track_words_at(now);
        assert!(app.status.words.done.is_none());
        assert!(app.status.words.read_done.is_none());
        assert!(app.word_count_tick(now).is_none());
    }
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.selection, plinth_core::Selection::point(20));
    assert_eq!(
        doc.text().rope().unwrap().to_string(),
        format!("{}{original}", "中".repeat(20))
    );

    app.config.status_bar_mode = Some(StatusBarMode::Floating);
    app.config.status_bar_show_lines = Some(true);
    app.config.status_bar_show_words = Some(false);
    app.config.status_bar_show_read_time = Some(false);
    app.config.ui_word_count_unit = Some(WordCountUnit::Characters);
    app.track_words_at(now);
    assert!(app.status.words.done.is_none());

    app.config.status_bar_show_read_time = Some(true);
    app.track_words_at(now);
    assert_eq!(app.read_word_count(), Some(32020));
    app.config.status_bar_show_words = Some(true);
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::new(0, 21);
    app.track_words_at(now);
    assert_eq!(app.word_count(), Some((128020, 21)));
    app.config.status_bar_show_selection = Some(false);
    app.track_words_at(now);
    assert_eq!(app.word_count(), Some((128020, 0)));
    app.run(Command::Insert("文".into()));
    app.track_words_at(now);
    assert!(app.word_count_tick(now).is_some());
    app.config.status_bar_mode = Some(StatusBarMode::Hidden);
    app.track_words_at(now);
    assert_eq!(app.word_count_tick(now), None);
    assert_eq!(app.word_count(), None);
    app.config.status_bar_mode = Some(StatusBarMode::Bar);
    app.config.status_bar_show_read_time = Some(false);
    let previous_read = app.status.words.read_done;
    app.track_words_at(now);
    assert_eq!(app.word_count(), Some((128000, 0)));
    assert_eq!(app.status.words.read_done, previous_read);
    app.config.status_bar_show_read_time = Some(true);
    app.track_words_at(now);
    assert_eq!(app.read_word_count(), Some(32001));

    app.run(Command::Undo);
    app.track_words_at(now + Duration::from_secs(1));
    assert_eq!(app.word_count(), Some((128020, 0)));
    app.run(Command::Redo);
    app.track_words_at(now + Duration::from_secs(2));
    assert_eq!(app.word_count(), Some((128000, 0)));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn read_only_mode_follows_the_window_without_changing_individual_file_locks() {
    use crate::app::input::context_menu::{MenuCommand, MenuEntry};
    use crate::app::input::desktop_menu::spec::{DesktopEntry, view_entries};
    use crate::keymap::Action;

    let dir = sample_folder("read-only-mode");
    for name in ["one.md", "two.md", "three.md"] {
        std::fs::write(dir.join(name), "# Note\n").unwrap();
    }
    let mut app = app_with(&dir.join("one.md"), false);
    app.panels.sidebar.legacy_chrome = false;
    app.config.ui_layout_preset = Some(plinth_config::LayoutPreset::Workbench);
    app.config.status_bar_show_save_state = Some(true);
    let first = app.editor.active().unwrap().id;
    app.set_read_only(first, true);
    app.open_external_file(&dir.join("two.md"), true);
    assert_eq!(app.editor.tab_count(), 2);
    paint(&mut app);
    app.open_status_menu(StatusItem::SaveState);
    app.run_menu_command(MenuCommand::StatusToggleReadOnly);

    // Switching back to a tab and opening another note must both keep the mode.
    app.open_path(&dir.join("one.md"));
    app.open_path(&dir.join("two.md"));
    assert!(app.editor.active().unwrap().readonly_reason().is_some());
    app.open_path(&dir.join("three.md"));
    let third = app.editor.active().unwrap().id;
    assert!(app.editor.active().unwrap().readonly_reason().is_some());
    assert!(app.status_menu_checked(MenuCommand::StatusToggleReadOnly));
    assert!(
        app.editor
            .documents
            .iter()
            .all(|d| d.is_locked() == (d.id == first))
    );
    app.run(Command::Insert("blocked".into()));
    assert!(!app.editor.active().unwrap().is_dirty());

    let mode = Action::ToggleReadOnlyAll;
    assert!(
        view_entries(true)
            .iter()
            .any(|entry| matches!(entry, DesktopEntry::Command(action) if *action == mode))
    );
    assert!(
        app.doc_more_menu_entries()
            .contains(&MenuEntry::Item(MenuCommand::DesktopAction(mode), true))
    );
    assert!(app.desktop_menu_state(mode).checked);
    app.run_desktop_menu_action(mode);
    assert!(!app.status_menu_checked(MenuCommand::StatusToggleReadOnly));
    assert!(app.editor.document(first).unwrap().is_locked());
    assert!(
        app.editor
            .document(third)
            .unwrap()
            .readonly_reason()
            .is_none()
    );
    assert_eq!(app.state.readonly_files.len(), 1);

    app.open_path(&dir.join("one.md"));
    if std::env::var_os("PLINTH_SNAPSHOT_DIR").is_some() {
        let previous = plinth_i18n::locale();
        app.frame
            .renderer
            .as_mut()
            .unwrap()
            .resize_offscreen(420., 560., 1.);
        app.relayout();
        for (lang, name) in [
            (plinth_i18n::Locale::ZhCn, "read-only-zh-narrow"),
            (plinth_i18n::Locale::EnUs, "read-only-en-narrow"),
        ] {
            plinth_i18n::set_locale(lang);
            paint(&mut app);
            app.open_status_menu(StatusItem::SaveState);
            shoot(&mut app, name);
            app.dismiss_popup();
        }
        plinth_i18n::set_locale(previous);
    }
    paint(&mut app);
    app.open_status_menu(StatusItem::SaveState);
    app.run_menu_command(MenuCommand::ReadOnly(false));
    assert!(!app.editor.document(first).unwrap().is_locked());
    assert!(app.state.readonly_files.is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}
