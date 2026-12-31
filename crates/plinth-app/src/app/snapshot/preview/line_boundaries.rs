//! Compare the same following text before and after a structural key and its first input.
use super::*;
use plinth_editor::Command;
use winit::{
    event::Ime,
    keyboard::{ModifiersState, NamedKey},
};

const BASE: f32 = 14.;

fn line_h() -> f32 {
    BASE * plinth_theme::TypesetStyle::BUILTIN.line_height
}

fn para_step() -> f32 {
    let s = &plinth_theme::TypesetStyle::BUILTIN;
    BASE * (s.line_height + s.paragraph_gap)
}

fn table_line_h() -> f32 {
    let s = &plinth_theme::TypesetStyle::BUILTIN;
    (BASE * s.table_scale).round() * s.table_line_height
}

fn table_row_h() -> f32 {
    let s = &plinth_theme::TypesetStyle::BUILTIN;
    let base = (BASE * s.table_scale).round();
    table_line_h() + (base * s.table_padding_y.unwrap_or(0.5)).round() * 2.0
}

fn sample_with(text: &str, at: &str, configure: impl FnOnce(&mut App)) -> (App, PathBuf) {
    live_editing_doc("line-boundary", text, at, |app| {
        app.config.ui_animations = Some(false);
        app.config.markdown_custom_font_size = Some(true);
        app.config.markdown_font_size = Some(BASE);
        app.apply_font_sizes();
        configure(app);
    })
}

fn sample(text: &str, at: &str) -> (App, PathBuf) {
    sample_with(text, at, |_| {})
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
    assert_parsed_matches_full(app);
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
                check_y(&app, start + table_row_h());
                enter(&mut app, ModifiersState::empty());
            }
            assert_eq!(
                with_caret(&app),
                format!("{TABLE}\n\n|\n\n### 乙").replace('\n', eol)
            );
            check_y(&app, start + para_step());
            check_first_input(&mut app, start + para_step());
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
        check_y(&app, start + line_h());
        check_first_input(&mut app, start + line_h());
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn modified_enter_cannot_split_a_table_row_or_replace_its_separator() {
    for eol in ["\n", "\r\n"] {
        let source = format!("前文\n\n{TABLE}\n\n后文").replace('\n', eol);
        let (mut app, dir) = sample(&source, "甲");
        let original = app.editor.active().unwrap().selection;
        enter(&mut app, ModifiersState::ALT);
        assert_eq!(doc_text(&app), source);
        assert_eq!(app.editor.active().unwrap().selection, original);

        put_caret(&mut app, "一", true);
        let doc = app.editor.active_mut().unwrap();
        doc.selection.anchor = original.head;
        let across = doc.selection;
        enter(&mut app, ModifiersState::SHIFT);
        assert_eq!(doc_text(&app), source);
        assert_eq!(app.editor.active().unwrap().selection, across);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn cell_hard_break_reserves_the_maximum_line_count() {
    let (mut app, dir) = sample(&format!("{TABLE}\n\n乙"), "甲");
    let start = next_y(&app);
    enter(&mut app, ModifiersState::SHIFT);
    check_y(&app, start + table_line_h());
    check_first_input(&mut app, start + table_line_h());
    put_caret(&mut app, "一", true);
    enter(&mut app, ModifiersState::SHIFT);
    check_y(&app, start + table_line_h());
    check_first_input(&mut app, start + table_line_h());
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
            check_y(&app, start + para_step());
            check_first_input(&mut app, start + para_step());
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
        let target = next_y(&app) + line_h();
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
        let target = next_y(&app) + table_line_h();
        let caret = caret_screen_y(&app);
        enter(&mut app, ModifiersState::SHIFT);
        check_y(&app, target);
        assert!(
            (caret_screen_y(&app) - caret - table_line_h()).abs() < 1.5,
            "{row}"
        );
        check_first_input(&mut app, target);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn retract_restores_the_visible_insertion_point() {
    for (suffix, mark) in [("", "==="), ("", "---"), ("  ", "==="), (" ", "---")] {
        for eol in ["\n", "\r\n"] {
            let source = format!("标题{suffix}{eol}{mark}{eol}{eol}乙");
            let (mut app, dir) = sample(&source, "标题");
            let original = with_caret(&app);
            enter(&mut app, ModifiersState::empty());
            let inserted = with_caret(&app);
            named_key(&mut app, NamedKey::Backspace);
            settle(&mut app);
            assert_eq!(with_caret(&app), original);
            for (cmd, expected) in [(Command::Undo, inserted), (Command::Redo, original)] {
                app.run(cmd);
                settle(&mut app);
                assert_eq!(with_caret(&app), expected);
            }
            app.insert_typed_text("字".into());
            settle(&mut app);
            assert_eq!(doc_text(&app), source.replace("标题", "标题字"));
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn retract_after_leaving_a_block_returns_to_the_editing_position() {
    for (source, mods) in [
        (TABLE, command_modifiers() | ModifiersState::SHIFT),
        ("```sh\n甲\n```", command_modifiers()),
    ] {
        let (mut app, dir) = sample(source, "甲");
        let original = with_caret(&app);
        enter(&mut app, mods);
        assert_eq!(with_caret(&app), format!("{source}\n\n|"));
        named_key(&mut app, NamedKey::Backspace);
        settle(&mut app);
        assert_eq!(with_caret(&app), original);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn consecutive_hard_breaks_keep_every_writable_row() {
    for source in [
        "- 甲\n- 乙",
        "1. 甲\n2. 乙",
        "- [ ] 甲\n- [ ] 乙",
        "甲\n\n乙",
        "甲\n乙",
    ] {
        for count in [2, 3] {
            let (mut app, dir) = sample(source, "甲");
            let initial = caret_screen_y(&app);
            for i in 1..=count {
                enter(&mut app, ModifiersState::SHIFT);
                let dy = caret_screen_y(&app) - initial;
                assert!(
                    (dy - line_h() * i as f32).abs() < 0.5,
                    "{source:?} {i}: {dy}"
                );
            }
            let target = next_y(&app);
            check_first_input(&mut app, target);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn hard_break_before_a_joined_line_respects_parse_options() {
    for source in ["甲\n乙", "甲\r\n乙"] {
        let (mut app, dir) = sample(source, "甲");
        app.settings_toggle(crate::layout::Setting::MarkdownPreserveLineBreaks);
        settle(&mut app);
        let target = next_y(&app) + line_h();
        enter(&mut app, ModifiersState::SHIFT);
        check_y(&app, target);
        check_first_input(&mut app, target);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn continuation_hit_and_text_share_one_origin_across_containers() {
    for source in [
        "甲",
        "甲\n乙",
        "甲\n\n乙",
        "- 甲",
        "- 甲\n\n乙",
        "- 甲\n- 乙",
        "- 甲\n  子\n- 乙",
        "1. 甲\n2. 乙",
        "- [ ] 甲\n- [x] 乙",
        "- 上\n  - 甲\n  - 乙",
        "> 甲\n> 乙",
        "> - 甲\n> - 乙",
    ] {
        for (n, preserve) in [(1, true), (2, true), (1, false), (2, false)] {
            let (mut app, dir) = sample_with(source, "甲", |app| {
                app.config.markdown_first_line_indent = Some(2);
                if app.markdown_preserve_line_breaks() != preserve {
                    app.settings_toggle(crate::layout::Setting::MarkdownPreserveLineBreaks);
                }
            });
            for _ in 0..n {
                enter(&mut app, ModifiersState::SHIFT);
            }
            let at = app.live_caret_source().unwrap();
            let laid = app.preview.markdown.session.layout.as_ref().unwrap();
            let (x, y, h) = laid.caret_point(at).unwrap();
            let empty = with_caret(&app);
            assert_eq!(
                laid.source_at(0., 0., laid.left() + x, y + h / 2.),
                Some(at),
                "{empty:?}"
            );
            app.insert_typed_text("字".into());
            settle(&mut app);
            let laid = app.preview.markdown.session.layout.as_ref().unwrap();
            let (left, top, _) = laid.caret_point(at).unwrap();
            let (right, _, _) = laid.caret_point(at + "字".len()).unwrap();
            assert!(
                (x - left).abs() < 0.5 && (y - top).abs() < 0.5 && right > left,
                "{empty:?}: ({x}, {y}) -> ({left}..{right}, {top})"
            );
            named_key(&mut app, NamedKey::Backspace);
            settle(&mut app);
            assert_eq!(with_caret(&app), empty);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn hard_break_within_a_container_keeps_the_next_line_in_place() {
    for source in ["> 甲\n> 乙", "- 甲\n  子\n- 乙", "- 甲\n  - 子\n- 乙"] {
        let (mut app, dir) = sample(source, "甲");
        let target = next_y(&app) + line_h();
        enter(&mut app, ModifiersState::SHIFT);
        check_y(&app, target);
        check_first_input(&mut app, target);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
