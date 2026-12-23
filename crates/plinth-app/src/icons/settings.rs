//! 设置浮层左侧各页的图标（外观、代码、格式化、终端、模块、快捷键），以及锁、预览的眼睛、齿轮。

use super::*;

/// 绘制锁图标（MingCute `lock`）。
pub fn lock(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::Lock, center, 13.5, color, clip);
}

/// 绘制状态栏的锁图标（MingCute `lock` / `unlock`）。
pub fn status_lock(
    frame: &mut Frame<'_>,
    center: (f32, f32),
    open: bool,
    color: Color,
    clip: Rect,
) {
    let icon = if open { UiIcon::LockOpen } else { UiIcon::Lock };
    ui(frame, icon, center, 13.5, color, clip);
}

/// 按比例 `k` 缩放绘制编辑器代码图标（MingCute `brackets_angle`）。
pub fn code_scaled(frame: &mut Frame<'_>, center: (f32, f32), k: f32, color: Color, clip: Rect) {
    ui(frame, UiIcon::CodeXml, center, 15.0 * k, color, clip);
}

/// 按比例 `k` 缩放绘制「预览」眼睛图标（MingCute `eye`）。
pub fn eye(frame: &mut Frame<'_>, center: (f32, f32), k: f32, color: Color, clip: Rect) {
    ui(frame, UiIcon::Eye, center, 15.0 * k, color, clip);
}

/// 按比例 `k` 缩放绘制地球图标（MingCute `earth_2`）。
pub fn globe(frame: &mut Frame<'_>, center: (f32, f32), k: f32, color: Color, clip: Rect) {
    ui(frame, UiIcon::Globe, center, 14.0 * k, color, clip);
}

/// 绘制「快捷键」图标（MingCute `keyboard`）。
pub fn keyboard(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::Keyboard, center, 15.5, color, clip);
}

/// 绘制「设置」齿轮图标。
pub fn gear(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::Settings, center, 15.0, color, clip);
}
