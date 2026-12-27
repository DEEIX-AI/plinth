//! Explicit comparison only. No strategy is set by the navigation tests.
use super::*;
use crate::app::preview::markdown::rule_revisit::Trial;

const TRIALS: [Trial; 2] = [Trial::Replace, Trial::KeepBelow];
const SEVEN: Action = Character("7", KeyCode::Digit7);

fn selected(prefix: &str, suffix: &str, trial: Trial) -> (App, PathBuf) {
    let (mut app, dir) =
        live_editing_doc("md-rule-trial", &format!("{prefix}{suffix}"), prefix, setup);
    app.preview.markdown.editing.revisit.as_mut().unwrap().trial = Some(trial);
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
fn rule_revisit_candidate_commands_restore_the_object_and_accept_the_next_key() {
    for eol in ["\n", "\r\n"] {
        let prefix = format!("前文😀{eol}{eol}");
        let suffix = format!("{eol}{eol}后文");
        let original = format!("{prefix}---{suffix}");
        for trial in TRIALS {
            let below = format!("---{eol}{eol}");
            let lead = if trial == Trial::KeepBelow {
                below.as_str()
            } else {
                ""
            };
            for (action, body) in [
                (SEVEN, format!("{lead}7")),
                (Clipboard("甲\r\n乙"), format!("{lead}甲{eol}乙")),
                (
                    Clipboard("https://example.org"),
                    format!("{lead}https://example.org"),
                ),
                (Clipboard("- 一\n- 二"), format!("{lead}- 一{eol}- 二")),
                (Character("#", KeyCode::Digit3), format!("{lead}#")),
                (Character(" ", KeyCode::Space), format!("{lead} ")),
                (Commit("说😀明"), format!("{lead}说😀明")),
                (Commit("前\n后"), format!("{lead}前{eol}后")),
                (Type("下一节"), format!("{lead}下一节")),
                (Commit("下一节"), format!("{lead}下一节")),
                (Paste("甲\n乙"), format!("{lead}甲{eol}乙")),
                (Clipboard("下一节"), format!("{lead}下一节")),
                (Key(NamedKey::Enter), below.clone()),
                (Key(NamedKey::Backspace), String::new()),
                (Key(NamedKey::Delete), String::new()),
            ] {
                for delayed in [false, true] {
                    for frames in GAPS {
                        let (mut app, dir) = selected(&prefix, &suffix, trial);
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
                                "{trial:?} {action:?} {frames:?}"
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
                            assert!(
                                app.live_caret_source().unwrap() >= original.find("后文").unwrap()
                            );
                            assert!(app.selected_rule().is_none());
                            gap(&mut app, frames);
                            UP.apply(&mut app);
                            restored(&app);
                            settle(&mut app);
                            restored(&app);
                            assert_feedback(&app, &prefix);
                        }
                        Type("新").apply(&mut app);
                        assert_eq!(with_caret(&app), format!("{prefix}{lead}新|{suffix}"));
                        Type("字").apply(&mut app);
                        assert_eq!(with_caret(&app), format!("{prefix}{lead}新字|{suffix}"));
                        Redo.apply(&mut app);
                        assert_eq!(with_caret(&app), format!("{prefix}{lead}新字|{suffix}"));
                        Undo.apply(&mut app);
                        assert_eq!(with_caret(&app), format!("{prefix}{lead}新|{suffix}"));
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
}

#[test]
fn rule_revisit_preedit_cancel_and_undo_preserve_a_navigable_rule() {
    for trial in TRIALS {
        for frames in GAPS {
            let prefix = "前文\n\n";
            let (mut app, dir) = selected(prefix, "\n\n后文", trial);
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
}

#[test]
fn rule_revisit_manual_selection_and_other_documents_are_not_objects() {
    let prefix = "前文\n\n";
    let original = "前文\n\n---\n\n后文";
    let (mut app, dir) = selected(prefix, "\n\n后文", Trial::KeepBelow);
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
    app.preview.markdown.editing.revisit.as_mut().unwrap().trial = Some(Trial::KeepBelow);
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
    app.preview.markdown.editing.revisit.as_mut().unwrap().trial = Some(Trial::Replace);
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
    let (mut app, dir) = selected(prefix, "\n\n后文", Trial::KeepBelow);
    let original = doc_text(&app);
    let range = app.editor.active().unwrap().selection;
    for i in 0..33 {
        if i > 0 {
            put_caret(&mut app, "---", true);
            UP.apply(&mut app);
            DOWN.apply(&mut app);
        }
        assert_selected(&app, prefix);
        SEVEN.apply(&mut app);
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
    let (mut app, dir) = selected(prefix, "\n\n后文", Trial::KeepBelow);
    SEVEN.apply(&mut app);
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
    assert_eq!(with_caret(&app), "前文\n\n---\n\n新|\n\n7\n\n后文");
    Undo.apply(&mut app);
    assert_selected(&app, prefix);
    Undo.apply(&mut app);
    assert_selected(&app, prefix);
    assert_eq!(doc_text(&app), "前文\n\n---\n\n后文");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn rule_revisit_after_undo_when_the_intervening_edit_was_already_painted() {
    for trial in TRIALS {
        for action in [
            SEVEN,
            Clipboard("- 甲\n- 乙"),
            Key(NamedKey::Backspace),
            Key(NamedKey::Enter),
        ] {
            for (out, back, word) in [(DOWN, UP, "后文"), (UP, DOWN, "前文")] {
                let prefix = "序言\n\n前文\n\n";
                let (mut app, dir) = selected(prefix, "\n\n后文\n\n尾段", trial);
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
                    "{trial:?} {action:?} {out:?} {:?}",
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
}
