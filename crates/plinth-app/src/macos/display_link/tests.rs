#[test]
fn scroll_pacing_tracks_the_current_display() {
    for (rate, expected) in [
        (144_000, 144.0),
        (60_000, 60.0),
        (120_000, 120.0),
        (165_000, 165.0),
        (59_940, 59.94),
        (48_000, 48.0),
    ] {
        let range = super::preferred_range(Some(rate));
        assert!(
            (range.preferred - expected).abs() < 0.001,
            "{rate} mHz: {}",
            range.preferred
        );
        assert!((range.maximum - expected).abs() < 0.001);
        assert!((range.minimum - expected.min(60.0)).abs() < 0.001);
    }
}

#[test]
fn scroll_pacing_preserves_promotion_when_rate_is_unknown() {
    for rate in [None, Some(0), Some(1)] {
        let range = super::preferred_range(rate);
        assert_eq!(
            (range.minimum, range.maximum, range.preferred),
            (60.0, 120.0, 120.0)
        );
    }
}

#[test]
fn scroll_pacing_uses_a_separate_clock_only_above_120hz() {
    for mhz in [None, Some(0), Some(60_000), Some(119_880), Some(120_000)] {
        assert!(!super::preferred_range(mhz).independent());
    }
    for mhz in [143_980, 144_000, 165_000, 240_000] {
        assert!(super::preferred_range(Some(mhz)).independent());
    }
}

#[test]
fn scroll_pacing_coalesces_ticks_and_discards_paused_frames() {
    let mut delivery = super::Delivery::default();
    assert!(!delivery.enqueue());
    assert!(!delivery.deliver(false));
    delivery.set_running(true);
    assert!(delivery.enqueue());
    for _ in 0..120 {
        assert!(!delivery.enqueue());
    }
    assert!(delivery.deliver(true));
    assert!(!delivery.deliver(true));
    assert!(delivery.enqueue());
    delivery.set_running(false);
    assert!(!delivery.deliver(true));
    delivery.set_running(true);
    assert!(delivery.enqueue());
    assert!(delivery.deliver(true));
    assert!(delivery.deliver(false));
}

#[test]
fn scroll_pacing_does_not_deliver_a_frame_from_a_previous_run() {
    let mut delivery = super::Delivery::default();
    delivery.set_running(true);
    assert!(delivery.enqueue());
    for _ in 0..10 {
        delivery.set_running(false);
        delivery.set_running(true);
        assert!(!delivery.enqueue());
    }
    assert!(!delivery.deliver(true));
    assert!(delivery.enqueue());
    assert!(delivery.deliver(true));
}

#[test]
fn scroll_pacing_queued_target_does_not_keep_window_alive() {
    let tick: super::Tick = std::sync::Arc::new(|| {});
    let target = super::PlinthFrameTarget::new(&tick);
    use objc2::DefinedClass;
    let mut delivery = target.ivars().delivery.lock().unwrap();
    delivery.set_running(true);
    assert!(delivery.enqueue());
    drop(tick);
    assert!(target.ivars().tick.upgrade().is_none());
}

#[test]
fn scroll_pacing_rebinds_only_when_needed_and_retries_a_failed_switch() {
    use super::{Binding, Tick, preferred_range};
    use objc2::DefinedClass;
    use objc2::runtime::{AnyClass, NSObject};
    use std::rc::Rc;

    // 用 CADisplayLink 的同名类方法创建真实链接，测试线程不需要访问 AppKit 窗口。
    let Some(factory) = AnyClass::get(c"CADisplayLink") else {
        return; // macOS 14 之前走计时器。
    };
    objc2::rc::autoreleasepool(|_| {
        let tick: Tick = std::sync::Arc::new(|| {});
        let low = preferred_range(Some(120_000));
        let high = preferred_range(Some(144_000));
        let mut a = Binding::attach(factory.as_ref(), low, &tick).unwrap();
        let old = a.target.clone();
        a.refresh(&NSObject::new(), high, &tick);
        assert!(a.clock.is_none());
        assert!(std::ptr::eq(&*old, &*a.target));
        a.refresh(factory.as_ref(), high, &tick);
        assert!(!a.running);
        assert!(!std::ptr::eq(&*old, &*a.target));
        let b = Binding::attach(factory.as_ref(), high, &tick).unwrap();
        let shared = Rc::downgrade(b.clock.as_ref().unwrap());
        assert!(Rc::ptr_eq(
            a.clock.as_ref().unwrap(),
            b.clock.as_ref().unwrap()
        ));
        let previous = a.target.clone();
        a.set_running(true);
        a.refresh(factory.as_ref(), preferred_range(Some(165_000)), &tick);
        assert!(std::ptr::eq(&*previous, &*a.target));
        a.refresh(factory.as_ref(), low, &tick);
        assert!(a.running && a.clock.is_none());
        assert!(!previous.ivars().delivery.lock().unwrap().running);
        assert!(shared.upgrade().is_some());
        drop(b);
        assert!(shared.upgrade().is_none());
    });
}
