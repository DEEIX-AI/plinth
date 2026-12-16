//! 终端面板的测试：与编辑区分配空间、焦点、拖动改高度、终端里生效的快捷键、多个标签、翻回滚、
//! 选字和复制、查找、绘制结果，以及（手动运行的）连上真实的辅助进程执行命令。

mod blocks;
mod editor;
mod find;
mod input;
mod shortcuts;
mod tabs;

use super::editor::navigation::press;
use super::*;
use crate::app::terminal::{self, TermTab};
use crate::keymap::KeyCode::Char;
use plinth_pty::protocol::FromHelper;

/// 本地仿真按开启 shell 集成处理时，集成脚本在 OSC 133 标记中带回的随机数。
///
/// 取 16 位十六进制字符：协议要求命令行带回集成脚本启动时收到的值，长度不影响解析，用固定值即可。
const NONCE: &str = "0123456789abcdef";

/// 打开终端面板，屏幕内容是本地终端仿真读入 `bytes` 之后的结果（不启动辅助进程）。
pub(super) fn show_terminal(app: &mut App, bytes: &str) -> plinth_pty::Terminal {
    app.config.terminal_enabled = Some(true);
    app.terminal.open = true;
    app.terminal.height = terminal::DEFAULT_HEIGHT;
    app.relayout();
    let term = add_tab(app, "zsh", bytes);
    app.focus = Focus::Terminal;
    term
}

/// 新开一个本地仿真的标签并切换到它，返回该仿真。
///
/// 测试用返回的仿真响应取历史行的请求，见 [`serve`]。
pub(super) fn add_tab(app: &mut App, process: &str, bytes: &str) -> plinth_pty::Terminal {
    let size = app.terminal_size();
    let mut term = plinth_pty::Terminal::new(usize::from(size.cols), usize::from(size.rows), 1000);
    term.set_nonce(NONCE.into());
    term.feed(bytes.as_bytes());
    let id = app.terminal.tabs.len() as u16 + 1;
    let mut tab = TermTab::new(id, size);
    tab.apply(term.take_frame().unwrap());
    tab.process = process.into();
    app.terminal.tabs.push(tab);
    app.terminal.active = app.terminal.tabs.len() - 1;
    term
}

/// 测试里没有辅助进程：正在看的标签缺少历史行时，从本地仿真中取出补上，等同于收到辅助进程的
/// 回答。
pub(super) fn serve(app: &mut App, term: &plinth_pty::Terminal) {
    let tab = app.terminal.tab_mut().unwrap();
    if let Some((start, end)) = tab.missing() {
        let (start, lines) = term.history(start, end);
        tab.store_history(start, lines);
    }
}

/// 网格上第 `row` 行第 `col` 格的中心。
pub(super) fn cell_center(app: &App, row: usize, col: usize) -> (f32, f32) {
    let grid = app.terminal_grid();
    (
        grid.x + (col as f32 + 0.5) * app.metrics.terminal_cell,
        grid.y + (row as f32 + 0.5) * app.fonts.terminal_line_height,
    )
}

pub(super) use super::click;

#[test]
fn only_command_shortcuts_reach_past_the_terminal() {
    let dir = sample_folder("terminal-keys");
    let mut app = app_with(&dir.join("short.rs"), false);
    show_terminal(&mut app, "$ ");

    // 编辑类的命令改的是看不见的文档，交给终端：⌘Z（其他系统 Ctrl+Z）不撤销编辑区。
    assert!(!press(&mut app, &["cmd"], Char('z')));
    if cfg!(target_os = "macos") {
        // ⌃ 组合交给 shell：⌃⇧G（显示提交）在终端里不是快捷键。
        assert!(!press(&mut app, &["ctrl", "shift"], Char('g')));
        // 其余带 ⌘ 的全局快捷键仍然生效：⌘\ 收起侧栏。
        let shown = app.panels.sidebar.visible;
        assert!(press(&mut app, &["cmd"], Char('\\')));
        assert_ne!(app.panels.sidebar.visible, shown);
        assert_eq!(app.focus, Focus::Terminal, "收起侧栏不动终端的焦点");
    } else {
        // 单按 Ctrl 的组合交给 shell：Ctrl+\（收起侧栏）在终端里不是快捷键。
        assert!(!press(&mut app, &["ctrl"], Char('\\')));
        // 带 Ctrl+Shift 的全局快捷键仍然生效：Ctrl+Shift+E 显示文件树（焦点随之到文件树）。
        app.panels.sidebar.view = SidebarView::Search;
        assert!(press(&mut app, &["ctrl", "shift"], Char('e')));
        assert_eq!(app.panels.sidebar.view, SidebarView::Files);
        app.focus = Focus::Terminal;
    }
    // ⌘K（其他系统 Ctrl+Shift+K）在终端里是清屏，不是组合键的第一段。
    assert!(press(&mut app, &["term"], Char('k')));
    assert!(app.pending_chord.is_none());

    // ⌃` 在终端里也认：焦点在终端时收起面板，焦点回编辑区；再按一次又打开。
    assert!(press(&mut app, &["ctrl"], Char('`')));
    assert!(!app.terminal.open);
    assert_eq!(app.focus, Focus::Editor);
    assert!(press(&mut app, &["ctrl"], Char('`')));
    assert!(app.terminal.open);
    assert_eq!(app.focus, Focus::Terminal);

    // 模块关着时 ⌃` 不是快捷键，什么也不发生。
    app.stop_terminal();
    app.config.terminal_enabled = Some(false);
    assert!(!press(&mut app, &["ctrl"], Char('`')));
    assert!(!app.terminal.open);
    assert_eq!(app.layout.terminal.h, 0.0);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn tabs_switch_close_and_take_the_panel_with_the_last_one() {
    let dir = sample_folder("terminal-tabs");
    let mut app = app_with(&dir.join("short.rs"), false);
    show_terminal(&mut app, "one");
    let _ = add_tab(&mut app, "cargo", "two");
    let _ = add_tab(&mut app, "vim", "three");
    assert_eq!(app.terminal.active, 2);

    // ⌘⇧] 和 ⌘⇧[（其他系统 Ctrl+Shift+]、Ctrl+Shift+[）在终端里切终端的标签，到头绕回去；
    // 编辑区的标签不动。
    let step = |app: &mut App, next: bool| {
        press(app, &["cmd", "shift"], Char(if next { ']' } else { '[' }))
    };
    let doc = app.editor.active;
    assert!(step(&mut app, true));
    assert_eq!(app.terminal.active, 0);
    assert!(step(&mut app, false));
    assert_eq!(app.terminal.active, 2);
    assert_eq!(app.editor.active, doc);

    // 点标签栏上的标签和关闭按钮。
    paint(&mut app);
    let hit = |app: &App, want: terminal::HeaderHit| {
        let rect = app
            .hits
            .terminal
            .iter()
            .find(|(_, h)| *h == want)
            .unwrap()
            .0;
        (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
    };
    let at = hit(&app, terminal::HeaderHit::Tab(1));
    click(&mut app, at);
    assert_eq!(app.terminal.active, 1);
    paint(&mut app);
    let at = hit(&app, terminal::HeaderHit::Close(1));
    click(&mut app, at);
    let names: Vec<&str> = app.terminal.tabs.iter().map(|t| t.label()).collect();
    assert_eq!(names, ["zsh", "vim"]);
    assert_eq!(app.terminal.active, 1);

    // ⌘W（其他系统 Ctrl+Shift+W）关终端的标签，不关编辑区的；最后一个关了面板收起，焦点回
    // 编辑区。
    let documents = app.editor.documents.len();
    assert!(press(&mut app, &["term"], Char('w')));
    assert!(press(&mut app, &["term"], Char('w')));
    assert_eq!(app.editor.documents.len(), documents);
    assert!(app.terminal.tabs.is_empty());
    assert!(!app.terminal.open);
    assert_eq!(app.focus, Focus::Editor);
    assert_eq!(app.layout.terminal.h, 0.0);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn dragging_selects_and_command_c_copies() {
    let dir = sample_folder("terminal-select");
    let mut app = app_with(&dir.join("short.rs"), false);
    show_terminal(
        &mut app,
        "$ cargo build\r\nerror: src/main.rs:12:5 failed\r\n$ ",
    );
    paint(&mut app);

    // 从第 0 行第 2 格拖到第 1 行第 4 格（按两格之间的缝隙判定）。
    let (x0, y0) = cell_center(&app, 0, 2);
    let (x1, y1) = cell_center(&app, 1, 4);
    app.on_mouse_move(x0 - app.metrics.terminal_cell / 2.0, y0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(x1 + app.metrics.terminal_cell / 2.0, y1);
    app.on_mouse_up(MouseButton::Left);
    assert!(press(&mut app, &["term"], Char('c')));
    assert_eq!(app.clipboard.copied.as_deref(), Some("cargo build\nerror"));

    // 双击选中整个 `文件:行:列`。
    let at = cell_center(&app, 1, 12);
    click(&mut app, at);
    click(&mut app, at);
    assert!(press(&mut app, &["term"], Char('c')));
    assert_eq!(app.clipboard.copied.as_deref(), Some("src/main.rs:12:5"));

    // 三击选中整行；单击清掉选区，⌘C 什么也不复制。
    click(&mut app, at);
    assert!(press(&mut app, &["term"], Char('c')));
    assert_eq!(
        app.clipboard.copied.as_deref(),
        Some("error: src/main.rs:12:5 failed")
    );
    let blank = cell_center(&app, 2, 0);
    click(&mut app, blank);
    assert!(app.terminal.tab().unwrap().selection.is_none());

    // ⌘A 选中全部。
    assert!(press(&mut app, &["term"], Char('a')));
    assert!(press(&mut app, &["term"], Char('c')));
    assert_eq!(
        app.clipboard.copied.as_deref(),
        Some("$ cargo build\nerror: src/main.rs:12:5 failed\n$")
    );
    paint(&mut app);

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 连上真实的辅助进程：在登录 shell 中执行一条命令，等待输出出现在面板里。
///
/// 需要先构建辅助进程，并用 `PLINTH_PTY` 指向它：
///
/// ```text
/// cargo build -p plinth-pty
/// PLINTH_PTY=$PWD/target/debug/plinth-pty cargo test -p plinth-app terminal_runs -- --ignored
/// ```
#[test]
#[ignore = "要先构建 plinth-pty，见上面的说明"]
fn terminal_runs_a_command_in_the_login_shell() {
    let dir = sample_folder("terminal-live");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.config.terminal_enabled = Some(true);
    app.toggle_terminal();
    assert!(app.terminal.error.is_none(), "{:?}", app.terminal.error);

    let screen = |app: &App| {
        app.terminal.tab().map_or_else(String::new, |tab| {
            let lines: Vec<&str> = tab.rows.iter().map(plinth_pty::Line::trimmed).collect();
            lines.join("\n")
        })
    };
    let wait = |app: &mut App, done: &dyn Fn(&App) -> bool| {
        let deadline = web_time::Instant::now() + std::time::Duration::from_secs(15);
        while !done(app) {
            assert!(
                web_time::Instant::now() < deadline,
                "等太久了，屏幕上是：\n{}",
                screen(app)
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
            // 测试里没有事件循环：自行收取消息、绘制一帧、分配时间额度。
            app.poll_terminal();
            paint(app);
            app.after_terminal_frame();
        }
    };
    wait(&mut app, &|app| app.terminal.tab().is_some());
    app.terminal_input(b"echo plinth-$((6*7))\r".to_vec());
    wait(&mut app, &|app| screen(app).contains("plinth-42"));
    // shell 集成（登录 shell 是 zsh、bash、fish 时注入）：这条命令成了一个成功结束的块。
    let shell = std::env::var("SHELL").unwrap_or_default();
    if ["zsh", "bash", "fish"].iter().any(|s| shell.ends_with(s)) {
        wait(&mut app, &|app| {
            app.terminal
                .tab()
                .unwrap()
                .blocks
                .iter()
                .any(|b| b.text == "echo plinth-$((6*7))" && b.exit == Some(0))
        });
    }
    // 刷出一屏以上的输出后往上翻：缺的历史行向辅助进程请求，返回后即可见。
    app.terminal_input(b"seq 1 300\r".to_vec());
    // 等单独一行的 300（命令本身也带着「300」）：回显不算，输出到了才往上翻。
    wait(&mut app, &|app| screen(app).lines().any(|l| l == "300"));
    app.scroll_terminal(150);
    wait(&mut app, &|app| {
        let tab = app.terminal.tab().unwrap();
        (0..tab.rows.len() as u64).all(|r| tab.line(tab.top() + r).is_some())
    });
    let tab = app.terminal.tab().unwrap();
    let top: u32 = tab.line(tab.top()).unwrap().trimmed().parse().unwrap();
    assert!(top < 300 - tab.rows.len() as u32, "{top}");

    // 第二个标签：新的 shell，切回第一个还在。
    app.new_terminal_tab();
    wait(&mut app, &|app| app.terminal.tabs.len() == 2);
    app.terminal_input(b"echo second-$((1+1))\r".to_vec());
    wait(&mut app, &|app| screen(app).contains("second-2"));
    let second = app.terminal.tab().unwrap().id;
    app.activate_terminal_tab(0);
    assert_ne!(app.terminal.tab().unwrap().id, second);
    app.terminal_input(b"exit\r".to_vec());
    // 普通 shell 正常退出会关闭自己的标签。另一个标签仍能收发命令。
    wait(&mut app, &|app| app.terminal.tabs.len() == 1);
    let remaining = app.terminal.tab().unwrap();
    assert_eq!(remaining.id, second);
    assert!(remaining.ended.is_none());
    app.terminal_input(b"echo remaining-$((1+2))\r".to_vec());
    wait(&mut app, &|app| screen(app).contains("remaining-3"));

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn dragging_the_divider_resizes_live_without_jumping() {
    let dir = sample_folder("terminal-drag-resize");
    let mut app = app_with(&dir.join("short.rs"), false);
    let mut screen = String::new();
    for i in 0..40 {
        screen.push_str(&format!("line {i}\r\n"));
    }
    // 提示符下面还空着几行（清过屏下半截）：辅助进程重排时去掉这些空行。
    screen.push_str("\x1b[3A\x1b[J$ ");
    let mut term = show_terminal(&mut app, &screen);
    app.attach_idle_helper();
    paint(&mut app);
    let line = {
        let tab = app.terminal.tab().unwrap();
        tab.history.1 + u64::from(tab.cursor.row)
    };
    // 光标那一行在网格的第几行；网格上的历史行都已经有了（没有先空着的行）。
    let cursor_row = |app: &App| {
        let tab = app.terminal.tab().unwrap();
        let view = tab.rows_from(tab.view_top(), tab.grid_rows() as u64);
        for row in &view {
            if let terminal::ViewRow::Line(l) = row {
                assert!(tab.line(*l).is_some(), "第 {l} 行空着");
            }
        }
        view.iter()
            .position(|row| *row == terminal::ViewRow::Line(line))
            .expect("光标那一行在网格上")
    };

    // 辅助进程回答在路上的尺寸：重排好的一帧。回答前后光标那一行在网格的同一行。
    let answer = |app: &mut App, term: &mut plinth_pty::Terminal| {
        let (size, id) = {
            let tab = app.terminal.tab().unwrap();
            tab.resizing.map(|_| (tab.size, tab.id))
        }?;
        serve(app, term);
        let before = cursor_row(app);
        term.resize(size);
        let frame = term.take_frame().unwrap();
        app.terminal_message(plinth_pty::protocol::FromHelper::Frame { tab: id, frame });
        serve(app, term);
        assert!(app.terminal.tab().unwrap().resizing.is_none());
        assert_eq!(cursor_row(app), before, "帧回来时不跳");
        // 面板这期间又变了：马上发下一个。
        app.terminal_resize_tick(web_time::Instant::now());
        Some(size)
    };

    // 往上拖高：每移动一次就发送新的尺寸，同时只有一个在途中，返回后才发下一个。
    let gap = app.layout.terminal_divider;
    let (x, y) = (gap.x + 200.0, gap.y + gap.h / 2.0);
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    serve(&mut app, &term);
    let lh = app.fonts.terminal_line_height;
    // 网格贴着面板下边：拖的时候最后一行的位置不动（零头留在上面）。
    let bottom = |app: &App| {
        let grid = terminal::grid_rect(app.layout.terminal, lh);
        grid.y + (grid.h / lh).floor() * lh
    };
    let fixed = bottom(&app);
    let mut answered = 0;
    // 有尺寸在路上时又动了几次。
    let mut held = 0;
    for step in 1..=8 {
        app.on_mouse_move(x, y - 1.5 * lh * step as f32);
        assert!((bottom(&app) - fixed).abs() < 0.05, "第 {step} 步网格动了");
        // 拖高时上面露出来的历史行已经取来了。
        cursor_row(&app);
        let sent = app.terminal.tab().unwrap().size;
        let waiting = app.terminal.tab().unwrap().resizing.is_some();
        app.on_mouse_move(x, y - 1.5 * lh * step as f32 - 0.7 * lh);
        if waiting {
            assert_eq!(app.terminal.tab().unwrap().size, sent, "同时只有一个在路上");
            held += 1;
        }
        while answer(&mut app, &mut term).is_some() {
            answered += 1;
        }
        paint(&mut app);
    }
    assert!(answered >= 8, "拖着的时候就改了 {answered} 次");
    assert!(held >= 4, "有尺寸在路上时只动了 {held} 次");
    let tab = app.terminal.tab().unwrap();
    assert_eq!(usize::from(tab.size.rows), tab.grid_rows());
    assert_eq!(
        cursor_row(&app),
        tab.grid_rows() - 1,
        "空行去掉了，提示符在最下面"
    );
    app.on_mouse_up(MouseButton::Left);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn shortcuts_in_the_terminal_fields_stay_with_the_terminal() {
    use super::editor::navigation::press;
    let dir = sample_folder("terminal-field-keys");
    let mut app = app_with(&dir.join("short.rs"), false);
    show_terminal(&mut app, "$ echo hi\r\nhi\r\n$ ");
    app.open_terminal_find();
    app.edit_field(|f| f.insert("hi"));

    // 编辑用的快捷键作用于输入框：全选、复制以后清空，再粘贴回来。
    assert!(press(&mut app, &["term"], Char('a')));
    assert!(press(&mut app, &["term"], Char('c')));
    assert_eq!(app.clipboard.copied.as_deref(), Some("hi"));
    app.edit_field(|f| {
        f.set_text("");
        true
    });
    app.run_action(crate::keymap::Action::Paste);
    assert_eq!(app.terminal.find.as_ref().unwrap().field.text(), "hi");
    app.edit_field(|f| {
        f.select_all();
        false
    });
    // ⌘F 关闭查找条，焦点回到终端，不会转到编辑区的查找条。
    assert!(press(&mut app, &["term"], Char('f')));
    assert!(app.terminal.find.is_none());
    assert_eq!(app.focus, Focus::Terminal);
    // 再按一次打开。
    assert!(press(&mut app, &["term"], Char('f')));
    assert_eq!(app.focus, Focus::TerminalFind);
    // 查找条开着、焦点在终端时，⌘F 回到查找框并全选，不关闭。
    app.edit_field(|f| f.insert("hi"));
    app.focus = Focus::Terminal;
    assert!(press(&mut app, &["term"], Char('f')));
    assert_eq!(app.focus, Focus::TerminalFind);
    let find = app.terminal.find.as_ref().unwrap();
    assert_eq!(find.field.selection(), (0, 2));
    // ⌘W 关的是终端标签，编辑区的文件还开着。
    assert!(press(&mut app, &["term"], Char('w')));
    assert!(app.terminal.tabs.is_empty());
    assert_eq!(app.editor.documents.len(), 1);

    // 标签上改名字时也一样。
    show_terminal(&mut app, "$ ");
    app.open_terminal_rename(0);
    assert!(press(&mut app, &["term"], Char('a')));
    assert!(press(&mut app, &["term"], Char('w')));
    assert!(app.terminal.tabs.is_empty());
    assert_eq!(app.editor.documents.len(), 1);

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 能选的 shell 不止一个时才有下拉箭头；选中的 shell 用来启动，重新启动和现场都带着它。
#[test]
fn the_shell_menu_starts_the_chosen_shell_and_remembers_it() {
    use crate::app::input::context_menu::{MenuCommand, MenuEntry};
    use crate::app::terminal::shells::ShellChoice;
    use plinth_pty::protocol::ToHelper;
    let dir = sample_folder("terminal-shells");
    let mut app = app_with(&dir.join("short.rs"), true);
    show_terminal(&mut app, "$ ");
    let log = app.attach_recording_helper(&dir);
    let has_menu = |app: &App| {
        let hits = &app.hits.terminal;
        hits.iter()
            .any(|(_, h)| *h == terminal::HeaderHit::ShellMenu)
    };
    let choice = |name: &str| ShellChoice {
        name: name.to_owned(),
        command: format!("/bin/{name}"),
    };

    // 只有一个可选时不显示。
    app.terminal.shells = vec![choice("zsh")];
    paint(&mut app);
    assert!(!has_menu(&app));

    app.terminal.shells = vec![choice("zsh"), choice("bash")];
    paint(&mut app);
    assert!(has_menu(&app));

    // 菜单列出两个，第二个的副标题是启动命令。
    let menu = (app.hits.terminal.iter())
        .find(|(_, h)| *h == terminal::HeaderHit::ShellMenu)
        .unwrap()
        .0;
    // 尺寸和间距与标签栏上其他按钮相同。
    let new = (app.hits.terminal.iter())
        .find(|(_, h)| *h == terminal::HeaderHit::New)
        .unwrap()
        .0;
    assert_eq!(menu.w, crate::theme::BUTTON);
    assert_eq!(menu.x - new.right(), crate::theme::TAB_GAP);
    click(&mut app, (menu.x + menu.w / 2.0, menu.y + menu.h / 2.0));
    assert_eq!(
        app.overlays.menu_button,
        Some(crate::app::MenuButton::TerminalShells)
    );
    assert_eq!(
        app.overlays
            .context_menu
            .as_ref()
            .expect("弹出了菜单")
            .entries,
        [
            MenuEntry::Item(MenuCommand::NewTerminalShell(0), true),
            MenuEntry::Item(MenuCommand::NewTerminalShell(1), true),
        ]
    );
    let label = app.menu_label(MenuCommand::NewTerminalShell(1));
    assert_eq!(label.title, "bash");
    assert_eq!(label.subtitle.as_deref(), Some("/bin/bash"));

    // 选中第二个：用它启动。
    app.new_terminal_with_shell(1);
    app.relayout();
    let started = |app: &App, log: &std::path::Path, shell: &[u8]| {
        let sent = app.sent_to_helper(log);
        let spawns = sent
            .iter()
            .filter(|m| matches!(m, ToHelper::Spawn { program: Some(p), .. } if p == shell));
        spawns.count()
    };
    assert_eq!(started(&app, &log, b"/bin/bash"), 1);
    assert_eq!(
        app.terminal.tab().unwrap().shell.as_deref(),
        Some("/bin/bash")
    );

    // 现场记下：默认 shell 的是空的。
    let session = app.terminal_session().unwrap();
    assert_eq!(session.shells, ["", "/bin/bash"]);

    // 异常退出的标签留着，重新启动后还是这个 shell（正常退出的标签直接关闭）。
    let id = app.terminal.tab().unwrap().id;
    app.terminal_message(FromHelper::Exited { tab: id, code: 1 });
    app.restart_terminal_tab();
    app.relayout();
    assert_eq!(started(&app, &log, b"/bin/bash"), 2);
    assert_eq!(
        app.terminal.tab().unwrap().shell.as_deref(),
        Some("/bin/bash")
    );

    // ⌘T 仍然是默认 shell。
    app.new_terminal_tab();
    app.relayout();
    assert_eq!(app.terminal.tab().unwrap().shell, None);

    // 恢复现场：卸载了的 shell 改用默认的，不报启动失败。
    let mut restored = blank_app(true);
    restored.config.terminal_enabled = Some(true);
    restored.restore_terminal(&plinth_config::TerminalSession {
        tabs: vec!["/tmp".into(), "/tmp".into()],
        shells: vec!["/bin/plinth-no-such-shell".into(), "/bin/sh".into()],
        ..plinth_config::TerminalSession::default()
    });
    let shells = &restored.terminal.want_shells;
    assert_eq!(shells[0], None);
    assert_eq!(shells[1].as_deref(), Some("/bin/sh"));

    // `terminal.shell` 是默认的，排在最前面，同名的不重复。
    app.config.terminal_shell = Some("/usr/local/bin/bash --norc".into());
    let list = app.terminal_shell_list();
    let names: Vec<&str> = list.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["bash", "zsh"]);
    std::fs::remove_dir_all(&dir).unwrap();
}
