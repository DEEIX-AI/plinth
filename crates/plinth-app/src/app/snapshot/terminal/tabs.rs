//! 竖向终端标签的布局、滚动与拖动，及终端内容区域的隔离。

use super::*;

#[test]
fn a_python_environment_follows_the_recorded_answer() {
    let dir = sample_folder("terminal-python-choice");
    let mut app = app_with(&dir.join("short.rs"), false);
    let dir = app.editor.root().expect("打开了目录").to_path_buf();
    app.terminal.want = vec![Vec::new()];
    // 目录里没有环境：没有可加载的，也不需要询问。
    assert_eq!(app.python_choices(), Some(vec![true]));

    let venv = dir.join(".venv");
    std::fs::create_dir_all(&venv).unwrap();
    std::fs::write(venv.join("pyvenv.cfg"), "home = /usr/bin\n").unwrap();
    // 测试中没有窗口，无法询问：按同意处理。
    assert_eq!(app.python_choices(), Some(vec![true]));

    // 拒绝只在本次运行中有效，不写入状态；同意长期记录，并覆盖此前的拒绝。
    app.answered_python_environment(venv.clone(), false);
    assert_eq!(app.python_choices(), Some(vec![false]));
    assert_eq!(app.state.trusted_repo(&venv), None);
    app.terminal.python_declined.clear();
    assert_eq!(app.python_choices(), Some(vec![true]), "下次启动时重新询问");
    app.answered_python_environment(venv.clone(), false);
    app.answered_python_environment(venv.clone(), true);
    assert_eq!(app.python_choices(), Some(vec![true]));
    assert_eq!(app.state.trusted_repo(&venv), Some(1));

    // 正在询问时等着建的标签不建。
    app.terminal.python_asking = Some(venv);
    assert_eq!(app.python_choices(), None);
    app.terminal.python_asking = None;

    // 关掉 shell 集成时不加载。
    app.config.terminal_shell_integration = Some(false);
    assert_eq!(app.python_choices(), Some(vec![false]));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_shell_that_exits_cleanly_closes_its_tab() {
    let mut app = blank_app(false);
    show_terminal(&mut app, "one");
    add_tab(&mut app, "zsh", "two");
    let (first, second) = (app.terminal.tabs[0].id, app.terminal.tabs[1].id);

    // 异常退出：标签留着，用户要看退出码和输出。
    app.terminal_message(FromHelper::Exited {
        tab: second,
        code: 1,
    });
    assert_eq!(app.terminal.tabs.len(), 2);
    assert!(app.terminal.tabs[1].ended.is_some());

    // 正常退出：标签直接关闭；最后一个关闭时面板收起。
    app.terminal_message(FromHelper::Exited {
        tab: first,
        code: 0,
    });
    assert_eq!(app.terminal.tabs.len(), 1);
    assert_eq!(app.terminal.tabs[0].id, second);
}

/// 拆分过的终端标签：各终端并排，点哪个哪个到前台，关掉前台的由相邻的补上，现场里各记成一个标签。
#[test]
fn a_split_terminal_tab_shows_its_terminals_side_by_side() {
    let dir = sample_folder("terminal-split");
    let mut app = app_with(&dir.join("short.rs"), false);
    let _term = show_terminal(&mut app, "left\r\n");
    let whole = app.terminal_content_card();
    let first = app.terminal.tab().unwrap().id;

    // 标签和终端里的右键菜单都能拆分：新终端排进这个标签。
    for target in [MenuTarget::TerminalTab(first), MenuTarget::Terminal(None)] {
        app.open_context_menu(target, (whole.x + 20.0, whole.y + 20.0));
        assert!(menu_commands(&app).contains(&(MenuCommand::SplitTerminal, true)));
        app.overlays.context_menu = None;
    }
    app.open_context_menu(MenuTarget::TerminalTab(first), (whole.x, whole.y));
    let wanted = app.terminal.want.len();
    app.run_menu_command(MenuCommand::SplitTerminal);
    // 再拆一次：两个请求各记着要加进的标签。
    app.split_terminal();
    assert_eq!(app.terminal.want.len(), wanted + 2);
    assert_eq!(app.terminal.want_into[wanted..], [Some(first), Some(first)]);
    // 测试里没有辅助进程建它们：撤掉这两个请求，下面自己放一个终端。
    app.terminal.want.truncate(wanted);
    app.terminal.want_shells.truncate(wanted);
    app.terminal.want_into.truncate(wanted);

    let size = app.terminal_size();
    let (mut all, at) = app.terminal.take_group(0);
    all.push(TermTab::new(99, size));
    app.terminal.put_group(0, all, at + 1);
    app.relayout();
    paint(&mut app);
    assert_eq!(app.terminal.tabs.len(), 1);
    let card = app.terminal_content_card();
    assert!(
        card.x > whole.x && card.w <= whole.w / 2.0 + 1.0,
        "{card:?} {whole:?}"
    );
    assert_eq!(app.terminal_pane_dividers().len(), 1);
    // 各终端按自己的宽度：前台那个的列数是整块的一半左右。
    assert!(app.terminal_size().cols <= size.cols / 2 + 1);

    // A drop targets the pane under the pointer, including its own paste mode.
    use crate::app::workspace::drag_bridge::{DragPayload, OsDragEvent};
    app.handle_os_drag(OsDragEvent::Dropped {
        pos: (whole.x + 30.0, card.bottom() - 30.0),
        payload: DragPayload::Text("first\nsecond".to_owned()),
        from_own_window: false,
    });
    assert_eq!(app.terminal.tab().unwrap().id, first);
    assert!(app.overlays.alert.is_some());
    app.alert_key(
        &winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape),
        false,
    );
    app.focus_terminal_pane(1);
    click(&mut app, (whole.x + 30.0, card.bottom() - 30.0));
    assert_eq!(app.terminal.tab().unwrap().id, first);
    app.run_action(crate::keymap::Action::NextTerminalPane);
    assert_eq!(app.terminal.tab().unwrap().id, 99);

    app.save_session();
    let root = app.editor.root().unwrap().to_path_buf();
    let session = app.state.session_for(&root).cloned().unwrap();
    assert_eq!(session.terminal.unwrap().tabs.len(), 2);

    // ⌘W 只关前台的那个终端，标签留着。
    app.run_action(crate::keymap::Action::CloseTerminal);
    let tab = app.terminal.tab().unwrap();
    assert_eq!((tab.id, tab.pane_count()), (first, 1));

    // 标签上的 × 关掉标签里的全部终端。
    let (mut all, at) = app.terminal.take_group(0);
    all.push(TermTab::new(98, size));
    app.terminal.put_group(0, all, at);
    app.close_terminal_tab(0);
    assert!(app.terminal.tabs.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
