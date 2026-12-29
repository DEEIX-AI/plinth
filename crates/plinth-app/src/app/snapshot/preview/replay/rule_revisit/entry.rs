//! Object entry is visible on the first visit. Text gestures remain textual.
use super::super::pointer::{point, rule_pixel};
use super::*;

#[test]
fn saved_divider_is_visible_on_first_arrow_or_click_and_reopens_for_editing() {
    for eol in ENDINGS {
        let prefix = format!("前文{eol}{eol}");
        let suffix = format!("{eol}{eol}后文");
        for marker in ["---", "***", "___", "  - - - ", "----"] {
            let text = format!("{prefix}{marker}{suffix}");
            for x in [None, Some(0.2), Some(0.8)] {
                let (mut app, _dir) = open_case("md-rule-entry", &text, &text, focused_editor);
                let v = app.replay_doc().history.version();
                let ink = format!(
                    "{prefix}{}",
                    &marker[..marker.len() - marker.trim_start().len()]
                );
                let pt = rule_pixel(&app, ink.len(), 0.2);
                if let Some(frac) = x {
                    let at = rule_pixel(&app, ink.len(), frac);
                    point(&mut app, at, 1);
                } else {
                    UP.apply(&mut app);
                }
                let range = prefix.len()..prefix.len() + marker.len();
                assert_eq!(
                    app.selected_rule(),
                    Some(range.clone()),
                    "{x:?} {marker:?} {:?}",
                    with_caret(&app)
                );
                settle(&mut app);
                assert_eq!(app.selected_rule(), Some(range));
                assert_feedback(&app, &ink);
                point(&mut app, pt, 2);
                assert!(app.selected_rule().is_none());
                assert_eq!(with_caret(&app), format!("{prefix}{marker}|{suffix}"));
                assert_eq!(app.replay_doc().history.version(), v);
                Character("7", KeyCode::Digit7).apply(&mut app);
                assert_eq!(with_caret(&app), format!("{prefix}{marker}7|{suffix}"));
                Undo.apply(&mut app);
                assert_eq!(doc_text(&app), text);
                assert!(app.selected_rule().is_none());
            }
        }
    }
}

#[test]
fn shift_click_and_click_inside_handwriting_are_text_gestures() {
    let prefix = "前文\n\n";
    let (mut app, _dir) = open_case("md-rule-mod", "前文\n\n\n\n后文", prefix, focused_editor);
    for _ in 0..3 {
        DASH.apply(&mut app);
        settle(&mut app);
    }
    click_at(&mut app, prefix.len() + 1);
    assert_eq!(with_caret(&app), "前文\n\n-|--\n\n后文");
    assert!(app.selected_rule().is_none());
    DOWN.apply(&mut app);
    settle(&mut app);
    let anchor = app.replay_doc().selection.head;
    let pt = rule_pixel(&app, prefix.len(), 0.5);
    app.pointer.modifiers = ModifiersState::SHIFT;
    point(&mut app, pt, 1);
    app.pointer.modifiers = ModifiersState::empty();
    let sel = app.replay_doc().selection;
    assert_eq!(sel.anchor, anchor);
    assert!(sel.head < anchor);
    assert!(app.selected_rule().is_none());
}

#[test]
fn handwritten_variants_can_return_even_with_a_busy_parser() {
    for eol in ENDINGS {
        let prefix = format!("# 标题{eol}{eol}");
        let suffix = format!("{eol}{eol}后文");
        for (mark, count) in [("-", 3), ("-", 5), ("*", 3), ("_", 3)] {
            for frames in GAPS {
                let (mut app, _dir) = open_case(
                    "md-rule-variants",
                    &format!("{prefix}{suffix}"),
                    &prefix,
                    focused_editor,
                );
                app.preview.markdown.background_only = true;
                let held = app.preview.markdown.session.parsed.clone().unwrap();
                for _ in 0..count {
                    Type(mark).apply(&mut app);
                    app.advance_markdown();
                }
                let marker = mark.repeat(count);
                assert_eq!(doc_text(&app), format!("{prefix}{marker}{suffix}"));
                LEFT.apply(&mut app);
                DOWN.apply(&mut app);
                gap(&mut app, frames);
                UP.apply(&mut app);
                assert_eq!(
                    app.selected_rule(),
                    Some(prefix.len()..prefix.len() + marker.len()),
                    "{marker} {frames:?} {:?}",
                    with_caret(&app)
                );
                paint_once(&mut app);
                assert_feedback(&app, &prefix);
                drop(held);
                settle(&mut app);
                assert_feedback(&app, &prefix);
                Character("7", KeyCode::Digit7).apply(&mut app);
                assert_eq!(with_caret(&app), format!("{prefix}7|{suffix}"));
            }
        }
    }
}

#[test]
fn editing_above_a_saved_divider_keeps_the_first_arrow_and_click_consistent() {
    neighbor_entry(true);
}

#[test]
fn editing_below_a_saved_divider_keeps_the_first_arrow_and_click_consistent() {
    neighbor_entry(false);
}

fn neighbor_entry(above: bool) {
    for eol in ENDINGS {
        let text = format!("前文{eol}{eol}---{eol}{eol}后文");
        for click in [false, true] {
            for frames in GAPS {
                let anchor = if above { "前文" } else { &text };
                let (mut app, _dir) =
                    open_case("md-rule-other-edit", &text, anchor, focused_editor);
                app.preview.markdown.background_only = true;
                let held = app.preview.markdown.session.parsed.clone().unwrap();
                let pt = rule_pixel(&app, text.find("---").unwrap(), 0.25);
                Type("新").apply(&mut app);
                let expected = if above {
                    text.replace("前文", "前文新")
                } else {
                    text.replace("后文", "后文新")
                };
                assert_eq!(doc_text(&app), expected);
                let changed = app.replay_doc().history.version();
                gap(&mut app, frames);
                if click {
                    point(&mut app, pt, 1);
                } else if above {
                    DOWN.apply(&mut app);
                } else {
                    UP.apply(&mut app);
                }
                let start = expected.find("---").unwrap();
                assert_eq!(
                    app.selected_rule(),
                    Some(start..start + 3),
                    "above={above} click={click} frame={frames:?} {eol:?} {:?}",
                    with_caret(&app)
                );
                assert_eq!(app.replay_doc().history.version(), changed);
                paint_once(&mut app);
                let displayed = if app.parse_is_current() {
                    &expected
                } else {
                    &text
                };
                assert_feedback(&app, &displayed[..displayed.find("---").unwrap()]);
                if !click {
                    settle(&mut app);
                    assert_feedback(&app, &expected[..start]);
                }
                Type("改").apply(&mut app);
                assert_eq!(doc_text(&app), expected.replace("---", "改"));
                Undo.apply(&mut app);
                assert_eq!(doc_text(&app), expected);
                assert_selected(&app, &expected[..start]);
                drop(held);
                settle(&mut app);
                assert_feedback(&app, &expected[..start]);
            }
        }
    }
}

#[test]
fn removing_a_blank_row_never_selects_the_setext_underline_from_an_old_frame() {
    for eol in ENDINGS {
        let text = format!("标题{eol}{eol}---{eol}{eol}后文");
        let expected = format!("标题{eol}---{eol}{eol}后文");
        for action in GAPS {
            let (mut app, _dir) = open_case("md-rule-setext", &text, "标题", focused_editor);
            app.preview.markdown.background_only = true;
            let held = app.preview.markdown.session.parsed.clone().unwrap();
            let pt = rule_pixel(&app, text.find("---").unwrap(), 0.5);
            let doc = app.editor.active_mut().unwrap();
            let mut edit = doc.literal_replacement(2..2 + eol.len(), "").unwrap();
            edit.after = doc.selection;
            doc.apply(edit);
            app.advance_markdown();
            let v = app.replay_doc().history.version();
            gap(&mut app, action);
            point(&mut app, pt, 1);
            assert!(app.selected_rule().is_none(), "{eol:?} {action:?}");
            assert_eq!(doc_text(&app), expected);
            assert_eq!(app.replay_doc().history.version(), v);
            drop(held);
            settle(&mut app);
            assert!(app.selected_rule().is_none());
            assert_parsed_matches_full(&app);
        }
    }
}

#[test]
fn a_whole_rule_target_confirms_the_nonempty_heading_above_it() {
    for eol in ENDINGS {
        for mouse in [false, true] {
            let text = format!("{eol}{eol}---{eol}{eol}后文");
            let (mut app, _dir) = open_case("md-heading-rule", &text, "", focused_editor);
            Clipboard("# 题").apply(&mut app);
            assert_live_settled(&mut app);
            assert_eq!(app.draft_heading_start(), Some(0));
            let prefix = format!("# 题{eol}{eol}");
            if mouse {
                let pt = rule_pixel(&app, prefix.len(), 0.5);
                point(&mut app, pt, 1);
            } else {
                Key(NamedKey::ArrowDown).apply(&mut app);
            }
            assert_selected(&app, &prefix);
            assert_eq!(app.draft_heading_start(), None, "mouse={mouse}");
            assert_live_settled(&mut app);
            assert_feedback(&app, &prefix);
            assert!(
                !app.preview
                    .markdown
                    .session
                    .layout
                    .as_ref()
                    .unwrap()
                    .full_text()
                    .contains("# 题")
            );
            Commit("新").apply(&mut app);
            assert_eq!(with_caret(&app), format!("{prefix}新|{eol}{eol}后文"));
            Undo.apply(&mut app);
            assert_selected(&app, &prefix);
            Key(NamedKey::ArrowUp).apply(&mut app);
            assert_eq!(
                app.draft_heading_start(),
                None,
                "返回已确认标题不能再变成草稿"
            );
            assert_eq!(doc_text(&app), format!("# 题{text}"));
        }
    }
}
