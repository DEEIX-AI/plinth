//! 动画的测试辅助：固定时长的时钟。

use super::*;

impl Clock {
    /// 创建已用时间固定为 `at` 的时钟，仅用于测试。
    pub(in crate::app) fn frozen(at: Duration, duration: Duration) -> Clock {
        Clock {
            frozen: Some(at),
            ..Clock::new(duration)
        }
    }
}

#[test]
fn caret_glide_tracks_exp_smoothing_scroll_and_snaps() {
    let mut glide = CaretGlide::default();
    let t0 = Instant::now();
    let doc1 = Some(plinth_editor::DocumentId(1));
    let ctx = (doc1, 0, false, (1280.0, 800.0));

    // Initial placement snaps immediately.
    let first = glide.step((100.0, 40.0, 20.0), (0.0, 0.0), ctx, true, t0);
    assert_eq!(first, (100.0, 40.0, 20.0));
    assert!(!glide.is_gliding());

    // Short move starts exponential glide (`tau = 0.036s`).
    let t1 = t0 + Duration::from_millis(18);
    let mid = glide.step((160.0, 64.0, 20.0), (0.0, 0.0), ctx, true, t1);
    assert!(glide.is_gliding());
    assert!(mid.0 > 110.0 && mid.0 < 150.0);
    assert!(mid.1 > 44.0 && mid.1 < 60.0);

    // Pure viewport scroll compensates `cur` so caret stays glued to its text line without lag.
    let settled_target = (160.0, 64.0, 20.0);
    let mut now = t1;
    for _ in 0..20 {
        now += Duration::from_millis(16);
        let _ = glide.step(settled_target, (0.0, 0.0), ctx, true, now);
    }
    assert!(!glide.is_gliding());
    let scrolled = glide.step(
        (160.0, 34.0, 20.0),
        (0.0, 30.0),
        ctx,
        true,
        now + Duration::from_millis(16),
    );
    assert_eq!(scrolled, (160.0, 34.0, 20.0));
    assert!(!glide.is_gliding());

    // Long jump (> 640px) snaps cleanly.
    let far = glide.step(
        (160.0, 900.0, 20.0),
        (0.0, 30.0),
        ctx,
        true,
        now + Duration::from_millis(32),
    );
    assert_eq!(far, (160.0, 900.0, 20.0));
    assert!(!glide.is_gliding());

    // Switching document snaps immediately.
    let doc2_ctx = (
        Some(plinth_editor::DocumentId(2)),
        0,
        false,
        (1280.0, 800.0),
    );
    let switched = glide.step(
        (40.0, 40.0, 20.0),
        (0.0, 0.0),
        doc2_ctx,
        true,
        now + Duration::from_millis(48),
    );
    assert_eq!(switched, (40.0, 40.0, 20.0));
    assert!(!glide.is_gliding());
}

#[test]
fn menu_pill_glide_applies_lead_in_and_snaps_on_context_change() {
    let mut pill = MenuPillGlide::default();
    assert_eq!(pill.step(1, 20.0, 24.0, true), (20.0, 24.0));
    assert!(!pill.animating());

    // Stepping to row 3 starts 100ms glide with 25% first-frame lead-in.
    let (y, h) = pill.step(1, 68.0, 24.0, true);
    assert!(pill.animating());
    assert!(
        (y - 32.0).abs() < 2.0,
        "expected ~25% lead-in near 32, got {y}"
    );
    assert_eq!(h, 24.0);

    // Changing menu key snaps directly to the new target.
    assert_eq!(pill.step(2, 120.0, 28.0, true), (120.0, 28.0));
    assert!(!pill.animating());

    // Reduced motion snaps directly without animating.
    assert_eq!(pill.step(2, 180.0, 28.0, false), (180.0, 28.0));
    assert!(!pill.animating());
}
