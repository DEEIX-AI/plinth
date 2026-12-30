//! Windows 原生 OLE 拖放：支持通过 `SHDoDragDrop` 拖出文件（并开放跨窗口/回拉投放），
//! 以及通过 `IDropTarget` 接收文件、PNG 图片、URL 与文本并实时上报逻辑坐标和光标反馈。

// COM 接口和 Win32 调用；每个 `unsafe` 块都有 `// SAFETY:` 说明。
#![allow(unsafe_code, reason = "calls native Windows FFI")]

use std::cell::Cell;
use std::path::{Component, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use windows::Win32::Foundation::{
    DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, HWND, POINTL, S_OK,
};
use windows::Win32::System::Com::{
    CoTaskMemFree, DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, TYMED_HGLOBAL,
};
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::{
    DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, DROPEFFECT_NONE, IDropSource,
    IDropSource_Impl, IDropTarget, IDropTarget_Impl, RegisterDragDrop, ReleaseStgMedium,
    RevokeDragDrop,
};
use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    BHID_DataObject, DragQueryFileW, HDROP, SHCreateShellItemArrayFromIDLists, SHDoDragDrop,
    SHParseDisplayName,
};
use windows::core::{BOOL, HRESULT, HSTRING, Ref, Result as WinResult, implement, w};
use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

use crate::app::workspace::drag_bridge::DragPayload;

/// `CF_UNICODETEXT`。
const CF_UNICODETEXT: u16 = 13;
/// `CF_HDROP`。
const CF_HDROP: u16 = 15;
/// `MK_ALT`（`<winuser.h>` / OLE `grfKeyState`）。
const MK_ALT_FLAG: u32 = 0x0020;

thread_local! {
    /// 当前线程正在执行 `SHDoDragDrop` 的源窗口句柄（用于识别同窗口回拉）。
    static ACTIVE_OUTBOUND_HWND: Cell<Option<isize>> = const { Cell::new(None) };
}

/// 由 Windows `IDropTarget` 回调上报的原生拖入事件。
#[derive(Debug, Clone)]
pub(crate) enum WindowsDragEvent {
    /// 拖放载荷进入窗口（坐标为逻辑像素，原点左上角）。
    Entered {
        pos: (f32, f32),
        payload: DragPayload,
        from_own_window: bool,
    },
    /// 拖放指针在窗口内移动。
    Updated {
        pos: (f32, f32),
        from_own_window: bool,
    },
    /// 拖放离开窗口或被取消。
    Exited,
    /// 在窗口内松手，携带完整载荷。
    Dropped {
        pos: (f32, f32),
        payload: DragPayload,
        from_own_window: bool,
    },
}

/// 将跨平台操作掩码位（`0`=None, `1`=Copy, `2`=Move, `3`=Link, `4`=Generic）换算为 `DROPEFFECT`。
pub fn drag_effect_mask(kind: u8) -> u32 {
    match kind {
        1 => DROPEFFECT_COPY.0,
        2 => DROPEFFECT_MOVE.0,
        3 => DROPEFFECT_LINK.0,
        4 => (DROPEFFECT_COPY | DROPEFFECT_LINK).0,
        _ => DROPEFFECT_NONE.0,
    }
}

/// 窗口级 OLE `IDropTarget` 注册守卫，释放时自动调用 `RevokeDragDrop`。
pub(crate) struct DragTarget {
    hwnd: HWND,
    effect_default: Arc<AtomicU32>,
    effect_alt: Arc<AtomicU32>,
    blocked: Arc<AtomicBool>,
}

impl DragTarget {
    /// 为 `window` 注册原生 `IDropTarget` 接收文件、PNG、URL 与文本拖放。
    pub(crate) fn new(
        window: &Window,
        on_event: impl Fn(WindowsDragEvent) + Send + Sync + 'static,
    ) -> Option<Self> {
        let RawWindowHandle::Win32(handle) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        let raw_hwnd = handle.hwnd.get();
        let hwnd = HWND(raw_hwnd as *mut core::ffi::c_void);
        let effect_default = Arc::new(AtomicU32::new(
            (DROPEFFECT_COPY | DROPEFFECT_LINK | DROPEFFECT_MOVE).0,
        ));
        let effect_alt = Arc::new(AtomicU32::new((DROPEFFECT_COPY | DROPEFFECT_LINK).0));
        let blocked = Arc::new(AtomicBool::new(false));
        let target: IDropTarget = DropTargetCom {
            hwnd: raw_hwnd,
            on_event: Arc::new(on_event),
            effect_default: Arc::clone(&effect_default),
            effect_alt: Arc::clone(&effect_alt),
            blocked: Arc::clone(&blocked),
        }
        .into();
        // SAFETY: `hwnd` 属于存活的窗口；先注销 winit 可能注册的默认目标，再注册本窗口的 `IDropTarget`。
        unsafe {
            let _ = RevokeDragDrop(hwnd);
            RegisterDragDrop(hwnd, &target).ok()?;
        }
        Some(Self {
            hwnd,
            effect_default,
            effect_alt,
            blocked,
        })
    }

    pub(crate) fn set_effects(&self, default_mask: u32, alt_mask: u32) {
        self.effect_default.store(default_mask, Ordering::Relaxed);
        self.effect_alt.store(alt_mask, Ordering::Relaxed);
    }

    pub(crate) fn set_blocked(&self, blocked: bool) {
        self.blocked.store(blocked, Ordering::Relaxed);
    }
}

impl Drop for DragTarget {
    fn drop(&mut self) {
        // SAFETY: 若窗口仍在主线程存活，`RevokeDragDrop` 安全解除注册；窗口已销毁时返回错误并忽略。
        let _ = unsafe { RevokeDragDrop(self.hwnd) };
    }
}

/// RAII 守卫：确保 `SHDoDragDrop` 提前返回或 panic 时也清理 `ACTIVE_OUTBOUND_HWND`。
struct OutboundGuard;

impl Drop for OutboundGuard {
    fn drop(&mut self) {
        ACTIVE_OUTBOUND_HWND.with(|slot| slot.set(None));
    }
}

/// 把 `paths` 中的各项交给系统的拖放；支持拖往其他程序，也支持拖回自身或跨 Plinth 窗口。
pub fn drag_files(window: &Window, paths: &[PathBuf]) -> bool {
    let Ok(RawWindowHandle::Win32(handle)) = window.window_handle().map(|h| h.as_raw()) else {
        return false;
    };
    let hwnd = HWND(handle.hwnd.get() as *mut core::ffi::c_void);
    let Some(data) = data_object(paths) else {
        return false;
    };
    let source: IDropSource = Source.into();
    ACTIVE_OUTBOUND_HWND.with(|slot| slot.set(Some(hwnd.0 as isize)));
    let _outbound = OutboundGuard;
    let allowed = DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK;
    // SAFETY: `hwnd` 属于仍然存活的 `window`，`data` 和 `source` 在调用期间有效。winit 在创建
    // 窗口时已为本线程初始化 OLE；拖放期间到达的窗口事件由 winit 缓存，返回后再派发。
    let _ = unsafe { SHDoDragDrop(Some(hwnd), &data, &source, allowed) };
    true
}

/// 返回描述 `paths` 中各项的外壳数据对象；某一项无法解析时返回 `None`。
///
/// 外壳不解析带 `\\?\` 前缀的路径（过长或以点结尾），这样的项不解析，直接返回 `None`。
fn data_object(paths: &[PathBuf]) -> Option<IDataObject> {
    let verbatim = |path: &PathBuf| match path.components().next() {
        Some(Component::Prefix(prefix)) => prefix.kind().is_verbatim(),
        _ => false,
    };
    if paths.iter().any(verbatim) {
        return None;
    }
    let mut items = Items(Vec::with_capacity(paths.len()));
    for path in paths {
        let name = HSTRING::from(std::path::absolute(path).ok()?.as_os_str());
        let mut item = std::ptr::null_mut();
        // SAFETY: `name` 在调用期间有效；成功时 `item` 指向新分配的项目标识，由 `Items` 释放。
        unsafe { SHParseDisplayName(&name, None, &mut item, 0, None) }.ok()?;
        items.0.push(item.cast_const());
    }
    // SAFETY: `items` 中都是有效的项目标识，函数会复制一份，不保留这些指针。
    let array = unsafe { SHCreateShellItemArrayFromIDLists(&items.0) }.ok()?;
    // SAFETY: `array` 是有效的接口；`BHID_DataObject` 是静态常量，调用期间有效。
    unsafe { array.BindToHandler(None, &BHID_DataObject) }.ok()
}

/// `SHParseDisplayName` 分配的项目标识，离开作用域时释放。
struct Items(Vec<*const ITEMIDLIST>);

impl Drop for Items {
    fn drop(&mut self) {
        for &item in &self.0 {
            // SAFETY: 每一项都由 `SHParseDisplayName` 分配，只释放一次。
            unsafe { CoTaskMemFree(Some(item.cast())) };
        }
    }
}

/// 保证每个成功取得的 `STGMEDIUM` 在任意提前返回路径上都能调用 `ReleaseStgMedium`。
struct StgGuard(STGMEDIUM);

impl Drop for StgGuard {
    fn drop(&mut self) {
        // SAFETY: `self.0` 由 `IDataObject::GetData` 成功返回，析构时释放一次。
        unsafe { ReleaseStgMedium(&mut self.0) };
    }
}

/// 拖放来源：取消键退出，左键保持时继续，松开后由目标 `IDropTarget` 决定是否接收。
#[implement(IDropSource)]
struct Source;

impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        if escape.as_bool() {
            DRAGDROP_S_CANCEL
        } else if keys.contains(MK_LBUTTON) {
            S_OK
        } else {
            DRAGDROP_S_DROP
        }
    }

    fn GiveFeedback(&self, _: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

#[implement(IDropTarget)]
struct DropTargetCom {
    // Store the raw handle value so `#[implement]` satisfies `windows-core` 0.101's `Send + Sync` bound.
    hwnd: isize,
    on_event: Arc<dyn Fn(WindowsDragEvent) + Send + Sync>,
    effect_default: Arc<AtomicU32>,
    effect_alt: Arc<AtomicU32>,
    blocked: Arc<AtomicBool>,
}

impl DropTargetCom {
    fn current_effect(&self, keys: MODIFIERKEYS_FLAGS) -> DROPEFFECT {
        if self.blocked.load(Ordering::Relaxed) {
            return DROPEFFECT_NONE;
        }
        let mask = if (keys.0 & MK_ALT_FLAG) != 0 {
            self.effect_alt.load(Ordering::Relaxed)
        } else {
            self.effect_default.load(Ordering::Relaxed)
        };
        // External payloads are queued for copy or linking. Never promise a move.
        if self.is_own_window() {
            DROPEFFECT(mask)
        } else {
            DROPEFFECT(mask & !DROPEFFECT_MOVE.0)
        }
    }

    fn is_own_window(&self) -> bool {
        ACTIVE_OUTBOUND_HWND.with(|slot| slot.get() == Some(self.hwnd))
    }

    fn pt_to_logical(&self, pt: &POINTL) -> (f32, f32) {
        let mut point = POINT { x: pt.x, y: pt.y };
        let hwnd = self.hwnd as _;
        // SAFETY: `point` 为可写栈变量，`hwnd` 属于注册此 `IDropTarget` 的存活窗口。
        unsafe {
            let _ = ScreenToClient(hwnd, &mut point);
            let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
            (point.x as f32 / scale, point.y as f32 / scale)
        }
    }
}

/// 按 OLE 契约将目标期望掩码与源允许掩码求交，并收敛为单一 `DROPEFFECT` 位。
fn pick_single_effect(desired: u32, allowed: DROPEFFECT) -> DROPEFFECT {
    let common = desired & allowed.0;
    [DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE]
        .into_iter()
        .find(|effect| common & effect.0 != 0)
        .unwrap_or(DROPEFFECT_NONE)
}

#[test]
fn negotiated_effect_is_supported_by_both_parties() {
    for desired in 0..8 {
        for allowed in 0..8 {
            let effect = pick_single_effect(desired, DROPEFFECT(allowed)).0;
            assert_eq!(effect & !(desired & allowed), 0);
            assert_eq!(effect.count_ones(), u32::from(desired & allowed != 0));
        }
    }
}

impl IDropTarget_Impl for DropTargetCom_Impl {
    fn DragEnter(
        &self,
        pdataobj: Ref<IDataObject>,
        grfkeystate: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> WinResult<()> {
        let allowed = if pdweffect.is_null() {
            DROPEFFECT_NONE
        } else {
            // SAFETY: OLE 契约保证非空 `pdweffect` 可读且携带源允许的效果掩码。
            unsafe { *pdweffect }
        };
        let set_effect = |effect: DROPEFFECT| {
            if !pdweffect.is_null() {
                // SAFETY: OLE 契约保证非空 `pdweffect` 可写。
                unsafe { *pdweffect = effect };
            }
        };
        if self.blocked.load(Ordering::Relaxed) {
            set_effect(DROPEFFECT_NONE);
            return Ok(());
        }
        let Some(data) = pdataobj.as_ref() else {
            set_effect(DROPEFFECT_NONE);
            return Ok(());
        };
        let Some(payload) = extract_payload(data, false).filter(|p| !p.is_empty()) else {
            set_effect(DROPEFFECT_NONE);
            return Ok(());
        };
        let from_own_window = self.is_own_window();
        let (default_mask, alt_mask) = if from_own_window {
            (DROPEFFECT_MOVE.0, DROPEFFECT_COPY.0)
        } else {
            (
                (DROPEFFECT_COPY | DROPEFFECT_LINK).0,
                (DROPEFFECT_COPY | DROPEFFECT_LINK).0,
            )
        };
        self.effect_default.store(default_mask, Ordering::Relaxed);
        self.effect_alt.store(alt_mask, Ordering::Relaxed);
        let pos = self.pt_to_logical(pt);
        (self.on_event)(WindowsDragEvent::Entered {
            pos,
            payload,
            from_own_window,
        });
        set_effect(pick_single_effect(
            self.current_effect(grfkeystate).0,
            allowed,
        ));
        Ok(())
    }

    fn DragOver(
        &self,
        grfkeystate: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> WinResult<()> {
        let allowed = if pdweffect.is_null() {
            DROPEFFECT_NONE
        } else {
            // SAFETY: OLE 契约保证非空 `pdweffect` 可读且携带源允许的效果掩码。
            unsafe { *pdweffect }
        };
        let set_effect = |effect: DROPEFFECT| {
            if !pdweffect.is_null() {
                // SAFETY: OLE 契约保证非空 `pdweffect` 可写。
                unsafe { *pdweffect = effect };
            }
        };
        if self.blocked.load(Ordering::Relaxed) {
            set_effect(DROPEFFECT_NONE);
            return Ok(());
        }
        let pos = self.pt_to_logical(pt);
        let from_own_window = self.is_own_window();
        (self.on_event)(WindowsDragEvent::Updated {
            pos,
            from_own_window,
        });
        set_effect(pick_single_effect(
            self.current_effect(grfkeystate).0,
            allowed,
        ));
        Ok(())
    }

    fn DragLeave(&self) -> WinResult<()> {
        (self.on_event)(WindowsDragEvent::Exited);
        Ok(())
    }

    fn Drop(
        &self,
        pdataobj: Ref<IDataObject>,
        grfkeystate: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> WinResult<()> {
        let allowed = if pdweffect.is_null() {
            DROPEFFECT_NONE
        } else {
            // SAFETY: OLE 契约保证非空 `pdweffect` 可读且携带源允许的效果掩码。
            unsafe { *pdweffect }
        };
        let set_effect = |effect: DROPEFFECT| {
            if !pdweffect.is_null() {
                // SAFETY: OLE 契约保证非空 `pdweffect` 可写。
                unsafe { *pdweffect = effect };
            }
        };
        let effect = pick_single_effect(self.current_effect(grfkeystate).0, allowed);
        if self.blocked.load(Ordering::Relaxed) || effect == DROPEFFECT_NONE {
            (self.on_event)(WindowsDragEvent::Exited);
            set_effect(DROPEFFECT_NONE);
            return Ok(());
        }
        let Some(data) = pdataobj.as_ref() else {
            set_effect(DROPEFFECT_NONE);
            return Ok(());
        };
        let Some(payload) = extract_payload(data, true).filter(|p| !p.is_empty()) else {
            set_effect(DROPEFFECT_NONE);
            return Ok(());
        };
        let pos = self.pt_to_logical(pt);
        let from_own_window = self.is_own_window();
        (self.on_event)(WindowsDragEvent::Dropped {
            pos,
            payload,
            from_own_window,
        });
        set_effect(effect);
        Ok(())
    }
}

fn format_hglobal(cf: u16) -> FORMATETC {
    FORMATETC {
        cfFormat: cf,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

fn read_hglobal_bytes(data: &IDataObject, cf: u16, copy_bytes: bool) -> Option<Vec<u8>> {
    let format = format_hglobal(cf);
    if !copy_bytes {
        // SAFETY: `QueryGetData` 只探测剪贴板格式可用性，不分配或拷贝任何 `STGMEDIUM` 数据。
        return unsafe { data.QueryGetData(&format) }.is_ok().then(Vec::new);
    }
    // SAFETY: `IDataObject::GetData` 契约要求 `format` 有效；返回的 `STGMEDIUM` 由 `StgGuard` 释放。
    let guard = StgGuard(unsafe { data.GetData(&format) }.ok()?);
    if (guard.0.tymed & (TYMED_HGLOBAL.0 as u32)) == 0 {
        return None;
    }
    // SAFETY: 上方已确认 `tymed` 包含 `TYMED_HGLOBAL`。
    let hglobal = unsafe { guard.0.u.hGlobal };
    // SAFETY: `hglobal` 由 `GetData` 返回且在 `guard` 存活期间有效。
    let size = unsafe { GlobalSize(hglobal) };
    if size == 0 {
        return None;
    }
    // SAFETY: `hglobal` 仍由 `guard` 持有有效内存句柄。
    let ptr = unsafe { GlobalLock(hglobal) };
    if ptr.is_null() {
        return None;
    }
    // SAFETY: `ptr` 锁定了 `size` 字节有效只读内存，拷贝完成后立即解锁。
    let bytes = unsafe { std::slice::from_raw_parts(ptr.cast::<u8>(), size) }.to_vec();
    // SAFETY: 与上方成功的 `GlobalLock` 配对解锁。
    let _ = unsafe { GlobalUnlock(hglobal) };
    Some(bytes)
}

fn decode_utf16_z(bytes: &[u8]) -> Option<String> {
    if bytes.len() < 2 {
        return None;
    }
    let mut units = Vec::with_capacity(bytes.len() / 2);
    for &chunk in bytes.as_chunks::<2>().0 {
        let u = u16::from_le_bytes([chunk[0], chunk[1]]);
        if u == 0 {
            break;
        }
        units.push(u);
    }
    if units.is_empty() {
        return None;
    }
    String::from_utf16(&units).ok()
}

fn extract_hdrop(data: &IDataObject) -> Vec<PathBuf> {
    let format = format_hglobal(CF_HDROP);
    // SAFETY: `GetData` 返回的 `STGMEDIUM` 由 `StgGuard` 释放。
    let Ok(medium) = (unsafe { data.GetData(&format) }) else {
        return Vec::new();
    };
    let guard = StgGuard(medium);
    if (guard.0.tymed & (TYMED_HGLOBAL.0 as u32)) == 0 {
        return Vec::new();
    }
    // SAFETY: 已确认 `tymed` 为 `TYMED_HGLOBAL`。
    let hdrop = HDROP(unsafe { guard.0.u.hGlobal.0 });
    // SAFETY: `DragQueryFileW` 在 `guard` 存活期间只读查询文件路径数量与各路径 UTF-16 内容。
    let count = unsafe { DragQueryFileW(hdrop, u32::MAX, None) };
    let mut out = Vec::with_capacity(count as usize);
    for i in 0..count {
        // SAFETY: `hdrop` 在 `guard` 存活期间有效，`i < count`。
        let len = unsafe { DragQueryFileW(hdrop, i, None) };
        if len == 0 {
            continue;
        }
        let mut buf = vec![0u16; len as usize + 1];
        // SAFETY: `buf` 长度足够容纳 `len` 个 UTF-16 单元及结尾 NUL。
        let written = unsafe { DragQueryFileW(hdrop, i, Some(&mut buf)) };
        if written > 0 {
            buf.truncate(written as usize);
            if let Ok(path) = String::from_utf16(&buf) {
                out.push(PathBuf::from(path));
            }
        }
    }
    out
}

fn extract_payload(data: &IDataObject, include_image_bytes: bool) -> Option<DragPayload> {
    let paths = extract_hdrop(data);
    if !paths.is_empty() {
        return Some(DragPayload::Files(paths));
    }
    // SAFETY: `RegisterClipboardFormatW` 接受以 NUL 结尾的静态 UTF-16 字符串，无副作用。
    let cf_png = unsafe { RegisterClipboardFormatW(w!("PNG")) } as u16;
    if cf_png != 0
        && let Some(bytes) = read_hglobal_bytes(data, cf_png, include_image_bytes)
        && (!include_image_bytes || !bytes.is_empty())
    {
        return Some(DragPayload::ImagePng { bytes, name: None });
    }
    // SAFETY: `RegisterClipboardFormatW` 接受以 NUL 结尾的静态 UTF-16 字符串，无副作用。
    let cf_url = unsafe { RegisterClipboardFormatW(w!("UniformResourceLocatorW")) } as u16;
    if cf_url != 0
        && let Some(bytes) = read_hglobal_bytes(data, cf_url, true)
        && let Some(url) = decode_utf16_z(&bytes)
        && let Some(payload) = DragPayload::from_url_or_text(url)
    {
        return Some(payload);
    }
    let bytes = read_hglobal_bytes(data, CF_UNICODETEXT, true)?;
    let text = decode_utf16_z(&bytes)?;
    DragPayload::from_url_or_text(text)
}
