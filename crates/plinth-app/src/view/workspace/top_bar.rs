//! 顶栏绘制：标签栏和新建标签按钮，由应用绘制标题栏时右端还有窗口按钮。

use std::f32::consts::{FRAC_PI_2, PI};

use plinth_cpui::{FrameInput, HitMap, TextBasis, custom_tinted, render_with_input};
use plinth_render::Stroke;

use super::*;
use crate::app::{HistoryStep, TabHit, hits::TopBarHit};

struct IconButtonStyle {
    pressed_bg: Option<Color>,
    hover: Option<plinth_theme::ColorPair>,
    radius: f32,
    idle_color: Color,
}

fn draw_cpui_icon_button<F>(
    frame: &mut Frame<'_>,
    basis: TextBasis,
    rect: Rect,
    clip: Rect,
    input: FrameInput<'static, ()>,
    style: IconButtonStyle,
    paint_icon: F,
) where
    F: Fn(&mut Frame<'_>, Rect, Color, Rect) + 'static,
{
    let clipped = rect.intersect(clip);
    if clipped.w <= 0.0 || clipped.h <= 0.0 {
        return;
    }
    if let Some(bg) = style.pressed_bg {
        frame.rect_clipped(rect, bg, style.radius, clip);
    }
    let btn = custom_tinted(
        (rect.w, rect.h),
        style.idle_color,
        move |frame, r, c, color| {
            paint_icon(frame, r, color, c);
        },
    )
    .rounded(style.radius)
    .when_some(style.hover, |n, pair| {
        let active_pair = plinth_theme::ColorPair {
            background: pair.background.alpha((pair.background.a * 1.45).min(1.0)),
            foreground: pair.foreground,
        };
        n.hit(())
            .hover(|s| s.colors(pair))
            .active(|s| s.colors(active_pair))
    });
    frame.within(clip, |frame| {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "hit testing still handled by Hits fields and target.rs; pending HitMap migration"
        )]
        let _ = render_with_input(frame, basis, rect, btn, input);
    });
}

fn disabled_input() -> FrameInput<'static, ()> {
    FrameInput::default()
}

/// 绘制后退/前进导航历史按钮，返回声明式命中表。
pub(super) fn draw_history_buttons(
    app: &App,
    frame: &mut Frame<'_>,
    clip: Rect,
    start_x: f32,
    front: bool,
) -> HitMap<TopBarHit> {
    let p = &app.palette;
    let basis = crate::ui::text_basis(app.fonts.ui, app.metrics.ui);
    let nav_y = clip.y + (clip.h - BUTTON_SMALL) * 0.5;
    let back_rect = Rect::new(start_x, nav_y, BUTTON_SMALL, BUTTON_SMALL).intersect(clip);
    let stride = if app.layout.title_menu.height > 0.0 {
        34.0
    } else {
        26.0
    };
    let fwd_rect = Rect::new(start_x + stride, nav_y, BUTTON_SMALL, BUTTON_SMALL).intersect(clip);
    let mut hits = HitMap::new();
    for (step, rect) in [
        (HistoryStep::Back, back_rect),
        (HistoryStep::Forward, fwd_rect),
    ] {
        if rect.w <= 0.0 || rect.h <= 0.0 {
            continue;
        }
        let forward = step.is_forward();
        let enabled = front && app.can_step_workspace_path(step);
        let idle = if enabled {
            p.chrome_icon()
        } else {
            p.chrome_icon().alpha(0.32)
        };
        let input = if enabled {
            app.shell_ui_input_in(rect)
        } else {
            FrameInput::default()
        };
        let hover = enabled.then_some(p.controls().ghost.hover);
        let btn = custom_tinted((rect.w, rect.h), idle, move |frame, r, c, color| {
            icons::nav_arrow(frame, center(r), forward, color, c);
        })
        .rounded(p.control_radius)
        .hit(TopBarHit::History(step))
        .when_some(hover, |n, pair| n.hover(|s| s.colors(pair)));
        let part = frame.within(rect, |frame| {
            render_with_input(frame, basis, rect, btn, input)
        });
        for (r, action) in part.into_entries() {
            hits.push(r, action);
        }
    }
    hits
}

/// One breadcrumb segment shown in the writing-mode header or breadcrumb bar.
pub(in crate::view) struct NavCrumb {
    pub(in crate::view) label: String,
    pub(in crate::view) crumb_index: Option<usize>,
}

fn modified_dot_color(app: &App, doc: &plinth_editor::Document) -> Color {
    if app.auto_save_enabled_for(doc) {
        app.palette.text_dim.alpha(0.6)
    } else {
        app.palette.modified_dot
    }
}

pub(super) struct BreadcrumbStyle {
    pub(super) sep_w: f32,
    pub(super) last_color: Color,
    pub(super) other_color: Color,
    pub(super) show_dirty: bool,
}

/// 在 `row` 区域绘制路径面包屑与未保存指示圆点，返回绘制结束后的水平坐标。
pub(super) fn draw_nav_breadcrumbs(
    app: &App,
    frame: &mut Frame<'_>,
    row: Rect,
    segments: &[NavCrumb],
    style: BreadcrumbStyle,
    crumb_hits: &mut plinth_cpui::HitMap<usize>,
) -> f32 {
    if row.w <= 0.0 {
        return row.x;
    }
    let BreadcrumbStyle {
        sep_w,
        last_color,
        other_color,
        show_dirty,
    } = style;
    let p = &app.palette;
    let mut x = row.x;
    let cy = row.y + row.h * 0.5;
    let last_idx = segments.len().saturating_sub(1);
    for (idx, seg) in segments.iter().enumerate() {
        if x >= row.right() {
            break;
        }
        let is_last = idx == last_idx;
        let remaining = (row.right() - x).max(0.0);
        let reserve = if is_last {
            0.0
        } else {
            // 至少为后续分隔符和最终标题保留 48 px。
            (sep_w + 48.0).min(remaining * 0.6)
        };
        let room = (remaining - reserve).max(24.0).min(remaining);
        let text = ellipsize(frame, &seg.label, app.fonts.ui, room);
        let mut color = if is_last { last_color } else { other_color };
        if let Some(crumb_idx) = seg.crumb_index {
            let text_w = frame.measure(FontKind::Ui, app.fonts.ui, &text).min(room);
            let pill_x = (x - 4.0).max(row.x);
            let pill_h = 20.0_f32.min(row.h);
            let pill = Rect::new(
                pill_x,
                row.y + (row.h - pill_h) * 0.5,
                (text_w + 8.0).min(row.right() - pill_x).max(0.0),
                pill_h,
            );
            let active = app.overlays.menu_button == Some(MenuButton::Crumb(crumb_idx));
            let hovered = app.shell_hovered(pill, row);
            if active || hovered {
                let pair = p.controls().ghost.resolve(true, hovered, active);
                frame.rect_clipped(pill, pair.background, RADIUS_ROW, row);
                color = pair.foreground;
            }
            crumb_hits.push(pill, crumb_idx);
        }
        x = ui_text(frame, app, x, row, &text, color, row);
        if !is_last && x + sep_w < row.right() {
            icons::chevron(
                frame,
                (x + sep_w * 0.5, cy + 0.5),
                4.5,
                icons::Direction::Right,
                p.text_dim,
                row,
            );
            x += sep_w;
        }
    }
    if show_dirty
        && let Some(doc) = app.editor.active().filter(|doc| doc.is_dirty())
        && x + 12.0 < row.right()
    {
        let dot_color = modified_dot_color(app, doc);
        frame.rect_clipped(Rect::new(x + 6.0, cy - 3.0, 6.0, 6.0), dot_color, 3.0, row);
        x += 12.0;
    }
    x
}

/// 顶栏绘制：每个窗格自己的标签栏、新建标签按钮及工具按钮，窗口最右端还有窗口按钮。
pub(in crate::view) fn draw_top_bar(app: &mut App, frame: &mut Frame<'_>) {
    let draw = |app: &mut App, frame: &mut Frame<'_>| {
        draw_tabs(app, frame);
        if app.preview_switch_available() {
            app.motion.module_fx.preview_mode = app.editor.active().map(|d| d.preview_mode());
        }
        draw_preview_button(app, frame);
        draw_browser_button(app, frame);
    };
    let top_bar_inside_card = app.layout.card.w > 0.0
        && app.layout.top_bar.y >= app.layout.card.y
        && app.layout.top_bar.bottom() <= app.layout.card.bottom();
    let translucent =
        app.sidebar_vibrancy_active() && app.layout.card.w > 0.0 && !top_bar_inside_card;
    let paint = |app: &mut App, frame: &mut Frame<'_>| {
        if app.focus_chrome_dimmed() {
            frame.with_opacity(0.18, |frame| draw(app, frame));
        } else {
            draw(app, frame);
        }
    };
    if translucent {
        frame.with_translucent(|frame| paint(app, frame));
    } else {
        paint(app, frame);
    }
}

pub(in crate::view) fn draw_title_menu(app: &App, frame: &mut Frame<'_>) -> HitMap<TopBarHit> {
    use crate::app::MenuButton;
    let p = &app.palette;
    let bar = Rect::new(0.0, 0.0, app.layout.window.w, app.layout.title_menu.height);

    draw_sidebar_button(app, frame);
    let hits = draw_history_buttons(app, frame, bar, crate::layout::TITLE_HISTORY_START, true);
    for (index, label) in App::title_menu_labels().into_iter().enumerate() {
        let rect = app.layout.title_menu.items[index];
        let active = app.overlays.menu_button == Some(MenuButton::TitleMenu(index));
        let hovered = app.shell_hovered(rect, bar);
        // 文字下方的渐变颜色随位置变化，悬停时还要叠加按钮底色。
        let (x, y) = center(rect);
        let mut bg = app.theme_variant().backdrop.map_or_else(
            || workspace_sidebar_bg(app).over(p.frame_bg),
            |gradient| crate::view::backdrop::corner(gradient, app.layout.window, x, y),
        );
        let mut color = p.text_muted;
        if active || hovered {
            let pair = p.controls().ghost.resolve(true, hovered, active);
            frame.rect_clipped(rect, pair.background, RADIUS_ROW, bar);
            bg = pair.background.over(bg);
            color = pair.foreground;
        }
        let ink = if color.over(bg) == bg {
            p.text
        } else {
            color.over(bg)
        };
        ui_text(
            frame,
            app,
            rect.x + 14.0,
            rect,
            label,
            ink.readable(bg, 4.5),
            rect,
        );
    }
    hits
}

/// 绘制顶栏右端的窗口按钮（最小化、最大化或还原、关闭），由应用绘制标题栏时才有。
///
/// 和顶栏上其他按钮一样，悬停时铺浅色；关闭按钮悬停时铺错误色、图标换成白色，提示点击会
/// 关掉窗口。终端面板在右边时按钮落在它的标签栏上。
pub(in crate::view) fn draw_window_controls(app: &App, frame: &mut Frame<'_>) {
    use crate::app::WindowControl;
    let p = &app.palette;
    #[cfg(target_arch = "wasm32")]
    {
        let cy = center(app.layout.sidebar_button).1;
        let left = app.layout.title_inset + TRAFFIC_LIGHT_LEFT;
        match p.window_controls {
            plinth_theme::WindowControlsStyle::Hidden => {}
            plinth_theme::WindowControlsStyle::Macos => {
                let lights = [0xFF5F57, 0xFEBC2E, 0x28C840];
                let y = cy - 6.;
                for (i, color) in lights.into_iter().enumerate() {
                    let x = left + i as f32 * TRAFFIC_LIGHT_SPACING + 1.0;
                    let circle = Rect::new(x, y, 12.0, 12.0);
                    frame.rect_clipped(circle, Color::hex(color), 6.0, circle);
                }
            }
            plinth_theme::WindowControlsStyle::Monochrome => {
                let y = cy - 6.;
                let fill = p.text_muted.alpha(0.32);
                let edge = p.text_muted.alpha(0.55);
                for i in 0..3 {
                    let x = left + i as f32 * TRAFFIC_LIGHT_SPACING + 1.0;
                    let circle = Rect::new(x, y, 12.0, 12.0);
                    frame.rect_clipped(circle, fill, 6.0, circle);
                    let outline = icons::rounded_outline(x + 0.5, y + 0.5, 11.0, 11.0, 5.5);
                    frame.stroke(&outline, 1.0, edge, circle);
                }
            }
            plinth_theme::WindowControlsStyle::Classic => {
                // 经典方形斜角窗口按钮（最小化 / 最大化 / 关闭）置于右上角。
                let size = 16.0;
                let gap = 3.0;
                let total_w = size * 3.0 + gap * 2.0;
                let right = app.layout.window.right() - 10.0;
                let y = cy - size * 0.5;
                let start_x = (right - total_w).max(8.0);
                let fill = p.sidebar_bg;
                for (i, kind) in [
                    WindowControl::Minimize,
                    WindowControl::Maximize,
                    WindowControl::Close,
                ]
                .into_iter()
                .enumerate()
                {
                    let bx = start_x + i as f32 * (size + gap);
                    let btn = Rect::new(bx, y, size, size);
                    frame.rect(btn, fill);
                    frame.rect(Rect::new(btn.x, btn.y, btn.w, 1.0), p.bevel_light);
                    frame.rect(Rect::new(btn.x, btn.y, 1.0, btn.h), p.bevel_light);
                    frame.rect(
                        Rect::new(btn.x, btn.bottom() - 1.0, btn.w, 1.0),
                        p.bevel_dark,
                    );
                    frame.rect(
                        Rect::new(btn.right() - 1.0, btn.y, 1.0, btn.h),
                        p.bevel_dark,
                    );
                    let at = center(btn);
                    match kind {
                        WindowControl::Minimize => icons::minimize(frame, at, 8.0, p.text, btn),
                        WindowControl::Maximize => {
                            icons::maximize(frame, at, 8.0, false, p.text, btn)
                        }
                        WindowControl::Close => icons::close(frame, at, 7.0, p.text, btn),
                    }
                }
            }
        }
    }
    if app.layout.controls.w <= 0.0 {
        return;
    }
    if app.writing_workspace()
        && [
            app.layout.doc_actions,
            app.layout.terminal_button,
            app.layout.right_sidebar_button,
        ]
        .into_iter()
        .any(|r| {
            r.w > 0.0
                && r.h > 0.0
                && r.y < app.layout.controls.bottom()
                && r.right() < app.layout.controls.x
        })
    {
        let div_x = (app.layout.controls.x - 6.0).round();
        let div_y = (center(app.layout.controls).1 - 7.0).round();
        frame.rect(Rect::new(div_x, div_y, 1.0, 14.0), p.chrome_border());
    }
    let basis = crate::ui::text_basis(app.fonts.ui, app.metrics.ui);
    let window = app.layout.window;
    let maximized = app.window_maximized();
    let classic = p.window_controls == plinth_theme::WindowControlsStyle::Classic;
    let input: FrameInput<'static, ()> = app.ui_input();
    let (mx, my) = app.mouse();
    for (button, control) in app.window_control_rects() {
        let close = control == WindowControl::Close;
        let pressed = app.pointer.control_pressed == Some(control)
            && app.pointer.cursor_inside
            && button.contains(mx, my);
        let hover = if close {
            p.controls().window_close
        } else {
            p.controls().ghost.hover
        };
        draw_cpui_icon_button(
            frame,
            basis,
            button,
            window,
            input.with_pressed(pressed.then_some(&())),
            IconButtonStyle {
                pressed_bg: classic.then_some(p.sidebar_bg),
                hover: Some(hover),
                radius: if classic { 0.0 } else { p.control_radius },
                idle_color: if classic { p.text } else { p.text_muted },
            },
            move |frame, r, color, _| {
                const SIZE: f32 = 10.;
                let at = center(r);
                match control {
                    WindowControl::Minimize => icons::minimize(frame, at, SIZE, color, r),
                    WindowControl::Maximize => {
                        icons::maximize(frame, at, SIZE, maximized, color, r)
                    }
                    #[cfg(windows)]
                    WindowControl::Close => icons::window_close(frame, at, SIZE, color, r),
                    #[cfg(not(windows))]
                    WindowControl::Close => icons::close(frame, at, 9.0, color, r),
                }
            },
        );
        if classic {
            let (top_left, bot_right) = if pressed {
                (p.bevel_dark, p.bevel_light)
            } else {
                (p.bevel_light, p.bevel_dark)
            };
            frame.rect(Rect::new(button.x, button.y, button.w, 1.0), top_left);
            frame.rect(Rect::new(button.x, button.y, 1.0, button.h), top_left);
            frame.rect(
                Rect::new(button.x, button.bottom() - 1.0, button.w, 1.0),
                bot_right,
            );
            frame.rect(
                Rect::new(button.right() - 1.0, button.y, 1.0, button.h),
                bot_right,
            );
        }
    }
}

/// 标签的宽度和上面显示的文本：文件名；同名文件的标签在名称后加上级目录名以区分。
///
/// 文本放不下时按标签宽度截短。
struct TabLabel {
    /// 标签的宽度（逻辑像素）。
    width: f32,
    /// 截短后的文件名。
    name: String,
    /// 截短后的上级目录名；仅在存在同名标签、且标签里放得下时有值。
    folder: Option<String>,
}

/// 标签中除文本以外的部分的宽度（逻辑像素）：含文件图标（传统布局）与不带图标（写作布局）。
const TAB_CHROME: f32 = 10.0 + icons::FILE_WIDTH + 7.0 + 6.0 + 16.0 + 6.0;
const TAB_CHROME_COMPACT: f32 = 12.0 + 6.0 + 16.0 + 6.0;

/// 上级目录名最多占文本区宽度的比例，文件名优先显示。
const TAB_FOLDER_SHARE: f32 = 0.4;

/// 上级目录名截短后的最小宽度（逻辑像素）；文件名之后剩下的不够该宽度时不显示目录名。
const TAB_FOLDER_MIN: f32 = 24.0;

pub(in crate::view) use crate::view::controls::list::TAB_FADE;

/// 相邻标签之间竖线的高度（逻辑像素），在标签内垂直居中。
const TAB_DIVIDER: f32 = 15.0;

/// 标签顶边在顶栏内的下沉留白（逻辑像素）；当前标签底边贴齐顶栏下沿以接入编辑区。
const TAB_TOP_INSET: f32 = 5.0;

/// 计算每个标签的宽度和显示文本，顺序与文档列表一致。
///
/// 宽度贴合文本，介于 [`TAB_WIDTH_MIN`] 和 [`TAB_WIDTH_MAX`] 之间，取整到整像素，文本更长时
/// 截短；用鼠标关闭标签后，移到关掉的位置上的标签暂用锁定的宽度（见 `TabBar::width_lock`）。
fn tab_labels(app: &App, frame: &mut Frame<'_>) -> Vec<TabLabel> {
    let docs = app.editor.tabs();
    // 只有同名的标签需要标注上级目录：先数出各名字的标签数，名字唯一的标签不再与其余全部标签
    // 逐一比较（每帧都要计算，标签多时是标签数的平方）。
    let names: Vec<_> = docs.iter().map(|d| d.name()).collect();
    let mut counts: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for name in &names {
        let display = app.note_display_name(name.as_ref());
        *counts.entry(display).or_default() += 1;
    }

    let compact = app.writing_workspace() || !app.show_file_icons();
    names
        .iter()
        .enumerate()
        .map(|(index, title)| {
            let name: &str = app.note_display_name(title);
            let folder = (counts[name] > 1)
                .then(|| tab_folder(docs, index))
                .flatten();
            let has_icon = !compact;
            let chrome = if has_icon {
                TAB_CHROME
            } else {
                TAB_CHROME_COMPACT
            };

            let mut text = frame.measure(FontKind::Ui, app.fonts.ui, name);
            if let Some(folder) = &folder {
                text += 6.0 + frame.measure(FontKind::Ui, app.fonts.ui_small, folder);
            }
            let width = match app.tabs.width_lock {
                Some((locked, width)) if locked == index => width,
                _ => ((f64::from(chrome) + f64::from(text)).ceil() as f32)
                    .clamp(TAB_WIDTH_MIN, TAB_WIDTH_MAX),
            };
            let room = width - chrome;

            let Some(folder) = folder else {
                let shown = ellipsize(frame, name, app.fonts.ui, room).into_owned();
                return TabLabel {
                    width,
                    name: shown,
                    folder: None,
                };
            };

            // 目录名最多占文本区的 `TAB_FOLDER_SHARE`，剩下的给文件名；文件名截短后若有余量，
            // 目录名用满余量。
            let folder_w = frame
                .measure(FontKind::Ui, app.fonts.ui_small, &folder)
                .min(room * TAB_FOLDER_SHARE);
            let shown = ellipsize(frame, name, app.fonts.ui, room - 6.0 - folder_w).into_owned();
            let left = room - 6.0 - frame.measure(FontKind::Ui, app.fonts.ui, &shown);
            // 放得下完整目录名时直接显示（`src`、`api` 等短名比 `TAB_FOLDER_MIN` 还窄）；
            // 须截短时至少保留 `TAB_FOLDER_MIN`。
            let full = frame.measure(FontKind::Ui, app.fonts.ui_small, &folder);
            let folder = (left >= full.min(TAB_FOLDER_MIN))
                .then(|| ellipsize(frame, &folder, app.fonts.ui_small, left).into_owned());
            TabLabel {
                width,
                name: shown,
                folder,
            }
        })
        .collect()
}

/// 标签放不下时，新建按钮和最右端「⌄」之间的间距（逻辑像素）。
const TAB_LIST_GAP: f32 = 2.0;

/// 外层标签和路径栏共享窗口底面。水平分屏的下方窗格仍使用自己的底色。
fn bar_has_backdrop(app: &App) -> bool {
    let l = &app.layout;
    let outer = if l.card.w > 0. {
        l.top_bar.bottom() <= l.card.y
    } else {
        l.title_menu.height > 0. && l.top_bar.y == app.panes.area.y
    };
    outer && crate::view::backdrop::has_backdrop(app)
}

/// 绘制标签栏：当前标签与下方编辑区无缝连通，底部带柔和外翻反圆角；相邻未选中标签之间
/// 绘制一条竖线；有未保存修改的标签显示圆点，悬停时变成关闭按钮。
///
/// 放不下时可以横向滚动，被裁掉的一端渐隐，新建按钮和列出全部标签的「⌄」固定在右端。
/// 同时更新 `app.tabs` 中的几何信息和各标签的命中区域。
fn draw_tabs(app: &mut App, frame: &mut Frame<'_>) {
    let p = &app.palette.clone();
    if app.editor.tabs().is_empty() {
        if !bar_has_backdrop(app) {
            frame.rect(app.layout.top_bar, p.editor_bg);
        }
        app.tabs.new_tab = Rect::default();
        app.tabs.list = None;
        app.hits.tabs.clear();
        return;
    }
    if !app.tab_strip_shown() {
        draw_breadcrumb_bar(app, frame);
        return;
    }
    let area = app.layout.tabs;
    let card = app.layout.card.w > 0.0;
    let style = if app.writing_workspace() {
        app.effective_tab_style()
    } else {
        plinth_config::TabStyle::Joined
    };
    let top_bar_inside_card = card
        && app.layout.top_bar.y >= app.layout.card.y
        && app.layout.top_bar.bottom() <= app.layout.card.bottom();
    let inside_card = top_bar_inside_card && style == plinth_config::TabStyle::Pill;
    let (top, tab_h) = match style {
        plinth_config::TabStyle::Joined => {
            let inset = if card {
                JOINED_TAB_INSET
            } else {
                TAB_TOP_INSET
            };
            (area.y + inset, (area.h - inset).max(0.0))
        }
        plinth_config::TabStyle::Pill => {
            let h = PILL_TAB_H.min(area.h);
            let y = area.y + (area.h - h) * 0.5;
            (y, h)
        }
    };
    let button_y = top + (tab_h - BUTTON) / 2.0;

    app.step_tab_slides();
    app.note_opened_tabs();
    let strip_bg = if inside_card {
        p.editor_bg
    } else if !card {
        p.secondary_bg()
    } else {
        crate::view::workspace_sidebar_bg(app)
    };
    // 卡片外的磨砂底色已在 view::draw 中铺好。专注模式仅淡化其上的控件。
    if !bar_has_backdrop(app) && (inside_card || !card || !app.sidebar_vibrancy_active()) {
        frame.rect(app.layout.top_bar, strip_bg);
    }

    let mut labels = tab_labels(app, frame);
    // 刚打开的标签按长出来的程度算宽度：右边的标签、新建按钮跟着逐步让开
    // （`App::note_opened_tabs`）。
    let grow: Vec<f32> = app
        .editor
        .tabs()
        .iter()
        .map(|d| app.tab_grow(d.id))
        .collect();
    for (label, &g) in labels.iter_mut().zip(&grow) {
        if g < 1.0 {
            label.width *= g;
        }
    }
    // 第 `i` 个标签的左边缘相对第一个标签的偏移；最后一项是全部标签排开的总宽度。
    let offsets: Vec<f32> = std::iter::once(0.0)
        .chain(labels.iter().scan(0.0, |x, l| {
            *x += l.width + TAB_GAP;
            Some(*x)
        }))
        .collect();
    let content = offsets[labels.len()];
    let overflow = content + BUTTON > area.w;
    // 放不下时最右端显示「⌄」，点击后列出全部标签，使滚出可见范围的标签也能直接切换；
    // 新建按钮位于其左侧。
    let list = overflow.then(|| Rect::new(area.right() - BUTTON, button_y, BUTTON, BUTTON));
    let view = match list {
        Some(list) => Rect::new(
            area.x,
            area.y,
            (list.x - TAB_LIST_GAP - BUTTON - 6.0 - area.x).max(0.0),
            area.h,
        ),
        None => area,
    };
    // 新建按钮跟着最后一个标签走：关掉一个标签、右边的还在滑回来时，它和最后一个标签一起滑，
    // 不先跳到终点压在还没滑到的标签上；关掉的是最后一个时，跟着它收窄的右边往回走。
    let trailing = {
        let last = app
            .editor
            .tabs()
            .last()
            .map_or(0.0, |d| app.tab_slide(d.id));
        let ghosts = app.tabs.closing.iter().map(|g| {
            let shrink = g.width * (1.0 - g.clock.progress());
            g.left + shrink + TAB_GAP - content
        });
        ghosts.fold(last, f32::max).max(0.0)
    };
    let new_tab = if overflow {
        Rect::new(view.right() + 6.0, button_y, BUTTON, BUTTON)
    } else {
        Rect::new(area.x + content + trailing, button_y, BUTTON, BUTTON)
    };

    let tabs = &mut app.tabs;
    tabs.view = view;
    tabs.new_tab = new_tab;
    tabs.list = list;
    tabs.content = content;

    // 当前标签改变后，将该标签滚动到可见范围内，并在两侧留出渐隐区域的宽度。刚打开的标签在
    // 展开期间逐帧跟随其右边缘，展开完成后才记为已滚入，否则只有展开之初的窄条位于可见范围内。
    if let Some(active) = app.editor.active {
        let id = app.editor.documents[active].id;

        if tabs.revealed != Some(id) {
            let start = offsets[active];
            let end = start + labels[active].width;
            let margin = if overflow { TAB_FADE } else { 0.0 };

            if start - margin < tabs.scroll {
                tabs.scroll = start - margin;
            } else if end + margin > tabs.scroll + view.w {
                tabs.scroll = end + margin - view.w;
            }

            if grow[active] >= 1.0 {
                tabs.revealed = Some(id);
            }
        }
    }

    tabs.scroll = tabs.scroll.clamp(0.0, tabs.max_scroll());
    tabs.widths.clear();
    tabs.widths.extend(labels.iter().map(|l| l.width));
    // 绘制时滚动位置取整到物理像素：触控板滚动产生小数位移，文字按不同的亚像素位置光栅化时
    // 会逐帧变化，表现为闪烁和模糊。
    let scroll = (tabs.scroll * frame.scale()).round() / frame.scale();
    let max_scroll = app.tabs.max_scroll();
    let dragged = app.dragged_tab();
    // 每帧重新生成命中区域，并复用上一帧的 `hits` 内存。
    let mut hits = std::mem::take(&mut app.hits.tabs);
    hits.clear();
    let mut x = view.x - scroll;
    let mut lifted = None;
    let mut active_draw = None;
    let flare_clip = tab_strip_flare_clip(app, view, list, overflow, (scroll, max_scroll));
    let strip = TabStrip {
        colors: p.tabs_on(strip_bg),
        flare_clip,
        style,
        bg: strip_bg,
    };
    // 当前、悬停和拖动中的标签有自己的底色，两侧不绘制竖线；拖动中的标签离开了原位，原位两侧的
    // 竖线也不绘制。
    let hovered = app.shell_pointer_in(view).and_then(|(px, py)| {
        // 拖动标签时其他标签不显示悬停底色，只保留让位滑动。
        if dragged.is_some() || py < top || py >= top + tab_h {
            return None;
        }
        let mut cursor = view.x - scroll;
        labels.iter().enumerate().find_map(|(i, label)| {
            let slot = cursor;
            cursor += label.width + TAB_GAP;
            let left = slot + app.tab_slide(app.editor.documents[i].id);
            (px >= left && px < left + label.width).then_some(i)
        })
    });
    let plain = |index: usize| {
        Some(index) != app.editor.active
            && Some(index) != hovered
            && dragged.is_none_or(|(id, _)| id != app.editor.documents[index].id)
    };

    // 刚关闭的标签先绘制：内容在原宽度内淡出，宽度在淡出结束后才收起，收起途中不显示内容。
    draw_closing_tab_ghosts(app, frame, &strip, (view, top, tab_h, scroll));

    for (index, (doc, label)) in app.editor.tabs().iter().zip(&labels).enumerate() {
        let slot = x;
        x += label.width + TAB_GAP;

        // 被拖动的标签跟随鼠标，最后绘制，压在其他标签之上；其他标签刚让位时仍在滑动动画中。
        let left = match dragged {
            Some((id, left)) if id == doc.id => {
                lifted = Some((index, view.x - scroll + left));
                continue;
            }
            _ => slot + app.tab_slide(doc.id),
        };
        let tab = Rect::new(left, top, label.width, tab_h);
        if tab.right() < view.x || tab.x > view.right() {
            continue;
        }

        // 竖线跟随右侧标签绘制在其左边的间距正中，让位动画中随标签一起滑动。
        if index > 0 && plain(index) && plain(index - 1) {
            let line = Rect::new(
                left - TAB_GAP / 2.0 - 0.5,
                top + (tab_h - TAB_DIVIDER) / 2.0,
                1.0,
                TAB_DIVIDER,
            );
            frame.rect_clipped(line, p.tab_strip_divider(), 0.0, view);
        }

        if Some(index) == app.editor.active {
            active_draw = Some((index, tab, grow[index]));
            continue;
        }

        let g = grow[index];
        hits.push(draw_strip_tab(
            app,
            frame,
            index,
            (tab, view),
            g,
            label,
            &strip,
        ));
    }

    if !overflow && !labels.is_empty() && plain(labels.len() - 1) && !app.writing_workspace() {
        let trailing_div_x = view.x - scroll + content + trailing - TAB_GAP / 2.0 - 0.5;
        frame.rect_clipped(
            Rect::new(
                trailing_div_x,
                top + (tab_h - TAB_DIVIDER) / 2.0,
                1.0,
                TAB_DIVIDER,
            ),
            p.tab_strip_divider(),
            0.0,
            area,
        );
    }

    if let Some((index, tab, g)) = active_draw {
        let label = &labels[index];
        hits.push(draw_strip_tab(
            app,
            frame,
            index,
            (tab, view),
            g,
            label,
            &strip,
        ));
    }

    hits.sort_by_key(|h| h.index);

    if let Some((index, left)) = lifted {
        let tab = Rect::new(left, top, labels[index].width, tab_h);
        hits.push(draw_lifted_tab(
            app,
            frame,
            &strip,
            index,
            &labels[index],
            (tab, view),
        ));
    }

    draw_tab_strip_fades_and_buttons(
        app,
        frame,
        (view, new_tab, list),
        (scroll, max_scroll),
        strip_bg,
    );
    app.hits.tabs = hits;
}

fn tab_strip_flare_clip(
    app: &App,
    view: Rect,
    list: Option<Rect>,
    overflow: bool,
    (scroll, max_scroll): (f32, f32),
) -> Rect {
    let left_pad = (TAB_FLARE_RADIUS - scroll).clamp(0.0, (view.x - app.layout.top_bar.x).max(0.0));
    let right_limit = list
        .map(|l| (l.x - TAB_LIST_GAP - BUTTON - 6.0).max(view.right()))
        .unwrap_or_else(|| app.layout.top_bar.right());
    let right_pad = if overflow {
        (TAB_FLARE_RADIUS - (max_scroll - scroll)).clamp(0.0, (right_limit - view.right()).max(0.0))
    } else {
        TAB_FLARE_RADIUS.min((app.layout.top_bar.right() - view.right()).max(0.0))
    };
    Rect::new(
        view.x - left_pad,
        view.y,
        view.w + left_pad + right_pad,
        view.h,
    )
    .intersect(app.layout.top_bar)
}

fn draw_closing_tab_ghosts(
    app: &App,
    frame: &mut Frame<'_>,
    strip: &TabStrip<'_>,
    (view, top, tab_h, scroll): (Rect, f32, f32, f32),
) {
    let p = &app.palette;
    for ghost in &app.tabs.closing {
        let opacity = ghost.fade.fade_out();
        if opacity <= 0.0 {
            continue;
        }
        let tab = Rect::new(view.x - scroll + ghost.left, top, ghost.width, tab_h);
        let clip = tab.intersect(view);
        frame.with_opacity(opacity, |frame| {
            if ghost.active {
                match strip.style {
                    plinth_config::TabStyle::Joined => {
                        let full = Rect::new(tab.x, tab.y, ghost.width, tab.h);
                        draw_connected_tab_fill(
                            frame,
                            full,
                            p.editor_bg,
                            p.chrome_border(),
                            clip,
                            strip.flare_clip,
                            p.tab_radius,
                        );
                    }
                    plinth_config::TabStyle::Pill => {
                        frame.rect_clipped(
                            tab,
                            strip.colors.selected.background,
                            p.pill_tab_radius,
                            clip,
                        );
                    }
                }
            }
            let icon = (tab.x + 10.0, icon_center_y(app, tab, app.fonts.ui));
            let text_x = if app.writing_workspace() || !app.show_file_icons() {
                tab.x + 12.0
            } else {
                draw_file_icon(frame, app, icon, &ghost.icon, clip) + 7.0
            };
            let color = strip.colors.resolve(ghost.active, false).foreground;
            ui_text(frame, app, text_x, tab, &ghost.name, color, clip);
        });
    }
}

fn draw_lifted_tab(
    app: &App,
    frame: &mut Frame<'_>,
    strip: &TabStrip<'_>,
    index: usize,
    label: &TabLabel,
    (tab, view): (Rect, Rect),
) -> TabHit {
    let p = &app.palette;
    let area = app.layout.tabs;
    // 连体标签的底边与编辑区相接，拖动时阴影不能越过这条接缝。
    let (lift_radius, shadow_spec, shadow_clip) = match strip.style {
        plinth_config::TabStyle::Joined => {
            let mut spec = p.shadow_spec(ShadowLevel::Lift);
            spec.offset_y = 1.5;
            (
                p.tab_radius,
                spec,
                Rect::new(area.x - 12.0, area.y, area.w + 24.0, area.h)
                    .intersect(app.layout.window),
            )
        }
        plinth_config::TabStyle::Pill => {
            let top = (area.y - 2.0).max(app.layout.window.y);
            let bottom = (area.bottom() + 10.0).min(app.layout.window.bottom());
            (
                p.pill_tab_radius,
                p.shadow_spec(ShadowLevel::Lift),
                Rect::new(area.x - 12.0, top, area.w + 24.0, (bottom - top).max(0.0))
                    .intersect(app.layout.window),
            )
        }
    };
    let covered = frame.covered(tab, lift_radius);
    frame.within(shadow_clip, |frame| {
        paint_shadow(frame, tab, lift_radius, shadow_spec, Some(covered));
    });
    draw_tab(app, frame, index, (tab, view), label, strip, true)
}

fn draw_tab_strip_fades_and_buttons(
    app: &App,
    frame: &mut Frame<'_>,
    (view, new_tab, list): (Rect, Rect, Option<Rect>),
    (scroll, max_scroll): (f32, f32),
    strip_bg: Color,
) {
    let p = &app.palette;
    let area = app.layout.tabs;
    let fade_h = Rect::new(view.x, area.y, TAB_FADE, area.h);

    // 渐隐的强度随离两端的距离在 `TAB_FADE` 内线性变化，滚到两端附近时不突然出现或消失。
    let left = (scroll / TAB_FADE).min(1.0);
    if left > 0.0 {
        frame.with_opacity(left, |frame| fade(frame, fade_h, strip_bg, true));
    }

    let rest = ((max_scroll - scroll) / TAB_FADE).min(1.0);
    if rest > 0.0 {
        let right = Rect::new(view.right() - TAB_FADE, area.y, TAB_FADE, area.h);
        frame.with_opacity(rest, |frame| fade(frame, right, strip_bg, false));
    }

    let basis = crate::ui::text_basis(app.fonts.ui, app.metrics.ui);
    draw_cpui_icon_button(
        frame,
        basis,
        new_tab,
        area,
        app.shell_ui_input_in(area),
        IconButtonStyle {
            pressed_bg: None,
            hover: Some(p.controls().ghost.hover),
            radius: RADIUS_ROW,
            idle_color: p.chrome_icon(),
        },
        move |frame, r, color, c| {
            icons::plus(frame, center(r), 9.0, color, c);
        },
    );
    if let Some(list) = list {
        // 菜单打开时按钮显示为按下状态。
        let open = app.overlays.menu_button == Some(MenuButton::TabList);
        let idle = if open { p.text } else { p.chrome_icon() };
        draw_cpui_icon_button(
            frame,
            basis,
            list,
            area,
            app.shell_ui_input_in(area),
            IconButtonStyle {
                pressed_bg: open.then_some(p.sidebar_selected()),
                hover: Some(p.controls().ghost.hover),
                radius: p.control_radius,
                idle_color: idle,
            },
            move |frame, r, color, c| {
                icons::chevron(frame, center(r), 8.0, icons::Direction::Down, color, c);
            },
        );
    }
}

/// 绘制顶栏右端的终端面板开关按钮（`Layout::terminal_button`）：开启终端模块时显示，
/// 开关模块时随按钮宽度淡入淡出；面板收着且后台有命令结束时右上角显示圆点。
pub(in crate::view) fn draw_terminal_button(app: &App, frame: &mut Frame<'_>) {
    let button = app.layout.terminal_button;
    if button.w <= 0.0 {
        return;
    }
    let p = &app.palette;
    let enabled = app.terminal_enabled();
    let opacity =
        app.motion.module_fx.terminal.opacity(enabled) * app.terminal_button_hover_opacity();
    if opacity <= 0.005 {
        return;
    }
    let dim = if app.focus_chrome_dimmed() { 0.18 } else { 1.0 };
    let open = app.terminal.open;
    let pressed = enabled && open;
    let basis = crate::ui::text_basis(app.fonts.ui, app.metrics.ui);
    let input = if enabled {
        app.shell_ui_input_in(app.layout.window)
    } else {
        disabled_input()
    };
    let clip = button.intersect(app.layout.window);
    frame.with_opacity(opacity * dim, |frame| {
        draw_cpui_icon_button(
            frame,
            basis,
            button,
            clip,
            input,
            IconButtonStyle {
                pressed_bg: pressed.then_some(p.sidebar_selected()),
                hover: enabled.then_some(p.controls().ghost.hover),
                radius: p.control_radius,
                idle_color: if open { p.text } else { p.text_muted },
            },
            move |frame, r, color, c| {
                icons::with_emphasized(open, || {
                    icons::terminal(frame, center(r), color, c);
                });
            },
        );
        let unseen = app.terminal.tabs.iter().filter_map(|t| t.unseen);
        if !open && let Some(failed) = unseen.reduce(|a, b| a || b) {
            let dot = if failed { p.error } else { p.accent };
            let at = Rect::new(button.right() - 7.0, button.y + 3.0, 5.0, 5.0);
            frame.rect_clipped(at, dot, 2.5, clip);
        }
    });
}

/// 绘制标签栏右端的「在浏览器中打开」按钮（`Layout::browser`）：出现、消失时随按钮宽度淡入
/// 淡出并缩放，同预览切换。
fn draw_browser_button(app: &App, frame: &mut Frame<'_>) {
    let button = app.layout.browser;
    if button.w <= 0.0 {
        return;
    }
    let p = &app.palette;
    let present = app.browser_page().is_some();
    let share = app.motion.module_fx.browser.share(present);
    let opacity = app.motion.module_fx.browser.opacity(present);
    let basis = crate::ui::text_basis(app.fonts.ui, app.metrics.ui);
    let input = if present {
        app.shell_ui_input_in(app.layout.top_bar)
    } else {
        disabled_input()
    };
    // 底色与图标一同淡入淡出，宽度变化途中不显示随按钮移动的底色。
    frame.with_opacity(opacity, |frame| {
        draw_cpui_icon_button(
            frame,
            basis,
            button,
            app.layout.top_bar,
            input,
            IconButtonStyle {
                pressed_bg: None,
                hover: present.then_some(p.controls().ghost.hover),
                radius: p.control_radius,
                idle_color: p.text_muted,
            },
            move |frame, r, color, c| {
                icons::globe(frame, center(r), 0.6 + 0.4 * share, color, c);
            },
        );
    });
}

/// 绘制标签栏右端的「源代码 / 分栏 / 预览」三段切换，当前模式的按钮显示按下底色和正文色图标。
///
/// 在可预览与不可预览的文件之间切换时（`App::track_modules`），按钮按比例收窄或展开
/// （`Layout::preview`），图标随之淡入淡出并缩放，只绘制在按钮内；收窄途中按下状态沿用
/// 最后一帧的模式，且不响应点击。
fn draw_preview_button(app: &App, frame: &mut Frame<'_>) {
    use plinth_editor::PreviewMode::*;
    let group = app.layout.preview;
    let present = app.preview_switch_available();
    let Some(current) = app.motion.module_fx.preview_mode.filter(|_| group.w > 0.0) else {
        return;
    };
    let p = &app.palette;
    let basis = crate::ui::text_basis(app.fonts.ui, app.metrics.ui);
    let share = app.motion.module_fx.preview.share(present);
    let opacity = app.motion.module_fx.preview.opacity(present);
    let segments = crate::layout::preview_segments(group);
    let under = p.editor_bg;
    let modes = [Source, Split, Preview];
    let style = crate::ui::widgets::SegmentStyle::new(p.cpui_theme(), under);
    let fade = app.editor.active().and_then(|doc| {
        app.motion
            .fade(crate::app::animation::SegmentGroup::Preview(doc.id))
    });
    let input = if present {
        app.shell_ui_input_in(app.layout.top_bar)
    } else {
        disabled_input()
    };
    // 分段底槽、选中凸起段与图标一同淡入淡出，风格与侧栏视图切换控件一致。
    frame.with_opacity(opacity, |frame| {
        let bar_clip = app.layout.top_bar;
        style.paint_track(frame, group, bar_clip);
        for (mode, button) in modes.into_iter().zip(segments) {
            let on = current == mode;
            let strength =
                crate::ui::widgets::SegmentFade::opacity(fade, current as usize, mode as usize);
            style.paint_slot(frame, button, strength, bar_clip.intersect(group));
            let k = 0.93 * (0.6 + 0.4 * share);
            draw_cpui_icon_button(
                frame,
                basis,
                button,
                bar_clip,
                input,
                IconButtonStyle {
                    pressed_bg: None,
                    hover: (present && !on).then_some(plinth_theme::ColorPair {
                        background: p.text.alpha(0.),
                        foreground: p.text,
                    }),
                    radius: p.control_radius,
                    idle_color: style.ink(strength, false),
                },
                move |frame, r, color, c| {
                    icons::with_emphasized(on, || match mode {
                        Source => icons::code_scaled(frame, center(r), k, color, c),
                        Split => icons::split_scaled(frame, center(r), k, color, c),
                        Preview => icons::eye(frame, center(r), k, color, c),
                    });
                },
            );
        }
    });
}

struct TabStrip<'a> {
    colors: &'a plinth_theme::ItemColors,
    flare_clip: Rect,
    style: plinth_config::TabStyle,
    bg: Color,
}

fn draw_strip_tab(
    app: &App,
    frame: &mut Frame<'_>,
    index: usize,
    (tab, view): (Rect, Rect),
    grow: f32,
    label: &TabLabel,
    strip: &TabStrip<'_>,
) -> TabHit {
    if grow < 1.0 {
        let clip = Rect::new(tab.x, view.y, tab.w, view.h).intersect(view);
        let full = Rect::new(tab.x, tab.y, tab.w / grow.max(0.01), tab.h);
        let mut out = None;
        frame.with_opacity(reveal(grow), |frame| {
            let mut hit = draw_tab(app, frame, index, (full, clip), label, strip, false);
            hit.tab = tab;
            out = Some(hit);
        });
        out.expect("with_opacity runs closure once")
    } else {
        draw_tab(app, frame, index, (tab, view), label, strip, false)
    }
}

/// 绘制第 `index` 个标签（占据 `tab` 矩形，裁剪到 `view`），返回其命中区域。
fn draw_tab(
    app: &App,
    frame: &mut Frame<'_>,
    index: usize,
    (tab, view): (Rect, Rect),
    label: &TabLabel,
    strip: &TabStrip<'_>,
    lifted: bool,
) -> TabHit {
    let p = &app.palette;
    let doc = &app.editor.documents[index];
    let active = app.editor.active == Some(index);
    // 拖动标签时只有被拖的标签保持悬停外观，其余标签不随指针亮起。
    let hovered =
        app.shell_hovered(tab, view) && app.dragged_tab().is_none_or(|(id, _)| id == doc.id);
    // 多选里不是当前的标签：用圆角胶囊浅标底色，文字用当前标签的颜色。
    let marked = !active && app.tabs_multi_selected() && app.tab_selection().contains(&doc.id);
    // 不在前台的窗格的当前标签：同样与下方编辑区连通，只用较淡的标题区分焦点的窗格。
    let behind = active && app.panes.drawing_background;
    let style = strip.style;
    let joined = style == plinth_config::TabStyle::Joined;
    let soft = if joined {
        let flush_left = if app.layout.card.w > 0.0 {
            (tab.x - app.layout.card.x).abs() <= 1.0
        } else {
            (tab.x - app.layout.top_bar.x).abs() <= 1.0
        };
        let x_inset = if flush_left { 2.0 } else { 0.0 };
        Rect::new(
            tab.x + x_inset,
            tab.y + 1.0,
            (tab.w - x_inset).max(0.0),
            (tab.h - 5.0).max(0.0),
        )
    } else {
        tab
    };

    let tab_radius = if joined {
        p.tab_radius
    } else {
        p.pill_tab_radius
    };

    if active {
        match style {
            plinth_config::TabStyle::Joined => {
                let border = if app.layout.card.w > 0.0 && app.layout.card_radius > 0.25 {
                    Color::hex(0).alpha(0.0)
                } else {
                    p.chrome_border()
                };
                draw_connected_tab_fill(
                    frame,
                    tab,
                    p.editor_bg,
                    border,
                    view,
                    strip.flare_clip,
                    p.tab_radius,
                );
            }
            plinth_config::TabStyle::Pill => {
                let selected = strip.colors.selected.background;
                let fill = if behind {
                    selected.alpha(selected.a * 0.65)
                } else {
                    selected
                };
                let fill = if lifted {
                    plinth_cpui::widgets::Theme::over(strip.bg, fill)
                } else {
                    fill
                };
                frame.rect_clipped(tab, fill, p.pill_tab_radius, view);
            }
        }
    } else if marked {
        let selected = strip.colors.selected.background;
        let fill = selected.alpha(selected.a * 0.65);
        let fill = if lifted {
            plinth_cpui::widgets::Theme::over(strip.bg, fill)
        } else {
            fill
        };
        frame.rect_clipped(soft, fill, tab_radius, view);
    } else if hovered {
        let fill = if lifted {
            plinth_cpui::widgets::Theme::over(strip.bg, strip.colors.hover.background)
        } else {
            strip.colors.hover.background
        };
        frame.rect_clipped(soft, fill, tab_radius, view);
    } else if lifted {
        frame.rect_clipped(soft, strip.bg, tab_radius, view);
    }

    // 图标按 `tab_icon_name` 取；主页标签与写作工作区中的普通文档标签省略前置图标。
    let icon = (tab.x + 10.0, icon_center_y(app, tab, app.fonts.ui));
    let cx = if app.writing_workspace() || !app.show_file_icons() {
        tab.x + 12.0
    } else if doc.reading == Some(plinth_editor::Reading::NewTab) {
        icons::with_emphasized(active, || {
            icons::new_file(
                frame,
                (icon.0 + 1.0, icon.1 - 7.5),
                if active && !behind {
                    p.text_muted
                } else {
                    p.text_dim
                },
                view,
            );
        });
        icon.0 + icons::FILE_WIDTH + 7.0
    } else {
        icons::with_emphasized(active, || {
            draw_file_icon(frame, app, icon, &tab_icon_name(doc), view) + 7.0
        })
    };
    let deleted = doc.is_deleted_on_disk();
    let color = if deleted {
        p.warning
    } else if active && joined && !behind {
        p.controls().ghost.normal.foreground
    } else {
        strip
            .colors
            .resolve((active && !behind) || marked, hovered && !active)
            .foreground
    };
    // 预览标签（见 `App::preview_index`）的名称倾斜，与普通标签区分；写作当前标签加中等字重。
    let text_right = if app.preview_index() == Some(index) {
        ui_text_italic(frame, app, cx, tab, &label.name, color, view)
    } else if app.writing_workspace() && active && !behind {
        let medium = plinth_render::Faux {
            bold: false,
            italic: false,
            weight: Some(500),
        };
        let base = ui_baseline(app, tab, app.fonts.ui);
        frame.text_faux(
            FontKind::Ui,
            medium,
            app.fonts.ui,
            cx,
            base,
            &label.name,
            color,
            view,
        )
    } else {
        ui_text(frame, app, cx, tab, &label.name, color, view)
    };
    if deleted && text_right > cx {
        let strike_y = (tab.y + tab.h * 0.5).round();
        frame.rect_clipped(
            Rect::new(cx, strike_y, text_right - cx, 1.0),
            color.alpha(0.75),
            0.0,
            view,
        );
    }
    let cx = text_right;

    if let Some(folder) = &label.folder {
        ui_text_small(frame, app, cx + 6.0, tab, folder, p.text_dim, view);
    }

    let action = if active && joined {
        p.controls().ghost.hover
    } else if active || marked {
        strip.colors.selected_action
    } else {
        strip.colors.hover_action
    };
    let close = tab_close(tab);
    let basis = crate::ui::text_basis(app.fonts.ui, app.metrics.ui);
    if doc.is_dirty() && !hovered {
        let dot_color = modified_dot_color(app, doc);
        let dot = Rect::new(close.x + 5.0, close.y + 5.0, 6.0, 6.0);
        frame.rect_clipped(dot, dot_color, 3.0, view);
    } else if doc.is_pinned() {
        let pin_idle = if active && !behind {
            p.accent
        } else {
            p.text_muted
        };
        let (mx, my) = app.mouse();
        let pressed = app.pointer.armed_press
            == Some(crate::app::input::ArmedPress::UnpinTab(doc.id))
            && app.pointer.cursor_inside
            && close.contains(mx, my);
        draw_cpui_icon_button(
            frame,
            basis,
            close,
            view,
            app.shell_ui_input_in(view)
                .with_pressed(pressed.then_some(&())),
            IconButtonStyle {
                pressed_bg: None,
                hover: Some(action),
                radius: close.h / 2.0,
                idle_color: pin_idle,
            },
            |frame, r, color, c| {
                icons::with_emphasized(true, || {
                    icons::ui(frame, icons::UiIcon::Pin, center(r), 11.0, color, c);
                });
            },
        );
    } else if !app.writing_workspace() || active || hovered {
        let idle = if active || hovered {
            color
        } else {
            p.chrome_icon().alpha(0.65)
        };
        let (mx, my) = app.mouse();
        let pressed = app.pointer.close_pressed == Some(doc.id)
            && app.pointer.cursor_inside
            && close.contains(mx, my);
        draw_cpui_icon_button(
            frame,
            basis,
            close,
            view,
            app.shell_ui_input_in(view)
                .with_pressed(pressed.then_some(&())),
            IconButtonStyle {
                pressed_bg: None,
                hover: Some(action),
                radius: close.h / 2.0,
                idle_color: idle,
            },
            |frame, r, color, c| {
                icons::close(frame, center(r), 6.5, color, c);
            },
        );
    }

    TabHit { index, tab, close }
}

/// 胶囊样式中每个标签的高度（逻辑像素），在 `38 px` 卡片内顶栏中形成对称的 `6 px` 上下左右留白。
const PILL_TAB_H: f32 = TAB_HEIGHT;

/// 绘制与下方编辑区无缝连通的标签底形：顶部两角圆润，底边贴齐编辑区上沿并向左右外翻出反圆角，
/// 并沿外沿纸面外侧绘制极淡 `1 px` 轮廓线，保持内部底色纯净无侵入。
pub(in crate::view) fn draw_connected_tab_fill(
    frame: &mut Frame<'_>,
    tab: Rect,
    fill: Color,
    border: Color,
    clip: Rect,
    flare_clip: Rect,
    top_radius: f32,
) {
    frame.rect_corners(tab, fill, [top_radius, top_radius, 0.0, 0.0], clip);
    let r = TAB_FLARE_RADIUS.min(tab.h * 0.5).min(tab.w * 0.5);
    let flush_left = tab.x - flare_clip.x < 1.0;
    if r > 0.5 {
        let left_clip = if flush_left {
            Rect::default()
        } else {
            Rect::new(tab.x - r, tab.bottom() - r, r, r).intersect(flare_clip)
        };
        if left_clip.w > 0.0 && left_clip.h > 0.0 {
            let left_box = Rect::new(tab.x - 2.0 * r, tab.bottom() - 2.0 * r, 2.0 * r, 2.0 * r);
            frame.within(left_clip, |frame| frame.round_corners(left_box, r, fill));
            let stroke_clip = Rect::new(
                (left_clip.x - 1.0).max(0.0),
                (left_clip.y - 1.0).max(0.0),
                left_clip.w + 1.5,
                left_clip.h + 1.0,
            )
            .intersect(flare_clip);
            frame.stroke(
                &[Stroke::Arc(
                    tab.x - r,
                    tab.bottom() - r,
                    (r - 0.5).max(0.5),
                    0.0,
                    FRAC_PI_2,
                )],
                1.0,
                border,
                stroke_clip,
            );
        }
        let right_clip = Rect::new(tab.right(), tab.bottom() - r, r, r).intersect(flare_clip);
        if right_clip.w > 0.0 && right_clip.h > 0.0 {
            let right_box = Rect::new(tab.right(), tab.bottom() - 2.0 * r, 2.0 * r, 2.0 * r);
            frame.within(right_clip, |frame| frame.round_corners(right_box, r, fill));
            let stroke_clip = Rect::new(
                (right_clip.x - 0.5).max(0.0),
                (right_clip.y - 1.0).max(0.0),
                right_clip.w + 1.5,
                right_clip.h + 1.0,
            )
            .intersect(flare_clip);
            frame.stroke(
                &[Stroke::Arc(
                    tab.right() + r,
                    tab.bottom() - r,
                    (r - 0.5).max(0.5),
                    FRAC_PI_2,
                    PI,
                )],
                1.0,
                border,
                stroke_clip,
            );
        }
    }

    let top_r = top_radius.min(tab.w * 0.5).min(tab.h * 0.5);
    let right_side_bottom = (tab.bottom() - r).max(tab.y + top_r);
    let left_side_bottom = if flush_left {
        tab.bottom()
    } else {
        right_side_bottom
    };
    if tab.w > 2.0 * top_r && top_r > 0.5 {
        let outline_clip = Rect::new(
            (clip.x - 1.0).max(0.0),
            (clip.y - 1.0).max(0.0),
            clip.w + 2.0,
            clip.h + 1.0,
        );
        let shapes = [
            Stroke::Line(tab.x - 0.5, left_side_bottom, tab.x - 0.5, tab.y + top_r),
            Stroke::Arc(tab.x + top_r, tab.y + top_r, top_r + 0.5, -PI, -FRAC_PI_2),
            Stroke::Line(tab.x + top_r, tab.y - 0.5, tab.right() - top_r, tab.y - 0.5),
            Stroke::Arc(
                tab.right() - top_r,
                tab.y + top_r,
                top_r + 0.5,
                -FRAC_PI_2,
                0.0,
            ),
            Stroke::Line(
                tab.right() + 0.5,
                tab.y + top_r,
                tab.right() + 0.5,
                right_side_bottom,
            ),
        ];
        frame.stroke(&shapes, 1.0, border, outline_clip);
    }
}

/// 标签的底（编辑区和终端面板的标签共用），都不带边：当前的是一块实底，颜色由主题定，带一点
/// 强调色；悬停只铺浅色。
///
#[derive(Clone, Copy)]
pub(in crate::view) struct TabFillState {
    pub active: bool,
    pub hovered: bool,
}

#[derive(Clone, Copy)]
pub(in crate::view) struct TabCloseState {
    pub active: bool,
    pub hovered: bool,
    pub pressed: bool,
}

/// 选中与悬停的区分依靠实底与浅色，而非两种相近的灰色。
pub(in crate::view) fn draw_tab_fill(
    frame: &mut Frame<'_>,
    p: &Palette,
    tab: Rect,
    state: TabFillState,
    clip: Rect,
) {
    let TabFillState { active, hovered } = state;
    if active {
        frame.rect_clipped(tab, p.tab_fill, p.tab_radius, clip);
    } else if hovered {
        frame.rect_clipped(tab, p.controls().tab.hover.background, p.tab_radius, clip);
    }
}

/// 标签的关闭按钮：固定在标签右端，所有标签的关闭按钮位置一致。
pub(in crate::view) fn tab_close(tab: Rect) -> Rect {
    let y = tab.y + (tab.h - 16.0) / 2.0;
    Rect::new(tab.right() - 6.0 - 16.0, y, 16.0, 16.0)
}

/// 绘制关闭按钮；鼠标悬停在按钮上时垫一个圆底。
///
/// 按钮的圆形直径为 16 逻辑像素，比其他按钮小，与标签的胶囊形状协调。
pub(in crate::view) fn draw_tab_close(
    frame: &mut Frame<'_>,
    p: &Palette,
    close: Rect,
    state: TabCloseState,
    clip: Rect,
) {
    let TabCloseState {
        active,
        hovered: on,
        pressed,
    } = state;
    let tabs = &p.controls().tab;
    let action = if active {
        tabs.selected_action
    } else {
        tabs.hover_action
    };
    if on {
        let bg = if pressed {
            action
                .background
                .alpha((action.background.a * 1.5).min(1.0))
        } else {
            action.background
        };
        frame.rect_clipped(close, bg, close.h / 2.0, clip);
    }
    let color = if on {
        action.foreground
    } else {
        tabs.resolve(active, true).foreground
    };
    icons::close(frame, center(close), 6.5, color, clip);
}

/// 单文档模式下在顶栏左侧绘制路径面包屑，紧邻末尾保留 `+` 新建标签按钮，
/// 点击或打开第二个文档后自动展开为完整标签栏。
fn draw_breadcrumb_bar(app: &mut App, frame: &mut Frame<'_>) {
    let p = &app.palette.clone();
    if !bar_has_backdrop(app) {
        if app.layout.card.w > 0.0 && app.layout.top_bar.bottom() <= app.layout.card.y {
            if !app.sidebar_vibrancy_active() {
                frame.rect(app.layout.top_bar, crate::view::workspace_sidebar_bg(app));
            }
        } else {
            frame.rect(app.layout.top_bar, p.editor_bg);
        }
    }
    app.tabs.list = None;
    app.hits.tabs.clear();

    let area = app.layout.tabs;
    let tab_h = area.h;
    let button_y = area.y + (area.h - BUTTON) * 0.5;
    if area.w <= BUTTON + 8.0 {
        app.tabs.new_tab = Rect::default();
        return;
    }

    let show_history = app.layout.title_menu.height == 0.0
        && app.writing_workspace()
        && app
            .editor
            .active()
            .is_some_and(|d| d.reading.is_none() && d.diff.is_none())
        && (area.w >= BUTTON * 3.0 + 40.0 || app.closed_header_tools_auto_hide());
    let front = !app.panes.drawing_background;
    let text_x = if show_history {
        let hist_share = app.closed_header_tools_share();
        let hist_opacity = app.closed_header_tools_opacity();
        if hist_opacity > 0.005 {
            let hist_hits = if hist_opacity < 0.999 {
                frame.with_opacity(hist_opacity, |frame| {
                    draw_history_buttons(app, frame, area, area.x + 4.0, front)
                })
            } else {
                draw_history_buttons(app, frame, area, area.x + 4.0, front)
            };
            if front {
                app.hits.top_bar = hist_hits;
            }
        } else if front {
            app.hits.top_bar.clear();
        }
        if front && hist_share < 0.05 {
            app.hits.top_bar.clear();
        }
        area.x + 6.0 + 56.0 * hist_share
    } else {
        if front {
            app.hits.top_bar.clear();
        }
        area.x + 6.0
    };

    let segments = writing_breadcrumb_items(app);
    let max_text_right = (area.right() - BUTTON - 8.0).max(text_x + 8.0);
    let row = Rect::new(text_x, area.y, (max_text_right - text_x).max(0.0), tab_h);
    let mut crumb_hits = plinth_cpui::HitMap::new();
    let x = draw_nav_breadcrumbs(
        app,
        frame,
        row,
        &segments,
        BreadcrumbStyle {
            sep_w: 14.0,
            last_color: p.text_muted,
            other_color: p.text_dim,
            show_dirty: true,
        },
        &mut crumb_hits,
    );
    if front {
        app.hits.crumbs = crumb_hits;
    }

    let plus_x = (x + 8.0).min(area.right() - BUTTON).max(area.x);
    let new_tab = Rect::new(plus_x, button_y, BUTTON, BUTTON);
    app.tabs.new_tab = new_tab;
    let basis = crate::ui::text_basis(app.fonts.ui, app.metrics.ui);
    draw_cpui_icon_button(
        frame,
        basis,
        new_tab,
        area,
        app.shell_ui_input_in(area),
        IconButtonStyle {
            pressed_bg: None,
            hover: Some(p.controls().ghost.hover),
            radius: RADIUS_ROW,
            idle_color: p.chrome_icon().alpha(p.chrome_icon().a * 0.68),
        },
        move |frame, r, color, c| {
            icons::plus(frame, center(r), 9.0, color, c);
        },
    );
}

pub(in crate::view) fn writing_breadcrumb_items(app: &App) -> Vec<NavCrumb> {
    let Some(doc) = app.editor.active() else {
        return Vec::new();
    };
    let label = match doc.reading {
        Some(plinth_editor::Reading::NewTab) => doc.name().into_owned(),
        _ => app.note_display_name(&doc.name()).to_owned(),
    };
    vec![NavCrumb {
        label,
        crumb_index: None,
    }]
}
