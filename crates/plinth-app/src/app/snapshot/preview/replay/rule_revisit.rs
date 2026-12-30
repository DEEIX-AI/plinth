//! Divider navigation and editing use the same defaults as a desktop session.
use super::*;
use winit::keyboard::KeyCode;

const DASH: Action = Character("-", KeyCode::Minus);
const DOWN: Action = Key(NamedKey::ArrowDown);
const UP: Action = Key(NamedKey::ArrowUp);

#[derive(Clone, Copy, Debug)]
enum Gap {
    None,
    One,
    Settled,
}
const GAPS: [Gap; 3] = [Gap::None, Gap::One, Gap::Settled];

fn gap(app: &mut App, frames: Gap) {
    match frames {
        Gap::None => (),
        Gap::One => paint_once(app),
        Gap::Settled => {
            settle(app);
            assert!(!app.preview.markdown.is_busy());
            if app.markdown_live() {
                assert_parsed_matches_full(app);
            }
        }
    }
}

fn assert_selected(app: &App, prefix: &str) {
    let doc = app.replay_doc();
    let start = prefix.chars().count();
    assert_eq!(doc.selection, plinth_core::Selection::new(start, start + 3));
    assert_eq!(app.selected_rule(), Some(prefix.len()..prefix.len() + 3));
    assert!(app.active_block_selection().is_none());
    assert!(app.preview.markdown.editing.typed_rule.is_none());
}

// Sample the actual framebuffer at both ends of the rule, without painting.
fn assert_feedback(app: &App, prefix: &str) {
    let md = &app.preview.markdown;
    let laid = md.session.layout.as_ref().unwrap();
    let y = if app.selected_rule_gap().is_some() {
        let before = prefix.trim_end_matches(['\n', '\r']).len();
        let after = prefix.len() + (prefix.len() - before);
        let (_, y, h) = laid.caret_point(before).unwrap();
        let (_, below, _) = laid.caret_point(after).unwrap();
        assert!(below - y - h >= 4.);
        let top = md.area.y - md.scroll() + y + h;
        let bottom = md.area.y - md.scroll() + below;
        (top + bottom) * 0.5
    } else {
        let i = laid.block_at_source(prefix.len()).unwrap();
        assert_eq!(laid.block_range(i).unwrap().start, prefix.len());
        laid.origin_y(md.area.y, md.scroll()) + laid.top(i)
    };
    let renderer = app.frame.renderer.as_ref().unwrap();
    let image = renderer.image().unwrap();
    let scale = renderer.scale_factor();
    let color = app.palette.accent;
    let channel = |v: f32| (v * 255.).round() as u32;
    let rgb = channel(color.r) << 16 | channel(color.g) << 8 | channel(color.b);
    for part in [0.1, 0.9] {
        let x = laid.left() + laid.width() * part;
        let offset = (y * scale) as usize * image.width as usize + (x * scale) as usize;
        assert_eq!(image.pixels[offset] & 0xffffff, rgb, "{x}, {y}");
        if let Some(other) = prefix.find("---") {
            let previous = laid.block_at_source(other).unwrap();
            let y = laid.origin_y(md.area.y, md.scroll()) + laid.top(previous);
            let offset = (y * scale) as usize * image.width as usize + (x * scale) as usize;
            assert_ne!(image.pixels[offset] & 0xffffff, rgb, "neighbor {x}, {y}");
        }
    }
}

const LEFT: Action = Key(NamedKey::ArrowLeft);

/// Each stop must land inside the expected text before we send the next key.
fn trip(
    prefix: &str,
    suffix: &str,
    typing: Option<Schedule>,
    frames: Gap,
    stops: &[(Action, &str)],
    back: Action,
) {
    let expected = format!("{prefix}---{suffix}");
    let initial = if typing.is_some() { "" } else { "---" };
    let anchor = format!("{prefix}{initial}");
    let (mut app, _dir) = open_case(
        "md-rule-nav",
        &format!("{anchor}{suffix}"),
        &anchor,
        focused_editor,
    );
    if let Some(schedule) = typing {
        app.preview.markdown.background_only = schedule.delayed();
        for step in 0..3 {
            DASH.apply(&mut app);
            if schedule == Schedule::Frame {
                settle(&mut app)
            } else {
                schedule.refresh(&mut app, step)
            }
        }
        if schedule == Schedule::Background {
            assert!(!app.parse_is_current());
        }
    }
    let doc = app.replay_doc();
    let version = (doc.id, doc.revision, doc.history.version());
    let unchanged = |app: &App| {
        let doc = app.replay_doc();
        assert_eq!((doc.id, doc.revision, doc.history.version()), version);
        assert_eq!(doc_text(app), expected);
    };
    let rule = prefix.len();
    assert_eq!(app.live_caret_source(), Some(rule + 3));
    for &(action, word) in stops {
        action.apply(&mut app);
        let at = app.live_caret_source().unwrap();
        let start = expected.find(word).unwrap();
        assert!(
            (start..=start + word.len()).contains(&at),
            "{typing:?} {frames:?} {action:?} wanted {word} at {start}, got {at}"
        );
        unchanged(&app);
        assert!(app.selected_rule().is_none());
        assert!(app.replay_doc().selection.is_empty());
        if word == "---" {
            assert_eq!(at, rule + 2);
            continue;
        }
        assert!(app.preview.markdown.editing.typed_rule.is_none());
        gap(&mut app, frames);
    }
    back.apply(&mut app);
    unchanged(&app);
    assert_selected(&app, prefix);
    paint_once(&mut app);
    assert_selected(&app, prefix);
    assert_feedback(&app, prefix);
    settle(&mut app);
    assert_parsed_matches_full(&app);
    unchanged(&app);
    assert_selected(&app, prefix);
    assert_feedback(&app, prefix);
}

#[test]
fn rule_revisit_selects_the_same_divider() {
    for eol in ENDINGS {
        for before in ["前文", "前文\n\n---"] {
            let prefix = format!("{}{eol}{eol}", before.replace('\n', eol));
            let suffix = format!("{eol}{eol}后文");
            for typing in [
                Schedule::Frame,
                Schedule::Burst,
                Schedule::Background,
                Schedule::PendingFrame,
                Schedule::Interrupted,
            ] {
                for frames in GAPS {
                    trip(
                        &prefix,
                        &suffix,
                        Some(typing),
                        frames,
                        &[(DOWN, "后文")],
                        UP,
                    );
                }
            }
        }
    }
}

#[test]
fn rule_revisit_tracks_the_rule_across_paragraphs_in_both_directions() {
    for eol in ENDINGS {
        let prefix = "前段一\n\n前文\n\n".replace('\n', eol);
        let suffix = "\n\n后文\n\n尾段二\n\na\n\na\n\n".replace('\n', eol);
        for frames in GAPS {
            for typing in [None, Some(Schedule::Frame), Some(Schedule::Background)] {
                let check = |stops: &[(Action, &str)], back| {
                    trip(&prefix, &suffix, typing, frames, stops, back)
                };
                check(&[(DOWN, "后文")], UP);
                check(&[(UP, "前文")], DOWN);
                check(&[(DOWN, "后文"), (DOWN, "尾段二"), (UP, "后文")], UP);
                check(&[(UP, "前文"), (UP, "前段一"), (DOWN, "前文")], DOWN);
                check(&[(LEFT, "---"), (DOWN, "后文")], UP);
                check(&[(DOWN, "后文"), (LEFT, "后文")], UP);
            }
        }
    }
}

#[test]
fn rule_revisit_local_window_is_independent_of_trailing_prose() {
    for eol in ENDINGS {
        let prefix = "前段一\n\n前文\n\n".replace('\n', eol);
        let tail = "\n\n后文\n\n尾段二\n\n".replace('\n', eol);
        let line = format!("a{eol}{eol}");
        for size in [16384, 16385, 32768] {
            let n = size - prefix.len() - 3 - tail.len();
            let suffix = format!(
                "{tail}{}{}",
                line.repeat(n / line.len()),
                "x".repeat(n % line.len())
            );
            assert_eq!(prefix.len() + 3 + suffix.len(), size);
            for typing in [Schedule::Frame, Schedule::Background] {
                for frames in GAPS {
                    trip(
                        &prefix,
                        &suffix,
                        Some(typing),
                        frames,
                        &[(DOWN, "后文")],
                        UP,
                    );
                }
            }
        }
    }
}

#[test]
fn arrow_visits_each_verified_neighbor_once_in_both_directions() {
    for eol in ENDINGS {
        let prefix = format!("前文{eol}{eol}");
        let second = format!("{prefix}---{eol}{eol}");
        let text = format!("{second}---{eol}{eol}后文");
        for frames in GAPS {
            let (mut app, _dir) = open_case("md-rule-neighbor", &text, "前文", focused_editor);
            let history = app.replay_doc().history.version();
            for (action, line) in [
                (DOWN, &prefix),
                (DOWN, &second),
                (UP, &prefix),
                (DOWN, &second),
                (UP, &prefix),
            ] {
                action.apply(&mut app);
                assert_selected(&app, line);
                gap(&mut app, frames);
                if !matches!(frames, Gap::None) {
                    assert_feedback(&app, line);
                }
            }
            assert_eq!(app.replay_doc().history.version(), history);
            assert_eq!(doc_text(&app), text);
        }
    }
}

#[test]
fn rule_revisit_excludes_text_and_other_structures() {
    for eol in ENDINGS {
        for frames in GAPS {
            for (before, after, source, ordinary) in [
                ("前文\n\n", "\n\n后文", false, true),
                ("前文\n\n", "\n\n后文", true, false),
                ("前文\n\n```\n\n", "\n\n后文\n```", false, false),
                ("前文\n", "\n\n后文", false, false),
                ("前文\n\n> ", "\n\n后文", false, false),
            ] {
                let prefix = before.replace('\n', eol);
                let suffix = after.replace('\n', eol);
                let (mut app, _dir) = open_case(
                    "md-rule-control",
                    &format!("{prefix}{suffix}"),
                    &prefix,
                    focused_editor,
                );
                if source {
                    app.set_preview_mode(PreviewMode::Source);
                    paint_once(&mut app);
                }
                let actions = if ordinary {
                    [Type("a"), Type("b"), Type("c")]
                } else {
                    [DASH; 3]
                };
                for action in actions {
                    action.apply(&mut app);
                    settle(&mut app);
                }
                let typed = if ordinary { "abc" } else { "---" };
                let expected = format!("{prefix}{typed}{suffix}");
                assert_eq!(doc_text(&app), expected);
                if before == "前文\n" {
                    assert!(matches!(
                        assert_parsed_matches_full(&app).blocks.first(),
                        Some(plinth_preview::markdown::Block::Heading(2, _))
                    ));
                }
                assert_eq!(app.markdown_live(), !source);
                let version = app.replay_doc().history.version();
                DOWN.apply(&mut app);
                gap(&mut app, frames);
                UP.apply(&mut app);
                assert_eq!(doc_text(&app), expected);
                assert_eq!(app.replay_doc().history.version(), version);
                assert!(app.selected_rule().is_none());
                assert!(app.replay_doc().selection.is_empty());
                if ordinary {
                    Type("7").apply(&mut app);
                    assert_eq!(with_caret(&app), format!("{prefix}abc7|{suffix}"));
                }
            }
        }
    }
}

#[test]
fn spell_navigation_leaves_a_handwritten_rule_without_an_edit() {
    use crate::app::input::context_menu::MenuCommand;
    for command in [
        MenuCommand::StatusSpellRecheck,
        MenuCommand::StatusSpellJumpFirst,
    ] {
        let (mut app, _dir) =
            open_case("rule-spell", "首\n\n\n\nspeling.", "首\n\n", focused_editor);
        app.config.markdown_spell_check = Some(true);
        for _ in 0..3 {
            DASH.apply(&mut app);
        }
        settle(&mut app);
        assert!(app.preview.markdown.editing.typed_rule.is_some());
        assert_eq!(app.active_spell_issue_count(), 1);
        let before = stamp(&app);
        assert!(app.run_status_popover_command(command));
        assert_eq!(
            app.replay_doc().selection.from(),
            "首\n\n---\n\n".chars().count()
        );
        assert_eq!(stamp(&app), before);
        assert!(app.preview.markdown.editing.typed_rule.is_none());
    }
}

#[test]
fn rule_revisit_horizontal_motion_still_edits_characters() {
    for eol in ENDINGS {
        let prefix = format!("前文{eol}{eol}");
        let suffix = format!("{eol}{eol}后文");
        for frames in GAPS {
            let (mut app, _dir) = open_case(
                "md-rule-local",
                &format!("{prefix}{suffix}"),
                &prefix,
                focused_editor,
            );
            for _ in 0..3 {
                DASH.apply(&mut app);
                settle(&mut app);
            }
            let version = app.replay_doc().history.version();
            Key(NamedKey::ArrowLeft).apply(&mut app);
            assert_eq!(with_caret(&app), format!("{prefix}--|-{suffix}"));
            let typed = app.preview.markdown.editing.typed_rule;
            gap(&mut app, frames);
            assert_eq!(app.preview.markdown.editing.typed_rule, typed);
            Key(NamedKey::ArrowRight).apply(&mut app);
            assert_eq!(app.replay_doc().history.version(), version);
            assert!(app.selected_rule().is_none());
            assert_eq!(with_caret(&app), format!("{prefix}---|{suffix}"));
            DASH.apply(&mut app);
            assert_eq!(with_caret(&app), format!("{prefix}----|{suffix}"));
            Key(NamedKey::Backspace).apply(&mut app);
            assert_eq!(with_caret(&app), format!("{prefix}---|{suffix}"));
        }
    }
}

#[test]
fn rule_revisit_uses_fresh_evidence_after_an_edit() {
    let prefix = "前文\n\n";
    let (mut app, _dir) = open_case(
        "md-rule-revision",
        "前文\n\n\n\n后文",
        prefix,
        focused_editor,
    );
    for _ in 0..3 {
        DASH.apply(&mut app);
        settle(&mut app);
    }
    assert_eq!(with_caret(&app), "前文\n\n---|\n\n后文");
    let target = word_at_column(&app, "后文", caret_column(&app));
    DOWN.apply(&mut app);
    let away = app.replay_doc().selection;
    assert!(away.is_empty());
    assert_eq!(with_caret(&app), format!("{prefix}---\n\n{target}"));
    let edited = target.replace('|', "新");
    let rev = app.replay_doc().revision;
    Type("新").apply(&mut app);
    Key(NamedKey::ArrowLeft).apply(&mut app);
    settle(&mut app);
    assert_ne!(app.replay_doc().revision, rev);
    assert_eq!(app.replay_doc().selection, away);
    UP.apply(&mut app);
    assert_selected(&app, prefix);
    assert_eq!(doc_text(&app), format!("{prefix}---\n\n{edited}"));
    DOWN.apply(&mut app);
    // A host-side edit can invalidate the same position without moving
    // our caret or dispatching another Plinth command.
    let doc = app.editor.active_mut().unwrap();
    let mut tx = doc.literal_replacement(4..7, "abc").unwrap();
    tx.after = doc.selection;
    doc.apply(tx);
    settle(&mut app);
    UP.apply(&mut app);
    assert!(app.selected_rule().is_none());
    assert!(app.replay_doc().selection.is_empty());
    assert_eq!(doc_text(&app), format!("{prefix}abc\n\n{edited}"));
}

#[test]
fn rule_revisit_repeated_vertical_trips_leave_before_returning() {
    for eol in ENDINGS {
        for slow in [false, true] {
            for frames in GAPS {
                for (out, back, first, second) in
                    [(DOWN, UP, "后文", "尾段二"), (UP, DOWN, "前文", "前段一")]
                {
                    let prefix = "前段一\n\n前文\n\n".replace('\n', eol);
                    let suffix = "\n\n后文\n\n尾段二\n\n".replace('\n', eol);
                    let expected = format!("{prefix}---{suffix}");
                    let (mut app, _dir) = open_case(
                        "md-rule-repeat",
                        &format!("{prefix}{suffix}"),
                        &prefix,
                        focused_editor,
                    );
                    app.preview.markdown.background_only = slow;
                    for _ in 0..3 {
                        DASH.apply(&mut app);
                        if slow {
                            app.advance_markdown()
                        } else {
                            settle(&mut app)
                        }
                    }
                    let version = app.replay_doc().history.version();
                    for multi in [false, false, true] {
                        let mut stop = |action: Action, word: &str| {
                            action.apply(&mut app);
                            let at = app.live_caret_source().unwrap();
                            let start = expected.find(word).unwrap();
                            assert!(
                                (start..=start + word.len()).contains(&at),
                                "{frames:?} {word} {:?}",
                                with_caret(&app)
                            );
                            assert!(app.replay_doc().selection.is_empty());
                            assert!(app.selected_rule().is_none());
                            assert_eq!(doc_text(&app), expected);
                            assert_eq!(app.replay_doc().history.version(), version);
                            gap(&mut app, frames);
                        };
                        stop(out, first);
                        if multi {
                            stop(out, second);
                            stop(back, first);
                        }
                        back.apply(&mut app);
                        assert_selected(&app, &prefix);
                        assert_eq!(doc_text(&app), expected);
                        assert_eq!(app.replay_doc().history.version(), version);
                        gap(&mut app, frames);
                        assert_selected(&app, &prefix);
                    }
                    settle(&mut app);
                    assert_feedback(&app, &prefix);
                }
            }
        }
    }
}
#[test]
fn rule_revisit_top_level_indentation_selects_the_whole_source_line() {
    for eol in ENDINGS {
        let prefix = format!("序言😀{eol}{eol}前文{eol}{eol}");
        for spaces in 0..=3 {
            let marker = format!("{prefix}{}", " ".repeat(spaces));
            let anchor = format!("{marker}---");
            let text = format!("{anchor}{eol}{eol}后文");
            for frames in GAPS {
                for (out, back, word) in [(UP, DOWN, "前文"), (DOWN, UP, "后文")] {
                    let (mut app, _dir) =
                        open_case("md-rule-indent", &text, &anchor, focused_editor);
                    let version = app.replay_doc().history.version();
                    for _ in 0..3 {
                        out.apply(&mut app);
                        let start = text.find(word).unwrap();
                        assert!(
                            (start..=start + word.len())
                                .contains(&app.live_caret_source().unwrap())
                        );
                        assert!(app.selected_rule().is_none());
                        gap(&mut app, frames);
                        back.apply(&mut app);
                        assert_eq!(app.selected_rule(), Some(prefix.len()..anchor.len()));
                        assert_eq!(
                            app.replay_doc().selection.range(),
                            prefix.chars().count()..anchor.chars().count()
                        );
                        gap(&mut app, frames);
                    }
                    settle(&mut app);
                    assert_feedback(&app, &marker);
                    assert_eq!(app.replay_doc().history.version(), version);
                    assert_eq!(doc_text(&app), text);
                }
            }
        }
    }
}

#[test]
fn rule_revisit_rejects_indented_code_nested_rules_and_setext() {
    use plinth_preview::markdown::Block;
    for eol in ENDINGS {
        for before in ["前文\n\n    ", "- 前文\n\n  ", "前文\n  "] {
            let anchor = format!("{}---", before.replace('\n', eol));
            let text = format!("{anchor}{eol}{eol}后文");
            for frames in GAPS {
                let (mut app, _dir) =
                    open_case("md-rule-indent-control", &text, &anchor, focused_editor);
                let parsed = assert_parsed_matches_full(&app);
                assert!(
                    !parsed.blocks.iter().any(|b| matches!(b, Block::Rule(_))),
                    "{before:?}"
                );
                DOWN.apply(&mut app);
                gap(&mut app, frames);
                UP.apply(&mut app);
                assert!(app.selected_rule().is_none());
                assert!(app.replay_doc().selection.is_empty());
                assert_eq!(doc_text(&app), text);
            }
        }
    }
}

mod contract;
mod entry;
mod operations;

#[test]
fn rule_revisit_in_a_proven_gap_without_a_writable_parse_window() {
    for eol in ENDINGS {
        let prefix = format!("前文{eol}{eol}");
        for (shared, tail) in [(true, String::new()), (false, "a".repeat(17000))] {
            let suffix = format!("{eol}{eol}后文{tail}");
            for frames in GAPS {
                for (out, back, word) in [(DOWN, UP, "后文"), (UP, DOWN, "前文")] {
                    let (mut app, _dir) = open_case(
                        "md-rule-gap",
                        &format!("{prefix}{suffix}"),
                        &prefix,
                        focused_editor,
                    );
                    app.preview.markdown.background_only = true;
                    let held = shared.then(|| app.preview.markdown.session.parsed.clone().unwrap());
                    for _ in 0..3 {
                        DASH.apply(&mut app);
                        app.advance_markdown();
                    }
                    let expected = format!("{prefix}---{suffix}");
                    let doc = app.replay_doc();
                    let version = (doc.id, doc.revision, doc.history.version());
                    out.apply(&mut app);
                    let start = expected.find(word).unwrap();
                    assert!(
                        (start..=start + word.len()).contains(&app.live_caret_source().unwrap()),
                        "{eol:?} {frames:?} {out:?} shared={shared}"
                    );
                    assert!(app.selected_rule().is_none());
                    let md = &app.preview.markdown;
                    assert!(!md.is_checked(app.replay_doc()));
                    if let Some(tree) = &held {
                        assert!(std::sync::Arc::ptr_eq(
                            tree,
                            md.session.parsed.as_ref().unwrap()
                        ));
                    }
                    gap(&mut app, frames);
                    back.apply(&mut app);
                    assert_selected(&app, &prefix);
                    paint_once(&mut app);
                    assert_feedback(&app, &prefix);
                    drop(held);
                    settle(&mut app);
                    assert_selected(&app, &prefix);
                    assert_feedback(&app, &prefix);
                    assert_parsed_matches_full(&app);
                    let doc = app.replay_doc();
                    assert_eq!(version, (doc.id, doc.revision, doc.history.version()));
                    assert_eq!(doc_text(&app), expected);
                }
            }
        }
    }
}

#[test]
fn rule_revisit_shared_tree_requires_an_isolated_top_level_gap() {
    for (prefix, suffix) in [
        ("前文\n", "\n\n后文"),
        ("前文\n\n```\n\n", "\n\n后文\n```"),
        ("前文\n\n> ", "\n\n后文"),
        ("- 前文\n\n  ", "\n\n后文"),
        ("前文\n\n    ", "\n\n后文"),
    ] {
        for frames in GAPS {
            let (mut app, _dir) = open_case(
                "md-rule-unproven",
                &format!("{prefix}{suffix}"),
                prefix,
                focused_editor,
            );
            app.preview.markdown.background_only = true;
            let held = app.preview.markdown.session.parsed.clone().unwrap();
            for _ in 0..3 {
                DASH.apply(&mut app);
                app.advance_markdown();
            }
            let expected = format!("{prefix}---{suffix}");
            assert_eq!(doc_text(&app), expected);
            let version = app.replay_doc().history.version();
            DOWN.apply(&mut app);
            gap(&mut app, frames);
            UP.apply(&mut app);
            assert!(app.selected_rule().is_none(), "{prefix:?} {frames:?}");
            drop(held);
            settle(&mut app);
            assert!(app.selected_rule().is_none());
            assert_eq!(doc_text(&app), expected);
            assert_eq!(app.replay_doc().history.version(), version);
        }
    }
}

#[test]
fn rule_revisit_shared_gap_cannot_follow_a_tab_switch() {
    let prefix = "前文\n\n";
    let (mut app, dir) = open_case(
        "md-rule-gap-tabs",
        "前文\n\n\n\n后文",
        prefix,
        focused_editor,
    );
    app.preview.markdown.background_only = true;
    let held = app.preview.markdown.session.parsed.clone().unwrap();
    for _ in 0..3 {
        DASH.apply(&mut app);
        app.advance_markdown();
    }
    DOWN.apply(&mut app);
    let first = app.replay_doc().id;
    let other = dir.file("SECOND.md");
    std::fs::write(&other, doc_text(&app)).unwrap();
    app.open_path(&other);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    app.start_live_editing();
    settle(&mut app);
    assert_ne!(app.replay_doc().id, first);
    put_caret(&mut app, "后文", true);
    UP.apply(&mut app);
    assert_selected(&app, prefix);
    assert!(app.selected_rule_gap().is_none());
    Key(NamedKey::Enter).apply(&mut app);
    assert_eq!(with_caret(&app), "前文\n\n---\n\n|\n\n后文");
    Undo.apply(&mut app);
    assert_selected(&app, prefix);
    assert!(app.selected_rule_gap().is_none());
    drop(held);
}

#[test]
fn rule_revisit_scrolls_the_highlight_into_view_before_the_next_key() {
    let prefix = "上文\n\n".repeat(32) + "前文\n\n";
    let note = format!("{prefix}---\n\n后文{}", "\n\n结尾".repeat(12));
    let (mut app, dir) = open_case("md-long-rule", &note, "前文", focused_editor);
    // 滚回页首后，下一次明确的按键须带出真实的整线高亮。
    app.scroll_markdown_to(0.);
    DOWN.apply(&mut app);
    assert_live_settled(&mut app);
    assert_selected(&app, &prefix);
    let md = &app.preview.markdown;
    let laid = md.session.layout.as_ref().unwrap();
    let line = laid.block_at_source(prefix.len()).unwrap();
    let highlight = laid.origin_y(0., md.scroll()) + laid.top(line);
    assert!(
        (2.0..=md.area.h - 3.).contains(&highlight),
        "选中的分隔线中心 {highlight}，可见高度 {}",
        md.area.h
    );
    assert_feedback(&app, &prefix);
    drop(dir);

    for back in [UP, ExtendUp] {
        let before = run(&note, "前文", &[DOWN], Schedule::Frame);
        let result = compare("回访分隔线后返回上一段", &note, "前文", &[DOWN, back]);
        assert!(result.evidence[0].rule_selected());
        assert!(!result.evidence[1].rule_selected());
        assert_eq!(result.states[1].text.to_string(), note);
        assert!((result.view.scroll_y() - before.view.scroll_y()).abs() < 0.5);
    }
}
