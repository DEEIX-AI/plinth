//! 统一拖拽覆盖层：根据 [`DropPlan`] 绘制轻提示文案、标签栏插槽竖线、窄边缘分屏预览
//! 与延迟渐显的主区域悬浮落点选项条，并返回命中表供下一次指针移动切换主动作。

use std::borrow::Cow;

use plinth_editor::panes::Axis;
use plinth_i18n::t;
use plinth_render::{Color, FontKind, Frame, Rect, Stroke};

use crate::app::App;
use crate::app::workspace::drop_plan::{DropAction, DropOverlayHit, DropPlan, DropRegion};
use crate::icons::{self, UiIcon};
use crate::theme::RADIUS_ISLAND;
use crate::view::primitives::draw_card;
use crate::view::text::{ui_text, ui_text_small};

/// 选项胶囊尺寸与内边距（逻辑像素）。
const PILL_H: f32 = 34.0;
const PILL_PAD_X: f32 = 14.0;
const ICON_SIZE: f32 = 14.5;
const ICON_GAP: f32 = 6.0;
const PILL_GAP: f32 = 6.0;
const DOCK_PAD: f32 = 6.0;
const DOCK_BOTTOM_OFFSET: f32 = 64.0;
const BADGE_PAD_X: f32 = 10.0;
const BADGE_DIVIDER_GAP: f32 = 8.0;
const HINT_H: f32 = 26.0;
const HINT_PAD_X: f32 = 10.0;
const HINT_ICON: f32 = 13.0;
const HINT_ICON_GAP: f32 = 5.0;

pub(super) fn action_label(action: DropAction) -> Cow<'static, str> {
    match action {
        DropAction::Ask => Cow::Borrowed(t!("settings-drop-file-action-ask")),
        DropAction::OpenNewTab => Cow::Borrowed(t!("workspace-drop-action-new-tab")),
        DropAction::InsertLink => Cow::Borrowed(t!("workspace-drop-action-insert-link")),
        DropAction::EmbedImage => Cow::Borrowed(t!("workspace-drop-action-embed-image")),
        DropAction::Open => Cow::Borrowed(t!("workspace-drop-action-open")),
        DropAction::Split { .. } => Cow::Borrowed(t!("workspace-drop-action-split")),
        DropAction::HandleFolder => Cow::Borrowed(t!("workspace-drop-action-folder")),
        DropAction::InsertText => Cow::Borrowed(t!("workspace-drop-action-insert-text")),
        DropAction::CopyToDir
        | DropAction::MoveToDir
        | DropAction::TerminalPath
        | DropAction::Forbidden => Cow::Borrowed(""),
    }
}

fn action_icon(action: DropAction) -> Option<UiIcon> {
    match action {
        DropAction::InsertLink => Some(UiIcon::Link),
        DropAction::EmbedImage => Some(UiIcon::Image),
        DropAction::OpenNewTab => Some(UiIcon::FilePlus),
        DropAction::Open => Some(UiIcon::ExternalLink),
        DropAction::Split {
            axis: Axis::Row, ..
        } => Some(UiIcon::Columns2),
        DropAction::Split {
            axis: Axis::Column, ..
        } => Some(UiIcon::Rows2),
        DropAction::HandleFolder => Some(UiIcon::FolderOpen),
        DropAction::InsertText => Some(UiIcon::FileText),
        DropAction::CopyToDir
        | DropAction::MoveToDir
        | DropAction::TerminalPath
        | DropAction::Ask
        | DropAction::Forbidden => None,
    }
}

fn dragged_count(app: &App) -> usize {
    app.tree_dragging().map_or_else(
        || {
            app.panels.file_hover_payload.as_ref().map_or(
                app.panels.file_hover_paths.len(),
                crate::app::workspace::drag_bridge::DragPayload::item_count,
            )
        },
        |d| d.paths.len(),
    )
}

/// 绘制当前帧的拖放覆盖层并返回悬浮选项条的命中表。
pub(crate) fn draw_drop_overlay(
    app: &App,
    frame: &mut Frame<'_>,
) -> plinth_cpui::HitMap<DropOverlayHit> {
    let mut hits = plinth_cpui::HitMap::default();
    let Some(plan) = app.panels.drop_plan.as_ref() else {
        if let Some(remote) = app.tabs.remote_tab_drop.as_ref() {
            draw_remote_tab_drop(app, frame, remote);
        }
        return hits;
    };
    let p = &app.palette;

    // 终端面板保留轻微高亮。
    if plan.primary == DropAction::TerminalPath {
        let area = app.layout.terminal.inset(6.0, 6.0);
        if area.w > 0.0 && area.h > 0.0 {
            frame.rect_clipped(area, p.drop_target, RADIUS_ISLAND - 4.0, area);
        }
    }

    // 窄边缘分屏预览（正文区与标签栏 `split_preview` 恒为 None，不铺满整张编辑卡片）。
    if let Some(area) = plan.split_preview {
        let area = area.inset(6.0, 6.0);
        if area.w > 0.0 && area.h > 0.0 {
            let radius = RADIUS_ISLAND - 4.0;
            frame.rect_clipped(area, p.drop_target, radius, area);
            let outline = icons::rounded_outline(
                area.x + 0.75,
                area.y + 0.75,
                (area.w - 1.5).max(0.0),
                (area.h - 1.5).max(0.0),
                radius,
            );
            frame.stroke(&outline, 1.5, p.accent.alpha(0.32), area);
        }
    }

    // 标签栏圆角插入竖线。
    if let Some(line) = plan.header_line {
        let bar = Rect::new(line.x - 0.5, line.y, 3.0, line.h);
        frame.rect_clipped(bar, p.accent, 1.5, bar);
    }

    let dock_alpha = app.drop_dock_progress();
    if !plan.choices.is_empty() && dock_alpha > 0.0 {
        draw_floating_dock(app, frame, plan, dock_alpha, &mut hits);
    }

    if app.tree_dragging().is_none()
        && let Some(hint) = plan.hint
    {
        let hint_alpha = if plan.choices.is_empty() {
            1.0
        } else {
            1.0 - dock_alpha
        };
        if hint_alpha > 0.01 {
            draw_cursor_hint(app, frame, hint, hint_alpha);
        }
    }
    hits
}

fn draw_floating_dock(
    app: &App,
    frame: &mut Frame<'_>,
    plan: &DropPlan,
    alpha: f32,
    hits: &mut plinth_cpui::HitMap<DropOverlayHit>,
) {
    let p = &app.palette;
    let pane_rect = plan
        .pane
        .and_then(|id| {
            app.panes
                .rects
                .iter()
                .find(|r| r.id == id)
                .map(|r| r.editor)
        })
        .unwrap_or(app.layout.editor);

    let count = dragged_count(app);
    let badge_label = (count > 1).then(|| t!("workspace-tree-drag-items", count = count));
    let badge_w = badge_label.as_deref().map_or(0.0, |label| {
        frame.measure(FontKind::Ui, app.fonts.ui_small, label) + BADGE_PAD_X * 2.0
    });
    let badge_slot_w = if badge_w > 0.0 {
        badge_w + BADGE_DIVIDER_GAP * 2.0 + 1.0
    } else {
        0.0
    };

    let widths: Vec<f32> = plan
        .choices
        .iter()
        .map(|&action| {
            let label = action_label(action);
            let icon_w = if action_icon(action).is_some() {
                ICON_SIZE + ICON_GAP
            } else {
                0.0
            };
            frame.measure(FontKind::Ui, app.fonts.ui, &label) + icon_w + PILL_PAD_X * 2.0
        })
        .collect();
    let pills_w: f32 =
        widths.iter().sum::<f32>() + PILL_GAP * widths.len().saturating_sub(1) as f32;
    let dock_w = badge_slot_w + pills_w + DOCK_PAD * 2.0;
    let dock_h = PILL_H + DOCK_PAD * 2.0;
    let min_x = pane_rect.x + 8.0;
    let max_x = (pane_rect.right() - dock_w - 8.0).max(min_x);
    let dock_x = (pane_rect.x + (pane_rect.w - dock_w) * 0.5).clamp(min_x, max_x);
    let min_y = pane_rect.y + 8.0;
    let max_y = (pane_rect.bottom() - dock_h - 8.0).max(min_y);
    let glide = (1.0 - alpha) * 8.0;
    let dock_y = (pane_rect.bottom() - dock_h - DOCK_BOTTOM_OFFSET).clamp(min_y, max_y) + glide;
    let dock = Rect::new(dock_x, dock_y, dock_w, dock_h);

    hits.push(dock, DropOverlayHit::Dock);

    frame.with_opacity(alpha, |frame| {
        draw_card(frame, p, dock, dock_h * 0.5, p.popup_bg);
        if matches!(plan.region, DropRegion::OptionPill(_)) {
            let sheen = icons::rounded_outline(dock.x, dock.y, dock.w, dock.h, dock_h * 0.5);
            frame.stroke(&sheen, 1.0, p.accent.alpha(0.22), dock.inset(-2.0, -2.0));
        }

        let mut x = dock.x + DOCK_PAD;
        let y = dock.y + DOCK_PAD;
        if let Some(label) = badge_label.as_deref() {
            let badge = Rect::new(x, y, badge_w, PILL_H);
            ui_text_small(
                frame,
                app,
                badge.x + BADGE_PAD_X,
                badge,
                label,
                p.text_muted,
                badge,
            );
            let div_x = x + badge_w + BADGE_DIVIDER_GAP;
            let div = [Stroke::Line(div_x, y + 8.0, div_x, y + PILL_H - 8.0)];
            frame.stroke(&div, 1.0, p.chrome_border(), dock);
            x += badge_slot_w;
        }

        for (&action, w) in plan.choices.iter().zip(widths) {
            let pill = Rect::new(x, y, w, PILL_H);
            let hovered = matches!(plan.region, DropRegion::OptionPill(a) if a == action);
            let active = plan.active_choice == Some(action);
            let (icon_color, text_color) = if hovered {
                let pair = p.controls().primary.resolve(true, false, false);
                frame.rect_clipped(pill, pair.background, PILL_H * 0.5, pill);
                (pair.foreground, pair.foreground)
            } else if active {
                frame.rect_clipped(pill, p.accent.alpha(0.13), PILL_H * 0.5, pill);
                let outline = icons::rounded_outline(
                    pill.x + 0.5,
                    pill.y + 0.5,
                    (pill.w - 1.0).max(0.0),
                    (pill.h - 1.0).max(0.0),
                    PILL_H * 0.5,
                );
                frame.stroke(&outline, 1.0, p.accent.alpha(0.28), pill);
                (p.accent, p.accent)
            } else {
                (p.text_muted, p.text)
            };

            let mut text_x = pill.x + PILL_PAD_X;
            if let Some(icon) = action_icon(action) {
                let center = (text_x + ICON_SIZE * 0.5, pill.y + pill.h * 0.5);
                icons::with_emphasized(hovered, || {
                    icons::ui(frame, icon, center, ICON_SIZE, icon_color, pill);
                });
                text_x += ICON_SIZE + ICON_GAP;
            }
            let label = action_label(action);
            ui_text(frame, app, text_x, pill, &label, text_color, pill);
            hits.push(pill, DropOverlayHit::Option(action));
            x += w + PILL_GAP;
        }
    });
}

fn draw_cursor_hint(app: &App, frame: &mut Frame<'_>, hint: DropAction, alpha: f32) {
    let base = action_label(hint);
    if base.is_empty() {
        return;
    }
    let p = &app.palette;
    let count = dragged_count(app);
    let label: Cow<'_, str> = if count > 1 {
        Cow::Owned(format!(
            "{base} · {}",
            t!("workspace-tree-drag-items", count = count)
        ))
    } else {
        base
    };
    let icon = action_icon(hint);
    let icon_w = if icon.is_some() {
        HINT_ICON + HINT_ICON_GAP
    } else {
        0.0
    };
    let w = frame.measure(FontKind::Ui, app.fonts.ui_small, &label) + icon_w + HINT_PAD_X * 2.0;
    let (mx, my) = app.panels.file_hover_pos.unwrap_or_else(|| app.mouse());
    let win = app.layout.window;
    let hx = (mx + 14.0).clamp(win.x + 4.0, (win.right() - w - 4.0).max(win.x + 4.0));
    let hy =
        (my - HINT_H - 10.0).clamp(win.y + 4.0, (win.bottom() - HINT_H - 4.0).max(win.y + 4.0));
    let rect = Rect::new(hx, hy, w, HINT_H);
    let bg: Color = p.popup_bg;

    frame.with_opacity(alpha, |frame| {
        draw_card(frame, p, rect, HINT_H * 0.5, bg);
        let mut text_x = rect.x + HINT_PAD_X;
        if let Some(icon) = icon {
            icons::ui(
                frame,
                icon,
                (text_x + HINT_ICON * 0.5, rect.y + rect.h * 0.5),
                HINT_ICON,
                p.accent,
                rect,
            );
            text_x += HINT_ICON + HINT_ICON_GAP;
        }
        ui_text_small(frame, app, text_x, rect, &label, p.text, rect);
    });
}

fn draw_remote_tab_drop(
    app: &App,
    frame: &mut Frame<'_>,
    remote: &crate::app::workspace::RemoteTabDrop,
) {
    let area = remote.area.inset(6.0, 6.0);
    if area.w <= 0.0 || area.h <= 0.0 {
        return;
    }
    let p = &app.palette;
    let radius = RADIUS_ISLAND - 4.0;
    frame.rect_clipped(area, p.drop_target, radius, area);
    let outline = icons::rounded_outline(
        area.x + 0.75,
        area.y + 0.75,
        (area.w - 1.5).max(0.0),
        (area.h - 1.5).max(0.0),
        radius,
    );
    frame.stroke(&outline, 1.5, p.accent.alpha(0.38), area);

    let base = if remote.copy {
        t!("workspace-drop-action-remote-tab-copy")
    } else {
        t!("workspace-drop-action-remote-tab-move")
    };
    let label: Cow<'_, str> = if remote.count > 1 {
        Cow::Owned(format!(
            "{base} · {}",
            t!("workspace-tree-drag-items", count = remote.count)
        ))
    } else {
        Cow::Borrowed(base)
    };
    let icon_w = HINT_ICON + HINT_ICON_GAP;
    let w = frame.measure(FontKind::Ui, app.fonts.ui_small, &label) + icon_w + HINT_PAD_X * 2.0;
    let pill = Rect::new(
        area.x + (area.w - w) * 0.5,
        area.y + (area.h - HINT_H) * 0.5,
        w,
        HINT_H,
    );
    draw_card(frame, p, pill, HINT_H * 0.5, p.popup_bg);
    icons::ui(
        frame,
        UiIcon::FilePlus,
        (pill.x + HINT_PAD_X + HINT_ICON * 0.5, pill.y + pill.h * 0.5),
        HINT_ICON,
        p.accent,
        pill,
    );
    ui_text_small(
        frame,
        app,
        pill.x + HINT_PAD_X + icon_w,
        pill,
        &label,
        p.text,
        pill,
    );
}
