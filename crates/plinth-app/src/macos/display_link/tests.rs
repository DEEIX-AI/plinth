use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObject, Sel};
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use std::sync::Mutex;
use std::thread::{self, ThreadId};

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
    let mut delivery = target.ivars().delivery.lock().unwrap();
    delivery.set_running(true);
    assert!(delivery.enqueue());
    drop(tick);
    assert!(target.ivars().tick.upgrade().is_none());
}

// 虚拟机不一定能用 CADisplayLink 的类工厂创建链接。窗口实际向 NSView 请求链接。
// 只替换显示设备一端，仍在真实的 NSThread 和 NSRunLoop 上调度、切换和释放。
#[derive(Default, Clone, Copy)]
struct LinkState {
    available: bool,
    scheduled_on: Option<ThreadId>,
    paused: bool,
    invalidated: bool,
    range: Option<super::FrameRateRange>,
}

define_class!(
    // SAFETY: NSObject 无额外子类要求。方法签名匹配 Binding 发送的消息，状态由互斥锁保护。
    #[unsafe(super = NSObject)]
    #[ivars = Mutex<LinkState>]
    struct PlinthTestDisplayLink;

    impl PlinthTestDisplayLink {
        #[unsafe(method_id(displayLinkWithTarget:selector:))]
        fn make_link(&self, _target: &AnyObject, _action: Sel) -> Option<Retained<Self>> {
            self.ivars().lock().unwrap().available.then(Self::new)
        }

        #[unsafe(method(setPreferredFrameRateRange:))]
        fn set_range(&self, range: super::FrameRateRange) {
            self.ivars().lock().unwrap().range = Some(range);
        }

        #[unsafe(method(setPaused:))]
        fn pause(&self, paused: Bool) {
            self.ivars().lock().unwrap().paused = paused.as_bool();
        }

        #[unsafe(method(addToRunLoop:forMode:))]
        fn schedule(&self, _run_loop: &AnyObject, _mode: &AnyObject) {
            self.ivars().lock().unwrap().scheduled_on = Some(thread::current().id());
        }

        #[unsafe(method(invalidate))]
        fn invalidate(&self) {
            self.ivars().lock().unwrap().invalidated = true;
        }
    }
);

impl PlinthTestDisplayLink {
    fn new() -> Retained<Self> {
        let this = Self::alloc().set_ivars(Mutex::default());
        // SAFETY: 已初始化本类的全部字段，调用 NSObject 的指定初始化方法。
        unsafe { msg_send![super(this), init] }
    }

    fn state(link: &AnyObject) -> LinkState {
        *link.downcast_ref::<Self>().unwrap().ivars().lock().unwrap()
    }
}

#[test]
fn scroll_pacing_rebinds_only_when_needed_and_retries_a_failed_switch() {
    use super::{Binding, Tick, preferred_range};
    use PlinthTestDisplayLink as Link;
    use std::rc::Rc;

    objc2::rc::autoreleasepool(|_| {
        let tick: Tick = std::sync::Arc::new(|| {});
        let low = preferred_range(Some(120_000));
        let high = preferred_range(Some(144_000));
        let view = Link::new();
        assert!(Binding::attach(&NSObject::new(), low, &tick).is_none());
        assert!(Binding::attach(&view, low, &tick).is_none());
        view.ivars().lock().unwrap().available = true;
        let mut a = Binding::attach(&view, low, &tick).unwrap();
        let first = a.link.clone();
        let old = a.target.clone();
        let caller = thread::current().id();
        assert_eq!(Link::state(&first).scheduled_on, Some(caller));
        assert!(Link::state(&first).paused);
        view.ivars().lock().unwrap().available = false;
        a.refresh(&view, high, &tick);
        assert!(a.clock.is_none());
        assert!(std::ptr::eq(&*old, &*a.target));
        assert!(!Link::state(&first).invalidated);
        view.ivars().lock().unwrap().available = true;
        a.refresh(&view, high, &tick);
        assert!(!a.running && Link::state(&first).invalidated);
        assert!(!std::ptr::eq(&*old, &*a.target));
        let worker = Link::state(&a.link).scheduled_on.unwrap();
        assert_ne!(caller, worker);
        let b = Binding::attach(&view, high, &tick).unwrap();
        assert_eq!(Link::state(&b.link).scheduled_on, Some(worker));
        let shared = Rc::downgrade(b.clock.as_ref().unwrap());
        assert!(Rc::ptr_eq(
            a.clock.as_ref().unwrap(),
            b.clock.as_ref().unwrap()
        ));
        let previous = a.target.clone();
        let previous_link = a.link.clone();
        a.set_running(true);
        let faster = preferred_range(Some(165_000));
        a.refresh(&view, faster, &tick);
        assert!(std::ptr::eq(&*previous, &*a.target));
        assert!(Link::state(&previous_link).range == Some(faster));
        a.refresh(&view, low, &tick);
        assert!(a.running && a.clock.is_none());
        assert!(!Link::state(&a.link).paused);
        assert_eq!(Link::state(&a.link).scheduled_on, Some(caller));
        assert!(Link::state(&previous_link).invalidated);
        assert!(!previous.ivars().delivery.lock().unwrap().running);
        assert!(shared.upgrade().is_some());
        drop(b);
        assert!(shared.upgrade().is_none());
    });
}
