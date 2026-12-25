//! 冲突比较的悬浮操作栏。只为当前版本允许的操作注册点击区域。

use super::*;
use crate::app::PreviewHover;
use crate::app::diff::{REVIEW_ROW_WIDTH, ReviewTab};
use crate::app::{ConflictAction, ReviewState};
use crate::theme::{BUTTON, BUTTON_GAP};
use plinth_editor::diff_view::ConflictReview;

const PAD: f32 = 4.0;
const MARGIN: f32 = 14.0;

/// 和查找条、选区工具栏共用底色和阴影。正文在操作栏之前结束。
fn surface(frame: &mut Frame<'_>, p: &Palette, area: Rect, width: f32, rows: usize) -> Rect {
    let w = (width + 2.0 * PAD).min(area.w - 2.0 * MARGIN);
    let h = (rows as f32 * (BUTTON + BUTTON_GAP) - BUTTON_GAP + 2.0 * PAD).min(area.h - 8.0);
    let x = (area.x + (area.w - w) / 2.0).round();
    let y = area.bottom() - h - ((area.h - h) * 0.65).min(21.0).round();
    let rect = Rect::new(x, y, w, h);
    frame.within(area, |frame| {
        draw_text_toolbar(frame, p, rect, p.bar_radius)
    });
    rect.inset(PAD, PAD)
}

fn button(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    target: DiffTarget,
    title: &str,
    color: Color,
) {
    let focused = app.focus == Focus::Editor && app.diff.review_focus == Some(target);
    let hovered = app.pointer.hover == Hover::Preview(PreviewHover::Diff(target))
        && app.diff.review_focus.is_none();
    draw_toolbar_button(
        frame,
        &app.palette,
        rect,
        rect,
        ButtonState {
            hovered,
            active: focused,
        },
    );
    let text = truncate_end(frame, title, app.fonts.ui, (rect.w - 6.0).max(0.0));
    let x = center(rect).0 - frame.measure(FontKind::Ui, app.fonts.ui, &text) / 2.0;
    ui_text(frame, app, x.round(), rect, &text, color, rect);
}

pub(super) fn draw(
    app: &App,
    frame: &mut Frame<'_>,
    review: &ConflictReview,
    top: f32,
    tab: ReviewTab,
    hits: &mut plinth_cpui::HitMap<DiffTarget>,
) {
    let p = &app.palette;
    let editor = app.layout.editor;
    let area = Rect::new(editor.x, top, editor.w, editor.bottom() - top);
    if area.h < 40.0 || area.w < 100.0 {
        return;
    }
    let state = app.review_state(review);
    let source = app.editor.document(review.source.id);
    let (text, action) = match state {
        ReviewState::Ready => {
            let backup = !review.encoding.writable() || source.is_some_and(|d| !d.text_editable());
            return choices(app, frame, tab, area, backup, hits);
        }
        ReviewState::Stale => (
            if review.stale {
                t!("editor-disk-review-stale")
            } else {
                t!("editor-disk-review-draft-changed")
            },
            Some((
                t!("editor-disk-review-refresh"),
                DiffTarget::Resolve(tab, ConflictAction::Compare),
            )),
        ),
        ReviewState::Finished => (
            if source.is_some_and(|d| d.is_deleted_on_disk()) {
                t!("editor-disk-review-deleted")
            } else {
                t!("editor-disk-review-finished")
            },
            Some((t!("editor-disk-review-close"), DiffTarget::Later(tab))),
        ),
        ReviewState::Busy => (t!("editor-disk-review-busy"), None),
    };

    // 当前比较过期时，原有三个操作整体退出，只突出重新比较。
    let stale = state == ReviewState::Stale;
    let lead = if stale { 23.0 } else { 10.0 };
    let message = frame.measure(FontKind::Ui, app.fonts.ui, text).ceil() + lead + 10.0;
    let width = action.map_or(0.0, |(title, _)| {
        frame.measure(FontKind::Ui, app.fonts.ui, title).ceil() + 20.0
    });
    let stacked =
        action.is_some() && message + width + 2.0 * (MARGIN + PAD) > area.w && area.h >= 76.0;
    let panel = if stacked {
        surface(frame, p, area, message.max(width), 2)
    } else {
        surface(frame, p, area, message + width, 1)
    };
    let mut row = panel;
    if let Some((title, target)) = action {
        let rect = if stacked {
            row.h = (panel.h - BUTTON_GAP) / 2.0;
            Rect::new(panel.x, panel.bottom() - row.h, panel.w, row.h)
        } else {
            let w = width.min(panel.w * 0.65);
            row.w -= w;
            Rect::new(row.right(), panel.y, w, panel.h)
        };
        button(app, frame, rect, target, title, p.accent);
        hits.push(rect, target);
    }
    if stale {
        let dot = Rect::new(row.x + 9.0, center(row).1 - 3.0, 6.0, 6.0);
        frame.rect_clipped(dot, p.warning, 3.0, row);
    }
    let text = truncate_end(frame, text, app.fonts.ui, (row.w - lead - 4.0).max(0.0));
    ui_text(frame, app, row.x + lead, row, &text, p.text, row);
}

fn choices(
    app: &App,
    frame: &mut Frame<'_>,
    tab: ReviewTab,
    area: Rect,
    backup: bool,
    hits: &mut plinth_cpui::HitMap<DiffTarget>,
) {
    let choices = [
        (
            ConflictAction::TakeDisk,
            ConflictAction::TakeDisk.label(),
            if backup {
                t!("editor-disk-review-backup-hint")
            } else {
                t!("editor-disk-review-use-hint")
            },
        ),
        (
            ConflictAction::KeepBoth,
            ConflictAction::KeepBoth.label(),
            t!("editor-disk-review-both-hint"),
        ),
        (
            ConflictAction::KeepMine,
            t!("editor-disk-review-mine"),
            t!("editor-disk-review-mine-hint"),
        ),
    ];
    let widths =
        choices.map(|(_, title, _)| frame.measure(FontKind::Ui, app.fonts.ui, title).ceil());
    let stacked = area.w < REVIEW_ROW_WIDTH;
    let total = widths.iter().sum::<f32>();
    let panel = if stacked {
        surface(
            frame,
            &app.palette,
            area,
            widths.into_iter().fold(0.0, f32::max) + 26.0,
            3,
        )
    } else {
        surface(
            frame,
            &app.palette,
            area,
            total + 3.0 * 26.0 + 2.0 * BUTTON_GAP,
            1,
        )
    };
    let mut x = panel.x;
    let mut tip = None;
    for (i, (action, title, hint)) in choices.into_iter().enumerate() {
        let rect = if stacked {
            let h = (panel.h - 2.0 * BUTTON_GAP) / 3.0;
            Rect::new(x, panel.y + i as f32 * (h + BUTTON_GAP), panel.w, h)
        } else {
            // 优先收窄两边留白，长译文按实际字宽分配空间。
            let room = panel.w - 2.0 * BUTTON_GAP;
            let extra = room - total;
            let w = if extra >= 0.0 {
                widths[i] + extra / 3.0
            } else {
                widths[i] * room / total
            };
            let rect = Rect::new(x, panel.y, w, panel.h);
            x = rect.right() + BUTTON_GAP;
            rect
        };
        let target = DiffTarget::Resolve(tab, action);
        button(app, frame, rect, target, title, app.palette.text);
        hits.push(rect, target);
        if app.focus == Focus::Editor && app.diff.review_focus == Some(target) {
            tip = Some((rect, hint, 1.0));
        } else if app.diff.review_focus.is_none()
            && app.pointer.hover == Hover::Preview(PreviewHover::Diff(target))
            && app.overlays.tooltip.shown
        {
            tip = Some((rect, hint, app.tooltip_opacity()));
        }
    }
    if let Some((rect, hint, opacity)) = tip {
        let anchor = if stacked { panel } else { rect };
        frame.with_opacity(opacity, |frame| {
            crate::view::tooltip::draw_tag_in(app, frame, anchor, hint, app.layout.editor, true);
        });
    }
}
