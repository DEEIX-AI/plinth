//! 窗口圆角与外边框：确定窗口外圆角半径、内层卡片的同心圆角，以及 Linux 无边框窗口的
//! 外框描绘参数。

use super::*;

/// Linux Wayland 浮动窗口的外圆角半径（系统逻辑像素，对齐 GNOME / libadwaita）。
#[cfg_attr(
    not(all(unix, not(target_os = "macos"))),
    allow(dead_code, reason = "called only on macOS or Windows")
)]
pub(crate) const LINUX_WINDOW_RADIUS: f32 = 12.0;

/// 与窗口圆角同心的卡片圆角，相对窗口圆角半径的下限（比例）。
#[allow(dead_code, reason = "retained for cross-platform or future callers")]
const MIN_CONCENTRIC: f32 = 0.5;

impl App {
    /// 按系统窗口更新 `WindowState::corner_radii`；全屏或最大化时窗口没有圆角。
    ///
    /// 在窗口创建、渲染器初始化、大小改变与窗口装饰改变时调用。
    pub(in crate::app) fn sync_window_corners(&mut self) {
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let rounded = self.window.controls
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

    /// 返回卡片 `card` 四角的圆角半径（逻辑像素，顺序为左上、右上、右下、左下）。
    ///
    /// 卡片的角与窗口的圆角相距（两个方向上都）小于窗口圆角的半径时，与窗口圆角同心：半径为
    /// 窗口圆角减去相距的距离，且不小于 [`MIN_CONCENTRIC`] 倍的窗口圆角。其余的角，以及窗口
    /// 没有圆角（最大化、全屏、未启用透明圆角）时，半径为 `RADIUS_ISLAND`。
    #[allow(dead_code, reason = "retained for cross-platform or future callers")]
    pub(crate) fn island_corners(&self, card: Rect) -> [f32; 4] {
        let zoom = self.zoom();
        let window = self.layout.window;
        let left = card.x - window.x;
        let top = card.y - window.y;
        let right = window.right() - card.right();
        let bottom = window.bottom() - card.bottom();
        // 卡片可能因舍入越出窗口边缘不到半个逻辑像素，仍按贴边处理。
        let corner = |outer: f32, dx: f32, dy: f32| {
            let outer = outer / zoom;
            let near = |gap: f32| (-0.5..outer).contains(&gap);
            if outer > 0.0 && near(dx) && near(dy) {
                (outer - dx.max(dy).max(0.0)).max(outer * MIN_CONCENTRIC)
            } else {
                RADIUS_ISLAND
            }
        };
        let [top_left, top_right, bottom_right, bottom_left] = self.window.corner_radii;
        [
            corner(top_left, left, top),
            corner(top_right, right, top),
            corner(bottom_right, right, bottom),
            corner(bottom_left, left, bottom),
        ]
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
