use super::*;
use crate::app::input::keyboard::KeyPress;
use winit::event::ElementState;
use winit::keyboard::{Key, KeyLocation, ModifiersState, NamedKey, NativeKeyCode, PhysicalKey};

pub(super) fn settle(app: &mut App) {
    for _ in 0..4 {
        app.wait_for_markdown();
        app.preview.markdown.settle_animations();
        paint(app);
    }
}

fn article(name: &str, old: &str, new: &str) -> (App, ReviewStore, PathBuf) {
    let (mut app, store, root) = setup(name);
    let path = root.join("Notes.md");
    fs::write(&path, old).unwrap();
    refresh(&mut app, &store);
    fs::write(&path, new).unwrap();
    refresh(&mut app, &store);
    hit(&mut app, Review::Open(0));
    app.set_preview_mode(plinth_editor::PreviewMode::Preview);
    settle(&mut app);
    assert!(app.markdown_live());
    assert!(app.history.changes.inline.ready());
    (app, store, path)
}

fn click_target(app: &mut App, action: Review) {
    let r = app
        .history
        .changes
        .inline
        .hits
        .iter()
        .find(|(_, a)| *a == action)
        .unwrap_or_else(|| panic!("no {action:?} in {:?}", app.history.changes.inline.hits))
        .0;
    press(app, r);
    settle(app);
}

fn chord(app: &mut App, key: NamedKey, repeat: bool) {
    app.pointer.modifiers = ModifiersState::CONTROL | ModifiersState::ALT;
    app.on_key_press(
        &KeyPress {
            state: ElementState::Pressed,
            logical_key: Key::Named(key),
            physical_key: PhysicalKey::Unidentified(NativeKeyCode::Unidentified),
            location: KeyLocation::Standard,
            text: None,
            repeat,
        },
        "",
        None,
    );
    app.pointer.modifiers = ModifiersState::empty();
}

#[test]
fn review_actions_clear_the_article_and_stay_in_their_own_hit_regions() {
    let old = "# Spring\n\nThe first paragraph.\n\nThe next paragraph.\n";
    let (mut app, _, _) = article("inline-controls", old, &old.replace("first", "second"));
    for (width, name) in [
        (1500.0, "inline-margin"),
        (680.0, "inline-compact"),
        (424.0, "inline-narrow-dark"),
    ] {
        if width < 500.0 {
            app.apply_theme(ThemeChoice::Dark);
        }
        app.frame.renderer = Some(
            plinth_render::Renderer::offscreen(
                width,
                720.0,
                SCALE,
                app.palette.frame_bg,
                None,
                None,
            )
            .unwrap(),
        );
        settle(&mut app);
        shoot(&mut app, name);
        let state = &app.history.changes;
        let inline = &state.inline;
        let band = inline.anchor.unwrap();
        let button = |a| {
            inline
                .hits
                .iter()
                .find(|(_, action)| *action == a)
                .unwrap()
                .0
        };
        let prev = button(Review::PrevHunk);
        let next = button(Review::NextHunk);
        assert!(prev.right() <= next.x);
        let file = state
            .buttons
            .iter()
            .find(|c| c.action == Some(Review::Restore))
            .unwrap()
            .rect;
        assert!(next.right() <= file.x || next.bottom() <= file.y || file.bottom() <= next.y);
        for action in [Review::RestoreHunk, Review::KeepHunk] {
            let r = button(action);
            assert!(r.w >= 24.0 && r.h >= 22.0);
            if width > 1000.0 {
                assert!(r.x >= band.right());
                assert!(r.right() < app.layout.editor.right() - crate::theme::SCROLLBAR_HIT);
            } else {
                assert!(r.bottom() <= app.layout.editor.y);
                assert!(r.right() <= button(Review::ToggleInline).x);
            }
            assert_eq!(
                state.hit(r.x + r.w / 2.0, r.y + r.h / 2.0),
                Some(Some(action))
            );
        }
    }
    click_target(&mut app, Review::ToggleInline);
    assert!(
        app.history
            .changes
            .inline
            .hits
            .iter()
            .all(|(_, action)| !matches!(action, Review::RestoreHunk | Review::KeepHunk))
    );
}

#[test]
fn inline_yaml_and_prose_stay_out_of_the_buffer_and_approve_independently() {
    let old = "---\ntitle: 旅行手记\nupdated: 2026-12-17\n---\n\n# 冬日旅行\n\n- **时间**  早上 8:00 出发，乘坐 [渡轮](https://example.com)。\n\n沿海岸散步。\n\n午后去图书馆。\n";
    let new = old
        .replace("12-17", "12-18")
        .replace("8:00", "9:30")
        .replace("图书馆", "美术馆");
    let (mut app, store, path) = article("inline-yaml", old, &new);
    shoot(&mut app, "inline-yaml");
    app.config.markdown_front_matter_view = Some(plinth_config::FrontMatterView::Hidden);
    settle(&mut app);
    assert!(app.visible_hunk().is_some());
    shoot(&mut app, "inline-yaml-hidden");
    app.config.markdown_front_matter_view = None;
    settle(&mut app);
    let s = &app.history.changes.inline;
    assert_eq!(s.visible, Some(0));
    assert_eq!(s.cards.len(), 3);
    assert_eq!(s.cards[0].background.len(), 2);
    assert!(s.cards[0].words.iter().any(|(_, added)| *added));
    assert!(s.cards[0].words.iter().any(|(_, added)| !*added));
    assert!(!s.cards[1].words.is_empty());
    assert!(!app.preview.markdown.full_text().unwrap().contains("8:00"));
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string(),
        new
    );
    assert!(!app.editor.active().unwrap().is_dirty());
    let doc = app.editor.active_mut().unwrap();
    let saved = doc.selection;
    doc.selection = plinth_core::Selection::new(0, new.chars().count());
    assert!(app.run_action(Action::MarkdownCopy));
    assert_eq!(app.clipboard.copied.as_deref(), Some(new.as_str()));
    app.editor.active_mut().unwrap().selection = saved;
    click_target(&mut app, Review::NextHunk);
    assert_eq!(app.history.changes.inline.visible, Some(1));
    shoot(&mut app, "inline-list");
    click_target(&mut app, Review::KeepHunk);
    assert_eq!(fs::read_to_string(&path).unwrap(), new);
    let change = &app.history.changes.snapshot.report.changes[0];
    assert_eq!(
        store.text(change.before.as_deref().unwrap()).unwrap(),
        old.replace("8:00", "9:30")
    );
    assert!(app.visible_hunk().is_none());
    // The real scan temporarily removes the review bar after every decision.
    app.history.changes.bar = Default::default();
    app.prepare_inline_review();
    refresh(&mut app, &store);
    settle(&mut app);
    chord(&mut app, NamedKey::Backspace, false);
    assert_eq!(fs::read_to_string(&path).unwrap(), new);
    assert!(app.visible_hunk().is_none());
    click_target(&mut app, Review::NextHunk);
    assert_eq!(app.history.changes.inline.visible, Some(0));
    click_target(&mut app, Review::RestoreHunk);
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        new.replace("12-18", "12-17")
    );
    assert_eq!(
        app.history
            .changes
            .inline
            .data
            .as_ref()
            .unwrap()
            .hunks
            .len(),
        1
    );
    assert!(
        store
            .revisions(&path)
            .unwrap()
            .iter()
            .any(|r| r.kind == RevisionKind::BeforeRestore && store.text(&r.hash).unwrap() == new)
    );
    assert!(app.run_action(Action::Undo));
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string(),
        new
    );
}

#[test]
fn inline_navigation_disarms_shortcuts_offscreen_during_ime_and_when_hidden() {
    let gap = (0..55)
        .map(|i| format!("Paragraph {i}\n\n"))
        .collect::<String>();
    let old = format!("Old start\n\n{gap}Old end\n");
    let new = old.replace("Old", "New");
    let (mut app, _, path) = article("inline-scroll", &old, &new);
    assert!(app.visible_hunk().is_some());
    app.ime.preedit = "ni".into();
    chord(&mut app, NamedKey::Backspace, false);
    app.ime.preedit.clear();
    assert_eq!(fs::read_to_string(&path).unwrap(), new);
    let end = app.preview.markdown.max_scroll();
    app.scroll_markdown_to(end);
    assert!(app.visible_hunk().is_none());
    settle(&mut app);
    shoot(&mut app, "inline-offscreen");
    assert!(app.visible_hunk().is_none());
    chord(&mut app, NamedKey::Backspace, false);
    assert_eq!(fs::read_to_string(&path).unwrap(), new);
    click_target(&mut app, Review::Locate(1));
    assert_eq!(app.history.changes.inline.visible, Some(1));
    click_target(&mut app, Review::ToggleInline);
    assert!(
        !app.preview
            .markdown
            .session
            .layout
            .as_ref()
            .unwrap()
            .has_widgets()
    );
    chord(&mut app, NamedKey::Backspace, false);
    assert_eq!(fs::read_to_string(&path).unwrap(), new);
    click_target(&mut app, Review::ToggleInline);
    click_target(&mut app, Review::Locate(1));
    chord(&mut app, NamedKey::Backspace, true);
    assert_eq!(fs::read_to_string(&path).unwrap(), new);
    chord(&mut app, NamedKey::Backspace, false);
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        new.replace("New end", "Old end")
    );
}

#[test]
fn inline_insert_and_eof_delete_reject_stale_disk() {
    let (mut app, _, path) = article(
        "inline-eof",
        "A\nAnchor 1\nAnchor 2\nAnchor 3\nLost\n",
        "A\nAdded\nAnchor 1\nAnchor 2\nAnchor 3\n",
    );
    shoot(&mut app, "inline-eof");
    assert_eq!(app.history.changes.inline.cards.len(), 2);
    assert_eq!(app.history.changes.inline.cards[0].height, 0.0);
    assert!(app.history.changes.inline.cards[1].height > 0.0);
    let old_band = app
        .history
        .changes
        .inline
        .bands
        .iter()
        .find(|(_, i)| *i == 1)
        .unwrap()
        .0;
    app.on_mouse_move(old_band.x + 10.0, old_band.y + 8.0);
    settle(&mut app);
    assert_eq!(app.history.changes.inline.visible, Some(0));
    click(&mut app, (old_band.x + 10.0, old_band.y + 8.0));
    settle(&mut app);
    assert_eq!(app.history.changes.inline.visible, Some(1));
    click_target(&mut app, Review::PrevHunk);
    assert!(app.visible_hunk().unwrap().old.is_empty());
    click_target(&mut app, Review::NextHunk);
    assert!(app.visible_hunk().unwrap().new.is_empty());
    fs::write(&path, "Concurrent change").unwrap();
    chord(&mut app, NamedKey::Backspace, false);
    assert_eq!(fs::read_to_string(&path).unwrap(), "Concurrent change");
}

#[test]
fn inline_mixed_save_and_keyboard_keep_leave_manual_paragraph_alone() {
    let old = "# Heading\n\nBefore\n\nBottom\n";
    let new = old.replace("Before", "After");
    let (mut app, store, path) = article("inline-mixed", old, &new);
    let doc = app.editor.active_mut().unwrap();
    doc.selection = plinth_core::Selection::point(doc.text().end_pos());
    app.run_source_edit(Command::Paste("Manual\n".into()));
    assert!(app.visible_hunk().is_none());
    settle(&mut app);
    assert!(app.history.changes.inline.hits.is_empty());
    assert!(app.run_action(Action::Save));
    refresh(&mut app, &store);
    settle(&mut app);
    let c = &app.history.changes.snapshot.report.changes[0];
    assert_eq!(
        store.text(c.before.as_ref().unwrap()).unwrap(),
        format!("{old}Manual\n")
    );
    assert_eq!(app.visible_hunk().unwrap().new, 2..3);
    chord(&mut app, NamedKey::Enter, false);
    settle(&mut app);
    assert_eq!(fs::read_to_string(path).unwrap(), format!("{new}Manual\n"));
    assert!(app.history.changes.snapshot.report.changes.is_empty());
    assert!(app.visible_hunk().is_none());
    assert!(
        !app.preview
            .markdown
            .session
            .layout
            .as_ref()
            .unwrap()
            .has_widgets()
    );
}

#[test]
fn inline_long_single_change_has_one_target_even_after_scrolling() {
    let old = (0..80)
        .map(|n| format!("- Original line {n}\n"))
        .collect::<String>();
    let new = old.replace("Original", "Replacement");
    let (mut app, _, path) = article("inline-long", &old, &new);
    assert_eq!(app.visible_hunk().unwrap().new.len(), 80);
    let mid = app.preview.markdown.max_scroll() * 0.55;
    app.scroll_markdown_to(mid);
    settle(&mut app);
    assert_eq!(app.visible_hunk().unwrap().old.len(), 80);
    shoot(&mut app, "inline-long");
    chord(&mut app, NamedKey::Backspace, false);
    settle(&mut app);
    assert_eq!(fs::read_to_string(path).unwrap(), old);
    assert!(app.visible_hunk().is_none());
    // The last hunk disappeared while the physical Backspace key is held.
    let doc = app.editor.active_mut().unwrap();
    doc.selection = plinth_core::Selection::point(doc.text().end_pos());
    chord(&mut app, NamedKey::Backspace, true);
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string(),
        old
    );
    assert!(!app.editor.active().unwrap().is_dirty());
}

#[test]
fn inline_reverting_entirely_removed_body_works_in_empty_document() {
    let (mut app, _, path) = article("inline-empty", "Original\n", "");
    assert!(app.visible_hunk().unwrap().new.is_empty());
    click_target(&mut app, Review::RestoreHunk);
    assert_eq!(fs::read_to_string(path).unwrap(), "Original\n");
}

#[test]
fn inline_new_file_requires_trash_confirmation() {
    let (mut app, store, root) = setup("inline-new");
    refresh(&mut app, &store);
    let path = root.join("New.md");
    fs::write(&path, "---\ntitle: 新文稿\n---\n\n# A new file\n").unwrap();
    refresh(&mut app, &store);
    hit(&mut app, Review::Open(0));
    app.set_preview_mode(plinth_editor::PreviewMode::Preview);
    app.trash = |file| fs::rename(file, file.parent().unwrap().parent().unwrap().join("Trash"));
    settle(&mut app);
    assert!(app.visible_hunk().is_none());
    assert!(app.history.changes.inline.nav.is_none());
    app.press_review(Review::RestoreHunk);
    assert!(app.overlays.alert.is_none());
    shoot(&mut app, "inline-new");
    hit(&mut app, Review::Restore);
    assert!(path.exists());
    answer(&mut app, 1);
    assert!(path.exists());
    settle(&mut app);
    hit(&mut app, Review::Restore);
    answer(&mut app, 0);
    assert!(!path.exists());
    assert_eq!(
        fs::read_to_string(root.parent().unwrap().join("Trash")).unwrap(),
        "---\ntitle: 新文稿\n---\n\n# A new file\n"
    );
}

#[test]
fn inline_restore_after_external_rename_preserves_the_pending_path() {
    let (mut app, store, root) = setup("inline-renamed");
    let old = root.join("First.md");
    let path = root.join("Second.md");
    fs::write(&old, "Before\n").unwrap();
    refresh(&mut app, &store);
    fs::rename(&old, &path).unwrap();
    refresh(&mut app, &store);
    fs::write(&path, "After\n").unwrap();
    refresh(&mut app, &store);
    hit(&mut app, Review::Open(0));
    app.set_preview_mode(plinth_editor::PreviewMode::Preview);
    settle(&mut app);
    click_target(&mut app, Review::RestoreHunk);
    assert_eq!(fs::read_to_string(&path).unwrap(), "Before\n");
    assert!(!old.exists());
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&path));
    assert_eq!(app.editor.active().unwrap().loaded_text(), Some("Before\n"));
    assert_eq!(app.history.changes.snapshot.report.changes.len(), 1);
    assert!(app.visible_hunk().is_none());
    assert!(app.run_action(Action::Undo));
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string(),
        "After\n"
    );
    assert_eq!(fs::read_to_string(path).unwrap(), "Before\n");
}

#[test]
fn inline_large_baseline_offers_only_file_actions() {
    let (mut app, store, root) = setup("inline-limit");
    let path = root.join("Large.md");
    fs::write(&path, "x".repeat(plinth_config::review::INLINE_LIMIT + 1)).unwrap();
    refresh(&mut app, &store);
    fs::write(&path, "A shorter article\n").unwrap();
    refresh(&mut app, &store);
    hit(&mut app, Review::Open(0));
    app.set_preview_mode(plinth_editor::PreviewMode::Preview);
    settle(&mut app);
    let state = &app.history.changes;
    assert!(state.snapshot.report.changes[0].whole_file);
    assert!(!state.inline.ready());
    assert!(state.inline.hits.is_empty());
    assert!(app.visible_hunk().is_none());
    assert!(app.review_ticket(Review::Keep).is_some());
    assert!(app.review_ticket(Review::RestoreHunk).is_none());
}

#[test]
fn review_scroll_matches_full_redraw_including_ticks_capsule_and_hidden_diff() {
    let old = (0..90).map(|i| format!("Line {i}\n\n")).collect::<String>();
    let new = old
        .replace("Line 2\n", "New start\n")
        .replace("Line 43\n", "New middle\n");
    check_scroll_pixels("inline-blit", &old, &new);
    let old = (0..38)
        .map(|i| format!("- Original {i}\n"))
        .collect::<String>();
    let new = old.replace("Original", "Updated");
    check_scroll_pixels("inline-blit-pinned", &old, &new);
}

fn check_scroll_pixels(name: &str, old: &str, new: &str) {
    let (mut app, _, _) = article(name, old, new);
    // Opening the file leaves a real hover on its tree row. Clear the
    // delayed path tooltip before comparing successive full-window frames.
    app.on_mouse_move(-10., -10.);
    app.dismiss_tooltip();
    app.tabs.opening.clear();
    app.redraw();
    for hidden in [false, true] {
        if hidden {
            app.press_review(Review::ToggleInline);
            settle(&mut app);
        }
        let mut moves = 0;
        for step in 0..32 {
            app.scroll_markdown_to((step.min(31 - step) * 64) as f32);
            app.redraw();
            let r = app.frame.renderer.as_ref().unwrap();
            moves += usize::from(r.last_frame_moved());
            let image = r.image().unwrap().pixels.to_vec();
            app.frame.renderer.as_mut().unwrap().invalidate();
            app.redraw();
            let reference = app.frame.renderer.as_ref().unwrap().image().unwrap();
            if image != reference.pixels {
                let i = image
                    .iter()
                    .zip(&reference.pixels)
                    .position(|(a, b)| a != b)
                    .unwrap();
                let w = reference.width as usize;
                panic!(
                    "{name} mismatch at step {step}, hidden={hidden}, pixel ({}, {})",
                    i % w,
                    i / w
                );
            }
        }
        assert!(moves > 18, "only {moves} moved frames, hidden={hidden}");
    }
}

#[test]
fn late_list_replacements_and_deletions_stay_next_to_their_rows() {
    let old = (1..=110)
        .map(|i| format!("{i}. Task {i}\n"))
        .collect::<String>();
    let new = old
        .replace("Task 90\n", "Updated 90\n")
        .replace("98. Task 98\n", "");
    let (mut app, _, path) = article("inline-late-list", &old, &new);
    let s = &app.history.changes.inline;
    assert_eq!(s.geometry.len(), 2);
    assert!(s.cards[0].runs.iter().any(|run| matches!(
        run,
        plinth_typeset::Item::Text {
            text,
            x,
            span: None,
            ..
        } if text.as_ref() == "90." && *x >= -s.cards[0].marker_overhang
    )));
    let (card, row) = s.geometry[0];
    let card = card.unwrap();
    let top = row.unwrap().0;
    assert!(card.y > app.layout.editor.h, "card {card:?}, row {row:?}");
    assert!(
        (0.0..32.0).contains(&(top - card.bottom())),
        "card {card:?}, row {row:?}"
    );
    assert!(s.geometry[1].0.unwrap().y > row.unwrap().1);
    assert!(app.visible_hunk().is_none());
    chord(&mut app, NamedKey::Backspace, false);
    assert_eq!(fs::read_to_string(&path).unwrap(), new);
    click_target(&mut app, Review::Locate(0));
    assert_eq!(app.visible_hunk().unwrap().new, 89..90);
    shoot(&mut app, "inline-late-list");
    click_target(&mut app, Review::NextHunk);
    assert_eq!(app.visible_hunk().unwrap().old, 97..98);
    click_target(&mut app, Review::RestoreHunk);
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        old.replace("Task 90\n", "Updated 90\n")
    );
}

#[test]
fn hidden_link_destinations_and_previous_task_states_are_read_only() {
    let old = "# Checklist\n\n- [x] 已核对\n\n[项目主页](https://old.example/path)\n\n未变的 [链接](https://unchanged.example) 在 8:00 打开。\n";
    let new = old
        .replace("[x]", "[ ]")
        .replace("old.example", "new.example")
        .replace("8:00", "9:30");
    let (mut app, _, path) = article("inline-links", old, &new);
    let cards = &app.history.changes.inline.cards;
    assert_eq!(cards.len(), 3);
    assert_eq!(cards[0].checks.len(), 1);
    assert!(cards[0].checks[0].1);
    let rows = |i: usize| {
        cards[i]
            .runs
            .iter()
            .filter_map(|item| match item {
                plinth_typeset::Item::Text { text, .. } => Some(text.as_ref()),
                _ => None,
            })
            .collect::<String>()
    };
    assert!(rows(1).contains(plinth_i18n::t!("workspace-review-old-link")));
    assert!(rows(1).contains(plinth_i18n::t!("workspace-review-new-link")));
    assert!(rows(1).contains("https://old.example/path"));
    assert!(rows(1).contains("https://new.example/path"));
    assert!(cards[1].words.iter().any(|(_, added)| *added));
    assert!(!rows(2).contains("https://unchanged.example"));
    click_target(&mut app, Review::NextHunk);
    shoot(&mut app, "inline-links");
    assert_eq!(
        app.editor.active().unwrap().loaded_text(),
        Some(new.as_str())
    );
    click_target(&mut app, Review::RestoreHunk);
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        new.replace("new.example", "old.example")
    );
}

mod controls;

#[test]
fn arrow_chords_navigate_and_escape_returns_to_writing_without_accepting() {
    let old = "Old A\n\nOne\n\nTwo\n\nOld B\n";
    let new = old.replace("Old", "New");
    let (mut app, store, path) = article("review-exit", old, &new);
    chord(&mut app, NamedKey::ArrowDown, false);
    settle(&mut app);
    assert_eq!(app.history.changes.inline.visible, Some(1));
    chord(&mut app, NamedKey::ArrowUp, false);
    settle(&mut app);
    assert_eq!(app.history.changes.inline.visible, Some(0));
    app.on_key_press(
        &KeyPress {
            state: ElementState::Pressed,
            logical_key: Key::Named(NamedKey::Escape),
            physical_key: PhysicalKey::Unidentified(NativeKeyCode::Unidentified),
            location: KeyLocation::Standard,
            text: None,
            repeat: false,
        },
        "",
        None,
    );
    settle(&mut app);
    assert!(app.history.changes.inline.nav.is_none());
    assert!(app.visible_hunk().is_none());
    assert!(app.history.changes.buttons.is_empty());
    assert_eq!(store.reconcile(None).unwrap().changes.len(), 1);
    assert_eq!(fs::read_to_string(path).unwrap(), new);
    hit(&mut app, Review::Open(0));
    settle(&mut app);
    assert!(app.visible_hunk().is_some());
}
