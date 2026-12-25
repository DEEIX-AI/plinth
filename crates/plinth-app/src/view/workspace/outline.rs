//! Linear 风格的 Markdown 页内大纲绘制：极简刻度条、悬停浮出圆角卡片与无边框固定停靠列表。

use plinth_render::{Color, FontKind, Frame, Rect};

use super::*;
use crate::app::{OUTLINE_ROW_H, OutlineDisplay, OutlineTarget};

const CARD_RADIUS: f32 = 10.0;
const TICK_X_INSET: f32 = 16.0;
const TICK_WIDTHS: [f32; 4] = [16.0, 12.0, 9.0, 6.0];

/// 绘制 Markdown 文档左侧大纲（刻度线、悬停浮出卡片或固定停靠列表）。
pub(in crate::view) fn draw_outline(app: &mut App, frame: &mut Frame<'_>) {
    if app.preview.markdown.diagram.is_some() {
        app.hits.outline.clear();
        return;
    }
    app.sync_outline(web_time::Instant::now());
    app.place_outline();
    let display = app.panels.outline.display;
    if display == OutlineDisplay::Hidden || display == OutlineDisplay::EdgeOnly {
        app.hits.outline.clear();
        return;
    }

    let clip = if app.layout.card.w > 0.0 && app.layout.card.h > 0.0 {
        app.layout.card
    } else {
        app.layout.window
    };

    let active = app.outline_highlight();
    let mut hits = plinth_cpui::HitMap::new();

    match display {
        OutlineDisplay::Docked => {
            let rect = app.layout.outline;
            if rect.w <= 0.0 || rect.h <= 0.0 {
                app.hits.outline.clear();
                return;
            }
            app.reveal_outline_current(active);
            let show_pin = app.panels.outline.dock_hovered;
            frame.within(clip, |frame| {
                draw_heading_list(
                    app,
                    frame,
                    HeadingListBounds { rect, clip },
                    OutlinePlacement::Docked,
                    show_pin,
                    active,
                    &mut hits,
                );
            });
        }
        OutlineDisplay::Popover => {
            let t = app.outline_popover_progress().clamp(0.0, 1.0);
            if t < 0.999 && app.panels.outline.ticks_visible && app.layout.outline_rail.w > 0.0 {
                frame.within(clip, |frame| {
                    frame.with_opacity(1.0 - t, |frame| {
                        draw_ticks(app, frame, active);
                    });
                });
            }
            if t <= 0.005 {
                app.hits.outline.clear();
                return;
            }
            let base_rect = app.outline_popover_rect();
            if base_rect.w <= 0.0 || base_rect.h <= 0.0 {
                app.hits.outline.clear();
                return;
            }
            if app.panels.outline.popover_open {
                app.reveal_outline_current(active);
            }
            let slide_x = (1.0 - t) * -6.0;
            let rect = Rect::new(base_rect.x + slide_x, base_rect.y, base_rect.w, base_rect.h);
            let show_pin = app.panels.outline.can_dock;
            let p = app.palette.clone();
            let dark = p.dark;
            let card_bg = if dark { p.popup_bg } else { p.editor_bg };
            let border = if dark {
                Color::hex(0xFFFFFF).alpha(0.09)
            } else {
                Color::hex(0x000000).alpha(0.08)
            };
            frame.within(clip, |frame| {
                frame.with_opacity(t, |frame| {
                    let covered = frame.covered(rect, CARD_RADIUS);
                    let contact = Color::hex(0x000000).alpha(if dark { 0.24 } else { 0.045 });
                    let ambient = Color::hex(0x000000).alpha(if dark { 0.42 } else { 0.095 });
                    frame.shadow(rect, CARD_RADIUS, 4.0, 1.0, contact, Some(covered));
                    frame.shadow(rect, CARD_RADIUS, 18.0, 4.0, ambient, Some(covered));
                    frame.rect_clipped(rect, card_bg, CARD_RADIUS, clip);
                    let border_path = icons::rounded_outline(
                        rect.x + 0.5,
                        rect.y + 0.5,
                        (rect.w - 1.0).max(0.0),
                        (rect.h - 1.0).max(0.0),
                        CARD_RADIUS - 0.5,
                    );
                    frame.stroke(&border_path, 1.0, border, clip);
                    draw_heading_list(
                        app,
                        frame,
                        HeadingListBounds { rect, clip },
                        OutlinePlacement::Floating,
                        show_pin,
                        active,
                        &mut hits,
                    );
                });
            });
            if !app.panels.outline.popover_open {
                hits.clear();
            }
        }
        OutlineDisplay::Ticks => {
            frame.within(clip, |frame| {
                draw_ticks(app, frame, active);
            });
        }
        OutlineDisplay::EdgeOnly | OutlineDisplay::Hidden => {}
    }

    app.hits.outline = hits;
}

/// 绘制左侧极简刻度线：不同缩进对应不同长度的 2px 横条，当前活跃标题高亮显示。
fn draw_ticks(app: &App, frame: &mut Frame<'_>, active: Option<usize>) {
    let rail = app.layout.outline_rail;
    if rail.w <= 0.0 || rail.h <= 0.0 {
        return;
    }
    let items = &app.panels.outline.items;
    if items.is_empty() {
        return;
    }
    let p = &app.palette;
    let min_heading = app.panels.outline.min_heading.max(1);
    let ticks_top = rail.y + 14.0;
    let avail_h = (rail.h - 28.0).max(12.0);
    let count = items.len();
    let step = if count <= 1 {
        10.0
    } else {
        (avail_h / count as f32).clamp(6.0, 10.0)
    };
    let max_ticks = (avail_h / step).floor().max(1.0) as usize;
    let visible = count.min(max_ticks);
    let x = rail.x + TICK_X_INSET;

    for idx in 0..visible {
        let item_idx = if visible == count {
            idx
        } else {
            (idx * (count - 1)) / (visible - 1).max(1)
        };
        let next_item_idx = if idx + 1 < visible {
            if visible == count {
                idx + 1
            } else {
                ((idx + 1) * (count - 1)) / (visible - 1).max(1)
            }
        } else {
            count
        };
        let is_active = active.is_some_and(|a| a >= item_idx && a < next_item_idx);
        let rel = items[item_idx]
            .heading
            .max(1)
            .saturating_sub(min_heading)
            .min(3);
        let w = TICK_WIDTHS[rel as usize];
        let y = (ticks_top + idx as f32 * step).round();
        let color = if is_active {
            p.text.alpha(if p.dark { 0.88 } else { 0.82 })
        } else {
            p.text_dim.alpha(if p.dark { 0.42 } else { 0.34 })
        };
        frame.rect_clipped(Rect::new(x, y, w, 2.0), color, 1.0, rail);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OutlinePlacement {
    Floating,
    Docked,
}

struct HeadingListBounds {
    rect: Rect,
    clip: Rect,
}

/// 绘制浮层卡片和固定停靠模式共用的标题列表与右上角固定按钮。
fn draw_heading_list(
    app: &mut App,
    frame: &mut Frame<'_>,
    bounds: HeadingListBounds,
    placement: OutlinePlacement,
    show_pin: bool,
    active: Option<usize>,
    hits: &mut plinth_cpui::HitMap<OutlineTarget>,
) {
    let HeadingListBounds { rect, clip } = bounds;
    let docked = placement == OutlinePlacement::Docked;
    let p = &app.palette;
    let view = app.outline_viewport(rect);
    let list = view.clip();
    if list.h <= 0.0 {
        return;
    }

    let pin_rect = Rect::new(rect.right() - 8.0 - 20.0, list.y + 2.0, 20.0, 20.0);
    if show_pin {
        let pin_hovered = app.shell_hovered(pin_rect, rect);
        draw_button(frame, p, pin_rect, rect, ButtonState::hover(pin_hovered));
        draw_pin_icon(
            frame,
            p,
            center(pin_rect),
            PinIconState {
                pinned: app.panels.outline.pinned,
                hovered: pin_hovered,
            },
            rect,
        );
    }

    let items = &app.panels.outline.items;
    app.panels.outline.scroll = view.metrics().offset;

    let min_heading = app.panels.outline.min_heading.max(1);
    let size = app.fonts.ui_small;
    let semibold = plinth_render::Faux {
        bold: false,
        italic: false,
        weight: Some(600),
    };
    let hover = if docked || !p.dark {
        p.controls().ghost.hover
    } else {
        p.popup_ui.controls.ghost.hover
    };
    for i in view.visible_rows(OUTLINE_ROW_H, items.len()) {
        let item = &items[i];
        let row_rect = view.row(i, OUTLINE_ROW_H).inset(4.0, 0.0);
        let y = row_rect.y;
        let pill = row_rect.inset(0.0, 1.0);
        let selected = active == Some(i);
        let hovered = app.shell_hovered(pill, list)
            && !(show_pin && pin_rect.contains(app.mouse().0, app.mouse().1));
        if hovered && !selected {
            frame.rect_clipped(pill, hover.background, 5.0, list);
        }

        let rel = item.heading.max(1).saturating_sub(min_heading).min(4);
        let text_x = rect.x + 12.0 + rel as f32 * 10.0;
        let right_limit = if i == 0 && show_pin && view.visual_offset() < OUTLINE_ROW_H {
            pin_rect.x - 6.0
        } else {
            rect.right() - 12.0
        };
        let avail_w = (right_limit - text_x).max(0.0);
        let text = ellipsize(frame, &item.name, size, avail_w);
        let color = if selected {
            p.text
        } else if hovered {
            hover.foreground
        } else if rel == 0 {
            p.text_muted
        } else {
            p.text_dim
        };
        let text_box = Rect::new(text_x, y, avail_w, OUTLINE_ROW_H);
        if selected {
            let baseline = ui_baseline(app, text_box, size);
            frame.text_faux(
                FontKind::Ui,
                semibold,
                size,
                text_x,
                baseline,
                &text,
                color,
                list,
            );
        } else {
            label(frame, app, size, (text_x, text_box), &text, color, list);
        }

        hits.push(pill.intersect(list).intersect(clip), OutlineTarget::Row(i));
    }

    // 固定按钮压在首行右上角，放在行循环之后追加以确保 `HitMap::at` 优先命中。
    if show_pin {
        hits.push(pin_rect.intersect(rect).intersect(clip), OutlineTarget::Pin);
    }

    if view.metrics().can_scroll() {
        draw_viewport_scrollbar(app, frame, ScrollArea::Outline, 0, view);
    }
}

#[derive(Clone, Copy)]
pub(in crate::view) struct PinIconState {
    pub pinned: bool,
    pub hovered: bool,
}

/// 绘制右上角的固定/取消固定按钮图标：使用置顶（`Pin`）图标，未固定为线条风格，固定为实心填充风格。
pub(in crate::view) fn draw_pin_icon(
    frame: &mut Frame<'_>,
    p: &Palette,
    center_pt: (f32, f32),
    state: PinIconState,
    clip: Rect,
) {
    let PinIconState { pinned, hovered } = state;
    let color = if hovered {
        p.text
    } else if pinned {
        p.text_muted
    } else {
        p.text_dim
    };
    icons::ui_variant(
        frame,
        icons::UiIcon::Pin,
        center_pt,
        12.5,
        pinned,
        color,
        clip,
    );
}
