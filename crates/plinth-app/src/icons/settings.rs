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

/// 绘制「外观」图标，12×12：一个圆，右半边实心，表示浅色和深色两套配色。
///
/// 用于设置的分类栏。
pub fn appearance(frame: &mut Frame<'_>, (cx, cy): (f32, f32), color: Color, clip: Rect) {
    frame.stroke(&[Stroke::Circle(cx, cy, RING)], RING_STROKE, color, clip);
    // 半径 `RING / 2`、笔宽 `RING` 的圆正好铺满整个圆面，裁掉左半边。
    let half = Rect::new(cx, cy - RING, RING, RING * 2.0).intersect(clip);
    frame.stroke(&[Stroke::Circle(cx, cy, RING / 2.0)], RING, color, half);
}

/// 绘制「编辑器」图标，14×11：一对尖括号，中间一道斜线，即「</>」。
///
/// 用于设置的分类栏。
pub fn code(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    code_scaled(frame, center, 1.0, color, clip);
}

/// 绘制「连接 Agent」图标，14×10：一对左右尖括号「<>」。
///
/// 用于设置的分类栏。
pub fn brackets(frame: &mut Frame<'_>, (cx, cy): (f32, f32), color: Color, clip: Rect) {
    let lines = [
        Stroke::Line(cx - 2.0, cy - 4.0, cx - 6.0, cy),
        Stroke::Line(cx - 6.0, cy, cx - 2.0, cy + 4.0),
        Stroke::Line(cx + 2.0, cy - 4.0, cx + 6.0, cy),
        Stroke::Line(cx + 6.0, cy, cx + 2.0, cy + 4.0),
    ];
    frame.stroke(&lines, RING_STROKE, color, clip);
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

/// 绘制「导入与导出」图标，约 13×11：上下两条反向水平传输箭头。
///
/// 用于设置的分类栏。
pub fn import_export(frame: &mut Frame<'_>, (cx, cy): (f32, f32), color: Color, clip: Rect) {
    let strokes = [
        // 上箭头向右（导出）
        Stroke::Line(cx - 5.5, cy - 2.5, cx + 5.5, cy - 2.5),
        Stroke::Line(cx + 2.5, cy - 5.0, cx + 5.5, cy - 2.5),
        Stroke::Line(cx + 2.5, cy, cx + 5.5, cy - 2.5),
        // 下箭头向左（导入）
        Stroke::Line(cx - 5.5, cy + 2.5, cx + 5.5, cy + 2.5),
        Stroke::Line(cx - 2.5, cy, cx - 5.5, cy + 2.5),
        Stroke::Line(cx - 2.5, cy + 5.0, cx - 5.5, cy + 2.5),
    ];
    frame.stroke(&strokes, RING_STROKE, color, clip);
}

/// 绘制「Markdown」图标，15×11：圆角框内左侧为「M」，右侧为向下箭头。
///
/// 用于设置的分类栏。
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
    frame.stroke(shapes.as_slice(), RING_STROKE, color, clip);
}

/// 绘制「图像与附件」图标，15×11：圆角框内一道山峰折线和右上角太阳圆点。
///
/// 用于设置的分类栏。
pub fn image(frame: &mut Frame<'_>, (cx, cy): (f32, f32), color: Color, clip: Rect) {
    let (w, h) = (15.0, 11.0);
    let (x, y) = (cx - w / 2.0, cy - h / 2.0);
    let mountain = [
        Stroke::Line(x + 2.5, y + 8.5, x + 6.0, y + 5.0),
        Stroke::Line(x + 6.0, y + 5.0, x + 8.5, y + 7.25),
        Stroke::Line(x + 8.5, y + 7.25, x + 10.25, y + 5.75),
        Stroke::Line(x + 10.25, y + 5.75, x + 12.5, y + 8.5),
    ];
    let shapes: Strokes<12> = joined(&[&rounded_outline(x, y, w, h, 2.5), &mountain]);
    frame.stroke(shapes.as_slice(), RING_STROKE, color, clip);
    frame.rect_clipped(
        Rect::new(x + 10.25, y + 2.5, 1.75, 1.75),
        color,
        0.875,
        clip,
    );
}
