//! macOS 呈现：画面直接画进 `IOSurface`，作为窗口子层的内容。
//!
//! 画面由 CPU 画进 `IOSurface`，设为窗口视图下一个 `CALayer` 子层的 `contents`，由窗口合成器
//! 直接读取，不需要额外拷贝。

#![allow(unsafe_code, reason = "calls native macOS FFI")] // IOSurface 的裸指针和 Objective-C 消息发送

use web_time::{Duration, Instant};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::{MainThreadMarker, msg_send};
use objc2_core_foundation::{
    CFDictionary, CFNumber, CFRetained, CFString, CFType, CGPoint, CGRect, CGSize,
};
use objc2_core_graphics::{CGColor, CGColorSpace, kCGColorSpaceSRGB};
use objc2_io_surface::{
    IOSurfaceLockOptions, IOSurfacePurgeabilityState, IOSurfaceRef, kIOSurfaceBytesPerElement,
    kIOSurfaceColorSpace, kIOSurfaceHeight, kIOSurfacePixelFormat, kIOSurfaceWidth,
};
use objc2_quartz_core::{CALayer, CATransaction, kCAGravityTopLeft};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

use crate::region::Region;
use crate::{CaretOverlay, Color, Rect, draw::canvas::Canvas};

/// 像素格式 `kCVPixelFormatType_32BGRA`（四字符码 `BGRA`），每像素 4 字节。
///
/// 小端机器上，一个像素的内存布局与 `0xAARRGGBB` 的 `u32` 一致。
const PIXEL_FORMAT_BGRA: u32 = u32::from_be_bytes(*b"BGRA");

/// 呈现缓冲（surface）的最大块数（块）。
///
/// 合成器占用屏幕上显示的一块，刚交出的一块要到下一次垂直同步才换上去，而绘制按刷新间隔排帧，
/// 不与垂直同步对齐。只有两块时，动画中约三分之一的帧两块都被占用（经验值），此时只能把画面
/// 画进合成器正读的那块，可能读到画了一半的画面，整个窗口闪烁。取三块避免该冲突。
const MAX_SURFACES: usize = 3;

/// 全部 surface 都被占用时等待空闲的最长时间（毫秒，4 ms）。
///
/// 一次刷新里连画几帧时，合成器通常在 4 ms 内放开一块（滚动测量中最长 3–4 ms）；等不到就跳过
/// 这一帧（[`Self::frame`] 返回 `false`），下一次屏幕刷新再画。等满更长时间后改用最久未用的一块
/// 并不划算：界面线程要多阻塞两帧以上，而且画进合成器占着的那块时可能读到画了一半的画面。
const SURFACE_WAIT: Duration = Duration::from_millis(4);

/// 系统无法分配新缓冲时降低重试频率。已有缓冲一旦空闲仍可立即复用。
const ALLOCATION_RETRY: Duration = Duration::from_millis(250);

/// 停止绘制多久后把不在屏幕上的 surface 标成可清除（毫秒，经验值）。
///
/// 100 ms 长于动画帧间隔，短于光标闪烁的间隔（530 ms）。备用缓冲也在这时标记，避免
/// 间歇重绘一直保留两份整窗像素。复用时只有系统已收回内容才需要放弃局部重绘。
const PURGEABLE_IDLE: Duration = Duration::from_millis(100);

/// 一块 `IOSurface` 及其行距。
struct Surface {
    /// `IOSurface` 对象。
    surface: CFRetained<IOSurfaceRef>,
    /// 一行的像素数，等于每行字节数除以 4。
    ///
    /// `IOSurface` 会把行宽对齐，因此可能大于画面宽度。
    stride: usize,
    /// 是否已标成可清除：不计入进程内存，系统可以收回内容。
    purgeable: bool,
    /// 最近一次绘制到该 surface 时的帧序号；0 表示尚未绘制过。
    drawn: u64,
}

impl Surface {
    /// 创建 `width` × `height`（物理像素）的 32 位 BGRA `IOSurface`。
    ///
    /// # Errors
    ///
    /// 系统无法分配缓冲时返回尺寸和错误来源。
    fn new(width: u32, height: u32) -> Result<Self, String> {
        let values =
            [width as i32, height as i32, 4, PIXEL_FORMAT_BGRA as i32].map(CFNumber::new_i32);
        // SAFETY: 这些是 IOSurface.framework 导出的全局常量字符串，在进程生命周期内有效，
        // 读取这些常量不涉及可变状态。
        let keys: [&CFString; 4] = unsafe {
            [
                kIOSurfaceWidth,
                kIOSurfaceHeight,
                kIOSurfaceBytesPerElement,
                kIOSurfacePixelFormat,
            ]
        };
        let values: [&CFType; 4] = [&values[0], &values[1], &values[2], &values[3]];
        let properties = CFDictionary::from_slices(&keys, &values);
        // SAFETY: 属性字典由 `CFString` 键和 `CFNumber` 值组成，包含宽、高、每元素字节数和
        // 像素格式，符合 `IOSurfaceCreate` 的要求；字典在调用期间保持存活。
        let surface = unsafe { IOSurfaceRef::new(properties.as_opaque()) }
            .ok_or_else(|| format!("IOSurfaceCreate 失败（{width} × {height}）"))?;
        // 标明像素是 sRGB。不标时合成器把这些数值当成显示器自己的色彩空间，P3 广色域屏上
        // 显示的颜色比配色里写的更艳（`#3574F0` 显示出来接近 `#0E75F9`）。

        // SAFETY: 两个都是系统框架导出的全局常量字符串；键和值都是 CFString，符合
        // `IOSurfaceSetValue` 的要求。
        unsafe { surface.set_value(kIOSurfaceColorSpace, kCGColorSpaceSRGB) };
        let stride = surface.bytes_per_row() / 4;
        Ok(Self {
            surface,
            stride,
            purgeable: false,
            drawn: 0,
        })
    }

    /// 标成可清除或不可清除，返回标回不可清除时内容是否已被系统收回；已是该状态时不做处理。
    fn set_purgeable(&mut self, purgeable: bool) -> bool {
        if self.purgeable == purgeable {
            return false;
        }
        let state = if purgeable {
            IOSurfacePurgeabilityState::PurgeableVolatile
        } else {
            IOSurfacePurgeabilityState::PurgeableNonVolatile
        };
        let mut old = 0u32;
        // SAFETY: `surface` 是有效的 IOSurface；`old` 指向有效的 `u32`，调用返回后不再使用。
        unsafe { self.surface.set_purgeable(state.0, &mut old) };
        self.purgeable = purgeable;
        !purgeable && old == IOSurfacePurgeabilityState::PurgeableEmpty.0
    }

    /// 是否仍被合成器占用。
    fn in_use(&self) -> bool {
        self.surface.is_in_use()
    }
}

/// macOS 的呈现器：持有挂在窗口视图下的子层和一组 surface。
pub(crate) struct Presenter {
    /// 显示画面的专用子层。
    layer: Retained<CALayer>,
    /// 已创建的 surface，数量不超过 [`MAX_SURFACES`]；窗口尺寸变化后清空。
    ///
    /// 不再需要的 surface 不释放，空闲时标成可清除（见 [`PURGEABLE_IDLE`]）：每块约 16 MB，
    /// 新建并清零约 1.8 ms，隔几秒一次的动画会让内存来回跳。
    surfaces: Vec<Surface>,
    /// 分配失败后，下次可以向系统申请新缓冲的时刻。
    allocation_retry_at: Option<Instant>,
    /// 下一次优先考虑的 surface 下标，按轮转递增。
    next: usize,
    /// 画面宽度（物理像素），不小于 1。
    width: u32,
    /// 画面高度（物理像素），不小于 1。
    height: u32,
    /// 屏幕上显示着的 surface 的下标，它一直被合成器占用，不标成可清除。
    shown: Option<usize>,
    /// 备用的 surface（上一帧显示的那块）的下标，下一帧优先使用。
    spare: Option<usize>,
    /// 从这时起没有再绘制（或者上次没能把空闲的都标成可清除），过 [`PURGEABLE_IDLE`] 再标。
    idle_since: Option<Instant>,
    /// 已成功提交的帧计数，用于计算每个 surface 的 buffer age。
    serial: u64,
    /// 取用时内容已被系统收回的 surface 的块数。
    reclaimed: u32,
    /// 复用的硬件光标子层（主编辑区多光标各自对应一个子层）。
    carets: Vec<Retained<CALayer>>,
    /// 当前帧启用的硬件光标子层数量；其余子层保持隐藏以供复用。
    active_carets: usize,
    /// 缓存的 sRGB 光标颜色，避免每次重绘重新创建 `CGColor`。
    caret_color: Option<(Color, CFRetained<CGColor>)>,
    /// 硬件光标层当前的显隐状态。
    caret_visible: bool,
    /// `layer` 当前是否声明为不透明（启用侧栏毛玻璃时需设为 `false`）。
    opaque: bool,
}

impl Presenter {
    /// 创建呈现器：在窗口的视图上挂一个专用子层，之后的画面都显示在该子层上。
    ///
    /// # Errors
    ///
    /// 不在主线程、窗口句柄不是 `AppKit` 句柄、视图没有 `layer` 或首块缓冲无法分配时返回错误描述。
    pub(crate) fn new(window: &Window) -> Result<Self, String> {
        MainThreadMarker::new().ok_or("必须在主线程创建")?;

        let RawWindowHandle::AppKit(handle) =
            window.window_handle().map_err(|e| e.to_string())?.as_raw()
        else {
            return Err("macOS 上需要 AppKit 窗口句柄".into());
        };

        // SAFETY: `handle` 来自仍然存活的 winit 窗口，`ns_view` 指向有效的 `NSView`；上面已确认
        // 当前在主线程，满足 AppKit 的线程要求；`setWantsLayer:` 和 `layer` 的参数、返回类型与
        // AppKit 的声明一致。
        let root: Retained<CALayer> = unsafe {
            let view: &AnyObject = handle.ns_view.cast().as_ref();
            let _: () = msg_send![view, setWantsLayer: Bool::YES];
            let layer: Option<Retained<CALayer>> = msg_send![view, layer];
            layer.ok_or("视图没有 layer")?
        };

        // 挂载子层前先分配首块缓冲。失败由窗口初始化路径报告，避免空白窗口无限重试。
        let size = window.inner_size();
        let initial = Surface::new(size.width.max(1), size.height.max(1))?;
        let layer = CALayer::new();
        layer.setAnchorPoint(CGPoint::new(0.0, 0.0));
        layer.setGeometryFlipped(true);
        // SAFETY: `kCAGravityTopLeft` 是 QuartzCore 导出的全局常量，在进程生命周期内有效。
        layer.setContentsGravity(unsafe { kCAGravityTopLeft });
        layer.setOpaque(true);
        layer.setZPosition(1.0);
        root.addSublayer(&layer);

        let mut presenter = Self::with_layer(layer);
        presenter.resize(size.width, size.height, window.scale_factor());
        presenter.surfaces.push(initial);
        Ok(presenter)
    }

    fn with_layer(layer: Retained<CALayer>) -> Self {
        Self {
            layer,
            surfaces: Vec::new(),
            allocation_retry_at: None,
            next: 0,
            width: 0,
            height: 0,
            shown: None,
            idle_since: None,
            spare: None,
            serial: 0,
            reclaimed: 0,
            carets: Vec::new(),
            active_carets: 0,
            caret_color: None,
            caret_visible: true,
            opaque: true,
        }
    }

    /// 更新窗口尺寸 `width` × `height`（物理像素）和缩放系数 `scale`。
    ///
    /// 子层与根层对齐；尺寸变化时旧 surface 作废，下次绘制时按新尺寸创建。
    pub(crate) fn resize(&mut self, width: u32, height: u32, scale: f64) {
        // 关闭隐式动画：Core Animation 默认对属性变化加 0.25 秒的过渡，改 frame 时会出现动画。
        CATransaction::begin();
        CATransaction::setDisableActions(true);

        if let Some(root) = self.layer.superlayer() {
            self.layer.setFrame(CGRect {
                origin: CGPoint::new(0.0, 0.0),
                size: root.bounds().size,
            });
        }

        self.layer.setContentsScale(scale);
        for caret in &self.carets {
            caret.setContentsScale(scale);
        }
        let size = (width.max(1), height.max(1));
        if size != (self.width, self.height) {
            for caret in &self.carets {
                caret.setHidden(true);
            }
            self.active_carets = 0;
        }
        CATransaction::commit();

        if size != (self.width, self.height) {
            (self.width, self.height) = size;
            self.surfaces.clear();
            self.next = 0;
            (self.shown, self.spare) = (None, None);
        }
    }

    /// 返回当前画面尺寸（物理像素）。
    pub(crate) fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// 把 `paint` 画进一块空闲的 surface，并把它设为子层的内容。
    ///
    /// 没有空闲 surface 且未达到 [`MAX_SURFACES`] 时新建一块；已达上限时最多等待
    /// [`SURFACE_WAIT`]，仍无空闲则不画，不调用 `paint`，返回 `None`，由调用方在下一次屏幕
    /// 刷新时再画。分配失败也返回 `None`，按 [`Self::allocation_retry_at`] 安排重试。
    /// `timed` 为真时返回本次获取、锁/解锁与提交呈现缓冲的耗时（不含 `paint`）。
    ///
    /// # Panics
    ///
    /// 基址不满足 `u32` 对齐要求时 panic（正常情况不会发生）。
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "legacy multi-bool signature; replace when refactoring this module"
    )]
    pub(crate) fn frame(
        &mut self,
        timed: bool,
        carets: &mut Vec<CaretOverlay>,
        zoom: f32,
        caret_visible: bool,
        paint: impl FnOnce(Canvas<'_>, Option<u32>, &mut Vec<CaretOverlay>) -> Option<Region>,
    ) -> Option<Duration> {
        let acquire_start = timed.then(Instant::now);
        let index = self.acquire()?;
        let lost = self.surfaces[index].set_purgeable(false);
        self.reclaimed += u32::from(lost);
        let drawn = self.surfaces[index].drawn;
        let age = (!lost && drawn != 0).then(|| (self.serial + 1 - drawn) as u32);
        let surface = &self.surfaces[index];
        // SAFETY: `surface` 是有效的 IOSurface；`seed` 参数允许传 null；上锁后直到本函数下面
        // 解锁之前，只有交给 `paint` 的画布会写入该 surface。
        let locked = unsafe {
            surface
                .surface
                .lock(IOSurfaceLockOptions::empty(), std::ptr::null_mut())
        };
        /// `kern_return_t` 的成功值（`<mach/kern_return.h>`）。
        const KERN_SUCCESS: i32 = 0;
        // 上锁失败时基址不一定可用，不能往里画。换掉这一块：若留着，每一帧都选到它、每一帧都
        // 画不出来；这一帧不画，下一次屏幕刷新时用新的一块再画。
        if locked != KERN_SUCCESS {
            self.surfaces.remove(index);
            let after = |at: Option<usize>| match at {
                Some(k) if k == index => None,
                Some(k) if k > index => Some(k - 1),
                at => at,
            };
            (self.shown, self.spare) = (after(self.shown), after(self.spare));
            self.next = 0;
            return None;
        }

        let len = surface.stride * self.height as usize;
        let base = surface.surface.base_address().as_ptr().cast::<u32>();
        assert!(base.is_aligned(), "IOSurface 的基址不满足 `u32` 的对齐要求");
        // SAFETY: surface 已上锁，基址在解锁前有效；上面的断言保证基址满足 `u32` 的对齐要求。
        // 长度取自 IOSurface 报告的每行字节数和画面高度，不超出映射范围。`paint` 对任意生命周期
        // 的画布都要能用，存不下这个切片，切片在 `paint` 返回后、解锁之前就不再被使用。
        let px = unsafe { std::slice::from_raw_parts_mut(base, len) };
        let pre_present = acquire_start.map_or(Duration::ZERO, |t| t.elapsed());
        let _ = paint(
            Canvas::new(
                px,
                self.width as usize,
                self.height as usize,
                surface.stride,
            ),
            age,
            carets,
        );

        let commit_start = timed.then(Instant::now);
        let surface = &surface.surface;
        // SAFETY: 该 surface 由上面上锁且尚未解锁；`seed` 参数允许传 null。
        unsafe { surface.unlock(IOSurfaceLockOptions::empty(), std::ptr::null_mut()) };

        CATransaction::begin();
        CATransaction::setDisableActions(true);
        // 对同一个对象重复设置 `contents` 不会触发刷新，因此先清空再设置。
        // SAFETY: `IOSurfaceRef` 与 Objective-C 的 `IOSurface` 免费桥接，指针有效，且 `surface`
        // 在本函数内保持存活；`CALayer` 接受该对象作为 `contents`。
        unsafe {
            let contents: &AnyObject = &*CFRetained::as_ptr(surface).as_ptr().cast::<AnyObject>();
            self.layer.setContents(None);
            self.layer.setContents(Some(contents));
        }
        self.apply_carets(carets, zoom, caret_visible);
        CATransaction::commit();
        let present = pre_present + commit_start.map_or(Duration::ZERO, |t| t.elapsed());
        self.serial += 1;
        self.surfaces[index].drawn = self.serial;
        self.spare = self.shown.filter(|&k| k != index);
        self.shown = Some(index);
        self.idle_since = Some(Instant::now());
        Some(present)
    }

    /// 切换已放置的硬件光标层的显隐，仅修改 `CALayer.hidden` 而不触碰 `IOSurface`。
    pub(crate) fn set_caret_visible(&mut self, visible: bool) {
        if self.caret_visible == visible {
            return;
        }
        self.caret_visible = visible;
        if self.active_carets == 0 {
            return;
        }
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        for layer in &self.carets[..self.active_carets] {
            layer.setHidden(!visible);
        }
        CATransaction::commit();
    }

    /// 把本帧采集到的硬件光标矩形同步到 `CALayer` 子层（须在已开启且禁用动画的 `CATransaction` 内调用）。
    fn apply_carets(&mut self, carets: &[CaretOverlay], zoom: f32, visible: bool) {
        let scale = self.layer.contentsScale().max(1.0);
        while self.carets.len() < carets.len() {
            let caret = CALayer::new();
            caret.setAnchorPoint(CGPoint::new(0.0, 0.0));
            caret.setContentsScale(scale);
            caret.setHidden(true);
            self.layer.addSublayer(&caret);
            self.carets.push(caret);
        }

        let contents_flipped = self.layer.contentsAreFlipped();
        let bounds_h = self.layer.bounds().size.height;
        let layer_height = if bounds_h > 0.0 {
            bounds_h
        } else {
            f64::from(self.height) / scale
        };
        let z = f64::from(zoom);
        for (idx, overlay) in carets.iter().enumerate() {
            let cg_color = self.srgb_cg_color(overlay.color);
            let layer = &self.carets[idx];
            layer.setContentsScale(scale);
            layer.setFrame(caret_frame(
                overlay.rect,
                zoom,
                scale,
                layer_height,
                contents_flipped,
            ));
            layer.setCornerRadius(f64::from(overlay.radius) * z);
            layer.setBackgroundColor(Some(&cg_color));
            layer.setHidden(!visible);
        }

        for layer in &self.carets[carets.len()..] {
            layer.setHidden(true);
        }
        self.active_carets = carets.len();
        self.caret_visible = visible;
    }

    /// 获取与 `IOSurface` 色彩空间一致的 sRGB `CGColor`，同一颜色直接复用缓存。
    fn srgb_cg_color(&mut self, color: Color) -> CFRetained<CGColor> {
        if let Some((cached, cg)) = &self.caret_color
            && *cached == color
        {
            return cg.clone();
        }
        // SAFETY: `kCGColorSpaceSRGB` 是 CoreGraphics 导出的全局常量，在进程生命周期内有效。
        let space = unsafe { CGColorSpace::with_name(Some(kCGColorSpaceSRGB)) }
            .expect("创建 sRGB CGColorSpace 失败");
        let components = [
            f64::from(color.r),
            f64::from(color.g),
            f64::from(color.b),
            f64::from(color.a),
        ];
        // SAFETY: `space` 有效，`components` 为 4 个通道（RGBA）满足 sRGB 色彩空间分量数。
        let cg =
            unsafe { CGColor::new(Some(&space), components.as_ptr()) }.expect("创建 CGColor 失败");
        self.caret_color = Some((color, cg.clone()));
        cg
    }

    /// 返回这一帧要画的 surface 在 `surfaces` 中的下标；需要时新建一块或等待空闲，等到
    /// [`SURFACE_WAIT`] 后仍全部被占用或系统无法分配新缓冲时返回 `None`。
    fn acquire(&mut self) -> Option<usize> {
        if self.surfaces.iter().all(Surface::in_use) {
            if self.surfaces.len() < MAX_SURFACES {
                self.grow(Instant::now(), Surface::new)?;
            } else {
                self.wait_for_free();
            }
        }

        let count = self.surfaces.len();
        let spare = self
            .spare
            .filter(|&k| k < count && !self.surfaces[k].in_use());
        let mut others = (0..count).map(|k| (self.next + k) % count);
        let index = spare.or_else(|| others.find(|&k| !self.surfaces[k].in_use()))?;
        self.next = (index + 1) % count;
        Some(index)
    }

    /// 分配失败只延后申请新缓冲，保留已提交帧和其他缓冲的绘制记录。
    fn grow(
        &mut self,
        now: Instant,
        allocate: impl FnOnce(u32, u32) -> Result<Surface, String>,
    ) -> Option<()> {
        if self.allocation_retry_at.is_some_and(|at| now < at) {
            return None;
        }
        match allocate(self.width, self.height) {
            Ok(surface) => {
                self.surfaces.push(surface);
                self.allocation_retry_at = None;
                Some(())
            }
            Err(message) => {
                if self.allocation_retry_at.is_none() {
                    eprintln!("plinth: {message}，稍后重试");
                }
                self.allocation_retry_at = Some(now + ALLOCATION_RETRY);
                None
            }
        }
    }

    pub(crate) fn allocation_retry_at(&self) -> Option<Instant> {
        self.allocation_retry_at
    }

    /// 等到有 surface 空闲，最多等待 [`SURFACE_WAIT`]。
    fn wait_for_free(&self) {
        let deadline = Instant::now() + SURFACE_WAIT;
        while self.surfaces.iter().all(Surface::in_use) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_micros(100));
        }
    }

    /// 返回上次调用之后取用时内容已被系统收回的 surface 的块数，并清零。
    pub(crate) fn take_reclaimed(&mut self) -> u32 {
        std::mem::take(&mut self.reclaimed)
    }

    /// 当前呈现器是否把缓冲的 Alpha 通道原样交由系统合成窗口外圆角。
    pub(crate) fn supports_window_alpha(&self) -> bool {
        false
    }

    /// 切换呈现子层的 `opaque` 标志，返回状态是否发生变化。
    ///
    /// 启用侧栏原生毛玻璃时设为 `false`，让 `IOSurface` 中的半透明区域透出窗口后方的模糊背景；
    /// 关闭时恢复 `true` 以便合成器按不透明图层加速合成。
    pub(crate) fn set_opaque(&mut self, opaque: bool) -> bool {
        if self.opaque == opaque {
            return false;
        }
        self.opaque = opaque;
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        self.layer.setOpaque(opaque);
        CATransaction::commit();
        true
    }

    /// 设置窗口是否在前台（有焦点且没有被完全遮住）；转入后台时马上把空闲的 surface 标成可清除，
    /// 不等 [`PURGEABLE_IDLE`]。
    pub(crate) fn set_foreground(&mut self, foreground: bool) {
        if !foreground {
            self.idle_since = None;
            self.make_idle_purgeable();
        }
    }

    /// 当前呈现器是否仍持有上一帧有效画面（未因从未提交或表面被回收而失效）。
    pub(crate) fn retains(&self) -> bool {
        self.shown.is_some()
    }

    /// 设置窗口是否完全看不见（被别的窗口整个挡住、最小化、在别的桌面上）。
    ///
    /// 看不见时屏幕上显示着的那块也标成可清除；返回其内容在重新恢复时是否已丢失。
    pub(crate) fn set_occluded(&mut self, occluded: bool) -> bool {
        if occluded {
            self.idle_since = None;
            self.make_idle_purgeable();
        }
        let shown = self.shown.and_then(|k| self.surfaces.get_mut(k));
        shown.is_some_and(|surface| surface.set_purgeable(occluded))
    }

    /// 返回应当把空闲的 surface 标成可清除的时刻；都已标好时返回 `None`。
    ///
    /// 动画结束后可能不再绘制新的一帧，所以由调用方按该时刻安排唤醒，到时调用
    /// [`Self::make_idle_purgeable`]，不必等到下一次绘制。
    pub(crate) fn purgeable_at(&self) -> Option<Instant> {
        let since = self.idle_since?;
        self.surfaces
            .iter()
            .enumerate()
            .any(|(k, surface)| Some(k) != self.shown && !surface.purgeable)
            .then_some(since + PURGEABLE_IDLE)
    }

    /// 标记所有未显示的空闲缓冲。合成器还在使用的缓冲等下一次唤醒再试。
    pub(crate) fn make_idle_purgeable(&mut self) {
        let now = Instant::now();
        if self
            .idle_since
            .is_some_and(|t| now.duration_since(t) < PURGEABLE_IDLE)
        {
            return;
        }
        self.idle_since = None;
        for (k, surface) in self.surfaces.iter_mut().enumerate() {
            if Some(k) == self.shown || surface.purgeable {
                continue;
            }
            if surface.in_use() {
                self.idle_since = Some(now);
            } else {
                surface.set_purgeable(true);
            }
        }
    }
}

/// 把逻辑像素光标矩形换算为 `CALayer` 坐标系下对齐物理像素的 `CGRect`。
///
/// `winit` 的 `NSView` 是 `isFlipped = true`，根层几何也随之翻转；而呈现子层为了把
/// 顶行在前的 `IOSurface` 正向显示而开启了 `geometryFlipped = true`，结果是呈现子层自身的
/// `contentsAreFlipped()` 变为 `false`（原点在左下角、`y` 轴向上）。若直接把顶原点 `y`
/// 传给挂在呈现子层下的光标 `CALayer`，光标会上下镜像错位或飞出可见区域。
fn caret_frame(
    rect: Rect,
    zoom: f32,
    backing_scale: f64,
    layer_height: f64,
    contents_flipped: bool,
) -> CGRect {
    let z = f64::from(zoom);
    let scale = backing_scale.max(1.0);
    let snap = |v: f64| (v * scale).round() / scale;
    let x0 = snap(f64::from(rect.x) * z);
    let y0 = snap(f64::from(rect.y) * z);
    let x1 = snap(f64::from(rect.right()) * z);
    let y1 = snap(f64::from(rect.bottom()) * z);
    let w = (x1 - x0).max(0.0);
    let h = (y1 - y0).max(0.0);
    let y = if contents_flipped {
        y0
    } else {
        layer_height - y0 - h
    };
    CGRect {
        origin: CGPoint::new(x0, y),
        size: CGSize::new(w, h),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn double_buffered() -> Presenter {
        let mut presenter = Presenter::with_layer(CALayer::new());
        presenter.resize(64, 64, 1.0);
        let surface = || Surface::new(64, 64).expect("macOS 集成测试需要可用的 IOSurface");
        presenter.surfaces = vec![surface(), surface()];
        presenter.shown = Some(0);
        presenter.spare = Some(1);
        presenter
    }

    #[test]
    fn allocation_failure_delays_retries_without_painting_or_advancing_the_frame() {
        let mut presenter = Presenter::with_layer(CALayer::new());
        presenter.resize(64, 64, 1.0);
        // 模拟将来的失败与重试。随后调用 frame 时仍在退避期内，不会真的申请缓冲。
        let now = Instant::now() + Duration::from_secs(60);
        let fail = |w, h| {
            assert_eq!((w, h), (64, 64));
            Err("injected IOSurfaceCreate failure".to_owned())
        };
        assert!(presenter.grow(now, fail).is_none());
        let retry = presenter.allocation_retry_at().expect("retry scheduled");
        assert_eq!(retry, now + ALLOCATION_RETRY);
        assert!(
            presenter
                .grow(now, |_, _| panic!("early allocation"))
                .is_none()
        );
        assert_eq!(presenter.allocation_retry_at(), Some(retry));
        assert!(presenter.grow(retry, fail).is_none());
        assert_eq!(
            presenter.allocation_retry_at(),
            Some(retry + ALLOCATION_RETRY)
        );

        assert!(
            presenter
                .frame(false, &mut Vec::new(), 1., true, |_, _, _| {
                    panic!("must not draw without a surface")
                })
                .is_none()
        );
        assert!(presenter.surfaces.is_empty());
        assert_eq!(presenter.shown, None);
        assert_eq!(presenter.spare, None);
        assert_eq!(presenter.serial, 0);
    }

    #[test]
    fn idle_spare_becomes_purgeable_before_the_next_blink() {
        let mut presenter = double_buffered();
        let last_frame = Instant::now() - Duration::from_millis(100);
        presenter.idle_since = Some(last_frame);
        assert_eq!(
            presenter.purgeable_at(),
            Some(last_frame + Duration::from_millis(100))
        );

        presenter.make_idle_purgeable();
        assert!(!presenter.surfaces[0].purgeable);
        assert!(presenter.surfaces[1].purgeable);
        assert_eq!(presenter.purgeable_at(), None);
        assert_eq!(presenter.acquire(), Some(1));
    }

    #[test]
    fn busy_spare_is_retried_after_the_compositor_releases_it() {
        let mut presenter = double_buffered();
        // 扩容失败后原有帧和备用帧均有效，到期后可以再申请第三块。
        presenter.serial = 3;
        presenter.surfaces[0].drawn = 3;
        presenter.surfaces[1].drawn = 2;
        assert!(
            presenter
                .grow(Instant::now(), |_, _| Err("no buffer".into()))
                .is_none()
        );
        assert_eq!((presenter.shown, presenter.spare), (Some(0), Some(1)));
        assert_eq!(presenter.serial, 3);
        assert_eq!(presenter.surfaces[0].drawn, 3);
        assert_eq!(presenter.surfaces[1].drawn, 2);
        assert_eq!(presenter.acquire(), Some(1));
        let retry = presenter.allocation_retry_at().unwrap();
        presenter
            .grow(retry, Surface::new)
            .expect("第三块 IOSurface");
        assert_eq!(presenter.allocation_retry_at(), None);
        let busy = presenter.surfaces[1].surface.clone();
        busy.increment_use_count();
        presenter.set_foreground(false);
        assert!(!presenter.surfaces[1].purgeable);
        assert!(presenter.surfaces[2].purgeable);
        assert!(presenter.purgeable_at().is_some());

        busy.decrement_use_count();
        presenter.idle_since = Some(Instant::now() - PURGEABLE_IDLE);
        presenter.make_idle_purgeable();
        assert!(presenter.surfaces[1].purgeable);
        assert!(!presenter.surfaces[0].purgeable);
    }

    #[test]
    fn discarded_spare_forces_a_full_repaint_on_reuse() {
        let mut presenter = double_buffered();
        presenter.serial = 2;
        presenter.surfaces[1].drawn = 1;
        presenter.set_foreground(false);
        let spare = &presenter.surfaces[1];
        // SAFETY: 测试独占这块未上锁的备用缓冲，无需读取旧状态。
        let result = unsafe {
            spare.surface.set_purgeable(
                IOSurfacePurgeabilityState::PurgeableEmpty.0,
                std::ptr::null_mut(),
            )
        };
        assert_eq!(result, 0);
        let submitted = presenter.frame(false, &mut Vec::new(), 1.0, true, |_, age, _| {
            assert_eq!(age, None);
            None
        });
        assert!(submitted.is_some());
        assert_eq!(presenter.take_reclaimed(), 1);
    }

    #[test]
    fn caret_frame_handles_flipped_and_unflipped_layers_with_pixel_snap() {
        let rect = Rect::new(100.3, 240.0, 2.0, 20.0);

        let unflipped = caret_frame(rect, 1.0, 2.0, 800.0, false);
        assert_eq!(unflipped.origin.x, 100.5);
        assert_eq!(unflipped.origin.y, 800.0 - 240.0 - 20.0);
        assert_eq!(unflipped.size.width, 2.0);
        assert_eq!(unflipped.size.height, 20.0);

        let flipped = caret_frame(rect, 1.5, 2.0, 800.0, true);
        assert_eq!(flipped.origin.x, 150.5);
        assert_eq!(flipped.origin.y, 360.0);
        assert_eq!(flipped.size.width, 3.0);
        assert_eq!(flipped.size.height, 30.0);
    }

    #[test]
    fn caret_sublayer_matches_flipped_root_coordinates_in_quartz_core() {
        let root = CALayer::new();
        root.setBounds(CGRect {
            origin: CGPoint::new(0.0, 0.0),
            size: CGSize::new(1000.0, 800.0),
        });
        root.setGeometryFlipped(true);

        let layer = CALayer::new();
        layer.setAnchorPoint(CGPoint::new(0.0, 0.0));
        layer.setGeometryFlipped(true);
        layer.setFrame(root.bounds());
        layer.setContentsScale(2.0);
        root.addSublayer(&layer);

        let caret = CALayer::new();
        caret.setAnchorPoint(CGPoint::new(0.0, 0.0));
        caret.setContentsScale(layer.contentsScale());
        let frame = caret_frame(
            Rect::new(320.0, 540.0, 2.0, 22.0),
            1.25,
            layer.contentsScale(),
            layer.bounds().size.height,
            layer.contentsAreFlipped(),
        );
        caret.setFrame(frame);
        layer.addSublayer(&caret);

        let in_root = layer.convertRect_toLayer(caret.frame(), Some(&root));
        assert!((in_root.origin.x - 400.0).abs() < 1e-6, "{in_root:?}");
        assert!((in_root.origin.y - 675.0).abs() < 1e-6, "{in_root:?}");
        assert!((in_root.size.width - 2.5).abs() < 1e-6, "{in_root:?}");
        assert!((in_root.size.height - 27.5).abs() < 1e-6, "{in_root:?}");
    }
}
