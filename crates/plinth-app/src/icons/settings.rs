//! 设置浮层左侧各页的图标（外观、代码、格式化、终端、模块、快捷键），以及锁、预览的眼睛、齿轮。

use super::*;

/// 绘制锁图标（Lucide `lock`）。
pub fn lock(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    lucide(frame, LucideIcon::Lock, center, 13.5, color, clip);
}

/// 绘制状态栏的锁图标（Lucide `lock` / `lock-open`）。
pub fn status_lock(
    frame: &mut Frame<'_>,
    center: (f32, f32),
    open: bool,
    color: Color,
    clip: Rect,
) {
    let icon = if open {
        LucideIcon::LockOpen
    } else {
        LucideIcon::Lock
    };
    lucide(frame, icon, center, 13.5, color, clip);
}

/// 绘制「外观」图标（Lucide `contrast`），用于设置的分类栏。
pub fn appearance(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    lucide(frame, LucideIcon::Contrast, center, 14.5, color, clip);
}

/// 绘制「扩展」拼图图标（Lucide `puzzle`），用于设置的分类栏。
pub fn puzzle(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    lucide(frame, LucideIcon::Puzzle, center, 14.5, color, clip);
}

/// 绘制「连接 Agent」图标（Lucide `code`），用于设置的分类栏。
pub fn brackets(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    lucide(frame, LucideIcon::Code, center, 14.5, color, clip);
}

/// 按比例 `k` 缩放绘制编辑器代码图标（Lucide `code-xml`）。
pub fn code_scaled(frame: &mut Frame<'_>, center: (f32, f32), k: f32, color: Color, clip: Rect) {
    lucide(frame, LucideIcon::CodeXml, center, 15.0 * k, color, clip);
}

/// 按比例 `k` 缩放绘制「预览」眼睛图标（Lucide `eye`）。
pub fn eye(frame: &mut Frame<'_>, center: (f32, f32), k: f32, color: Color, clip: Rect) {
    lucide(frame, LucideIcon::Eye, center, 15.0 * k, color, clip);
}

/// 按比例 `k` 缩放绘制地球图标（Lucide `globe`）。
pub fn globe(frame: &mut Frame<'_>, center: (f32, f32), k: f32, color: Color, clip: Rect) {
    lucide(frame, LucideIcon::Globe, center, 14.0 * k, color, clip);
}

/// 绘制「终端」图标（Lucide `terminal`）。
pub fn console(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    lucide(frame, LucideIcon::Terminal, center, 15.0, color, clip);
}

/// 绘制「快捷键」图标（Lucide `keyboard`）。
pub fn keyboard(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    lucide(frame, LucideIcon::Keyboard, center, 15.5, color, clip);
}

/// 绘制「设置」齿轮图标（Lucide `settings`）。
pub fn gear(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    lucide(frame, LucideIcon::Settings, center, 15.0, color, clip);
}

/// 齿轮的笔画：齿圈是一条闭合折线，八个梯形的齿，齿根在半径 `root`、齿顶在半径 `tip`，齿顶比
/// 齿根窄；中间半径 `hub` 的轴孔。
///
/// 齿画成梯形而不是径向短线：短线围成一圈时形似放射状的光晕，看不出是齿。
pub(super) fn gear_shape((cx, cy): (f32, f32), (root, tip, hub): (f32, f32, f32)) -> [Stroke; 33] {
    let step = PI / 4.0;
    let (base, top) = (step * 0.3, step * 0.17);
    let at = |angle: f32, r: f32| (cx + r * angle.cos(), cy + r * angle.sin());
    // 每个齿四个点：齿根左、齿顶左、齿顶右、齿根右。
    let points: [(f32, f32); 32] = std::array::from_fn(|j| {
        let a = (j / 4) as f32 * step;
        match j % 4 {
            0 => at(a - base, root),
            1 => at(a - top, tip),
            2 => at(a + top, tip),
            _ => at(a + base, root),
        }
    });
    std::array::from_fn(|i| match points.get(i) {
        Some(&p) => {
            let q = points[(i + 1) % points.len()];
            Stroke::Line(p.0, p.1, q.0, q.1)
        }
        None => Stroke::Circle(cx, cy, hub),
    })
}

/// 绘制「导入与导出」图标（Lucide `arrow-left-right`），用于设置的分类栏。
pub fn import_export(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    lucide(frame, LucideIcon::ArrowLeftRight, center, 14.5, color, clip);
}

/// 绘制「Markdown」专属领域标志（`M↓` 圆角框，15×11）。
///
/// Lucide 官方无 Markdown 商标图标，保留专用矢量标志并将线宽对齐到 Lucide `14.5px` 档位（`1.22`）。
pub fn markdown(frame: &mut Frame<'_>, (cx, cy): (f32, f32), color: Color, clip: Rect) {
    let (w, h) = (15.0, 11.0);
    let (x, y) = (cx - w / 2.0, cy - h / 2.0);
    let glyphs = [
        // 左侧 M 折线
        Stroke::Line(x + 3.0, y + 8.0, x + 3.0, y + 3.0),
        Stroke::Line(x + 3.0, y + 3.0, x + 5.25, y + 5.5),
        Stroke::Line(x + 5.25, y + 5.5, x + 7.5, y + 3.0),
        Stroke::Line(x + 7.5, y + 3.0, x + 7.5, y + 8.0),
        // 右侧向下箭头
        Stroke::Line(x + 10.75, y + 3.0, x + 10.75, y + 8.0),
        Stroke::Line(x + 9.25, y + 6.5, x + 10.75, y + 8.0),
        Stroke::Line(x + 12.25, y + 6.5, x + 10.75, y + 8.0),
    ];
    let shapes: Strokes<15> = joined(&[&rounded_outline(x, y, w, h, 2.5), &glyphs]);
    frame.stroke(shapes.as_slice(), 1.22, color, clip);
}

/// 绘制「图像与附件」图标（Lucide `image`），用于设置的分类栏。
pub fn image(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    lucide(frame, LucideIcon::Image, center, 14.5, color, clip);
}
