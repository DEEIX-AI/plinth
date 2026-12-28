//! The same source can have different editing histories.
use super::*;
use plinth_typeset::Item;
use winit::keyboard::KeyCode;

const ENTER: Action = Key(NamedKey::Enter);
const BACK: Action = Key(NamedKey::Backspace);
const DOWN: Action = Key(NamedKey::ArrowDown);
const UP: Action = Key(NamedKey::ArrowUp);
const SPACE: Action = Character(" ", KeyCode::Space);

fn setup(app: &mut App) {
    app.window.focused = true;
    app.config.ui_animations = Some(false);
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
}

fn stamp(app: &App) -> (plinth_editor::DocumentId, u64, u64) {
    let d = app.editor.active().unwrap();
    (d.id, d.revision, d.history.version())
}

fn point(app: &App, expected: &str) {
    assert!(app.editor.active().unwrap().selection.is_empty());
    assert_eq!(with_caret(app), expected);
}

fn cancel(app: &mut App) {
    let before = stamp(app);
    let selection = app.editor.active().unwrap().selection;
    let text = doc_text(app);
    app.on_ime(Ime::Preedit("pin".into(), Some((3, 3))));
    paint_once(app);
    assert_eq!(app.preedit_at(crate::app::Focus::Editor), "pin");
    ENTER.apply(app);
    BACK.apply(app);
    app.on_ime(Ime::Preedit(String::new(), None));
    assert_eq!(before, stamp(app));
    assert_eq!(app.editor.active().unwrap().selection, selection);
    assert_eq!(doc_text(app), text);
}

fn checks(app: &App) -> Vec<bool> {
    app.preview
        .markdown
        .session
        .layout
        .as_ref()
        .unwrap()
        .iter_blocks()
        .flat_map(|(_, _, block)| block.items())
        .filter_map(|item| match item {
            Item::Check { checked, .. } => Some(*checked),
            _ => None,
        })
        .collect()
}

#[test]
fn d03_new_and_existing_tasks_have_different_revisit_backspace_targets() {
    for eol in ["\n", "\r\n"] {
        let tail = format!("{eol}- 后文");
        for existing in [false, true] {
            for frames in 0..3 {
                let anchor = if existing { "- [ ] " } else { "- " };
                let (mut app, dir) =
                    live_editing_doc("audit-d03", &format!("{anchor}{tail}"), anchor, setup);
                if !existing {
                    Clipboard("[ ]").apply(&mut app);
                    SPACE.apply(&mut app);
                }
                settle(&mut app);
                point(&app, &format!("- [ ] |{tail}"));
                assert_eq!(checks(&app), [false]);
                let before = stamp(&app);
                DOWN.apply(&mut app);
                let start = "- [ ] ".len() + eol.len();
                assert!((start..=doc_text(&app).len()).contains(&app.live_caret_source().unwrap()));
                assert!(app.editor.active().unwrap().selection.is_empty());
                match frames {
                    0 => (),
                    1 => paint_once(&mut app),
                    _ => settle(&mut app),
                }
                UP.apply(&mut app);
                point(&app, &format!("- [ ] |{tail}"));
                assert_eq!(stamp(&app), before);
                BACK.apply(&mut app);
                let retained = if existing { "" } else { "- " };
                point(&app, &format!("{retained}|{tail}"));
                Character("7", KeyCode::Digit7).apply(&mut app);
                settle(&mut app);
                point(&app, &format!("{retained}7|{tail}"));
                assert!(checks(&app).is_empty());
                std::fs::remove_dir_all(dir).unwrap();
            }
        }
    }
}

/// 同样是从磁盘打开的空任务，前面有可接收说明的项时，退格先进入它的内容列。
/// 前面还隔着子项时，第二次退格不能把父项的空段交给那个子项。
#[test]
fn d03_backspacing_a_saved_task_in_a_list_uses_the_previous_content_column() {
    for (above, empty, gap, after, renumbered, can_join) in [
        ("- 准备", "- [ ] ", "\n  ", "- 收尾", "- 收尾", true),
        (
            "> - 准备",
            "> - [ ] ",
            ">\n>   ",
            "> - 收尾",
            "> - 收尾",
            true,
        ),
        (
            "- 父\n  - 准备",
            "  - [ ] ",
            "\n    ",
            "  - 收尾",
            "  - 收尾",
            true,
        ),
        ("- 父", "  - [ ] ", "\n  ", "- 收尾", "- 收尾", true),
        (
            "> 9. 准备",
            "> 10. [ ] ",
            ">\n>    ",
            "> 11. 收尾",
            "> 10. 收尾",
            true,
        ),
        (
            "- 准备\n  - 子",
            "- [ ] ",
            "\n  ",
            "- 收尾",
            "- 收尾",
            false,
        ),
    ] {
        for eol in ["\n", "\r\n"] {
            let lines = |text: String| text.replace('\n', eol);
            let initial = lines(format!("{above}\n{empty}|\n{after}"));
            let note = initial.replace('|', "");
            let paragraph = lines(format!("{above}\n{gap}|\n{renumbered}"));
            let typed = paragraph.replace('|', "7|");
            let last = if can_join {
                lines(format!("{above}|\n{renumbered}"))
            } else {
                paragraph.clone()
            };
            let trace = compare(
                &note,
                &note,
                initial.split_once('|').unwrap().0,
                &[BACK, Type("7"), Undo, Undo, Redo, BACK],
            );
            for (i, expected) in [&paragraph, &typed, &paragraph, &initial, &paragraph, &last]
                .into_iter()
                .enumerate()
            {
                check_state(&trace.states[i], expected, &note);
            }
        }
    }
}

#[test]
fn d03_identical_bytes_on_a_new_branch_do_not_inherit_confirmation() {
    for eol in ["\n", "\r\n"] {
        for branch in [false, true] {
            let tail = format!("{eol}- 后文");
            let (mut app, dir) =
                live_editing_doc("audit-task-history", &format!("- {tail}"), "- ", setup);
            Clipboard("[ ]").apply(&mut app);
            let pending = stamp(&app).2;
            cancel(&mut app);
            SPACE.apply(&mut app);
            let confirmed = stamp(&app).2;
            assert_ne!(pending, confirmed);
            Undo.apply(&mut app);
            assert_eq!(stamp(&app).2, pending);
            point(&app, &format!("- [ ]|{tail}"));
            settle(&mut app);
            assert!(checks(&app).is_empty());
            if branch {
                Undo.apply(&mut app);
                point(&app, &format!("- |{tail}"));
                Clipboard("[ ] ").apply(&mut app);
                let replacement = stamp(&app);
                assert_ne!(replacement.2, confirmed);
                Redo.apply(&mut app);
                assert_eq!(stamp(&app), replacement);
            } else {
                Redo.apply(&mut app);
                assert_eq!(stamp(&app).2, confirmed);
            }
            settle(&mut app);
            point(&app, &format!("- [ ] |{tail}"));
            assert_eq!(checks(&app), [false]);
            BACK.apply(&mut app);
            let prefix = if branch { "" } else { "- " };
            point(&app, &format!("{prefix}|{tail}"));
            Commit("字").apply(&mut app);
            point(&app, &format!("{prefix}字|{tail}"));
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn d04_confirm_only_when_collapsed_outside_the_logical_line() {
    for eol in ["\n", "\r\n"] {
        for extend in [false, true] {
            let prefix = format!("前文{eol}{eol}");
            let (mut app, dir) = live_editing_doc("audit-heading", &prefix, &prefix, setup);
            Paste("## 标题").apply(&mut app);
            settle(&mut app);
            cancel(&mut app);
            let before = stamp(&app);
            let start = Some(prefix.len());
            assert_eq!(app.draft_heading_start(), start);
            if extend {
                app.pointer.modifiers = ModifiersState::SHIFT;
            }
            UP.apply(&mut app);
            app.pointer.modifiers = ModifiersState::empty();
            let selection = app.editor.active().unwrap().selection;
            assert!(selection.head <= "前文".chars().count());
            assert_eq!(selection.is_empty(), !extend);
            if extend {
                assert_eq!(selection.anchor, format!("{prefix}## 标题").chars().count());
                assert_eq!(app.draft_heading_start(), start);
                Key(NamedKey::ArrowLeft).apply(&mut app);
                assert!(app.editor.active().unwrap().selection.is_empty());
                assert!(app.live_caret_source().unwrap() <= "前文".len());
            }
            // No frame is allowed to perform the confirmation for this assertion.
            assert_eq!(app.draft_heading_start(), None);
            DOWN.apply(&mut app);
            assert!(app.live_caret_source().unwrap() >= prefix.len());
            assert_eq!(app.draft_heading_start(), None);
            assert_eq!(stamp(&app), before);
            assert_eq!(doc_text(&app), format!("{prefix}## 标题"));
            settle(&mut app);
            assert!(
                !app.preview
                    .markdown
                    .session
                    .layout
                    .as_ref()
                    .unwrap()
                    .full_text()
                    .contains('#')
            );
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn d04_undo_split_restores_draft_but_branch_discards_old_redo() {
    for eol in ["\n", "\r\n"] {
        let prefix = format!("前文{eol}{eol}");
        let (mut app, dir) = live_editing_doc("audit-heading-undo", &prefix, &prefix, setup);
        Paste("# 12").apply(&mut app);
        settle(&mut app);
        Key(NamedKey::ArrowLeft).apply(&mut app);
        point(&app, &format!("{prefix}# 1|2"));
        let version = stamp(&app).2;
        ENTER.apply(&mut app);
        point(&app, &format!("{prefix}# 1{eol}{eol}|2"));
        assert_eq!(app.draft_heading_start(), None);
        Undo.apply(&mut app);
        assert_eq!(stamp(&app).2, version);
        assert_eq!(app.draft_heading_start(), Some(prefix.len()));
        Redo.apply(&mut app);
        assert_eq!(app.draft_heading_start(), None);
        Undo.apply(&mut app);
        cancel(&mut app);
        Commit("新").apply(&mut app);
        let branched = stamp(&app);
        Redo.apply(&mut app);
        assert_eq!(stamp(&app), branched);
        assert_eq!(app.draft_heading_start(), Some(prefix.len()));
        point(&app, &format!("{prefix}# 1新|2"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn quote_gap_reuse_requires_the_generated_history_version() {
    for eol in ["\n", "\r\n"] {
        let head = "> 旧文";
        let gap = format!("{eol}>{eol}> ");
        let tail = format!("{eol}{eol}尾段");
        for generated in [false, true] {
            let (mut app, dir) =
                live_editing_doc("audit-quote", &format!("{head}{tail}"), head, setup);
            ENTER.apply(&mut app);
            point(&app, &format!("{head}{gap}|{tail}"));
            let generated_version = stamp(&app).2;
            Undo.apply(&mut app);
            point(&app, &format!("{head}|{tail}"));
            if generated {
                Redo.apply(&mut app);
                assert_eq!(stamp(&app).2, generated_version);
            } else {
                // Bypass contextual clipboard rewriting only for the control.
                app.run(plinth_editor::Command::Paste(gap.clone()));
                assert_ne!(stamp(&app).2, generated_version);
                let branch = stamp(&app);
                Redo.apply(&mut app);
                assert_eq!(stamp(&app), branch);
            }
            point(&app, &format!("{head}{gap}|{tail}"));
            cancel(&mut app);
            ENTER.apply(&mut app);
            let preserved = if generated {
                String::new()
            } else {
                format!(">{eol}")
            };
            point(&app, &format!("{head}{eol}{preserved}{eol}|{tail}"));
            Commit("新").apply(&mut app);
            settle(&mut app);
            point(&app, &format!("{head}{eol}{preserved}{eol}新|{tail}"));
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

fn can_reverse_tab(app: &App) -> bool {
    let doc = app.editor.active().unwrap();
    app.preview
        .markdown
        .session
        .live
        .nested_empty_outdent(doc.id, doc.revision, doc.selection)
        .is_some()
}

#[test]
fn list_empty_tab_inverse_follows_the_restored_history_position() {
    for eol in ["\n", "\r\n"] {
        for redo in [false, true] {
            let src = format!("- 丙{eol}- 丁");
            let (mut app, dir) = live_editing_doc("audit-list", &src, "丙", setup);
            ENTER.apply(&mut app);
            point(&app, &format!("- 丙{eol}- |{eol}- 丁"));
            Key(NamedKey::Tab).apply(&mut app);
            settle(&mut app);
            let nested = with_caret(&app);
            let after = stamp(&app);
            assert!(can_reverse_tab(&app));
            cancel(&mut app);
            assert!(can_reverse_tab(&app));
            if redo {
                Undo.apply(&mut app);
                point(&app, &format!("- 丙{eol}- |{eol}- 丁"));
                Redo.apply(&mut app);
                point(&app, &nested);
                assert_eq!(stamp(&app).2, after.2);
                assert_ne!(stamp(&app).1, after.1);
                assert!(can_reverse_tab(&app));
            }
            Outdent.apply(&mut app);
            point(&app, &format!("- 丙{eol}- |{eol}- 丁"));
            Commit("新").apply(&mut app);
            point(&app, &format!("- 丙{eol}- 新|{eol}- 丁"));
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn d10_focus_flag_and_redraw_preserve_active_drafts() {
    // Models the drawing side of WindowEvent::Focused only. No OS window.
    for eol in ["\n", "\r\n"] {
        for task in [false, true] {
            let tail = format!("{eol}{eol}尾段");
            let prefix = if task { "- " } else { "" };
            let (mut app, dir) =
                live_editing_doc("audit-focus", &format!("{prefix}{tail}"), prefix, setup);
            if task {
                Paste("[ ]").apply(&mut app);
                SPACE.apply(&mut app);
            } else {
                Paste("# 标题").apply(&mut app);
                assert_eq!(app.draft_heading_start(), Some(0));
            }
            let before = stamp(&app);
            let initial = with_caret(&app);
            for focused in [false, true] {
                app.window.focused = focused;
                paint_once(&mut app);
                point(&app, &initial);
                assert_eq!(stamp(&app), before);
            }
            if task {
                BACK.apply(&mut app);
                point(&app, &format!("- |{tail}"));
            } else {
                assert_eq!(app.draft_heading_start(), Some(0));
                Commit("新").apply(&mut app);
                point(&app, &format!("# 标题新|{tail}"));
                assert_eq!(app.draft_heading_start(), Some(0));
            }
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn d10_new_note_and_return_cannot_borrow_an_old_task_shortcut() {
    for eol in ["\n", "\r\n"] {
        let tail = format!("{eol}- 后文");
        let (mut app, dir) = live_editing_doc("audit-note", &format!("- {tail}"), "- ", setup);
        Clipboard("[ ]").apply(&mut app);
        SPACE.apply(&mut app);
        settle(&mut app);
        let original = stamp(&app);
        let source = doc_text(&app);
        app.new_file_with_text(&source);
        app.set_preview_mode(PreviewMode::Preview);
        app.start_live_editing();
        put_caret(&mut app, "- [ ] ", true);
        assert_ne!(stamp(&app).0, original.0);
        // New documents normalize inserted newlines to their own line ending.
        let new_tail = format!(
            "{}- 后文",
            app.editor.active().unwrap().line_ending.as_str()
        );
        point(&app, &format!("- [ ] |{new_tail}"));
        BACK.apply(&mut app);
        point(&app, &format!("|{new_tail}"));
        app.activate_tab(app.editor.index_of(original.0).unwrap());
        settle(&mut app);
        assert_eq!(stamp(&app), original);
        point(&app, &format!("- [ ] |{tail}"));
        BACK.apply(&mut app);
        point(&app, &format!("|{tail}"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn list_empty_tab_inverse_is_gone_after_vertical_departure() {
    for eol in ["\n", "\r\n"] {
        let src = format!("- 丙{eol}- 丁");
        let (mut app, dir) = live_editing_doc("audit-empty-leave", &src, "丙", setup);
        ENTER.apply(&mut app);
        Key(NamedKey::Tab).apply(&mut app);
        settle(&mut app);
        let before = stamp(&app);
        let nested = doc_text(&app);
        let saved = app.editor.active().unwrap().selection;
        assert!(can_reverse_tab(&app));
        DOWN.apply(&mut app);
        assert!(app.live_caret_source().unwrap() >= nested.find("- 丁").unwrap());
        assert_eq!(stamp(&app), before);
        // Query with the original selection so a mere caret mismatch cannot pass.
        assert!(
            app.preview
                .markdown
                .session
                .live
                .nested_empty_outdent(before.0, before.1, saved)
                .is_none()
        );
        assert_eq!(doc_text(&app), nested);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

mod boundaries;
mod draft_edges;

#[test]
fn replay_distinguishes_a_pending_task_from_its_confirmation_and_redo() {
    let trace = compare(
        "任务的编辑经历",
        "- \n- 后文",
        "- ",
        &[Clipboard("[ ]"), SPACE, Undo, Redo],
    );
    for (i, phase) in [
        (0, "任务待确认"),
        (1, "任务已确认"),
        (2, "任务待确认"),
        (3, "任务已确认"),
    ] {
        let visible = trace.evidence[i].to_string();
        assert!(visible.contains(phase), "第 {i} 步，{visible}");
        assert_eq!(visible.contains("任务可退回普通项"), matches!(i, 1 | 3));
    }
    assert_eq!(trace.states[0], trace.states[2]);
    assert_eq!(trace.states[1], trace.states[3]);
    assert_ne!(trace.evidence[0], trace.evidence[2]);
    assert_ne!(trace.evidence[1], trace.evidence[3]);
    let loaded = compare("已有任务", "- [ ] \n- 后文", "- [ ] ", &[]);
    assert_eq!(trace.states[1].text, loaded.states[0].text);
    assert_eq!(trace.states[1].selection, loaded.states[0].selection);
    assert!(!loaded.evidence[0].to_string().contains("任务已确认"));
    assert!(!loaded.evidence[0].to_string().contains("任务可退回普通项"));
    let left = compare(
        "离开刚确认的任务",
        "- \n- 后文",
        "- ",
        &[Clipboard("[ ]"), SPACE, DOWN],
    );
    let after_move = left.evidence[2].to_string();
    assert!(after_move.contains("任务已确认"));
    assert!(!after_move.contains("任务可退回普通项"));
}
