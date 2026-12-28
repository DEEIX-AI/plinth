//! 井号位于前文之后时，字号正确也可能套用标题外边距。比较相邻按键，
//! 同时检查首帧和解析追平的画面。
use super::*;
use winit::keyboard::KeyCode;

const HASH: Action = Character("#", KeyCode::Digit3);
const SPACE: Action = Character(" ", KeyCode::Space);
const RIGHT: Action = Key(NamedKey::ArrowRight);
const DOWN: Action = Key(NamedKey::ArrowDown);
const UP: Action = Key(NamedKey::ArrowUp);
const DOC_END: Action = if cfg!(target_os = "macos") {
    DOWN
} else {
    Key(NamedKey::End)
};

fn sample(source: &str, anchor: &str) -> (App, std::path::PathBuf) {
    live_editing_doc("md-heading-transition", source, anchor, |app| {
        app.config.ui_animations = Some(false);
        app.window.focused = true;
    })
}

fn row(app: &App) -> (f32, f32) {
    let caret = app.ime.cursor.unwrap();
    (caret.y, caret.h)
}

fn stays(app: &mut App, expected: (f32, f32), source: &str, shown: &str) {
    paint_once(app);
    for _ in 0..2 {
        assert_eq!(with_caret(app), source);
        let actual = visible(app);
        assert!(actual.contains(shown), "{source:?} -> {actual:?}");
        let (y, h) = row(app);
        assert_eq!(h, expected.1, "{source:?}");
        assert!(
            (y - expected.0).abs() < 0.5,
            "{source:?}: {expected:?} -> {y}"
        );
        settle(app);
    }
}

#[test]
fn hashes_after_prose_keep_the_body_row_until_confirmation() {
    for (before, eol, cost) in [("## 你好", "\n", 0), ("前文", "\r\n", 25)] {
        let prefix = format!("{before}{eol}{eol}");
        let (mut app, dir) = sample(&prefix, &prefix);
        let body = row(&app);
        let mut hashes = String::new();
        for _ in 1..=7 {
            hashes.push('#');
            app.preview.markdown.cost = Some(std::time::Duration::from_millis(cost));
            HASH.apply(&mut app);
            stays(&mut app, body, &format!("{prefix}{hashes}|"), &hashes);
        }
        for _ in 1..=6 {
            hashes.pop();
            for (action, suffix) in [(BACK, ""), (SPACE, " "), (BACK, "")] {
                action.apply(&mut app);
                stays(
                    &mut app,
                    body,
                    &format!("{prefix}{hashes}{suffix}|"),
                    &hashes,
                );
            }
        }
        let raw = format!("{prefix}#|");
        app.on_ime(Ime::Preedit("cuo".into(), Some((3, 3))));
        stays(&mut app, body, &raw, "#cuo");
        app.on_ime(Ime::Preedit(String::new(), None));
        stays(&mut app, body, &raw, "#");
        Commit("错位了").apply(&mut app);
        stays(&mut app, body, &format!("{prefix}#错位了|"), "#错位了");
        assert_parsed_matches_full(&app);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn leaving_a_filled_heading_confirms_before_the_next_keystroke() {
    for eol in ["\n", "\r\n"] {
        let prefix = format!("## 你好{eol}{eol}#");
        let end = format!("{eol}{eol}");
        let (mut app, dir) = sample(&format!("{prefix}错位了{end}"), &prefix);
        for key in [SPACE, RIGHT, RIGHT, RIGHT] {
            key.apply(&mut app);
            settle(&mut app);
            assert!(visible(&app).contains("# 错位了"));
        }
        let text = format!("{prefix} 错位了{end}");
        let version = app.editor.active().unwrap().history.version();
        DOWN.apply(&mut app);
        paint_once(&mut app);
        assert_eq!(with_caret(&app), format!("{text}|"));
        assert!(!visible(&app).contains('#'), "{:?}", visible(&app));
        assert_eq!(app.editor.active().unwrap().history.version(), version);
        let next = row(&app);
        let x = app.ime.cursor.unwrap().x;
        // 空行的组字是光标覆盖层，不会出现在 layout.full_text() 中。
        app.on_ime(Ime::Preedit("an".into(), Some((2, 2))));
        stays(&mut app, next, &format!("{text}|"), "你好\n错位了");
        assert!(app.ime.cursor.unwrap().x > x);
        app.on_ime(Ime::Preedit(String::new(), None));
        stays(&mut app, next, &format!("{text}|"), "你好\n错位了");
        assert_eq!(app.ime.cursor.unwrap().x, x);
        Commit("案例").apply(&mut app);
        stays(&mut app, next, &format!("{text}案例|"), "案例");
        Undo.apply(&mut app);
        settle(&mut app);
        assert_eq!(with_caret(&app), format!("{text}|"));
        assert!(!visible(&app).contains('#'));
        Redo.apply(&mut app);
        settle(&mut app);
        assert_eq!(with_caret(&app), format!("{text}案例|"));
        assert!(!visible(&app).contains('#'));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn crossing_matches_reopened_heading_and_body_on_the_first_frame() {
    // 用同一主题、同一份原文的已确认标题作为参照，不依赖系统字体的绝对像素。
    for level in 1..=6 {
        let prefix = format!("前文\n\n{}", "#".repeat(level));
        let tail = "错位了\n\n末段";
        let saved = format!("{prefix} {tail}");
        let points = |app: &App| {
            let layout = app.preview.markdown.session.layout.as_ref().unwrap();
            ["错", "了", "末"].map(|ch| layout.caret_point(saved.find(ch).unwrap()).unwrap())
        };
        let (reference, saved_dir) = sample(&saved, &saved);
        let expected = points(&reference);
        drop(reference);
        std::fs::remove_dir_all(saved_dir).unwrap();

        let (mut app, dir) = sample(&format!("{prefix}{tail}"), &prefix);
        SPACE.apply(&mut app);
        settle(&mut app);
        assert!(visible(&app).contains("# 错位了"));
        DOWN.apply(&mut app);
        paint_once(&mut app);
        assert!(app.live_caret_source().unwrap() >= saved.find('末').unwrap());
        assert_eq!(doc_text(&app), saved);
        assert_eq!(points(&app), expected, "H{level} 首帧");
        settle(&mut app);
        assert_eq!(points(&app), expected, "H{level} 稳定帧");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn leaving_and_returning_between_frames_does_not_reopen_the_draft() {
    let (mut app, dir) = sample("前文\n\n", "前文\n\n");
    let body = row(&app);
    Paste("## 标题").apply(&mut app);
    settle(&mut app);
    assert!(visible(&app).contains("## 标题"));
    UP.apply(&mut app);
    assert!(app.live_caret_source().unwrap() <= "前文".len());
    DOWN.apply(&mut app);
    settle(&mut app);
    assert!(app.live_caret_source().unwrap() >= "前文\n\n## ".len());
    assert!(!visible(&app).contains('#'));
    assert!(row(&app).1 > body.1);
    assert_eq!(doc_text(&app), "前文\n\n## 标题");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn changing_paragraph_by_arrow_or_document_edge_confirms_a_heading() {
    for (key, modifiers) in [
        (RIGHT, ModifiersState::empty()),
        (DOWN, ModifiersState::empty()),
        (Key(NamedKey::PageDown), ModifiersState::empty()),
        (DOC_END, command_modifiers()),
    ] {
        let (mut app, dir) = sample("前文\n\n#字\n\n尾", "前文\n\n#");
        SPACE.apply(&mut app);
        settle(&mut app);
        RIGHT.apply(&mut app);
        settle(&mut app);
        assert_eq!(with_caret(&app), "前文\n\n# 字|\n\n尾");
        assert!(visible(&app).contains("# 字"));
        app.pointer.modifiers = modifiers;
        key.apply(&mut app);
        app.pointer.modifiers = ModifiersState::empty();
        settle(&mut app);
        assert!(
            app.live_caret_source().unwrap() >= "前文\n\n# 字\n\n".len(),
            "{key:?} {modifiers:?} {:?}",
            with_caret(&app)
        );
        assert!(!visible(&app).contains('#'), "{key:?} {modifiers:?}");
        assert_eq!(doc_text(&app), "前文\n\n# 字\n\n尾");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn clicking_below_the_last_heading_confirms_without_inserting_a_line() {
    let (mut app, dir) = note();
    Paste("# 正文").apply(&mut app);
    settle(&mut app);
    assert!(visible(&app).contains("# 正文"));
    let md = &app.preview.markdown;
    let laid = md.session.layout.as_ref().unwrap();
    let point = (
        laid.column_bounds().0 + 10.,
        md.area.y + laid.height() - md.scroll() + 20.,
    );
    click(&mut app, point);
    settle(&mut app);
    assert!(app.virtual_tail_active());
    assert_eq!(doc_text(&app), "# 正文");
    assert!(!visible(&app).contains('#'));
    let body = row(&app);
    Type("7").apply(&mut app);
    stays(&mut app, body, "# 正文\n\n7|", "正文\n7");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn backspacing_a_saved_literal_to_bare_marks_keeps_the_row() {
    for (line, marks) in [("#字", "#"), ("######中", "######"), ("#######", "######")] {
        let prefix = "前文\n\n";
        let tail = "\n\n后文";
        let anchor = format!("{prefix}{line}");
        let (mut app, dir) = sample(&format!("{anchor}{tail}"), &anchor);
        let body = row(&app);
        BACK.apply(&mut app);
        stays(&mut app, body, &format!("{prefix}{marks}|{tail}"), marks);
        SPACE.apply(&mut app);
        stays(&mut app, body, &format!("{prefix}{marks} |{tail}"), marks);
        assert!(visible(&app).contains("后文"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn reopening_bare_marks_and_an_empty_heading_keeps_them_distinct() {
    for eol in ["\n", "\r\n"] {
        let prefix = format!("前文{eol}{eol}");
        let tail = format!("{eol}{eol}后文");
        let (mut app, dir) = sample(&format!("{prefix}#{tail}"), &format!("{prefix}#"));
        let body = row(&app);
        assert!(visible(&app).contains('#'));
        Type("1").apply(&mut app);
        stays(&mut app, body, &format!("{prefix}#1|{tail}"), "#1");
        Undo.apply(&mut app);
        stays(&mut app, body, &format!("{prefix}#|{tail}"), "#");
        std::fs::remove_dir_all(dir).unwrap();

        let anchor = format!("{prefix}# ");
        let (mut app, dir) = sample(&format!("{anchor}{tail}"), &anchor);
        let heading = row(&app);
        assert!(heading.1 > body.1);
        assert!(!visible(&app).contains('#'));
        Type("1").apply(&mut app);
        stays(&mut app, heading, &format!("{anchor}1|{tail}"), "1");
        assert!(!visible(&app).contains('#'));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn hashes_in_a_fence_do_not_start_a_heading() {
    let anchor = "前文\n\n```md\n";
    let tail = "\n```\n\n后文";
    let (mut app, dir) = sample(&format!("{anchor}{tail}"), anchor);
    let code = row(&app);
    for (key, shown) in [(HASH, "#"), (SPACE, "# "), (Type("7"), "# 7")] {
        key.apply(&mut app);
        stays(
            &mut app,
            code,
            &format!("{anchor}{shown}|{tail}"),
            shown.trim_end(),
        );
        assert_eq!(app.draft_heading_start(), None);
    }
    click_at(&mut app, format!("{anchor}# 7{tail}").len());
    assert!(visible(&app).contains("# 7"));
    assert_eq!(doc_text(&app), format!("{anchor}# 7{tail}"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn wrapping_and_extending_a_selection_do_not_confirm_the_heading() {
    let text = "待确认的长标题".repeat(20);
    let src = format!("#{text}\n\n后文");
    let (mut app, dir) = sample(&src, "#");
    SPACE.apply(&mut app);
    settle(&mut app);
    let start = row(&app);
    DOWN.apply(&mut app);
    settle(&mut app);
    assert!(row(&app).0 > start.0);
    assert!(visible(&app).contains("# 待确认"));
    let doc = app.editor.active().unwrap();
    let anchor = doc.selection.head;
    app.pointer.modifiers = ModifiersState::SHIFT | command_modifiers();
    DOC_END.apply(&mut app);
    app.pointer.modifiers = ModifiersState::empty();
    settle(&mut app);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.selection.anchor, anchor);
    assert_eq!(doc.selection.head, doc.text().rope().unwrap().len_chars());
    assert!(visible(&app).contains("# 待确认"));
    RIGHT.apply(&mut app);
    settle(&mut app);
    assert!(app.editor.active().unwrap().selection.is_empty());
    assert!(!visible(&app).contains('#'));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn heading_before_the_first_block_survives_undo_and_a_slow_parse() {
    const OPEN: Action = Character("[", KeyCode::BracketLeft);
    for eol in ["\n", "\r\n"] {
        let source = "前\n\n\n\n---\n\n末".replace('\n', eol);
        let anchor = "前\n\n".replace('\n', eol);
        let steps = [LEFT, BACK, OPEN, Undo, HASH, SPACE, Commit("题")];
        let result = compare("撤销后在文首起草标题", &source, &anchor, &steps);
        check_state(
            &result.states[6],
            &"# 题|\n\n\n\n---\n\n末".replace('\n', eol),
            "原有横线应保持",
        );
        for tail in [
            "---\n\n末",
            "~~~md\nx\n~~~",
            "| 甲 | 乙 |\n| --- | --- |\n| 左 | 右 |",
        ] {
            let initial = format!("\n\n{tail}").replace('\n', eol);
            let (mut app, dir) = sample(&initial, "");
            for op in [HASH, SPACE, Commit("题")] {
                op.apply(&mut app);
                assert_eq!(app.draft_heading_start(), Some(0), "{tail:?} {op:?}");
                assert_live_settled(&mut app);
            }
            assert_eq!(with_caret(&app), format!("# 题|{initial}"));
            if !tail.starts_with("---") {
                DOWN.apply(&mut app);
                assert_eq!(
                    app.draft_heading_start(),
                    None,
                    "{tail:?} {:?}",
                    with_caret(&app)
                );
            }
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn a_newline_ends_the_quoted_rule_but_not_an_open_code_fence() {
    for eol in ["\n", "\r\n"] {
        let note = "前\n\n| 甲 | 乙 |\n| --- | --- |\n| 左 | 右 |\n\n后".replace('\n', eol);
        let steps = [
            DOWN,
            HardBreak,
            Character(">", KeyCode::Period),
            Clipboard("---"),
            ENTER,
            HardBreak,
            Undo,
            HASH,
            SPACE,
            Commit("题"),
        ];
        let replay = compare("退出引用中的横线后起草标题", &note, "左", &steps);
        let expected = format!("{note}  {eol}>---{eol}# 题");
        let end = replay.states.last().unwrap();
        assert_eq!(end.text.to_string(), expected);
        assert_eq!(
            end.selection,
            plinth_core::Selection::point(expected.chars().count())
        );
        for (prefix, draft) in [
            ("---\n", true),
            (">---\n", true),
            ("~~~\nx\n~~~\n", true),
            ("~~~md\nx\n", false),
            ("$$\nx\n", false),
        ] {
            let text = prefix.replace('\n', eol);
            let (mut app, dir) = sample(&text, &text);
            HASH.apply(&mut app);
            assert_eq!(
                app.draft_heading_start(),
                draft.then_some(text.len()),
                "{prefix:?} {:?}",
                app.live_leaf()
            );
            assert_eq!(with_caret(&app), format!("{text}#|"));
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

/// 同样的 `# 78│9`，上一步可能还在手写，也可能已经离开并回到标题。
/// 两条路径都不补第二个井号。撤销时要恢复各自的字号与编辑权。
#[test]
fn splitting_a_draft_or_a_revisited_heading_restores_its_own_stage_on_undo() {
    for eol in ["\n", "\r\n"] {
        let note = "前文\n\n后文".replace('\n', eol);
        for revisited in [false, true] {
            let mut actions = vec![ENTER, HASH, SPACE, Type("7"), Type("8"), Type("9")];
            if revisited {
                // 走到下一段再返回行尾，不依赖当前字体下竖直移动的横坐标。
                actions.extend([RIGHT, LEFT]);
            }
            actions.extend([LEFT, ENTER, Undo, Redo, Commit("新")]);
            let replay = compare("标题拆段", &note, "前文", &actions);
            let split = actions.len() - 4;
            for (at, source, draft) in [
                (split - 1, "前文\n\n# 78|9\n\n后文", !revisited),
                (split, "前文\n\n# 78\n\n|9\n\n后文", false),
                (split + 1, "前文\n\n# 78|9\n\n后文", !revisited),
                (split + 2, "前文\n\n# 78\n\n|9\n\n后文", false),
                (split + 3, "前文\n\n# 78\n\n新|9\n\n后文", false),
            ] {
                check_state(&replay.states[at], &source.replace('\n', eol), "标题拆段");
                assert_eq!(
                    replay.evidence[at].drafting_heading(),
                    draft,
                    "重访={revisited} 第{}步",
                    at + 1
                );
            }
        }
    }
}

/// 先拆开原围栏，再在新行粘贴标题并连打中文。等待解析期间排过
/// 的同一个拼音，解析追平时可能直接复用。不能为它多画一次光标宽度。
#[test]
fn a_draft_after_splitting_a_fence_places_the_same_preedit_on_a_cache_hit() {
    let actions = [
        UP,
        HardBreak,
        Clipboard("# 标题"),
        Commit("测"),
        Preedit("z"),
    ];
    for eol in ["\n", "\r\n"] {
        let note = "~~~rust\nx\n~~~\n\n后文".replace('\n', eol);
        let replay = compare("拆围栏后在标题组字", &note, "x", &actions);
        check_state(
            replay.states.last().unwrap(),
            &"~\n# 标题测|~~rust\nx\n~~~\n\n后文".replace('\n', eol),
            "组字不能写入原文",
        );
        let last = replay.evidence.last().unwrap();
        assert!(last.drafting_heading() && last.composing());
    }
}
