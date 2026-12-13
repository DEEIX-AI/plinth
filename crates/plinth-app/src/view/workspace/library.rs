//! 笔记库主页：侧栏入口、目录导航以及卡片网格 / 紧凑列表切换视图。

use std::path::Path;

use plinth_cpui::widgets::Segmented;
use plinth_cpui::{FrameInput, Sizable, Widget, custom, hstack, render_with_input, text};
use plinth_i18n::t;
use plinth_render::Stroke;

use super::*;
use crate::app::workspace::library::{
    Grid, IncomingLayer, LibraryTarget, NavDirection, OutgoingLayer, OutgoingLibrary,
};

mod cards;
mod list;

pub(super) fn draw_home_button(app: &App, frame: &mut Frame<'_>) {
    let r = app.library_home_button();
    if r.w <= 0.0 || r.h <= 0.0 {
        return;
    }
    let p = &app.palette;
    let on = app.library_shown() && app.library.folder.as_deref() == app.library_root();
    let sidebar_clip = app.layout.sidebar;
    let clip = r.intersect(sidebar_clip);
    if clip.w <= 0.0 || clip.h <= 0.0 {
        return;
    }

    let basis = crate::ui::text_basis(app.fonts.ui, app.metrics.ui);
    let icon_color = if on { p.accent } else { p.text_muted };
    let text_color = p.text;
    let hover_bg = p.hover;

    let icon = custom((18.0, r.h), move |frame, icon_r, clip| {
        home_icon(frame, (icon_r.x + 7.0, center(icon_r).1), icon_color, clip);
    })
    .flex_shrink(0.0);

    let node = hstack()
        .w(r.w)
        .h(r.h)
        .px(8.0)
        .gap(4.0)
        .items_center()
        .overflow_hidden()
        .rounded(RADIUS_ROW)
        .hover(move |s| s.bg(hover_bg))
        .hit(LibraryTarget::Root)
        .child(icon)
        .child(
            text(t!("workspace-library-home"))
                .text_size(app.fonts.ui)
                .line_height(r.h)
                .color(text_color)
                .min_w(0.0)
                .flex_1(),
        );

    let input: FrameInput<'static, LibraryTarget> = app.shell_ui_input_in(clip);
    frame.within(clip, |frame| {
        if on {
            frame.rect_clipped(r, p.sidebar_selected(), RADIUS_ROW, clip);
        }
        let _ = render_with_input(frame, basis, r, node, input);
    });
}

pub(in crate::view) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    let area = app.layout.editor;
    let root = app.library_root().map(Path::to_path_buf);

    if app.library.transition.is_some() {
        draw_transition(app, frame, area, root.as_deref());
        return;
    }

    draw_live_view(app, frame, area, root.as_deref(), true, true);
    // 按下文件夹卡片期间顺手截取画面快照：松开进入子目录时直接复用，免去首帧重绘整个网格。
    if app.library.pressed.is_some() {
        let snap = match app.library.press_shot.take() {
            Some((_, mut existing)) => {
                frame.snapshot_into(area, &mut existing);
                existing
            }
            None => frame.snapshot(area),
        };
        app.library.press_shot = Some((area, snap));
    } else if app.library.press_shot.is_some() {
        app.library.press_shot = None;
    }
}

/// 文件夹进入/返回/切换期间的纯快照焦点缩放管线：每帧仅做多线程 SIMD 像素合成，
/// 不重复折行与重绘文件夹/笔记卡片，保障 2× Retina 下稳定高帧率与零双影残影。
fn draw_transition(app: &mut App, frame: &mut Frame<'_>, area: Rect, root: Option<&Path>) {
    let p = &{ app.palette };

    // 1. 若旧画面尚未截取（例如从侧栏或后退按钮触发），首帧绘制一次并立即释放旧卡片内存。
    if app
        .library
        .transition
        .as_ref()
        .is_some_and(|t| matches!(t.outgoing, OutgoingLayer::Pending(_)))
    {
        let pending = app.library.transition.as_mut().and_then(|t| {
            match std::mem::replace(&mut t.outgoing, OutgoingLayer::None) {
                OutgoingLayer::Pending(old) => Some(old),
                other => {
                    t.outgoing = other;
                    None
                }
            }
        });
        if let Some(old) = pending {
            frame.within(area, |frame| {
                draw_outgoing_snapshot(app, frame, area, root, &old);
            });
            let snap = frame.snapshot(area);
            frame.rect(area, p.editor_bg);
            if let Some(transition) = app.library.transition.as_mut() {
                transition.outgoing = OutgoingLayer::Captured(snap);
            }
        }
    }

    // 2. 等待目录项。已缓存的目录可立即进入过渡，详情随后在卡片内更新。
    let waiting = app
        .library
        .transition
        .as_ref()
        .is_some_and(|t| t.is_waiting() && !t.wait_expired());
    if waiting && !app.library.incoming_ready() {
        if let Some(transition) = app.library.transition.as_ref()
            && let OutgoingLayer::Captured(snap) = &transition.outgoing
            && snap.covers(area, frame.scale())
        {
            frame.restore_tinted(snap, Color::hex(0).alpha(0.0));
        } else {
            draw_live_view(app, frame, area, root, false, false);
        }
        return;
    }

    // 目录项已就绪：正式起表（保证第一动画帧严格从 t = 0 开始平滑加速）。
    if let Some(transition) = app.library.transition.as_mut() {
        transition.start_now();
    }

    let grid = app.library_grid(area);
    let scroll = app
        .library
        .scroll
        .min(grid.max_scroll(app.library.cards.len()));

    // 3. 返回上级目录时，在父网格中定位刚离开的子文件夹卡片作为收缩锚点。
    if let Some(transition) = app.library.transition.as_mut()
        && transition.direction == NavDirection::Exit
        && transition.origin.is_none()
        && !app.library.cards.is_empty()
        && let Some(from) = transition.from_folder.as_deref()
        && let Some(idx) = app
            .library
            .cards
            .iter()
            .position(|c| c.is_folder() && (c.path == from || from.starts_with(&c.path)))
    {
        let r = grid.card(idx, scroll, true);
        let pad = 24.0;
        let cx = (r.x + r.w * 0.5).clamp(
            grid.body.x + pad,
            (grid.body.right() - pad).max(grid.body.x + pad),
        );
        let cy = (r.y + r.h * 0.5).clamp(
            grid.body.y + pad,
            (grid.body.bottom() - pad).max(grid.body.y + pad),
        );
        transition.origin = Some((cx, cy));
    }

    // 4. 始终更新新目录的点击命中表，保证过渡途中即可立刻二次点击，不阻塞操作。
    for index in grid.visible(app.library.cards.len(), scroll) {
        let is_folder = app.library.cards[index].is_folder();
        let clip = grid.card(index, scroll, is_folder).intersect(grid.body);
        if clip.w > 0.0 && clip.h > 0.0 {
            app.hits.library.push((clip, LibraryTarget::Card(index)));
        }
    }

    // 5. 若新目录快照尚未截取（或批次摘要刚更新 / 窗口缩放 / 滚动变化），无悬停高亮重捕一次。
    let scale = frame.scale();
    let need_incoming = app
        .library
        .transition
        .as_ref()
        .is_some_and(|t| match &t.incoming {
            IncomingLayer::Dirty => true,
            IncomingLayer::Captured {
                snap,
                scroll: cached,
            } => !snap.covers(area, scale) || (cached - scroll).abs() > 0.5,
        });
    if need_incoming {
        draw_live_view(app, frame, area, root, false, false);
        let snap = frame.snapshot(area);
        frame.rect(area, p.editor_bg);
        if let Some(transition) = app.library.transition.as_mut() {
            transition.incoming = IncomingLayer::Captured { snap, scroll };
        }
    }

    // 6. 同向焦点缩放合成：先铺新目录（从焦点同向放大/回落），再在前半段利落淡出旧目录。
    let fallback_anchor = (
        grid.body.x + grid.body.w * 0.5,
        grid.body.y + grid.body.h * 0.38,
    );
    let anchor = app
        .library
        .transition
        .as_ref()
        .and_then(|t| t.origin)
        .unwrap_or(fallback_anchor);
    if let Some(transition) = app.library.transition.as_ref() {
        if let IncomingLayer::Captured { snap, .. } = &transition.incoming
            && snap.covers(area, scale)
            && let Some(style) = transition.incoming_style(anchor)
        {
            frame.blend_snapshot_transformed(
                snap,
                style.pivot,
                style.offset,
                style.scale,
                style.radius,
                style.opacity,
                area,
            );
        }
        if let OutgoingLayer::Captured(snap) = &transition.outgoing
            && snap.covers(area, scale)
            && let Some(style) = transition.outgoing_style(anchor)
        {
            frame.blend_snapshot_transformed(
                snap,
                style.pivot,
                style.offset,
                style.scale,
                style.radius,
                style.opacity,
                area,
            );
        }
    }
    draw_grid_scrollbar(app, frame);
}

fn draw_live_view(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    root: Option<&Path>,
    show_hover: bool,
    record_hits: bool,
) {
    let grid = app.library_grid(area);
    let p = &{ app.palette };
    let x = grid.body.x;
    let title_rect = Rect::new(x, area.y + 12.0, grid.body.w, 36.0).intersect(area);
    let animate = app.animations_on();
    let phase = if animate {
        app.library.loading_phase()
    } else {
        0.0
    };

    frame.within(area, |frame| {
        let folder = app.library.folder.clone();
        let header_right_used = draw_header(
            app,
            frame,
            area,
            &grid,
            folder.as_deref(),
            root,
            0.0,
            show_hover,
            record_hits,
        );
        if app.library.loading_visual() {
            let status_rect = Rect::new(
                title_rect.x,
                title_rect.y,
                (title_rect.w - header_right_used).max(0.0),
                title_rect.h,
            );
            draw_loading_status(app, frame, status_rect, animate);
        }

        if app.library.cards.is_empty() {
            if app.library.loading_visual() {
                if grid.list {
                    list::draw_list_skeleton(frame, p, area, phase, animate);
                } else {
                    cards::draw_skeleton_grid(frame, p, area, phase, animate);
                }
                return;
            }
            let msg = if let Some(error) = &app.library.error {
                t!("workspace-library-failed", error = error.as_str())
            } else {
                t!("workspace-library-empty").to_owned()
            };
            let row = Rect::new(x, grid.body.y + 8.0, grid.body.w, 30.0).intersect(area);
            let msg = ellipsize(frame, &msg, app.fonts.ui, row.w);
            ui_text(frame, app, x, row, &msg, p.text_muted, row);
            return;
        }

        let scroll = app
            .library
            .scroll
            .min(grid.max_scroll(app.library.cards.len()));
        if grid.list {
            list::draw_list_rows(app, frame, &grid, scroll, show_hover, record_hits);
        } else {
            cards::draw_cards_grid(app, frame, area, &grid, scroll, show_hover, record_hits);
        }
        if record_hits {
            draw_grid_scrollbar(app, frame);
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn draw_header(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    grid: &Grid,
    folder: Option<&Path>,
    root: Option<&Path>,
    dy: f32,
    show_hover: bool,
    record_hits: bool,
) -> f32 {
    let p = &{ app.palette };
    let x = grid.body.x;
    let name = folder
        .map(|path| plinth_editor::display_name(path).into_owned())
        .unwrap_or_default();
    let is_root = folder.is_some() && folder == root;
    let title = if is_root {
        t!("workspace-library-home").into()
    } else {
        name.clone()
    };
    let title_size = app.fonts.ui * 1.65;
    let title_rect = Rect::new(x, area.y + 12.0 + dy, grid.body.w, 36.0).intersect(area);

    let mut right_reserve = 0.0;
    if title_rect.w >= 200.0 && title_rect.h >= 24.0 {
        let theme = p.cpui_theme();
        let grid_label = t!("workspace-library-view-grid");
        let list_label = t!("workspace-library-view-list");
        let seg_w = frame
            .measure(FontKind::Ui, app.fonts.ui_small, grid_label)
            .max(frame.measure(FontKind::Ui, app.fonts.ui_small, list_label));
        let toggle_h = plinth_cpui::Size::Small.control_height(&theme);
        let toggle_w = ((seg_w + 20.0) * 2.0 + 6.0).ceil().max(112.0);
        let toggle_y = title_rect.y + ((title_rect.h - toggle_h) * 0.5).round();
        let toggle_rect =
            Rect::new(title_rect.right() - toggle_w, toggle_y, toggle_w, toggle_h).intersect(area);
        if toggle_rect.w > 20.0 && toggle_rect.h > 0.0 {
            right_reserve = toggle_rect.w + 12.0;
            let ctx = app.ui_ctx(&theme);
            let labels = [grid_label, list_label];
            let seg = Segmented::new(&labels, usize::from(grid.list), |i| {
                LibraryTarget::ViewMode(i == 1)
            })
            .small()
            .build(ctx);
            let input: FrameInput<'static, LibraryTarget> = if show_hover {
                app.shell_ui_input_in(area)
            } else {
                FrameInput::default()
            };
            let seg_hits = render_with_input(frame, ctx.basis, toggle_rect, seg, input);
            if record_hits {
                for (r, target) in seg_hits.into_entries() {
                    let clipped = r.intersect(area);
                    if clipped.w > 0.0 && clipped.h > 0.0 {
                        app.hits.library.push((clipped, target));
                    }
                }
            }
        }
    }

    let title_room = (title_rect.w - right_reserve).max(0.0);
    let title = ellipsize(frame, &title, title_size, title_room);
    frame.text_faux(
        FontKind::Ui,
        cards::BOLD,
        title_size,
        x,
        title_rect.y + 26.0,
        &title,
        p.text,
        title_rect,
    );
    if is_root {
        let subtitle = Rect::new(x, title_rect.bottom(), grid.body.w, 20.0).intersect(area);
        let label = ellipsize(frame, &name, app.fonts.ui, subtitle.w);
        ui_text(frame, app, x, subtitle, &label, p.text_muted, subtitle);
    }
    right_reserve
}

fn draw_outgoing_snapshot(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    root: Option<&Path>,
    old: &OutgoingLibrary,
) {
    let p = &{ app.palette };
    let list_mode = app.library_list_view();
    let grid = Grid::for_mode(area, &old.cards, list_mode);
    draw_header(
        app,
        frame,
        area,
        &grid,
        old.folder.as_deref(),
        root,
        0.0,
        false,
        false,
    );
    if old.cards.is_empty() {
        let msg = if let Some(error) = &old.error {
            t!("workspace-library-failed", error = error.as_str())
        } else {
            t!("workspace-library-empty").to_owned()
        };
        let row = Rect::new(grid.body.x, grid.body.y + 8.0, grid.body.w, 30.0).intersect(area);
        let msg = ellipsize(frame, &msg, app.fonts.ui, row.w);
        ui_text(frame, app, grid.body.x, row, &msg, p.text_muted, row);
        return;
    }
    if list_mode {
        list::draw_outgoing_list(app, frame, &grid, old);
    } else {
        cards::draw_outgoing_cards(frame, p, area, &grid, old);
    }
}

pub(super) fn draw_grid_scrollbar(app: &mut App, frame: &mut Frame<'_>) {
    let Some((_, track, scroll, content)) = app.card_grid_scrollbar() else {
        return;
    };
    super::draw_scrollbar(
        app,
        frame,
        crate::app::ScrollArea::CardGrid,
        0,
        track,
        scroll,
        content,
    );
}

/// 在标题行右端绘制轻量的旋转圆弧与「正在读取文件夹…」提示，避免大目录等待时空白无反馈。
fn draw_loading_status(app: &App, frame: &mut Frame<'_>, title_rect: Rect, animate: bool) {
    use std::f32::consts::{FRAC_PI_2, PI, TAU};

    let p = &app.palette;
    let label = t!("workspace-library-loading");
    let size = app.fonts.ui_small;
    let text_w = frame.measure(FontKind::Ui, size, label);
    let spinner_gap = 18.0;
    let total_w = spinner_gap + text_w;
    if total_w + 80.0 > title_rect.w {
        return;
    }
    let left = title_rect.right() - total_w;
    let cy = title_rect.y + 20.0;
    let cx = left + 5.5;
    let radius = 4.5;
    frame.stroke(
        &[Stroke::Circle(cx, cy, radius)],
        1.3,
        p.separator,
        title_rect,
    );
    let start = if animate {
        icons::spin_turn().rem_euclid(1.0) * TAU - PI
    } else {
        -FRAC_PI_2
    };
    frame.stroke(
        &[Stroke::Arc(cx, cy, radius, start, start + 2.2)],
        1.3,
        p.text_muted,
        title_rect,
    );
    let label_rect = Rect::new(left + spinner_gap, title_rect.y + 8.0, text_w + 4.0, 24.0);
    ui_text_small(
        frame,
        app,
        label_rect.x,
        label_rect,
        label,
        p.text_muted,
        title_rect,
    );
}

pub(in crate::view) fn home_icon(
    frame: &mut Frame<'_>,
    (x, y): (f32, f32),
    color: Color,
    clip: Rect,
) {
    use Stroke::Line;
    frame.stroke(
        &[
            Line(x - 7.0, y - 1.0, x, y - 7.0),
            Line(x, y - 7.0, x + 7.0, y - 1.0),
            Line(x - 5.5, y - 2.0, x - 5.5, y + 6.0),
            Line(x + 5.5, y - 2.0, x + 5.5, y + 6.0),
            Line(x - 5.5, y + 6.0, x + 5.5, y + 6.0),
        ],
        1.4,
        color,
        clip,
    );
}

pub(in crate::view) fn draw_card_drag(app: &App, frame: &mut Frame<'_>) {
    let Some(drag) = app.library.card_drag.as_ref().filter(|d| d.started) else {
        return;
    };
    let p = &app.palette;
    let [x, y, w, h] = drag.rect.p;
    let rect = Rect::new(x, y, w, h);
    let area = app.layout.window;
    let radius = 10.0;
    let covered = frame.covered(rect, radius);
    frame.shadow(
        rect,
        radius,
        14.0,
        5.0,
        Color::hex(0).alpha(if p.dark { 0.42 } else { 0.16 }),
        Some(covered),
    );
    if drag.is_folder {
        frame.rounded(rect, p.popup_bg, radius);
        let outline = icons::rounded_outline(
            rect.x + 0.5,
            rect.y + 0.5,
            rect.w - 1.0,
            rect.h - 1.0,
            radius,
        );
        frame.stroke(&outline, 1.0, p.chrome_border(), area);
        let cy = icon_center_y(app, rect, app.fonts.ui);
        icons::folder(
            frame,
            (rect.x + 12.0, (cy - 6.0).round()),
            false,
            p.folder,
            rect,
        );
        let text_x = rect.x + 34.0;
        let text_w = (rect.right() - 12.0 - text_x).max(0.0);
        let label = ellipsize(frame, &drag.name, app.fonts.ui, text_w);
        ui_text(frame, app, text_x, rect, &label, p.text, rect);
    } else {
        let brush = cards::CardBrush {
            p,
            clip: area,
            shadow_clip: area,
            hot: false,
        };
        brush.tilted_sheet(frame, rect, 0.0, drag.seed, true);
    }
}
