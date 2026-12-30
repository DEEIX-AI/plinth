//! Verify the last displayed frame, the mapped selection and the next write.
use super::*;
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

fn setup(app: &mut App) {
    focused_editor(app);
    app.config.markdown_link_click = None;
}

// Validate the old pixel against the old source before changing anything.
fn pixel(app: &App, byte: usize) -> (f32, f32) {
    let md = &app.preview.markdown;
    let laid = md.session.layout.as_ref().unwrap();
    let (x, y, h) = laid.caret_point(byte).unwrap();
    let pt = (laid.left() + x + 0.5, md.area.y - md.scroll() + y + h * 0.5);
    assert_eq!(md.source_at(pt.0, pt.1), Some(byte));
    assert!(app.markdown_hits_current());
    pt
}

fn old_frame(app: &mut App, delayed: bool) {
    if delayed {
        app.advance_markdown();
    } else {
        assert!(app.parse_markdown_inline());
    }
    assert_eq!(app.parse_is_current(), !delayed);
    assert!(!app.markdown_hits_current());
}

#[test]
fn prior_pixel_tracks_unchanged_prose_and_list_after_insert_or_undo() {
    for eol in ENDINGS {
        for body in ["正文甲乙丙", "- 同名甲乙丙\n- 同名甲乙丙"] {
            let original = format!("首{eol}{eol}{}", body.replace('\n', eol));
            for undo in [false, true] {
                for delayed in [true, false] {
                    let (mut app, _dir) = open_case("prior-prose", &original, "首", setup);
                    if undo {
                        Commit("中😀").apply(&mut app);
                        settle(&mut app);
                    }
                    let drawn = doc_text(&app);
                    let at = pixel(&app, drawn.rfind('乙').unwrap());
                    app.preview.markdown.background_only = delayed;
                    if undo {
                        Undo.apply(&mut app);
                    } else {
                        Commit("中😀").apply(&mut app);
                    }
                    let expected = if undo {
                        original.clone()
                    } else {
                        original.replacen('首', "首中😀", 1)
                    };
                    assert_eq!(doc_text(&app), expected);
                    old_frame(&mut app, delayed);
                    let before = stamp(&app);
                    click(&mut app, at);
                    let target = expected.rfind('乙').unwrap();
                    assert_eq!(
                        app.live_caret_source(),
                        Some(target),
                        "{body} undo={undo} delayed={delayed}"
                    );
                    assert!(app.replay_doc().selection.is_empty());
                    assert_eq!(stamp(&app), before);
                    Character("7", KeyCode::Digit7).apply(&mut app);
                    let mut typed = expected.clone();
                    typed.insert(target, '7');
                    assert_eq!(doc_text(&app), typed);
                    Undo.apply(&mut app);
                    settle(&mut app);
                    assert_eq!(doc_text(&app), expected);
                    assert_eq!(stamp(&app).2, before.2);
                }
            }
        }
    }
}

#[test]
fn prior_drag_maps_both_ends_inside_a_link_label() {
    for eol in ENDINGS {
        for delayed in [true, false] {
            let source = format!("首{eol}{eol}前 [甲乙丙丁](note.md) 后{eol}{eol}尾");
            let (mut app, _dir) = open_case("prior-link", &source, "首", setup);
            let right = pixel(&app, source.find('丁').unwrap());
            let left = pixel(&app, source.find('乙').unwrap());
            app.preview.markdown.background_only = delayed;
            Commit("中😀").apply(&mut app);
            old_frame(&mut app, delayed);
            let before = stamp(&app);
            let expected = source.replacen('首', "首中😀", 1);
            app.on_mouse_move(right.0, right.1);
            app.on_mouse_down(MouseButton::Left);
            app.on_mouse_move(left.0, left.1);
            app.on_mouse_up(MouseButton::Left);
            assert_eq!(stamp(&app), before);
            let start = expected[..expected.find('乙').unwrap()].chars().count();
            let selected = plinth_core::Selection::new(start + 2, start);
            assert_eq!(app.replay_doc().selection, selected);
            assert_eq!(app.markdown_operation_range(), Some(start..start + 2));
            settle(&mut app);
            assert_eq!(app.replay_doc().selection, selected);
            assert_eq!(app.markdown_operation_range(), Some(start..start + 2));
            // Compare actual row highlight geometry with the visual center of
            // each character. Neither outside neighbor may be highlighted.
            let md = &app.preview.markdown;
            let laid = md.session.layout.as_ref().unwrap();
            let rope = app.replay_doc().text().rope().unwrap();
            let from = rope.char_to_byte(selected.from());
            let to = rope.char_to_byte(selected.to());
            let block = laid.block_at_source(from).unwrap();
            let origin = laid.origin_y(md.area.y, md.scroll());
            let body = plinth_render::Rect::new(
                laid.left(),
                origin + laid.top(block),
                laid.key.width,
                laid.block_at(block).unwrap().height,
            );
            let rects = crate::view::preview::selection_rects_for_test(
                laid,
                block,
                body,
                (from, to),
                Some(rope),
            );
            for (ch, inside) in [('甲', false), ('乙', true), ('丙', true), ('丁', false)] {
                let at = expected.find(ch).unwrap();
                let (x, y, h) = laid.caret_point(at).unwrap();
                let end = laid.caret_point(at + ch.len_utf8()).unwrap().0;
                let center = (
                    laid.left() + (x + end) * 0.5,
                    md.area.y - md.scroll() + y + h * 0.5,
                );
                assert_eq!(
                    rects.iter().any(|r| r.contains(center.0, center.1)),
                    inside,
                    "{ch}"
                );
            }
            Commit("换").apply(&mut app);
            assert_eq!(doc_text(&app), expected.replace("乙丙", "换"));
            Undo.apply(&mut app);
            assert_eq!(doc_text(&app), expected);
            assert_eq!(app.replay_doc().selection, selected);
        }
    }
}

#[test]
fn prior_replaced_row_cannot_redirect_the_next_commit() {
    for eol in ENDINGS {
        let prefix = format!("首{eol}{eol}");
        let source = format!("{prefix}旧甲乙丙{eol}{eol}尾");
        let (mut app, _dir) = open_case("prior-overlap", &source, "首", setup);
        let old = pixel(&app, source.find('乙').unwrap());
        app.preview.markdown.background_only = true;
        let start = prefix.chars().count();
        app.select(start, start + 4);
        Commit("新辰巳午").apply(&mut app);
        let expected = source.replace("旧甲乙丙", "新辰巳午");
        assert_eq!(doc_text(&app), expected);
        old_frame(&mut app, true);
        let before = stamp(&app);
        let caret = app.replay_doc().selection;
        assert_eq!(caret, plinth_core::Selection::point(start + 4));
        click(&mut app, old);
        assert_eq!(stamp(&app), before);
        assert_eq!(app.replay_doc().selection, caret);
        assert!(app.preview.markdown.live_drag.is_none());
        Commit("终").apply(&mut app);
        assert_eq!(doc_text(&app), expected.replace('午', "午终"));
    }
}

fn omitted(app: &App) -> (f32, f32) {
    let hit = &app.hits.markdown_tables[0];
    let xy = (
        hit.rect.x + hit.cols[0] + hit.cols[1] / 2.,
        hit.rect.y + hit.rows[0] + hit.rows[1] / 2.,
    );
    let (_, r, c) = app.table_cell_at(xy.0, xy.1).unwrap();
    assert_eq!((r, c), (1, 1));
    xy
}

#[test]
fn prior_omitted_cell_maps_or_rejects_without_a_prose_fallback() {
    for eol in ENDINGS {
        for delayed in [true, false] {
            let source = "首\n\n| A | B | C |\n|---|---|---|\n| 雨棚 |\n| 灯架 | 10 | 小宁 |\n"
                .replace('\n', eol);
            let (mut app, _dir) = open_case("prior-table", &source, "首", setup);
            let old = omitted(&app);
            app.preview.markdown.background_only = delayed;
            Commit("中😀").apply(&mut app);
            old_frame(&mut app, delayed);
            let expected = source.replacen('首', "首中😀", 1);
            let before = stamp(&app);
            let caret = app.replay_doc().selection;
            click(&mut app, old);
            assert_eq!(stamp(&app), before);
            assert_eq!(doc_text(&app), expected);
            if app.active_table_selection().is_none() {
                assert_eq!(app.replay_doc().selection, caret);
                assert!(!app.virtual_tail_active());
                settle(&mut app);
                let (x, y) = omitted(&app);
                app.on_mouse_move(x, y);
                app.on_mouse_down_with_click_count(MouseButton::Left, Some(1));
                app.on_mouse_up(MouseButton::Left);
            }
            let sel = app.active_table_selection().unwrap();
            assert_eq!((sel.anchor, sel.focus), ((1, 1), (1, 1)));
            assert!(app.selected_missing_cell().is_some());
            Commit("字").apply(&mut app);
            assert_eq!(
                doc_text(&app),
                expected.replace("| 雨棚 |", "| 雨棚 | 字 |")
            );
            Undo.apply(&mut app);
            assert_eq!(doc_text(&app), expected);
            assert_eq!(stamp(&app).2, before.2);
        }
    }
}

#[test]
fn navigation_measurement_cannot_replace_the_pixels_used_for_a_click() {
    for eol in ENDINGS {
        let source = format!("首{eol}{eol}甲乙丙丁{eol}{eol}尾");
        let (mut app, _dir) = open_case("prior-measure", &source, "首", setup);
        let pt = pixel(&app, source.find('乙').unwrap());
        Paste("段\n\n另一段\n\n新的行").apply(&mut app);
        old_frame(&mut app, false);
        let expected = doc_text(&app);
        let target = expected.find('乙').unwrap();
        let fonts = app.frame.renderer.as_ref().unwrap().font_system();
        app.layout_markdown_for_navigation(&fonts);
        let md = &app.preview.markdown;
        let measured = md.session.layout.as_ref().unwrap().source_at(
            md.drawn.clip().y,
            md.drawn.visual_offset(),
            pt.0,
            pt.1,
        );
        assert_ne!(measured, Some(target));
        let version = stamp(&app);
        click(&mut app, pt);
        assert_eq!(stamp(&app), version);
        assert_eq!(app.live_caret_source(), Some(target));
        Commit("改").apply(&mut app);
        assert_eq!(doc_text(&app), expected.replace('乙', "改乙"));
        Undo.apply(&mut app);
        settle(&mut app);
        assert_eq!(doc_text(&app), expected);
    }
}

#[test]
fn a_drag_cannot_span_an_unseen_replacement_between_unchanged_ends() {
    let (mut app, _dir) = open_case("prior-drag-overlap", "甲乙丙丁戊", "甲乙", setup);
    let left = pixel(&app, "甲".len());
    let right = pixel(&app, "甲乙丙丁".len());
    app.preview.markdown.background_only = true;
    app.select(2, 3);
    Commit("新").apply(&mut app);
    old_frame(&mut app, true);
    app.on_mouse_move(right.0, right.1);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(left.0, left.1);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(with_caret(&app), "甲乙新丁|戊");
    Commit("终").apply(&mut app);
    assert_eq!(doc_text(&app), "甲乙新丁终戊");
}

#[test]
fn a_live_frame_already_contains_the_shift_of_later_paragraphs() {
    let (mut app, _dir) = open_case("prior-live", "首\n\n甲乙丙", "首", setup);
    app.preview.markdown.background_only = true;
    Commit("中😀").apply(&mut app);
    paint_once(&mut app);
    assert!(!app.markdown_hits_current());
    let md = &app.preview.markdown;
    let layout = md.session.layout.as_ref().unwrap();
    let target = doc_text(&app).find('乙').unwrap();
    let (x, y, h) = layout.caret_point(target).unwrap();
    let point = (
        layout.left() + x + 0.5,
        md.area.y - md.scroll() + y + h / 2.,
    );
    assert_eq!(md.source_at(point.0, point.1), Some(target));
    click(&mut app, point);
    assert_eq!(app.live_caret_source(), Some(target));
    Commit("改").apply(&mut app);
    assert_eq!(doc_text(&app), "首中😀\n\n甲改乙丙");
}

#[test]
fn visible_snapshot_matches_drawn_positions_without_the_rest_of_the_document() {
    let sample = "首¶¶# 题¶¶- 甲¶- [ ] 乙¶¶  续段¶¶¶行 **内** [字](note.md)¶¶---¶¶| 名称 | 备注 |¶| --- | --- |¶| 左 | 右 |¶¶尾¶".replace('¶', "\n");
    let (mut app, _dir) = open_case("prior-window", &sample.repeat(20), "首", setup);
    for scroll in [0., 180., 971., 1853.] {
        app.preview.markdown.set_scroll(scroll);
        paint_once(&mut app);
        let md = &app.preview.markdown;
        let layout = md.session.layout.as_ref().unwrap();
        let area = md.drawn.clip();
        let scroll = md.drawn.visual_offset();
        let hits = layout.visible_hits(area, scroll);
        let mut sampled = 0;
        for row in (0..area.h as usize).step_by(5) {
            for dx in [1., 10., 24., 52., 120., 232.] {
                let (x, y) = (layout.left() + dx, area.y + row as f32);
                assert_eq!(
                    hits.source_at(x, y),
                    md.source_at(x, y),
                    "source at {x},{y} scroll {scroll}"
                );
                assert_eq!(
                    hits.offset_at(x, y),
                    md.offset_at(x, y),
                    "offset at {x},{y} scroll {scroll}"
                );
                sampled += 1;
            }
        }
        assert!(sampled > 100);
    }
}

#[test]
fn clicking_new_prose_never_transfers_an_old_candidate_to_the_hit() {
    for cleared in [false, true] {
        let src = "前文\n\n后文";
        let (mut app, _dir) = open_case("ime-prior-click", src, "前文", setup);
        let at = pixel(&app, src.rfind('文').unwrap());
        let before = stamp(&app);
        app.on_ime(Ime::Preedit("pin".into(), Some((3, 3))));
        if cleared {
            app.on_ime(Ime::Preedit(String::new(), None));
        }
        click(&mut app, at);
        assert_eq!(with_caret(&app), "前文\n\n后|文");
        if !cleared {
            app.on_ime(Ime::Preedit(String::new(), None));
        }
        app.on_ime(Ime::Commit("拼".into()));
        assert_eq!(with_caret(&app), "前文\n\n后|文");
        assert_eq!(stamp(&app), before);
        Commit("新").apply(&mut app);
        assert_eq!(with_caret(&app), "前文\n\n后新|文");
    }
}

#[test]
fn keyboard_measurement_does_not_move_the_pointer_reveal_anchor() {
    let source = "首\n\n正文 [文本](a.md)\n\n尾";
    let (mut app, _dir) = open_case("prior-reveal", source, "首", setup);
    let (id, rev, _) = stamp(&app);
    let painted = Some("首".len());
    let anchor = |app: &App| app.preview.markdown.session.live.layout_caret_for(id, rev);
    assert_eq!(anchor(&app), painted);
    Key(NamedKey::ArrowDown).apply(&mut app);
    let current = app.live_caret_source();
    assert_ne!(current, painted);
    let fonts = app.frame.renderer.as_ref().unwrap().font_system();
    app.layout_markdown_for_navigation(&fonts);
    assert_eq!(anchor(&app), painted);
    paint_once(&mut app);
    assert_eq!(anchor(&app), current);
}

#[test]
fn a_context_click_on_a_prior_row_maps_the_next_edit_to_the_visible_character() {
    for eol in ENDINGS {
        let source = format!("首{eol}{eol}前文甲乙丙{eol}{eol}尾");
        for delayed in [true, false] {
            let (mut app, _dir) = open_case("prior-context", &source, "首", setup);
            let pt = pixel(&app, source.find('乙').unwrap());
            app.preview.markdown.background_only = delayed;
            Commit("中😀").apply(&mut app);
            old_frame(&mut app, delayed);
            let expected = source.replacen('首', "首中😀", 1);
            let before = stamp(&app);
            assert!(app.markdown_context_target(pt.0, pt.1));
            assert_eq!(stamp(&app), before);
            assert_eq!(app.live_caret_source(), expected.find('乙'));
            Commit("界").apply(&mut app);
            assert_eq!(doc_text(&app), expected.replace('乙', "界乙"));
            Undo.apply(&mut app);
            assert_eq!(doc_text(&app), expected);
        }
    }
}

#[test]
fn a_context_click_on_replaced_text_never_falls_through_to_source_commands() {
    let source = "首\n\n甲乙丙丁\n\n尾";
    for delayed in [true, false] {
        let (mut app, _dir) = open_case("reject-context", source, "首", setup);
        let pt = pixel(&app, source.find('丙').unwrap());
        app.preview.markdown.background_only = delayed;
        app.select(3, 7);
        Commit("新").apply(&mut app);
        old_frame(&mut app, delayed);
        let before = app.markdown_point();
        app.context_click(pt.0, pt.1);
        assert_eq!(app.markdown_point(), before);
        assert!(app.overlays.context_menu.is_none());
        Commit("字").apply(&mut app);
        assert_eq!(doc_text(&app), "首\n\n新字\n\n尾");
    }
}

#[test]
fn a_fresh_spell_scan_cannot_offer_a_correction_on_a_prior_frame() {
    let source = "首\n\nHello wrld.";
    let (mut app, _dir) = open_case("prior-spell", source, "首", setup);
    app.config.markdown_spell_check = Some(true);
    let at = source.find("wrld").unwrap() + 1;
    let old = pixel(&app, at);
    Commit("中😀").apply(&mut app);
    old_frame(&mut app, false);
    app.refresh_source_spell_issues(false);
    assert_eq!(app.active_spell_issue_count(), 1);
    let shifted = at + "中😀".len();
    assert!(app.markdown_context_target(old.0, old.1));
    assert_eq!(app.live_caret_source(), Some(shifted));
    assert!(app.preview.markdown.menu_spell.is_none());
    settle(&mut app);
    let current = pixel(&app, shifted);
    assert!(app.markdown_context_target(current.0, current.1));
    let menu = app.preview.markdown.menu_spell.as_ref().unwrap();
    assert_eq!(menu.word, "wrld");
    assert!(app.valid_spell_menu(menu));
}

#[test]
fn a_stale_link_cannot_supply_a_context_menu_for_its_old_address() {
    let source = "首\n\n正文 [甲乙丙](old.md)\n\n尾";
    let (mut app, _dir) = open_case("prior-context-link", source, "首", setup);
    let pt = pixel(&app, source.find('乙').unwrap());
    assert!(app.markdown_link_at(pt.0, pt.1).is_some());
    let start = source[..source.find("old.md").unwrap()].chars().count();
    app.select(start, start + 6);
    app.run_source_edit(plinth_editor::Command::Insert("new.md".into()));
    old_frame(&mut app, false);
    let before = app.markdown_point();
    assert!(!app.markdown_context_target(pt.0, pt.1));
    assert_eq!(app.markdown_point(), before);
    assert!(app.preview.markdown.menu_link.is_none());
    app.select(1, 1);
    settle(&mut app);
    let pt = pixel(&app, source.find('乙').unwrap());
    assert!(app.markdown_context_target(pt.0, pt.1));
    let (target, label) = app.preview.markdown.menu_link.as_ref().unwrap();
    assert_eq!(label, "甲乙丙");
    assert_eq!(
        target,
        &plinth_preview::note_links::LinkTarget::LocalPath("new.md".into())
    );
}

#[test]
fn keyboard_menu_uses_the_live_selection_and_forgets_old_link_hits() {
    use crate::app::input::context_menu::{MenuCommand, MenuEntry};
    let src = "首\n\n正文 [甲乙丙](old.md)\n\n尾";
    let (mut app, _dir) = open_case("keyboard-menu", src, "首", setup);
    let pt = pixel(&app, src.find('乙').unwrap());
    assert!(app.markdown_context_target(pt.0, pt.1));
    assert!(app.preview.markdown.menu_link.is_some());

    app.clipboard.copied = Some("测".into());
    app.select(1, 1);
    Key(NamedKey::ContextMenu).apply(&mut app);
    let menu = app.overlays.context_menu.as_ref().unwrap();
    assert!(!MenuEntry::offers(
        &menu.entries,
        MenuCommand::CopyLinkAddress
    ));
    assert!(MenuEntry::offers(&menu.entries, MenuCommand::Paste));
    app.select(0, 0);
    let before = stamp(&app);
    app.run_menu_command(MenuCommand::Paste);
    assert_eq!(doc_text(&app), src);
    assert_eq!(stamp(&app), before);

    Key(NamedKey::ContextMenu).apply(&mut app);
    app.run_menu_command(MenuCommand::Paste);
    assert_eq!(doc_text(&app), format!("测{src}"));
    Undo.apply(&mut app);
    assert_eq!(doc_text(&app), src);
}

#[test]
fn an_open_menu_cannot_paste_at_a_different_selection_or_revision() {
    use crate::app::input::context_menu::MenuCommand;
    for change in ["none", "selection", "extra", "revision", "undo", "mode"] {
        let src = "首\n\n甲乙丙丁\n\n尾";
        let (mut app, _dir) = open_case("context-dispatch", src, "首", setup);
        let pt = pixel(&app, src.find('丙').unwrap());
        app.clipboard.copied = Some("测".into());
        app.context_click(pt.0, pt.1);
        assert!(app.overlays.context_menu.is_some());
        assert_eq!(app.live_caret_source(), src.find('丙'));
        match change {
            "selection" => app.select(0, 0),
            "revision" => {
                app.run(plinth_editor::Command::Insert("新".into()));
                app.select(5, 5);
            }
            "extra" => {
                use plinth_core::Selection;
                app.editor
                    .active_mut()
                    .unwrap()
                    .set_selections(vec![Selection::point(3), Selection::point(5)], 1);
            }
            "undo" => {
                let before = app.markdown_point().unwrap();
                app.run(plinth_editor::Command::Insert("新".into()));
                Undo.apply(&mut app);
                let now = app.markdown_point().unwrap();
                assert_eq!(now.history, before.history);
                assert_eq!(now.selection, before.selection);
                assert_ne!(now.revision, before.revision);
            }
            "mode" => app.set_preview_mode(plinth_editor::PreviewMode::Source),
            _ => {}
        }
        let text = doc_text(&app);
        let prior = stamp(&app);
        app.run_menu_command(MenuCommand::Paste);
        if change == "none" {
            assert_eq!(doc_text(&app), src.replace('丙', "测丙"));
        } else {
            assert_eq!(doc_text(&app), text, "{change}");
            assert_eq!(stamp(&app), prior, "{change}");
        }
    }
}

#[test]
fn a_split_source_context_menu_takes_selection_back_from_the_preview() {
    use crate::app::input::context_menu::MenuCommand::{Copy, Cut, SelectAll};
    use plinth_core::Selection;
    let source = "**甲**乙";
    let (mut app, _dir) = preview_case("split-context", source);
    app.set_preview_mode(PreviewMode::Split);
    for (command, locked) in [
        (SelectAll, false),
        (Copy, false),
        (Cut, false),
        (Copy, true),
    ] {
        app.editor.active_mut().unwrap().set_locked(locked);
        app.select(5, 0);
        settle(&mut app);
        let area = app.preview.markdown.area;
        right_click(&mut app, (area.x + area.w * 0.5, area.y + 32.0));
        app.run_menu_command(SelectAll);
        assert!(app.markdown_focused());
        assert!(app.markdown_selected_text().is_some());
        assert_eq!(app.replay_doc().selection, Selection::new(5, 0));

        let left = app.layout.text;
        let point = (
            left.x + 3.0 * app.metrics.cell,
            left.y + app.fonts.line_height * 0.5,
        );
        right_click(&mut app, point);
        assert!(menu_commands(&app).contains(&(Cut, !locked)));
        assert_eq!(app.replay_doc().selection, Selection::new(5, 0));
        app.run_menu_command(command);
        if command == SelectAll {
            assert_eq!(
                app.replay_doc().selection.range(),
                0..source.chars().count()
            );
        } else {
            assert_eq!(app.clipboard.copied.as_deref(), Some("**甲**"));
            if command == Cut {
                assert_eq!(doc_text(&app), "乙");
                Undo.apply(&mut app);
            }
            assert_eq!(app.replay_doc().selection, Selection::new(5, 0));
        }
        assert_eq!(doc_text(&app), source);
        assert!(!app.markdown_focused());
        assert!(app.preview.markdown.selection.is_none());
    }
}

#[test]
fn a_context_click_preserves_a_reversed_selection_in_reading_order() {
    use crate::app::input::context_menu::MenuCommand;
    let src = "首\n\n甲乙丙丁\n\n尾";
    let (mut app, _dir) = open_case("context-reversed", src, "首", setup);
    app.select(7, 3);
    settle(&mut app);
    let selected = app.markdown_point().unwrap();
    let pt = pixel(&app, src.find('丙').unwrap());
    app.clipboard.copied = Some("替".into());
    app.context_click(pt.0, pt.1);
    assert_eq!(app.markdown_point(), Some(selected));
    app.run_menu_command(MenuCommand::Paste);
    assert_eq!(doc_text(&app), "首\n\n替\n\n尾");
    Undo.apply(&mut app);
    assert_eq!(doc_text(&app), src);
    assert_eq!(app.replay_doc().selection, selected.selection);
}

#[test]
fn a_cleared_candidate_cannot_return_with_a_second_click() {
    for cleared in [false, true] {
        let src = "甲乙\n\n丙丁";
        let (mut app, _dir) = open_case("ime-click-out-and-back", src, "甲", setup);
        let away = pixel(&app, src.find('丁').unwrap());
        let home = pixel(&app, src.find('乙').unwrap());
        let before = stamp(&app);
        Preedit("pin").apply(&mut app);
        if cleared {
            Preedit("").apply(&mut app);
        }
        click(&mut app, away);
        assert_eq!(with_caret(&app), "甲乙\n\n丙|丁");
        if !cleared {
            Preedit("").apply(&mut app);
        }
        click(&mut app, home);
        assert_eq!(with_caret(&app), "甲|乙\n\n丙丁");
        ImeCommit("旧").apply(&mut app);
        assert_eq!(stamp(&app), before);
        assert_eq!(with_caret(&app), "甲|乙\n\n丙丁");
        Commit("新").apply(&mut app);
        assert_eq!(with_caret(&app), "甲新|乙\n\n丙丁");
    }
}

#[test]
fn dragging_a_selection_out_and_back_never_restores_a_cleared_candidate() {
    let src = "甲乙丙丁";
    let (mut app, _dir) = open_case("ime-drag-round-trip", src, "甲", setup);
    let (x, y) = pixel(&app, src.find('乙').unwrap());
    let (right, baseline) = pixel(&app, src.find('丁').unwrap());
    let before = stamp(&app);
    Preedit("pin").apply(&mut app);
    Preedit("").apply(&mut app);
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(with_caret(&app), "甲|乙丙丁");
    app.on_mouse_move(right, baseline);
    assert_eq!(
        app.replay_doc().selection,
        plinth_core::Selection::new(1, 3)
    );
    app.on_mouse_move(x, y);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(app.replay_doc().selection, plinth_core::Selection::point(1));
    ImeCommit("旧").apply(&mut app);
    assert_eq!(stamp(&app), before);
    assert_eq!(with_caret(&app), "甲|乙丙丁");
    Commit("新").apply(&mut app);
    assert_eq!(with_caret(&app), "甲新|乙丙丁");
}

/// 前一个字和下一个拼音之间可能来不及画一帧。鼠标始终从已经
/// 显示出星号的同一帧开始，只选中文字，替换应保留两侧的星号。
#[test]
fn dragging_visible_emphasis_during_composition_keeps_the_visible_markers() {
    for draw_between in [true, false] {
        let (mut app, _dir) = open_case("ime-shown", "前 **甲乙** 后", "甲", setup);
        Commit("中").apply(&mut app);
        if draw_between {
            assert_live_settled(&mut app);
        }
        Preedit("z").apply(&mut app);
        assert_live_settled(&mut app);
        let md = &app.preview.markdown;
        let laid = md.session.layout.as_ref().unwrap();
        assert_eq!(laid.full_text().trim(), "前 **甲中z乙** 后");
        let a = "前 **";
        let b = "前 **甲中乙";
        let left = pixel(&app, a.len());
        let right = pixel(&app, b.len());
        let original = stamp(&app);
        app.on_mouse_move(right.0, right.1);
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_move(left.0, left.1);
        app.on_mouse_up(MouseButton::Left);
        assert_eq!(stamp(&app), original);
        let expected = a.chars().count()..b.chars().count();
        assert_eq!(app.replay_doc().selection.range(), expected);
        assert_eq!(
            app.markdown_operation_range(),
            Some(expected),
            "前一字曾单独绘制={draw_between}"
        );
        Commit("新").apply(&mut app);
        assert_eq!(with_caret(&app), "前 **新|** 后");
        Undo.apply(&mut app);
        assert_eq!(doc_text(&app), "前 **甲中乙** 后");
    }
}
