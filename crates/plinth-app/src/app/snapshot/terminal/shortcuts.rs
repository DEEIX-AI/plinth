//! 终端输入策略的回归测试：主屏程序、备用屏、未知状态、组合键和数字直达。

use super::*;
use crate::keymap::{Action, KeyCode, Lookup, Mods, Os, Stroke};
use plinth_pty::protocol::{Block, Modes};

fn key(mods: Mods, key: KeyCode) -> Stroke {
    Stroke { mods, key }
}

fn cmd() -> Mods {
    if Os::CURRENT == Os::Mac {
        Mods::META
    } else {
        Mods::CTRL
    }
}

/// 已完成一条命令，并明确回到 shell 提示符的快照。
fn at_prompt(app: &mut App) {
    app.terminal.tab_mut().unwrap().blocks = vec![
        Block {
            id: 1,
            prompt: 0,
            output: Some(1),
            end: Some(2),
            exit: Some(0),
            ..Block::default()
        },
        Block {
            id: 2,
            prompt: 2,
            ..Block::default()
        },
    ];
}

/// 程序能收到的命令块按键：F8 在各系统上都会发送给程序。
fn next_error() -> Stroke {
    key(Mods::NONE, KeyCode::F(8))
}

#[test]
fn running_programs_and_interaction_modes_receive_navigation_keys() {
    let mut app = blank_app(false);
    show_terminal(&mut app, "output");
    let mac = Os::CURRENT == Os::Mac;
    let previous = key(cmd(), KeyCode::Up);
    for mode in [
        Modes::ALT_SCREEN,
        Modes::MOUSE_PRESS,
        Modes::MOUSE_DRAG,
        Modes::MOUSE_MOTION,
    ] {
        at_prompt(&mut app);
        app.terminal.tab_mut().unwrap().modes.set(mode, true);
        assert!(!app.terminal_at_prompt());
        assert!(!app.binds(next_error()));
        // macOS 上带 ⌘ 的组合不发送给程序，让出只会使按键失效。
        assert_eq!(app.binds(previous), mac);
        app.terminal.tab_mut().unwrap().modes.set(mode, false);
    }
    at_prompt(&mut app);
    app.terminal.tab_mut().unwrap().keyboard = 1;
    assert!(
        !app.binds(next_error()),
        "主屏程序请求键盘协议后也应收到按键"
    );
    assert_eq!(app.binds(previous), mac);
    app.terminal.tab_mut().unwrap().keyboard = 0;
    app.terminal
        .tab_mut()
        .unwrap()
        .blocks
        .last_mut()
        .unwrap()
        .output = Some(3);
    assert!(!app.binds(next_error()), "运行中的命令和主屏程序应收到按键");
    assert_eq!(app.binds(previous), mac);
    app.config.terminal_shell_integration = Some(false);
    at_prompt(&mut app);
    assert!(!app.binds(next_error()));
}

#[test]
fn the_panel_toggle_closes_in_one_press_wherever_the_focus_is() {
    let mut app = blank_app(false);
    show_terminal(&mut app, "one");
    let toggle = key(cmd(), KeyCode::Char('j'));

    // 焦点在面板外：进出终端的键先把焦点放进去，面板开关直接收起，焦点留在原处。
    app.focus = Focus::Editor;
    assert!(app.run_action(Action::ToggleTerminal));
    assert!(app.terminal.open);
    assert_eq!(app.focus, Focus::Terminal);
    app.focus = Focus::Editor;
    assert!(app.on_shortcut(toggle));
    assert!(!app.terminal.open);
    assert_eq!(app.focus, Focus::Editor);

    // 面板关着时打开并聚焦，标签不增加。
    assert!(app.on_shortcut(toggle));
    assert!(app.terminal.open);
    assert_eq!(app.focus, Focus::Terminal);
    assert_eq!(app.terminal.tabs.len(), 1);

    // 终端应用优先时仍保留面板开关；macOS 以外的系统上 Ctrl+J 在终端里交给 shell。
    app.config.terminal_application_priority = Some(true);
    assert_eq!(app.binds(toggle), Os::CURRENT == Os::Mac);
    assert!(app.run_action(Action::ToggleTerminalPanel));
    assert!(!app.terminal.open);
    assert_eq!(app.focus, Focus::Editor);
}

/// 单按 Ctrl 的复制键（Windows 上的 `Ctrl+C`）只在有选区时复制，复制后清除选区，再按一次即
/// 发给程序。
#[test]
fn plain_ctrl_c_copies_only_with_a_selection() {
    use crate::keymap::Custom;
    let mut app = blank_app(false);
    let shortcuts = [("terminalCopy".to_owned(), vec!["ctrl+c".to_owned()])].into();
    crate::keymap::install(&Custom::from_config(&shortcuts).0);
    show_terminal(&mut app, "output");
    app.focus = Focus::Terminal;
    let ctrl_c = key(Mods::CTRL, KeyCode::Char('c'));
    assert_eq!(app.lookup_shortcut(ctrl_c, None), Lookup::None);

    app.terminal_select_all();
    assert!(matches!(
        app.lookup_shortcut(ctrl_c, None),
        Lookup::Run(actions) if actions == [Action::TerminalCopy]
    ));
    assert!(app.on_shortcut(ctrl_c));
    assert_eq!(app.clipboard.copied.as_deref(), Some("output"));
    assert!(app.terminal.tab().unwrap().selection.is_none());
    assert!(!app.on_shortcut(ctrl_c));
    crate::keymap::install(&Custom::default());
}
