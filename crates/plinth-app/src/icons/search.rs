//! 查找和全局搜索的按钮：筛选、替换、正则、整词。

use super::*;

/// 绘制快速打开面板中的放大镜图标（MingCute `search`）。
pub fn magnifier(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::Search, center, 15.0, color, clip);
}

/// 绘制「清除搜索结果」图标（MingCute `list_x`）。
pub fn clear_results(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::ListX, center, 14.0, color, clip);
}

/// 绘制「过滤」图标（MingCute `filter_2`）。
pub fn filter(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::Funnel, center, 13.5, color, clip);
}

/// 绘制「被忽略的文件」图标（MingCute `file_forbid`）。
pub fn ignored_files(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::FileX, center, 13.5, color, clip);
}

/// 绘制「全部展开」图标（MingCute `chevrons_up_down`）。
pub fn expand_all(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::ChevronsUpDown, center, 14.0, color, clip);
}

/// 绘制「替换」图标（自定义 `replace`）。
pub fn replace_one(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::Replace, center, 14.0, color, clip);
}

/// 绘制「全部替换」图标（自定义 `replace-all`）。
pub fn replace_all(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::ReplaceAll, center, 14.0, color, clip);
}

/// 绘制「正则」图标（自定义 `regex`）。
pub fn regex(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::Regex, center, 13.5, color, clip);
}

/// 绘制全字匹配开关中文字下方的托架：一条横线，两端向上翘，宽度为 `width`。
pub fn word_bracket(
    frame: &mut Frame<'_>,
    (cx, y): (f32, f32),
    width: f32,
    color: Color,
    clip: Rect,
) {
    let (left, right) = (cx - width / 2.0, cx + width / 2.0);
    let lines = [
        Stroke::Line(left, y - 2.5, left, y),
        Stroke::Line(left, y, right, y),
        Stroke::Line(right, y, right, y - 2.5),
    ];
    frame.stroke(&lines, GLYPH_STROKE, color, clip);
}
