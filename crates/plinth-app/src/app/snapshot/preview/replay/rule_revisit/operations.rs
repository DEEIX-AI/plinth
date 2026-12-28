//! A selected divider consumes only the exact source line.
use super::*;

const SEVEN: Action = Character("7", KeyCode::Digit7);

fn selected(prefix: &str, suffix: &str) -> (App, PathBuf) {
    let (mut app, dir) = live_editing_doc(
        "md-rule-operations",
        &format!("{prefix}{suffix}"),
        prefix,
        setup,
    );

    for _ in 0..3 {
        DASH.apply(&mut app);
        settle(&mut app);
    }
    DOWN.apply(&mut app);
    UP.apply(&mut app);
    assert_selected(&app, prefix);
    (app, dir)
}

#[test]
fn rule_revisit_commands_restore_the_object_and_accept_the_next_key() {
    for eol in ["\n", "\r\n"] {
        let prefix = format!("前文😀{eol}{eol}");
        let suffix = format!("{eol}{eol}后文");
        let original = format!("{prefix}---{suffix}");

        let below = format!("---{eol}{eol}");
        for (action, body) in [
            (SEVEN, "7".to_string()),
            (Clipboard("甲\r\n乙"), format!("甲{eol}乙")),
            (
                Clipboard("https://example.org"),
                "https://example.org".to_string(),
            ),
            (Clipboard("- 一\n- 二"), format!("- 一{eol}- 二")),
            (Character("#", KeyCode::Digit3), "#".to_string()),
            (Character(" ", KeyCode::Space), " ".to_string()),
            (Commit("说😀明"), "说😀明".to_string()),
            (Commit("前\n后"), format!("前{eol}后")),
            (Type("下一节"), "下一节".to_string()),
            (Commit("下一节"), "下一节".to_string()),
            (Paste("甲\n乙"), format!("甲{eol}乙")),
            (Clipboard("下一节"), "下一节".to_string()),
            (Key(NamedKey::Enter), below.clone()),
            (Key(NamedKey::Backspace), String::new()),
            (Key(NamedKey::Delete), String::new()),
        ] {
            for delayed in [false, true] {
                for frames in GAPS {
                    let (mut app, dir) = selected(&prefix, &suffix);
                    app.preview.markdown.background_only = delayed;
                    let version = app.editor.active().unwrap().history.version();
                    let restored = |app: &App| {
                        assert_eq!(doc_text(app), original);
                        assert_eq!(app.editor.active().unwrap().history.version(), version);
                        assert_selected(app, &prefix);
                    };
                    let changed = |app: &App| {
                        assert_eq!(
                            with_caret(app),
                            format!("{prefix}{body}|{suffix}"),
                            "{action:?} {frames:?}"
                        );
                        assert!(app.selected_rule().is_none());
                    };
                    gap(&mut app, frames);
                    action.apply(&mut app);
                    changed(&app);
                    gap(&mut app, frames);
                    Undo.apply(&mut app);
                    restored(&app);
                    gap(&mut app, frames);
                    restored(&app);
                    Redo.apply(&mut app);
                    changed(&app);
                    gap(&mut app, frames);
                    Undo.apply(&mut app);
                    restored(&app);
                    gap(&mut app, frames);
                    if delayed {
                        if !matches!(frames, Gap::Settled) {
                            assert!(
                                !app.preview
                                    .markdown
                                    .is_checked(app.editor.active().unwrap())
                            );
                        }
                        DOWN.apply(&mut app);
                        assert!(app.live_caret_source().unwrap() >= original.find("后文").unwrap());
                        assert!(app.selected_rule().is_none());
                        gap(&mut app, frames);
                        UP.apply(&mut app);
                        restored(&app);
                        settle(&mut app);
                        restored(&app);
                        assert_feedback(&app, &prefix);
                    }
                    Type("新").apply(&mut app);
                    assert_eq!(with_caret(&app), format!("{prefix}新|{suffix}"));
                    Type("字").apply(&mut app);
                    assert_eq!(with_caret(&app), format!("{prefix}新字|{suffix}"));
                    Redo.apply(&mut app);
                    assert_eq!(with_caret(&app), format!("{prefix}新字|{suffix}"));
                    Undo.apply(&mut app);
                    assert_eq!(with_caret(&app), format!("{prefix}新|{suffix}"));
                    assert!(app.selected_rule().is_none());
                    Undo.apply(&mut app);
                    restored(&app);
                    settle(&mut app);
                    restored(&app);
                    assert_feedback(&app, &prefix);
                    std::fs::remove_dir_all(dir).unwrap();
                }
            }
        }
    }
}

#[test]
fn rule_revisit_preedit_cancel_and_undo_preserve_a_navigable_rule() {
    for frames in GAPS {
        let prefix = "前文\n\n";
        let (mut app, dir) = selected(prefix, "\n\n后文");
        let version = app.editor.active().unwrap().history.version();
        app.on_ime(Ime::Preedit("xia".into(), Some((3, 3))));
        gap(&mut app, frames);
        Key(NamedKey::Enter).apply(&mut app);
        Key(NamedKey::Backspace).apply(&mut app);
        app.on_ime(Ime::Preedit(String::new(), None));
        assert_selected(&app, prefix);
        assert_eq!(doc_text(&app), "前文\n\n---\n\n后文");
        assert_eq!(app.editor.active().unwrap().history.version(), version);
        Commit("下一节").apply(&mut app);
        Undo.apply(&mut app);
        assert_selected(&app, prefix);
        gap(&mut app, frames);
        DOWN.apply(&mut app);
        assert!(app.live_caret_source().unwrap() >= "前文\n\n---\n\n".len());
        assert!(app.selected_rule().is_none());
        gap(&mut app, frames);
        UP.apply(&mut app);
        assert_selected(&app, prefix);
        assert_eq!(app.editor.active().unwrap().history.version(), version);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn rule_revisit_manual_selection_and_other_documents_are_not_objects() {
    let prefix = "前文\n\n";
    let original = "前文\n\n---\n\n后文";
    let (mut app, dir) = selected(prefix, "\n\n后文");
    let doc = app.editor.active().unwrap();
    let range = doc.selection;
    let id = doc.id;
    SEVEN.apply(&mut app);
    Undo.apply(&mut app);
    assert_selected(&app, prefix);
    app.select(range.anchor, range.head);
    assert!(app.selected_rule().is_none());
    Type("新").apply(&mut app);
    assert_eq!(with_caret(&app), "前文\n\n新|\n\n后文");
    Undo.apply(&mut app);
    assert_eq!(app.editor.active().unwrap().selection, range);
    assert!(app.selected_rule().is_none());
    let other = dir.join("OTHER.md");
    std::fs::write(&other, original).unwrap();
    app.open_path(&other);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    app.start_live_editing();
    settle(&mut app);
    assert_ne!(app.editor.active().unwrap().id, id);

    app.select(range.anchor, range.head);
    assert!(app.selected_rule().is_none());
    SEVEN.apply(&mut app);
    assert_eq!(with_caret(&app), "前文\n\n7|\n\n后文");
    Undo.apply(&mut app);
    settle(&mut app);
    assert_eq!(doc_text(&app), original);
    assert!(app.selected_rule().is_none());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn rule_revisit_same_history_numbers_in_two_tabs_do_not_share_an_object() {
    let text = "前文\n\n---\n\n后文";
    let (mut app, dir) = live_editing_doc("md-rule-tabs", text, "前文\n\n---", setup);
    let other = dir.join("SECOND.md");
    let original = dir.join("LIVE.md");
    std::fs::write(&other, text).unwrap();
    DOWN.apply(&mut app);
    UP.apply(&mut app);
    assert_selected(&app, "前文\n\n");
    let range = app.editor.active().unwrap().selection;

    SEVEN.apply(&mut app);
    let version = app.editor.active().unwrap().history.version();
    app.open_path(&other);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    app.start_live_editing();
    settle(&mut app);
    app.select(range.anchor, range.head);
    SEVEN.apply(&mut app);
    assert_eq!(app.editor.active().unwrap().history.version(), version);
    Undo.apply(&mut app);
    assert_eq!(doc_text(&app), text);
    assert_eq!(app.editor.active().unwrap().selection, range);
    assert!(app.selected_rule().is_none());
    app.open_path(&original);
    settle(&mut app);
    Undo.apply(&mut app);
    assert_selected(&app, "前文\n\n");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn rule_revisit_evicts_only_the_oldest_of_33_object_edits() {
    let prefix = "前文\n\n";
    let (mut app, dir) = selected(prefix, "\n\n后文");
    let original = doc_text(&app);
    let range = app.editor.active().unwrap().selection;
    for i in 0..33 {
        if i > 0 {
            put_caret(&mut app, "---", true);
            UP.apply(&mut app);
            DOWN.apply(&mut app);
        }
        assert_selected(&app, prefix);
        Key(NamedKey::Enter).apply(&mut app);
    }
    for _ in 0..32 {
        Undo.apply(&mut app);
        assert_selected(&app, prefix);
    }
    Undo.apply(&mut app);
    assert_eq!(doc_text(&app), original);
    assert_eq!(app.editor.active().unwrap().selection, range);
    assert!(app.selected_rule().is_none());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn rule_revisit_discarded_branches_do_not_evict_reachable_objects() {
    let prefix = "前文\n\n";
    let (mut app, dir) = selected(prefix, "\n\n后文");
    Key(NamedKey::Enter).apply(&mut app);
    put_caret(&mut app, "---", true);
    UP.apply(&mut app);
    DOWN.apply(&mut app);
    for _ in 0..34 {
        assert_selected(&app, prefix);
        Type("旧").apply(&mut app);
        Undo.apply(&mut app);
    }
    Type("新").apply(&mut app);
    Redo.apply(&mut app);
    assert_eq!(with_caret(&app), "前文\n\n新|\n\n\n\n后文");
    Undo.apply(&mut app);
    assert_selected(&app, prefix);
    Undo.apply(&mut app);
    assert_selected(&app, prefix);
    assert_eq!(doc_text(&app), "前文\n\n---\n\n后文");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn rule_revisit_after_undo_when_the_intervening_edit_was_already_painted() {
    for action in [
        SEVEN,
        Clipboard("- 甲\n- 乙"),
        Key(NamedKey::Backspace),
        Key(NamedKey::Enter),
    ] {
        for (out, back, word) in [(DOWN, UP, "后文"), (UP, DOWN, "前文")] {
            let prefix = "序言\n\n前文\n\n";
            let (mut app, dir) = selected(prefix, "\n\n后文\n\n尾段");
            app.preview.markdown.background_only = true;
            let original = doc_text(&app);
            let version = app.editor.active().unwrap().history.version();
            action.apply(&mut app);
            settle(&mut app);
            assert_parsed_matches_full(&app);
            Undo.apply(&mut app);
            assert_selected(&app, prefix);
            assert!(
                !app.preview
                    .markdown
                    .is_checked(app.editor.active().unwrap())
            );
            out.apply(&mut app);
            let start = original.find(word).unwrap();
            assert!(
                (start..=start + word.len()).contains(&app.live_caret_source().unwrap()),
                "{action:?} {out:?} {:?}",
                with_caret(&app)
            );
            assert!(app.selected_rule().is_none());
            paint_once(&mut app);
            back.apply(&mut app);
            assert_selected(&app, prefix);
            settle(&mut app);
            assert_selected(&app, prefix);
            assert_eq!(doc_text(&app), original);
            assert_eq!(app.editor.active().unwrap().history.version(), version);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn task_toggle_preserves_the_visible_divider_target_across_in_place_history() {
    for eol in ["\n", "\r\n"] {
        let prefix = format!("- [ ] 任务{eol}{eol}前文{eol}{eol}");
        let tail = format!("{eol}{eol}后文");
        for undo in [false, true] {
            let (mut app, dir) = selected(&prefix, &tail);
            settle(&mut app);
            assert_feedback(&app, &prefix);
            let before = app.editor.active().unwrap().history.version();
            let rect = app
                .hits
                .markdown_links
                .iter()
                .find(|(_, hit)| matches!(hit, crate::app::hits::MarkdownHit::Task(_)))
                .unwrap()
                .0;
            app.preview.markdown.background_only = true;
            click(&mut app, (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5));
            let checked = prefix.replace("[ ]", "[x]");
            assert_eq!(doc_text(&app), format!("{checked}---{tail}"));
            let active = if undo {
                Undo.apply(&mut app);
                assert_eq!(app.editor.active().unwrap().history.version(), before);
                &prefix
            } else {
                &checked
            };
            assert_eq!(doc_text(&app), format!("{active}---{tail}"));
            assert_selected(&app, active);
            paint_once(&mut app);
            assert_feedback(&app, active);
            settle(&mut app);
            assert_selected(&app, active);
            assert_feedback(&app, active);
            Key(NamedKey::Enter).apply(&mut app);
            assert_eq!(with_caret(&app), format!("{active}---{eol}{eol}|{tail}"));
            Undo.apply(&mut app);
            assert_eq!(doc_text(&app), format!("{active}---{tail}"));
            assert_selected(&app, active);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn replacing_a_selected_rule_with_itself_finishes_one_move_and_no_edit() {
    for eol in ["\n", "\r\n"] {
        let source = "前文\n\n---\n\n后文".replace('\n', eol);
        for same in [Clipboard("---"), Paste("---"), Commit("---"), Type("---")] {
            let ops = [UP, same, SEVEN, Undo];
            let replay = compare("同字替换只收起整线选择", &source, "后文", &ops);
            assert!(replay.evidence[0].rule_selected());
            let caret = "前文\n\n---|\n\n后文".replace('\n', eol);
            for i in [1, 3] {
                check_state(&replay.states[i], &caret, "收起选择，保留原文");
                assert!(!replay.evidence[i].rule_selected());
            }
            check_state(&replay.states[2], &caret.replace('|', "7|"), "下一字在末尾");
        }
    }
}

#[test]
fn entering_below_a_rule_keeps_the_composing_row_above_the_next_paragraph() {
    for eol in ["\n", "\r\n"] {
        let prefix = format!("前文{eol}{eol}");
        let suffix = format!("{eol}{eol}后文{eol}");
        let source = format!("{prefix}---{suffix}");
        let (mut app, dir) = live_editing_doc("rule-composition-row", &source, "后", setup);
        UP.apply(&mut app);
        assert_selected(&app, &prefix);
        Key(NamedKey::Enter).apply(&mut app);
        let blank = format!("{prefix}---{eol}{eol}");
        assert_eq!(with_caret(&app), format!("{blank}|{suffix}"));
        let check = |app: &App| {
            let laid = app.preview.markdown.session.layout.as_ref().unwrap();
            let (_, y, h) = laid.caret_point(app.live_caret_source().unwrap()).unwrap();
            let next = doc_text(app).find('后').unwrap();
            let (_, other, _) = laid.caret_point(next).unwrap();
            assert!(other >= y + h - 0.5, "输入行 {y} + {h} 压到了后文 {other}");
        };
        settle(&mut app);
        check(&app);
        for text in ["z", "zhong", ""] {
            Preedit(text).apply(&mut app);
            paint_once(&mut app);
            assert_eq!(doc_text(&app), format!("{blank}{suffix}"));
            check(&app);
        }
        ImeCommit("中").apply(&mut app);
        settle(&mut app);
        assert_eq!(with_caret(&app), format!("{blank}中|{suffix}"));
        check(&app);
        Undo.apply(&mut app);
        settle(&mut app);
        check(&app);
        Undo.apply(&mut app);
        assert_selected(&app, &prefix);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
