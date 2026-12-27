//! D01, D02 and D12 are independent. Use the product defaults here.
use super::*;

fn plain(eol: &str) -> (App, PathBuf, String, String) {
    let prefix = format!("前文{eol}{eol}");
    let suffix = format!("{eol}{eol}后文");
    let (app, dir) = live_editing_doc(
        "md-rule-product",
        &format!("{prefix}{suffix}"),
        &prefix,
        |app| {
            app.window.focused = true;
            app.config.ui_animations = Some(false);
        },
    );
    (app, dir, prefix, suffix)
}

fn type_line(app: &mut App) {
    for _ in 0..3 {
        DASH.apply(app);
        settle(app);
    }
}

fn positions(app: &App) -> (f32, f32) {
    let layout = app.preview.markdown.session.layout.as_ref().unwrap();
    let (_, y, _) = layout.caret_point(doc_text(app).len()).unwrap();
    let rect = app.ime.cursor.unwrap();
    (rect.y + rect.h / 2., y)
}

#[test]
fn divider_draft_keeps_geometry_on_the_same_line_only() {
    for eol in ["\n", "\r\n"] {
        for frames in GAPS {
            let (mut app, dir, prefix, suffix) = plain(eol);
            type_line(&mut app);
            let before = positions(&app);
            let history = app.editor.active().unwrap().history.version();
            for (step, expected) in [
                (Key(NamedKey::ArrowLeft), "--|-"),
                (Key(NamedKey::ArrowRight), "---|"),
                (DASH, "----|"),
                (Key(NamedKey::Backspace), "---|"),
            ] {
                step.apply(&mut app);
                assert_eq!(with_caret(&app), format!("{prefix}{expected}{suffix}"));
                if expected == "--|-" {
                    gap(&mut app, frames);
                } else {
                    assert_live_settled(&mut app);
                }
                if matches!(step, Key(NamedKey::ArrowLeft | NamedKey::ArrowRight)) {
                    assert_eq!(app.editor.active().unwrap().history.version(), history);
                }
                let after = positions(&app);
                assert!(
                    (before.0 - after.0).abs() < 2. && (before.1 - after.1).abs() < 1.,
                    "{step:?} {frames:?} {before:?} -> {after:?}"
                );
                assert!(app.preview.markdown.editing.typed_rule.is_some());
            }
            DOWN.apply(&mut app);
            assert!(app.preview.markdown.editing.typed_rule.is_none());
            gap(&mut app, frames);
            UP.apply(&mut app);
            assert_selected(&app, &prefix);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn divider_selection_is_editable_without_test_switches() {
    for eol in ["\n", "\r\n"] {
        for frames in GAPS {
            let (mut app, dir, prefix, suffix) = plain(eol);
            type_line(&mut app);
            DOWN.apply(&mut app);
            gap(&mut app, frames);
            UP.apply(&mut app);
            assert_selected(&app, &prefix);
            gap(&mut app, frames);
            Character("7", KeyCode::Digit7).apply(&mut app);
            assert_eq!(with_caret(&app), format!("{prefix}7|{suffix}"));
            Undo.apply(&mut app);
            assert_selected(&app, &prefix);
            Key(NamedKey::Escape).apply(&mut app);
            assert!(app.selected_rule().is_none());
            assert_eq!(with_caret(&app), format!("{prefix}---|{suffix}"));
            DASH.apply(&mut app);
            assert_eq!(with_caret(&app), format!("{prefix}----|{suffix}"));
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn divider_copy_cut_and_failure_use_the_same_verified_marker_range() {
    for eol in ["\n", "\r\n"] {
        for marker in ["---", "  ***", " ___"] {
            let prefix = format!("前文{eol}{eol}");
            let suffix = format!("{eol}{eol}后文");
            let full = format!("{prefix}{marker}{suffix}");
            let (mut app, dir) =
                live_editing_doc("md-rule-cut", &full, &format!("{prefix}{marker}"), setup);
            DOWN.apply(&mut app);
            UP.apply(&mut app);
            let expected = Some(prefix.len()..prefix.len() + marker.len());
            assert_eq!(app.selected_rule(), expected);
            let history = app.editor.active().unwrap().history.version();
            app.copy(false);
            assert_eq!(app.clipboard.copied.as_deref(), Some(marker));
            assert_eq!(doc_text(&app), full);
            assert!(!app.clipboard.holds_line(marker));
            assert!(app.set_clipboard("先前".into(), true));
            app.clipboard.unavailable = true;
            app.copy(true);
            assert_eq!(app.clipboard.copied.as_deref(), Some("先前"));
            assert_eq!(app.selected_rule(), expected);
            assert_eq!(doc_text(&app), full);
            assert_eq!(app.editor.active().unwrap().history.version(), history);
            app.clipboard.unavailable = false;
            app.copy(true);
            assert_eq!(app.clipboard.copied.as_deref(), Some(marker));
            assert_eq!(with_caret(&app), format!("{prefix}|{suffix}"));
            Undo.apply(&mut app);
            assert_eq!(doc_text(&app), full);
            assert_eq!(app.selected_rule(), expected);
            app.run(plinth_editor::Command::Backspace { word: true });
            assert_eq!(with_caret(&app), format!("{prefix}|{suffix}"));
            Undo.apply(&mut app);
            assert_eq!(app.selected_rule(), expected);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn divider_ime_paints_the_candidate_anchor_and_commits_once() {
    for eol in ["\n", "\r\n"] {
        let (mut app, dir, prefix, suffix) = plain(eol);
        type_line(&mut app);
        DOWN.apply(&mut app);
        UP.apply(&mut app);
        assert_live_settled(&mut app);
        assert_selected(&app, &prefix);
        let version = app.editor.active().unwrap().history.version();
        let mut positions = vec![];
        for text in ["p", "pinyin"] {
            app.on_ime(Ime::Preedit(text.into(), Some((text.len(), text.len()))));
            assert_live_settled(&mut app);
            let rect = app.ime.cursor.expect("candidate anchor");
            assert!(rect.h > 0.);
            positions.push(rect);
            assert_eq!(doc_text(&app), format!("{prefix}---{suffix}"));
            assert_eq!(app.editor.active().unwrap().history.version(), version);
            assert_selected(&app, &prefix);
        }
        assert!(positions[1].x > positions[0].x + 2., "{positions:?}");
        assert!(
            (positions[1].y - positions[0].y).abs() < 1.,
            "{positions:?}"
        );
        app.on_ime(Ime::Preedit(String::new(), None));
        assert_live_settled(&mut app);
        assert_selected(&app, &prefix);
        assert_feedback(&app, &prefix);
        Commit("拼音").apply(&mut app);
        assert_eq!(with_caret(&app), format!("{prefix}拼音|{suffix}"));
        Undo.apply(&mut app);
        assert_selected(&app, &prefix);
        assert_eq!(app.editor.active().unwrap().history.version(), version);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn spaces_inside_a_handwritten_divider_hold_the_row_and_preserve_the_bytes() {
    let space = Character(" ", KeyCode::Space);
    for eol in ["\n", "\r\n"] {
        for frames in GAPS {
            let (mut app, dir, prefix, suffix) = plain(eol);
            type_line(&mut app);
            let base = positions(&app);
            for (step, expected) in [
                (space, "--- |"),
                (Key(NamedKey::ArrowLeft), "---| "),
                (Key(NamedKey::ArrowLeft), "--|- "),
                (space, "-- |- "),
                (Key(NamedKey::ArrowLeft), "--| - "),
                (Key(NamedKey::Delete), "--|- "),
                (Key(NamedKey::ArrowRight), "---| "),
                (DASH, "----| "),
            ] {
                step.apply(&mut app);
                assert_eq!(with_caret(&app), format!("{prefix}{expected}{suffix}"));
                gap(&mut app, frames);
                if matches!(step, Character(..) | Key(NamedKey::Delete)) {
                    assert_live_settled(&mut app);
                    let actual = positions(&app);
                    assert!(
                        (base.0 - actual.0).abs() < 2. && (base.1 - actual.1).abs() < 1.,
                        "{step:?} {expected} {base:?} -> {actual:?}"
                    );
                    assert!(app.preview.markdown.editing.typed_rule.is_some());
                }
            }
            DOWN.apply(&mut app);
            gap(&mut app, frames);
            UP.apply(&mut app);
            assert_eq!(app.selected_rule(), Some(prefix.len()..prefix.len() + 5));
            assert_eq!(doc_text(&app), format!("{prefix}---- {suffix}"));
            Type("7").apply(&mut app);
            assert_eq!(with_caret(&app), format!("{prefix}7|{suffix}"));
            Undo.apply(&mut app);
            assert_eq!(app.selected_rule(), Some(prefix.len()..prefix.len() + 5));
            assert_eq!(doc_text(&app), format!("{prefix}---- {suffix}"));
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn a_negative_number_and_mixed_delimiters_have_no_divider_draft() {
    for source in [
        "甲乙", "x -", "0", "__", "    --", "    1234", "- 列表", "正文**",
    ] {
        let prefix = format!("前文\n\n{source}");
        let (mut app, dir) = live_editing_doc(
            "md-rule-negative",
            &format!("{prefix}\n\n后文"),
            &prefix,
            setup,
        );
        DASH.apply(&mut app);
        assert_eq!(with_caret(&app), format!("{prefix}-|\n\n后文"));
        assert!(
            app.preview.markdown.editing.typed_rule.is_none(),
            "{source}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn a_second_pasted_divider_does_not_inherit_the_first_lines_handwriting() {
    for eol in ["\n", "\r\n"] {
        let (mut app, dir, prefix, suffix) = plain(eol);
        type_line(&mut app);
        assert!(app.preview.markdown.editing.typed_rule.is_some());
        Paste("\n\n---").apply(&mut app);
        assert_eq!(
            with_caret(&app),
            format!("{prefix}---{eol}{eol}---|{suffix}")
        );
        assert!(app.preview.markdown.editing.typed_rule.is_none());
        assert_live_settled(&mut app);
        DOWN.apply(&mut app);
        UP.apply(&mut app);
        let start = prefix.len() + 3 + eol.len() * 2;
        assert_eq!(app.selected_rule(), Some(start..start + 3));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
