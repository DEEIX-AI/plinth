//! 让 `AppKit` 处理精确滚动的手势、惯性和越界。隐藏的滚动视图只提供坐标，
//! 空文档没有文本或图层内容。实际绘制、选区和持久化仍由应用负责。

use super::*;
use objc2::runtime::{Bool, ClassBuilder};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

const SCROLL_WHEEL: usize = 22; // NSEventTypeScrollWheel

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum GesturePhase {
    Began,
    Contact,
    Momentum,
}

/// 只在当前窗口派发精确滚动事件时取原始事件。`winit` 的 `TouchPhase` 不区分手指与惯性。
pub(crate) struct Gesture {
    event: Retained<AnyObject>,
    pub(crate) phase: GesturePhase,
}

impl Gesture {
    pub(crate) fn current(window: &Window, dy: f32) -> Option<Self> {
        let owner = ns_window(window)?;
        // SAFETY: 窗口事件在主线程同步分发。先确认事件类型、所属窗口和位移，
        // 延迟分发或合成事件对不上时退回普通滚动。
        unsafe {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let event: Option<Retained<AnyObject>> = msg_send![app, currentEvent];
            let event = event?;
            let kind: usize = msg_send![&*event, type];
            let source: *const AnyObject = msg_send![&*event, window];
            if kind != SCROLL_WHEEL || !std::ptr::eq(source, owner) {
                return None;
            }
            let precise: bool = msg_send![&*event, hasPreciseScrollingDeltas];
            let native_dy: f64 = msg_send![&*event, scrollingDeltaY];
            let phase: usize = msg_send![&*event, phase];
            let momentum: usize = msg_send![&*event, momentumPhase];
            (precise && (phase | momentum) != 0 && (native_dy as f32 - dy).abs() < 0.01).then_some(
                Self {
                    event,
                    phase: if momentum != 0 {
                        GesturePhase::Momentum
                    } else if phase == 1 {
                        GesturePhase::Began // NSEventPhaseBegan 可以没有位移
                    } else {
                        GesturePhase::Contact
                    },
                },
            )
        }
    }
}

/// 每个窗口最多挂一个隐藏视图。只在 bounds 改变时请求重绘，按住不动无需轮询。
pub(crate) struct ScrollView {
    view: Retained<AnyObject>,
    clip: Retained<AnyObject>,
    pending: Rc<Cell<bool>>,
    _observer: WindowObserver,
}

impl ScrollView {
    pub(crate) fn new(window: &Arc<Window>, metrics: crate::ui::ScrollMetrics) -> Option<Self> {
        let parent = ns_view(window)?;
        let document = document_class()?;
        let frame = |h: f32| CGRect::new(CGPoint::ZERO, CGSize::new(1.0, f64::from(h)));
        // SAFETY: 仅在 AppKit 主线程创建和挂载视图，父视图来自活动窗口。
        // NSScrollView 持有空文档；hidden 排除命中测试和可见绘制。
        unsafe {
            let alloc: objc2::rc::Allocated<AnyObject> = msg_send![class!(NSScrollView), alloc];
            let view: Retained<AnyObject> =
                msg_send![alloc, initWithFrame: frame(metrics.viewport)];
            let alloc: objc2::rc::Allocated<AnyObject> = msg_send![document, alloc];
            let doc: Retained<AnyObject> = msg_send![alloc, initWithFrame: frame(metrics.content)];
            let () = msg_send![&*view, setHidden: true];
            let () = msg_send![&*view, setDrawsBackground: false];
            // Plinth 已扣除标题栏高度，不能再让 AppKit 加一份顶部安全区。
            let () = msg_send![&*view, setAutomaticallyAdjustsContentInsets: false];
            let () = msg_send![&*view, setHorizontalScrollElasticity: 1isize]; // NSScrollElasticityNone
            let () = msg_send![&*view, setDocumentView: &*doc];
            let clip: Retained<AnyObject> = msg_send![&*view, contentView];
            let () = msg_send![&*clip, setPostsBoundsChangedNotifications: true];
            let weak = Arc::downgrade(window);
            let pending = Rc::new(Cell::new(false));
            let dirty = pending.clone();
            let observer =
                WindowObserver::new("NSViewBoundsDidChangeNotification", &clip, move || {
                    if !dirty.replace(true)
                        && let Some(window) = weak.upgrade()
                    {
                        window.request_redraw();
                    }
                })?;
            let () = msg_send![parent, addSubview: &*view];
            let () = msg_send![&*clip, scrollToPoint: CGPoint::new(0.0, f64::from(metrics.offset))];
            Some(Self {
                view,
                clip,
                pending,
                _observer: observer,
            })
        }
    }

    pub(crate) fn forward(&self, event: &Gesture) {
        // SAFETY: 主线程将本窗口的滚动事件交给已挂载的 NSScrollView，只投递一次。
        unsafe {
            let () = msg_send![&*self.view, scrollWheel: &*event.event];
        }
    }

    /// 只在通知抵达后访问视图。一次绘制间隔内的多个通知合并到最新位置。
    pub(crate) fn take_position(&self) -> Option<f32> {
        if !self.pending.replace(false) {
            return None;
        }
        // SAFETY: clip 是此滚动视图持有的 NSClipView。bounds 返回 NSRect。
        let bounds: CGRect = unsafe { msg_send![&*self.clip, bounds] };
        Some(bounds.origin.y as f32)
    }
}

impl Drop for ScrollView {
    fn drop(&mut self) {
        // SAFETY: 和创建一样在主线程，仅移除本实例挂载的隐藏视图。
        unsafe {
            let () = msg_send![&*self.view, removeFromSuperview];
        }
    }
}

fn document_class() -> Option<&'static AnyClass> {
    static CLASS: OnceLock<Option<&'static AnyClass>> = OnceLock::new();
    *CLASS.get_or_init(|| {
        let mut builder = ClassBuilder::new(c"PlinthScrollDocument", class!(NSView))?;
        extern "C-unwind" fn flipped(_: *mut AnyObject, _: Sel) -> Bool {
            Bool::YES
        }
        // 事件由 winit 逐个分发。禁用 AppKit 并发接管后续事件，避免嵌套事件循环。
        extern "C-unwind" fn responsive(_: *mut AnyClass, _: Sel) -> Bool {
            Bool::NO
        }
        // SAFETY: 两个方法都是 NSView 无参数、返回 BOOL 的公开 getter。
        unsafe {
            builder.add_method(
                sel!(isFlipped),
                flipped as extern "C-unwind" fn(*mut AnyObject, Sel) -> Bool,
            );
            builder.add_class_method(
                sel!(isCompatibleWithResponsiveScrolling),
                responsive as extern "C-unwind" fn(*mut AnyClass, Sel) -> Bool,
            );
        }
        Some(builder.register())
    })
}
