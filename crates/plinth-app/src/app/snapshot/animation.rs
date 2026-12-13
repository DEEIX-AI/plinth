//! 动画收尾的测试：动画在最后一帧绘制之前结束，避免画面停在接近终点的中间帧。

use std::time::Duration;

use super::*;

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
