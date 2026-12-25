//! 把文件拖出窗口交给系统的拖放，并在内容视图层直接接管 `NSDraggingDestination`，
//! 为应用层提供带精确坐标、完整文件批次与动态光标反馈的统一拖放桥。

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use objc2::Encode;
use objc2::runtime::Bool;

use super::files::{file_url, ns_string, rust_string, url_path};
use super::*;
use crate::app::workspace::drag_bridge::DragPayload;

/// `NSDragOperationNone`。
const OP_NONE: usize = 0;
/// `NSDragOperationCopy`。
const OP_COPY: usize = 1;
/// `NSDragOperationLink`。
const OP_LINK: usize = 2;
/// `NSDragOperationGeneric`。
const OP_GENERIC: usize = 4;
/// `NSDragOperationMove`。
const OP_MOVE: usize = 16;
/// `NSDraggingContextOutsideApplication`。
const OUTSIDE: isize = 0;
/// `NSEventTypeLeftMouseDown` 和 `NSEventTypeLeftMouseDragged`：开始拖放必须用这两种事件。
const MOUSE_EVENTS: [usize; 2] = [1, 6];
/// 拖动时图标的边长（点）。
const ICON: f64 = 32.0;

thread_local! {
    /// 发起当前进程内拖出会话的视图指针（`0` / `None` 表示无进行中的拖出）。
    static ACTIVE_OUTBOUND_VIEW: Cell<Option<usize>> = const { Cell::new(None) };
    /// 每个已注册原生 `NSDraggingDestination` 的内容视图回调与最新光标反馈掩码。
    static DROP_TARGETS: RefCell<HashMap<usize, DropBridge>> = RefCell::new(HashMap::new());
}

#[derive(Clone)]
struct DropBridge {
    on_event: Rc<dyn Fn(MacDragEvent)>,
    effect_default: Arc<AtomicUsize>,
    effect_alt: Arc<AtomicUsize>,
    blocked: Arc<AtomicBool>,
}

impl DropBridge {
    fn current_effect(&self) -> usize {
        if self.blocked.load(Ordering::Relaxed) {
            OP_NONE
        } else if super::window::modifier_flags().alt_key() {
            self.effect_alt.load(Ordering::Relaxed)
        } else {
            self.effect_default.load(Ordering::Relaxed)
        }
    }
}

/// 由 `WinitView` 的 `NSDraggingDestination` 回调上报的原生拖入事件。
#[derive(Debug, Clone)]
pub(crate) enum MacDragEvent {
    /// 拖放载荷进入视图（坐标为 `AppKit` 点，原点左上角）。
    Entered {
        pos: (f32, f32),
        payload: DragPayload,
        from_own_window: bool,
    },
    /// 拖放指针在视图内移动。
    Updated {
        pos: (f32, f32),
        from_own_window: bool,
    },
    /// 拖放离开视图或被取消。
    Exited,
    /// 在视图内松手，携带完整载荷。
    Dropped {
        pos: (f32, f32),
        payload: DragPayload,
        from_own_window: bool,
    },
}

/// 将跨平台操作掩码位（`0`=None, `1`=Copy, `2`=Move, `3`=Link, `4`=Generic）换算为 `NSDragOperation`。
pub fn drag_effect_mask(kind: u8) -> usize {
    match kind {
        1 => OP_COPY,
        2 => OP_MOVE,
        3 => OP_LINK,
        4 => OP_GENERIC,
        _ => OP_NONE,
    }
}

/// 窗口内容视图的原生 `NSDraggingDestination` 注册守卫，释放时自动注销。
pub struct DragTarget {
    view_key: usize,
    effect_default: Arc<AtomicUsize>,
    effect_alt: Arc<AtomicUsize>,
    blocked: Arc<AtomicBool>,
}

impl DragTarget {
    /// 在 `window` 的内容视图上注册文件/图片/链接/文本拖放接收，并通过 `on_event` 推送载荷与实时坐标。
    pub(crate) fn new(window: &Window, on_event: impl Fn(MacDragEvent) + 'static) -> Option<Self> {
        let view = ns_view(window)?;
        if !install_destination(view) || !register_dragged_types(view) {
            return None;
        }
        if let Some(ns_win) = ns_window(window) {
            // SAFETY: 主线程调用；`unregisterDraggedTypes` 为 `NSWindow` 公开方法，
            // 移除 `winit` 在窗口级注册的回退拖放类型，确保 `WinitView` 返回 `OP_NONE` 时
            // `AppKit` 不会回退到恒返回 `YES` 的 `WindowDelegate`。
            unsafe {
                let () = msg_send![ns_win, unregisterDraggedTypes];
            }
        }
        let view_key = std::ptr::from_ref(view) as usize;
        let effect_default = Arc::new(AtomicUsize::new(OP_COPY | OP_LINK | OP_GENERIC));
        let effect_alt = Arc::new(AtomicUsize::new(OP_COPY | OP_LINK | OP_GENERIC));
        let blocked = Arc::new(AtomicBool::new(false));
        DROP_TARGETS.with(|map| {
            map.borrow_mut().insert(
                view_key,
                DropBridge {
                    on_event: Rc::new(on_event),
                    effect_default: Arc::clone(&effect_default),
                    effect_alt: Arc::clone(&effect_alt),
                    blocked: Arc::clone(&blocked),
                },
            );
        });
        Some(Self {
            view_key,
            effect_default,
            effect_alt,
            blocked,
        })
    }

    /// 同步更新默认与按住 `⌥` 时返回给 `AppKit` 的 `NSDragOperation` 掩码，
    /// 使窗口未聚焦且光标静止时切换 `⌥` 也能立即刷新系统光标。
    pub fn set_effects(&self, default_mask: usize, alt_mask: usize) {
        self.effect_default.store(default_mask, Ordering::Relaxed);
        self.effect_alt.store(alt_mask, Ordering::Relaxed);
    }

    /// 标记当前窗口是否被模态浮层遮挡；置为 `true` 时直接向 `AppKit` 返回 `OP_NONE`。
    pub fn set_blocked(&self, blocked: bool) {
        self.blocked.store(blocked, Ordering::Relaxed);
    }
}

impl Drop for DragTarget {
    fn drop(&mut self) {
        DROP_TARGETS.with(|map| {
            map.borrow_mut().remove(&self.view_key);
        });
    }
}

/// 把 `paths` 中的各项交给系统的拖放，立即返回；系统没有开始拖放时返回 `false`。
///
/// 优先使用 `NSApplication.currentEvent`；若因事件延迟派发或 `mouseExited:` 等原因不再是
/// 当前窗口的左键事件，则回退到 `macos::mouse` 缓存的最近一次左键按下/拖动事件。
pub fn drag_files(window: &Window, paths: &[PathBuf]) -> bool {
    let Some(view) = ns_view(window) else {
        return false;
    };
    if !make_source(view) {
        return false;
    }

    let Some(event) = initiating_event(view) else {
        return false;
    };
    let Some(items) = dragging_items(view, paths) else {
        return false;
    };

    let view_key = std::ptr::from_ref(view) as usize;
    // 先置位再启动会话，避免同步触发的 `session_ended` 被覆盖回活跃态。
    ACTIVE_OUTBOUND_VIEW.with(|slot| slot.set(Some(view_key)));
    // SAFETY: 在主线程调用；`event` 已验证属于当前窗口且类型为左键按下或拖动，
    // `items` 为 `NSArray<NSDraggingItem>`，`view` 已实现拖动来源协议方法。
    let session: *mut AnyObject = unsafe {
        msg_send![view, beginDraggingSessionWithItems: &*items, event: &*event, source: view]
    };
    if session.is_null() {
        ACTIVE_OUTBOUND_VIEW.with(|slot| slot.set(None));
        return false;
    }
    super::mouse::clear_last_left_mouse_event();
    true
}

/// 校验 `event` 是否为属于 `own_window` 的左键按下/拖动事件。
///
/// # Safety
///
/// `event` 与 `own_window` 必须在主线程使用，且若非空须指向有效的 Objective-C 对象。
unsafe fn is_valid_drag_event(event: *const AnyObject, own_window: *const AnyObject) -> bool {
    if event.is_null() || own_window.is_null() {
        return false;
    }
    // SAFETY: 上方已判空，`type` 与 `window` 为 `NSEvent` 的公开只读属性。
    let (kind, event_window): (usize, *mut AnyObject) =
        unsafe { (msg_send![event, type], msg_send![event, window]) };
    MOUSE_EVENTS.contains(&kind) && std::ptr::eq(event_window, own_window)
}

/// 选取用于启动 `NSDraggingSession` 的有效左键事件，优先 `currentEvent`，否则使用缓存事件。
fn initiating_event(view: &AnyObject) -> Option<Retained<AnyObject>> {
    // SAFETY: 在主线程调用；`window`、`sharedApplication`、`currentEvent` 均为 AppKit 公开只读方法。
    unsafe {
        let own_window: *mut AnyObject = msg_send![view, window];
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let current: *mut AnyObject = msg_send![app, currentEvent];
        if is_valid_drag_event(current, own_window)
            && let Some(retained) = Retained::retain(current)
        {
            return Some(retained);
        }
        let cached = super::mouse::last_left_mouse_event()?;
        if is_valid_drag_event(Retained::as_ptr(&cached), own_window) {
            Some(cached)
        } else {
            None
        }
    }
}

/// 为 `view` 的类添加拖动来源所需的方法，返回 `view` 能否作为拖动来源。
fn make_source(view: &AnyObject) -> bool {
    type Mask = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, isize) -> usize;
    type Ended = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, CGPoint, usize);
    static SOURCE: OnceLock<bool> = OnceLock::new();
    // SAFETY: 在主线程调用；`Mask`、`Ended` 与两个方法的声明及类型编码一致，与 `Imp` 同为
    // `extern "C-unwind"` 函数指针，大小相同。`objc_getProtocol` 找不到协议时返回空指针，判空后
    // 再使用。
    *SOURCE.get_or_init(|| unsafe {
        let class = view.class();
        let mask = std::mem::transmute::<Mask, Imp>(operation_mask);
        let ended = std::mem::transmute::<Ended, Imp>(session_ended);
        add_raw_method(
            class,
            sel!(draggingSession:sourceOperationMaskForDraggingContext:),
            mask,
            c"Q@:@q",
        );
        add_raw_method(
            class,
            sel!(draggingSession:endedAtPoint:operation:),
            ended,
            c"v@:@{CGPoint=dd}Q",
        );
        let protocol = ffi::objc_getProtocol(c"NSDraggingSource".as_ptr());
        if !protocol.is_null() {
            ffi::class_addProtocol((class as *const AnyClass).cast_mut(), protocol);
        }
        let responds: Bool = msg_send![
            view,
            respondsToSelector: sel!(draggingSession:sourceOperationMaskForDraggingContext:)
        ];
        responds.as_bool()
    })
}

fn install_destination(view: &AnyObject) -> bool {
    type Op = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> usize;
    type VoidOp = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject);
    type BoolOp = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> Bool;
    static DEST: OnceLock<bool> = OnceLock::new();
    // SAFETY: 在主线程调用；所有回调签名均与 `NSDraggingDestination` 协议一致，类型编码按
    // `Bool::ENCODING` 适配 Apple Silicon (`B`) 与 Intel (`c`)。
    *DEST.get_or_init(|| unsafe {
        let class = view.class();
        let bool_types = CString::new(format!("{}@:@", Bool::ENCODING)).expect("valid encoding");
        add_raw_method(
            class,
            sel!(draggingEntered:),
            std::mem::transmute::<Op, Imp>(dragging_entered),
            c"Q@:@",
        );
        add_raw_method(
            class,
            sel!(draggingUpdated:),
            std::mem::transmute::<Op, Imp>(dragging_updated),
            c"Q@:@",
        );
        add_raw_method(
            class,
            sel!(draggingExited:),
            std::mem::transmute::<VoidOp, Imp>(dragging_exited),
            c"v@:@",
        );
        add_raw_method(
            class,
            sel!(prepareForDragOperation:),
            std::mem::transmute::<BoolOp, Imp>(prepare_for_drag_operation),
            &bool_types,
        );
        add_raw_method(
            class,
            sel!(performDragOperation:),
            std::mem::transmute::<BoolOp, Imp>(perform_drag_operation),
            &bool_types,
        );
        let protocol = ffi::objc_getProtocol(c"NSDraggingDestination".as_ptr());
        if !protocol.is_null() {
            ffi::class_addProtocol((class as *const AnyClass).cast_mut(), protocol);
        }
        let responds: Bool = msg_send![view, respondsToSelector: sel!(draggingUpdated:)];
        responds.as_bool()
    })
}

fn register_dragged_types(view: &AnyObject) -> bool {
    let type_names = [
        "public.file-url",
        "NSFilenamesPboardType",
        "public.png",
        "public.tiff",
        "public.url",
        "public.utf8-plain-text",
    ];
    let mut strings = Vec::with_capacity(type_names.len());
    for name in type_names {
        if let Some(s) = ns_string(name) {
            strings.push(s);
        }
    }
    if strings.is_empty() {
        return false;
    }
    let objects: Vec<*const AnyObject> = strings.iter().map(Retained::as_ptr).collect();
    // SAFETY: 主线程调用；`arrayWithObjects:count:` 复制并持有有效 NSString 常量，
    // `registerForDraggedTypes:` 是 `NSView` 的公开方法。
    unsafe {
        let array: *mut AnyObject = msg_send![
            class!(NSArray),
            arrayWithObjects: objects.as_ptr(),
            count: objects.len()
        ];
        if array.is_null() {
            return false;
        }
        let () = msg_send![view, registerForDraggedTypes: array];
        true
    }
}

/// 读取 `sender` 在 `view` 内的坐标（`AppKit` 点，原点左上角）。
///
/// # Safety
///
/// `view` 与 `sender` 必须在主线程调用且均为有效的 Objective-C 对象。
unsafe fn drag_point(view: *mut AnyObject, sender: *mut AnyObject) -> (f32, f32) {
    // SAFETY: 由调用方保证 `view` 与 `sender` 有效；`draggingLocation` 与 `convertPoint:fromView:`
    // 均为公开只读方法。`WinitView` 为 `isFlipped = true`，原点已在左上角。
    unsafe {
        let loc: CGPoint = msg_send![sender, draggingLocation];
        let pt: CGPoint = msg_send![
            view,
            convertPoint: loc,
            fromView: std::ptr::null_mut::<AnyObject>()
        ];
        (pt.x as f32, pt.y as f32)
    }
}

/// 从 `NSDraggingInfo` 的剪贴板提取完整本地文件路径列表。
///
/// # Safety
///
/// `sender` 必须在主线程调用且为有效的 `NSDraggingInfo` 对象。
unsafe fn drag_paths(sender: *mut AnyObject) -> Vec<PathBuf> {
    let mut out = Vec::new();
    // SAFETY: 主线程调用；`draggingPasteboard` 返回有效的 NSPasteboard。
    unsafe {
        let pb: *mut AnyObject = msg_send![sender, draggingPasteboard];
        let Some(pb) = pb.as_ref() else {
            return out;
        };
        let yes_raw: *mut AnyObject = msg_send![class!(NSNumber), numberWithBool: Bool::YES];
        if let (Some(only_key), Some(yes)) = (
            ns_string("NSPasteboardURLReadingFileURLsOnlyKey"),
            Retained::retain(yes_raw),
        ) {
            let url_class: *const AnyClass = class!(NSURL);
            let classes: *mut AnyObject = msg_send![
                class!(NSArray),
                arrayWithObjects: (&raw const url_class).cast::<*const AnyObject>(),
                count: 1usize
            ];
            let key_ptr = Retained::as_ptr(&only_key);
            let val_ptr = Retained::as_ptr(&yes);
            let options: *mut AnyObject = msg_send![
                class!(NSDictionary),
                dictionaryWithObjects: &raw const val_ptr,
                forKeys: &raw const key_ptr,
                count: 1usize
            ];
            if !classes.is_null() && !options.is_null() {
                let objs: *mut AnyObject = msg_send![
                    pb,
                    readObjectsForClasses: classes,
                    options: options
                ];
                if let Some(objs) = objs.as_ref() {
                    let count: usize = msg_send![objs, count];
                    for i in 0..count {
                        let url: *mut AnyObject = msg_send![objs, objectAtIndex: i];
                        if let Some(url) = url.as_ref()
                            && let Some(path) = url_path(url)
                        {
                            out.push(path);
                        }
                    }
                }
            }
        }
        if !out.is_empty() {
            return out;
        }
        if let Some(pb_type) = ns_string("NSFilenamesPboardType") {
            let list: *mut AnyObject = msg_send![pb, propertyListForType: &*pb_type];
            if let Some(list) = list.as_ref() {
                let count: usize = msg_send![list, count];
                for i in 0..count {
                    let item: *mut AnyObject = msg_send![list, objectAtIndex: i];
                    if let Some(item) = item.as_ref()
                        && let Some(path) = rust_string(item)
                    {
                        out.push(PathBuf::from(path));
                    }
                }
            }
        }
    }
    out
}

/// 读取剪贴板上指定类型标识的 UTF-8 字符串。
///
/// # Safety
///
/// `pb` 必须在主线程调用且为有效的 `NSPasteboard` 对象。
unsafe fn pasteboard_string(pb: &AnyObject, uti: &str) -> Option<String> {
    let kind = ns_string(uti)?;
    // SAFETY: `stringForType:` 是公开只读方法，返回自动释放的 NSString 或 nil。
    unsafe {
        let value: *mut AnyObject = msg_send![pb, stringForType: &*kind];
        rust_string(value.as_ref()?)
    }
}

/// 从 `NSDraggingInfo` 提取统一载荷；`include_image_bytes` 为 `false` 时悬停阶段跳过图片字节拷贝。
///
/// # Safety
///
/// `sender` 必须在主线程调用且为有效的 `NSDraggingInfo` 对象。
unsafe fn drag_payload(sender: *mut AnyObject, include_image_bytes: bool) -> Option<DragPayload> {
    // SAFETY: 由调用方保证 `sender` 有效。
    let paths = unsafe { drag_paths(sender) };
    if !paths.is_empty() {
        return Some(DragPayload::Files(paths));
    }
    // SAFETY: 主线程调用；`draggingPasteboard` 返回有效的 NSPasteboard 或 nil，并在当前回调内保持存活。
    let pb = unsafe {
        let raw: *mut AnyObject = msg_send![sender, draggingPasteboard];
        raw.as_ref()?
    };
    // SAFETY: 上方已确认 `pb` 非空且指向主线程存活的 `NSPasteboard`。
    if unsafe { super::pasteboard::has_image_on(pb) } {
        if !include_image_bytes {
            return Some(DragPayload::ImagePng {
                bytes: Vec::new(),
                name: None,
            });
        }
        // SAFETY: 上方已确认 `pb` 为主线程存活的 `NSPasteboard`。
        if let Some(bytes) = unsafe { super::pasteboard::png_on(pb) }.filter(|b| !b.is_empty()) {
            return Some(DragPayload::ImagePng { bytes, name: None });
        }
    }
    // SAFETY: 上方已确认 `pb` 为主线程存活的 `NSPasteboard`。
    if let Some(url) = unsafe { pasteboard_string(pb, "public.url") }
        .map(|u| u.trim().to_owned())
        .filter(|u| crate::app::workspace::drag_bridge::is_http_url(u))
    {
        // SAFETY: 上方已确认 `pb` 为主线程存活的 `NSPasteboard`。
        let title = unsafe { pasteboard_string(pb, "public.url-name") }
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty());
        return Some(DragPayload::Url { url, title });
    }
    // SAFETY: 上方已确认 `pb` 为主线程存活的 `NSPasteboard`。
    let text = unsafe { pasteboard_string(pb, "public.utf8-plain-text")? };
    DragPayload::from_url_or_text(text)
}

fn from_own_window(view_key: usize) -> bool {
    ACTIVE_OUTBOUND_VIEW.with(|slot| slot.get() == Some(view_key))
}

extern "C-unwind" fn dragging_entered(
    view: *mut AnyObject,
    _cmd: Sel,
    sender: *mut AnyObject,
) -> usize {
    if view.is_null() || sender.is_null() {
        return OP_NONE;
    }
    // SAFETY: AppKit 在主线程保证 `view` 与 `sender` 在回调期间有效。
    let (pos, payload) = unsafe { (drag_point(view, sender), drag_payload(sender, false)) };
    let Some(payload) = payload.filter(|p| !p.is_empty()) else {
        return OP_NONE;
    };
    let view_key = view as usize;
    let from_own_window = from_own_window(view_key);
    let bridge = DROP_TARGETS.with(|map| map.borrow().get(&view_key).cloned());
    let Some(bridge) = bridge else {
        return OP_NONE;
    };
    if bridge.blocked.load(Ordering::Relaxed) {
        return OP_NONE;
    }
    let (default_mask, alt_mask) = if from_own_window {
        (
            OP_MOVE | OP_GENERIC | OP_LINK,
            OP_COPY | OP_GENERIC | OP_LINK,
        )
    } else {
        (
            OP_COPY | OP_LINK | OP_GENERIC,
            OP_COPY | OP_LINK | OP_GENERIC,
        )
    };
    bridge.effect_default.store(default_mask, Ordering::Relaxed);
    bridge.effect_alt.store(alt_mask, Ordering::Relaxed);
    (bridge.on_event)(MacDragEvent::Entered {
        pos,
        payload,
        from_own_window,
    });
    bridge.current_effect()
}

extern "C-unwind" fn dragging_updated(
    view: *mut AnyObject,
    _cmd: Sel,
    sender: *mut AnyObject,
) -> usize {
    if view.is_null() || sender.is_null() {
        return OP_NONE;
    }
    // SAFETY: AppKit 在主线程保证 `view` 与 `sender` 在回调期间有效。
    let pos = unsafe { drag_point(view, sender) };
    let view_key = view as usize;
    let bridge = DROP_TARGETS.with(|map| map.borrow().get(&view_key).cloned());
    let Some(bridge) = bridge else {
        return OP_NONE;
    };
    if bridge.blocked.load(Ordering::Relaxed) {
        return OP_NONE;
    }
    let from_own_window = from_own_window(view_key);
    (bridge.on_event)(MacDragEvent::Updated {
        pos,
        from_own_window,
    });
    bridge.current_effect()
}

extern "C-unwind" fn dragging_exited(view: *mut AnyObject, _cmd: Sel, _sender: *mut AnyObject) {
    if view.is_null() {
        return;
    }
    let view_key = view as usize;
    let bridge = DROP_TARGETS.with(|map| map.borrow().get(&view_key).cloned());
    if let Some(bridge) = bridge {
        (bridge.on_event)(MacDragEvent::Exited);
    }
}

extern "C-unwind" fn prepare_for_drag_operation(
    view: *mut AnyObject,
    _cmd: Sel,
    _sender: *mut AnyObject,
) -> Bool {
    if view.is_null() {
        return Bool::NO;
    }
    let view_key = view as usize;
    let bridge = DROP_TARGETS.with(|map| map.borrow().get(&view_key).cloned());
    let allowed = bridge.is_some_and(|b| b.current_effect() != OP_NONE);
    Bool::new(allowed)
}

extern "C-unwind" fn perform_drag_operation(
    view: *mut AnyObject,
    _cmd: Sel,
    sender: *mut AnyObject,
) -> Bool {
    if view.is_null() || sender.is_null() {
        return Bool::NO;
    }
    // SAFETY: AppKit 在主线程保证 `view` 与 `sender` 在回调期间有效。
    let (pos, payload) = unsafe { (drag_point(view, sender), drag_payload(sender, true)) };
    let Some(payload) = payload.filter(|p| !p.is_empty()) else {
        return Bool::NO;
    };
    let view_key = view as usize;
    let from_own_window = from_own_window(view_key);
    let bridge = DROP_TARGETS.with(|map| map.borrow().get(&view_key).cloned());
    let Some(bridge) = bridge else {
        return Bool::NO;
    };
    if bridge.blocked.load(Ordering::Relaxed) || bridge.current_effect() == OP_NONE {
        return Bool::NO;
    }
    (bridge.on_event)(MacDragEvent::Dropped {
        pos,
        payload,
        from_own_window,
    });
    Bool::YES
}

/// 返回 `paths` 中各项的 `NSDraggingItem` 组成的 `NSArray`，图标位于鼠标处；某一项无法表示时
/// 返回 `None`。
#[allow(
    clippy::disallowed_methods,
    reason = "local-only: drag-out sources are local files"
)]
fn dragging_items(view: &AnyObject, paths: &[PathBuf]) -> Option<Retained<AnyObject>> {
    // SAFETY: 在主线程调用。`mouseLocationOutsideOfEventStream` 和 `convertPoint:fromView:` 只读，
    // 返回值类型的点；`alloc` 加 `initWithPasteboardWriter:` 返回 +1 的对象，交给 `Retained`；
    // `iconForFile:` 返回自动释放的图片，`setDraggingFrame:contents:` 会持有它。`arrayWithObjects:
    // count:` 复制指针并持有各元素，`objects` 在调用期间有效。
    unsafe {
        let window: *mut AnyObject = msg_send![view, window];
        let at: CGPoint = msg_send![window.as_ref()?, mouseLocationOutsideOfEventStream];
        let at: CGPoint =
            msg_send![view, convertPoint: at, fromView: std::ptr::null_mut::<AnyObject>()];
        let frame = CGRect::new(
            CGPoint::new(at.x - ICON / 2.0, at.y - ICON / 2.0),
            CGSize::new(ICON, ICON),
        );
        let workspace: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        let mut items = Vec::with_capacity(paths.len());
        for path in paths {
            let url = file_url(path, path.is_dir())?;
            let name = ns_string(path.to_str()?)?;
            let icon: *mut AnyObject = msg_send![workspace, iconForFile: &*name];
            let item: *mut AnyObject = msg_send![class!(NSDraggingItem), alloc];
            let item: *mut AnyObject = msg_send![item, initWithPasteboardWriter: &*url];
            let item = Retained::from_raw(item)?;
            let _: () = msg_send![&*item, setDraggingFrame: frame, contents: icon];
            items.push(item);
        }
        let objects: Vec<*const AnyObject> = items.iter().map(Retained::as_ptr).collect();
        let array: *mut AnyObject = msg_send![
            class!(NSArray),
            arrayWithObjects: objects.as_ptr(),
            count: objects.len()
        ];
        Retained::retain(array)
    }
}

/// 实现 `- draggingSession:sourceOperationMaskForDraggingContext:`：
/// 拖到外部应用时复制，拖在 Plinth 内部时开放全部受控操作以支持回拉与跨窗口拖放。
extern "C-unwind" fn operation_mask(
    _: *mut AnyObject,
    _: Sel,
    _: *mut AnyObject,
    context: isize,
) -> usize {
    if context == OUTSIDE {
        OP_COPY
    } else {
        OP_COPY | OP_LINK | OP_GENERIC | OP_MOVE
    }
}

/// 实现 `- draggingSession:endedAtPoint:operation:`：拖出的文件已放下或取消。
extern "C-unwind" fn session_ended(
    _: *mut AnyObject,
    _: Sel,
    _: *mut AnyObject,
    _: CGPoint,
    _: usize,
) {
    ACTIVE_OUTBOUND_VIEW.with(|slot| slot.set(None));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::macos::tests::method_encoding;

    #[test]
    fn dragging_session_selector_matches_nsview_encoding() {
        assert_eq!(
            method_encoding(
                c"NSView",
                sel!(beginDraggingSessionWithItems:event:source:),
                true,
            ),
            "@@:@@@"
        );
        assert_eq!(method_encoding(c"NSEvent", sel!(type), true), "Q@:");
        assert_eq!(method_encoding(c"NSEvent", sel!(window), true), "@@:");
        assert_eq!(
            method_encoding(c"NSView", sel!(registerForDraggedTypes:), true),
            "v@:@"
        );
        assert_eq!(
            method_encoding(c"NSWindow", sel!(unregisterDraggedTypes), true),
            "v@:"
        );
    }

    #[test]
    fn drag_effect_mask_maps_expected_operations() {
        assert_eq!(drag_effect_mask(0), OP_NONE);
        assert_eq!(drag_effect_mask(1), OP_COPY);
        assert_eq!(drag_effect_mask(2), OP_MOVE);
        assert_eq!(drag_effect_mask(3), OP_LINK);
        assert_eq!(drag_effect_mask(4), OP_GENERIC);
    }
}
