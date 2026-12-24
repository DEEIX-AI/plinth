//! 窗口的大小和位置：关闭时记下，建窗口时按当前的显示器校验以后沿用。

#![cfg_attr(
    target_arch = "wasm32",
    allow(dead_code, reason = "desktop-only; not called on wasm32")
)]

use web_time::{Duration, Instant};

use plinth_config::WindowFrame;
use winit::dpi::{LogicalPosition, PhysicalPosition, PhysicalSize, Position};
use winit::monitor::MonitorHandle;

use crate::app::App;

/// 窗口内容区的默认宽度（逻辑像素）。
pub(super) const DEFAULT_WIDTH: f64 = 1280.0;
/// 窗口内容区的默认高度（逻辑像素）。
pub(super) const DEFAULT_HEIGHT: f64 = 820.0;
/// 窗口内容区的最小宽度（逻辑像素）。
pub(in crate::app) const MIN_WIDTH: f64 = 360.0;
/// 窗口内容区的最小高度（逻辑像素）。
pub(in crate::app) const MIN_HEIGHT: f64 = 500.0;
/// 窗口至少要有这么多留在显示器内（逻辑像素），用户才能把它拖回来。
///
/// 取 128，与主流编辑器恢复窗口时的边距一致。
const VISIBLE_MARGIN: f64 = 128.0;

/// 窗口大小或位置最后一次变化之后，等待多久再记录窗口的大小和位置。
///
/// macOS 的缩放和还原动画逐帧改变窗口大小，除最后几帧外 `isZoomed` 均为否，动画中的大小不能当作
/// 正常大小记录。在 Apple M4 Pro、macOS 27.2 上实测，缩放和还原动画各约 340 ms；取 500 ms，
/// 记录时动画已结束。
pub(in crate::app) const FRAME_SETTLE: Duration = Duration::from_millis(500);

/// 一台显示器。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Screen {
    /// 左上角的横坐标（物理像素）。
    pub x: f64,
    /// 左上角的纵坐标（物理像素）。
    pub y: f64,
    /// 宽度（物理像素）。
    pub width: f64,
    /// 高度（物理像素）。
    pub height: f64,
    /// 缩放比例。
    pub scale: f64,
    /// 可用区域（显示器减去任务栏等系统保留区域）的宽度和高度（物理像素）；只在 Windows 上
    /// 读取，其他系统为 `None`。
    pub work: Option<(f64, f64)>,
}

/// 校验之后的窗口大小和位置。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Placement {
    /// 内容区的宽度（逻辑像素）。
    pub width: f64,
    /// 内容区的高度（逻辑像素）。
    pub height: f64,
    /// 外框左上角的（横，纵）坐标（物理像素）；不恢复位置时为 `None`，由系统决定。
    pub position: Option<(f64, f64)>,
}

/// 按当前的显示器校验 `frame`。
///
/// 显示器拔掉、分辨率变小以后，窗口的顶边或者足够宽的一段不在任何显示器上时不恢复位置；大小
/// 不超过窗口所在的显示器（不恢复位置时是第一台），也不小于窗口的最小尺寸。
///
/// Windows 按当前显示器的可用区域限制尺寸。普通窗口也可能恰好铺满可用区域，仍保留其位置。
pub(super) fn place(frame: &WindowFrame, screens: &[Screen]) -> Placement {
    let size_on = |screen: &Screen| {
        let (w, h) = screen.work.unwrap_or((screen.width, screen.height));
        (
            frame.width.min(w / screen.scale),
            frame.height.min(h / screen.scale),
        )
    };
    let found = frame.position.and_then(|(x, y)| {
        screens.iter().find(|screen| {
            // macOS 的物理坐标是同一个逻辑桌面坐标乘以各屏缩放。校验和真正定位必须指向同一点。
            let (x, y) = if cfg!(target_os = "macos") {
                (
                    x / frame.scale * screen.scale,
                    y / frame.scale * screen.scale,
                )
            } else {
                (x, y)
            };
            let margin = VISIBLE_MARGIN * screen.scale;
            let right = x + size_on(screen).0.max(MIN_WIDTH) * screen.scale;
            let overlap = right.min(screen.x + screen.width) - x.max(screen.x);
            overlap >= margin && y >= screen.y && y <= screen.y + screen.height - margin
        })
    });
    let (width, height) = found
        .or(screens.first())
        .map_or((frame.width, frame.height), size_on);
    Placement {
        width: width.max(MIN_WIDTH),
        height: height.max(MIN_HEIGHT),
        position: found.and(frame.position),
    }
}

/// 新窗口相对打开它的窗口往右下错开的距离（逻辑像素）：与 macOS 标题栏的高度接近，层叠的
/// 各窗口露出标题栏。
const CASCADE: f64 = 28.0;

/// 返回从外框左上角位于 `at`（物理像素）、缩放比例为 `scale` 的窗口打开的新窗口的外框左上角
/// 位置（物理像素）：往右下错开 [`CASCADE`]。
pub(super) fn cascaded((x, y): (f64, f64), scale: f64) -> (f64, f64) {
    (x + CASCADE * scale, y + CASCADE * scale)
}

/// 物理像素的坐标换成建窗口用的位置。
///
/// macOS 的坐标按各显示器自己的缩放比例换算，建窗口时不知道窗口会落在哪一台，用记录时的比例
/// 换回逻辑坐标；其他系统的物理坐标在所有显示器之间是连续的，直接使用。
pub(super) fn window_position((x, y): (f64, f64), scale: f64) -> Position {
    if cfg!(target_os = "macos") {
        LogicalPosition::new(x / scale, y / scale).into()
    } else {
        PhysicalPosition::new(x, y).into()
    }
}

/// 新建的设置窗口按来源窗口的外框居中，并限制在来源显示器内。
///
/// 物理像素的外框包含原生标题栏与边框，不受界面缩放影响。Wayland 等不支持窗口坐标的平台
/// 继续由系统定位；最小化的来源窗口也不用于定位。
pub(super) fn center_settings(window: &winit::window::Window, owner: &winit::window::Window) {
    if owner.is_minimized() == Some(true) {
        return;
    }
    let Ok(at) = owner.outer_position() else {
        return;
    };
    let screen = owner.current_monitor().map(|m| (m.position(), m.size()));
    window.set_outer_position(centered(
        at,
        owner.outer_size(),
        window.outer_size(),
        screen,
    ));
}

/// 按外框计算居中位置；超过显示器边界时移到边界内，放不下的方向贴着显示器起点。
fn centered(
    at: PhysicalPosition<i32>,
    owner: PhysicalSize<u32>,
    size: PhysicalSize<u32>,
    screen: Option<(PhysicalPosition<i32>, PhysicalSize<u32>)>,
) -> PhysicalPosition<i32> {
    let axis = |at: i32, owner: u32, size: u32, screen: Option<(i32, u32)>| {
        let center = (f64::from(at) + (f64::from(owner) - f64::from(size)) / 2.0).round();
        let value = screen.map_or(center, |(start, span)| {
            let start = f64::from(start);
            center.clamp(
                start,
                (start + f64::from(span) - f64::from(size)).max(start),
            )
        });
        value as i32
    };
    PhysicalPosition::new(
        axis(
            at.x,
            owner.width,
            size.width,
            screen.map(|(at, s)| (at.x, s.width)),
        ),
        axis(
            at.y,
            owner.height,
            size.height,
            screen.map(|(at, s)| (at.y, s.height)),
        ),
    )
}

/// 返回显示器 `monitor` 可用区域的宽度和高度（物理像素）；只在 Windows 上读取。
fn work_size(monitor: &winit::monitor::MonitorHandle) -> Option<(f64, f64)> {
    #[cfg(windows)]
    {
        use winit::platform::windows::MonitorHandleExtWindows;
        crate::windows::work_size(monitor.hmonitor())
    }
    #[cfg(not(windows))]
    {
        let _ = monitor;
        None
    }
}

/// 当前连接的显示器。
pub(super) fn screens(monitors: impl Iterator<Item = MonitorHandle>) -> Vec<Screen> {
    monitors
        .map(|monitor| {
            let (at, size) = (monitor.position(), monitor.size());
            Screen {
                x: f64::from(at.x),
                y: f64::from(at.y),
                width: f64::from(size.width),
                height: f64::from(size.height),
                scale: monitor.scale_factor(),
                work: work_size(&monitor),
            }
        })
        .collect()
}

impl App {
    /// 用于新建设置窗口居中的来源句柄；窗口隐藏或尚未创建时为 `None`。
    pub(crate) fn settings_window_owner(&self) -> Option<std::sync::Arc<winit::window::Window>> {
        self.window.handle.clone().filter(|_| !self.window.hidden)
    }

    /// 安排在 [`FRAME_SETTLE`] 之后记录窗口的大小和位置；在此之前再次调用时推迟到新的时刻。
    pub(in crate::app) fn window_frame_changed(&mut self) {
        if !self.settings.standalone {
            self.window.frame_due = Some(Instant::now() + FRAME_SETTLE);
        }
    }

    /// 到达安排的时刻时记录窗口的大小和位置，返回下一次唤醒的时刻；没有待记录的变化时返回 `None`。
    pub(in crate::app) fn window_frame_tick(&mut self, now: Instant) -> Option<Instant> {
        let due = self.window.frame_due?;
        if now < due {
            return Some(due);
        }
        self.window.frame_due = None;
        self.note_window_frame();
        None
    }

    /// 记录窗口当前的大小和位置；窗口最大化、全屏或最小化时不记录，还原后恢复到记录的大小。
    pub(super) fn note_window_frame(&mut self) {
        let Some(window) = &self.window.handle else {
            return;
        };
        if self.settings.standalone
            || self.window.hidden
            || window.is_minimized() == Some(true)
            || window.is_maximized()
            || window.fullscreen().is_some()
        {
            return;
        }
        let inner = window.inner_size();
        let scale = window.scale_factor();
        let size = inner.to_logical::<f64>(scale);
        if size.width <= 0.0 || size.height <= 0.0 {
            return;
        }
        let at = window.outer_position().ok();
        self.window.frame = Some(WindowFrame {
            position: at.map(|at| (f64::from(at.x), f64::from(at.y))),
            width: size.width,
            height: size.height,
            scale,
            maximized: false,
        });
    }

    /// 返回窗口此刻要记下的大小和位置，含是否最大化；不记录窗口位置或窗口隐藏时为 `None`。
    pub(in crate::app) fn window_frame_now(&mut self) -> Option<WindowFrame> {
        if self.settings.standalone
            || self.config.restore_window == Some(false)
            || self.window.hidden
        {
            return None;
        }
        // 关闭时直接读取最终尺寸，不能依赖最后一次移动、缩放事件或延时记录已送达。
        self.window.frame_due = None;
        self.note_window_frame();
        let mut frame = self.window.frame?;
        if let Some(window) = &self.window.handle {
            frame.maximized = window.is_maximized();
        }
        Some(frame)
    }

    /// 新窗口沿用记录的尺寸，从其他窗口打开时可以指定层叠位置。
    pub(in crate::app) fn opening_window_frame(
        &mut self,
        default_w: f64,
        default_h: f64,
    ) -> Option<WindowFrame> {
        let saved = self.saved_window_frame();
        let Some((position, scale)) = self.opening.cascade.take() else {
            return saved;
        };
        // 恢复已知目录时优先使用该目录自己的位置。新建窗口和拖出标签仍按来源定位。
        if saved.is_some() && self.workspace_frame().and_then(|f| f.position).is_some() {
            return saved;
        }
        Some(WindowFrame {
            position: Some(position),
            width: saved.map_or(default_w, |f| f.width),
            height: saved.map_or(default_h, |f| f.height),
            scale,
            maximized: false,
        })
    }

    fn workspace_frame(&self) -> Option<WindowFrame> {
        self.state.session_for(self.editor.root()?)?.window
    }

    /// macOS 复用最后一个隐藏窗口时，不会再经过创建窗口的定位流程。
    pub(super) fn restore_hidden_frame(&mut self) {
        let Some(frame) = self.saved_window_frame() else {
            return;
        };
        self.window.frame = Some(frame);
        let Some(window) = self
            .window
            .handle
            .as_ref()
            .filter(|w| w.fullscreen().is_none())
        else {
            return;
        };
        let placed = place(&frame, &screens(window.available_monitors()));
        if window.is_maximized() {
            window.set_maximized(false);
        }
        let _ =
            window.request_inner_size(winit::dpi::LogicalSize::new(placed.width, placed.height));
        if let Some(position) = placed.position {
            window.set_outer_position(window_position(position, frame.scale));
        }
        if frame.maximized {
            window.set_maximized(true);
        }
    }

    /// 同类窗口以最后关闭的为准。独立文档和普通窗口互不覆盖。
    pub(super) fn remember_window(&mut self) {
        if let Some(frame) = self.window_frame_now() {
            let standalone = self.window.standalone_doc;
            self.update_state(|state| {
                if standalone {
                    state.standalone_window = Some(frame);
                } else {
                    state.window = Some(frame);
                }
            });
        }
    }

    /// 独立文档使用单独的记录。普通窗口优先使用目录自己的记录。
    pub(crate) fn saved_window_frame(&self) -> Option<WindowFrame> {
        // 测量时窗口大小必须固定，测量结果才可比较。
        if self.settings.standalone
            || self.config.restore_window == Some(false)
            || self.frame.bench.silent()
        {
            return None;
        }
        if self.window.standalone_doc {
            return self.state.standalone_window;
        }
        self.workspace_frame().or(self.state.window)
    }
}

#[cfg(test)]
mod tests;
