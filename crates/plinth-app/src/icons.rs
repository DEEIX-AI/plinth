//! 界面图标：主体采用双变体矢量图标（`MingCute` v1.60 与 Plinth 自绘图标），少数随动画
//! 连续旋转或按像素对齐绘制的微小几何记号（折叠箭头、进度环、缩放按钮、行号书签）保留
//! 运行时 `frame.stroke` 绘制。
//!
//! 图标尺寸以「宽×高」标注，单位为逻辑像素。多数图标以中心点定位；文件、目录、新建文件与文档
//! 图标以左上角定位，具体见各函数的参数说明。

mod files;
mod registry;
mod search;
mod settings;
mod svg;
mod writing;

pub use files::*;
pub use registry::{
    UiIcon, draw as ui, draw_semantic as ui_semantic, draw_variant as ui_variant, set_style,
    with_emphasized,
};
pub use search::*;
pub use settings::*;
pub use writing::*;

use std::f32::consts::{FRAC_1_SQRT_2, FRAC_PI_2, PI};

use plinth_render::{Color, Frame, Rect, Stroke};

pub(crate) use plinth_render::rounded_outline;

/// 线条图标的笔宽（逻辑像素）。
///
/// 顶栏、目录、新建文件、工具栏图标与文件内的记号共用该笔宽，并排放在同一行时笔画粗细一致。
/// 取值为调参结果：笔宽在 1.25 逻辑像素时，圆头描边在 1 倍与 2 倍像素密度下都不出现断点。
const STROKE: f32 = 1.25;
/// 全字匹配托架等描边记号的笔宽（逻辑像素），等于 `STROKE`。
const GLYPH_STROKE: f32 = STROKE;
/// 箭头（折叠展开、路径分隔、下拉）的笔宽（逻辑像素）。
///
/// 箭头只有两笔，按 `STROKE` 绘制时视觉重量高于同一行的文字，因此单独取更细的笔宽；取值为
/// 调参结果，作用范围限于上述三类箭头。
const CHEVRON_STROKE: f32 = 1.2;
/// 文件图标的宽度（逻辑像素）。
pub const FILE_WIDTH: f32 = 12.0;
/// 目录图标的宽度（逻辑像素），也是文件树中目录图标与文件图标所占列的列宽。
///
/// 目录图标与文件图标同在一列时，列宽取该值，文件图标在列内居中向右偏移
/// `(FOLDER_WIDTH - FILE_WIDTH) / 2`，两种图标的中心对齐，名称从同一位置起始。取值由
/// 目录图标的设计稿宽度决定。
pub const FOLDER_WIDTH: f32 = 15.0;
/// 侧栏开关图标（`sidebar`）的宽度（逻辑像素）。取值为调参结果：宽度为偶数，取整后左右两侧
/// 的留白对称。
pub const SIDEBAR_WIDTH: f32 = 16.0;

/// 箭头 `V` 形折线的开口朝向。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// 朝上。
    Up,
    /// 朝下。
    Down,
    /// 朝右。
    Right,
    /// 朝左。
    Left,
}

/// 按给定朝向绘制 `V` 形折线箭头。
///
/// `size` 是箭头两端尖点的连线长度（逻辑像素）：朝上或朝下时为宽度，朝右时为高度。
pub fn chevron(
    frame: &mut Frame<'_>,
    center: (f32, f32),
    size: f32,
    direction: Direction,
    color: Color,
    clip: Rect,
) {
    let angle = match direction {
        Direction::Up => -FRAC_PI_2,
        Direction::Down => FRAC_PI_2,
        Direction::Right => 0.0,
        Direction::Left => PI,
    };
    chevron_turned(frame, center, size, angle, color, clip);
}

/// 绘制自朝右状态顺时针转过 `angle` 弧度（`f32`，弧度制）的 `V` 形折线箭头。
///
/// 目录展开、收起时，箭头在朝右与朝下之间按动画进度转过中间的弧度。
pub fn chevron_turned(
    frame: &mut Frame<'_>,
    (cx, cy): (f32, f32),
    size: f32,
    angle: f32,
    color: Color,
    clip: Rect,
) {
    let (a, b) = (size / 2.0, size / 4.0);
    let (sin, cos) = angle.sin_cos();
    // 屏幕坐标的 `y` 轴向下，该旋转在屏幕上表现为顺时针。
    let turn = |(x, y): (f32, f32)| (cx + x * cos - y * sin, cy + x * sin + y * cos);
    let [p0, p1, p2] = [(-b, -a), (b, 0.0), (-b, a)].map(turn);
    let lines = [
        Stroke::Line(p0.0, p0.1, p1.0, p1.1),
        Stroke::Line(p1.0, p1.1, p2.0, p2.1),
    ];
    frame.stroke(&lines, CHEVRON_STROKE, color, clip);
}

/// 绘制收起图标：朝向 `direction` 的箭头，箭头尖端外侧一条边线，表示面板收入的方向。
///
/// 单独的箭头是下拉菜单的图标，边线用于区分两者。
pub fn collapse(
    frame: &mut Frame<'_>,
    (cx, cy): (f32, f32),
    direction: Direction,
    color: Color,
    clip: Rect,
) {
    let (dx, dy) = match direction {
        Direction::Up => (0.0, -1.0),
        Direction::Down => (0.0, 1.0),
        Direction::Right => (1.0, 0.0),
        Direction::Left => (-1.0, 0.0),
    };
    chevron(
        frame,
        (cx - 2.0 * dx, cy - 2.0 * dy),
        8.0,
        direction,
        color,
        clip,
    );
    let (ex, ey) = (cx + 3.0 * dx, cy + 3.0 * dy);
    // 边线和箭头同宽，垂直于箭头的朝向。
    let (hx, hy) = (4.0 * dy.abs(), 4.0 * dx.abs());
    let edge = [Stroke::Line(ex - hx, ey - hy, ex + hx, ey + hy)];
    frame.stroke(&edge, CHEVRON_STROKE, color, clip);
}

/// 绘制弹出菜单按钮右端上下排列的一对小箭头（MingCute `chevrons_up_down`）。
pub fn up_down(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::ChevronsUpDown, center, 13.0, color, clip);
}

/// 绘制外链箭头（MingCute `external_link`），表示在浏览器中打开。
pub fn external(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::ExternalLink, center, 13.5, color, clip);
}

/// 绘制提醒图标（MingCute `warning`）。
pub fn warning(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui_semantic(frame, UiIcon::Warning, center, 14.0, color, clip);
}

/// 绘制信息图标（MingCute `information`），与 [`warning`] 同列使用。
pub fn info(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::Info, center, 13.5, color, clip);
}

/// 绘制完成图标（MingCute `check_circle`）。
pub fn done(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui_semantic(frame, UiIcon::CheckCircle, center, 13.5, color, clip);
}

/// 绘制出错图标（MingCute `close_circle`）。
pub fn error(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui_semantic(frame, UiIcon::CloseCircle, center, 13.5, color, clip);
}

/// 绘制关闭图标（MingCute `close`），`size` 是叉的边长。
pub fn close(frame: &mut Frame<'_>, (cx, cy): (f32, f32), size: f32, color: Color, clip: Rect) {
    ui(frame, UiIcon::X, (cx, cy), size * 1.3, color, clip);
}

/// 绘制窗口的最小化图标：一条横线，`size` 是线长。
pub fn minimize(frame: &mut Frame<'_>, (cx, cy): (f32, f32), size: f32, color: Color, clip: Rect) {
    let h = size / 2.0;
    frame.stroke_snapped(&[Stroke::Line(cx - h, cy, cx + h, cy)], STROKE, color, clip);
}

/// 绘制窗口的最大化图标：一个方框，`size` 为边长；`restore` 为 `true` 时绘制还原图标，即前后
/// 错开 2 逻辑像素的两个方框。
pub fn maximize(
    frame: &mut Frame<'_>,
    (cx, cy): (f32, f32),
    size: f32,
    restore: bool,
    color: Color,
    clip: Rect,
) {
    let square = |x0: f32, y0: f32, s: f32| {
        [
            Stroke::Line(x0, y0, x0 + s, y0),
            Stroke::Line(x0 + s, y0, x0 + s, y0 + s),
            Stroke::Line(x0 + s, y0 + s, x0, y0 + s),
            Stroke::Line(x0, y0 + s, x0, y0),
        ]
    };
    let h = size / 2.0;
    if !restore {
        frame.stroke_snapped(&square(cx - h, cy - h, size), STROKE, color, clip);
        return;
    }
    // 前面的方框在左下，后面的方框只露出右上的两条边。
    let s = size - 2.0;
    frame.stroke_snapped(&square(cx - h, cy - h + 2.0, s), STROKE, color, clip);
    let back = [
        Stroke::Line(cx - h + 2.0, cy - h + 2.0, cx - h + 2.0, cy - h),
        Stroke::Line(cx - h + 2.0, cy - h, cx + h, cy - h),
        Stroke::Line(cx + h, cy - h, cx + h, cy + h - 2.0),
        Stroke::Line(cx + h, cy + h - 2.0, cx + h - 2.0, cy + h - 2.0),
    ];
    frame.stroke_snapped(&back, STROKE, color, clip);
}

/// 绘制加号，`size` 是边长（MingCute `add`）。
pub fn plus(frame: &mut Frame<'_>, (cx, cy): (f32, f32), size: f32, color: Color, clip: Rect) {
    ui(frame, UiIcon::Plus, (cx, cy), size * 1.4, color, clip);
}

/// 绘制减号（MingCute `minimize`），尺寸按与 [`plus`] 对称的方式缩放。
pub fn minus(frame: &mut Frame<'_>, (cx, cy): (f32, f32), size: f32, color: Color, clip: Rect) {
    ui(frame, UiIcon::Minus, (cx, cy), size * 1.4, color, clip);
}

/// 至多 `N` 个笔画的定长缓冲，用于在栈上拼接一个图标的笔画。
///
/// 图标每帧都绘制，因此不为笔画在堆上分配内存。超出容量的笔画被丢弃；容量按各图标实际用到的
/// 笔画数取，超出容量只在调试构建中由断言检查。
struct Strokes<const N: usize> {
    items: [Stroke; N],
    len: usize,
}

impl<const N: usize> Strokes<N> {
    fn new() -> Self {
        Self {
            items: [Stroke::Line(0.0, 0.0, 0.0, 0.0); N],
            len: 0,
        }
    }

    fn push(&mut self, stroke: Stroke) {
        debug_assert!(self.len < N, "图标的笔画超过 {N} 个");
        if let Some(slot) = self.items.get_mut(self.len) {
            *slot = stroke;
            self.len += 1;
        }
    }

    fn as_slice(&self) -> &[Stroke] {
        &self.items[..self.len]
    }
}

/// 工具栏图标的笔宽（逻辑像素），等于 `STROKE`。
const RING_STROKE: f32 = STROKE;
/// 进度环与旋转刷新弧的半径（逻辑像素）。
const RING: f32 = 5.5;

/// 绘制右下角翻起的「新建文件」图标。
pub fn add_file(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::FilePlus, center, 14.5, color, clip);
}

/// 绘制正面带加号的「新建目录」图标。
pub fn add_folder(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::FolderPlus, center, 15.0, color, clip);
}

/// 绘制「刷新」图标（MingCute `refresh_2`）。
pub fn refresh(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::RefreshCw, center, 14.0, color, clip);
}

/// 回车图标的宽度（逻辑像素）。
pub const RETURN_KEY_WIDTH: f32 = 10.0;

/// 绘制回车键（↩）图标（MingCute `corner_down_left`）。
pub fn return_key(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::CornerDownLeft, center, 13.5, color, clip);
}

/// 绘制「下载」图标（MingCute `download_2`）。
pub fn download(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::Download, center, 13.5, color, clip);
}

/// 绘制进度环，直径 11，和「刷新」图标的圆一样大：淡色 `track` 的整圆上，从 12 点钟起顺时针
/// 画出 `fraction`（0 到 1）那么长的一段 `color`。
pub fn progress_ring(
    frame: &mut Frame<'_>,
    (cx, cy): (f32, f32),
    fraction: f32,
    color: Color,
    track: Color,
    clip: Rect,
) {
    frame.stroke(
        &[Stroke::Arc(cx, cy, RING, -PI, PI)],
        RING_STROKE,
        track,
        clip,
    );
    let fraction = fraction.clamp(0.0, 1.0);
    if fraction > 0.0 {
        let start = -FRAC_PI_2;
        let arc = Stroke::Arc(cx, cy, RING, start, start + fraction * 2.0 * PI);
        frame.stroke(&[arc], RING_STROKE, color, clip);
    }
}

/// 加载图标的转速（圈 / 秒）。
pub const SPIN_SPEED: f32 = 1.25;

/// 返回加载图标当前旋转到的圈数，按进程启动以来的时间计算，各处的加载图标转速一致。
pub fn spin_turn() -> f32 {
    static START: std::sync::OnceLock<web_time::Instant> = std::sync::OnceLock::new();
    let start = START.get_or_init(web_time::Instant::now);
    start.elapsed().as_secs_f32() * SPIN_SPEED
}

/// 绘制按 `turn`（圈数，可为任意实数）顺时针旋转后的「刷新」图标，表示操作正在进行。
pub fn refresh_turned(
    frame: &mut Frame<'_>,
    (cx, cy): (f32, f32),
    turn: f32,
    color: Color,
    clip: Rect,
) {
    let r = RING;
    // 起点映射到 -π 至 π 之间：渲染圆弧时按起止角的 `atan2` 结果加或减一圈来确定角度范围，
    // 起点落在该区间才能保证终点不超过 3π；终点超过 3π 时圆弧末段不绘制。
    let mut angle = turn.rem_euclid(1.0) * 2.0 * PI;
    if angle >= PI {
        angle -= 2.0 * PI;
    }
    let (sin, cos) = angle.sin_cos();
    let at = |x: f32, y: f32| (cx + x * cos - y * sin, cy + x * sin + y * cos);
    // 屏幕坐标的 `y` 轴向下，角度增大即顺时针方向：圆弧从 3 点钟转到 1 点半。
    let (ex, ey) = at(r * FRAC_1_SQRT_2, -r * FRAC_1_SQRT_2);
    // 箭头尖位于 3 点钟方向稍上方，圆弧末端沿切线方向斜向连接箭头尖，两臂分别朝上和朝左。
    let (tip_x, tip_y) = (r, -r * 0.45);
    let arm = 3.0;
    let (tx, ty) = at(tip_x, tip_y);
    let (ux, uy) = at(tip_x, tip_y - arm);
    let (lx, ly) = at(tip_x - arm, tip_y);
    let shapes = [
        Stroke::Arc(cx, cy, r, angle, angle + 1.75 * PI),
        Stroke::Line(ex, ey, tx, ty),
        Stroke::Line(tx, ty, ux, uy),
        Stroke::Line(tx, ty, lx, ly),
    ];
    frame.stroke_snapped(&shapes, RING_STROKE, color, clip);
}

/// 绘制「全部折叠」图标（MingCute `chevrons_down_up`）。
pub fn collapse_all(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::ChevronsDownUp, center, 14.5, color, clip);
}

/// 绘制「定位当前文件」图标（MingCute `aiming_2`）。
pub fn locate(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::Crosshair, center, 14.5, color, clip);
}

/// 绘制「以列表显示」图标（MingCute `list_check_3`）。
pub fn list_view(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::List, center, 14.5, color, clip);
}

/// 绘制「更多操作」图标（MingCute `more_1`）。
pub fn more(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::Ellipsis, center, 15.0, color, clip);
}

/// 绘制侧栏「文件」视图图标（MingCute `documents`），`scale` 是相对原大小的缩放倍数。
pub fn files(frame: &mut Frame<'_>, center: (f32, f32), scale: f32, color: Color, clip: Rect) {
    ui(frame, UiIcon::Files, center, 15.0 * scale, color, clip);
}

/// 绘制放大镜图标（MingCute `search`）。
pub fn search(frame: &mut Frame<'_>, center: (f32, f32), scale: f32, color: Color, clip: Rect) {
    ui(frame, UiIcon::Search, center, 15.0 * scale, color, clip);
}

/// 绘制对勾图标，约 `size` 宽：短的一笔向右下，长的一笔向右上，两笔比例与勾选框内的勾一致。
pub fn check(frame: &mut Frame<'_>, (cx, cy): (f32, f32), size: f32, color: Color, clip: Rect) {
    let h = size / 2.0;
    let lines = [
        Stroke::Line(cx - h, cy, cx - h * 0.3, cy + h * 0.65),
        Stroke::Line(cx - h * 0.3, cy + h * 0.65, cx + h, cy - h * 0.7),
    ];
    frame.stroke(&lines, STROKE, color, clip);
}

/// 绘制侧栏开关图标（MingCute `layout_left`：侧栏展开时左栏实底填充，收起时线框镂空）。
pub fn sidebar(frame: &mut Frame<'_>, center: (f32, f32), open: bool, color: Color, clip: Rect) {
    let icon = if open {
        UiIcon::SidebarClose
    } else {
        UiIcon::SidebarOpen
    };
    let tint = if open { color } else { color.alpha(0.88) };
    ui(frame, icon, center, 16.0, tint, clip);
}

/// 绘制右侧边栏开关图标（MingCute `layout_right`：展开时实底变体，收起时线框变体）。
pub fn right_sidebar(
    frame: &mut Frame<'_>,
    center: (f32, f32),
    open: bool,
    color: Color,
    clip: Rect,
) {
    let tint = if open { color } else { color.alpha(0.88) };
    ui_variant(frame, UiIcon::LayoutRight, center, 16.0, open, tint, clip);
}

/// 绘制「编辑与写作」和新建菜单使用的纸笔图标。
pub fn compose_new(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::ComposeNew, center, 15.0, color, clip);
}

/// 绘制终端面板位置按钮的图标（MingCute `layout_right` / `layout_bottom`）。
///
/// 调用方传入的是切换后的位置，图标表示按下后终端面板将放置的位置。
pub fn panel(frame: &mut Frame<'_>, center: (f32, f32), right: bool, color: Color, clip: Rect) {
    let icon = if right {
        UiIcon::LayoutRight
    } else {
        UiIcon::LayoutBottom
    };
    ui(frame, icon, center, 15.5, color, clip);
}

/// 绘制「分栏」图标（MingCute `columns_2`）。
pub fn split(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::Columns2, center, 15.0, color, clip);
}

/// 绘制「单栏」图标（MingCute `rows_2`）。
pub fn single_column(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::Rows2, center, 15.0, color, clip);
}

/// 按缩放倍数 `k` 绘制 `split` 图标，用于出现与消失的动画。
///
/// `k` 不小于 1 时直接调用 [`split`] 绘制原尺寸图标。
pub fn split_scaled(frame: &mut Frame<'_>, center: (f32, f32), k: f32, color: Color, clip: Rect) {
    if k >= 1.0 {
        return split(frame, center, color, clip);
    }
    ui(frame, UiIcon::Columns2, center, 15.0 * k, color, clip);
}

/// 绘制终端图标（MingCute `terminal_box`）。
pub fn terminal(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::SquareTerminal, center, 15.5, color, clip);
}

/// 绘制书签图标，7×11：实心竖条，下端中央有一个宽 2、高 3 逻辑像素的缺口。
///
/// 绘制在行号栏左侧，标记设置了书签的行。
pub fn bookmark(frame: &mut Frame<'_>, (cx, cy): (f32, f32), color: Color, clip: Rect) {
    let (w, h, notch) = (7.0, 11.0, 3.0);
    let (x, y) = (cx - w / 2.0, cy - h / 2.0);
    let tail = (w - 2.0) / 2.0;
    frame.rect_corners(
        Rect::new(x, y, w, h - notch),
        color,
        [1.5, 1.5, 0.0, 0.0],
        clip,
    );
    frame.rect_clipped(Rect::new(x, y + h - notch, tail, notch), color, 0.0, clip);
    frame.rect_clipped(
        Rect::new(x + w - tail, y + h - notch, tail, notch),
        color,
        0.0,
        clip,
    );
}

/// 绘制「全屏」图标（MingCute `fullscreen_2`）。
pub fn expand(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::Fullscreen, center, 14.0, color, clip);
}

/// 绘制「对角放大」图标（↙↗），用于 Mermaid 图表与图片的悬浮放大按钮。
pub fn diagonal_expand(frame: &mut Frame<'_>, (cx, cy): (f32, f32), color: Color, clip: Rect) {
    let d = 4.2;
    let arm = 2.8;
    let gap = 1.2;
    let shapes = [
        // ↗ 右上箭头
        Stroke::Line(cx + gap, cy - gap, cx + d, cy - d),
        Stroke::Line(cx + d - arm, cy - d, cx + d, cy - d),
        Stroke::Line(cx + d, cy - d + arm, cx + d, cy - d),
        // ↙ 左下箭头
        Stroke::Line(cx - gap, cy + gap, cx - d, cy + d),
        Stroke::Line(cx - d + arm, cy + d, cx - d, cy + d),
        Stroke::Line(cx - d, cy + d - arm, cx - d, cy + d),
    ];
    frame.stroke(&shapes, 1.3, color, clip);
}

/// 绘制「退出全屏」图标（MingCute `fullscreen_exit_2`）。
pub fn shrink(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::FullscreenExit, center, 14.0, color, clip);
}

/// 绘制「复制」图标（MingCute `copy_2`）。
pub fn copy(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::Copy, center, 13.5, color, clip);
}

/// 绘制「编辑」铅笔图标（MingCute `pencil`）。
pub fn pencil(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::Pencil, center, 14.0, color, clip);
}

/// 绘制「删除」垃圾桶图标（MingCute `delete_2`）。
pub fn trash(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::Trash2, center, 14.0, color, clip);
}

/// 绘制「主菜单」图标（MingCute `menu`）。
pub fn menu(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::Menu, center, 15.0, color, clip);
}
