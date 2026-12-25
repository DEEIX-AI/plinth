//! 终端命令块（shell 集成）的测试：色带、折起输出、⌘↑ ⌘↓ 跳转、吸顶的命令行、长命令结束时
//! 的提醒、F8 在报错之间跳转。
//!
//! 屏幕内容由本地终端仿真读入带 OSC 133 标记的输出生成，命令块从仿真中取出，与辅助进程发来的
//! 数据相同。

use super::*;
use super::{NONCE, cell_center, click, show_terminal};
use crate::app::terminal::{self, BlockHit, ViewRow};

/// 一条命令：提示符、命令行、输出的几行、退出码，与集成脚本发出的一致。
fn command(cmd: &str, output: &[&str], exit: i32) -> String {
    let mut out = format!(
        "\x1b]133;A\x07$ \x1b]133;B\x07{cmd}\r\n\x1b]133;C;nonce={NONCE};cmdline_url={}\x07",
        cmd.replace(' ', "%20")
    );
    for line in output {
        out.push_str(line);
        out.push_str("\r\n");
    }
    out.push_str(&format!("\x1b]133;D;{exit}\x07"));
    out
}

/// 当前目录（OSC 7）。
fn cwd(dir: &std::path::Path) -> String {
    format!("\x1b]7;file://host{}\x07", dir.display())
}

/// 把仿真中的命令块交给正在看的标签，等同于收到辅助进程的消息。
fn sync_blocks(app: &mut App, term: &mut plinth_pty::Terminal) {
    let id = app.terminal.tab().unwrap().id;
    if let Some(blocks) = term.take_blocks() {
        app.terminal_blocks(id, blocks, false);
    }
}

fn tab(app: &App) -> &terminal::TermTab {
    app.terminal.tab().unwrap()
}

/// 网格上第 `row` 行的色带的位置。
fn band_at(app: &App, row: usize) -> (f32, f32) {
    let card = app.layout.terminal;
    let (_, y) = cell_center(app, row, 0);
    (card.x + terminal::BAND_X + 1.0, y)
}

#[test]
fn bands_fold_and_unfold_a_command_output() {
    let dir = sample_folder("terminal-fold");
    let mut app = app_with(&dir.join("short.rs"), false);
    let screen = [
        command("ls", &["a", "b", "c"], 0),
        command("false", &[], 1),
        "\x1b]133;A\x07$ \x1b]133;B\x07".to_string(),
    ]
    .concat();
    let mut term = show_terminal(&mut app, &screen);
    sync_blocks(&mut app, &mut term);
    paint(&mut app);
    let t = tab(&app);
    assert_eq!(t.blocks.len(), 3);
    assert_eq!(t.blocks[0].output, Some(1));
    assert_eq!(t.blocks[1].exit, Some(1));

    // 色带上的悬停、点击：折起 ls 的三行输出，网格上只剩一行「⋯ 3 行」。
    let at = band_at(&app, 2);
    app.on_mouse_move(at.0, at.1);
    assert_eq!(
        app.pointer.hover,
        Hover::Terminal(TerminalHover::Block(BlockHit::Band(0)))
    );
    let before = tab(&app).display_len();
    click(&mut app, at);
    let t = tab(&app);
    assert!(t.folded.contains(&t.blocks[0].id));
    assert_eq!(t.display_len(), before - 2);
    let view = t.rows_from(t.view_top(), t.grid_rows() as u64);
    assert_eq!(view[1], ViewRow::Fold(0, 3));
    assert_eq!(view[2], ViewRow::Line(4), "折起的下一行是 false 的提示符");
    // 光标仍在提示符上：光标所在的行向上移动了两行。
    assert_eq!(view.iter().position(|r| *r == ViewRow::Line(5)), Some(3));
    paint(&mut app);

    // 点折起的那一行展开。
    let (x, y) = cell_center(&app, 1, 3);
    click(&mut app, (x, y));
    assert!(tab(&app).folded.is_empty());
    assert_eq!(tab(&app).display_len(), before);

    // ⌥⌘[ 看着最新输出时折起最后一条结束了、有输出的命令；false 没有输出，折的是 ls。
    app.fold_terminal_output(true);
    assert_eq!(tab(&app).folded.len(), 1);
    app.fold_terminal_output(false);
    assert!(tab(&app).folded.is_empty());

    // ⇧ 点色带选中整块输出。
    app.pointer.modifiers = winit::keyboard::ModifiersState::SHIFT;
    let at = band_at(&app, 1);
    click(&mut app, at);
    app.pointer.modifiers = winit::keyboard::ModifiersState::empty();
    assert_eq!(
        tab(&app).selected_text().unwrap().as_deref(),
        Some("a\nb\nc")
    );

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_menu_on_a_command_copies_it_and_its_output() {
    use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuTarget};

    let dir = sample_folder("terminal-block-menu");
    let mut app = app_with(&dir.join("short.rs"), false);
    let screen = [
        command("echo hi", &["hi", "there"], 0),
        "\x1b]133;A\x07$ \x1b]133;B\x07".to_string(),
    ]
    .concat();
    let mut term = show_terminal(&mut app, &screen);
    sync_blocks(&mut app, &mut term);
    paint(&mut app);
    let id = tab(&app).blocks[0].id;

    // 右键点在第 `row` 行：菜单是哪个块的，前面几项是什么。
    let right_click = |app: &mut App, row: usize| {
        let (x, y) = cell_center(app, row, 1);
        app.on_mouse_move(x, y);
        app.on_mouse_down(MouseButton::Right);
        app.on_mouse_up(MouseButton::Right);
        let menu = app.overlays.context_menu.as_ref().unwrap();
        let items = menu
            .entries
            .iter()
            .filter_map(|e| match e {
                MenuEntry::Item(c, on) => Some((*c, *on)),
                _ => None,
            })
            .take(3)
            .collect::<Vec<_>>();
        (menu.target.clone(), items)
    };
    let (target, items) = right_click(&mut app, 1);
    assert_eq!(target, MenuTarget::Terminal(Some(id)));
    assert_eq!(
        items,
        [
            (MenuCommand::CopyCommand, true),
            (MenuCommand::CopyOutput, true),
            (MenuCommand::Rerun, true),
        ]
    );
    app.run_menu_command(MenuCommand::CopyCommand);
    assert_eq!(app.clipboard.copied.as_deref(), Some("echo hi"));
    right_click(&mut app, 2);
    app.run_menu_command(MenuCommand::CopyOutput);
    assert_eq!(app.clipboard.copied.as_deref(), Some("hi\nthere"));

    // 提示符那一行的块还没运行：没有块的几项。
    let (target, items) = right_click(&mut app, 3);
    assert_eq!(target, MenuTarget::Terminal(None));
    assert_eq!(items[0].0, MenuCommand::Copy);
    app.overlays.context_menu = None;

    // 有命令正在执行时不能重新运行。
    app.terminal.tab_mut().unwrap().blocks[1].output = Some(4);
    assert!(!app.terminal_can_rerun(id));
    let (_, items) = right_click(&mut app, 1);
    assert_eq!(items[2], (MenuCommand::Rerun, false));

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn f8_walks_the_errors_of_the_last_failed_command() {
    let dir = sample_folder("terminal-errors");
    let mut app = app_with(&dir.join("a.txt"), false);
    let screen = [
        cwd(&dir),
        command(
            "cargo build",
            &["error[E0425]: oops", "  --> src/main.rs:2:5", "   |"],
            101,
        ),
        command(
            "cargo test",
            &[
                "error: first",
                "  --> short.rs:3:1",
                "warning: missing.rs:1:1 is not there",
                "error: second",
                "  --> src/main.rs:1:4",
            ],
            101,
        ),
        // 没有找到结果的 `lsof` 也退出 1，但没有输出：F8 跳过它，仍找上面的 cargo test。
        command("lsof -i :30030", &[], 1),
        command("echo ok", &["ok"], 0),
        "\x1b]133;A\x07$ ".to_string(),
    ]
    .concat();
    let mut term = show_terminal(&mut app, &screen);
    sync_blocks(&mut app, &mut term);

    // F8：最后一条失败的是 cargo test，不存在的文件跳过。
    app.step_terminal_error(true);
    let nav = app.terminal.errors.as_ref().unwrap();
    assert_eq!(nav.spots.len(), 2);
    assert_eq!(nav.current, Some(0));
    assert_eq!(
        tab(&app).selected_text().unwrap().as_deref(),
        Some("short.rs:3:1")
    );
    app.step_terminal_error(true);
    assert_eq!(
        tab(&app).selected_text().unwrap().as_deref(),
        Some("src/main.rs:1:4")
    );
    // ⇧F8 往回，绕到头。
    app.step_terminal_error(false);
    app.step_terminal_error(false);
    assert_eq!(app.terminal.errors.as_ref().unwrap().current, Some(1));

    // ↩ 打开那个文件的那一行那一列。
    assert!(app.terminal_error_key(true));
    let doc = app.editor.active().unwrap();
    let opened = plinth_config::files::canonicalize(doc.path.as_deref().unwrap()).unwrap();
    assert_eq!(
        opened,
        plinth_config::files::canonicalize(dir.join("src/main.rs")).unwrap()
    );
    assert_eq!(doc.text().pos_to_line_col(doc.selection.head), (0, 3));
    assert_eq!(app.focus, Focus::Editor);

    // 其他按键结束跳转，并照常交给 shell。
    app.focus = Focus::Terminal;
    assert!(!app.terminal_error_key(false));
    assert!(app.terminal.errors.is_none());

    std::fs::remove_dir_all(&dir).unwrap();
}
