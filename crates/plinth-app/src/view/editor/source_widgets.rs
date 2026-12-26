//! 源码模式轻量浮动控件：活跃表格列名胶囊（含一键对齐按钮）与围栏代码块悬停操作条。

use std::time::Duration;

use plinth_cpui::HitMap;
use plinth_i18n::t;
use plinth_render::{FontKind, Frame, Rect};

use super::area::ActiveTable;
use crate::app::editor::markdown_table::{detect_table_at_line, extract_cell_text, table_col_at};
use crate::app::editor::source_actions::{SourcePreviewCache, fenced_block_at};
use crate::app::hits::{SourceFenceAction, SourceTableAction};
use crate::app::{App, EditorHover, Hover};
use crate::icons::{self, UiIcon};
use crate::theme::{RADIUS_ROW, ShadowLevel};
use crate::view::{center, draw_shadow, ui_text_small};
use plinth_core::Lines;
use plinth_core::text::{MAX_LINE_BYTES, MAX_LINE_CHARS};

/// 源码模式浮层绘制时复用的命中表与预览缓存容器。
#[derive(Default)]
pub(super) struct SourceOverlayOut {
    pub table_actions: HitMap<SourceTableAction>,
    pub fence_blocks: HitMap<usize>,
    pub fence_actions: HitMap<SourceFenceAction>,
    pub preview: SourcePreviewCache,
}

/// 绘制源码模式浮于正文与粘滞行之上的全部交互组件（列名胶囊、代码块操作条、悬浮预览卡）。
pub(super) fn draw_all_source_overlays(
    app: &App,
    frame: &mut Frame<'_>,
    index: usize,
    fence_track: &[VisibleFence],
    out: &mut SourceOverlayOut,
) {
    let doc = &app.editor.documents[index];
    out.table_actions.clear();
    out.fence_blocks.clear();
    out.fence_actions.clear();
    if !app.markdown_source_styled(doc) {
        out.preview.last_visible = false;
        return;
    }
    let sticky_h = super::sticky::pinned_height(app, &app.hits.sticky).unwrap_or(0.0);
    let scroll = app.editor_view_line(doc);
    let lh = app.editor_line_height();
    let (caret_line, caret_col) = doc.text().pos_to_line_col(doc.selection.head);
    let active_table = detect_table_at_line(doc.text(), caret_line).and_then(|(h, e)| {
        let chars: Vec<char> = doc
            .text()
            .line_prefix(caret_line, MAX_LINE_BYTES)
            .slice()
            .chars()
            .take(MAX_LINE_CHARS)
            .collect();
        table_col_at(&chars, caret_col).map(|active_col| ActiveTable {
            header_line: h,
            end_line: e,
            active_col,
        })
    });
    if let Some(table) = active_table {
        let table_top_y =
            app.layout.text.y + (doc.row_of(table.header_line) as f64 - scroll) as f32 * lh;
        draw_table_column_pill(
            app,
            frame,
            doc,
            table,
            sticky_h,
            table_top_y,
            &mut out.table_actions,
        );
    }
    draw_fence_actions(
        app,
        frame,
        doc,
        fence_track,
        sticky_h,
        &mut out.fence_blocks,
        &mut out.fence_actions,
    );
    let caret_y = app.layout.text.y + (doc.row_of(caret_line) as f64 - scroll) as f32 * lh;
    out.preview.last_visible = super::source_preview::draw_source_preview(
        app,
        frame,
        doc,
        &mut out.preview,
        caret_y,
        sticky_h,
    );
}

/// 一帧内可见围栏代码块的屏幕纵向区间，用于记录命中区域与绘制悬停操作条。
#[derive(Debug, Clone, Copy)]
pub(super) struct VisibleFence {
    pub open_line: usize,
    pub top_y: f32,
    pub bottom_y: f32,
}

/// 复制成功后按钮保持勾选图标的时长。
const COPIED_ICON_DURATION: Duration = Duration::from_millis(1200);

/// 绘制活跃表格右上角的列名胶囊（显示当前列号/表头名与「对齐」按钮）。
pub(super) fn draw_table_column_pill(
    app: &App,
    frame: &mut Frame<'_>,
    doc: &plinth_editor::Document,
    table: ActiveTable,
    sticky_h: f32,
    table_top_y: f32,
    hits: &mut HitMap<SourceTableAction>,
) {
    let p = &app.palette;
    let text_rect = app.layout.text;
    let editor = app.layout.editor;
    if text_rect.h < 32.0 {
        return;
    }

    let raw_name = extract_cell_text(doc.text(), table.header_line, table.active_col);
    let label = match raw_name {
        Some(name) => {
            let short = truncate_chars(&name, 18);
            t!(
                "source-table-col-named",
                col = table.active_col + 1,
                name = short
            )
        }
        None => t!("source-table-col", col = table.active_col + 1),
    };
    let writable = doc.readonly_reason().is_none() && doc.edits_text();
    let size = app.fonts.ui_small;
    let label_w = frame.measure(FontKind::Ui, size, &label);
    let pill_h = 22.0;
    let pad_x = 8.0;
    let btn_w = if writable { 22.0 } else { 0.0 };
    let divider_w = if writable { 7.0 } else { 0.0 };
    let pill_w = (pad_x * 2.0 + label_w + divider_w + btn_w).min((editor.w - 24.0).max(80.0));

    let band = app.editor_row_band(text_rect.y, pill_h);
    let right_edge = (band.right() - 8.0).min(editor.right() - 12.0);
    let x = (right_edge - pill_w).max(text_rect.x + 8.0);
    let min_y = text_rect.y + sticky_h + 4.0;
    let max_y = (text_rect.bottom() - pill_h - 6.0).max(min_y);
    let y = (table_top_y - pill_h - 4.0).clamp(min_y, max_y);
    let pill = Rect::new(x.round(), y.round(), pill_w.round(), pill_h);

    let bg = p.popup_bg.alpha(if p.dark { 0.94 } else { 0.96 });
    draw_shadow(frame, p, pill, RADIUS_ROW, ShadowLevel::Tooltip, None);
    frame.rect_clipped(pill, bg, RADIUS_ROW, editor);
    let border = pill.inset(0.5, 0.5);
    frame.stroke(
        &plinth_render::rounded_outline(border.x, border.y, border.w, border.h, RADIUS_ROW - 0.5),
        1.0,
        p.border,
        editor,
    );

    let label_clip = Rect::new(
        pill.x + pad_x,
        pill.y,
        (pill.w - pad_x * 2.0 - divider_w - btn_w).max(1.0),
        pill.h,
    );
    ui_text_small(
        frame,
        app,
        pill.x + pad_x,
        pill,
        &label,
        p.text_muted,
        label_clip.intersect(editor),
    );

    if writable {
        let div_x = (pill.right() - btn_w - 4.0).round();
        frame.rect_clipped(
            Rect::new(div_x, pill.y + 5.0, 1.0, pill.h - 10.0),
            p.border,
            0.0,
            editor,
        );
        let btn = Rect::new(pill.right() - btn_w - 2.0, pill.y + 1.0, 20.0, pill.h - 2.0);
        let hovered = app.pointer.hover
            == Hover::Editor(EditorHover::SourceTableAction(SourceTableAction::Align));
        if hovered {
            frame.rect_clipped(btn, p.hover_fill(), 4.0, editor);
        }
        let icon_color = if hovered { p.accent } else { p.text_muted };
        icons::ui(
            frame,
            UiIcon::AlignLeft,
            center(btn),
            12.0,
            icon_color,
            editor,
        );
        hits.push(btn, SourceTableAction::Align);
    }
}

/// 记录可见围栏代码块命中区，并在鼠标悬停的围栏块右上角绘制浮动操作条（语言徽标 + 复制 + Mermaid 预览）。
pub(super) fn draw_fence_actions(
    app: &App,
    frame: &mut Frame<'_>,
    doc: &plinth_editor::Document,
    fences: &[VisibleFence],
    sticky_h: f32,
    block_hits: &mut HitMap<usize>,
    action_hits: &mut HitMap<SourceFenceAction>,
) {
    let p = &app.palette;
    let text_rect = app.layout.text;
    let editor = app.layout.editor;
    for fence in fences {
        let h = (fence.bottom_y - fence.top_y).max(1.0);
        let band = app.editor_row_band(fence.top_y, h);
        let clipped = band.intersect(editor);
        if clipped.h > 0.0 && clipped.w > 0.0 {
            block_hits.push(clipped, fence.open_line);
        }
    }

    let Some(hover_open) = app.motion.source_hover_fence else {
        return;
    };
    let Some(fence) = fences.iter().find(|f| f.open_line == hover_open) else {
        return;
    };
    let Some(info) = fenced_block_at(doc.text(), hover_open) else {
        return;
    };

    let is_mermaid = info.lang.eq_ignore_ascii_case("mermaid");
    let copied = app
        .motion
        .source_copied_fence
        .is_some_and(|(line, at)| line == hover_open && at.elapsed() < COPIED_ICON_DURATION);

    let size = app.fonts.ui_small;
    let has_lang = !info.lang.is_empty();
    let lang_w = if has_lang {
        frame.measure(FontKind::Ui, size, &info.lang) + 10.0
    } else {
        0.0
    };
    let btn_size = 20.0;
    let buttons_w = if is_mermaid {
        btn_size * 2.0 + 2.0
    } else {
        btn_size
    };
    let pad_x = 4.0;
    let bar_h = 22.0;
    let bar_w = pad_x * 2.0 + lang_w + buttons_w;

    let band = app.editor_row_band(fence.top_y, (fence.bottom_y - fence.top_y).max(bar_h));
    let right_edge = (band.right() - 8.0).min(editor.right() - 12.0);
    let x = (right_edge - bar_w).max(text_rect.x + 8.0);
    let min_y = text_rect.y + sticky_h + 4.0;
    let max_y = (fence.bottom_y - bar_h - 4.0).max(fence.top_y + 4.0);
    let y = (fence.top_y + 4.0).clamp(min_y.min(max_y), max_y);
    if y >= text_rect.bottom() || y + bar_h <= text_rect.y {
        return;
    }
    let bar = Rect::new(x.round(), y.round(), bar_w.round(), bar_h);

    let bg = p.popup_bg.alpha(if p.dark { 0.92 } else { 0.95 });
    draw_shadow(frame, p, bar, RADIUS_ROW, ShadowLevel::Tooltip, None);
    frame.rect_clipped(bar, bg, RADIUS_ROW, editor);
    let border = bar.inset(0.5, 0.5);
    frame.stroke(
        &plinth_render::rounded_outline(border.x, border.y, border.w, border.h, RADIUS_ROW - 0.5),
        1.0,
        p.border,
        editor,
    );

    let mut cur_x = bar.x + pad_x;
    if has_lang {
        ui_text_small(frame, app, cur_x + 3.0, bar, &info.lang, p.text_dim, bar);
        cur_x += lang_w;
    }

    if is_mermaid {
        let preview_action = SourceFenceAction::PreviewMermaid(hover_open);
        let preview_btn = Rect::new(cur_x, bar.y + 1.0, btn_size, btn_size);
        let hovered =
            app.pointer.hover == Hover::Editor(EditorHover::SourceFenceAction(preview_action));
        if hovered {
            frame.rect_clipped(preview_btn, p.hover_fill(), 4.0, editor);
        }
        icons::ui(
            frame,
            UiIcon::Eye,
            center(preview_btn),
            12.5,
            if hovered { p.accent } else { p.text_muted },
            editor,
        );
        action_hits.push(preview_btn, preview_action);
        cur_x += btn_size + 2.0;
    }

    let copy_action = SourceFenceAction::Copy(hover_open);
    let copy_btn = Rect::new(cur_x, bar.y + 1.0, btn_size, btn_size);
    let copy_hovered =
        app.pointer.hover == Hover::Editor(EditorHover::SourceFenceAction(copy_action));
    if copy_hovered {
        frame.rect_clipped(copy_btn, p.hover_fill(), 4.0, editor);
    }
    let copy_icon = if copied {
        UiIcon::CheckCircle
    } else {
        UiIcon::Copy
    };
    let copy_color = if copied {
        p.git_added
    } else if copy_hovered {
        p.accent
    } else {
        p.text_muted
    };
    icons::ui(frame, copy_icon, center(copy_btn), 12.5, copy_color, editor);
    action_hits.push(copy_btn, copy_action);
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}
