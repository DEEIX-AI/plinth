//! 在 `winit` 转成 `WindowEvent::MouseInput` 之前保留 `AppKit` 的左键连击次数，
//! 并缓存最近的左键按下/拖动 `NSEvent`，避免越界热切系统拖放时 `currentEvent` 失效。

use std::cell::{Cell, RefCell};

use super::*;

type MouseEventFn = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject);

static ORIGINAL_DOWN: OnceLock<Option<MouseEventFn>> = OnceLock::new();
static ORIGINAL_DRAGGED: OnceLock<Option<MouseEventFn>> = OnceLock::new();
static ORIGINAL_UP: OnceLock<Option<MouseEventFn>> = OnceLock::new();

thread_local! {
    static LEFT_CLICK_COUNT: Cell<Option<u8>> = const { Cell::new(None) };
    static LAST_LEFT_MOUSE_EVENT: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
}

/// 替换 `class` 上签名与 `MouseEventFn` 一致的实例方法，返回原实现指针。
///
/// # Safety
///
/// 调用方必须在主线程调用，并保证 `selector` 对应的方法签名为 `void (id, SEL, NSEvent *)`。
unsafe fn replace_mouse_method(
    class: &AnyClass,
    selector: Sel,
    replacement: MouseEventFn,
) -> Option<MouseEventFn> {
    let class = (class as *const AnyClass).cast_mut();
    // SAFETY: `class` 与 `selector` 由调用方保证有效；使用原方法的类型编码替换实现。
    unsafe {
        let method = ffi::class_getInstanceMethod(class, selector);
        if method.is_null() {
            return None;
        }
        let original = ffi::method_getImplementation(method)?;
        let imp = std::mem::transmute::<MouseEventFn, Imp>(replacement);
        ffi::class_replaceMethod(class, selector, imp, ffi::method_getTypeEncoding(method));
        Some(std::mem::transmute::<Imp, MouseEventFn>(original))
    }
}

/// 在窗口内容视图上捕获 `mouseDown:`、`mouseDragged:` 与 `mouseUp:`，保留连击次数和最近的
/// 左键事件。各窗口共用同一个 `winit` 视图类。
pub fn capture_left_click_count(window: &Window) {
    let Some(view) = ns_view(window) else {
        return;
    };
    let class = view.class();
    // SAFETY: 在主线程调用，`view` 属于仍然存活的窗口；`mouseDown:` 签名为 void (id, SEL, NSEvent *)。
    ORIGINAL_DOWN
        .get_or_init(|| unsafe { replace_mouse_method(class, sel!(mouseDown:), mouse_down) });
    // SAFETY: 同上，`mouseDragged:` 签名为 void (id, SEL, NSEvent *)。
    ORIGINAL_DRAGGED
        .get_or_init(|| unsafe { replace_mouse_method(class, sel!(mouseDragged:), mouse_dragged) });
    // SAFETY: 同上，`mouseUp:` 签名为 void (id, SEL, NSEvent *)。
    ORIGINAL_UP.get_or_init(|| unsafe { replace_mouse_method(class, sel!(mouseUp:), mouse_up) });
}

fn cache_left_mouse_event(event: *mut AnyObject) {
    // SAFETY: AppKit 在主线程向左键鼠标回调传入有效的 NSEvent；retain 增加引用计数并交由 Retained 管理。
    let retained = unsafe { Retained::retain(event) };
    LAST_LEFT_MOUSE_EVENT.with(|slot| {
        *slot.borrow_mut() = retained;
    });
}

extern "C-unwind" fn mouse_down(this: *mut AnyObject, cmd: Sel, event: *mut AnyObject) {
    let Some(Some(original)) = ORIGINAL_DOWN.get() else {
        return;
    };
    cache_left_mouse_event(event);
    // SAFETY: AppKit 在主线程为 `mouseDown:` 传入有效的 NSEvent。判空后读取 NSInteger 属性。
    let count = unsafe { event.as_ref() }.and_then(|event| {
        // SAFETY: `clickCount` 是鼠标按下事件公开的只读属性，返回 NSInteger。
        let count: isize = unsafe { msg_send![event, clickCount] };
        let previous_clicks = usize::try_from(count).ok()?.checked_sub(1)?;
        // 保留编辑区第三击后重新计数的行为。
        Some((previous_clicks % 3 + 1) as u8)
    });
    LEFT_CLICK_COUNT.with(|slot| {
        let previous = slot.replace(count);
        original(this, cmd, event);
        // 延迟派发的事件使用通用计数，避免取到另一条 AppKit 事件的次数。
        slot.set(previous);
    });
}

extern "C-unwind" fn mouse_dragged(this: *mut AnyObject, cmd: Sel, event: *mut AnyObject) {
    let Some(Some(original)) = ORIGINAL_DRAGGED.get() else {
        return;
    };
    cache_left_mouse_event(event);
    original(this, cmd, event);
}

extern "C-unwind" fn mouse_up(this: *mut AnyObject, cmd: Sel, event: *mut AnyObject) {
    let Some(Some(original)) = ORIGINAL_UP.get() else {
        return;
    };
    clear_last_left_mouse_event();
    original(this, cmd, event);
}

/// 取出当前正在派发的左键按下事件的连击次数。
pub fn take_left_click_count() -> Option<u8> {
    LEFT_CLICK_COUNT.with(Cell::take)
}

/// 返回最近缓存的左键按下或拖动 `NSEvent` 的克隆引用。
#[cfg_attr(test, allow(dead_code, reason = "called only in non-test builds"))]
pub(super) fn last_left_mouse_event() -> Option<Retained<AnyObject>> {
    LAST_LEFT_MOUSE_EVENT.with(|slot| slot.borrow().clone())
}

/// 清空最近缓存的左键 `NSEvent`。
pub(super) fn clear_last_left_mouse_event() {
    LAST_LEFT_MOUSE_EVENT.with(|slot| {
        slot.borrow_mut().take();
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::macos::tests::method_encoding;

    #[test]
    fn mouse_hook_selectors_match_nsview_encodings() {
        for selector in [sel!(mouseDown:), sel!(mouseDragged:), sel!(mouseUp:)] {
            assert_eq!(method_encoding(c"NSView", selector, true), "v@:@");
        }
    }
}
