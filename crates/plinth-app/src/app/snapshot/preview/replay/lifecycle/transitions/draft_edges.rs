//! Cross-feature transitions with an independent expectation at each history edge.
use super::*;

fn shown(app: &App) -> String {
    app.preview
        .markdown
        .session
        .layout
        .as_ref()
        .unwrap()
        .full_text()
}

#[test]
fn d03_undoing_a_second_draft_matches_undoing_plain_text() {
    for eol in ["\n", "\r\n"] {
        let run = |second: &'static str| {
            let tail = format!("{eol}- {eol}- 后文");
            let (mut app, dir) =
                live_editing_doc("draft-second", &format!("- {tail}"), "- ", setup);
            Clipboard("[ ]").apply(&mut app);
            SPACE.apply(&mut app);
            settle(&mut app);
            let first = "- [ ] ";
            point(&app, &format!("{first}|{tail}"));
            let saved = stamp(&app);
            let pos = format!("{first}{eol}- ").chars().count();
            app.select(pos, pos);
            point(&app, &format!("{first}{eol}- |{eol}- 后文"));
            Clipboard(second).apply(&mut app);
            settle(&mut app);
            point(&app, &format!("{first}{eol}- {second}|{eol}- 后文"));
            assert_eq!(checks(&app), [false]);
            Undo.apply(&mut app);
            assert_eq!(stamp(&app).2, saved.2);
            assert_ne!(stamp(&app).1, saved.1);
            point(&app, &format!("{first}{eol}- |{eol}- 后文"));
            app.select(first.chars().count(), first.chars().count());
            settle(&mut app);
            point(&app, &format!("{first}|{tail}"));
            BACK.apply(&mut app);
            let after = with_caret(&app);
            assert_eq!(after, format!("- |{tail}"));
            Commit("甲").apply(&mut app);
            let typed = with_caret(&app);
            assert_eq!(typed, after.replace('|', "甲|"));
            Redo.apply(&mut app);
            point(&app, &typed);
            std::fs::remove_dir_all(dir).unwrap();
            (after, typed)
        };
        let plain = run("abc");
        let pending = run("[x]");
        assert_eq!(
            pending, plain,
            "same first task and history after undo, eol={eol:?}"
        );
    }
}

#[test]
fn d07_nested_pending_after_undo_survives_cancel_save_and_redo() {
    for eol in ["\n", "\r\n"] {
        let prefix = format!("> - [x] 旧项{eol}> - ");
        let tail = format!("{eol}> - 后文");
        let (mut app, dir) =
            live_editing_doc("draft-quoted", &format!("{prefix}{tail}"), &prefix, setup);
        app.config.markdown_auto_pair = Some(false);
        for action in [
            Character("[", KeyCode::BracketLeft),
            SPACE,
            Character("]", KeyCode::BracketRight),
        ] {
            action.apply(&mut app);
        }
        settle(&mut app);
        let pending = stamp(&app);
        point(&app, &format!("{prefix}[ ]|{tail}"));
        assert_eq!(checks(&app), [true]);
        SPACE.apply(&mut app);
        settle(&mut app);
        let confirmed = stamp(&app);
        assert_ne!(pending.2, confirmed.2);
        assert_eq!(checks(&app), [true, false]);
        Undo.apply(&mut app);
        assert_eq!(stamp(&app).2, pending.2);
        cancel(&mut app);
        app.save_active();
        app.wait_for_saves();
        settle(&mut app);
        point(&app, &format!("{prefix}[ ]|{tail}"));
        assert_eq!(checks(&app), [true]);
        let path = dir.join("LIVE.md");
        let saved = format!("{prefix}[ ]{tail}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), saved);
        // Reopening should match an independent file with identical bytes.
        // Saved bytes have no pending gesture. Both existing tasks are visible.
        let mut reopened = app_with(&path, false);
        setup(&mut reopened);
        reopened.set_preview_mode(PreviewMode::Preview);
        reopened.start_live_editing();
        let anchor = format!("{prefix}[ ]");
        put_caret(&mut reopened, &anchor, true);
        let (control, other) = live_editing_doc("draft-existing", &saved, &anchor, setup);
        assert_eq!(checks(&reopened), [true, false]);
        assert_eq!(checks(&reopened), checks(&control));
        assert_eq!(shown(&reopened), shown(&control));
        assert_eq!(doc_text(&reopened), saved);
        Redo.apply(&mut app);
        assert_eq!(stamp(&app).2, confirmed.2);
        point(&app, &format!("{prefix}[ ] |{tail}"));
        BACK.apply(&mut app);
        point(&app, &format!("{prefix}|{tail}"));
        Commit("续").apply(&mut app);
        point(&app, &format!("{prefix}续|{tail}"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), saved);
        std::fs::remove_dir_all(other).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn d04_unrelated_checkbox_keeps_the_same_heading_caret_and_draft() {
    for eol in ["\n", "\r\n"] {
        let prefix = format!("- [ ] 旧任务{eol}{eol}> > ");
        let tail = format!("{eol}{eol}后文");
        let (mut app, dir) =
            live_editing_doc("draft-in-place", &format!("{prefix}{tail}"), &prefix, setup);
        for action in [Character("#", KeyCode::Digit3), SPACE, Commit("标题")] {
            action.apply(&mut app);
        }
        settle(&mut app);
        let start = Some(prefix.len());
        assert_eq!(app.draft_heading_start(), start);
        let height = app.ime.cursor.unwrap().h;
        let rect = app
            .hits
            .markdown_links
            .iter()
            .find(|(_, hit)| matches!(hit, crate::app::hits::MarkdownHit::Task(_)))
            .unwrap()
            .0;
        let original = stamp(&app);
        click(&mut app, (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5));
        let changed = stamp(&app);
        assert_ne!(changed.2, original.2);
        let checked = prefix.replace("[ ]", "[x]");
        for (action, head, version) in [
            (None, &checked, changed.2),
            (Some(Undo), &prefix, original.2),
            (Some(Redo), &checked, changed.2),
        ] {
            if let Some(action) = action {
                action.apply(&mut app);
            }
            point(&app, &format!("{head}# 标题|{tail}"));
            assert_eq!(stamp(&app).2, version);
            assert_eq!(app.draft_heading_start(), start, "{action:?}");
            settle(&mut app);
            assert!(shown(&app).contains("# 标题"));
            assert_eq!(app.ime.cursor.unwrap().h, height);
        }
        cancel(&mut app);
        Commit("新").apply(&mut app);
        point(&app, &format!("{checked}# 标题新|{tail}"));
        settle(&mut app);
        DOWN.apply(&mut app);
        assert!(app.live_caret_source().unwrap() >= doc_text(&app).find("后文").unwrap());
        assert_eq!(app.draft_heading_start(), None);
        UP.apply(&mut app);
        let back = app.live_caret_source().unwrap();
        assert!((checked.len()..=checked.len() + "# 标题新".len()).contains(&back));
        assert_eq!(app.draft_heading_start(), None);
        assert_eq!(doc_text(&app), format!("{checked}# 标题新{tail}"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn d05_redo_preserves_single_line_paste_and_branch_imports_multiple_blocks() {
    for eol in ["\n", "\r\n"] {
        let prefix = format!("# 同名{eol}{eol}前文{eol}{eol}");
        let (mut app, dir) = live_editing_doc("draft-paste-branch", &prefix, &prefix, setup);
        Clipboard("# 同名").apply(&mut app);
        settle(&mut app);
        point(&app, &format!("{prefix}# 同名|"));
        let single = app.draft_heading_start();
        assert_eq!(single, Some(prefix.len()));
        let view = shown(&app);
        assert_eq!(view.matches("同名").count(), 2);
        assert_eq!(view.matches('#').count(), usize::from(single.is_some()));
        let height = app.ime.cursor.unwrap().h;
        let before = stamp(&app);
        Undo.apply(&mut app);
        point(&app, &format!("{prefix}|"));
        Redo.apply(&mut app);
        settle(&mut app);
        assert_eq!(stamp(&app).2, before.2);
        assert_eq!(app.draft_heading_start(), single);
        assert_eq!(shown(&app), view);
        assert_eq!(app.ime.cursor.unwrap().h, height);
        Undo.apply(&mut app);
        Clipboard("# 同名\n\n说明").apply(&mut app);
        let branch = stamp(&app);
        assert_ne!(branch.2, before.2);
        Redo.apply(&mut app);
        assert_eq!(stamp(&app), branch);
        point(&app, &format!("{prefix}# 同名{eol}{eol}说明|"));
        settle(&mut app);
        assert!(!shown(&app).contains('#'));
        UP.apply(&mut app);
        let at = app.live_caret_source().unwrap();
        assert!((prefix.len()..=prefix.len() + "# 同名".len()).contains(&at));
        assert_eq!(app.draft_heading_start(), None);
        cancel(&mut app);
        assert_eq!(stamp(&app), branch);
        settle(&mut app);
        assert!(!shown(&app).contains('#'));
        assert_eq!(doc_text(&app), format!("{prefix}# 同名{eol}{eol}说明"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn undoing_the_second_quote_restores_the_first_generated_gap() {
    for eol in ["\n", "\r\n"] {
        let head = "> 旧文";
        let tail = format!("{eol}{eol}> 新文{eol}{eol}尾段");
        let (mut app, dir) =
            live_editing_doc("draft-two-quotes", &format!("{head}{tail}"), head, setup);
        ENTER.apply(&mut app);
        let first = format!("{head}{eol}>{eol}> ");
        point(&app, &format!("{first}|{tail}"));
        let old = stamp(&app).2;
        let end = format!("{first}{eol}{eol}> 新文").chars().count();
        app.select(end, end);
        ENTER.apply(&mut app);
        point(
            &app,
            &format!("{first}{eol}{eol}> 新文{eol}>{eol}> |{eol}{eol}尾段"),
        );
        Undo.apply(&mut app);
        assert_eq!(stamp(&app).2, old);
        let pos = first.chars().count();
        app.select(pos, pos);
        ENTER.apply(&mut app);
        point(&app, &format!("{head}{eol}{eol}|{tail}"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn toggling_another_task_keeps_a_fresh_checkbox_retractable() {
    for (before, expected) in [("- [x] 旧项\n- ", "- [ ] 旧项\n- "), ("- ", "- ")] {
        let mut source = before.to_owned();
        source.push_str("\n- 尾段");
        let (mut app, dir) = live_editing_doc("draft-check", &source, before, setup);
        Clipboard("[ ]").apply(&mut app);
        SPACE.apply(&mut app);
        settle(&mut app);
        let rect = app
            .hits
            .markdown_links
            .iter()
            .find(|(_, hit)| matches!(hit, crate::app::hits::MarkdownHit::Task(_)))
            .unwrap()
            .0;
        click(&mut app, (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5));
        let other = before.contains("旧项");
        let mark = if other { "[ ]" } else { "[x]" };
        point(&app, &format!("{expected}{mark} |\n- 尾段"));
        BACK.apply(&mut app);
        let retained = if other { expected } else { "" };
        point(&app, &format!("{retained}|\n- 尾段"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
