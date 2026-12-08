//! 在 `winit` 将按键交给系统输入法（`interpretKeyEvents:`）之前拦截 `keyDown:` 与 `keyUp:`，
//! 使中文拼音组字、选词、退格等所有物理按键都能即时触发打字音效。

use objc2::runtime::Bool;
use winit::event::ElementState;
use winit::keyboard::PhysicalKey;
use winit::platform::scancode::PhysicalKeyExtScancode;

use super::*;

type KeyHandler = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject);

static ORIGINAL_KEY_DOWN: OnceLock<Option<KeyHandler>> = OnceLock::new();
static ORIGINAL_KEY_UP: OnceLock<Option<KeyHandler>> = OnceLock::new();

/// 在窗口内容视图类上安装 `keyDown:` 与 `keyUp:` 钩子。各窗口共用同一个 `winit` 视图类，
/// 只在首次创建窗口时替换一次。
pub fn capture_typing_sound_keys(window: &Window) {
    let Some(view) = ns_view(window) else {
        return;
    };
    let class = (view.class() as *const AnyClass).cast_mut();

    // SAFETY: 在主线程调用，`view` 属于仍然存活的窗口。`KeyHandler` 与 `keyDown:` 方法签名一致：
    // 返回 void，参数依次为 self、selector、NSEvent 指针。使用原方法的类型编码，只替换一次。
    ORIGINAL_KEY_DOWN.get_or_init(|| unsafe {
        let selector = sel!(keyDown:);
        let method = ffi::class_getInstanceMethod(class, selector);
        if method.is_null() {
            return None;
        }
        let original = ffi::method_getImplementation(method)?;
        let imp = std::mem::transmute::<KeyHandler, Imp>(on_key_down);
        ffi::class_replaceMethod(class, selector, imp, ffi::method_getTypeEncoding(method));
        Some(std::mem::transmute::<Imp, KeyHandler>(original))
    });

    // SAFETY: 同上，`KeyHandler` 与 `keyUp:` 方法签名一致。
    ORIGINAL_KEY_UP.get_or_init(|| unsafe {
        let selector = sel!(keyUp:);
        let method = ffi::class_getInstanceMethod(class, selector);
        if method.is_null() {
            return None;
        }
        let original = ffi::method_getImplementation(method)?;
        let imp = std::mem::transmute::<KeyHandler, Imp>(on_key_up);
        ffi::class_replaceMethod(class, selector, imp, ffi::method_getTypeEncoding(method));
        Some(std::mem::transmute::<Imp, KeyHandler>(original))
    });
}

extern "C-unwind" fn on_key_down(this: *mut AnyObject, cmd: Sel, event: *mut AnyObject) {
    // SAFETY: AppKit 在主线程为 `keyDown:` 传入有效的 NSEvent；判空后再读取其属性。
    if let Some(event_ref) = unsafe { event.as_ref() } {
        // SAFETY: `keyCode` 是 `NSEventTypeKeyDown` 事件公开的只读属性，返回 `unsigned short`。
        let keycode: u16 = unsafe { msg_send![event_ref, keyCode] };
        // SAFETY: `isARepeat` 是 `NSEventTypeKeyDown` 事件公开的只读属性，返回 `BOOL`。
        let repeat: Bool = unsafe { msg_send![event_ref, isARepeat] };
        let physical = PhysicalKey::from_scancode(u32::from(keycode));
        crate::audio::play_active_key(ElementState::Pressed, physical, repeat.as_bool());
    }
    if let Some(Some(original)) = ORIGINAL_KEY_DOWN.get() {
        original(this, cmd, event);
    }
}

extern "C-unwind" fn on_key_up(this: *mut AnyObject, cmd: Sel, event: *mut AnyObject) {
    // SAFETY: AppKit 在主线程为 `keyUp:` 传入有效的 NSEvent；判空后再读取其属性。
    if let Some(event_ref) = unsafe { event.as_ref() } {
        // SAFETY: `keyCode` 是 `NSEventTypeKeyUp` 事件公开的只读属性，返回 `unsigned short`。
        let keycode: u16 = unsafe { msg_send![event_ref, keyCode] };
        let physical = PhysicalKey::from_scancode(u32::from(keycode));
        crate::audio::play_active_key(ElementState::Released, physical, false);
    }
    if let Some(Some(original)) = ORIGINAL_KEY_UP.get() {
        original(this, cmd, event);
    }
}
