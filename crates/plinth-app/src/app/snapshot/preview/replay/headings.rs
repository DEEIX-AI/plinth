use super::*;

const BACK: Action = Key(NamedKey::Backspace);
const LEFT: Action = Key(NamedKey::ArrowLeft);
const ENTER: Action = Key(NamedKey::Enter);

fn note() -> (App, std::path::PathBuf) {
    live_editing_doc("md-heading-draft", "", "", |app| {
        app.config.ui_animations = Some(false);
        app.window.focused = true;
    })
}

fn visible(app: &App) -> String {
    app.preview
        .markdown
        .session
        .layout
        .as_ref()
        .unwrap()
        .full_text()
}

fn draft(app: &mut App, expected: &str, height: f32) {
    paint_once(app);
    for _ in 0..2 {
        assert_eq!(visible(app).trim_end(), expected, "{:?}", with_caret(app));
        assert_eq!(app.ime.cursor.unwrap().h, height, "{expected:?}");
        settle(app);
    }
}

#[test]
fn hand_typed_heading_stays_at_body_size_through_composition() {
    for level in 1..=6 {
        let (mut app, dir) = note();
        let h = app.ime.cursor.unwrap().h;
        let marks = "#".repeat(level);
        for _ in 0..level {
            Type("#").apply(&mut app);
            settle(&mut app);
        }
        Type(" ").apply(&mut app);
        draft(&mut app, &marks, h);
        app.on_ime(Ime::Preedit("wen".into(), Some((3, 3))));
        draft(&mut app, &format!("{marks} wen"), h);
        let layout = app.preview.markdown.session.layout.as_ref().unwrap();
        let head = app.live_caret_source().unwrap();
        assert!(layout.has_preedit(), "标题草稿已排入组字，不能再叠画");
        let (x0, y0, _) = layout.preedit_point(head, 0).unwrap();
        let (x1, y1, _) = layout.preedit_point(head, 3).unwrap();
        assert!(x1 > x0 + 2. && (y0 - y1).abs() < 1.);
        app.on_ime(Ime::Preedit(String::new(), None));
        draft(&mut app, &marks, h);
        Commit("标题").apply(&mut app);
        draft(&mut app, &format!("{marks} 标题"), h);
        ENTER.apply(&mut app);
        settle(&mut app);
        assert_eq!(visible(&app).trim(), "标题");
        assert_eq!(with_caret(&app), format!("{marks} 标题\n\n|"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn backspace_retracts_only_the_separator() {
    for keys in [
        vec![Type("#"), Type(" "), BACK, Type("1")],
        vec![
            Type("#"),
            Type(" "),
            Commit("标题"),
            BACK,
            BACK,
            BACK,
            Type("1"),
        ],
    ] {
        let (mut app, dir) = note();
        for key in keys {
            key.apply(&mut app);
            settle(&mut app);
        }
        assert_eq!(with_caret(&app), "#1|");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn change_level_before_confirming() {
    let (mut app, dir) = note();
    for key in [Type("#"), Type("#"), Type(" "), Type("2"), LEFT, BACK] {
        key.apply(&mut app);
        settle(&mut app);
    }
    assert_eq!(with_caret(&app), "##|2");
    for key in [Type("#"), Type(" "), Key(NamedKey::ArrowRight), ENTER] {
        key.apply(&mut app);
        settle(&mut app);
    }
    assert_eq!(with_caret(&app), "### 2\n\n|");
    assert_eq!(visible(&app).trim(), "2");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn split_and_undo_restore_both_draft_and_caret() {
    let (mut app, dir) = note();
    let h = app.ime.cursor.unwrap().h;
    for key in [Type("#"), Type(" "), Type("12"), LEFT, ENTER] {
        key.apply(&mut app);
    }
    settle(&mut app);
    assert_eq!(with_caret(&app), "# 1\n\n|2");
    assert!(!visible(&app).contains('#'));
    Undo.apply(&mut app);
    draft(&mut app, "# 12", h);
    assert_eq!(with_caret(&app), "# 1|2");
    Redo.apply(&mut app);
    Type("7").apply(&mut app);
    settle(&mut app);
    assert_eq!(with_caret(&app), "# 1\n\n7|2");
    assert!(!visible(&app).contains('#'));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn saving_keeps_the_draft_but_reopening_shows_a_heading() {
    let (mut app, dir) = note();
    let h = app.ime.cursor.unwrap().h;
    Paste("# 中文标题").apply(&mut app);
    draft(&mut app, "# 中文标题", h);
    app.save_active();
    app.wait_for_saves();
    draft(&mut app, "# 中文标题", h);
    let path = dir.join("LIVE.md");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "# 中文标题");
    // 模拟停笔、跨过历史快照间隔，再次保存。计时器不能把原文换成空稿。
    app.config.auto_save = Some(plinth_config::AutoSave::AfterDelay);
    let now = web_time::Instant::now();
    for seconds in [0, 15, 295, 301] {
        app.auto_save_tick(now + std::time::Duration::from_secs(seconds));
        app.wait_for_saves();
        draft(&mut app, "# 中文标题", h);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "# 中文标题");
    }
    app.save_active();
    app.wait_for_saves();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "# 中文标题");
    let mut reopened = app_with(&path, false);
    reopened.set_preview_mode(PreviewMode::Preview);
    settle(&mut reopened);
    assert_eq!(visible(&reopened).trim(), "中文标题");
    LEFT.apply(&mut app);
    ENTER.apply(&mut app);
    assert_eq!(with_caret(&app), "# 中文标\n\n|题");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn moving_within_the_row_keeps_the_draft_and_clicking_away_confirms_it() {
    let (mut app, dir) = note();
    for key in [
        Type("9"),
        ENTER,
        Type("#"),
        Type(" "),
        Type("2"),
        LEFT,
        Key(NamedKey::ArrowRight),
    ] {
        key.apply(&mut app);
        settle(&mut app);
    }
    assert!(visible(&app).contains("# 2"));
    click_at(&mut app, 5);
    Type("3").apply(&mut app);
    settle(&mut app);
    assert_eq!(with_caret(&app), "9\n\n# 3|2");
    assert!(visible(&app).contains("# 32"));
    click_at(&mut app, 0);
    assert!(!visible(&app).contains('#'));
    put_caret(&mut app, "32", true);
    Type("4").apply(&mut app);
    settle(&mut app);
    assert!(!visible(&app).contains('#'));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn blank_heading_is_discoverable_until_filled() {
    let (mut app, dir) = note();
    for key in [Type("#"), Type(" "), ENTER, Type("7")] {
        key.apply(&mut app);
        settle(&mut app);
    }
    assert_eq!(with_caret(&app), "# \n\n7|");
    assert!(visible(&app).contains('#'));
    put_caret(&mut app, "# ", true);
    Type("8").apply(&mut app);
    settle(&mut app);
    Key(NamedKey::ArrowDown).apply(&mut app);
    settle(&mut app);
    assert!(!visible(&app).contains('#'));
    Type("9").apply(&mut app);
    settle(&mut app);
    assert_eq!(doc_text(&app), "# 8\n\n79");
    assert!(!visible(&app).contains('#'));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn visible_hashes_are_individually_navigable() {
    let (mut app, dir) = note();
    for key in [Type("##"), Type(" "), Type("a"), LEFT, LEFT, LEFT] {
        key.apply(&mut app);
        settle(&mut app);
    }
    assert_eq!(with_caret(&app), "#|# a");
    BACK.apply(&mut app);
    settle(&mut app);
    assert_eq!(with_caret(&app), "|# a");
    assert_eq!(visible(&app).trim(), "# a");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn literal_hashes_and_multiline_paste_do_not_start_a_heading_draft() {
    for (source, expected) in [
        ("#12", "#12"),
        ("######中", "######中"),
        ("####### 7", "####### 7"),
        ("# 标题\n\n正文", "标题"),
    ] {
        let (mut app, dir) = note();
        Paste(source).apply(&mut app);
        settle(&mut app);
        assert_eq!(doc_text(&app), source);
        assert!(visible(&app).starts_with(expected));
        assert_eq!(app.draft_heading_start(), None);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn burst_input_with_slow_parsing_preserves_the_first_visible_frame() {
    let (mut app, dir) = note();
    let h = app.ime.cursor.unwrap().h;
    app.preview.markdown.cost = Some(std::time::Duration::from_millis(25));
    for action in [Type("#"), Type(" "), Type("1"), Type("3")] {
        action.apply(&mut app);
    }
    draft(&mut app, "# 13", h);
    assert_eq!(with_caret(&app), "# 13|");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn same_text_in_an_existing_heading_keeps_its_size_and_line_endings() {
    for eol in ["\n", "\r\n"] {
        let src = format!("# 同文{eol}{eol}正文");
        let (mut app, dir) = live_editing_doc("md-heading-existing", &src, &src, |app| {
            app.config.ui_animations = Some(false);
            app.window.focused = true;
        });
        let h = app.ime.cursor.unwrap().h;
        for key in [ENTER, Type("#"), Type(" "), Commit("同文")] {
            key.apply(&mut app);
            settle(&mut app);
        }
        let typed = format!("{src}{eol}{eol}# 同文");
        assert_eq!(doc_text(&app), typed);
        assert_eq!(visible(&app).matches("# 同文").count(), 1);
        assert_eq!(app.ime.cursor.unwrap().h, h);
        put_caret(&mut app, "同文", true);
        assert!(app.ime.cursor.unwrap().h > h);
        assert!(!visible(&app).contains('#'));
        Type("1").apply(&mut app);
        settle(&mut app);
        assert!(!visible(&app).contains('#'));
        assert_eq!(doc_text(&app), typed.replacen("同文", "同文1", 1));
        Undo.apply(&mut app);
        settle(&mut app);
        assert_eq!(doc_text(&app), typed);
        assert!(!visible(&app).contains('#'));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

mod lists;
mod quoted;
mod transitions;
