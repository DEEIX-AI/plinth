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

/// 绘制「外观」图标（MingCute `contrast`），用于设置的分类栏。
pub fn appearance(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::Contrast, center, 14.5, color, clip);
}

/// 绘制「扩展」拼图图标（MingCute `plugin_2`），用于设置的分类栏。
pub fn puzzle(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::Puzzle, center, 14.5, color, clip);
}

/// 绘制「连接 Agent」图标（MingCute `code`），用于设置的分类栏。
pub fn brackets(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::Code, center, 14.5, color, clip);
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

/// 绘制「终端」图标（MingCute `terminal_box`）。
pub fn console(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::SquareTerminal, center, 15.0, color, clip);
}

/// 绘制「快捷键」图标（MingCute `keyboard`）。
pub fn keyboard(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::Keyboard, center, 15.5, color, clip);
}

/// 绘制「设置」齿轮图标（MingCute `settings_1`）。
pub fn gear(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::Settings, center, 15.0, color, clip);
}

/// 绘制「导入与导出」图标（MingCute `transfer`），用于设置的分类栏。
pub fn import_export(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::ArrowLeftRight, center, 14.5, color, clip);
}

/// 绘制「Markdown」专属领域标志（MingCute `markdown`），用于设置的分类栏。
pub fn markdown(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::Markdown, center, 15.5, color, clip);
}

/// 绘制「图像与附件」图标（MingCute `pic`），用于设置的分类栏。
pub fn image(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::Image, center, 14.5, color, clip);
}
