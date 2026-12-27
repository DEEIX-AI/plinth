//! Object entry is visible on the first visit. Text gestures remain textual.
use super::*;
use winit::event::MouseButton;

fn rule_pixel(app: &App, start: usize, frac: f32) -> (f32, f32) {
    let md = &app.preview.markdown;
    let l = md.session.layout.as_ref().unwrap();
    let i = l.block_at_source(start).unwrap();
    (
        l.left() + l.width() * frac,
        md.drawn.screen_y(l.top(i) + l.pad() + 0.5),
    )
}

fn point(app: &mut App, pt: (f32, f32), clicks: u8) {
    app.on_mouse_move(pt.0, pt.1);
    app.on_mouse_down_with_click_count(MouseButton::Left, Some(clicks));
    app.on_mouse_up(MouseButton::Left);
}

#[test]
fn saved_divider_is_visible_on_first_arrow_or_click_and_reopens_for_editing() {
    for eol in ["\n", "\r\n"] {
        let prefix = format!("前文{eol}{eol}");
        let suffix = format!("{eol}{eol}后文");
        for marker in ["---", "***", "___", "  - - - ", "----"] {
            let text = format!("{prefix}{marker}{suffix}");
            for x in [None, Some(0.2), Some(0.8)] {
                let (mut app, dir) = live_editing_doc("md-rule-entry", &text, &text, setup);
                let v = app.editor.active().unwrap().history.version();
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
                assert_eq!(app.editor.active().unwrap().history.version(), v);
                Character("7", KeyCode::Digit7).apply(&mut app);
                assert_eq!(with_caret(&app), format!("{prefix}{marker}7|{suffix}"));
                Undo.apply(&mut app);
                assert_eq!(doc_text(&app), text);
                assert!(app.selected_rule().is_none());
                std::fs::remove_dir_all(dir).unwrap();
            }
        }
    }
}

#[test]
fn shift_click_and_click_inside_handwriting_are_text_gestures() {
    let prefix = "前文\n\n";
    let (mut app, dir) = live_editing_doc("md-rule-mod", "前文\n\n\n\n后文", prefix, setup);
    for _ in 0..3 {
        DASH.apply(&mut app);
        settle(&mut app);
    }
    click_at(&mut app, prefix.len() + 1);
    assert_eq!(with_caret(&app), "前文\n\n-|--\n\n后文");
    assert!(app.selected_rule().is_none());
    DOWN.apply(&mut app);
    settle(&mut app);
    let anchor = app.editor.active().unwrap().selection.head;
    let pt = rule_pixel(&app, prefix.len(), 0.5);
    app.pointer.modifiers = ModifiersState::SHIFT;
    point(&mut app, pt, 1);
    app.pointer.modifiers = ModifiersState::empty();
    let sel = app.editor.active().unwrap().selection;
    assert_eq!(sel.anchor, anchor);
    assert!(sel.head < anchor);
    assert!(app.selected_rule().is_none());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn handwritten_variants_can_return_even_with_a_busy_parser() {
    for eol in ["\n", "\r\n"] {
        let prefix = format!("# 标题{eol}{eol}");
        let suffix = format!("{eol}{eol}后文");
        for (mark, count) in [("-", 3), ("-", 5), ("*", 3), ("_", 3)] {
            for frames in GAPS {
                let (mut app, dir) = live_editing_doc(
                    "md-rule-variants",
                    &format!("{prefix}{suffix}"),
                    &prefix,
                    setup,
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
                std::fs::remove_dir_all(dir).unwrap();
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
    for eol in ["\n", "\r\n"] {
        let text = format!("前文{eol}{eol}---{eol}{eol}后文");
        for click in [false, true] {
            for frames in GAPS {
                let anchor = if above { "前文" } else { &text };
                let (mut app, dir) = live_editing_doc("md-rule-other-edit", &text, anchor, setup);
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
                let changed = app.editor.active().unwrap().history.version();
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
                assert_eq!(app.editor.active().unwrap().history.version(), changed);
                paint_once(&mut app);
                let displayed = if app
                    .preview
                    .markdown
                    .is_checked(app.editor.active().unwrap())
                {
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
                std::fs::remove_dir_all(dir).unwrap();
            }
        }
    }
}

#[test]
fn removing_a_blank_row_never_selects_the_setext_underline_from_an_old_frame() {
    for eol in ["\n", "\r\n"] {
        let text = format!("标题{eol}{eol}---{eol}{eol}后文");
        let expected = format!("标题{eol}---{eol}{eol}后文");
        for action in GAPS {
            let (mut app, dir) = live_editing_doc("md-rule-setext", &text, "标题", setup);
            app.preview.markdown.background_only = true;
            let held = app.preview.markdown.session.parsed.clone().unwrap();
            let pt = rule_pixel(&app, text.find("---").unwrap(), 0.5);
            let doc = app.editor.active_mut().unwrap();
            let mut edit = doc.literal_replacement(2..2 + eol.len(), "").unwrap();
            edit.after = doc.selection;
            doc.apply(edit);
            app.advance_markdown();
            let v = app.editor.active().unwrap().history.version();
            gap(&mut app, action);
            point(&mut app, pt, 1);
            assert!(app.selected_rule().is_none(), "{eol:?} {action:?}");
            assert_eq!(doc_text(&app), expected);
            assert_eq!(app.editor.active().unwrap().history.version(), v);
            drop(held);
            settle(&mut app);
            assert!(app.selected_rule().is_none());
            assert_parsed_matches_full(&app);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn a_whole_rule_target_confirms_the_nonempty_heading_above_it() {
    for eol in ["\n", "\r\n"] {
        for mouse in [false, true] {
            let text = format!("{eol}{eol}---{eol}{eol}后文");
            let (mut app, dir) = live_editing_doc("md-heading-rule", &text, "", setup);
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
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}
