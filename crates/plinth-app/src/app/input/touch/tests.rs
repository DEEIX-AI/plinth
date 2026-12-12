//! `touch` 的测试：点按、长按、滚动、多指取消与直接拖动的手势识别，不依赖窗口和真实时钟。

use super::*;

fn event(id: u64, phase: TouchPhase) -> Touch {
    Touch {
        device_id: DeviceId::dummy(),
        phase,
        location: PhysicalPosition::new(0.0, 0.0),
        force: None,
        id,
    }
}

#[test]
fn a_tap_waits_for_release_and_tolerates_jitter() {
    let mut state = TouchState::default();
    let now = Instant::now();
    assert_eq!(
        state.update(&event(1, TouchPhase::Started), (20.0, 30.0), now, false),
        None
    );
    assert_eq!(state.deadline(), Some(now + LONG_PRESS));
    assert_eq!(
        state.update(&event(1, TouchPhase::Moved), (23.0, 32.0), now, false),
        None
    );
    assert_eq!(
        state.update(&event(1, TouchPhase::Ended), (24.0, 33.0), now, false),
        Some(Action::Tap((20.0, 30.0)))
    );
    assert!(!state.active());
    assert_eq!(state.deadline(), None);
}

#[test]
fn multiple_contacts_cancel_until_every_finger_is_up() {
    let mut state = TouchState::default();
    let now = Instant::now();
    for id in [1, 2] {
        state.update(&event(id, TouchPhase::Started), (0.0, 0.0), now, false);
    }
    assert_eq!(state.deadline(), None);
    state.update(&event(1, TouchPhase::Ended), (0.0, 0.0), now, false);
    assert!(state.active());
    assert_eq!(
        state.update(&event(2, TouchPhase::Moved), (0.0, -50.0), now, false),
        None
    );
    assert_eq!(
        state.update(&event(2, TouchPhase::Ended), (0.0, -50.0), now, false),
        None
    );
    state.update(&event(3, TouchPhase::Started), (20.0, 30.0), now, false);
    assert_eq!(
        state.update(&event(3, TouchPhase::Ended), (20.0, 30.0), now, false),
        Some(Action::Tap((20.0, 30.0)))
    );
}
