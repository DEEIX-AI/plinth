//! 「快捷键」页：原位点击录制（无冲突即刻保存、冲突展开确认、清空与恢复默认）、右键菜单、
//! 顶部「恢复全部默认」、IDE 命令隐藏与模块开关联动。

use super::*;
use crate::app::input::context_menu::{MenuCommand, MenuTarget};
use crate::keymap::{Action, Context, Custom, KeyCode, Lookup, Mods, Stroke};

/// 主修饰键：macOS 上是 ⌘，其他系统上是 Ctrl。
fn command() -> Mods {
    if cfg!(target_os = "macos") {
        Mods::META
    } else {
        Mods::CTRL
    }
}

fn key(key: KeyCode, mods: Mods) -> Stroke {
    Stroke { key, mods }
}

/// 在编辑区按下 `stroke` 时第一个要执行的命令。
fn runs(stroke: Stroke) -> Option<Action> {
    match crate::keymap::lookup(&crate::keymap::current(), stroke, None, Context::Editor) {
        Lookup::Run(actions) => actions.first().copied(),
        _ => None,
    }
}

/// 把「快捷键」页中命令 `action` 的一行滚进列表中间，并把鼠标移到这一行上。
fn show_row(app: &mut App, action: Action) {
    let keys = app.keys_layout();
    let (rect, _) = keys.rows().find(|(_, row)| row.action == action).unwrap();
    let to = app.settings.scroll + rect.y - keys.list.y - keys.list.h / 2.0;
    app.settings.scroll = to.clamp(0.0, keys.max_scroll());
    let point = settings_point(app, SettingsPart::KeyRow(action));
    app.on_mouse_move(point.0, point.1);
    paint(app);
}

/// 打开设置的「快捷键」页。
fn keys_page() -> App {
    crate::keymap::install(&Custom::default());
    let mut app = blank_app(false);
    app.open_settings();
    click_part(&mut app, SettingsPart::Page(SettingsPage::Keys));
    paint(&mut app);
    app
}

#[test]
fn shortcuts_rebind_in_place_and_warn_on_conflicts() {
    let mut app = keys_page();
    // 默认态没有「恢复全部默认」按钮。
    assert!(app.keys_layout().header.reset_all.is_none());

    // 无冲突的键按下即刻保存生效（一步完成，不展开额外表单）。
    let unused = key(KeyCode::Char('y'), command() | Mods::ALT);
    assert_eq!(runs(unused), None);
    show_row(&mut app, Action::ExportPdf);
    click_part(&mut app, SettingsPart::KeyRow(Action::ExportPdf));
    assert_eq!(
        app.settings.key_edit.as_ref().map(|e| e.action),
        Some(Action::ExportPdf)
    );
    app.key_edit_stroke(unused);
    assert!(app.settings.key_edit.is_none());
    assert_eq!(app.current_keys(Action::ExportPdf), [(unused, None)]);
    assert!(app.shortcut_customized(Action::ExportPdf));
    assert_eq!(runs(unused), Some(Action::ExportPdf));
    paint(&mut app);
    assert!(app.keys_layout().header.reset_all.is_some());

    // 按下冲突键时：行下方展开确认条并列出冲突命令；点「取消」或按 Esc 放弃，点「替换」确认。
    let save_key = key(KeyCode::Char('s'), command());
    assert_eq!(runs(save_key), Some(Action::Save));
    show_row(&mut app, Action::ExportHtml);
    click_part(&mut app, SettingsPart::KeyRow(Action::ExportHtml));
    app.key_edit_stroke(save_key);
    assert_eq!(app.key_edit_conflicts(), [Action::Save]);
    assert!(app.settings.key_edit.as_ref().unwrap().pending.is_some());
    paint(&mut app);
    click_part(&mut app, SettingsPart::KeyCancel);
    assert!(app.settings.key_edit.is_none());
    assert_eq!(runs(save_key), Some(Action::Save));

    show_row(&mut app, Action::ExportHtml);
    click_part(&mut app, SettingsPart::KeyRow(Action::ExportHtml));
    app.key_edit_stroke(save_key);
    paint(&mut app);
    click_part(&mut app, SettingsPart::KeySave);
    assert!(app.settings.key_edit.is_none());
    assert_eq!(runs(save_key), Some(Action::ExportHtml));
    assert!(app.current_keys(Action::Save).is_empty());

    // 录制态点击胶囊内的 × 或按 Backspace 清空为「未设置」。
    show_row(&mut app, Action::ExportHtml);
    click_part(&mut app, SettingsPart::KeyRow(Action::ExportHtml));
    paint(&mut app);
    click_part(&mut app, SettingsPart::KeyClear);
    assert!(app.settings.key_edit.is_none());
    assert!(app.current_keys(Action::ExportHtml).is_empty());

    show_row(&mut app, Action::ExportPdf);
    click_part(&mut app, SettingsPart::KeyRow(Action::ExportPdf));
    app.key_edit_stroke(key(KeyCode::Backspace, Mods::NONE));
    assert!(app.current_keys(Action::ExportPdf).is_empty());

    // 先将 Undo 改为别的键，再点击该行右侧「恢复默认」可单条恢复。
    let undo_key = key(KeyCode::Char('z'), command());
    show_row(&mut app, Action::Undo);
    click_part(&mut app, SettingsPart::KeyRow(Action::Undo));
    app.key_edit_stroke(unused);
    assert_eq!(app.current_keys(Action::Undo), [(unused, None)]);
    assert!(app.shortcut_customized(Action::Undo));
    show_row(&mut app, Action::Undo);
    click_part(&mut app, SettingsPart::KeyReset(Action::Undo));
    assert_eq!(runs(undo_key), Some(Action::Undo));
    assert!(!app.shortcut_customized(Action::Undo));

    // 右键菜单保留「更改 / 移除 / 恢复默认」，顶部「恢复全部默认」清空全部自定义修改。
    let point = settings_point(&app, SettingsPart::KeyRow(Action::Undo));
    app.context_click(point.0, point.1);
    let menu = app.overlays.context_menu.as_ref().expect("右键菜单");
    assert_eq!(menu.target, MenuTarget::Shortcut(Action::Undo));
    app.run_menu_command(MenuCommand::ShortcutRemove);
    assert!(app.current_keys(Action::Undo).is_empty());
    paint(&mut app);
    click_part(&mut app, SettingsPart::KeyResetAll);
    assert!(app.config.shortcuts.is_empty());
    assert!(app.keys_layout().header.reset_all.is_none());
}

/// 纯打字键警告展开；底部行展开警告后列表自动滚到整行可见。
#[test]
fn plain_typing_key_warns_and_bottom_expansion_scrolls_into_view() {
    let mut app = keys_page();
    show_row(&mut app, Action::Find);
    click_part(&mut app, SettingsPart::KeyRow(Action::Find));
    app.key_edit_stroke(key(KeyCode::Char('q'), Mods::NONE));
    assert!(app.key_edit_takes_typing());
    assert!(app.settings.key_edit.as_ref().unwrap().pending.is_some());
    app.cancel_key_edit();

    // 列表底部的一行展开警告后整行可见。
    let keys = app.keys_layout();
    app.settings.scroll = keys.max_scroll();
    let last = keys.rows().last().unwrap().1.action;
    let keys = app.keys_layout();
    let (rect, _) = keys.rows().find(|(_, row)| row.action == last).unwrap();
    app.settings.scroll -= keys.list.bottom() - rect.bottom() + 1.0;
    app.start_key_edit(last);
    app.key_edit_stroke(key(KeyCode::Char('q'), Mods::NONE));
    let keys = app.keys_layout();
    let (rect, _) = keys.rows().find(|(_, row)| row.action == last).unwrap();
    assert!(
        rect.bottom() <= keys.list.bottom() + 0.5,
        "{rect:?} {:?}",
        keys.list
    );
}

#[test]
#[ignore = "截图，手动运行"]
fn shoot_keys_page() {
    for dark in [false, true] {
        crate::keymap::install(&Custom::default());
        let mut app = blank_app(dark);
        app.open_settings();
        click_part(&mut app, SettingsPart::Page(SettingsPage::Keys));
        paint(&mut app);
        let mut custom = Custom::default();
        custom.set(
            Action::ExportPdf,
            vec![(key(KeyCode::Char('e'), command() | Mods::ALT), None)],
        );
        app.change_shortcuts(|c| *c = custom);
        show_row(&mut app, Action::ExportPdf);
        let theme = if dark { "dark" } else { "light" };
        shoot(&mut app, &format!("keys-hover-{theme}"));
        show_row(&mut app, Action::QuickOpen);
        click_part(&mut app, SettingsPart::KeyRow(Action::QuickOpen));
        app.key_edit_stroke(key(KeyCode::Char('s'), command()));
        shoot(&mut app, &format!("keys-edit-{theme}"));
    }
}

#[cfg(feature = "experimental-modules")]
#[test]
fn keys_list_hides_disabled_module_commands_and_ide_remnants() {
    let mut app = keys_page();
    let has_action = |app: &App, action: Action| {
        app.keys_layout()
            .rows()
            .any(|(_, row)| row.action == action)
    };

    assert!(!has_action(&app, Action::ToggleTerminal));
    assert!(!has_action(&app, Action::PasteAsAi));
    assert!(!has_action(&app, Action::ToggleComment));
    assert!(!has_action(&app, Action::Fold));
    assert!(!has_action(&app, Action::AddCursorBelow));

    app.config.terminal_enabled = Some(true);
    assert!(has_action(&app, Action::ToggleTerminal));

    app.config.experimental_agent = Some(true);
    assert!(has_action(&app, Action::PasteAsAi));
}
