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
