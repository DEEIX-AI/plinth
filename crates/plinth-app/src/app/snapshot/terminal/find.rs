//! 终端中查找的测试：查找条、匹配的高亮与跳转。

use super::*;

#[test]
fn find_walks_up_from_the_newest_match() {
    let dir = sample_folder("terminal-find");
    let mut app = app_with(&dir.join("short.rs"), false);
    let output: String = (1..=40)
        .map(|i| {
            if i % 10 == 0 {
                format!("Warning {i}\r\n")
            } else {
                format!("ok {i}\r\n")
            }
        })
        .collect();
    let term = show_terminal(&mut app, &output);

    assert!(press(&mut app, &["term"], Char('f')));
    assert_eq!(app.focus, Focus::TerminalFind);
    // 没有辅助进程时取不到回滚缓冲：把本地仿真中的内容交给查找，等同于收到回答。
    let tab = app.terminal.tab().unwrap();
    let (start, end) = tab.history;
    let id = tab.id;
    let (start, lines) = term.history(start, end);
    app.terminal_find_loaded(id, start, lines, true);

    app.edit_field(|f| {
        f.set_text("warning");
        true
    });
    let find = app.terminal.find.as_ref().unwrap();
    assert_eq!(find.matches.len(), 4);
    assert_eq!(find.current, Some(3));
    let text = |app: &App| {
        let tab = app.terminal.tab().unwrap();
        tab.selected_text().unwrap().unwrap()
    };
    assert_eq!(text(&app), "Warning");

    // ↩ 往上一处，翻到能看见它；绕到最下面。
    app.terminal_find_step(true);
    app.terminal_find_step(true);
    app.terminal_find_step(true);
    serve(&mut app, &term);
    let tab = app.terminal.tab().unwrap();
    let first = app.terminal.find.as_ref().unwrap().matches[0].0;
    assert_eq!(app.terminal.find.as_ref().unwrap().current, Some(0));
    assert!(first.line >= tab.top() && first.line < tab.top() + tab.rows.len() as u64);
    paint(&mut app);
    app.terminal_find_step(true);
    assert_eq!(app.terminal.find.as_ref().unwrap().current, Some(3));

    // 有大写字母时区分大小写。
    app.edit_field(|f| {
        f.set_text("Warning 2");
        true
    });
    assert_eq!(app.terminal.find.as_ref().unwrap().matches.len(), 1);
    app.close_terminal_find();
    assert_eq!(app.focus, Focus::Terminal);

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 查找的选项和编辑区相同：默认不区分大小写，可以区分、全字、用正则；正则有误时没有结果。
#[test]
fn find_options_change_what_matches() {
    use crate::app::terminal::{FindPart, HeaderHit};
    let mut app = blank_app(true);
    let term = show_terminal(&mut app, "Error errors error\r\nerr0r\r\n");
    assert!(press(&mut app, &["term"], Char('f')));
    let tab = app.terminal.tab().unwrap();
    let (start, end, id) = (tab.history.0, tab.history.1, tab.id);
    let (start, lines) = term.history(start, end);
    app.terminal_find_loaded(id, start, lines, true);
    app.edit_field(|field| {
        field.set_text("error");
        true
    });
    let count = |app: &App| app.terminal.find.as_ref().unwrap().matches.len();
    assert_eq!(count(&app), 3, "默认不区分大小写，大写开头的词也算");

    let press_part = |app: &mut App, part| {
        paint(app);
        let hits = &app.hits.terminal;
        let rect = hits
            .iter()
            .find(|(_, h)| *h == HeaderHit::Find(part))
            .unwrap()
            .0;
        click(app, (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0));
    };
    press_part(&mut app, FindPart::Case);
    assert_eq!(count(&app), 2);
    press_part(&mut app, FindPart::Word);
    assert_eq!(count(&app), 1);
    press_part(&mut app, FindPart::Word);
    press_part(&mut app, FindPart::Case);
    assert_eq!(count(&app), 3);
    assert_eq!(app.focus, Focus::TerminalFind);

    press_part(&mut app, FindPart::Regex);
    app.edit_field(|field| {
        field.set_text("err.r$");
        true
    });
    assert_eq!(count(&app), 2);
    app.edit_field(|field| {
        field.set_text("(");
        true
    });
    assert_eq!(count(&app), 0);
    assert!(app.terminal.find.as_ref().unwrap().invalid);
    paint(&mut app);
}
