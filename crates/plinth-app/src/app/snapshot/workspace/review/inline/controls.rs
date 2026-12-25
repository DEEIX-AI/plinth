//! Use actual mouse dispatch and painted hit boxes, including the motion
//! between the change the user reads and the button they click.
use super::*;

fn resize(app: &mut App, width: f32) {
    app.frame.renderer =
        Some(Renderer::offscreen(width, 620.0, SCALE, app.palette.frame_bg, None, None).unwrap());
    settle(app);
}

fn hit_rect(app: &App, action: Review) -> Rect {
    let state = &app.history.changes;
    state
        .inline
        .hits
        .iter()
        .find(|(_, a)| *a == action)
        .map(|h| h.0)
        .or_else(|| {
            state
                .sidebar
                .iter()
                .find(|c| c.action == Some(action))
                .map(|c| c.clip)
        })
        .unwrap_or_else(|| panic!("missing {action:?}"))
}

fn middle(r: Rect) -> (f32, f32) {
    (r.x + r.w * 0.5, r.y + r.h * 0.5)
}

#[test]
fn crossing_other_bands_on_the_way_to_the_toolbar_never_retargets_a_decision() {
    let old = "# Travel\n\nOld A\n\nUntouched A\n\nOld B\n\nUntouched B\n\nOld C\n\nEnd.\n";
    let new = old.replace("Old", "New");
    for (name, action) in [
        ("dock-restore", Review::RestoreHunk),
        ("dock-keep", Review::KeepHunk),
    ] {
        let (mut app, store, path) = article(name, old, &new);
        resize(&mut app, 680.0);
        let inline = &app.history.changes.inline;
        assert!(inline.docked);
        let start = middle(inline.bands.iter().rev().find(|(_, i)| *i == 2).unwrap().0);
        click(&mut app, start);
        settle(&mut app);
        assert_eq!(app.history.changes.inline.visible, Some(2));
        let goal = middle(hit_rect(&app, action));
        let mut crossed = [false; 2];
        for step in 1..=28 {
            let t = step as f32 / 28.0;
            let x = start.0 * (1.0 - t) + t * goal.0;
            let y = start.1 * (1.0 - t) + t * goal.1;
            app.on_mouse_move(x, y);
            for (band, i) in &app.history.changes.inline.bands {
                if *i < 2 && band.contains(x, y) {
                    crossed[*i] = true;
                }
            }
            assert_eq!(app.history.changes.inline.active, Some(2));
        }
        assert_eq!(crossed, [true, true]);
        paint(&mut app);
        click(&mut app, goal);
        settle(&mut app);
        let c = &app.history.changes.snapshot.report.changes[0];
        let baseline = store.text(c.before.as_deref().unwrap()).unwrap();
        let disk = fs::read_to_string(&path).unwrap();
        if action == Review::KeepHunk {
            assert_eq!(baseline, old.replace("Old C", "New C"));
            assert_eq!(disk, new);
        } else {
            assert_eq!(baseline, old);
            assert_eq!(disk, new.replace("New C", "Old C"));
        }
    }
}

#[test]
fn toggle_keeps_its_hit_box_across_hidden_and_long_changes() {
    let old = format!("Old first\n\nStable\n\n{}", "Old row\n".repeat(20));
    let (mut app, _, _) = article("toggle-seat", &old, &old.replace("Old", "New"));
    for width in [1500.0, 680.0, 424.0] {
        resize(&mut app, width);
        let toggle = hit_rect(&app, Review::ToggleInline);
        click_target(&mut app, Review::NextHunk);
        for hidden in [false, true, false] {
            assert_eq!(app.history.changes.inline.hidden, hidden);
            assert_eq!(hit_rect(&app, Review::ToggleInline), toggle);
            let (x, y) = middle(toggle);
            assert_eq!(
                app.history.changes.hit(x, y),
                Some(Some(Review::ToggleInline))
            );
            if !hidden && app.history.changes.inline.visible.is_some() {
                assert!(
                    hit_rect(&app, Review::KeepHunk).y >= app.layout.editor.y
                        || hit_rect(&app, Review::KeepHunk).right() <= toggle.x
                );
            }
            press(&mut app, toggle);
            settle(&mut app);
        }
        click_target(&mut app, Review::ToggleInline);
    }
}

#[test]
fn raised_terminal_preserves_review_and_shortcuts_in_short_panes() {
    let old = "Old spring morning.\n\nSunset\n";
    let (mut app, _, path) = article("short-review", old, &old.replace("Old", "New"));
    app.terminal.open = true;
    app.terminal.height = 2000.0;
    for width in [360.0, 400.0, 460.0, 500.0, 680.0] {
        resize(&mut app, width);
        let s = &app.history.changes.inline;
        assert!(s.layout.is_some() && s.docked);
        assert!(app.visible_hunk().is_some());
        for action in [
            Review::RestoreHunk,
            Review::KeepHunk,
            Review::ToggleInline,
            Review::PrevHunk,
            Review::NextHunk,
        ] {
            let r = hit_rect(&app, action);
            assert!(
                r.w >= 22.0 && r.h >= 22.0 && r.bottom() <= app.layout.editor.y,
                "{action:?} {r:?}"
            );
            let (x, y) = middle(r);
            assert_eq!(app.history.changes.hit(x, y), Some(Some(action)));
        }
        if width == 400.0 {
            shoot(&mut app, "review-short-terminal");
        }
    }
    resize(&mut app, 400.0);
    app.focus = crate::app::Focus::Editor;
    chord(&mut app, NamedKey::Backspace, false);
    assert_eq!(fs::read_to_string(&path).unwrap(), old);
}

#[test]
fn hovering_review_controls_starts_timer_and_paints_label() {
    let (mut app, _, _) = article("review-hover", "Old text\n", "New text\n");
    for action in [
        Review::Open(0),
        Review::PrevHunk,
        Review::NextHunk,
        Review::ToggleInline,
        Review::RestoreHunk,
        Review::KeepHunk,
    ] {
        app.dismiss_tooltip();
        app.on_mouse_move(-10.0, -10.0);
        let (x, y) = middle(hit_rect(&app, action));
        app.on_mouse_move(x, y);
        app.redraw();
        assert!(app.overlays.tooltip.since.is_some(), "{action:?}");
        app.overlays.tooltip.since =
            Some(web_time::Instant::now() - std::time::Duration::from_secs(1));
        paint(&mut app);
        let last = app.overlays.tooltip.last.borrow();
        let (rect, label, _) = last
            .as_ref()
            .unwrap_or_else(|| panic!("missing tooltip for {action:?}"));
        assert!(rect.contains(x, y) && !label.is_empty());
        if action == Review::Open(0) {
            assert!(label.contains("Notes.md"));
        }
    }
}

#[test]
fn docked_decisions_never_pin_the_bottom_strip_during_scroll() {
    let old = (0..38)
        .map(|i| format!("- Original {i}\n"))
        .collect::<String>();
    let (mut app, _, _) = article("dock-scroll", &old, &old.replace("Original", "Updated"));
    resize(&mut app, 680.0);
    app.on_mouse_move(-10.0, -10.0);
    app.tabs.opening.clear();
    app.redraw();
    for y in [32.0, 64.0, 96.0] {
        app.scroll_markdown_to(y);
        app.redraw();
        let m = &app.preview.markdown;
        let laid = m.session.layout.as_ref().unwrap();
        let s = &app.history.changes.inline;
        assert!(s.docked && s.visible.is_some());
        assert!(
            !s.scroll_state(m.area, laid.origin_y(m.area.y, m.scroll()), laid.key.base)
                .pinned
        );
        let renderer = app.frame.renderer.as_ref().unwrap();
        assert!(renderer.last_frame_moved());
        let pixels = renderer.image().unwrap().pixels.to_vec();
        app.frame.renderer.as_mut().unwrap().invalidate();
        app.redraw();
        assert!(pixels == app.frame.renderer.as_ref().unwrap().image().unwrap().pixels);
    }
}
