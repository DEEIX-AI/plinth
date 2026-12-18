//! 界面绘制。
//!
//! [`draw`] 规定一帧的绘制顺序；各区域的绘制在子模块中，本模块还提供各子模块共用的绘制辅助函数。
//!
//! 几何量一律以逻辑像素为单位（缩放倍数由 [`Frame`] 换算到物理像素），原点在窗口左上角，
//! x 向右、y 向下；各区域的位置由 `crate::layout` 计算。

use std::borrow::Cow;
use std::f32::consts::{FRAC_PI_2, PI};
use std::ops::Range;

use plinth_editor::EntryKind;
use plinth_i18n::t;
use plinth_render::{Color, Faux, FontKind, Frame, Rect, Stroke};
use unicode_segmentation::UnicodeSegmentation;

use crate::app::animation::{Card, dialog_curve, reveal};
use crate::app::file_icons::{FileIcon, IconTarget};
use crate::app::workspace::tab_names::{tab_folder, tab_icon_name};
use crate::app::{
    App, BackdropLayer, DropZone, Hover, MenuButton, Parent, ScrollArea, ThumbLook, TreeDropOp,
    WORD_HIGHLIGHT_COUNT,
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
mod editor;
mod fields;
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
    app.sidebar_card().is_some() || app.theme_variant().backdrop.is_some()
}

/// 固定侧栏当前是否正绘制在原生毛玻璃底衬之上（浮出的抽屉仍保持不透明）。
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
        // 浮起卡片：整个窗口铺侧栏底色，编辑卡片铺纸面色；圆角与阴影在内容绘制完后修整。
        return [
            (l.window, side_bg),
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

/// 绘制一个窗格：标签栏、可选二级导航条和编辑区，以及分栏预览、合并的两侧等随标签变化的部分。
fn draw_pane(app: &mut App, frame: &mut Frame<'_>, front: bool) {
    draw_top_bar(app, frame);
    workspace::doc_chrome::draw_view_header(app, frame, front);
    match draw_editor(app, frame) {
        editor::PaneView::Drawn => {}
        editor::PaneView::Start => workspace::start::draw(app, frame),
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
        let color = if active { p.accent } else { p.chrome_border() };
        frame.rect(divider.line, color);
    }
}

/// 拖动标签时标出松开后放进的窗格或拆出的那一半，底色同拖入文件的放置目标；拖到另一个窗格的
/// 标签栏上时画出插入处的竖线。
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
    if let Some((_, area)) = app.tree_dragging().and_then(|d| d.editor_drop) {
        let area = area.inset(6.0, 6.0);
        let radius = RADIUS_ISLAND - 4.0;
        frame.rect_clipped(area, app.palette.drop_target, radius, area);
        let outline = icons::rounded_outline(
            area.x + 0.75,
            area.y + 0.75,
            (area.w - 1.5).max(0.0),
            (area.h - 1.5).max(0.0),
            (radius - 0.75).max(1.0),
        );
        frame.stroke(&outline, 1.5, app.palette.accent.alpha(0.55), area);
    }
}

/// 绘制一帧界面，并重置、重新收集本帧的命中区域（文件树工具栏、项目名等）。
///
/// 绘制顺序为：先绘制底色（[`base`]）和侧栏、顶栏、编辑区、状态栏，再绘制查找条、跳转条、
/// 快速打开卡片、提示条等浮层；设置浮层打开时覆盖整个窗口并直接返回，其余情况最后绘制悬停提示。
pub fn draw(app: &mut App, frame: &mut Frame<'_>) {
    icons::set_style(app.effective_icon_style());
    if app.settings.standalone {
        app.hits.clear();
        app.begin_scrollbars();
        settings::draw_window(app, frame);
        draw_notices(app, frame);
        draw_modal(app, frame);
        return;
    }
    // 设置浮层出现、消失的动画期间，下方的窗口和卡片内容不变，用动画开始时保存的快照绘制。
    if settings::draw_cached(app, frame) || settings::draw_scrolling(app, frame) {
        return;
    }
    // 模态对话框、提示框或窗口内弹出菜单稳定打开期间，若仅浮层自身状态变化（悬停、展开子菜单、
    // 勾选、滚动、输入框选区），直接恢复底下的静态主区快照，跳过侧栏、编辑区与卡片网格的 CPU 重绘。
    let dialog_open = app.overlays.form_dialog.is_some();
    let alert_open = app.overlays.alert.is_some();
    let popup_open = app.popup().is_some();
    let modal_static = (dialog_open || alert_open || popup_open)
        && !app.settings.open
        && app.settings.motion.is_none()
        && app.motion.dialog_card.motion.is_none()
        && app.motion.alert_card.motion.is_none()
        && app.notice.leaving.is_none()
        && !app.animating();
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
            if app.overlays.picker.notebook.is_some() || app.product_search_dialog() {
                workspace::note_search::draw_scrim(app, frame);
            }
            let rect = app.layout.picker;
            draw_moving_card(app, frame, Card::Picker, rect, draw_picker);
        }
        app.overlays.tooltip.link.take();
        return;
    }
    // 菜单只改变可见候选项。与快速打开共用一份底图缓冲，滚动时跳过文档重排和绘制。
    let languages = app
        .preview
        .markdown
        .suggest
        .code_badge
        .filter(|_| {
            !dialog_open
                && !alert_open
                && !popup_open
                && !app.overlays.picker.open
                && !app.settings.open
                && app.settings.motion.is_none()
                && !app.dragging()
                && !app.animating()
        })
        .map(BackdropLayer::CodeLanguages);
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
    if let Some(bg) = app.theme_variant().backdrop {
        backdrop::paint(app, frame, bg);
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
    }
    app.panels.tree.overflow = tree_overflow(app, frame);
    app.panels.global.overflow = workspace::panel::result_overflow(app, frame);

    // 鼠标停在名称展开的行上并滚动文件树后，该位置对应的行可能不再展开名称；鼠标位于文件树
    // 范围之外时需要清除悬停状态。
    let (x, y) = app.mouse();
    if app.panels.tree.overflow.is_none()
        && matches!(app.pointer.hover, Hover::TreeRow(_))
        && !layout.tree.contains(x, y)
    {
        app.set_hover(Hover::None);
    }

    app.begin_scrollbars();

    app.track_tree_motion();
    if layout.sidebar.right() > 0.0 && !app.panels.sidebar.peek {
        if let Some((side, radius)) = app.sidebar_card() {
            frame.rect(layout.sidebar, app.palette.editor_bg);
            if app.config.ui_sidebar_surface == Some(plinth_config::SurfaceStyle::Card) {
                let covered = frame.covered(side, radius);
                frame.shadow(
                    side,
                    radius,
                    6.0,
                    1.0,
                    app.palette.shadow.alpha(0.10),
                    Some(covered),
                );
            }
            frame.rounded(side, app.palette.sidebar_bg, radius);
        }
        if sidebar_backdrop_translucent(app) {
            frame.with_translucent(|frame| draw_sidebar(app, frame));
        } else {
            draw_sidebar(app, frame);
        }
    }
    // 本帧没有绘制工具栏（侧栏收起或处于搜索视图）时，收起动画直接结束，不需要额外一帧。
    if app.hits.tree_tools.is_empty() && app.hits.tree_more.is_none() {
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
    workspace::outline::draw_outline(app, frame);
    draw_tab_drop(app, frame);
    // 最大化、还原途中面板盖在编辑区上面：编辑区的圆角先修整好，面板再画在上面。
    let covered = app.terminal.grow.is_some();
    if covered {
        round_editor_corners(app, frame);
    }
    terminal::draw_terminal(app, frame);
    // 主菜单按钮、侧栏开关和窗口按钮画在终端之上：面板在右边、最大化且侧栏收起时伸到它们下面。
    let menu_open = app.overlays.menu_button == Some(crate::app::MenuButton::AppMenu);
    let focus_dim = !app.sidebar_open() && app.focus_chrome_dimmed() && !menu_open;
    let draw_chrome_buttons = |frame: &mut Frame<'_>| {
        if focus_dim {
            frame.with_opacity(0.18, |frame| draw_app_menu_button(app, frame));
        } else {
            draw_app_menu_button(app, frame);
        }
        let sidebar_opacity =
            app.closed_header_tools_opacity() * if focus_dim { 0.18 } else { 1.0 };
        if sidebar_opacity > 0.005 {
            if sidebar_opacity < 0.999 {
                frame.with_opacity(sidebar_opacity, |frame| draw_sidebar_button(app, frame));
            } else {
                draw_sidebar_button(app, frame);
            }
        }
    };
    if app.sidebar_vibrancy_active() {
        frame.with_translucent(draw_chrome_buttons);
    } else {
        draw_chrome_buttons(frame);
    }
    draw_window_controls(app, frame);
    draw_status(app, frame);
    performance::draw(app, frame);
    draw_island_corners(app, frame, !covered);
    if app.panels.sidebar.peek && !app.sidebar_open() && app.layout.sidebar.right() > 0.0 {
        let s = app.layout.sidebar;
        if app.writing_workspace() {
            let r = RADIUS_ISLAND;
            let dark = app.palette.dark;
            let sheet_bg = workspace_sidebar_bg(app);
            let covered = frame.covered(s, r);
            let contact = Color::hex(0x000000).alpha(if dark { 0.24 } else { 0.045 });
            let ambient = Color::hex(0x000000).alpha(if dark { 0.38 } else { 0.085 });
            frame.shadow(s, r, 4.0, 1.0, contact, Some(covered));
            frame.shadow(s, r, 18.0, 4.0, ambient, Some(covered));
            frame.rect_clipped(s, sheet_bg, r, app.layout.window);
            frame.within(s, |frame| {
                draw_sidebar(app, frame);
            });
            let border = if dark {
                Color::hex(0xFFFFFF).alpha(0.09)
            } else {
                Color::hex(0x000000).alpha(0.085)
            };
            let outline =
                icons::rounded_outline(s.x - 0.5, s.y - 0.5, s.w + 1.0, s.h + 1.0, r + 0.5);
            frame.stroke(&outline, 1.0, border, app.layout.window);
        } else {
            let covered = frame.covered(s, 0.0);
            frame.shadow(s, 0.0, 16.0, 0.0, app.palette.shadow, Some(covered));
            frame.rect(s, app.palette.sidebar_bg);
            draw_sidebar(app, frame);
            frame.rect(
                Rect::new(s.right() - 1.0, s.y, 1.0, s.h),
                app.palette.chrome_border(),
            );
            draw_app_menu_button(app, frame);
            draw_sidebar_button(app, frame);
        }
    }
    draw_file_drop(app, frame);
    draw_tree_overflow_closing(app, frame);
    draw_tree_overflow(app, frame);
    workspace::panel::draw_result_overflow_closing(app, frame);
    workspace::panel::draw_result_overflow(app, frame);

    if layout.search.h > 0.0 && app.preview.markdown.diagram.is_none() {
        draw_search(app, frame);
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
        draw_moving_card(app, frame, Card::Bar, rect, draw_goto);
    }
    if picker_static {
        app.frame
            .backdrop
            .capture(frame, frame.bounds(), BackdropLayer::Picker);
    }
    if picker_open {
        if app.overlays.picker.notebook.is_some() || app.product_search_dialog() {
            workspace::note_search::draw_scrim(app, frame);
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
        draw_notices(app, frame);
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
        draw_notices(app, frame);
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
fn draw_notices(app: &mut App, frame: &mut Frame<'_>) {
    (app.hits.notice_card, app.hits.notice_button) = match app.notice.text.as_deref() {
        Some(message) => {
            let (card, button) = draw_live_notice(app, frame, message);
            (Some(card), button)
        }
        None => (None, None),
    };
    if let Some(ghost) = &app.notice.leaving {
        draw_notice_ghost(app, frame, ghost);
    }
}

/// 绘制已打开的窗口内菜单和提示框；提示框覆盖在菜单之上。
fn draw_modal(app: &mut App, frame: &mut Frame<'_>) {
    popup_menu::draw(app, frame);
    alert::draw(app, frame);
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

/// 为浮起的圆角卡片生成四周极克制的双层微影，主轮廓清晰度由外沿 `1 px` 细描边提供，
/// 避免在浅色外壳四周产生发灰晕边。
pub(in crate::view) fn floating_card_shadows(
    dark: bool,
    share: f32,
) -> [plinth_render::ShadowLayer; 2] {
    let black = Color::hex(0x000000);
    [
        plinth_render::ShadowLayer {
            blur: 1.5,
            offset_y: 0.0,
            color: black.alpha((if dark { 0.18 } else { 0.024 }) * share),
        },
        plinth_render::ShadowLayer {
            blur: 4.5,
            offset_y: 0.5,
            color: black.alpha((if dark { 0.14 } else { 0.018 }) * share),
        },
    ]
}

/// 修整写作工作区浮起卡片：四角修成圆角，并用外侧柔和投影包裹卡片（连体标签模式下连续
/// 绕过当前活页标签及反圆角接缝），贴满窗口时 (`card_radius <= 0.25`) 仅在连体标签模式下
/// 绘制顶栏与编辑区之间的 `1 px` 分隔缝。
fn draw_card_finish(app: &App, frame: &mut Frame<'_>) {
    let card = app.layout.card;
    let radius = app.layout.card_radius;
    let joined_tabs =
        tab_strip_shown(app) && app.effective_tab_style() == plinth_config::TabStyle::Joined;
    if radius <= 0.25 {
        if joined_tabs {
            let top_y = (card.y - 1.0).max(0.0);
            let border = app.palette.chrome_border();
            let active_tab = app
                .editor
                .active
                .and_then(|i| app.hits.tabs.iter().find(|h| h.index == i))
                .map(|h| h.tab);
            if let Some(tab) = active_tab {
                let r = workspace::top_bar::TAB_FLARE_RADIUS
                    .min(tab.h * 0.5)
                    .min(tab.w * 0.5);
                let gap_left = (tab.x - r).clamp(card.x, card.right());
                let gap_right = (tab.right() + r).clamp(card.x, card.right());
                if gap_left > card.x {
                    frame.rect(Rect::new(card.x, top_y, gap_left - card.x, 1.0), border);
                }
                if card.right() > gap_right {
                    frame.rect(
                        Rect::new(gap_right, top_y, card.right() - gap_right, 1.0),
                        border,
                    );
                }
            } else if card.w > 0.0 {
                frame.rect(Rect::new(card.x, top_y, card.w, 1.0), border);
            }
        } else if card.w > 0.0 && app.layout.top_bar.bottom() <= card.y {
            let top_y = (card.y - 1.0).max(0.0);
            frame.rect(
                Rect::new(card.x, top_y, card.w, 1.0),
                app.palette.chrome_border(),
            );
        }
        return;
    }
    let bg = if app.sidebar_vibrancy_active() {
        sidebar_vibrancy_tint(app)
    } else {
        workspace_sidebar_bg(app)
    };
    let share = (radius / RADIUS_ISLAND).clamp(0.0, 1.0);
    let joined = if joined_tabs {
        app.editor.active.and_then(|active_idx| {
            let doc = app.editor.documents.get(active_idx)?;
            (app.tab_grow(doc.id) >= 0.999).then_some(())?;
            let hit = app.hits.tabs.iter().find(|h| h.index == active_idx)?;
            let x0 = hit.tab.x.max(app.tabs.view.x);
            let x1 = hit.tab.right().min(app.tabs.view.right());
            (x1 - x0 > 4.0).then(|| plinth_render::JoinedTab {
                rect: Rect::new(x0, hit.tab.y, x1 - x0, (card.y - hit.tab.y).max(hit.tab.h)),
                top_radius: workspace::top_bar::TAB_TOP_RADIUS,
                flare_radius: workspace::top_bar::TAB_FLARE_RADIUS,
            })
        })
    } else {
        None
    };
    let shadows = floating_card_shadows(app.palette.dark, share);
    let border = if joined_tabs {
        app.palette.floating_card_border()
    } else {
        let base = app.palette.floating_card_border();
        base.alpha(base.a * share)
    };
    frame.within(app.layout.window, |frame| {
        if let Some(gradient) = app.theme_variant().backdrop {
            let win = app.layout.window;
            let mid_x = (win.w * 0.5).floor();
            let mid_y = (win.h * 0.5).floor();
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
        draw_card_outline(frame, app.layout.window, card, radius, joined, border);
    });
}

fn draw_card_outline(
    frame: &mut Frame<'_>,
    clip: Rect,
    card: Rect,
    radius: f32,
    joined: Option<plinth_render::JoinedTab>,
    border: Color,
) {
    if border.a <= 0.001 || card.w <= 2.0 || card.h <= 2.0 {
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
    frame.stroke(&bottom_shapes, 1.0, border, clip);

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
        frame.stroke(&rest, 1.0, border, clip);
        return;
    };

    let tab = jt.rect;
    let flush_left = (tab.x - card.x).abs() <= 1.0;
    let flush_right = (tab.right() - card.right()).abs() <= 1.0;
    let fr = jt.flare_radius.min(tab.h * 0.5).min(tab.w * 0.5);
    let tr = jt.top_radius.min(tab.w * 0.5).min(tab.h * 0.5);
    let side_bottom = (card.y - fr).max(tab.y + tr);

    if flush_left {
        frame.stroke(&[left_edge(tab.y + tr)], 1.0, border, clip);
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
        frame.stroke(&left_shapes, 1.0, border, clip);
    }

    if flush_right {
        frame.stroke(
            &[Stroke::Line(
                card.right() + 0.5,
                tab.y + tr,
                card.right() + 0.5,
                card.bottom() - r,
            )],
            1.0,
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
        frame.stroke(&right_shapes, 1.0, border, clip);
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
                Rect::new(
                    sheet.x - 1.0,
                    sheet.y,
                    1.0,
                    (l.window.bottom() - sheet.y).max(0.0),
                ),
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

/// 将拖放目标目录格式化为紧凑可辨识的相对路径（最多保留末两级目录名）。
fn drag_target_label(app: &App, dir: &std::path::Path) -> String {
    if let Some(ws) = app.editor.workspace.as_ref() {
        if dir == ws.root {
            return ws.name.clone();
        }
        if let Ok(rel) = dir.strip_prefix(&ws.root) {
            let parts: Vec<String> = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect();
            if parts.len() <= 2 {
                return parts.join("/");
            }
            return format!("…/{}/{}", parts[parts.len() - 2], parts[parts.len() - 1]);
        }
    }
    plinth_editor::display_name(dir).into_owned()
}

/// 在指针附近绘制紧凑的拖放动作与目标路径提示药丸（禁放时以错误色边框提示原因）。
fn draw_drag_action_pill(
    app: &App,
    frame: &mut Frame<'_>,
    anchor: (f32, f32),
    text: &str,
    forbidden: bool,
    muted: bool,
) {
    let p = &app.palette;
    let window = app.layout.window;
    let size = (app.fonts.ui_small + 0.5).max(11.0);
    let label = ellipsize(frame, text, size, 240.0);
    let tw = frame.measure(FontKind::Ui, size, &label);
    let w = (tw + 18.0).max(52.0);
    let h = 24.0;
    let x = anchor.0.clamp(
        window.x + 6.0,
        (window.right() - w - 6.0).max(window.x + 6.0),
    );
    let y = anchor.1.clamp(
        window.y + 4.0,
        (window.bottom() - h - 4.0).max(window.y + 4.0),
    );
    let pill = Rect::new(x, y, w, h);
    let radius = 6.0;
    frame.shadow(
        pill,
        radius,
        10.0,
        2.0,
        p.shadow.alpha(if p.dark { 0.34 } else { 0.14 }),
        None,
    );
    frame.rect_clipped(pill, drag_card_bg(p), radius, window);
    let border = if forbidden {
        p.error.alpha(0.75)
    } else if muted {
        p.border
    } else {
        p.accent.alpha(0.5)
    };
    let outline = icons::rounded_outline(
        pill.x + 0.5,
        pill.y + 0.5,
        (pill.w - 1.0).max(0.0),
        (pill.h - 1.0).max(0.0),
        (radius - 0.5).max(1.0),
    );
    frame.stroke(&outline, 1.0, border, window);
    let ink = if forbidden {
        p.error
    } else if muted {
        p.text_muted
    } else {
        p.text
    };
    let tx = pill.x + 9.0;
    let ty = ui_baseline(app, pill, size);
    frame.text(FontKind::Ui, size, tx, ty, &label, ink, pill);
}

/// 拖动文件经过窗口时，为松手后接收该文件的终端面板或编辑区（含标签栏）绘制放置目标底色，
/// 并在指针旁绘制清晰的动作与目标路径提示药丸。
fn draw_file_drop(app: &App, frame: &mut Frame<'_>) {
    let l = &app.layout;
    let Some(hover) = app.file_hover() else {
        return;
    };
    let area = match hover {
        DropZone::Terminal => Some(l.terminal),
        DropZone::Open(Some(drop)) => app.drop_area(drop.pane, drop.edge),
        DropZone::EmbedImage | DropZone::InsertLink => Some(l.editor),
        DropZone::Open(None) | DropZone::NotebookSwitch => Some(Rect::new(
            l.top_bar.x,
            l.top_bar.y,
            l.top_bar.w,
            l.editor.bottom() - l.top_bar.y,
        )),
        DropZone::Tree(..) | DropZone::Locate(_) | DropZone::Forbidden(_) => None,
    };
    if let Some(area) = area {
        let area = area.inset(6.0, 6.0);
        frame.rect_clipped(area, app.palette.drop_target, RADIUS_ISLAND - 4.0, area);
    }

    let (mx, my) = app.file_hover_point();
    let count = app.file_hover_count();
    let pill = match hover {
        DropZone::Tree(dir, op) => {
            let target = drag_target_label(app, dir);
            let text = match (op, count) {
                (TreeDropOp::Copy, 1) => t!("workspace-tree-drag-copy-to", target = target),
                (TreeDropOp::Copy, n) => {
                    t!(
                        "workspace-tree-drag-copy-many-to",
                        count = n,
                        target = target
                    )
                }
                (TreeDropOp::Move, 1) => t!("workspace-tree-drag-move-to", target = target),
                (TreeDropOp::Move, n) => {
                    t!(
                        "workspace-tree-drag-move-many-to",
                        count = n,
                        target = target
                    )
                }
            };
            Some((text, false, false))
        }
        DropZone::Locate(_) => Some((t!("workspace-tree-drag-locate").to_owned(), false, true)),
        DropZone::Forbidden(reason) => Some((reason.message(), true, false)),
        DropZone::NotebookSwitch => Some((
            t!("workspace-tree-drag-open-workspace").to_owned(),
            false,
            false,
        )),
        _ => None,
    };
    if let Some((text, forbidden, muted)) = pill {
        draw_drag_action_pill(app, frame, (mx + 14.0, my + 16.0), &text, forbidden, muted);
    }
}

/// 绘制拖动文件树条目时跟随鼠标的浮起卡片：在侧栏内拖动期间始终保持半透明、等高的原行预览，
/// 纵轴 1:1 对准按下时的抓握偏移（不走滞后弹簧）；拖出侧栏到编辑区或终端时收拢为指针右下方
/// 的紧凑药丸。移入目录、复制、回原位取消或禁放时在卡片旁给出简短动作与目标提示。
fn draw_tree_drag(app: &mut App, frame: &mut Frame<'_>) {
    let Some(drag) = app.tree_dragging() else {
        return;
    };
    let count = drag.paths.len();
    let kind = drag.kind;
    let raw_name = drag.name.clone();
    let origin = drag.origin;
    let grab_y = drag.grab_y;
    let on_origin = drag.on_origin;
    let drag_target = drag.target.clone();
    let forbidden = drag.forbidden.clone();
    let editor_drop = drag.editor_drop.is_some();
    let (depth, expanded) = app
        .editor
        .workspace
        .as_ref()
        .and_then(|ws| {
            let i = ws.row_of(&drag.from)?;
            let e = &ws.rows()[i];
            Some((e.depth, e.expanded))
        })
        .unwrap_or((0, false));
    let depth = depth + app.tree_depth_offset();

    let p = app.palette.clone();
    let window = app.layout.window;
    let tree = app.layout.tree;
    let (mx, my) = app.mouse();
    let in_sidebar = app.layout.sidebar.contains(mx, my) || app.in_tree_overflow(mx, my);
    let row_mode = in_sidebar && !editor_drop && !app.layout.terminal.contains(mx, my);
    let notebook = app.notebook_sidebar();
    let copy = app.pointer.modifiers.alt_key() && !on_origin;

    let name: String = if notebook && kind == EntryKind::File {
        app.note_display_name(&raw_name).to_owned()
    } else {
        raw_name.clone()
    };
    let display_base = if count > 1 && !row_mode {
        t!("workspace-tree-drag-items", count = count)
    } else {
        name
    };
    let display_text: Cow<'_, str> = if copy {
        Cow::Owned(t!("workspace-tree-drag-copy", name = display_base.as_str()))
    } else {
        Cow::Owned(display_base)
    };

    let count_badge = (count > 1 && row_mode).then(|| format!("{count}"));
    let badge_size = (app.fonts.ui_small - 0.5).max(10.0);
    let badge_reserve = count_badge.as_ref().map_or(0.0, |badge| {
        (frame.measure(FontKind::Ui, badge_size, badge) + 12.0).max(20.0) + 8.0
    });
    let row_h = app.tree_row_height();
    let pill_icon = !row_mode && (count == 1 || !notebook);

    let target_rect = if row_mode {
        // 与 `draw_tree_entry` 的行底色完全同形：横向留 8 逻辑像素、上下各留 1。
        let drift_x = ((mx - origin.0) * 0.16).clamp(-16.0, 16.0);
        let row_y = (my - grab_y).clamp(
            window.y + 4.0,
            (window.bottom() - row_h - 4.0).max(window.y + 4.0),
        );
        Rect::new(
            tree.x + 8.0 + drift_x,
            row_y + 1.0,
            (tree.w - 16.0).max(48.0),
            (row_h - 2.0).max(16.0),
        )
    } else {
        let icon_space = if pill_icon { 20.0 } else { 0.0 };
        let compact = ellipsize(frame, &display_text, app.fonts.ui, 220.0);
        let measured = frame.measure(FontKind::Ui, app.fonts.ui, &compact);
        let w = (10.0 + icon_space + measured + 12.0).max(56.0);
        let h = 28.0;
        let card_x = (mx + 12.0).clamp(
            window.x + 6.0,
            (window.right() - w - 6.0).max(window.x + 6.0),
        );
        let card_y = (my + 10.0).clamp(
            window.y + 4.0,
            (window.bottom() - h - 4.0).max(window.y + 4.0),
        );
        Rect::new(card_x, card_y, w, h)
    };

    let animate = app.motion_on(plinth_config::Motion::Reorder);
    let card = app
        .panels
        .tree
        .drag_fx
        .step_card_rect(target_rect, row_mode, animate);
    let radius = if notebook { 6.0 } else { RADIUS_ROW };
    let preview_opacity = if row_mode { 0.88 } else { 1.0 };
    frame.with_opacity(preview_opacity, |frame| {
        draw_elevated_drag_card(frame, &p, card, radius, 14.0, 4.0, window);

        let (text_x, text_row) = if row_mode {
            // 还原原行的横坐标体系：行左边 = 卡片左边 - 8。
            let rx = card.x - 8.0;
            let row = Rect::new(rx, card.y - 1.0, tree.w, row_h);
            let cy = icon_center_y(app, row, app.fonts.ui);
            let open = if expanded { FRAC_PI_2 } else { 0.0 };
            let columns = app.tree_columns(rx, depth);
            if kind == EntryKind::Dir {
                let ink = if notebook { p.text_muted } else { p.text_dim };
                icons::chevron_turned(
                    frame,
                    (columns.disclosure_x, cy),
                    columns.disclosure_size,
                    open,
                    ink,
                    card,
                );
            }
            if let Some(x) = columns.icon_x {
                let target = IconTarget::entry(kind, &raw_name, expanded);
                draw_tree_icon(frame, app, (x, cy), target, card);
            }
            (columns.label_x, row)
        } else {
            let cy = center(card).1;
            if pill_icon {
                if notebook && kind == EntryKind::Dir && !app.file_icons().prefers_icons() {
                    icons::ui(
                        frame,
                        icons::UiIcon::Folder,
                        (card.x + 17.0, cy),
                        14.0,
                        p.folder,
                        card,
                    );
                } else {
                    let target = IconTarget::entry(kind, &raw_name, false);
                    draw_tree_icon(frame, app, (card.x + 10.0, cy), target, card);
                }
                (card.x + 30.0, card)
            } else {
                (card.x + 12.0, card)
            }
        };

        let text_max = (card.right() - 10.0 - badge_reserve - text_x).max(0.0);
        let label = ellipsize(frame, &display_text, app.fonts.ui, text_max);
        ui_text(frame, app, text_x, text_row, &label, p.text, card);

        if let Some(badge) = count_badge {
            let tw = frame.measure(FontKind::Ui, badge_size, &badge);
            let pill_w = (tw + 12.0).max(20.0);
            let pill_h = 18.0;
            let pill = Rect::new(
                card.right() - pill_w - 6.0,
                card.y + (card.h - pill_h) * 0.5,
                pill_w,
                pill_h,
            );
            frame.rect_clipped(pill, p.accent, pill_h * 0.5, card);
            let tx = pill.x + (pill.w - tw) * 0.5;
            let ty = ui_baseline(app, pill, badge_size);
            frame.text(
                FontKind::Ui,
                badge_size,
                tx,
                ty,
                &badge,
                p.text_on_accent,
                card,
            );
        }
    });

    // 在卡片下方展示动作、数量与可辨识目标路径或禁放/取消提示。
    let action_pill = if let Some(reason) = forbidden {
        Some((reason.message(), true, false))
    } else if on_origin {
        Some((t!("workspace-tree-drag-cancel").to_owned(), false, true))
    } else if let Some(dir) = drag_target {
        let target = drag_target_label(app, &dir);
        let text = match (copy, count) {
            (true, 1) => t!("workspace-tree-drag-copy-to", target = target),
            (true, n) => t!(
                "workspace-tree-drag-copy-many-to",
                count = n,
                target = target
            ),
            (false, 1) => t!("workspace-tree-drag-move-to", target = target),
            (false, n) => t!(
                "workspace-tree-drag-move-many-to",
                count = n,
                target = target
            ),
        };
        Some((text, false, false))
    } else {
        None
    };
    if let Some((text, is_forbidden, muted)) = action_pill {
        let anchor_x = (mx + 12.0).max(card.x);
        let anchor_y = card.bottom() + 6.0;
        draw_drag_action_pill(app, frame, (anchor_x, anchor_y), &text, is_forbidden, muted);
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
    let (card, icon_x, cy) = draw_drag_card(app, frame, name);
    draw_file_icon(frame, app, (icon_x + 1.5, cy), &file, card);
}

/// 在鼠标右下方画拖动时的卡片和名称 `name`（按住 `⌥` 时注明复制），返回卡片、图标的横坐标和
/// 中线。
fn draw_drag_card(app: &App, frame: &mut Frame<'_>, name: Cow<'_, str>) -> (Rect, f32, f32) {
    let p = &app.palette;
    let window = app.layout.window;
    let (x, y) = app.mouse();
    // 按住 ⌥ 松开时执行复制。
    let name = if app.pointer.modifiers.alt_key() {
        Cow::Owned(t!("workspace-tree-drag-copy", name = name.as_ref()))
    } else {
        name
    };
    let w = frame.measure(FontKind::Ui, app.fonts.ui, &name) + 40.0;
    let card = Rect::new(
        (x + 14.0).min(window.right() - w - 4.0),
        y + 10.0,
        w,
        TREE_ROW,
    );
    draw_card(frame, p, card, RADIUS_ROW, p.popup_bg);
    let cy = icon_center_y(app, card, app.fonts.ui);
    let icon_x = card.x + 12.0;
    ui_text(frame, app, icon_x + 18.0, card, &name, p.text, card);
    (card, icon_x, cy)
}
