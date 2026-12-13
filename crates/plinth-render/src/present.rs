//! 呈现：把画好的一帧交给窗口。
//!
//! macOS 画进 `IOSurface`（`macos` 模块），Wayland 经 `wl_shm` 提交带透明通道的
//! `Argb8888` 缓冲（`wayland` 模块），其他平台画进软件缓冲（`soft` 模块）。

#[cfg(target_os = "macos")]
mod macos;
#[cfg(all(not(target_os = "macos"), not(target_arch = "wasm32")))]
mod soft;
#[cfg(all(unix, not(target_os = "macos")))]
mod wayland;

#[cfg(target_os = "macos")]
pub(crate) use macos::Presenter;
#[cfg(windows)]
pub(crate) use soft::Presenter;

#[cfg(all(unix, not(target_os = "macos")))]
mod unix {
    use std::sync::Arc;
    use web_time::{Duration, Instant};
    use winit::raw_window_handle::{
        HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
    };
    use winit::window::Window;

    use crate::draw::canvas::Canvas;
    use crate::region::Region;

    /// 非 macOS Unix 平台呈现器：Wayland 优先走 `wl_shm` `Argb8888`，其余回退 `softbuffer`。
    pub(crate) enum Presenter {
        Wayland(super::wayland::WaylandPresenter),
        Soft(super::soft::Presenter),
    }

    impl Presenter {
        /// 为 `window` 创建呈现器；Wayland 窗口优先使用透明共享内存路径，失败则回退。
        pub(crate) fn new(window: &Arc<Window>) -> Result<Self, String> {
            if let (Ok(display), Ok(handle)) = (window.display_handle(), window.window_handle())
                && let (RawDisplayHandle::Wayland(display), RawWindowHandle::Wayland(handle)) =
                    (display.as_raw(), handle.as_raw())
                && let Ok(presenter) =
                    super::wayland::WaylandPresenter::new(window, display.display, handle.surface)
            {
                return Ok(Self::Wayland(presenter));
            }
            super::soft::Presenter::new(window).map(Self::Soft)
        }

        /// 当前呈现路径是否支持逐像素透明通道（用于 Wayland 真圆角裁切）。
        pub(crate) fn supports_window_alpha(&self) -> bool {
            matches!(self, Self::Wayland(_))
        }

        pub(crate) fn resize(&mut self, width: u32, height: u32, scale: f64) {
            match self {
                Self::Wayland(p) => p.resize(width, height, scale),
                Self::Soft(p) => p.resize(width, height, scale),
            }
        }

        pub(crate) fn size(&self) -> (u32, u32) {
            match self {
                Self::Wayland(p) => p.size(),
                Self::Soft(p) => p.size(),
            }
        }

        pub(crate) fn frame(
            &mut self,
            timed: bool,
            paint: impl FnOnce(Canvas<'_>, Option<u32>) -> Option<Region>,
        ) -> Option<Duration> {
            match self {
                Self::Wayland(p) => p.frame(timed, paint),
                Self::Soft(p) => p.frame(timed, paint),
            }
        }

        pub(crate) fn retains(&self) -> bool {
            match self {
                Self::Wayland(p) => p.retains(),
                Self::Soft(p) => p.retains(),
            }
        }

        pub(crate) fn purgeable_at(&self) -> Option<Instant> {
            match self {
                Self::Wayland(p) => p.purgeable_at(),
                Self::Soft(p) => p.purgeable_at(),
            }
        }

        pub(crate) fn make_idle_purgeable(&mut self) {
            match self {
                Self::Wayland(p) => p.make_idle_purgeable(),
                Self::Soft(p) => p.make_idle_purgeable(),
            }
        }

        pub(crate) fn take_reclaimed(&mut self) -> u32 {
            match self {
                Self::Wayland(p) => p.take_reclaimed(),
                Self::Soft(p) => p.take_reclaimed(),
            }
        }

        pub(crate) fn set_foreground(&mut self, foreground: bool) {
            match self {
                Self::Wayland(p) => p.set_foreground(foreground),
                Self::Soft(p) => p.set_foreground(foreground),
            }
        }

        pub(crate) fn set_occluded(&mut self, occluded: bool) -> bool {
            match self {
                Self::Wayland(p) => p.set_occluded(occluded),
                Self::Soft(p) => p.set_occluded(occluded),
            }
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) use unix::Presenter;
