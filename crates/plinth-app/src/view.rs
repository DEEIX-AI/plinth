//! 界面绘制。
//!
//! [`draw`] 规定一帧的绘制顺序；各区域的绘制在子模块中，本模块还提供各子模块共用的绘制辅助函数。
//!
//! 几何量一律以逻辑像素为单位（缩放倍数由 [`Frame`] 换算到物理像素），原点在窗口左上角，
//! x 向右、y 向下；各区域的位置由 `crate::layout` 计算。

#![warn(clippy::let_underscore_must_use)]

use std::borrow::Cow;
use std::f32::consts::{FRAC_PI_2, PI};
use std::ops::Range;

use plinth_editor::EntryKind;
use plinth_i18n::t;
use plinth_render::{Color, Faux, FontKind, Frame, Rect, Stroke};
use unicode_segmentation::UnicodeSegmentation;

use crate::app::SidebarHover;
use crate::app::animation::{Card, dialog_curve, reveal};
use crate::app::file_icons::IconTarget;
use crate::app::workspace::tab_names::{tab_folder, tab_icon_name};
use crate::app::{
    App, BackdropLayer, Hover, MenuButton, Parent, ScrollArea, ThumbLook, WORD_HIGHLIGHT_COUNT,
};
use crate::field::{FieldView, TextField};
use crate::icons;
use crate::keymap::{self, Action};
use crate::layout::{SearchParts, drawn_scroll, drawn_scroll_line, scrollbar_thumb};
use crate::theme::*;

mod alert;
mod backdrop;
mod controls;
mod dialog;
mod diff;
mod drag_overlay;
mod editor;
mod fields;
mod input_trace;
mod note_property;
mod overlays;
mod performance;
mod popup_menu;
pub(crate) mod preview;
mod primitives;
pub(crate) mod settings;
mod status;
mod suggest;
mod terminal;
mod text;
mod tooltip;
mod word_highlight;
mod workspace;

pub(in crate::view) use primitives::*;
pub(in crate::view) use text::*;

use tooltip::draw_tooltip;

pub(crate) use word_highlight::is_word_char;
use word_highlight::{line_occurrences, marked_occurrences};

use editor::draw_editor;
pub(crate) use editor::{LineTokens, MinimapRows, RulerCache};
use fields::*;
use overlays::{
    draw_conflict, draw_deleted, draw_goto, draw_live_notice, draw_notice_ghost, draw_picker,
    draw_search,
};
use status::draw_status;
use workspace::right_sidebar::{draw_right_sidebar, draw_right_sidebar_button};
use workspace::sidebar::{
    draw_app_menu_button, draw_sidebar, draw_sidebar_button, draw_tree_overflow,
    draw_tree_overflow_closing, tree_overflow,
};
use workspace::top_bar::{draw_terminal_button, draw_top_bar, draw_window_controls};

fn tab_strip_shown(app: &App) -> bool {
    app.tab_strip_shown()
}

pub(crate) fn workspace_sidebar_bg(app: &App) -> Color {
    if app.writing_workspace() && !app.theme_variant().use_sidebar_bg {
        app.palette.secondary_bg()
    } else {
        app.palette.sidebar_bg
    }
}

/// 侧栏原生毛玻璃底衬启用时，叠加在系统实时模糊之上的半透明磨砂着色。
pub(crate) fn sidebar_vibrancy_tint(app: &App) -> Color {
    vibrancy_tint(app, workspace_sidebar_bg(app))
}

/// 只调节主题底色的遮盖程度，100% 时仍保留系统原生模糊。
fn vibrancy_tint(app: &App, base: Color) -> Color {
    base.alpha(f32::from(100 - app.sidebar_transparency()) / 100.0)
}

/// 底面由窗口统一绘制时，顶栏和页脚不可再次铺色。
fn sidebar_has_custom_surface(app: &App) -> bool {
    app.sidebar_card().is_some() || backdrop::has_backdrop(app)
}

fn workspace_glass(app: &App) -> bool {
    app.sidebar_vibrancy_active() && !backdrop::has_backdrop(app)
}

pub(crate) fn sidebar_backdrop_translucent(app: &App) -> bool {
    app.sidebar_vibrancy_active() && !app.panels.sidebar.peek && !sidebar_has_custom_surface(app)
}

fn editor_sheet(l: &crate::layout::Layout) -> Rect {
    if l.view_header.h > 0.0 {
        Rect::new(
            l.editor.x,
            l.view_header.y,
            l.editor.w,
            (l.editor.bottom() - l.view_header.y).max(0.0),
        )
    } else {
        l.editor
    }
}

/// 返回本帧的底色矩形：侧栏、顶栏、编辑区的底色，由 [`draw`] 最先绘制。
///
/// `App::declare_base` 事先向渲染器声明，使其随窗口背景色一趟绘制（见 [`Frame::base`]）。
/// 侧栏收起时其矩形位于窗口之外。
pub(crate) fn base(app: &App) -> [(Rect, Color); 3] {
    let (l, p) = (&app.layout, &app.palette);
    let side_bg = workspace_sidebar_bg(app);
    if l.card.w > 0.0 && l.card.h > 0.0 {
        // 先铺窗口底色，再铺编辑纸面。圆角与阴影在内容绘制完后修整。
        return [
            (l.window, workspace_frame_bg(app)),
            (l.card, p.editor_bg),
            (Rect::default(), side_bg),
        ];
    }
    let top_bg = p.editor_bg;
    let top_bar = match app.panes.card {
        Some(card) => Rect::new(card.x, app.panes.area.y, card.w, TOP_BAR),
        None if !tab_strip_shown(app) => {
            Rect::new(l.top_bar.x, 0.0, l.top_bar.w, l.top_bar.bottom())
        }
        None => l.top_bar,
    };
    [
        (l.sidebar, side_bg),
        (top_bar, top_bg),
        // 拆分后编辑区只是前台窗格的那一块：底色铺满整个卡片（含二级导航条 `view_header`）。
        (
            app.panes.card.unwrap_or_else(|| editor_sheet(l)),
            p.editor_bg,
        ),
    ]
}

/// 绘制编辑纸面程序化底纹（点阵、网格、横线、噪点或 CRT 扫描线），保持 Native 与 WASM 完全一致。
fn draw_surface_pattern(app: &App, frame: &mut Frame<'_>) {
    let p = &app.palette;
    let pattern = p.surface_pattern;
    if pattern == plinth_theme::SurfacePattern::None || p.surface_pattern_opacity <= 0.001 {
        return;
    }
    let area = if app.layout.card.w > 0.0 && app.layout.card.h > 0.0 {
        app.layout.card
    } else {
        editor_sheet(&app.layout)
    };
    if area.w <= 0.0 || area.h <= 0.0 {
        return;
    }
    let color = p
        .surface_pattern_color
        .alpha((p.surface_pattern_color.a * p.surface_pattern_opacity).clamp(0.0, 1.0));
    let step_override = p.surface_pattern_scale.map(|s| s.clamp(2.0, 64.0));
    frame.within(area, |frame| match pattern {
        plinth_theme::SurfacePattern::None => {}
        plinth_theme::SurfacePattern::Dots => {
            let step = step_override.unwrap_or(20.0).round().max(6.0);
            let dot = (step * 0.08).clamp(1.0, 2.5);
            let mut y = area.y + step * 0.5;
            while y < area.bottom() {
                let mut x = area.x + step * 0.5;
                while x < area.right() {
                    frame.rect(Rect::new(x, y, dot, dot), color);
                    x += step;
                }
                y += step;
            }
        }
        plinth_theme::SurfacePattern::Grid => {
            let step = step_override.unwrap_or(24.0).round().max(6.0);
            let mut x = area.x + step;
            while x < area.right() {
                frame.rect(Rect::new(x.round(), area.y, 1.0, area.h), color);
                x += step;
            }
            let mut y = area.y + step;
            while y < area.bottom() {
                frame.rect(Rect::new(area.x, y.round(), area.w, 1.0), color);
                y += step;
            }
        }
        plinth_theme::SurfacePattern::Ruled => {
            let step = step_override.unwrap_or(28.0).round().max(10.0);
            let mut y = area.y + step;
            while y < area.bottom() {
                frame.rect(Rect::new(area.x, y.round(), area.w, 1.0), color);
                y += step;
            }
        }
        plinth_theme::SurfacePattern::Scanlines => {
            let step = step_override.unwrap_or(3.0).round().max(2.0);
            let mut y = area.y;
            while y < area.bottom() {
                frame.rect(Rect::new(area.x, y.round(), area.w, 1.0), color);
                y += step;
            }
        }
        plinth_theme::SurfacePattern::Grain => {
            // 确定性蓝噪近似散点，兼顾纸张质感与高帧率。
            let cell = step_override.unwrap_or(10.0).round().max(6.0);
            let cols = (area.w / cell).ceil() as u32;
            let rows = (area.h / cell).ceil() as u32;
            let dot = 1.0;
            for ry in 0..rows {
                for rx in 0..cols {
                    let h = rx
                        .wrapping_mul(374_761_393)
                        .wrapping_add(ry.wrapping_mul(668_265_263))
                        ^ (rx.wrapping_mul(1_274_126_177) >> 13);
                    let h = h.wrapping_mul(1_274_126_177);
                    if (h & 3) != 0 {
                        continue;
                    }
                    let ox = ((h >> 8) & 0xff) as f32 / 255.0 * cell;
                    let oy = ((h >> 16) & 0xff) as f32 / 255.0 * cell;
                    let px = area.x + rx as f32 * cell + ox;
                    let py = area.y + ry as f32 * cell + oy;
                    if px < area.right() && py < area.bottom() {
                        frame.rect(Rect::new(px, py, dot, dot), color);
                    }
                }
            }
        }
    });
}

/// 绘制一个窗格：标签栏、可选二级导航条和编辑区，以及分栏预览、合并的两侧等随标签变化的部分。
fn draw_pane(app: &mut App, frame: &mut Frame<'_>, front: bool) {
    draw_surface_pattern(app, frame);
    draw_top_bar(app, frame);
    if let Some(hits) = workspace::doc_chrome::draw_view_header(app, frame, front) {
        app.hits.top_bar = hits.top_bar;
        app.hits.crumbs = hits.crumbs;
    }
    match draw_editor(app, frame) {
        editor::PaneView::Drawn => {}
        editor::PaneView::Start => app.hits.start = workspace::start::draw(app, frame),
        editor::PaneView::Diff(index) => diff::draw_diff(app, frame, index),
    }
    editor::draw_split(app, frame);
    if app.panes.card.is_some() {
        draw_pane_top_border(app, frame);
    }
    preview::markdown::draw_diagram_view(app, frame);
}

/// 绘制单个窗格编辑区上沿的极淡 `1 px` 轮廓线，绕开该窗格当前活页标签的底部外翻反圆角接缝。
fn draw_pane_top_border(app: &App, frame: &mut Frame<'_>) {
    let l = &app.layout;
    let sheet = editor_sheet(l);
    let border = app.palette.chrome_border();
    let top_start = sheet.x;
    let top_y = (sheet.y - 1.0).max(0.0);
    let active_tab = app
        .editor
        .active
        .and_then(|i| app.hits.tabs.iter().find(|h| h.index == i))
        .map(|h| h.tab);
    if let Some(tab) = active_tab {
        let r = 7.0_f32.min(tab.h * 0.5).min(tab.w * 0.5);
        let gap_left = (tab.x - r).clamp(top_start, sheet.right());
        let gap_right = (tab.right() + r).clamp(top_start, sheet.right());
        if gap_left > top_start {
            frame.rect(
                Rect::new(top_start, top_y, gap_left - top_start, 1.0),
                border,
            );
        }
        if sheet.right() > gap_right {
            frame.rect(
                Rect::new(gap_right, top_y, sheet.right() - gap_right, 1.0),
                border,
            );
        }
    } else if sheet.right() > top_start {
        frame.rect(
            Rect::new(top_start, top_y, sheet.right() - top_start, 1.0),
            border,
        );
    }
}

/// 绘制窗格之间的分隔线；悬停或拖动时用强调色突出。
fn draw_pane_dividers(app: &App, frame: &mut Frame<'_>) {
    let p = &app.palette;
    for divider in &app.panes.dividers {
        let active = app.active_pane_divider() == Some(divider.index);
        if p.pane_divider_width <= 0.0 && !active {
            continue;
        }
        let w = p.pane_divider_width.max(1.0);
        let line = if divider.line.h > divider.line.w {
            Rect::new(
                divider.line.x + (divider.line.w - w) * 0.5,
                divider.line.y,
                w,
                divider.line.h,
            )
        } else {
            Rect::new(
                divider.line.x,
                divider.line.y + (divider.line.h - w) * 0.5,
                divider.line.w,
                w,
            )
        };
        let color = if active {
            p.accent
        } else if p.card_border_explicit {
            p.floating_card_border()
        } else {
            p.chrome_border()
        };
        frame.rect(line, color);
    }
}

/// 拖动标签时，标出松开后放进的窗格或拆出的那一半，底色同拖入文件的放置目标；
/// 拖到窗格的标签栏上时画出插入处的竖线。
fn draw_tab_drop(app: &App, frame: &mut Frame<'_>) {
    use crate::app::workspace::panes::TabDrop;
    match app.panes.drop {
        Some((TabDrop::Into { at: Some(_), .. }, line)) => {
            frame.rect(line, app.palette.accent);
        }
        Some((_, area)) => {
            let area = area.inset(6.0, 6.0);
            frame.rect_clipped(area, app.palette.drop_target, RADIUS_ISLAND - 4.0, area);
        }
        None => {}
    }
}

fn sync_os_drag_blocked(app: &App) {
    #[cfg(any(target_os = "macos", windows))]
    if let Some(target) = &app.link.drag_target {
        target.set_blocked(
            app.settings.open || app.overlays.alert.is_some() || app.overlays.form_dialog.is_some(),
        );
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = app;
}

fn draw_peek_backdrop(app: &App, frame: &mut Frame<'_>, s: Rect) {
    let covered = frame.covered(s, 0.0);
    let mut spec = app.palette.shadow_spec(ShadowLevel::Dialog);
    spec.offset_y = 0.0;
    paint_shadow(frame, s, 0.0, spec, Some(covered));
    frame.rect(s, app.palette.sidebar_bg);
}

fn draw_peek_frame(app: &App, frame: &mut Frame<'_>, s: Rect) {
    frame.rect(
        Rect::new(s.right() - 1.0, s.y, 1.0, s.h),
        app.palette.chrome_border(),
    );
    draw_app_menu_button(app, frame);
    draw_sidebar_button(app, frame);
}

fn modal_flags(app: &App) -> (bool, bool, bool, bool) {
    let dialog_open = app.overlays.form_dialog.is_some();
    let alert_open = app.overlays.alert.is_some();
    let popup_open = app.popup().is_some();
    let is_static = (dialog_open || alert_open || popup_open)
        && app.motion.dialog_card.motion.is_none()
        && app.motion.alert_card.motion.is_none()
        && app.notice.leaving.is_none()
        && !app.animating();
    (dialog_open, alert_open, popup_open, is_static)
}

/// 书签与正文连成一体，侧栏分隔线从书签行顶部开始，不穿过菜单。
fn sidebar_divider(app: &App, side: Rect, x: f32) -> Rect {
    let l = &app.layout;
    let joined =
        tab_strip_shown(app) && app.effective_tab_style() == plinth_config::TabStyle::Joined;
    let separate_title =
        l.title_menu.height > 0. || (cfg!(windows) && app.config.ui_native_title_bar == Some(true));
    let top = if joined || !separate_title {
        side.y
    } else if l.card.w > 0. {
        l.card.y
    } else {
        app.panes.area.y + TOP_BAR
    };
    Rect::new(x, top, 1., (side.bottom() - top).max(0.))
}

fn draw_left_sidebar(app: &mut App, frame: &mut Frame<'_>) {
    let side = app.layout.sidebar;
    if side.right() <= 0.0 {
        return;
    }
    if app.panels.sidebar.peek {
        if app.writing_workspace() {
            draw_writing_peek_surface(app, frame, side);
            frame.within(side, |frame| draw_sidebar(app, frame));
            draw_writing_peek_border(app, frame, side);
        } else {
            draw_peek_backdrop(app, frame, side);
            draw_sidebar(app, frame);
            draw_peek_frame(app, frame, side);
        }
        return;
    }

    let card = app.sidebar_card();
    if let Some((bounds, radius)) = card {
        draw_sidebar_card_surface(app, frame, bounds, radius);
    }
    if sidebar_backdrop_translucent(app) {
        frame.with_translucent(|frame| draw_sidebar(app, frame));
    } else {
        draw_sidebar(app, frame);
    }
    if app.writing_workspace() && card.is_none() && app.layout.card_radius <= 0.25 {
        frame.rect(
            sidebar_divider(app, side, side.right() - 1.),
            app.palette.chrome_border(),
        );
    }
}

/// 绘制一帧界面，并重置、重新收集本帧的命中区域（文件树工具栏、项目名等）。
///
/// 绘制顺序为：先绘制底色（[`base`]）和侧栏、顶栏、编辑区、状态栏，再绘制查找条、跳转条、
/// 快速打开卡片、提示条等浮层；设置浮层打开时覆盖整个窗口并直接返回，其余情况最后绘制悬停提示。
pub fn draw(app: &mut App, frame: &mut Frame<'_>) {
    let _icons = app.enter_icon_theme();
    let (dialog_open, alert_open, popup_open, modal_is_static) = modal_flags(app);
    if app.settings.standalone {
        let clear = Color::hex(0).alpha(0.0);
        let bounds = frame.bounds();
        let reused = modal_is_static
            && app
                .frame
                .backdrop
                .restore(frame, bounds, &BackdropLayer::Modal, clear);
        if !reused {
            if !dialog_open && !alert_open && !popup_open {
                app.frame.backdrop.clear();
            }
            app.hits.clear();
            app.begin_scrollbars();
            settings::draw_window(app, frame);
            app.hits.notice = draw_notices(app, frame);
            if modal_is_static {
                app.frame
                    .backdrop
                    .capture(frame, bounds, BackdropLayer::Modal);
            }
        }
        if dialog_open {
            dialog::draw(app, frame);
        }
        draw_modal(app, frame);
        return;
    }
    sync_os_drag_blocked(app);
    // 设置浮层出现、消失的动画期间，下方的窗口和卡片内容不变，用动画开始时保存的快照绘制。
    if !popup_open
        && !dialog_open
        && !alert_open
        && (settings::draw_cached(app, frame) || settings::draw_scrolling(app, frame))
    {
        return;
    }
    // 模态对话框、提示框或窗口内弹出菜单稳定打开期间，若仅浮层自身状态变化（悬停、展开子菜单、
    // 勾选、滚动、输入框选区），直接恢复底下的静态主区快照，跳过侧栏、编辑区与卡片网格的 CPU 重绘。
    let modal_static = modal_is_static && !app.settings.open && app.settings.motion.is_none();
    let picker_static = app.picker_backdrop_eligible() && !app.animating();
    if modal_static
        && app.frame.backdrop.restore(
            frame,
            frame.bounds(),
            &BackdropLayer::Modal,
            Color::hex(0).alpha(0.0),
        )
    {
        if dialog_open {
            app.overlays.tooltip.link.take();
            dialog::draw(app, frame);
            draw_modal(app, frame);
        } else {
            draw_modal(app, frame);
            app.overlays.tooltip.link.take();
        }
        return;
    }
    if picker_static
        && app.frame.backdrop.restore(
            frame,
            frame.bounds(),
            &BackdropLayer::Picker,
            Color::hex(0).alpha(0.0),
        )
    {
        app.hits.picker_parts.clear();
        if app.overlays.picker.property.is_some() {
            app.follow_property_picker();
            draw_picker(app, frame);
        } else {
            if app.overlays.picker.is_wiki_links() || app.product_search_dialog() {
                overlays::draw_scrim(app, frame);
            }
            let rect = app.layout.picker;
            draw_moving_card(app, frame, Card::Picker, rect, draw_picker);
        }
        app.overlays.tooltip.link.take();
        return;
    }
    // 菜单只改变可见候选项。与快速打开共用一份底图缓冲，滚动时跳过文档重排和绘制。
    let languages = code_languages_backdrop_layer(app, dialog_open || alert_open || popup_open);
    if let Some(layer) = &languages
        && app
            .frame
            .backdrop
            .restore(frame, frame.bounds(), layer, Color::hex(0).alpha(0.0))
    {
        suggest::draw_suggest(app, frame);
        return;
    }
    if !dialog_open && !alert_open && !popup_open && !picker_static && languages.is_none() {
        app.frame.backdrop.clear();
    }
    app.hits.clear();
    let layout = app.layout;
    paint_window_base(app, frame, layout);
    app.panels.tree.overflow = tree_overflow(app, frame);
    app.panels.global.overflow = workspace::panel::result_overflow(app, frame);

    // 鼠标停在名称展开的行上并滚动文件树后，该位置对应的行可能不再展开名称；鼠标位于文件树
    // 范围之外时需要清除悬停状态。
    let (x, y) = app.mouse();
    if app.panels.tree.overflow.is_none()
        && matches!(app.pointer.hover, Hover::Sidebar(SidebarHover::TreeRow(_)))
        && !layout.tree.contains(x, y)
    {
        app.set_hover(Hover::None);
    }

    app.begin_scrollbars();

    if !app.panels.sidebar.peek {
        draw_left_sidebar(app, frame);
    }
    app.prepare_sidebar_tools();
    let mut panel_hits = std::mem::take(&mut app.hits.panel);
    let mut panel_scroll = None;
    if !app.panels.right_sidebar.peek {
        panel_scroll = draw_right_sidebar(app, frame, &mut panel_hits);
    }
    // 本帧没有绘制工具栏（侧栏收起或处于搜索视图）时，收起动画直接结束，不需要额外一帧。
    if app.hits.tree_tool_count() == 0
        && app
            .hits
            .sidebar_header
            .rect_of(&crate::app::hits::SidebarHeaderHit::More)
            .is_none()
    {
        app.motion.tool_fold.settle();
    }

    // 拆分后最后画前台窗格：浮层和各区域记下的位置都是它的。
    app.draw_panes(|app, front| draw_pane(app, frame, front));
    draw_pane_dividers(app, frame);
    draw_terminal_button(app, frame);
    let actions_in_view_header =
        app.layout.view_header.h > 0.0 && app.layout.doc_actions.y >= app.layout.view_header.y;
    if app.layout.doc_actions.w > 0.0 && !actions_in_view_header {
        workspace::doc_chrome::draw_doc_actions(app, frame);
    }
    draw_tab_drop(app, frame);
    // 最大化、还原途中面板盖在编辑区上面：编辑区的圆角先修整好，面板再画在上面。
    let covered = app.terminal.grow.is_some();
    if covered {
        round_editor_corners(app, frame);
    }
    terminal::draw_terminal(app, frame);
    // 主菜单按钮、侧栏开关和窗口按钮画在终端之上：面板在右边、最大化且侧栏收起时伸到它们下面。
    draw_title_bar(app, frame);
    draw_status(app, frame);
    performance::draw(app, frame);
    input_trace::draw(app, frame);
    draw_island_corners(app, frame, !covered);
    // 临时展开的侧栏覆盖编辑区，需在窗格和窗口控件之后绘制。
    if app.panels.sidebar.peek && !app.sidebar_open() {
        draw_left_sidebar(app, frame);
    }
    if app.panels.right_sidebar.peek {
        panel_scroll = draw_right_sidebar(app, frame, &mut panel_hits);
    }
    app.hits.panel = panel_hits;
    app.panels.right_sidebar.plugin.finish_frame(panel_scroll);
    app.hits.drop_options = drag_overlay::draw_drop_overlay(app, frame);
    draw_tree_overflow_closing(app, frame);
    draw_tree_overflow(app, frame);
    workspace::panel::draw_result_overflow_closing(app, frame);
    workspace::panel::draw_result_overflow(app, frame);

    if layout.search.h > 0.0 && app.preview.markdown.diagram.is_none() {
        let mut find = std::mem::take(&mut app.bars.find.input);
        let mut replace = std::mem::take(&mut app.bars.find.replace_input);
        let caret = draw_search(app, frame, &mut find, &mut replace);
        app.bars.find.input = find;
        app.bars.find.replace_input = replace;
        if caret.is_some() {
            app.ime.cursor = caret;
        }
    }

    // 位置浮窗显示在名称旁边，有独立的动画（滑出、淡出）。
    let bar_open = app.bars.goto_input.is_some();
    let property_open = app.overlays.picker.property.is_some();
    let picker_open =
        app.overlays.picker.open && app.overlays.picker.places.is_none() && !property_open;
    app.track_card(Card::Bar, bar_open);
    app.track_card(Card::Picker, picker_open);
    // 先绘制正在淡出的卡片：在 ⌘P 面板中按 ⌃G 时，跳转条绘制在淡出的面板之上。
    draw_card_ghost(app, frame, Card::Bar);
    draw_card_ghost(app, frame, Card::Picker);
    if bar_open {
        let rect = app.prompt_bar();
        draw_moving_card(app, frame, Card::Bar, rect, |app, frame| {
            let Some(mut field) = app.bars.goto_input.take() else {
                return;
            };
            let caret = draw_goto(app, frame, &mut field);
            app.bars.goto_input = Some(field);
            if caret.is_some() {
                app.ime.cursor = caret;
            }
        });
    }
    if picker_static {
        app.frame
            .backdrop
            .capture(frame, frame.bounds(), BackdropLayer::Picker);
    }
    if picker_open {
        if app.overlays.picker.is_wiki_links() || app.product_search_dialog() {
            overlays::draw_scrim(app, frame);
        }
        let rect = app.layout.picker;
        draw_moving_card(app, frame, Card::Picker, rect, draw_picker);
    } else if property_open {
        app.follow_property_picker();
        draw_picker(app, frame);
    } else if app.overlays.picker.open {
        draw_picker(app, frame);
    } else if let Some(ghost) = &app.overlays.picker.places_out {
        editor::places::draw_ghost(app, frame, ghost);
    }

    app.hits.conflict_card = draw_conflict(app, frame);
    app.hits.deleted_card = draw_deleted(app, frame);
    if !app.settings.open {
        app.hits.notice = draw_notices(app, frame);
    }

    if let Some(layer) = languages {
        app.frame.backdrop.capture(frame, frame.bounds(), layer);
    }
    suggest::draw_suggest(app, frame);
    draw_tree_drag(app, frame);
    draw_tab_drag(app, frame);

    // 设置浮层盖住整个窗口（侧栏、编辑区、状态栏）；绘制后直接返回，不再绘制主界面的悬停提示。
    // 若同时在设置页之上弹出表单对话框（如重命名工作区），先画设置页再将对话框叠画在最上层。
    if app.settings.open {
        app.overlays.tooltip.link.take();
        settings::draw(app, frame);
        app.hits.notice = draw_notices(app, frame);
    } else if app.settings.motion.is_some() {
        settings::draw(app, frame);
    }

    // 模态表单对话框覆盖整个窗口（包括设置页），打开时同样不绘制悬停提示。
    app.track_card(Card::Dialog, dialog_open);
    if modal_static
        && app.motion.dialog_card.motion.is_none()
        && app.motion.alert_card.motion.is_none()
    {
        app.frame
            .backdrop
            .capture(frame, frame.bounds(), BackdropLayer::Modal);
    }
    dialog::draw_ghost(app, frame);
    if dialog_open {
        app.overlays.tooltip.link.take();
        dialog::draw(app, frame);
        draw_modal(app, frame);
        return;
    }

    if app.settings.open {
        draw_modal(app, frame);
        return;
    }

    // 窗口内的菜单、提示框绘制在所有内容之上；打开期间不显示悬停提示。提示框关闭后仍需要
    // 若干帧完成淡出，因此每帧都调用绘制。
    let modal = app.popup().is_some() || app.overlays.alert.is_some();
    draw_modal(app, frame);
    if modal {
        app.overlays.tooltip.link.take();
        return;
    }
    // 鼠标在其他窗格上时，提示按那个窗格的标签和按钮写。
    app.in_hovered_pane(|app| draw_tooltip(app, frame));
}

/// 绘制正在显示或淡出的右上角提示条，并记录卡片与按钮的命中区域。
fn draw_notices(
    app: &App,
    frame: &mut Frame<'_>,
) -> plinth_cpui::HitMap<crate::app::hits::NoticeHit> {
    let hits = match app.notice.text.as_deref() {
        Some(message) => draw_live_notice(app, frame, message),
        None => plinth_cpui::HitMap::new(),
    };
    if let Some(ghost) = &app.notice.leaving {
        draw_notice_ghost(app, frame, ghost);
    }
    hits
}

/// 绘制已打开的窗口内菜单和提示框；提示框覆盖在菜单之上。
fn draw_modal(app: &mut App, frame: &mut Frame<'_>) {
    let popup = app
        .overlays
        .context_menu
        .as_mut()
        .and_then(|menu| menu.popup.take());
    if let Some(mut popup) = popup {
        let caret = popup_menu::draw(app, frame, &mut popup);
        if let Some(menu) = app.overlays.context_menu.as_mut() {
            menu.popup = Some(popup);
        }
        if caret.is_some() {
            app.ime.cursor = caret;
        }
    }
    alert::draw(app, frame);
}

fn code_languages_backdrop_layer(app: &App, modal_open: bool) -> Option<BackdropLayer> {
    app.preview
        .markdown
        .suggest
        .code_badge
        .filter(|_| {
            !modal_open
                && !app.overlays.picker.open
                && !app.settings.open
                && app.settings.motion.is_none()
                && !app.dragging()
                && !app.animating()
        })
        .map(BackdropLayer::CodeLanguages)
}

// 平铺正文搭配内嵌侧栏时，标题、导航和侧栏外侧共享纸面底色。
fn workspace_frame_bg(app: &App) -> Color {
    if app.layout.card_radius <= 0.25 && app.sidebar_card().is_some() {
        app.palette.editor_bg
    } else {
        workspace_sidebar_bg(app)
    }
}

#[cfg(windows)]
pub(crate) fn caption_bg(app: &App) -> Color {
    // 统一取宽屏上沿的中间色，拖动窗口边缘时不反复改变系统标题栏颜色。
    if let Some(bg) = app.theme_variant().backdrop {
        return backdrop::corner(bg, Rect::new(0., 0., 16., 10.), 8., 0.);
    }
    if app.sidebar_metrics().is_some() {
        app.palette.editor_bg
    } else {
        workspace_sidebar_bg(app)
    }
}

fn paint_window_base(app: &App, frame: &mut Frame<'_>, layout: crate::layout::Layout) {
    if backdrop::has_backdrop(app) {
        backdrop::paint(app, frame, app.theme_variant().backdrop);
    } else if app.sidebar_vibrancy_active() {
        let tint = sidebar_vibrancy_tint(app);
        if layout.card.w > 0.0 && layout.card.h > 0.0 {
            let win = layout.window;
            let card = layout.card;
            let strips = [
                Rect::new(win.x, win.y, (card.x - win.x).max(0.0), win.h),
                Rect::new(card.x, win.y, card.w, (card.y - win.y).max(0.0)),
                Rect::new(
                    card.right(),
                    win.y,
                    (win.right() - card.right()).max(0.0),
                    win.h,
                ),
                Rect::new(
                    card.x,
                    card.bottom(),
                    card.w,
                    (win.bottom() - card.bottom()).max(0.0),
                ),
            ];
            for strip in strips {
                frame.clear_rect(strip, tint);
            }
            // cover_next_frame 跳过整窗预填。按普通模式的底色顺序合成，避免半透明主题混入旧帧。
            let shell = workspace_sidebar_bg(app).over(app.palette.frame_bg);
            frame.rect(card, app.palette.editor_bg.over(shell));
        } else {
            frame.base(&base(app));
            if layout.sidebar.right() > 0.0 && !app.panels.sidebar.peek {
                frame.clear_rect(layout.sidebar, tint);
            }
        }
    } else {
        frame.base(&base(app));
        if layout.title_menu.height > 0. && (layout.card.w <= 0. || layout.card.h <= 0.) {
            frame.rect(
                Rect::new(0., 0., layout.window.w, layout.title_menu.height),
                workspace_frame_bg(app),
            );
        }
    }
}

fn draw_sidebar_card_surface(app: &App, frame: &mut Frame<'_>, side: Rect, radius: f32) {
    let p = &app.palette;
    let layout = app.layout;
    let theme = &app.theme.active.layout;
    // 横向菜单和侧栏外缘共用窗口底色，避免内嵌侧栏背后出现矩形色块。
    let bg = if layout.card_radius <= 0.25 && !backdrop::has_backdrop(app) {
        // 平铺正文延伸至左栏外缘，避免卡片四周再套一层侧栏底色。
        frame.rect(layout.sidebar, p.editor_bg);
        p.editor_bg
    } else if app.sidebar_vibrancy_active() {
        sidebar_vibrancy_tint(app)
    } else {
        workspace_sidebar_bg(app)
    };
    // 有独立侧栏设计的主题保留自己的投影和边线，其余复用主区域卡片。
    let themed = theme.sidebar_inset.unwrap_or(0) > 0;
    let shadow = p.sidebar_shadow.unwrap_or(if themed {
        plinth_theme::CardShadow::None
    } else {
        p.card_shadow
    });
    let border_width = p.sidebar_border_width.unwrap_or_else(|| {
        if !themed {
            return p.card_border_width;
        }
        // 主题原本靠底色区分侧栏。换成内嵌主区域后，两层可能同色。
        // 仅在缺少其他轮廓时补细边，显式指定的零宽边框仍然有效。
        if shadow == plinth_theme::CardShadow::None && p.sidebar_bg.over(bg).contrast(bg) < 1.035 {
            1.
        } else {
            0.
        }
    });
    if shadow == plinth_theme::CardShadow::None && border_width <= 0. {
        frame.rounded(side, p.sidebar_bg, radius);
        return;
    }
    frame.rect(side, p.sidebar_bg);
    finish_workspace_card(
        app,
        frame,
        side,
        radius,
        None,
        CardFinish {
            bg,
            border: p.floating_card_border(),
            border_width,
            shadows: floating_card_shadows(p.dark, 1., shadow),
        },
    );
}

fn draw_title_bar(app: &App, frame: &mut Frame<'_>) {
    let layout = &app.layout;
    if app.sidebar_vibrancy_active() {
        frame.with_translucent(|frame| draw_top_chrome_buttons(app, frame));
    } else {
        draw_top_chrome_buttons(app, frame);
    }
    if layout.title_menu.height > 0.0 {
        workspace::top_bar::draw_title_menu(app, frame);
    }
    // 平铺主题用一条细线划开窗口和工作区，渐变与内嵌侧栏靠底色和留白分层。
    let native = cfg!(windows) && app.config.ui_native_title_bar == Some(true);
    if (layout.title_menu.height > 0. || native)
        && !backdrop::has_backdrop(app)
        && app.sidebar_card().is_none()
        && layout.card_radius <= 0.25
    {
        let y = (layout.title_menu.height - 1.).max(0.);
        frame.rect(
            Rect::new(0., y, layout.window.w, 1.),
            app.palette.chrome_border(),
        );
    }
    draw_window_controls(app, frame);
}

fn draw_top_chrome_buttons(app: &App, frame: &mut Frame<'_>) {
    let menu_open = app.overlays.menu_button == Some(crate::app::MenuButton::AppMenu);
    let focus_dim = !app.sidebar_open() && app.focus_chrome_dimmed() && !menu_open;
    if focus_dim {
        frame.with_opacity(0.18, |frame| draw_app_menu_button(app, frame));
    } else {
        draw_app_menu_button(app, frame);
    }
    let sidebar_opacity = app.closed_header_tools_opacity() * if focus_dim { 0.18 } else { 1.0 };
    if sidebar_opacity > 0.005 {
        if sidebar_opacity < 0.999 {
            frame.with_opacity(sidebar_opacity, |frame| draw_sidebar_button(app, frame));
        } else {
            draw_sidebar_button(app, frame);
        }
    }
    if focus_dim && !app.right_sidebar_open() {
        frame.with_opacity(0.18, |frame| draw_right_sidebar_button(app, frame));
    } else {
        draw_right_sidebar_button(app, frame);
    }
}

fn draw_writing_peek_surface(app: &App, frame: &mut Frame<'_>, s: Rect) {
    let r = RADIUS_ISLAND;
    let sheet_bg = workspace_sidebar_bg(app);
    let covered = frame.covered(s, r);
    for layer in app.palette.sheet_shadows() {
        paint_shadow(frame, s, r, layer, Some(covered));
    }
    frame.rect_clipped(s, sheet_bg, r, app.layout.window);
}

fn draw_writing_peek_border(app: &App, frame: &mut Frame<'_>, s: Rect) {
    let r = RADIUS_ISLAND;
    let border = app.palette.hairline_border();
    let outline = icons::rounded_outline(s.x - 0.5, s.y - 0.5, s.w + 1.0, s.h + 1.0, r + 0.5);
    frame.stroke(&outline, 1.0, border, app.layout.window);
}

/// 修整贴边文件夹编辑区的上沿圆角与极淡 `1 px` 轮廓线，并绘制编辑器与终端之间的 `1 px` 分隔缝。
fn draw_island_corners(app: &App, frame: &mut Frame<'_>, editor: bool) {
    let l = &app.layout;
    if l.card.w > 0.0 && l.card.h > 0.0 {
        draw_card_finish(app, frame);
    } else if editor {
        round_editor_corners(app, frame);
    }
    if l.terminal.w > 0.0 && l.terminal.h > 0.0 && app.terminal_fill() < 1.0 {
        let border = app.palette.chrome_border();
        if app.terminal.drawn_right {
            frame.rect(
                Rect::new(l.editor.right(), l.terminal.y, TERMINAL_GAP, l.terminal.h),
                border,
            );
        } else {
            frame.rect(
                Rect::new(l.editor.x, l.editor.bottom(), l.editor.w, TERMINAL_GAP),
                border,
            );
        }
    }
}

/// 为浮起卡片生成外侧投影层；支持预设柔影与自定义硬边/偏移投影 (`CardShadow::Custom`)。
pub(in crate::view) fn floating_card_shadows(
    dark: bool,
    share: f32,
    preset: plinth_theme::CardShadow,
) -> [plinth_render::ShadowLayer; 2] {
    let black = Color::hex(0x000000);
    let empty = plinth_render::ShadowLayer {
        blur: 0.0,
        offset_x: 0.0,
        offset_y: 0.0,
        color: black.alpha(0.0),
    };
    match preset {
        plinth_theme::CardShadow::None => [empty, empty],
        plinth_theme::CardShadow::Subtle => [
            plinth_render::ShadowLayer {
                blur: 1.5,
                offset_x: 0.0,
                offset_y: 0.0,
                color: black.alpha((if dark { 0.18 } else { 0.024 }) * share),
            },
            plinth_render::ShadowLayer {
                blur: 4.5,
                offset_x: 0.0,
                offset_y: 0.5,
                color: black.alpha((if dark { 0.14 } else { 0.018 }) * share),
            },
        ],
        plinth_theme::CardShadow::Elevated => [
            plinth_render::ShadowLayer {
                blur: 3.0,
                offset_x: 0.0,
                offset_y: 1.0,
                color: black.alpha((if dark { 0.28 } else { 0.06 }) * share),
            },
            plinth_render::ShadowLayer {
                blur: 10.0,
                offset_x: 0.0,
                offset_y: 3.0,
                color: black.alpha((if dark { 0.22 } else { 0.05 }) * share),
            },
        ],
        plinth_theme::CardShadow::Custom(bs) => {
            let color = bs.color.unwrap_or_else(|| {
                if bs.blur <= 0.5 {
                    black
                } else {
                    black.alpha(if dark { 0.36 } else { 0.16 })
                }
            });
            [
                plinth_render::ShadowLayer {
                    blur: bs.blur,
                    offset_x: bs.x,
                    offset_y: bs.y,
                    color,
                },
                empty,
            ]
        }
    }
}

struct RectOutlineStyle {
    border: Color,
    stroke_w: f32,
    style: plinth_theme::BorderStyle,
    bevel_light: Color,
    bevel_dark: Color,
}

/// 按主题边框样式绘制矩形边框（支持 `Solid`、`Double`、`Dashed`、`BevelRaised`、`BevelSunken`）。
fn draw_styled_rect_outline(
    frame: &mut Frame<'_>,
    clip: Rect,
    rect: Rect,
    radius: f32,
    outline: RectOutlineStyle,
) {
    let RectOutlineStyle {
        border,
        stroke_w,
        style,
        bevel_light,
        bevel_dark,
    } = outline;
    if stroke_w <= 0.01 || rect.w <= 2.0 || rect.h <= 2.0 {
        return;
    }
    match style {
        plinth_theme::BorderStyle::Solid => {
            if border.a <= 0.001 {
                return;
            }
            let r = radius.min(rect.w * 0.5).min(rect.h * 0.5);
            let outline = icons::rounded_outline(
                rect.x - 0.5,
                rect.y - 0.5,
                rect.w + 1.0,
                rect.h + 1.0,
                if r > 0.25 { r + 0.5 } else { 0.0 },
            );
            frame.stroke(&outline, stroke_w, border, clip);
        }
        plinth_theme::BorderStyle::Double => {
            if border.a <= 0.001 {
                return;
            }
            let w = (stroke_w * 0.45).max(1.0);
            let r = radius.min(rect.w * 0.5).min(rect.h * 0.5);
            let outer = icons::rounded_outline(
                rect.x - 0.5,
                rect.y - 0.5,
                rect.w + 1.0,
                rect.h + 1.0,
                if r > 0.25 { r + 0.5 } else { 0.0 },
            );
            frame.stroke(&outer, w, border, clip);
            let gap = (stroke_w * 0.75).max(2.5);
            if rect.w > gap * 2.0 + 2.0 && rect.h > gap * 2.0 + 2.0 {
                let inner = icons::rounded_outline(
                    rect.x + gap,
                    rect.y + gap,
                    rect.w - gap * 2.0,
                    rect.h - gap * 2.0,
                    (r - gap).max(0.0),
                );
                frame.stroke(&inner, w, border, clip);
            }
        }
        plinth_theme::BorderStyle::Dashed => {
            if border.a <= 0.001 {
                return;
            }
            let dash = (stroke_w * 4.0).max(6.0);
            let step = dash + (stroke_w * 3.0).max(4.0);
            let (l, t, r, b) = (
                rect.x - 0.5,
                rect.y - 0.5,
                rect.right() + 0.5,
                rect.bottom() + 0.5,
            );
            let mut strokes = Vec::new();
            let mut x = l;
            while x < r {
                let nx = (x + dash).min(r);
                strokes.push(Stroke::Line(x, t, nx, t));
                strokes.push(Stroke::Line(x, b, nx, b));
                x += step;
            }
            let mut y = t;
            while y < b {
                let ny = (y + dash).min(b);
                strokes.push(Stroke::Line(l, y, l, ny));
                strokes.push(Stroke::Line(r, y, r, ny));
                y += step;
            }
            frame.stroke(&strokes, stroke_w, border, clip);
        }
        plinth_theme::BorderStyle::BevelRaised | plinth_theme::BorderStyle::BevelSunken => {
            let raised = style == plinth_theme::BorderStyle::BevelRaised;
            let (tl_outer, br_outer) = if raised {
                (bevel_light, bevel_dark)
            } else {
                (bevel_dark, bevel_light)
            };
            let w1 = if stroke_w >= 2.0 {
                (stroke_w * 0.5).floor().max(1.0)
            } else {
                stroke_w
            };
            frame.within(clip, |f| {
                f.rect(Rect::new(rect.x, rect.y, rect.w, w1), tl_outer);
                f.rect(Rect::new(rect.x, rect.y, w1, rect.h), tl_outer);
                f.rect(Rect::new(rect.x, rect.bottom() - w1, rect.w, w1), br_outer);
                f.rect(Rect::new(rect.right() - w1, rect.y, w1, rect.h), br_outer);
                let w2 = stroke_w - w1;
                if w2 > 0.25 && rect.w > stroke_w * 2.0 + 2.0 && rect.h > stroke_w * 2.0 + 2.0 {
                    let (tl_inner, br_inner) = if raised {
                        (bevel_light.alpha(bevel_light.a * 0.65), border)
                    } else {
                        (border, bevel_light.alpha(bevel_light.a * 0.65))
                    };
                    let ix = rect.x + w1;
                    let iy = rect.y + w1;
                    let iw = rect.w - w1 * 2.0;
                    let ih = rect.h - w1 * 2.0;
                    f.rect(Rect::new(ix, iy, iw, w2), tl_inner);
                    f.rect(Rect::new(ix, iy, w2, ih), tl_inner);
                    f.rect(Rect::new(ix, iy + ih - w2, iw, w2), br_inner);
                    f.rect(Rect::new(ix + iw - w2, iy, w2, ih), br_inner);
                }
            });
        }
    }
}

/// 书签底线止于主区域两端，不能穿过左侧栏。
fn draw_strip_divider(app: &App, frame: &mut Frame<'_>, card: Rect, joined: bool) {
    let p = &app.palette;
    let thickness = p.pane_divider_width.max(1.);
    let color = p.card_border_color.unwrap_or_else(|| p.chrome_border());
    let left = card.x;
    let right = card.right();
    let mut line = |x: f32, end: f32| {
        if end > x {
            frame.rect(
                Rect::new(x, (card.y - thickness).max(0.), end - x, thickness),
                color,
            );
        }
    };
    if joined
        && let Some(tab) = app
            .editor
            .active
            .and_then(|i| app.hits.tabs.iter().find(|h| h.index == i))
            .map(|h| h.tab)
    {
        let r = TAB_FLARE_RADIUS.min(tab.h * 0.5).min(tab.w * 0.5);
        line(left, (tab.x - r).clamp(card.x, card.right()));
        line((tab.right() + r).clamp(card.x, card.right()), right);
    } else {
        line(left, right);
    }

    // 内嵌侧栏旁没有竖向分隔线。顶栏和底线在前导留白里过渡到纸面色，
    // 避开书签的外翻圆角。渐变和图片主题已有连续背景。
    if app.sidebar_card().is_some() {
        let bar = app.layout.top_bar;
        let flare = if joined { TAB_FLARE_RADIUS } else { 0. };
        let gap = (app.layout.tabs.x - bar.x - flare).min(CARD_MARGIN);
        let variant = app.theme_variant();
        if gap > 0. && variant.backdrop.is_none() && variant.backdrop_image.is_none() {
            fade(
                frame,
                Rect::new(bar.x, bar.y, gap, bar.h),
                p.editor_bg,
                true,
            );
        }
    }
}

/// 修整写作工作区主卡片：四角修成圆角（支持直角卡片绘制显式边框与硬阴影）、外侧投影，
/// 以及连体标签与停靠/经典窗框的分隔线。
fn draw_card_finish(app: &App, frame: &mut Frame<'_>) {
    let p = &app.palette;
    let card = app.layout.card;
    let radius = app.layout.card_radius;
    let joined_tabs =
        tab_strip_shown(app) && app.effective_tab_style() == plinth_config::TabStyle::Joined;
    let has_custom_shadow = matches!(p.card_shadow, plinth_theme::CardShadow::Custom(_));
    let left_edge = if app.panels.sidebar.peek {
        0.
    } else {
        app.layout.sidebar.right().max(0.)
    };
    let right_edge = if app.panels.right_sidebar.peek {
        app.layout.window.right()
    } else {
        app.layout.right_sidebar.x
    };
    let top_edge = if app.layout.top_bar.bottom() <= card.y {
        app.layout.top_bar.bottom()
    } else {
        0.0
    };
    let bottom_edge = if p.window_frame == plinth_theme::WindowFrame::Classic {
        app.layout.window.bottom() - app.layout.status.h
    } else {
        app.layout.window.bottom()
    };
    let has_outer_gutter = card.x > left_edge + 0.5
        || card.y > top_edge + 0.5
        || card.right() < right_edge - 0.5
        || card.bottom() < bottom_edge - 0.5;
    let docked_flush = p.window_frame == plinth_theme::WindowFrame::Docked
        && !has_outer_gutter
        && !has_custom_shadow
        && p.surface_border_style == plinth_theme::BorderStyle::Solid;
    let square_needs_frame = radius <= 0.25
        && !docked_flush
        && (has_custom_shadow
            || (p.card_border_explicit
                && p.card_border_width > 0.0
                && (has_outer_gutter || p.window_frame == plinth_theme::WindowFrame::Classic))
            || p.surface_border_style != plinth_theme::BorderStyle::Solid);

    if radius <= 0.25 && !square_needs_frame {
        if app.layout.top_bar.bottom() <= card.y && (joined_tabs || app.sidebar_card().is_none()) {
            draw_strip_divider(app, frame, card, joined_tabs);
        }
        return;
    }
    let bg = if app.sidebar_vibrancy_active() {
        sidebar_vibrancy_tint(app)
    } else {
        workspace_sidebar_bg(app)
    };
    let share = if radius <= 0.25 {
        if has_outer_gutter { 1.0 } else { 0.0 }
    } else {
        (radius / RADIUS_ISLAND).clamp(0.0, 1.0)
    };
    let joined = if joined_tabs {
        app.editor.active.and_then(|active_idx| {
            let doc = app.editor.documents.get(active_idx)?;
            (app.tab_grow(doc.id) >= 0.999).then_some(())?;
            let hit = app.hits.tabs.iter().find(|h| h.index == active_idx)?;
            let x0 = hit.tab.x.max(app.tabs.view.x);
            let x1 = hit.tab.right().min(app.tabs.view.right());
            (x1 - x0 > 4.0).then(|| plinth_render::JoinedTab {
                rect: Rect::new(x0, hit.tab.y, x1 - x0, (card.y - hit.tab.y).max(hit.tab.h)),
                top_radius: p.tab_radius,
                flare_radius: TAB_FLARE_RADIUS,
            })
        })
    } else {
        None
    };
    let shadows = floating_card_shadows(p.dark, share, p.card_shadow);
    let border = if joined_tabs || p.card_border_explicit {
        p.floating_card_border()
    } else {
        let base = p.floating_card_border();
        base.alpha(base.a * share)
    };
    finish_workspace_card(
        app,
        frame,
        card,
        radius,
        joined,
        CardFinish {
            bg,
            border,
            border_width: p.card_border_width,
            shadows,
        },
    );
}

struct CardFinish {
    bg: Color,
    border: Color,
    border_width: f32,
    shadows: [plinth_render::ShadowLayer; 2],
}

fn finish_workspace_card(
    app: &App,
    frame: &mut Frame<'_>,
    card: Rect,
    radius: f32,
    joined: Option<plinth_render::JoinedTab>,
    finish: CardFinish,
) {
    let p = &app.palette;
    let CardFinish {
        bg,
        border,
        border_width,
        shadows,
    } = finish;
    frame.within(app.layout.window, |frame| {
        if let Some(gradient) = app.theme_variant().backdrop {
            let win = app.layout.window;
            let mid_x = (card.x + card.w * 0.5).floor().clamp(0., win.w);
            let mid_y = (card.y + card.h * 0.5).floor().clamp(0., win.h);
            for (x, w, cx) in [(0.0, mid_x, card.x), (mid_x, win.w - mid_x, card.right())] {
                for (y, h, cy) in [(0.0, mid_y, card.y), (mid_y, win.h - mid_y, card.bottom())] {
                    let color = backdrop::corner(gradient, win, cx, cy);
                    let outer = if app.sidebar_vibrancy_active() {
                        color.alpha(0.45)
                    } else {
                        color
                    };
                    frame.within(Rect::new(x, y, w, h), |f| {
                        f.finish_card(card, radius, outer, joined, &shadows)
                    });
                }
            }
        } else {
            frame.finish_card(card, radius, bg, joined, &shadows);
        }
        if joined.is_none() && p.surface_border_style != plinth_theme::BorderStyle::Solid {
            draw_styled_rect_outline(
                frame,
                app.layout.window,
                card,
                radius,
                RectOutlineStyle {
                    border,
                    stroke_w: border_width,
                    style: p.surface_border_style,
                    bevel_light: p.bevel_light,
                    bevel_dark: p.bevel_dark,
                },
            );
        } else {
            draw_card_outline(
                frame,
                app.layout.window,
                card,
                radius,
                joined,
                border,
                border_width,
            );
        }
    });
}

fn draw_card_outline(
    frame: &mut Frame<'_>,
    clip: Rect,
    card: Rect,
    radius: f32,
    joined: Option<plinth_render::JoinedTab>,
    border: Color,
    stroke_w: f32,
) {
    if border.a <= 0.001 || stroke_w <= 0.01 || card.w <= 2.0 || card.h <= 2.0 {
        return;
    }
    let r = radius.min(card.w * 0.5).min(card.h * 0.5);
    let left_edge = |top| Stroke::Line(card.x - 0.5, top, card.x - 0.5, card.bottom() - r);
    let bottom_shapes = [
        Stroke::Arc(card.x + r, card.bottom() - r, r + 0.5, FRAC_PI_2, PI),
        Stroke::Line(
            card.x + r,
            card.bottom() + 0.5,
            card.right() - r,
            card.bottom() + 0.5,
        ),
        Stroke::Arc(card.right() - r, card.bottom() - r, r + 0.5, 0.0, FRAC_PI_2),
    ];
    frame.stroke(&bottom_shapes, stroke_w, border, clip);

    let Some(jt) = joined else {
        let rest = [
            left_edge(card.y + r),
            Stroke::Arc(card.x + r, card.y + r, r + 0.5, -PI, -FRAC_PI_2),
            Stroke::Line(card.x + r, card.y - 0.5, card.right() - r, card.y - 0.5),
            Stroke::Arc(card.right() - r, card.y + r, r + 0.5, -FRAC_PI_2, 0.0),
            Stroke::Line(
                card.right() + 0.5,
                card.y + r,
                card.right() + 0.5,
                card.bottom() - r,
            ),
        ];
        frame.stroke(&rest, stroke_w, border, clip);
        return;
    };

    let tab = jt.rect;
    let flush_left = (tab.x - card.x).abs() <= 1.0;
    let flush_right = (tab.right() - card.right()).abs() <= 1.0;
    let fr = jt.flare_radius.min(tab.h * 0.5).min(tab.w * 0.5);
    let tr = jt.top_radius.min(tab.w * 0.5).min(tab.h * 0.5);
    let side_bottom = (card.y - fr).max(tab.y + tr);

    if flush_left {
        frame.stroke(&[left_edge(tab.y + tr)], stroke_w, border, clip);
    } else {
        let mut left_shapes = vec![
            left_edge(card.y + r),
            Stroke::Arc(card.x + r, card.y + r, r + 0.5, -PI, -FRAC_PI_2),
        ];
        let x0 = card.x + r;
        let x1 = (tab.x - fr).clamp(card.x + r, card.right() - r);
        if x1 > x0 {
            left_shapes.push(Stroke::Line(x0, card.y - 0.5, x1, card.y - 0.5));
        }
        if fr > 0.5 && tab.x - fr >= card.x {
            left_shapes.push(Stroke::Arc(
                tab.x - fr,
                card.y - fr,
                (fr - 0.5).max(0.5),
                0.0,
                FRAC_PI_2,
            ));
        }
        if tab.w > 2.0 * tr && tr > 0.5 {
            left_shapes.push(Stroke::Line(
                tab.x - 0.5,
                side_bottom,
                tab.x - 0.5,
                tab.y + tr,
            ));
        }
        frame.stroke(&left_shapes, stroke_w, border, clip);
    }

    if flush_right {
        frame.stroke(
            &[Stroke::Line(
                card.right() + 0.5,
                tab.y + tr,
                card.right() + 0.5,
                card.bottom() - r,
            )],
            stroke_w,
            border,
            clip,
        );
    } else {
        let mut right_shapes = vec![
            Stroke::Arc(card.right() - r, card.y + r, r + 0.5, -FRAC_PI_2, 0.0),
            Stroke::Line(
                card.right() + 0.5,
                card.y + r,
                card.right() + 0.5,
                card.bottom() - r,
            ),
        ];
        let x2 = (tab.right() + fr).clamp(card.x + r, card.right() - r);
        let x3 = card.right() - r;
        if x3 > x2 {
            right_shapes.push(Stroke::Line(x2, card.y - 0.5, x3, card.y - 0.5));
        }
        if fr > 0.5 && tab.right() + fr <= card.right() {
            right_shapes.push(Stroke::Arc(
                tab.right() + fr,
                card.y - fr,
                (fr - 0.5).max(0.5),
                FRAC_PI_2,
                PI,
            ));
        }
        if tab.w > 2.0 * tr && tr > 0.5 {
            right_shapes.push(Stroke::Line(
                tab.right() + 0.5,
                tab.y + tr,
                tab.right() + 0.5,
                side_bottom,
            ));
        }
        frame.stroke(&right_shapes, stroke_w, border, clip);
    }

    let tab_x = if flush_left { card.x } else { tab.x };
    let tab_right = if flush_right {
        card.right()
    } else {
        tab.right()
    };
    if tab_right - tab_x > 2.0 * tr && tr > 0.5 {
        let tab_top = [
            Stroke::Arc(tab_x + tr, tab.y + tr, tr + 0.5, -PI, -FRAC_PI_2),
            Stroke::Line(tab_x + tr, tab.y - 0.5, tab_right - tr, tab.y - 0.5),
            Stroke::Arc(tab_right - tr, tab.y + tr, tr + 0.5, -FRAC_PI_2, 0.0),
        ];
        frame.stroke(&tab_top, 1.0, border, clip);
    }
}

/// 修整贴边编辑区纸面的左上圆角并绘制外沿极淡 `1 px` 轮廓线（绕开当前活页标签接缝）。
fn round_editor_corners(app: &App, frame: &mut Frame<'_>) {
    let l = &app.layout;
    let border = app.palette.chrome_border();
    if let Some(sheet) = app.panes.card {
        if sheet.x >= 1.0 {
            frame.rect(
                Rect::new(sheet.x - 1.0, 0.0, 1.0, l.window.bottom().max(0.0)),
                border,
            );
        }
        return;
    }
    if !tab_strip_shown(app) {
        if l.top_bar.x >= 1.0 {
            frame.rect(
                Rect::new(l.top_bar.x - 1.0, 0.0, 1.0, l.window.bottom()),
                border,
            );
        }
        return;
    }
    let active_tab = app
        .editor
        .active
        .and_then(|i| app.hits.tabs.iter().find(|h| h.index == i))
        .map(|h| h.tab);
    let sheet = editor_sheet(l);
    let tl = 0.0_f32;
    round_rect_corners(frame, sheet, [tl, 0.0, 0.0, 0.0], app.palette.frame_bg);

    if sheet.x >= 1.0 {
        let left_top = if tl <= 0.5 { 0.0 } else { sheet.y + tl };
        frame.rect(
            Rect::new(
                sheet.x - 1.0,
                left_top,
                1.0,
                (l.window.bottom() - left_top).max(0.0),
            ),
            border,
        );
    }
    if tl > 0.5 {
        let arc = Stroke::Arc(sheet.x + tl, sheet.y + tl, tl + 0.5, -PI, -FRAC_PI_2);
        frame.stroke(
            &[arc],
            1.0,
            border,
            Rect::new(
                (sheet.x - 1.0).max(0.0),
                (sheet.y - 1.0).max(0.0),
                tl + 1.0,
                tl + 1.0,
            ),
        );
    }

    let top_start = sheet.x + tl;
    let top_y = (sheet.y - 1.0).max(0.0);
    if let Some(tab) = active_tab {
        let r = 7.0_f32.min(tab.h * 0.5).min(tab.w * 0.5);
        let gap_left = (tab.x - r).clamp(top_start, sheet.right());
        let gap_right = (tab.right() + r).clamp(top_start, sheet.right());
        if gap_left > top_start {
            frame.rect(
                Rect::new(top_start, top_y, gap_left - top_start, 1.0),
                border,
            );
        }
        if sheet.right() > gap_right {
            frame.rect(
                Rect::new(gap_right, top_y, sheet.right() - gap_right, 1.0),
                border,
            );
        }
    } else if sheet.right() > top_start {
        frame.rect(
            Rect::new(top_start, top_y, sheet.right() - top_start, 1.0),
            border,
        );
    }
}

/// 按指定四角半径 `[tl, tr, br, bl]` 用 `bg` 修整矩形 `rect` 的圆角。
fn round_rect_corners(frame: &mut Frame<'_>, rect: Rect, [tl, tr, br, bl]: [f32; 4], bg: Color) {
    if tl == tr && tr == br && br == bl {
        frame.round_corners(rect, tl, bg);
        return;
    }
    let hw = rect.w * 0.5;
    let hh = rect.h * 0.5;
    let quads = [
        (tl, Rect::new(rect.x, rect.y, hw, hh)),
        (tr, Rect::new(rect.x + hw, rect.y, rect.w - hw, hh)),
        (
            br,
            Rect::new(rect.x + hw, rect.y + hh, rect.w - hw, rect.h - hh),
        ),
        (bl, Rect::new(rect.x, rect.y + hh, hw, rect.h - hh)),
    ];
    for (r, quad) in quads {
        if r > 0.5 {
            frame.within(quad, |frame| frame.round_corners(rect, r, bg));
        }
    }
}

/// 为客户端自绘标题栏的 Linux 窗口裁出透明外圆角并绘制 1 px 外描边。
///
/// 须在整帧主体与所有浮层（含设置快照/动画）绘制完成之后最后执行，确保外缘和圆角不受
/// 遮盖，也不会被缓存进主区快照。
pub(crate) fn draw_window_frame(app: &App, frame: &mut Frame<'_>) {
    let Some((radius, transparent_corners)) = app.window_frame_chrome() else {
        return;
    };
    let border = if app.palette.dark {
        Color::hex(0xffffff).alpha(if app.window.focused { 0.12 } else { 0.08 })
    } else {
        Color::hex(0x000000).alpha(if app.window.focused { 0.14 } else { 0.09 })
    };
    let zoom = app.zoom();
    frame.window_frame(radius / zoom, 1.0 / zoom, border, transparent_corners);
}

/// 绘制拖动文件树条目时跟随鼠标的小卡片，位于鼠标右下方，内容为被拖动条目的图标和名称。
///
/// 拖动多项时名称显示为「N 项」，图标取按下的那一项的图标。名称最多占 240 逻辑像素，超出时
/// 从中间截短；卡片宽度按图标与内边距（逻辑像素）算出。
fn draw_tree_drag(app: &App, frame: &mut Frame<'_>) {
    let Some(drag) = app.tree_dragging() else {
        return;
    };
    let display = if app.notebook_sidebar() && drag.kind == EntryKind::File {
        app.note_display_name(&drag.name)
    } else {
        &drag.name
    };
    let action_hint = app
        .panels
        .drop_plan
        .as_ref()
        .and_then(|p| p.hint)
        .map(drag_overlay::action_label)
        .filter(|s| !s.is_empty());
    let base_name = match drag.paths.len() {
        1 => ellipsize(frame, display, app.fonts.ui, 240.0),
        n => Cow::Owned(t!("workspace-tree-drag-items", count = n)),
    };
    let (name, allow_alt_copy) = match action_hint {
        Some(hint) => (Cow::Owned(format!("{base_name} · {hint}")), false),
        None => (base_name, app.panels.drop_plan.is_none()),
    };
    let (card, icon_x, cy) = draw_drag_card(app, frame, name, allow_alt_copy);
    if drag.kind == EntryKind::Dir {
        draw_folder_icon(frame, app, (icon_x, cy), &drag.name, card);
    } else {
        draw_file_icon(frame, app, (icon_x + 1.5, cy), &drag.name, card);
    }
}

/// 绘制拖出标签栏的标签跟随鼠标的小卡片，样式同拖动文件树条目时的卡片。
fn draw_tab_drag(app: &App, frame: &mut Frame<'_>) {
    let docs = app.tabs_dragged_out();
    let Some(doc) = docs.first().and_then(|id| app.editor.document(*id)) else {
        return;
    };
    let file = doc.name();
    let name = match docs.len() {
        1 => ellipsize(frame, &file, app.fonts.ui, 240.0),
        n => Cow::Owned(t!("workspace-tree-drag-items", count = n)),
    };
    let (card, icon_x, cy) = draw_drag_card(app, frame, name, true);
    draw_file_icon(frame, app, (icon_x + 1.5, cy), &file, card);
}

/// 在鼠标右下方画拖动时的卡片和名称 `name`（允许且按住 `⌥` 时注明复制），返回卡片、图标的横坐标和
/// 中线。
fn draw_drag_card(
    app: &App,
    frame: &mut Frame<'_>,
    name: Cow<'_, str>,
    allow_alt_copy: bool,
) -> (Rect, f32, f32) {
    let p = &app.palette;
    let window = app.layout.window;
    let (x, y) = app.mouse();
    // 按住 ⌥ 松开时执行复制。
    let name = if allow_alt_copy && app.pointer.modifiers.alt_key() {
        Cow::Owned(t!("workspace-tree-drag-copy", name = name.as_ref()))
    } else {
        name
    };
    let icon_space = if app.show_file_icons() { 18.0 } else { 0.0 };
    let w = frame.measure(FontKind::Ui, app.fonts.ui, &name) + 22.0 + icon_space;
    let card = Rect::new(
        (x + 14.0).min(window.right() - w - 4.0),
        (y + 10.0).min(window.bottom() - TREE_ROW - 4.0),
        w,
        TREE_ROW,
    );
    draw_card(frame, p, card, RADIUS_ROW, p.popup_bg);
    let cy = icon_center_y(app, card, app.fonts.ui);
    let icon_x = card.x + 12.0;
    ui_text(frame, app, icon_x + icon_space, card, &name, p.text, card);
    (card, icon_x, cy)
}
