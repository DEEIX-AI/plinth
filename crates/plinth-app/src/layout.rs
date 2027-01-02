//! 窗口布局：各区域的几何，绘制和点击共用同一份。
//!
//! 坐标和尺寸的单位均为逻辑像素，原点在窗口左上角。[`Layout::compute`] 根据窗口大小和界面
//! 状态一次算出主要区域；查找条、快速打开面板、设置页等的内部部件由各自的 `*Parts` 类型计算。

use std::sync::atomic::{AtomicU32, Ordering};

use plinth_render::{Color, Frame, Rect};

use plinth_config::ThemeChoice;

use crate::app::{PICKER_PAD, PICKER_ROW, PLACES_FOOTER};
use crate::icons;
use crate::keymap;
use crate::theme::*;

mod dialog;
mod overlays;
pub(crate) mod settings;
mod workspace;
mod wrap;

pub use dialog::*;
pub use overlays::*;
pub use settings::*;
pub(crate) use workspace::ReadingColumn;
pub use workspace::panel::*;
pub use workspace::sidebar::*;
pub(crate) use wrap::fit_text;
pub use wrap::wrap_text;

/// 窗口各主要区域的矩形，由 [`Layout::compute`] 生成。
#[derive(Debug, Clone, Copy, Default)]
pub struct Layout {
    /// 整个窗口。
    pub window: Rect,
    /// 侧栏卡片，从窗口顶部的留白之下到状态栏。
    ///
    /// 宽度不随展开比例变化：未完全展开时左侧伸到窗口外，
    /// 隐藏时整个位于窗口外（`right()` 不大于 0）。
    pub sidebar: Rect,
    /// 侧栏第二行：左边项目和分支，右端当前视图的工具。
    pub sidebar_header: Rect,
    /// 侧栏中的文件树区域，位于项目名所在行之下；文件视图里不含底部的大纲。
    pub tree: Rect,
    /// 窗口右侧边栏卡片，从顶部通到底部；隐藏时位于窗口右侧之外（`x >= width`）。
    pub right_sidebar: Rect,
    /// 编辑区与右侧边栏之间可拖动的分隔条。
    pub right_splitter: Rect,
    /// 顶栏右上角的右侧边栏开关按钮。
    pub right_sidebar_button: Rect,
    /// 写作工作区浮起的编辑卡片（圆角、阴影、四周留出窗口底色）；为空时使用贴边布局。
    pub card: Rect,
    /// 浮起卡片当前的四角圆角半径（单文档侧栏收起时随动画平滑归零并贴满窗口）。
    pub card_radius: f32,
    /// 侧栏和编辑区之间可拖动的分隔条。
    pub splitter: Rect,
    /// 非 macOS 桌面端左上角主菜单按钮（`☰`）；macOS 与独立设置窗口为空矩形。
    pub app_menu_button: Rect,
    pub title_menu: TitleMenuLayout,
    /// 侧栏内嵌在顶栏占用的留白，供原生与自绘窗口按钮共用。
    pub title_inset: f32,
    /// 侧栏开关按钮，位于红绿灯右侧。
    pub sidebar_button: Rect,
    /// 编辑区卡片顶部的顶栏。
    pub top_bar: Rect,
    /// 顶栏右端的窗口按钮（最小化、最大化、关闭），由应用绘制标题栏时才有，否则为空矩形；由
    /// `App::relayout` 放置。
    pub controls: Rect,
    /// 顶栏右端的终端面板开关按钮（终端模块启用时显示）；由 `App::relayout` 放置。
    pub terminal_button: Rect,
    /// 顶栏右端的浮动文档操作胶囊（`ⓘ` · `⋯`）；在写作双行顶栏中放入 `view_header`。
    pub doc_actions: Rect,
    /// 编辑区上方的二级导航条（前进/后退 + 相对路径面包屑 + 右上角操作）；仅写作工作区启用。
    pub view_header: Rect,
    /// 顶栏中放置标签和新建按钮的区域。
    pub tabs: Rect,
    /// 标签栏右端切换「源代码 / 分栏 / 预览」的三个按钮（仅 SVG 等可预览的文件有，见
    /// [`preview_segments`]）；没有时为空矩形，由 `App::relayout` 放置。
    pub preview: Rect,
    /// 标签栏右端「在浏览器中打开」按钮（仅当前文件是网页时有）；没有时为空矩形，由
    /// `App::relayout` 放置。
    pub browser: Rect,
    /// 分栏预览时编辑区右半部分的预览区域（编辑区、文本区不含该区域）；不分栏时为空矩形。
    pub split: Rect,
    /// 分栏预览时左右两半之间可拖动的范围，比分隔线两侧各宽出数个逻辑像素；不分栏时为空矩形。
    pub split_divider: Rect,
    /// 编辑区，包含行号栏和文本区。
    pub editor: Rect,
    /// 编辑区左侧的行号栏。
    pub gutter: Rect,
    /// 编辑区中行号栏右侧的文本区。
    pub text: Rect,
    /// 编辑区右侧的缩略图；没有显示时宽度为 0。
    pub minimap: Rect,
    /// 悬浮在编辑区右上角的查找条，展开替换时为两行高；关闭时尺寸为 0。
    pub search: Rect,
    /// 快速打开面板（⌘P）：输入框加结果列表；关闭时尺寸为 0。
    pub picker: Rect,
    /// 窗口底部的状态栏。
    pub status: Rect,
    /// 编辑区旁边的终端面板：位于下方时从编辑区卡片下部划出，位于右侧时从右部划出；
    /// 关闭时尺寸为 0。
    ///
    /// 由 `App::relayout` 计算。
    pub terminal: Rect,
    /// 编辑区和终端面板之间的间距：面板在下方时上下拖动调整高度，在右侧时左右拖动调整宽度。
    pub terminal_divider: Rect,
    /// 编辑区一栏（顶栏那一行连同下面的编辑区），终端面板最大化时铺满这一栏；面板关闭时尺寸
    /// 为 0。
    pub column: Rect,
}

/// [`Layout::compute`] 的窗口尺寸与界面状态输入。
#[derive(Debug, Clone, Copy)]
pub struct LayoutInputs {
    /// 窗口逻辑宽度。
    pub width: f32,
    /// 顶栏与窗口按钮共用一行时取标题行高度。
    pub top_bar_height: f32,
    pub title_menu: TitleMenuLayout,
    /// 窗口逻辑高度。
    pub height: f32,
    /// 侧栏完全展开时的宽度。
    pub panel_width: f32,
    /// 侧栏完全展开时的卡片边距，平铺时为零。
    pub sidebar_inset: f32,
    /// 侧栏露出的比例，0 为隐藏，1 为完全展开，动画中介于两者之间。
    pub shown: f32,
    /// 右侧边栏完全展开时的宽度。
    pub right_panel_width: f32,
    /// 右侧边栏露出的比例，0 为隐藏，1 为完全展开，动画中介于两者之间。
    pub right_shown: f32,
    /// 查找条的行数，0 为关闭，1 为只有查找，2 为查找加替换。
    pub search_rows: usize,
    /// 快速打开面板的结果列表高度，0 为关闭。
    pub picker_list_height: f32,
    /// 行号栏的宽度。
    pub gutter_width: f32,
    /// 窗口底部留给状态栏的高度。
    pub status_height: f32,
}

const MIN_DOCUMENT_WIDTH: f32 = 320.;

/// Preserve editing space while resizing either dock. Input uses the same bounds as painting.
pub(crate) fn sidebar_width_limit(window: f32) -> f32 {
    (window - MIN_DOCUMENT_WIDTH).max(MIN_PANEL_WIDTH)
}

pub(crate) fn right_sidebar_room(window: f32, left: f32) -> f32 {
    (window - left - MIN_DOCUMENT_WIDTH).max(0.)
}

pub(crate) const TITLE_HISTORY_START: f32 = 40.0;
const TITLE_MENU_START: f32 = TITLE_HISTORY_START + 64.0;

/// 窗口过窄时整行折叠，绘制、命中和工作区共用同一组尺寸。
#[derive(Debug, Clone, Copy, Default)]
pub struct TitleMenuLayout {
    pub(crate) height: f32,
    pub(crate) items: [Rect; 5],
}

impl TitleMenuLayout {
    pub(crate) fn fit(width: f32, labels: [f32; 5]) -> Self {
        const DRAG_SPACE: f32 = 48.;
        let mut row = Self {
            height: if cfg!(windows) {
                WINDOWS_CAPTION_HEIGHT
            } else {
                BUTTON + 8.
            },
            ..Self::default()
        };
        let mut x = TITLE_MENU_START;
        let y = row.button_y();
        row.items = labels.map(|label| {
            let w = label.ceil() + 28.;
            let item = Rect::new(x, y, w, BUTTON);
            x += w;
            item
        });
        if x + DRAG_SPACE > width {
            Self::default()
        } else {
            row
        }
    }

    pub(crate) fn button_y(self) -> f32 {
        (self.height - BUTTON) * 0.5
    }
}

impl Layout {
    /// 文件树的视图切换仍然跟随侧栏首行，即使开关移到了标题栏。
    pub(crate) fn sidebar_row_anchor(&self) -> Rect {
        if self.title_menu.height > 0.0 {
            Rect::new(
                self.sidebar.x,
                self.sidebar.y + self.title_inset,
                0.0,
                TOP_BAR,
            )
        } else {
            self.sidebar_button
        }
    }

    pub(crate) fn title_menu_at(&self, x: f32, y: f32) -> Option<usize> {
        self.title_menu
            .items
            .iter()
            .position(|r| r.w > 0.0 && r.contains(x, y))
    }

    /// 顶栏空白处可拖动窗口。分屏时，当前窗格的标签行可能在窗口中部。
    pub(crate) fn caption_bottom(&self) -> f32 {
        if self.title_menu.height > 0.0 {
            return self.title_menu.height;
        }
        if cfg!(windows) && self.controls.w > 0. {
            return self.title_inset + WINDOWS_CAPTION_HEIGHT;
        }
        self.top_bar
            .bottom()
            .clamp(TOP_BAR_END, TOP_BAR_END + self.title_inset)
    }

    /// 根据窗口大小和界面状态计算各区域的位置。
    pub fn compute(inputs: LayoutInputs) -> Layout {
        let LayoutInputs {
            width,
            top_bar_height,
            title_menu,
            height,
            panel_width,
            sidebar_inset,
            shown,
            right_panel_width,
            right_shown,
            search_rows,
            picker_list_height,
            gutter_width,
            status_height,
        } = inputs;
        let window = Rect::new(0.0, 0.0, width, height);

        // 取整：拖动分隔条时宽度来自鼠标位置，可能是小数。`visible_w` 已取整；若 `full_w` 不取整，
        // 两者的小数差会计入侧栏起点，拖动时整个侧栏随鼠标左右抖动。
        let full_w = panel_width.min(sidebar_width_limit(width)).round();
        let shown = shown.clamp(0., 1.);
        let visible_w = (full_w * shown).round();
        let side_x = visible_w - full_w;
        let title_inset = (sidebar_inset * shown).round();
        let menu_height = title_menu.height;
        let bar_top = ISLAND_MARGIN + title_inset + menu_height;
        // 贴边布局：侧栏贴紧左边缘并从顶通到底，状态栏仅归属右侧编辑区一栏。
        let sidebar = Rect::new(side_x, menu_height, full_w, (height - menu_height).max(0.0));
        let sidebar_header = Rect::new(
            sidebar.x,
            bar_top + top_bar_height,
            sidebar.w,
            SIDEBAR_HEADER,
        );
        let tree = Rect::new(
            sidebar.x,
            sidebar_header.bottom(),
            sidebar.w,
            (height - sidebar_header.bottom()).max(0.0),
        );
        // 侧栏动画进行中（`shown` 小于 1）不显示分隔条，因此不能拖动。
        let splitter_w = if shown >= 1.0 { 4.0 } else { 0.0 };
        let splitter = Rect::new(visible_w - 2.0, menu_height, splitter_w, sidebar.h);

        let right_room = right_sidebar_room(width, visible_w);
        let right_full_w = right_panel_width
            .clamp(MIN_RIGHT_PANEL_WIDTH, MAX_RIGHT_PANEL_WIDTH)
            .min(right_room.max(MIN_RIGHT_PANEL_WIDTH))
            .round();
        let right_visible_w = (right_full_w * right_shown.clamp(0.0, 1.0))
            .round()
            .min(right_room);
        let right_x = width - right_visible_w;
        let right_sidebar = Rect::new(right_x, menu_height, right_full_w, sidebar.h);
        let right_splitter = if right_shown >= 1.0 && right_visible_w > 0.0 {
            Rect::new(right_x - 2.0, menu_height, 4.0, sidebar.h)
        } else {
            Rect::default()
        };

        let main_x = visible_w;
        let main_w = (width - main_x - right_visible_w).max(0.0);
        let status = Rect::new(main_x, height - status_height, main_w, status_height);
        let body_h = status.y.max(0.0);
        let top_bar = Rect::new(main_x, bar_top, main_w, top_bar_height);

        // 侧栏开关紧跟红绿灯。
        // 侧栏收起时标签从开关右侧开始，与开关相隔 `TAB_GAP`，和标签之间的间距相同；
        // 侧栏展开时开关右边是视图切换图标（`view_tabs`）。
        let button_y = bar_top + (top_bar_height - BUTTON) / 2.0;
        let sidebar_button = Rect::new(
            first_button_x(icons::SIDEBAR_WIDTH),
            button_y,
            BUTTON,
            BUTTON,
        );
        let tabs_x = if menu_height > 0.0 {
            main_x + 8.0
        } else {
            main_x.max(sidebar_button.right() + TAB_GAP)
        };
        // 标签栏延伸到顶栏右端：查找由快捷键打开，设置的入口位于菜单栏和命令面板中。
        let tabs = Rect::new(
            tabs_x,
            bar_top,
            (top_bar.right() - 8.0 - tabs_x).max(0.0),
            top_bar_height,
        );

        let editor = Rect::new(
            main_x,
            top_bar.bottom(),
            main_w,
            (body_h - top_bar.bottom()).max(0.0),
        );
        let gutter = Rect::new(editor.x, editor.y, gutter_width, editor.h);
        let text = Rect::new(
            gutter.right(),
            editor.y,
            (editor.w - gutter_width).max(0.0),
            editor.h,
        );

        let search = if search_rows > 0 {
            let w = SEARCH_WIDTH.min(editor.w - 48.0).max(0.0);
            Rect::new(
                editor.right() - SCROLLBAR_HIT - 8.0 - w,
                editor.y + 8.0,
                w,
                search_rows as f32 * BAR_HEIGHT,
            )
        } else {
            Rect::default()
        };

        let picker = if picker_list_height > 0.0 {
            // 单栏居中面板：以窗口为基准居中显示，窄窗口下左右留出 48 像素边距。
            let w = PICKER_WIDTH.min(width - 48.0).max(0.0);
            let h = BAR_HEIGHT + picker_list_height + 2.0 * PICKER_PAD;
            let x = ((width - w) / 2.0).round();
            Rect::new(x, editor.y + 8.0, w, h)
        } else {
            Rect::default()
        };

        Layout {
            window,
            sidebar,
            sidebar_header,
            tree,
            right_sidebar,
            right_splitter,
            right_sidebar_button: Rect::default(),
            card: Rect::default(),
            card_radius: 0.0,
            splitter,
            title_menu,
            app_menu_button: Rect::default(),
            sidebar_button,
            title_inset,
            top_bar,
            controls: Rect::default(),
            terminal_button: Rect::default(),
            doc_actions: Rect::default(),
            view_header: Rect::default(),
            tabs,
            preview: Rect::default(),
            browser: Rect::default(),
            split: Rect::default(),
            split_divider: Rect::default(),
            editor,
            gutter,
            text,
            minimap: Rect::default(),
            search,
            picker,
            status,
            terminal: Rect::default(),
            terminal_divider: Rect::default(),
            column: Rect::default(),
        }
    }
}

/// 返回绘制时记录的可点击区域中包含 `(x, y)` 的一项的目标；区域重叠时取排在前面的一项，
/// 没有时返回 `None`。
pub fn hit<T: Copy>(regions: &[(Rect, T)], x: f32, y: f32) -> Option<T> {
    regions
        .iter()
        .find(|(rect, _)| rect.contains(x, y))
        .map(|&(_, target)| target)
}

/// 返回使 `top..bottom`（内容坐标）落入高度为 `view` 的可见范围所需的滚动位置。
///
/// 已经可见时保持 `scroll` 不变；在可见范围上方时，使其顶边与可见范围的顶边对齐；在下方时，
/// 使其底边与可见范围的底边对齐。
pub fn scroll_to_show(scroll: f32, top: f32, bottom: f32, view: f32) -> f32 {
    if top < scroll {
        top
    } else if bottom > scroll + view {
        bottom - view
    } else {
        scroll
    }
}

// 预览切换的底槽与相邻顶栏按钮等高，每段扣掉底槽留白后为正方形。
const PREVIEW_INSET: f32 = 2.0;
const PREVIEW_SIDE: f32 = BUTTON - 2.0 * PREVIEW_INSET;
/// 三段切换的总宽度，含两侧留白与段间距。
pub const PREVIEW_GROUP_W: f32 = 3.0 * PREVIEW_SIDE + 2.0 * (SEGMENT_SPACING + PREVIEW_INSET);

/// 返回三段切换 `group` 中的三个按钮，依次为源代码、分栏、预览，排在同一分段控件底槽内。
///
/// 显隐动画期间按钮与间距等比缩放，选中和悬停时共用同一组正方形。
pub fn preview_segments(group: Rect) -> [Rect; 3] {
    let k = group.w / PREVIEW_GROUP_W;
    let side = PREVIEW_SIDE * k;
    let x = group.x + PREVIEW_INSET * k;
    let y = group.y + (group.h - side) * 0.5;
    [0.0, 1.0, 2.0].map(|i| Rect::new(x + (side + SEGMENT_SPACING * k) * i, y, side, side))
}

/// 绘制用的滚动位置（逻辑像素）：取整到整像素，使按整像素取整的文字与底色、选区一起移动。
pub fn drawn_scroll(scroll: f32) -> f32 {
    scroll.round()
}

/// 按行计的滚动位置 `line`（行高 `lh`）绘制时的位置：换算成像素后取整（见 [`drawn_scroll`]）。
pub fn drawn_scroll_line(line: f64, lh: f32) -> f64 {
    let lh = f64::from(lh);
    (line * lh).round() / lh
}

/// 返回可折叠列表第 `v` 行（从 0 起）的位置和裁剪范围；动画中行序按展开后的状态计算。
///
/// `block` 是正在展开或收起的子行范围（行序，不含末尾），`hidden` 是该范围尚未露出的高度（像素）。
/// 子行的位置不动，只显示已露出的一段，其余被裁剪；子行之后的行向上移动 `hidden`。
/// 没有动画时 `block` 为 `None`。
pub(crate) fn folding_row(
    view: crate::ui::ScrollViewport,
    v: usize,
    height: f32,
    block: Option<(usize, usize)>,
    hidden: f32,
) -> (Rect, Rect) {
    let tree = view.clip();
    let y_of = |i: usize| view.screen_y(i as f32 * height);
    let mut row = view.row(v, height);
    let mut clip = tree;

    match block {
        Some((start, end)) if (start..end).contains(&v) => {
            let top = y_of(start).max(tree.y);
            let bottom = (y_of(end) - hidden).min(tree.bottom());
            clip = Rect::new(tree.x, top, tree.w, (bottom - top).max(0.0));
        }
        Some((_, end)) if v >= end => row.y -= hidden,
        _ => {}
    }

    (row, clip)
}

/// 编辑区可滚动超出最后一行的距离（可见高度的比例）。
///
/// 滚到底时最后一行位于可见高度的 60% 处，下方留出 40% 的空白；不允许滚得更远，
/// 避免可见范围内只剩空白。
pub const OVERSCROLL: f32 = 0.4;

/// 返回编辑区（以及差异、日志）的最大滚动位置（显示行，可以是小数）。
///
/// 最后一行尚未进入底部 [`OVERSCROLL`] 留白区时为 0，不滚动；进入后即可向上滚动，
/// 滚到底时最后一行下方留出 [`OVERSCROLL`] 屏高的空白。
pub fn editor_max_scroll(lines: usize, view_height: f32, line_height: f32) -> f64 {
    let (view_height, line_height) = (f64::from(view_height), f64::from(line_height));
    if line_height <= 0.0 || view_height <= 0.0 {
        return 0.0;
    }
    let content = lines as f64 * line_height;
    let keep = f64::from(1.0_f32 - OVERSCROLL);
    ((content - view_height * keep) / line_height).max(0.0)
}

/// 返回编辑区内容的总高度（逻辑像素），供滚动条使用：最大滚动距离加一屏的高度。
pub fn editor_content_height(lines: usize, view_height: f32, line_height: f32) -> f32 {
    (editor_max_scroll(lines, view_height, line_height) * f64::from(line_height)) as f32
        + view_height
}

/// 应用滚动条共享的滑块几何规格（委托给 [`plinth_cpui::ScrollbarSpec`]）。
pub(crate) const APP_SCROLLBAR: plinth_cpui::ScrollbarSpec = plinth_cpui::ScrollbarSpec {
    thickness: SCROLLBAR_THUMB,
    inset: SCROLLBAR_INSET,
    end_margin: SCROLLBAR_END,
    min_thumb: 24.0,
};

/// 返回竖直滚动条的滑块位置；内容不超过可视高度时没有滑块，返回 `None`。
///
/// 滑块的活动范围比 `track` 两端各短 [`SCROLLBAR_END`]。
pub fn scrollbar_thumb(track: Rect, scroll: f32, content: f32) -> Option<Rect> {
    APP_SCROLLBAR.vertical_thumb(track, scroll, content)
}

/// 概览标尺中 Git 改动一列标记的参数（离轨道右边的距离，宽度），逻辑像素。
///
/// 该列位于滑块左侧、与滑块相隔 1 逻辑像素，既不与滑块重叠，
/// 也不超出滚动条的可点击区域（[`SCROLLBAR_HIT`]）。
pub const GIT_LANE: (f32, f32) = (11.0, 3.0);

/// 概览标尺中查找结果、选中文字出现位置与书签一列标记的参数（离轨道右边的距离，宽度），
/// 逻辑像素。
///
/// 宽度与 [`GIT_LANE`] 相同，居中于滑块所在的一列；该列绘制为圆头，
/// [`GIT_LANE`] 绘制为直角细条（与行号栏的标记同形），二者形状可区分。
pub const MARK_LANE: (f32, f32) = (5.5, 3.0);

/// 概览标尺上单个标记的最小高度（逻辑像素）。
///
/// 高度不足该值时标记在轨道上太短，难以辨认，也难以点中。
pub const RULER_MIN: f32 = 4.0;

/// 编辑区滚动条上的概览标尺：把显示行换算成轨道上的位置，绘制和点击共用。
///
/// 两端与滑块相同，各留出 [`SCROLLBAR_END`]。
pub struct Ruler {
    top: f32,
    height: f32,
    right: f32,
    clip: Rect,
    total: usize,
}

impl Ruler {
    /// 轨道 `track` 上显示 `total` 个显示行的标尺。
    pub fn new(track: Rect, total: usize) -> Self {
        Ruler {
            top: track.y + SCROLLBAR_END,
            height: track.h - 2.0 * SCROLLBAR_END,
            right: track.right(),
            clip: track,
            total: total.max(1),
        }
    }

    /// 第 `row` 个显示行的上沿在轨道上的位置。
    fn y(&self, row: usize) -> f32 {
        self.top + row as f32 / self.total as f32 * self.height
    }

    /// 返回 `lane` 上从 `rows.start` 行到 `rows.end` 行的一段，至少 [`RULER_MIN`] 高；
    /// `rows` 为空时标记以该行的上沿为中心。
    pub fn rect(&self, lane: (f32, f32), rows: std::ops::Range<usize>) -> Rect {
        let (y0, y1) = (self.y(rows.start), self.y(rows.end));
        let h = (y1 - y0).max(RULER_MIN);
        let y = if rows.is_empty() { y0 - h / 2.0 } else { y0 };
        Rect::new(self.right - lane.0, y.round(), lane.1, h.round())
    }

    /// 在 `lane` 上绘制一段直角标记，形状与行号栏的标记相同（几何同 [`Ruler::rect`]）。
    pub fn mark(
        &self,
        frame: &mut Frame<'_>,
        lane: (f32, f32),
        rows: std::ops::Range<usize>,
        color: Color,
    ) {
        frame.rect_clipped(self.rect(lane, rows), color, 0.0, self.clip);
    }

    /// 在第 `row` 个显示行的中间绘制横跨两列标记、高 2 逻辑像素的细线，标出光标所在行。
    pub fn line(&self, frame: &mut Frame<'_>, row: usize, color: Color) {
        let y = (self.y(row) + self.y(row + 1)) / 2.0;
        let (left, right) = (
            self.right - GIT_LANE.0,
            self.right - MARK_LANE.0 + MARK_LANE.1,
        );
        let rect = Rect::new(left, (y - 1.0).round(), right - left, 2.0);
        frame.rect_clipped(rect, color, 1.0, self.clip);
    }

    /// 在 `lane` 上为每个显示行绘制 [`RULER_MIN`] 高的标记；间隔不到 1 逻辑像素的相邻标记
    /// 合并为一段，密集处显示为一道长条，而非多条重叠的短横。
    ///
    /// `rows` 必须按升序排列。
    pub fn runs(
        &self,
        frame: &mut Frame<'_>,
        lane: (f32, f32),
        rows: impl IntoIterator<Item = usize>,
        color: Color,
    ) {
        let mut run: Option<(f32, f32)> = None;
        let flush = |frame: &mut Frame<'_>, (y0, y1): (f32, f32)| {
            let rect = Rect::new(self.right - lane.0, y0.round(), lane.1, (y1 - y0).round());
            frame.rect_clipped(rect, color, lane.1 / 2.0, self.clip);
        };
        for row in rows {
            let y = self.y(row);
            let (y0, y1) = (y, y + (self.y(row + 1) - y).max(RULER_MIN));
            run = match run {
                Some((a, b)) if y0 <= b + 1.0 => Some((a, b.max(y1))),
                Some(done) => {
                    flush(frame, done);
                    Some((y0, y1))
                }
                None => Some((y0, y1)),
            };
        }
        if let Some(done) = run {
            flush(frame, done);
        }
    }
}

/// 是否位于某个控件所在的列：横坐标 `x` 落在 `controls` 中某个控件向两侧各扩 `gap` 后的
/// 横向范围内。
///
/// 顶栏空白处的双击只在控件所在的列之外切换窗口的最大化。控件正上方、正下方以及相邻控件之间的
/// 空白紧邻控件，落在这些位置的连续点击多为偏离控件的点击，不改变窗口状态。
pub fn in_control_column(controls: &[Rect], gap: f32, x: f32) -> bool {
    controls
        .iter()
        .any(|r| x >= r.x - gap && x < r.right() + gap)
}

/// 可以拖动的滚动条。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scrollbar {
    /// 编辑区的竖直滚动条。
    Editor,
    /// 编辑区的水平滚动条。
    EditorHorizontal,
    /// 差异标签左侧的水平滚动条。
    DiffLeftHorizontal,
    /// 差异标签右侧的水平滚动条；单栏时只有这一条。
    DiffRightHorizontal,
    /// 文件树的竖直滚动条。
    Tree,
    /// 全局搜索结果列表的竖直滚动条。
    Panel,
    /// 右侧边栏的竖直滚动条。
    RightPanel,
    /// Quick-open results.
    Picker,
    /// 终端面板的竖直滚动条（回滚缓冲）。
    Terminal,
    /// Markdown 预览的竖直滚动条。
    Markdown,
    /// Markdown 预览中比正文宽的表格的水平滚动条。
    MarkdownTable,
    /// PDF 预览的竖直滚动条。
    Pdf,
    /// PDF 预览缩略图栏的竖直滚动条。
    PdfStrip,
    /// Markdown 预览左侧展开的标题列表的竖直滚动条。
    MarkdownToc,
    /// 表格预览的竖直滚动条。
    Table,
    /// 表格预览的水平滚动条。
    TableHorizontal,
    /// `.base` 数据库预览的竖直滚动条。
    Base,
    /// `.base` 数据库预览的水平滚动条。
    BaseHorizontal,
    /// 设置页（含快捷键列表）的竖直滚动条。
    Settings,
    /// 扩展详情的独立滚动条。
    ExtensionDetail,
}

/// 返回缩略图最上方显示的行：`total` 行超出 `shown` 行时，随滚动位置 `scroll`（最大为 `max`）
/// 按比例移动。
pub fn minimap_first_row(total: usize, shown: usize, scroll: f64, max: f64) -> usize {
    if total <= shown || max <= 0.0 {
        return 0;
    }
    ((scroll / max).clamp(0.0, 1.0) * (total - shown) as f64) as usize
}

/// 返回水平滚动条的滑块位置，紧贴 `track` 的下边；内容不超过可视宽度时没有滑块，返回 `None`。
///
/// 滑块的活动范围比 `track` 两端各短 [`SCROLLBAR_END`]。
pub fn hscrollbar_thumb(track: Rect, scroll: f32, content: f32) -> Option<Rect> {
    APP_SCROLLBAR.horizontal_thumb(track, scroll, content)
}

/// 返回拖动滑块时的新滚动位置；拖动过程中按下点在滑块内的偏移 `grab` 保持不变。
///
/// `start`、`len` 是轨道的起点和长度，`thumb` 是滑块长度，`pointer` 是指针坐标，`max` 是
/// 最大滚动量。滑块的活动范围与 [`scrollbar_thumb`] 相同。
pub fn scroll_for_thumb(
    start: f32,
    len: f32,
    thumb: f32,
    pointer: f32,
    grab: f32,
    max: f32,
) -> f32 {
    APP_SCROLLBAR.offset_for_thumb(start, len, thumb, pointer, grab, max)
}
