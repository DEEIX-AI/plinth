//! 状态栏的测试：路径（面包屑）窗口目录菜单及状态栏胶囊点击跳转。

use std::time::Duration;

use super::*;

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
    use crate::app::input::context_menu::{MenuCommand, MenuTarget};
    use crate::app::{OutlineMode, OutlineTarget, SidebarView, StatusItem, StatusKey};

    let dir = sample_folder("status-words-zoom-backlinks");
    std::fs::write(dir.join("target.md"), "# Target\n\nBody text here.\n").unwrap();
    std::fs::write(dir.join("linker.md"), "# Linker\n\nSee [[target]].\n").unwrap();

    let mut app = app_with(&dir, false);
    app.panels.sidebar.legacy_chrome = false;
    app.config.status_bar = Some(true);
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

    let entries = app.status.motion.entries();
    assert!(entries.iter().any(|(k, _)| *k == StatusKey::Words));
    assert!(
        entries
            .iter()
            .any(|(k, text)| *k == StatusKey::Zoom && *text == "125%")
    );
    assert!(entries.iter().any(|(k, _)| *k == StatusKey::Backlinks));

    app.open_status_menu(StatusItem::Words);
    assert_eq!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(&MenuTarget::WordCountUnit)
    );

    app.open_status_menu(StatusItem::Zoom);
    assert_eq!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(&MenuTarget::Zoom)
    );
    assert!(app.menu_checked(MenuCommand::ZoomPercent(125)));

    app.open_status_menu(StatusItem::Backlinks);
    assert!(app.panels.outline.open);
    assert!(app.in_document_outline());
    assert_eq!(app.panels.sidebar.view, SidebarView::Files);
    assert_eq!(app.panels.outline.mode, OutlineMode::Backlinks);
    paint(&mut app);
    assert_eq!(app.panels.outline.backlinks.len(), 1);
    app.press_outline(OutlineTarget::Backlink(0));
    assert_eq!(
        app.editor
            .active()
            .and_then(|d| d.path.as_deref())
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str()),
        Some("linker.md")
    );

    let _ = std::fs::remove_dir_all(&dir);
}
