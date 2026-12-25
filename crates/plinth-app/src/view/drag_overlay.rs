//! 统一拖拽覆盖层：根据 [`DropPlan`] 绘制轻提示文案、标签栏插槽竖线、窄边缘分屏预览
//! 与主区域悬浮落点选项条，并回写选项命中表供下一次指针移动直接切换主动作。

use std::borrow::Cow;

use plinth_i18n::t;
use plinth_render::{Color, FontKind, Frame, Rect};

use crate::app::App;
use crate::app::workspace::drop_plan::{DropAction, DropOverlayHit};
use crate::theme::{RADIUS_ISLAND, RADIUS_ROW};
use crate::view::primitives::draw_card;
use crate::view::text::ui_text;

/// 选项胶囊高度与内边距（逻辑像素）。
const PILL_H: f32 = 28.0;
const PILL_PAD_X: f32 = 12.0;
const PILL_GAP: f32 = 6.0;
const DOCK_PAD: f32 = 5.0;
const DOCK_BOTTOM_OFFSET: f32 = 64.0;
const HINT_H: f32 = 24.0;
const HINT_PAD_X: f32 = 9.0;

pub(super) fn action_label(action: DropAction) -> Cow<'static, str> {
    match action {
        DropAction::OpenNewTab => Cow::Borrowed(t!("workspace-drop-action-new-tab")),
        DropAction::InsertLink => Cow::Borrowed(t!("workspace-drop-action-insert-link")),
        DropAction::EmbedImage => Cow::Borrowed(t!("workspace-drop-action-embed-image")),
        DropAction::Open => Cow::Borrowed(t!("workspace-drop-action-open")),
        DropAction::Split { .. } => Cow::Borrowed(t!("workspace-drop-action-split")),
        DropAction::HandleFolder => Cow::Borrowed(t!("workspace-drop-action-folder")),
        DropAction::CopyToDir
        | DropAction::MoveToDir
        | DropAction::TerminalPath
        | DropAction::Forbidden => Cow::Borrowed(""),
    }
}

/// 绘制当前帧的拖放覆盖层并返回悬浮选项条的命中表。
pub(crate) fn draw_drop_overlay(
    app: &App,
    frame: &mut Frame<'_>,
) -> plinth_cpui::HitMap<DropOverlayHit> {
    let mut hits = plinth_cpui::HitMap::default();
    let Some(plan) = app.panels.drop_plan.as_ref() else {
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
            frame.rect_clipped(area, p.drop_target, RADIUS_ISLAND - 4.0, area);
        }
    }

    // 标签栏插入竖线。
    if let Some(line) = plan.header_line {
        frame.rect(line, p.accent);
    }

    // 主区域底部悬浮落点选择胶囊 bar（无整卡底色）。
    if !plan.choices.is_empty() {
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
        let widths: Vec<f32> = plan
            .choices
            .iter()
            .map(|&action| {
                let label = action_label(action);
                frame.measure(FontKind::Ui, app.fonts.ui, &label) + PILL_PAD_X * 2.0
            })
            .collect();
        let inner_w: f32 =
            widths.iter().sum::<f32>() + PILL_GAP * widths.len().saturating_sub(1) as f32;
        let dock_w = inner_w + DOCK_PAD * 2.0;
        let dock_h = PILL_H + DOCK_PAD * 2.0;
        let min_x = pane_rect.x + 8.0;
        let max_x = (pane_rect.right() - dock_w - 8.0).max(min_x);
        let dock_x = (pane_rect.x + (pane_rect.w - dock_w) * 0.5).clamp(min_x, max_x);
        let min_y = pane_rect.y + 8.0;
        let max_y = (pane_rect.bottom() - dock_h - 8.0).max(min_y);
        let dock_y = (pane_rect.bottom() - dock_h - DOCK_BOTTOM_OFFSET).clamp(min_y, max_y);
        let dock = Rect::new(dock_x, dock_y, dock_w, dock_h);
        hits.push(dock, DropOverlayHit::Dock);
        draw_card(frame, p, dock, dock_h * 0.5, p.popup_bg);

        let mut x = dock.x + DOCK_PAD;
        let y = dock.y + DOCK_PAD;
        for (&action, w) in plan.choices.iter().zip(widths) {
            let pill = Rect::new(x, y, w, PILL_H);
            let active = plan.active_choice == Some(action);
            if active {
                frame.rect_clipped(pill, p.accent.alpha(0.18), PILL_H * 0.5, pill);
            }
            let color = if active { p.accent } else { p.text };
            let label = action_label(action);
            let text_w = frame.measure(FontKind::Ui, app.fonts.ui, &label);
            let text_x = pill.x + (pill.w - text_w) * 0.5;
            ui_text(frame, app, text_x, pill, &label, color, pill);
            hits.push(pill, DropOverlayHit::Option(action));
            x += w + PILL_GAP;
        }
    }

    // 跟随光标的轻量文案提示（避免主区域铺底色，同时明确提示松手行为）。
    // 窗口内文件树拖拽已由 `draw_tree_drag` 合并渲染单一卡片，避免双卡重叠。
    if app.tree_dragging().is_none()
        && let Some(hint) = plan.hint
    {
        let base = action_label(hint);
        if !base.is_empty() {
            let count = app.panels.file_hover_paths.len();
            let label: Cow<'_, str> = if count > 1 {
                Cow::Owned(format!(
                    "{base} · {}",
                    t!("workspace-tree-drag-items", count = count)
                ))
            } else {
                base
            };
            let w = frame.measure(FontKind::Ui, app.fonts.ui, &label) + HINT_PAD_X * 2.0;
            let (mx, my) = app.panels.file_hover_pos.unwrap_or_else(|| app.mouse());
            let win = app.layout.window;
            let hx = (mx + 14.0).clamp(win.x + 4.0, (win.right() - w - 4.0).max(win.x + 4.0));
            let hy = (my - HINT_H - 10.0)
                .clamp(win.y + 4.0, (win.bottom() - HINT_H - 4.0).max(win.y + 4.0));
            let rect = Rect::new(hx, hy, w, HINT_H);
            let bg: Color = p.popup_bg;
            draw_card(frame, p, rect, RADIUS_ROW, bg);
            ui_text(frame, app, rect.x + HINT_PAD_X, rect, &label, p.text, rect);
        }
    }
    hits
}
