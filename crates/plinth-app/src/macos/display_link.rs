//! 按屏幕刷新的节奏绘制动画。
//!
//! 窗口所在的显示器每刷新一次（60 Hz 约 16.7 ms，120 Hz 的 `ProMotion` 约 8.3 ms），系统调用一次
//! [`DisplayLink`] 的回调，回调请求重绘：这次刷新之后绘制、下一次刷新时显示。不使用计时器：它总
//! 略晚于预定时刻唤醒，60 Hz 屏幕上相邻两帧实际隔 17.4 ms，每二十帧左右就有一次刷新没有新的帧。
//! `NSView` 的 `displayLinkWithTarget:selector:`（macOS 14 起）跟随窗口所在屏幕的刷新率，更早的
//! 系统退回计时器。超过 120 Hz 时由独立运行循环接收刷新，窗口操作仍在主线程执行。

use std::cell::Cell;
use std::rc::Rc;
use std::sync::{Arc, Mutex, Weak};

use objc2::encode::{Encode, Encoding};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObject};
use objc2::{AnyThread, DefinedClass, class, define_class, msg_send, sel};
use winit::event::WindowEvent;
use winit::window::Window;

use super::WindowObserver;
use clock::RefreshThread;

mod clock;

type Tick = Arc<dyn Fn() + Send + Sync>;

/// 主线程忙时最多排队一次。暂停不能撤销已经投递的 selector，必须等它被消费。
#[derive(Default)]
enum Pending {
    #[default]
    Idle,
    Queued,
    Cancelled,
}

#[derive(Default)]
struct Delivery {
    running: bool,
    pending: Pending,
}

impl Delivery {
    fn set_running(&mut self, running: bool) {
        self.running = running;
        if !running && matches!(self.pending, Pending::Queued) {
            self.pending = Pending::Cancelled;
        }
    }

    fn enqueue(&mut self) -> bool {
        if !self.running || !matches!(self.pending, Pending::Idle) {
            return false;
        }
        self.pending = Pending::Queued;
        true
    }

    fn deliver(&mut self, forwarded: bool) -> bool {
        let valid = !forwarded || matches!(std::mem::take(&mut self.pending), Pending::Queued);
        self.running && valid
    }
}

struct Target {
    delivery: Mutex<Delivery>,
    // 排队的回调可以比窗口活得更久，不能延长窗口和渲染资源的寿命。
    tick: Weak<dyn Fn() + Send + Sync>,
}

define_class!(
    // SAFETY: NSObject 无额外子类要求。跨线程共享的状态由互斥锁保护。
    #[unsafe(super = NSObject)]
    #[ivars = Target]
    struct PlinthFrameTarget;

    impl PlinthFrameTarget {
        // SAFETY: CADisplayLink 传入自身，转发到主线程时传入 nil，签名均为 void(id)。
        #[unsafe(method(plinthFrame:))]
        fn frame(&self, link: Option<&AnyObject>) {
            let target = self.ivars();
            if objc2::MainThreadMarker::new().is_none() {
                if target.delivery.lock().unwrap().enqueue() {
                    // SAFETY: Foundation 保留目标直到主线程调用，异步转发不持锁、不等待 UI。
                    unsafe {
                        let _: () = msg_send![self, performSelectorOnMainThread: sel!(plinthFrame:),
                            withObject: std::ptr::null_mut::<AnyObject>(), waitUntilDone: Bool::NO];
                    }
                }
                return;
            }
            let deliver = target.delivery.lock().unwrap().deliver(link.is_none());
            if deliver && let Some(tick) = target.tick.upgrade() {
                tick();
            }
        }
    }
);

impl PlinthFrameTarget {
    fn set_running(&self, running: bool) {
        self.ivars().delivery.lock().unwrap().set_running(running);
    }

    fn new(tick: &Tick) -> Retained<Self> {
        let this = Self::alloc().set_ivars(Target {
            delivery: Mutex::default(),
            tick: Arc::downgrade(tick),
        });
        // SAFETY: 已初始化本类的全部字段，调用 NSObject 的指定初始化方法。
        unsafe { msg_send![super(this), init] }
    }
}

/// `CAFrameRateRange`：最低、最高和期望的刷新率（Hz）。
#[repr(C)]
#[derive(Clone, Copy, PartialEq)]
struct FrameRateRange {
    /// 最低刷新率（Hz）。
    minimum: f32,
    /// 最高刷新率（Hz）。
    maximum: f32,
    /// 期望的刷新率（Hz）。
    preferred: f32,
}

// SAFETY: 编码与 QuartzCore 中 `CAFrameRateRange` 的定义一致，即三个 `float`；本结构体为
// `#[repr(C)]`，字段顺序和类型与之相同。
unsafe impl Encode for FrameRateRange {
    const ENCODING: Encoding = Encoding::Struct(
        "CAFrameRateRange",
        &[Encoding::Float, Encoding::Float, Encoding::Float],
    );
}

// 按实际显示模式请求刷新，避免将外接高刷屏限到 120 Hz，也不要给低刷屏设置过高的下限。
// 可变刷新率屏幕可能没有标称值，这时保留原来的 ProMotion 请求范围。
fn preferred_range(millihertz: Option<u32>) -> FrameRateRange {
    let hz = millihertz
        .filter(|&rate| rate >= 30_000)
        .map_or(120.0, |rate| rate as f32 / 1000.0);
    FrameRateRange {
        minimum: hz.min(60.0),
        maximum: hz,
        preferred: hz,
    }
}

impl FrameRateRange {
    // 在 120 Hz 内屏和 144 Hz 外屏并用时，AppKit 主循环会把外屏回调合并到 120 Hz。
    fn independent(self) -> bool {
        self.preferred > 120.0
    }
}

/// 通知只标记变化并安排重绘，避免在 `AppKit` 切屏过程中重入窗口操作，
/// 也不必在每个移动、缩放事件中查询显示模式。
pub struct DisplayLink {
    binding: Binding,
    screen_changed: Rc<Cell<bool>>,
    screen: Option<WindowObserver>,
    _parameters: Option<WindowObserver>,
    tick: Tick,
}

impl DisplayLink {
    pub fn new(window: &Arc<Window>, rate: Option<u32>) -> Option<Self> {
        let redraw = window.clone();
        Self::with_tick(window, rate, Arc::new(move || redraw.request_redraw()))
    }

    fn with_tick(window: &Window, rate: Option<u32>, tick: Tick) -> Option<Self> {
        let binding = Binding::attach(super::ns_view(window)?, preferred_range(rate), &tick)?;
        let screen_changed = Rc::new(Cell::new(false));
        let changed = {
            let dirty = screen_changed.clone();
            let tick = Arc::downgrade(&tick);
            move || {
                if !dirty.replace(true)
                    && let Some(tick) = tick.upgrade()
                {
                    tick();
                }
            }
        };
        let screen = super::ns_window(window).and_then(|object| {
            WindowObserver::new(
                "NSWindowDidChangeScreenNotification",
                object,
                changed.clone(),
            )
        });
        // SAFETY: 窗口和应用的屏幕通知均由 AppKit 在主线程发送，监听随本窗口注销。
        let app: Retained<AnyObject> =
            unsafe { msg_send![class!(NSApplication), sharedApplication] };
        let parameters = WindowObserver::new(
            "NSApplicationDidChangeScreenParametersNotification",
            &app,
            changed,
        );
        Some(Self {
            binding,
            screen_changed,
            screen,
            _parameters: parameters,
            tick,
        })
    }

    pub(crate) fn needs_refresh(&self, event: &WindowEvent) -> bool {
        match event {
            WindowEvent::RedrawRequested => self.screen_changed.get(),
            // 监听注册失败时保留移动和缩放事件作为回退。
            WindowEvent::Moved(_) | WindowEvent::Resized(_) => self.screen.is_none(),
            WindowEvent::Focused(true)
            | WindowEvent::Occluded(false)
            | WindowEvent::ScaleFactorChanged { .. } => true,
            _ => false,
        }
    }

    pub(crate) fn refresh_display(&mut self, window: &Window, rate: Option<u32>) {
        if let Some(view) = super::ns_view(window) {
            self.screen_changed.set(false);
            self.binding
                .refresh(view, preferred_range(rate), &self.tick);
        }
    }

    pub fn is_running(&self) -> bool {
        self.binding.running
    }

    pub fn set_running(&mut self, running: bool) {
        self.binding.set_running(running);
    }
}

/// 每次换运行循环都使用独立的目标，旧链接已排队的回调不能唤醒新链接。
struct Binding {
    link: Retained<AnyObject>,
    target: Retained<PlinthFrameTarget>,
    clock: Option<Rc<RefreshThread>>,
    running: bool,
    range: FrameRateRange,
}

impl Binding {
    fn attach(view: &AnyObject, range: FrameRateRange, tick: &Tick) -> Option<Self> {
        // SAFETY: 仅在主线程上创建链接，macOS 14 之前保留原有计时器回退。
        unsafe {
            let available: bool =
                msg_send![view, respondsToSelector: sel!(displayLinkWithTarget:selector:)];
            if !available {
                return None;
            }
            let target = PlinthFrameTarget::new(tick);
            let link: Option<Retained<AnyObject>> =
                msg_send![view, displayLinkWithTarget: &*target, selector: sel!(plinthFrame:)];
            let link = link?;
            let _: () = msg_send![&*link, setPreferredFrameRateRange: range];
            let _: () = msg_send![&*link, setPaused: Bool::YES];
            let clock = range.independent().then(RefreshThread::shared).flatten();
            if let Some(clock) = &clock {
                clock.bind(&link);
            } else {
                schedule(&link);
            }
            Some(Self {
                link,
                target,
                clock,
                running: false,
                range,
            })
        }
    }

    fn refresh(&mut self, view: &AnyObject, range: FrameRateRange, tick: &Tick) {
        // 用实际绑定判断是否需要换运行循环。创建失败时保留可用的旧链接，下次仍可重试。
        if range.independent() != self.clock.is_some()
            && let Some(mut next) = Self::attach(view, range, tick)
        {
            next.set_running(self.running);
            *self = next;
        } else if self.range != range {
            // SAFETY: 在主线程更新同一运行循环上的有效链接。
            unsafe {
                let _: () = msg_send![&*self.link, setPreferredFrameRateRange: range];
            }
            self.range = range;
        }
    }

    fn set_running(&mut self, running: bool) {
        if running != self.running {
            self.running = running;
            self.target.set_running(running);
            // SAFETY: 在主线程修改有效的 CADisplayLink，操作系统对象前已释放锁。
            unsafe {
                let _: () = msg_send![&*self.link, setPaused: Bool::new(!running)];
            }
        }
    }
}

impl Drop for Binding {
    fn drop(&mut self) {
        self.target.set_running(false);
        // SAFETY: invalidate 可跨线程调用。先拒绝迟到的回调，再从运行循环移除，
        // 最后随字段释放对共享线程的引用。
        unsafe {
            let _: () = msg_send![&*self.link, invalidate];
        }
    }
}

/// 把链接加入当前线程的通用模式，拖动窗口和菜单展开时也继续刷新。
fn schedule(link: &AnyObject) {
    // SAFETY: 调用方传入有效的 CADisplayLink，运行循环只在其所属线程上操作。
    unsafe {
        let run_loop: *mut AnyObject = msg_send![class!(NSRunLoop), currentRunLoop];
        let _: () = msg_send![link, addToRunLoop: run_loop, forMode: NSRunLoopCommonModes];
    }
}

#[link(name = "Foundation", kind = "framework")]
// SAFETY: 声明与 Foundation 导出的符号一致：`NSRunLoopCommonModes` 是一个指向 NSString 的全局
// 变量，由框架在链接时提供，在进程整个生命周期内有效。
unsafe extern "C" {
    /// Foundation 导出的通用模式常量。
    ///
    /// 运行循环按指针识别该常量；若另外创建一个内容相同的字符串
    /// 作为模式，加入的显示链接永远不会被调用。
    static NSRunLoopCommonModes: &'static AnyObject;
}

#[cfg(test)]
mod tests;
