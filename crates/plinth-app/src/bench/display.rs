//! 静默测量窗口固定在同一台显示器。AppKit 默认居中可能随前台应用在不同缩放的屏幕间切换。

use winit::dpi::{LogicalPosition, PhysicalSize};
use winit::event_loop::ActiveEventLoop;
use winit::monitor::MonitorHandle;
use winit::platform::macos::MonitorHandleExtMacOS;
use winit::window::Window;

pub(crate) fn select(event_loop: &ActiveEventLoop) -> Option<MonitorHandle> {
    let Some(request) = std::env::var_os("PLINTH_BENCH_DISPLAY") else {
        return event_loop.primary_monitor();
    };
    let request = request.to_str()?;
    let mut monitors = event_loop.available_monitors().filter(|monitor| {
        let size = monitor.size();
        request == format!("{}x{}", size.width, size.height)
    });
    let only = monitors.next()?;
    monitors.next().is_none().then_some(only)
}

pub(crate) fn center(monitor: &MonitorHandle, width: f64, height: f64) -> LogicalPosition<f64> {
    let scale = monitor.scale_factor();
    let origin = monitor.position().to_logical::<f64>(scale);
    let size = monitor.size().to_logical::<f64>(scale);
    LogicalPosition::new(
        origin.x + ((size.width - width) / 2.0).max(0.0).floor(),
        origin.y + ((size.height - height) / 2.0).max(0.0).floor(),
    )
}

/// `AppKit` 有时会把新窗口放到当前活动桌面。先在初始化渲染器前复位，
/// 上屏时再复核一次。只移动当前测量窗口，不激活窗口、切换桌面或重启采样。
pub(crate) fn align(window: &Window, monitor: &MonitorHandle, position: LogicalPosition<f64>) {
    if window.current_monitor().as_ref() != Some(monitor) {
        window.set_outer_position(position);
    }
}

/// 上屏后回读实际落点，包括内存测量。跨进程校验使用屏幕编号、像素、缩放和刷新率。
pub(crate) fn report(window: &Window, expected: &MonitorHandle) -> bool {
    let Some(actual) = window.current_monitor().filter(|m| m == expected) else {
        return false;
    };
    let PhysicalSize { width, height } = actual.size();
    let size = window.inner_size();
    println!(
        "PLINTH bench_display={}:{width}x{height}:{}mHz:{}x{}@{}",
        actual.native_id(),
        actual.refresh_rate_millihertz().unwrap_or_default(),
        size.width,
        size.height,
        window.scale_factor()
    );
    true
}
