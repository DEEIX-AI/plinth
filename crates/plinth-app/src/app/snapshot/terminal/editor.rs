//! 终端与编辑器配合的测试：按住 ⌘ 的链接、在终端中打开、拖入路径、把选中的代码发送到终端，
//! 以及 shell 退出、伪终端断开与辅助进程退出之后的重启、关闭仍在运行的标签前的确认。

use super::*;
use super::{cell_center, show_terminal};
use crate::app::input::context_menu::MenuCommand;
use crate::app::terminal::{HeaderHit, TabEnd, TermLink};
use plinth_pty::protocol::{FromHelper, ToHelper};

fn cwd(dir: &std::path::Path) -> String {
    format!("\x1b]7;file://host{}\x07", dir.display())
}

/// 第 0 行第 `col` 格，按住 ⌘ 移过去，返回认出的链接。
fn hover_link(app: &mut App, row: usize, col: usize) -> Option<TermLink> {
    app.pointer.modifiers = command_modifiers();
    let (x, y) = cell_center(app, row, col);
    app.on_mouse_move(x, y);
    app.terminal.link.clone()
}

#[test]
fn command_hover_finds_urls_osc8_links_and_files() {
    let dir = sample_folder("terminal-links");
    let mut app = app_with(&dir.join("a.txt"), false);
    let line = concat!(
        "see https://example.com/x and src/main.rs:2:5 ",
        "\x1b]8;;https://osc8.example/\x07here\x1b]8;;\x07 Cargo.toml missing.rs"
    );
    let mut term = show_terminal(&mut app, &format!("{}{line}", cwd(&dir)));
    // 测试里没有辅助进程转发事件：直接把链接地址交给标签。
    for event in term.take_events() {
        if let plinth_pty::protocol::Event::Link(id, uri) = event {
            app.terminal.tab_mut().unwrap().set_link(id, uri);
        }
    }
    paint(&mut app);
    // 不按 ⌘ 时没有链接。
    let (x, y) = cell_center(&app, 0, 6);
    app.on_mouse_move(x, y);
    assert!(app.terminal.link.is_none());

    use crate::app::terminal::link::Target;
    let url = hover_link(&mut app, 0, 6).unwrap();
    assert_eq!(url.target, Target::Url("https://example.com/x".into()));
    assert_eq!((url.start, url.end), (4, 25));
    paint(&mut app);

    let file = hover_link(&mut app, 0, 32).unwrap();
    let Target::File { path, line, col } = &file.target else {
        panic!("{file:?}");
    };
    assert!(path.ends_with("src/main.rs"));
    assert_eq!((*line, *col), (Some(2), Some(5)));

    let osc8 = hover_link(&mut app, 0, 47).unwrap();
    assert_eq!(osc8.target, Target::Url("https://osc8.example/".into()));
    // 不带行号的路径要文件存在。
    assert!(hover_link(&mut app, 0, 54).is_some());
    assert!(hover_link(&mut app, 0, 66).is_none());

    // 松开 ⌘，链接没了。
    app.pointer.modifiers = winit::keyboard::ModifiersState::empty();
    app.update_terminal_link();
    assert!(app.terminal.link.is_none());

    // ⌘ 单击文件：打开到那一行那一列。
    hover_link(&mut app, 0, 32);
    let at = cell_center(&app, 0, 32);
    click(&mut app, at);
    let doc = app.editor.active().unwrap();
    assert!(doc.path.as_deref().unwrap().ends_with("src/main.rs"));
    assert_eq!(doc.text().pos_to_line_col(doc.selection.head), (1, 4));

    // ⌘⇧ 单击：在文件树里定位。
    app.focus = Focus::Terminal;
    hover_link(&mut app, 0, 55);
    app.pointer.modifiers = command_modifiers() | winit::keyboard::ModifiersState::SHIFT;
    let at = cell_center(&app, 0, 55);
    click(&mut app, at);
    let ws = app.editor.workspace.as_ref().unwrap();
    let selected = &ws.rows()[ws.selected.unwrap()];
    assert!(selected.path.ends_with("Cargo.toml"));

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_editor_sends_code_and_folders_to_the_terminal() {
    let dir = sample_folder("terminal-send");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.config.terminal_enabled = Some(true);

    // ⌃⇧↩ 没有终端时开一个，代码等它起来以后写进去；焦点留在编辑区。没有选区时发光标所在的行。
    app.run_action(crate::keymap::Action::SendToTerminal);
    assert!(app.terminal.open);
    assert_eq!(app.focus, Focus::Editor);
    assert_eq!(app.terminal.want, [Vec::<u8>::new()]);
    assert_eq!(
        app.terminal.pending_input.as_deref(),
        Some(&b"fn main() {\r"[..])
    );

    // 在终端中打开：模块开着时在那个目录新建一个终端标签，不开外部终端。
    app.terminal = Default::default();
    app.run_tree_command(MenuCommand::OpenInTerminal, Some(dir.join("src")));
    assert!(app.opened_terminal.is_none());
    assert_eq!(app.terminal.want.len(), 1);
    assert!(app.terminal.want[0].ends_with(b"/src"));

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn files_dropped_on_the_terminal_are_typed_not_opened() {
    let dir = sample_folder("terminal-drop");
    let mut app = app_with(&dir.join("short.rs"), false);
    show_terminal(&mut app, "$ ");
    app.focus = Focus::Editor;
    let tabs = app.editor.documents.len();
    let at = cell_center(&app, 0, 4);
    assert_eq!(app.drop_zone(at.0, at.1), DropZone::Terminal);
    app.drop_file_at(&dir.join("a.txt"), at.0, at.1);
    assert_eq!(app.editor.documents.len(), tabs, "没有打开文件");
    assert_eq!(app.focus, Focus::Terminal);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_lost_pseudo_console_stops_input_and_offers_a_restart() {
    let dir = sample_folder("terminal-disconnected");
    let mut app = app_with(&dir.join("short.rs"), false);
    show_terminal(&mut app, "$ last screen");
    let log = app.attach_recording_helper(&dir);
    let id = app.terminal.tabs[0].id;
    app.terminal.tabs[0].process = "codex".into();

    // 程序还在运行，但已经够不着：输入不再发出去，关标签时仍然要确认。
    app.terminal_message(FromHelper::Disconnected { tab: id });
    let tab = app.terminal.tab().unwrap();
    assert_eq!(tab.ended, Some(TabEnd::Disconnected));
    assert_eq!(tab.busy(), Some("codex"));
    assert_eq!(tab.unseen, None);
    app.terminal_input(b"a".to_vec());
    let sent = app.sent_to_helper(&log);
    assert!(!sent.iter().any(|m| matches!(m, ToHelper::Input { .. })));

    paint(&mut app);
    let restart = |app: &App| (app.hits.terminal.iter()).any(|(_, hit)| *hit == HeaderHit::Restart);
    assert!(restart(&app));

    // shell 随后退出了：说明换成退出码，仍然可以重新启动。
    app.terminal_message(FromHelper::Exited { tab: id, code: 1 });
    let tab = app.terminal.tab().unwrap();
    assert_eq!(tab.ended, Some(TabEnd::Exited(1)));
    assert_eq!(tab.busy(), None);
    paint(&mut app);
    assert!(restart(&app));

    // 重新启动时关掉旧的终端，其中还在运行的进程一并结束。
    app.terminal_message(FromHelper::Disconnected { tab: id });
    app.request_terminal_restart();
    let sent = app.sent_to_helper(&log);
    assert!(
        sent.iter()
            .any(|m| matches!(m, ToHelper::Close { tab } if *tab == id))
    );
    assert_eq!(app.terminal.tab().unwrap().ended, None);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn running_programs_are_asked_about_before_quitting() {
    let dir = sample_folder("terminal-quit");
    let mut app = app_with(&dir.join("short.rs"), false);
    show_terminal(&mut app, "$ ");
    // 只有 shell 在等待输入：⌘Q 直接退出。
    app.terminal.tab_mut().unwrap().process = "zsh".into();
    assert!(!app.asks_before_quit());
    // 有程序在运行：AppKit 的 ⌘Q 回调必须回到事件循环询问，不能直接退出。
    app.terminal.tab_mut().unwrap().process = "vim".into();
    assert!(app.asks_before_quit());
    app.config.terminal_confirm_close = Some(false);
    assert!(!app.asks_before_quit());

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn terminal_tabs_come_back_with_the_folder() {
    use super::add_tab;

    let dir = sample_folder("terminal-session");
    let mut app = app_with(&dir.join("short.rs"), false);
    show_terminal(&mut app, "$ ");
    add_tab(&mut app, "zsh", "$ ");
    app.terminal.tabs[0].cwd = b"/tmp/a".to_vec();
    app.terminal.tabs[1].cwd = b"/tmp/b".to_vec();
    app.terminal.tabs[1].name = "server".into();
    app.terminal.active = 1;
    app.terminal.height = 300.0;
    app.remember_session();
    let root = app.editor.root().unwrap().to_path_buf();
    let session = app.state.session_for(&root).unwrap();
    let saved = session.terminal.clone().unwrap();
    assert_eq!(saved.tabs, [Path::new("/tmp/a"), Path::new("/tmp/b")]);
    assert_eq!((saved.active, saved.open, saved.height), (1, true, 300.0));
    assert_eq!(saved.names, ["", "server"]);

    // 重新打开该目录：两个标签在各自的目录中重开，仍显示第二个，面板高度不变。
    let mut app = blank_app(false);
    app.config.terminal_enabled = Some(true);
    app.attach_idle_helper();
    app.restore_terminal(&saved);
    assert_eq!(app.terminal.want, [b"/tmp/a".to_vec(), b"/tmp/b".to_vec()]);
    assert!(app.terminal.open);
    app.relayout();
    assert_eq!(app.terminal.tabs.len(), 2);
    assert_eq!(app.terminal.active, 1);
    assert_eq!(app.terminal.tabs[1].label(), "server");
    assert_eq!(app.layout.terminal.h, 300.0);
    // 终端里已经有标签了：不再加。
    app.restore_terminal(&saved);
    assert!(app.terminal.want.is_empty());

    // 上次面板收着：等打开面板时才建，也不多开一个空的。
    let mut app = blank_app(false);
    app.config.terminal_enabled = Some(true);
    app.attach_idle_helper();
    app.restore_terminal(&plinth_config::TerminalSession {
        open: false,
        ..saved.clone()
    });
    assert!(!app.terminal.open && app.terminal.tabs.is_empty());
    app.toggle_terminal();
    app.relayout();
    assert_eq!(app.terminal.tabs.len(), 2);

    // 面板收着时按 ⌘T（或「在终端中打开」）：恢复的两个标签仍然创建，新的加在后面。
    let mut app = blank_app(false);
    app.config.terminal_enabled = Some(true);
    app.attach_idle_helper();
    app.restore_terminal(&plinth_config::TerminalSession {
        open: false,
        ..saved.clone()
    });
    app.new_terminal_tab_in(b"/tmp/c".to_vec());
    app.relayout();
    assert_eq!(app.terminal.tabs.len(), 3);
    assert_eq!(app.terminal.tabs[1].label(), "server");
    assert_eq!(app.terminal.active, 2, "看的是新建的那一个");

    // 辅助进程崩了、重新开始：还看着原来看的那一个；正在改的名字定下来，跟着重开的标签走。
    app.activate_terminal_tab(1);
    let mut field = crate::field::TextField::default();
    field.set_text("web");
    app.terminal.rename = Some((app.terminal.tabs[1].id, field));
    app.focus = Focus::TerminalRename;
    app.terminal_helper_gone();
    app.attach_idle_helper();
    app.restart_terminal_tab();
    assert_eq!(app.terminal.tabs.len(), 3);
    assert_eq!(app.terminal.active, 1);
    assert_eq!(app.terminal.tabs[1].label(), "web");
    assert!(app.terminal.rename.is_none());
    assert_eq!(app.focus, Focus::Terminal);

    // 终端模块关着时不恢复。
    let mut app = blank_app(false);
    app.restore_terminal(&saved);
    assert!(app.terminal.want.is_empty());

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn switching_folders_swaps_the_terminals() {
    // 回归：换目录以后终端还留着原目录的标签，工作目录也还是原目录。
    use super::add_tab;

    let first = sample_folder("terminal-switch-a");
    let second = sample_folder("terminal-switch-b");
    let mut app = app_with(&first.join("short.rs"), false);
    show_terminal(&mut app, "$ ");
    add_tab(&mut app, "zsh", "$ ");
    app.terminal.tabs[0].cwd = b"/tmp/a".to_vec();
    app.terminal.tabs[1].cwd = b"/tmp/b".to_vec();

    // 新目录没有记下终端：原来的标签关掉，面板开着，在新目录里开一个。
    app.switch_folder(&second);
    assert!(app.terminal.tabs.is_empty());
    assert_eq!(app.terminal.want, [Vec::<u8>::new()]);
    assert!(app.terminal.open);
    // 原目录的标签记进了它的现场，换回去时重开。
    app.terminal.want.clear();
    app.switch_folder(&first);
    assert_eq!(app.terminal.want, [b"/tmp/a".to_vec(), b"/tmp/b".to_vec()]);

    // 关闭目录：终端一起关掉，面板收起。
    add_tab(&mut app, "zsh", "$ ");
    app.close_folder();
    assert!(app.terminal.tabs.is_empty() && app.terminal.want.is_empty());
    assert!(!app.terminal.open);

    std::fs::remove_dir_all(&first).unwrap();
    std::fs::remove_dir_all(&second).unwrap();
}

#[test]
fn the_program_hears_when_the_terminal_loses_focus() {
    let dir = sample_folder("terminal-focus-out");
    let mut app = app_with(&dir.join("short.rs"), false);
    // 程序要了焦点上报（1004）。
    show_terminal(&mut app, "\x1b[?1004h$ ");
    let log = app.attach_recording_helper(&dir);
    app.window.focused = true;
    app.after_terminal_frame();
    assert_eq!(app.input_sent_to(&log, 1), b"\x1b[I");

    // 收起面板：焦点回了编辑区。
    app.set_terminal_open(false);
    app.after_terminal_frame();
    assert_eq!(app.input_sent_to(&log, 1), b"\x1b[I\x1b[O");

    // 打开、回到终端，再开一个新标签：看的换成了新的，原来那个也失去焦点。
    app.set_terminal_open(true);
    app.focus = Focus::Terminal;
    app.after_terminal_frame();
    app.new_terminal_tab();
    app.relayout();
    assert_ne!(app.terminal.tab().unwrap().id, 1);
    assert_eq!(app.input_sent_to(&log, 1), b"\x1b[I\x1b[O\x1b[I\x1b[O");

    // 关掉最后一个标签：连接跟着放掉，下次新建时启动新的辅助进程，不发给正在退出的这一个。
    app.close_terminal_tab(1);
    assert!(app.terminal_connected());
    app.close_terminal_tab(0);
    assert!(!app.terminal_connected());

    std::fs::remove_dir_all(&dir).unwrap();
}
