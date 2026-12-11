//! 查找和全局搜索的按钮：筛选、替换、正则、整词。

use super::*;

/// 绘制快速打开面板中的放大镜图标（Lucide `search`）。
pub fn magnifier(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    lucide(frame, LucideIcon::Search, center, 15.0, color, clip);
}

/// 绘制「清除搜索结果」图标，12×12：三行文字，右下角叠着一个叉。
pub fn clear_results(frame: &mut Frame<'_>, (cx, cy): (f32, f32), color: Color, clip: Rect) {
    let (left, top) = (cx - 6.0, cy - 5.0);
    let lines = [
        Stroke::Line(left, top, left + 11.0, top),
        Stroke::Line(left, top + 4.0, left + 7.0, top + 4.0),
        Stroke::Line(left, top + 8.0, left + 4.0, top + 8.0),
    ];
    let (x, y, h) = (cx + 3.0, cy + 4.0, 2.25);
    let cross = [
        Stroke::Line(x - h, y - h, x + h, y + h),
        Stroke::Line(x - h, y + h, x + h, y - h),
    ];
    frame.stroke(&lines, RING_STROKE, color, clip);
    frame.stroke(&cross, RING_STROKE, color, clip);
}

/// 绘制「过滤」图标，12×11：漏斗，上沿一道横线向下收窄为一根短柄。
pub fn filter(frame: &mut Frame<'_>, (cx, cy): (f32, f32), color: Color, clip: Rect) {
    let (top, neck, bottom) = (cy - 5.0, cy + 0.5, cy + 5.5);
    let shapes = [
        Stroke::Line(cx - 6.0, top, cx + 6.0, top),
        Stroke::Line(cx - 6.0, top, cx - 1.5, neck),
        Stroke::Line(cx + 6.0, top, cx + 1.5, neck),
        Stroke::Line(cx - 1.5, neck, cx - 1.5, bottom),
        Stroke::Line(cx + 1.5, neck, cx + 1.5, bottom - 1.5),
        Stroke::Line(cx + 1.5, bottom - 1.5, cx - 1.5, bottom),
    ];
    frame.stroke(&shapes, RING_STROKE, color, clip);
}

/// 绘制「被忽略的文件」图标：一个文件，被一条斜线划过。
pub fn ignored_files(frame: &mut Frame<'_>, (cx, cy): (f32, f32), color: Color, clip: Rect) {
    let file = rounded_outline(cx - 4.5, cy - 6.0, 9.0, 12.0, 1.5);
    let slash = [Stroke::Line(cx - 6.5, cy + 5.5, cx + 6.5, cy - 5.5)];
    frame.stroke(&file, RING_STROKE, color, clip);
    frame.stroke(&slash, RING_STROKE, color, clip);
}

/// 绘制「全部展开」图标，与「全部折叠」成对：卡片相同，卡片内是加号。
pub fn expand_all(frame: &mut Frame<'_>, (cx, cy): (f32, f32), color: Color, clip: Rect) {
    let card = rounded_outline(cx - 5.5, cy - 3.0, 11.0, 9.0, 2.0);
    let back = [Stroke::Line(cx - 3.5, cy - 6.0, cx + 3.5, cy - 6.0)];
    frame.stroke(&card, RING_STROKE, color, clip);
    frame.stroke(&back, RING_STROKE, color, clip);
    frame.stroke(&small_plus(cx, cy + 1.5, 2.5), RING_STROKE, color, clip);
}

/// 绘制「替换」和「全部替换」图标，12×12：一个圆角框（表示输入框中的文字），一支箭头从右上方
/// 横向伸来，圆角拐弯后向下指进框内。
///
/// `stacked` 为 `true` 时框较矮，下方多一道线，表示叠放。
fn replace_icon(
    frame: &mut Frame<'_>,
    (cx, cy): (f32, f32),
    stacked: bool,
    color: Color,
    clip: Rect,
) {
    let (top, bottom) = if stacked {
        (cy - 2.0, cy + 4.0)
    } else {
        (cy - 1.0, cy + 6.0)
    };
    let (r, arm) = (2.0, 2.25);
    let (stem, from, tip) = (cx, cy - 6.0, top + 4.0);
    let [a, b, c, d, e, f, g, h] = rounded_outline(cx - 6.0, top, 12.0, bottom - top, r);
    // 最后一条是叠放效果下方的那道线，`stacked` 为 `false` 时不画。箭头穿过框的上沿，需要和框
    // 一起描边，交叉处才不会叠出更深的颜色。
    let shapes = [
        Stroke::Line(cx + 5.5, from, stem + r, from),
        Stroke::Arc(stem + r, from + r, r, -PI, -FRAC_PI_2),
        Stroke::Line(stem, from + r, stem, tip),
        Stroke::Line(stem - arm, tip - arm, stem, tip),
        Stroke::Line(stem + arm, tip - arm, stem, tip),
        a,
        b,
        c,
        d,
        e,
        f,
        g,
        h,
        Stroke::Line(cx - 4.0, cy + 6.5, cx + 4.0, cy + 6.5),
    ];
    let count = if stacked {
        shapes.len()
    } else {
        shapes.len() - 1
    };

    frame.stroke(&shapes[..count], RING_STROKE, color, clip);
}

/// 绘制「替换」图标，12×12。
pub fn replace_one(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    replace_icon(frame, center, false, color, clip);
}

/// 绘制「全部替换」图标，12×12：与「替换」相同，框下方多一道线。
pub fn replace_all(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    replace_icon(frame, center, true, color, clip);
}

/// 绘制「正则」图标，约 12×12：左下一个点，右上一个星号，即「.*」。
pub fn regex(frame: &mut Frame<'_>, (cx, cy): (f32, f32), color: Color, clip: Rect) {
    let (sx, sy, r) = (cx + 2.0, cy - 2.0, 3.5);
    let (dx, dy) = (r * 0.866, r * 0.5);
    let star = [
        Stroke::Line(sx, sy - r, sx, sy + r),
        Stroke::Line(sx - dx, sy - dy, sx + dx, sy + dy),
        Stroke::Line(sx - dx, sy + dy, sx + dx, sy - dy),
    ];
    frame.stroke(&star, GLYPH_STROKE, color, clip);

    // 零长度的线段画出来就是圆点。
    let dot = Stroke::Line(cx - 3.5, cy + 4.0, cx - 3.5, cy + 4.0);
    frame.stroke(&[dot], 2.75, color, clip);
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
