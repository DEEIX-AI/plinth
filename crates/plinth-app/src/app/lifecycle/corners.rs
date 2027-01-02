//! 窗口外圆角半径与客户端绘制的外框参数。

use super::*;

/// 非 macOS 的 Unix 平台上，支持透明外框的浮动窗口的外圆角半径（系统逻辑像素）。
#[cfg_attr(
    not(all(unix, not(target_os = "macos"))),
    allow(dead_code, reason = "used only on non-macOS Unix targets")
)]
pub(crate) const LINUX_WINDOW_RADIUS: f32 = 12.0;

impl App {
    /// 按系统窗口更新 `WindowState::corner_radii`；全屏、最大化或平铺时窗口没有圆角。
    ///
    /// 在窗口创建、渲染器初始化、大小改变与窗口装饰改变时调用。
    pub(in crate::app) fn sync_window_corners(&mut self) {
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            use winit::platform::wayland::WindowExtWayland;

            // 分屏可能只标记一条贴边。四角一起变直，保留窗口描边和拖动边缘。
            let tiled = self
                .window
                .handle
                .as_ref()
                .and_then(|window| window.tiled_edges())
                .is_some_and(|edges| edges.any());
            let rounded = self.window.controls
                && !tiled
                && !self.is_fullscreen()
                && !self.window_maximized()
                && self
                    .frame
                    .renderer
                    .as_ref()
                    .is_some_and(Renderer::supports_window_alpha);
            self.window.corner_radii = if rounded {
                [LINUX_WINDOW_RADIUS; 4]
            } else {
                [0.0; 4]
            };
            if let Some(window) = &self.window.handle
                && crate::wayland::is_wayland(window)
            {
                window.set_transparent(rounded);
            }
        }
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        {
            self.window.corner_radii = [0.0; 4];
        }
    }

    /// 返回客户端绘制的窗口外框参数 `(系统逻辑像素圆角半径, 是否裁成透明圆角)`；不需要客户端
    /// 绘制外框（使用系统原生标题栏、全屏、最大化或 macOS / Windows）时返回 `None`。
    pub(crate) fn window_frame_chrome(&self) -> Option<(f32, bool)> {
        if !self.window.controls || self.window_maximized() || self.is_fullscreen() {
            return None;
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let radius = self.window.corner_radii[0];
            Some((radius, radius > 0.5))
        }
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        {
            #[cfg(test)]
            {
                let radius = self.window.corner_radii[0];
                (radius > 0.5).then_some((radius, true))
            }
            #[cfg(not(test))]
            {
                None
            }
        }
    }
}
