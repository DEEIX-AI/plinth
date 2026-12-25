//! Linux Wayland 呈现：通过 `wl_shm` 提交带预乘透明通道的 `Argb8888` 缓冲。
//!
//! `softbuffer` 在 Wayland 上固定使用不透明的 `Xrgb8888`，无法透明裁出窗口外圆角。本模块接入
//! `winit` 的 `wl_display` 与 `wl_surface`，自己管理共享内存双缓冲并在收到 `wl_buffer.release`
//! 后复用，从而支持真正的抗锯齿透明外圆角与 1 px 外描边。

// 范围：本模块；每个 `unsafe` 块都有 `// SAFETY:` 说明。
#![allow(unsafe_code, reason = "calls native Linux display server FFI")] // 接入 winit 的 Wayland 裸指针与共享内存页映射

use std::ffi::{CString, c_void};
use std::fs::File;
use std::os::fd::{AsFd, FromRawFd, OwnedFd};
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use memmap2::MmapMut;
use wayland_backend::client::{Backend, ObjectId};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_buffer::{self, WlBuffer};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_shm::{self, WlShm};
use wayland_client::protocol::wl_shm_pool::WlShmPool;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, delegate_noop};
use web_time::{Duration, Instant};
use winit::window::Window;

use crate::draw::canvas::{Canvas, IRect};
use crate::region::Region;

/// 生成备用 `shm_open` 共享内存段名所需的进程内递增计数。
static SHM_SEQ: AtomicU64 = AtomicU64::new(0);

/// 一块共享内存呈现缓冲及其 Wayland 协议对象。
struct Slot {
    /// 匿名共享内存文件句柄（`wl_shm_pool` 创建后会保留内存，关闭句柄不影响使用，留存以便保持一致）。
    _file: File,
    /// 可读写内存映射，按行优先存放 `width * height` 个 `0xAARRGGBB` 预乘像素。
    mmap: MmapMut,
    /// `wl_shm_pool` 代理。
    pool: WlShmPool,
    /// `wl_buffer` 代理（`Argb8888`）。
    buffer: WlBuffer,
    /// 缓冲宽度（物理像素）。
    width: u32,
    /// 缓冲高度（物理像素）。
    height: u32,
    /// 是否正被合成器占用；合成器发出 `wl_buffer.release` 时清零。
    busy: Arc<AtomicBool>,
    /// 该槽位距离上次提交经过的帧数（0 表示全新或未知）。
    age: u32,
}

impl Slot {
    /// 分配尺寸为 `width` × `height` 的共享内存缓冲，并在 `shm` 上建立 `Argb8888` 缓冲对象。
    fn new(shm: &WlShm, qh: &QueueHandle<State>, width: u32, height: u32) -> Result<Self, String> {
        let pixels = (width as usize)
            .checked_mul(height as usize)
            .ok_or_else(|| "Wayland 共享内存尺寸溢出".to_string())?;
        let byte_len = pixels
            .checked_mul(4)
            .ok_or_else(|| "Wayland 共享内存字节数溢出".to_string())?;
        let pool_size =
            i32::try_from(byte_len).map_err(|_| "Wayland 共享内存超过 2 GiB".to_string())?;
        let w_i32 = i32::try_from(width).map_err(|_| "Wayland 宽度溢出".to_string())?;
        let h_i32 = i32::try_from(height).map_err(|_| "Wayland 高度溢出".to_string())?;
        let stride = w_i32
            .checked_mul(4)
            .ok_or_else(|| "Wayland 行跨度溢出".to_string())?;

        let fd = create_shm_fd(byte_len)?;
        let file = File::from(fd);
        // SAFETY: `file` 为刚刚新建且已截断至 `byte_len` 字节的匿名共享内存文件，只由本槽位独占映射。
        let mmap = unsafe { MmapMut::map_mut(&file) }.map_err(|e| e.to_string())?;
        let pool = shm.create_pool(file.as_fd(), pool_size, qh, ());
        let busy = Arc::new(AtomicBool::new(false));
        let buffer = pool.create_buffer(
            0,
            w_i32,
            h_i32,
            stride,
            wl_shm::Format::Argb8888,
            qh,
            busy.clone(),
        );
        Ok(Self {
            _file: file,
            mmap,
            pool,
            buffer,
            width,
            height,
            busy,
            age: 0,
        })
    }

    /// 销毁 Wayland 端对象；需在 `mmap` 与 `_file` 释放前执行，确保服务端不再引用底层池。
    fn destroy(self) {
        self.buffer.destroy();
        self.pool.destroy();
    }
}

/// 本模块私有事件队列的分发状态。
struct State;

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(State: ignore WlShm);
delegate_noop!(State: ignore WlShmPool);

impl Dispatch<WlBuffer, Arc<AtomicBool>> for State {
    fn event(
        _: &mut Self,
        _: &WlBuffer,
        event: wl_buffer::Event,
        busy: &Arc<AtomicBool>,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(event, wl_buffer::Event::Release) {
            busy.store(false, Ordering::Release);
        }
    }
}

/// Wayland `wl_shm` (`Argb8888`) 软件呈现器。
pub(crate) struct WaylandPresenter {
    /// 与 `winit` 共用的 Wayland 连接（不拥有底层 `wl_display`）。
    connection: Connection,
    /// 本呈现器私有事件队列，用于接收 `wl_buffer.release`。
    queue: EventQueue<State>,
    /// 分发状态。
    state: State,
    /// 绑定的全局 `wl_shm` 对象。
    shm: WlShm,
    /// 目标窗口对应的 `wl_surface` 代理。
    surface: WlSurface,
    /// 呈现目标窗口。
    window: Arc<Window>,
    /// 缓冲槽位列表；尺寸变化时旧尺寸的未占用槽位会被回收。
    slots: Vec<Slot>,
    /// 当前窗口客户区宽度（物理像素），不小于 1。
    width: u32,
    /// 当前窗口客户区高度（物理像素），不小于 1。
    height: u32,
    /// 当前尺寸下是否已提交过有效帧。
    has_presented: bool,
}

impl WaylandPresenter {
    /// 接入 `window` 的外部 `wl_display` 与 `wl_surface`，绑定 `wl_shm` 并创建呈现器。
    pub(crate) fn new(
        window: &Arc<Window>,
        display: NonNull<c_void>,
        surface: NonNull<c_void>,
    ) -> Result<Self, String> {
        // SAFETY: `display` 来自存活的 `winit` 窗口，在窗口和呈现器生命周期内始终有效；
        // `from_foreign_display` 不接管所有权，不会关闭底层 `wl_display`。
        let backend = unsafe { Backend::from_foreign_display(display.as_ptr().cast()) };
        let connection = Connection::from_backend(backend);
        let (globals, queue) = registry_queue_init::<State>(&connection)
            .map_err(|e| format!("初始化 Wayland 注册表失败：{e}"))?;
        let shm: WlShm = globals
            .bind(&queue.handle(), 1..=1, ())
            .map_err(|e| format!("绑定 wl_shm 失败：{e}"))?;
        // SAFETY: `surface` 是所属同一个 `wl_display` 的有效 `wl_surface` 指针；接口不符时返回错误。
        let id = unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.as_ptr().cast()) }
            .map_err(|e| format!("读取 wl_surface 标识失败：{e}"))?;
        let surface = WlSurface::from_id(&connection, id)
            .map_err(|e| format!("绑定 wl_surface 代理失败：{e}"))?;

        let mut presenter = Self {
            connection,
            queue,
            state: State,
            shm,
            surface,
            window: window.clone(),
            slots: Vec::new(),
            width: 1,
            height: 1,
            has_presented: false,
        };
        let size = window.inner_size();
        presenter.resize(size.width, size.height, window.scale_factor());
        Ok(presenter)
    }

    /// 更新画面尺寸（物理像素，小于 1 按 1 处理）；缩放比例由 `winit` 通过 `wl_surface` 与
    /// `wp_viewport` 自行同步，此处不额外覆盖。
    pub(crate) fn resize(&mut self, width: u32, height: u32, _scale: f64) {
        let size = (width.max(1), height.max(1));
        if size != (self.width, self.height) {
            (self.width, self.height) = size;
            self.has_presented = false;
        }
    }

    /// 返回当前画面尺寸（物理像素）。
    pub(crate) fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// 获取或新建一块当前尺寸的 `Argb8888` 缓冲，执行 `paint` 后附加并提交到 `wl_surface`。
    pub(crate) fn frame(
        &mut self,
        timed: bool,
        paint: impl FnOnce(Canvas<'_>, Option<u32>) -> Option<Region>,
    ) -> Option<Duration> {
        let _ = self.window.inner_size();
        let acquire_start = timed.then(Instant::now);

        let _ = self.queue.dispatch_pending(&mut self.state);
        self.prune_stale_slots();

        let slot_index = self.acquire_slot();
        let Some(index) = slot_index else {
            return Some(Duration::ZERO);
        };

        let (width, height) = (self.width as usize, self.height as usize);
        let pixel_count = width * height;
        let slot = &mut self.slots[index];
        let age = slot.age;
        slot.busy.store(true, Ordering::Release);
        let pre_present = acquire_start.map_or(Duration::ZERO, |t| t.elapsed());

        // SAFETY: `mmap` 是系统页对齐的共享内存映射且长度不小于 `pixel_count * 4` 字节；
        // 当前槽位刚检查过 `!busy`，合成器不再读取该缓冲，且 `&mut self` 保证独占写入。
        let px = unsafe {
            std::slice::from_raw_parts_mut(slot.mmap.as_mut_ptr().cast::<u32>(), pixel_count)
        };
        let painted = paint(
            Canvas::new(px, width, height, width),
            (age > 0).then_some(age),
        );

        let commit_start = timed.then(Instant::now);
        self.surface.attach(Some(&self.slots[index].buffer), 0, 0);
        if self.surface.version() >= 4 {
            let all = IRect::new(0, 0, self.width as i32, self.height as i32);
            let mut damaged = false;
            if let Some(region) = painted {
                for rect in region.iter().map(|r| r.intersect(all)) {
                    if !rect.is_empty() {
                        self.surface.damage_buffer(
                            rect.x0,
                            rect.y0,
                            rect.width() as i32,
                            rect.height() as i32,
                        );
                        damaged = true;
                    }
                }
            }
            if !damaged {
                self.surface
                    .damage_buffer(0, 0, self.width as i32, self.height as i32);
            }
        } else {
            self.surface.damage(0, 0, i32::MAX, i32::MAX);
        }
        self.surface.commit();
        let _ = self.connection.flush();

        for (i, slot) in self.slots.iter_mut().enumerate() {
            if i == index {
                slot.age = 1;
            } else if slot.age > 0 {
                slot.age = slot.age.saturating_add(1);
            }
        }
        self.has_presented = true;

        let present = pre_present + commit_start.map_or(Duration::ZERO, |t| t.elapsed());
        Some(present)
    }

    /// Wayland 缓冲由合成器按 `wl_buffer.release` 管理，不随空闲定时释放。
    pub(crate) fn purgeable_at(&self) -> Option<Instant> {
        None
    }

    /// Wayland 呈现器不支持空闲释放，不作处理。
    pub(crate) fn make_idle_purgeable(&mut self) {}

    /// 恒返回 0（Wayland 共享内存不由系统静默回收）。
    pub(crate) fn take_reclaimed(&mut self) -> u32 {
        0
    }

    /// 前后台切换不改变共享内存槽位，不作处理。
    pub(crate) fn set_foreground(&mut self, _foreground: bool) {}

    /// Wayland 合成器保留当前表面内容直至下一帧提交。
    pub(crate) fn retains(&self) -> bool {
        self.has_presented
    }

    /// 遮挡状态不释放 `wl_buffer`，不作处理。
    pub(crate) fn set_occluded(&mut self, _occluded: bool) -> bool {
        false
    }

    /// 回收已释放但尺寸不再匹配的旧槽位。
    fn prune_stale_slots(&mut self) {
        let (w, h) = (self.width, self.height);
        let mut i = 0;
        while i < self.slots.len() {
            let stale = self.slots[i].width != w || self.slots[i].height != h;
            if stale && !self.slots[i].busy.load(Ordering::Acquire) {
                let slot = self.slots.swap_remove(i);
                slot.destroy();
            } else {
                i += 1;
            }
        }
    }

    /// 查找空闲槽位；已攒满 3 块时先尝试一次往返回收 `wl_buffer.release`，仍无空闲再新分配一块。
    fn acquire_slot(&mut self) -> Option<usize> {
        let find_free = |slots: &[Slot], w: u32, h: u32| {
            slots
                .iter()
                .position(|s| s.width == w && s.height == h && !s.busy.load(Ordering::Acquire))
        };
        if let Some(idx) = find_free(&self.slots, self.width, self.height) {
            return Some(idx);
        }
        if self.slots.len() >= 3 {
            let _ = self.connection.flush();
            let _ = self.queue.roundtrip(&mut self.state);
            self.prune_stale_slots();
            if let Some(idx) = find_free(&self.slots, self.width, self.height) {
                return Some(idx);
            }
        }
        let qh = self.queue.handle();
        let slot = Slot::new(&self.shm, &qh, self.width, self.height).ok()?;
        self.slots.push(slot);
        Some(self.slots.len() - 1)
    }
}

impl Drop for WaylandPresenter {
    fn drop(&mut self) {
        for slot in self.slots.drain(..) {
            slot.destroy();
        }
        let _ = self.connection.flush();
    }
}

/// 创建并截断至 `size` 字节的匿名共享内存文件描述符。
fn create_shm_fd(size: usize) -> Result<OwnedFd, String> {
    let size_off = libc::off_t::try_from(size)
        .map_err(|_| "Wayland 共享内存大小超出 off_t 范围".to_string())?;
    let name = c"plinth-shm";
    // SAFETY: `name` 为有效的以 NUL 结尾的静态 C 字符串，`MFD_CLOEXEC` 为合法标志。
    let raw_fd = unsafe { libc::memfd_create(name.as_ptr(), libc::MFD_CLOEXEC) };
    let fd = if raw_fd >= 0 {
        // SAFETY: `raw_fd >= 0` 是刚成功创建的独立文件描述符，由此接管所有权。
        unsafe { OwnedFd::from_raw_fd(raw_fd) }
    } else {
        let err = std::io::Error::last_os_error();
        if err.raw_os_error() != Some(libc::ENOSYS) {
            return Err(format!("memfd_create 失败：{err}"));
        }
        create_posix_shm_fd()?
    };

    // SAFETY: `fd` 为刚创建的可写文件描述符，`size_off` 非负且在有效范围内。
    let trunc = unsafe { libc::ftruncate(std::os::fd::AsRawFd::as_raw_fd(&fd), size_off) };
    if trunc != 0 {
        return Err(format!(
            "ftruncate 失败：{}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(fd)
}

/// 在不支持 `memfd_create` 的旧内核上回退到 `shm_open` + 立即 `shm_unlink`。
fn create_posix_shm_fd() -> Result<OwnedFd, String> {
    let seq = SHM_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let shm_name = CString::new(format!("/plinth-shm-{pid}-{seq}"))
        .map_err(|e| format!("构造 shm_open 名称失败：{e}"))?;
    // SAFETY: `shm_name` 为合法的以 `/` 开头、NUL 结尾的名称，创建标志与权限位合法。
    let raw_fd = unsafe {
        libc::shm_open(
            shm_name.as_ptr(),
            libc::O_RDWR | libc::O_CREAT | libc::O_EXCL | libc::O_CLOEXEC,
            0o600,
        )
    };
    if raw_fd < 0 {
        return Err(format!(
            "shm_open 失败：{}",
            std::io::Error::last_os_error()
        ));
    }
    // SAFETY: 共享内存段刚创建成功，立即 `shm_unlink` 保证进程退出或异常时自动清理名字。
    unsafe {
        libc::shm_unlink(shm_name.as_ptr());
    }
    // SAFETY: `raw_fd >= 0` 为刚打开的独立文件描述符，由此接管所有权。
    Ok(unsafe { OwnedFd::from_raw_fd(raw_fd) })
}
