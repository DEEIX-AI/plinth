//! 动画收尾的测试：动画在最后一帧绘制之前结束，避免画面停在接近终点的中间帧。

use std::time::Duration;

use super::*;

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
    let status = CloudStatus::Downloading;
    app.window.focused = true;
    app.frame.dirty = false;
    app.frame.damage = FrameDamage::Idle;
    app.hits.cloud_badges.clear();
    app.hits.cloud_badges.push(badge, status);
    app.hits.cloud_badges.push(Rect::default(), status);
    app.hits
        .cloud_badges
        .push(Rect::new(24.0, 64.0, 16.0, 18.0), CloudStatus::OnlineOnly);
    let due = app.cloud_badge_tick(now).expect("visible transfer");
    assert!(due > now && !app.frame.dirty);
    assert!(app.cloud_badge_tick(due).unwrap() > due);
    assert!(matches!(&app.frame.damage, FrameDamage::Partial(rects) if rects == &[badge]));

    app.window.focused = false;
    app.frame.dirty = false;
    app.schedule_frame(due);
    assert!(app.frame.next_frame.is_none());
    assert!(app.cloud_badge_tick(due + Duration::from_secs(1)).is_none());
    assert!(!app.frame.dirty);
    app.window.focused = true;
    app.config.ui_animations = Some(false);
    assert!(app.cloud_badge_tick(now).is_none());
    app.config.ui_animations = Some(true);
    app.hits.cloud_badges.clear();
    app.hits.cloud_badges.push(badge, CloudStatus::OnlineOnly);
    assert!(app.cloud_badge_tick(now).is_none());
}

#[test]
fn finished_animations_are_settled_before_the_last_frame() {
    use crate::app::animation::{MOTION_BASE, SegmentGroup};
    use plinth_editor::DocumentId;
    let dir = sample_folder("animation-settle");
    let mut app = app_with(&dir, false);
    let at = |ms, duration| Clock::frozen(Duration::from_millis(ms), duration);

    // 同一文档的不同控件、不同文档的同一控件都不应继承上一次过渡。
    let preview = SegmentGroup::Preview(DocumentId(1));
    app.motion.segment_fade = Some((preview, 2, at(60, MOTION_BASE)));
    app.settle_animations();
    assert!(app.animating());
    assert_eq!(app.motion.fade(preview).unwrap().from, 2);
    assert!(app.motion.fade(SegmentGroup::Base(DocumentId(1))).is_none());
    assert!(
        app.motion
            .fade(SegmentGroup::Preview(DocumentId(2)))
            .is_none()
    );
    app.motion.segment_fade = Some((preview, 2, at(150, MOTION_BASE)));
    app.settle_animations();
    assert!(app.motion.fade(preview).is_none());
    assert!(!app.animating());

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
