//! Compare the same following text before and after a structural key and its first input.
use super::*;
use plinth_editor::Command;
use winit::{
    event::Ime,
    keyboard::{ModifiersState, NamedKey},
};

fn sample(text: &str, at: &str) -> (App, PathBuf) {
    let (mut app, dir) = live_doc("line-boundary", text);
    app.config.ui_animations = Some(false);
    app.config.markdown_custom_font_size = Some(true);
    app.config.markdown_font_size = Some(14.);
    app.apply_font_sizes();
    app.relayout();
    put_caret(&mut app, at, true);
    app.start_live_editing();
    settle(&mut app);
    (app, dir)
}

fn enter(app: &mut App, mods: ModifiersState) {
    app.pointer.modifiers = mods;
    named_key(app, NamedKey::Enter);
    app.pointer.modifiers = ModifiersState::empty();
    settle(app);
}

fn next_y(app: &App) -> f32 {
    let offset = doc_text(app).find('乙').unwrap();
    app.preview
        .markdown
        .session
        .layout
        .as_ref()
        .unwrap()
        .caret_point(offset)
        .unwrap()
        .1
}

fn check_y(app: &App, y: f32) {
    let got = next_y(app);
    assert!((got - y).abs() < 0.5, "{got} vs {y}: {:?}", with_caret(app));
}

fn check_first_input(app: &mut App, expected: f32) {
    let empty = with_caret(app);
    let caret = caret_screen_y(app);
    for event in [
        Ime::Preedit("chao".into(), Some((4, 4))),
        Ime::Preedit(String::new(), None),
    ] {
        app.on_ime(event);
        paint_once(app);
        check_y(app, expected);
        assert_eq!(with_caret(app), empty);
    }
    app.on_ime(Ime::Commit("潮".into()));
    paint_once(app);
    check_y(app, expected);
    settle(app);
    check_y(app, expected);
    assert!((caret_screen_y(app) - caret).abs() < 0.5, "{empty:?}");
    combination_matrix::assert_parsed_matches_full(app);
    let typed = with_caret(app);
    named_key(app, NamedKey::Backspace);
    settle(app);
    assert_eq!(with_caret(app), empty);
    check_y(app, expected);
    for (cmd, text) in [(Command::Undo, typed), (Command::Redo, empty)] {
        app.run(cmd);
        settle(app);
        assert_eq!(with_caret(app), text);
        check_y(app, expected);
    }
}

const TABLE: &str = "| 标题 | 注 |\n| --- | --- |\n| 甲 | 一 |";

#[test]
fn table_exit_reserves_the_same_paragraph_with_or_without_empty_row() {
    for eol in ["\n", "\r\n"] {
        for explicit in [false, true] {
            let source = format!("{TABLE}\n\n### 乙").replace('\n', eol);
            let (mut app, dir) = sample(&source, "甲");
            let start = next_y(&app);
            if explicit {
                enter(&mut app, command_modifiers() | ModifiersState::SHIFT);
            } else {
                enter(&mut app, ModifiersState::empty());
                check_y(&app, start + 30.);
                enter(&mut app, ModifiersState::empty());
            }
            assert_eq!(
                with_caret(&app),
                format!("{TABLE}\n\n|\n\n### 乙").replace('\n', eol)
            );
            check_y(&app, start + 28.);
            check_first_input(&mut app, start + 28.);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn paragraph_hard_break_reserves_one_line() {
    for eol in ["\n", "\r\n"] {
        let (mut app, dir) = sample(&format!("甲{eol}{eol}乙"), "甲");
        let start = next_y(&app);
        enter(&mut app, ModifiersState::SHIFT);
        assert_eq!(with_caret(&app), format!("甲  {eol}|{eol}{eol}乙"));
        check_y(&app, start + 21.);
        check_first_input(&mut app, start + 21.);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn cell_hard_break_reserves_the_maximum_line_count() {
    let (mut app, dir) = sample(&format!("{TABLE}\n\n乙"), "甲");
    let start = next_y(&app);
    enter(&mut app, ModifiersState::SHIFT);
    check_y(&app, start + 18.);
    check_first_input(&mut app, start + 18.);
    put_caret(&mut app, "一", true);
    enter(&mut app, ModifiersState::SHIFT);
    check_y(&app, start + 18.);
    check_first_input(&mut app, start + 18.);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn setext_enter_keeps_the_underline_attached_to_its_heading() {
    for mark in ["===", "---"] {
        for eol in ["\n", "\r\n"] {
            let title = format!("清单{eol}{mark}");
            let (mut app, dir) = sample(&format!("{title}{eol}{eol}乙"), "清单");
            let start = next_y(&app);
            enter(&mut app, ModifiersState::empty());
            assert_eq!(with_caret(&app), format!("{title}{eol}{eol}|{eol}{eol}乙"));
            check_y(&app, start + 28.);
            check_first_input(&mut app, start + 28.);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn hard_breaks_in_containers_do_not_charge_a_paragraph_margin() {
    for source in [
        "甲\n\n# 乙",
        "甲\n乙",
        "- 甲\n- 乙",
        "1. 甲\n2. 乙",
        "- [ ] 甲\n- [ ] 乙",
        "> 甲\n\n乙",
        "- 甲\n\n乙",
        "- 甲\n  - 子\n\n乙",
    ] {
        let (mut app, dir) = sample(source, "甲");
        let target = next_y(&app) + 21.;
        enter(&mut app, ModifiersState::SHIFT);
        check_y(&app, target);
        check_first_input(&mut app, target);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn empty_repeated_and_mid_cell_breaks_have_real_caret_rows() {
    for (row, at) in [
        ("| 甲 |  |", "甲 | "),
        ("| 甲<br> | 一 |", "<br>"),
        ("| 甲中 | 一 |", "甲"),
    ] {
        let source = format!("| 注 | 字 |\r\n|---|---|\r\n{row}\r\n\r\n乙");
        let (mut app, dir) = sample(&source, at);
        let target = next_y(&app) + 18.;
        let caret = caret_screen_y(&app);
        enter(&mut app, ModifiersState::SHIFT);
        check_y(&app, target);
        assert!((caret_screen_y(&app) - caret - 18.).abs() < 1.5, "{row}");
        check_first_input(&mut app, target);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn live_input_waits_for_ime_and_preserves_a_concurrent_disk_edit() {
    let (mut app, dir) = sample("起", "起");
    app.panels.sidebar.legacy_chrome = false;
    app.config.auto_save = Some(plinth_config::AutoSave::AfterDelay);
    app.config.insert_final_newline = Some(true);
    app.focus = Focus::Editor;
    let path = dir.join("LIVE.md");
    let now = web_time::Instant::now();
    app.on_ime(Ime::Commit("风".into()));
    let due = app.auto_save_tick(now).unwrap();
    app.on_ime(Ime::Preedit("le".into(), Some((2, 2))));
    app.auto_save_tick(due);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "起");
    app.on_ime(Ime::Commit("了".into()));
    let next = app.auto_save_tick(due).unwrap();
    assert!(next > due);
    app.auto_save_tick(next);
    app.wait_for_saves();
    settle(&mut app);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "起风了\n");
    assert_eq!(with_caret(&app), "起风了|\n");
    combination_matrix::assert_parsed_matches_full(&app);

    app.on_ime(Ime::Commit("。".into()));
    let due = app.auto_save_tick(next).unwrap();
    std::fs::write(&path, "external change\n").unwrap();
    app.auto_save_tick(due);
    app.wait_for_saves();
    app.save_active();
    app.wait_for_saves();
    assert!(app.active_conflict().is_some());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "external change\n");
    assert_eq!(with_caret(&app), "起风了。|\n");
}
