//! 动画收尾的测试：动画在最后一帧绘制之前结束，避免画面停在接近终点的中间帧。

use std::time::Duration;

use super::*;

#[test]
fn idle_redraw_stops_when_a_note_replaces_a_waiting_folder() {
    use crate::app::workspace::library::{FolderTransition, NavDirection, OutgoingLayer};

    let dir = sample_folder("idle-folder");
    let mut app = app_with(&dir, false);
    app.panels.sidebar.legacy_chrome = false;
    app.browse_library();
    // 没有原生窗口时不会自动创建过渡，模拟目录首批卡片还没到达。
    app.library.transition = Some(FolderTransition::new_waiting(
        NavDirection::Enter,
        None,
        None,
        OutgoingLayer::None,
    ));
    assert!(app.library_shown() && app.animating());

    let note = dir.join("note.md");
    std::fs::write(&note, "# Note\n").unwrap();
    app.open_path(&note);
    app.wait_for_markdown();
    app.redraw();
    assert!(!app.library_shown());
    assert!(app.library.transition.is_none());
    assert!(app.frame.next_frame.is_none());
}

#[test]
fn idle_redraw_stops_when_a_cloud_transfer_loses_focus() {
    use crate::app::lifecycle::FrameDamage;
    use crate::app::workspace::cloud::CloudStatus;

    let dir = sample_folder("idle-cloud");
    let mut app = app_with(&dir, false);
    app.panels.sidebar.legacy_chrome = false;
    app.config.ui_animations = Some(true);
    let badge = Rect::new(24.0, 32.0, 16.0, 18.0);
    let now = web_time::Instant::now();
    for status in [CloudStatus::Uploading, CloudStatus::Downloading] {
        app.window.focused = true;
        app.frame.dirty = false;
        app.frame.damage = FrameDamage::Idle;
        app.hits.cloud_badges = vec![
            (badge, status),
            (Rect::default(), status),
            (Rect::new(24.0, 64.0, 16.0, 18.0), CloudStatus::OnlineOnly),
        ];
        let due = app.cloud_badge_tick(now).expect("visible transfer");
        assert!(due > now && !app.frame.dirty);
        assert!(app.cloud_badge_tick(due).unwrap() > due);
        assert!(matches!(&app.frame.damage, FrameDamage::Partial(rects) if rects == &[badge]));

        app.window.focused = false;
        app.frame.dirty = false;
        app.schedule_frame(due);
        assert!(app.frame.next_frame.is_none(), "{status:?}");
        assert!(app.cloud_badge_tick(due + Duration::from_secs(1)).is_none());
        assert!(!app.frame.dirty);
    }
    app.window.focused = true;
    app.config.ui_animations = Some(false);
    assert!(app.cloud_badge_tick(now).is_none());
    app.config.ui_animations = Some(true);
    app.hits.cloud_badges.clear();
    assert!(app.cloud_badge_tick(now).is_none());
}

#[test]
fn finished_animations_are_settled_before_the_last_frame() {
    let dir = sample_folder("animation-settle");
    let mut app = app_with(&dir, false);
    let at = |ms, duration| Clock::frozen(Duration::from_millis(ms), duration);

    // 动画尚未结束：保留状态，并继续安排下一帧。
    app.panels.sidebar.motion = Some(SidebarMotion {
        from: 0.0,
        clock: at(100, SIDEBAR_ANIMATION),
    });
    app.overlays.picker.motion = Some(PickerMotion {
        from: 100.0,
        to: 50.0,
        clock: at(159, PICKER_ANIMATION),
    });
    app.settle_animations();
    assert!(app.panels.sidebar.motion.is_some() && app.overlays.picker.motion.is_some());
    assert!(app.animating());

    // 动画已结束：在绘制前清除状态，使最后一帧画在终点位置，而不是停在接近终点的中间帧。
    app.panels.sidebar.motion = Some(SidebarMotion {
        from: 0.0,
        clock: at(200, SIDEBAR_ANIMATION),
    });
    app.overlays.picker.motion = Some(PickerMotion {
        from: 100.0,
        to: 50.0,
        clock: at(160, PICKER_ANIMATION),
    });
    app.panels.tree.motion = Some(TreeMotion {
        parent: 0,
        count: 1,
        expanding: true,
        removed: Vec::new(),
        clock: at(160, TREE_ANIMATION),
    });
    app.settle_animations();
    assert!(app.panels.sidebar.motion.is_none() && app.overlays.picker.motion.is_none());
    assert!(app.panels.tree.motion.is_none());
    assert!(!app.animating());

    // 没有窗口（测试环境）时不启动动画，界面直接到达终点。
    assert!(app.clock(TREE_ANIMATION).is_none());

    let _ = std::fs::remove_dir_all(&dir);
}
